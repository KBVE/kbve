//! What elevation the ground is at, and where that elevation falls away. Per
//! tile, a cliff running along a tile boundary. A fall of one level eats
//! [`LEVEL_RISE`] tiles south of the lip as rock face.

use bevy_math::{IVec2, Vec2};

use crate::chunk::{CHUNK_TILES, ChunkCoord, TILES_PER_CHUNK};
use crate::noise::{field, smoothstep, value_noise, warp};
use crate::terrain::is_water;

/// How many elevations the world is cut into: [`LOWLAND_LEVELS`] of rolling
/// country and the rest only in the mountains.
pub const LEVELS: i32 = 6;

/// The levels the country reaches outside the mountains.
const LOWLAND_LEVELS: f32 = 4.0;

/// Levels a massif raises the country by at its heart. Past the lowland's
/// top, so a mountain's upper terraces stand over anything outside it.
const MOUNTAIN_RISE: f32 = 2.6;

/// Tiles across the field mountains are cut from, and where on it a massif's
/// foot and its heart are. A massif is a region a few screens across, rare
/// enough that most of the world is open country between them.
const MASSIF_SCALE: f32 = 340.0;
const MASSIF_OFFSET: Vec2 = Vec2::new(11422.82, 2553.24);
const MASSIF_FOOT: f32 = 0.6;
const MASSIF_HEART: f32 = 0.82;

/// Tiles of cliff face one level of drop is worth.
pub const LEVEL_RISE: i32 = 2;

/// The tallest fall the extrusion looks for, in tiles.
pub const MAX_DROP: i32 = (LEVELS - 1) * LEVEL_RISE;

/// Wide, so a plateau is a place to stand rather than a step.
const HEIGHT_SCALE: f32 = 80.0;
/// Picked, not chosen: the world starts a player at the origin, and this is an offset whose field
/// leaves the ground around it walkable. `offsets_that_leave_the_spawn_standing` finds others.
const HEIGHT_OFFSET: Vec2 = Vec2::new(-1455.8, 630.4);

/// Measured spread of [`shape`]; one octave, so not a full fbm's. Without the
/// stretch the quantiser only ever reaches the middle levels.
const SHAPE_SPREAD: f32 = 0.213;

/// In standard deviations, as the pond wander is: further out the shape tears.
const SHAPE_LIMIT: f32 = 2.0;

/// Wobble added to the shape before it is cut into levels. A contour of the plain field is smooth
/// over tens of tiles, and quantising it leaves a lip that runs ruled-straight for half a screen;
/// this is what gives it bays and headlands. One scale only: a finer one broke the edge into specks
/// of plateau, each with a scrap of wall round it.
const HEIGHT_BAY: f32 = 0.13;
const HEIGHT_BAY_SCALE: f32 = 21.0;
const HEIGHT_BAY_OFFSET: Vec2 = Vec2::new(311.5, -908.2);

/// One smooth warped octave, like the ponds: the finer octaves would only put
/// single-tile steps into a field that is about to be quantised.
fn shape(at: Vec2) -> f32 {
    let p = at / HEIGHT_SCALE + HEIGHT_OFFSET;
    let plain = value_noise(p + warp(p));

    let q = at;
    let wobble = |scale: f32, offset: Vec2, amount: f32| (field(q / scale + offset) - 0.5) * amount;
    (plain + wobble(HEIGHT_BAY_SCALE, HEIGHT_BAY_OFFSET, HEIGHT_BAY)).clamp(0.0, 1.0)
}

/// The elevation of a tile, `0..LEVELS`: the plateau it stands on, laid out by
/// [`crate::plateau`]. Water is the floor it is measured from.
pub fn height(tile: IVec2) -> i32 {
    crate::plateau::level(tile)
}

/// The elevation before it is cut into levels, so `2.7` is a tile seven tenths of the way from the
/// second level's floor to the third's. Read between tiles as well as on them, which is what lets
/// the drawing find where a level's boundary actually falls inside a tile.
pub fn level_value(at: Vec2) -> f32 {
    let raised = raised(at);
    // A river lies in a valley of its own, in the field and not only in the levels cut from it:
    // a road asks the field which bank of a river is the higher, and a valley cut afterwards
    // put its two banks a level apart and left it to ford.
    let valley =
        crate::noise::smoothstep(-VALLEY_REACH, VALLEY_FLOOR, crate::river::edge_as_laid(at));
    raised * (1.0 - valley)
}

/// [`level_value`] before any river's valley is cut into it, which is what a
/// pond is held back by. On and round a hand-placed settlement, the country
/// as it was before the drainage: its streets were set out on that ground.
pub(crate) fn raised(at: Vec2) -> f32 {
    let inside = crate::drainage::inside(at);
    let ground = if inside >= 1.0 {
        drained(at)
    } else if inside <= 0.0 {
        country(at)
    } else {
        country(at) + (drained(at) - country(at)) * inside
    };
    let held = crate::drainage::held(at);
    if held <= 0.0 {
        return ground;
    }
    let kept = crate::drainage::held_level(at).unwrap_or_else(|| country(at));
    ground + (kept - ground) * held
}

fn spread(at: Vec2) -> f32 {
    ((shape(at) - 0.5) / SHAPE_SPREAD).clamp(-SHAPE_LIMIT, SHAPE_LIMIT) / (2.0 * SHAPE_LIMIT)
}

fn country(at: Vec2) -> f32 {
    let ground =
        (spread(at) + 0.5) * LOWLAND_LEVELS + massif_from(at, MASSIF_OFFSET) * MOUNTAIN_RISE;
    if crate::coast::surely_under(at, -COAST_PLAIN) {
        return ground;
    }
    // Past the realm, nothing drains to the sea to let the country down to it.
    let coast = crate::coast::reach(at);
    match coast > -COAST_PLAIN {
        true => ground * (1.0 - smoothstep(-COAST_PLAIN, 0.0, coast) * COAST_LOW),
        false => ground,
    }
}

/// Tiles inland the country past the realm comes down toward the sea over, and the share of it
/// let down at the shore.
const COAST_PLAIN: f32 = 160.0;
const COAST_LOW: f32 = 0.8;

// Not the rise itself, which climbs evenly from every river to the divide beyond it: cut into
// levels, the ground between two rivers was a stepped cone, a wall every dozen tiles.
fn drained(at: Vec2) -> f32 {
    let drainage = crate::drainage::realm();
    let (rise, relief) = (drainage.rise_at(at), drainage.relief_at(at));
    let range = smoothstep(RANGE_FOOT, RANGE_HEART, relief);
    // A range is its own relief, terraced, rather than the hills lifted by a
    // whole massif: lifted, the hills and the rise both stood it past the top
    // level, and a range was one flat mesa with a wall round it.
    let crags = match range > 0.0 {
        true => {
            let crag = (field(at / CRAG_SCALE + CRAG_OFFSET) - 0.5) / CRAG_SPREAD;
            crag.clamp(-1.0, 1.0) * CRAGS * range
        }
        false => 0.0,
    };
    // Along most of the coast the hills come down to a strand; where a range
    // meets the sea, or the stretch is a cliffed one, they stand on to it.
    let shore = drainage.sea_at(at);
    let strand = match shore > -STRAND_FROM {
        true => {
            let cliffed = smoothstep(CLIFFED.0, CLIFFED.1, field(at / CLIFF_SCALE + CLIFF_OFFSET));
            smoothstep(-STRAND_FROM, -STRAND_TO, shore) * (1.0 - cliffed) * (1.0 - range)
        }
        false => 0.0,
    };
    let hills = UPLAND
        + (spread(at) + 0.5) * LOWLAND_LEVELS * (1.0 - range * RANGE_HILLS) * (1.0 - strand)
        + relief * RANGE_LEVELS
        + crags;
    hills * smoothstep(0.0, VALLEY_RISE, rise) + rise * RISE_LIFT * (1.0 - range)
}

/// Tiles from the sea's shore its strand starts at and lies flat by.
const STRAND_FROM: f32 = 90.0;
const STRAND_TO: f32 = 24.0;
/// Where on its field a stretch of coast is cliffed, and the field's scale in tiles: a few
/// stretches a realm, each a long walk.
const CLIFFED: (f32, f32) = (0.52, 0.6);
const CLIFF_SCALE: f32 = 260.0;
const CLIFF_OFFSET: Vec2 = Vec2::new(517.3, -1290.6);

/// Share of the hills a range's heart flattens away, and levels a level of
/// the drainage's relief stands the ground up by: the tallest crests reach the
/// top level, and the rest of a range steps down to its foot from them.
const RANGE_HILLS: f32 = 0.75;
const RANGE_LEVELS: f32 = 1.85;
/// Levels a range's ground is broken up by, over about how many tiles: the
/// relief alone is smooth across a range, and cut into levels it left a
/// tableland a level under its crests.
const CRAGS: f32 = 1.0;
const CRAG_SCALE: f32 = 56.0;
const CRAG_SPREAD: f32 = 0.12;
const CRAG_OFFSET: Vec2 = Vec2::new(-702.4, 1388.9);

/// The drainage's rise over the water at which the hills stand whole: below it they are let down
/// into the river's valley.
const VALLEY_RISE: f32 = 0.04;
/// Levels the drained country stands over the floor before its hills: the floor is the rivers'
/// valleys, and hills let down to it as well left the country between them flatter than before.
const UPLAND: f32 = 0.5;
/// Levels a level of the drainage's rise lifts the ground by: the divides stand a little over the
/// country round them, and the ranges well over it.
const RISE_LIFT: f32 = 1.0;

/// Tiles out from a river's edge its valley is already down to the floor.
const VALLEY_FLOOR: f32 = -3.0;
/// Tiles out from a river's edge its valley starts down: short of where its bank is measured to,
/// as a river now runs down the low ground the drainage already left it, and a valley as wide
/// again was floor for a third of the country.
const VALLEY_REACH: f32 = 10.0;

/// Levels of range at a point's foot and its heart, in the drainage's levels.
const RANGE_FOOT: f32 = 0.15;
const RANGE_HEART: f32 = 2.2;

/// How far into a mountain range `at` is: nought in open country, one at a
/// range's heart. Smooth, since the mountains' biome and where a town will
/// stand read it as well as the levels.
pub fn massif(at: Vec2) -> f32 {
    let inside = crate::drainage::inside(at);
    let old = || massif_from(at, MASSIF_OFFSET);
    let ranged = || {
        crate::noise::smoothstep(
            RANGE_FOOT,
            RANGE_HEART,
            crate::drainage::realm().relief_at(at),
        )
    };
    if inside >= 1.0 {
        ranged()
    } else if inside <= 0.0 {
        old()
    } else {
        old() + (ranged() - old()) * inside
    }
}

pub(crate) fn massif_from(at: Vec2, offset: Vec2) -> f32 {
    let p = at / MASSIF_SCALE + offset;
    crate::noise::smoothstep(MASSIF_FOOT, MASSIF_HEART, value_noise(p + warp(p)))
}

/// Whether some plateau to the north is still falling when it reaches here.
///
/// This is the whole of the extrusion: a tile `k` south of ground `levels` higher is falling while
/// `k` is inside that fall.
fn falls_by(tile: IVec2, height: fn(IVec2) -> i32) -> bool {
    if is_water(tile) {
        return false;
    }
    let here = height(tile);
    (1..=MAX_DROP).any(|k| (height(tile + IVec2::Y * k) - here) * LEVEL_RISE >= k)
}

#[cfg(test)]
fn falls(tile: IVec2) -> bool {
    falls_by(tile, height)
}

/// Whether this tile is drawn and walked into as rock.
///
/// Not where a road crosses: a road is a way up, so it cuts its own ramp, and the step it leaves is
/// drawn as a bank like any other drop with no wall on it.
pub fn is_face(tile: IVec2) -> bool {
    rock(tile) && !crate::settle::beside_road(tile.as_vec2() + Vec2::splat(0.5), ROAD_CUTTING)
}

/// [`is_face`] as the ground alone has it, before any road is cut through. What a road asks when
/// deciding where to go, since asking [`is_face`] would be asking where it goes.
pub(crate) fn is_face_by_ground(tile: IVec2) -> bool {
    // The stairs last: working them out is most of what a chunk costs, and few spots are on a wall.
    walled(tile, |tile| crate::plateau::bare_level(tile).max(0))
        && crate::plateau::stair_at(tile).is_none()
}

/// The flight of stairs a tile is part of: one set where a plateau's edge runs straight, or one a
/// road cuts where it crosses an edge, which is the same way up drawn the same way.
pub fn flight_at(tile: IVec2) -> Option<crate::Stair> {
    crate::plateau::stair_at(tile).or_else(|| road_flight(tile))
}

/// Which way down a road's cutting goes from this tile, and which of its rows this is: nought for
/// the plateau's own tile at the top of a side or back edge, one for the ground below.
fn road_step(tile: IVec2) -> Option<(crate::Descent, u8)> {
    use crate::Descent;
    if !crate::settle::beside_road(tile.as_vec2() + Vec2::splat(0.5), ROAD_CUTTING) {
        return None;
    }
    let here = height(tile);
    // Cut into a wall: the rows of its face, counted down from the lip.
    if rock(tile) {
        let k = (1..=MAX_DROP).find(|k| height(tile + IVec2::Y * *k) > here)?;
        return Some((Descent::South, (k - 1).min(1) as u8));
    }
    let ways = [
        (IVec2::Y, Descent::South),
        (-IVec2::Y, Descent::North),
        (-IVec2::X, Descent::East),
        (IVec2::X, Descent::West),
    ];
    // The ground below an edge, with the plateau beside it.
    for (towards, descent) in ways {
        if height(tile + towards) > here {
            let row = u8::from(descent != Descent::South);
            return Some((descent, row));
        }
    }
    // The plateau's own tile, at the top of a side or back edge the road goes down.
    for (towards, descent) in ways {
        if descent != Descent::South && height(tile - towards) < here {
            let below = tile - towards;
            if crate::settle::beside_road(below.as_vec2() + Vec2::splat(0.5), ROAD_CUTTING) {
                return Some((descent, 0));
            }
        }
    }
    None
}

fn road_flight(tile: IVec2) -> Option<crate::Stair> {
    let (descent, down) = road_step(tile)?;
    let along = match descent {
        crate::Descent::South | crate::Descent::North => IVec2::X,
        crate::Descent::East | crate::Descent::West => IVec2::Y,
    };
    let goes_on = |t: IVec2| road_step(t).is_some_and(|(d, _)| d == descent);
    // Its cheeks where the cutting ends, counted from the west or the south as a set flight's are.
    let across = if !goes_on(tile - along) {
        0
    } else if !goes_on(tile + along) {
        crate::STAIR_WIDE as u8 - 1
    } else {
        1
    };
    Some(crate::Stair {
        descent,
        across,
        down,
    })
}

/// Tiles either side of a road its cutting takes, so the way through is a little wider than the
/// road and a walker on its edge does not graze the rock.
const ROAD_CUTTING: f32 = 0.5;

/// Tiles of wall that have to stand together before any of them is drawn. A wall a tile or two
/// wide is not a cliff, it is a speck of rock in the grass. A 45 degree edge's staircase is one
/// wall, counted along its steps, since [`crate::snap`] makes those on purpose. A drop shorter than
/// this is ground the walker climbs.
const MIN_RUN: i32 = 3;

fn rock(tile: IVec2) -> bool {
    // A flight of stairs is cut through the wall where one is set: the way onto the plateau.
    crate::plateau::stair_at(tile).is_none() && walled(tile, height)
}

/// Whether a tile is in a run of [`MIN_RUN`] of wall, by the levels `height` gives.
fn walled(tile: IVec2, height: fn(IVec2) -> i32) -> bool {
    let falls = |tile: IVec2| falls_by(tile, height);
    if !falls(tile) {
        return false;
    }
    let mut run = 1;
    for step in [-IVec2::X, IVec2::X] {
        // Along the wall, which is a row of tiles or, where the edge runs at 45 degrees, a
        // staircase of them: each step of one goes on into the next a row up or down.
        let mut at = tile;
        while run < MIN_RUN {
            let Some(next) = [at + step, at + step + IVec2::Y, at + step - IVec2::Y]
                .into_iter()
                .find(|t| falls(*t))
            else {
                break;
            };
            run += 1;
            at = next;
        }
    }
    run >= MIN_RUN
}

/// Rock is not walked through, and neither is the rim along a plateau's edge: the only way
/// between levels is a flight of stairs. Nor the whole of a tile cut on its diagonal, whose high
/// half alone is stood on; see [`crate::chamfer::walkable_at`].
pub fn walkable(tile: IVec2) -> bool {
    crate::laid::walkable(tile)
        .unwrap_or_else(|| walkable_whole(tile) && crate::chamfer::cut(tile).is_none())
}

/// [`walkable`] before any tile is cut on its diagonal.
pub(crate) fn walkable_whole(tile: IVec2) -> bool {
    !is_face(tile) && !is_rim(tile) && !too_deep(tile)
}

/// Sea too deep to wade, but in a port, whose sea is swum between its
/// quays: a body that went in there had no way to its steps.
fn too_deep(tile: IVec2) -> bool {
    crate::coast::is_deep(tile) && crate::coast::harbour(tile).is_none()
}

/// Whether this is lower ground against a higher tile beside it, outside a
/// flight of stairs and any road's crossing: where the edge's rocks spill
/// out.
pub fn is_rim(tile: IVec2) -> bool {
    let here = height(tile);
    [IVec2::X, -IVec2::X, IVec2::Y, -IVec2::Y]
        .into_iter()
        .any(|d| height(tile + d) > here)
        && crate::plateau::stair_at(tile).is_none()
        && !crate::settle::beside_road(tile.as_vec2() + Vec2::splat(0.5), ROAD_CUTTING)
}

/// Where a step of `by` from `at` actually ends, with rock in the way: the
/// server's rule and the client's prediction. One axis at a time, so a body
/// slides along a wall; `feet` leads the move, or a walker is stopped only
/// once its middle is in stone.
pub fn slide(at: Vec2, by: Vec2, feet: f32) -> Vec2 {
    let mut out = at;
    for axis in [Vec2::X, Vec2::Y] {
        let step = by * axis;
        if step == Vec2::ZERO {
            continue;
        }
        let next = out + step;
        let lead = next + step.normalize_or_zero() * feet;
        if crate::chamfer::walkable_at(lead / crate::chunk::TILE_SIZE as f32) {
            out = next;
        }
    }
    out
}

/// Where a face tile sits in the wall it belongs to, counted in tiles.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Face {
    /// Rows between this tile and the lip above it; zero directly under it.
    pub below: i32,
    /// How tall the whole wall is.
    pub total: i32,
}

/// `None` on ground that is not a cliff face.
pub fn face_at(tile: IVec2) -> Option<Face> {
    if !is_face(tile) {
        return None;
    }
    let up = (1..=MAX_DROP)
        .take_while(|k| is_face(tile + IVec2::Y * k))
        .count() as i32;
    let down = (1..=MAX_DROP)
        .take_while(|k| is_face(tile - IVec2::Y * k))
        .count() as i32;
    Some(Face {
        below: up,
        total: up + down + 1,
    })
}

/// How far back from a drop the ground has worn through to rock, in tiles:
/// seen from above, nothing else says a plateau is one.
pub const SHELF_REACH: i32 = 3;

/// `0.0` where the ground is untouched, `1.0` at the very edge of the drop.
pub fn shelf(tile: IVec2) -> f32 {
    if is_face(tile) {
        return 0.0;
    }
    let found = (1..=SHELF_REACH).find(|k| is_face(tile - IVec2::Y * *k));
    found.map_or(0.0, |k| 1.0 - (k - 1) as f32 / SHELF_REACH as f32)
}

/// Whether the ground here is the lip of a cliff: walkable, with its own wall
/// starting on the tile to the south.
pub fn is_lip(tile: IVec2) -> bool {
    !is_face(tile) && is_face(tile - IVec2::Y)
}

/// Whether the ground steps up here with no wall standing on the step: too
/// short a run for a cliff, or beside a ramp. Cut on the walls' own contour.
pub fn bank(tile: IVec2) -> bool {
    !is_face(tile) && !is_face(tile - IVec2::Y) && height(tile) > height(tile - IVec2::Y)
}

/// Depths of shade a wall throws onto the ground below it.
pub const SHADE_STEPS: u32 = 3;

/// How deep the shade is on this tile, `0` for none and [`SHADE_STEPS`]
/// against the wall's foot. Measured north, where the rock stands.
pub fn shade(tile: IVec2) -> u32 {
    if is_face(tile) {
        return 0;
    }
    (1..=SHADE_STEPS as i32)
        .find(|k| is_face(tile + IVec2::Y * *k))
        .map_or(0, |k| SHADE_STEPS + 1 - k as u32)
}

/// World units a second a body comes down a wall it is standing inside.
pub const FALL_SPEED: f32 = 240.0;

/// What one tile of drop takes off a body, against the hundred a player starts with.
pub const FALL_HURT_PER_TILE: u16 = 5;

/// A body standing in rock, and the ground it has to come down to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fall {
    /// Straight down: the same `x`, at the middle of the tile it lands on.
    pub to: Vec2,
    /// Tiles of rock between the two, which is what the drop is charged on.
    pub tiles: i32,
}

/// `None` on ground a body can stand on, and on rock with nothing under it:
/// the corner of a wall a walker clipped, stepped out of sideways. See
/// `actor::solid`.
pub fn fall(at: Vec2) -> Option<Fall> {
    let tile = crate::chunk::world_to_tile(at);
    // A rim is stepped off, not fallen down: it is the edge, and the ground below it is no lower.
    if !is_face(tile) {
        return None;
    }
    let tiles = (1..=MAX_DROP).find(|k| walkable(tile - IVec2::Y * *k))?;
    Some(Fall {
        to: Vec2::new(
            at.x,
            ((tile.y - tiles) as f32 + 0.5) * crate::chunk::TILE_SIZE as f32,
        ),
        tiles,
    })
}

/// What a drop of `tiles` costs the body that took it, on either end.
pub fn fall_hurt(tiles: i32) -> u16 {
    tiles.max(0) as u16 * FALL_HURT_PER_TILE
}

/// A chunk's worth of elevation, worked out once: a router asks about every
/// tile from each of its eight neighbours. No ECS and no handles, so a worker
/// can build one.
#[derive(Clone)]
pub struct Patch {
    at: ChunkCoord,
    level: Box<[i8]>,
    walk: Box<[bool]>,
    /// Whether a tile stands in a wood: see [`WOODED`].
    wood: Box<[bool]>,
    /// How deep the water is on a tile, as [`crate::wade::sounded`] says.
    depth: Box<[u8]>,
    /// Whether a tile is damp ground, mud in the rain: see [`crate::wade::muddy`].
    damp: Box<[bool]>,
}

/// Trees in a grove cell and the eight round it for a tile in it to stand in a
/// wood. Three, where one in five cells grows one, is a stand thicker than the
/// country round it.
pub const WOODED: usize = 3;

/// Which tiles of the chunk at `at` stand in a wood, in its tile order: each
/// grove cell's tree asked once, the chunk's and a ring round it.
fn woods_of(at: ChunkCoord) -> Vec<bool> {
    use crate::props::{GROVE, tree_at};
    let origin = at.origin_tile();
    let span = CHUNK_TILES as i32;
    let low = origin.div_euclid(IVec2::splat(GROVE)) - IVec2::ONE;
    let high = (origin + IVec2::splat(span - 1)).div_euclid(IVec2::splat(GROVE)) + IVec2::ONE;
    let wide = high - low + IVec2::ONE;
    let mut tree = vec![false; (wide.x * wide.y) as usize];
    for y in 0..wide.y {
        for x in 0..wide.x {
            tree[(y * wide.x + x) as usize] = tree_at(low + IVec2::new(x, y)).is_some();
        }
    }
    let grows = |cell: IVec2| {
        let at = cell - low;
        (0..wide.x).contains(&at.x)
            && (0..wide.y).contains(&at.y)
            && tree[(at.y * wide.x + at.x) as usize]
    };
    let mut wood = Vec::with_capacity(TILES_PER_CHUNK);
    for row in 0..span {
        for column in 0..span {
            let grove = (origin + IVec2::new(column, row)).div_euclid(IVec2::splat(GROVE));
            let trees = (-1..=1)
                .flat_map(|y| (-1..=1).map(move |x| grove + IVec2::new(x, y)))
                .filter(|cell| grows(*cell))
                .count();
            wood.push(trees >= WOODED);
        }
    }
    wood
}

/// How deep each tile of the chunk at `at` is, in its tile order, from the
/// water asked once over the chunk and as far round it as a bank is looked for.
fn depths_of(at: ChunkCoord) -> Vec<u8> {
    use crate::wade::{LOOK, sounded};
    let low = at.origin_tile() - IVec2::splat(LOOK);
    let wide = CHUNK_TILES as i32 + 2 * LOOK;
    let mut water = vec![false; (wide * wide) as usize];
    for y in 0..wide {
        for x in 0..wide {
            water[(y * wide + x) as usize] = crate::terrain::is_water(low + IVec2::new(x, y));
        }
    }
    let wet = |tile: IVec2| {
        let inside = tile - low;
        match (0..wide).contains(&inside.x) && (0..wide).contains(&inside.y) {
            true => water[(inside.y * wide + inside.x) as usize],
            false => crate::terrain::is_water(tile),
        }
    };
    tiles_of(at).map(|tile| sounded(tile, wet)).collect()
}

/// The tiles of the chunk at `at`, in its tile order.
fn tiles_of(at: ChunkCoord) -> impl Iterator<Item = IVec2> {
    let origin = at.origin_tile();
    (0..CHUNK_TILES as i32).flat_map(move |row| {
        (0..CHUNK_TILES as i32).map(move |column| origin + IVec2::new(column, row))
    })
}

impl Patch {
    /// Works out every tile of a chunk. About two milliseconds; not for the frame it is wanted on.
    pub fn of(at: ChunkCoord) -> Self {
        let origin = at.origin_tile();
        let mut level = Vec::with_capacity(TILES_PER_CHUNK);
        let mut walk = Vec::with_capacity(TILES_PER_CHUNK);

        for row in 0..CHUNK_TILES as i32 {
            for column in 0..CHUNK_TILES as i32 {
                let tile = origin + IVec2::new(column, row);
                level.push(height(tile) as i8);
                walk.push(walkable(tile));
            }
        }

        Self {
            at,
            level: level.into_boxed_slice(),
            walk: walk.into_boxed_slice(),
            wood: woods_of(at).into_boxed_slice(),
            depth: depths_of(at).into_boxed_slice(),
            damp: tiles_of(at).map(crate::wade::muddy).collect(),
        }
    }

    /// Which chunk this is, so a streamer can file it and drop it again.
    pub fn at(&self) -> ChunkCoord {
        self.at
    }

    /// `None` for a tile in another chunk, which the caller answers its own way.
    pub fn height(&self, tile: IVec2) -> Option<i32> {
        self.index(tile).map(|index| self.level[index] as i32)
    }

    /// `None` for a tile in another chunk.
    pub fn walkable(&self, tile: IVec2) -> Option<bool> {
        self.index(tile).map(|index| self.walk[index])
    }

    /// Whether `tile` stands in a wood; `None` for a tile in another chunk.
    pub fn wooded(&self, tile: IVec2) -> Option<bool> {
        self.index(tile).map(|index| self.wood[index])
    }

    /// How deep the water is on `tile`, as [`crate::wade::sounded`] counts it;
    /// `None` for a tile in another chunk.
    pub fn depth(&self, tile: IVec2) -> Option<u8> {
        self.index(tile).map(|index| self.depth[index])
    }

    /// Whether `tile` is damp ground; `None` for a tile in another chunk.
    pub fn damp(&self, tile: IVec2) -> Option<bool> {
        self.index(tile).map(|index| self.damp[index])
    }

    fn index(&self, tile: IVec2) -> Option<usize> {
        let inside = tile - self.at.origin_tile();
        let span = CHUNK_TILES as i32;
        (0..span).contains(&inside.x).then_some(())?;
        (0..span).contains(&inside.y).then_some(())?;
        Some((inside.y * span + inside.x) as usize)
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_chunk_knows_its_woods_where_trees_stand_thick_and_nowhere_else() {
        use crate::props::{GROVE, tree_at};
        let mut wooded = 0;
        let mut open = 0;
        for n in 0..16 {
            let at = ChunkCoord(IVec2::new(n % 4 - 2, n / 4 - 2) * 3);
            let patch = Patch::of(at);
            for row in 0..CHUNK_TILES as i32 {
                for column in 0..CHUNK_TILES as i32 {
                    let tile = at.origin_tile() + IVec2::new(column, row);
                    let grove = tile.div_euclid(IVec2::splat(GROVE));
                    let trees = (-1..=1)
                        .flat_map(|y| (-1..=1).map(move |x| grove + IVec2::new(x, y)))
                        .filter(|cell| tree_at(*cell).is_some())
                        .count();
                    let wood = patch.wooded(tile).unwrap();
                    assert_eq!(wood, trees >= WOODED, "{tile}");
                    wooded += usize::from(wood);
                    open += usize::from(!wood);
                }
            }
        }
        assert!(wooded > 0, "no wood anywhere near the origin");
        assert!(open > wooded, "the country is all wood");
    }
    use super::*;

    fn window(step: i32) -> impl Iterator<Item = IVec2> {
        (-600..600)
            .step_by(step as usize)
            .flat_map(|y| (-600..600).map(move |x| IVec2::new(x, y)))
    }

    /// Massif offsets that raise no baked place and stand a mountain within a walk of the spawn.
    #[test]
    #[ignore]
    fn offsets_that_keep_the_mountains_off_the_towns() {
        let towns: Vec<(IVec2, IVec2)> = crate::settlement::settlements()
            .iter()
            .map(|row| {
                (
                    row.origin - IVec2::splat(40),
                    row.origin + row.extent + IVec2::splat(40),
                )
            })
            .chain(std::iter::once((
                IVec2::new(56 - 48, -232 - 48),
                IVec2::new(56 + 48, -232 + 48),
            )))
            .collect();
        for k in 0..400 {
            let offset = Vec2::new(812.6 + k as f32 * 29.31, -2214.3 + k as f32 * 13.17);
            let low = towns.iter().all(|(lo, hi)| {
                (lo.y..hi.y).step_by(4).all(|y| {
                    (lo.x..hi.x)
                        .step_by(4)
                        .all(|x| massif_from(IVec2::new(x, y).as_vec2(), offset) == 0.0)
                })
            });
            let peaks = (-15..15)
                .flat_map(|y| (-15..15).map(move |x| Vec2::new(x as f32, y as f32) * 20.0))
                .filter(|at| massif_from(*at, offset) > 0.8)
                .count();
            if low && peaks > 30 {
                println!("{offset:?} {peaks}");
            }
        }
    }

    #[test]
    fn the_world_uses_every_elevation_it_has() {
        let mut seen = [0usize; LEVELS as usize];
        for tile in window(7) {
            seen[height(tile) as usize] += 1;
        }
        let total: usize = seen.iter().sum();
        for (level, count) in seen.iter().enumerate() {
            let share = *count as f32 / total as f32;
            assert!(
                share > 0.02,
                "level {level} is {share:.4} of the world -- the quantiser never reaches it"
            );
        }
    }

    #[test]
    fn a_plateau_is_a_place_rather_than_a_step() {
        // Runs of one elevation along a row, ignoring the level-0 sea of ordinary ground.
        let mut runs = Vec::new();
        for y in (-600..600).step_by(11) {
            let mut run = 0;
            let mut level = height(IVec2::new(-600, y));
            for x in -600..600 {
                let here = height(IVec2::new(x, y));
                if here == level {
                    run += 1;
                    continue;
                }
                if level > 0 {
                    runs.push(run);
                }
                level = here;
                run = 1;
            }
        }
        runs.sort_unstable();
        let median = runs[runs.len() / 2];
        assert!(
            (8..80).contains(&median),
            "the median raised run is {median} tiles across"
        );
    }

    #[test]
    fn a_fall_is_as_tall_as_the_drop_that_made_it() {
        let mut walls = 0usize;
        for tile in window(13) {
            let Some(face) = face_at(tile) else { continue };
            // Only whole walls: a ramp may cut one short.
            if face.below != 0 {
                continue;
            }
            // The tallest ground within reach north, since a ramp may have cleared the tile
            // directly above without lowering the land behind it.
            let above = (1..=MAX_DROP)
                .map(|k| height(tile + IVec2::Y * k))
                .max()
                .unwrap_or(0);
            assert!(
                above > height(tile),
                "a wall with no drop above it at {tile}"
            );
            assert!(
                face.total <= MAX_DROP,
                "a {}-tile wall at {tile}, past the {MAX_DROP} tile cap",
                face.total
            );
            walls += 1;
        }
        assert!(walls > 100, "only {walls} walls to measure");
    }

    #[test]
    fn a_body_in_a_wall_comes_down_to_ground_it_can_stand_on() {
        let mut drops = 0usize;
        for tile in window(13) {
            if !is_face(tile) {
                continue;
            }
            let at = (tile.as_vec2() + Vec2::splat(0.5)) * crate::chunk::TILE_SIZE as f32;
            let Some(drop) = fall(at) else {
                // A wall with no floor within reach is the corner a walker clips, not a drop.
                assert!(
                    (1..=MAX_DROP).all(|k| !walkable(tile - IVec2::Y * k)),
                    "a wall with ground under it at {tile} is not a fall"
                );
                continue;
            };
            assert!(
                walkable(crate::chunk::world_to_tile(drop.to)),
                "the landing at {} is rock",
                drop.to
            );
            assert_eq!(fall(drop.to), None, "it lands still in the wall at {tile}");
            assert_eq!(drop.to.x, at.x, "it slid sideways coming down {tile}");
            assert!(
                (1..=MAX_DROP).contains(&drop.tiles),
                "a {} tile drop at {tile}",
                drop.tiles
            );
            drops += 1;
        }
        assert!(drops > 100, "only {drops} walls to fall down");
    }

    #[test]
    fn open_ground_is_not_a_fall() {
        assert_eq!(fall(Vec2::new(8.0, 8.0)), None, "the spawn is rock");
        assert_eq!(fall_hurt(0), 0);
        assert_eq!(fall_hurt(3), 3 * FALL_HURT_PER_TILE);
        // A body cannot fall further than the world is tall, so nothing can cost more than this.
        assert!(
            fall_hurt(MAX_DROP) < 100,
            "the tallest wall in the world kills outright"
        );
    }

    /// The bank is what is drawn where the extrusion refused a wall, so the two must not both
    /// land on one tile -- and every step in the ground has to be carried by one of them.
    #[test]
    fn a_step_with_no_wall_on_it_is_a_bank() {
        let mut banks = 0usize;
        for tile in window(7) {
            let step = height(tile) > height(tile - IVec2::Y);
            if bank(tile) {
                assert!(step, "a bank on flat ground at {tile}");
                assert!(!is_face(tile), "a bank on the wall at {tile}");
                assert!(!is_lip(tile), "a bank on the lip at {tile}");
                banks += 1;
                continue;
            }
            assert!(
                !step || is_face(tile) || is_face(tile - IVec2::Y),
                "a step at {tile} with neither wall nor bank on it"
            );
        }
        assert!(banks > 50, "only {banks} banks in the window");
    }

    #[test]
    fn shade_lies_under_a_wall_and_fades_away_from_it() {
        let mut shaded = 0usize;
        for tile in window(7) {
            let depth = shade(tile);
            if depth == 0 {
                continue;
            }
            assert!(!is_face(tile), "the wall at {tile} is shaded by itself");
            assert!(depth <= SHADE_STEPS, "shade {depth} at {tile}");
            // Deepest against the foot of the wall, lightest at the far edge of the throw.
            let away = (SHADE_STEPS + 1 - depth) as i32;
            assert!(is_face(tile + IVec2::Y * away), "shade {depth} at {tile}");
            shaded += 1;
        }
        assert!(shaded > 100, "only {shaded} shaded tiles in the window");
    }

    #[test]
    fn nothing_is_walled_off_from_everything() {
        // Flood fill a window from its middle and ask how much of the walkable
        // ground it reaches. Plateaus are only reachable through their ramps.
        let span = 120;
        let at = |p: IVec2| ((p.y + span) * (span * 2) + (p.x + span)) as usize;
        let wide = (span * 2 * span * 2) as usize;
        let mut seen = vec![false; wide];
        let mut open = vec![IVec2::ZERO];
        seen[at(IVec2::ZERO)] = true;
        let mut reached = 0usize;
        while let Some(tile) = open.pop() {
            reached += 1;
            for step in [IVec2::X, -IVec2::X, IVec2::Y, -IVec2::Y] {
                let next = tile + step;
                if next.x <= -span || next.x >= span || next.y <= -span || next.y >= span {
                    continue;
                }
                if seen[at(next)] || !walkable(next) {
                    continue;
                }
                seen[at(next)] = true;
                open.push(next);
            }
        }

        let walkable_tiles = (-span + 1..span)
            .flat_map(|y| (-span + 1..span).map(move |x| IVec2::new(x, y)))
            .filter(|tile| walkable(*tile))
            .count();
        let share = reached as f32 / walkable_tiles as f32;
        assert!(
            share > 0.9,
            "only {share:.3} of the open ground can be walked to"
        );
    }

    #[test]
    fn cliffs_are_a_feature_of_the_world_rather_than_the_world() {
        let mut face = 0usize;
        let mut total = 0usize;
        for tile in window(3) {
            total += 1;
            face += usize::from(is_face(tile));
        }
        let share = face as f32 / total as f32;
        assert!(
            (0.005..0.15).contains(&share),
            "cliff face covers {share:.4} of the world"
        );
    }

    #[test]
    fn no_wall_stands_in_the_water() {
        for tile in window(3) {
            if is_water(tile) {
                assert!(!is_face(tile), "a cliff in the pond at {tile}");
            }
        }
    }

    #[test]
    fn the_spawn_is_not_inside_a_wall() {
        // The world starts a player at the origin, and a player inside rock is pushed somewhere
        // arbitrary before they have pressed a key.
        for y in -2..=2 {
            for x in -2..=2 {
                let tile = IVec2::new(x, y);
                assert!(walkable(tile), "the spawn is walled in at {tile}");
            }
        }
    }

    /// What a chunk nobody has asked about costs to lay, as a streamer lays it: its levels and
    /// walls, and every corner's footing. Chunks a long way apart, so no answer is kept from the
    /// last; in release, by hand.
    #[test]
    #[ignore = "a measure, not a test"]
    fn what_a_fresh_chunk_costs() {
        let chunks: Vec<ChunkCoord> = (0..24)
            .map(|k| ChunkCoord(IVec2::new(-30 + (k % 6) * 11, -30 + (k / 6) * 13)))
            .collect();
        // The ways first, on their own clock: laying a province's roads and
        // the places on them is a streamer's separate job.
        let started = std::time::Instant::now();
        for chunk in &chunks {
            let middle = chunk.origin_tile().as_vec2() + Vec2::splat(CHUNK_TILES as f32 / 2.0);
            crate::settle::road_at(middle);
        }
        println!(
            "{:?} a chunk laying its ways",
            started.elapsed() / chunks.len() as u32
        );
        let started = std::time::Instant::now();
        let mut kept = 0usize;
        for chunk in &chunks {
            let patch = Patch::of(*chunk);
            let origin = chunk.origin_tile();
            for y in 0..=CHUNK_TILES as i32 {
                for x in 0..=CHUNK_TILES as i32 {
                    let corner = origin + IVec2::new(x, y);
                    kept += crate::terrain::footing_at(corner) as usize;
                    kept += usize::from(patch.walkable(corner).unwrap_or(false));
                }
            }
        }
        println!(
            "{:?} a chunk of ground over {} ({kept})",
            started.elapsed() / chunks.len() as u32,
            chunks.len()
        );
    }

    #[test]
    #[ignore = "a finder, not a test"]
    fn what_a_chunk_costs() {
        let tiles: Vec<IVec2> = (0..32)
            .flat_map(|y| (0..32).map(move |x| IVec2::new(x, y)))
            .collect();

        let at = std::time::Instant::now();
        let mut sum = 0i32;
        for tile in &tiles {
            sum += height(*tile);
        }
        println!("height: {:?} for 1024 tiles ({sum})", at.elapsed());

        let at = std::time::Instant::now();
        let mut faces = 0usize;
        for tile in &tiles {
            faces += usize::from(is_face(*tile));
        }
        println!("is_face: {:?} for 1024 tiles ({faces})", at.elapsed());

        let at = std::time::Instant::now();
        let mut wet = 0usize;
        for tile in &tiles {
            wet += usize::from(crate::terrain::is_damp(*tile));
        }
        println!("is_damp: {:?} for 1024 tiles ({wet})", at.elapsed());
    }

    /// Not an assertion: prints somewhere worth pointing a screenshot at.
    #[test]
    #[ignore = "a finder, not a test"]
    fn where_the_tallest_walls_are() {
        let mut tallest = Vec::new();
        for tile in window(3) {
            if let Some(face) = face_at(tile)
                && face.below == 0
            {
                tallest.push((face.total, tile));
            }
        }
        tallest.sort_by_key(|(total, tile)| (-total, tile.x.abs() + tile.y.abs()));
        for (total, tile) in tallest.iter().take(8) {
            println!(
                "{total} tiles tall at {tile}, world {:?}",
                tile.as_vec2() * 16.0
            );
        }
    }

    /// Guards [`MIN_RUN`]: a lone tile of wall reads as a speck of rock
    /// dropped in the grass.
    #[test]
    fn no_wall_stands_on_its_own() {
        let mut walls = 0usize;
        for tile in window(3) {
            if !is_face(tile) {
                continue;
            }
            walls += 1;
            // Ramps may take the neighbour, so it is the drop that has to carry on, not the rock:
            // beside it, or a row up or down where the wall runs at 45 degrees.
            let carries_on = [-IVec2::X, IVec2::X].into_iter().any(|step| {
                [IVec2::ZERO, IVec2::Y, -IVec2::Y]
                    .into_iter()
                    .any(|rise| falls(tile + step + rise))
            });
            assert!(carries_on, "a wall one tile wide at {tile}");
        }
        assert!(walls > 100, "only {walls} walls to measure");
    }

    #[test]
    fn a_worked_out_chunk_says_what_the_world_says() {
        // The whole point of the patch is that it is the same answer sooner. A patch that drifted
        // from the function would route a body through rock it can see.
        for at in [ChunkCoord(IVec2::ZERO), ChunkCoord(IVec2::new(2, -11))] {
            let patch = Patch::of(at);
            let origin = at.origin_tile();
            for row in 0..CHUNK_TILES as i32 {
                for column in 0..CHUNK_TILES as i32 {
                    let tile = origin + IVec2::new(column, row);
                    assert_eq!(patch.height(tile), Some(height(tile)), "height at {tile}");
                    assert_eq!(
                        patch.walkable(tile),
                        Some(walkable(tile)),
                        "walkable at {tile}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_chunk_answers_for_its_own_tiles_only() {
        let at = ChunkCoord(IVec2::new(1, 1));
        let patch = Patch::of(at);
        assert!(patch.height(at.origin_tile()).is_some());
        assert_eq!(patch.height(at.origin_tile() - IVec2::X), None);
        assert_eq!(
            patch.height(at.origin_tile() + IVec2::splat(CHUNK_TILES as i32)),
            None
        );
    }

    #[test]
    fn a_lip_has_its_wall_under_it() {
        let mut lips = 0usize;
        for tile in window(7) {
            if !is_lip(tile) {
                continue;
            }
            // Where three levels meet, a lip can be the foot of the plateau beside it as well.
            assert!(
                walkable(tile) || is_rim(tile) || crate::chamfer::cut(tile).is_some(),
                "a lip that cannot be stood on at {tile}"
            );
            assert_eq!(
                face_at(tile - IVec2::Y).map(|face| face.below),
                Some(0),
                "a lip whose wall does not start under it at {tile}"
            );
            lips += 1;
        }
        assert!(lips > 100, "only {lips} lips to walk");
    }
}
