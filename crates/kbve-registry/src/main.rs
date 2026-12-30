//! Turns the content tables into the registries, and writes them down.
//!
//! Run by `moon run kbve-registry:generate`, which passes the workspace
//! root. What it writes is committed -- see the note on
//! [`kbve_registry::SPELLDB`] -- so this is a build step a human runs after
//! editing a row, not one cargo runs on their behalf.
//!
//! # Checking rather than writing
//!
//! With `--check` it writes nothing and fails if what the tables say today
//! differs from what is in the tree. That is the form CI wants: a row edited
//! without a regeneration is a registry that no longer matches its source,
//! and the failure should land on the change that caused it rather than on
//! whoever next runs the generator.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use prost::Message;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let checking = args.iter().any(|arg| arg == "--check");
    let root = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let asked = |name: &str| args.iter().any(|arg| arg == name);
    let said = if asked("--due") {
        due(&root, &args)
    } else if asked("--recoloured") {
        kbve_registry::itemdb::read(&root.join("docs/itemdb"))
            .map(|items| kbve_registry::itemdb::recoloured(&items))
            .map_err(Into::into)
    } else {
        run(&root, checking)
    };
    match said {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("registry-gen: {why}");
            ExitCode::FAILURE
        }
    }
}

/// The item rows owed a going over: with `--tag=`, only those so tagged, and with `--before=`, those last gone over by then.
fn due(root: &Path, args: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    let given = |name: &str| args.iter().find_map(|arg| arg.strip_prefix(name));
    let before = given("--before=").unwrap_or(kbve_registry::review::NEVER);
    if !kbve_registry::review::is_day(before) {
        return Err(format!("{before} is not a day as 2026-12-24 is").into());
    }
    let items = kbve_registry::itemdb::read(&root.join("docs/itemdb"))?;
    Ok(kbve_registry::review::list(
        &items,
        root,
        given("--tag="),
        before,
    ))
}

/// Reads the tables and either writes the registries or checks them.
fn run(root: &Path, checking: bool) -> Result<String, Box<dyn std::error::Error>> {
    kbve_registry::sole::check(&root.join("docs"))?;
    let spells = kbve_registry::spelldb::read(&root.join("docs/spelldb"))?;
    let callings = kbve_registry::callingdb::read(&root.join("docs/callingdb"))?;
    let statuses = kbve_registry::statusdb::read(&root.join("docs/statusdb"))?;
    let battles = kbve_registry::battledb::read(&root.join("docs/battledb"))?;
    let rules = kbve_registry::ruledb::read(&root.join("docs/ruledb"))?;
    let grounds = kbve_registry::grounddb::read(&root.join("docs/grounddb"))?;
    let habitats = kbve_registry::habitatdb::read(&root.join("docs/habitatdb"))?;
    let dialogues = kbve_registry::dialoguedb::read(&root.join("docs/dialoguedb"))?;
    let professions = kbve_registry::professiondb::read(&root.join("docs/professiondb"))?;
    let npcs = kbve_registry::npcdb::read(&root.join("docs/npcdb"))?;
    let items = kbve_registry::itemdb::read(&root.join("docs/itemdb"))?;
    let rigs = kbve_registry::bonedb::read(&root.join("docs/bonedb"))?;
    let quests = kbve_registry::questdb::read(&root.join("docs/questdb"))?;
    let vehicles = kbve_registry::vehicledb::read(&root.join("docs/vehicledb"))?;
    kbve_registry::bonedb::check(&rigs)?;
    kbve_registry::vehicledb::check(&vehicles, &items)?;
    let english: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        root.join(kbve_registry::RAREICON_ENGLISH),
    )?)?;
    kbve_registry::relic::check(&items, &root.join(kbve_registry::ICON_CATALOG), &english)?;
    let mut map = kbve_registry::mapdb::read(&root.join("docs/mapdb"))?;
    kbve_registry::place::lay_tails(&items, &mut map)?;
    kbve_registry::place::check_facilities(&items, &professions)?;
    kbve_registry::callingdb::check(&callings, &npcs, &spells, &map)?;
    kbve_registry::statusdb::check(&statuses)?;
    kbve_registry::battledb::check(&battles)?;
    kbve_registry::grounddb::check(&grounds)?;
    kbve_registry::habitatdb::check(&habitats, &grounds)?;
    kbve_registry::npcdb::check_loot(&npcs, &items)?;
    let english = kbve_registry::translations::english(&dialogues, &npcs, &items)?;
    let overlay = kbve_registry::translations::read(&root.join("docs"), &english)?;
    let data = root.join("crates/kbve-registry/data");
    std::fs::create_dir_all(data.join("i18n"))?;
    let mut said = vec![
        settle(
            &data.join("spelldb.binpb"),
            &spells.encode_to_vec(),
            "docs/spelldb",
            format!("{} spells", spells.spells.len()),
            checking,
        )?,
        settle(
            &data.join("callingdb.binpb"),
            &callings.encode_to_vec(),
            "docs/callingdb",
            format!("{} callings", callings.callings.len()),
            checking,
        )?,
        settle(
            &data.join("statusdb.binpb"),
            &statuses.encode_to_vec(),
            "docs/statusdb",
            format!("{} statuses", statuses.statuses.len()),
            checking,
        )?,
        settle(
            &data.join("battledb.binpb"),
            &battles.encode_to_vec(),
            "docs/battledb",
            format!("{} stances", battles.stances.len()),
            checking,
        )?,
        settle(
            &data.join("ruledb.binpb"),
            &rules.encode_to_vec(),
            "docs/ruledb",
            format!("{} rules", rules.rules.len()),
            checking,
        )?,
        settle(
            &data.join("grounddb.binpb"),
            &grounds.encode_to_vec(),
            "docs/grounddb",
            format!("{} grounds", grounds.grounds.len()),
            checking,
        )?,
        settle(
            &data.join("habitatdb.binpb"),
            &habitats.encode_to_vec(),
            "docs/habitatdb",
            format!("{} habitats", habitats.habitats.len()),
            checking,
        )?,
        settle(
            &data.join("dialoguedb.binpb"),
            &dialogues.encode_to_vec(),
            "docs/dialoguedb",
            format!("{} conversations", dialogues.graphs.len()),
            checking,
        )?,
        settle(
            &data.join("professiondb.binpb"),
            &professions.encode_to_vec(),
            "docs/professiondb",
            format!("{} professions", professions.professions.len()),
            checking,
        )?,
        settle(
            &data.join("npcdb.binpb"),
            &npcs.encode_to_vec(),
            "docs/npcdb",
            format!("{} creatures", npcs.npcs.len()),
            checking,
        )?,
        settle(
            &data.join("itemdb.binpb"),
            &items.encode_to_vec(),
            "docs/itemdb",
            format!("{} items", items.items.len()),
            checking,
        )?,
        settle(
            &data.join("bonedb.binpb"),
            &rigs.encode_to_vec(),
            "docs/bonedb",
            format!("{} rigs", rigs.rigs.len()),
            checking,
        )?,
        settle(
            &data.join("questdb.binpb"),
            &quests.encode_to_vec(),
            "docs/questdb",
            format!("{} quests", quests.quests.len()),
            checking,
        )?,
        settle(
            &data.join("vehicledb.binpb"),
            &vehicles.encode_to_vec(),
            "docs/vehicledb",
            format!("{} vehicles", vehicles.vehicles.len()),
            checking,
        )?,
        settle(
            &data.join("mapdb.binpb"),
            &map.encode_to_vec(),
            "docs/mapdb",
            format!("{} world objects", map.object_defs.len()),
            checking,
        )?,
        settle(
            &root.join("crates/kbve-registry/src/item.rs"),
            kbve_registry::itemdb::constants(&items)?.as_bytes(),
            "docs/itemdb",
            format!("{} item keys", items.items.len()),
            checking,
        )?,
    ];
    for (locale, lines) in &overlay {
        said.push(settle(
            &data.join(format!("i18n/{locale}.json")),
            kbve_registry::translations::json(lines).as_bytes(),
            "the rows' i18n blocks",
            format!("{} {locale} lines", lines.len()),
            checking,
        )?);
    }
    Ok(said.join("\n"))
}

/// Writes one registry, or checks it is what is already there.
fn settle(
    out: &Path,
    bytes: &[u8],
    table: &str,
    what: String,
    checking: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    let there = std::fs::read(out).unwrap_or_default();
    if checking {
        if there != bytes {
            return Err(format!(
                "{} is behind {table} -- run `moon run kbve-registry:generate`",
                out.display()
            )
            .into());
        }
        return Ok(format!("{what}, up to date"));
    }

    // Written only when it changed, so a generation that produced the same
    // bytes does not touch the file and set every downstream crate
    // rebuilding.
    if there == bytes {
        return Ok(format!("{what}, unchanged"));
    }
    std::fs::write(out, bytes)?;
    Ok(format!(
        "{what} -> {} ({} bytes)",
        out.display(),
        bytes.len()
    ))
}
