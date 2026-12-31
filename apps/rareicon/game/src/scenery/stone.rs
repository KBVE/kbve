//! Stones as sprites standing on the ground, as opposed to the pebbles the
//! earth's detail pass draws into its texture.
//!
//! The cast shadow is the one soft-alpha drawing in the crate: it has to darken
//! whatever generated ground it falls on, which no fixed palette colour can.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::player::Player;
use crate::actor::solid::Blocking;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord};
use crate::world::forge::Pending;
use crate::world::scatter::{Restream, Scatter, Spread, viewed_from, widen};
use rareicon_world::props::{
    STONE_KINDS as KINDS, STONE_SQUASH as SQUASH, stone_drawing, stone_half, stone_kind,
    stone_stands_at,
};

use crate::world::terrain::hash;

/// Canvas size of one atlas cell, in pixels; fits the largest boulder and its
/// shadow, which the low light throws further than the stone reaches.
const CANVAS: u32 = 36;

pub const DRAWINGS: u32 = KINDS[0].drawings + KINDS[1].drawings + KINDS[2].drawings;

/// Vertex counts for an outline; past seven the facets are a pixel each and the
/// silhouette reads as a circle again.
const FEWEST_SIDES: u32 = 5;
const MOST_SIDES: u32 = 7;

/// How far a vertex may pull in from its kind's reach, so a stone is lopsided
/// rather than a regular polygon.
const PULL: f32 = 0.42;

/// Lit face to shaded face, then the line where it meets the ground. Grey-blue
/// against the earth's browns, since these are rock.
pub const LIT: [u8; 3] = [188, 190, 191];
pub const BODY: [u8; 3] = [150, 152, 155];
pub const SHADE: [u8; 3] = [112, 114, 120];
pub const FOOT: [u8; 3] = [84, 85, 92];

/// The same off-white the plants are ringed in.
pub const RING: [u8; 4] = [255, 246, 214, 255];

/// One pixel in [`PIT_SHARE`] is pitted, and [`CRACKS`] cracks per stone. Kept
/// low or the facets stop reading; pits keep off the lit face so one plane stays
/// clean.
const PIT_SHARE: u32 = 23;
const CRACKS: u32 = 2;

/// How far out from the middle a crack starts, and the share of the way to its
/// far end it runs.
const CRACK_REACH: f32 = 0.85;
const CRACK_RUN: f32 = 0.45;

/// Darkest shadow alpha, out of 255; stronger reads as a hole in the ground.
const SHADOW_ALPHA: u8 = 96;

/// Shadow offset in pixels, and how much wider than the stone it spreads.
const SHADOW_THROW: f32 = 2.6;
const SHADOW_SPREAD: f32 = 1.12;

/// Must equal [`crate::world::tileset`]'s; the last test keeps them agreeing.
const LIGHT: Vec2 = Vec2::new(-0.55, 0.835);

/// [`LIGHT`] with y flipped for canvas rows, which run down. Using the world
/// vector lights stones from underneath and throws shadows towards the sun.
const LIGHT_ON_CANVAS: Vec2 = Vec2::new(LIGHT.x, -LIGHT.y);

/// In chunks, Chebyshev.
const STONE_RADIUS: i32 = 1;

/// Below the flowers, above every layer of the ground; `STONE_SORT` is the step
/// between rows.
const STONE_Z: f32 = 1.5;
const STONE_SORT: f32 = 0.001;

#[derive(Component, Clone, Copy)]
pub struct Standing {
    /// Identifies the stone.
    pub tile: IVec2,
    /// So a selection can swap to the ringed copy and back.
    pub drawing: usize,
    /// Height of the topmost pixel above the foot, in world units.
    pub top: f32,
}

/// The `docs/itemdb` row mining a stone yields. Nothing reads it yet; the tests in
/// `crate::docs` hold it to a row that exists.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub const YIELD: &str = "stone";

/// The `docs/mapdb` node for a plain stone, as distinct from [`YIELD`], and
/// what a stone is taken to be where generation says nothing.
pub const NODE: &str = "boulder";

/// How each kind of stone is named and told apart, by mapdb node.
///
/// The names are mapdb's, but for a boulder, which has always been called a
/// stone. The tints stand in for ore art the sheets do not have yet.
pub(crate) const LOOKS: [(&str, &str, Color); 6] = [
    ("boulder", "Stone", Color::WHITE),
    ("mossy-rock", "Mossy Rock", Color::srgb(0.74, 0.92, 0.68)),
    ("tin-vein", "Tin Vein", Color::srgb(0.82, 0.84, 0.88)),
    ("copper-vein", "Copper Vein", Color::srgb(1.0, 0.76, 0.58)),
    ("iron-vein", "Iron Vein", Color::srgb(0.86, 0.72, 0.70)),
    ("ore-crystal", "Crystal Ore", Color::srgb(0.78, 0.90, 1.0)),
];

impl Standing {
    /// What kind of stone it is, by mapdb node.
    pub fn node(self) -> &'static str {
        rareicon_world::props::stone_node(self.tile).unwrap_or(NODE)
    }

    pub fn name(self) -> &'static str {
        self.look().1
    }

    fn tint(self) -> Color {
        self.look().2
    }

    fn look(self) -> (&'static str, &'static str, Color) {
        let node = self.node();
        LOOKS
            .into_iter()
            .find(|(kind, ..)| *kind == node)
            .unwrap_or(LOOKS[0])
    }
}

#[derive(Resource)]
pub struct Stones {
    pub atlas: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Copy)]
pub struct Cell {
    pub plain: usize,
    pub ringed: usize,
    pub top: f32,
}

/// Parent of one chunk's stones, so despawning it clears the chunk in one command.
#[derive(Component, Default)]
struct Strewn;

impl Scatter for Strewn {
    const RADIUS: i32 = STONE_RADIUS;
}

pub struct StonePlugin;

impl Plugin for StonePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spread<Strewn>>()
            .init_resource::<Pending<Scree>>()
            .add_message::<Restream>()
            .add_systems(Startup, build)
            .add_systems(
                Update,
                (widen::<Strewn>, stream_stones)
                    .chain()
                    .in_set(GameSet::Streaming)
                    .run_if(not(crate::museum::open)),
            );
    }
}

fn build(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let (atlas, cells) = build_atlas(&mut images);
    // Plain copies on the top row, ringed ones below, so swapping is arithmetic.
    let layout = layouts.add(TextureAtlasLayout::from_grid(
        UVec2::splat(CANVAS),
        DRAWINGS,
        2,
        None,
        None,
    ));
    commands.insert_resource(Stones {
        atlas,
        layout,
        cells,
    });
}

/// One image so every stone batches into one draw, and ringing is a change of
/// rectangle rather than texture.
pub fn build_atlas(images: &mut Assets<Image>) -> (Handle<Image>, Vec<Cell>) {
    let width = (CANVAS * DRAWINGS) as usize;
    let height = (CANVAS * 2) as usize;
    let mut atlas = vec![[0u8; 4]; width * height];
    let mut cells = Vec::with_capacity(DRAWINGS as usize);

    for drawing in 0..DRAWINGS {
        let stone = draw(drawing);
        let ringed = ring(&stone);
        let left = (drawing * CANVAS) as usize;

        for (row, band) in [(0usize, &stone), (1, &ringed)] {
            for y in 0..CANVAS as usize {
                for x in 0..CANVAS as usize {
                    let into = (row * CANVAS as usize + y) * width + left + x;
                    atlas[into] = band[y * CANVAS as usize + x];
                }
            }
        }

        cells.push(Cell {
            plain: drawing as usize,
            ringed: (DRAWINGS + drawing) as usize,
            top: top_of(&stone),
        });
    }

    let image = Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        atlas.into_iter().flatten().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );

    (images.add(image), cells)
}

/// The bottom of the stone rather than of the canvas, since the shadow reaches
/// below it.
fn foot() -> Vec2 {
    Vec2::new(CANVAS as f32 / 2.0, CANVAS as f32 * 0.62)
}

fn corners(drawing: u32) -> Vec<Vec2> {
    let seed = IVec2::new(drawing as i32, 977);
    let sides = FEWEST_SIDES + hash(seed) % (MOST_SIDES - FEWEST_SIDES + 1);
    let reach = stone_kind(drawing as usize).reach;
    let middle = foot() - Vec2::new(0.0, reach * SQUASH * 0.62);

    (0..sides)
        .map(|side| {
            // Evenly spaced then pulled in: uneven spacing at a constant
            // radius still reads as a circle.
            let turn = side as f32 / sides as f32 * std::f32::consts::TAU;
            let pull = hash(IVec2::new(drawing as i32, side as i32)) as f32 / u32::MAX as f32;
            let pulled = reach * (1.0 - PULL * pull);
            middle + Vec2::new(turn.cos() * pulled, turn.sin() * pulled * SQUASH)
        })
        .collect()
}

fn draw(drawing: u32) -> Vec<[u8; 4]> {
    let mut pixels = vec![[0u8; 4]; (CANVAS * CANVAS) as usize];
    let reach = stone_kind(drawing as usize).reach;
    let shape = corners(drawing);
    let middle = shape.iter().copied().sum::<Vec2>() / shape.len() as f32;

    // Shadow first, since the stone sits over it.
    let thrown = middle - LIGHT_ON_CANVAS * SHADOW_THROW;
    for y in 0..CANVAS {
        for x in 0..CANVAS {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let off = (at - thrown) / Vec2::new(reach * SHADOW_SPREAD, reach * SQUASH * 0.92);
            let away = off.length();
            if away < 1.0 {
                let depth = (1.0 - away * away) * SHADOW_ALPHA as f32;
                pixels[(y * CANVAS + x) as usize] = [0, 0, 0, depth as u8];
            }
        }
    }

    for y in 0..CANVAS {
        for x in 0..CANVAS {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            if !inside(&shape, at) {
                continue;
            }

            // The middle faces the viewer and the rim faces out; the facets
            // come from the straight-edged silhouette, not the shading.
            let facing = (at - middle) / Vec2::new(1.0, SQUASH);
            let lit = facing
                .try_normalize()
                .map_or(0.0, |face| face.dot(LIGHT_ON_CANVAS));

            let tone = if lit > 0.45 {
                LIT
            } else if lit > -0.2 {
                BODY
            } else {
                SHADE
            };
            pixels[(y * CANVAS + x) as usize] = opaque(tone);
        }
    }

    // Rasterising a polygon this small leaves single-pixel spurs, which read as
    // damage to the sprite.
    for _ in 0..2 {
        let before = pixels.clone();
        let solid = |x: i32, y: i32| {
            (0..CANVAS as i32).contains(&x)
                && (0..CANVAS as i32).contains(&y)
                && before[(y * CANVAS as i32 + x) as usize][3] == 255
        };
        for y in 0..CANVAS as i32 {
            for x in 0..CANVAS as i32 {
                if !solid(x, y) {
                    continue;
                }
                let neighbours = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .filter(|(dx, dy)| solid(x + dx, y + dy))
                    .count();
                if neighbours <= 1 {
                    pixels[(y * CANVAS as i32 + x) as usize] = [0, 0, 0, 0];
                }
            }
        }
    }

    // Pits and cracks keep off the outermost ring: on the silhouette they bite
    // it or saw the stone in half.
    let interior = |pixels: &Vec<[u8; 4]>, x: i32, y: i32| {
        let solid = |x: i32, y: i32| {
            (0..CANVAS as i32).contains(&x)
                && (0..CANVAS as i32).contains(&y)
                && pixels[(y * CANVAS as i32 + x) as usize][3] == 255
        };
        solid(x, y) && (-1..=1).all(|dy| (-1..=1).all(|dx| solid(x + dx, y + dy)))
    };

    for y in 0..CANVAS as i32 {
        for x in 0..CANVAS as i32 {
            if !interior(&pixels, x, y) {
                continue;
            }
            // Hashed per drawing too, so stones sharing a silhouette still differ.
            if !hash(IVec2::new(x + drawing as i32 * 61, y * 7 + 13)).is_multiple_of(PIT_SHARE) {
                continue;
            }
            let index = (y * CANVAS as i32 + x) as usize;
            if pixels[index][..3] == LIT {
                continue;
            }

            pixels[index] = opaque(darker(pixels[index]));
        }
    }

    for crack in 0..CRACKS {
        // Runs in from the rim; a chord rim to rim reads as engraving.
        let seed = IVec2::new(drawing as i32 * 131 + crack as i32, 4441);
        let turn = hash(seed) as f32 / u32::MAX as f32 * std::f32::consts::TAU;
        let sweep = 1.6 + hash(seed + IVec2::X) as f32 / u32::MAX as f32 * 2.4;
        let reach = stone_kind(drawing as usize).reach * CRACK_REACH;
        let from = middle + Vec2::new(turn.cos() * reach, turn.sin() * reach * SQUASH);
        let to = from.lerp(
            middle
                + Vec2::new(
                    (turn + sweep).cos() * reach,
                    (turn + sweep).sin() * reach * SQUASH,
                ),
            CRACK_RUN,
        );

        let steps = (to - from).length().ceil() as i32;
        for step in 0..=steps {
            let at = from.lerp(to, step as f32 / steps.max(1) as f32);
            let (x, y) = (at.x as i32, at.y as i32);
            if interior(&pixels, x, y) {
                let at = (y * CANVAS as i32 + x) as usize;
                pixels[at] = opaque(darker(pixels[at]));
            }
        }
    }

    // Without a darker foot line the silhouette leaks into ground of the same tone.
    for x in 0..CANVAS {
        for y in (0..CANVAS).rev() {
            let index = (y * CANVAS + x) as usize;
            if pixels[index][3] == 255 {
                pixels[index] = opaque(FOOT);
                break;
            }
        }
    }

    pixels
}

/// One step down the palette, so a pit or crack reads as a hollow rather than ink.
fn darker(pixel: [u8; 4]) -> [u8; 3] {
    let tone = [pixel[0], pixel[1], pixel[2]];
    match tone {
        t if t == LIT => BODY,
        t if t == BODY => SHADE,
        _ => FOOT,
    }
}

fn opaque(rgb: [u8; 3]) -> [u8; 4] {
    [rgb[0], rgb[1], rgb[2], 255]
}

/// Crossing rule.
fn inside(shape: &[Vec2], at: Vec2) -> bool {
    let mut within = false;
    let mut last = shape[shape.len() - 1];
    for &corner in shape {
        if (corner.y > at.y) != (last.y > at.y) {
            let across = (last.x - corner.x) * (at.y - corner.y) / (last.y - corner.y) + corner.x;
            if at.x < across {
                within = !within;
            }
        }
        last = corner;
    }
    within
}

/// Rings the stone, not its shadow. Diagonals count, or the ring breaks at every
/// corner.
fn ring(stone: &[[u8; 4]]) -> Vec<[u8; 4]> {
    let mut ringed = stone.to_vec();
    let solid = |x: i32, y: i32| {
        (0..CANVAS as i32).contains(&x)
            && (0..CANVAS as i32).contains(&y)
            && stone[(y * CANVAS as i32 + x) as usize][3] == 255
    };

    for y in 0..CANVAS as i32 {
        for x in 0..CANVAS as i32 {
            if solid(x, y) {
                continue;
            }
            let touching =
                (-1..=1).any(|dy| (-1..=1).any(|dx| (dx != 0 || dy != 0) && solid(x + dx, y + dy)));
            if touching {
                ringed[(y * CANVAS as i32 + x) as usize] = RING;
            }
        }
    }

    ringed
}

/// In pixels.
fn top_of(stone: &[[u8; 4]]) -> f32 {
    let highest = (0..CANVAS)
        .find(|&y| (0..CANVAS).any(|x| stone[(y * CANVAS + x) as usize][3] == 255))
        .unwrap_or(0);
    foot().y - highest as f32
}

pub fn stone_at(tile: IVec2) -> Option<Standing> {
    let roll = rareicon_world::props::stone_at(tile)?;
    Some(Standing {
        tile,
        drawing: stone_drawing(roll),
        // Filled in from the atlas at spawn.
        top: 0.0,
    })
}

pub fn blocking_for(drawing: usize) -> Option<Blocking> {
    stone_half(stone_kind(drawing)).map(|half| Blocking { half })
}

fn stream_stones(
    mut commands: Commands,
    stones: Res<Stones>,
    mined: Res<crate::scenery::mine::Mined>,
    cracks: Res<crate::scenery::mine::Cracks>,
    mut spread: ResMut<Spread<Strewn>>,
    mut planning: ResMut<Pending<Scree>>,
    mut restream: MessageReader<Restream>,
    player: Query<&Transform, With<Player>>,
    pan: Res<crate::actor::camera::Pan>,
) {
    spread.forget_planned(&mut commands, &mut restream, &mut planning);
    let Some(centre) = viewed_from(&player, &pan) else {
        return;
    };

    let plan = |coord| move || Scree(stones_in(coord).collect());
    spread.around_planned(
        &mut commands,
        centre,
        &mut planning,
        plan,
        |commands, _, parent, scree| {
            let drawn = |stone: &mut Standing, row: i32| {
                let cell = stones.cells[stone.drawing];
                stone.top = cell.top;
                // Restored from the world's record, since the entity is new every
                // time the chunk streams back in -- see `mine::Cracks`.
                let blows = crate::scenery::spoils::blows_at(stone.tile, 0);
                let mut left = crate::actor::vitals::Health::new(blows);
                left.take(blows - cracks.left(stone.tile, 0));
                (
                    ChildOf(parent),
                    *stone,
                    left,
                    // Without this every companion, minion and bolt reads a
                    // boulder as something to fight.
                    crate::actor::vitals::Inanimate,
                    Sprite {
                        image: stones.atlas.clone(),
                        texture_atlas: Some(TextureAtlas {
                            layout: stones.layout.clone(),
                            index: cell.plain,
                        }),
                        color: stone.tint(),
                        ..default()
                    },
                    // At the foot, so the shadow below does not lift the stone.
                    anchor_at_foot(),
                    Transform::from_translation(stone_stands_at(stone.tile).extend(sort_z(row))),
                )
            };

            // Two batches so cobbles, the common case, carry no footprint for the
            // collision system to reject every frame.
            let mut loose = Vec::new();
            let mut solid = Vec::new();
            for (mut stone, row) in scree.0 {
                // Placement stays a pure function of the tile; only removal is
                // remembered. See `mine::Mined`.
                if mined.0.contains_key(&stone.tile) {
                    continue;
                }
                match blocking_for(stone.drawing) {
                    Some(blocking) => solid.push((drawn(&mut stone, row), blocking)),
                    None => loose.push(drawn(&mut stone, row)),
                }
            }

            commands.spawn_batch(loose);
            commands.spawn_batch(solid);
        },
    );
}

pub(crate) fn anchor_at_foot() -> Anchor {
    let at = foot() / CANVAS as f32;
    // Anchors run from -0.5 to 0.5 with y up, and the canvas runs down.
    Anchor(Vec2::new(at.x - 0.5, 0.5 - at.y))
}

/// A chunk's stones, worked out on a worker, as [`crate::scenery::flora::Bed`]
/// is.
pub struct Scree(Vec<(Standing, i32)>);

fn stones_in(coord: ChunkCoord) -> impl Iterator<Item = (Standing, i32)> {
    let origin = coord.origin_tile();
    (0..CHUNK_TILES as i32).flat_map(move |row| {
        (0..CHUNK_TILES as i32).filter_map(move |column| {
            stone_at(origin + IVec2::new(column, row)).map(|stone| (stone, row))
        })
    })
}

/// Lower rows in front, as the plants sort.
pub(crate) fn sort_z(row: i32) -> f32 {
    STONE_Z + (CHUNK_TILES as i32 - row) as f32 * STONE_SORT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::flora::plant_at;

    fn drawings() -> Vec<Vec<[u8; 4]>> {
        (0..DRAWINGS).map(draw).collect()
    }

    #[test]
    fn every_kind_of_stone_has_its_own_look() {
        for (node, _) in rareicon_world::props::STONE_NODES {
            assert!(
                LOOKS.iter().any(|(kind, ..)| *kind == node),
                "{node} is drawn as a plain stone"
            );
        }
        for (i, (_, _, one)) in LOOKS.iter().enumerate() {
            for (_, _, other) in &LOOKS[i + 1..] {
                assert_ne!(one, other, "two kinds of stone look alike");
            }
        }
    }

    #[test]
    fn every_stone_is_drawn_and_none_of_them_fills_its_canvas() {
        for (drawing, stone) in drawings().iter().enumerate() {
            let solid = stone.iter().filter(|p| p[3] == 255).count();
            assert!(solid > 20, "drawing {drawing} is {solid} pixels");
            assert!(
                solid < (CANVAS * CANVAS) as usize / 3,
                "drawing {drawing} fills its canvas"
            );
            // Touching the border means clipped.
            for i in 0..CANVAS as usize {
                let edges = [
                    stone[i],
                    stone[(CANVAS as usize - 1) * CANVAS as usize + i],
                    stone[i * CANVAS as usize],
                    stone[i * CANVAS as usize + CANVAS as usize - 1],
                ];
                for pixel in edges {
                    assert_ne!(pixel[3], 255, "drawing {drawing} runs off its canvas");
                }
            }
        }
    }

    #[test]
    fn a_stone_is_lit_on_the_side_the_light_is_on() {
        for (drawing, stone) in drawings().iter().enumerate() {
            let middle_of = |tone: [u8; 3]| {
                let mut sum = Vec2::ZERO;
                let mut count = 0.0;
                for y in 0..CANVAS {
                    for x in 0..CANVAS {
                        let pixel = stone[(y * CANVAS + x) as usize];
                        if pixel[3] == 255 && pixel[..3] == tone {
                            sum += Vec2::new(x as f32, y as f32);
                            count += 1.0;
                        }
                    }
                }
                (count > 0.0).then(|| sum / count)
            };

            let (Some(lit), Some(shade)) = (middle_of(LIT), middle_of(SHADE)) else {
                panic!("drawing {drawing} has no lit face or no shaded one");
            };
            let towards = (lit - shade).normalize_or_zero();
            assert!(
                towards.dot(LIGHT_ON_CANVAS) > 0.5,
                "drawing {drawing} is lit from {towards}, light is {LIGHT_ON_CANVAS}"
            );
        }
    }

    #[test]
    fn a_stone_throws_a_shadow_that_is_neither_a_hole_nor_a_smudge() {
        for (drawing, stone) in drawings().iter().enumerate() {
            let shadow: Vec<u8> = stone
                .iter()
                .map(|p| p[3])
                .filter(|&a| a > 0 && a < 255)
                .collect();
            assert!(!shadow.is_empty(), "drawing {drawing} throws no shadow");
            assert!(
                shadow.iter().any(|&a| a < SHADOW_ALPHA / 2),
                "drawing {drawing} has a shadow with a hard edge"
            );
            assert!(
                shadow.iter().all(|&a| a <= SHADOW_ALPHA),
                "drawing {drawing} has a shadow darker than asked for"
            );
        }
    }

    #[test]
    fn the_shadow_falls_away_from_the_light() {
        for (drawing, stone) in drawings().iter().enumerate() {
            let mut lit_side = 0;
            let mut dark_side = 0;
            for y in 0..CANVAS {
                for x in 0..CANVAS {
                    let pixel = stone[(y * CANVAS + x) as usize];
                    if pixel[3] == 0 || pixel[3] == 255 {
                        continue;
                    }
                    // Light points up and left: smaller x and y on the canvas.
                    let at = Vec2::new(x as f32, y as f32);
                    let from_middle = at - foot();
                    if from_middle.x - from_middle.y > 0.0 {
                        dark_side += 1;
                    } else {
                        lit_side += 1;
                    }
                }
            }
            assert!(
                dark_side > lit_side,
                "drawing {drawing} throws its shadow into the light"
            );
        }
    }

    #[test]
    fn the_ring_surrounds_the_stone_without_covering_it() {
        for drawing in 0..DRAWINGS {
            let stone = draw(drawing);
            let ringed = ring(&stone);
            for (index, pixel) in stone.iter().enumerate() {
                if pixel[3] == 255 {
                    assert_eq!(ringed[index], *pixel, "drawing {drawing} ate its own edge");
                }
            }
            assert!(
                ringed.iter().filter(|p| **p == RING).count() > 12,
                "drawing {drawing} is barely ringed"
            );
        }
    }

    #[test]
    fn a_stone_and_a_plant_never_share_a_tile() {
        let mut stones = 0;
        for y in -200..200 {
            for x in -200..200 {
                let tile = IVec2::new(x, y);
                if stone_at(tile).is_some() {
                    stones += 1;
                    assert!(plant_at(tile).is_none(), "a stone in a plant at {tile}");
                }
            }
        }
        assert!(stones > 0, "no stones in range");
    }

    #[test]
    fn every_size_of_stone_turns_up_and_the_big_ones_are_rare() {
        let mut counts = [0usize; KINDS.len()];
        for y in -300..300 {
            for x in -300..300 {
                if let Some(stone) = stone_at(IVec2::new(x, y)) {
                    let mut left = stone.drawing as u32;
                    for (index, kind) in KINDS.iter().enumerate() {
                        if left < kind.drawings {
                            counts[index] += 1;
                            break;
                        }
                        left -= kind.drawings;
                    }
                }
            }
        }

        for (index, count) in counts.iter().enumerate() {
            assert!(*count > 0, "no stones of kind {index} anywhere");
        }
        assert!(
            counts[0] > counts[1] && counts[1] > counts[2],
            "sizes come out {counts:?}, smallest first"
        );
    }

    #[test]
    fn only_the_big_stones_stand_in_the_way() {
        for drawing in 0..DRAWINGS {
            let kind = stone_kind(drawing as usize);
            assert_eq!(
                blocking_for(drawing as usize).is_some(),
                kind.blocks,
                "drawing {drawing} disagrees with its kind about blocking"
            );
        }
        for drawing in 0..DRAWINGS {
            if let Some(blocking) = blocking_for(drawing as usize) {
                let reach = stone_kind(drawing as usize).reach;
                assert!(
                    blocking.half.x < reach && blocking.half.y < reach * SQUASH,
                    "drawing {drawing} blocks more ground than it covers"
                );
            }
        }
    }

    #[test]
    fn stones_are_landmarks_rather_than_gravel() {
        let mut stones = 0;
        let mut total = 0;
        for y in -200..200 {
            for x in -200..200 {
                total += 1;
                stones += usize::from(stone_at(IVec2::new(x, y)).is_some());
            }
        }
        let share = stones as f32 / total as f32;
        assert!(
            (0.005..0.05).contains(&share),
            "stones are {share:.4} of the world"
        );
    }

    #[test]
    fn the_light_here_is_the_light_the_ground_is_cut_by() {
        assert_eq!(LIGHT, crate::world::tileset::LIGHT);
    }
}
