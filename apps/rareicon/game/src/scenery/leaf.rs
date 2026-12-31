//! Leaf canopies. The atlas bakes ramp steps and reach rather than colours, so
//! a [`Season`] of two floats recolours the whole year from one texture.
//! Split into [`BANDS`] by height because the top of a tree sways and the trunk
//! does not.
use bevy::prelude::*;

use crate::scenery::tree::{
    self, Build, CANVAS_HEIGHT, CANVAS_WIDTH, LIGHT_2D, base, branches, lerp, noise, on_canvas,
};
use crate::world::terrain::hash;
use rareicon_world::props::shape_of;

// --- Palette ---

pub const LEAF_GLOW: [u8; 3] = [214, 226, 138];
pub const LEAF_SUN: [u8; 3] = [168, 198, 100];
pub const LEAF_LIT: [u8; 3] = [106, 138, 64];
pub const LEAF: [u8; 3] = [72, 106, 70];
pub const LEAF_SHADE: [u8; 3] = [40, 72, 73];
pub const LEAF_DEEP: [u8; 3] = [18, 37, 45];

pub const TONES: usize = 6;

pub const SUMMER: [[u8; 3]; TONES] = [LEAF_GLOW, LEAF_SUN, LEAF_LIT, LEAF, LEAF_SHADE, LEAF_DEEP];

/// Share of the crown per ramp step. The light end is kept thin on purpose:
/// much more glow and the tree reads as a bush with a lamp in it.
pub const MIX: [f32; TONES] = [0.02, 0.08, 0.22, 0.33, 0.24, 0.11];

pub const AUTUMN: [[u8; 3]; TONES] = [
    [238, 204, 122],
    [206, 160, 70],
    [176, 128, 54],
    [134, 85, 45],
    [86, 54, 45],
    [38, 27, 32],
];

/// Ramp steps that only the crown's structure may hand out; detail marks must
/// not promote into them or the brightest paint lands at random.
pub const LIGHT_END: usize = 1;

fn darker(tone: usize) -> usize {
    (tone + 1).min(TONES - 1)
}

// --- Massing ---

const SQUASH_VARY: f32 = 0.34;

const CLUMP_VARY: f32 = 0.60;

#[derive(Clone, Copy, Debug)]
pub struct Clump {
    pub at: Vec2,
    pub radius: f32,
    pub squash: f32,
    pub band: usize,
    pub mass: usize,
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub role: Role,
    pub seed: u32,
}

/// Tufts are kept by being joined to the crown, not by claiming to stand on
/// wood; only anchors hold a loose piece up in [`clean`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    Anchor,
    #[allow(
        dead_code,
        reason = "the parts a leaf hangs from, whether or not one is drawn there"
    )]
    Lobe,
    Tip,
}

struct Foliage {
    clump: f32,
    squash: f32,
    lobe: f32,
    gappy: f32,
}

impl Foliage {
    fn of(build: Build) -> Self {
        match build {
            Build::Spreading => Foliage {
                clump: 1.0,
                squash: 0.78,
                lobe: 1.0,
                gappy: 1.0,
            },
            Build::Upright => Foliage {
                clump: 0.82,
                squash: 0.90,
                lobe: 1.25,
                gappy: 1.30,
            },
        }
    }
}

/// Leaf hangs off terminal growth; anchoring on heavy limbs left bare twigs
/// outside the canopy.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by tests, not read by the game")
)]
fn tips(drawing: u32) -> Vec<LeafSite> {
    let limbs = branches(drawing);
    limbs
        .iter()
        .filter(|limb| terminal(limb, &limbs))
        .map(|limb| LeafSite {
            at: along_limb(limb, 1.0),
            wood: limb.tip_radius.max(TIP_WOOD_LEAST),
            mass: 0,
        })
        .collect()
}

pub fn clumps(drawing: u32) -> Vec<Clump> {
    crown(drawing).0
}

/// Crown built from every shoot's sprigs (pipe model, phyllotaxis,
/// self-pruning via [`shaded_out`]); the masses are what those overlap into.
fn crown(drawing: u32) -> (Vec<Clump>, Vec<LeafSite>) {
    let habit = tree::habit(drawing);
    let foliage = Foliage::of(habit.build());
    let seed = shape_of(drawing)
        .wrapping_mul(2_654_435_761)
        .wrapping_add(17);

    let limbs = branches(drawing);
    let mut found: Vec<Clump> = Vec::new();
    let mut sites: Vec<LeafSite> = Vec::new();

    let bole = tree::trunk(drawing).foot_radius.max(0.5);
    for limb in limbs.iter() {
        let long = length_of(limb);
        let ending = terminal(limb, &limbs);

        let nodes = ((long * SHOOT_LEAFS) / INTERNODE).floor() as i32;
        for node in 0..=nodes.max(0) {
            let along = (1.0 - node as f32 * INTERNODE / long).clamp(0.0, 1.0);
            let wood =
                lerp(limb.foot_radius, limb.tip_radius, along.powf(limb.taper)).max(TIP_WOOD_LEAST);
            if wood > bole * LEAFY_WOOD {
                continue;
            }
            let on = along_limb(limb, along);
            let ahead = along_limb(limb, (along + NODE_AHEAD).min(1.0));
            let behind = along_limb(limb, (along - NODE_AHEAD).max(0.0));
            let step = INTERNODE * 0.5;
            hang(
                &mut found,
                &mut sites,
                on - (ahead - behind).normalize_or(Vec2::NEG_Y) * step,
                on,
                wood,
                seed ^ hash(spot(on)),
                node as f32 * GOLDEN_ANGLE,
                &foliage,
            );
        }

        let _ = ending;
    }

    if found.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // The masses only cut the crown into sway groups, one quad each; the atlas
    // has rows for [`MASSES_MOST`] of them.
    let want = MASSES_LEAST + (habit.age() * (MASSES_MOST - MASSES_LEAST) as f32).round() as usize;
    let groups = gather(&mut sites, want, seed, foliage.squash, mass_foot(drawing));
    let middles: Vec<Vec2> = groups.iter().flatten().map(|(at, _)| *at).collect();
    for clump in &mut found {
        clump.mass = middles
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.distance_squared(clump.at)
                    .total_cmp(&b.distance_squared(clump.at))
            })
            .map(|(mass, _)| mass)
            .unwrap_or(0);
    }

    (banded(found), sites)
}

#[allow(clippy::too_many_arguments)]
fn hang(
    found: &mut Vec<Clump>,
    sites: &mut Vec<LeafSite>,
    foot: Vec2,
    tip: Vec2,
    wood: f32,
    seed: u32,
    turned: f32,
    foliage: &Foliage,
) {
    let long = foot.distance(tip).max(1.0);
    let runs = (tip - foot).normalize_or(Vec2::NEG_Y);
    let side = Vec2::new(-runs.y, runs.x);
    let nodes = ((long * SHOOT_LEAFS) / INTERNODE).floor() as i32;

    for node in 0..=nodes.max(0) {
        if found.len() >= MOST_CLUMPS {
            return;
        }
        let back = node as f32 * INTERNODE;
        let along = (1.0 - back / long).clamp(0.0, 1.0);
        let on = foot.lerp(tip, along);
        let seed = seed ^ hash(spot(on)) ^ (node as u32).wrapping_mul(0x9E37_79B9);
        let sprig = (PIPE_LEAF * wood * foliage.clump).max(SPRIG_LEAST);

        // Decussate pairs: one leaf per node draws a shoot as a narrow column at this
        // size; a pair fills the shoot's width.
        let turn = turned + node as f32 * DECUSSATE;
        for hand in [1.0f32, -1.0] {
            let turn = turn
                + if hand > 0.0 {
                    0.0
                } else {
                    std::f32::consts::PI
                };
            let at = on
                + side * (turn.cos() * sprig * SPRIG_STANDS)
                + runs * (turn.sin() * sprig * SPRIG_ALONG);

            // Thin wood of a low-sweeping tree reaches the ground; no leaf in the dirt.
            if at.y + sprig >= base().y - LEAF_CLEARS {
                continue;
            }

            push(
                found,
                at,
                sprig,
                0,
                Role::Tip,
                seed ^ hand.to_bits(),
                foliage,
            );
        }
        sites.push(LeafSite {
            at: on,
            wood,
            mass: 0,
        });
    }
}

fn length_of(limb: &tree::Growth) -> f32 {
    limb.points
        .windows(2)
        .map(|step| step[0].distance(step[1]))
        .sum::<f32>()
        .max(1.0)
}

/// Golden angle; kept for the twigs' start angle.
const GOLDEN_ANGLE: f32 = 2.399_963_2;

const DECUSSATE: f32 = std::f32::consts::FRAC_PI_2;

/// Node spacing along a shoot, in canvas pixels.
const INTERNODE: f32 = 2.4;
const SHOOT_LEAFS: f32 = 0.78;

const NODE_AHEAD: f32 = 0.06;

/// In canvas pixels above the tree's foot.
const LEAF_CLEARS: f32 = 6.0;

/// Against the bole's girth.
const LEAFY_WOOD: f32 = 0.30;

/// Pipe model: leaf area goes as the stem radius squared, so the sprig's
/// radius goes as the stem's.
const PIPE_LEAF: f32 = 8.0;

/// Canvas pixels; the end of a twig rounds to nothing.
const SPRIG_LEAST: f32 = 2.4;

const SPRIG_STANDS: f32 = 1.3;
const SPRIG_ALONG: f32 = 0.35;

#[derive(Clone, Copy)]
struct LeafSite {
    at: Vec2,
    wood: f32,
    mass: usize,
}

/// Canvas pixels.
const TIP_WOOD_LEAST: f32 = 0.5;

fn gather(
    sites: &mut [LeafSite],
    want: usize,
    seed: u32,
    squash: f32,
    foot: f32,
) -> Vec<Option<(Vec2, f32)>> {
    // Ordered by position, not `branches` order, so gathering is deterministic.
    sites.sort_by_key(|site| hash(spot(site.at) ^ IVec2::splat(seed as i32)));

    // Farthest-point seeding spreads masses over the crown.
    let count = want.clamp(1, sites.len());
    let mut centres: Vec<Vec2> = vec![sites[0].at];
    while centres.len() < count {
        let Some(next) = sites
            .iter()
            .max_by(|a, b| apart(&centres, a.at).total_cmp(&apart(&centres, b.at)))
            .map(|site| site.at)
        else {
            break;
        };
        centres.push(next);
    }

    for site in sites.iter_mut() {
        site.mass = centres
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.distance_squared(site.at)
                    .total_cmp(&b.distance_squared(site.at))
            })
            .map(|(mass, _)| mass)
            .unwrap_or(0);
    }

    (0..centres.len())
        .map(|mass| measured(sites, mass, squash, foot))
        .collect()
}

fn apart(centres: &[Vec2], at: Vec2) -> f32 {
    centres
        .iter()
        .map(|centre| centre.distance_squared(at))
        .fold(f32::MAX, f32::min)
}

fn measured(sites: &[LeafSite], mass: usize, squash: f32, foot: f32) -> Option<(Vec2, f32)> {
    let mine = || sites.iter().filter(|site| site.mass == mass);
    let count = mine().count();
    if count == 0 {
        return None;
    }
    let at = mine().map(|site| site.at).sum::<Vec2>() / count as f32;
    // Reach is measured in the squashed frame, at the narrowest jitter `push` can
    // give, or tips above the mass stand outside the leaf.
    let tall = (squash * (1.0 - SQUASH_VARY * 0.5)).max(0.2);
    let reach = mine()
        .map(|site| {
            let off = site.at - at;
            Vec2::new(off.x, off.y / tall).length()
        })
        .fold(0.0, f32::max);
    // Capped: one straggling cluster would otherwise turn the canopy into a slab.
    let wood = mine().map(|site| site.wood).sum::<f32>().sqrt();
    Some((
        at,
        foot + reach.min(MASS_REACH) * MASS_SPAN + wood * MASS_PER_WOOD,
    ))
}

fn spot(at: Vec2) -> IVec2 {
    IVec2::new(at.x.round() as i32, at.y.round() as i32)
}

const MASSES_LEAST: usize = 3;
pub const MASSES_MOST: usize = 7;

const MASS_FOOT: f32 = 8.0;

/// And what it is on a seedling. A clump of leaf is a handful of twigs' worth,
/// so it grows with the tree: at the veteran's figure a sprout wears a canopy
/// wider than it is tall.
const MASS_FOOT_LEAST: f32 = 2.2;

/// The smallest clump this tree's twigs carry.
fn mass_foot(drawing: u32) -> f32 {
    lerp(
        MASS_FOOT_LEAST,
        MASS_FOOT,
        tree::habit(drawing).age().sqrt(),
    )
}

const MASS_SPAN: f32 = 1.0;

/// Canvas pixels.
const MASS_REACH: f32 = 18.0;

const MASS_PER_WOOD: f32 = 3.0;

/// Inferred from geometry (no limb leaves from its tip) because
/// [`tree::Growth`] carries no parent id.
fn terminal(limb: &tree::Growth, limbs: &[tree::Growth]) -> bool {
    let tip = along_limb(limb, 1.0);
    !limbs.iter().any(|other| {
        !std::ptr::eq(limb, other) && along_limb(other, 0.0).distance(tip) < CARRIED_ON
    })
}

/// Tight: continuations spawn exactly on the parent tip, and any looser turns
/// real ends into bare twigs.
const CARRIED_ON: f32 = 1.0;

const MOST_CLUMPS: usize = 5000;

fn along_limb(limb: &tree::Growth, along: f32) -> Vec2 {
    let last = limb.points.len() - 1;
    let at = (along * last as f32).clamp(0.0, last as f32);
    let step = at.floor() as usize;
    limb.points[step].lerp(limb.points[(step + 1).min(last)], at - step as f32)
}

fn push(
    found: &mut Vec<Clump>,
    at: Vec2,
    radius: f32,
    mass: usize,
    role: Role,
    seed: u32,
    foliage: &Foliage,
) {
    let squash = foliage.squash * (1.0 + (noise(seed, 7) - 0.5) * SQUASH_VARY);
    // The furthest `massed` can draw below the centre, per unit of radius. A
    // clump on a limb sweeping low put its skirt in the dirt.
    let down =
        squash * (1.0 + LOBE * foliage.lobe) * (1.0 - MASS_UNDER) * (1.0 + BARB) * FRINGE_OUT;
    let room = (base().y - 1.0 - at.y).max(0.0) / down;
    found.push(Clump {
        at,
        radius: (radius * (1.0 + (noise(seed, 3) - 0.5) * CLUMP_VARY)).min(room),
        squash,
        // Filled in once the height of the crown is known. See [`banded`].
        band: 0,
        mass,
        role,
        seed,
    });
}

/// Five rather than three: three bands read as the crown tearing at the seams
/// rather than bending.
pub const BANDS: usize = 5;

fn banded(mut clumps: Vec<Clump>) -> Vec<Clump> {
    let Some(high) = clumps
        .iter()
        .map(|clump| clump.at.y)
        .reduce(f32::min)
        .filter(|_| !clumps.is_empty())
    else {
        return clumps;
    };
    let low = clumps
        .iter()
        .map(|clump| clump.at.y)
        .fold(f32::MIN, f32::max);
    // The canvas runs down, so `high` is the smaller number.
    let span = (low - high).max(1.0);
    for clump in &mut clumps {
        let up = (low - clump.at.y) / span;
        clump.band = ((up * BANDS as f32) as usize).min(BANDS - 1);
    }
    clumps
}

#[derive(Clone, Copy, Debug)]
pub struct Sprig {
    pub mass: usize,
    /// `0` at the heart of the piece that drew it, `1` on its fringe. The year
    /// grows along this; a depth across the whole canopy cuts crescents.
    pub out: f32,
}

pub type Canopy = Vec<Option<Sprig>>;

/// Fraction of the clump's width.
const LOBE: f32 = 0.20;

const LOBE_LEAST: f32 = 2.5;

const LOBE_ROUNDS: i32 = 2;

fn lobed(seed: u32, angle: f32, lobe: f32) -> f32 {
    let mut cut = 0.0;
    for round in 0..LOBE_ROUNDS {
        let rate = LOBE_LEAST * (1 << round) as f32;
        let phase = noise(seed, 40 + round) * std::f32::consts::TAU;
        cut += (angle * rate + phase).sin() / (1 << round) as f32;
    }
    // The rounds sum to about twice the first one's amplitude; brought back to
    // `-1..1` before scaling.
    1.0 + cut * 0.5 * LOBE * lobe
}

const FRINGE_AT: f32 = 0.93;

const FRINGE_OUT: f32 = 1.04;

fn speck(seed: u32, x: i32, y: i32) -> f32 {
    // Rolled per block so the fringe thins in lumps, not single pixels.
    let block = IVec2::new(x.div_euclid(SPECK_BLOCK), y.div_euclid(SPECK_BLOCK));
    hash(block ^ IVec2::splat(seed as i32)) as f32 / u32::MAX as f32
}

/// Pixels.
const SPECK_BLOCK: i32 = 2;

/// Run direction is chosen per patch: one direction per crown or per tree
/// read as banding.
fn dash(seed: u32, x: i32, y: i32) -> f32 {
    let patch = IVec2::new(x.div_euclid(DASH_PATCH), y.div_euclid(DASH_PATCH));
    let run = match hash(patch ^ IVec2::splat(seed as i32 ^ 0x2545)) % 3 {
        0 => IVec2::new(x.div_euclid(DASH_RUN), y),
        1 => IVec2::new((x + y).div_euclid(DASH_RUN), y - x),
        _ => IVec2::new((x - y).div_euclid(DASH_RUN), x + y),
    };
    hash(run ^ IVec2::splat(seed as i32)) as f32 / u32::MAX as f32
}

/// Canvas pixels.
const DASH_PATCH: i32 = 12;

/// Pixels.
const DASH_RUN: i32 = 3;

const SPRAY_SHARE: f32 = 0.18;
const SPRAY_SCALE: f32 = 10.0;
const SPRAY_QUIET: f32 = 0.62;
const SPRAY_OPEN: f32 = 0.65;

fn massed(clumps: &[Clump], lobe: f32, seed: u32) -> Canopy {
    let pixels = (CANVAS_WIDTH * CANVAS_HEIGHT) as usize;
    let mut canopy: Canopy = vec![None; pixels];
    let mut held = vec![f32::MAX; pixels];

    for clump in clumps {
        let reach = clump.radius * (1.0 + LOBE * lobe) * FRINGE_OUT;
        let from = (clump.at - Vec2::splat(reach)).floor();
        let to = (clump.at + Vec2::splat(reach)).ceil();

        for y in from.y as i32..=to.y as i32 {
            for x in from.x as i32..=to.x as i32 {
                if !on_canvas(x, y) {
                    continue;
                }
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let off = at - clump.at;
                let warped = Vec2::new(off.x, off.y / clump.squash);
                let turn = warped.y.atan2(warped.x);
                let rim = clump.radius
                    * lobed(clump.seed, turn, lobe)
                    * profile(turn)
                    * barbed(clump.seed, turn);
                let out = warped.length() / rim.max(0.5);
                if out > FRINGE_OUT {
                    continue;
                }
                let dense = ((FRINGE_OUT - out) / (FRINGE_OUT - FRINGE_AT)).clamp(0.0, 1.0);
                if speck(seed, x, y) > dense {
                    continue;
                }

                let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
                if out < held[spot] {
                    held[spot] = out;
                    canopy[spot] = Some(Sprig {
                        mass: clump.mass,
                        // Filled in by `grown` once the canopy is cut.
                        out: 0.0,
                    });
                }
            }
        }
    }

    canopy
}

/// Distance back to the nearest twig across the whole tree, normalised. Measured
/// per tree rather than per mass, or a mass whose wood is far off opens first
/// and leaves a ring with nothing under it. Walked through the leaf rather than
/// across the air, and never nearer than the leaf it was reached through: a
/// piece that a gap or a fringe cut off from its twig opened on nothing.
fn grown(canopy: &mut Canopy, sites: &[LeafSite], seed: u32) {
    if sites.is_empty() {
        return;
    }
    let wide = CANVAS_WIDTH as i32;
    let mut from = vec![f32::MAX; canopy.len()];
    let mut twig = vec![Vec2::ZERO; canopy.len()];
    let mut parent = vec![None; canopy.len()];
    let mut ahead = std::collections::BinaryHeap::new();

    // Rooted only in leaf touching the twig.
    let reach = ON_THE_TWIG.ceil() as i32;
    for site in sites {
        let middle = spot(site.at);
        for y in middle.y - reach..=middle.y + reach {
            for x in middle.x - reach..=middle.x + reach {
                if !on_canvas(x, y) {
                    continue;
                }
                let spot = (y * wide + x) as usize;
                let near = site.at.distance(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                if canopy[spot].is_some() && near < ON_THE_TWIG && near < from[spot] {
                    from[spot] = near;
                    twig[spot] = site.at;
                    ahead.push(std::cmp::Reverse((near.to_bits(), spot)));
                }
            }
        }
    }

    let mut order = Vec::with_capacity(canopy.len());
    let mut done = vec![false; canopy.len()];
    while let Some(std::cmp::Reverse((_, spot))) = ahead.pop() {
        if done[spot] {
            continue;
        }
        done[spot] = true;
        order.push(spot);
        let (x, y) = (spot as i32 % wide, spot as i32 / wide);
        // Side-on only, since a patch of leaf is one piece side-on. Measured to
        // the twig it was reached from, so the front stays round.
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if !on_canvas(nx, ny) {
                continue;
            }
            let next = (ny * wide + nx) as usize;
            if done[next] || canopy[next].is_none() {
                continue;
            }
            let far = twig[spot]
                .distance(Vec2::new(nx as f32 + 0.5, ny as f32 + 0.5))
                .max(from[spot]);
            if far < from[next] {
                from[next] = far;
                twig[next] = twig[spot];
                parent[next] = Some(spot);
                ahead.push(std::cmp::Reverse((far.to_bits(), next)));
            }
        }
    }

    let furthest = order.iter().map(|spot| from[*spot]).fold(1.0f32, f32::max);
    let mut value = vec![furthest; canopy.len()];
    for spot in order {
        let at = Vec2::new(
            (spot as i32 % wide) as f32 + 0.5,
            (spot as i32 / wide) as f32 + 0.5,
        );
        // Chewed into long fronds, never outward (that throws leaf clear of its
        // twig), and deeper towards the ends so sprays taper.
        let out = (from[spot] / FROND_TAPER).clamp(0.0, 1.0);
        let bite = fronds(
            seed ^ 0x1EAF,
            at,
            at - twig[spot],
            Vec2::new(FROND_LONG, FROND_THIN),
        ) * FROND_BITE
            * out;
        value[spot] = (from[spot] + bite).max(parent[spot].map_or(0.0, |up| value[up]));
    }

    // On the steps of the byte the atlas carries it in. Between two, the CPU
    // opened a sprig a step before the shader did, and the ring drew over it.
    let steps = u8::MAX as f32;
    for (spot, sprig) in canopy.iter_mut().enumerate() {
        if let Some(sprig) = sprig {
            sprig.out = ((value[spot] / furthest).clamp(0.0, 1.0) * steps).round() / steps;
        }
    }
}

/// Spray length, width, deepest cut and full-depth reach, in canvas pixels.
/// Long against thin is what reads as leaf; a round-noise rim reads as lumps.
const FROND_LONG: f32 = 7.0;
const FROND_THIN: f32 = 1.5;
const FROND_BITE: f32 = 6.0;
const FROND_TAPER: f32 = 9.0;

/// Canvas pixels: one step, diagonal included.
const ON_THE_TWIG: f32 = 1.5;

/// The rim cut into [`BARB_RATE`] triangular sprays; bumps read as lumps.
fn barbed(seed: u32, turn: f32) -> f32 {
    let step = turn * BARB_RATE / std::f32::consts::TAU;
    let which = step.floor();
    let along = step - which;
    // Its own height, so the rim is not a comb.
    let high = noise(seed ^ 0xBA48, which as i32 * 2 + 1);
    1.0 + BARB * high * (1.0 - (2.0 * along - 1.0).abs())
}

const BARB_RATE: f32 = 20.0;
const BARB: f32 = 0.34;

fn profile(turn: f32) -> f32 {
    // Canvas `y` runs down, so this is `1` straight up and `-1` straight down.
    let up = -turn.sin();
    1.0 - MASS_CROWN * up.max(0.0).powi(2) - MASS_UNDER * (-up).max(0.0).powi(2)
}

const MASS_CROWN: f32 = 0.24;

const MASS_UNDER: f32 = 0.14;

const GAP_SHARE: f32 = 0.07;

/// Canvas pixels.
const GAP_SCALE: Vec2 = Vec2::new(13.0, 7.0);

/// Pixels from the crown's outline.
const GAP_EDGE: i32 = 4;

const GAPS_OVER_WOOD: f32 = 2.6;

/// Canvas pixels, and the limb girth against the bole that counts.
const WOOD_CLEAR: f32 = 7.0;
const WOOD_HEAVY: f32 = 0.22;

/// Self-pruning: sprigs buried in the crown drop, making the crown a shell.
/// A sprig is kept if it can see out or is among the [`SHELL_KEEPS`] furthest
/// out of its sway group, since an empty group takes its quad with it.
fn shaded_out(clumps: Vec<Clump>, shut: &[f32]) -> Vec<Clump> {
    // Ranked rather than thresholded: the figure saturates in a full crown, and a
    // fixed line left a tree of bare sticks.
    let mut order: Vec<(f32, usize)> = clumps
        .iter()
        .enumerate()
        .map(|(which, clump)| {
            let at = spot(clump.at);
            let shut = if on_canvas(at.x, at.y) {
                shut[(at.y * CANVAS_WIDTH as i32 + at.x) as usize]
            } else {
                1.0
            };
            (shut, which)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shell = ((order.len() as f32) * SHELL_SHARE).round() as usize;
    let held: Vec<usize> = order
        .into_iter()
        .take(shell.max(1))
        .map(|(_, which)| which)
        .collect();

    // Every sway group keeps a few, so no band empties out.
    let mut kept = vec![false; clumps.len()];
    for which in held {
        kept[which] = true;
    }
    for mass in 0..clumps.iter().map(|clump| clump.mass + 1).max().unwrap_or(0) {
        let mut mine: Vec<usize> = (0..clumps.len())
            .filter(|which| clumps[*which].mass == mass)
            .collect();
        if mine.iter().any(|which| kept[*which]) {
            continue;
        }
        mine.sort_by_key(|which| clumps[*which].at.y as i32);
        for which in mine.into_iter().take(SHELL_KEEPS) {
            kept[which] = true;
        }
    }

    clumps
        .into_iter()
        .zip(kept)
        .filter(|(_, kept)| *kept)
        .map(|(clump, _)| clump)
        .collect()
}

const SHELL_SHARE: f32 = 0.62;

const SHELL_KEEPS: usize = 3;

fn over_wood(drawing: u32, canopy: &Canopy) -> Vec<f32> {
    let bole = tree::trunk(drawing).foot_radius.max(0.5);
    let heavy: Vec<Vec2> = branches(drawing)
        .iter()
        .filter(|limb| limb.foot_radius > bole * WOOD_HEAVY)
        .flat_map(|limb| limb.points.clone())
        .collect();

    let mut over = vec![0.0f32; canopy.len()];
    if heavy.is_empty() {
        return over;
    }
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            if canopy[spot].is_none() {
                continue;
            }
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let near = heavy
                .iter()
                .map(|point| point.distance(at))
                .fold(f32::MAX, f32::min);
            over[spot] = (1.0 - near / WOOD_CLEAR).clamp(0.0, 1.0);
        }
    }
    over
}

fn field(seed: u32, at: Vec2, scale: f32) -> f32 {
    stretched(seed, at, Vec2::splat(scale))
}

/// Noise read in a frame turned along `along`, so strokes run that way.
fn fronds(seed: u32, at: Vec2, along: Vec2, scale: Vec2) -> f32 {
    let along = along.normalize_or(Vec2::NEG_Y);
    let across = Vec2::new(-along.y, along.x);
    let turned = Vec2::new(at.dot(along), at.dot(across));
    stretched(seed, turned, scale)
}

/// Smooth field folded into ridges, so each spray has a lit spine and a shaded
/// gap; the second, finer layer reads as leaves.
fn sprays(seed: u32, at: Vec2, along: Vec2) -> f32 {
    let ridge = |value: f32| 1.0 - (value * 2.0 - 1.0).abs();
    let runs = Vec2::new(SPRAY_LONG, SPRAY_THIN);
    let spine = ridge(fronds(seed, at, along, runs));
    let leaves = ridge(fronds(seed ^ 0x2C1D, at * SPRAY_FINE, along, runs));
    lerp(spine, leaves, SPRAY_LEAVES)
}

/// Its own scale, not the year's: at this scale the growing front would chew
/// a spray off its twig.
const SPRAY_LONG: f32 = 9.0;
const SPRAY_THIN: f32 = 1.1;

const SPRAY_FINE: f32 = 2.6;
const SPRAY_LEAVES: f32 = 0.30;

const SPRAY_FOLLOWS_SUN: f32 = 0.55;

fn stretched(seed: u32, at: Vec2, scale: Vec2) -> f32 {
    let cell = at / scale;
    let corner = cell.floor();
    let t = cell - corner;
    // Smoothstep, so there are no seams where four samples meet.
    let ease = t * t * (Vec2::splat(3.0) - 2.0 * t);

    let sample = |dx: i32, dy: i32| {
        let spot = IVec2::new(corner.x as i32 + dx, corner.y as i32 + dy);
        hash(spot ^ IVec2::splat(seed as i32)) as f32 / u32::MAX as f32
    };

    let top = lerp(sample(0, 0), sample(1, 0), ease.x);
    let bottom = lerp(sample(0, 1), sample(1, 1), ease.x);
    lerp(top, bottom, ease.y)
}

fn clean(canopy: &mut Canopy, anchors: &[Vec2]) {
    // A majority pass: specks off, pinholes closed.
    let before = canopy.clone();
    for y in 1..CANVAS_HEIGHT as i32 - 1 {
        for x in 1..CANVAS_WIDTH as i32 - 1 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            let mut around = Vec::with_capacity(8);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let beside = ((y + dy) * CANVAS_WIDTH as i32 + x + dx) as usize;
                    if let Some(sprig) = before[beside] {
                        around.push(sprig);
                    }
                }
            }
            match (before[spot], around.len()) {
                (Some(_), 0..=1) => canopy[spot] = None,
                (None, 7..=8) => canopy[spot] = around.first().copied(),
                _ => {}
            }
        }
    }

    let mut seen = vec![false; canopy.len()];
    let mut pieces: Vec<Vec<usize>> = Vec::new();
    let mut walk: Vec<usize> = Vec::new();
    for start in 0..canopy.len() {
        if seen[start] || canopy[start].is_none() {
            continue;
        }
        let mut piece = Vec::new();
        walk.clear();
        walk.push(start);
        seen[start] = true;
        while let Some(spot) = walk.pop() {
            piece.push(spot);
            let (x, y) = (
                (spot % CANVAS_WIDTH as usize) as i32,
                (spot / CANVAS_WIDTH as usize) as i32,
            );
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if !on_canvas(nx, ny) {
                    continue;
                }
                let beside = (ny * CANVAS_WIDTH as i32 + nx) as usize;
                if !seen[beside] && canopy[beside].is_some() {
                    seen[beside] = true;
                    walk.push(beside);
                }
            }
        }
        pieces.push(piece);
    }

    let biggest = pieces
        .iter()
        .enumerate()
        .max_by_key(|(_, piece)| piece.len())
        .map(|(which, _)| which);
    for (which, piece) in pieces.iter().enumerate() {
        if Some(which) == biggest {
            continue;
        }
        let held = piece.iter().any(|spot| {
            let at = Vec2::new(
                (spot % CANVAS_WIDTH as usize) as f32 + 0.5,
                (spot / CANVAS_WIDTH as usize) as f32 + 0.5,
            );
            anchors.iter().any(|anchor| anchor.distance(at) < HELD_UP)
        });
        if !held {
            for spot in piece {
                canopy[*spot] = None;
            }
        }
    }
}

/// Canvas pixels.
const HELD_UP: f32 = 6.0;

fn open(canopy: &mut Canopy, seed: u32, gappy: f32, over_wood: &[f32]) {
    let before = canopy.clone();
    let share = (GAP_SHARE * gappy).min(0.85);

    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            if before[spot].is_none() {
                continue;
            }
            // Well inside the crown: a hole on the outline only chews the silhouette.
            let inside = [(GAP_EDGE, 0), (-GAP_EDGE, 0), (0, GAP_EDGE), (0, -GAP_EDGE)]
                .iter()
                .all(|(dx, dy)| {
                    let (nx, ny) = (x + dx, y + dy);
                    on_canvas(nx, ny) && before[(ny * CANVAS_WIDTH as i32 + nx) as usize].is_some()
                });
            if !inside {
                continue;
            }
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            // Opened wider over heavy wood: a real crown shows sky and branch there, and
            // evenly closed leaf reads as a cloud sitting over a tree.
            let here = share * (1.0 + over_wood[spot] * GAPS_OVER_WOOD);
            if stretched(seed, at, GAP_SCALE) < here.min(0.9) {
                canopy[spot] = None;
            }
        }
    }
}

fn cavity(canopy: &Canopy) -> Vec<f32> {
    let toward = LIGHT_2D.normalize_or(Vec2::NEG_Y);
    let steps = CAVITY_REACH.ceil() as i32;
    let mut shut = vec![0.0; canopy.len()];

    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            if canopy[spot].is_none() {
                continue;
            }
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let mut met = 0.0;
            for step in 1..=steps {
                let on = at + toward * step as f32;
                let (sx, sy) = (on.x as i32, on.y as i32);
                if !on_canvas(sx, sy) {
                    break;
                }
                if canopy[(sy * CANVAS_WIDTH as i32 + sx) as usize].is_some() {
                    met += 1.0 - step as f32 / (steps as f32 + 1.0);
                }
            }
            // Normalised by the most this walk could meet, so it stays in range for any reach.
            shut[spot] = (met / ((steps as f32 + 1.0) / 2.0)).clamp(0.0, 1.0);
        }
    }

    soften(canopy, &mut shut);
    shut
}

/// Canvas pixels along the sun.
const CAVITY_REACH: f32 = 14.0;

const SHUT_SOFT: u32 = 2;

fn soften(canopy: &Canopy, shut: &mut [f32]) {
    for _ in 0..SHUT_SOFT {
        let before = shut.to_vec();
        for y in 0..CANVAS_HEIGHT as i32 {
            for x in 0..CANVAS_WIDTH as i32 {
                let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
                if canopy[spot].is_none() {
                    continue;
                }
                let (mut sum, mut count) = (0.0, 0.0);
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (x + dx, y + dy);
                        if !on_canvas(nx, ny) {
                            continue;
                        }
                        let beside = (ny * CANVAS_WIDTH as i32 + nx) as usize;
                        // Only over leaf, or the sky around the crown averages into it.
                        if canopy[beside].is_some() {
                            sum += before[beside];
                            count += 1.0;
                        }
                    }
                }
                shut[spot] = sum / count;
            }
        }
    }
}

fn balled(off: Vec2) -> Vec3 {
    let up = (1.0 - off.length_squared()).max(0.0).sqrt();
    Vec3::new(off.x, off.y, up)
}

/// Canvas pixels; wider than the tuft because it lights all leaf nearest the
/// twig.
const TWIG_BALL: f32 = 7.0;

const BY_TWIG: f32 = 0.42;

/// Mostly up: flat-on reads as crescents, straight down as identical balls.
const SUN_HIGH: f32 = 0.78;

const BY_MASS: f32 = 1.0;
const BY_HEIGHT: f32 = 0.32;

const BY_CAVITY: f32 = 1.10;

const MOTTLE: f32 = 0.30;

/// Large because the strokes are the surface, but small enough that lit and
/// cavity planes still read.
const SPRAYED: f32 = 1.05;

/// Canvas `y` runs down, so hanging is positive.
const SPRAY_HANGS: f32 = 0.55;
const SPRAY_WANDER: f32 = 1.5;
const SPRAY_WANDER_SCALE: f32 = 11.0;

/// Canvas pixels.
const MOTTLE_SCALE: f32 = 4.0;

const MOTTLE_RELIEF: f32 = 0.38;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Season {
    pub growth: f32,
    pub waxing: bool,
    pub turn: f32,
}

impl Season {
    pub const HIGH_SUMMER: Season = Season {
        growth: 1.0,
        waxing: true,
        turn: 0.0,
    };
    pub const WINTER: Season = Season {
        growth: 0.0,
        waxing: false,
        turn: 1.0,
    };

    pub fn tone(self, baked: Baked, jitter: f32) -> Option<[u8; 3]> {
        if self.growth <= 0.0 || baked.out > self.growth {
            return None;
        }
        let step = self.thinned(baked.step());
        if self.turn <= 0.0 {
            return Some(SUMMER[step]);
        }
        // The outside turns first: most exposed and furthest from the wood.
        let front = (1.0 - baked.out) * (1.0 - TURN_RAGGED) + jitter * TURN_RAGGED;
        let turned = self.turn >= front;
        Some(if turned { AUTUMN[step] } else { SUMMER[step] })
    }

    /// Caps how dark a thin crown may go: tones are baked off a full crown, and a
    /// sparse one painted from the bottom of the ramp reads as scorched. Lifts on
    /// the root of growth, so by high summer this does nothing.
    fn thinned(self, step: usize) -> usize {
        let deepest = lerp(SPARSE_DEEPEST, (TONES - 1) as f32, self.growth.sqrt());
        step.min(deepest.round() as usize)
    }
}

/// A sparse crown has no inside yet for the deeper tones to describe.
const SPARSE_DEEPEST: f32 = 2.0;

/// Public because the canopy shader keeps a copy of it, and a test reads both.
pub const TURN_RAGGED: f32 = 0.34;

#[derive(Clone, Copy, Debug)]
pub struct Baked {
    /// `0` in full sun, [`TONES`]`- 1` deepest in.
    pub tone: usize,
    /// `0` at the heart of the ball that drew it, `1` on its fringe. The year
    /// grows along this, never along a canopy-wide depth.
    pub out: f32,
    /// How strongly a spray catches the light here; any of it lifts the pixel one
    /// step. Zero wherever a structural rule (underside, contact shadow, accent)
    /// has spoken.
    pub detail: f32,
    pub band: usize,
    /// Not baked into the texture: it picks the quad the pixel moves with. See
    /// [`crate::scenery::canopy`].
    pub mass: usize,
}

impl Baked {
    /// The one place detail may move a pixel, and by one step; mirrors the shader.
    pub fn step(self) -> usize {
        // Never off the deepest step either, or a detail mark puts leaf in a closed
        // cavity. Must match the shader's guard.
        if self.detail > 0.0 && self.tone > LIGHT_END && self.tone < TONES - 1 {
            self.tone - 1
        } else {
            self.tone
        }
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn draw(drawing: u32, season: Season) -> Vec<[u8; 4]> {
    paint(drawing, &baked(drawing), None, season)
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn draw_band(drawing: u32, band: usize, season: Season) -> Vec<[u8; 4]> {
    paint(drawing, &baked(drawing), Some(band), season)
}

/// Season-free data for the GPU; see [`Baked`]. The shader reads the year off
/// the same four numbers, so both draw the same tree.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn bake(drawing: u32) -> Vec<[u8; 4]> {
    bake_band(drawing, None)
}

pub fn bake_band(drawing: u32, band: Option<usize>) -> Vec<[u8; 4]> {
    let pixels = (CANVAS_WIDTH * CANVAS_HEIGHT) as usize;
    let mut canvas = vec![[0u8; 4]; pixels];
    for (spot, baked) in baked(drawing).into_iter().enumerate() {
        let Some(baked) = baked else { continue };
        if let Some(band) = band
            && baked.band != band
        {
            continue;
        }
        canvas[spot] = encoded(baked);
    }
    canvas
}

/// `R` ramp step, `G` reach out of the wood, `B` detail, `A` mask. No band: a
/// band is its own canvas.
pub fn encoded(baked: Baked) -> [u8; 4] {
    [
        (baked.tone * 255 / (TONES - 1)) as u8,
        (baked.out * 255.0).round().clamp(0.0, 255.0) as u8,
        // Off the bottom of the range so a barely-there spray does not round to zero.
        if baked.detail > 0.0 {
            (1.0 + baked.detail * 254.0).round().clamp(1.0, 255.0) as u8
        } else {
            0
        },
        255,
    ]
}

/// Mirror of the canopy fragment shader's decode, so the two can be tested
/// against each other.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by tests, not read by the game")
)]
pub fn decoded(pixel: [u8; 4]) -> Option<Baked> {
    if pixel[3] < 128 {
        return None;
    }
    Some(Baked {
        tone: (pixel[0] as f32 / 255.0 * (TONES - 1) as f32).round() as usize,
        out: pixel[1] as f32 / 255.0,
        detail: pixel[2] as f32 / 255.0,
        // Both carried by the canvas the pixel was read from, never by it.
        band: 0,
        mass: 0,
    })
}

fn built(drawing: u32) -> (Vec<Clump>, Canopy, Vec<f32>, Vec<LeafSite>) {
    let foliage = Foliage::of(tree::habit(drawing).build());
    let seed = shape_of(drawing)
        .wrapping_mul(1_597_334_677)
        .wrapping_add(5);

    let (clumps, sites) = crown(drawing);
    // Stamped twice: once to find buried sprigs, again without them.
    let first = massed(&clumps, foliage.lobe, seed);
    let clumps = shaded_out(clumps, &cavity(&first));
    let mut canopy = massed(&clumps, foliage.lobe, seed);
    // Every sprig stands on a shoot node, so every site is an anchor.
    let anchors: Vec<Vec2> = sites.iter().map(|site| site.at).collect();
    clean(&mut canopy, &anchors);
    let over = over_wood(drawing, &canopy);
    open(&mut canopy, seed, foliage.gappy, &over);
    grown(&mut canopy, &sites, seed);
    let shut = cavity(&canopy);
    (clumps, canopy, shut, sites)
}

#[cfg(not(test))]
pub fn baked(drawing: u32) -> Vec<Option<Baked>> {
    crown_of(drawing)
}

/// Kept, since the tests draw the same few crowns hundreds of times. The game
/// draws each at its start and has no use for them after.
#[cfg(test)]
pub fn baked(drawing: u32) -> Vec<Option<Baked>> {
    use std::sync::OnceLock;
    static KEPT: [OnceLock<Vec<Option<Baked>>>; tree::DRAWINGS as usize] =
        [const { OnceLock::new() }; tree::DRAWINGS as usize];
    KEPT[drawing as usize]
        .get_or_init(|| crown_of(drawing))
        .clone()
}

fn crown_of(drawing: u32) -> Vec<Option<Baked>> {
    let (clumps, canopy, shut, sites) = built(drawing);
    let seed = shape_of(drawing)
        .wrapping_mul(3_266_489_917)
        .wrapping_add(23);

    let toward = LIGHT_2D.normalize_or(Vec2::NEG_Y);

    // Measured after the merge, not before.
    let masses = clumps.iter().map(|c| c.mass + 1).max().unwrap_or(1);
    let (middle, spread, top, bottom) = middles(&canopy, masses);
    // Canvas `y` runs down, so the crown's top is the smaller number.
    let tall = (bottom - top).max(1.0);

    let pixels = (CANVAS_WIDTH * CANVAS_HEIGHT) as usize;
    let mut value = vec![f32::MIN; pixels];
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            let Some(sprig) = canopy[spot] else { continue };
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);

            // The sun has height, so the brightest of a mass is a patch inside it; as a
            // flat direction it lands on the silhouette and reads as a rim light.
            let sun = Vec3::new(toward.x, toward.y, SUN_HIGH).normalize_or(Vec3::NEG_Y);
            let off = (at - middle[sprig.mass]) / spread[sprig.mass].max(1.0);
            let lit = balled(off).dot(sun) * BY_MASS;

            // Lighting per twig cluster too, or the middle of a crown is a smooth lump.
            let twig = sites
                .iter()
                .map(|site| (site.at.distance_squared(at), site.at))
                .fold(
                    (f32::MAX, at),
                    |held, one| if one.0 < held.0 { one } else { held },
                )
                .1;
            let near = balled((at - twig) / TWIG_BALL).dot(sun) * BY_TWIG;
            let high = ((bottom - at.y) / tall) * BY_HEIGHT;
            let shut = shut[spot] * BY_CAVITY;

            // Cut into the value itself rather than a late one-step nudge, which left the
            // tones as smooth plates. Directions wander per patch so a mass does not read
            // as a starburst.
            let away = (at - middle[sprig.mass]).normalize_or(Vec2::NEG_Y);
            let hangs = (away + Vec2::Y * SPRAY_HANGS).normalize_or(Vec2::Y);
            let wander = (field(seed ^ 0x9D1B, at, SPRAY_WANDER_SCALE) - 0.5) * SPRAY_WANDER;
            let runs = Vec2::from_angle(wander).rotate(hangs);
            // Weighted by the sun, or the marks read as speckle and flatten the lit core.
            let sunlit = ((lit + near) * SPRAY_FOLLOWS_SUN + 0.5).clamp(0.15, 1.0);
            let spray = (sprays(seed ^ 0x5F2A, at, runs) - 0.5) * SPRAYED * sunlit;

            let patchy = (field(seed, at, MOTTLE_SCALE) - 0.5) * MOTTLE;
            let height = |step: Vec2| field(seed, at + step, MOTTLE_SCALE);
            let slope = Vec2::new(
                height(Vec2::X) - height(Vec2::NEG_X),
                height(Vec2::Y) - height(Vec2::NEG_Y),
            );
            let relief = -slope.dot(toward) * MOTTLE_RELIEF;

            value[spot] = lit + near + high - shut + patchy + relief + spray;
        }
    }

    // Cut to the [`MIX`] quantiles rather than fixed thresholds.
    let mut order: Vec<f32> = value.iter().copied().filter(|v| *v > f32::MIN).collect();
    order.sort_by(|a, b| a.total_cmp(b));
    let leaf = order.len().max(1);
    let mut cut = [f32::MIN; TONES];
    let mut ahead = 0.0;
    for tone in 1..TONES {
        ahead += MIX[tone];
        let at = ((1.0 - ahead) * leaf as f32) as usize;
        cut[tone] = order[at.min(leaf - 1)];
    }

    // Accent odds scale with how much of this crown is outline; fixed odds turned
    // the rarest step into a fifth of the canopy.
    let toward_spot = |x: i32, y: i32| {
        let (lx, ly) = (toward.x.round() as i32, toward.y.round() as i32);
        let (nx, ny) = (x + lx, y + ly);
        on_canvas(nx, ny) && canopy[(ny * CANVAS_WIDTH as i32 + nx) as usize].is_some()
    };
    let (mut edge, mut all) = (0usize, 0usize);
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            if canopy[(y * CANVAS_WIDTH as i32 + x) as usize].is_none() {
                continue;
            }
            all += 1;
            if !toward_spot(x, y) {
                edge += 1;
            }
        }
    }
    let accents = (MIX[0] / (edge as f32 / all.max(1) as f32).max(1e-4)).min(1.0);

    let leaf_at = |x: i32, y: i32| -> Option<Sprig> {
        on_canvas(x, y)
            .then(|| canopy[(y * CANVAS_WIDTH as i32 + x) as usize])
            .flatten()
    };
    let (lx, ly) = (toward.x.round() as i32, toward.y.round() as i32);
    let (ax, ay) = (-lx, -ly);
    // The only places the dark is drawn by rule.
    let ruled = |x: i32, y: i32, sprig: Sprig| -> Ruled {
        let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
        let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        if leaf_at(x + ax, y + ay).is_none() {
            let broken = field(seed ^ 0xA341_316C, at, UNDER_SCALE) > UNDER_BREAK;
            if shut[spot] > UNDER_SHUT && broken {
                Ruled::Deepest
            } else if shut[spot] > UNDER_LIT {
                Ruled::Darker
            } else {
                // A sprig in the open has nothing above it to be shaded by; darkening every
                // open underside spent a fifth of the tree on the bottom step.
                Ruled::Open
            }
        } else if leaf_at(x + lx, y + ly).is_some_and(|over| over.mass != sprig.mass) {
            Ruled::Darker
        } else {
            Ruled::Free
        }
    };

    // The rules say where the bottom step goes and the ramp how much of it there
    // is. Added on top, they put a fifth of a small crown, nearly all rim, on it.
    let (mut ramp, mut taken, mut free) = (0usize, 0usize, Vec::new());
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            let Some(sprig) = canopy[spot] else { continue };
            if value[spot] < cut[TONES - 2] {
                ramp += 1;
            }
            match ruled(x, y, sprig) {
                Ruled::Deepest => taken += 1,
                Ruled::Darker if value[spot] < cut[TONES - 3] => taken += 1,
                Ruled::Darker => {}
                Ruled::Open | Ruled::Free => free.push(value[spot]),
            }
        }
    }
    free.sort_by(|a, b| a.total_cmp(b));
    let floor = free
        .get(ramp.saturating_sub(taken))
        .copied()
        .unwrap_or(f32::MAX)
        .min(cut[TONES - 2]);

    let mut out = vec![None; pixels];
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            let Some(sprig) = canopy[spot] else { continue };
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);

            // The first mark the value clears; the darkest tone if it clears none.
            let mut tone = cut
                .iter()
                .enumerate()
                .take(TONES)
                .skip(1)
                .find(|(_, mark)| value[spot] >= **mark)
                .map_or(TONES - 1, |(step, _)| step);

            // Carried as a field rather than spent on the tone, so the atlas and shader
            // draw the same mark via [`Baked::step`].
            let region = field(seed ^ 0x71A5, at, SPRAY_SCALE);
            let mut spray = if shut[spot] < SPRAY_OPEN && dash(seed ^ 0x71A5, x, y) < SPRAY_SHARE {
                ((region - SPRAY_QUIET) / (1.0 - SPRAY_QUIET)).clamp(0.0, 1.0)
            } else {
                0.0
            };

            // Each rule clears the detail field.
            match ruled(x, y, sprig) {
                Ruled::Deepest => {
                    tone = TONES - 1;
                    spray = 0.0;
                }
                Ruled::Darker => {
                    tone = darker(tone);
                    spray = 0.0;
                }
                free => {
                    if tone == TONES - 1 && value[spot] >= floor {
                        tone = TONES - 2;
                    }
                    if matches!(free, Ruled::Open) {
                        spray = 0.0;
                    }
                }
            }

            if leaf_at(x + lx, y + ly).is_none()
                && field(seed ^ 0x51ED, at, ACCENT_SCALE) > ACCENT_QUIET
                && speck(seed ^ 0x51ED, x, y) < accents
            {
                tone = 0;
                spray = 0.0;
            }

            out[spot] = Some(Baked {
                tone,
                out: sprig.out,
                detail: spray,
                mass: sprig.mass,
                band: clumps
                    .iter()
                    .find(|clump| clump.mass == sprig.mass)
                    .map_or(0, |clump| clump.band),
            });
        }
    }

    out
}

#[derive(Clone, Copy)]
enum Ruled {
    Deepest,
    Darker,
    /// An underside with nothing above it: left its tone, but not detailed.
    Open,
    Free,
}

fn middles(canopy: &Canopy, masses: usize) -> (Vec<Vec2>, Vec<f32>, f32, f32) {
    let mut middle = vec![Vec2::ZERO; masses.max(1)];
    let mut held = vec![0.0f32; masses.max(1)];
    let (mut top, mut bottom) = (f32::MAX, f32::MIN);
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            let Some(sprig) = canopy[spot] else { continue };
            middle[sprig.mass] += Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            held[sprig.mass] += 1.0;
            top = top.min(y as f32);
            bottom = bottom.max(y as f32);
        }
    }
    for (at, count) in middle.iter_mut().zip(&held) {
        if *count > 0.0 {
            *at /= *count;
        }
    }

    // Measured off the leaf each mass kept, not its stamp radius: a buried mass
    // owns a fraction of the ball it was drawn as.
    let mut spread = vec![1.0f32; masses.max(1)];
    for y in 0..CANVAS_HEIGHT as i32 {
        for x in 0..CANVAS_WIDTH as i32 {
            let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
            let Some(sprig) = canopy[spot] else { continue };
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let far = &mut spread[sprig.mass];
            *far = far.max(at.distance(middle[sprig.mass]));
        }
    }
    (middle, spread, top, bottom)
}

const UNDER_SHUT: f32 = 0.78;
const UNDER_LIT: f32 = 0.46;

const UNDER_SCALE: f32 = 7.0;
const UNDER_BREAK: f32 = 0.40;

/// Canvas pixels.
const ACCENT_SCALE: f32 = 13.0;

const ACCENT_QUIET: f32 = 0.58;

fn paint(
    drawing: u32,
    crown: &[Option<Baked>],
    band: Option<usize>,
    season: Season,
) -> Vec<[u8; 4]> {
    let seed = shape_of(drawing)
        .wrapping_mul(2_891_336_453)
        .wrapping_add(11);
    let pixels = (CANVAS_WIDTH * CANVAS_HEIGHT) as usize;
    let mut canvas = vec![[0u8; 4]; pixels];

    for (spot, baked) in crown.iter().enumerate() {
        let Some(baked) = *baked else { continue };
        if let Some(band) = band
            && baked.band != band
        {
            continue;
        }
        let Some(tone) = season.tone(baked, noise(seed, spot as i32)) else {
            continue;
        };
        canvas[spot] = [tone[0], tone[1], tone[2], 255];
    }

    canvas
}

// --- Drawing ---

/// Leaves drawn into the tree's own atlas cell so a tree stays one sprite and
/// a forest one draw call. The swaying canopy is fed by [`draw_band`] instead.
pub fn over(
    wood: &[[u8; 4]],
    crown: &[Option<Baked>],
    drawing: u32,
    season: Season,
) -> Vec<[u8; 4]> {
    let mut canvas = wood.to_vec();
    let leaves = paint(drawing, crown, None, season);
    for (spot, leaf) in leaves.into_iter().enumerate() {
        if leaf[3] > 0 {
            canvas[spot] = leaf;
        }
    }
    canvas
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn leaf_points(drawing: u32) -> Vec<Vec2> {
    let base = base();
    clumps(drawing)
        .into_iter()
        // The canvas runs down and the world runs up.
        .map(|clump| Vec2::new(clump.at.x - base.x, base.y - clump.at.y))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tree_carries_leaf() {
        for drawing in 0..tree::DRAWINGS {
            let clumps = clumps(drawing);
            assert!(!clumps.is_empty(), "drawing {drawing} grew no leaf at all",);
            let painted = draw(drawing, Season::HIGH_SUMMER)
                .iter()
                .filter(|pixel| pixel[3] > 0)
                .count();
            assert!(
                painted > 200,
                "drawing {drawing} painted only {painted} pixels of canopy",
            );
        }
    }

    #[test]
    fn leaf_only_grows_on_thin_wood() {
        for drawing in 0..tree::DRAWINGS {
            let crown = clumps(drawing);
            // An anchor averages tips so need not stand on wood, but must not stand on
            // wood too thick to carry leaf.
            let mut anchored = std::collections::HashSet::new();
            for clump in crown.iter().filter(|c| anchored.insert(c.mass)) {
                let mut thickest: f32 = 0.0;
                for limb in branches(drawing) {
                    let last = (limb.points.len() - 1).max(1) as f32;
                    for (index, point) in limb.points.iter().enumerate() {
                        if point.distance(clump.at) > 1.0 {
                            continue;
                        }
                        let along = index as f32 / last;
                        let wood = lerp(limb.foot_radius, limb.tip_radius, along.powf(limb.taper));
                        thickest = thickest.max(wood);
                    }
                }
                let bole = tree::trunk(drawing).foot_radius;
                assert!(
                    thickest < bole * BOLE_SHARE,
                    "drawing {drawing} anchored a mass at {:?} on wood {thickest} \
                     across, against a bole of {bole}",
                    clump.at,
                );
            }
        }
    }

    #[test]
    fn leaf_hangs_in_the_air() {
        for drawing in 0..tree::DRAWINGS {
            let canvas = draw(drawing, Season::HIGH_SUMMER);
            for y in 0..CANVAS_HEIGHT {
                for x in 0..CANVAS_WIDTH {
                    let spot = (y * CANVAS_WIDTH + x) as usize;
                    assert!(
                        canvas[spot][3] == 0 || (y as f32) < tree::GROUND,
                        "drawing {drawing} grew leaf at {x},{y}, on or under the ground",
                    );
                }
            }
        }
    }

    const BOLE_SHARE: f32 = 0.45;

    #[test]
    fn the_sunward_face_of_a_mass_is_the_bright_one() {
        for drawing in 0..tree::DRAWINGS {
            let (clumps, canopy, shut, _) = built(drawing);
            let masses = clumps.iter().map(|c| c.mass + 1).max().unwrap_or(1);
            let (middle, _, _, _) = middles(&canopy, masses);
            let canvas = draw(drawing, Season::HIGH_SUMMER);
            let toward = LIGHT_2D.normalize_or(Vec2::NEG_Y);

            let (mut sunward, mut sunward_count) = (0.0f32, 0usize);
            let (mut away, mut away_count) = (0.0f32, 0usize);

            for y in 0..CANVAS_HEIGHT as i32 {
                for x in 0..CANVAS_WIDTH as i32 {
                    let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
                    let Some(sprig) = canopy[spot] else { continue };
                    if !(SAMPLE_SHUT.0..SAMPLE_SHUT.1).contains(&shut[spot]) {
                        continue;
                    }
                    let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                        let (nx, ny) = (x + dx, y + dy);
                        !on_canvas(nx, ny)
                            || canopy[(ny * CANVAS_WIDTH as i32 + nx) as usize].is_none()
                    });
                    if edge {
                        continue;
                    }

                    let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let hint = (at - middle[sprig.mass]).normalize_or(Vec2::NEG_Y);
                    let value = canvas[spot][..3].iter().map(|c| *c as f32).sum::<f32>();
                    if hint.dot(toward) > SAMPLE_FACING {
                        sunward += value;
                        sunward_count += 1;
                    } else if hint.dot(toward) < -SAMPLE_FACING {
                        away += value;
                        away_count += 1;
                    }
                }
            }

            if sunward_count < 20 || away_count < 20 {
                continue;
            }
            let sunward = sunward / sunward_count as f32;
            let away = away / away_count as f32;
            assert!(
                sunward > away,
                "drawing {drawing} lit the sunward faces of its masses at {sunward} \
                 and the shaded ones at {away}",
            );
        }
    }

    const SAMPLE_SHUT: (f32, f32) = (0.35, 0.80);
    const SAMPLE_FACING: f32 = 0.30;

    #[test]
    fn the_inside_of_the_crown_is_the_dark_part() {
        for drawing in 0..tree::DRAWINGS {
            let (_, canopy, shut, _) = built(drawing);
            let canvas = draw(drawing, Season::HIGH_SUMMER);

            let (mut buried, mut buried_count) = (0.0f32, 0usize);
            let (mut open_sky, mut open_count) = (0.0f32, 0usize);
            for y in 0..CANVAS_HEIGHT as i32 {
                for x in 0..CANVAS_WIDTH as i32 {
                    let spot = (y * CANVAS_WIDTH as i32 + x) as usize;
                    if canopy[spot].is_none() || canvas[spot][3] == 0 {
                        continue;
                    }
                    let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                        let (nx, ny) = (x + dx, y + dy);
                        !on_canvas(nx, ny)
                            || canopy[(ny * CANVAS_WIDTH as i32 + nx) as usize].is_none()
                    });
                    if edge {
                        continue;
                    }
                    let value = canvas[spot][..3].iter().map(|c| *c as f32).sum::<f32>();
                    if shut[spot] > 0.9 {
                        buried += value;
                        buried_count += 1;
                    } else if shut[spot] < 0.6 {
                        open_sky += value;
                        open_count += 1;
                    }
                }
            }

            if buried_count < 20 || open_count < 20 {
                continue;
            }
            let buried = buried / buried_count as f32;
            let open_sky = open_sky / open_count as f32;
            assert!(
                buried < open_sky,
                "drawing {drawing} drew its closed-in leaf at {buried} \
                 and its open leaf at {open_sky}",
            );
        }
    }

    #[test]
    fn the_crown_keeps_to_its_hierarchy() {
        for drawing in 0..tree::DRAWINGS {
            let canvas = draw(drawing, Season::HIGH_SUMMER);
            let leaf = canvas.iter().filter(|pixel| pixel[3] > 0).count().max(1);
            for (tone, want) in SUMMER.iter().zip(MIX) {
                let drawn = canvas
                    .iter()
                    .filter(|pixel| pixel[3] > 0 && pixel[..3] == tone[..])
                    .count() as f32
                    / leaf as f32;
                assert!(
                    (drawn - want).abs() < HIERARCHY_SLACK,
                    "drawing {drawing} gave {:?} {:.1}% of its crown, wanting {:.1}%",
                    tone,
                    drawn * 100.0,
                    want * 100.0,
                );
            }
        }
    }

    const HIERARCHY_SLACK: f32 = 0.09;

    #[test]
    fn the_bands_are_the_canopy_cut_up() {
        for drawing in 0..tree::DRAWINGS {
            let whole = draw(drawing, Season::HIGH_SUMMER);
            let bands: Vec<_> = (0..BANDS)
                .map(|band| draw_band(drawing, band, Season::HIGH_SUMMER))
                .collect();

            for spot in 0..whole.len() {
                let drawn: Vec<_> = bands
                    .iter()
                    .filter(|band| band[spot][3] > 0)
                    .map(|band| band[spot])
                    .collect();
                if whole[spot][3] > 0 {
                    assert_eq!(
                        drawn.len(),
                        1,
                        "drawing {drawing} put pixel {spot} in {} bands",
                        drawn.len(),
                    );
                    assert_eq!(
                        drawn[0], whole[spot],
                        "drawing {drawing} shaded pixel {spot} \
                        differently in its band than in the whole crown"
                    );
                } else {
                    assert!(
                        drawn.is_empty(),
                        "drawing {drawing} grew pixel {spot} in a band but not in the crown",
                    );
                }
            }
        }
    }

    #[test]
    fn leaves_fall_from_the_crown() {
        for drawing in 0..tree::DRAWINGS {
            let points = leaf_points(drawing);
            assert!(
                !points.is_empty(),
                "drawing {drawing} has nowhere to shed from"
            );
            assert!(
                points.iter().all(|point| point.y > 0.0),
                "drawing {drawing} sheds leaf from at or below its own foot",
            );
        }
    }

    #[test]
    fn a_winter_tree_is_bare() {
        for drawing in 0..tree::DRAWINGS {
            let bare = draw(drawing, Season::WINTER);
            assert!(
                bare.iter().all(|pixel| pixel[3] == 0),
                "drawing {drawing} kept {} pixels of leaf through the winter",
                bare.iter().filter(|pixel| pixel[3] > 0).count(),
            );
        }
    }

    #[test]
    fn the_crown_dies_back_from_its_tips() {
        for drawing in 0..tree::DRAWINGS {
            let full = draw(drawing, Season::HIGH_SUMMER);
            let half = draw(
                drawing,
                Season {
                    growth: 0.5,
                    waxing: false,
                    turn: 0.0,
                },
            );

            let (mut kept, mut kept_count) = (0.0f32, 0usize);
            let (mut shed, mut shed_count) = (0.0f32, 0usize);
            for (spot, baked) in baked(drawing).into_iter().enumerate() {
                let Some(baked) = baked else { continue };
                if full[spot][3] == 0 {
                    continue;
                }
                if half[spot][3] > 0 {
                    kept += baked.out;
                    kept_count += 1;
                } else {
                    shed += baked.out;
                    shed_count += 1;
                }
            }

            assert!(
                kept_count > 0 && shed_count > 0,
                "drawing {drawing} did not half-empty at all",
            );
            assert!(
                (kept / kept_count as f32) < (shed / shed_count as f32),
                "drawing {drawing} shed the leaf on its own twigs first",
            );
        }
    }

    #[test]
    fn spring_comes_to_the_tips_first() {
        for drawing in 0..tree::DRAWINGS {
            let budding = draw(
                drawing,
                Season {
                    growth: 0.14,
                    waxing: true,
                    turn: 0.0,
                },
            );

            let (mut leafed, mut leafed_count) = (0.0f32, 0usize);
            let (mut bare, mut bare_count) = (0.0f32, 0usize);
            for (spot, baked) in baked(drawing).into_iter().enumerate() {
                let Some(baked) = baked else { continue };
                if budding[spot][3] > 0 {
                    leafed += baked.out;
                    leafed_count += 1;
                } else {
                    bare += baked.out;
                    bare_count += 1;
                }
            }

            assert!(leafed_count > 0 && bare_count > 0);
            assert!(
                (leafed / leafed_count as f32) < (bare / bare_count as f32),
                "drawing {drawing} came into leaf around its trunk first",
            );
        }
    }

    /// The previous test would pass on any ordering; this one asks the wood.
    #[test]
    fn spring_opens_at_the_twigs() {
        for drawing in 0..tree::DRAWINGS {
            let budding = draw(
                drawing,
                Season {
                    growth: 0.3,
                    waxing: true,
                    turn: 0.0,
                },
            );
            let full = draw(drawing, Season::HIGH_SUMMER);
            let twigs: Vec<Vec2> = tips(drawing).into_iter().map(|tip| tip.at).collect();
            assert!(!twigs.is_empty(), "drawing {drawing} grew no twigs");

            let to_a_twig = |spot: usize| {
                let at = Vec2::new(
                    (spot % CANVAS_WIDTH as usize) as f32,
                    (spot / CANVAS_WIDTH as usize) as f32,
                );
                twigs
                    .iter()
                    .map(|twig| twig.distance(at))
                    .fold(f32::MAX, f32::min)
            };

            let (mut near, mut near_count) = (0.0f32, 0usize);
            let (mut off, mut off_count) = (0.0f32, 0usize);
            for spot in 0..full.len() {
                if full[spot][3] == 0 {
                    continue;
                }
                if budding[spot][3] > 0 {
                    near += to_a_twig(spot);
                    near_count += 1;
                } else {
                    off += to_a_twig(spot);
                    off_count += 1;
                }
            }

            assert!(near_count > 0 && off_count > 0);
            assert!(
                (near / near_count as f32) < (off / off_count as f32),
                "drawing {drawing} budded further from the wood than it left bare",
            );
        }
    }

    /// Every patch of opening leaf reaches back to a twig, which a contour through
    /// a finished canopy (a crescent) cannot.
    #[test]
    fn every_patch_of_new_leaf_reaches_back_to_a_twig() {
        for drawing in 0..tree::DRAWINGS {
            let baked = baked(drawing);
            let (wide, high) = (CANVAS_WIDTH as i32, CANVAS_HEIGHT as i32);
            for growth in [0.10, 0.20, 0.35] {
                let budding = draw(
                    drawing,
                    Season {
                        growth,
                        waxing: true,
                        turn: 0.0,
                    },
                );
                let leaf =
                    |x: i32, y: i32| on_canvas(x, y) && budding[(y * wide + x) as usize][3] > 0;

                let mut seen = vec![false; budding.len()];
                for y in 0..high {
                    for x in 0..wide {
                        let spot = (y * wide + x) as usize;
                        if seen[spot] || !leaf(x, y) {
                            continue;
                        }
                        let mut walk = vec![(x, y)];
                        seen[spot] = true;
                        let (mut held, mut nearest) = (0usize, f32::MAX);
                        while let Some((cx, cy)) = walk.pop() {
                            held += 1;
                            if let Some(baked) = baked[(cy * wide + cx) as usize] {
                                nearest = nearest.min(baked.out);
                            }
                            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                                let (nx, ny) = (cx + dx, cy + dy);
                                if !leaf(nx, ny) {
                                    continue;
                                }
                                let next = (ny * wide + nx) as usize;
                                if !seen[next] {
                                    seen[next] = true;
                                    walk.push((nx, ny));
                                }
                            }
                        }
                        assert!(
                            held < SPECK || nearest <= ON_THE_WOOD,
                            "drawing {drawing} at {growth} stands {held} pixels of leaf \
                             whose nearest wood is {nearest:.2} away, around {x},{y}",
                        );
                    }
                }
            }
        }
    }

    /// Loose: the front is chewed by up to half a [`LEAF_BITE`], so a patch on a
    /// twig can measure that far off it. Floating is caught by
    /// [`nothing_in_a_budding_crown_floats`].
    const ON_THE_WOOD: f32 = 0.18;

    /// Summer hides this, because every piece is buried in its neighbours.
    #[test]
    fn nothing_in_a_budding_crown_floats() {
        for drawing in 0..tree::DRAWINGS {
            let wood = tree::draw(drawing);
            let (wide, high) = (CANVAS_WIDTH as i32, CANVAS_HEIGHT as i32);
            for growth in [0.10, 0.20, 0.35] {
                let budding = draw(
                    drawing,
                    Season {
                        growth,
                        waxing: true,
                        turn: 0.0,
                    },
                );
                let leaf =
                    |x: i32, y: i32| on_canvas(x, y) && budding[(y * wide + x) as usize][3] > 0;

                let mut seen = vec![false; budding.len()];
                for y in 0..high {
                    for x in 0..wide {
                        let spot = (y * wide + x) as usize;
                        if seen[spot] || !leaf(x, y) {
                            continue;
                        }
                        let mut walk = vec![(x, y)];
                        seen[spot] = true;
                        let (mut held, mut held_up) = (0usize, false);
                        while let Some((cx, cy)) = walk.pop() {
                            held += 1;
                            for dy in -1..=1 {
                                for dx in -1..=1 {
                                    let (nx, ny) = (cx + dx, cy + dy);
                                    if on_canvas(nx, ny) && wood[(ny * wide + nx) as usize][3] > 0 {
                                        held_up = true;
                                    }
                                }
                            }
                            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                                let (nx, ny) = (cx + dx, cy + dy);
                                if !leaf(nx, ny) {
                                    continue;
                                }
                                let next = (ny * wide + nx) as usize;
                                if !seen[next] {
                                    seen[next] = true;
                                    walk.push((nx, ny));
                                }
                            }
                        }
                        assert!(
                            held < SPECK || held_up,
                            "drawing {drawing} at {growth} hangs {held} pixels of \
                             leaf on nothing, around {x},{y}",
                        );
                    }
                }
            }
        }
    }

    /// The dithered, barbed rim leaves stray points; this looks for balls of leaf.
    const SPECK: usize = 24;

    #[test]
    fn the_turn_comes_in_from_the_outside() {
        for drawing in 0..tree::DRAWINGS {
            let turned = |turn: f32| {
                draw(
                    drawing,
                    Season {
                        growth: 1.0,
                        waxing: false,
                        turn,
                    },
                )
                .iter()
                .filter(|pixel| AUTUMN.iter().any(|step| step[..] == pixel[..3]))
                .count()
            };
            let (early, late) = (turned(0.25), turned(0.75));
            assert!(
                early < late,
                "drawing {drawing} turned {early} pixels early and {late} late",
            );
            assert_eq!(turned(0.0), 0, "drawing {drawing} turned before autumn");
        }
    }

    #[test]
    fn the_bake_says_what_the_shader_has_to_know() {
        for drawing in 0..tree::DRAWINGS {
            let texture = bake(drawing);
            for (spot, baked) in baked(drawing).into_iter().enumerate() {
                let Some(baked) = baked else {
                    assert_eq!(
                        texture[spot][3], 0,
                        "drawing {drawing} baked leaf where \
                        the crown has none"
                    );
                    continue;
                };
                assert_eq!(texture[spot][3], 255);
                let step = (texture[spot][0] as usize * (TONES - 1) + 127) / 255;
                assert_eq!(
                    step, baked.tone,
                    "drawing {drawing} baked ramp step {} as {step}",
                    baked.tone,
                );
                let out = texture[spot][1] as f32 / 255.0;
                assert!(
                    (out - baked.out).abs() < 1.0 / 255.0,
                    "drawing {drawing} baked a radius of {} as {out}",
                    baked.out,
                );
            }
        }
    }

    #[test]
    fn the_bake_and_the_atlas_are_the_same_tree() {
        let seasons = [
            Season::HIGH_SUMMER,
            Season::WINTER,
            Season {
                growth: 0.55,
                waxing: true,
                turn: 0.0,
            },
            Season {
                growth: 0.80,
                waxing: false,
                turn: 0.65,
            },
        ];
        for drawing in 0..tree::DRAWINGS {
            let texture = bake(drawing);
            let baked = baked(drawing);
            let seed = shape_of(drawing)
                .wrapping_mul(2_891_336_453)
                .wrapping_add(11);
            for season in seasons {
                for (spot, painted) in baked.iter().enumerate() {
                    let jitter = noise(seed, spot as i32);
                    // A pixel within a byte of a threshold may fall either side of it.
                    if let Some(painted) = painted {
                        let front =
                            (1.0 - painted.out) * (1.0 - TURN_RAGGED) + jitter * TURN_RAGGED;
                        if (painted.out - season.growth).abs() <= NEAR_ENOUGH
                            || (season.turn - front).abs() <= NEAR_ENOUGH
                        {
                            continue;
                        }
                    }
                    let here = painted.map(|painted| season.tone(painted, jitter));
                    let there = decoded(texture[spot]).map(|read| season.tone(read, jitter));
                    assert_eq!(
                        here.flatten(),
                        there.flatten(),
                        "drawing {drawing} disagrees with its own bake at {spot} \
                         in {season:?}",
                    );
                }
            }
        }
    }

    /// The year is eight bits on the GPU and a float here; no encoding makes those
    /// agree on the exact line.
    const NEAR_ENOUGH: f32 = 2.0 / 255.0;

    #[test]
    fn the_detail_leaves_the_skeleton_alone() {
        for drawing in 0..tree::DRAWINGS {
            for baked in baked(drawing).into_iter().flatten() {
                let step = baked.step();
                assert!(
                    step == baked.tone || step + 1 == baked.tone,
                    "drawing {drawing} moved a pixel from {} to {step}",
                    baked.tone,
                );
                if baked.tone <= LIGHT_END || baked.tone == TONES - 1 {
                    assert_eq!(
                        step, baked.tone,
                        "drawing {drawing} spent detail on a structural tone",
                    );
                }
            }
        }
    }

    /// Asks [`crown_of`]: [`baked`] hands these tests the crown it kept.
    #[test]
    fn a_drawing_grows_the_same_crown_every_time() {
        use rareicon_world::props::{Stage, drawing_of};
        let grown = |drawing| -> Vec<_> {
            crown_of(drawing)
                .into_iter()
                .map(|baked| {
                    let Baked {
                        tone,
                        out,
                        detail,
                        band,
                        mass,
                    } = baked?;
                    Some((tone, out.to_bits(), detail.to_bits(), band, mass))
                })
                .collect()
        };
        for drawing in [drawing_of(0, Stage::Mature), drawing_of(1, Stage::Young)] {
            let crown = grown(drawing);
            assert!(
                crown.iter().flatten().count() > 200,
                "drawing {drawing} is bare"
            );
            assert!(crown == grown(drawing), "drawing {drawing} grew two crowns");
        }
    }

    #[test]
    fn the_builds_are_not_the_same_tree() {
        let spreading = Foliage::of(Build::Spreading);
        let upright = Foliage::of(Build::Upright);
        assert!(spreading.squash < upright.squash);
        assert!(spreading.clump > upright.clump);
        assert!(spreading.gappy < upright.gappy);
    }
}

#[cfg(test)]
mod preview {
    /// Check this first when a crown reads wrong: shading cannot paint an area the
    /// mask does not have.
    #[test]
    #[ignore]
    fn mask() {
        use super::*;
        let Ok(to) = std::env::var("RAREICON_LEAF_MASK") else {
            return;
        };
        let drawing: u32 = std::env::var("RAREICON_LEAF_DRAWING")
            .ok()
            .and_then(|set| set.trim().parse().ok())
            .unwrap_or(0);

        let foliage = Foliage::of(tree::habit(drawing).build());
        let seed = shape_of(drawing)
            .wrapping_mul(1_597_334_677)
            .wrapping_add(5);
        let (clumps, _) = crown(drawing);
        let raw = massed(&clumps, foliage.lobe, seed);

        let mut kept = raw.clone();
        let anchors: Vec<Vec2> = clumps
            .iter()
            .filter(|clump| clump.role == Role::Anchor)
            .map(|clump| clump.at)
            .collect();
        clean(&mut kept, &anchors);
        let over = over_wood(drawing, &kept);
        open(&mut kept, seed, foliage.gappy, &over);

        let (w, h) = (CANVAS_WIDTH * 2, CANVAS_HEIGHT);
        let mut sheet = vec![[0u8; 4]; (w * h) as usize];
        for (which, mask) in [raw, kept].iter().enumerate() {
            for y in 0..CANVAS_HEIGHT {
                for x in 0..CANVAS_WIDTH {
                    if mask[(y * CANVAS_WIDTH + x) as usize].is_none() {
                        continue;
                    }
                    let to = (y * w + x + which as u32 * CANVAS_WIDTH) as usize;
                    sheet[to] = [LEAF[0], LEAF[1], LEAF[2], 255];
                }
            }
        }

        let mut out = format!("RGBA {w} {h}\n").into_bytes();
        for pixel in &sheet {
            out.extend_from_slice(pixel);
        }
        std::fs::write(to, out).unwrap();
    }

    #[test]
    #[ignore]
    fn sheet() {
        use super::*;
        let Ok(to) = std::env::var("RAREICON_LEAF_SHEET") else {
            return;
        };
        let season = std::env::var("RAREICON_LEAF_SEASON")
            .ok()
            .and_then(|set| {
                let (growth, rest) = set.split_once(',')?;
                let (waxing, turn) = rest.split_once(',')?;
                Some(Season {
                    growth: growth.trim().parse().ok()?,
                    waxing: waxing.trim() == "wax",
                    turn: turn.trim().parse().ok()?,
                })
            })
            .unwrap_or(Season::HIGH_SUMMER);

        let only: Option<u32> = std::env::var("RAREICON_LEAF_DRAWING")
            .ok()
            .and_then(|set| set.trim().parse().ok());
        let cols = 4u32;
        let rows = tree::DRAWINGS.div_ceil(cols);
        let (w, h) = (CANVAS_WIDTH * cols, CANVAS_HEIGHT * rows);
        // Nothing behind the trees: written out with the alpha the drawing has.
        let mut sheet = vec![[0u8; 4]; (w * h) as usize];
        for drawing in 0..tree::DRAWINGS {
            let (cx, cy) = (drawing % cols, drawing / cols);
            let drawing = only.unwrap_or(drawing);
            let wood = tree::draw(drawing);
            let leaves = draw(drawing, season);
            for y in 0..CANVAS_HEIGHT {
                for x in 0..CANVAS_WIDTH {
                    let from = (y * CANVAS_WIDTH + x) as usize;
                    let pixel = if leaves[from][3] > 0 {
                        leaves[from]
                    } else if wood[from][3] > 0 {
                        wood[from]
                    } else {
                        continue;
                    };
                    let to = ((cy * CANVAS_HEIGHT + y) * w + cx * CANVAS_WIDTH + x) as usize;
                    sheet[to] = pixel;
                }
            }
        }
        // Netpbm cannot carry an alpha, so raw RGBA behind one header line.
        let mut out = format!("RGBA {w} {h}\n").into_bytes();
        for pixel in &sheet {
            out.extend_from_slice(pixel);
        }
        std::fs::write(to, out).unwrap();
    }
}
