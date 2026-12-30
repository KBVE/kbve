//! `docs/vehicledb` as a `VehicleRegistry`: every kind of vehicle any game
//! fields -- airships, boats, ships, wagons -- with the hull a body stands on
//! aboard it and how it moves. Where it runs is the map's.
//!
//! Read by the descriptor past its identity, as bonedb is, so a field the
//! proto grows reaches the registry with no reader to update.

use std::collections::BTreeSet;

use kbve_proto::kbve::item::v1::{Item, ItemRegistry};
use kbve_proto::kbve::vehicle::v1::{
    Fit, Medium, ModuleKind, MountSize, StatChange, Vehicle, VehicleRegistry, VehicleStat,
};

use crate::front::Front;
use crate::spelldb::ulid;
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/vehicledb` into a registry.
pub fn read(table: &std::path::Path) -> Result<VehicleRegistry, Fault> {
    let mut vehicles = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        vehicles.push(reflect::row("kbve.vehicle.v1.Vehicle", hand, &name, &text)?);
    }
    vehicles.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(VehicleRegistry {
        meta: Some(meta("docs/vehicledb")),
        vehicles,
    })
}

/// One row's identity as a vehicle.
pub fn read_row(name: &str, row: &Front) -> Result<Vehicle, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .filter(|said| !said.is_empty())
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    Ok(Vehicle {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        ..Default::default()
    })
}

/// Whether a part of `kind` goes on a mount, where it points, rather than
/// packing into a bay.
pub fn outside(kind: ModuleKind) -> bool {
    matches!(
        kind,
        ModuleKind::Engine | ModuleKind::Weapon | ModuleKind::Shield | ModuleKind::Sensor
    )
}

/// The cells an item takes in a bay, upright: its `grid`, or one.
pub fn footprint(item: &Item) -> (u32, u32) {
    let grid = item.grid.as_ref();
    let side = |n: Option<i32>| n.map_or(1, |n| n.max(1) as u32);
    (
        side(grid.and_then(|g| g.width)),
        side(grid.and_then(|g| g.height)),
    )
}

/// Refuses a vehicle no game could field, and a module no frame could take.
pub fn check(vehicles: &VehicleRegistry, items: &ItemRegistry) -> Result<(), Fault> {
    for vehicle in &vehicles.vehicles {
        frame(vehicle, items)?;
        stock(vehicle, vehicles, items)?;
    }
    for item in &items.items {
        if item.module.is_some() {
            module(item, vehicles, items)?;
        }
    }
    Ok(())
}

/// One through no medium or in no game, without a hull or a speed, bought as
/// an item the item table has not, or with a mount or bay no part could be
/// fitted to.
fn frame(vehicle: &Vehicle, items: &ItemRegistry) -> Result<(), Fault> {
    let name = vehicle.r#ref.as_str();
    let wrong = |field: &str, why: String| Fault::Malformed(name.into(), field.into(), why);
    if vehicle.medium == Medium::Unspecified as i32 {
        return Err(Fault::Missing(name.into(), "medium".into()));
    }
    if vehicle.games.is_empty() {
        return Err(wrong("games", "fielded by no game".into()));
    }
    if let Some(item) = &vehicle.item
        && !items.items.iter().any(|it| &it.r#ref == item)
    {
        return Err(wrong("item", format!("no docs/itemdb row {item}")));
    }

    let hull = vehicle
        .hull
        .as_ref()
        .ok_or_else(|| Fault::Missing(name.into(), "hull".into()))?;
    if hull.scale <= 0.0 {
        return Err(wrong("hull.scale", format!("{} is no size", hull.scale)));
    }
    if hull.facings == 0 {
        return Err(wrong("hull.facings", "drawn facing no way".into()));
    }
    // A fighter has no deck to walk; one that has a deck closes it.
    if !hull.deck.is_empty() && hull.deck.len() < 3 {
        return Err(wrong(
            "hull.deck",
            format!("{} corners close no deck", hull.deck.len()),
        ));
    }
    for (at, area) in hull.blocked.iter().enumerate() {
        let (Some(low), Some(high)) = (&area.low, &area.high) else {
            return Err(wrong(
                &format!("hull.blocked.{at}"),
                "wants a low and a high corner".into(),
            ));
        };
        if low.x >= high.x || low.y >= high.y {
            return Err(wrong(
                &format!("hull.blocked.{at}"),
                "its low corner is not below its high one".into(),
            ));
        }
    }
    for (at, gate) in hull.gates.iter().enumerate() {
        if gate.half <= 0.0 {
            return Err(wrong(
                &format!("hull.gates.{at}.half"),
                format!("{} is no breadth", gate.half),
            ));
        }
    }

    let mut jets = BTreeSet::new();
    for (at, jet) in hull.thrusters.iter().enumerate() {
        let field = |key: &str| format!("hull.thrusters.{at}.{key}");
        if !jets.insert(jet.name.as_str()) {
            return Err(wrong(
                &field("name"),
                format!("{} is named twice", jet.name),
            ));
        }
        let pointed = jet
            .direction
            .as_ref()
            .is_some_and(|d| d.x * d.x + d.y * d.y + d.z * d.z > 1e-6);
        if !pointed {
            return Err(wrong(&field("direction"), "points nowhere".into()));
        }
        if jet.radius <= 0.0 || jet.length <= 0.0 {
            return Err(wrong(
                &field("radius"),
                format!("{} wide and {} long is no flame", jet.radius, jet.length),
            ));
        }
    }

    let circuits: BTreeSet<&str> = hull.circuits.iter().map(|c| c.id.as_str()).collect();
    if circuits.len() != hull.circuits.len() {
        return Err(wrong("hull.circuits", "an id is given twice".into()));
    }
    for (at, circuit) in hull.circuits.iter().enumerate() {
        let field = |key: &str| format!("hull.circuits.{at}.{key}");
        let (Some(low), Some(high)) = (&circuit.low, &circuit.high) else {
            return Err(wrong(&field("low"), "wants a low and a high corner".into()));
        };
        if low.x >= high.x || low.y >= high.y || low.z >= high.z {
            return Err(wrong(
                &field("low"),
                "its low corner is not below its high one".into(),
            ));
        }
        if !(0.0..=1.0).contains(&circuit.standby) {
            return Err(wrong(
                &field("standby"),
                format!("{} is no share of its light", circuit.standby),
            ));
        }
        if let Some(stray) = (circuit.opens_to.iter())
            .find(|to| !circuits.contains(to.as_str()) || **to == circuit.id)
        {
            return Err(wrong(
                &field("opens_to"),
                format!("{stray} is no other circuit"),
            ));
        }
    }

    let mut given = BTreeSet::new();
    for (at, said) in vehicle.stats.iter().enumerate() {
        if said.stat == VehicleStat::Unspecified as i32 {
            return Err(Fault::Missing(name.into(), format!("stats.{at}.stat")));
        }
        if !given.insert(said.stat) {
            return Err(wrong(
                &format!("stats.{at}"),
                format!("gives {} twice", stat_name(said.stat)),
            ));
        }
    }
    // A speed is given once: by `motion` for a vehicle run to a timetable, by
    // `stats` for a frame its modules change.
    let stat_speed = vehicle
        .stats
        .iter()
        .find(|s| s.stat == VehicleStat::Speed as i32)
        .map(|s| s.value);
    let motion_speed = vehicle.motion.as_ref().map(|m| m.speed);
    let pulled = hull.shafts > 0.0;
    let speed = match (motion_speed, stat_speed) {
        (Some(_), Some(_)) => {
            return Err(wrong(
                "motion.speed",
                "a speed stat gives it already: one place, not two".into(),
            ));
        }
        (Some(_), None) | (None, Some(_)) if pulled => {
            return Err(wrong(
                "speed",
                "pulled by its shafts, it goes at its puller's pace".into(),
            ));
        }
        (Some(speed), None) | (None, Some(speed)) => Some(speed),
        (None, None) if pulled => None,
        (None, None) => return Err(Fault::Missing(name.into(), "speed".into())),
    };
    if let Some(speed) = speed
        && speed <= 0.0
    {
        return Err(wrong("speed", format!("{speed} goes nowhere")));
    }
    if hull.wheel < 0.0 || hull.shafts < 0.0 {
        return Err(wrong(
            "hull.wheel",
            format!("{} wheels and {} shafts", hull.wheel, hull.shafts),
        ));
    }

    let mut ids = BTreeSet::new();
    for (at, mount) in vehicle.mounts.iter().enumerate() {
        let field = |key: &str| format!("mounts.{at}.{key}");
        if mount.id.is_empty() {
            return Err(Fault::Missing(name.into(), field("id")));
        }
        if !ids.insert(mount.id.as_str()) {
            return Err(wrong(&field("id"), format!("{} is named twice", mount.id)));
        }
        if mount.size == MountSize::Unspecified as i32 && !mount.inside {
            return Err(Fault::Missing(name.into(), field("size")));
        }
        if !(0.0..=std::f32::consts::PI).contains(&mount.arc) {
            return Err(wrong(
                &field("arc"),
                format!("{} is not nought to a half turn", mount.arc),
            ));
        }
        takes(name, &field("takes"), &mount.takes, !mount.inside)?;
    }
    for (at, bay) in vehicle.bays.iter().enumerate() {
        let field = |key: &str| format!("bays.{at}.{key}");
        if bay.id.is_empty() {
            return Err(Fault::Missing(name.into(), field("id")));
        }
        // A fit names a mount and a bay cell apart, but one id for two places
        // on one frame is a misreading waiting to happen.
        if !ids.insert(bay.id.as_str()) {
            return Err(wrong(&field("id"), format!("{} is named twice", bay.id)));
        }
        if bay.width == 0 || bay.depth == 0 {
            return Err(wrong(
                &field("width"),
                format!("{} by {} holds nothing", bay.width, bay.depth),
            ));
        }
        takes(name, &field("takes"), &bay.takes, false)?;
    }
    Ok(())
}

/// A mount or bay takes something, and only what goes where it is.
fn takes(name: &str, field: &str, kinds: &[i32], on_mount: bool) -> Result<(), Fault> {
    if kinds.is_empty() {
        return Err(Fault::Malformed(
            name.into(),
            field.into(),
            "takes nothing".into(),
        ));
    }
    for &kind in kinds {
        let Ok(kind) = ModuleKind::try_from(kind) else {
            return Err(Fault::Malformed(
                name.into(),
                field.into(),
                format!("{kind} is no module kind"),
            ));
        };
        if kind == ModuleKind::Unspecified || outside(kind) != on_mount {
            let place = if on_mount {
                "an outside mount"
            } else {
                "a bay or aboard"
            };
            return Err(Fault::Malformed(
                name.into(),
                field.into(),
                format!("{} does not go in {place}", kind.as_str_name()),
            ));
        }
    }
    Ok(())
}

/// A frame whose stock does not fit it.
fn stock(vehicle: &Vehicle, vehicles: &VehicleRegistry, items: &ItemRegistry) -> Result<(), Fault> {
    if vehicle.stock.is_empty() {
        return Ok(());
    }
    let fit = Fit {
        vehicle: vehicle.r#ref.clone(),
        parts: vehicle.stock.clone(),
    };
    crate::fit::fit(vehicles, items, &fit)
        .map(|_| ())
        .map_err(|misfit| {
            Fault::Malformed(vehicle.r#ref.clone(), "stock".into(), misfit.to_string())
        })
}

/// A module of no kind, sized wrong for where it goes, changing a stat by
/// both an add and a multiply or by neither, or that no frame has a place for.
fn module(item: &Item, vehicles: &VehicleRegistry, items: &ItemRegistry) -> Result<(), Fault> {
    let name = item.r#ref.as_str();
    let wrong = |field: &str, why: String| Fault::Malformed(name.into(), field.into(), why);
    let Some(module) = &item.module else {
        return Ok(());
    };
    let Ok(kind) = ModuleKind::try_from(module.kind) else {
        return Err(wrong(
            "module.kind",
            format!("{} is no module kind", module.kind),
        ));
    };
    if kind == ModuleKind::Unspecified {
        return Err(Fault::Missing(name.into(), "module.kind".into()));
    }
    let size = module.size.filter(|&s| s != MountSize::Unspecified as i32);
    match (outside(kind), size) {
        (true, None) => return Err(Fault::Missing(name.into(), "module.size".into())),
        (false, Some(_)) => {
            return Err(wrong(
                "module.size",
                "a bay part is sized by its item's grid, not a mount".into(),
            ));
        }
        _ => {}
    }
    for (at, change) in module.stats.iter().enumerate() {
        stat_change(name, at, change)?;
    }
    if let Some(facility) = &module.facility
        && !items
            .items
            .iter()
            .any(|it| &it.r#ref == facility && it.place.is_some())
    {
        return Err(wrong(
            "module.facility",
            format!("names {facility}, which no furniture row is"),
        ));
    }

    let kind = kind as i32;
    let fits = vehicles.vehicles.iter().any(|vehicle| match size {
        Some(size) => vehicle
            .mounts
            .iter()
            .any(|mount| mount.takes.contains(&kind) && mount.size >= size),
        None => {
            let (w, d) = footprint(item);
            let turns = !item
                .grid
                .as_ref()
                .and_then(|g| g.no_rotate)
                .unwrap_or(false);
            let aboard = vehicle
                .mounts
                .iter()
                .any(|mount| mount.inside && mount.takes.contains(&kind));
            aboard
                || vehicle.bays.iter().any(|bay| {
                    bay.takes.contains(&kind)
                        && ((w <= bay.width && d <= bay.depth)
                            || (turns && d <= bay.width && w <= bay.depth))
                })
        }
    });
    if !fits {
        return Err(wrong(
            "module",
            "no docs/vehicledb frame has a place it fits".into(),
        ));
    }
    Ok(())
}

fn stat_change(name: &str, at: usize, change: &StatChange) -> Result<(), Fault> {
    let field = format!("module.stats.{at}");
    let wrong = |why: String| Fault::Malformed(name.into(), field.clone(), why);
    if change.stat == VehicleStat::Unspecified as i32 {
        return Err(Fault::Missing(name.into(), format!("{field}.stat")));
    }
    match (change.add, change.mul) {
        (Some(_), Some(_)) => Err(wrong("adds and multiplies: one or the other".into())),
        (None, None) => Err(wrong("changes nothing: wants an add or a mul".into())),
        (None, Some(mul)) if mul <= 0.0 => Err(wrong(format!("multiplies by {mul}"))),
        _ => Ok(()),
    }
}

fn stat_name(stat: i32) -> &'static str {
    VehicleStat::try_from(stat).map_or("an unknown stat", |s| s.as_str_name())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIGHTER: &str = "---
ref: 'x'
id: '01M80Z71DD67Q9HFQC19V9GJQ2'
name: 'Fighter'
medium: 'space'
class: 'fighter'
games:
    - 'rareicon'
hull:
    scale: 1.0
    facings: 32
stats:
    - stat: 'speed'
      value: 400
    - stat: 'power'
      value: 10
mounts:
    - id: 'nose'
      size: 'small'
      arc: 0.5
      takes:
          - 'weapon'
    - id: 'tail'
      size: 'medium'
      takes:
          - 'engine'
bays:
    - id: 'hold'
      width: 2
      depth: 3
      takes:
          - 'cargo'
          - 'reactor'
---
";

    fn frame_of(text: &str) -> Vehicle {
        let hand = read_row("x", &Front::parse(text)).expect("the row's identity reads");
        reflect::row("kbve.vehicle.v1.Vehicle", hand, "x", text).expect("the row reads")
    }

    fn frames(text: &str) -> VehicleRegistry {
        VehicleRegistry {
            vehicles: vec![frame_of(text)],
            ..Default::default()
        }
    }

    fn item(name: &str, body: &str) -> Item {
        let text = format!("---\n{body}---\n");
        let hand = Item {
            r#ref: name.into(),
            ..Default::default()
        };
        let (item, reading) = reflect::whole("kbve.item.v1.Item", hand, &Front::nested(&text))
            .expect("the item reads");
        reading.check(name).expect("every key has a place");
        item
    }

    fn items(of: Vec<Item>) -> ItemRegistry {
        ItemRegistry {
            items: of,
            ..Default::default()
        }
    }

    const ENGINE: &str = "module:
    kind: 'engine'
    size: 'small'
    stats:
        - stat: 'speed'
          add: 40
        - stat: 'power'
          add: -4
";

    fn refused(text: &str, parts: Vec<Item>) -> String {
        match check(&frames(text), &items(parts)) {
            Err(Fault::Malformed(_, field, _) | Fault::Missing(_, field)) => field,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn a_row_reads_its_class_stats_mounts_and_bays_by_name() {
        let fighter = frame_of(FIGHTER);
        assert_eq!(
            fighter.class,
            kbve_proto::kbve::vehicle::v1::VehicleClass::Fighter as i32
        );
        assert_eq!(fighter.stats[0].stat, VehicleStat::Speed as i32);
        assert_eq!(fighter.mounts[1].takes, vec![ModuleKind::Engine as i32]);
        assert_eq!(fighter.bays[0].depth, 3);
        let engine = item("ion", ENGINE);
        let module = engine.module.expect("the module block reads");
        assert_eq!(module.size, Some(MountSize::Small as i32));
        assert_eq!(module.stats[1].add, Some(-4.0));
    }

    #[test]
    fn a_frame_and_a_module_it_takes_pass() {
        check(&frames(FIGHTER), &items(vec![item("ion", ENGINE)])).expect("fits the tail");
    }

    #[test]
    fn a_change_is_an_add_or_a_mul_and_never_both_or_neither() {
        let both = "module:\n    kind: 'engine'\n    size: 'small'\n    stats:\n        - stat: 'speed'\n          add: 1\n          mul: 2\n";
        let neither =
            "module:\n    kind: 'engine'\n    size: 'small'\n    stats:\n        - stat: 'speed'\n";
        assert_eq!(refused(FIGHTER, vec![item("a", both)]), "module.stats.0");
        assert_eq!(refused(FIGHTER, vec![item("b", neither)]), "module.stats.0");
    }

    #[test]
    fn a_module_too_big_for_every_mount_fits_nowhere() {
        let large = ENGINE.replace("'small'", "'large'");
        assert_eq!(refused(FIGHTER, vec![item("big", &large)]), "module");
    }

    #[test]
    fn a_bay_part_is_sized_by_its_grid_and_may_turn_to_fit() {
        let sized = "module:\n    kind: 'cargo'\n    size: 'small'\n";
        assert_eq!(refused(FIGHTER, vec![item("a", sized)]), "module.size");

        let wide = "grid:\n    width: 3\n    height: 2\nmodule:\n    kind: 'cargo'\n";
        check(&frames(FIGHTER), &items(vec![item("crate", wide)])).expect("turned, 2 by 3");

        let stiff = format!(
            "{}    no_rotate: true\nmodule:\n    kind: 'cargo'\n",
            "grid:\n    width: 3\n    height: 2\n"
        );
        assert_eq!(refused(FIGHTER, vec![item("stiff", &stiff)]), "module");
    }

    #[test]
    fn a_mount_takes_only_what_points_and_a_bay_only_what_packs() {
        let cargo_on_mount = FIGHTER.replacen("          - 'weapon'", "          - 'cargo'", 1);
        assert_eq!(refused(&cargo_on_mount, vec![]), "mounts.0.takes");
        let engine_in_bay = FIGHTER.replace("          - 'reactor'", "          - 'engine'");
        assert_eq!(refused(&engine_in_bay, vec![]), "bays.0.takes");
    }

    #[test]
    fn a_jet_points_somewhere_and_is_named_once() {
        let jets = "    thrusters:\n        - name: 'main'\n          main: true\n          position:\n              x: 0\n              y: 0\n              z: 5\n          direction:\n              x: 0\n              y: 0\n              z: 1\n          radius: 0.4\n          length: 6\n";
        let with =
            |jets: &str| FIGHTER.replace("    facings: 32\n", &format!("    facings: 32\n{jets}"));
        check(&frames(&with(jets)), &items(vec![])).expect("one main, pointing astern");
        let nowhere = jets.replace("z: 1\n", "z: 0\n");
        assert_eq!(
            refused(&with(&nowhere), vec![]),
            "hull.thrusters.0.direction"
        );
        let twice = format!("{jets}{}", jets.replace("    thrusters:\n", ""));
        assert_eq!(refused(&with(&twice), vec![]), "hull.thrusters.1.name");
    }

    #[test]
    fn a_circuit_is_a_box_that_opens_only_to_others() {
        let circuit = |id: &str, to: &str| {
            format!(
                "        - id: '{id}'\n          low:\n              x: -1\n              y: 0\n              z: -1\n          high:\n              x: 1\n              y: 2\n              z: 1\n          standby: 0.3\n          opens_to:\n              - '{to}'\n"
            )
        };
        let with = |circuits: &str| {
            FIGHTER.replace(
                "    facings: 32\n",
                &format!("    facings: 32\n    circuits:\n{circuits}"),
            )
        };
        let pair = format!("{}{}", circuit("hold", "deck"), circuit("deck", "hold"));
        check(&frames(&with(&pair)), &items(vec![])).expect("two rooms open to each other");
        let nowhere = format!("{}{}", circuit("hold", "attic"), circuit("deck", "hold"));
        assert_eq!(refused(&with(&nowhere), vec![]), "hull.circuits.0.opens_to");
        let flat = pair.replacen("y: 2\n", "y: 0\n", 1);
        assert_eq!(refused(&with(&flat), vec![]), "hull.circuits.0.low");
        let bright = pair.replacen("standby: 0.3", "standby: 2", 1);
        assert_eq!(refused(&with(&bright), vec![]), "hull.circuits.0.standby");
    }

    #[test]
    fn one_id_names_one_place_on_a_frame() {
        let twice = FIGHTER.replace("id: 'hold'", "id: 'nose'");
        assert_eq!(refused(&twice, vec![]), "bays.0.id");
    }

    #[test]
    fn a_speed_and_every_stat_is_given_once() {
        let motion = FIGHTER.replace("stats:\n", "motion:\n    speed: 270\nstats:\n");
        assert_eq!(refused(&motion, vec![]), "motion.speed");
        let twice = FIGHTER.replace("- stat: 'power'", "- stat: 'speed'");
        assert_eq!(refused(&twice, vec![]), "stats.1");
    }

    #[test]
    fn a_frame_pulled_by_its_shafts_gives_no_speed_of_its_own() {
        let pulled = FIGHTER.replace("    facings: 32\n", "    facings: 32\n    shafts: 2\n");
        assert_eq!(refused(&pulled, vec![]), "speed");
        let paced = pulled.replace("    - stat: 'speed'\n      value: 400\n", "");
        check(&frames(&paced), &items(vec![])).expect("its puller sets its pace");
        let unpulled = paced.replace("    shafts: 2\n", "");
        assert_eq!(refused(&unpulled, vec![]), "speed");
    }

    #[test]
    fn aboard_a_mount_takes_what_packs_at_any_size_and_never_what_points() {
        let aboard = FIGHTER.replace(
            "bays:\n",
            "    - id: 'galley'\n      inside: true\n      takes:\n          - 'utility'\nbays:\n",
        );
        let hob = "module:\n    kind: 'utility'\n";
        check(&frames(&aboard), &items(vec![item("hob", hob)])).expect("a hob goes aboard");
        let pointing = aboard.replace("          - 'utility'", "          - 'weapon'");
        assert_eq!(refused(&pointing, vec![]), "mounts.2.takes");
    }

    #[test]
    fn a_frame_comes_with_only_what_fits_it() {
        let fitted = FIGHTER.replace(
            "bays:\n",
            "stock:\n    - item: 'ion'\n      mount: 'nose'\nbays:\n",
        );
        assert_eq!(refused(&fitted, vec![item("ion", ENGINE)]), "stock");
        let right = fitted.replace("mount: 'nose'", "mount: 'tail'");
        check(&frames(&right), &items(vec![item("ion", ENGINE)])).expect("the tail takes it");
    }

    #[test]
    fn a_module_serves_only_as_furniture_there_is_a_row_for() {
        let hob = "module:\n    kind: 'cargo'\n    facility: 'hearth'\n";
        assert_eq!(refused(FIGHTER, vec![item("hob", hob)]), "module.facility");
        let hearth = item("hearth", "place:\n    piece: 'hearth'\n");
        check(&frames(FIGHTER), &items(vec![item("hob", hob), hearth])).expect("a hearth row");
    }
}
