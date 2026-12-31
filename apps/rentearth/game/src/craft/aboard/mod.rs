//! The starship as its parts. Each mount's module is drawn by the kit's
//! pieces its `docs/vehicledb` row names, hidden while the mount is empty;
//! the fit is kept with the game as `kbve.vehicle.v1.Fleet`, worn by flying
//! and by use, and mended and refitted aboard ([`board`]).

pub mod board;
pub mod snap;
mod worn;

use std::collections::{HashMap, HashSet};

use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use kbve_i18n::I18n;
use kbve_proto::kbve::item::v1::Item as ItemRow;
use kbve_proto::kbve::vehicle::v1::{Fit, Fleet, ModuleInfo, ModuleKind, Mount, fitted::At};
use kbve_registry::fit::{Misfit, health};

use crate::actors::select::Usable;
use crate::craft::drone::shot::ShipHit;
use crate::craft::ship::Ship;
use crate::craft::starship::Starship;
use crate::items::storage::Store;
use crate::places::scene::pieces::{Part, Placed};
use crate::ui::language::keys::board as words;

pub const FRAME: &str = "starship";
/// A module item's wear in the bag, in thousandths of its fitted wear.
pub const MILLI: f32 = 1000.0;
/// Seconds after the first change before the fleet is written.
const SETTLE: f32 = 2.0;
/// Seconds of flight between each wearing of the parts.
const WEARS_EVERY: f32 = 1.0;
/// Metres a second the ship must be moving to wear its drives.
const UNDER_WAY: f32 = 2.0;
/// A part's wear for each second flown, by kind: half an hour's flying
/// wears a drive out, an hour the core and the helm.
const FLOWN: [(ModuleKind, f32); 3] = [
    (ModuleKind::Engine, 1.0 / 1800.0),
    (ModuleKind::Reactor, 1.0 / 3600.0),
    (ModuleKind::Utility, 1.0 / 3600.0),
];
/// A part's wear for each point a hit takes, and the most hits alone wear
/// it: battered, but never broken under a pilot still flying on it.
const HIT_WEARS: f32 = 0.004;
const HIT_MOST: f32 = 0.85;
/// The parts inside a hit on the hull reaches.
const REACHED: [&str; 2] = ["core", "helm"];
/// Within this much of new, a part is not worth mending.
pub const NEW: f32 = 0.005;

pub struct AboardPlugin;

impl Plugin for AboardPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Ships::found())
            .init_resource::<Sockets>()
            .init_resource::<worn::Worn>()
            .add_plugins((board::BoardPlugin, snap::SnapPlugin))
            .add_systems(
                Update,
                (claim, show, worn::weather, fly, wear, battered)
                    .chain()
                    .in_set(crate::base::Phase::React),
            )
            .add_systems(Last, keep);
    }
}

/// Every ship the player has, as fitted, and where it is kept.
#[derive(Resource)]
pub struct Ships {
    fleet: Fleet,
    settle: Option<f32>,
    /// Why the starship does not fly as fitted, if it does not.
    pub grounded: Option<String>,
}

impl Ships {
    fn found() -> Self {
        Self::of(crate::base::save::read(KEPT_AS, Some("fleet")).unwrap_or_default())
    }

    pub(crate) fn of(mut fleet: Fleet) -> Self {
        let rows = crate::base::rows::vehicles();
        let items = crate::base::rows::items();
        fleet
            .ships
            .retain(|fit| match kbve_registry::fit::fit(rows, items, fit) {
                Ok(_) | Err(Misfit::Underpowered { .. }) => true,
                Err(why) => {
                    warn!(
                        "aboard: the {} kept no longer fits ({why}); as it comes",
                        fit.vehicle
                    );
                    false
                }
            });
        if !fleet.ships.iter().any(|fit| fit.vehicle == FRAME) {
            fleet.ships.push(crate::craft::ship::stock(FRAME));
        }
        let mut ships = Self {
            fleet,
            settle: None,
            grounded: None,
        };
        ships.grounded = ships.flight().err().map(|why| why.to_string());
        ships
    }

    /// The starship as fitted.
    pub fn fit(&self) -> &Fit {
        self.fleet
            .ships
            .iter()
            .find(|fit| fit.vehicle == FRAME)
            .expect("the starship is always in the fleet")
    }

    fn fit_mut(&mut self) -> &mut Fit {
        self.settle.get_or_insert(SETTLE);
        self.fleet
            .ships
            .iter_mut()
            .find(|fit| fit.vehicle == FRAME)
            .expect("the starship is always in the fleet")
    }

    /// Any other craft of the fleet, as fitted.
    pub fn fit_of(&self, frame: &str) -> Option<&Fit> {
        self.fleet.ships.iter().find(|fit| fit.vehicle == frame)
    }

    /// Keeps any other craft with the fleet, as `fit` has it.
    pub fn keep_fit(&mut self, fit: Fit) {
        self.settle.get_or_insert(SETTLE);
        self.fleet.ships.retain(|was| was.vehicle != fit.vehicle);
        self.fleet.ships.push(fit);
    }

    pub fn flight(&self) -> Result<crate::craft::ship::Flight, Misfit> {
        crate::craft::ship::flight_of(self.fit())
    }

    /// What is fitted at `mount`, and how worn.
    pub fn at(&self, mount: &str) -> Option<(&str, f32)> {
        self.fit()
            .parts
            .iter()
            .find(|part| matches!(&part.at, Some(At::Mount(id)) if id == mount))
            .map(|part| (part.item.as_str(), part.wear))
    }

    /// Wears what is at `mount` by `by`, to broken at most.
    pub fn wear(&mut self, mount: &str, by: f32) {
        let fit = self.fit_mut();
        if let Some(part) = (fit.parts.iter_mut())
            .find(|part| matches!(&part.at, Some(At::Mount(id)) if id == mount))
        {
            part.wear = (part.wear + by).min(1.0);
        }
        self.grounded = self.flight().err().map(|why| why.to_string());
    }

    pub fn mend(&mut self, mount: &str) {
        let fit = self.fit_mut();
        if let Some(part) = (fit.parts.iter_mut())
            .find(|part| matches!(&part.at, Some(At::Mount(id)) if id == mount))
        {
            part.wear = 0.0;
        }
        self.grounded = self.flight().err().map(|why| why.to_string());
    }

    /// Takes what is at `mount` out: its item and wear.
    pub fn take_out(&mut self, mount: &str) -> Option<(String, f32)> {
        let fit = self.fit_mut();
        let at = (fit.parts.iter())
            .position(|part| matches!(&part.at, Some(At::Mount(id)) if id == mount))?;
        let part = fit.parts.remove(at);
        self.grounded = self.flight().err().map(|why| why.to_string());
        Some((part.item, part.wear))
    }

    /// Fits `item` at `mount`, worn by `wear`, if the fit allows it; a fit
    /// short of power is allowed, and leaves the ship grounded.
    pub fn fit_in(&mut self, mount: &str, item: &str, wear: f32) -> Result<(), Misfit> {
        let (fit, grounded) = self.tried(mount, item, wear)?;
        *self.fit_mut() = fit;
        self.grounded = grounded;
        Ok(())
    }

    /// Whether [`fit_in`](Self::fit_in) would fit it, and why the ship would
    /// not fly with it if it would not.
    pub fn would_fit(&self, mount: &str, item: &str, wear: f32) -> Result<Option<String>, Misfit> {
        self.tried(mount, item, wear).map(|(_, grounded)| grounded)
    }

    fn tried(&self, mount: &str, item: &str, wear: f32) -> Result<(Fit, Option<String>), Misfit> {
        let mut fit = self.fit().clone();
        fit.parts.push(kbve_proto::kbve::vehicle::v1::Fitted {
            item: item.into(),
            at: Some(At::Mount(mount.into())),
            turned: false,
            wear,
        });
        let rows = crate::base::rows::vehicles();
        match kbve_registry::fit::fit(rows, crate::base::rows::items(), &fit) {
            Ok(_) | Err(Misfit::Underpowered { .. }) => {}
            Err(why) => return Err(why),
        }
        let grounded = crate::craft::ship::flight_of(&fit).err();
        Ok((fit, grounded.map(|why| why.to_string())))
    }

    /// What is said of the part `name` just fitted, and whether it warns.
    fn fitted(&self, name: &str, menu: &I18n) -> (String, bool) {
        match &self.grounded {
            Some(why) => (
                menu.fmt(words::FITTED_SHORT, &[("part", &name), ("why", why)]),
                true,
            ),
            None => (menu.fmt(words::FITTED, &[("part", &name)]), false),
        }
    }

    /// Whether what is at `mount` serves: fitted, not broken, and the ship
    /// powered. Why not, if it does not.
    pub fn serves(&self, mount: &str) -> Result<(), String> {
        let Some((item, wear)) = self.at(mount) else {
            return Err("Nothing is fitted there.".into());
        };
        let name = item_row(item).map_or(item, |row| row.name.as_str());
        if health(wear) <= 0.0 {
            return Err(format!(
                "The {name} is broken. Mend it at the workbench's board."
            ));
        }
        if let Some(why) = &self.grounded {
            return Err(format!("No power aboard: {why}."));
        }
        Ok(())
    }
}

/// The `docs/itemdb` row of `item`.
pub fn item_row(item: &str) -> Option<&'static ItemRow> {
    crate::base::rows::items()
        .items
        .iter()
        .find(|row| row.r#ref == item)
}

pub fn module(item: &str) -> Option<&'static ModuleInfo> {
    item_row(item)?.module.as_ref()
}

/// The starship's mounts, as its row has them.
pub fn mounts() -> &'static [Mount] {
    crate::base::rows::vehicles()
        .vehicles
        .iter()
        .find(|v| v.r#ref == FRAME)
        .map_or(&[], |v| v.mounts.as_slice())
}

pub fn mount(id: &str) -> Option<&'static Mount> {
    mounts().iter().find(|m| m.id == id)
}

/// A mount's name as said: `berth-upper` is "Berth, upper".
pub fn label(id: &str) -> String {
    let mut words = id.split('-');
    let first = words.next().unwrap_or_default();
    let mut said = first[..1].to_uppercase() + &first[1..];
    let rest: Vec<&str> = words.collect();
    if !rest.is_empty() {
        said += ", ";
        said += &rest.join(" ");
    }
    said
}

/// Each mount's pieces once the ship is in, and whether they have been found.
#[derive(Resource, Default)]
pub struct Sockets {
    pub pieces: HashMap<String, Vec<Entity>>,
    /// The hull's outside pieces no mount draws.
    hull: Vec<Entity>,
    claimed: bool,
}

impl Sockets {
    /// The mount whose pieces `piece` is one of.
    pub fn of(&self, piece: Entity) -> Option<&str> {
        self.pieces
            .iter()
            .find(|(_, pieces)| pieces.contains(&piece))
            .map(|(mount, _)| mount.as_str())
    }
}

/// On a piece that draws a mount's module.
#[derive(Component, Debug)]
pub struct Fixture(pub String);

/// On a hold's crate whose rack is out: the hold it is one of again once the
/// rack is back.
#[derive(Component)]
struct Unheld(Entity);

/// A mount's at, in the laid-out scene's frame the pieces stand in: the
/// row's frame is from the footprint's middle at its soles, turned half round.
fn laid(at: Vec3) -> Option<Vec3> {
    let shape = crate::craft::starship::laid_out()?;
    Some(Vec3::new(
        shape.middle.x - at.x,
        shape.sole + at.y,
        shape.middle.y - at.z,
    ))
}

/// Whether a kit piece is of the hull's outside: its body, gear, cockpit
/// and fittings.
fn outside(piece: &str) -> bool {
    ["ship_parts__", "landing_gear__", "cockpit__sm_cockpit"]
        .iter()
        .any(|kind| piece.starts_with(kind))
}

/// Metres a mount's piece may stand from it.
const CLAIMS: f32 = 4.0;

/// Each mount with pieces, and the index and distance of each piece it
/// takes from `laid_out` (name, place): the nearest of each name it lists,
/// mounts in the row's order, one piece to one mount.
fn claims(laid_out: &[(&str, Vec3)]) -> Vec<(&'static Mount, Vec<(usize, f32)>)> {
    let mut taken: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    for mount in mounts().iter().filter(|m| !m.pieces.is_empty()) {
        let Some(at) = mount
            .at
            .as_ref()
            .and_then(|v| laid(Vec3::new(v.x, v.y, v.z)))
        else {
            continue;
        };
        let mut picked = Vec::new();
        for name in &mount.pieces {
            let nearest = (0..laid_out.len())
                .filter(|i| laid_out[*i].0 == name && !taken.contains(i))
                .map(|i| (i, laid_out[i].1.distance(at)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match nearest {
                Some((i, far)) => {
                    taken.insert(i);
                    picked.push((i, far));
                }
                None => warn!(
                    "aboard: {} names {name}, which the ship has no more of",
                    mount.id
                ),
            }
        }
        out.push((mount, picked));
    }
    out
}

/// Once the ship's pieces are in, each mount takes the nearest of each piece
/// it names, one piece to one mount.
#[allow(clippy::type_complexity)]
fn claim(
    mut commands: Commands,
    mut sockets: ResMut<Sockets>,
    ships: Res<Ships>,
    root: Query<Entity, With<Starship>>,
    placed: Query<(Entity, &Placed, &Transform, &ChildOf, Has<Usable>)>,
    parents: Query<&ChildOf>,
) {
    if sockets.claimed {
        return;
    }
    let Ok(root) = root.single() else {
        return;
    };
    let under = |entity: Entity| {
        let parent = parents.get(entity).map(ChildOf::parent).ok();
        parent == Some(root)
            || parent
                .and_then(|p| parents.get(p).ok())
                .map(ChildOf::parent)
                == Some(root)
    };
    let found: Vec<(Entity, &Placed, Vec3, bool)> = placed
        .iter()
        .filter(|(entity, ..)| under(*entity))
        .map(|(entity, placed, at, _, usable)| (entity, placed, at.translation, usable))
        .collect();
    if found.is_empty() {
        return;
    }
    sockets.claimed = true;
    let laid_out: Vec<(&str, Vec3)> = found
        .iter()
        .map(|(_, p, at, _)| (p.piece.as_str(), *at))
        .collect();
    let mut taken = HashSet::new();
    for (mount, picked) in claims(&laid_out) {
        let mut pieces = Vec::new();
        for (index, far) in picked {
            taken.insert(index);
            let (entity, placed, _, usable) = found[index];
            pieces.push(entity);
            let mut piece = commands.entity(entity);
            piece.insert(Fixture(mount.id.clone()));
            if !usable && mount.inside {
                let name = ships
                    .at(&mount.id)
                    .and_then(|(item, _)| item_row(item))
                    .map_or_else(|| label(&mount.id), |row| row.name.clone());
                piece.insert(Usable(name));
            }
            if far > CLAIMS {
                warn!("aboard: {} is {far:.1} m from {}", mount.id, placed.piece);
            }
        }
        sockets.pieces.insert(mount.id.clone(), pieces);
    }
    sockets.hull = (found.iter().enumerate())
        .filter(|(i, (_, placed, ..))| !taken.contains(i) && outside(&placed.piece))
        .map(|(_, (entity, ..))| *entity)
        .collect();
    info!(
        "aboard: {} mounts found their pieces, {} pieces of hull",
        sockets.pieces.len(),
        sockets.hull.len()
    );
}

/// Each mount's pieces shown and solid while something is fitted there, and
/// a hold's crates one of its hold only while their rack is in.
#[allow(clippy::type_complexity)]
fn show(
    mut commands: Commands,
    ships: Res<Ships>,
    sockets: Res<Sockets>,
    added: Query<(), Added<Part>>,
    parts: Query<(Entity, &Part, Has<ColliderDisabled>)>,
    mut pieces: Query<(&mut Visibility, Option<&mut Store>, Option<&Unheld>), With<Fixture>>,
) {
    if !ships.is_changed() && !sockets.is_changed() && added.is_empty() {
        return;
    }
    let mut empty: HashSet<Entity> = HashSet::new();
    for (mount, list) in &sockets.pieces {
        let fitted = ships.at(mount).is_some();
        for &piece in list {
            if !fitted {
                empty.insert(piece);
            }
            let Ok((mut seen, store, unheld)) = pieces.get_mut(piece) else {
                continue;
            };
            let want = match fitted {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            };
            seen.set_if_neq(want);
            match (fitted, store, unheld) {
                (false, Some(mut store), None) => {
                    if let Some(hold) = store.hold.take() {
                        commands.entity(piece).insert(Unheld(hold));
                    }
                }
                (true, Some(mut store), Some(&Unheld(hold))) => {
                    store.hold = Some(hold);
                    commands.entity(piece).remove::<Unheld>();
                }
                _ => {}
            }
        }
    }
    for (collider, part, disabled) in &parts {
        match (empty.contains(&part.0), disabled) {
            (true, false) => {
                commands.entity(collider).insert(ColliderDisabled);
            }
            (false, true) if sockets.of(part.0).is_some() => {
                commands.entity(collider).remove::<ColliderDisabled>();
            }
            _ => {}
        }
    }
}

/// The share of a stock ship's flight one whose power gives out aloft has
/// left to come down on.
const LIMP: f32 = 0.15;

/// The flown starship flies as it is fitted: slower worn, and limping with
/// too little to power it, which keeps it from setting off again.
fn fly(ships: Res<Ships>, mut all: Query<&mut Ship>) {
    for mut ship in &mut all {
        if ship.frame != FRAME || !(ships.is_changed() || ship.is_added()) {
            continue;
        }
        match ships.flight() {
            Ok(flight) => ship.flight = flight,
            Err(_) => {
                let stock = crate::craft::ship::stock(FRAME);
                if let Ok(flight) = crate::craft::ship::flight_of(&stock) {
                    ship.flight.top = flight.top * LIMP;
                    ship.flight.acceleration = flight.acceleration * LIMP;
                    ship.flight.turn = flight.turn * LIMP;
                }
            }
        }
    }
}

/// Flying wears the drives, the core and the helm, a second's worth at a
/// time.
fn wear(time: Res<Time>, mut ships: ResMut<Ships>, flown: Query<&Ship>, mut flying: Local<f32>) {
    let under_way = flown
        .iter()
        .any(|ship| ship.frame == FRAME && ship.velocity.length() > UNDER_WAY);
    if !under_way {
        return;
    }
    *flying += time.delta_secs();
    if *flying < WEARS_EVERY {
        return;
    }
    let secs = std::mem::take(&mut *flying);
    let worn: Vec<(String, f32)> = (ships.fit().parts.iter())
        .filter_map(|part| {
            let Some(At::Mount(mount)) = &part.at else {
                return None;
            };
            let kind = ModuleKind::try_from(module(&part.item)?.kind).ok()?;
            let rate = FLOWN.iter().find(|(k, _)| *k == kind)?.1;
            Some((mount.clone(), rate * secs))
        })
        .collect();
    let was = ships.grounded.clone();
    for (mount, by) in worn {
        ships.wear(&mount, by);
    }
    if ships.grounded.is_some() && was.is_none() {
        warn!("aboard: the starship is grounded: {:?}", ships.grounded);
    }
}

/// The mount a hit at `at`, in the hull's frame, wears: the nearest with
/// something fitted of those outside and those inside it reaches.
fn mount_hit(fit: &Fit, at: Vec3) -> Option<&'static str> {
    mounts()
        .iter()
        .filter(|m| !m.inside || REACHED.contains(&m.id.as_str()))
        .filter(|m| {
            (fit.parts.iter()).any(|part| matches!(&part.at, Some(At::Mount(id)) if *id == m.id))
        })
        .filter_map(|m| {
            let v = m.at.as_ref()?;
            Some((m.id.as_str(), Vec3::new(v.x, v.y, v.z).distance(at)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Hits on the starship wear its parts where they land, for mending aboard.
fn battered(mut hits: MessageReader<ShipHit>, mut ships: ResMut<Ships>) {
    for hit in hits.read().filter(|hit| hit.frame == FRAME) {
        let Some(mount) = mount_hit(ships.fit(), hit.at) else {
            continue;
        };
        let wear = ships.at(mount).map_or(0.0, |(_, wear)| wear);
        let by = (hit.damage * HIT_WEARS).min(HIT_MOST - wear);
        if by > 0.0 {
            ships.wear(mount, by);
        }
    }
}

/// The save's file for the fleet.
const KEPT_AS: &str = "fleet";

/// Changes are written together off the frame, and what is left of them as
/// the game closes.
fn keep(time: Res<Time<Real>>, mut ships: ResMut<Ships>, mut exits: MessageReader<AppExit>) {
    let closing = exits.read().next().is_some();
    let Some(left) = ships.settle.map(|left| left - time.delta_secs()) else {
        return;
    };
    let ships = ships.bypass_change_detection();
    if left > 0.0 && !closing {
        ships.settle = Some(left);
        return;
    }
    ships.settle = None;
    if crate::base::save::folder().is_some() {
        let fleet = ships.fleet.clone();
        match closing {
            true => crate::base::save::write(KEPT_AS, &fleet),
            false => bevy::tasks::IoTaskPool::get()
                .spawn(async move { crate::base::save::write(KEPT_AS, &fleet) })
                .detach(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Ships {
        Ships::of(Fleet::default())
    }

    #[test]
    fn a_new_game_has_the_starship_as_it_comes_and_it_flies() {
        let ships = fresh();
        assert_eq!(ships.fit(), &crate::craft::ship::stock(FRAME));
        assert!(ships.grounded.is_none(), "{:?}", ships.grounded);
        assert!(
            ships
                .at("galley")
                .is_some_and(|(item, _)| item == "galley-hob")
        );
        assert!(ships.serves("galley").is_ok());
    }

    #[test]
    fn a_part_taken_out_and_put_back_keeps_its_wear() {
        let mut ships = fresh();
        ships.wear("berth-fore", 0.4);
        let (item, wear) = ships.take_out("berth-fore").expect("a berth is there");
        assert!(ships.at("berth-fore").is_none());
        assert!(matches!(
            ships.fit_in("berth-fore", "galley-hob", 0.0),
            Err(Misfit::WrongPlace { .. })
        ));
        ships.fit_in("berth-fore", &item, wear).unwrap();
        assert_eq!(ships.at("berth-fore"), Some(("ship-berth", wear)));
    }

    #[test]
    fn a_broken_core_grounds_the_ship_and_stops_the_hob() {
        let mut ships = fresh();
        ships.wear("core", 1.0);
        assert!(ships.grounded.is_some());
        assert!(ships.serves("galley").is_err());
        ships.mend("core");
        assert!(ships.grounded.is_none());
        ships.wear("galley", 1.0);
        assert!(ships.serves("galley").unwrap_err().contains("broken"));
    }

    #[test]
    fn a_ship_whose_core_dies_aloft_can_still_be_brought_down() {
        let mut ships = fresh();
        ships.wear("core", 1.0);
        let mut app = App::new();
        app.insert_resource(ships).add_systems(Update, fly);
        let ship = app
            .world_mut()
            .spawn(Ship::new(FRAME, crate::craft::ship::flight().unwrap()))
            .id();
        app.update();
        let flight = app.world().get::<Ship>(ship).unwrap().flight;
        assert!(flight.top > 0.0 && flight.acceleration > 0.0 && flight.turn > 0.0);
    }

    #[test]
    fn a_ship_worn_every_second_is_still_kept() {
        let mut ships = fresh();
        ships.wear("core", 0.001);
        assert_eq!(ships.settle, Some(SETTLE));
        ships.settle = Some(0.5);
        ships.wear("core", 0.001);
        assert_eq!(ships.settle, Some(0.5));
    }

    #[test]
    fn a_hit_wears_the_part_it_lands_by_and_never_breaks_it() {
        let hit = |ships: &Ships, at| mount_hit(ships.fit(), at);
        let mut ships = fresh();
        let astern = Vec3::new(-9.0, 6.5, 22.0);
        assert_eq!(hit(&ships, astern), Some("engine-port"));
        assert_eq!(
            hit(&ships, Vec3::new(0.0, 12.0, 16.0)),
            Some("turret-dorsal")
        );
        assert_eq!(hit(&ships, Vec3::new(0.0, 6.0, -25.0)), Some("helm"));
        ships.take_out("engine-port");
        assert_ne!(hit(&ships, astern), Some("engine-port"));

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<ShipHit>()
            .insert_resource(fresh())
            .add_systems(Update, battered);
        let mut struck = |frame| {
            app.world_mut().write_message(ShipHit {
                frame,
                at: astern,
                damage: 5.0,
            });
            app.update();
            let ships = app.world().resource::<Ships>();
            assert!(ships.grounded.is_none(), "{:?}", ships.grounded);
            ships.at("engine-port").unwrap().1
        };
        assert_eq!(struck("fighter"), 0.0, "another ship's hit is its own");
        assert!((struck(FRAME) - 5.0 * HIT_WEARS).abs() < 1e-6);
        for _ in 0..200 {
            struck(FRAME);
        }
        assert!((struck(FRAME) - HIT_MOST).abs() < 1e-3);
    }

    #[test]
    fn mounts_are_said_plainly() {
        assert_eq!(label("berth-upper"), "Berth, upper");
        assert_eq!(label("core"), "Core");
        assert_eq!(label("hold-port"), "Hold, port");
    }

    #[test]
    fn every_mount_takes_each_piece_it_names_from_beside_it() {
        let Some(data) = crate::craft::starship::scene() else {
            return;
        };
        let laid_out: Vec<(&str, Vec3)> = data
            .placements
            .iter()
            .map(|p| (p.piece.as_str(), p.at.translation))
            .collect();
        for (mount, picked) in claims(&laid_out) {
            assert_eq!(picked.len(), mount.pieces.len(), "{} is short", mount.id);
            for (i, far) in picked {
                assert!(
                    far < CLAIMS,
                    "{}: {} is {far:.1} m off",
                    mount.id,
                    laid_out[i].0
                );
            }
        }
    }
}
