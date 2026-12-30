//! `docs/npcdb` as an `NpcRegistry`.
//!
//! The same rules as [`crate::spelldb`]: one row per file, in ref order, and a
//! row missing what a creature needs to exist fails the generation. What it
//! needs is who it is -- ref, id, name, level -- and the codified fields a
//! game sorts it by: type flags, rarity, personality, rank and family.
//!
//! # What is read
//!
//! Identity, the sheet, abilities, behaviour traits, faction and tags: what a
//! running game spawns a body from and decides what it does with. And its
//! sprites, which RareIcon draws every creature it spawns from, so that which
//! cell is a slime's east is the row's to say. And its flavour text, which a
//! RareIcon villager says when spoken to. And its spawn rules, whose zone a
//! RareIcon guardian is posted by. And its loot, what RareIcon pays out of a
//! body it kills. Dialogue and phase rules are left for the consumer that
//! first needs them, rather than read here into a shape nobody has checked
//! against a game.

use kbve_proto::kbve::common::v1::{Element, EquipSlot, Rarity};
use kbve_proto::kbve::npc::v1::{
    BehaviorTraits, CreatureFamily, DailyRoutine, EquipmentEntry, EquipmentLoadout, FactionInfo,
    FlavorPool, LootEntry, LootTable, MovementType, Npc, NpcAbility, NpcClip, NpcRank, NpcRegistry,
    NpcSprite, NpcStats, Personality, Relation, RoutineStop, ScreenFacing, SpawnRule, SpriteAnim,
    SpriteFacingCell, SpritePlay, SummoningRitual,
};

use crate::front::Front;
use crate::professiondb::list;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/npcdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<NpcRegistry, Fault> {
    let mut npcs = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let mut npc = read_row(&name, &row)?;
        let nested = Front::nested(&text);
        npc.sprites = sprites(&name, &nested)?;
        npc.routine = routine(&name, &nested)?;
        npc.flavor_text = flavor(&name, &nested)?;
        npc.equipment = equipment(&name, &nested)?;
        npc.loot = loot(&name, &nested)?;
        npc.abilities = abilities(&name, &nested)?;
        let (npc, reading) = reflect::whole("kbve.npc.v1.Npc", npc, &nested)?;
        reading.check(&name)?;
        offered(&npc, &table.join("../../apps"))?;
        somebody(&npc)?;
        housed(&npc, &table.join("../mapdb"))?;
        npcs.push(npc);
    }
    npcs.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    kin(&npcs)?;
    Ok(NpcRegistry {
        meta: Some(meta("docs/npcdb")),
        npcs,
    })
}

/// Refuses a row naming a game with no project under `apps`. A row naming
/// none is common stock.
fn offered(npc: &Npc, apps: &std::path::Path) -> Result<(), Fault> {
    match npc.games.iter().find(|game| !apps.join(game).is_dir()) {
        Some(game) => Err(Fault::Malformed(
            npc.r#ref.clone(),
            "games".into(),
            format!("no apps/{game} project"),
        )),
        None => Ok(()),
    }
}

/// Refuses a row tagged `character`, one particular person, whose ref is
/// not their given and family name: `marlow-fordham` for Marlow Fordham.
fn somebody(npc: &Npc) -> Result<(), Fault> {
    if !npc.tags.iter().any(|tag| tag == "character") {
        return Ok(());
    }
    let words: Vec<String> = npc
        .name
        .split_whitespace()
        .map(|word| {
            word.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .collect();
    match words.len() >= 2 && npc.r#ref == words.join("-") {
        true => Ok(()),
        false => Err(Fault::Malformed(
            npc.r#ref.clone(),
            "ref".into(),
            format!(
                "a character's ref is their full name, kebab-cased, not for {:?}",
                npc.name
            ),
        )),
    }
}

/// Refuses a person whose name is not their given and family name, or who
/// lives in a settlement mapdb has no row for.
fn housed(npc: &Npc, mapdb: &std::path::Path) -> Result<(), Fault> {
    let Some(person) = &npc.person else {
        return Ok(());
    };
    let full = match &person.family {
        Some(family) => format!("{} {family}", person.given),
        None => person.given.clone(),
    };
    let malformed =
        |field: &str, why: String| Err(Fault::Malformed(npc.r#ref.clone(), field.into(), why));
    if npc.name != full {
        return malformed("name", format!("a person is called {full:?}"));
    }
    match &person.home_ref {
        Some(home) if !mapdb.join(format!("{home}.mdx")).is_file() => {
            malformed("person.home_ref", format!("no mapdb row {home}"))
        }
        _ => Ok(()),
    }
}

/// What `relation` is from the other side: a parent's child, a mentor's
/// apprentice, and the rest the same both ways.
fn inverse(relation: Relation) -> Relation {
    match relation {
        Relation::Parent => Relation::Child,
        Relation::Child => Relation::Parent,
        Relation::Mentor => Relation::Apprentice,
        Relation::Apprentice => Relation::Mentor,
        same => same,
    }
}

/// Refuses a tie to a row there is not, to oneself, or written on one side
/// only or not as the other side's inverse.
fn kin(npcs: &[Npc]) -> Result<(), Fault> {
    let person = |r#ref: &str| {
        npcs.iter()
            .find(|npc| npc.r#ref == r#ref)
            .and_then(|npc| npc.person.as_ref())
    };
    for npc in npcs {
        for tie in npc.person.iter().flat_map(|person| &person.kinship) {
            let relation = tie.relation();
            let back = person(&tie.r#ref)
                .and_then(|other| other.kinship.iter().find(|back| back.r#ref == npc.r#ref));
            let why = if tie.r#ref == npc.r#ref {
                "kin to itself".to_string()
            } else if person(&tie.r#ref).is_none() {
                format!("no person row {}", tie.r#ref)
            } else if relation == Relation::Unspecified {
                format!("no relation to {}", tie.r#ref)
            } else if back.is_none_or(|back| back.relation() != inverse(relation)) {
                format!("{} does not write {:?} back", tie.r#ref, inverse(relation))
            } else {
                continue;
            };
            return Err(Fault::Malformed(
                npc.r#ref.clone(),
                "person.kinship".into(),
                why,
            ));
        }
    }
    Ok(())
}

/// One row as a creature.
pub fn read_row(name: &str, row: &Front) -> Result<Npc, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let number = |key: &str| -> Result<i64, Fault> {
        row.int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    Ok(Npc {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        title: row.get("title").map(str::to_string),
        description: row.get("description").map(str::to_string),
        lore: row.get("lore").map(str::to_string),
        type_flags: number("type_flags")? as i32,
        rarity: coded!(Rarity, "RARITY", name, "rarity", &want("rarity")?)?,
        personality: coded!(
            Personality,
            "PERSONALITY",
            name,
            "personality",
            &want("personality")?
        )?,
        element: row
            .get("element")
            .map(|said| coded!(Element, "ELEMENT", name, "element", said))
            .transpose()?,
        tags: list(row, "tags"),
        img: row.get("img").map(str::to_string),
        level: number("level")? as i32,
        level_min: row.int("level_min").map(|n| n as i32),
        level_max: row.int("level_max").map(|n| n as i32),
        stats: row
            .keys()
            .any(|key| key.starts_with("stats."))
            .then(|| stats(row)),
        drafted: row.flag("drafted"),
        rank: coded!(NpcRank, "NPC_RANK", name, "rank", &want("rank")?)?,
        family: coded!(
            CreatureFamily,
            "CREATURE_FAMILY",
            name,
            "family",
            &want("family")?
        )?,
        scale: row.float("scale").map(|n| n as f32),
        animation_set: row.get("animation_set").map(str::to_string),
        status_immunities: list(row, "status_immunities"),
        behavior: behavior(name, row)?,
        faction: row.get("faction.faction_id").map(|id| FactionInfo {
            faction_id: id.to_string(),
            faction_rank: row.int("faction.faction_rank").map(|n| n as i32),
            hostile_factions: list(row, "faction.hostile_factions"),
            friendly_factions: list(row, "faction.friendly_factions"),
        }),
        spawn_rules: spawn_rules(row),
        kin: row.get("kin").map(str::to_string),
        calling: row.get("calling").map(str::to_string),
        role: row.get("role").map(str::to_string),
        ritual: ritual(row),
        ..Default::default()
    })
}

/// What a row is wearing, read from a [`Front::nested`] reading. Item refs are
/// not checked against `docs/itemdb`: several rows dress in things only their
/// own game has.
pub fn equipment(name: &str, row: &Front) -> Result<Option<EquipmentLoadout>, Fault> {
    let mut equipped = Vec::new();
    for at in 0.. {
        let key = |field: &str| format!("equipment.equipped.{at}.{field}");
        let Some(item_ref) = row.get(&key("item_ref")) else {
            break;
        };
        let slot = row
            .get(&key("slot"))
            .ok_or_else(|| Fault::Missing(name.to_string(), key("slot")))?;
        equipped.push(EquipmentEntry {
            slot: coded!(EquipSlot, "EQUIP_SLOT", name, key("slot"), slot)?,
            item_ref: item_ref.to_string(),
            ..Default::default()
        });
    }
    Ok((!equipped.is_empty()).then_some(EquipmentLoadout { equipped }))
}

/// What a row drops, read from a [`Front::nested`] reading: each entry an
/// item ref, how many and how likely, and the table's coin and caps. Item refs
/// are not checked, as [`equipment`]'s are not.
pub fn loot(name: &str, row: &Front) -> Result<Option<LootTable>, Fault> {
    let mut entries = Vec::new();
    for at in 0.. {
        let key = |field: &str| format!("loot.entries.{at}.{field}");
        let Some(item_ref) = row.get(&key("item_ref")) else {
            break;
        };
        let rate = row
            .float(&key("drop_rate"))
            .ok_or_else(|| Fault::Missing(name.to_string(), key("drop_rate")))?;
        let least = row.int(&key("min_quantity")).unwrap_or(1) as i32;
        entries.push(LootEntry {
            item_ref: item_ref.to_string(),
            item_name: row.get(&key("item_name")).map(str::to_string),
            min_quantity: least,
            max_quantity: row
                .int(&key("max_quantity"))
                .map_or(least, |most| most as i32),
            drop_rate: rate as f32,
            level_requirement: row.int(&key("level_requirement")).map(|level| level as i32),
        });
    }
    let int = |field: &str| row.int(&format!("loot.{field}")).map(|n| n as i32);
    let table = LootTable {
        entries,
        guaranteed_drops: int("guaranteed_drops"),
        max_drops: int("max_drops"),
        gold_min: int("gold_min"),
        gold_max: int("gold_max"),
        xp_reward: int("xp_reward"),
    };
    let empty = table.entries.is_empty() && table.gold_max.is_none() && table.xp_reward.is_none();
    Ok((!empty).then_some(table))
}

/// Every loot entry names an itemdb row by its ref: one that names none would
/// be passed over by the game that pays it, without a word.
pub fn check_loot(
    npcs: &NpcRegistry,
    items: &kbve_proto::kbve::item::v1::ItemRegistry,
) -> Result<(), Fault> {
    let known: std::collections::HashSet<&str> =
        items.items.iter().map(|item| item.r#ref.as_str()).collect();
    for npc in &npcs.npcs {
        let Some(loot) = &npc.loot else { continue };
        for (at, entry) in loot.entries.iter().enumerate() {
            if !known.contains(entry.item_ref.as_str()) {
                return Err(Fault::Malformed(
                    npc.r#ref.clone(),
                    format!("loot.entries.{at}.item_ref"),
                    format!(
                        "names '{}', which docs/itemdb has no row for",
                        entry.item_ref
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn spawn_rules(row: &Front) -> Vec<SpawnRule> {
    let mut found = Vec::new();
    for at in 0.. {
        let key = |field: &str| format!("spawn_rules.{at}.{field}");
        let int = |field: &str| row.int(&key(field)).map(|n| n as i32);
        let zone = row.get(&key("zone")).map(str::to_string);
        let weight = row.float(&key("spawn_weight"));
        if zone.is_none() && weight.is_none() {
            break;
        }
        found.push(SpawnRule {
            zone,
            floor_min: int("floor_min"),
            floor_max: int("floor_max"),
            spawn_weight: weight.unwrap_or(1.0) as f32,
            max_active: int("max_active"),
            level_min: int("level_min"),
            level_max: int("level_max"),
            respawn_time_secs: int("respawn_time_secs"),
            respawn_variance: int("respawn_variance"),
            despawn_time_secs: int("despawn_time_secs"),
        });
    }
    found
}

fn stats(row: &Front) -> NpcStats {
    let int = |key: &str| row.int(&format!("stats.{key}")).map(|n| n as i32);
    let float = |key: &str| row.float(&format!("stats.{key}")).map(|n| n as f32);
    NpcStats {
        hp: int("hp").unwrap_or(0),
        max_hp: int("max_hp").unwrap_or(0),
        attack: int("attack").unwrap_or(0),
        defense: int("defense").unwrap_or(0),
        speed: int("speed").unwrap_or(0),
        mp: int("mp"),
        max_mp: int("max_mp"),
        ep: int("ep"),
        max_ep: int("max_ep"),
        armor: int("armor"),
        intelligence: int("intelligence"),
        strength: int("strength"),
        agility: int("agility"),
        hp_regen: float("hp_regen"),
        mp_regen: float("mp_regen"),
        ep_regen: float("ep_regen"),
        special_attack: int("special_attack"),
        special_defense: int("special_defense"),
        accuracy: int("accuracy"),
        evasion: int("evasion"),
        crit_rate: int("crit_rate"),
        crit_damage: float("crit_damage"),
        move_speed: float("move_speed"),
        max_hunger: int("max_hunger"),
        max_fatigue: int("max_fatigue"),
        will: int("will"),
        hunger_per_sec: float("hunger_per_sec"),
        fatigue_per_sec: float("fatigue_per_sec"),
        rage: int("rage"),
        max_rage: int("max_rage"),
        rage_decay: float("rage_decay"),
        charisma: int("charisma"),
    }
}

fn abilities(name: &str, row: &Front) -> Result<Vec<NpcAbility>, Fault> {
    let mut found = Vec::new();
    for at in 0.. {
        let key = |field: &str| format!("abilities.{at}.{field}");
        let Some(id) = row.get(&key("id")) else {
            break;
        };
        let int = |field: &str| row.int(&key(field)).map(|n| n as i32);
        let float = |field: &str| row.float(&key(field)).map(|n| n as f32);
        found.push(NpcAbility {
            id: id.to_string(),
            name: row
                .get(&key("name"))
                .map(str::to_string)
                .ok_or_else(|| Fault::Missing(name.to_string(), key("name")))?,
            description: row.get(&key("description")).map(str::to_string),
            element: row
                .get(&key("element"))
                .map(|said| coded!(Element, "ELEMENT", name, key("element"), said))
                .transpose()?,
            damage: int("damage"),
            mp_cost: int("mp_cost"),
            ep_cost: int("ep_cost"),
            cooldown_turns: int("cooldown_turns"),
            hit_chance: float("hit_chance"),
            is_aoe: row.flag(&key("is_aoe")),
            heal_amount: int("heal_amount"),
            status_effect: row.get(&key("status_effect")).map(str::to_string),
            weight: float("weight"),
            power: int("power"),
            status_chance: float("status_chance"),
            status_power: int("status_power"),
            ..Default::default()
        });
    }
    Ok(found)
}

fn behavior(name: &str, row: &Front) -> Result<Option<BehaviorTraits>, Fault> {
    if !row.keys().any(|key| key.starts_with("behavior.")) {
        return Ok(None);
    }
    let float = |field: &str| row.float(&format!("behavior.{field}")).map(|n| n as f32);
    let flag = |field: &str| row.flag(&format!("behavior.{field}"));
    Ok(Some(BehaviorTraits {
        first_strike: flag("first_strike"),
        enrage_threshold: float("enrage_threshold"),
        enrage_multiplier: float("enrage_multiplier"),
        can_flee: flag("can_flee"),
        can_charge: flag("can_charge"),
        is_tethered: flag("is_tethered"),
        aggro_range: float("aggro_range"),
        leash_distance: float("leash_distance"),
        call_for_help_radius: float("call_for_help_radius"),
        wander_radius: float("wander_radius"),
        movement_type: row
            .get("behavior.movement_type")
            .map(|said| {
                coded!(
                    MovementType,
                    "MOVEMENT_TYPE",
                    name,
                    "behavior.movement_type",
                    said
                )
            })
            .transpose()?
            .unwrap_or_default(),
        patrol_path_ref: row.get("behavior.patrol_path_ref").map(str::to_string),
        reach: float("reach"),
        attack_every: float("attack_every"),
        chase_speed: float("chase_speed"),
        riled_for: float("riled_for"),
    }))
}

/// A row's art, one sprite per form, read from a [`Front::nested`] reading.
///
/// Strict where the rest of a row is lenient: a number that does not parse
/// here is a cell drawn from the wrong place, with nothing on screen to say
/// which field was wrong.
pub fn sprites(name: &str, row: &Front) -> Result<Vec<NpcSprite>, Fault> {
    let mut found: Vec<NpcSprite> = Vec::new();
    for at in 0.. {
        let base = format!("sprites.{at}");
        if !row.keys().any(|key| key.starts_with(&format!("{base}."))) {
            break;
        }
        let sprite = sprite(name, row, &base)?;
        if found.iter().any(|other| other.form == sprite.form) {
            return Err(Fault::Malformed(
                name.to_string(),
                format!("{base}.form"),
                "is a form the row already has".to_string(),
            ));
        }
        found.push(sprite);
    }
    Ok(found)
}

/// A row's day, read from a [`Front::nested`] reading: each stop the hour it
/// is set off for and what for.
///
/// Strict for the reason sprites are: a stop past midnight or before the one
/// above it is somebody at the wrong place all day, and nothing on screen says
/// which row put them there.
pub fn routine(name: &str, row: &Front) -> Result<Option<DailyRoutine>, Fault> {
    let mut stops: Vec<RoutineStop> = Vec::new();
    for at in 0.. {
        let base = format!("routine.stops.{at}");
        if !row.keys().any(|key| key.starts_with(&format!("{base}."))) {
            break;
        }
        let key = |field: &str| format!("{base}.{field}");
        let hour = real(name, row, &key("hour"))?
            .ok_or_else(|| Fault::Missing(name.to_string(), key("hour")))?;
        if hour >= 24.0 {
            return Err(Fault::Malformed(
                name.to_string(),
                key("hour"),
                format!("is {hour}, past the end of the day"),
            ));
        }
        if stops.last().is_some_and(|last| last.hour >= hour) {
            return Err(Fault::Malformed(
                name.to_string(),
                key("hour"),
                format!("is {hour}, not after the stop before it"),
            ));
        }
        stops.push(RoutineStop {
            hour,
            offset_x: signed(name, row, &key("offset_x"))?.unwrap_or(0.0),
            offset_z: signed(name, row, &key("offset_z"))?.unwrap_or(0.0),
            task: row.get(&key("task")).map(str::to_string),
            yield_item: row.get(&key("yield_item")).map(str::to_string),
            yield_minutes: real(name, row, &key("yield_minutes"))?,
        });
    }
    if stops.is_empty() {
        return Ok(None);
    }
    let days = |key: &str| Ok::<_, Fault>(whole(name, row, key)?.map(|n| n as u32));
    let (days_on, days_off) = (days("routine.days_on")?, days("routine.days_off")?);
    if days_off.is_some_and(|off| off > 0) && !days_on.is_some_and(|on| on > 0) {
        return Err(Fault::Malformed(
            name.to_string(),
            "routine.days_off".to_string(),
            "has days off with none on".to_string(),
        ));
    }
    Ok(Some(DailyRoutine {
        stops,
        walk_speed: real(name, row, "routine.walk_speed")?,
        days_on,
        days_off,
    }))
}

/// A row's lines, each pool under the situation it is said in.
///
/// A pool with no trigger is never said and one with no lines says nothing,
/// so either fails rather than baking a pool no situation can reach.
pub fn flavor(name: &str, row: &Front) -> Result<Vec<FlavorPool>, Fault> {
    let mut pools = Vec::new();
    for at in 0.. {
        let base = format!("flavor_text.{at}");
        if !row.keys().any(|key| key.starts_with(&format!("{base}."))) {
            break;
        }
        let key = |field: &str| format!("{base}.{field}");
        let trigger = row
            .get(&key("trigger"))
            .ok_or_else(|| Fault::Missing(name.to_string(), key("trigger")))?;
        let messages: Vec<String> = (0..)
            .map_while(|line| row.get(&key(&format!("messages.{line}"))))
            .map(str::to_string)
            .collect();
        if messages.is_empty() {
            return Err(Fault::Missing(name.to_string(), key("messages")));
        }
        pools.push(FlavorPool {
            trigger: trigger.to_string(),
            messages,
            condition: row.get(&key("condition")).map(str::to_string),
        });
    }
    Ok(pools)
}

/// Whether every facing of a clip's own is a sheet of its own, which stands
/// in for a sheet of the clip's.
fn sheet_a_facing(clip: &NpcClip) -> bool {
    !clip.facings.is_empty() && clip.facings.iter().all(|cell| cell.file.is_some())
}

fn sprite(name: &str, row: &Front, base: &str) -> Result<NpcSprite, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let file = row.get(&key("file")).map(str::to_string);
    let facings = facings(name, row, &key("facings"))?;
    let mut clips: Vec<NpcClip> = Vec::new();
    for at in 0.. {
        let base = key(&format!("clips.{at}"));
        if !row.keys().any(|key| key.starts_with(&format!("{base}."))) {
            break;
        }
        let clip = clip(name, row, &base)?;
        if clip.file.is_none() && file.is_none() && !sheet_a_facing(&clip) {
            return Err(Fault::Missing(name.to_string(), format!("{base}.file")));
        }
        if clip.facings.is_empty() && facings.is_empty() {
            return Err(Fault::Missing(name.to_string(), format!("{base}.facings")));
        }
        if clips.iter().any(|other| other.motion == clip.motion) {
            return Err(Fault::Malformed(
                name.to_string(),
                format!("{base}.motion"),
                "is a motion the sprite already has".to_string(),
            ));
        }
        clips.push(clip);
    }
    if clips.is_empty() {
        return Err(Fault::Missing(name.to_string(), key("clips")));
    }
    let rows = whole(name, row, &key("rows"))?;
    if rows.is_none()
        && clips
            .iter()
            .any(|clip| clip.file.is_none() && !sheet_a_facing(clip))
    {
        return Err(Fault::Missing(name.to_string(), key("rows")));
    }
    Ok(NpcSprite {
        form: row.get(&key("form")).map(str::to_string),
        folder: row
            .get(&key("folder"))
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key("folder")))?,
        file,
        frame_width: counted(name, row, &key("frame_width"))?,
        frame_height: counted(name, row, &key("frame_height"))?,
        columns: counted(name, row, &key("columns"))?,
        rows,
        ground_row: real(name, row, &key("ground_row"))?
            .ok_or_else(|| Fault::Missing(name.to_string(), key("ground_row")))?,
        origin_column: whole(name, row, &key("origin_column"))?,
        origin_row: whole(name, row, &key("origin_row"))?,
        facings,
        clips,
    })
}

fn clip(name: &str, row: &Front, base: &str) -> Result<NpcClip, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let frames = counted(name, row, &key("frames"))?;
    let lands = whole(name, row, &key("lands"))?;
    if lands.is_some_and(|lands| lands >= frames) {
        return Err(Fault::Malformed(
            name.to_string(),
            key("lands"),
            format!("is past the last of {frames} frames"),
        ));
    }
    let hold_secs = real(name, row, &key("hold_secs"))?
        .filter(|hold| *hold > 0.0)
        .ok_or_else(|| Fault::Missing(name.to_string(), key("hold_secs")))?;
    Ok(NpcClip {
        motion: named(name, row, &key("motion"), |said| {
            SpriteAnim::from_str_name(&format!("SPRITE_ANIM_{said}")).map(|it| it as i32)
        })?,
        file: row.get(&key("file")).map(str::to_string),
        row: whole(name, row, &key("row"))?,
        column: whole(name, row, &key("column"))?,
        frames,
        hold_secs,
        play: named(name, row, &key("play"), |said| {
            SpritePlay::from_str_name(&format!("SPRITE_PLAY_{said}")).map(|it| it as i32)
        })?,
        facings: facings(name, row, &key("facings"))?,
        lands,
        frame_width: whole(name, row, &key("frame_width"))?,
        frame_height: whole(name, row, &key("frame_height"))?,
        ground_row: real(name, row, &key("ground_row"))?,
        foot_column: real(name, row, &key("foot_column"))?,
    })
}

/// One list of facings, with each borrowed facing given the row it borrows.
fn facings(name: &str, row: &Front, base: &str) -> Result<Vec<SpriteFacingCell>, Fault> {
    let compass = |key: &str| {
        named(name, row, key, |said| {
            ScreenFacing::from_str_name(&format!("SCREEN_FACING_{said}")).map(|it| it as i32)
        })
    };
    let mut cells: Vec<SpriteFacingCell> = Vec::new();
    for at in 0.. {
        let key = |field: &str| format!("{base}.{at}.{field}");
        if row.get(&key("facing")).is_none() {
            break;
        }
        let facing = compass(&key("facing"))?;
        if cells.iter().any(|cell| cell.facing == facing) {
            return Err(Fault::Malformed(
                name.to_string(),
                key("facing"),
                "is said twice".to_string(),
            ));
        }
        let drawn = whole(name, row, &key("row"))?;
        let of = row
            .get(&key("of"))
            .map(|_| compass(&key("of")))
            .transpose()?;
        if drawn.is_some() == of.is_some() {
            return Err(Fault::Malformed(
                name.to_string(),
                key("row"),
                "wants a row of its own or a facing it is drawn from, and one only".to_string(),
            ));
        }
        cells.push(SpriteFacingCell {
            facing,
            row: drawn,
            of,
            mirror: row.flag(&key("mirror")),
            file: row.get(&key("file")).map(str::to_string),
            aim_x: real(name, row, &key("aim_x"))?,
            aim_y: real(name, row, &key("aim_y"))?,
        });
    }
    // Only a facing with a row of its own lends one: a chain would make the
    // row a facing is drawn from depend on the order they are written in.
    let drawn: Vec<(i32, Option<i32>, Option<String>)> = cells
        .iter()
        .map(|cell| {
            let own = cell.of.is_none();
            (
                cell.facing,
                cell.row.filter(|_| own),
                cell.file.clone().filter(|_| own),
            )
        })
        .collect();
    for (at, cell) in cells.iter_mut().enumerate() {
        let Some(of) = cell.of else {
            continue;
        };
        let lender = drawn.iter().find(|(facing, ..)| *facing == of);
        // Its lender's sheet as well as its row, or a mirrored facing of art
        // drawn a sheet a facing reads the right row off the wrong sheet.
        if cell.file.is_none() {
            cell.file = lender.and_then(|(_, _, file)| file.clone());
        }
        cell.row = Some(lender.and_then(|(_, row, _)| *row).ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                format!("{base}.{at}.of"),
                "names a facing with no row of its own".to_string(),
            )
        })?);
    }
    Ok(cells)
}

/// An enum field, which has to be one of its values and not the unspecified
/// one: a clip with no motion is a clip nothing asks for.
fn named(
    name: &str,
    row: &Front,
    key: &str,
    code: impl Fn(&str) -> Option<i32>,
) -> Result<i32, Fault> {
    let said = row
        .get(key)
        .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
    code(&said.replace('-', "_").to_uppercase())
        .filter(|code| *code != 0)
        .ok_or_else(|| Fault::Uncodified(name.to_string(), key.to_string(), said.to_string()))
}

/// A count of cells or pixels, absent allowed, negative not.
fn whole(name: &str, row: &Front, key: &str) -> Result<Option<i32>, Fault> {
    let Some(said) = row.get(key) else {
        return Ok(None);
    };
    said.parse::<i32>()
        .ok()
        .filter(|n| *n >= 0)
        .map(Some)
        .ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("is '{said}', not a whole number"),
            )
        })
}

/// A count that has to be there and be more than nothing.
fn counted(name: &str, row: &Front, key: &str) -> Result<i32, Fault> {
    match whole(name, row, key)? {
        Some(n) if n > 0 => Ok(n),
        Some(_) => Err(Fault::Malformed(
            name.to_string(),
            key.to_string(),
            "is nothing".to_string(),
        )),
        None => Err(Fault::Missing(name.to_string(), key.to_string())),
    }
}

/// A number either side of nought: an offset.
fn signed(name: &str, row: &Front, key: &str) -> Result<Option<f32>, Fault> {
    let Some(said) = row.get(key) else {
        return Ok(None);
    };
    said.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|n| Some(n as f32))
        .ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("is '{said}', not a number"),
            )
        })
}

fn real(name: &str, row: &Front, key: &str) -> Result<Option<f32>, Fault> {
    let Some(said) = row.get(key) else {
        return Ok(None);
    };
    said.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| Some(n as f32))
        .ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("is '{said}', not a number"),
            )
        })
}

/// How a summoned creature answers, when its row says.
fn ritual(row: &Front) -> Option<SummoningRitual> {
    if !row.keys().any(|key| key.starts_with("ritual.")) {
        return None;
    }
    let int = |key: &str| row.int(&format!("ritual.{key}")).unwrap_or_default() as i32;
    Some(SummoningRitual {
        arriving_frames: int("arriving_frames"),
        wrath_frames: int("wrath_frames"),
        giving_frames: int("giving_frames"),
        leaving_frames: int("leaving_frames"),
        closing_ms: int("closing_ms"),
        churn_frames: int("churn_frames"),
        loom: row.float("ritual.loom").unwrap_or_default() as f32,
        rides: int("rides"),
        tithe: int("tithe"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_offered_by_games_there_are_or_is_common_stock() {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let npc = |games: &[&str]| Npc {
            r#ref: "n".into(),
            games: games.iter().map(|g| g.to_string()).collect(),
            ..Default::default()
        };
        assert!(offered(&npc(&["rareicon", "rentearth"]), &apps).is_ok());
        assert!(offered(&npc(&[]), &apps).is_ok());
        assert!(offered(&npc(&["no-such-game"]), &apps).is_err());
    }

    #[test]
    fn a_person_is_called_by_their_names_and_lives_somewhere_there_is() {
        use kbve_proto::kbve::npc::v1::Person;
        let mapdb = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/mapdb");
        let npc = |name: &str, home: &str| Npc {
            r#ref: "n".into(),
            name: name.into(),
            person: Some(Person {
                given: "Marlow".into(),
                family: Some("Fordham".into()),
                home_ref: Some(home.into()),
                kinship: Vec::new(),
            }),
            ..Default::default()
        };
        assert!(housed(&npc("Marlow Fordham", "rareford"), &mapdb).is_ok());
        assert!(housed(&npc("Marlow", "rareford"), &mapdb).is_err());
        assert!(housed(&npc("Marlow Fordham", "nowhere"), &mapdb).is_err());
    }

    #[test]
    fn a_tie_is_written_on_both_sides_each_from_its_own() {
        use kbve_proto::kbve::npc::v1::{Kinship, Person};
        let npc = |r#ref: &str, ties: &[(&str, Relation)]| Npc {
            r#ref: r#ref.into(),
            person: Some(Person {
                given: r#ref.into(),
                kinship: ties
                    .iter()
                    .map(|(to, relation)| Kinship {
                        r#ref: to.to_string(),
                        relation: *relation as i32,
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mentor = npc("ada", &[("hal", Relation::Apprentice)]);
        let apprentice = npc("hal", &[("ada", Relation::Mentor)]);
        assert!(kin(&[mentor.clone(), apprentice]).is_ok());
        assert!(
            kin(&[mentor.clone(), npc("hal", &[])]).is_err(),
            "one side only"
        );
        let wrong = npc("hal", &[("ada", Relation::Apprentice)]);
        assert!(kin(&[mentor.clone(), wrong]).is_err(), "not the inverse");
        assert!(kin(&[mentor]).is_err(), "no such row");
        assert!(kin(&[npc("ada", &[("ada", Relation::Friend)])]).is_err());
    }

    #[test]
    fn a_character_is_refd_by_their_given_and_family_name() {
        let npc = |r#ref: &str, name: &str, tags: &[&str]| Npc {
            r#ref: r#ref.into(),
            name: name.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..Default::default()
        };
        let character = ["character"];
        assert!(somebody(&npc("marlow-fordham", "Marlow Fordham", &character)).is_ok());
        assert!(somebody(&npc("ada-o-dell", "Ada O'Dell", &character)).is_err());
        assert!(somebody(&npc("ada-odell", "Ada O'Dell", &character)).is_ok());
        assert!(somebody(&npc("marlow", "Marlow Fordham", &character)).is_err());
        assert!(
            somebody(&npc("wren", "Wren", &character)).is_err(),
            "no family name"
        );
        assert!(
            somebody(&npc("baker", "Baker", &[])).is_ok(),
            "a trade is no character"
        );
    }

    fn day(stops: &str) -> Front {
        Front::nested(&format!(
            "---\nref: 'baker'\nroutine:\n    stops:\n{stops}    walk_speed: 0.9\n---\n"
        ))
    }

    #[test]
    fn a_day_reads_its_stops_in_order() {
        let read = routine(
            "baker",
            &day(
                "        - hour: 6.5\n          task: work\n        - hour: 20\n          \
                  offset_x: -2.5\n          task: sleep\n",
            ),
        )
        .expect("the day reads")
        .expect("a day was written");
        assert_eq!(read.stops.len(), 2);
        assert_eq!(read.stops[0].hour, 6.5);
        assert_eq!(read.stops[0].task.as_deref(), Some("work"));
        assert_eq!(read.stops[1].offset_x, -2.5);
        assert_eq!(read.walk_speed, Some(0.9));
    }

    #[test]
    fn a_row_with_no_day_has_none() {
        assert_eq!(
            routine("baker", &Front::nested("---\nref: 'baker'\n---\n")),
            Ok(None)
        );
    }

    #[test]
    fn lines_are_read_under_their_situation() {
        let row = Front::nested(
            "---\nref: 'baker'\nflavor_text:\n    - trigger: 'greet'\n      messages:\n        \
             - 'Fresh this morning.'\n        - 'Mind, it is hot.'\n    - trigger: asleep\n      \
             messages:\n        - 'Mm.'\n---\n",
        );
        let pools = flavor("baker", &row).expect("the lines read");
        assert_eq!(pools.len(), 2);
        assert_eq!(pools[0].trigger, "greet");
        assert_eq!(
            pools[0].messages,
            ["Fresh this morning.", "Mind, it is hot."]
        );
        assert_eq!(pools[1].messages, ["Mm."]);
    }

    #[test]
    fn a_pool_with_no_trigger_or_no_lines_is_a_fault() {
        let silent = Front::nested("---\nflavor_text:\n    - trigger: greet\n---\n");
        assert!(matches!(
            flavor("baker", &silent),
            Err(Fault::Missing(_, field)) if field == "flavor_text.0.messages"
        ));
        let nameless = Front::nested("---\nflavor_text:\n    - messages:\n        - 'Hm.'\n---\n");
        assert!(matches!(
            flavor("baker", &nameless),
            Err(Fault::Missing(_, field)) if field == "flavor_text.0.trigger"
        ));
    }

    #[test]
    fn a_day_out_of_order_or_past_midnight_is_a_fault() {
        let backwards = day("        - hour: 12\n        - hour: 6\n");
        assert!(matches!(
            routine("baker", &backwards),
            Err(Fault::Malformed(_, field, _)) if field == "routine.stops.1.hour"
        ));
        let late = day("        - hour: 24\n");
        assert!(matches!(routine("baker", &late), Err(Fault::Malformed(..))));
        let hourless = day("        - task: work\n");
        assert!(matches!(
            routine("baker", &hourless),
            Err(Fault::Missing(_, field)) if field == "routine.stops.0.hour"
        ));
    }
}
