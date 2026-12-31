//! The grass about the eye and what grows low in it, in blocks: each laid
//! off the frame thread from the weights the ground is painted with.

use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::math::DVec2;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::flora::{BLADES, Nursery, Planted, TUFTS};
use super::grow::{Low, TILE};
use super::{hash, laid_at};
use crate::actors::camera::Eye;
use crate::places::props::{PAD, PAD_CLEAR};
use crate::world::anchor::{Carried, Rebased, Shown};
use crate::world::planet::Globe;
use crate::world::terrain::{SEA, height, noise64};

/// Tiles of grass a side of a block, and metres.
const TILES: i32 = 4;
const BLOCK: f32 = TILE * TILES as f32;
/// Metres between the places a low plant may grow, and to which it is drawn.
const APART: f32 = 2.0;
const LOWS: f32 = 64.0;
/// Metres the eye moves before the blocks are worked out again.
const MOVED: f32 = 3.0;
/// Blocks drawn a frame at most.
const UPLOADS: usize = 3;
/// Of a tile's grass, the least share worth drawing it for.
const BARE: f32 = 0.06;

/// A tile of grass: where it lies in its block, its tag, and whether dry.
type Tile = (Transform, u32, bool);

struct Laid {
    block: IVec2,
    tiles: Vec<Tile>,
    lows: Vec<(Low, Transform, u32)>,
    floor: f32,
}

/// On a block: its tiles, and its blades while the eye is close.
#[derive(Component)]
struct Patch {
    tiles: Vec<Tile>,
    floor: f32,
    blades: Option<Entity>,
}

#[derive(Resource, Default)]
struct Meadow {
    shown: Shown<IVec2>,
    building: crate::base::Offloads<Laid>,
    waiting: Vec<Laid>,
    from: Option<Vec3>,
}

impl Carried for Meadow {
    fn carry(&mut self, by: &Rebased) {
        self.shown.carry(by);
        self.from = None;
        if by.shift().is_none() {
            self.building.clear();
            self.waiting.clear();
        }
    }
}

pub struct MeadowPlugin;

impl Plugin for MeadowPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Meadow>()
            .carry_resource::<Meadow>()
            .add_systems(Update, (sow, blades).chain());
    }
}

fn nearest(block: IVec2, on: Vec2) -> f32 {
    let corner = block.as_vec2() * BLOCK;
    on.distance(on.clamp(corner, corner + BLOCK))
}

#[allow(clippy::too_many_arguments)]
fn sow(
    mut commands: Commands,
    mut meadow: ResMut<Meadow>,
    nursery: Option<Res<Nursery>>,
    space: Option<Res<crate::world::space::Space>>,
    globe: Res<Globe>,
    eye: Query<&GlobalTransform, With<Eye>>,
) {
    let (Some(nursery), Ok(eye)) = (nursery, eye.single()) else {
        return;
    };
    if space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    let meadow = &mut *meadow;
    let done = meadow.building.done();
    meadow.waiting.extend(done);
    let drawn = meadow.waiting.len().min(UPLOADS);
    let laid: Vec<Laid> = meadow.waiting.drain(..drawn).collect();
    meadow.shown.sweep(&mut commands);
    for laid in laid {
        if !matches!(meadow.shown.get(&laid.block), Some(None)) {
            continue;
        }
        let block = laid.block;
        let entity = plant(&mut commands, &nursery, &globe, laid);
        meadow.shown.insert(block, entity);
    }
    let at = eye.translation();
    if meadow.from.is_some_and(|from| from.distance(at) < MOVED) {
        return;
    }
    meadow.from = Some(at);
    let on = globe.plane(at).as_vec2();
    let reach = match at.y - height(at.x, at.z).max(SEA) < TUFTS {
        true => TUFTS,
        false => 0.0,
    };
    meadow.shown.retain(|block, entity| {
        let kept = reach > 0.0 && nearest(*block, on) < reach + BLOCK;
        if !kept && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        kept
    });
    if reach == 0.0 {
        meadow.building.clear();
        meadow.waiting.clear();
        return;
    }
    let (from, to) = (
        ((on - reach) / BLOCK).floor().as_ivec2(),
        ((on + reach) / BLOCK).floor().as_ivec2(),
    );
    let mut wanted: Vec<IVec2> = (from.y..=to.y)
        .flat_map(|z| (from.x..=to.x).map(move |x| IVec2::new(x, z)))
        .filter(|block| nearest(*block, on) < reach && !meadow.shown.contains_key(block))
        .collect();
    wanted.sort_by(|a, b| nearest(*a, on).total_cmp(&nearest(*b, on)));
    for block in wanted {
        let globe = *globe;
        meadow.shown.insert(block, None);
        meadow.building.start(move || lay(block, &globe));
    }
}

/// A block's tufts and low plants, or nothing where none grow.
fn plant(commands: &mut Commands, nursery: &Nursery, globe: &Globe, laid: Laid) -> Option<Entity> {
    if laid.tiles.is_empty() && laid.lows.is_empty() {
        return None;
    }
    let corner = globe.from_plane(laid.block.as_dvec2() * BLOCK as f64);
    let patch = commands
        .spawn((
            Transform::from_xyz(corner.x, 0.0, corner.y),
            Visibility::default(),
        ))
        .with_children(|patch| {
            for (n, (at, tag, dry)) in laid.tiles.iter().enumerate() {
                patch.spawn(turf(nursery, *at, *tag, *dry, n, false));
            }
            for (low, at, tag) in &laid.lows {
                let material: &Handle<Planted> = match low {
                    Low::Pebbles | Low::Moss => &nursery.stone,
                    _ => &nursery.soft,
                };
                let mut grown = patch.spawn((
                    Mesh3d(nursery.low(*low, *tag as usize)),
                    MeshMaterial3d(material.clone()),
                    *at,
                    MeshTag::new(*tag),
                    VisibilityRange {
                        start_margin: 0.0..0.0,
                        end_margin: LOWS * 0.85..LOWS,
                        use_aabb: false,
                    },
                ));
                if *low != Low::Shrub {
                    grown.insert(NotShadowCaster);
                }
            }
        })
        .insert(Patch {
            tiles: laid.tiles,
            floor: laid.floor,
            blades: None,
        })
        .id();
    Some(patch)
}

fn turf(
    nursery: &Nursery,
    at: Transform,
    tag: u32,
    dry: bool,
    n: usize,
    near: bool,
) -> impl Bundle {
    let material = match near {
        true => &nursery.blades,
        false => &nursery.tufts,
    };
    (
        Mesh3d(nursery.turf(dry, n, near)),
        MeshMaterial3d(material.clone()),
        at,
        MeshTag::new(tag),
        NotShadowCaster,
    )
}

/// Blades put in the blocks the eye is close to, and taken from the rest.
fn blades(
    mut commands: Commands,
    nursery: Option<Res<Nursery>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut patches: Query<(Entity, &Transform, &mut Patch)>,
    mut from: Local<Vec3>,
    mut seen: Local<usize>,
) {
    let (Some(nursery), Ok(eye)) = (nursery, eye.single()) else {
        return;
    };
    let at = eye.translation();
    let count = patches.iter().len();
    if at.distance(*from) < MOVED && count == *seen {
        return;
    }
    (*from, *seen) = (at, count);
    for (entity, corner, mut patch) in &mut patches {
        let low = corner.translation.xz();
        let over = (at.y - patch.floor).max(0.0);
        let off = at
            .xz()
            .distance(at.xz().clamp(low, low + BLOCK))
            .hypot(over * 0.7);
        match (off < BLADES + MOVED, patch.blades) {
            (true, None) if !patch.tiles.is_empty() => {
                let near = commands
                    .spawn((Transform::IDENTITY, Visibility::default(), ChildOf(entity)))
                    .with_children(|near| {
                        for (n, (at, tag, dry)) in patch.tiles.iter().enumerate() {
                            near.spawn(turf(&nursery, *at, *tag, *dry, n, true));
                        }
                    })
                    .id();
                patch.blades = Some(near);
            }
            (false, Some(near)) if off > BLADES + 4.0 * MOVED => {
                commands.entity(near).despawn();
                patch.blades = None;
            }
            _ => {}
        }
    }
}

/// Of a place's ground, how much grass grows on it and how dry it is.
pub fn grassy(cover: &[f32; 7], life: f32) -> (f32, f32) {
    let [.., desert, tundra, marsh] = *cover;
    let forest = cover[1];
    let meadow = (1.0 - cover.iter().sum::<f32>()).max(0.0);
    let dry = desert * 0.05 + tundra * 0.4;
    let lush = meadow + forest * 0.6 + marsh * 0.6;
    (((dry + lush) * life).min(1.0), dry / (dry + lush).max(1e-3))
}

/// Whether a place is the island's pad, kept clear.
pub fn bare(globe: &Globe, on: DVec2) -> bool {
    globe.land.island
        && globe
            .from_home(globe.way_at(on))
            .is_some_and(|home| home.as_vec2().distance(PAD) < PAD_CLEAR)
}

fn lay(block: IVec2, globe: &Globe) -> Laid {
    let corner = block.as_dvec2() * BLOCK as f64;
    let middle = corner + DVec2::splat(BLOCK as f64 / 2.0);
    let climate = super::climate(globe, middle);
    let mut laid = Laid {
        block,
        tiles: Vec::new(),
        lows: Vec::new(),
        floor: 0.0,
    };
    if climate.life <= 0.0 && globe.land.rain <= 0.0 {
        stones(&mut laid, globe, corner);
        return laid;
    }
    let side = TILES as usize + 1;
    let grid: Vec<(f32, f32, f32)> = (0..side * side)
        .map(|k| {
            let off = DVec2::new((k % side) as f64, (k / side) as f64) * TILE as f64;
            let on = corner + off;
            let (y, _, cover) = laid_at(globe, on);
            let (share, dry) = grassy(&cover, climate.life);
            let share = match y < SEA + 0.7 || bare(globe, on) {
                true => 0.0,
                false => share,
            };
            (y, share, dry)
        })
        .collect();
    laid.floor = grid.iter().map(|g| g.0).sum::<f32>() / grid.len() as f32;
    for z in 0..TILES as usize {
        for x in 0..TILES as usize {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| grid[(z + j) * side + x + i]);
            let share = four.map(|g| g.1);
            if share.iter().all(|s| *s < BARE) {
                continue;
            }
            let dry = four.iter().map(|g| g.2).sum::<f32>() / 4.0;
            let (at, tag) = tile(four.map(|g| g.0), share);
            let at = at.with_translation(
                at.translation
                    + Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5) * Vec3::new(TILE, 1.0, TILE),
            );
            laid.tiles.push((at, tag, dry > 0.5));
        }
    }
    lows(&mut laid, globe, corner, climate.life);
    laid
}

/// A tile's lie from the heights of its corners (x then z), and its tag, as
/// `flora.wesl` reads it.
fn tile(heights: [f32; 4], share: [f32; 4]) -> (Transform, u32) {
    let [a, b, c, d] = heights;
    let along = Vec2::new(b + d - a - c, c + d - a - b) / (2.0 * TILE);
    let saddle = (a + d - b - c) / 4.0;
    let up = Vec3::new(-along.x, 1.0, -along.y).normalize();
    let at = Transform::from_xyz(0.0, (a + b + c + d) / 4.0, 0.0)
        .with_rotation(Quat::from_rotation_arc(Vec3::Y, up));
    let [a, b, c, d] = share.map(|s| (s.clamp(0.0, 1.0) * 63.0 + 0.5) as u32);
    let saddle = (saddle / 0.005 + 128.0).clamp(0.0, 255.0) as u32;
    (at, a | b << 6 | c << 12 | d << 18 | saddle << 24)
}

/// A block's places a low plant may grow, each with its seed.
fn places(block: IVec2, corner: DVec2) -> impl Iterator<Item = (IVec2, DVec2)> {
    let across = (BLOCK / APART) as i32;
    (0..across * across).map(move |k| {
        let g = block * across + IVec2::new(k % across, k / across);
        let jitter = DVec2::new(hash(g.x, g.y, 31) as f64, hash(g.x, g.y, 32) as f64);
        let off = IVec2::new(k % across, k / across).as_dvec2() + jitter;
        (g, corner + off * APART as f64)
    })
}

fn stones(laid: &mut Laid, globe: &Globe, corner: DVec2) {
    for (g, on) in places(laid.block, corner) {
        if hash(g.x, g.y, 33) < 0.04 {
            let (y, up, _) = laid_at(globe, on);
            put(laid, Low::Pebbles, g, on - corner, y, up);
        }
    }
    let lows = laid.lows.len().max(1) as f32;
    laid.floor = laid.lows.iter().map(|low| low.1.translation.y).sum::<f32>() / lows;
}

fn put(laid: &mut Laid, low: Low, g: IVec2, off: DVec2, y: f32, up: Vec3) {
    let leant = if low == Low::Litter { 1.0 } else { 0.6 };
    let lean = Quat::IDENTITY.slerp(Quat::from_rotation_arc(Vec3::Y, up), leant);
    let size = 0.75 + hash(g.x, g.y, 34) * 0.6;
    let at = Transform::from_xyz(off.x as f32, y - 0.03, off.y as f32)
        .with_rotation(lean * Quat::from_rotation_y(hash(g.x, g.y, 35) * std::f32::consts::TAU))
        .with_scale(Vec3::splat(size));
    let tag = (hash(g.x, g.y, 36) * 255.0) as u32;
    // A stone's tag is how mossy it is.
    let tag = if low == Low::Moss { 250 + tag % 6 } else { tag };
    laid.lows.push((low, at, tag));
}

/// Ferns and shrubs under the trees, drifts of flowers in the meadows,
/// reeds in the marsh and pebbles wherever little grows.
fn lows(laid: &mut Laid, globe: &Globe, corner: DVec2, life: f32) {
    for (g, on) in places(laid.block, corner) {
        let roll = hash(g.x, g.y, 33);
        // Most places grow nothing: not asked of, they cost nothing.
        if roll > 0.9 {
            continue;
        }
        let drift = noise64(on.x * 0.045 + 3.0, on.y * 0.045 - 8.0);
        let (y, up, cover) = laid_at(globe, on);
        if y < SEA + 0.8 || up.y < 0.6 {
            continue;
        }
        let [beach, forest, _, rock, desert, tundra, marsh] = cover;
        let meadow = (1.0 - cover.iter().sum::<f32>()).max(0.0);
        let which = hash(g.x, g.y, 37);
        let thick = 0.25 + 0.75 * ((drift - 0.35) * 3.0).clamp(0.0, 1.0);
        let chance = [
            (forest * (0.75 + 0.35 * thick) * life, 0),
            (
                meadow * 0.42 * ((drift - 0.6) * 5.0).clamp(0.0, 1.0) * life,
                1,
            ),
            (meadow * 0.02 * life, 2),
            (marsh * 0.45 * life, 3),
            ((tundra * 0.09 + desert * 0.03) * life, 4),
            (
                rock * 0.12 + beach * 0.02 + tundra * 0.04 + desert * 0.03 + forest * 0.02,
                5,
            ),
        ];
        let mut sum = 0.0;
        let Some(taken) = chance.into_iter().find(|(share, _)| {
            sum += share;
            roll < sum
        }) else {
            continue;
        };
        let patch = noise64(on.x * 0.018 - 20.0, on.y * 0.018 + 40.0);
        let low = match taken.1 {
            0 => match which {
                w if w < 0.28 + 0.2 * thick => Low::Fern,
                w if w < 0.76 => Low::Litter,
                w if w < 0.86 => Low::Moss,
                w if w < 0.95 => Low::Shrub,
                _ => Low::Violet,
            },
            1 => match patch + (which - 0.5) * 0.25 {
                p if p < 0.36 => Low::Poppy,
                p if p < 0.52 => Low::Daisy,
                p if p < 0.66 => Low::Buttercup,
                _ => Low::Violet,
            },
            2 => Low::Shrub,
            3 => Low::Reed,
            4 => Low::Scrub,
            _ => Low::Pebbles,
        };
        put(laid, low, g, on - corner, y, up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_lies_on_the_ground_at_its_corners() {
        let heights = [3.0, 4.2, 2.1, 3.9];
        let (at, tag) = tile(heights, [0.0, 1.0, 0.5, 1.0]);
        let up = at.rotation * Vec3::Y;
        let saddle = ((tag >> 24) as f32 - 128.0) * 0.005;
        for (n, (x, z)) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            let on = Vec2::new(x, z) * TILE / 2.0;
            let y = at.translation.y - (up.x * on.x + up.z * on.y) / up.y + saddle * x * z;
            assert!((y - heights[n]).abs() < 0.02, "{n}: {y}");
        }
        assert_eq!(tag & 63, 0);
        assert_eq!(tag >> 6 & 63, 63);
    }

    #[test]
    fn the_continent_has_grass_and_a_bare_planet_none() {
        let globe = Globe::starter();
        let (mut tiles, mut lows) = (0, 0);
        for x in (-400..-250).step_by(10) {
            let laid = lay(IVec2::new(x, 3), &globe);
            tiles += laid.tiles.len();
            lows += laid.lows.len();
            assert!(laid.lows.iter().all(|low| low.1.translation.y > SEA));
        }
        assert!(tiles > 60 && lows > 10, "{tiles} tiles, {lows} plants");
        assert_eq!(grassy(&[0.0; 7], 0.0).0, 0.0);
    }
}
