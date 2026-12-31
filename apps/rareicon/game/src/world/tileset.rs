//! Generates the grass and overlay tilesets from the palette, with no art on disk.
//!
//! A tile draws the boundaries between its four corners' tones, so patterns run across tiles. Grass
//! keeps a full three-tone tileset because two nested overlays that agree at the corners hide the
//! band between them.

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::world::chunk::TILE_SIZE;
use crate::world::terrain::{
    GRASS_TILE_COUNT, Layer, OVERLAY_TILES, PEBBLE_SHARE, PIT_SHARE, Tone, hash, layer, unit,
};

/// Blade length, as a fraction of a step. With [`SIDE_FRINGE`] and [`WANDER`] it must stay under a
/// half so a tile whose corners agree stays solid; lone strokes in open ground read as scratches.
const FRINGE: f32 = 0.50;

/// Roughens vertical and diagonal edges, which the vertical fringe only slides along. Weaker than
/// [`FRINGE`] so the strokes read as upright blades.
const SIDE_FRINGE: f32 = 0.28;

/// Coarse and smooth, so it bends the boundary rather than roughening it. Small, or it swallows the
/// strokes.
const WANDER: f32 = 0.10;

/// Four puts strokes at about four pixels; longer ones read as rain.
const BLADE_ROWS: u32 = 4;

const SIDE_COLUMNS: u32 = 4;

/// Keeps specks off the fringe strokes, or every speck sits on the end of a blade.
const SPECK_SEED: u32 = 0x1F35;

const RIM_SEED: u32 = 0x3A61;

/// Separate seeds, so pebbles, cracks and pits do not coincide.
const CRACK_SEED: u32 = 0x2C07;
const CRACK_GATE_SEED: u32 = 0x77A1;
const PEBBLE_SEED: u32 = 0x4D19;
const PEBBLE_GATE_SEED: u32 = 0x6EC3;
const PIT_SEED: u32 = 0x93B5;
const PIT_GATE_SEED: u32 = 0xB18D;

/// High, so grit and stones are found rather than seen.
const PIT_GATE: f32 = 0.54;
const PEBBLE_GATE: f32 = 0.70;

/// Distance from the contour, so the whole stroke width; about a pixel.
const CRACK_WIDTH: f32 = 0.035;

/// Gated to part of the earth; cracks everywhere read as crazed paint.
const CRACK_GATE: f32 = 0.66;

const PEBBLE_PIXELS: u32 = 2;

/// Must divide [`TILE_SIZE`], since it wraps on it.
const WANDER_LATTICE: u32 = 4;

pub fn build_grass(images: &mut Assets<Image>) -> Handle<Image> {
    let mut data = Vec::new();

    for index in 0..GRASS_TILE_COUNT {
        let Layer { corners, variant } = layer(index);
        let heights = corners.map(|tone| tone as u32 as f32);

        write_tile(&mut data, heights, variant, |point| {
            let rgb = nearest_tone(point.field).rgb();
            [rgb[0], rgb[1], rgb[2], 255]
        });
    }

    upload(images, data, GRASS_TILE_COUNT)
}

/// One tile of grass as the world lays it there, rows north first: what
/// [`build_grass`] stores at [`crate::world::terrain::tile_at`]'s index.
#[cfg_attr(not(test), allow(dead_code, reason = "read by a finder test"))]
pub(crate) fn grass_at(tile: IVec2) -> Vec<u8> {
    let Layer { corners, variant } =
        crate::world::terrain::layer(u32::from(crate::world::terrain::tile_at(tile)));
    let heights = corners.map(|tone| tone as u32 as f32);
    let mut data = Vec::with_capacity((TILE_SIZE * TILE_SIZE * 4) as usize);
    write_tile(&mut data, heights, variant, |point| {
        let rgb = nearest_tone(point.field).rgb();
        [rgb[0], rgb[1], rgb[2], 255]
    });
    data
}

/// In [`crate::world::terrain::overlay_layer`] order. The all-absent tile is never drawn.
pub fn build_overlay(images: &mut Assets<Image>, rgb: [u8; 3]) -> Handle<Image> {
    let mut data = Vec::new();

    for mask in 0..OVERLAY_TILES {
        // The mask doubles as the variant, so every overlay built on a mask shares its edge.
        let variant = mask;
        let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));

        write_tile(&mut data, heights, variant, |point| {
            // The grass's half-step threshold, so edges are cut alike.
            if point.field > 0.5 {
                [rgb[0], rgb[1], rgb[2], 255]
            } else {
                // Black, so filtering does not bleed colour into the alpha.
                [0, 0, 0, 0]
            }
        });
    }

    upload(images, data, OVERLAY_TILES)
}

/// The colours a paving slab is drawn in.
pub struct Slab {
    /// Its top.
    pub face: [u8; 3],
    /// Specks darker than the face.
    pub fleck: [u8; 3],
    /// The worn rim along its lower edge, and specks lighter than the face.
    pub lit: [u8; 3],
    /// Its side, showing below its lower edge: what gives it thickness.
    pub side: [u8; 3],
    /// What a slab is tinted toward where the ground has crept over it: the
    /// grass's green, and the earth's brown, for a road through each.
    pub overgrown: [[u8; 3]; GROUNDS as usize],
}

/// What a road runs over, which is what creeps back over its edges: grass, or
/// bare earth and sand.
pub const GROUNDS: u32 = 2;

/// How far a slab stands above the ground: sunk, or flush. Chosen by where on
/// the road the slab lies rather than by its design, so neighbours settle
/// alike.
pub const RISES: u32 = 2;

/// Opacity of the shadow a slab throws on the ground below it, by rise: only
/// enough to say it has a thickness.
const SLAB_SHADOW: [u8; RISES as usize] = [0, 28];

/// How far the grass has grown over a slab, from none to most. A road's edge
/// is swallowed by the field it runs through; its middle is kept clear by the
/// feet on it.
pub const OVERGROWTH: u32 = 3;

/// Share of a mossed pixel's colour that is moss.
const MOSSING: f32 = 0.55;

/// Versions of a slab. The first [`WHOLE_SLABS`] are whole; the rest are broken
/// one way or another.
pub const SLAB_LOOKS: u32 = 20;
pub const WHOLE_SLABS: u32 = 8;

/// Of the whole designs, the first this many are laid true: one size, square
/// in the middle of the tile, as the road was built. The rest have shifted and
/// settled, and belong toward its edges.
pub const TIDY_SLABS: u32 = 4;

/// Where a slab lies in its tile, in pixels, top-down and inclusive.
#[derive(Clone, Copy)]
struct Bounds {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

/// The smallest and largest a slab is, in pixels across and down. Each design
/// is its own size and sits a little off the middle of its tile, so slabs do
/// not line up in rows and columns the way a tiled grid would.
const SLAB_WIDE: (usize, usize) = (12, 14);
const SLAB_TALL: (usize, usize) = (11, 13);

fn bounds(look: u32) -> Bounds {
    if look < TIDY_SLABS {
        return Bounds {
            left: 1,
            right: 14,
            top: 1,
            bottom: 13,
        };
    }
    let roll = hash(IVec2::new(look as i32, 57));
    let wide = SLAB_WIDE.0 + (roll % (SLAB_WIDE.1 - SLAB_WIDE.0 + 1) as u32) as usize;
    let tall = SLAB_TALL.0 + ((roll >> 4) % (SLAB_TALL.1 - SLAB_TALL.0 + 1) as u32) as usize;
    // Room to either side, keeping at least a pixel of ground to the right and
    // below, where its neighbour's gap would otherwise close.
    let left = ((roll >> 8) % (TILE_SIZE as usize - wide) as u32) as usize;
    let top = ((roll >> 12) % (TILE_SIZE as usize - tall - 1) as u32) as usize + 1;
    Bounds {
        left,
        right: left + wide - 1,
        top,
        bottom: top + tall - 1,
    }
}

/// Share of a slab's face flecked darker, and lighter.
const SLAB_FLECKS: f32 = 0.07;
const SLAB_GLINTS: f32 = 0.05;

/// One slab per tile, so no stone is shared between two and every tile can be
/// broken its own way. What is broken off is left clear, and the ground under
/// the road shows through the gap.
pub fn build_slabs(images: &mut Assets<Image>, colours: Slab) -> Handle<Image> {
    let side = TILE_SIZE as usize;
    let tiles = GROUNDS * RISES * OVERGROWTH * SLAB_LOOKS;
    let mut data = Vec::with_capacity(side * side * 4 * tiles as usize);
    for ground in 0..GROUNDS {
        let creep = colours.overgrown[ground as usize];
        for rise in 0..RISES {
            for grown in 0..OVERGROWTH {
                for look in 0..SLAB_LOOKS {
                    let laid = slab_shape(look);
                    let mut there = laid;
                    overgrow(&mut there, bounds(look), look, grown);
                    let at = |column: usize, row: usize| {
                        row < side && column < side && there[row][column]
                    };
                    let under = |column: usize, row: usize| laid[row][column];
                    // Tinted where the ground has taken what was stone, and beside it.
                    let crept = |column: usize, row: usize| {
                        grown > 0
                            && (row.saturating_sub(1)..=row + 1).any(|r| {
                                (column.saturating_sub(1)..=column + 1)
                                    .any(|c| r < side && c < side && laid[r][c] && !there[r][c])
                            })
                    };
                    // A shade per slab, so a road of whole ones is not one colour.
                    let shift = (look % 3) as i16 * 5 - 5;
                    let tone =
                        |rgb: [u8; 3]| rgb.map(|c| (i16::from(c) + shift).clamp(0, 255) as u8);
                    for row in 0..side {
                        for column in 0..side {
                            if !at(column, row) {
                                // Its shadow, down and a little right of it, on
                                // ground that was never under it.
                                let cast = (1..=rise as usize).any(|up| {
                                    row >= up
                                        && (at(column, row - up)
                                            || (column > 0 && at(column - 1, row - up)))
                                });
                                let alpha = match cast && !under(column, row) {
                                    true => SLAB_SHADOW[rise as usize],
                                    false => 0,
                                };
                                data.extend_from_slice(&[0, 0, 0, alpha]);
                                continue;
                            }
                            let speck = unit(hash(
                                IVec2::new(column as i32, row as i32)
                                    + IVec2::new(look as i32, grown as i32) * 31,
                            ));
                            // How far down to the slab's edge. Whatever edge faces
                            // down shows the slab's side, as deep as it stands
                            // proud, and the rim above it has worn light. A sunk
                            // slab shows no side, and the ground's lip shades its
                            // top instead.
                            let edge = (1..=RISES as usize + 1)
                                .find(|down| !at(column, row + down))
                                .unwrap_or(usize::MAX);
                            let rgb = if edge <= rise as usize {
                                colours.side
                            } else if edge == rise as usize + 1 {
                                tone(colours.lit)
                            } else if rise == 0 && (row == 0 || !at(column, row - 1)) {
                                colours.side
                            } else if speck < SLAB_FLECKS {
                                tone(colours.fleck)
                            } else if speck < SLAB_FLECKS + SLAB_GLINTS {
                                tone(colours.lit)
                            } else {
                                tone(colours.face)
                            };
                            let rgb = match crept(column, row) {
                                true => std::array::from_fn(|i| {
                                    lerp(f32::from(rgb[i]), f32::from(creep[i]), MOSSING) as u8
                                }),
                                false => rgb,
                            };
                            data.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                        }
                    }
                }
            }
        }
    }
    upload(images, data, tiles)
}

/// Blades of grass grown over a slab's edges: long up over its bottom, where
/// the ground meets it, shorter down over its top and in from its sides. Every
/// other column or so, so they read as blades rather than a bite out of it.
fn overgrow(there: &mut [[bool; 16]; 16], b: Bounds, look: u32, grown: u32) {
    if grown == 0 {
        return;
    }
    let reach = grown as usize * 2;
    let blade = |along: usize, salt: i32| {
        let roll = hash(IVec2::new(
            along as i32 + look as i32 * 16,
            salt + grown as i32 * 7,
        ));
        match roll % 3 {
            0 => 0,
            _ => 1 + (roll >> 4) as usize % reach,
        }
    };
    for (row, line) in there.iter_mut().enumerate() {
        for (column, pixel) in line.iter_mut().enumerate() {
            let grass = b.bottom + 1 - row.min(b.bottom + 1) <= blade(column, 1)
                || row + 1 - b.top.min(row + 1) <= blade(column, 2) / 2
                || column + 1 - b.left.min(column + 1) <= blade(row, 3) / 2
                || b.right + 1 - column.min(b.right + 1) <= blade(row, 4) / 2;
            if grass {
                *pixel = false;
            }
        }
    }
}

/// Which pixels of a tile the slab covers, `[row][column]`.
fn slab_shape(look: u32) -> [[bool; 16]; 16] {
    let b = bounds(look);
    let mut there = [[false; 16]; 16];
    for (row, line) in there.iter_mut().enumerate() {
        for (column, pixel) in line.iter_mut().enumerate() {
            let inside = (b.left..=b.right).contains(&column) && (b.top..=b.bottom).contains(&row);
            let corner =
                (column == b.left || column == b.right) && (row == b.top || row == b.bottom);
            *pixel = inside && !corner;
        }
    }
    if look < WHOLE_SLABS {
        return there;
    }

    let roll = hash(IVec2::new(look as i32, 91));
    let pick = |bits: u32, of: u32| (roll >> bits) % of;
    match (look - WHOLE_SLABS) % 5 {
        0 => crack(&mut there, b, roll, 1),
        1 => chip(&mut there, b, pick(8, 4), 4 + pick(10, 4) as usize, roll),
        2 => {
            crack(&mut there, b, roll, 1);
            chip(&mut there, b, pick(8, 4), 3 + pick(10, 3) as usize, roll);
        }
        3 => crack(&mut there, b, roll, 2),
        _ => rubble(&mut there, b, roll),
    }
    there
}

/// A crack from the top of the slab to the bottom, wandering a pixel either way
/// each row, `width` pixels wide.
fn crack(there: &mut [[bool; 16]; 16], b: Bounds, roll: u32, width: usize) {
    let mut column = b.left + 3 + (roll % 8) as usize;
    for (row, line) in there.iter_mut().enumerate().take(b.bottom + 1).skip(b.top) {
        let step = hash(IVec2::new(row as i32, roll as i32)) % 3;
        column = (column + step as usize)
            .saturating_sub(1)
            .clamp(b.left + 2, b.right - 2);
        for pixel in &mut line[column..column + width] {
            *pixel = false;
        }
    }
}

/// A corner broken off along a ragged line `reach` pixels in.
fn chip(there: &mut [[bool; 16]; 16], b: Bounds, corner: u32, reach: usize, roll: u32) {
    for (row, line) in there.iter_mut().enumerate().take(b.bottom + 1).skip(b.top) {
        for (column, pixel) in line.iter_mut().enumerate().take(b.right + 1).skip(b.left) {
            let across = match corner.is_multiple_of(2) {
                true => column - b.left,
                false => b.right - column,
            };
            let down = match corner / 2 == 0 {
                true => row - b.top,
                false => b.bottom - row,
            };
            let ragged = (hash(IVec2::new(row as i32 + column as i32, roll as i32)) % 2) as usize;
            if across + down + ragged < reach {
                *pixel = false;
            }
        }
    }
}

/// All that is left of a slab: two or three pieces of it.
fn rubble(there: &mut [[bool; 16]; 16], b: Bounds, roll: u32) {
    let pieces: Vec<(usize, usize, usize)> = (0..2 + roll % 2)
        .map(|piece| {
            let at = hash(IVec2::new(roll as i32, piece as i32));
            (
                b.left + 2 + (at % 8) as usize,
                b.top + 2 + ((at >> 4) % 7) as usize,
                2 + ((at >> 8) % 2) as usize,
            )
        })
        .collect();
    for (row, line) in there.iter_mut().enumerate() {
        for (column, pixel) in line.iter_mut().enumerate() {
            *pixel = *pixel
                && pieces.iter().any(|(x, y, half)| {
                    let (dx, dy) = (column.abs_diff(*x), row.abs_diff(*y));
                    dx <= *half && dy <= *half && dx + dy < half * 2
                });
        }
    }
}

/// The side is read from the full field, so the band's outer edge is the material's own; the
/// distance from the smooth one, since the fringe would speckle the inside.
fn in_band(point: Point, variant: u32, side: Side, lip: f32) -> bool {
    let lip = lip * lip_scale(point, variant, side);
    (point.field > 0.5) == (side == Side::Inside) && (point.smooth - 0.5).abs() < lip
}

/// Drawn from the blade field, so specks are short strokes like the grass.
fn speck(point: Point, variant: u32, reach: f32, density: f32, side: Side) -> Option<Tip> {
    if (point.field > 0.5) != (side == Side::Inside) {
        return None;
    }
    let distance = (point.smooth - 0.5).abs();
    if distance >= reach {
        return None;
    }

    // Thinning with distance and clumping on the wander field keep the scatter from reading as a
    // second border or a dotted line.
    let clump = wander(point.column, point.row, variant ^ SPECK_SEED);
    let share = density * (1.0 - distance / reach) * clump;
    let standing = |row: u32| blade(point.column, row, variant ^ SPECK_SEED) > 1.0 - share;
    if !standing(point.row) {
        return None;
    }

    // A lit top pixel makes a stroke read as a standing blade rather than a smudge. Rows run
    // top-down, and row 0 has nothing above it in this tile, so it is lit.
    Some(if point.row == 0 || !standing(point.row - 1) {
        Tip::Lit
    } else {
        Tip::Shaded
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tip {
    Lit,
    Shaded,
}

#[derive(Clone, Copy)]
pub struct Verge {
    pub shadow: [u8; 3],
    pub shadow_lip: f32,
    pub moss: [u8; 3],
    pub moss_lip: f32,
    pub worn: [u8; 3],
    pub worn_tip: [u8; 3],
    pub tuft: [u8; 3],
    pub tuft_tip: [u8; 3],
    pub reach: f32,
    pub density: f32,
}

/// Shadow, moss and both scatters share one tileset to save draw calls. Match order sets
/// precedence: tufts over shadow, worn earth over moss.
pub fn build_verge(images: &mut Assets<Image>, verge: Verge) -> Handle<Image> {
    let mut data = Vec::new();

    for mask in 0..OVERLAY_TILES {
        // The earth's own variant, so everything lines up with its edge.
        let variant = mask;
        let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));

        write_tile(&mut data, heights, variant, |point| {
            let Verge { reach, density, .. } = verge;

            if point.field > 0.5 {
                match speck(point, variant, reach, density, Side::Inside) {
                    Some(Tip::Lit) => opaque(verge.tuft_tip),
                    Some(Tip::Shaded) => opaque(verge.tuft),
                    None if in_band(point, variant, Side::Inside, verge.shadow_lip) => {
                        opaque(verge.shadow)
                    }
                    None => [0, 0, 0, 0],
                }
            } else {
                match speck(point, variant, reach, density, Side::Outside) {
                    Some(Tip::Lit) => opaque(verge.worn_tip),
                    Some(Tip::Shaded) => opaque(verge.worn),
                    None if in_band(point, variant, Side::Outside, verge.moss_lip) => {
                        opaque(verge.moss)
                    }
                    None => [0, 0, 0, 0],
                }
            }
        });
    }

    upload(images, data, OVERLAY_TILES)
}

/// A pale line just inside each edge and a dark one outside, so the three earth shades read as
/// steps rather than flat bands. Thin, or they read as outlines.
pub fn build_relief(
    images: &mut Assets<Image>,
    highlight: [u8; 3],
    shadow: [u8; 3],
    lip: f32,
) -> Handle<Image> {
    let mut data = Vec::new();

    for mask in 0..OVERLAY_TILES {
        let variant = mask;
        let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));

        write_tile(&mut data, heights, variant, |point| {
            if (point.smooth - 0.5).abs() >= lip {
                return [0, 0, 0, 0];
            }
            if point.field > 0.5 {
                opaque(highlight)
            } else {
                opaque(shadow)
            }
        });
    }

    upload(images, data, OVERLAY_TILES)
}

/// Up and to the left, matching the flowers and the player. Baked into tilesets at startup, so it
/// is not a resource.
pub const LIGHT: Vec2 = Vec2::new(-0.55, 0.835);

/// Rim left on the side facing away from the light; with none, one edge reads as two separate lips.
const RIM_AMBIENT: f32 = 0.34;

/// Higher for growth: at [`RIM_AMBIENT`] moss vanishes from lit edges.
const GROWTH_AMBIENT: f32 = 0.60;

/// Share of the rim's thickness varied along the edge, so it does not read as a pen stroke.
const RIM_VARIATION: f32 = 0.30;

/// Fraction of the nominal rim thickness, from which way the edge faces the light and a coarse
/// field along it.
fn lip_scale(point: Point, variant: u32, side: Side) -> f32 {
    // The edge normal points downhill, out of the material; a flat field has no edge.
    let facing = match (-point.slope).try_normalize() {
        Some(normal) => normal.dot(LIGHT).max(0.0),
        None => 0.0,
    };
    // Shadow is thickest facing the light, growth in the shade opposite.
    let weight = match side {
        Side::Inside => facing,
        Side::Outside => 1.0 - facing,
    };
    let ambient = match side {
        Side::Inside => RIM_AMBIENT,
        Side::Outside => GROWTH_AMBIENT,
    };
    let lit = ambient + (1.0 - ambient) * weight;

    let varied = 1.0 - RIM_VARIATION
        + 2.0 * RIM_VARIATION * wander(point.column, point.row, variant ^ RIM_SEED);
    lit * varied
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Inside,
    Outside,
}

/// One tileset for every kind, to save draw calls.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Detail {
    Crack,
    Pebble,
    PebbleShadow,
    Pit,
}

/// `variants` versions per mask, so tiles inside a patch do not repeat. Clipped with the mask as
/// the variant, so the edge matches the earth's to the pixel; a per-variant fringe would spill onto
/// grass.
pub fn build_detail(
    images: &mut Assets<Image>,
    colours: DetailColours,
    variants: u32,
) -> Handle<Image> {
    let mut data = Vec::new();

    for mask in 0..OVERLAY_TILES {
        // Twice: a wet set without cracks, since ground cracks as it dries.
        for variant in 0..variants * 2 {
            let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));

            write_tile(&mut data, heights, mask, |point| {
                // Clipped on the full field, exactly where the earth stops.
                if point.field <= 0.5 {
                    return [0, 0, 0, 0];
                }

                let wet = variant >= variants;
                // Drenched rather than fully damp-coloured, or the stones vanish.
                let damp = |tone| drench(tone, colours.damp);
                match detail(point.column, point.row, variant) {
                    Some(Detail::Crack) if wet => [0, 0, 0, 0],
                    Some(Detail::Crack) => opaque(colours.crack),
                    Some(Detail::Pebble) if wet => opaque(damp(colours.pebble)),
                    Some(Detail::Pebble) => opaque(colours.pebble),
                    Some(Detail::PebbleShadow) if wet => opaque(damp(colours.pebble_shadow)),
                    Some(Detail::PebbleShadow) => opaque(colours.pebble_shadow),
                    Some(Detail::Pit) if wet => opaque(damp(colours.pit)),
                    Some(Detail::Pit) => opaque(colours.pit),
                    None => [0, 0, 0, 0],
                }
            });
        }
    }

    upload(images, data, OVERLAY_TILES * variants * 2)
}

#[derive(Clone, Copy)]
pub struct DetailColours {
    pub crack: [u8; 3],
    pub pebble: [u8; 3],
    pub pebble_shadow: [u8; 3],
    pub pit: [u8; 3],
    /// The wet versions are drawn towards this, so grit on a shore does not read as dry sand.
    pub damp: [u8; 3],
}

/// Far enough to belong to the wet strip, near enough to stay a pebble.
const DRENCH: f32 = 0.72;

fn drench(tone: [u8; 3], damp: [u8; 3]) -> [u8; 3] {
    [0, 1, 2].map(|channel| {
        let dry = tone[channel] as f32;
        (dry + (damp[channel] as f32 - dry) * DRENCH).round() as u8
    })
}

/// A pebble wins over a crack, and its shadow depends on it. Every field wraps on the tile.
fn detail(column: u32, row: u32, variant: u32) -> Option<Detail> {
    if pebble(column, row, variant) {
        return Some(Detail::Pebble);
    }
    // Below and right of a stone: its one pixel of relief.
    if column > 0 && row > 0 && pebble(column - 1, row - 1, variant) {
        return Some(Detail::PebbleShadow);
    }

    let gate = wander(column, row, variant ^ CRACK_GATE_SEED);
    let contour = wander(column, row, variant ^ CRACK_SEED);
    if gate > CRACK_GATE && (contour - 0.5).abs() < CRACK_WIDTH {
        return Some(Detail::Crack);
    }

    // Gated as the cracks are: even grit reads as gravel.
    let pitted = wander(column, row, variant ^ PIT_GATE_SEED) > PIT_GATE;
    (pitted
        && noise(
            column as i32,
            row as i32,
            TILE_SIZE,
            TILE_SIZE,
            variant ^ PIT_SEED,
        ) > 1.0 - PIT_SHARE)
        .then_some(Detail::Pit)
}

/// Gated by a coarse field; spread evenly, stones read as polka dots.
fn pebble(column: u32, row: u32, variant: u32) -> bool {
    if wander(column, row, variant ^ PEBBLE_GATE_SEED) < PEBBLE_GATE {
        return false;
    }
    let cells = TILE_SIZE / PEBBLE_PIXELS;
    noise(
        (column / PEBBLE_PIXELS) as i32,
        (row / PEBBLE_PIXELS) as i32,
        cells,
        cells,
        variant ^ PEBBLE_SEED,
    ) > 1.0 - PEBBLE_SHARE
}

fn opaque(rgb: [u8; 3]) -> [u8; 4] {
    [rgb[0], rgb[1], rgb[2], 255]
}

#[derive(Clone, Copy, Debug)]
struct Point {
    column: u32,
    row: u32,
    /// Includes the fringes; every boundary is cut on this.
    field: f32,
    /// Without the fringes; used for distance from a boundary.
    smooth: f32,
    /// Which way the smooth field climbs, per tile, x right and y up; gives an edge's facing for
    /// lighting.
    slope: Vec2,
}

/// One pixel of a tile, on the fields every tileset cuts its edges from.
fn point_at(corners: [f32; 4], variant: u32, column: u32, row: u32) -> Point {
    // Image rows run top-down; corners are named from the bottom.
    let u = (column as f32 + 0.5) / TILE_SIZE as f32;
    let v = 1.0 - (row as f32 + 0.5) / TILE_SIZE as f32;

    let smooth = bilinear(corners, u, v) + WANDER * (wander(column, row, variant) - 0.5);
    let field = smooth
        + FRINGE * (blade(column, row, variant) - 0.5)
        + SIDE_FRINGE * (side(column, row, variant) - 0.5);

    Point {
        column,
        row,
        field,
        smooth,
        // Only the bilinear's slope: the fringes change too fast to say which way an edge
        // faces.
        slope: gradient(corners, u, v),
    }
}

/// Where an overlay's edge falls, for anything that has to know without reading the texture back.
/// Shares [`point_at`] with the tileset itself, so the answer cannot drift from what is drawn.
///
/// Without the fringes [`build_overlay`] cuts on: those are blades, for an edge made of something
/// standing up, and a waterline cut on them grows them -- a rank of chevrons along the shore, which
/// is what a pond cut as though it were grass looked like.
pub fn overlay_covers_smoothly(corners: [f32; 4], variant: u32, column: u32, row: u32) -> bool {
    point_at(corners, variant, column, row).smooth > 0.5
}

/// The perturbations are shared by every tileset, so overlay edges match the grass.
fn write_tile(
    data: &mut Vec<u8>,
    corners: [f32; 4],
    variant: u32,
    colour: impl Fn(Point) -> [u8; 4],
) {
    for row in 0..TILE_SIZE {
        for column in 0..TILE_SIZE {
            data.extend_from_slice(&colour(point_at(corners, variant, column, row)));
        }
    }
}

pub(crate) fn upload(images: &mut Assets<Image>, data: Vec<u8>, tiles: u32) -> Handle<Image> {
    let image = Image::new(
        Extent3d {
            width: TILE_SIZE,
            height: TILE_SIZE * tiles,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        // Read only by the isometric ground, which lays every layer into one
        // texture a chunk. Never drawn itself, so never sent to the GPU: a stack
        // of square tiles a multiple of six deep is a cube array to WebGL2.
        RenderAssetUsages::MAIN_WORLD,
    );
    images.add(image)
}

/// In tones: 0 dark, 1 mid, 2 light, so one tile can hold two boundaries. Linear, not smoothed:
/// smoothing would blob every grid corner and zero the [`gradient`] there.
fn bilinear(corners: [f32; 4], u: f32, v: f32) -> f32 {
    let at = |index: usize| corners[index];
    let bottom = lerp(at(Corner::BOTTOM_LEFT), at(Corner::BOTTOM_RIGHT), u);
    let top = lerp(at(Corner::TOP_LEFT), at(Corner::TOP_RIGHT), u);
    lerp(bottom, top, v)
}

/// Per tile, x right and y up.
fn gradient(corners: [f32; 4], u: f32, v: f32) -> Vec2 {
    let at = |index: usize| corners[index];
    let across = lerp(
        at(Corner::BOTTOM_RIGHT) - at(Corner::BOTTOM_LEFT),
        at(Corner::TOP_RIGHT) - at(Corner::TOP_LEFT),
        v,
    );
    let up = lerp(
        at(Corner::TOP_LEFT) - at(Corner::BOTTOM_LEFT),
        at(Corner::TOP_RIGHT) - at(Corner::BOTTOM_RIGHT),
        u,
    );
    Vec2::new(across, up)
}

/// Rounds, so a tile whose corners agree stays solid.
fn nearest_tone(field: f32) -> Tone {
    match field.round() as i32 {
        n if n <= 0 => Tone::Dark,
        1 => Tone::Mid,
        _ => Tone::Light,
    }
}

/// Index of each corner in a tile's corner array, counted from the bottom left.
pub struct Corner;

impl Corner {
    pub const BOTTOM_LEFT: usize = 0;
    pub const BOTTOM_RIGHT: usize = 1;
    pub const TOP_LEFT: usize = 2;
    pub const TOP_RIGHT: usize = 3;
}

/// Independent per column so strokes stay one pixel wide; wraps on the tile.
fn blade(column: u32, row: u32, variant: u32) -> f32 {
    let scale = TILE_SIZE / BLADE_ROWS;
    let position = row as f32 / scale as f32;
    let cell = position.floor();
    let t = position - cell;
    let t = t * t * (3.0 - 2.0 * t);

    // Columns wrap on pixels, rows on lattice cells.
    let cell = cell as i32;
    lerp(
        noise(column as i32, cell, TILE_SIZE, BLADE_ROWS, variant),
        noise(column as i32, cell + 1, TILE_SIZE, BLADE_ROWS, variant),
        t,
    )
}

/// [`blade`] on its side: one-pixel notches that bite into vertical edges.
fn side(column: u32, row: u32, variant: u32) -> f32 {
    let scale = TILE_SIZE / SIDE_COLUMNS;
    let position = column as f32 / scale as f32;
    let cell = position.floor();
    let t = position - cell;
    let t = t * t * (3.0 - 2.0 * t);

    // Periods swapped from `blade`.
    let cell = cell as i32;
    let seed = variant ^ 0xA3;
    lerp(
        noise(cell, row as i32, SIDE_COLUMNS, TILE_SIZE, seed),
        noise(cell + 1, row as i32, SIDE_COLUMNS, TILE_SIZE, seed),
        t,
    )
}

/// A coarser two-dimensional wobble, smooth in both directions and wrapping.
fn wander(column: u32, row: u32, variant: u32) -> f32 {
    let scale = TILE_SIZE / WANDER_LATTICE;
    let p = Vec2::new(column as f32, row as f32) / scale as f32;
    let cell = p.floor();
    let frac = p - cell;
    let w = frac * frac * (Vec2::splat(3.0) - 2.0 * frac);

    let c = cell.as_ivec2();
    let corner = |dx: i32, dy: i32| {
        noise(
            c.x + dx,
            c.y + dy,
            WANDER_LATTICE,
            WANDER_LATTICE,
            variant ^ 0x5B,
        )
    };
    let bottom = lerp(corner(0, 0), corner(1, 0), w.x);
    let top = lerp(corner(0, 1), corner(1, 1), w.x);
    lerp(bottom, top, w.y)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A lattice value in `0.0..=1.0`, wrapped per axis. Separate periods because callers index pixels
/// on one axis and cells on the other; the wrong one leaves a seam.
fn noise(x: i32, y: i32, period_x: u32, period_y: u32, variant: u32) -> f32 {
    let wrap_x = x.rem_euclid(period_x as i32) as u32;
    let wrap_y = y.rem_euclid(period_y as i32) as u32;

    let mut h = wrap_x.wrapping_mul(0x9E37_79B9)
        ^ wrap_y.wrapping_mul(0x85EB_CA6B)
        ^ variant.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2545_F491);
    h ^= h >> 13;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::{GRASS_TILE_COUNT, Tone};

    /// Writes the grass as the world lays it out, `ISO_HALF` tiles either side
    /// of `ISO_AT`, to `dist/iso/ground.png`, north up: what the isometric
    /// prototype lays over its ground.
    #[test]
    #[ignore = "a finder, not a test"]
    fn the_ground() {
        let at = std::env::var("ISO_AT")
            .ok()
            .and_then(|v| {
                let (x, y) = v.split_once(',')?;
                Some(IVec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
            })
            .unwrap_or(IVec2::new(-41, 14));
        let half: i32 = std::env::var("ISO_HALF")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(40);
        let side = (2 * half) as usize * TILE_SIZE as usize;
        let mut sheet = vec![0u8; side * side * 4];
        for ty in 0..2 * half {
            for tx in 0..2 * half {
                let tile = at + IVec2::new(tx - half, ty - half);
                let pixels = grass_at(tile);
                let (ox, oy) = (
                    tx as usize * TILE_SIZE as usize,
                    (2 * half - 1 - ty) as usize * TILE_SIZE as usize,
                );
                for row in 0..TILE_SIZE as usize {
                    let from = row * TILE_SIZE as usize * 4;
                    let into = ((oy + row) * side + ox) * 4;
                    sheet[into..into + TILE_SIZE as usize * 4]
                        .copy_from_slice(&pixels[from..from + TILE_SIZE as usize * 4]);
                }
            }
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dist/iso");
        std::fs::create_dir_all(path).expect("somewhere to write");
        image::save_buffer(
            format!("{path}/ground.png"),
            &sheet,
            side as u32,
            side as u32,
            image::ExtendedColorType::Rgba8,
        )
        .expect("the ground written");
    }

    /// A slab never reaches its tile's right or bottom edge, so two side by
    /// side always have ground between them however each is placed.
    #[test]
    fn slabs_keep_apart_from_their_neighbours() {
        let last = TILE_SIZE as usize - 1;
        for look in 0..SLAB_LOOKS {
            let there = slab_shape(look);
            assert!(
                (0..=last).all(|row| !there[row][last])
                    && (0..=last).all(|column| !there[last][column]),
                "slab {look} runs into the next tile"
            );
            assert!(
                there.iter().flatten().any(|pixel| *pixel),
                "slab {look} is empty"
            );
        }
    }

    fn tile(corners: [Tone; 4], variant: u32) -> Vec<[u8; 3]> {
        let heights = corners.map(|tone| tone as u32 as f32);
        let mut pixels = Vec::new();
        for row in 0..TILE_SIZE {
            for column in 0..TILE_SIZE {
                let u = (column as f32 + 0.5) / TILE_SIZE as f32;
                let v = 1.0 - (row as f32 + 0.5) / TILE_SIZE as f32;
                let field = bilinear(heights, u, v)
                    + FRINGE * (blade(column, row, variant) - 0.5)
                    + SIDE_FRINGE * (side(column, row, variant) - 0.5)
                    + WANDER * (wander(column, row, variant) - 0.5);
                pixels.push(nearest_tone(field).rgb());
            }
        }
        pixels
    }

    fn share(corners: [Tone; 4], variant: u32, tone: Tone) -> f32 {
        let pixels = tile(corners, variant);
        let matching = pixels.iter().filter(|p| **p == tone.rgb()).count();
        matching as f32 / pixels.len() as f32
    }

    #[test]
    fn a_tile_whose_corners_agree_is_one_solid_colour() {
        for variant in 0..VARIANTS {
            for tone in [Tone::Dark, Tone::Mid, Tone::Light] {
                assert_eq!(
                    share([tone; 4], variant, tone),
                    1.0,
                    "{tone:?} is not solid"
                );
            }
        }
    }

    #[test]
    fn a_tile_leans_the_way_its_corners_do() {
        let corners = [Tone::Light, Tone::Mid, Tone::Light, Tone::Mid];
        let half = share(corners, 0, Tone::Light);
        assert!(
            (0.25..0.75).contains(&half),
            "half-and-half tile is {half:.3}"
        );
    }

    #[test]
    fn a_tile_can_draw_all_three_greens() {
        let corners = [Tone::Dark, Tone::Dark, Tone::Light, Tone::Light];
        for tone in [Tone::Dark, Tone::Mid, Tone::Light] {
            let share = share(corners, 0, tone);
            assert!(share > 0.05, "{tone:?} is only {share:.3} of the tile");
        }
    }

    #[test]
    fn a_tiles_pattern_meets_itself_at_its_edges() {
        let size = TILE_SIZE;
        for variant in 0..VARIANTS {
            for i in 0..size {
                assert!(
                    (blade(i, size, variant) - blade(i, 0, variant)).abs() < 1e-6,
                    "blade row seam at {i}"
                );
                assert!(
                    (wander(i, size, variant) - wander(i, 0, variant)).abs() < 1e-6,
                    "wander row seam at {i}"
                );
                assert!(
                    (wander(size, i, variant) - wander(0, i, variant)).abs() < 1e-6,
                    "wander column seam at {i}"
                );
                assert!(
                    (side(size, i, variant) - side(0, i, variant)).abs() < 1e-6,
                    "side column seam at {i}"
                );
                assert!(
                    (side(i, size, variant) - side(i, 0, variant)).abs() < 1e-6,
                    "side row seam at {i}"
                );
            }
        }
    }

    /// The full and smooth fields of one overlay tile, row-major.
    fn overlay_field(mask: u32) -> Vec<(f32, f32)> {
        let variant = mask;
        let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));
        let mut field = Vec::new();
        for row in 0..TILE_SIZE {
            for column in 0..TILE_SIZE {
                let u = (column as f32 + 0.5) / TILE_SIZE as f32;
                let v = 1.0 - (row as f32 + 0.5) / TILE_SIZE as f32;
                let smooth =
                    bilinear(heights, u, v) + WANDER * (wander(column, row, variant) - 0.5);
                field.push((
                    smooth
                        + FRINGE * (blade(column, row, variant) - 0.5)
                        + SIDE_FRINGE * (side(column, row, variant) - 0.5),
                    smooth,
                ));
            }
        }
        field
    }

    fn overlay_tile(mask: u32) -> Vec<[u8; 4]> {
        let rgb = [1, 2, 3];
        overlay_field(mask)
            .into_iter()
            .map(|(field, _)| {
                if field > 0.5 {
                    [rgb[0], rgb[1], rgb[2], 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect()
    }

    fn edge_tile(mask: u32, lip: f32) -> Vec<[u8; 4]> {
        let rgb = [4, 5, 6];
        overlay_field(mask)
            .into_iter()
            .map(|(field, smooth)| {
                if field > 0.5 && smooth < 0.5 + lip {
                    [rgb[0], rgb[1], rgb[2], 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect()
    }

    fn speck_tile(mask: u32, side: Side, reach: f32, density: f32) -> Vec<[u8; 4]> {
        let rgb = [7, 8, 9];
        overlay_field(mask)
            .into_iter()
            .enumerate()
            .map(|(index, (field, smooth))| {
                let column = index as u32 % TILE_SIZE;
                let row = index as u32 / TILE_SIZE;
                let distance = (smooth - 0.5).abs();
                let clump = wander(column, row, mask ^ SPECK_SEED);
                let share = density * (1.0 - distance / reach) * clump;
                if (field > 0.5) == (side == Side::Inside)
                    && distance < reach
                    && blade(column, row, mask ^ SPECK_SEED) > 1.0 - share
                {
                    [rgb[0], rgb[1], rgb[2], 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect()
    }

    fn relief_tile(mask: u32, lip: f32) -> Vec<[u8; 4]> {
        let (highlight, shadow) = ([1, 1, 1], [2, 2, 2]);
        overlay_field(mask)
            .into_iter()
            .map(|(field, smooth)| {
                if (smooth - 0.5).abs() >= lip {
                    [0, 0, 0, 0]
                } else if field > 0.5 {
                    opaque(highlight)
                } else {
                    opaque(shadow)
                }
            })
            .collect()
    }

    #[test]
    fn a_relief_step_has_a_lit_side_and_a_dark_one() {
        for mask in 1..OVERLAY_TILES - 1 {
            let tile = relief_tile(mask, DIRT_RELIEF_LIP);
            assert!(tile.contains(&[1, 1, 1, 255]), "mask {mask} unlit");
            assert!(tile.contains(&[2, 2, 2, 255]), "mask {mask} unshaded");
        }
    }

    #[test]
    fn a_relief_step_stays_at_the_edge_it_belongs_to() {
        for mask in 1..OVERLAY_TILES - 1 {
            let field = overlay_field(mask);
            for (index, pixel) in relief_tile(mask, DIRT_RELIEF_LIP).iter().enumerate() {
                if pixel[3] == 255 {
                    assert!(
                        (field[index].1 - 0.5).abs() < DIRT_RELIEF_LIP,
                        "mask {mask} steps away from its edge"
                    );
                }
            }
        }
        for mask in [0b0000, 0b1111] {
            assert!(relief_tile(mask, DIRT_RELIEF_LIP).iter().all(|p| p[3] == 0));
        }
    }

    #[test]
    fn detail_only_lands_on_the_earth() {
        for mask in 1..OVERLAY_TILES - 1 {
            let covered = overlay_tile(mask);
            for (index, (field, _)) in overlay_field(mask).into_iter().enumerate() {
                let column = index as u32 % TILE_SIZE;
                let row = index as u32 / TILE_SIZE;
                if field <= 0.5 {
                    assert_eq!(covered[index][3], 0, "the earth's own edge moved");
                } else if detail(column, row, 0).is_some() {
                    assert_eq!(covered[index][3], 255, "mask {mask} details the grass");
                }
            }
        }
    }

    #[test]
    fn a_stone_is_the_only_thing_that_casts_its_shadow() {
        for variant in 0..DETAIL_VARIANTS {
            for row in 0..TILE_SIZE {
                for column in 0..TILE_SIZE {
                    if detail(column, row, variant) == Some(Detail::PebbleShadow) {
                        assert!(
                            column > 0 && row > 0 && pebble(column - 1, row - 1, variant),
                            "a shadow with no stone at {column},{row}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_detail_is_strewn_rather_than_covering() {
        let mut drawn = 0;
        let mut total = 0;
        for variant in 0..DETAIL_VARIANTS {
            for row in 0..TILE_SIZE {
                for column in 0..TILE_SIZE {
                    total += 1;
                    drawn += usize::from(detail(column, row, variant).is_some());
                }
            }
        }
        let share = drawn as f32 / total as f32;
        assert!(
            (0.02..0.20).contains(&share),
            "detail covers {share:.3} of the earth"
        );
    }

    #[test]
    fn two_versions_of_a_detail_tile_are_not_the_same_tile() {
        for variant in 1..DETAIL_VARIANTS {
            let mut same = true;
            for row in 0..TILE_SIZE {
                for column in 0..TILE_SIZE {
                    same &= detail(column, row, 0) == detail(column, row, variant);
                }
            }
            assert!(!same, "version {variant} repeats version 0");
        }
    }

    #[test]
    fn a_speck_falls_on_the_side_it_was_asked_for() {
        for mask in 1..OVERLAY_TILES - 1 {
            let covered = overlay_tile(mask);
            for (index, pixel) in speck_tile(mask, Side::Inside, SCATTER_REACH, SCATTER_DENSITY)
                .iter()
                .enumerate()
            {
                if pixel[3] == 255 {
                    assert_eq!(covered[index][3], 255, "mask {mask} tufts over grass");
                }
            }
            for (index, pixel) in speck_tile(mask, Side::Outside, SCATTER_REACH, SCATTER_DENSITY)
                .iter()
                .enumerate()
            {
                if pixel[3] == 255 {
                    assert_eq!(
                        covered[index][3], 0,
                        "mask {mask} specks onto its own earth"
                    );
                }
            }
        }
    }

    #[test]
    fn a_tile_with_no_boundary_in_it_gets_no_specks() {
        for mask in [0b0000, 0b1111] {
            for side in [Side::Inside, Side::Outside] {
                assert!(
                    speck_tile(mask, side, SCATTER_REACH, SCATTER_DENSITY)
                        .iter()
                        .all(|p| p[3] == 0),
                    "mask {mask:04b} scatters {side:?}"
                );
            }
        }
    }

    #[test]
    fn a_scatter_thins_out_with_distance_from_the_edge() {
        // Counted over every mask; one alone has too few specks.
        let mut near = 0;
        let mut far = 0;
        for mask in 1..OVERLAY_TILES - 1 {
            let field = overlay_field(mask);
            for (index, pixel) in speck_tile(mask, Side::Inside, SCATTER_REACH, SCATTER_DENSITY)
                .iter()
                .enumerate()
            {
                if pixel[3] == 255 {
                    let distance = (field[index].1 - 0.5).abs();
                    if distance < SCATTER_REACH / 2.0 {
                        near += 1;
                    } else {
                        far += 1;
                    }
                }
            }
        }
        assert!(
            near > 0 && far > 0,
            "the scatter does not reach: {near}/{far}"
        );
        assert!(near > far, "the scatter is flat: {near} near, {far} far");
    }

    fn facing(slope: Vec2) -> Point {
        Point {
            column: 3,
            row: 5,
            field: 0.5,
            smooth: 0.5,
            slope,
        }
    }

    fn verge_tile(mask: u32) -> Vec<[u8; 4]> {
        let verge = Verge {
            shadow: [1, 0, 0],
            shadow_lip: DIRT_SHADOW_LIP,
            moss: [2, 0, 0],
            moss_lip: MOSS_LIP,
            worn: [3, 0, 0],
            worn_tip: [4, 0, 0],
            tuft: [5, 0, 0],
            tuft_tip: [6, 0, 0],
            reach: SCATTER_REACH,
            density: SCATTER_DENSITY,
        };
        let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));
        let mut data = Vec::new();
        write_tile(&mut data, heights, mask, |point| {
            if point.field > 0.5 {
                match speck(point, mask, verge.reach, verge.density, Side::Inside) {
                    Some(Tip::Lit) => opaque(verge.tuft_tip),
                    Some(Tip::Shaded) => opaque(verge.tuft),
                    None if in_band(point, mask, Side::Inside, verge.shadow_lip) => {
                        opaque(verge.shadow)
                    }
                    None => [0, 0, 0, 0],
                }
            } else {
                match speck(point, mask, verge.reach, verge.density, Side::Outside) {
                    Some(Tip::Lit) => opaque(verge.worn_tip),
                    Some(Tip::Shaded) => opaque(verge.worn),
                    None if in_band(point, mask, Side::Outside, verge.moss_lip) => {
                        opaque(verge.moss)
                    }
                    None => [0, 0, 0, 0],
                }
            }
        });
        data.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
    }

    #[test]
    fn nothing_on_the_verge_lands_on_the_wrong_side_of_the_edge() {
        for mask in 1..OVERLAY_TILES - 1 {
            let covered = overlay_tile(mask);
            for (index, pixel) in verge_tile(mask).iter().enumerate() {
                let on_earth = covered[index][3] == 255;
                match pixel[0] {
                    0 => {}
                    1 | 5 | 6 => assert!(on_earth, "mask {mask} puts earth's own on grass"),
                    _ => assert!(!on_earth, "mask {mask} puts the grass's own on earth"),
                }
            }
        }
    }

    #[test]
    fn a_tuft_stands_on_the_shadow_rather_than_under_it() {
        let mut tufts_in_the_band = 0;
        for mask in 1..OVERLAY_TILES - 1 {
            for (index, pixel) in verge_tile(mask).iter().enumerate() {
                if pixel[0] == 5 || pixel[0] == 6 {
                    let column = index as u32 % TILE_SIZE;
                    let row = index as u32 / TILE_SIZE;
                    let (field, smooth) = overlay_field(mask)[index];
                    let point = Point {
                        column,
                        row,
                        field,
                        smooth,
                        slope: Vec2::ZERO,
                    };
                    if in_band(point, mask, Side::Inside, DIRT_SHADOW_LIP) {
                        tufts_in_the_band += 1;
                    }
                }
            }
        }
        assert!(
            tufts_in_the_band > 0,
            "no tuft ever stands in the shadow, so the order proves nothing"
        );
    }

    #[test]
    fn wet_ground_keeps_its_grit_and_loses_its_cracks() {
        // Checked on the built tileset, since the drawing is what drops the crack.
        let mut images = Assets::<Image>::default();
        let colours = DetailColours {
            crack: [1, 1, 1],
            pebble: [2, 2, 2],
            pebble_shadow: [3, 3, 3],
            pit: [4, 4, 4],
            damp: [200, 200, 200],
        };
        let handle = build_detail(&mut images, colours, DETAIL_VARIANTS);
        let data = images
            .get(&handle)
            .expect("built")
            .data
            .clone()
            .expect("pixels");

        let pixels = (TILE_SIZE * TILE_SIZE) as usize;
        let mut dry_cracks = 0;
        let mut wet_cracks = 0;
        let mut dry_grit = 0;
        let mut wet_grit = 0;
        // The all-covered mask, so nothing is clipped.
        let mask = (OVERLAY_TILES - 1) as usize;
        for version in 0..DETAIL_VARIANTS as usize * 2 {
            let tile = mask * DETAIL_VARIANTS as usize * 2 + version;
            let wet = version >= DETAIL_VARIANTS as usize;
            for pixel in data[tile * pixels * 4..(tile + 1) * pixels * 4].chunks(4) {
                // Dry tones are 1 to 4 and damp is 200; anything else opaque is drenched grit.
                match (pixel[0], pixel[3]) {
                    (1, 255) if wet => wet_cracks += 1,
                    (1, 255) => dry_cracks += 1,
                    (2..=4, 255) if wet => panic!("grit under water kept its dry colour"),
                    (2..=4, 255) => dry_grit += 1,
                    (_, 255) if wet => wet_grit += 1,
                    _ => {}
                }
            }
        }

        assert!(dry_cracks > 0, "dry ground has no cracks to lose");
        assert_eq!(wet_cracks, 0, "a crack under standing water");
        assert!(dry_grit > 0, "dry ground has no grit to compare against");

        assert!(wet_grit > 0, "wet ground lost its grit as well");
    }

    #[test]
    fn a_rim_is_deepest_where_the_lip_stands_between_the_sun_and_the_ground() {
        // Outward from the earth is downhill, so an edge facing the light has its field climbing
        // away from it.
        let towards = lip_scale(facing(-LIGHT), 0, Side::Inside);
        let away = lip_scale(facing(LIGHT), 0, Side::Inside);
        assert!(
            towards > away,
            "lit {towards:.3} is no deeper than {away:.3}"
        );
        assert!(away > 0.0, "the far rim vanishes");
    }

    #[test]
    fn what_grows_in_the_shade_runs_the_other_way() {
        let lit = lip_scale(facing(-LIGHT), 0, Side::Outside);
        let shaded = lip_scale(facing(LIGHT), 0, Side::Outside);
        assert!(
            shaded > lit,
            "shade {shaded:.3} grows no more than {lit:.3}"
        );
    }

    #[test]
    fn a_band_on_the_far_side_stays_off_the_material() {
        for mask in 1..OVERLAY_TILES - 1 {
            let covered = overlay_tile(mask);
            let variant = mask;
            let heights = [0, 1, 2, 3].map(|bit| f32::from(mask & (1 << bit) != 0));
            let mut band = Vec::new();
            write_tile(&mut band, heights, variant, |point| {
                let lip = MOSS_LIP * lip_scale(point, variant, Side::Outside);
                if point.field <= 0.5 && (point.smooth - 0.5).abs() < lip {
                    [9, 9, 9, 255]
                } else {
                    [0, 0, 0, 0]
                }
            });
            for (index, pixel) in band.chunks(4).enumerate() {
                if pixel[3] == 255 {
                    assert_eq!(covered[index][3], 0, "mask {mask} grows on the earth");
                }
            }
        }
    }

    #[test]
    fn an_edge_band_falls_inside_the_material_it_rims() {
        for mask in 1..OVERLAY_TILES - 1 {
            let covered = overlay_tile(mask);
            for (index, pixel) in edge_tile(mask, DIRT_SHADOW_LIP).iter().enumerate() {
                if pixel[3] == 255 {
                    assert_eq!(covered[index][3], 255, "mask {mask} shades bare grass");
                }
            }
        }
    }

    #[test]
    fn an_edge_band_leaves_the_middle_of_a_patch_alone() {
        assert!(edge_tile(0b1111, DIRT_SHADOW_LIP).iter().all(|p| p[3] == 0));
    }

    #[test]
    fn an_edge_band_is_a_rim_rather_than_a_fill() {
        for mask in 1..OVERLAY_TILES - 1 {
            let band = edge_tile(mask, DIRT_SHADOW_LIP)
                .iter()
                .filter(|p| p[3] == 255)
                .count();
            let covered = overlay_tile(mask).iter().filter(|p| p[3] == 255).count();
            assert!(band > 0, "mask {mask} draws no rim");
            assert!(
                band < covered,
                "mask {mask} shades all {covered} of its covered pixels"
            );
        }
    }

    #[test]
    fn an_overlay_covers_everything_or_nothing_when_its_corners_agree() {
        assert!(overlay_tile(0b1111).iter().all(|p| p[3] == 255));
        assert!(overlay_tile(0b0000).iter().all(|p| p[3] == 0));
    }

    #[test]
    fn an_overlay_edge_is_cut_not_blended() {
        for mask in 1..OVERLAY_TILES - 1 {
            for pixel in overlay_tile(mask) {
                assert!(pixel[3] == 0 || pixel[3] == 255, "mask {mask} is blended");
            }
        }
    }

    #[test]
    fn a_partly_covered_overlay_shows_some_of_each() {
        for mask in 1..OVERLAY_TILES - 1 {
            let pixels = overlay_tile(mask);
            let covered = pixels.iter().filter(|p| p[3] == 255).count();
            assert!(
                covered > 0 && covered < pixels.len(),
                "mask {mask} covers {covered} of {}",
                pixels.len()
            );
        }
    }

    #[test]
    fn the_tileset_has_a_layer_for_every_index() {
        for index in 0..GRASS_TILE_COUNT {
            let l = layer(index);
            assert!(l.variant < VARIANTS, "layer {index} has no variant");
        }
    }

    use crate::world::terrain::{
        DETAIL_VARIANTS, DIRT_RELIEF_LIP, DIRT_SHADOW_LIP, MOSS_LIP, SCATTER_DENSITY,
        SCATTER_REACH, VARIANTS,
    };
}
