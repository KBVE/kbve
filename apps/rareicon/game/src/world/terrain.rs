//! How the ground is drawn: grass tones, the overlay masks for bare earth, damp, water and dry
//! grass, and the tile index each adds up to.
//! Where those layers fall is `rareicon_world::terrain`, which the server reads too.

use bevy::prelude::*;

use crate::world::tileset::{Corner, OVERGROWTH, RISES, SLAB_LOOKS, Slab, TIDY_SLABS, WHOLE_SLABS};
use rareicon_world::settle::road_at as road_across;

/// Darkest first. sRGB bytes written straight into an `Rgba8UnormSrgb` texture.
pub const PALETTE: [[u8; 3]; 3] = [[90, 123, 80], [118, 143, 93], [150, 158, 96]];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Dark,
    Mid,
    Light,
}

impl Tone {
    pub fn rgb(self) -> [u8; 3] {
        PALETTE[self as usize]
    }
}

const TONES: [Tone; 3] = [Tone::Dark, Tone::Mid, Tone::Light];

/// All 81, including three-tone tiles: storing only pairs made neighbours disagree about a shared
/// corner and left a straight seam.
const COMBINATIONS: u32 = 81;

/// Three puts the tileset at 243 layers, under the 256 WebGPU guarantees.
pub const VARIANTS: u32 = 3;

pub const GRASS_TILE_COUNT: u32 = COMBINATIONS * VARIANTS;

/// An overlay costs 16 tiles, where a fourth grass-style colour alone would need 256.
pub const OVERLAY_TILES: u32 = 16;

/// Darkest first.
pub const DIRT_PALETTE: [[u8; 3]; 3] = [[157, 135, 112], [180, 159, 125], [189, 177, 138]];

/// Pulled towards green because grass casts it; a neutral grey reads as an outline.
pub const DIRT_SHADOW: [u8; 3] = [112, 101, 84];

/// In corner-field steps; about two or three pixels of sixteen.
pub const DIRT_SHADOW_LIP: f32 = 0.22;

/// In corner-field steps. The density is high because specks are thinned again by distance and by
/// clumping.
pub const SCATTER_REACH: f32 = 0.40;
pub const SCATTER_DENSITY: f32 = 0.80;

pub const DIRT_DAMP: [u8; 3] = [129, 119, 108];
pub const DIRT_CRUST: [u8; 3] = [205, 195, 156];

pub const DIRT_DAMP_SHALLOW: [u8; 3] = [147, 136, 121];

/// In corner-field steps.
pub const DIRT_CRUST_LIP: f32 = 0.20;

/// One shade: depth is banded in [`crate::world::water`], since an overlay border would draw grass
/// blades between depths.
pub const WATER_SHALLOW: [u8; 3] = [86, 132, 124];
pub const WATER_FOAM: [u8; 3] = [146, 176, 168];

pub const DRY_GRASS: [u8; 3] = [150, 146, 104];
pub const DRY_GRASS_TIP: [u8; 3] = [176, 170, 118];

pub const MOSS: [u8; 3] = [71, 104, 79];

/// In corner-field steps. Thinner than the shadow, or the two merge into one dark border.
pub const MOSS_LIP: f32 = 0.19;

pub const DIRT_CRACK: [u8; 3] = DIRT_SHADOW;
pub const DIRT_PEBBLE: [u8; 3] = [206, 197, 163];
pub const DIRT_PEBBLE_SHADOW: [u8; 3] = [131, 112, 92];
pub const DIRT_PIT: [u8; 3] = [138, 118, 97];

/// Both low; at twice this the earth reads as gravel.
pub const PEBBLE_SHARE: f32 = 0.055;
pub const PIT_SHARE: f32 = 0.045;

/// Every tile inside a patch shares one mask, so too few variants show the tile grid. Eight puts
/// the tileset at 128 layers.
pub const DETAIL_VARIANTS: u32 = 8;

/// In corner-field steps; about a pixel either side.
pub const DIRT_RELIEF_LIP: f32 = 0.05;

const DIRT_TEXTURE_SCALE: f32 = 2.2;
const DIRT_MID_MARK: f32 = 0.44;
const DIRT_LIGHT_MARK: f32 = 0.62;

const DIRT_TEXTURE_OFFSET: Vec2 = Vec2::new(311.6, 205.4);

/// About one tile: larger gives flat blotches, smaller outruns the corner lattice.
const GRAIN_SCALE: f32 = 1.0;

/// Both near a half on purpose: a wider gap leaves flat single-colour stretches, since a tile only
/// has texture where its corners disagree.
const GRAIN_BIAS_DENSE: f32 = 0.44;
const GRAIN_BIAS_SPARSE: f32 = 0.62;

const GRAIN_DENSITY_SCALE: f32 = 47.0;

const GRAIN_DENSITY_OFFSET: Vec2 = Vec2::new(-247.3, 88.1);

/// [`layer`] and [`index_of`] must round-trip; a test holds them to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    pub corners: [Tone; 4],
    pub variant: u32,
}

pub fn layer(index: u32) -> Layer {
    let variant = index % VARIANTS;
    let mut combination = index / VARIANTS;

    // Base three, one digit a corner, least significant first.
    let mut corners = [Tone::Dark; 4];
    for corner in corners.iter_mut() {
        *corner = TONES[(combination % TONES.len() as u32) as usize];
        combination /= TONES.len() as u32;
    }

    Layer { corners, variant }
}

/// Darkest first, the way a wall is lit: an overhung lip, the body of the rock, and the light that
/// only reaches its upper left.
///
/// Barely warm and barely saturated: the body of the rock is grey, and the light on it is a stone
/// lit by a warm sky rather than a colour of its own. An ochre body over a dark outline is timber,
/// which is what the first attempt at this looked like -- a palisade along the top of every drop.
pub const CLIFF_SHADOW: [u8; 3] = [54, 50, 54];
pub const CLIFF_DARK: [u8; 3] = [80, 76, 78];
pub const CLIFF_MID: [u8; 3] = [107, 102, 99];
pub const CLIFF_LIGHT: [u8; 3] = [134, 128, 119];
pub const CLIFF_HIGHLIGHT: [u8; 3] = [163, 155, 140];

/// `None` where no corner is covered, so no tile is drawn and the layer below shows through.
pub fn overlay_layer(corners: [bool; 4]) -> Option<u16> {
    let mut mask = 0u16;
    for (bit, covered) in corners.iter().enumerate() {
        if *covered {
            mask |= 1 << bit;
        }
    }
    (mask != 0).then_some(mask)
}

/// For marks drawn into the ground, which need the local tone to stay visible.
pub fn ground_tone(tile: IVec2) -> [u8; 3] {
    if is_dirt(tile) {
        let texture = dirt_texture(tile);
        if texture > DIRT_LIGHT_MARK {
            DIRT_PALETTE[2]
        } else if texture > DIRT_MID_MARK {
            DIRT_PALETTE[1]
        } else {
            DIRT_PALETTE[0]
        }
    } else {
        PALETTE[tone_level(tile) as usize]
    }
}

pub fn dirt_at(tile: IVec2) -> Option<u16> {
    overlay_layer(TILE_CORNERS.map(|(_, offset)| is_dirt(tile + offset)))
}

/// Which overlay tile draws the shadowed rim of a patch of bare earth, if any.
/// Tiles entirely inside a patch have no rim and are left out of the layer.
pub fn dirt_edge_at(tile: IVec2) -> Option<u16> {
    dirt_at(tile).filter(|mask| *mask != ALL_CORNERS)
}

const ALL_CORNERS: u16 = 0b1111;

pub fn dirt_damp_at(tile: IVec2) -> Option<u16> {
    overlay_layer(TILE_CORNERS.map(|(_, offset)| is_damp(tile + offset)))
}

/// Which slab lies on this tile, if any.
///
/// Whole slabs near a road's middle; toward its edges fewer of them, and more of
/// those broken, so a road peters out into the grass a slab at a time rather
/// than stopping on a line.
pub fn road_at(tile: IVec2) -> Option<u16> {
    let across = road_across(tile.as_vec2() + Vec2::splat(0.5));
    if across <= 0.0 {
        return None;
    }
    let inward = (across / SLAB_FRAY).min(1.0);
    let roll = hash(tile + ROAD_LOOK);
    if unit(roll) > lerp(SLABS_AT_EDGE, SLABS_INSIDE, inward) {
        return None;
    }
    let broken = unit(hash(tile + ROAD_BREAK)) < lerp(BROKEN_AT_EDGE, BROKEN_INSIDE, inward);
    // Laid true along the middle, where a road is still as it was built, and
    // shifted and settled toward the edges.
    let tidy = unit(hash(tile + ROAD_TIDY)) < lerp(TIDY_AT_EDGE, TIDY_INSIDE, inward);
    let look = match (broken, tidy) {
        (true, _) => WHOLE_SLABS + roll % (SLAB_LOOKS - WHOLE_SLABS),
        (false, true) => roll % TIDY_SLABS,
        (false, false) => TIDY_SLABS + roll % (WHOLE_SLABS - TIDY_SLABS),
    };
    // Grown over more the nearer the edge, and unevenly, so the grass takes a
    // road back in tongues rather than a band.
    let wild = (1.0 - inward) * OVERGROWTH as f32 + unit(hash(tile + ROAD_GROWTH)) - 0.4;
    let grown = (wild.max(0.0) as u32).min(OVERGROWTH - 1);
    // What creeps back over it is whatever the ground here is: earth where most
    // of the tile is bare, grass otherwise.
    let bare = TILE_CORNERS
        .iter()
        .filter(|(_, offset)| is_dirt(tile + *offset))
        .count();
    let ground = u32::from(bare >= 2);
    // Flush along the road, and sunk only at its very edge, where the soil has
    // had the slabs longest and the grass is already over them.
    let rise = u32::from(inward >= SUNK_TOWARD);
    Some((((ground * RISES + rise) * OVERGROWTH + grown) * SLAB_LOOKS + look) as u16)
}

/// How far in from the edge, in `road_at`'s terms, slabs have sunk.
const SUNK_TOWARD: f32 = 0.2;

/// How far in from its edge, in `road_at`'s terms, a road stops thinning.
const SLAB_FRAY: f32 = 0.5;

/// Chance of a slab at the very edge and inside, and of it being broken.
const SLABS_AT_EDGE: f32 = 0.3;
const SLABS_INSIDE: f32 = 0.97;
const BROKEN_AT_EDGE: f32 = 0.7;
const BROKEN_INSIDE: f32 = 0.08;

/// Chance a whole slab is still laid true, at the very edge and inside.
const TIDY_AT_EDGE: f32 = 0.15;
const TIDY_INSIDE: f32 = 0.9;
const ROAD_TIDY: IVec2 = IVec2::new(3_119, -6_007);

const ROAD_LOOK: IVec2 = IVec2::new(6_451, -2_909);
const ROAD_BREAK: IVec2 = IVec2::new(-8_837, 4_523);
const ROAD_GROWTH: IVec2 = IVec2::new(1_297, 7_753);

/// After the slabs in the TX grass set, sampled rather than shipped: see
/// `tileset::build_slabs`.
pub const SLAB: Slab = Slab {
    // A tenth lighter than the sheet: under the day's light the sheet's own grey
    // sits darker on the grass than it does beside the grass it was drawn with.
    face: [141, 140, 125],
    fleck: [136, 135, 121],
    lit: [150, 147, 138],
    side: [106, 101, 79],
    // The grass's own middle green rather than the moss on a bank, which on grey
    // stone reads as dirt: the field growing back over the road. And the earth's
    // middle brown where it runs through bare ground or sand.
    overgrown: [PALETTE[1], DIRT_PALETTE[1]],
};

pub fn water_at(tile: IVec2) -> Option<u16> {
    overlay_layer(TILE_CORNERS.map(|(_, offset)| is_water(tile + offset)))
}

/// Bare earth excludes it, or dry grass would ring every patch of dirt.
pub fn dry_grass_at(tile: IVec2) -> Option<u16> {
    overlay_layer(TILE_CORNERS.map(|(_, offset)| {
        let corner = tile + offset;
        is_dry(corner) && !is_dirt(corner)
    }))
}

/// Reads the grass tone field so dry grass keeps the grass texture rather than one flat colour.
pub fn dry_grass_light_at(tile: IVec2) -> Option<u16> {
    overlay_layer(TILE_CORNERS.map(|(_, offset)| {
        let corner = tile + offset;
        is_dry(corner) && !is_dirt(corner) && tone_level(corner) >= 2
    }))
}

pub fn dirt_detail_at(tile: IVec2) -> Option<u16> {
    let mask = dirt_at(tile)?;
    let mut variant = hash(tile + IVec2::new(7717, 3301)) % DETAIL_VARIANTS;
    // Wet versions carry no cracks. Any damp in the tile counts, so no crack stops at a waterline.
    if dirt_damp_at(tile).is_some() {
        variant += DETAIL_VARIANTS;
    }
    Some((mask as u32 * DETAIL_VARIANTS * 2 + variant) as u16)
}

pub fn dirt_mid_at(tile: IVec2) -> Option<u16> {
    dirt_shade_at(tile, DIRT_MID_MARK)
}

pub fn dirt_light_at(tile: IVec2) -> Option<u16> {
    dirt_shade_at(tile, DIRT_LIGHT_MARK)
}

/// Each shade also requires bare earth, so the layers nest.
fn dirt_shade_at(tile: IVec2, mark: f32) -> Option<u16> {
    overlay_layer(TILE_CORNERS.map(|(_, offset)| {
        let corner = tile + offset;
        is_dirt(corner) && dirt_texture(corner) > mark
    }))
}

fn dirt_texture(corner: IVec2) -> f32 {
    field(corner.as_vec2() / DIRT_TEXTURE_SCALE + DIRT_TEXTURE_OFFSET)
}

fn index_of(levels: [u8; 4], variant: u32) -> u16 {
    let mut combination = 0;
    for level in levels.iter().rev() {
        combination = combination * TONES.len() as u32 + *level as u32;
    }
    (combination * VARIANTS + variant % VARIANTS) as u16
}

/// The four corners of a tile, in the order [`Corner`] names them.
pub const TILE_CORNERS: [(usize, IVec2); 4] = [
    (Corner::BOTTOM_LEFT, IVec2::new(0, 0)),
    (Corner::BOTTOM_RIGHT, IVec2::new(1, 0)),
    (Corner::TOP_LEFT, IVec2::new(0, 1)),
    (Corner::TOP_RIGHT, IVec2::new(1, 1)),
];

/// Read at shared corners so the pattern runs across tile boundaries; only the variant is per tile.
pub fn tile_at(tile: IVec2) -> u16 {
    let mut levels = [0u8; 4];
    for (bit, offset) in TILE_CORNERS {
        levels[bit] = tone_level(tile + offset);
    }

    index_of(levels, hash(tile + IVec2::new(1013, 1409)) % VARIANTS)
}

/// Shade picks dark and mid or mid and light; the fine fleck picks within the pair.
fn tone_level(corner: IVec2) -> u8 {
    let p = corner.as_vec2();
    let density = field(p / GRAIN_DENSITY_SCALE + GRAIN_DENSITY_OFFSET);
    let bias = lerp(GRAIN_BIAS_DENSE, GRAIN_BIAS_SPARSE, density);
    let fleck = field(p / GRAIN_SCALE) > bias;
    u8::from(is_sunlit(corner)) + u8::from(fleck)
}

// Shared with the server through `rareicon_world`: a copy that drifted from the client's would be a
// desync.
pub use rareicon_world::height::face_at;
pub use rareicon_world::noise::{field, hash, lerp, unit};
pub use rareicon_world::terrain::{
    Footing, footing_at, is_damp, is_dirt, is_dry, is_sunlit, is_water, water_depth, water_shore,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tile_is_in_the_tileset() {
        for y in -300..300 {
            for x in -300..300 {
                assert!(tile_at(IVec2::new(x, y)) < GRASS_TILE_COUNT as u16);
            }
        }
    }

    #[test]
    fn the_ground_is_the_same_every_time_it_is_asked() {
        let tile = IVec2::new(-12345, 6789);
        assert_eq!(tile_at(tile), tile_at(tile));
    }

    #[test]
    fn an_index_and_its_layer_describe_the_same_tile() {
        for index in 0..GRASS_TILE_COUNT {
            let l = layer(index);
            let levels = l.corners.map(|tone| {
                TONES
                    .iter()
                    .position(|t| *t == tone)
                    .expect("a known green") as u8
            });
            assert_eq!(index_of(levels, l.variant) as u32, index);
        }
    }

    #[test]
    fn neighbouring_tiles_agree_about_the_corner_they_share() {
        for y in -40..40 {
            for x in -40..40 {
                let tile = IVec2::new(x, y);
                assert_eq!(
                    tone_level(tile + IVec2::new(1, 0)),
                    tone_level(tile + IVec2::X)
                );
                assert_eq!(
                    tone_level(tile + IVec2::new(0, 1)),
                    tone_level(tile + IVec2::Y)
                );
            }
        }
    }

    #[test]
    fn the_texture_is_mixed_almost_everywhere() {
        let mut flat = 0;
        let mut total = 0;
        for y in -200..200 {
            for x in -200..200 {
                total += 1;
                let corners = layer(tile_at(IVec2::new(x, y)) as u32).corners;
                if corners.iter().all(|t| *t == corners[0]) {
                    flat += 1;
                }
            }
        }
        // Measured at about one tile in seven.
        let share = flat as f32 / total as f32;
        assert!(share < 0.20, "flat tiles are {share:.3} of the ground");
    }

    #[test]
    fn all_three_greens_cover_a_real_share_of_the_world() {
        let mut counts = [0usize; 3];
        for y in -300..300 {
            for x in -300..300 {
                counts[tone_level(IVec2::new(x, y)) as usize] += 1;
            }
        }
        let total: usize = counts.iter().sum();
        for (tone, count) in counts.iter().enumerate() {
            let share = *count as f32 / total as f32;
            assert!(
                share > 0.10,
                "tone {tone} covers only {share:.3} of the world"
            );
        }
    }

    #[test]
    fn two_tiles_never_disagree_about_a_corner_they_share() {
        for y in -80..80 {
            for x in -80..80 {
                let tile = IVec2::new(x, y);
                let here = layer(tile_at(tile) as u32).corners;
                let right = layer(tile_at(tile + IVec2::X) as u32).corners;
                let above = layer(tile_at(tile + IVec2::Y) as u32).corners;

                assert_eq!(here[Corner::BOTTOM_RIGHT], right[Corner::BOTTOM_LEFT]);
                assert_eq!(here[Corner::TOP_RIGHT], right[Corner::TOP_LEFT]);
                assert_eq!(here[Corner::TOP_LEFT], above[Corner::BOTTOM_LEFT]);
                assert_eq!(here[Corner::TOP_RIGHT], above[Corner::BOTTOM_RIGHT]);
            }
        }
    }

    #[test]
    fn an_overlay_with_no_corners_draws_nothing() {
        assert_eq!(overlay_layer([false; 4]), None);
        for corners in [
            [true, false, false, false],
            [false, true, true, false],
            [true; 4],
        ] {
            let index = overlay_layer(corners).expect("a covered corner draws a tile");
            assert!((index as u32) < OVERLAY_TILES);
        }
    }

    #[test]
    fn every_overlay_corner_combination_has_its_own_tile() {
        let mut seen = std::collections::HashSet::new();
        for mask in 0..16u32 {
            let corners = [0, 1, 2, 3].map(|bit| mask & (1 << bit) != 0);
            if let Some(index) = overlay_layer(corners) {
                assert!(seen.insert(index), "mask {mask} collides");
            }
        }
        assert_eq!(seen.len(), OVERLAY_TILES as usize - 1);
    }

    fn share_of(range: i32, tiles: fn(IVec2) -> Option<u16>) -> f32 {
        let mut found = 0;
        let mut total = 0;
        for y in -range..range {
            for x in -range..range {
                total += 1;
                found += usize::from(tiles(IVec2::new(x, y)).is_some());
            }
        }
        found as f32 / total as f32
    }

    #[test]
    fn a_hollow_is_a_place_in_a_patch_rather_than_most_of_one() {
        let damp = share_of(300, dirt_damp_at);
        let earth = share_of(300, dirt_at);
        assert!(damp > 0.0005, "no hollow anywhere: {damp:.4}");
        // A third rather than a quarter: a pond's whole bed is damp by construction.
        assert!(
            damp < earth / 3.0,
            "hollows are {damp:.3} of the world against {earth:.3} of earth"
        );
    }

    #[test]
    fn a_hollow_never_reaches_the_edge_of_its_patch() {
        for y in -300..300 {
            for x in -300..300 {
                let tile = IVec2::new(x, y);
                if dirt_damp_at(tile).is_some() {
                    assert_eq!(
                        dirt_at(tile),
                        Some(0b1111),
                        "a hollow at the edge at {tile}"
                    );
                }
            }
        }
    }

    #[test]
    fn dry_grass_is_a_place_you_walk_into() {
        let dry = share_of(300, dry_grass_at);
        assert!(
            (0.02..0.30).contains(&dry),
            "dry grass is {dry:.3} of the world"
        );
    }

    #[test]
    fn dry_grass_never_grows_on_bare_earth() {
        for y in -200..200 {
            for x in -200..200 {
                let tile = IVec2::new(x, y);
                if dry_grass_at(tile).is_some() {
                    assert_ne!(dirt_at(tile), Some(0b1111), "dry grass on earth at {tile}");
                }
            }
        }
    }

    #[test]
    fn detail_is_strewn_over_every_tile_of_earth_and_no_other() {
        let mut versions = std::collections::HashSet::new();
        for y in -200..200 {
            for x in -200..200 {
                let tile = IVec2::new(x, y);
                match (dirt_at(tile), dirt_detail_at(tile)) {
                    (Some(mask), Some(index)) => {
                        assert_eq!(
                            index as u32 / (DETAIL_VARIANTS * 2),
                            mask as u32,
                            "detail on the wrong earth at {tile}"
                        );
                        // Wet versions sit above the dry ones and must agree with the hollow.
                        let version = index as u32 % (DETAIL_VARIANTS * 2);
                        assert_eq!(
                            version >= DETAIL_VARIANTS,
                            dirt_damp_at(tile).is_some(),
                            "dry detail under water at {tile}"
                        );
                        versions.insert(version % DETAIL_VARIANTS);
                    }
                    (None, None) => {}
                    (earth, detail) => panic!("earth {earth:?} but detail {detail:?} at {tile}"),
                }
            }
        }
        assert_eq!(versions.len(), DETAIL_VARIANTS as usize);
    }

    #[test]
    fn a_rim_is_drawn_wherever_a_patch_has_an_edge_and_nowhere_else() {
        let mut rims = 0;
        for y in -200..200 {
            for x in -200..200 {
                let tile = IVec2::new(x, y);
                match dirt_edge_at(tile) {
                    Some(mask) => {
                        assert_eq!(Some(mask), dirt_at(tile), "a rim of its own at {tile}");
                        assert_ne!(mask, ALL_CORNERS, "a rim inside a patch at {tile}");
                        rims += 1;
                    }
                    None => assert!(
                        dirt_at(tile).is_none_or(|mask| mask == ALL_CORNERS),
                        "an unrimmed edge at {tile}"
                    ),
                }
            }
        }
        assert!(rims > 0, "no patch has an edge in range");
    }

    #[test]
    fn every_combination_of_corners_has_a_layer() {
        let mut seen = vec![false; GRASS_TILE_COUNT as usize];
        for a in 0..3u8 {
            for b in 0..3u8 {
                for c in 0..3u8 {
                    for d in 0..3u8 {
                        for variant in 0..VARIANTS {
                            let index = index_of([a, b, c, d], variant) as usize;
                            assert!(index < GRASS_TILE_COUNT as usize);
                            seen[index] = true;
                        }
                    }
                }
            }
        }
        assert!(seen.iter().all(|s| *s), "some layers are unreachable");
    }
}
