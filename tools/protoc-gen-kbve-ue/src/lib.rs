//! The content registries as Unreal C++: a USTRUCT and a wire decoder for every
//! message they reach, laid out as the KBVERegistry plugin's `Source`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use prost_reflect::{DescriptorPool, EnumDescriptor, FieldDescriptor, Kind, MessageDescriptor};
use serde::Deserialize;

/// The module holding what several databases share.
pub const CORE: &str = "KBVERegistryCore";

/// Messages written by hand in `KBVERegistryTypes.h`, or that Unreal has a type for.
const BY_HAND: &[(&str, &str)] = &[
    ("kbve.type.v1.Ulid", "FKBVERegistryUlid"),
    ("google.protobuf.Struct", "FKBVERegistryStruct"),
    ("google.protobuf.Timestamp", "FDateTime"),
];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Full name of the registry message, e.g. `kbve.spell.v1.SpellRegistry`.
    pub root: String,
    /// The Unreal module its types belong to, e.g. `KBVESpellDB`.
    pub module: String,
    /// The registry's fields to read, where the module has no use for the rest.
    #[serde(default)]
    pub only: Vec<String>,
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Every `.json` in a directory, by name.
    pub fn read_dir(dir: &Path) -> Result<Vec<Self>> {
        let mut paths = Vec::new();
        for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json") {
                paths.push(path);
            }
        }
        paths.sort();
        paths.iter().map(|path| Self::read(path)).collect()
    }
}

/// A generated file, by its path under `Source`.
pub struct File {
    pub path: PathBuf,
    pub text: String,
}

/// One database, or what they share: messages in dependency order.
pub struct Module {
    pub name: String,
    pub root: Option<MessageDescriptor>,
    pub messages: Vec<MessageDescriptor>,
    pub enums: Vec<EnumDescriptor>,
}

pub struct Plan {
    /// The shared module first.
    pub modules: Vec<Module>,
    only: BTreeMap<String, Vec<String>>,
}

pub fn by_hand(message: &MessageDescriptor) -> Option<&'static str> {
    BY_HAND
        .iter()
        .find(|(name, _)| *name == message.full_name())
        .map(|(_, cpp)| *cpp)
}

pub fn struct_name(message: &MessageDescriptor) -> String {
    by_hand(message).map_or_else(
        || {
            format!(
                "FKBVEGen{}",
                with_domain(message.package_name(), message.name())
            )
        },
        str::to_owned,
    )
}

pub fn enum_name(descriptor: &EnumDescriptor) -> String {
    format!(
        "EKBVEGen{}",
        with_domain(descriptor.package_name(), descriptor.name())
    )
}

/// `StatChange` of `kbve.npc.v1` as `NpcStatChange`: Unreal has one namespace
/// for every reflected type in the process.
fn with_domain(package: &str, name: &str) -> String {
    let domain = pascal(package.split('.').nth(1).unwrap_or_default());
    if domain == "Common" || name.starts_with(&domain) {
        name.to_owned()
    } else {
        domain + name
    }
}

pub fn member(field: &FieldDescriptor) -> String {
    pascal(field.name())
}

fn pascal(snake: &str) -> String {
    snake
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// `NpcRank` as `NPC_RANK_`, the prefix buf's lint holds its values to.
fn value_prefix(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.char_indices() {
        if i > 0 && c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out + "_"
}

fn enumerator(descriptor: &EnumDescriptor, value: &str) -> Result<String> {
    let short = value
        .strip_prefix(&value_prefix(descriptor.name()))
        .with_context(|| format!("{value} is not named for {}", descriptor.full_name()))?;
    let name = pascal(&short.to_ascii_lowercase());
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        bail!("{value} would be the C++ name {name}");
    }
    Ok(name)
}

fn scalar(field: &FieldDescriptor) -> Result<String> {
    Ok(match field.kind() {
        Kind::String => "FString".into(),
        Kind::Bool => "bool".into(),
        // Blueprint has no unsigned types.
        Kind::Int32 | Kind::Uint32 => "int32".into(),
        Kind::Int64 | Kind::Uint64 => "int64".into(),
        Kind::Float => "float".into(),
        Kind::Double => "double".into(),
        Kind::Bytes if field.is_list() => bail!(
            "{} is repeated bytes, which a UPROPERTY cannot hold",
            field.full_name()
        ),
        Kind::Bytes => "TArray<uint8>".into(),
        Kind::Enum(e) => enum_name(&e),
        Kind::Message(m) if by_hand(&m).is_none() && m.package_name() == "google.protobuf" => {
            bail!(
                "{} is a {}, which is not read",
                field.full_name(),
                m.full_name()
            )
        }
        Kind::Message(m) => struct_name(&m),
        // Read off the wire as a plain varint these would be wrong, not missing.
        kind => bail!("{} is {kind:?}, which is not read", field.full_name()),
    })
}

fn cpp_type(field: &FieldDescriptor) -> Result<String> {
    if let Some((key, value)) = map_entry(field) {
        return Ok(format!("TMap<{}, {}>", scalar(&key)?, scalar(&value)?));
    }
    let one = scalar(field)?;
    Ok(if field.is_list() {
        format!("TArray<{one}>")
    } else {
        one
    })
}

fn initial(field: &FieldDescriptor) -> &'static str {
    if field.is_list() || field.is_map() {
        return "";
    }
    match field.kind() {
        Kind::Bool => " = false",
        Kind::Float => " = 0.f",
        Kind::Double => " = 0.0",
        Kind::Int32 | Kind::Uint32 | Kind::Int64 | Kind::Uint64 => " = 0",
        _ => "",
    }
}

pub fn map_entry(field: &FieldDescriptor) -> Option<(FieldDescriptor, FieldDescriptor)> {
    let Kind::Message(entry) = field.kind() else {
        return None;
    };
    field
        .is_map()
        .then(|| (entry.map_entry_key_field(), entry.map_entry_value_field()))
}

/// What a field's own type is made of: the element of a list, the value of a map.
fn element(field: &FieldDescriptor) -> Kind {
    map_entry(field).map_or_else(|| field.kind(), |(_, value)| value.kind())
}

fn children(message: &MessageDescriptor, only: &[String]) -> Vec<MessageDescriptor> {
    read_fields(message, only)
        .filter_map(|field| match element(&field) {
            Kind::Message(m) if by_hand(&m).is_none() => Some(m),
            _ => None,
        })
        .collect()
}

fn read_fields<'a>(
    message: &'a MessageDescriptor,
    only: &'a [String],
) -> impl Iterator<Item = FieldDescriptor> + 'a {
    message
        .fields()
        .filter(move |f| only.is_empty() || only.iter().any(|name| name == f.name()))
}

/// Dependencies before dependents, so each struct is declared before use.
fn visit(
    message: &MessageDescriptor,
    only: &[String],
    path: &mut Vec<MessageDescriptor>,
    order: &mut Vec<MessageDescriptor>,
) -> Result<()> {
    if order.contains(message) {
        return Ok(());
    }
    if path.contains(message) {
        bail!(
            "{} contains itself, which a USTRUCT cannot",
            message.full_name()
        );
    }
    path.push(message.clone());
    for child in children(message, only) {
        visit(&child, &[], path, order)?;
    }
    path.pop();
    order.push(message.clone());
    Ok(())
}

impl Plan {
    pub fn new(pool: &DescriptorPool, configs: &[Config]) -> Result<Self> {
        let mut only = BTreeMap::new();
        let mut reached = Vec::new();
        for config in configs {
            let root = pool
                .get_message_by_name(&config.root)
                .with_context(|| format!("{} is not in the descriptor set", config.root))?;
            for name in &config.only {
                if root.get_field_by_name(name).is_none() {
                    bail!("{} has no field {name}", config.root);
                }
            }
            let mut order = Vec::new();
            visit(&root, &config.only, &mut Vec::new(), &mut order)?;
            only.insert(config.root.clone(), config.only.clone());
            reached.push((config, root, order));
        }

        // Another package's message, or one two databases reach, is shared, and
        // so is all it is made of.
        let mut shared: Vec<MessageDescriptor> = Vec::new();
        for (i, (_, root, order)) in reached.iter().enumerate() {
            for message in order {
                let twice = reached
                    .iter()
                    .enumerate()
                    .any(|(j, (_, _, other))| i != j && other.contains(message));
                if twice || message.package_name() != root.package_name() {
                    visit(message, &[], &mut Vec::new(), &mut shared)?;
                }
            }
        }

        let mut modules = vec![Module {
            name: CORE.into(),
            root: None,
            enums: Vec::new(),
            messages: shared.clone(),
        }];
        for (config, root, order) in reached {
            modules.push(Module {
                name: config.module.clone(),
                root: Some(root),
                enums: Vec::new(),
                messages: order.into_iter().filter(|m| !shared.contains(m)).collect(),
            });
        }

        let mut plan = Self { modules, only };
        plan.place_enums();
        plan.refuse_clashes()?;
        Ok(plan)
    }

    pub fn fields<'a>(
        &'a self,
        message: &'a MessageDescriptor,
    ) -> impl Iterator<Item = FieldDescriptor> + 'a {
        let only = self
            .only
            .get(message.full_name())
            .map_or(&[][..], Vec::as_slice);
        read_fields(message, only)
    }

    fn place_enums(&mut self) {
        let mut users: Vec<(EnumDescriptor, Vec<usize>)> = Vec::new();
        for (at, module) in self.modules.iter().enumerate() {
            for message in &module.messages {
                for field in self.fields(message) {
                    let Kind::Enum(found) = element(&field) else {
                        continue;
                    };
                    match users.iter_mut().find(|(e, _)| *e == found) {
                        Some((_, by)) if by.contains(&at) => {}
                        Some((_, by)) => by.push(at),
                        None => users.push((found, vec![at])),
                    }
                }
            }
        }
        for (found, by) in users {
            let own = by.len() == 1
                && self.modules[by[0]]
                    .root
                    .as_ref()
                    .is_some_and(|root| root.package_name() == found.package_name());
            self.modules[if own { by[0] } else { 0 }].enums.push(found);
        }
    }

    fn refuse_clashes(&self) -> Result<()> {
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for module in &self.modules {
            let messages = module
                .messages
                .iter()
                .map(|m| (struct_name(m), m.full_name().to_owned()));
            let enums = module
                .enums
                .iter()
                .map(|e| (enum_name(e), e.full_name().to_owned()));
            for (cpp, proto) in messages.chain(enums) {
                if let Some(other) = seen.insert(cpp.clone(), proto.clone()) {
                    bail!("{other} and {proto} would both be {cpp}");
                }
            }
        }
        Ok(())
    }

    pub fn files(&self) -> Result<Vec<File>> {
        let mut files = Vec::new();
        for module in &self.modules {
            files.extend(self.module_files(module)?);
        }
        Ok(files)
    }

    fn module_files(&self, module: &Module) -> Result<[File; 3]> {
        let name = &module.name;
        let api = format!("{}_API", name.to_uppercase());
        let category = format!("KBVE|{}", name.strip_prefix("KBVE").unwrap_or(name));
        let source = module.root.as_ref().map_or_else(
            || "the messages several registries share".to_owned(),
            |root| root.parent_file().name().to_owned(),
        );
        let banner =
            format!("// AUTO-GENERATED by protoc-gen-kbve-ue from {source} -- DO NOT EDIT\n\n");

        let mut types = format!("#pragma once\n\n{banner}#include \"CoreMinimal.h\"\n");
        if module.root.is_some() {
            writeln!(types, "#include \"Generated/{CORE}ProtoTypes.h\"")?;
        }
        write!(
            types,
            "#include \"KBVERegistryTypes.h\"\n#include \"{name}ProtoTypes.generated.h\"\n"
        )?;
        for found in &module.enums {
            write!(
                types,
                "\nUENUM(BlueprintType)\nenum class {} : uint8\n{{\n",
                enum_name(found)
            )?;
            for value in found.values() {
                let number = u8::try_from(value.number()).with_context(|| {
                    format!("{} does not fit a Blueprint enum", value.full_name())
                })?;
                writeln!(types, "\t{} = {number},", enumerator(found, value.name())?)?;
            }
            types.push_str("};\n");
        }

        let mut declare = format!("#pragma once\n\n{banner}#include \"KBVERegistryWire.h\"\n");
        if module.root.is_some() {
            writeln!(declare, "#include \"Generated/{CORE}Decode.h\"")?;
        }
        writeln!(declare, "#include \"Generated/{name}ProtoTypes.h\"\n")?;
        let mut define = format!("{banner}#include \"Generated/{name}Decode.h\"\n");

        // A database's decoders stay inside its module; the shared ones are linked.
        let export = if module.root.is_some() {
            String::new()
        } else {
            format!("{api} ")
        };
        for message in &module.messages {
            let cpp = struct_name(message);
            let signature = format!("void KBVEDecode(FKBVEWireReader& In, {cpp}& Out)");
            writeln!(declare, "{export}{signature};")?;
            write!(
                types,
                "\nUSTRUCT(BlueprintType)\nstruct {api} {cpp}\n{{\n\tGENERATED_BODY()\n"
            )?;
            write!(
                define,
                "\n{signature}\n{{\n\twhile (In.Next())\n\t{{\n\t\tswitch (In.Field())\n\t\t{{\n"
            )?;
            for field in self.fields(message) {
                let member = member(&field);
                let start = match field.kind() {
                    Kind::Enum(e) if !field.is_list() => {
                        let zero = e.default_value();
                        format!(" = {}::{}", enum_name(&e), enumerator(&e, zero.name())?)
                    }
                    _ => initial(&field).to_owned(),
                };
                write!(
                    types,
                    "\n\tUPROPERTY(EditAnywhere, BlueprintReadWrite, Category = \"{category}\")\n\t{} {member}{start};\n",
                    cpp_type(&field)?,
                )?;
                let read = if field.is_map() {
                    "ReadMap"
                } else if field.is_list() {
                    "ReadAdd"
                } else {
                    "Read"
                };
                write!(
                    define,
                    "\t\tcase {}: In.{read}(Out.{member});",
                    field.number()
                )?;
                if field.supports_presence() {
                    write!(
                        types,
                        "\n\tUPROPERTY(EditAnywhere, BlueprintReadWrite, Category = \"{category}\")\n\tbool bHas{member} = false;\n",
                    )?;
                    write!(define, " Out.bHas{member} = true;")?;
                }
                define.push_str(" break;\n");
            }
            types.push_str("};\n");
            define.push_str("\t\tdefault: In.Skip(); break;\n\t\t}\n\t}\n}\n");
        }

        let decoders = if module.root.is_some() {
            "Private"
        } else {
            "Public"
        };
        let at = |side: &str, file: String| Path::new(name).join(side).join("Generated").join(file);
        Ok([
            File {
                path: at("Public", format!("{name}ProtoTypes.h")),
                text: types,
            },
            File {
                path: at(decoders, format!("{name}Decode.h")),
                text: declare,
            },
            File {
                path: at("Private", format!("{name}Decode.cpp")),
                text: define,
            },
        ])
    }
}
