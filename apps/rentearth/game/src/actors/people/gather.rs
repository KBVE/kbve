//! Where the city's people stop: in twos, threes and fours stood facing one
//! another, and on the street's benches.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::citizens::Spots;
use super::{Bench, SEAT};
use crate::places::scene::{city_frame, data};

/// How many are stood in one place, and metres from its middle.
const ROUND: (u32, u32) = (2, 4);
const ABOUT: f32 = 0.75;
/// The pieces sat on: how far before its middle one sits, how high, where
/// along a side, and how many sides it has.
const SAT_ON: [(&str, f32, f32, &[f32], u32); 2] = [
    ("bench__sm_bench", 0.55, 0.58, &[-1.45, -0.55, 0.45, 1.4], 2),
    ("garden__sm_garden_04", 1.53, 0.57, &[-0.75, 0.55], 4),
];
/// Metres from a spot of the street within which a seat is one of its own.
const BESIDE: f32 = 12.0;
/// Metres before where one sits that their feet are.
const FEET: f32 = 0.5;
/// Seconds one settled stays: for good.
pub(super) const FOR_GOOD: f32 = 1e6;

/// One of the city's who is where it means to be, and goes on as any other
/// only when it is moved on.
#[derive(Component)]
pub(super) struct Settled;

/// Someone stood: where, and the way they face.
pub(super) struct Stood {
    pub(super) at: Vec2,
    pub(super) yaw: f32,
}

/// The way one faces to look along `to`.
fn facing(to: Vec2) -> f32 {
    crate::actors::figure::yaw_of(to.normalize_or(Vec2::Y))
}

/// `count` people stood about in groups on the street, each group at one of
/// its `places`.
pub(super) fn groups(
    spots: &Spots,
    mut places: impl Iterator<Item = Vec2>,
    count: usize,
    mix: impl Fn(u32, u32) -> f32,
) -> Vec<Stood> {
    let mut all = Vec::new();
    let mut nth = 0;
    while all.len() < count {
        let Some(middle) = places.next() else {
            break;
        };
        nth += 1;
        let many = ROUND.0 + (mix(nth, 31) * (ROUND.1 - ROUND.0 + 1) as f32) as u32;
        let from = mix(nth, 32) * TAU;
        let off = Vec2::from_angle(mix(nth, 33) * TAU) * mix(nth, 34) * 1.2;
        for k in 0..many {
            let turn = from + k as f32 * TAU / many as f32 + (mix(nth, 40 + k) - 0.5) * 0.4;
            let out = Vec2::from_angle(turn);
            let at = middle + off + out * (ABOUT + mix(nth, 50 + k) * 0.2);
            if spots.floor(at).is_some() {
                all.push(Stood {
                    at,
                    yaw: facing(-out) + (mix(nth, 60 + k) - 0.5) * 0.5,
                });
            }
        }
    }
    all
}

/// The street's own places to sit.
pub(super) fn seats(spots: &Spots) -> Vec<Bench> {
    let Some(data) = data() else {
        return Vec::new();
    };
    let frame = city_frame();
    let mut all = Vec::new();
    let sat_on = |piece: &str| SAT_ON.iter().find(|(named, ..)| piece == *named);
    let pieces: Vec<Vec3> = (data.placements.iter())
        .filter(|placed| sat_on(&placed.piece).is_some())
        .map(|placed| frame.transform_point(placed.at.translation))
        .collect();
    for placed in &data.placements {
        let Some((_, front, high, along, sides)) = sat_on(&placed.piece) else {
            continue;
        };
        let piece = frame.mul_transform(placed.at);
        if !spots.near(piece.translation.xz(), BESIDE) {
            continue;
        }
        for side in 0..*sides {
            let turn = Quat::from_rotation_y(side as f32 * TAU / *sides as f32);
            // One side against another piece's has nowhere for the feet.
            let feet = piece.transform_point(turn * Vec3::NEG_Z * (front + FEET));
            let against = |other: &Vec3| {
                other.distance(piece.translation) > 0.1 && other.distance(feet) < front + FEET
            };
            if pieces.iter().any(against) {
                continue;
            }
            for x in *along {
                let at = turn * Vec3::new(*x, high - SEAT.y, -front);
                let ahead = piece.rotation * turn * Vec3::NEG_Z;
                all.push(Bench {
                    at: piece.transform_point(at),
                    yaw: facing(ahead.xz()),
                    taken: true,
                });
            }
        }
    }
    all
}
