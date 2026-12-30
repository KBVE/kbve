//! Boulders on ground nobody may walk: the rim round a plateau's foot, the
//! rock under a wall. Drawn as open ground, those tiles were an invisible
//! wall; a pile of stone there says why the walker stops.
//!
//! Only ever on a tile [`crate::walkable`] already refuses, so they change no
//! walking: they show the rule, they do not make one.

use bevy_math::{IVec2, Vec2};

use crate::noise::{hash, unit};

/// One stone, in tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boulder {
    /// Its middle on the ground.
    pub at: Vec2,
    /// Across, from its middle.
    pub radius: f32,
    /// How far it stands up off the ground.
    pub tall: f32,
    /// What its shape is drawn from.
    pub seed: u32,
}

/// Stones a tile holds at most: one that fills it, and smaller ones about it.
pub const MOST: usize = 3;

/// How far past its own tile any stone reaches, in tiles. Under the
/// clearance a walker's feet keep from a tile they may not enter, so nobody
/// beside a pile is drawn standing in it.
pub const OVERHANG: f32 = 0.15;

/// Whether a tile is blocked ground drawn as open ground: what a pile marks.
pub fn piled(tile: IVec2) -> bool {
    !crate::height::walkable(tile)
        && !crate::terrain::is_water(tile)
        && crate::height::flight_at(tile).is_none()
}

/// The stones on `tile`, the biggest first: over the whole of a blocked tile,
/// or only the low half of one cut on its diagonal.
pub fn on(tile: IVec2) -> impl Iterator<Item = Boulder> {
    let stones = match crate::chamfer::cut(tile) {
        Some(cut) => laid_in(tile, cut),
        None if piled(tile) => laid(tile),
        None => [None; MOST],
    };
    stones.into_iter().flatten()
}

/// How far a point in tiles is inside the low half of `tile`'s cut, past the
/// diagonal; less than nought on the high half.
pub fn past_the_cut(tile: IVec2, cut: crate::chamfer::Cut, at: Vec2) -> f32 {
    let inside = at - tile.as_vec2();
    let toward = |low: i32, at: f32| if low == 1 { at } else { 1.0 - at };
    (toward(cut.low.x, inside.x) + toward(cut.low.y, inside.y) - 1.0) / std::f32::consts::SQRT_2
}

/// Stones in a cut's low triangle, none reaching more than [`OVERHANG`] over
/// the high half a walker may stand on.
fn laid_in(tile: IVec2, cut: crate::chamfer::Cut) -> [Option<Boulder>; MOST] {
    let mut out = [None; MOST];
    let corner = (tile + cut.low).as_vec2();
    let inward = (tile.as_vec2() + Vec2::splat(0.5) - corner).normalize();
    let across = inward.perp();
    let middle = tile.as_vec2() + Vec2::splat(0.5);
    let place = |from_corner: f32, aside: f32, radius: f32, salt: i32| {
        let at = corner + inward * from_corner + across * aside;
        let at = at.clamp(middle - Vec2::splat(0.45), middle + Vec2::splat(0.45));
        let reach = 0.5 + OVERHANG - (at - middle).abs().max_element();
        let radius = radius
            .min(past_the_cut(tile, cut, at) + OVERHANG)
            .min(reach);
        (radius > 0.08).then(|| Boulder {
            at,
            radius,
            tall: radius * (0.75 + roll(tile, salt) * 0.3),
            seed: hash(tile + IVec2::new(salt, radius.to_bits() as i32)),
        })
    };
    // The triangle's own middle, where the largest stone it can hold sits.
    out[0] = place(
        0.41,
        (roll(tile, 1) - 0.5) * 0.2,
        0.3 + roll(tile, 2) * 0.14,
        3,
    );
    for (k, slot) in out.iter_mut().enumerate().skip(1) {
        let salt = 10 * k as i32;
        if roll(tile, salt) > 0.7 {
            continue;
        }
        *slot = place(
            0.12 + roll(tile, salt + 1) * 0.25,
            (roll(tile, salt + 2) - 0.5) * 0.9,
            0.12 + roll(tile, salt + 3) * 0.1,
            salt + 4,
        );
    }
    out
}

fn roll(tile: IVec2, salt: i32) -> f32 {
    unit(hash(tile * 7 + IVec2::new(salt * 131 + 17, salt * 59 - 3)))
}

/// Within the tile and [`OVERHANG`] past it, however it was rolled, and its
/// middle on the tile's own ground rather than the next one's.
fn kept(tile: IVec2, offset: Vec2, radius: f32) -> Boulder {
    let reach = (0.5 + OVERHANG - radius).min(0.45);
    let offset = offset.clamp(Vec2::splat(-reach), Vec2::splat(reach));
    Boulder {
        at: tile.as_vec2() + Vec2::splat(0.5) + offset,
        radius,
        tall: 0.0,
        seed: hash(tile + IVec2::new(radius.to_bits() as i32, 0)),
    }
}

fn laid(tile: IVec2) -> [Option<Boulder>; MOST] {
    let mut out = [None; MOST];
    let jitter = |salt| Vec2::new(roll(tile, salt) - 0.5, roll(tile, salt + 1) - 0.5);
    // A row of stones all one size reads as a wall someone built: some tiles
    // hold a few middling stones and no big one.
    if roll(tile, 5) < 0.3 {
        for (k, slot) in out.iter_mut().enumerate() {
            let salt = 40 + 10 * k as i32;
            let middling = 0.22 + roll(tile, salt) * 0.1;
            let mut stone = kept(tile, jitter(salt + 1) * 0.7, middling);
            stone.tall = middling * (0.7 + roll(tile, salt + 3) * 0.4);
            *slot = Some(stone);
        }
        return out;
    }
    let big = 0.42 + roll(tile, 0) * 0.18;
    let mut first = kept(tile, jitter(1) * 0.24, big);
    first.tall = big * (0.75 + roll(tile, 3) * 0.3);
    out[0] = Some(first);
    for (k, slot) in out.iter_mut().enumerate().skip(1) {
        let salt = 10 * k as i32;
        if roll(tile, salt) > 0.6 {
            continue;
        }
        let small = 0.14 + roll(tile, salt + 1) * 0.14;
        let mut stone = kept(tile, jitter(salt + 2) * 0.9, small);
        stone.tall = small * (0.7 + roll(tile, salt + 4) * 0.4);
        *slot = Some(stone);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stone_lies_where_nobody_walks_and_reaches_no_further_than_the_overhang() {
        let mut stones = 0;
        for y in -120..120 {
            for x in -120..120 {
                let tile = IVec2::new(x, y);
                for stone in on(tile) {
                    assert!(!crate::walkable(tile), "a stone on open ground at {tile}");
                    if let Some(cut) = crate::chamfer::cut(tile) {
                        let over = stone.radius - past_the_cut(tile, cut, stone.at);
                        assert!(
                            over <= OVERHANG + 1e-4,
                            "{stone:?} is {over} over {tile}'s cut"
                        );
                    }
                    let from = stone.at - (tile.as_vec2() + Vec2::splat(0.5));
                    let reach = from.abs().max_element() + stone.radius;
                    assert!(reach <= 0.5 + OVERHANG + 1e-4, "{stone:?} reaches {reach}");
                    stones += 1;
                }
            }
        }
        assert!(stones > 100, "only {stones} stones");
    }

    #[test]
    fn a_tile_lays_the_same_stones_every_time() {
        let tile = (-120..120)
            .flat_map(|y| (-120..120).map(move |x| IVec2::new(x, y)))
            .find(|t| piled(*t))
            .expect("some blocked ground near the origin");
        assert_eq!(on(tile).collect::<Vec<_>>(), on(tile).collect::<Vec<_>>());
    }
}
