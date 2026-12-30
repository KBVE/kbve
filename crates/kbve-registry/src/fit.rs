//! A ship as fitted: a `docs/vehicledb` frame and the `docs/itemdb` modules
//! on its mounts and in its bays, checked part by part and summed into the
//! stats it flies with. Every game that fits a ship asks here, so a fit one
//! game allows another cannot refuse.

use std::collections::BTreeMap;
use std::fmt;

use kbve_proto::kbve::item::v1::{Item, ItemRegistry};
use kbve_proto::kbve::vehicle::v1::{
    Fit, ModuleInfo, ModuleKind, Vehicle, VehicleRegistry, VehicleStat, fitted::At,
};

use crate::vehicledb::{footprint, outside};

/// The stats mass bends, and how hard: each is scaled by the frame's own mass
/// over the fitted mass, to this power. A half keeps a fit as heavy again as
/// its hull flying at seven tenths rather than half, so a full fit is slower
/// without being a brick.
const MASS_BITE: f32 = 0.5;
const BENT_BY_MASS: [VehicleStat; 3] = [
    VehicleStat::Speed,
    VehicleStat::Acceleration,
    VehicleStat::Turn,
];

/// A fitted ship's stats, each as it flies.
#[derive(Clone, Debug, PartialEq)]
pub struct Ship {
    stats: BTreeMap<i32, f32>,
}

impl Ship {
    /// Nought for a stat neither the frame nor anything fitted gives.
    pub fn stat(&self, stat: VehicleStat) -> f32 {
        self.stats.get(&(stat as i32)).copied().unwrap_or(0.0)
    }
}

/// Why a fit does not fly.
#[derive(Clone, Debug, PartialEq)]
pub enum Misfit {
    NoFrame(String),
    NoItem(String),
    NotAModule(String),
    /// Fitted to neither a mount nor a bay cell.
    Unplaced(String),
    NoMount {
        item: String,
        mount: String,
    },
    MountTaken {
        mount: String,
    },
    /// A mount that does not take its kind or size, or a bay that does not
    /// take its kind, or a pointing part in a bay and the reverse.
    WrongPlace {
        item: String,
        place: String,
    },
    NoBay {
        item: String,
        bay: String,
    },
    OutOfBay {
        item: String,
        bay: String,
    },
    Overlaps {
        item: String,
        other: String,
    },
    CannotTurn(String),
    Underpowered {
        drawn: f32,
        supplied: f32,
    },
}

impl fmt::Display for Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Misfit::NoFrame(frame) => write!(f, "no docs/vehicledb frame {frame}"),
            Misfit::NoItem(item) => write!(f, "no docs/itemdb row {item}"),
            Misfit::NotAModule(item) => write!(f, "{item} is not a ship module"),
            Misfit::Unplaced(item) => write!(f, "{item} is on no mount and in no bay"),
            Misfit::NoMount { item, mount } => {
                write!(f, "{item} is on {mount}, which this frame has not")
            }
            Misfit::MountTaken { mount } => write!(f, "{mount} holds two parts"),
            Misfit::WrongPlace { item, place } => write!(f, "{item} does not go on {place}"),
            Misfit::NoBay { item, bay } => {
                write!(f, "{item} is in {bay}, which this frame has not")
            }
            Misfit::OutOfBay { item, bay } => write!(f, "{item} runs past the edge of {bay}"),
            Misfit::Overlaps { item, other } => write!(f, "{item} overlaps {other}"),
            Misfit::CannotTurn(item) => write!(f, "{item} cannot be turned"),
            Misfit::Underpowered { drawn, supplied } => {
                write!(f, "draws {drawn} power of {supplied} supplied")
            }
        }
    }
}

impl std::error::Error for Misfit {}

/// `fit` checked against its frame and its parts, and the ship it makes.
pub fn fit(frames: &VehicleRegistry, items: &ItemRegistry, fit: &Fit) -> Result<Ship, Misfit> {
    let frame = frames
        .vehicles
        .iter()
        .find(|frame| frame.r#ref == fit.vehicle)
        .ok_or_else(|| Misfit::NoFrame(fit.vehicle.clone()))?;

    let mut modules: Vec<(&Item, &ModuleInfo, f32)> = Vec::with_capacity(fit.parts.len());
    let mut mounted: BTreeMap<&str, &str> = BTreeMap::new();
    let mut packed: BTreeMap<(&str, u32, u32), &str> = BTreeMap::new();
    for part in &fit.parts {
        let item = items
            .items
            .iter()
            .find(|item| item.r#ref == part.item)
            .ok_or_else(|| Misfit::NoItem(part.item.clone()))?;
        let module = item
            .module
            .as_ref()
            .ok_or_else(|| Misfit::NotAModule(part.item.clone()))?;
        let kind = ModuleKind::try_from(module.kind).unwrap_or(ModuleKind::Unspecified);
        let name = item.r#ref.as_str();
        let wrong = |place: &str| Misfit::WrongPlace {
            item: name.into(),
            place: place.into(),
        };
        match &part.at {
            None => return Err(Misfit::Unplaced(name.into())),
            Some(At::Mount(id)) => {
                let mount = frame
                    .mounts
                    .iter()
                    .find(|mount| &mount.id == id)
                    .ok_or_else(|| Misfit::NoMount {
                        item: name.into(),
                        mount: id.clone(),
                    })?;
                let size = module.size.unwrap_or_default();
                let sized = mount.inside || size <= mount.size;
                if outside(kind) == mount.inside || !mount.takes.contains(&module.kind) || !sized {
                    return Err(wrong(id));
                }
                if mounted.insert(mount.id.as_str(), name).is_some() {
                    return Err(Misfit::MountTaken { mount: id.clone() });
                }
            }
            Some(At::Cell(cell)) => {
                let bay = frame
                    .bays
                    .iter()
                    .find(|bay| bay.id == cell.bay)
                    .ok_or_else(|| Misfit::NoBay {
                        item: name.into(),
                        bay: cell.bay.clone(),
                    })?;
                if outside(kind) || !bay.takes.contains(&module.kind) {
                    return Err(wrong(&cell.bay));
                }
                let stiff = item
                    .grid
                    .as_ref()
                    .and_then(|g| g.no_rotate)
                    .unwrap_or(false);
                if part.turned && stiff {
                    return Err(Misfit::CannotTurn(name.into()));
                }
                let (w, d) = match (footprint(item), part.turned) {
                    ((w, d), false) => (w, d),
                    ((w, d), true) => (d, w),
                };
                if cell.x + w > bay.width || cell.y + d > bay.depth {
                    return Err(Misfit::OutOfBay {
                        item: name.into(),
                        bay: cell.bay.clone(),
                    });
                }
                for x in cell.x..cell.x + w {
                    for y in cell.y..cell.y + d {
                        if let Some(other) = packed.insert((bay.id.as_str(), x, y), name) {
                            return Err(Misfit::Overlaps {
                                item: name.into(),
                                other: other.into(),
                            });
                        }
                    }
                }
            }
        }
        modules.push((item, module, health(part.wear)));
    }
    sum(frame, &modules)
}

/// How much of what a part gives it still gives at `wear`.
pub fn health(wear: f32) -> f32 {
    (1.0 - wear).clamp(0.0, 1.0)
}

/// The frame's stats with every module's changes laid on: adds summed, then
/// multiplies, so the order parts were fitted in does not matter. Then the
/// power budget, then what the mass does to how it moves. A worn part gives
/// its health's share of each change, but weighs all it did.
fn sum(frame: &Vehicle, modules: &[(&Item, &ModuleInfo, f32)]) -> Result<Ship, Misfit> {
    let mut stats: BTreeMap<i32, f32> = frame.stats.iter().map(|s| (s.stat, s.value)).collect();
    let mut muls: BTreeMap<i32, f32> = BTreeMap::new();
    let (mut drawn, mut supplied) = (
        0.0,
        stats
            .get(&(VehicleStat::Power as i32))
            .copied()
            .unwrap_or(0.0),
    );
    for &(_, module, health) in modules {
        for change in &module.stats {
            let health = match change.stat == VehicleStat::Mass as i32 {
                true => 1.0,
                false => health,
            };
            if let Some(add) = change.add.map(|add| add * health) {
                *stats.entry(change.stat).or_default() += add;
                if change.stat == VehicleStat::Power as i32 {
                    match add < 0.0 {
                        true => drawn -= add,
                        false => supplied += add,
                    }
                }
            }
            if let Some(mul) = change.mul.map(|mul| 1.0 + (mul - 1.0) * health) {
                *muls.entry(change.stat).or_insert(1.0) *= mul;
            }
        }
    }
    for (stat, mul) in muls {
        *stats.entry(stat).or_default() *= mul;
    }
    if drawn > supplied {
        return Err(Misfit::Underpowered { drawn, supplied });
    }

    let mass = VehicleStat::Mass as i32;
    let hull = frame
        .stats
        .iter()
        .find(|s| s.stat == mass)
        .map_or(0.0, |s| s.value);
    let fitted = stats.get(&mass).copied().unwrap_or(0.0);
    if hull > 0.0 && fitted > hull {
        let bend = (hull / fitted).powf(MASS_BITE);
        for stat in BENT_BY_MASS {
            if let Some(value) = stats.get_mut(&(stat as i32)) {
                *value *= bend;
            }
        }
    }
    Ok(Ship { stats })
}

#[cfg(test)]
mod tests {
    use kbve_proto::kbve::vehicle::v1::{BayCell, Fitted};
    use prost::Message;

    use super::*;

    fn tables() -> (VehicleRegistry, ItemRegistry) {
        (
            VehicleRegistry::decode(crate::VEHICLEDB).unwrap(),
            ItemRegistry::decode(crate::ITEMDB).unwrap(),
        )
    }

    fn on(item: &str, mount: &str) -> Fitted {
        Fitted {
            item: item.into(),
            at: Some(At::Mount(mount.into())),
            ..Default::default()
        }
    }

    fn in_bay(item: &str, bay: &str, x: u32, y: u32, turned: bool) -> Fitted {
        Fitted {
            item: item.into(),
            at: Some(At::Cell(BayCell {
                bay: bay.into(),
                x,
                y,
            })),
            turned,
            ..Default::default()
        }
    }

    fn fighter(parts: Vec<Fitted>) -> Result<Ship, Misfit> {
        let (frames, items) = tables();
        fit(
            &frames,
            &items,
            &Fit {
                vehicle: "fighter".into(),
                parts,
            },
        )
    }

    fn armed() -> Vec<Fitted> {
        vec![
            on("pulse-cannon", "wing-port"),
            on("pulse-cannon", "wing-starboard"),
            on("ion-thruster", "tail"),
        ]
    }

    #[test]
    fn a_bare_frame_flies_as_its_row_says() {
        let ship = fighter(vec![]).unwrap();
        assert_eq!(ship.stat(VehicleStat::Speed), 540.0);
        assert_eq!(ship.stat(VehicleStat::Power), 4.0);
        assert_eq!(ship.stat(VehicleStat::Seats), 1.0);
    }

    #[test]
    fn guns_and_an_engine_draw_more_than_a_bare_fighter_supplies() {
        assert_eq!(
            fighter(armed()),
            Err(Misfit::Underpowered {
                drawn: 7.0,
                supplied: 4.0
            })
        );
    }

    #[test]
    fn a_fusion_cell_in_the_core_makes_the_fit_fly() {
        let mut parts = armed();
        parts.push(in_bay("fusion-cell", "core", 0, 0, false));
        let ship = fighter(parts).unwrap();
        assert_eq!(ship.stat(VehicleStat::Power), 4.0 + 10.0 - 7.0);
        assert_eq!(ship.stat(VehicleStat::Mass), 10.0 + 2.0 + 1.0 + 1.0 + 2.0);
        let bend = (10.0_f32 / 16.0).sqrt();
        assert!((ship.stat(VehicleStat::Speed) - 600.0 * bend).abs() < 1e-3);
        assert!((ship.stat(VehicleStat::Turn) - 3.0 * bend).abs() < 1e-3);
    }

    #[test]
    fn a_multiply_lands_after_every_add() {
        let mut parts = armed();
        parts[2] = on("ion-thruster-mk2", "tail");
        parts.push(in_bay("fusion-cell", "core", 0, 0, false));
        let ship = fighter(parts).unwrap();
        let mass = 10.0 + 1.0 + 1.0 + 3.0 + 2.0;
        let bend = (10.0_f32 / mass).sqrt();
        assert!((ship.stat(VehicleStat::Turn) - 3.0 * 1.1 * bend).abs() < 1e-3);
    }

    #[test]
    fn a_mount_takes_one_part_of_its_kind_and_no_bigger() {
        let twice = vec![
            on("pulse-cannon", "wing-port"),
            on("pulse-cannon-mk2", "wing-port"),
        ];
        assert_eq!(
            fighter(twice),
            Err(Misfit::MountTaken {
                mount: "wing-port".into()
            })
        );
        assert!(matches!(
            fighter(vec![on("ion-thruster", "wing-port")]),
            Err(Misfit::WrongPlace { .. })
        ));
        assert!(matches!(
            fighter(vec![on("fusion-cell", "tail")]),
            Err(Misfit::WrongPlace { .. })
        ));
        assert!(matches!(
            fighter(vec![on("ion-thruster", "dorsal")]),
            Err(Misfit::NoMount { .. })
        ));
    }

    #[test]
    fn bay_parts_pack_turn_and_never_overlap() {
        let cell = in_bay("fusion-cell", "core", 0, 0, false);
        let pod = in_bay("cargo-pod", "core", 1, 0, false);
        fighter(vec![cell.clone(), pod]).expect("a cell and a pod beside it fill the core");

        let turned = in_bay("cargo-pod", "core", 0, 1, true);
        fighter(vec![cell.clone(), turned])
            .expect("turned, the pod lies along the core's back row");

        let over = in_bay("cargo-pod", "core", 0, 0, false);
        assert_eq!(
            fighter(vec![cell.clone(), over]),
            Err(Misfit::Overlaps {
                item: "cargo-pod".into(),
                other: "fusion-cell".into()
            })
        );
        assert!(matches!(
            fighter(vec![in_bay("cargo-pod", "core", 1, 1, false)]),
            Err(Misfit::OutOfBay { .. })
        ));
        assert!(matches!(
            fighter(vec![in_bay("passenger-cabin", "core", 0, 0, false)]),
            Err(Misfit::WrongPlace { .. })
        ));
    }

    #[test]
    fn a_full_transport_flies() {
        let (frames, items) = tables();
        let parts = vec![
            on("ion-thruster-mk2", "engine-port"),
            on("ion-thruster-mk2", "engine-starboard"),
            on("pulse-cannon", "turret"),
            in_bay("fusion-cell-mk2", "engineering", 0, 0, false),
            in_bay("passenger-cabin", "quarters", 0, 0, false),
            in_bay("passenger-cabin-mk2", "quarters", 2, 0, false),
            in_bay("cargo-pod-mk2", "hold", 0, 0, false),
        ];
        let ship = fit(
            &frames,
            &items,
            &Fit {
                vehicle: "transport".into(),
                parts,
            },
        )
        .expect("two engines, a gun, a reactor, cabins and a pod");
        assert_eq!(ship.stat(VehicleStat::Seats), 2.0 + 2.0 + 4.0);
        assert_eq!(
            ship.stat(VehicleStat::Power),
            20.0 - 6.0 - 6.0 - 2.0 - 1.0 - 1.0
        );
    }

    fn starship(parts: Vec<Fitted>) -> Result<Ship, Misfit> {
        let (frames, items) = tables();
        fit(
            &frames,
            &items,
            &Fit {
                vehicle: "starship".into(),
                parts,
            },
        )
    }

    fn stock() -> Vec<Fitted> {
        let (frames, _) = tables();
        let frame = frames.vehicles.iter().find(|v| v.r#ref == "starship");
        frame.expect("the starship row").stock.clone()
    }

    #[test]
    fn the_starship_as_it_comes_flies_as_a_big_ship_does() {
        let ship = starship(stock()).expect("its stock fits");
        assert!((850.0..950.0).contains(&ship.stat(VehicleStat::Speed)));
        assert!(ship.stat(VehicleStat::Power) > 0.0);
        let bare = starship(vec![]).unwrap();
        assert!(bare.stat(VehicleStat::Speed) < ship.stat(VehicleStat::Speed) / 3.0);
    }

    #[test]
    fn aboard_takes_what_a_bay_does_and_outside_does_not() {
        starship(vec![on("ship-berth", "berth-upper")]).expect("a berth goes aboard");
        assert!(matches!(
            starship(vec![on("ship-berth", "turret-port")]),
            Err(Misfit::WrongPlace { .. })
        ));
        assert!(matches!(
            starship(vec![on("hull-turret", "galley")]),
            Err(Misfit::WrongPlace { .. })
        ));
        assert!(matches!(
            starship(vec![on("galley-hob", "berth-fore")]),
            Err(Misfit::WrongPlace { .. })
        ));
    }

    #[test]
    fn a_worn_part_gives_less_and_a_broken_one_nothing_yet_weighs_as_much() {
        let new = starship(stock()).unwrap();
        let worn_at = |wear: f32| {
            let mut parts = stock();
            for part in parts.iter_mut().filter(|p| p.item == "hauler-drive") {
                part.wear = wear;
            }
            starship(parts).unwrap()
        };
        let half = worn_at(0.5);
        let broken = worn_at(1.0);
        let speed = |ship: &Ship| ship.stat(VehicleStat::Speed);
        assert!(speed(&broken) < speed(&half) && speed(&half) < speed(&new));
        assert_eq!(broken.stat(VehicleStat::Mass), new.stat(VehicleStat::Mass));
        assert!(broken.stat(VehicleStat::Power) > new.stat(VehicleStat::Power));
    }

    #[test]
    fn a_broken_core_leaves_the_ship_without_power() {
        let mut parts = stock();
        for part in parts.iter_mut().filter(|p| p.item == "ship-core") {
            part.wear = 1.0;
        }
        assert!(matches!(starship(parts), Err(Misfit::Underpowered { .. })));
    }
}
