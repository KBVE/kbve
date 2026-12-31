//! Sweeps about all that stands in the valley, held to rapier's own controller.

use simbody3d::rapier3d::prelude::Collider;

use super::*;

/// Half of how wide and high something is, along its own axes.
fn half(c: &Collider) -> Vector {
    c.shape().compute_local_aabb().half_extents()
}

/// How far a body at `foot` is from something, all of which stands upright, or
/// how deep within it: reckoned here, as rapier's own answer is what is tried.
fn gap(c: &Collider, foot: Vector) -> f64 {
    let at = foot + Vector::new(0.0, HIGH / 2.0, 0.0);
    let to = [0, 1, 2].map(|k| f64::from(at[k]) - f64::from(c.translation()[k]));
    let q = c.position().rotation;
    let (n, w) = (f64::from(q.y), f64::from(q.w));
    let (sin, cos) = (2.0 * n * w, 1.0 - 2.0 * n * n);
    let half = half(c);
    let [x, z] = [to[0] * cos - to[2] * sin, to[0] * sin + to[2] * cos];
    let y = to[1].abs() - f64::from(half.y + HIGH / 2.0 - THICK);
    let [x, z] = if c.shape().as_cylinder().is_some() {
        [x.hypot(z) - f64::from(half.x), f64::MIN]
    } else {
        [x.abs() - f64::from(half.x), z.abs() - f64::from(half.z)]
    };
    let out = [x, y, z].map(|v| v.max(0.0));
    out[0].hypot(out[1]).hypot(out[2]) + x.max(y).max(z).min(0.0) - f64::from(THICK)
}

/// What rounding may make of a gap, metres.
const HAIR: f64 = 1.0e-4;

/// Sweeps one after the other from each place, as one walks on.
const ON: usize = 5;

/// Where a sweep begins and how fast it goes, and the draw it is of, or FREE or HELD.
type Start = (u64, Vector, Vector);

/// Places of which rapier's own gets a body off by a hair where a sweep is given up, and the way of one sweep, metres:
/// one under the ground, within a wall and a box by it, and three that touch something in the clear, of seeds 27, 23 and 25.
const LISTED: [(u64, [Vector; 2]); 4] = [
    (
        FREE,
        [
            Vector::new(34.46393, 0.85537153, 68.582344),
            Vector::new(-0.021909654, 0.0, -0.026216945),
        ],
    ),
    (
        HELD,
        [
            Vector::new(-13.663604, 7.3506517, 69.54789),
            Vector::new(0.0116928555, 0.036643732, -0.032103557),
        ],
    ),
    (
        FREE,
        [
            Vector::new(-12.831388, 7.229861, 69.71153),
            Vector::new(0.014285399, 0.0, 0.031036891),
        ],
    ),
    (
        HELD,
        [
            Vector::new(-14.747321, 3.3150525, 69.30828),
            Vector::new(0.02086725, 0.034086704, -0.027054),
        ],
    ),
];

/// In the seed's stead, of a listed place: one must walk off from there, or nobody gets off.
const FREE: u64 = 0;
const HELD: u64 = 1;

/// Deeper under the ground than this nobody is, metres.
const UNDER: f32 = 2.0;

/// Nearer than this a body touches something, metres.
const TOUCHES: f64 = 5.0e-4;

/// A sweep given up nearer than this to rapier's end lost nothing by it, metres.
const NEAR: f32 = 1.0e-3;

#[test]
fn a_body_goes_about_the_valley_as_rapiers_own_controller_has_it() {
    let land = Valley::baked();
    let solids = land.colliders();
    let mut starts: Vec<Start> = LISTED
        .map(|(seed, [foot, way])| (seed, foot, way / DT))
        .to_vec();
    // Two at each one's corners, one at each pair of sides, one over it.
    for (spot, seed) in (7u64..12).enumerate() {
        let mut own = seed;
        let mut within = |a: f32, b: f32| {
            own = own * 16_807 % 2_147_483_647;
            a + (b - a) * own as f32 / 2_147_483_647.0
        };
        for c in &solids {
            let size = half(c);
            let side = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
            let (mut u, mut v) = (within(-1.0, 1.0), within(-1.0, 1.0));
            if spot != 1 && spot != 4 {
                u = side(u);
            }
            if spot != 2 && spot != 4 {
                v = side(v);
            }
            let up = if spot == 4 {
                size.y + within(-0.1, 0.1) + OFF
            } else {
                within(-size.y - HIGH, size.y + 0.1)
            };
            // Trunks stand far into the ground and the sky, where nobody is.
            let up = up.clamp(-15.0, 3.0);
            let near = Vector::new(
                u * size.x + within(-0.2, 0.2),
                up,
                v * size.z + within(-0.2, 0.2),
            );
            let foot = c.position() * near;
            let way = within(0.0, std::f32::consts::TAU);
            let rises = if within(0.0, 1.0) < 0.3 {
                within(0.0, LEAP)
            } else {
                0.0
            };
            let speed = Vector::new(way.sin() * RUN, rises, way.cos() * RUN);
            if foot.y >= land.height(foot.x, foot.z) - UNDER {
                starts.push((seed, foot, speed));
            }
        }
    }
    let hands = std::thread::available_parallelism().map_or(1, usize::from);
    let share = starts.len().div_ceil(hands);
    let [all, hit, held, early, given_up, clear] = std::thread::scope(|scope| {
        let hands: Vec<_> = starts
            .chunks(share)
            .map(|starts| scope.spawn(|| goes_as_rapier_has_it(&land, &solids, starts)))
            .collect();
        hands.into_iter().fold([0; 6], |sum, hand| {
            let one = hand.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            std::array::from_fn(|k| sum[k] + one[k])
        })
    });
    println!(
        "{all} sweeps, {hit} against something, {given_up} given up, {held} of them elsewhere than rapier's and {clear} touching something in the clear; {early} more that it stops early"
    );
    assert!(hit > all / 2, "{hit} of {all} against something");
    // 97 to 145 in fifteen draws of five seeds, 7 to 81: rounding frees some of those inside two solids after more rounds.
    assert!(held < 220, "{held} of {all} given up too early");
    // 15 or 16 in the same draws, 15 of them from the listed places.
    assert!(clear < 30, "{clear} of {all} given up in the clear");
    // At most 5 in the same draws: rapier has a wall 100 m high be up to 8 mm nearer than it is.
    assert!(early * 20_000 < all, "{early} of {all} went another way");
}

/// How many sweeps, against something, given up elsewhere than rapier's, stopped early, given up in all and given up in the clear.
fn goes_as_rapier_has_it(land: &Valley, solids: &[Collider], starts: &[Start]) -> [usize; 6] {
    let mut physics = PhysicsWorld::new(config());
    physics.add_colliders((0, 0), solids.to_vec());
    let mut ch = physics.spawn_character(Vector::ZERO);
    let (mut all, mut hit, mut held, mut early, mut gave, mut clear) = (0, 0, 0, 0, 0, 0);
    for &(seed, mut foot, speed) in starts {
        let wanted = speed * DT;
        for _ in 0..ON {
            let theirs = physics.as_rapier_goes(&ch, foot, wanted);
            let before = physics.given_up();
            let mut sweep = physics.sweep(&ch);
            sweep.foot = foot;
            let moved = sweep.step_character_free(&mut ch, speed, DT);
            let given_up = physics.given_up() > before;
            let ours = (moved, ch.grounded());
            if theirs != ours {
                let [at, his, our] = [foot, foot + theirs.0, foot + ours.0];
                let said =
                    format!("seed {seed}: {theirs:?} is {ours:?} from {foot:?} by {wanted:?}");
                let (mut inside, mut stays, mut touches) = (false, false, false);
                for c in solids {
                    let [from, his, our] = [at, his, our].map(|foot| gap(c, foot));
                    inside |= from < 0.0;
                    touches |= our < TOUCHES;
                    let only_ours = our < -HAIR && his >= -HAIR;
                    // Who began within it may be left there, but no deeper, and gets off if they do from where rapier's has them.
                    assert!(
                        !only_ours || from < -HAIR && our >= from - HAIR,
                        "{said}: only ours is inside, {our} m from {from} m"
                    );
                    stays |= only_ours;
                    assert!(
                        our >= from.min(his).min(0.0) - HAIR,
                        "{said}: {our} m within, deeper than both {from} m and {his} m"
                    );
                    assert!(
                        given_up || our >= from.min(f64::from(OFF)) - HAIR,
                        "{said}: {our} m off"
                    );
                }
                if given_up && !inside {
                    assert!(
                        touches || (our - his).length() < NEAR,
                        "{said}: given up in the clear"
                    );
                    clear += 1;
                }
                if stays || (given_up && !inside) {
                    let [from, his, now] = [at, his, our]
                        .map(|at| [false, true].map(|jump| gets_off(&physics, land, ch, at, jump)));
                    let any = |[walks, leaps]: [bool; 2]| walks || leaps;
                    // Who was held already may stay so.
                    assert!(
                        any(now) || !any(his) || !any(from),
                        "{said}: only ours is stuck"
                    );
                    // One who leaps may get off without the controller.
                    assert!(now[0] || seed != FREE, "{said}: nobody walks off");
                }
                let by = (theirs.0 - ours.0).length();
                assert!(given_up || (by < 0.01 && theirs.1 == ours.1), "{said}");
                *if given_up { &mut held } else { &mut early } += 1;
            }
            all += 1;
            gave += usize::from(given_up);
            hit += usize::from(moved != wanted);
            foot += moved;
        }
    }
    [all, hit, held, early, gave, clear]
}

/// Whether one gets half a metre from a place within two seconds, as the zone moves them, walking or leaping any of sixteen ways.
pub(super) fn gets_off(
    physics: &PhysicsWorld,
    land: &Valley,
    ch: CharacterHandle,
    from: Vector,
    jump: bool,
) -> bool {
    (0..16).any(|n| {
        let way = n as f32 * std::f32::consts::TAU / 16.0;
        let input = Input {
            x: way.sin(),
            z: way.cos(),
            jump,
            ..Input::default()
        };
        let (mut ch, mut rise) = (ch, Rise(None));
        let mut sweep = physics.sweep(&ch);
        sweep.foot = from;
        (0..TICK_HZ * 2).any(|_| {
            if jump && rise.0.is_none() && shut(physics, land, sweep.foot) {
                rise.0 = Some(HEAVE);
            }
            stride(&input, &mut rise, &mut ch, &mut sweep, physics, land);
            super::gap(sweep.foot, from) > 0.5
        })
    })
}
