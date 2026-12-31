//! Cirrus, the player's base: the spawn rules over the city's scene, which
//! `scene` spawns from its files and its mapdb row.
//!
//! The player starts on the main deck, held above it until the city's floors
//! are solid, then set down on the first spot in the sun; till then a
//! loading screen covers the view and counts the pieces made solid. The
//! fighter is set down beside them on the first level, open square of deck.
//!
//! The city is lit by a grid of shadowless fill lights over its decks, found
//! by casting down through it once it is solid, as Unreal's level lit it
//! with giant rect lights standing in for bounce light: in Bevy's low
//! ambient the city's shade was near black. Figures may walk its decks:
//! their plan joins the island's in `solid::Grounds`.
//!
//! `RENTEARTH_CITY=0` leaves the city out; `RENTEARTH_START` keeps the
//! player where it says.

use std::collections::HashMap;

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::places::scene::{Placement, Role, Solidity, Undrawn};
use crate::places::solid::{Grounds, Layer};

/// Where the city's own origin stands in the home cell's frame: its mapdb
/// row's anchor (`scene::anchor`).
fn anchor() -> Vec3 {
    crate::places::scene::anchor().0
}
/// How far above the chosen street the player is held while the city loads,
/// and how far down from there a floor is looked for.
const HELD_ABOVE: f32 = 3.0;
const FLOOR_BELOW: f32 = 20.0;
/// How far toward the sun a start must be clear: in sunlight, not in a
/// tower's shadow, under a deck or a roof. The city's own lights are not
/// drawn yet and the ambient is low, so its shade is near black.
const IN_SUN: f32 = 2_000.0;
/// Where the fighter waits when the player arrives: a level square this
/// wide either way of its middle (the ship is ten metres), clear this high (over a hall's roof),
/// looked for on rings this far out from the player.
const BERTH_HALF: f32 = 7.5;
const BERTH_LEVEL: f32 = 0.6;
const BERTH_CLEAR: f32 = 100.0;
const BERTH_RINGS: [f32; 4] = [20.0, 30.0, 40.0, 55.0];
/// The player starts this far from the berth's middle: off the ship, inside
/// the level square.
const BESIDE: f32 = 7.0;
/// The main deck the base is on: the pack's great landing pad, the placement
/// of it nearest the city's origin, and how far over it a start is looked for.
const DECK: &str = "landing_pad__sm_landing_pad__v";
const DECK_REACH: f32 = 160.0;
const DECK_STEP: f32 = 20.0;
/// The city's fill: a shadowless light over the floors every this far
/// across, on each of the top few decks a column passes down through, as
/// the pack's own giant rect lights stand in for bounce light in Unreal.
/// Each hangs this far over its floor, reaching this far, this bright
/// (lumens: about 40% of the sun on the floor beneath), this colour.
const FILL_STEP: f32 = 50.0;
const FILL_DECKS: usize = 3;
const FILL_ABOVE: f32 = 12.0;
const FILL_RANGE: f32 = 80.0;
const FILL_LUMENS: f32 = 100_000_000.0;
const FILL_COLOUR: Color = Color::srgb(0.85, 0.9, 1.0);
/// How bright each kind of light is seen by night, of how it is seen by day.
/// The fill stands in for sunlight thrown back off the decks, and by night
/// there is the moon's to throw: a little. A lamp is seen brighter in the
/// dark, as lamps are, and not the sixty-four times the eye's exposure opens.
const FILL_BY_NIGHT: f32 = 0.045;
const LAMPS_BY_NIGHT: f32 = 2.5;
/// The lamps' share under a roof: an eighth, against the exposure's four
/// times, so on screen half as bright as in the open.
const LAMPS_ROOFED: f32 = 0.125;

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.carry_resource::<City>()
            .carry_resource::<crate::places::solid::Grounds>()
            .add_systems(Startup, (load, clustering))
            .add_systems(Update, (arrive, screen, uncull).chain())
            .add_systems(
                Update,
                (light_up, dim)
                    .chain()
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(PostUpdate, hold.in_set(crate::base::Phase::Chase));
    }
}

/// Every triangle of the city that can be reached, as it stands in the
/// world: what the map draws it from. Each piece at its coarsest, which is
/// plenty from straight above. Reads the city's files, so not for a frame's
/// thread.
pub fn plan() -> Vec<[Vec3; 3]> {
    let Some(data) = crate::places::scene::data() else {
        return Vec::new();
    };
    let dir = crate::assets_dir().join(&data.folder);
    let stood = crate::places::scene::city_frame();
    let mut cached: HashMap<&str, Option<Vec<[Vec3; 3]>>> = HashMap::new();
    let mut all = Vec::new();
    for placement in reached(&data.placements) {
        let Some(piece) = data.pieces.get(&placement.piece) else {
            continue;
        };
        let coarsest = piece.lods.last().map_or(&piece.gltf, |lod| &lod.gltf);
        let Some(triangles) = cached
            .entry(placement.piece.as_str())
            .or_insert_with(|| triangles(&dir.join(coarsest)))
        else {
            continue;
        };
        let at = stood * placement.at;
        all.extend(
            triangles
                .iter()
                .map(|corners| corners.map(|corner| at.transform_point(corner))),
        );
    }
    all
}

/// The placements a figure can reach: the city's, not the backdrop or the
/// grass.
fn reached(placements: &[Placement]) -> impl Iterator<Item = &Placement> {
    placements.iter().filter(|p| p.role() == Role::City)
}

/// A glTF's triangles in its own frame, read straight off its buffer: the
/// asset server would have it as a mesh, some frames from now and on the
/// frame's own threads.
fn triangles(gltf: &std::path::Path) -> Option<Vec<[Vec3; 3]>> {
    let file: serde_json::Value = crate::base::kept::read(gltf)?;
    let bytes = std::fs::read(gltf.with_file_name(file["buffers"][0]["uri"].as_str()?)).ok()?;
    // Where an accessor's elements lie: its first byte, the step from one
    // to the next if the view sets one, how many, and what they are made of.
    let lie = |index: u64| {
        let accessor = &file["accessors"][index as usize];
        let view = &file["bufferViews"][accessor["bufferView"].as_u64()? as usize];
        let first =
            view["byteOffset"].as_u64().unwrap_or(0) + accessor["byteOffset"].as_u64().unwrap_or(0);
        Some((
            first as usize,
            view["byteStride"].as_u64().map(|step| step as usize),
            accessor["count"].as_u64()? as usize,
            accessor["componentType"].as_u64()?,
        ))
    };
    let mut found = Vec::new();
    for mesh in file["meshes"].as_array()? {
        for primitive in mesh["primitives"].as_array()? {
            let (Some(corners), Some(order)) = (
                primitive["attributes"]["POSITION"].as_u64().and_then(lie),
                primitive["indices"].as_u64().and_then(lie),
            ) else {
                continue;
            };
            let corner = |n: usize| {
                let at = corners.0 + n * corners.1.unwrap_or(12);
                let part = |k: usize| {
                    bytes
                        .get(at + k * 4..at + k * 4 + 4)
                        .map(|four| f32::from_le_bytes([four[0], four[1], four[2], four[3]]))
                };
                Some(Vec3::new(part(0)?, part(1)?, part(2)?))
            };
            let wide = match order.3 {
                5121 => 1,
                5123 => 2,
                5125 => 4,
                _ => continue,
            };
            let which = |n: usize| {
                let at = order.0 + n * order.1.unwrap_or(wide);
                let held = bytes.get(at..at + wide)?;
                Some(
                    held.iter()
                        .rev()
                        .fold(0usize, |all, byte| all << 8 | *byte as usize),
                )
            };
            for n in 0..order.2 / 3 {
                let (Some(a), Some(b), Some(c)) = (
                    which(n * 3).and_then(corner),
                    which(n * 3 + 1).and_then(corner),
                    which(n * 3 + 2).and_then(corner),
                ) else {
                    continue;
                };
                found.push([a, b, c]);
            }
        }
    }
    Some(found)
}

#[derive(Resource)]
struct City {
    /// The decks' plan in the world, which the fill is hung over.
    deck: Rect,
    /// Where the player may be set down, nearest the middle first: the first
    /// under open sky is taken.
    streets: Vec<Vec3>,
}

impl Carried for City {
    fn carry(&mut self, by: &Rebased) {
        self.deck.carry(by);
        self.streets.carry(by);
    }
}

/// Where the player waits for the city: until its floors are solid, then
/// once more to be set down on one.
#[derive(Resource, PartialEq, Eq, Debug)]
pub enum Arrival {
    Holding,
    /// Colliders spawned this many frames ago: physics has to see them
    /// before a ray can hit them.
    Settling(u8),
    Arrived,
}

impl Arrival {
    pub fn here(&self) -> bool {
        *self == Self::Arrived
    }
}

/// The city's spawn rules over its scene (which `scene` spawns): where the
/// player may be set down, and the decks' plan, walkable and lit.
fn load(mut commands: Commands) {
    let Some(data) = crate::places::scene::data() else {
        return;
    };
    let city = crate::places::scene::city_frame();
    // `RENTEARTH_CITY_SPOT=x,z` (the city's frame) sets the player down
    // there, sun or shade: to look at one piece of the city.
    let streets: Vec<Vec3> = match spot() {
        Some(spot) => vec![spot],
        None => streets(&data.placements),
    }
    .into_iter()
    .map(|at| city.transform_point(at))
    .collect();
    let deck = footprint(&data.placements, 0.0);
    let walked = footprint(&data.placements, APART);
    commands.queue(move |world: &mut World| {
        world.get_resource_or_init::<Grounds>().0.push(walked);
    });
    commands.insert_resource(City { deck, streets });
    commands.insert_resource(Arrival::Holding);
}

/// Where `RENTEARTH_CITY_SPOT=x,z[,y]` asks the player be set down: held
/// over it (`y` metres up the city's frame, or high), to be dropped onto
/// the first floor under that: a `y` under an overhang sets them down
/// beneath it.
fn spot() -> Option<Vec3> {
    let v = crate::base::dev::get("RENTEARTH_CITY_SPOT")?;
    let mut parts = v.split(',').map(|p| p.trim().parse::<f32>().ok());
    let (x, z) = (parts.next()??, parts.next()??);
    let y = parts.next().flatten().unwrap_or(HELD_ABOVE * 3.0);
    Some(Vec3::new(x, y, z))
}

/// Once every piece is solid, the player is set down: holding becomes
/// settling.
fn arrive(solidity: Option<Res<Solidity>>, arrival: Option<ResMut<Arrival>>) {
    let (Some(solidity), Some(mut arrival)) = (solidity, arrival) else {
        return;
    };
    if *arrival == Arrival::Holding && solidity.left() == 0 {
        *arrival = Arrival::Settling(0);
    }
}

/// Metres between the city's pieces past which those beyond are not of it.
const APART: f32 = 60.0;

/// The plan of the city's decks in the world: every reachable
/// placement's origin, the outer 2% each way left off (a few pieces stand
/// kilometres out) but for what lies within `apart` of the next one in, with
/// a margin for the pieces' own width.
fn footprint(placements: &[Placement], apart: f32) -> Rect {
    const MARGIN: f32 = 40.0;
    let city = crate::places::scene::city_frame();
    let mut xs: Vec<f32> = Vec::new();
    let mut zs: Vec<f32> = Vec::new();
    for placement in reached(placements) {
        let at = city.transform_point(placement.at.translation);
        xs.push(at.x);
        zs.push(at.z);
    }
    if xs.is_empty() {
        return Rect::from_center_size(city.translation.xz(), Vec2::ZERO);
    }
    xs.sort_by(f32::total_cmp);
    zs.sort_by(f32::total_cmp);
    let (x, z) = (bounds(&xs, apart), bounds(&zs, apart));
    Rect::new(x.0 - MARGIN, z.0 - MARGIN, x.1 + MARGIN, z.1 + MARGIN)
}

/// The middle 96% of `sorted`, and on out to the first gap of `apart`.
fn bounds(sorted: &[f32], apart: f32) -> (f32, f32) {
    let last = sorted.len() - 1;
    let (mut lo, mut hi) = ((last as f32 * 0.02) as usize, (last as f32 * 0.98) as usize);
    while lo > 0 && sorted[lo] - sorted[lo - 1] < apart {
        lo -= 1;
    }
    while hi < last && sorted[hi + 1] - sorted[hi] < apart {
        hi += 1;
    }
    (sorted[lo], sorted[hi])
}

/// The fill lights, once the city is solid: down each column of a grid over
/// the decks, a light over the first few floors it meets.
fn light_up(
    mut commands: Commands,
    city: Option<Res<City>>,
    arrival: Option<Res<Arrival>>,
    spatial: SpatialQuery,
    mut lit: Local<bool>,
) {
    let (Some(city), Some(arrival)) = (city, arrival) else {
        return;
    };
    if *lit || matches!(*arrival, Arrival::Holding | Arrival::Settling(0..=1)) {
        return;
    }
    *lit = true;
    let props = SpatialQueryFilter::from_mask(Layer::Prop);
    let top = anchor().y + 300.0;
    let mut count = 0;
    for column in columns(city.deck, FILL_STEP) {
        let mut from = Vec3::new(column.x, top, column.y);
        for _ in 0..FILL_DECKS {
            let Some(hit) = spatial.cast_ray(from, Dir3::NEG_Y, 600.0, true, &props) else {
                break;
            };
            let floor = from - Vec3::Y * hit.distance;
            commands.spawn((
                Fill,
                PointLight {
                    color: FILL_COLOUR,
                    intensity: FILL_LUMENS,
                    range: FILL_RANGE,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(floor + Vec3::Y * FILL_ABOVE),
            ));
            count += 1;
            // On through the deck, to the one under it.
            from = floor - Vec3::Y * 3.0;
        }
    }
    info!("city: {count} fill lights");
}

/// The city's lights follow the day. Each is set for noon, and the eye's
/// exposure opens sixty-four times by night: left as they were, the fill
/// washed every deck out white once the sun was down. What a shadowed copy
/// has taken of one (`cast`) is left out of it.
pub(super) fn dim(
    day: Option<Res<crate::world::sky::Day>>,
    roofed: Res<crate::world::sky::Roofed>,
    casting: Res<crate::places::cast::Casting>,
    mut fills: Query<(Entity, &mut PointLight), With<Fill>>,
    mut lamps: Query<(
        Entity,
        &mut bevy::light::RectLight,
        &crate::places::scene::Balanced,
        Option<&super::circuit::Level>,
    )>,
    mut bulbs: Query<
        (
            Entity,
            &mut PointLight,
            &crate::places::scene::Balanced,
            Option<&super::circuit::Level>,
        ),
        Without<Fill>,
    >,
) {
    let Some(day) = day else {
        return;
    };
    let left = |entity| 1.0 - casting.taken(crate::places::cast::Source::Key(entity));
    let near = |now: f32, wanted: f32| (now - wanted).abs() <= wanted * 0.01;
    let fill = fill_lumens(&day);
    for (entity, mut lamp) in &mut fills {
        let lumens = fill * left(entity);
        if !near(lamp.intensity, lumens) {
            lamp.intensity = lumens;
        }
    }
    let share = lamp_share(&day, roofed.0);
    let lit = |level: Option<&super::circuit::Level>| level.map_or(1.0, |level| level.0);
    for (entity, mut lamp, balanced, level) in &mut lamps {
        let lumens = balanced.0 * share * lit(level) * left(entity);
        if !near(lamp.intensity, lumens) {
            lamp.intensity = lumens;
        }
    }
    for (entity, mut bulb, balanced, level) in &mut bulbs {
        let lumens = balanced.0 * share * lit(level) * left(entity);
        if !near(bulb.intensity, lumens) {
            bulb.intensity = lumens;
        }
    }
}

fn seen(day: &crate::world::sky::Day, by_night: f32) -> f32 {
    let light = day.light();
    (by_night + (1.0 - by_night) * light) / day.gain()
}

/// Lumens of each fill light now.
pub fn fill_lumens(day: &crate::world::sky::Day) -> f32 {
    FILL_LUMENS * seen(day, FILL_BY_NIGHT)
}

/// The share of its noon lumens a scene's lamp gives now. Under a roof the
/// eye's exposure opens, and the lamps, set to be seen against the sun, are
/// let down to light the room and not glare in it.
pub fn lamp_share(day: &crate::world::sky::Day, roofed: f32) -> f32 {
    seen(day, LAMPS_BY_NIGHT) * (1.0 - (1.0 - LAMPS_ROOFED) * roofed)
}

/// On one of the city's fill lights.
#[derive(Component)]
pub struct Fill;

/// Room for the fill's hundreds of lights in the GPU's light clusters from
/// the first frame: grown on the fly, the lighting flickered wrong for a few
/// frames and Bevy warned to set this.
fn clustering(settings: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    const Z_SLICES: usize = 4096;
    if let Some(mut settings) = settings
        && let Some(gpu) = settings.gpu_clustering.as_mut()
    {
        gpu.initial_z_slice_list_capacity = gpu.initial_z_slice_list_capacity.max(Z_SLICES);
    }
}

/// The middles of a grid of squares `step` wide over `plan`.
fn columns(plan: Rect, step: f32) -> Vec<Vec2> {
    let across = (plan.width() / step).ceil().max(1.0) as i32;
    let down = (plan.height() / step).ceil().max(1.0) as i32;
    (0..across)
        .flat_map(|i| (0..down).map(move |k| (i, k)))
        .map(|(i, k)| plan.min + Vec2::new(i as f32 + 0.5, k as f32 + 0.5) * step)
        .collect()
}

/// A berth for the fighter near `stand`: the first spot, nearest rings first,
/// whose middle and four corners all have deck under them within
/// [`BERTH_LEVEL`] of each other, and nothing over any of them for
/// [`BERTH_CLEAR`]. The deck's top at the middle.
fn berth(spatial: &SpatialQuery, props: &SpatialQueryFilter, stand: Vec3) -> Option<Vec3> {
    let floor = |at: Vec2| {
        let from = Vec3::new(at.x, stand.y + 30.0, at.y);
        spatial
            .cast_ray(from, Dir3::NEG_Y, 60.0, true, props)
            .map(|hit| from.y - hit.distance)
    };
    let clear = |at: Vec2, y: f32| {
        spatial
            .cast_ray(
                Vec3::new(at.x, y + 0.5, at.y),
                Dir3::Y,
                BERTH_CLEAR,
                true,
                props,
            )
            .is_none()
    };
    for ring in BERTH_RINGS {
        for k in 0..12 {
            let turn = k as f32 * std::f32::consts::TAU / 12.0;
            let middle = stand.xz() + Vec2::from_angle(turn) * ring;
            let corners = [
                middle,
                middle + Vec2::new(BERTH_HALF, BERTH_HALF),
                middle + Vec2::new(-BERTH_HALF, BERTH_HALF),
                middle + Vec2::new(BERTH_HALF, -BERTH_HALF),
                middle + Vec2::new(-BERTH_HALF, -BERTH_HALF),
            ];
            let Some(tops) = corners
                .iter()
                .map(|&c| floor(c))
                .collect::<Option<Vec<f32>>>()
            else {
                continue;
            };
            let (low, high) = tops
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), &y| (lo.min(y), hi.max(y)));
            if high - low > BERTH_LEVEL {
                continue;
            }
            if corners.iter().zip(&tops).all(|(&c, &y)| clear(c, y)) {
                return Some(Vec3::new(middle.x, tops[0], middle.y));
            }
        }
    }
    None
}

/// Where a start is looked for, in the city's own frame, held above: a grid
/// over the main deck nearest its middle first, then every floor placement
/// nearest where the city's pieces gather.
fn streets(placements: &[Placement]) -> Vec<Vec3> {
    let mut deck: Vec<Vec3> = Vec::new();
    if let Some(middle) = reached(placements)
        .filter(|p| p.piece.starts_with(DECK))
        .map(|p| p.at.translation)
        .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
    {
        let steps = (DECK_REACH / DECK_STEP) as i32;
        for i in -steps..=steps {
            for k in -steps..=steps {
                let off = Vec3::new(i as f32, 0.0, k as f32) * DECK_STEP;
                deck.push(middle + off + Vec3::Y * HELD_ABOVE * 3.0);
            }
        }
        deck.sort_by(|a, b| {
            a.distance_squared(middle)
                .total_cmp(&b.distance_squared(middle))
        });
    }
    deck.extend(floors(placements));
    deck
}

/// Every floor placement, held above, nearest where the city's pieces
/// gather first.
fn floors(placements: &[Placement]) -> Vec<Vec3> {
    let (mut xs, mut zs): (Vec<f32>, Vec<f32>) = reached(placements)
        .map(|p| (p.at.translation.x, p.at.translation.z))
        .unzip();
    let middle = |v: &mut Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let centre = Vec2::new(middle(&mut xs), middle(&mut zs));
    let mut floors: Vec<Vec3> = reached(placements)
        .filter(|p| p.piece.contains("floor"))
        .map(|p| p.at.translation + Vec3::Y * HELD_ABOVE)
        .collect();
    floors.sort_by(|a, b| {
        a.xz()
            .distance_squared(centre)
            .total_cmp(&b.xz().distance_squared(centre))
    });
    if floors.is_empty() {
        floors.push(Vec3::new(centre.x, HELD_ABOVE, centre.y));
    }
    floors
}

/// The player held over the base while the city loads, then set down on the
/// floor beneath it. `RENTEARTH_START` keeps the player where it says.
fn hold(
    city: Option<Res<City>>,
    arrival: Option<ResMut<Arrival>>,
    spatial: SpatialQuery,
    suns: Query<(&GlobalTransform, &DirectionalLight)>,
    mut player: Query<(&mut Transform, &mut Figure), With<Player>>,
    mut ships: Query<(&mut Transform, &mut crate::craft::ship::Ship), Without<Player>>,
) {
    let (Some(city), Some(mut arrival)) = (city, arrival) else {
        return;
    };
    if *arrival == Arrival::Arrived {
        return;
    }
    if crate::base::dev::set("RENTEARTH_START") {
        *arrival = Arrival::Arrived;
        return;
    }
    let Ok((mut at, mut figure)) = player.single_mut() else {
        return;
    };
    let held = city.streets[0];
    at.translation = held;
    figure.on = Some(held.y);
    figure.aloft = None;
    figure.rising = 0.0;
    match *arrival {
        Arrival::Settling(frames) if frames < 3 => *arrival = Arrival::Settling(frames + 1),
        Arrival::Settling(_) => {
            let props = SpatialQueryFilter::from_mask(Layer::Prop);
            // The brightest directional light is the sun; it shines down its
            // -Z, so the sun is up its +Z. Straight up if there is none.
            let sunward = suns
                .iter()
                .max_by(|a, b| a.1.illuminance.total_cmp(&b.1.illuminance))
                .map_or(Dir3::Y, |(at, _)| at.back());
            let open = city.streets.iter().find_map(|&street| {
                let floor = spatial.cast_ray(street, Dir3::NEG_Y, FLOOR_BELOW, true, &props)?;
                let stand = street - Vec3::Y * floor.distance;
                let shaded = spatial
                    .cast_ray(stand + Vec3::Y * 1.0, sunward, IN_SUN, true, &props)
                    .is_some();
                (!shaded || spot().is_some()).then_some(stand)
            });
            match open {
                Some(mut stand) => {
                    match berth(&spatial, &props, stand) {
                        Some(spot) => {
                            for (mut ship_at, mut ship) in &mut ships {
                                ship_at.translation = spot;
                                ship.velocity = Vec3::ZERO;
                            }
                            let toward = (stand - spot).with_y(0.0).normalize_or(Vec3::X);
                            stand = spot + toward * BESIDE;
                            info!("city: the fighter waits at {spot:.1}");
                        }
                        None => warn!("city: no clear berth for the fighter near {stand:.1}"),
                    }
                    at.translation = stand;
                    figure.on = Some(stand.y);
                    info!("city: the player stands at {:.1}, in the sun", stand);
                }
                None => warn!(
                    "city: no street in the sun among {}; held at {:.1}",
                    city.streets.len(),
                    held
                ),
            }
            *arrival = Arrival::Arrived;
        }
        _ => {}
    }
}

/// The loading screen, its bar's fill and its line of words.
#[derive(Component)]
pub(crate) struct Loading;
#[derive(Component)]
struct LoadingFill;
#[derive(Component)]
struct LoadingWords;
/// Under the words: the counts behind them, and the seconds gone.
#[derive(Component)]
struct LoadingDetail;

const SCREEN: Color = Color::srgb(0.03, 0.04, 0.06);
const TRACK: Color = Color::srgb(0.12, 0.14, 0.18);
const FILL: Color = Color::srgb(1.0, 0.55, 0.15);
/// The eye swings round behind the screen before it goes: on macOS Bevy
/// builds each pipeline on the render thread when first seen, and the first
/// look round stalled for up to two seconds.
const WARM_TURN: f32 = 4.0;
const WARM_STEP: f32 = 1.0 / 30.0;
const WARM_STILL: f32 = 1.0;
/// Seconds it settles at most: on a slow or busy machine a frame under
/// [`SLOW_FRAME`] for a whole second may never come, and the screen stood.
const SETTLE_MOST: f32 = 6.0;
const SLOW_FRAME: f32 = 0.05;
/// Seconds the screen waits on the crowd's bake before it swings round
/// without it, and on the pieces still loading with none more come in.
const BAKE_WAIT: f32 = 30.0;
/// The bar's share for the city's pieces, the crowd, and the look round;
/// settling takes the rest.
const BUILT: f32 = 0.6;
const CROWD: f32 = 0.2;
const ROUND: f32 = 0.15;

/// The swing round behind the screen: seconds waited, how far through, how
/// long frames have been quick, and the way the eye faced before.
#[derive(Default)]
struct Warming {
    waited: f32,
    /// The fewest pieces there have been left to load, and seconds since.
    left: Option<usize>,
    stuck: f32,
    /// Pipelines ready when the look round began.
    pipelines: Option<usize>,
    turned: f32,
    still: f32,
    settling: f32,
    from: Option<f32>,
}
const INK: Color = Color::srgb(0.85, 0.88, 0.92);

/// A mesh drawn whichever way the eye looks while the loading screen is up,
/// so every shader it needs is built behind the screen, not on the first
/// turn toward it.
#[derive(Component)]
struct Uncull;

fn uncull(
    mut commands: Commands,
    arrival: Option<Res<Arrival>>,
    shown: Query<(), With<Loading>>,
    fresh: Query<
        Entity,
        (
            With<Mesh3d>,
            Without<bevy::camera::visibility::NoFrustumCulling>,
        ),
    >,
    held: Query<Entity, With<Uncull>>,
) {
    let warming = !shown.is_empty() && matches!(arrival.as_deref(), Some(Arrival::Arrived));
    if warming {
        for entity in &fresh {
            commands
                .entity(entity)
                .try_insert((bevy::camera::visibility::NoFrustumCulling, Uncull));
        }
    } else if shown.is_empty() {
        for entity in &held {
            commands
                .entity(entity)
                .try_remove::<(bevy::camera::visibility::NoFrustumCulling, Uncull)>();
        }
    }
}

/// Covers the view while the player waits for the city: its pieces made
/// solid, the player set down, the crowd baked, the eye swung round it so
/// what there is to see is ready to be drawn, and the frames settled. On the eye, as the HUD
/// is, so a shot taken while loading shows it too.
#[allow(clippy::too_many_arguments)]
fn screen(
    mut commands: Commands,
    time: Res<Time<Real>>,
    solidity: Option<Res<Solidity>>,
    undrawn: Res<Undrawn>,
    arrival: Option<Res<Arrival>>,
    orbit: Res<crate::actors::camera::Orbit>,
    mut frames: MessageWriter<crate::actors::camera::Frame>,
    bake: Option<Res<crate::actors::people::baked::BakeShare>>,
    resumed: Option<Res<crate::world::kept::Resumed>>,
    mut warming: Local<Warming>,
    eye: Query<Entity, With<Eye>>,
    shown: Query<Entity, With<Loading>>,
    mut fill: Query<&mut Node, With<LoadingFill>>,
    mut words: Query<&mut Text, (With<LoadingWords>, Without<LoadingDetail>)>,
    mut details: Query<&mut Text, With<LoadingDetail>>,
) {
    let (Some(solidity), Some(arrival)) = (solidity, arrival) else {
        return;
    };
    let dt = time.delta_secs();
    let done = solidity.total - solidity.left();
    let built = match solidity.total {
        0 => 1.0,
        all => done as f32 / all as f32,
    };
    let pipelines = crate::tools::costs::PIPELINES.load(std::sync::atomic::Ordering::Relaxed);
    let (share, said, detail) = match *arrival {
        Arrival::Holding => (
            BUILT * built,
            "Building the city",
            format!("{done} of {} pieces made solid", solidity.total),
        ),
        Arrival::Settling(_) => (BUILT, "Setting you down", "finding the ground".to_string()),
        Arrival::Arrived => {
            if shown.is_empty() {
                return;
            }
            // The crowd's bodies first, whose pipelines are built when they are.
            warming.waited += dt;
            warming.stuck += dt;
            if warming.left.is_none_or(|left| undrawn.0 < left) {
                warming.left = Some(undrawn.0);
                warming.stuck = 0.0;
            }
            let crowd = bake.as_ref().map_or(1.0, |bake| bake.share);
            if resumed.is_none() {
                (BUILT, "Taking you where you were", String::new())
            } else if crowd < 1.0 && warming.waited < BAKE_WAIT {
                (
                    BUILT + CROWD * crowd,
                    "Gathering the crowd",
                    bake.as_ref()
                        .map_or(String::new(), |bake| bake.doing.clone()),
                )
            } else if undrawn.0 > 0 && warming.stuck < BAKE_WAIT {
                (
                    BUILT + CROWD,
                    "Building the city",
                    format!("{} pieces left to load", undrawn.0),
                )
            } else {
                let seen = *warming.pipelines.get_or_insert(pipelines);
                let from = *warming.from.get_or_insert(orbit.yaw);
                warming.still = match dt > SLOW_FRAME {
                    true => 0.0,
                    false => warming.still + dt,
                };
                if warming.turned < WARM_TURN {
                    warming.turned += dt.min(WARM_STEP);
                    let round = (warming.turned / WARM_TURN).min(1.0);
                    frames.write(crate::actors::camera::Frame {
                        yaw: Some(from + std::f32::consts::TAU * round),
                        ..default()
                    });
                    (
                        BUILT + CROWD + ROUND * round,
                        "Looking round",
                        format!(
                            "{} shaders prepared for what you will see",
                            pipelines.saturating_sub(seen)
                        ),
                    )
                } else if warming.still < WARM_STILL && warming.settling < SETTLE_MOST {
                    warming.settling += dt;
                    let settled = (warming.still / WARM_STILL).max(warming.settling / SETTLE_MOST);
                    (
                        BUILT + CROWD + ROUND + (1.0 - BUILT - CROWD - ROUND) * settled,
                        "Settling",
                        "waiting for a steady frame".to_string(),
                    )
                } else {
                    frames.write(crate::actors::camera::Frame {
                        yaw: Some(from),
                        ..default()
                    });
                    info!(
                        "city: looked round, screen lifted at {:.1} s, {} pieces still loading after {:.1} s of waiting",
                        time.elapsed_secs(),
                        undrawn.0,
                        warming.waited
                    );
                    for entity in &shown {
                        commands.entity(entity).despawn();
                    }
                    return;
                }
            }
        }
    };
    if shown.is_empty() {
        let Ok(eye) = eye.single() else {
            return;
        };
        commands.spawn((
            Loading,
            UiTargetCamera(eye),
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: Val::Px(14.0),
                ..default()
            },
            BackgroundColor(SCREEN),
            children![
                (
                    Text::new(
                        crate::places::scene::places()
                            .iter()
                            .find(|p| p.r#ref == crate::places::scene::CITY)
                            .map_or("THE CITY".to_string(), |p| p.name.to_uppercase())
                    ),
                    TextFont {
                        font: crate::ui::display(),
                        font_size: FontSize::Px(48.0),
                        ..default()
                    },
                    TextColor(INK),
                ),
                (
                    Node {
                        width: Val::Px(320.0),
                        height: Val::Px(4.0),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(TRACK),
                    children![(
                        LoadingFill,
                        Node {
                            width: Val::Percent(0.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(FILL),
                    )],
                ),
                (
                    LoadingWords,
                    Text::new(""),
                    TextFont {
                        font: crate::ui::display(),
                        font_size: FontSize::Px(17.0),
                        ..default()
                    },
                    TextColor(INK),
                ),
                (
                    LoadingDetail,
                    Text::new(""),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(INK.with_alpha(0.6)),
                ),
            ],
        ));
        return;
    }
    for mut node in &mut fill {
        node.width = Val::Percent(share * 100.0);
    }
    // Dots that keep counting, so a long step is seen to be going.
    let dots = ".".repeat((time.elapsed_secs() * 2.0) as usize % 4);
    let said = format!("{said}{dots}");
    let detail = format!("{detail} - {:.0} s", time.elapsed_secs());
    for mut text in &mut words {
        if text.0 != said {
            text.0.clone_from(&said);
        }
    }
    for mut text in &mut details {
        if text.0 != detail {
            text.0.clone_from(&detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_decks_run_on_past_the_thin_ends_but_not_to_what_stands_far_off() {
        let mut at: Vec<f32> = (0..200).map(|n| n as f32 * 0.5).collect();
        at.insert(0, -50.0);
        at.insert(0, -400.0);
        assert_eq!(bounds(&at, 60.0), (-50.0, 99.5));
        assert!(bounds(&at, 0.0).0 >= 0.0);
    }

    #[test]
    fn the_fill_grid_covers_the_plan_square_by_square() {
        let middles = columns(Rect::new(0.0, 0.0, 100.0, 60.0), 50.0);
        assert_eq!(middles.len(), 4);
        assert!(middles.contains(&Vec2::new(25.0, 25.0)));
        assert!(middles.contains(&Vec2::new(75.0, 75.0)));
    }
}
