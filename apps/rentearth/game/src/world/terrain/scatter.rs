//! What stands on the planet's land past the island: trees by their biome,
//! boulders on the rock, driftwood on the beach, and all that grows low
//! between them. Each cell about the eye is worked out off the frame thread
//! from the same weights the ground is painted with, so a place comes back
//! the same every time: drawn as one mesh of cards far off, and near the eye
//! thing by thing.

use std::collections::HashMap;
use std::sync::LazyLock;

use avian3d::prelude::{Collider, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::math::{DVec2, DVec3};
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::prelude::*;

use super::land::Climate;
use super::{EDGE, Load, SEA, biome_at, height_at, noise64, normal_at};
use crate::actors::camera::Eye;
use crate::places::props::{self, Sort};
use crate::world::anchor::{Carried, Rebased, Shown};
use crate::world::planet::Globe;

mod flora;
mod grow;
mod meadow;
mod paint;
mod sward;
mod wild;
mod woods;

use flora::{FAR as REACH, Frames, MIDDLE, NEAR, Nursery, VARIANTS};
use grow::{Kind, LOG_LENGTH, LOG_RADIUS, PILLAR};

/// Metres a side of a cell, and between the places a thing may stand.
const CELL: f32 = 128.0;
const SPACING: f32 = 6.0;
/// Buckets a side a cell's things are drawn near the eye by.
const BUCKETS: usize = 4;
/// Within this a cell's trunks and boulders are solid.
const SOLID: f32 = 200.0;
/// Within this a bucket's things cast shadows, and are drawn at their finest
/// close by.
const SHADED: f32 = 100.0;
/// Metres a bucket is kept past where it was first wanted.
const SLACK: f32 = 12.0;
/// Seconds between looks at which buckets are wanted, and things stood up at
/// each at most.
const LOOKS: f32 = 0.1;
const STOOD: usize = 140;
/// Metres over which a thing close by gives way to its plainer mesh, and
/// that to its card.
const CLOSE_FADE: f32 = 8.0;
const CARD_FADE: f32 = 14.0;
/// Metres the eye moves before the cells are worked out again.
const MOVED: f32 = 24.0;
/// The island's own props stand inside this.
const ISLAND: f32 = EDGE * 1.5;
/// The least of a trunk that is solid: well over a landed ship's belly, so
/// none is set down through a tree.
const TRUNK: f32 = 3.5;

/// A thing standing: where, how big, which way, and which.
#[derive(Clone, Copy)]
struct Thing {
    at: Vec3,
    size: f32,
    turn: f32,
    kind: Kind,
    tone: f32,
    /// Metres the ground rises under it for each along.
    slope: f32,
    moss: f32,
}

impl Thing {
    fn variant(&self) -> usize {
        (self.tone * 97.0) as usize % VARIANTS
    }

    /// Where it stands, from where `at` is from, its foot under the ground
    /// however that slopes.
    fn stood(&self) -> Transform {
        let turn = Quat::from_rotation_y(self.turn);
        match self.kind {
            Kind::Boulder => Transform::from_translation(self.at - Vec3::Y * 0.22 * self.size)
                .with_rotation(turn * Quat::from_rotation_x((self.tone - 0.5) * 0.7))
                .with_scale(Vec3::splat(self.size)),
            Kind::Driftwood => {
                let lift = (0.6 - self.slope.min(1.0)) * LOG_RADIUS * self.size;
                Transform::from_translation(self.at + Vec3::Y * lift)
                    .with_rotation(turn)
                    .with_scale(Vec3::splat(self.size))
            }
            Kind::Block => Transform::from_translation(
                self.at + Vec3::Y * (self.high() / 2.0 - self.sunk(self.size)),
            )
            .with_rotation(turn)
            .with_scale(Vec3::new(self.size, self.high(), self.size)),
            Kind::Pillar => Transform::from_translation(
                self.at + Vec3::Y * (PILLAR.y / 2.0 - self.sunk(PILLAR.x)),
            )
            .with_rotation(turn),
            kind => {
                let sunk = (self.slope * kind.girth() * 1.5).min(0.5) * self.size;
                let tall = 0.9 + 0.22 * self.tone;
                let lean = Quat::from_rotation_x((self.tone * 31.0).fract() * 0.09);
                Transform::from_translation(self.at - Vec3::Y * sunk)
                    .with_rotation(turn * lean)
                    .with_scale(Vec3::new(1.0, tall, 1.0) * self.size)
            }
        }
    }

    /// Metres a square foot `wide` across goes into the ground, its corner
    /// downhill with it.
    fn sunk(&self, wide: f32) -> f32 {
        0.1 + self.slope.min(1.0) * wide * std::f32::consts::FRAC_1_SQRT_2
    }

    /// Metres a block stands, by its tone.
    fn high(&self) -> f32 {
        0.5 + self.tone * 1.5
    }

    /// Metres its far card is sunk: more on a slope, where the ground drawn
    /// coarser off in the distance strays furthest from it.
    fn sink(&self) -> f32 {
        0.3 + (self.slope * 2.5).min(4.0)
    }
}

/// A cell as built: its mesh, and what stands in it.
struct Built {
    cell: IVec2,
    mesh: Option<Mesh>,
    standing: Standing,
    grove: Grove,
}

/// On a cell's entity: its trunks and boulders as one collider, made off the
/// frame thread with its mesh, and how high its ground lies on the whole.
#[derive(Component)]
struct Standing {
    solid: Option<Collider>,
    floor: f32,
}

/// On a cell's entity: its things by bucket, and what each bucket's are
/// drawn by while the eye is near.
#[derive(Component, Default)]
struct Grove {
    buckets: Vec<Bucket>,
}

struct Bucket {
    things: Vec<Thing>,
    middle: Vec3,
    shown: Option<(Entity, bool)>,
}

impl Grove {
    /// `things`, each from its cell's corner.
    fn of(things: impl Iterator<Item = Thing>) -> Self {
        let side = CELL / BUCKETS as f32;
        let mut sorted: Vec<Vec<Thing>> = vec![Vec::new(); BUCKETS * BUCKETS];
        for thing in things {
            let at = (thing.at.xz() / side)
                .as_uvec2()
                .min(UVec2::splat(BUCKETS as u32 - 1));
            sorted[at.y as usize * BUCKETS + at.x as usize].push(thing);
        }
        let buckets = sorted
            .into_iter()
            .enumerate()
            .filter(|(_, things)| !things.is_empty())
            .map(|(n, things)| {
                let floor =
                    things.iter().map(|thing| thing.at.y).sum::<f32>() / things.len() as f32;
                let at = Vec2::new((n % BUCKETS) as f32, (n / BUCKETS) as f32) + 0.5;
                Bucket {
                    things,
                    middle: Vec3::new(at.x * side, floor, at.y * side),
                    shown: None,
                }
            })
            .collect();
        Self { buckets }
    }
}

/// Cells drawn a frame at most.
const UPLOADS: usize = 12;

/// The cells shown, keyed on the plane so a shifted world keeps them.
#[derive(Resource, Default)]
struct Scattered {
    shown: Shown<IVec2>,
    building: crate::base::Offloads<Built>,
    /// Built and not yet drawn: [`UPLOADS`] a frame, so a whole set coming
    /// in at once is not one long frame.
    waiting: Vec<Built>,
    /// The eye on the plane when they were last worked out.
    from: Option<Vec3>,
    /// Each drawn cell's cards' triangles.
    triangles: HashMap<IVec2, usize>,
}

impl Carried for Scattered {
    fn carry(&mut self, by: &Rebased) {
        self.shown.carry(by);
        if by.shift().is_none() {
            self.building.clear();
            self.waiting.clear();
            self.triangles.clear();
            self.from = None;
        }
    }
}

pub struct ScatterPlugin;

impl Plugin for ScatterPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Scattered>()
            .carry_resource::<Scattered>()
            .add_plugins((
                flora::FloraPlugin,
                sward::SwardPlugin,
                meadow::MeadowPlugin,
                woods::WoodsPlugin,
                wild::WildPlugin,
            ))
            .add_systems(Update, (scatter, solidify, stand));
    }
}

#[allow(clippy::too_many_arguments)]
fn scatter(
    mut commands: Commands,
    mut scattered: ResMut<Scattered>,
    space: Option<Res<crate::world::space::Space>>,
    stream: Option<Res<super::stream::Stream>>,
    globe: Res<Globe>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut meshes: ResMut<Assets<Mesh>>,
    nursery: Option<Res<Nursery>>,
    mut load: ResMut<Load>,
) {
    let Some(nursery) = nursery else {
        return;
    };
    if stream.is_none() || space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    let scattered = &mut *scattered;
    let done = scattered.building.done();
    scattered.waiting.extend(done);
    let drawn = scattered.waiting.len().min(UPLOADS);
    let built: Vec<Built> = scattered.waiting.drain(..drawn).collect();
    // What the new set lets go of goes once all of it is drawn.
    if drawn > 0 && scattered.waiting.is_empty() {
        scattered.shown.sweep(&mut commands);
    }
    for built in built {
        let triangles = built
            .mesh
            .as_ref()
            .and_then(Mesh::indices)
            .map_or(0, |indices| indices.len() / 3);
        scattered.triangles.insert(built.cell, triangles);
        let entity = built.mesh.map(|mesh| {
            let corner = globe.from_plane(built.cell.as_dvec2() * CELL as f64);
            commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(nursery.cards.clone()),
                    Transform::from_xyz(corner.x, 0.0, corner.y),
                    built.standing,
                    built.grove,
                    NotShadowCaster,
                ))
                .id()
        });
        scattered.shown.insert(built.cell, entity);
    }
    load.cells = scattered.shown.values().flatten().count();
    load.card_triangles = scattered.triangles.values().sum();
    load.cells_building = scattered.building.len();
    load.cells_waiting = scattered.waiting.len();
    let Ok(eye) = eye.single() else {
        return;
    };
    let at = eye.translation();
    let eye = {
        let on = globe.plane(at).as_vec2();
        Vec3::new(on.x, at.y, on.y)
    };
    if !scattered.building.is_empty()
        || !scattered.waiting.is_empty()
        || scattered
            .from
            .is_some_and(|from| from.distance(eye) < MOVED)
    {
        return;
    }
    scattered.from = Some(eye);
    let globe = *globe;
    let near = |cell: IVec2| {
        let corner = cell.as_vec2() * CELL;
        let nearest = eye.xz().clamp(corner, corner + Vec2::splat(CELL));
        nearest.distance(eye.xz()) < REACH
    };
    scattered.triangles.retain(|cell, _| near(*cell));
    scattered.shown.retain(|cell, entity| {
        let kept = near(*cell);
        if !kept && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        kept
    });
    let (from, to) = (
        ((eye.xz() - REACH) / CELL).floor().as_ivec2(),
        ((eye.xz() + REACH) / CELL).floor().as_ivec2(),
    );
    for z in from.y..=to.y {
        for x in from.x..=to.x {
            let cell = IVec2::new(x, z);
            if near(cell) && !scattered.shown.contains_key(&cell) {
                scattered.shown.insert(cell, None);
                let frames = nursery.frames.clone();
                scattered
                    .building
                    .start(move || build(cell, &globe, &frames));
            }
        }
    }
}

/// Trunks and boulders made solid in the cells near the eye, and let go
/// further off.
fn solidify(
    mut commands: Commands,
    eye: Query<&GlobalTransform, With<Eye>>,
    cells: Query<(Entity, &Transform, &Standing, Has<RigidBody>)>,
    mut since: Local<f32>,
    time: Res<Time>,
) {
    *since += time.delta_secs();
    if *since < 0.5 {
        return;
    }
    *since = 0.0;
    let Ok(eye) = eye.single() else {
        return;
    };
    for (entity, at, standing, solid) in &cells {
        let corner = at.translation.xz();
        let nearest = eye
            .translation()
            .xz()
            .clamp(corner, corner + Vec2::splat(CELL));
        let over = eye.translation().y - standing.floor;
        let close = nearest
            .distance(eye.translation().xz())
            .hypot(over.max(0.0))
            < SOLID;
        match (close, solid, &standing.solid) {
            (true, false, Some(collider)) => {
                commands
                    .entity(entity)
                    .insert(crate::places::solid::prop(collider.clone()));
            }
            (false, true, _) => {
                commands
                    .entity(entity)
                    .remove::<(RigidBody, Collider, avian3d::prelude::CollisionLayers)>();
            }
            _ => {}
        }
    }
}

/// The things in the buckets near the eye stood up one by one, nearest
/// first and a few at a look, and taken down further off.
fn stand(
    mut commands: Commands,
    nursery: Option<Res<Nursery>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut groves: Query<(Entity, &Transform, &mut Grove)>,
    (mut since, time): (Local<f32>, Res<Time<Real>>),
) {
    *since += time.delta_secs();
    let (Some(nursery), Ok(eye)) = (nursery, eye.single()) else {
        return;
    };
    if *since < LOOKS {
        return;
    }
    *since = 0.0;
    let half = CELL / BUCKETS as f32 * std::f32::consts::FRAC_1_SQRT_2;
    let mut wanted: Vec<(f32, Entity, usize, bool)> = Vec::new();
    for (cell, at, mut grove) in &mut groves {
        for (n, bucket) in grove.buckets.iter_mut().enumerate() {
            let off = eye.translation().distance(at.translation + bucket.middle) - half;
            let shaded_to = match bucket.shown {
                Some((_, true)) => SHADED + SLACK,
                _ => SHADED,
            };
            let to = MIDDLE + CARD_FADE;
            match bucket.shown {
                Some((entity, _)) if off > to + SLACK => {
                    commands.entity(entity).despawn();
                    bucket.shown = None;
                }
                None if off > to => {}
                Some((_, shaded)) if shaded == (off < shaded_to) => {}
                _ => wanted.push((off, cell, n, off < shaded_to)),
            }
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stood = 0;
    for (_, cell, n, shaded) in wanted {
        if stood >= STOOD {
            break;
        }
        let Ok((_, _, mut grove)) = groves.get_mut(cell) else {
            continue;
        };
        let bucket = &mut grove.buckets[n];
        stood += bucket.things.len();
        let entity = commands
            .spawn((Transform::IDENTITY, Visibility::default(), ChildOf(cell)))
            .with_children(|stood| {
                for thing in &bucket.things {
                    if shaded {
                        stood.spawn(drawn(&nursery, thing, true));
                    }
                    let mut plain = stood.spawn(drawn(&nursery, thing, false));
                    if !shaded {
                        plain.insert(NotShadowCaster);
                    }
                }
            })
            .id();
        if let Some((was, _)) = bucket.shown.replace((entity, shaded)) {
            commands.entity(was).despawn();
        }
    }
}

/// A thing as it is drawn close by, or plainer from there out to its card.
fn drawn(nursery: &Nursery, thing: &Thing, near: bool) -> impl Bundle {
    let (material, tag) = match thing.kind {
        Kind::Boulder if thing.moss < 0.0 => (&nursery.rust, 0.0),
        kind if kind.stone() => (&nursery.stone, thing.moss),
        _ => (&nursery.plants, thing.tone),
    };
    let close = NEAR..NEAR + CLOSE_FADE;
    let range = match near {
        true => VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: close,
            use_aabb: false,
        },
        false => VisibilityRange {
            start_margin: close,
            end_margin: MIDDLE..MIDDLE + CARD_FADE,
            use_aabb: false,
        },
    };
    (
        Mesh3d(nursery.tree(thing.kind, thing.variant(), near)),
        MeshMaterial3d(material.clone()),
        thing.stood(),
        MeshTag::new((tag * 255.0) as u32),
        range,
    )
}

/// The points of each boulder's hull.
static HULLS: LazyLock<[Vec<Vec3>; VARIANTS]> =
    LazyLock::new(|| std::array::from_fn(|seed| grow::boulder(seed as u32, 1).positions));

/// A trunk for each tree, a hull for each boulder, a rod for each log, each
/// thing from its cell's corner.
fn collider<'a>(things: impl Iterator<Item = &'a Thing>) -> Option<Collider> {
    let parts: Vec<(Vec3, Quat, Collider)> = things
        .filter_map(|thing| match thing.kind {
            Kind::Boulder => {
                let stood = thing.stood();
                let hull: Vec<Vec3> = HULLS[thing.variant()]
                    .iter()
                    .map(|p| stood.transform_point(*p) - thing.at)
                    .collect();
                Some((thing.at, Quat::IDENTITY, Collider::convex_hull(&hull)?))
            }
            Kind::Block => Some((
                thing.stood().translation,
                thing.stood().rotation,
                Collider::cuboid(thing.size, thing.high(), thing.size),
            )),
            Kind::Pillar => Some((
                thing.stood().translation,
                thing.stood().rotation,
                Collider::cuboid(PILLAR.x, PILLAR.y, PILLAR.z),
            )),
            Kind::Driftwood => Some((
                thing.stood().translation,
                Quat::from_rotation_y(thing.turn)
                    * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                Collider::cylinder(LOG_RADIUS * thing.size, LOG_LENGTH * thing.size * 0.9),
            )),
            kind => {
                let tall = (2.6 * thing.size).max(TRUNK);
                Some((
                    thing.at + Vec3::Y * (tall / 2.0 - 0.1),
                    Quat::IDENTITY,
                    Collider::cylinder(kind.girth() * thing.size, tall),
                ))
            }
        })
        .collect();
    (!parts.is_empty()).then(|| Collider::compound(parts))
}

fn hash(x: i32, z: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (z as u32).wrapping_mul(0xd816_3841)
        ^ salt.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// The places a thing may stand in a cell of the plane: a jittered grid laid
/// on home's plane, so a plane laid again finds the same places, each taken
/// by the one cell it falls in; past home's side of the planet, the plane's
/// own grid. Each with its grid's whole-number place, which seeds it.
fn spots(cell: IVec2, globe: &Globe) -> Vec<(IVec2, DVec2)> {
    let corner = cell.as_dvec2() * CELL as f64;
    let far = corner + DVec2::splat(CELL as f64);
    let owned = |on: DVec2| on.cmpge(corner).all() && on.cmplt(far).all();
    let corners = [
        corner,
        DVec2::new(far.x, corner.y),
        DVec2::new(corner.x, far.y),
        far,
    ]
    .map(|on| globe.from_home(globe.way_at(on)));
    let on_home = corners.iter().all(Option::is_some);
    let (low, high) = match on_home {
        true => corners
            .iter()
            .flatten()
            .fold((DVec2::MAX, DVec2::MIN), |(l, h), c| (l.min(*c), h.max(*c))),
        false => (corner, far),
    };
    let step = SPACING as f64;
    let (from, to) = (
        (low / step).floor().as_i64vec2() - 1,
        (high / step).ceil().as_i64vec2() + 1,
    );
    let mut out = Vec::new();
    for gz in from.y..=to.y {
        for gx in from.x..=to.x {
            let g = IVec2::new(gx as i32, gz as i32);
            let jitter = DVec2::new(hash(g.x, g.y, 1) as f64, hash(g.x, g.y, 2) as f64);
            let laid = (DVec2::new(gx as f64, gz as f64) + jitter) * step;
            let on = match on_home {
                true => globe.home_to_plane(laid),
                false => Some(laid),
            };
            if let Some(on) = on.filter(|on| owned(*on)) {
                out.push((g, on));
            }
        }
    }
    out
}

/// A place's weather.
fn climate(globe: &Globe, on: DVec2) -> Climate {
    globe
        .land
        .climate(DVec3::from_array(globe.way_at(on)) * globe.planet.radius)
}

/// A place on home's plane, which the land's noise is laid on, or on its own
/// past home's side.
fn home_of(globe: &Globe, on: DVec2) -> DVec2 {
    globe.from_home(globe.way_at(on)).unwrap_or(on)
}

/// A place's ground: how high, which way it faces, and its biomes.
fn laid_at(globe: &Globe, on: DVec2) -> (f32, Vec3, [f32; 7]) {
    let y = height_at(globe, on);
    let up = normal_at(globe, on);
    (y, up, biome_at(globe, on, y, up.y, -40.0))
}

fn eased(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Which tree a wood at `home` grows, `y` up: broadleaves in the lowlands,
/// conifers toward the tree line and the poles, and stands of one kind or
/// another between.
fn species(climate: &Climate, globe: &Globe, y: f32, g: IVec2, home: DVec2) -> Kind {
    let roll = hash(g.x, g.y, 21);
    if roll < 0.025 {
        return Kind::Snag;
    }
    let cold = (y / globe.land.bands + climate.chill * climate.away) / 28.0;
    let stand = noise64(home.x * 0.007 + 31.0, home.y * 0.007 - 12.0);
    let other = noise64(home.x * 0.011 - 7.0, home.y * 0.011 + 23.0);
    let conifer = eased(0.4, 0.62, cold + (stand - 0.5) * 0.9 + 0.18);
    if hash(g.x, g.y, 22) < conifer {
        return match hash(g.x, g.y, 23) < eased(0.5, 0.7, other) * (1.0 - eased(0.5, 0.8, cold)) {
            true => Kind::Pine,
            false => Kind::Spruce,
        };
    }
    match hash(g.x, g.y, 23) < 0.12 + 0.7 * eased(0.5, 0.75, other) {
        true => Kind::Birch,
        false => Kind::Oak,
    }
}

/// What stands at a place, if anything does, and how big: `thick` times as
/// likely as a wood's own trees stand to one another.
fn chosen(
    cover: &[f32; 7],
    climate: &Climate,
    globe: &Globe,
    y: f32,
    g: IVec2,
    home: DVec2,
    thick: f32,
) -> Option<(Kind, f32)> {
    let [beach, forest, _, rock, desert, tundra, marsh] = *cover;
    let meadow = (1.0 - cover.iter().sum::<f32>()).max(0.0);
    let (roll, big, other) = (hash(g.x, g.y, 3), hash(g.x, g.y, 4), hash(g.x, g.y, 7));
    let size = 0.6 + big * big.sqrt() * 0.9;
    if roll < forest * 0.75 * thick {
        let edge = 0.7 + 0.3 * eased(0.2, 0.9, forest);
        return Some((species(climate, globe, y, g, home), size * edge));
    }
    // A few alone in the meadows, spread broader for their room.
    if roll < forest * 0.75 + meadow * 0.018 {
        let kind = match species(climate, globe, y, g, home) {
            Kind::Snag => Kind::Birch,
            kind => kind,
        };
        return Some((kind, size * 1.15));
    }
    if roll > 1.0 - rock * 0.16 {
        return Some((Kind::Boulder, 0.6 + big * 1.6));
    }
    let living = climate.life;
    let warm = climate.chill <= 8.0;
    let mut sum = 0.0;
    [
        (marsh * 0.1 * living, Kind::Willow, size),
        (marsh * 0.03, Kind::Snag, size),
        (desert * 0.014 * living, Kind::Acacia, size),
        (tundra * 0.035 * living, Kind::Spruce, size * 0.35),
        (beach * 0.03, Kind::Driftwood, 0.6 + big * 0.8),
        (beach * 0.03 * f32::from(warm) * living, Kind::Palm, size),
        (
            meadow * 0.004 + forest * 0.02 + desert * 0.012 + tundra * 0.02,
            Kind::Boulder,
            0.35 + big * 0.9,
        ),
    ]
    .into_iter()
    .find(|(share, ..)| {
        sum += share;
        other < sum
    })
    .map(|(_, kind, size)| (kind, size))
}

/// A dry world's rock fields: few of their boulders great ones.
fn strewn(globe: &Globe, on: DVec2, up: Vec3, g: IVec2) -> Option<(Kind, f32)> {
    let roll = hash(g.x, g.y, 31);
    if globe.land.sea || roll > STREWN || up.y < 0.7 {
        return None;
    }
    let at = DVec3::from_array(globe.way_at(on)) * globe.planet.radius;
    if roll > STREWN * globe.land.stony(at) {
        return None;
    }
    let big = hash(g.x, g.y, 32);
    Some((Kind::Boulder, 0.4 + big * 1.1 + 4.5 * big.powi(12)))
}

/// Of the places in the thick of a rock field, how many have a boulder.
const STREWN: f32 = 0.16;
/// What moss a dry world's stones have: its dust instead.
const RUSTED: f32 = -1.0;

/// Home's own props in a cell.
fn props(cell: IVec2, globe: &Globe) -> Vec<Thing> {
    let corner = cell.as_dvec2() * CELL as f64;
    let middle = globe.from_home(globe.way_at(corner + DVec2::splat(CELL as f64 / 2.0)));
    if !globe.land.island || middle.is_none_or(|home| home.length() > ISLAND as f64) {
        return Vec::new();
    }
    let far = corner + DVec2::splat(CELL as f64);
    props::all()
        .filter_map(|prop| {
            let on = globe.home_to_plane(prop.at.as_dvec2())?;
            if on.cmplt(corner).any() || on.cmpge(far).any() {
                return None;
            }
            let y = height_at(globe, on);
            let roll = hash(prop.n, 5, 8);
            let (kind, size) = match prop.sort {
                Sort::Rock => (Kind::Boulder, 0.45 + prop.big * 0.8),
                Sort::Block(_) => (Kind::Block, 1.2 + prop.big * 1.2),
                Sort::Pillar => (Kind::Pillar, 1.0),
                Sort::Tree if roll < 0.35 => (Kind::Birch, 0.55 + prop.big * 0.25),
                Sort::Tree if roll < 0.6 => (Kind::Oak, 0.5 + prop.big * 0.25),
                Sort::Tree if roll < 0.85 => (Kind::Pine, 0.5 + prop.big * 0.2),
                Sort::Tree => (Kind::Spruce, 0.35 + prop.big * 0.2),
            };
            let up = normal_at(globe, on);
            Some(Thing {
                at: Vec3::new(on.x as f32, y, on.y as f32),
                size,
                turn: prop.turn,
                kind,
                tone: match prop.sort {
                    Sort::Block(high) => high,
                    _ => hash(prop.n, 5, 6),
                },
                slope: (1.0 - up.y * up.y).max(0.0).sqrt() / up.y.max(0.2),
                moss: 0.5 + 0.4 * hash(prop.n, 5, 9),
            })
        })
        .collect()
}

fn things(cell: IVec2, globe: &Globe) -> Vec<Thing> {
    let mut out = props(cell, globe);
    let middle = (cell.as_dvec2() + 0.5) * CELL as f64;
    let climate = climate(globe, middle);
    for (g, on) in spots(cell, globe) {
        let home = globe.from_home(globe.way_at(on));
        if globe.land.island && home.is_some_and(|home| home.length() < ISLAND as f64) {
            continue;
        }
        if globe.land.sea && height_at(globe, on) < SEA + 0.6 {
            continue;
        }
        let (y, up, cover) = laid_at(globe, on);
        let grown = chosen(&cover, &climate, globe, y, g, home.unwrap_or(on), 1.0);
        let Some((kind, size)) = grown.or_else(|| strewn(globe, on, up, g)) else {
            continue;
        };
        out.push(Thing {
            slope: (1.0 - up.y * up.y).max(0.0).sqrt() / up.y.max(0.2),
            at: Vec3::new(on.x as f32, y, on.y as f32),
            size,
            turn: hash(g.x, g.y, 5) * std::f32::consts::TAU,
            kind,
            tone: hash(g.x, g.y, 6),
            moss: match globe.land.sea {
                false => RUSTED,
                true => {
                    (cover[1] + 0.6 * cover[6] + 0.35 * (1.0 - cover.iter().sum::<f32>()))
                        .clamp(0.0, 1.0)
                        * climate.life
                }
            },
        });
    }
    out
}

fn build(cell: IVec2, globe: &Globe, frames: &Frames) -> Built {
    let corner = cell.as_vec2() * CELL;
    let mut things = things(cell, globe);
    for thing in &mut things {
        thing.at -= Vec3::new(corner.x, 0.0, corner.y);
    }
    let mut cards = Cards::default();
    for thing in &things {
        cards.stand(thing, frames);
    }
    let floor = match things.len() {
        0 => SEA,
        n => things.iter().map(|thing| thing.at.y).sum::<f32>() / n as f32,
    };
    Built {
        cell,
        mesh: cards.mesh(),
        standing: Standing {
            solid: collider(things.iter()),
            floor,
        },
        grove: Grove::of(things.into_iter()),
    }
}

/// Far things as one mesh of cards, each turned to the eye in the shader:
/// its corner's offset from its root is in its second uv, and taken back
/// from the first, whose spread bounds it.
#[derive(Default)]
struct Cards {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    offsets: Vec<[f32; 2]>,
    colours: Vec<[f32; 4]>,
    faces: Vec<u32>,
}

impl Cards {
    fn stand(&mut self, thing: &Thing, frames: &Frames) {
        let pictures = thing.kind.pictures();
        if pictures.is_empty() {
            return;
        }
        let picture = pictures.start + (thing.turn * 53.0) as usize % pictures.len();
        let (wide, tall) = frames[picture];
        let (wide, tall) = (wide * thing.size, tall * thing.size);
        let uv = paint::cell(picture);
        // Half of them are drawn the other way about.
        let (left, right) = match thing.tone > 0.5 {
            true => (uv.min.x, uv.max.x),
            false => (uv.max.x, uv.min.x),
        };
        let root = match thing.kind {
            Kind::Boulder => thing.at - Vec3::Y * 0.3 * thing.size,
            _ => thing.at - Vec3::Y * thing.sink(),
        };
        let tone = match thing.kind {
            Kind::Boulder if thing.moss < 0.0 => Vec3::new(0.72, 0.4, 0.24),
            Kind::Boulder => Vec3::splat(0.9),
            _ => Vec3::new(0.82, 0.92, 0.84).lerp(Vec3::new(1.2, 1.08, 0.86), thing.tone),
        };
        let first = self.positions.len() as u32;
        for (x, y, u, v) in [
            (-wide, 0.0, left, uv.max.y),
            (wide, 0.0, right, uv.max.y),
            (wide, tall, right, uv.min.y),
            (-wide, tall, left, uv.min.y),
        ] {
            self.positions.push((root + Vec3::new(x, y, x)).to_array());
            self.uvs.push([u, v]);
            self.offsets.push([x, y]);
            self.colours.push(tone.extend(thing.tone).to_array());
        }
        self.faces
            .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }

    fn mesh(self) -> Option<Mesh> {
        if self.positions.is_empty() {
            return None;
        }
        let up = vec![[0.0, 1.0, 0.0]; self.positions.len()];
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.offsets)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours);
        Some(mesh.with_inserted_indices(Indices::U32(self.faces)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plane_laid_again_finds_the_same_trees_in_the_same_places() {
        let a = Globe::starter().shifted(Vec2::new(64_000.0, 3_000.0));
        let b = a.laid_under(Vec3::ZERO);
        assert!(!a.same_plane(&b));
        let homes = |globe: &Globe| {
            let middle = (globe.plane(Vec3::ZERO) / CELL as f64).floor().as_ivec2();
            let mut found = Vec::new();
            for z in -2..=2 {
                for x in -2..=2 {
                    for thing in things(middle + IVec2::new(x, z), globe) {
                        let on = thing.at.xz().as_dvec2();
                        let home = globe.from_home(globe.way_at(on)).unwrap();
                        found.push((home, thing.size, thing.kind));
                    }
                }
            }
            found
        };
        let (was, now) = (homes(&a), homes(&b));
        let centre = a.from_home(a.way(Vec3::ZERO)).unwrap();
        let inner: Vec<_> = was
            .iter()
            .filter(|(home, _, _)| home.distance(centre) < 150.0)
            .collect();
        assert!(inner.len() > 10, "{} near the middle", inner.len());
        for (home, size, kind) in inner {
            assert!(
                now.iter()
                    .any(|(h, s, k)| h.distance(*home) < 0.05 && s == size && k == kind),
                "{home} lost"
            );
        }
    }

    #[test]
    fn a_cell_comes_back_the_same() {
        let cell = IVec2::new(-40, -8);
        let (a, b) = (
            things(cell, &Globe::starter()),
            things(cell, &Globe::starter()),
        );
        assert_eq!(a.len(), b.len());
        assert!(
            a.iter()
                .zip(&b)
                .all(|(a, b)| a.at == b.at && a.size == b.size)
        );
    }

    #[test]
    fn nothing_stands_on_the_island_but_its_props_nor_in_the_sea() {
        for x in -3..3 {
            for z in -3..3 {
                for thing in things(IVec2::new(x, z), &Globe::starter()) {
                    let out = thing.at.xz().length();
                    assert!(out >= ISLAND || out < 90.0);
                    assert!(thing.at.y >= SEA + 0.6);
                }
            }
        }
    }

    #[test]
    fn the_continent_has_trees() {
        let trees: usize = (-60..-20)
            .flat_map(|x| (-4..4).map(move |z| IVec2::new(x, z)))
            .map(|cell| {
                things(cell, &Globe::starter())
                    .iter()
                    .filter(|thing| thing.kind.tree())
                    .count()
            })
            .sum();
        assert!(trees > 100, "{trees} trees");
    }

    #[test]
    fn driftwood_lies_by_the_water() {
        let mut logs = 0;
        for x in -80..-10 {
            for z in -3..3 {
                for thing in things(IVec2::new(x, z), &Globe::starter()) {
                    if thing.kind == Kind::Driftwood {
                        logs += 1;
                        assert!(thing.at.y < SEA + 4.0, "a log {} m up", thing.at.y);
                    }
                }
            }
        }
        assert!(logs > 0, "no driftwood on the continent's coast");
    }

    #[test]
    fn homes_props_all_stand_whole() {
        let globe = Globe::starter();
        let home: Vec<Thing> = (-1..1)
            .flat_map(|x| (-1..1).map(move |z| IVec2::new(x, z)))
            .flat_map(|cell| things(cell, &globe))
            .collect();
        assert_eq!(home.len(), props::all().count());
        assert!(home.iter().any(|thing| thing.kind.tree()));
        assert!(home.iter().any(|thing| thing.kind == Kind::Block));
        for thing in home {
            let wide = match thing.kind {
                Kind::Block => thing.size,
                Kind::Pillar => PILLAR.x,
                _ => continue,
            };
            let foot = thing.stood();
            let tall = foot.scale.y.max(if thing.kind == Kind::Pillar {
                PILLAR.y
            } else {
                0.0
            });
            for (x, z) in [(-0.5, -0.5), (-0.5, 0.5), (0.5, -0.5), (0.5, 0.5)] {
                let off = foot.rotation * Vec3::new(x * wide, 0.0, z * wide);
                let at = foot.translation + off;
                let ground = height_at(&globe, at.xz().as_dvec2());
                let under = at.y - tall / 2.0;
                assert!(
                    under < ground + 0.02,
                    "{:?} {} over {ground}",
                    thing.kind,
                    under
                );
            }
        }
    }
}
