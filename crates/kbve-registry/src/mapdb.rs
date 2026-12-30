//! `docs/mapdb` as a `MapRegistry`: every row, the factions
//! (`type: "faction"`) a settlement can be held by, the zones a zone
//! server runs (`docs/mapdb/zones`), and the bodies of the star system
//! under `bodies/`.
//!
//! A row nothing is built from -- a resource node, a prop, a landmark -- is
//! read by the descriptor alone. A row a game builds from (a
//! `building_layout:`, `settlement_layout:`, `bridge:` or `place_tier:`) is
//! read by hand, and strictly, as `npcdb`'s sprites are: a room that
//! overlaps another, a door in no wall or a lot that names no building is a
//! row a human can fix, and a registry baked from it is a village that comes
//! out wrong with nothing on screen to say which field. Whether a plan is a
//! good house -- room sizes, reachability, a bed against a wall -- is the
//! game's rule, and is tested where the plan is raised.

use std::collections::BTreeMap;

use kbve_proto::kbve::common::v1::{Color, Extension, extension};
use kbve_proto::kbve::map::v1::{
    Banner, Body, BodyKind, BridgeDraw, BridgeMaterial, BridgeSpec, BridgeWay, BuildingLayout,
    EdgeGap, Faction, FenceGate, FieldLayout, FieldLine, FieldPatch, GovernmentType, GroundArea,
    GroundFence, GroundKind, GroundProp, LayoutFurnish, LayoutGate, LayoutOpening, LayoutOutside,
    LayoutRoof, LayoutRoofSection, LayoutRoom, LayoutSide, LayoutStair, MapRegistry, OutsideKind,
    Paving, PlaceTier, PlaceWant, PlacementMode, PopulationSpawnSpec, RidgeAxis, RoofMaterial,
    RoofShape, RoomPurpose, ServiceCapability, ServiceKind, SettlementLayout, SettlementLot,
    SettlementPlacement, SettlementTerrace, StairKind, StreetWidth, WallMaterial, WallRun,
    WorldObjectDef, WorldObjectType, Zone,
};

use crate::front::Front;
use crate::professiondb::list;
pub use crate::site::extent;
use crate::site::{beyond, check_site, clockwise, flight, height, opposite, stands_in, walked};
use crate::spelldb::ulid;
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/mapdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<MapRegistry, Fault> {
    let mut defs = Vec::new();
    let mut factions = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::nested(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        if row.get("type") == Some("faction") {
            return Err(Fault::Malformed(
                name,
                "type".to_string(),
                "a faction's row is filed under docs/mapdb/factions".to_string(),
            ));
        }
        let hand = if builds(&row) {
            read_row(&name, &row)?
        } else {
            WorldObjectDef::default()
        };
        defs.push(whole(&name, hand, &row)?);
    }
    // Apart, so the site files them under a collection of their own rather
    // than among the things that are built.
    let filed = table.join("factions");
    if filed.is_dir() {
        for (name, text) in rows(&filed)? {
            factions.push(faction(&name, &Front::nested(&text))?);
        }
    }
    let mut zones = Vec::new();
    let filed = table.join("zones");
    if filed.is_dir() {
        for (name, text) in rows(&filed)? {
            zones.push(zone(&name, &text)?);
        }
    }
    defs.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    factions.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    settle(&defs)?;
    held(&defs, &factions)?;
    let filed = table.join("bodies");
    let bodies = match filed.is_dir() {
        true => bodies(&rows(&filed)?)?,
        false => Vec::new(),
    };
    strewn(&zones, &defs)?;
    Ok(MapRegistry {
        meta: Some(meta("docs/mapdb")),
        object_defs: defs,
        factions,
        bodies,
        zones,
        ..Default::default()
    })
}

/// The star system's bodies, each filed under its ref: one star, lit, with no
/// parent or place; one home planet about it, turning, with no place; every
/// other body either at `at` or, a moon always, on an orbit about home.
pub fn bodies(rows: &[(String, String)]) -> Result<Vec<Body>, Fault> {
    let mut bodies = rows
        .iter()
        .map(|(name, text)| {
            let body: Body = reflect::row("kbve.map.v1.Body", Body::default(), name, text)?;
            if body.r#ref != *name {
                return Err(Fault::Misfiled(name.clone(), body.r#ref));
            }
            Ok(body)
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    bodies.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    let wrong = |body: &str, key: &str, why: &str| {
        Err(Fault::Malformed(
            body.to_string(),
            key.to_string(),
            why.to_string(),
        ))
    };
    if bodies.is_empty() {
        return Ok(bodies);
    }
    for (key, kind_of, what) in [
        (
            "home",
            (|body: &Body| body.home) as fn(&Body) -> bool,
            "planet",
        ),
        ("kind", |body: &Body| body.kind() == BodyKind::Star, "star"),
    ] {
        let count = bodies.iter().filter(|body| kind_of(body)).count();
        if count != 1 {
            return wrong("bodies", key, &format!("is one {what}, not {count}"));
        }
    }
    let home = bodies.iter().find(|body| body.home).unwrap().r#ref.clone();
    for body in &bodies {
        let name = body.r#ref.as_str();
        let kind = body.kind();
        if kind == BodyKind::Unspecified {
            return wrong(name, "kind", "is a star, a planet or a moon");
        }
        if body.radius_m.is_nan() || body.radius_m <= 0.0 {
            return wrong(name, "radius_m", "is over nought");
        }
        let star = kind == BodyKind::Star;
        match &body.parent_ref {
            None if !star => return wrong(name, "parent_ref", "is wanted of all but a star"),
            Some(_) if star => return wrong(name, "parent_ref", "is not a star's"),
            Some(parent) if !bodies.iter().any(|other| other.r#ref == *parent) => {
                return wrong(name, "parent_ref", "names no body row");
            }
            _ => {}
        }
        if body.home && kind != BodyKind::Planet {
            return wrong(name, "home", "is a planet");
        }
        let fixed = star || body.home;
        match (&body.orbit, &body.at) {
            (Some(_), Some(_)) => return wrong(name, "at", "or `orbit` places a body, not both"),
            (Some(_), None) | (None, Some(_)) if fixed => {
                return wrong(name, "orbit", "and `at` are not a star's or home's");
            }
            (None, None) if !fixed => {
                return wrong(
                    name,
                    "orbit",
                    "or `at` places every body but a star and home",
                );
            }
            (None, Some(_)) if kind == BodyKind::Moon => {
                return wrong(name, "orbit", "is how a moon is placed");
            }
            _ => {}
        }
        if let Some(orbit) = &body.orbit {
            if body.parent_ref.as_deref() != Some(home.as_str()) {
                return wrong(name, "parent_ref", "is home for a body on an orbit");
            }
            if !(orbit.semi_major_m > 0.0 && orbit.period_days > 0.0) {
                return wrong(
                    name,
                    "orbit",
                    "goes round at a distance and in a time over nought",
                );
            }
            if orbit.inclination_deg != 0.0 {
                return wrong(
                    name,
                    "orbit.inclination_deg",
                    "is nought: orbits lie on home's equator",
                );
            }
            if !(0.0..=1.0).contains(&orbit.phase) {
                return wrong(name, "orbit.phase", "is nought to one");
            }
        }
        if body.home {
            match &body.spin {
                Some(spin) if spin.day_seconds > 0.0 && spin.tilt_deg == 0.0 => {}
                Some(spin) if spin.day_seconds > 0.0 => {
                    return wrong(name, "spin.tilt_deg", "is nought: home turns upright");
                }
                _ => return wrong(name, "spin.day_seconds", "is home's, over nought"),
            }
        } else if body.spin.is_some() {
            return wrong(name, "spin", "is home's alone");
        }
        match (&body.light, star) {
            (Some(light), true) if light.lux_at_au > 0.0 => {}
            (_, true) => return wrong(name, "light.lux_at_au", "is the star's, over nought"),
            (Some(_), false) => return wrong(name, "light", "is a star's alone"),
            (None, false) => {}
        }
    }
    Ok(bodies)
}

/// A zone's resource and object spawn points stand props a zone server
/// collides players with, so each must name an object row that says how big.
fn strewn(zones: &[Zone], defs: &[WorldObjectDef]) -> Result<(), Fault> {
    use kbve_proto::kbve::map::v1::SpawnCategory;
    for zone in zones {
        for spawn in &zone.spawn_points {
            if !matches!(
                spawn.category(),
                SpawnCategory::Resource | SpawnCategory::Object
            ) {
                continue;
            }
            let wanted = spawn.entity_ref.clone().unwrap_or_default();
            let sized = defs.iter().find(|d| d.r#ref == wanted).is_some_and(|d| {
                d.collision_radius.is_some_and(|r| r > 0.0)
                    && d.collision_height.is_some_and(|h| h > 0.0)
            });
            if !sized {
                return Err(Fault::Malformed(
                    zone.r#ref.clone(),
                    format!("spawn_points.{}", spawn.id),
                    format!(
                        "{wanted} is not an object row with collision_radius and collision_height"
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// One row of `docs/mapdb/zones`. Its ground, if it has one, must make hills.
pub fn zone(name: &str, text: &str) -> Result<Zone, Fault> {
    let row = Front::nested(text);
    let id = row
        .get("id")
        .ok_or_else(|| Fault::Missing(name.to_string(), "id".to_string()))?;
    let hand = Zone {
        id: Some(ulid(name, id)?),
        ..Default::default()
    };
    let zone: Zone = reflect::row("kbve.map.v1.Zone", hand, name, text)?;
    if zone.r#ref != name {
        return Err(Fault::Misfiled(name.to_string(), zone.r#ref));
    }
    if let Some(t) = &zone.terrain {
        let bad = |key: &str, why: &str| {
            Err(Fault::Malformed(
                name.to_string(),
                format!("terrain.{key}"),
                why.to_string(),
            ))
        };
        if t.seed.is_none() {
            return bad("seed", "a ground needs a seed");
        }
        if !t.noise_scale.is_some_and(|v| v > 0.0) {
            return bad("noise_scale", "must be above 0");
        }
        if !t.max_height.is_some_and(|v| v > 0.0) {
            return bad("max_height", "must be above 0");
        }
        if !t.octaves.is_some_and(|v| (1..=8).contains(&v)) {
            return bad("octaves", "must be 1 to 8");
        }
        if !t.persistence.is_some_and(|v| v > 0.0 && v < 1.0) {
            return bad("persistence", "must be between 0 and 1");
        }
        if !t.lacunarity.is_some_and(|v| v > 1.0) {
            return bad("lacunarity", "must be above 1");
        }
    }
    Ok(zone)
}

/// Whether a row is one a game builds from.
fn builds(row: &Front) -> bool {
    row.keys().any(|key| {
        key.starts_with("building_layout.")
            || key.starts_with("settlement_layout.")
            || key.starts_with("bridge.")
            || key.starts_with("place_tier.")
            || key.starts_with("field_layout.")
    })
}

/// Unity's sprite import settings: the site shows them, and a game takes them
/// from the sprite it imports rather than from the registry.
const SPRITE_IMPORT: &[&str] = &[
    "pixels_per_unit",
    "pivot",
    "pivot_x",
    "pivot_y",
    "mesh_type",
    "extrude_edges",
    "sorting_layer",
    "sorting_index",
    "static_sorting",
    "wrap_mode",
];

/// The hand reader's def laid over the row as the descriptor reads it, so a
/// field the hand reader does not name still reaches the registry, and a key
/// with no field fails the row.
fn whole(name: &str, hand: WorldObjectDef, row: &Front) -> Result<WorldObjectDef, Fault> {
    let row = row.renamed("building_layout", "layout");
    let (def, mut reading) = reflect::whole("kbve.map.v1.WorldObjectDef", hand, &row)?;
    reading
        .unread
        .retain(|path| !SPRITE_IMPORT.contains(&path.as_str()));
    reading.check(name)?;
    if def.r#ref != name {
        return Err(Fault::Misfiled(name.to_string(), def.r#ref));
    }
    Ok(def)
}

/// One row, read with [`Front::nested`], as a world object.
pub fn read_row(name: &str, row: &Front) -> Result<WorldObjectDef, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let kind = coded(name, row, "type", "WORLD_OBJECT_TYPE", |said| {
        WorldObjectType::from_str_name(said).map(|it| it as i32)
    })?;

    let layout = row
        .keys()
        .any(|key| key.starts_with("building_layout."))
        .then(|| layout(name, row, "building_layout"))
        .transpose()?;
    if layout.is_some() && kind != WorldObjectType::Building as i32 {
        return Err(Fault::Malformed(
            name.to_string(),
            "building_layout".to_string(),
            "is a building's, and the row is not a building".to_string(),
        ));
    }
    let settlement_layout = row
        .keys()
        .any(|key| key.starts_with("settlement_layout."))
        .then(|| site(name, row, "settlement_layout"))
        .transpose()?;
    if settlement_layout.is_some() && kind != WorldObjectType::Settlement as i32 {
        return Err(Fault::Malformed(
            name.to_string(),
            "settlement_layout".to_string(),
            "is a settlement's, and the row is not a settlement".to_string(),
        ));
    }

    let bridge = row
        .keys()
        .any(|key| key.starts_with("bridge."))
        .then(|| bridge(name, row, "bridge"))
        .transpose()?;
    if bridge.is_some()
        && (kind != WorldObjectType::Building as i32 || row.get("sub_kind") != Some("bridge"))
    {
        return Err(Fault::Malformed(
            name.to_string(),
            "bridge".to_string(),
            "is a bridge's, and the row is not a building whose sub_kind is bridge".to_string(),
        ));
    }

    let place_tier = row
        .keys()
        .any(|key| key.starts_with("place_tier."))
        .then(|| place_tier(name, row, "place_tier"))
        .transpose()?;
    if place_tier.is_some()
        && (kind != WorldObjectType::Settlement as i32 || row.get("sub_kind") != Some("tier"))
    {
        return Err(Fault::Malformed(
            name.to_string(),
            "place_tier".to_string(),
            "is a tier's, and the row is not a settlement whose sub_kind is tier".to_string(),
        ));
    }

    let field_layout = row
        .keys()
        .any(|key| key.starts_with("field_layout."))
        .then(|| field(name, row, "field_layout"))
        .transpose()?;
    if field_layout.is_some() != (kind == WorldObjectType::Field as i32) {
        return Err(Fault::Malformed(
            name.to_string(),
            "field_layout".to_string(),
            "a field row has a field_layout and only a field row has one".to_string(),
        ));
    }

    Ok(WorldObjectDef {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        r#type: kind,
        sub_kind: row.get("sub_kind").map(str::to_string),
        services: services(name, row)?,
        population_spawn: population_spawn(name, row)?,
        settlement_ref: row.get("settlement_ref").map(str::to_string),
        district_ref: row.get("district_ref").map(str::to_string),
        faction_ref: row.get("faction_ref").map(str::to_string),
        lore: row.get("lore").map(str::to_string),
        credits: row.get("credits").map(str::to_string),
        model_ref: row.get("model_ref").map(str::to_string),
        tags: list(row, "tags"),
        extensions: extensions(name, row)?,
        layout,
        settlement_layout,
        bridge,
        place_tier,
        field_layout,
        ..Default::default()
    })
}

/// A battle's ground: two sides' lines on it, and fords and woods that stay
/// inside it and off each other, so a painted tile is one thing or the other.
pub fn field(name: &str, row: &Front, base: &str) -> Result<FieldLayout, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let bad = |key: String, why: &str| Fault::Malformed(name.to_string(), key, why.to_string());
    let corner = |field: &str| {
        int(name, row, &key(field))?.ok_or_else(|| Fault::Missing(name.to_string(), key(field)))
    };
    let (x, y) = (corner("x")?, corner("y")?);
    let width = required(name, row, &key("width"), 1)?;
    let depth = required(name, row, &key("depth"), 1)?;
    let inside = |at: i32, across: i32, span: i32| at >= 0 && across >= 1 && at + across <= span;

    let lines = items(row, &key("lines"))
        .map(|at| {
            let line = FieldLine {
                side: u32::try_from(required(name, row, &format!("{at}.side"), 0)?)
                    .unwrap_or_default(),
                x: placed(name, row, &format!("{at}.x"))?,
                y: placed(name, row, &format!("{at}.y"))?,
            };
            match inside(line.x, 1, width) && inside(line.y, 1, depth) {
                true => Ok(line),
                false => Err(bad(at, "stands off the field")),
            }
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    let mut sides: Vec<u32> = lines.iter().map(|line| line.side).collect();
    sides.sort_unstable();
    if sides != [0, 1] {
        return Err(bad(
            key("lines"),
            "needs one line for side 0 and one for side 1",
        ));
    }

    let patches = |list: &str| {
        items(row, &key(list))
            .map(|at| {
                let patch = FieldPatch {
                    x: placed(name, row, &format!("{at}.x"))?,
                    y: placed(name, row, &format!("{at}.y"))?,
                    w: required(name, row, &format!("{at}.w"), 1)?,
                    d: required(name, row, &format!("{at}.d"), 1)?,
                };
                match inside(patch.x, patch.w, width) && inside(patch.y, patch.d, depth) {
                    true => Ok(patch),
                    false => Err(bad(at, "reaches off the field")),
                }
            })
            .collect::<Result<Vec<_>, Fault>>()
    };
    let fords = patches("fords")?;
    let woods = patches("woods")?;
    let overlap = |a: &FieldPatch, b: &FieldPatch| {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.d && b.y < a.y + a.d
    };
    if fords
        .iter()
        .any(|ford| woods.iter().any(|wood| overlap(ford, wood)))
    {
        return Err(bad(key("fords"), "a ford overlaps a wood"));
    }
    let terraces = items(row, &key("terraces"))
        .map(|at| {
            let terrace = SettlementTerrace {
                x: placed(name, row, &format!("{at}.x"))?,
                y: placed(name, row, &format!("{at}.y"))?,
                w: required(name, row, &format!("{at}.w"), FIELD_CELL)?,
                d: required(name, row, &format!("{at}.d"), FIELD_CELL)?,
                level: int(name, row, &format!("{at}.level"))?
                    .ok_or_else(|| Fault::Missing(name.to_string(), format!("{at}.level")))?,
            };
            let on_line = |from: i32, at: i32| (from + at).rem_euclid(FIELD_CELL) == 0;
            if !(inside(terrace.x, terrace.w, width) && inside(terrace.y, terrace.d, depth)) {
                return Err(bad(at, "reaches off the field"));
            }
            if !(on_line(x, terrace.x)
                && on_line(x, terrace.x + terrace.w)
                && on_line(y, terrace.y)
                && on_line(y, terrace.y + terrace.d))
            {
                return Err(bad(at, "has an edge off the world's cell lines"));
            }
            Ok(terrace)
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    Ok(FieldLayout {
        x,
        y,
        width,
        depth,
        lines,
        fords,
        woods,
        terraces,
    })
}

/// The plateaus' cell, in world tiles, whose lines a field's terrace edges
/// stand on.
pub const FIELD_CELL: i32 = 8;

/// A kind of place: how far it reaches, how its streets are laid and what it
/// cannot do without.
pub fn place_tier(name: &str, row: &Front, base: &str) -> Result<PlaceTier, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let width = |field: &str| {
        coded(name, row, &key(field), "STREET_WIDTH", |said| {
            StreetWidth::from_str_name(said).map(|it| it as i32)
        })
    };
    let wants = items(row, &key("wants"))
        .map(|at| {
            Ok(PlaceWant {
                role: piece(name, row, &format!("{at}.role"))?,
                count: required(name, row, &format!("{at}.count"), 1)?,
            })
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    let houses_least = required(name, row, &key("houses_least"), 1)?;
    let houses_most = required(name, row, &key("houses_most"), houses_least)?;
    let gardens = required(name, row, &key("gardens"), 0)?;
    if gardens > 4 {
        return Err(Fault::Malformed(
            name.to_string(),
            key("gardens"),
            format!("is {gardens}, past four quarters"),
        ));
    }
    let tier = PlaceTier {
        reach: wide(name, row, &key("reach"))?,
        square_across: wide(name, row, &key("square_across"))?,
        square_deep: wide(name, row, &key("square_deep"))?,
        main_street: width("main_street")?,
        lane: width("lane")?,
        block: required(name, row, &key("block"), 0)?,
        through: truth(name, row, &key("through"))?.unwrap_or(false),
        crosses: required(name, row, &key("crosses"), 0)?,
        parallels: required(name, row, &key("parallels"), 0)?,
        one_side: truth(name, row, &key("one_side"))?.unwrap_or(false),
        ring: required(name, row, &key("ring"), 0)?,
        gap: required(name, row, &key("gap"), 0)?,
        houses_least,
        houses_most,
        gardens,
        wants,
        dense: required(name, row, &key("dense"), 0)?,
        loose: required(name, row, &key("loose"), 0)?,
        fields: required(name, row, &key("fields"), 0)?,
        by_beds: truth(name, row, &key("by_beds"))?.unwrap_or(false),
        commute_share: count(name, row, &key("commute_share"), 0)?.unwrap_or(0),
        commute_reach: count(name, row, &key("commute_reach"), 0)?.unwrap_or(0),
    };
    if tier.commute_share > 100 {
        return Err(Fault::Malformed(
            name.to_string(),
            key("commute_share"),
            format!("is {}, past every household", tier.commute_share),
        ));
    }
    if tier.commute_share > 0 && tier.commute_reach == 0 {
        return Err(Fault::Malformed(
            name.to_string(),
            key("commute_reach"),
            "is nought, and a share commutes from somewhere".to_string(),
        ));
    }
    if (tier.crosses > 0 || tier.parallels > 0) && tier.block == 0 {
        return Err(Fault::Malformed(
            name.to_string(),
            key("block"),
            "is nought, and lanes are laid a block apart".to_string(),
        ));
    }
    if tier.dense == 0 && tier.loose == 0 {
        return Err(Fault::Malformed(
            name.to_string(),
            key("loose"),
            "weighs no house at all".to_string(),
        ));
    }
    Ok(tier)
}

/// A kind of bridge: what crosses on it, how long it is built, and its
/// pieces.
pub fn bridge(name: &str, row: &Front, base: &str) -> Result<BridgeSpec, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let material = |field: &str| {
        coded(name, row, &key(field), "BRIDGE_MATERIAL", |said| {
            BridgeMaterial::from_str_name(said).map(|it| it as i32)
        })
    };
    let ways = list(row, &key("ways"))
        .iter()
        .map(|said| {
            spelled(name, &key("ways"), said, "BRIDGE_WAY", |said| {
                BridgeWay::from_str_name(said).map(|it| it as i32)
            })
        })
        .collect::<Result<Vec<i32>, Fault>>()?;
    if ways.is_empty() {
        return Err(Fault::Missing(name.to_string(), key("ways")));
    }
    let parapet = row
        .get(&key("parapet_height"))
        .ok_or_else(|| Fault::Missing(name.to_string(), key("parapet_height")))?;
    let parapet_height = parapet
        .parse::<f32>()
        .ok()
        .filter(|metres| metres.is_finite() && *metres > 0.0)
        .ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                key("parapet_height"),
                format!("is '{parapet}', not a height over nought"),
            )
        })?;
    let optional = |field: &str| {
        row.get(&key(field))
            .is_some()
            .then(|| piece(name, row, &key(field)))
            .transpose()
    };
    let rise = row
        .get(&key("deck_rise"))
        .ok_or_else(|| Fault::Missing(name.to_string(), key("deck_rise")))?;
    let deck_rise = rise
        .parse::<f32>()
        .ok()
        .filter(|tiles| tiles.is_finite() && *tiles >= 0.0)
        .ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                key("deck_rise"),
                format!("is '{rise}', not a height of nought or more"),
            )
        })?;
    let arch = optional("arch")?;
    let post = optional("post")?;
    let draw = row
        .keys()
        .any(|at| at.starts_with(&key("draw.")))
        .then(|| draw(name, row, &key("draw")))
        .transpose()?;
    if arch.is_none() && post.is_none() && draw.is_none() {
        return Err(Fault::Malformed(
            name.to_string(),
            base.to_string(),
            "stands on neither arches nor posts, nor is it drawn".to_string(),
        ));
    }
    Ok(BridgeSpec {
        ways,
        max_span: required(name, row, &key("max_span"), 2)?,
        parapet_height,
        deck_material: material("deck_material")?,
        side_material: material("side_material")?,
        deck: piece(name, row, &key("deck"))?,
        side: piece(name, row, &key("side"))?,
        abutment: piece(name, row, &key("abutment"))?,
        arch,
        post,
        deck_rise,
        ramp: required(name, row, &key("ramp"), 1)?,
        draw,
    })
}

/// How a drawbridge's leaf is drawn up: how far, how fast, on what chain.
fn draw(name: &str, row: &Front, base: &str) -> Result<BridgeDraw, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let positive = |field: &str, most: f32| {
        let said = row
            .get(&key(field))
            .ok_or_else(|| Fault::Missing(name.to_string(), key(field)))?;
        said.parse::<f32>()
            .ok()
            .filter(|it| it.is_finite() && *it > 0.0 && *it <= most)
            .ok_or_else(|| {
                Fault::Malformed(
                    name.to_string(),
                    key(field),
                    format!("is '{said}', not over nought and at most {most}"),
                )
            })
    };
    Ok(BridgeDraw {
        raised: positive("raised", 90.0)?,
        seconds: positive("seconds", f32::MAX)?,
        chain: piece(name, row, &key("chain"))?,
    })
}

/// Who a building quarters, how many, and how many days each takes to raise:
/// read by `rareicon_world::garrison`.
fn population_spawn(name: &str, row: &Front) -> Result<Option<PopulationSpawnSpec>, Fault> {
    let Some(npc) = row.get("population_spawn.spawn_entity_ref") else {
        return Ok(None);
    };
    Ok(Some(PopulationSpawnSpec {
        spawn_entity_ref: npc.to_string(),
        cadence_turns: count(name, row, "population_spawn.cadence_turns", 1)?.unwrap_or(1),
        storage_cap: count(name, row, "population_spawn.storage_cap", 0)?.unwrap_or(0),
        ..Default::default()
    }))
}

fn services(name: &str, row: &Front) -> Result<Vec<ServiceCapability>, Fault> {
    items(row, "services")
        .map(|base| {
            Ok(ServiceCapability {
                kind: coded(name, row, &format!("{base}.kind"), "SERVICE_KIND", |said| {
                    ServiceKind::from_str_name(said).map(|it| it as i32)
                })?,
                priority: int(name, row, &format!("{base}.priority"))?.unwrap_or(0),
                capacity: count(name, row, &format!("{base}.capacity"), 0)?.unwrap_or(0),
            })
        })
        .collect()
}

/// A building's layout, checked for what it says rather than for whether it
/// is a good house.
pub fn layout(name: &str, row: &Front, base: &str) -> Result<BuildingLayout, Fault> {
    let key = |field: &str| format!("{base}.{field}");
    let fault = |field: String, why: &str| Fault::Malformed(name.to_string(), field, why.into());

    let mut rooms: Vec<LayoutRoom> = Vec::new();
    for at in items(row, &key("rooms")) {
        let room = LayoutRoom {
            storey: floor(name, row, &format!("{at}.storey"))?,
            purpose: coded(
                name,
                row,
                &format!("{at}.purpose"),
                "ROOM_PURPOSE",
                |said| RoomPurpose::from_str_name(said).map(|it| it as i32),
            )?,
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            w: wide(name, row, &format!("{at}.w"))?,
            d: wide(name, row, &format!("{at}.d"))?,
            name: row.get(&format!("{at}.name")).map(str::to_string),
            height: count(name, row, &format!("{at}.height"), 1)?,
            lore: row.get(&format!("{at}.lore")).map(str::to_string),
        };
        if let Some(other) = rooms.iter().position(|other| overlaps(other, &room)) {
            return Err(fault(
                at.clone(),
                &format!("overlaps {base}.rooms.{other} on its storey"),
            ));
        }
        rooms.push(room);
    }
    let storeys = rooms
        .iter()
        .map(|room| room.storey + height(room))
        .max()
        .unwrap_or(0);
    for storey in 0..storeys {
        if !rooms
            .iter()
            .any(|room| (room.storey..room.storey + height(room)).contains(&storey))
        {
            return Err(fault(
                key("rooms"),
                &format!("has nothing on storey {storey}, under a storey that has"),
            ));
        }
    }
    if storeys == 0 {
        return Err(Fault::Missing(name.to_string(), key("rooms")));
    }
    let room_at =
        |storey: i32, x: i32, y: i32| rooms.iter().position(|room| stands_in(room, storey, x, y));
    let floor_at = |storey: i32, x: i32, y: i32| {
        rooms
            .iter()
            .any(|room| room.storey == storey && stands_in(room, storey, x, y))
    };
    // The highest storey anything stands on or through at a tile.
    let top = |x: i32, y: i32| {
        rooms
            .iter()
            .filter(|room| stands_in(room, room.storey, x, y))
            .map(|room| room.storey + height(room) - 1)
            .max()
    };
    let walk = RoomPurpose::Walk as i32;
    for (at, room) in rooms.iter().enumerate() {
        if room.purpose != walk {
            continue;
        }
        let field = key(&format!("rooms.{at}"));
        if room.storey == 0 {
            return Err(fault(field, "is a walk on the ground: a walk is a roof"));
        }
        if height(room) != 1 {
            return Err(fault(
                format!("{field}.height"),
                "is a walk's: open to the sky, it is a storey high",
            ));
        }
        if let Some(over) = rooms
            .iter()
            .position(|other| other.storey > room.storey && meet(other, room))
        {
            return Err(fault(
                field,
                &format!("is a walk under {base}.rooms.{over}"),
            ));
        }
    }

    let walls = list(row, &key("walls"))
        .iter()
        .enumerate()
        .map(|(at, said)| {
            spelled(
                name,
                &key(&format!("walls.{at}")),
                said,
                "WALL_MATERIAL",
                |said| WallMaterial::from_str_name(said).map(|it| it as i32),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    if walls.is_empty() {
        return Err(Fault::Missing(name.to_string(), key("walls")));
    }
    if walls.len() > storeys as usize {
        return Err(fault(
            key("walls"),
            "names more storeys than the rooms have",
        ));
    }
    let wall_of = |storey: i32| walls[(storey as usize).min(walls.len() - 1)];

    let mut openings: Vec<LayoutOpening> = Vec::new();
    for at in items(row, &key("openings")) {
        let opening = LayoutOpening {
            storey: floor(name, row, &format!("{at}.storey"))?,
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            side: side(name, row, &format!("{at}.side"))?,
            gap: coded(name, row, &format!("{at}.gap"), "EDGE_GAP", |said| {
                EdgeGap::from_str_name(said).map(|it| it as i32)
            })?,
            onto_walk: match row.get(&format!("{at}.onto_walk")) {
                None => None,
                Some(_) => Some(row.flag(&format!("{at}.onto_walk")).ok_or_else(|| {
                    Fault::Malformed(
                        name.to_string(),
                        format!("{at}.onto_walk"),
                        "is not true or false".to_string(),
                    )
                })?),
            },
            onto_dock: match row.get(&format!("{at}.onto_dock")) {
                None => None,
                Some(_) => Some(row.flag(&format!("{at}.onto_dock")).ok_or_else(|| {
                    Fault::Malformed(
                        name.to_string(),
                        format!("{at}.onto_dock"),
                        "is not true or false".to_string(),
                    )
                })?),
            },
        };
        let Some(inside) = room_at(opening.storey, opening.x, opening.y) else {
            return Err(fault(at.clone(), "is on a tile no room has"));
        };
        let toward = LayoutSide::try_from(opening.side).unwrap_or_default();
        let (bx, by) = beyond((opening.x, opening.y), toward);
        let outer = room_at(opening.storey, bx, by).is_none();
        let door = matches!(
            EdgeGap::try_from(opening.gap),
            Ok(EdgeGap::Door | EdgeGap::DoubleDoor)
        );
        let aloft = outer && opening.storey > 0;
        if opening.onto_walk == Some(true) && !(door && aloft) {
            return Err(fault(
                format!("{at}.onto_walk"),
                "is a door's, in an outer wall above the ground",
            ));
        }
        let open = EdgeGap::try_from(opening.gap) == Ok(EdgeGap::OpenBay);
        let dock = opening.onto_dock == Some(true);
        if dock && !(open && outer && opening.storey == storeys - 1) {
            return Err(fault(
                format!("{at}.onto_dock"),
                "is an open gap's, in an outer wall of the top storey",
            ));
        }
        if opening.onto_walk != Some(true) && !dock && aloft && walked(opening.gap) {
            return Err(fault(
                at.clone(),
                "opens onto air: a way out above the ground is a door onto_walk or a gap onto_dock",
            ));
        }
        match room_at(opening.storey, bx, by) {
            Some(other) if other == inside => {
                return Err(fault(
                    format!("{at}.side"),
                    "is in no wall: one room is either side",
                ));
            }
            Some(_) if !walked(opening.gap) => {
                return Err(fault(
                    format!("{at}.gap"),
                    "is between two rooms, where only a way through may be",
                ));
            }
            _ => {}
        }
        if opening.gap == EdgeGap::Slit as i32
            && wall_of(opening.storey) != WallMaterial::Stone as i32
        {
            return Err(fault(
                format!("{at}.gap"),
                "is a slit in a wall that is not stone",
            ));
        }
        if openings.iter().any(|other| same_edge(other, &opening)) {
            return Err(fault(at.clone(), "is an edge another gap is in"));
        }
        openings.push(opening);
    }
    for (at, opening) in openings.iter().enumerate() {
        if opening.gap != EdgeGap::DoubleDoor as i32 {
            continue;
        }
        let leaves = openings
            .iter()
            .filter(|other| {
                other.gap == opening.gap
                    && other.storey == opening.storey
                    && other.side == opening.side
                    && (other.x - opening.x).abs() + (other.y - opening.y).abs() == 1
            })
            .count();
        if leaves != 1 {
            return Err(fault(
                key(&format!("openings.{at}.gap")),
                "is a double door's leaf with no one other leaf beside it",
            ));
        }
    }
    if let Some((at, bays)) = arcades(&openings, EdgeGap::Arch).find(|(_, bays)| bays % 3 != 0) {
        return Err(fault(
            key(&format!("openings.{at}.gap")),
            &format!("begins an arcade of {bays} bays: an arch spans three"),
        ));
    }
    if let Some((at, bays)) = arcades(&openings, EdgeGap::GreatArch)
        .find(|(at, bays)| *bays != GREAT_ARCH_BAYS || openings[*at].storey != 0)
    {
        return Err(fault(
            key(&format!("openings.{at}.gap")),
            &format!(
                "begins a great arch of {bays} bays: one spans {GREAT_ARCH_BAYS}, on the ground"
            ),
        ));
    }

    let shape = coded(name, row, &key("roof.shape"), "ROOF_SHAPE", |said| {
        RoofShape::from_str_name(said).map(|it| it as i32)
    })?;
    let flat = shape == RoofShape::Flat as i32;
    if shape == RoofShape::Lean as i32 || shape == RoofShape::Spire as i32 {
        return Err(fault(
            key("roof.shape"),
            "is a section's shape, not a whole roof's",
        ));
    }
    let roof = LayoutRoof {
        shape,
        material: match (flat, row.get(&key("roof.material"))) {
            (true, None) => 0,
            _ => coded(name, row, &key("roof.material"), "ROOF_MATERIAL", |said| {
                RoofMaterial::from_str_name(said).map(|it| it as i32)
            })?,
        },
        ridge: match (flat, row.get(&key("roof.ridge"))) {
            (true, None) => 0,
            _ => coded(name, row, &key("roof.ridge"), "RIDGE_AXIS", |said| {
                RidgeAxis::from_str_name(said).map(|it| it as i32)
            })?,
        },
    };

    let (wide_x, deep_y) = extent(&rooms);
    let mut roof_sections = Vec::new();
    for at in items(row, &key("roof_sections")) {
        let section = LayoutRoofSection {
            shape: coded(name, row, &format!("{at}.shape"), "ROOF_SHAPE", |said| {
                RoofShape::from_str_name(said).map(|it| it as i32)
            })?,
            material: coded(
                name,
                row,
                &format!("{at}.material"),
                "ROOF_MATERIAL",
                |said| RoofMaterial::from_str_name(said).map(|it| it as i32),
            )?,
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            w: wide(name, row, &format!("{at}.w"))?,
            d: wide(name, row, &format!("{at}.d"))?,
            storey: required(name, row, &format!("{at}.storey"), 1)?,
            ridge: row
                .get(&format!("{at}.ridge"))
                .is_some()
                .then(|| {
                    coded(name, row, &format!("{at}.ridge"), "RIDGE_AXIS", |said| {
                        RidgeAxis::from_str_name(said).map(|it| it as i32)
                    })
                })
                .transpose()?,
            face: row
                .get(&format!("{at}.face"))
                .is_some()
                .then(|| side(name, row, &format!("{at}.face")))
                .transpose()?,
        };
        let shape = RoofShape::try_from(section.shape).unwrap_or_default();
        match (shape, section.ridge.is_some(), section.face.is_some()) {
            (RoofShape::Gable, true, false)
            | (RoofShape::Lean, false, true)
            | (RoofShape::Spire, false, false) => {}
            (RoofShape::Flat, ..) => {
                return Err(fault(
                    format!("{at}.shape"),
                    "is no roof: leave the section out",
                ));
            }
            _ => {
                return Err(fault(
                    at.clone(),
                    "is a gable with a ridge, a lean-to with a face, or a spire with neither",
                ));
            }
        }
        if section.x + section.w > wide_x || section.y + section.d > deep_y {
            return Err(fault(at.clone(), "runs past the footprint"));
        }
        if section.storey > storeys {
            return Err(fault(
                format!("{at}.storey"),
                "is over the top of the building",
            ));
        }
        let under = (section.y..section.y + section.d)
            .flat_map(|y| (section.x..section.x + section.w).map(move |x| (x, y)))
            .find(|&(x, y)| {
                let reach = top(x, y);
                let below = Some(section.storey - 1);
                match shape {
                    RoofShape::Spire => reach != below && reach != Some(section.storey),
                    _ => reach != below,
                }
            });
        if let Some((x, y)) = under {
            return Err(fault(
                format!("{at}.storey"),
                &format!("does not sit on the top of the walls at ({x}, {y})"),
            ));
        }
        roof_sections.push(section);
    }
    if roof_sections.is_empty() {
        let tops = rooms.iter().flat_map(|room| {
            (room.y..room.y + room.d)
                .flat_map(move |y| (room.x..room.x + room.w).map(move |x| (x, y)))
        });
        for (x, y) in tops {
            let open = rooms.iter().any(|room| {
                room.purpose == walk
                    && stands_in(room, room.storey, x, y)
                    && top(x, y) == Some(room.storey)
            });
            if flat && !open {
                return Err(fault(
                    key("roof.shape"),
                    &format!("is flat, and ({x}, {y}) is roofed by no walk"),
                ));
            }
            if !flat && open {
                return Err(fault(
                    key("roof.shape"),
                    &format!(
                        "is a {} over the walk at ({x}, {y})",
                        row.get(&key("roof.shape")).unwrap_or_default()
                    ),
                ));
            }
        }
    }

    let mut furnish: Vec<LayoutFurnish> = Vec::new();
    for at in items(row, &key("furnish")) {
        let piece = LayoutFurnish {
            storey: floor(name, row, &format!("{at}.storey"))?,
            piece: piece(name, row, &format!("{at}.piece"))?,
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
        };
        if !floor_at(piece.storey, piece.x, piece.y) {
            return Err(fault(at.clone(), "stands on a tile no floor has"));
        }
        if furnish
            .iter()
            .any(|other| (other.storey, other.x, other.y) == (piece.storey, piece.x, piece.y))
        {
            return Err(fault(at.clone(), "stands on a tile another piece has"));
        }
        furnish.push(piece);
    }

    let mut stairs: Vec<LayoutStair> = Vec::new();
    for at in items(row, &key("stairs")) {
        let from = floor(name, row, &format!("{at}.from"))?;
        if from + 1 >= storeys {
            return Err(fault(
                format!("{at}.from"),
                "climbs to a storey with no rooms",
            ));
        }
        let kind = match row.get(&format!("{at}.kind")) {
            None => StairKind::Straight as i32,
            Some(_) => coded(name, row, &format!("{at}.kind"), "STAIR_KIND", |said| {
                StairKind::from_str_name(said).map(|it| it as i32)
            })?,
        };
        if kind != StairKind::Straight as i32 {
            return Err(fault(
                format!("{at}.kind"),
                "is not drawn yet: a flight is straight",
            ));
        }
        let wide = count(name, row, &format!("{at}.wide"), 1)?.or(Some(FLIGHT_WIDE));
        let lore = row.get(&format!("{at}.lore")).map(str::to_string);
        if wide < Some(FLIGHT_WIDE) && lore.is_none() {
            return Err(fault(
                format!("{at}.wide"),
                "is narrower than a flight is: its lore says why",
            ));
        }
        let stair = match row.get(&format!("{at}.along")) {
            Some(_) => {
                let along = LayoutSide::try_from(side(name, row, &format!("{at}.along"))?)
                    .unwrap_or_default();
                if ["x", "y", "climbs"]
                    .iter()
                    .any(|field| row.get(&format!("{at}.{field}")).is_some())
                {
                    return Err(fault(
                        at.clone(),
                        "is placed by its wall or by its tile, not both",
                    ));
                }
                let wanted = LayoutStair {
                    from,
                    wide,
                    kind: Some(kind),
                    lore,
                    ..Default::default()
                };
                let room = Room {
                    rooms: &rooms,
                    openings: &openings,
                    furnish: &furnish,
                    stairs: &stairs,
                };
                room.along(wanted, along).ok_or_else(|| {
                    fault(
                        format!("{at}.along"),
                        "has no room along that wall for the flight and its landings",
                    )
                })?
            }
            None => LayoutStair {
                from,
                x: placed(name, row, &format!("{at}.x"))?,
                y: placed(name, row, &format!("{at}.y"))?,
                climbs: side(name, row, &format!("{at}.climbs"))?,
                wide,
                kind: Some(kind),
                lore,
            },
        };
        if flight(&stair)
            .iter()
            .any(|&(x, y)| !floor_at(stair.from, x, y))
        {
            return Err(fault(at.clone(), "has a tile no floor has"));
        }
        stairs.push(stair);
    }

    let mut outside = Vec::new();
    for at in items(row, &key("outside")) {
        outside.push(LayoutOutside {
            kind: coded(name, row, &format!("{at}.kind"), "OUTSIDE_KIND", |said| {
                OutsideKind::from_str_name(said).map(|it| it as i32)
            })?,
            piece: piece(name, row, &format!("{at}.piece"))?,
            x: within(name, row, &format!("{at}.x"), wide_x as f32)?,
            y: within(name, row, &format!("{at}.y"), deep_y as f32)?,
            z: row
                .get(&format!("{at}.z"))
                .is_some()
                .then(|| point(name, row, &format!("{at}.z")))
                .transpose()?,
        });
    }

    let forecourt = row
        .get(&key("forecourt"))
        .is_some()
        .then(|| {
            coded(name, row, &key("forecourt"), "PAVING", |said| {
                Paving::from_str_name(said).map(|it| it as i32)
            })
        })
        .transpose()?;

    Ok(BuildingLayout {
        rooms,
        openings,
        stairs,
        walls,
        roof: Some(roof),
        furnish,
        outside,
        roof_sections,
        forecourt,
    })
}

/// How many tiles across a flight is unless its row says otherwise, and the
/// least it is without a reason in its lore: two abreast.
const FLIGHT_WIDE: i32 = 2;

/// What a flight placed by its wall has to fit round.
struct Room<'a> {
    rooms: &'a [LayoutRoom],
    openings: &'a [LayoutOpening],
    furnish: &'a [LayoutFurnish],
    stairs: &'a [LayoutStair],
}

impl Room<'_> {
    /// The first spot, from the south-west, where `wanted` runs along the
    /// `along` wall of its storey: on one room's floor with the wall beside
    /// it, a clear tile before each foot and after each top, the storey above
    /// one room over it, and no piece, gap or other flight in its way.
    fn along(&self, wanted: LayoutStair, along: LayoutSide) -> Option<LayoutStair> {
        let (w, d) = self.rooms.iter().fold((0, 0), |(w, d), room| {
            (w.max(room.x + room.w), d.max(room.y + room.d))
        });
        let ways = [clockwise(along), opposite(clockwise(along))];
        ways.into_iter()
            .flat_map(|climbs| (0..d).flat_map(move |y| (0..w).map(move |x| (x, y, climbs))))
            .map(|(x, y, climbs)| LayoutStair {
                x,
                y,
                climbs: climbs as i32,
                ..wanted.clone()
            })
            .find(|stair| self.fits(stair, along))
    }

    fn fits(&self, stair: &LayoutStair, along: LayoutSide) -> bool {
        let from = stair.from;
        let climbs = LayoutSide::try_from(stair.climbs).unwrap_or_default();
        let tiles = flight(stair);
        let on = |storey: i32, (x, y): (i32, i32)| {
            self.rooms
                .iter()
                .position(|room| room.storey == storey && stands_in(room, storey, x, y))
        };
        let over = |(x, y): (i32, i32)| {
            self.rooms
                .iter()
                .position(|room| stands_in(room, from + 1, x, y))
        };
        let Some(room) = on(from, tiles[0]) else {
            return false;
        };
        let Some(above) = over(tiles[0]) else {
            return false;
        };
        let wide = stair.wide.unwrap_or(1) as usize;
        let feet = &tiles[..wide];
        let tops = &tiles[tiles.len() - wide..];
        let before: Vec<(i32, i32)> = feet.iter().map(|&t| beyond(t, opposite(climbs))).collect();
        let after: Vec<(i32, i32)> = tops.iter().map(|&t| beyond(t, climbs)).collect();
        let furnished = |storey: i32, (x, y): (i32, i32)| {
            self.furnish
                .iter()
                .any(|piece| (piece.storey, piece.x, piece.y) == (storey, x, y))
        };
        let others = |storey: i32| {
            self.stairs
                .iter()
                .filter(move |other| other.from == storey)
                .flat_map(flight)
                .collect::<Vec<_>>()
        };
        let (beside, below, upon) = (others(from), others(from - 1), others(from + 1));
        // A way through a wall beside the flight, never a window in it.
        let gapped = |storey: i32, tile: (i32, i32)| {
            self.openings.iter().any(|gap| {
                let side = LayoutSide::try_from(gap.side).unwrap_or_default();
                gap.storey == storey
                    && walked(gap.gap)
                    && ((gap.x, gap.y) == tile || beyond((gap.x, gap.y), side) == tile)
            })
        };
        tiles.iter().all(|&t| {
            on(from, t) == Some(room)
                && over(t) == Some(above)
                && (tiles.contains(&beyond(t, along)) || on(from, beyond(t, along)) != Some(room))
                && !furnished(from, t)
                && !furnished(from + 1, t)
                && !gapped(from, t)
                && !gapped(from + 1, t)
                && !beside.contains(&t)
                && !below.contains(&t)
                && !upon.contains(&t)
        }) && before.iter().all(|&t| {
            on(from, t) == Some(room)
                && !furnished(from, t)
                && !beside.contains(&t)
                && !below.contains(&t)
        }) && after.iter().all(|&t| {
            on(from + 1, t) == Some(above) && !furnished(from + 1, t) && !upon.contains(&t)
        })
    }
}

/// Bays a great arch spans: a city gate's passage, two wagons abreast, as the
/// kit draws it in one.
pub const GREAT_ARCH_BAYS: usize = 15;

/// Each arcade -- a run of `kind` side by side along one wall -- by the
/// opening it begins at and how many bays it has.
fn arcades(openings: &[LayoutOpening], kind: EdgeGap) -> impl Iterator<Item = (usize, usize)> + '_ {
    let arch = kind as i32;
    let along = |opening: &LayoutOpening| match LayoutSide::try_from(opening.side) {
        Ok(LayoutSide::North | LayoutSide::South) => (opening.x, opening.y, 1, 0),
        _ => (opening.y, opening.x, 0, 1),
    };
    openings
        .iter()
        .enumerate()
        .filter(move |(_, opening)| opening.gap == arch)
        .filter(move |(_, opening)| {
            let (_, _, dx, dy) = along(opening);
            !openings.iter().any(|other| {
                other.gap == arch
                    && other.storey == opening.storey
                    && other.side == opening.side
                    && (other.x + dx, other.y + dy) == (opening.x, opening.y)
            })
        })
        .map(move |(at, first)| {
            let (_, _, dx, dy) = along(first);
            let bays = (0..)
                .take_while(|n| {
                    openings.iter().any(|other| {
                        other.gap == arch
                            && other.storey == first.storey
                            && other.side == first.side
                            && (other.x, other.y) == (first.x + dx * n, first.y + dy * n)
                    })
                })
                .count();
            (at, bays)
        })
}

/// A settlement's site, read as written. What it says is checked once every
/// row is read, by [`settle`].
pub fn site(name: &str, row: &Front, base: &str) -> Result<SettlementLayout, Fault> {
    let key = |field: &str| format!("{base}.{field}");

    let mode = coded(
        name,
        row,
        &key("placement.mode"),
        "PLACEMENT_MODE",
        |said| PlacementMode::from_str_name(said).map(|it| it as i32),
    )?;
    if mode == PlacementMode::Generated as i32 {
        return Err(Fault::Malformed(
            name.to_string(),
            key("placement.mode"),
            "is generated, and a row is a place someone wrote down: fixed".to_string(),
        ));
    }
    let placement = SettlementPlacement {
        mode,
        x: int(name, row, &key("placement.x"))?
            .ok_or_else(|| Fault::Missing(name.to_string(), key("placement.x")))?,
        y: int(name, row, &key("placement.y"))?
            .ok_or_else(|| Fault::Missing(name.to_string(), key("placement.y")))?,
        region: None,
    };
    let width = wide(name, row, &key("width"))?;
    let depth = wide(name, row, &key("depth"))?;

    let mut lots: Vec<SettlementLot> = Vec::new();
    for at in items(row, &key("lots")) {
        lots.push(SettlementLot {
            id: piece(name, row, &format!("{at}.id"))?,
            building_ref: row
                .get(&format!("{at}.building_ref"))
                .map(str::to_string)
                .ok_or_else(|| Fault::Missing(name.to_string(), format!("{at}.building_ref")))?,
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            facing: side(name, row, &format!("{at}.facing"))?,
            terrace: row
                .get(&format!("{at}.terrace"))
                .is_some()
                .then(|| piece(name, row, &format!("{at}.terrace")))
                .transpose()?,
            for_sale: truth(name, row, &format!("{at}.for_sale"))?,
        });
    }

    let mut walls = Vec::new();
    for at in items(row, &key("walls")) {
        walls.push(WallRun {
            x0: placed(name, row, &format!("{at}.x0"))?,
            y0: placed(name, row, &format!("{at}.y0"))?,
            x1: placed(name, row, &format!("{at}.x1"))?,
            y1: placed(name, row, &format!("{at}.y1"))?,
            storeys: count(name, row, &format!("{at}.storeys"), 1)?,
            walk: row.flag(&format!("{at}.walk")).ok_or_else(|| {
                Fault::Malformed(
                    name.to_string(),
                    format!("{at}.walk"),
                    "is not true or false".to_string(),
                )
            })?,
            name: row.get(&format!("{at}.name")).map(str::to_string),
        });
    }

    let mut grounds = Vec::new();
    for at in items(row, &key("grounds")) {
        grounds.push(GroundArea {
            kind: coded(name, row, &format!("{at}.kind"), "GROUND_KIND", |said| {
                GroundKind::from_str_name(said).map(|it| it as i32)
            })?,
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            w: wide(name, row, &format!("{at}.w"))?,
            d: wide(name, row, &format!("{at}.d"))?,
            name: row.get(&format!("{at}.name")).map(str::to_string),
            fence: fence(name, row, &format!("{at}.fence"))?,
            span: row
                .get(&format!("{at}.span"))
                .is_some()
                .then(|| side(name, row, &format!("{at}.span")))
                .transpose()?,
            depth: count(name, row, &format!("{at}.depth"), 1)?,
            bridge: row
                .get(&format!("{at}.bridge"))
                .is_some()
                .then(|| piece(name, row, &format!("{at}.bridge")))
                .transpose()?,
            farm: row.get(&format!("{at}.farm")).map(str::to_string),
        });
    }
    for (n, ground) in grounds.iter().enumerate() {
        let Some(farm) = &ground.farm else {
            continue;
        };
        let at = format!("{}.{n}.farm", key("grounds"));
        if ground.kind != GroundKind::Garden as i32 {
            return Err(Fault::Malformed(
                name.to_string(),
                at,
                "is on ground that is not a garden".to_string(),
            ));
        }
        if !lots.iter().any(|lot| lot.id == *farm) {
            return Err(Fault::Malformed(
                name.to_string(),
                at,
                format!("names '{farm}', which is none of its lots"),
            ));
        }
    }

    let mut props = Vec::new();
    for at in items(row, &key("props")) {
        props.push(GroundProp {
            piece: piece(name, row, &format!("{at}.piece"))?,
            x: point(name, row, &format!("{at}.x"))?,
            y: point(name, row, &format!("{at}.y"))?,
            z: row
                .get(&format!("{at}.z"))
                .map(|said| {
                    said.parse::<f32>().map_err(|_| {
                        Fault::Malformed(
                            name.to_string(),
                            format!("{at}.z"),
                            format!("is '{said}', not a number"),
                        )
                    })
                })
                .transpose()?,
        });
    }

    let mut gates = Vec::new();
    for at in items(row, &key("gates")) {
        gates.push(LayoutGate {
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            w: wide(name, row, &format!("{at}.w"))?,
            d: wide(name, row, &format!("{at}.d"))?,
            name: row.get(&format!("{at}.name")).map(str::to_string),
            opens_for: row
                .get(&format!("{at}.opens_for"))
                .map(str::to_string)
                .ok_or_else(|| Fault::Missing(name.to_string(), format!("{at}.opens_for")))?,
        });
    }

    let mut terraces = Vec::new();
    for at in items(row, &key("terraces")) {
        terraces.push(SettlementTerrace {
            x: placed(name, row, &format!("{at}.x"))?,
            y: placed(name, row, &format!("{at}.y"))?,
            w: wide(name, row, &format!("{at}.w"))?,
            d: wide(name, row, &format!("{at}.d"))?,
            level: int(name, row, &format!("{at}.level"))?
                .ok_or_else(|| Fault::Missing(name.to_string(), format!("{at}.level")))?,
        });
    }

    let sold_at = row.get(&key("sold_at")).map(str::to_string);
    if let Some(at) = &sold_at
        && !lots.iter().any(|lot| lot.id == *at)
    {
        return Err(Fault::Malformed(
            name.to_string(),
            key("sold_at"),
            format!("names '{at}', which is none of its lots"),
        ));
    }
    Ok(SettlementLayout {
        placement: Some(placement),
        width,
        depth,
        lots,
        grounds,
        props,
        walls,
        wall_storeys: count(name, row, &key("wall_storeys"), 1)?,
        gates,
        terraces,
        sold_at,
    })
}

fn fence(name: &str, row: &Front, base: &str) -> Result<Option<GroundFence>, Fault> {
    if !row.keys().any(|key| key.starts_with(&format!("{base}."))) {
        return Ok(None);
    }
    let gates = items(row, &format!("{base}.gates"))
        .map(|at| {
            Ok(FenceGate {
                side: side(name, row, &format!("{at}.side"))?,
                at: placed(name, row, &format!("{at}.at"))?,
            })
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    Ok(Some(GroundFence { gates }))
}

/// A faction: who a settlement can be held by, and the colours it flies.
/// Its banner is the three colours a flag is painted in, so all three are
/// asked for: a banner short of one is painted in a colour nobody chose.
/// Written as `heraldry`, since Starlight keeps a page's `banner` for its own.
pub fn faction(name: &str, row: &Front) -> Result<Faction, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let government = coded(name, row, "government", "GOVERNMENT_TYPE", |said| {
        GovernmentType::from_str_name(said).map(|it| it as i32)
    })?;
    Ok(Faction {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        short_name: row.get("short_name").map(str::to_string),
        description: row.get("description").map(str::to_string),
        government,
        banner: Some(Banner {
            primary: Some(colour(name, row, "heraldry.primary")?),
            secondary: Some(colour(name, row, "heraldry.secondary")?),
            tertiary: Some(colour(name, row, "heraldry.tertiary")?),
            sigil_ref: row.get("heraldry.sigil_ref").map(str::to_string),
            motto: row.get("heraldry.motto").map(str::to_string),
            crest_pattern: row.get("heraldry.crest_pattern").map(str::to_string),
            ..Default::default()
        }),
        capital_settlement_ref: row.get("capital_settlement_ref").map(str::to_string),
        hostile_faction_refs: (0..)
            .map_while(|at| row.get(&format!("hostile_faction_refs.{at}")))
            .map(str::to_string)
            .collect(),
        ..Default::default()
    })
}

pub(crate) fn colour(name: &str, row: &Front, key: &str) -> Result<Color, Fault> {
    let said = row
        .get(key)
        .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
    hex(said).ok_or_else(|| {
        Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!("{said:?} is not a #rrggbb colour"),
        )
    })
}

/// A `#rrggbb` colour, each channel a byte over 255, so a painter that reads
/// it back to bytes gets the bytes written.
pub(crate) fn hex(said: &str) -> Option<Color> {
    let hex = said
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.is_ascii())?;
    let byte = |at: usize| {
        u8::from_str_radix(&hex[at..at + 2], 16)
            .ok()
            .map(|byte| f32::from(byte) / 255.0)
    };
    Some(Color {
        r: byte(0)?,
        g: byte(2)?,
        b: byte(4)?,
        a: None,
    })
}

/// Every settlement held by a faction there is, and every faction's capital
/// a settlement there is: a city held by nobody named would fly no flag, and
/// a war over it would have no side to lose it.
fn held(defs: &[WorldObjectDef], factions: &[Faction]) -> Result<(), Fault> {
    let named = |slug: &str| factions.iter().any(|faction| faction.r#ref == slug);
    for def in defs {
        if let Some(slug) = &def.faction_ref
            && !named(slug)
        {
            return Err(Fault::Malformed(
                def.r#ref.clone(),
                "faction_ref".to_string(),
                format!("names no faction row {slug:?}"),
            ));
        }
    }
    for faction in factions {
        if let Some(slug) = &faction.capital_settlement_ref
            && !defs
                .iter()
                .any(|def| &def.r#ref == slug && def.settlement_layout.is_some())
        {
            return Err(Fault::Malformed(
                faction.r#ref.clone(),
                "capital_settlement_ref".to_string(),
                format!("names no settlement row {slug:?}"),
            ));
        }
    }
    Ok(())
}

/// Every settlement's site put through [`check_site`] against the buildings
/// its lots name. Only answerable once every row is read.
fn settle(defs: &[WorldObjectDef]) -> Result<(), Fault> {
    let layouts: BTreeMap<&str, &BuildingLayout> = defs
        .iter()
        .filter_map(|def| Some((def.r#ref.as_str(), def.layout.as_ref()?)))
        .collect();
    for def in defs {
        let Some(site) = &def.settlement_layout else {
            continue;
        };
        check_site(site, |slug| layouts.get(slug).copied()).map_err(|fault| {
            Fault::Malformed(
                def.r#ref.clone(),
                format!("settlement_layout.{}", fault.field),
                fault.why,
            )
        })?;
    }
    Ok(())
}

/// Whether two rooms take a tile in common, whatever their storeys.
fn meet(a: &LayoutRoom, b: &LayoutRoom) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.d && b.y < a.y + a.d
}

/// Whether two rooms take a tile in common on a storey both stand through.
fn overlaps(a: &LayoutRoom, b: &LayoutRoom) -> bool {
    a.storey < b.storey + height(b) && b.storey < a.storey + height(a) && meet(a, b)
}

/// Whether two gaps are in one edge, named from either side of it.
fn same_edge(a: &LayoutOpening, b: &LayoutOpening) -> bool {
    let side = |said: i32| LayoutSide::try_from(said).unwrap_or_default();
    a.storey == b.storey
        && (((a.x, a.y, a.side) == (b.x, b.y, b.side))
            || (beyond((a.x, a.y), side(a.side)) == (b.x, b.y)
                && crate::site::opposite(side(a.side)) == side(b.side)))
}

/// A row's `extensions:`, as protobuf has them: a list of `{ key,
/// string_value | int_value | float_value | bool_value }`, the oneof's member
/// beside its key. Where a row needs data the schema has no field for yet
/// (a place's anchor on the planet, a landmark's region in its scene), it
/// goes here until it earns one.
fn extensions(name: &str, row: &Front) -> Result<Vec<Extension>, Fault> {
    items(row, "extensions")
        .map(|at| {
            let key = row
                .get(&format!("{at}.key"))
                .ok_or_else(|| Fault::Missing(name.to_string(), format!("{at}.key")))?
                .trim_matches(['\'', '"'])
                .to_string();
            let said = |kind: &str| {
                row.get(&format!("{at}.{kind}"))
                    .map(|v| v.trim_matches(['\'', '"']))
            };
            let bad = |kind: &str| {
                Fault::Malformed(
                    name.to_string(),
                    format!("{at}.{kind}"),
                    "does not read as one".to_string(),
                )
            };
            let value = if let Some(v) = said("string_value") {
                extension::Value::StringValue(v.to_string())
            } else if let Some(v) = said("int_value") {
                extension::Value::IntValue(v.parse().map_err(|_| bad("int_value"))?)
            } else if let Some(v) = said("float_value") {
                extension::Value::FloatValue(v.parse().map_err(|_| bad("float_value"))?)
            } else if let Some(v) = said("bool_value") {
                extension::Value::BoolValue(v.parse().map_err(|_| bad("bool_value"))?)
            } else {
                return Err(Fault::Missing(
                    name.to_string(),
                    format!("{at}.string_value"),
                ));
            };
            Ok(Extension {
                key,
                value: Some(value),
            })
        })
        .collect()
}

/// The keys of each item of the list at `base`, in order.
fn items<'a>(row: &'a Front, base: &'a str) -> impl Iterator<Item = String> + 'a {
    (0..)
        .map(move |at| format!("{base}.{at}"))
        .take_while(|item| {
            let open = format!("{item}.");
            row.keys().any(|key| key.starts_with(&open))
        })
}

/// An enum field, which has to be one of its values and not the unspecified
/// one: a room for nothing is a room no rule knows the size of.
fn coded(
    name: &str,
    row: &Front,
    key: &str,
    prefix: &str,
    code: impl Fn(&str) -> Option<i32>,
) -> Result<i32, Fault> {
    let said = row
        .get(key)
        .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
    spelled(name, key, said, prefix, code)
}

fn spelled(
    name: &str,
    key: &str,
    said: &str,
    prefix: &str,
    code: impl Fn(&str) -> Option<i32>,
) -> Result<i32, Fault> {
    code(&format!(
        "{prefix}_{}",
        said.replace('-', "_").to_uppercase()
    ))
    .filter(|code| *code != 0)
    .ok_or_else(|| Fault::Uncodified(name.to_string(), key.to_string(), said.to_string()))
}

fn side(name: &str, row: &Front, key: &str) -> Result<i32, Fault> {
    coded(name, row, key, "LAYOUT_SIDE", |said| {
        LayoutSide::from_str_name(said).map(|it| it as i32)
    })
}

/// A whole number, absent allowed.
fn int(name: &str, row: &Front, key: &str) -> Result<Option<i32>, Fault> {
    let Some(said) = row.get(key) else {
        return Ok(None);
    };
    said.parse::<i32>().map(Some).map_err(|_| {
        Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!("is '{said}', not a whole number"),
        )
    })
}

/// `true` or `false`, absent allowed.
fn truth(name: &str, row: &Front, key: &str) -> Result<Option<bool>, Fault> {
    let Some(said) = row.get(key) else {
        return Ok(None);
    };
    said.parse::<bool>().map(Some).map_err(|_| {
        Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!("is '{said}', not true or false"),
        )
    })
}

/// A whole number at least `least`, absent allowed.
fn count(name: &str, row: &Front, key: &str, least: i32) -> Result<Option<i32>, Fault> {
    match int(name, row, key)? {
        Some(n) if n < least => Err(Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!("is {n}, under {least}"),
        )),
        n => Ok(n),
    }
}

fn required(name: &str, row: &Front, key: &str, least: i32) -> Result<i32, Fault> {
    count(name, row, key, least)?.ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
}

/// A storey, the ground's nought.
fn floor(name: &str, row: &Front, key: &str) -> Result<i32, Fault> {
    required(name, row, key, 0)
}

/// A tile in the thing's own frame, which starts at its south-west corner.
fn placed(name: &str, row: &Front, key: &str) -> Result<i32, Fault> {
    required(name, row, key, 0)
}

/// A length in tiles, which is at least one.
fn wide(name: &str, row: &Front, key: &str) -> Result<i32, Fault> {
    required(name, row, key, 1)
}

/// A point in the thing's own frame, from nought to `most`.
fn within(name: &str, row: &Front, key: &str, most: f32) -> Result<f32, Fault> {
    let said = row
        .get(key)
        .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
    said.parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && (0.0..=most).contains(n))
        .ok_or_else(|| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("is '{said}', not a point from 0 to {most}"),
            )
        })
}

/// A point at or past nought, how far past is the site's to say.
fn point(name: &str, row: &Front, key: &str) -> Result<f32, Fault> {
    within(name, row, key, f32::MAX).map_err(|_| {
        Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!(
                "is '{}', not a number at or past nought",
                row.get(key).unwrap_or_default()
            ),
        )
    })
}

/// A kit piece or an id: a bare name, which is all a lookup by it can match.
fn piece(name: &str, row: &Front, key: &str) -> Result<String, Fault> {
    let said = row
        .get(key)
        .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
    if said.is_empty()
        || !said
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Err(Fault::Malformed(
            name.to_string(),
            key.to_string(),
            format!("is '{said}', not a bare lowercase name"),
        ));
    }
    Ok(said.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::map::v1::MapRegistry;
    use prost::Message;

    fn registry() -> MapRegistry {
        MapRegistry::decode(crate::MAPDB).expect("the baked map registry decodes")
    }

    #[test]
    fn the_sun_home_its_moon_and_ochre_are_rows() {
        let registry = registry();
        let refs: Vec<_> = registry
            .bodies
            .iter()
            .map(|body| body.r#ref.as_str())
            .collect();
        assert_eq!(refs, ["home", "moon", "ochre", "sun"]);
        let body = |r: &str| registry.bodies.iter().find(|body| body.r#ref == r).unwrap();
        assert!(body("home").home && body("home").look.as_ref().unwrap().mapped);
        assert_eq!(body("sun").kind(), BodyKind::Star);
        assert_eq!(body("moon").parent_ref.as_deref(), Some("home"));
        assert_eq!(body("moon").orbit.unwrap().semi_major_m, 384_400_000.0);
        assert_eq!(body("ochre").at.unwrap().z, -210_000_000.0);
    }

    fn body(r: &str, extra: &str) -> (String, String) {
        (
            r.to_string(),
            format!("---\nref: \"{r}\"\nname: \"{r}\"\n{extra}\n---\n"),
        )
    }

    #[test]
    fn a_body_the_game_cannot_place_or_light_is_refused() {
        let sun = body("sun", "kind: star\nradius_m: 1\nlight:\n    lux_at_au: 1");
        let home = body(
            "home",
            "kind: planet\nparent_ref: sun\nhome: true\nradius_m: 1\nspin:\n    day_seconds: 1",
        );
        let orbit = "orbit:\n    semi_major_m: 1\n    period_days: 1";
        let moon = body(
            "moon",
            &format!("kind: moon\nparent_ref: home\nradius_m: 1\n{orbit}"),
        );
        assert!(bodies(&[sun.clone(), home.clone(), moon]).is_ok());
        let wrongs = [
            body("rock", "kind: moon\nparent_ref: home\nradius_m: 1"),
            body(
                "rock",
                "kind: moon\nparent_ref: nowhere\nradius_m: 1\nat:\n    x: 1",
            ),
            body(
                "rock",
                "kind: planet\nparent_ref: sun\nhome: true\nradius_m: 1",
            ),
            body(
                "rock",
                "kind: moon\nparent_ref: home\nradius_m: 1\nat:\n    x: 1",
            ),
            body(
                "rock",
                &format!("kind: planet\nparent_ref: sun\nradius_m: 1\nat:\n    x: 1\n{orbit}"),
            ),
            body(
                "rock",
                &format!("kind: moon\nparent_ref: sun\nradius_m: 1\n{orbit}"),
            ),
            body(
                "rock",
                &format!(
                    "kind: moon\nparent_ref: home\nradius_m: 1\n{orbit}\n    inclination_deg: 5"
                ),
            ),
            body("rock", "kind: star\nradius_m: 1\nlight:\n    lux_at_au: 1"),
        ];
        for wrong in wrongs {
            assert!(bodies(&[sun.clone(), home.clone(), wrong]).is_err());
        }
        let dark = body("sun", "kind: star\nradius_m: 1");
        let still = body(
            "home",
            "kind: planet\nparent_ref: sun\nhome: true\nradius_m: 1",
        );
        assert!(bodies(&[dark, home.clone()]).is_err());
        assert!(bodies(&[sun.clone(), still]).is_err());
    }

    /// The inn is the row the game asks most of -- where to sleep, where to
    /// eat -- so it is read the whole way down: services, rooms, stair, roof.
    #[test]
    fn the_inn_is_read_with_its_rooms_and_what_it_offers() {
        let registry = registry();
        let inn = registry
            .object_defs
            .iter()
            .find(|def| def.r#ref == "inn")
            .expect("no inn");
        assert_eq!(inn.r#type, WorldObjectType::Building as i32);
        let sleep = inn
            .services
            .iter()
            .find(|service| service.kind == ServiceKind::Sleep as i32)
            .expect("an inn nobody sleeps at");
        assert!(sleep.capacity > 0);
        let layout = inn.layout.as_ref().expect("an inn with no layout");
        assert_eq!(extent(&layout.rooms), (12, 8));
        assert_eq!(
            layout.walls,
            [WallMaterial::Stone as i32, WallMaterial::TimberFrame as i32]
        );
        assert_eq!(layout.stairs[0].climbs, LayoutSide::North as i32);
        let roof = layout.roof.as_ref().expect("an inn with no roof");
        assert_eq!(roof.ridge, RidgeAxis::X as i32);
    }

    /// War Sim's battle ground reads whole: its rectangle, a line for each
    /// side, and the ford and woods painted on it.
    #[test]
    fn the_war_field_is_read_with_its_lines_ford_and_woods() {
        let registry = registry();
        let field = registry
            .object_defs
            .iter()
            .find(|def| def.r#ref == "war-field")
            .expect("no war field");
        assert_eq!(field.r#type, WorldObjectType::Field as i32);
        let layout = field.field_layout.as_ref().expect("a field with no layout");
        assert_eq!((layout.width, layout.depth), (60, 40));
        let mut sides: Vec<u32> = layout.lines.iter().map(|line| line.side).collect();
        sides.sort_unstable();
        assert_eq!(sides, [0, 1]);
        assert_eq!(layout.fords.len(), 1);
        assert_eq!(layout.woods.len(), 2);
    }

    fn field_row(layout: &str) -> Front {
        Front::nested(&format!(
            "---\nref: 'test-field'\nid: '01M80V5SR3053HE74KRY7BWQ3Q'\nname: 'Test'\n\
             type: 'field'\nfield_layout:\n    x: -10\n    y: -10\n    width: 20\n    \
             depth: 10\n    lines:\n        - {{ side: 0, x: 2, y: 5 }}\n        - \
             {{ side: 1, x: 18, y: 5 }}\n{layout}---\n"
        ))
    }

    #[test]
    fn a_field_painted_off_its_edge_or_twice_over_is_refused() {
        let fine = field_row("    fords:\n        - { x: 9, y: 0, w: 2, d: 10 }\n");
        assert!(read_row("test-field", &fine).is_ok());
        for (bad, why) in [
            (
                "    fords:\n        - { x: 19, y: 0, w: 2, d: 10 }\n",
                "off the edge",
            ),
            (
                "    fords:\n        - { x: 9, y: 0, w: 2, d: 10 }\n    woods:\n        - { x: 8, y: 2, w: 4, d: 4 }\n",
                "a ford under a wood",
            ),
        ] {
            assert!(
                matches!(
                    read_row("test-field", &field_row(bad)),
                    Err(Fault::Malformed(..))
                ),
                "{why} was let through"
            );
        }
        let one_sided = Front::nested(
            "---\nref: 'test-field'\nid: '01M80V5SR3053HE74KRY7BWQ3Q'\nname: 'Test'\n\
             type: 'field'\nfield_layout:\n    x: 0\n    y: 0\n    width: 20\n    depth: 10\n    \
             lines:\n        - { side: 0, x: 2, y: 5 }\n---\n",
        );
        assert!(
            read_row("test-field", &one_sided).is_err(),
            "a field with one side"
        );
    }

    #[test]
    fn a_field_terrace_off_the_cell_lines_or_the_field_is_refused() {
        let terrace = |at: &str| field_row(&format!("    terraces:\n        - {at}\n"));
        let fine = terrace("{ x: 2, y: 2, w: 16, d: 8, level: 2 }");
        let read = read_row("test-field", &fine).expect("an on-grid terrace is refused");
        let layout = read.field_layout.expect("a field with no layout");
        assert_eq!(layout.terraces.len(), 1);
        for (bad, why) in [
            ("{ x: 0, y: 2, w: 16, d: 8, level: 2 }", "an edge off grid"),
            (
                "{ x: 2, y: 2, w: 12, d: 8, level: 2 }",
                "a far edge off grid",
            ),
            ("{ x: 2, y: 2, w: 24, d: 8, level: 2 }", "off the field"),
            ("{ x: 2, y: 2, w: 16, d: 8 }", "no level"),
        ] {
            assert!(
                read_row("test-field", &terrace(bad)).is_err(),
                "{why} was let through"
            );
        }
    }

    /// A field names a farmhouse of its own row: a lot whose building works
    /// a plough.
    #[test]
    fn every_field_names_a_farm_of_its_own_row() {
        let registry = registry();
        let mut fields = 0;
        for site in registry
            .object_defs
            .iter()
            .filter_map(|def| def.settlement_layout.as_ref())
        {
            for farm in site
                .grounds
                .iter()
                .filter_map(|ground| ground.farm.as_ref())
            {
                fields += 1;
                let lot = site
                    .lots
                    .iter()
                    .find(|lot| lot.id == *farm)
                    .unwrap_or_else(|| panic!("{farm} is none of its row's lots"));
                let ploughs = registry
                    .object_defs
                    .iter()
                    .find(|def| def.r#ref == lot.building_ref)
                    .and_then(|def| def.layout.as_ref())
                    .is_some_and(|layout| {
                        layout.furnish.iter().any(|piece| piece.piece == "plough")
                    });
                assert!(ploughs, "{farm} ({}) works no plough", lot.building_ref);
            }
        }
        assert!(fields >= 3, "only {fields} fields name a farm");
    }

    #[test]
    fn every_lot_of_long_field_names_a_building_row() {
        let registry = registry();
        let site = registry
            .object_defs
            .iter()
            .find(|def| def.r#ref == "long-field-village")
            .and_then(|def| def.settlement_layout.as_ref())
            .expect("no Long Field");
        assert_eq!(site.lots.len(), 13);
        for lot in &site.lots {
            assert!(
                registry
                    .object_defs
                    .iter()
                    .any(|def| def.r#ref == lot.building_ref && def.layout.is_some()),
                "{} names no building",
                lot.id
            );
        }
        let garden = site
            .grounds
            .iter()
            .find(|ground| ground.kind == GroundKind::Garden as i32)
            .expect("no garden");
        assert_eq!(
            garden.fence.as_ref().map(|fence| fence.gates.len()),
            Some(1)
        );
    }

    #[test]
    fn a_new_gap_and_a_turned_ridge_are_read() {
        let registry = registry();
        let layout = |slug: &str| {
            registry
                .object_defs
                .iter()
                .find(|def| def.r#ref == slug)
                .and_then(|def| def.layout.clone())
                .unwrap_or_else(|| panic!("no {slug}"))
        };
        let smithy = layout("smithy");
        assert!(
            smithy
                .openings
                .iter()
                .any(|opening| opening.gap == EdgeGap::OpenBay as i32)
        );
        let bakery = layout("bakery");
        assert_eq!(
            bakery.roof.map(|roof| roof.ridge),
            Some(RidgeAxis::Y as i32)
        );
        let chapel = layout("chapel");
        assert_eq!(chapel.outside[0].kind, OutsideKind::Bellcote as i32);
    }

    const HUT: &str = "---\nref: 'hut'\nid: '01M30Y6N0GHQZNJZ606W2P2SW3'\nname: 'Hut'\n\
                       type: 'building'\nbuilding_layout:\n    walls: ['stone']\n    roof:\n        \
                       shape: 'gable'\n        material: 'thatch'\n        ridge: 'x'\n    \
                       rooms:\n        - { storey: 0, purpose: 'living', x: 0, y: 0, w: 4, d: 3 }\n";

    fn hut(extra: &str) -> Result<WorldObjectDef, Fault> {
        read_row("hut", &Front::nested(&format!("{HUT}{extra}---\n")))
    }

    #[test]
    fn a_plain_hut_reads() {
        let hut =
            hut("    openings:\n        - { storey: 0, x: 1, y: 0, side: 'south', gap: 'door' }\n")
                .expect("the hut reads");
        let layout = hut.layout.expect("a layout");
        assert_eq!(layout.openings[0].gap, EdgeGap::Door as i32);
        assert_eq!(extent(&layout.rooms), (4, 3));
    }

    #[test]
    fn a_layout_that_cannot_be_built_is_a_fault() {
        let malformed = |extra: &str, field: &str| match hut(extra) {
            Err(Fault::Malformed(row, said, _)) => {
                assert_eq!((row.as_str(), said.as_str()), ("hut", field), "{extra}")
            }
            other => panic!("{extra} read as {other:?}"),
        };
        malformed(
            "        - { storey: 0, purpose: 'kitchen', x: 3, y: 0, w: 2, d: 2 }\n",
            "building_layout.rooms.1",
        );
        malformed(
            "    openings:\n        - { storey: 0, x: 1, y: 1, side: 'north', gap: 'door' }\n        \
             - { storey: 0, x: 1, y: 2, side: 'south', gap: 'door' }\n",
            "building_layout.openings.0.side",
        );
        malformed(
            "    openings:\n        - { storey: 0, x: 1, y: 0, side: 'south', gap: 'door' }\n        \
             - { storey: 0, x: 1, y: -1, side: 'north', gap: 'window' }\n",
            "building_layout.openings.1.y",
        );
        malformed(
            "    openings:\n        - { storey: 0, x: 1, y: 0, side: 'south', gap: 'double_door' }\n",
            "building_layout.openings.0.gap",
        );
        malformed(
            "    furnish:\n        - { storey: 0, piece: 'hearth', x: 9, y: 0 }\n",
            "building_layout.furnish.0",
        );
        malformed(
            "    stairs:\n        - { from: 0, x: 0, y: 0, climbs: 'north' }\n",
            "building_layout.stairs.0.from",
        );
        assert_eq!(
            hut(
                "    openings:\n        - { storey: 0, x: 1, y: 0, side: 'south', gap: 'portal' }\n"
            )
            .unwrap_err(),
            Fault::Uncodified(
                "hut".into(),
                "building_layout.openings.0.gap".into(),
                "portal".into()
            )
        );
        assert_eq!(
            hut("    openings:\n        - { storey: 0, x: 1, y: 0, side: 'up', gap: 'door' }\n")
                .unwrap_err(),
            Fault::Uncodified(
                "hut".into(),
                "building_layout.openings.0.side".into(),
                "up".into()
            )
        );
    }

    #[test]
    fn a_lot_that_names_no_building_fails_the_bake() {
        let table = std::env::temp_dir().join(format!("mapdb-lot-{}", std::process::id()));
        std::fs::create_dir_all(&table).unwrap();
        std::fs::write(table.join("hut.mdx"), format!("{HUT}---\n")).unwrap();
        let site = |building: &str, x: i32| {
            format!(
                "---\nref: 'hamlet'\nid: '01M30Y6N0GHQZNJZ606W2P2SW4'\nname: 'Hamlet'\n\
                 type: 'settlement'\nsettlement_layout:\n    placement:\n        mode: 'fixed'\n        \
                 x: -4\n        y: 2\n    width: 10\n    depth: 6\n    lots:\n        \
                 - {{ id: 'one', building_ref: 'hut', x: 0, y: 0, facing: 'south' }}\n        \
                 - {{ id: 'two', building_ref: '{building}', x: {x}, y: 0, facing: 'south' }}\n---\n"
            )
        };
        let read = |text: String| {
            std::fs::write(table.join("hamlet.mdx"), text).unwrap();
            read(&table)
        };
        let fine = read(site("hut", 5)).expect("two huts side by side");
        assert_eq!(fine.object_defs.len(), 2);
        let nowhere = read(site("barn", 5)).unwrap_err();
        let crowded = read(site("hut", 2)).unwrap_err();
        let past = read(site("hut", 7)).unwrap_err();
        std::fs::remove_dir_all(&table).unwrap();
        assert!(
            matches!(&nowhere, Fault::Malformed(_, field, _) if field == "settlement_layout.lots.1.building_ref"),
            "{nowhere}"
        );
        assert!(
            matches!(&crowded, Fault::Malformed(_, _, why) if why.contains("overlaps")),
            "{crowded}"
        );
        assert!(
            matches!(&past, Fault::Malformed(_, _, why) if why.contains("past the site")),
            "{past}"
        );
    }

    #[test]
    fn a_layout_on_a_row_that_is_not_a_building_is_a_fault() {
        let row = Front::nested(&format!("{}---\n", HUT.replace("'building'", "'prop'")));
        assert!(matches!(
            read_row("hut", &row),
            Err(Fault::Malformed(_, field, _)) if field == "building_layout"
        ));
    }

    /// A building with `body` as its layout, every line indented under it.
    fn built(body: &str) -> Result<WorldObjectDef, Fault> {
        let body: String = body.lines().map(|line| format!("    {line}\n")).collect();
        read_row(
            "hut",
            &Front::nested(&format!(
                "---\nref: 'hut'\nid: '01M30Y6N0GHQZNJZ606W2P2SW3'\nname: 'Hut'\n\
                 type: 'building'\nbuilding_layout:\n{body}---\n"
            )),
        )
    }

    const KEEP: &str = "walls: ['stone']\nroof:\n    shape: 'flat'\nrooms:\n    \
        - { storey: 0, purpose: 'nave', x: 0, y: 0, w: 6, d: 3, height: 2 }\n    \
        - { storey: 0, purpose: 'living', x: 0, y: 3, w: 6, d: 3 }\n    \
        - { storey: 1, purpose: 'store', x: 0, y: 3, w: 6, d: 3 }\n    \
        - { storey: 2, purpose: 'walk', x: 0, y: 0, w: 6, d: 6 }\n\
        openings:\n    \
        - { storey: 0, x: 0, y: 0, side: 'south', gap: 'arch' }\n    \
        - { storey: 0, x: 1, y: 0, side: 'south', gap: 'arch' }\n    \
        - { storey: 0, x: 2, y: 0, side: 'south', gap: 'arch' }\n    \
        - { storey: 0, x: 4, y: 2, side: 'north', gap: 'open_bay' }\n    \
        - { storey: 1, x: 0, y: 1, side: 'west', gap: 'slit' }\n    \
        - { storey: 1, x: 5, y: 4, side: 'east', gap: 'door', onto_walk: true }\n\
        stairs:\n    - { from: 0, x: 1, y: 4, climbs: 'east' }\n    - { from: 1, x: 1, y: 4, climbs: 'east' }\n\
        outside:\n    - { kind: 'ornament', piece: 'flag_pole', x: 3.0, y: 3.0, z: 9.0 }\n";

    #[test]
    fn a_keep_with_a_tall_hall_a_walk_and_an_arcade_reads() {
        let keep = built(KEEP).unwrap_or_else(|fault| panic!("{fault}"));
        let layout = keep.layout.expect("a layout");
        assert_eq!(layout.rooms[0].height, Some(2));
        assert_eq!(layout.rooms[3].purpose, RoomPurpose::Walk as i32);
        assert_eq!(
            layout.roof.map(|roof| roof.shape),
            Some(RoofShape::Flat as i32)
        );
        assert_eq!(layout.openings[5].onto_walk, Some(true));
        assert_eq!(layout.outside[0].z, Some(9.0));
    }

    const HOUSE: &str = "walls: ['stone']\nroof:\n    shape: 'gable'\n    material: 'thatch'\n    \
        ridge: 'x'\nrooms:\n    \
        - { storey: 0, purpose: 'living', x: 0, y: 0, w: 6, d: 5 }\n    \
        - { storey: 1, purpose: 'bedroom', x: 0, y: 0, w: 6, d: 5 }\n\
        openings:\n    - { storey: 0, x: 1, y: 0, side: 'south', gap: 'door' }\n";

    #[test]
    fn a_flight_named_by_its_wall_is_placed_along_it_and_written_down() {
        let house = |stairs: &str| built(&format!("{HOUSE}stairs:\n    - {{ {stairs} }}\n"));
        let stair = house("from: 0, along: 'north', wide: 2")
            .unwrap_or_else(|fault| panic!("{fault}"))
            .layout
            .expect("a layout")
            .stairs[0]
            .clone();
        assert_eq!(
            (stair.x, stair.y, stair.climbs, stair.wide),
            (1, 4, LayoutSide::East as i32, Some(2))
        );
        assert_eq!(stair.kind, Some(StairKind::Straight as i32));
        assert_eq!(flight(&stair).len(), 6);

        let refused = |stairs: &str, why: &str| match house(stairs) {
            Err(Fault::Malformed(_, _, said)) => assert!(said.contains(why), "{said}"),
            other => panic!("{stairs}: {other:?}"),
        };
        refused("from: 0, along: 'north', x: 1", "not both");
        refused("from: 0, along: 'north', wide: 6", "no room along");
        refused(
            "from: 0, x: 1, y: 4, climbs: 'east', kind: 'grand'",
            "not drawn yet",
        );
        refused("from: 0, x: 4, y: 4, climbs: 'east'", "no floor");
        refused(
            "from: 0, x: 1, y: 4, climbs: 'east', wide: 1",
            "lore says why",
        );
        let narrow = house("from: 0, x: 1, y: 4, climbs: 'east', wide: 1, lore: 'a back stair'")
            .unwrap_or_else(|fault| panic!("{fault}"))
            .layout
            .expect("a layout")
            .stairs[0]
            .clone();
        assert_eq!(narrow.wide, Some(1));
        let unsaid = house("from: 0, x: 1, y: 3, climbs: 'east'")
            .unwrap_or_else(|fault| panic!("{fault}"))
            .layout
            .expect("a layout")
            .stairs[0]
            .clone();
        assert_eq!(unsaid.wide, Some(2));
    }

    #[test]
    fn what_a_city_building_cannot_be_is_a_fault() {
        let malformed = |change: (&str, &str), field: &str| {
            let body = KEEP.replacen(change.0, change.1, 1);
            assert_ne!(body, KEEP, "{} is not in the keep", change.0);
            match built(&body) {
                Err(Fault::Malformed(_, said, why)) => {
                    assert_eq!(said, field, "{}: {why}", change.1)
                }
                other => panic!("{} read as {other:?}", change.1),
            }
        };
        // Something stands in the tall hall's air.
        malformed(
            (
                "w: 6, d: 3 }\n    - { storey: 1, purpose: 'store', x: 0, y: 3",
                "w: 6, d: 3 }\n    - { storey: 1, purpose: 'store', x: 0, y: 2",
            ),
            "building_layout.rooms.2",
        );
        malformed(
            (
                "storey: 2, purpose: 'walk'",
                "storey: 2, purpose: 'walk', height: 2",
            ),
            "building_layout.rooms.3.height",
        );
        malformed(
            (
                "shape: 'flat'",
                "shape: 'gable'\n    material: 'slate'\n    ridge: 'x'",
            ),
            "building_layout.roof.shape",
        );
        malformed(
            ("purpose: 'walk'", "purpose: 'store'"),
            "building_layout.roof.shape",
        );
        malformed(
            ("shape: 'flat'", "shape: 'spire'"),
            "building_layout.roof.shape",
        );
        // Two bays are no arch.
        malformed(
            (
                "    - { storey: 0, x: 2, y: 0, side: 'south', gap: 'arch' }\n",
                "",
            ),
            "building_layout.openings.0.gap",
        );
        malformed(
            ("walls: ['stone']", "walls: ['timber_frame']"),
            "building_layout.openings.4.gap",
        );
        malformed(
            (
                "x: 4, y: 2, side: 'north', gap: 'open_bay'",
                "x: 4, y: 2, side: 'north', gap: 'window'",
            ),
            "building_layout.openings.3.gap",
        );
        malformed((", onto_walk: true", ""), "building_layout.openings.5");
        malformed(
            (
                "side: 'west', gap: 'slit'",
                "side: 'west', gap: 'slit', onto_walk: true",
            ),
            "building_layout.openings.4.onto_walk",
        );
        malformed(
            (
                "outside:",
                "furnish:\n    - { storey: 1, piece: 'table', x: 2, y: 1 }\noutside:",
            ),
            "building_layout.furnish.0",
        );
        let sections = |section: &str| {
            (
                "outside:",
                format!("roof_sections:\n    - {section}\noutside:"),
            )
        };
        for (section, field) in [
            (
                "{ shape: 'lean', material: 'slate', x: 0, y: 0, w: 6, d: 3, storey: 2 }",
                "building_layout.roof_sections.0",
            ),
            (
                "{ shape: 'gable', material: 'slate', x: 0, y: 0, w: 7, d: 3, storey: 2, ridge: 'x' }",
                "building_layout.roof_sections.0",
            ),
            (
                "{ shape: 'gable', material: 'slate', x: 0, y: 3, w: 6, d: 3, storey: 1, ridge: 'x' }",
                "building_layout.roof_sections.0.storey",
            ),
        ] {
            let (from, to) = sections(section);
            malformed((from, &to), field);
        }
        let (from, to) =
            sections("{ shape: 'spire', material: 'slate', x: 1, y: 1, w: 4, d: 4, storey: 2 }");
        built(&KEEP.replacen(from, &to, 1))
            .unwrap_or_else(|fault| panic!("a spire on a walk: {fault}"));
    }

    #[test]
    fn a_row_never_says_it_was_generated() {
        let table = std::env::temp_dir().join(format!("mapdb-gen-{}", std::process::id()));
        std::fs::create_dir_all(&table).unwrap();
        std::fs::write(table.join("hut.mdx"), format!("{HUT}---\n")).unwrap();
        std::fs::write(
            table.join("hamlet.mdx"),
            "---\nref: 'hamlet'\nid: '01M30Y6N0GHQZNJZ606W2P2SW4'\nname: 'Hamlet'\n\
             type: 'settlement'\nsettlement_layout:\n    placement:\n        mode: 'generated'\n        \
             x: 0\n        y: 0\n    width: 10\n    depth: 6\n---\n",
        )
        .unwrap();
        let said = read(&table).unwrap_err();
        std::fs::remove_dir_all(&table).unwrap();
        assert!(
            matches!(&said, Fault::Malformed(_, field, _) if field == "settlement_layout.placement.mode"),
            "{said}"
        );
    }

    #[test]
    fn rareford_is_held_by_rareicon_which_flies_blue_and_gold() {
        let registry = registry();
        let city = registry
            .object_defs
            .iter()
            .find(|def| def.r#ref == "rareford")
            .expect("no Rareford");
        assert_eq!(city.faction_ref.as_deref(), Some("rareicon"));
        let realm = registry
            .factions
            .iter()
            .find(|faction| faction.r#ref == "rareicon")
            .expect("no Rareicon");
        assert_eq!(realm.capital_settlement_ref.as_deref(), Some("rareford"));
        let banner = realm.banner.as_ref().expect("no banner");
        let bytes = |colour: Option<Color>| {
            let colour = colour.expect("a colour short");
            [colour.r, colour.g, colour.b].map(|c| (c * 255.0).round() as u8)
        };
        assert_eq!(bytes(banner.primary), [89, 122, 180]);
        assert_eq!(bytes(banner.secondary), [205, 174, 113]);
        assert_eq!(bytes(banner.tertiary), [65, 78, 108]);
        assert_eq!(realm.hostile_faction_refs, ["hostile"], "at war with");
    }

    #[test]
    fn a_town_sold_at_none_of_its_lots_is_refused() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/mapdb/long-field-village.mdx"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let row = |text: &str| read_row("long-field-village", &Front::nested(text));
        let sold = row(&text).expect("the village reads");
        assert_eq!(
            sold.settlement_layout.unwrap().sold_at.as_deref(),
            Some("hall")
        );
        let moved = text.replace("sold_at: 'hall'", "sold_at: 'nowhere'");
        let said = row(&moved).unwrap_err();
        assert!(
            matches!(&said, Fault::Malformed(_, field, _) if field == "settlement_layout.sold_at"),
            "{said}"
        );
    }

    #[test]
    fn a_settlement_held_by_nobody_named_is_refused() {
        let table = std::env::temp_dir().join(format!("mapdb-held-{}", std::process::id()));
        std::fs::create_dir_all(&table).unwrap();
        std::fs::write(
            table.join("hut.mdx"),
            format!("{HUT}faction_ref: 'nowhere'\n---\n"),
        )
        .unwrap();
        let said = read(&table).unwrap_err();
        std::fs::remove_dir_all(&table).unwrap();
        assert!(
            matches!(&said, Fault::Malformed(_, field, _) if field == "faction_ref"),
            "{said}"
        );
    }

    #[test]
    fn a_banner_short_a_colour_is_refused() {
        let row = Front::nested(
            "---\nref: 'realm'\nid: '01M30Y6N0GHQZNJZ606W2P2SW4'\nname: 'Realm'\n\
             type: 'faction'\ngovernment: 'monarchy'\nheraldry:\n    primary: '#597ab4'\n    \
             secondary: 'gold'\n    tertiary: '#414e6c'\n---\n",
        );
        let said = faction("realm", &row).unwrap_err();
        assert!(
            matches!(&said, Fault::Malformed(_, field, _) if field == "heraldry.secondary"),
            "{said}"
        );
    }

    #[test]
    fn rareford_bakes_walled_on_its_surveyed_site() {
        let registry = registry();
        let city = registry
            .object_defs
            .iter()
            .find(|def| def.r#ref == "rareford")
            .and_then(|def| def.settlement_layout.as_ref())
            .expect("no Rareford");
        let placement = city.placement.expect("no placement");
        assert_eq!((placement.x, placement.y), (36, 97));
        assert_eq!((city.width, city.depth), (231, 266));
        assert_eq!(city.walls.len(), 26);
        assert_eq!(city.lots.len(), 94);
        assert!(
            city.grounds
                .iter()
                .any(|ground| ground.kind == GroundKind::Pit as i32),
            "the dragon pit"
        );
        assert_eq!(city.gates.len(), 1, "the pit doors");
        assert!(city.lots.iter().filter(|lot| lot.terrace.is_some()).count() > 15);
        assert!(
            city.grounds
                .iter()
                .any(|ground| ground.kind == GroundKind::Bridge as i32)
        );
    }

    #[test]
    fn a_zone_row_carries_its_ground_and_crowd() {
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/mapdb/zones/meadow.mdx"),
        )
        .unwrap();
        let zone = zone("meadow", &text).unwrap();
        let terrain = zone.terrain.unwrap();
        assert_eq!(terrain.seed, Some(385));
        assert_eq!(terrain.octaves, Some(3));
        let crowd = &zone.spawn_points[0];
        assert_eq!(crowd.max_active, Some(2000));
        assert_eq!(crowd.radius, Some(220.0));

        let flat = text.replace("octaves: 3", "octaves: 0");
        assert!(
            matches!(zone_err("meadow", &flat), Fault::Malformed(_, key, _) if key == "terrain.octaves")
        );
        assert!(matches!(zone_err("pasture", &text), Fault::Misfiled(..)));
    }

    fn zone_err(name: &str, text: &str) -> Fault {
        zone(name, text).unwrap_err()
    }
}
