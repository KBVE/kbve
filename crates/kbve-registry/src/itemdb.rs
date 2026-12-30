//! `docs/itemdb` as an `ItemRegistry`.
//!
//! The same rules as [`crate::spelldb`]: one row per file, in ref order, and a
//! row missing what an item needs to exist fails the generation. What it needs
//! is who it is -- ref, id, key, name -- and the codified fields a game sorts
//! it by: type flags and rarity.
//!
//! # What is read
//!
//! Identity, price, stacking, food, the grid footprint, a bag's slots, a
//! rune's spell, what using a thing does, where it is found, its bonuses, the
//! light it casts and how it stands once put down.
//! Recipes, placing and equipment are read through [`Front::nested`]: an
//! ingredient is a list in a list, and a footprint a mapping in a mapping.
//! Equipment is read for where it is worn and what it is drawn as; its
//! bonuses, scripts and a food's `buff_effects` are deferred, because
//! equipment's `extra` and a script's `vars` are maps prost encodes in no
//! fixed order, which a committed registry cannot carry.

use kbve_proto::kbve::common::v1::{Element, EquipSlot, ItemAmount, Rarity};
use kbve_proto::kbve::item::v1::{
    ContainerInfo, CraftingRecipe, CropInfo, EquipmentInfo, FoodInfo, Garment, GridFootprint, Item,
    ItemBonuses, ItemModel, ItemRegistry, ItemSource, PlaceBox, PlaceInfo, PlaceLit, PlaceMount,
    PlaceSeat, SpellInfo, StackingInfo, StatusEffectKind, UseEffect, UseEffectType, WearInfo,
};
use prost_types::value::Kind;
use prost_types::{Struct, Value};

use crate::front::Front;
use crate::professiondb::list;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, review, rows};

/// The rows that carried a SIDEKICK `model:` when it was deprecated with
/// herbmail-game, its only reader. They keep it so the registry stays the
/// rows; any other row is refused one, so this set can only shrink.
pub const MODELLED: &[&str] = &[
    "campaign-pack",
    "cargo-slacks",
    "circuit-jacket",
    "crest-helmet",
    "filter-mask",
    "grinning-pumpkin-helm",
    "grip-gloves",
    "hardcase-pouches",
    "hardpoint-shoulders",
    "impact-elbow-pads",
    "impact-knee-pads",
    "impact-shoulder-pads",
    "ion-blue-hair",
    "mag-sneakers",
    "optic-visor",
    "padded-sleeves",
    "pouch-rig",
    "shin-wraps",
    "tech-pack",
    "utility-cuffs",
    "vanguard-arm-guards",
    "vanguard-bracers",
    "vanguard-breastplate",
    "vanguard-elbow-guards",
    "vanguard-faulds",
    "vanguard-gauntlets",
    "vanguard-greaves",
    "vanguard-helm",
    "vanguard-knee-guards",
    "vanguard-pauldrons",
    "vanguard-sabatons",
    "vanguard-tassets",
    "worn-eye-patch",
];

/// Reads every row in `docs/itemdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<ItemRegistry, Fault> {
    let mut items: Vec<Item> = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        if opened(&row, "vehicle") {
            return Err(Fault::Malformed(
                name,
                "vehicle".into(),
                "a vehicle is a docs/vehicledb frame, not an item".into(),
            ));
        }
        let mut item = read_row(&name, &row)?;
        let nested = Front::nested(&text);
        item.recipes = recipes(&name, &nested)?;
        item.place = place(&name, &nested)?;
        item.crop = crop(&name, &nested)?;
        item.equipment = equipment(&name, &nested)?;
        let worn = model(&nested);
        if worn.is_some() && !MODELLED.contains(&name.as_str()) {
            return Err(Fault::Malformed(
                name,
                "model".into(),
                "SIDEKICK outfits are deprecated; no new row carries a model".into(),
            ));
        }
        #[allow(deprecated)]
        {
            item.model = worn;
        }
        let (item, reading) = reflect::whole("kbve.item.v1.Item", item, &nested)?;
        reading.check(&name)?;
        if let Some(day) = item.reviewed.as_ref().filter(|day| !review::is_day(day)) {
            return Err(Fault::Malformed(
                name,
                "reviewed".into(),
                format!("{day} is not a day as 2026-12-24 is"),
            ));
        }
        if let Some(other) = items.iter().find(|other| other.key == item.key) {
            return Err(Fault::SharedKey(
                name,
                i64::from(item.key),
                other.r#ref.clone(),
            ));
        }
        items.push(item);
    }
    items.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    for item in &items {
        let Some(into) = item
            .wear
            .as_ref()
            .and_then(|wear| wear.spoils_into_ref.as_ref())
        else {
            continue;
        };
        if items
            .binary_search_by(|other| other.r#ref.cmp(into))
            .is_err()
        {
            return Err(Fault::Malformed(
                item.r#ref.clone(),
                "wear.spoils_into_ref".into(),
                format!("no row is {into}"),
            ));
        }
    }
    check_variants(&items)?;
    Ok(ItemRegistry {
        meta: Some(meta("docs/itemdb")),
        items,
        sets: vec![],
    })
}

/// Refuses a variant of no row or of another variant, and a recolour that is not one colour for another.
fn check_variants(items: &[Item]) -> Result<(), Fault> {
    for item in items {
        let Some(variant) = &item.variant else {
            continue;
        };
        let wrong = |field: &str, why: String| {
            Err(Fault::Malformed(
                item.r#ref.clone(),
                format!("variant.{field}"),
                why,
            ))
        };
        let Some(of) = items.iter().find(|other| other.r#ref == variant.of_ref) else {
            return wrong("of_ref", format!("no row is '{}'", variant.of_ref));
        };
        if of.variant.is_some() {
            return wrong("of_ref", format!("{} is a variant itself", of.r#ref));
        }
        if item.img.is_some() && (of.img.is_none() || variant.recolours.is_empty()) {
            return wrong(
                "recolours",
                format!("make no picture out of {}'s", of.r#ref),
            );
        }
        for (at, one) in variant.recolours.iter().enumerate() {
            for colour in [&one.from, &one.to] {
                let hex = colour.strip_prefix('#').unwrap_or_default();
                if hex.len() != 6 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                    return wrong(
                        "recolours",
                        format!("'{colour}' is not a colour as #e42019 is"),
                    );
                }
            }
            if variant.recolours[..at].iter().any(|b| b.from == one.from) {
                return wrong("recolours", format!("{} is changed twice", one.from));
            }
        }
    }
    Ok(())
}

/// Every picture made out of another's, a line each: its path, the other's, and `from=to` for each colour, by tabs.
pub fn recoloured(registry: &ItemRegistry) -> String {
    let img = |slug: &str| {
        (registry.items.iter())
            .find(|item| item.r#ref == slug)
            .and_then(|item| item.img.as_deref())
    };
    let lines: Vec<String> = (registry.items.iter())
        .filter_map(|item| {
            let variant = item.variant.as_ref()?;
            let mut line = vec![item.img.clone()?, img(&variant.of_ref)?.to_string()];
            line.extend(
                variant
                    .recolours
                    .iter()
                    .map(|c| format!("{}={}", c.from, c.to)),
            );
            Some(line.join("\t"))
        })
        .collect();
    lines.join("\n")
}

/// The source of [`crate::item`]: one constant per row, in ref order.
pub fn constants(registry: &ItemRegistry) -> Result<String, Fault> {
    let mut named: Vec<(String, &Item)> = Vec::new();
    for item in &registry.items {
        let name = constant(&item.r#ref);
        if let Some((_, other)) = named.iter().find(|(seen, _)| *seen == name) {
            return Err(Fault::SameName(
                item.r#ref.clone(),
                name,
                other.r#ref.clone(),
            ));
        }
        named.push((name, item));
    }
    named.sort_by(|a, b| a.1.r#ref.cmp(&b.1.r#ref));
    let mut out = String::from(
        "// generated by registry-gen from docs/itemdb; do not edit\n\nuse crate::ItemKey;\n\n",
    );
    for (name, item) in named {
        out += &format!("pub const {name}: ItemKey = ItemKey({});\n", item.key);
    }
    Ok(out)
}

/// `holy-shield-rune` as `HOLY_SHIELD_RUNE`. A leading digit cannot start an
/// identifier, so it gains a prefix.
pub fn constant(slug: &str) -> String {
    let name: String = slug
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_uppercase(),
            false => '_',
        })
        .collect();
    match name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        true => name,
        false => format!("ITEM_{name}"),
    }
}

/// One row as an item.
pub fn read_row(name: &str, row: &Front) -> Result<Item, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let number = |key: &str| -> Result<i64, Fault> {
        row.int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let text = |key: &str| row.get(key).map(str::to_string);
    let int = |key: &str| row.int(key).map(|n| n as i32);
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let key = number("key")?;
    if u16::try_from(key).is_err() {
        return Err(Fault::Unkeyable(name.to_string(), key));
    }

    Ok(Item {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        key: key as i32,
        name: want("name")?,
        title: text("title"),
        description: text("description"),
        lore: text("lore"),
        type_flags: number("type_flags")? as i32,
        rarity: coded!(Rarity, "RARITY", name, "rarity", &want("rarity")?)?,
        tags: list(row, "tags"),
        img: text("img"),
        icon: text("icon"),
        emoji: text("emoji"),
        pixel_density: int("pixel_density"),
        sorting_layer: text("sorting_layer"),
        sorting_order: int("sorting_order"),
        max_stack: int("max_stack"),
        stackable: row.flag("stackable"),
        weight: row.float("weight").map(|n| n as f32),
        level_requirement: int("level_requirement"),
        buy_price: int("buy_price"),
        sell_price: int("sell_price"),
        tradeable: row.flag("tradeable"),
        consumable: row.flag("consumable"),
        cooldown: int("cooldown"),
        action: text("action"),
        use_effects: use_effects(name, row)?,
        sources: sources(row),
        related_item_refs: list(row, "related_item_refs"),
        set_ref: text("set_ref"),
        credits: text("credits"),
        drafted: row.flag("drafted"),
        food: opened(row, "food").then(|| food(row)),
        wear: wear(name, row)?,
        stacking: opened(row, "stacking").then(|| StackingInfo {
            pack_max: row.int("stacking.pack_max").map(|n| n as i32),
            no_pack: row.flag("stacking.no_pack"),
            pool_group: text("stacking.pool_group"),
        }),
        pool_group: text("pool_group"),
        container: opened(row, "container").then(|| container(row)),
        spell: spell(name, row)?,
        bonuses: opened(row, "bonuses").then(|| bonuses(row)),
        grid: opened(row, "grid").then(|| GridFootprint {
            width: row.int("grid.width").map(|n| n as i32),
            height: row.int("grid.height").map(|n| n as i32),
            no_rotate: row.flag("grid.no_rotate"),
        }),
        light_radius: row.float("light_radius").map(|n| n as f32),
        light_color: text("light_color"),
        effects: text("effects"),
        equipped: row.flag("equipped"),
        ..Default::default()
    })
}

/// A plant's `crop` block: what it is sown from and yields, how long it
/// grows and when it may be sown, and its stages' pieces. Refused without a
/// seed, a yield or a stage, or with a sowing window outside the year.
fn crop(name: &str, row: &Front) -> Result<Option<CropInfo>, Fault> {
    if !opened(row, "crop") {
        return Ok(None);
    }
    let need = |key: &str| {
        row.get(&format!("crop.{key}"))
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), format!("crop.{key}")))
    };
    let int = |key: &str| {
        row.int(&format!("crop.{key}"))
            .map(|n| n as i32)
            .ok_or_else(|| Fault::Missing(name.to_string(), format!("crop.{key}")))
    };
    let stages = list(row, "crop.stages");
    if stages.is_empty() {
        return Err(Fault::Missing(name.to_string(), "crop.stages".to_string()));
    }
    let (sow_from, sow_until) = (int("sow_from")?, int("sow_until")?);
    if !(0..YEAR_DAYS).contains(&sow_from) || !(0..YEAR_DAYS).contains(&sow_until) {
        return Err(Fault::Malformed(
            name.to_string(),
            "crop.sow_from".to_string(),
            format!("sows on days {sow_from} to {sow_until}, outside a year of {YEAR_DAYS}"),
        ));
    }
    Ok(Some(CropInfo {
        seed_ref: need("seed_ref")?,
        yield_ref: need("yield_ref")?,
        yield_per_tile: int("yield_per_tile")?,
        grow_days: row
            .float("crop.grow_days")
            .ok_or_else(|| Fault::Missing(name.to_string(), "crop.grow_days".to_string()))?
            as f32,
        sow_from,
        sow_until,
        stages,
        stubble: row.get("crop.stubble").map(str::to_string),
    }))
}

/// Days in the world's year, as `rareicon_world::clock` counts them.
pub const YEAR_DAYS: i32 = 12;

fn place(name: &str, row: &Front) -> Result<Option<PlaceInfo>, Fault> {
    if !opened(row, "place") {
        return Ok(None);
    }
    let field = |key: &str| row.get(&format!("place.{key}"));
    Ok(Some(PlaceInfo {
        piece: field("piece")
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), "place.piece".to_string()))?,
        mount: field("mount")
            .map(|slug| coded!(PlaceMount, "PLACE_MOUNT", name, "place.mount", slug))
            .transpose()?,
        lit: field("lit")
            .map(|slug| coded!(PlaceLit, "PLACE_LIT", name, "place.lit", slug))
            .transpose()?,
        seat: field("seat")
            .map(|slug| coded!(PlaceSeat, "PLACE_SEAT", name, "place.seat", slug))
            .transpose()?,
        footprint: opened(row, "place.footprint").then(|| {
            let at = |key: &str| {
                row.float(&format!("place.footprint.{key}"))
                    .unwrap_or_default() as f32
            };
            PlaceBox {
                low_x: at("low_x"),
                low_y: at("low_y"),
                high_x: at("high_x"),
                high_y: at("high_y"),
            }
        }),
        turned: list(row, "place.turned"),
        tail: list(row, "place.tail"),
        flue: row.flag("place.flue"),
    }))
}

fn equipment(name: &str, row: &Front) -> Result<Option<EquipmentInfo>, Fault> {
    if !opened(row, "equipment") {
        return Ok(None);
    }
    let slot = row
        .get("equipment.slot")
        .ok_or_else(|| Fault::Missing(name.to_string(), "equipment.slot".to_string()))?;
    let garment = opened(row, "equipment.garment")
        .then(|| {
            Ok::<_, Fault>(Garment {
                slot: row
                    .get("equipment.garment.slot")
                    .ok_or_else(|| {
                        Fault::Missing(name.to_string(), "equipment.garment.slot".to_string())
                    })?
                    .to_string(),
                pick: row.int("equipment.garment.pick").ok_or_else(|| {
                    Fault::Missing(name.to_string(), "equipment.garment.pick".to_string())
                })? as i32,
                dye: row.get("equipment.garment.dye").map(str::to_string),
            })
        })
        .transpose()?;
    Ok(Some(EquipmentInfo {
        slot: coded!(EquipSlot, "EQUIP_SLOT", name, "equipment.slot", slot)?,
        wardrobe: row.get("equipment.wardrobe").map(str::to_string),
        garment,
        bonuses: opened(row, "equipment.bonuses").then(|| worn_bonuses(row)),
        ..Default::default()
    }))
}

/// What wearing it adds, as its row's `equipment.bonuses` names it.
fn worn_bonuses(row: &Front) -> ItemBonuses {
    let int = |key: &str| {
        row.int(&format!("equipment.bonuses.{key}"))
            .map(|n| n as i32)
    };
    let float = |key: &str| {
        row.float(&format!("equipment.bonuses.{key}"))
            .map(|n| n as f32)
    };
    ItemBonuses {
        armor: int("armor"),
        attack: int("attack"),
        defense: int("defense"),
        strength: int("strength"),
        intelligence: int("intelligence"),
        health: int("health"),
        mana: int("mana"),
        energy: int("energy"),
        speed: int("speed"),
        agility: int("agility"),
        crit_chance: float("crit_chance"),
        crit_damage: float("crit_damage"),
        ..Default::default()
    }
}

/// Read off the nested reading: a recipe's ingredients are a list in a list,
/// which the flat one folds into its parent.
fn recipes(name: &str, row: &Front) -> Result<Vec<CraftingRecipe>, Fault> {
    (0..)
        .take_while(|at| opened(row, &format!("recipes.{at}")))
        .map(|at| {
            let key = |field: &str| format!("recipes.{at}.{field}");
            let ingredients = (0..)
                .take_while(|n| opened(row, &key(&format!("ingredients.{n}"))))
                .map(|n| {
                    let field = |f: &str| key(&format!("ingredients.{n}.{f}"));
                    Ok(ItemAmount {
                        item_ref: row
                            .get(&field("item_ref"))
                            .map(str::to_string)
                            .ok_or_else(|| Fault::Missing(name.to_string(), field("item_ref")))?,
                        quantity: row.int(&field("quantity")).unwrap_or(1) as u32,
                        ..Default::default()
                    })
                })
                .collect::<Result<Vec<_>, Fault>>()?;
            Ok(CraftingRecipe {
                ingredients,
                required_tools: list(row, &key("required_tools")),
                skill: row.get(&key("skill")).map(str::to_string),
                skill_level: row.int(&key("skill_level")).map(|n| n as i32),
                xp_reward: row.float(&key("xp_reward")).map(|n| n as f32),
                output_quantity: row.int(&key("output_quantity")).map(|n| n as i32),
                facility: row.get(&key("facility")).map(str::to_string),
                members_only: row.flag(&key("members_only")),
            })
        })
        .collect()
}

fn opened(row: &Front, block: &str) -> bool {
    let block = format!("{block}.");
    row.keys().any(|key| key.starts_with(&block))
}

fn food(row: &Front) -> FoodInfo {
    let int = |key: &str| row.int(&format!("food.{key}")).map(|n| n as i32);
    let float = |key: &str| row.float(&format!("food.{key}")).map(|n| n as f32);
    FoodInfo {
        heals: int("heals"),
        doses: int("doses"),
        burn_level: int("burn_level"),
        duration: int("duration"),
        buff_effects: vec![],
        restore_energy: int("restore_energy"),
        restore_mana: int("restore_mana"),
        regen_per_second: float("regen_per_second"),
        regen_duration: float("regen_duration"),
    }
}

/// A row's `wear` block. Refused without a `life`, or with one that wears by
/// nothing at all.
fn wear(name: &str, row: &Front) -> Result<Option<WearInfo>, Fault> {
    if !opened(row, "wear") {
        return Ok(None);
    }
    let float = |key: &str| row.float(&format!("wear.{key}")).map(|n| n as f32);
    let wear = WearInfo {
        life: Some(
            row.int("wear.life")
                .ok_or_else(|| Fault::Missing(name.to_string(), "wear.life".into()))?
                as i32,
        ),
        per_use: row.int("wear.per_use").map(|n| n as i32),
        per_day: float("per_day"),
        worn_per_day: float("worn_per_day"),
        spoils_into_ref: row.get("wear.spoils_into_ref").map(str::to_string),
    };
    if wear.per_use.unwrap_or(0) <= 0
        && wear.per_day.unwrap_or(0.0) <= 0.0
        && wear.worn_per_day.unwrap_or(0.0) <= 0.0
    {
        return Err(Fault::Malformed(
            name.to_string(),
            "wear".into(),
            "it wears by neither use nor time".into(),
        ));
    }
    Ok(Some(wear))
}

fn container(row: &Front) -> ContainerInfo {
    let int = |key: &str| row.int(&format!("container.{key}")).map(|n| n as i32);
    let float = |key: &str| row.float(&format!("container.{key}")).map(|n| n as f32);
    let flag = |key: &str| row.flag(&format!("container.{key}"));
    ContainerInfo {
        added_slots: int("added_slots"),
        volume_multiplier: float("volume_multiplier"),
        weight_reduction: float("weight_reduction"),
        category_filter: vec![],
        storage_slots: int("storage_slots"),
        shared_inventory: flag("shared_inventory"),
        locked_by_default: flag("locked_by_default"),
        keeps: float("keeps"),
        storage_grid: None,
        found_with: vec![],
    }
}

fn spell(name: &str, row: &Front) -> Result<Option<SpellInfo>, Fault> {
    if !opened(row, "spell") {
        return Ok(None);
    }
    let int = |key: &str| row.int(&format!("spell.{key}")).map(|n| n as i32);
    let float = |key: &str| row.float(&format!("spell.{key}")).map(|n| n as f32);
    let flag = |key: &str| row.flag(&format!("spell.{key}"));
    Ok(Some(SpellInfo {
        spell_ref: row
            .get("spell.spell_ref")
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), "spell.spell_ref".into()))?,
        mana_cost: int("mana_cost"),
        cast_seconds: float("cast_seconds"),
        cooldown_seconds: float("cooldown_seconds"),
        scaling_stat: row.get("spell.scaling_stat").map(str::to_string),
        scaling_multiplier: float("scaling_multiplier"),
        base_damage: int("base_damage"),
        element: row
            .get("spell.element")
            .map(|said| coded!(Element, "ELEMENT", name, "spell.element", said))
            .transpose()?,
        range: float("range"),
        aoe_radius: int("aoe_radius"),
        teaches_permanent: flag("teaches_permanent"),
        consumed_on_cast: flag("consumed_on_cast"),
        charges: int("charges"),
        side_effects: vec![],
    }))
}

fn use_effects(name: &str, row: &Front) -> Result<Vec<UseEffect>, Fault> {
    let mut found = Vec::new();
    for at in 0.. {
        if !opened(row, &format!("use_effects.{at}")) {
            break;
        }
        let key = |field: &str| format!("use_effects.{at}.{field}");
        let int = |field: &str| row.int(&key(field)).map(|n| n as i32);
        let said = row
            .get(&key("type"))
            .ok_or_else(|| Fault::Missing(name.to_string(), key("type")))?;
        found.push(UseEffect {
            r#type: coded!(UseEffectType, "USE_EFFECT_TYPE", name, key("type"), said)?,
            amount: int("amount"),
            status_effect: row
                .get(&key("status_effect"))
                .map(|said| {
                    coded!(
                        StatusEffectKind,
                        "STATUS_EFFECT_KIND",
                        name,
                        key("status_effect"),
                        said
                    )
                })
                .transpose()?,
            effect_kind_custom: row.get(&key("effect_kind_custom")).map(str::to_string),
            stacks: int("stacks"),
            turns: int("turns"),
            percent: int("percent"),
            summon_ref: row.get(&key("summon_ref")).map(str::to_string),
            element: row
                .get(&key("element"))
                .map(|said| coded!(Element, "ELEMENT", name, key("element"), said))
                .transpose()?,
        });
    }
    Ok(found)
}

fn sources(row: &Front) -> Vec<ItemSource> {
    (0..)
        .take_while(|at| opened(row, &format!("sources.{at}")))
        .map(|at| {
            let key = |field: &str| format!("sources.{at}.{field}");
            let text = |field: &str| row.get(&key(field)).map(str::to_string);
            let int = |field: &str| row.int(&key(field)).map(|n| n as i32);
            ItemSource {
                source_type: text("source_type"),
                source_ref: text("source_ref"),
                source_name: text("source_name"),
                drop_rate: row.float(&key("drop_rate")).map(|n| n as f32),
                min_quantity: int("min_quantity"),
                max_quantity: int("max_quantity"),
                level_requirement: int("level_requirement"),
            }
        })
        .collect()
}

/// The bonuses are free-form, so each value is kept as the kind it was
/// written as: a number, then a flag, then text such as `'7%'`.
fn bonuses(row: &Front) -> Struct {
    let fields = row
        .keys()
        .filter_map(|key| Some((key, key.strip_prefix("bonuses.")?)))
        .map(|(key, field)| {
            let said = row.get(key).unwrap_or_default();
            let kind = match (said.parse::<f64>(), row.flag(key)) {
                (Ok(n), _) => Kind::NumberValue(n),
                (_, Some(flag)) => Kind::BoolValue(flag),
                _ => Kind::StringValue(said.to_string()),
            };
            (field.to_string(), Value { kind: Some(kind) })
        })
        .collect();
    Struct { fields }
}

/// The modular mesh a worn item is drawn from.
#[allow(deprecated)]
fn model(row: &Front) -> Option<ItemModel> {
    let pack = row.get("model.pack")?;
    Some(ItemModel {
        pack: pack.to_string(),
        set: row.get("model.set").unwrap_or_default().to_string(),
        nodes: list(row, "model.nodes"),
        slot_keys: list(row, "model.slot_keys"),
        covers: list(row, "model.covers"),
    })
}

#[cfg(test)]
mod variant_tests {
    use super::*;
    use kbve_proto::kbve::item::v1::{ItemVariant, Recolour};

    fn item(slug: &str, of: Option<(&str, &[(&str, &str)])>) -> Item {
        Item {
            r#ref: slug.into(),
            img: Some(format!("/{slug}.png")),
            variant: of.map(|(of, recolours)| ItemVariant {
                of_ref: of.into(),
                recolours: (recolours.iter())
                    .map(|(from, to)| Recolour {
                        from: (*from).into(),
                        to: (*to).into(),
                    })
                    .collect(),
            }),
            ..Default::default()
        }
    }

    const RED_TO_GREEN: &[(&str, &str)] = &[("#e42019", "#8ecc3a")];

    #[test]
    fn a_variant_is_listed_with_whose_picture_it_is_made_of() {
        let items = vec![
            item("apple", None),
            item("green-apple", Some(("apple", RED_TO_GREEN))),
        ];
        assert_eq!(check_variants(&items), Ok(()));
        let registry = ItemRegistry {
            items,
            ..Default::default()
        };
        assert_eq!(
            recoloured(&registry),
            "/green-apple.png\t/apple.png\t#e42019=#8ecc3a"
        );
    }

    #[test]
    fn a_variant_of_nothing_of_a_variant_or_in_no_colour_is_a_fault() {
        let refused = |of: &str, recolours: &[(&str, &str)]| {
            let items = [
                item("apple", None),
                item("green-apple", Some(("apple", RED_TO_GREEN))),
                item("odd-apple", Some((of, recolours))),
            ];
            matches!(check_variants(&items), Err(Fault::Malformed(slug, ..)) if slug == "odd-apple")
        };
        assert!(refused("quince", RED_TO_GREEN));
        assert!(refused("green-apple", RED_TO_GREEN));
        assert!(refused("apple", &[]));
        assert!(refused("apple", &[("red", "#8ecc3a")]));
        assert!(refused("apple", &[RED_TO_GREEN[0], RED_TO_GREEN[0]]));
        assert!(!refused("apple", RED_TO_GREEN));
    }
}
