//! The committed C++ over the committed registries, held to what prost reads.
//!
//! `tests/shim` stands in for Unreal's core, so this proves the decoders, tables
//! and row maps, and not that the plugin builds.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use prost_reflect::{DynamicMessage, Kind, MapKey, MessageDescriptor, ReflectMessage, Value};
use protoc_gen_kbve_ue::{Config, Plan, by_hand, enum_name, map_entry, member, struct_name};

/// Headers the plugin includes that `tests/shim/CoreMinimal.h` covers.
const ENGINE_HEADERS: &[&str] = &[
    "Async/Async.h",
    "Misc/FileHelper.h",
    "Misc/Paths.h",
    "Subsystems/GameInstanceSubsystem.h",
    "Tasks/Task.h",
    "Templates/SharedPointer.h",
    "UObject/WeakObjectPtr.h",
];

fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Where the KBVERegistry plugin keeps its sources among this repository's plugins.
/// It has not moved here yet, so the tests that read it skip until it does.
const SOURCE: &str = "packages/unreal/KBVERegistry/Source";

fn source() -> Option<PathBuf> {
    let path = here().join("../..").join(SOURCE);
    path.is_dir().then_some(path)
}

/// The plugin's sources, or `None` after saying the test cannot run. The reason
/// goes to the stderr handle: the harness drops what a passing test prints, and a
/// skip nobody sees reads as a pass.
fn source_or_skip(test: &str) -> Option<PathBuf> {
    let found = source();
    if found.is_none() {
        use std::io::Write as _;
        let _ = writeln!(
            std::io::stderr(),
            "skipped {test}: {SOURCE} is not in this checkout"
        );
    }
    found
}

fn plan() -> Plan {
    let configs = Config::read_dir(&here().join("config")).unwrap();
    Plan::new(kbve_proto::json::pool(), &configs).unwrap()
}

/// `KBVEItemDB` as `itemdb`, the name its registry is published under.
fn registry(module: &str) -> String {
    module.trim_start_matches("KBVE").to_lowercase()
}

#[test]
fn the_committed_files_are_what_the_protos_say() {
    let Some(source) = source_or_skip("the_committed_files_are_what_the_protos_say") else {
        return;
    };
    for file in plan().files().unwrap() {
        let path = source.join(&file.path);
        let have = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            have == file.text,
            "{} is behind, run protoc-gen-kbve-ue to rewrite it",
            path.display()
        );
    }
}

#[test]
fn a_config_naming_nothing_real_is_refused() {
    let config = |root: &str, only: &[&str]| Config {
        root: root.into(),
        module: "KBVESpellDB".into(),
        only: only.iter().map(|&f| f.into()).collect(),
    };
    let pool = kbve_proto::json::pool();
    assert!(Plan::new(pool, &[config("kbve.spell.v1.Nope", &[])]).is_err());
    assert!(Plan::new(pool, &[config("kbve.spell.v1.SpellRegistry", &["nope"])]).is_err());
}

/// The one that needs no plugin: the protos still map onto Unreal types, and every
/// module is written whole.
#[test]
fn every_module_generates_its_three_files() {
    let plan = plan();
    let files = plan.files().unwrap();
    for module in &plan.modules {
        let own = files
            .iter()
            .filter(|file| file.path.starts_with(&module.name) && !file.text.is_empty());
        assert_eq!(own.count(), 3, "{} is not written whole", module.name);
    }
}

/// Module files are the ones the shim does not compile.
#[test]
fn every_generated_include_is_there() {
    let Some(source) = source_or_skip("every_generated_include_is_there") else {
        return;
    };
    let mut dirs = vec![source.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for name in text.lines().filter_map(|line| {
                line.strip_prefix("#include \"Generated/")?
                    .strip_suffix('"')
            }) {
                let module = ["ProtoTypes.h", "Decode.h"]
                    .iter()
                    .find_map(|end| name.strip_suffix(end))
                    .unwrap_or_else(|| panic!("{} includes {name}", path.display()));
                let found = ["Public", "Private"].iter().any(|side| {
                    source
                        .join(module)
                        .join(side)
                        .join("Generated")
                        .join(name)
                        .exists()
                });
                assert!(found, "{} includes {name}", path.display());
            }
        }
    }
}

#[test]
fn unreal_reads_what_prost_reads() {
    let Some(source) = source_or_skip("unreal_reads_what_prost_reads") else {
        return;
    };
    let plan = plan();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("decode");
    let data = here().join("../../crates/kbve-registry/data");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(out.join("Data")).unwrap();

    compile(&plan, &source, &out);
    for module in plan.modules.iter().filter(|m| m.root.is_some()) {
        let file = format!("{}.binpb", registry(&module.name));
        std::fs::copy(data.join(&file), out.join("Data").join(&file)).unwrap();
    }
    let run = Command::new(out.join("driver"))
        .args([&data, &out])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        run.status
    );

    for module in &plan.modules {
        let Some(root) = &module.root else { continue };
        let db = registry(&module.name);
        let bytes = std::fs::read(data.join(format!("{db}.binpb"))).unwrap();
        let message = DynamicMessage::decode(root.clone(), bytes.as_slice()).unwrap();
        let mut want = String::new();
        dump(&plan, &message, "", &mut want);
        let have = std::fs::read(out.join(format!("{db}.txt"))).unwrap();
        let have = String::from_utf8_lossy(&have);
        for (at, (have, want)) in have.lines().zip(want.lines()).enumerate() {
            assert_eq!(have, want, "{db}, line {}", at + 1);
        }
        assert_eq!(have.len(), want.len(), "{db}");
        assert!(want.lines().count() > 100, "{db} is all but empty");
    }
}

fn compile(plan: &Plan, source: &Path, out: &Path) {
    let stubs = out.join("stubs");
    let stub = |name: &str| {
        let path = stubs.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "#pragma once\n#include \"CoreMinimal.h\"\n").unwrap();
    };
    ENGINE_HEADERS.iter().for_each(|name| stub(name));
    std::fs::write(stubs.join("Dump.h"), dump_header(plan)).unwrap();

    let mut includes = vec![
        stubs.clone(),
        here().join("tests/shim"),
        source.join("KBVENPCSprite/Private"),
    ];
    let mut units = vec![here().join("tests/shim/driver.cpp")];
    for module in &plan.modules {
        let dir = source.join(&module.name);
        for side in ["Public", "Public/Generated", "Private", "Private/Generated"] {
            let Ok(files) = std::fs::read_dir(dir.join(side)) else {
                continue;
            };
            for file in files {
                let path = file.unwrap().path();
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                if let Some(stem) = name.strip_suffix(".h") {
                    stub(&format!("{stem}.generated.h"));
                }
                if ["Decode.cpp", "Database.cpp"]
                    .iter()
                    .any(|end| name.ends_with(end))
                    || (module.root.is_none()
                        && name.ends_with(".cpp")
                        && !name.ends_with("Module.cpp"))
                {
                    units.push(path);
                }
            }
        }
        includes.push(dir.join("Public"));
        includes.push(dir.join("Private"));
    }

    let compiler = std::env::var("CXX").unwrap_or_else(|_| "c++".into());
    let mut objects = Vec::new();
    for batch in units.chunks(4) {
        let running: Vec<_> = batch
            .iter()
            .map(|unit| {
                let object = out.join(unit.file_name().unwrap()).with_extension("o");
                let mut command = Command::new(&compiler);
                command.args(["-std=c++20", "-c"]);
                for include in &includes {
                    command.arg("-I").arg(include);
                }
                command.arg(unit).arg("-o").arg(&object);
                objects.push(object);
                command.spawn().expect("a C++ compiler, or CXX naming one")
            })
            .collect();
        for mut child in running {
            assert!(child.wait().unwrap().success());
        }
    }
    let linked = Command::new(&compiler)
        .args(&objects)
        .arg("-o")
        .arg(out.join("driver"))
        .status()
        .unwrap();
    assert!(linked.success());
}

/// A `Dump` per message printing what [`dump`] does, and each enum's names.
fn dump_header(plan: &Plan) -> String {
    let mut out = String::from(
        r#"#pragma once
#include "KBVERegistryTable.h"

inline std::string Hex(const TArray<uint8>& Bytes)
{
	std::string Out;
	char Pair[3];
	for (uint8 Byte : Bytes) { std::snprintf(Pair, sizeof(Pair), "%02x", Byte); Out += Pair; }
	return Out;
}
template <typename T> std::string Bits(T Value)
{
	std::conditional_t<sizeof(T) == 4, uint32, uint64> Raw;
	std::memcpy(&Raw, &Value, sizeof(Raw));
	return std::to_string(Raw);
}
inline void Dump(std::ostream& O, const std::string& P, const FString& V) { O << P << "=" << V.S << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, bool V) { O << P << "=" << (V ? "true" : "false") << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, int32 V) { O << P << "=" << V << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, int64 V) { O << P << "=" << V << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, float V) { O << P << "=" << Bits(V) << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, double V) { O << P << "=" << Bits(V) << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, const TArray<uint8>& V) { O << P << "=" << Hex(V) << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, const FDateTime& V) { O << P << "=" << V.UnixTicks << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, const FKBVERegistryUlid& V) { O << P << "=" << V.ToString().S << "\n"; }
inline void Dump(std::ostream& O, const std::string& P, const FKBVERegistryStruct& V)
{
	std::map<std::string, std::string> Lines;
	for (const auto& Each : V.Numbers) Lines[Each.Key.S] = Bits(Each.Value);
	for (const auto& Each : V.Flags) Lines[Each.Key.S] = Each.Value ? "true" : "false";
	for (const auto& Each : V.Strings) Lines[Each.Key.S] = Each.Value.S;
	for (const FString& Key : V.Unread) Lines[Key.S] = "unread";
	for (const auto& [Key, Value] : Lines) O << P << "[" << Key << "]=" << Value << "\n";
}
template <typename T> std::enable_if_t<std::is_enum_v<T>> Dump(std::ostream& O, const std::string& P, T V) { O << P << "=" << static_cast<int>(V) << "\n"; }
"#,
    );
    let types = plan.modules.iter();
    for module in types.clone() {
        writeln!(out, "#include \"Generated/{}Decode.h\"", module.name).unwrap();
    }
    for module in types {
        for found in &module.enums {
            let name = enum_name(found);
            write!(
                out,
                "template <> const UEnum* StaticEnum<{name}>()\n{{\n\tstatic const UEnum Enum{{{{"
            )
            .unwrap();
            for value in found.values() {
                let prefix = shouting(found.name());
                let short = value.name().strip_prefix(&prefix).unwrap();
                write!(out, "{{{}, \"{}\"}}, ", value.number(), pascal(short)).unwrap();
            }
            out.push_str("}};\n\treturn &Enum;\n}\n");
        }
        for message in &module.messages {
            writeln!(
                out,
                "inline void Dump(std::ostream& O, const std::string& P, const {}& V)\n{{",
                struct_name(message)
            )
            .unwrap();
            for field in plan.fields(message) {
                let (name, proto) = (member(&field), field.name());
                if map_entry(&field).is_some() {
                    write!(out, "\t{{ std::map<std::string, const void*> Sorted; for (const auto& E : V.{name}) Sorted[E.Key.S] = &E.Value; using FValue = std::remove_reference_t<decltype(V.{name}.begin()->Value)>;\n\tfor (const auto& [K, E] : Sorted) Dump(O, P + \".{proto}[\" + K + \"]\", *static_cast<const FValue*>(E)); }}\n").unwrap();
                } else if field.is_list() {
                    writeln!(out, "\tfor (int32 I = 0; I < V.{name}.Num(); ++I) Dump(O, P + \".{proto}[\" + std::to_string(I) + \"]\", V.{name}[I]);").unwrap();
                } else if field.supports_presence() {
                    writeln!(
                        out,
                        "\tif (V.bHas{name}) Dump(O, P + \".{proto}\", V.{name});"
                    )
                    .unwrap();
                } else {
                    writeln!(out, "\tDump(O, P + \".{proto}\", V.{name});").unwrap();
                }
            }
            out.push_str("}\n");
        }
    }
    out.push_str("inline bool DumpAll(const std::string& Dir, const std::string& Out)\n{\n\tbool bOk = true;\n\tTArray<uint8> Bytes;\n");
    for module in &plan.modules {
        let Some(root) = &module.root else { continue };
        let (db, cpp) = (registry(&module.name), struct_name(root));
        writeln!(out, "\t{{ {cpp} Registry; bOk &= FFileHelper::LoadFileToArray(Bytes, (Dir + \"/{db}.binpb\").c_str()) && KBVERegistry::Decode(Bytes, Registry); std::ofstream File(Out + \"/{db}.txt\", std::ios::binary); Dump(File, \"\", Registry); }}").unwrap();
    }
    out.push_str("\treturn bOk;\n}\n");
    out
}

fn shouting(name: &str) -> String {
    name.chars()
        .enumerate()
        .flat_map(|(i, c)| {
            (i > 0 && c.is_ascii_uppercase())
                .then_some('_')
                .into_iter()
                .chain([c.to_ascii_uppercase()])
        })
        .chain(['_'])
        .collect()
}

fn pascal(shouted: &str) -> String {
    shouted
        .split('_')
        .map(|part| part[..1].to_owned() + &part[1..].to_ascii_lowercase())
        .collect()
}

fn dump(plan: &Plan, message: &DynamicMessage, path: &str, out: &mut String) {
    let descriptor: MessageDescriptor = message.descriptor();
    for field in plan.fields(&descriptor) {
        let here = format!("{path}.{}", field.name());
        let value = message.get_field(&field);
        match value.as_ref() {
            Value::List(items) => {
                for (i, item) in items.iter().enumerate() {
                    dump_value(plan, item, &field.kind(), &format!("{here}[{i}]"), out);
                }
            }
            Value::Map(entries) => {
                let (_, kind) = map_entry(&field).unwrap();
                let mut sorted: Vec<_> = entries.iter().collect();
                sorted.sort_by_key(|(key, _)| match key {
                    MapKey::String(key) => key.clone(),
                    other => panic!("{here} is keyed by {other:?}"),
                });
                for (key, value) in sorted {
                    let at = format!("{here}[{}]", key.as_str().unwrap());
                    dump_value(plan, value, &kind.kind(), &at, out);
                }
            }
            one if !field.supports_presence() || message.has_field(&field) => {
                dump_value(plan, one, &field.kind(), &here, out);
            }
            _ => {}
        }
    }
}

fn dump_value(plan: &Plan, value: &Value, kind: &Kind, at: &str, out: &mut String) {
    let text = match value {
        Value::Bool(v) => v.to_string(),
        Value::I32(v) => v.to_string(),
        Value::U32(v) => v.cast_signed().to_string(),
        Value::I64(v) => v.to_string(),
        Value::U64(v) => v.cast_signed().to_string(),
        Value::F32(v) => v.to_bits().to_string(),
        Value::F64(v) => v.to_bits().to_string(),
        Value::String(v) => v.clone(),
        Value::Bytes(v) => v.iter().map(|b| format!("{b:02x}")).collect(),
        Value::EnumNumber(v) => v.to_string(),
        Value::Message(m) => {
            let Kind::Message(descriptor) = kind else {
                unreachable!()
            };
            match by_hand(descriptor) {
                None => return dump(plan, m, at, out),
                Some("FKBVERegistryUlid") => {
                    crockford(m.get_field_by_name("value").unwrap().as_bytes().unwrap())
                }
                Some("FDateTime") => {
                    let seconds = m.get_field_by_name("seconds").unwrap().as_i64().unwrap();
                    let nanos = m.get_field_by_name("nanos").unwrap().as_i32().unwrap();
                    (seconds * 10_000_000 + i64::from(nanos / 100)).to_string()
                }
                Some(_) => return dump_struct(m, at, out),
            }
        }
        Value::List(_) | Value::Map(_) => unreachable!(),
    };
    writeln!(out, "{at}={text}").unwrap();
}

fn dump_struct(message: &DynamicMessage, at: &str, out: &mut String) {
    let fields = message.get_field_by_name("fields").unwrap();
    let mut sorted: Vec<_> = fields.as_map().unwrap().iter().collect();
    sorted.sort_by_key(|(key, _)| key.as_str().unwrap().to_owned());
    for (key, value) in sorted {
        let value = value.as_message().unwrap();
        let (_, set) = value.fields().next().unwrap();
        let text = match set {
            Value::F64(v) => v.to_bits().to_string(),
            Value::Bool(v) => v.to_string(),
            Value::String(v) => v.clone(),
            _ => "unread".into(),
        };
        writeln!(out, "{at}[{}]={text}", key.as_str().unwrap()).unwrap();
    }
}

fn crockford(bytes: &[u8]) -> String {
    let Ok(bytes) = <[u8; 16]>::try_from(bytes) else {
        return String::new();
    };
    let number = u128::from_be_bytes(bytes);
    (0..26)
        .rev()
        .map(|digit| {
            let at = (number >> (digit * 5)) & 31;
            char::from(b"0123456789ABCDEFGHJKMNPQRSTVWXYZ"[usize::try_from(at).unwrap()])
        })
        .collect()
}
