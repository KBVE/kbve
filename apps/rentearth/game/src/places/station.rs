//! Meridian Station: Laya Design's space cantina in orbit, its demo layout
//! grown to more pads (`bake/station_grow.py`), spawned from its mapdb row as
//! the city is from its own, with ships coming and going.
//!
//! Its row places it out between home and Ochre; it is kept there in home's
//! axes and drawn where that lies from the ship out of the air. Within [`DOCK_AT`] of a ship
//! out of the air the station holds still in the world and the ship flies
//! round it as in the air ([`Docking`]), so it can land on a pad and be
//! walked off; the station's colliders are put where it is drawn as that
//! starts.
//!
//! `RENTEARTH_STATION=0` leaves it out.

use std::sync::OnceLock;

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::places::scene::{self, Place, SceneData, pieces};
use crate::world::planet::Globe;
use crate::world::space::Space;

pub mod beacon;
pub mod inside;
pub mod lights;
pub mod visitors;

/// The station's mapdb row.
pub const STATION: &str = "meridian";
const PAD: &str = "landing_pad__sm_landing_pad";
/// A pad's deck over its middle, and half its width (kit.json).
pub const PAD_DECK: f32 = 4.577;
pub const PAD_HALF: f32 = 13.727;
/// A ship out of the air this near docks, and this far off is out again.
pub const DOCK_AT: f64 = 8_000.0;
const UNDOCK_AT: f64 = 10_000.0;
/// Further off than this it is not drawn, nor its beacon shown.
pub const SEEN_TO: f64 = 400_000.0;
/// Out of the air the station is moved only once it is off by this share of
/// how far it is: a fraction of a pixel.
const SLACK: f64 = 1e-4;

fn row() -> Option<&'static Place> {
    static ROW: OnceLock<Option<Place>> = OnceLock::new();
    ROW.get_or_init(|| {
        scene::places_of(STATION)
            .into_iter()
            .find(|p| p.r#ref == STATION)
    })
    .as_ref()
}

/// The station's name, as its row gives it.
pub fn name() -> &'static str {
    row().map_or(STATION, |row| row.name.as_str())
}

/// Where the station is from home's middle, in home's axes, wherever the
/// world is: its row's share of the way to Ochre and off to the side of it,
/// or its anchor laid on home's plane.
pub fn orbit() -> Option<DVec3> {
    let row = row()?;
    if let Some((share, aside)) = row.between {
        let way = crate::world::space::ochre_at();
        let side = way.cross(DVec3::Y).normalize();
        return Some(way * f64::from(share) + side * f64::from(aside));
    }
    let (at, _) = row.anchor?;
    Some(Globe::home().out(at))
}

/// The station's scene, read once; none if it is left out or not there.
pub fn data() -> Option<&'static SceneData> {
    static DATA: OnceLock<Option<SceneData>> = OnceLock::new();
    DATA.get_or_init(|| {
        if crate::base::dev::get("RENTEARTH_STATION") == Some("0") {
            return None;
        }
        scene::read_at(row()?.scene.as_deref()?)
    })
    .as_ref()
}

/// A landing pad, in the station's own frame: the middle of its deck, the
/// way out from the station it faces, and its half extents along and across
/// that way.
#[derive(Clone, Copy, Debug)]
pub struct Pad {
    pub deck: Vec3,
    pub out: Vec3,
    pub half: Vec2,
}

/// Every pad of the station, the demo's and those grown past them.
#[derive(Resource, Default, Debug)]
pub struct Pads(pub Vec<Pad>);

/// The pads among a scene's placements, in its frame.
pub fn pads_of(data: &SceneData) -> Vec<Pad> {
    data.placements
        .iter()
        .filter(|p| p.piece == PAD)
        .map(|p| Pad {
            deck: p.at.translation + p.at.up() * PAD_DECK,
            out: p.at.right().as_vec3(),
            half: p.at.scale.xz().abs() * PAD_HALF,
        })
        .collect()
}

/// The cantina's door, in the station's frame.
pub fn door() -> Option<Vec3> {
    (data()?.placements.iter())
        .find(|p| p.piece == inside::LEAF)
        .map(|p| p.at.translation)
}

/// Where a save kept on the station sets the ship down, in the station's
/// frame: the grown pads a starship fits first, then the kit's own, each
/// nearest the cantina's door first.
pub fn berths() -> Vec<Pad> {
    let Some(data) = data() else {
        return Vec::new();
    };
    let door = door().unwrap_or(Vec3::ZERO);
    let mut pads = pads_of(data);
    pads.sort_by(|a, b| {
        let kit = |p: &Pad| p.half.max_element() <= PAD_HALF * 1.01;
        let off = |p: &Pad| p.deck.distance(door);
        (kit(a), off(a))
            .partial_cmp(&(kit(b), off(b)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    pads
}

/// The station's root: what is drawn of it and its visitors, moved whole.
#[derive(Component)]
pub struct Station {
    /// Where its colliders were last put; none while they are put away.
    pinned: Option<Transform>,
}

/// A ship out of the air near enough to dock: the station holds still at
/// `root` in the world, which is `planet` from the planet's middle.
#[derive(Clone, Copy, Debug)]
pub struct Zone {
    pub root: Vec3,
    pub planet: DVec3,
}

impl Zone {
    /// Where a place in the world near the station is over the planet.
    pub fn planet_of(&self, globe: &Globe, at: Vec3) -> DVec3 {
        self.planet + globe.planetward(at - self.root)
    }
}

#[derive(Resource, Default, Debug)]
pub struct Docking {
    pub zone: Option<Zone>,
}

pub struct StationPlugin;

impl Plugin for StationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pads>()
            .init_resource::<Docking>()
            .add_systems(Startup, spawn)
            .add_systems(Update, place.before(crate::base::Phase::Fly))
            .add_systems(PostUpdate, pin.before(TransformSystems::Propagate))
            .add_plugins((
                visitors::VisitorsPlugin,
                inside::InsidePlugin,
                beacon::BeaconPlugin,
                lights::LightsPlugin,
            ));
    }
}

fn spawn(mut commands: Commands, assets: Res<AssetServer>, globe: Res<Globe>) {
    let Some(data) = data() else {
        return;
    };
    let Some(frame) = orbit()
        .and_then(|at| globe.back(at))
        .map(Transform::from_translation)
    else {
        warn!("station: {STATION}'s row has no anchor");
        return;
    };
    let root = commands
        .spawn((
            Name::new(STATION),
            Station { pinned: None },
            frame,
            Visibility::default(),
            crate::world::space::Aloft,
        ))
        .id();
    let surfaces = crate::world::surface::read(&data.folder, &assets);
    commands.queue(move |world: &mut World| {
        world
            .resource_mut::<crate::world::surface::Surfaces>()
            .add(surfaces);
    });
    pieces::spawn(&mut commands, &assets, data, root, frame);
    let lights = data.spawn_lights(&mut commands, root, data.balance());
    let lamps = inside::light(&mut commands, root, &data.placements);
    let pads = pads_of(data);
    info!(
        "station: {} pads, {lights} lights and {lamps} lamps, at {}",
        pads.len(),
        frame.translation
    );
    commands.insert_resource(Pads(pads));
}

/// Where the station is drawn and whether a ship docks with it.
fn place(
    globe: Res<Globe>,
    space: Option<Res<Space>>,
    mut docking: ResMut<Docking>,
    ship: Query<&Transform, (With<crate::actors::camera::Followed>, Without<Station>)>,
    mut station: Query<(&mut Transform, &mut Visibility), With<Station>>,
) {
    let (Ok((mut at, mut seen)), Some(planet)) = (station.single_mut(), orbit()) else {
        return;
    };
    let out = space.as_ref().and_then(|space| space.at);
    let wanted = match (out, ship.single()) {
        (Some(ship_planet), Ok(ship)) => {
            let off = planet.distance(ship_planet);
            docking.zone = match docking.zone {
                Some(zone) if off <= UNDOCK_AT => Some(zone),
                _ if off < DOCK_AT => Some(Zone {
                    root: ship.translation + globe.turned(planet - ship_planet),
                    planet,
                }),
                _ => None,
            };
            match docking.zone {
                Some(zone) => Some(zone.root),
                None if off < SEEN_TO => {
                    Some(ship.translation + globe.turned(planet - ship_planet))
                }
                None => None,
            }
        }
        _ => {
            docking.zone = None;
            globe
                .back(planet)
                .filter(|at| f64::from(at.length()) < SEEN_TO)
        }
    };
    let Some(wanted) = wanted.map(Transform::from_translation) else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    let off = at.translation.distance(wanted.translation) as f64;
    let far = out.map(|ship| ship.distance(planet)).unwrap_or(0.0);
    if docking.zone.is_some()
        || off > far * SLACK
        || at.rotation.angle_between(wanted.rotation) > 1e-3
    {
        at.set_if_neq(wanted);
    }
}

/// Where the station's colliders are put away: out of the way of anything.
const PUT_AWAY: Vec3 = Vec3::new(0.0, 1.0e6, 0.0);

/// The station's colliders put where it is drawn, once a ship has docked
/// and it stands somewhere they are not, and away as it leaves: each from its placement in the
/// station, as the station's first frame is too far out for an f32 to carry
/// them from it to within metres.
fn pin(
    docking: Res<Docking>,
    mut station: Query<(Entity, &Transform, &mut Station)>,
    placed: Query<(&ChildOf, &Transform), Without<scene::Part>>,
    mut parts: Query<(&scene::Part, &mut Transform), Without<Station>>,
) {
    let Ok((root, at, mut station)) = station.single_mut() else {
        return;
    };
    let wanted = docking.zone.map(|_| *at);
    if station.pinned == wanted {
        return;
    }
    let at = wanted.unwrap_or(Transform::from_translation(PUT_AWAY));
    let mut moved = 0;
    for (part, mut shape) in &mut parts {
        let Ok((child, local)) = placed.get(part.0) else {
            continue;
        };
        if child.parent() == root {
            *shape = at.mul_transform(Transform {
                scale: local.scale.abs(),
                ..*local
            });
            moved += 1;
        }
    }
    station.pinned = wanted;
    info!(
        "station: docked {}, {moved} colliders put",
        wanted.is_some()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_station_is_in_orbit_with_its_grown_pads() {
        let at = orbit().expect("meridian's row places it");
        let ochre = crate::world::space::ochre_at();
        let (home_off, ochre_off) = (at.length(), at.distance(ochre));
        assert!(
            (home_off / ochre_off - 1.0).abs() < 0.01,
            "midway: {home_off} m from home, {ochre_off} from Ochre"
        );
        let apart = at.normalize().dot(ochre.normalize()).acos();
        assert!(
            apart > 0.1,
            "its mark stands off Ochre's from home: {apart} rad"
        );
        let Some(data) = data() else {
            eprintln!("the station's pieces are LFS pointers here; its layout is not checked");
            return;
        };
        let pads = pads_of(data);
        assert_eq!(
            pads.len(),
            16,
            "the demo's 8 pads and two tiers past each pair"
        );
        let span = |p: &Pad| {
            let along = p.out.abs() * p.half.x + p.out.cross(Vec3::Y).abs() * p.half.y;
            along.xz()
        };
        for (i, a) in pads.iter().enumerate() {
            for b in &pads[i + 1..] {
                let apart = (a.deck - b.deck).xz().abs() - span(a) - span(b);
                assert!(
                    apart.max_element() >= -0.01,
                    "pads at {} and {} overlap",
                    a.deck,
                    b.deck
                );
            }
        }
        let starship = 58.0;
        let first = berths()[0];
        assert!(
            first.half.min_element() * 2.0 > starship,
            "a save kept aboard sets down on a pad the starship fits: {:?}",
            first.half
        );
        assert!(
            !data
                .placements
                .iter()
                .any(|p| p.piece.contains("skysphere")),
            "the level's sky sphere is left out"
        );
    }

    #[test]
    fn docked_a_place_by_the_station_is_where_it_is_over_the_planet() {
        let globe = Globe::starter();
        let planet = orbit().unwrap();
        let zone = Zone {
            root: Vec3::new(30.0, 20_000.0, -50.0),
            planet,
        };
        assert!(zone.planet_of(&globe, zone.root).distance(planet) < 1e-6);
        let above = zone.planet_of(&globe, zone.root + Vec3::Y * 100.0);
        assert!((above.distance(planet) - 100.0).abs() < 1e-3);
    }
}
