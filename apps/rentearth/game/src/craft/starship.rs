//! The starship: the Spaceship Kit's landed ship (`ships/spaceship_kit`,
//! baked by `bake/export_ship.sh`), set down on level ground near the player
//! once the city has them stood, drawn and made solid as the city's pieces.
//!
//! `RENTEARTH_STARSHIP=0` leaves it out; `RENTEARTH_STARSHIP_AT=x,z` sets it
//! down there (the home cell's frame) instead of on a berth found;
//! `RENTEARTH_STARSHIP_LIGHTS=0` leaves its lights out, to see what they cost.

use std::collections::HashMap;
use std::sync::OnceLock;

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::places::circuit::{Circuits, Power};
use crate::places::city::Arrival;
use crate::places::scene::{SceneData, pieces, read_at};
use crate::places::solid::Layer;

const FILE: &str = "ships/spaceship_kit/scene.json";
/// The sun the ship's own level lit it under (lux): its lights are brought up
/// to ours by as much.
const THEIR_SUN: f32 = 10.0;
/// What its lights gain for the light Unreal bounces round the cabin (its
/// lights' indirect is up to three) and its eye opening to the dark inside,
/// neither of which we have.
const BOUNCE: f32 = 35.0;
/// How far past the ship's own reach from the player a berth is looked for,
/// ring by ring, and how many spots on each.
const RINGS: [f32; 9] = [6.0, 12.0, 20.0, 30.0, 45.0, 60.0, 80.0, 105.0, 135.0];
const TURNS: usize = 24;
/// A berth's ground may rise and fall this much under the ship, lie this
/// far above or below the player's (so it can be walked to, not a roof),
/// must be clear this high over it and in the sun (a roof's shade is
/// indoors, however high), and runs this far past the ship each way.
const LEVEL: f32 = 1.0;
const REACH: f32 = 2.0;
const CLEAR: f32 = 16.0;
const IN_SUN: f32 = 2_000.0;
/// Where in the city the ship is looked to be set down nearest (the home
/// cell's frame): on the open deck west of the start, chosen in play.
const IN_CITY: Vec2 = Vec2::new(798.3, 139.9);
/// Of a berth's 45 samples, how many may stand on crates and such the ship
/// is set down over, or in their shade.
const CLUTTER: usize = 6;
const MARGIN: f32 = 2.0;
/// The piece the ship stands on: its landing gear's feet.
const FOOT: &str = "landing_gear_bottom";
/// Its pieces let down to the ground.
const LET_DOWN: [&str; 3] = ["landing_gear", "sm_gateway", "sm_back_door"];
/// No piece of the ship gives way to a coarser LOD nearer than this: from
/// inside, every one is within it, where a coarse one shows.
const LODS_FROM: f32 = 20.0;

pub struct StarshipPlugin;

impl Plugin for StarshipPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, land);
    }
}

/// Where its circuits' baked light is kept.
pub const LIGHT: &str = "ships/spaceship_kit/light";

/// What its lamps are scaled by to stand against our sun.
pub fn balance() -> f32 {
    bevy::light::light_consts::lux::RAW_SUNLIGHT / THEIR_SUN * BOUNCE
}

/// The ship's circuits from its vehicledb row, in the laid-out frame its
/// lamps stand in: the row's from the footprint's middle at its soles,
/// turned half round.
pub fn wired(shape: &Shape) -> Circuits {
    let hull = crate::base::rows::vehicles()
        .vehicles
        .iter()
        .find(|v| v.r#ref == "starship")
        .and_then(|v| v.hull.clone())
        .unwrap_or_default();
    Circuits::of_hull(&hull, |at| {
        Vec3::new(
            shape.middle.x - at.x,
            shape.sole + at.y,
            shape.middle.y - at.z,
        )
    })
}

/// On the ship's root.
#[derive(Component)]
pub struct Starship;

/// The ship in its own frame: its footprint's middle and half-size across
/// x and z, the height its feet stand at, where they stand, and how far over
/// them the hull's underside is about each of `landing::spots`.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub middle: Vec2,
    pub half: Vec2,
    pub sole: f32,
    pub feet: Vec<Vec2>,
    pub under: Vec<f32>,
}

/// The ship's scene and shape, read once; none if it is left out or not
/// fetched.
fn data() -> Option<&'static (SceneData, Shape)> {
    static DATA: OnceLock<Option<(SceneData, Shape)>> = OnceLock::new();
    DATA.get_or_init(|| {
        if crate::base::dev::get("RENTEARTH_STARSHIP").is_some_and(|v| v == "0") {
            return None;
        }
        let mut data = read_at(FILE)?;
        for lod in data.pieces.values_mut().flat_map(|p| p.lods.iter_mut()) {
            lod.from = lod.from.max(LODS_FROM);
        }
        let Some(shape) = shape(&data) else {
            warn!("starship: no piece of {FILE} has bounds");
            return None;
        };
        Some((data, shape))
    })
    .as_ref()
}

/// The kit's pawn's flight, as `bake/ship_flight.py` read it off its graph:
/// its spring arm is what the chase stands back by.
#[derive(serde::Deserialize, Debug, Clone)]
pub struct KitFlight {
    pub cruise: f32,
    pub camera: KitArm,
}

#[derive(serde::Deserialize, Debug, Clone, Copy)]
pub struct KitArm {
    pub arm: f32,
    pub rise: f32,
}

const FLIGHT: &str = "ships/spaceship_kit/flight.json";
/// The chase's distance when the kit's is not baked, and how many of the
/// ship's lengths it stands back at least: at the kit's own 35 m arm the
/// 58 m ship filled the screen and could not be steered by.
const CHASE: f32 = 40.0;
const LENGTHS_BACK: f32 = 1.5;

pub fn kit_flight() -> Option<&'static KitFlight> {
    static READ: OnceLock<Option<KitFlight>> = OnceLock::new();
    READ.get_or_init(|| crate::base::kept::read(&crate::assets_dir().join(FLIGHT)))
        .as_ref()
}

/// How far behind the flown ship the eye follows: the kit's arm, out to its
/// raised end, or a length and a half of the ship, whichever is the more.
pub fn chase() -> f32 {
    let arm = kit_flight().map_or(CHASE, |f| f.camera.arm.hypot(f.camera.rise));
    let length = laid_out().map_or(0.0, |s| s.half.y * 2.0);
    arm.max(length * LENGTHS_BACK)
}

/// What the kit's flying ship has that its landed one has not, as
/// `bake/ship_states_to_game.py` read it off the two blueprints.
#[derive(serde::Deserialize, Debug, Clone, Default)]
pub struct States {
    #[serde(default)]
    pub lit: Vec<Lit>,
    pub gas: Option<Gas>,
    pub jets: Option<JetColours>,
    pub turrets: Option<TurretRig>,
}

/// A material the landed ship has off and the flying one on.
#[derive(serde::Deserialize, Debug, Clone)]
pub struct Lit {
    pub piece: String,
    pub material: String,
    pub colour: [f32; 3],
    pub intensity: f32,
}

/// The reactors' gas: its mesh and texture (under the ship's folder), its
/// material's name in the mesh, two colours and power, and where it burns.
#[derive(serde::Deserialize, Debug, Clone)]
pub struct Gas {
    pub mesh: String,
    pub texture: Option<String>,
    pub material: String,
    pub colours: [[f32; 3]; 2],
    pub power: f32,
    pub at: Vec<[f32; 3]>,
}

#[derive(serde::Deserialize, Debug, Clone, Copy)]
pub struct JetColours {
    pub core: [f32; 3],
    pub outer: [f32; 3],
}

/// The turrets' pieces, and their heads' pivot and muzzle in a head's frame.
#[derive(serde::Deserialize, Debug, Clone)]
pub struct TurretRig {
    pub head: String,
    pub base: String,
    pub pivot: [f32; 3],
    pub muzzle: [f32; 3],
}

const STATES: &str = "ships/spaceship_kit/states.json";

pub fn states() -> Option<&'static States> {
    static READ: OnceLock<Option<States>> = OnceLock::new();
    READ.get_or_init(|| crate::base::kept::read(&crate::assets_dir().join(STATES)))
        .as_ref()
}

/// The ship's folder under `assets/`.
pub fn folder() -> &'static str {
    "ships/spaceship_kit"
}

/// The ship's shape, if it is in.
/// The ship's scene as it is laid out, for drawing it again elsewhere.
pub fn scene() -> Option<&'static SceneData> {
    data().map(|(data, _)| data)
}

pub fn laid_out() -> Option<&'static Shape> {
    data().map(|(_, shape)| shape)
}

/// The box every shown placement's piece fills, in the ship's frame.
pub fn shape(data: &SceneData) -> Option<Shape> {
    let dir = crate::assets_dir().join(&data.folder);
    let mut bounds: HashMap<&str, Option<(Vec3, Vec3)>> = HashMap::new();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    let (mut sole, mut feet) = (f32::MAX, Vec::new());
    let mut boxes: Vec<(Vec3, Vec3)> = Vec::new();
    for placement in data.placements.iter().filter(|p| p.visible) {
        let Some(piece) = data.pieces.get(&placement.piece) else {
            continue;
        };
        let Some((a, b)) = *bounds
            .entry(placement.piece.as_str())
            .or_insert_with(|| gltf_bounds(&dir.join(&piece.gltf)))
        else {
            continue;
        };
        let foot = placement.piece.contains(FOOT);
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for k in 0..8 {
            let corner = Vec3::new(
                if k & 1 == 0 { a.x } else { b.x },
                if k & 2 == 0 { a.y } else { b.y },
                if k & 4 == 0 { a.z } else { b.z },
            );
            let at = placement.at.transform_point(corner);
            lo = lo.min(at);
            hi = hi.max(at);
            (low, high) = (low.min(at), high.max(at));
            if foot {
                sole = sole.min(at.y);
            }
        }
        if foot {
            feet.push(placement.at.transform_point((a + b) * 0.5).xz());
        }
        if !LET_DOWN.iter().any(|part| placement.piece.contains(part)) {
            boxes.push((low, high));
        }
    }
    // A rotated piece's box reaches below its mesh: the ramp's, half a metre.
    let sole = if feet.is_empty() { lo.y } else { sole };
    let (middle, half) = ((lo.xz() + hi.xz()) * 0.5, (hi.xz() - lo.xz()) * 0.5);
    let about = half * crate::craft::landing::APART;
    let under = crate::craft::landing::spots()
        .map(|spot| {
            let at = middle + spot * half;
            boxes
                .iter()
                .filter(|(a, b)| {
                    (at + about).cmpgt(a.xz()).all() && (at - about).cmplt(b.xz()).all()
                })
                .map(|(a, _)| a.y - sole)
                .fold(f32::INFINITY, f32::min)
        })
        .collect();
    (lo.x <= hi.x).then_some(Shape {
        middle,
        half,
        sole,
        feet,
        under,
    })
}

/// A glTF's bounds off its accessors' min and max: its nodes stand at their
/// origin, as the bake writes them.
fn gltf_bounds(path: &std::path::Path) -> Option<(Vec3, Vec3)> {
    let file: serde_json::Value = crate::base::kept::read(path)?;
    let accessors = file["accessors"].as_array()?;
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for mesh in file["meshes"].as_array()? {
        for primitive in mesh["primitives"].as_array()? {
            let Some(index) = primitive["attributes"]["POSITION"].as_u64() else {
                continue;
            };
            let accessor = &accessors[index as usize];
            let corner = |key: &str| -> Option<Vec3> {
                let v = accessor[key].as_array()?;
                Some(Vec3::new(
                    v.first()?.as_f64()? as f32,
                    v.get(1)?.as_f64()? as f32,
                    v.get(2)?.as_f64()? as f32,
                ))
            };
            lo = lo.min(corner("min")?);
            hi = hi.max(corner("max")?);
        }
    }
    (lo.x <= hi.x).then_some((lo, hi))
}

/// Where `RENTEARTH_STARSHIP_AT=x,z` asks the ship be set down.
fn asked() -> Option<Vec2> {
    let v = crate::base::dev::get("RENTEARTH_STARSHIP_AT")?;
    let (x, z) = v.split_once(',')?;
    Some(Vec2::new(x.trim().parse().ok()?, z.trim().parse().ok()?))
}

/// The ground's top under `at`, looked for from `above` down: a solid's, or
/// the island's where there is none.
fn floor(spatial: &SpatialQuery, props: &SpatialQueryFilter, at: Vec2, above: f32) -> f32 {
    let from = Vec3::new(at.x, above, at.y);
    spatial
        .cast_ray(from, Dir3::NEG_Y, 2.0 * above.abs() + 200.0, true, props)
        .map(|hit| from.y - hit.distance)
        .unwrap_or_else(|| {
            crate::world::terrain::height(at.x, at.y).max(crate::world::terrain::SEA)
        })
}

/// A berth near `stand` for a footprint `half` each way: the first spot,
/// nearest rings first, whose ground across the footprint is level within
/// [`LEVEL`], within [`REACH`] of the player's own, clear [`CLEAR`] above,
/// and nothing between it and the sun. The ground's top at its middle.
fn berth(
    spatial: &SpatialQuery,
    props: &SpatialQueryFilter,
    stand: Vec3,
    half: Vec2,
    sunward: Dir3,
) -> Option<Vec3> {
    let above = stand.y + 40.0;
    let samples: Vec<Vec2> = (-2..=2)
        .flat_map(|i| (-4..=4).map(move |k| Vec2::new(i as f32 / 2.0, k as f32 / 4.0)))
        .map(|f| f * half)
        .collect();
    let (mut uneven, mut off_level, mut covered, mut shaded) = (0, 0, 0, 0);
    // With the sun low every open spot may lie in some shade: the sunniest.
    let mut sunniest: Option<(usize, Vec3)> = None;
    for ring in RINGS {
        for turn in 0..TURNS {
            let middle = stand.xz()
                + Vec2::from_angle(turn as f32 * std::f32::consts::TAU / TURNS as f32)
                    * (ring + half.max_element());
            let tops: Vec<f32> = samples
                .iter()
                .map(|&s| floor(spatial, props, middle + s, above))
                .collect();
            let mut sorted = tops.clone();
            sorted.sort_by(f32::total_cmp);
            let base = sorted[sorted.len() / 2];
            let floored = |y: f32| y <= base + LEVEL;
            let hole = sorted[0] < base - LEVEL || base < crate::world::terrain::SEA;
            if hole || tops.iter().filter(|&&y| !floored(y)).count() > CLUTTER {
                uneven += 1;
                continue;
            }
            if (base - stand.y).abs() > REACH {
                off_level += 1;
                continue;
            }
            let clear = samples.iter().zip(&tops).all(|(&s, &y)| {
                let at = middle + s;
                !floored(y)
                    || spatial
                        .cast_ray(Vec3::new(at.x, y + 0.5, at.y), Dir3::Y, CLEAR, true, props)
                        .is_none()
            });
            if !clear {
                covered += 1;
                continue;
            }
            let lit = samples
                .iter()
                .zip(&tops)
                .filter(|&(&s, &y)| {
                    let at = middle + s;
                    spatial
                        .cast_ray(Vec3::new(at.x, y + 1.0, at.y), sunward, IN_SUN, true, props)
                        .is_none()
                })
                .count();
            let spot = Vec3::new(middle.x, base, middle.y);
            if lit >= samples.len() - CLUTTER {
                return Some(spot);
            }
            if sunniest.is_none_or(|(most, _)| lit > most) {
                sunniest = Some((lit, spot));
            }
            shaded += 1;
        }
    }
    info!(
        "starship: berths refused: {uneven} uneven, {off_level} off the player's level, {covered} covered, {shaded} shaded"
    );
    sunniest.map(|(_, spot)| spot)
}

/// From the ship's middle to just off its side `toward` the player, inside
/// the margin its berth was found clear and level with.
fn off_side(toward: Vec2, half: Vec2) -> Vec2 {
    let toward = toward.normalize_or(Vec2::X);
    let edge = (half / toward.abs().max(Vec2::splat(1e-3))).min_element();
    toward * (edge + MARGIN * 0.75)
}

/// Once the player stands (the city set them down, or there is no city),
/// the ship is set down on a berth near [`IN_CITY`] or them, the player
/// beside it, and spawned there: its pieces
/// under its root, its colliders in the world, its lights.
fn land(
    mut commands: Commands,
    assets: Res<AssetServer>,
    arrival: Option<Res<Arrival>>,
    spatial: SpatialQuery,
    mut player: Query<(&mut Transform, &mut Figure), With<Player>>,
    suns: Query<(&GlobalTransform, &DirectionalLight)>,
    mut done: Local<bool>,
) {
    if *done || arrival.as_ref().is_some_and(|a| !a.here()) {
        return;
    }
    let Some((data, shape)) = data() else {
        *done = true;
        return;
    };
    let Ok((mut player, mut figure)) = player.single_mut() else {
        return;
    };
    *done = true;
    let props = SpatialQueryFilter::from_mask(Layer::Prop);
    let spot = match asked() {
        Some(at) => Some(Vec3::new(
            at.x,
            floor(&spatial, &props, at, player.translation.y + 200.0),
            at.y,
        )),
        None => {
            let sunward = suns
                .iter()
                .max_by(|a, b| a.1.illuminance.total_cmp(&b.1.illuminance))
                .map_or(Dir3::Y, |(at, _)| at.back());
            let half = shape.half + MARGIN;
            // Level with the open deck there, not the player, who may be
            // kept on a roof or a deck above it.
            let deck = floor(&spatial, &props, IN_CITY, player.translation.y + 200.0);
            let city = Vec3::new(IN_CITY.x, deck, IN_CITY.y);
            arrival
                .is_some()
                .then(|| berth(&spatial, &props, city, half, sunward))
                .flatten()
                .or_else(|| berth(&spatial, &props, player.translation, half, sunward))
        }
    };
    let Some(spot) = spot else {
        warn!(
            "starship: no level, clear berth near {:.1}",
            player.translation
        );
        return;
    };
    let offset = spot.xz() - shape.middle;
    let ground = shape
        .feet
        .iter()
        .map(|&f| floor(&spatial, &props, f + offset, spot.y + LEVEL + 0.5))
        .filter(|y| (y - spot.y).abs() <= LEVEL)
        .reduce(f32::max)
        .unwrap_or(spot.y);
    let frame = Transform::from_translation(Vec3::new(offset.x, ground - shape.sole, offset.y));
    let root = commands
        .spawn((
            Name::new("starship"),
            Starship,
            frame,
            Visibility::default(),
            wired(shape).baked_from(crate::assets_dir().join(LIGHT), balance()),
            Power::Off,
        ))
        .id();
    pieces::spawn(&mut commands, &assets, data, root, frame);
    let balance = balance();
    let beside = spot.xz() + off_side(player.translation.xz() - spot.xz(), shape.half);
    let stand = floor(&spatial, &props, beside, spot.y + LEVEL + 0.5);
    player.translation = Vec3::new(beside.x, stand, beside.y);
    figure.on = Some(stand);
    figure.aloft = None;
    figure.rising = 0.0;
    let lights = match crate::base::dev::get("RENTEARTH_STARSHIP_LIGHTS") {
        Some("0") => 0,
        _ => data.spawn_lights(&mut commands, root, balance),
    };
    info!(
        "starship: set down at {spot:.1}, feet on {ground:.2} ({:.0} x {:.0} m), {} placements, {lights} lights",
        shape.half.x * 2.0,
        shape.half.y * 2.0,
        data.placements.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pawn's own numbers, as the bake read them off its graph: it
    /// cruises at 60 m/s, as the vehicledb frame's speed has it, and its arm
    /// stands 35 m back and 15 up.
    #[test]
    fn the_kits_flight_is_read_as_its_pawn_flies() {
        if !crate::assets_dir().join(FLIGHT).is_file() {
            return;
        }
        let flight = kit_flight().expect("flight.json");
        // Its length is its pieces', which a checkout without the models
        // fetched has not.
        if laid_out().is_none() {
            return;
        }
        assert!((flight.cruise - 60.0).abs() < 1e-3, "{flight:?}");
        assert!((flight.camera.arm - 35.0).abs() < 1e-3, "{flight:?}");
        assert!(chase() > 80.0, "{}", chase());
        // Flying, both reactors light and burn gas, and its flames are blue.
        let states = states().expect("states.json");
        assert_eq!(states.lit.len(), 2, "{states:?}");
        assert_eq!(states.gas.as_ref().map(|g| g.at.len()), Some(2));
        let jets = states.jets.expect("jet colours");
        assert!(jets.core[2] > jets.core[1] && jets.outer[2] > jets.outer[0]);
        assert!(states.turrets.is_some());
        let fitted = crate::craft::ship::flight_of(&crate::craft::ship::stock("starship"))
            .expect("the starship flies as it comes");
        // Flown at least as fast as the kit's pawn cruises; faster by choice.
        assert!(fitted.top >= flight.cruise, "{fitted:?}");
    }

    /// The bake stands the ship on its landing gear: it is some 30 by 60
    /// metres, on three feet under a metre over its level's origin.
    #[test]
    fn the_baked_ship_has_the_shape_it_was_laid_out_with() {
        let Some(data) = read_at(FILE) else {
            return;
        };
        let shape = shape(&data).expect("bounds");
        assert!((25.0..40.0).contains(&(shape.half.x * 2.0)), "{shape:?}");
        assert!((45.0..70.0).contains(&(shape.half.y * 2.0)), "{shape:?}");
        assert!((0.5..1.2).contains(&shape.sole), "{shape:?}");
        assert_eq!(shape.feet.len(), 3, "{shape:?}");
    }

    /// Every lamp of the kit's is on a circuit of the row's: the hold's
    /// three, the passenger deck's one, the upper deck's six, the cockpit's
    /// one.
    #[test]
    fn every_lamp_is_on_a_circuit() {
        let Some((data, shape)) = data() else {
            return;
        };
        let circuits = wired(shape);
        let mut on = [0; 4];
        for light in data.lights(balance()) {
            let at = light.at.translation;
            let n = circuits
                .holding(at)
                .unwrap_or_else(|| panic!("{at} on none"));
            on[n] += 1;
        }
        assert_eq!(on, [3, 1, 6, 1]);
    }

    /// Each circuit's baked light is made from the ship as it is.
    #[test]
    fn the_ships_light_was_baked_from_the_ship_as_it_is() {
        let Some((data, shape)) = data() else {
            return;
        };
        let folder = crate::assets_dir().join(&data.folder);
        let made_from = crate::places::circuit_light::inputs(&folder, &wired(shape), balance())
            .expect("the ship's files read");
        for (id, ..) in wired(shape).boxes() {
            let path = crate::places::circuit_light::file(&crate::assets_dir().join(LIGHT), id);
            let Ok(bytes) = std::fs::read(&path) else {
                panic!("no baked light at {}: run bin/ship_light", path.display());
            };
            if bytes.starts_with(b"version https://git-lfs") {
                eprintln!("{} is an LFS pointer; not checked", path.display());
                continue;
            }
            let volume = crate::places::baked::Volume::read(&path).expect("the volume reads");
            assert_eq!(
                volume.made_from, made_from,
                "the ship changed since {id}'s light was baked: run bin/ship_light"
            );
        }
    }
}
