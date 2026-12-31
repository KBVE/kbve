//! What stands about home's middle, tall enough to be in front of a figure:
//! trees, rocks, and what the climbs are for. `terrain::scatter` draws it
//! with the rest of the land's.

use bevy::prelude::*;

/// How far from the middle props are scattered.
const PROPS: f32 = 56.0;
const COUNT: i32 = 140;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    Tree,
    /// Rounded: a figure walks up it.
    Rock,
    /// Squared off, waist to overhead high, by how far between.
    Block(f32),
    Pillar,
}

#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub n: i32,
    /// On home's plane.
    pub at: Vec2,
    pub sort: Sort,
    pub turn: f32,
    /// Nought to one.
    pub big: f32,
}

pub fn all() -> impl Iterator<Item = Prop> {
    (0..COUNT).filter_map(|n| {
        let at = spot(n);
        if at.length() < 6.0 || at.distance(PAD) < PAD_CLEAR {
            return None;
        }
        let sort = match n % 12 {
            0 | 4 | 8 => Sort::Rock,
            5 => Sort::Block(prop_hash(n, 6)),
            1 => Sort::Pillar,
            _ => Sort::Tree,
        };
        Some(Prop {
            n,
            at,
            sort,
            turn: prop_hash(n, 3) * std::f32::consts::TAU,
            big: prop_hash(n, if sort == Sort::Rock { 4 } else { 7 }),
        })
    })
}

fn spot(n: i32) -> Vec2 {
    (Vec2::new(prop_hash(n, 1), prop_hash(n, 2)) * 2.0 - 1.0) * PROPS
}

/// Where the fighter is parked, from the world's middle, and how far round it
/// nothing is scattered: a ten-metre ship set down on a rock sat in it.
pub const PAD: Vec2 = Vec2::new(14.0, -8.0);
pub const PAD_CLEAR: f32 = 9.0;

/// Whether nothing scattered stands within `by` metres of `at`, nor the pad.
pub fn clear(at: Vec2, by: f32) -> bool {
    at.distance(PAD) > PAD_CLEAR && (0..COUNT).all(|n| at.distance(spot(n)) > by)
}

fn prop_hash(x: i32, z: i32) -> f32 {
    crate::world::terrain::noise(x as f32 * 7.31 + 0.5, z as f32 * 3.17 + 0.5)
}
