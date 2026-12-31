//! Trees: roots, a root collar, a trunk and its boughs, each a [`Growth`]
//! stroke stamped as discs straight onto the pixel grid.
//! The ground is seen from above and the trunk from the side; the collar is the
//! join between the two.

use crate::iso::Sprite;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::GameSet;
use crate::actor::player::Player;
use crate::actor::solid::Blocking;
use crate::scenery::canopy::{Canopies, Form, Paint, SLOTS};
use crate::scenery::flora::sort_z_at;
use crate::world::chunk::{CHUNK_TILES, ChunkCoord};
use crate::world::forge::Pending;
use crate::world::scatter::{Restream, Scatter, Spread, viewed_from, widen};
use crate::world::terrain::hash;
use crate::world::tileset::LIGHT;

/// Room is left above the trunk for the canopy, so adding leaves never meant
/// re-cutting the atlas.
pub const CANVAS_WIDTH: u32 = 176;
pub const CANVAS_HEIGHT: u32 = 184;

/// Canvas y of the ground line and the sprite's pin point; leaves room below
/// for roots and shadow.
pub(crate) const GROUND: f32 = 152.0;

const STANDING_SINK: f32 = 2.0;

#[cfg(test)]
pub use rareicon_world::props::DRAWINGS;
pub use rareicon_world::props::{SHAPES, Stage, drawing_of, shape_of, stage_of};

/// What a stem reaches when it is done growing. Tall enough that four
/// generations of branching do not run out of sky and fold back down, and
/// short enough to leave the canopy its room above.
const TRUNK_HEIGHT: f32 = 82.0;

/// Per shape, not per age: how tall a tree gets is what kind of tree it is.
const TRUNK_HEIGHT_VARY: f32 = 6.0;

/// The young end of the `veteran_head` range.
const YOUNG_HEAD: f32 = 0.66;

/// In pixels, over the whole height.
const TRUNK_WANDER: f32 = 3.2;

const TRUNK_SWELL: f32 = 0.22;
const LIMB_SWELL: f32 = 0.10;

const FEWEST_ROOTS: u32 = 2;
const MOST_ROOTS: u32 = 9;

const ROOT_REACH: f32 = 17.0;
const ROOT_REACH_VARY: f32 = 4.5;

/// Each root leaves the collar at its own height, up to this, so the flare is
/// notched rather than a T.
const ROOT_RISE: f32 = 5.5;

/// The tip is zero so a root fades into the ground rather than stopping.
const ROOT_FOOT: f32 = 4.2;
const ROOT_TIP: f32 = 0.0;

/// As a fraction of reach.
const ROOT_BEND: f32 = 0.42;

/// What a seedling's roots reach, against a veteran's. A buttress is the last
/// thing a tree grows, not the first: without this a sprout stands on a flare
/// as wide as it is tall.
const ROOT_YOUNG: f32 = 0.22;

const FORK_HEFT: f32 = 1.0;
const FORK_SHARE: f32 = 0.55;
const FORK_ALONG: f32 = 0.45;
const FORK_TURN: f32 = 0.62;
const FORK_REACH: f32 = 0.85;
const FORK_FOOT: f32 = 0.72;

const COLLAR_FLARE: f32 = 1.48;
const COLLAR_RISE: f32 = 6.0;
const COLLAR_SHARE: f32 = 0.4;

/// Gentler than [`GROUND_SQUASH`]: at the same factor a root heading at the
/// viewer hides entirely behind the collar.
const ROOT_TRAVEL_SQUASH: f32 = 0.82;

/// Radians from straight down the screen; past horizontal a root is hidden
/// behind the trunk.
const ROOT_SPREAD: f32 = 1.57;

/// Rungs of the bough ladder. Not how many a tree has: how many it can ever
/// have, which is what keeps the spacing fixed while the count grows.
const MOST_BOUGHS: u32 = 5;

/// Canvas pixels of stem kept clear above the topmost bough, so a bough never
/// leaves the very apex.
const BOUGH_CLEAR: f32 = 5.0;
const BOUGH_REACH: f32 = 46.0;

const YOUNG_REACH: f32 = 0.55;
const BOUGH_REACH_VARY: f32 = 10.0;

const BOUGH_RISE: f32 = 0.30;
const BOUGH_RISE_VARY: f32 = 0.40;

/// A fraction of the trunk's radius where the bough leaves it.
const BOUGH_FOOT: f32 = 0.56;

const BRANCH_DEPTH: u32 = 6;

/// Stands in for the twigs too fine to draw, and is what shortens a generation:
/// Murray's law alone keeps the continuation at 98% of its parent's width.
const BRANCH_THIN: f32 = 0.48;
const BRANCH_SPLIT_VARY: f32 = 0.14;
/// In pixels of radius. This, not [`BRANCH_DEPTH`], ends most chains; below
/// half a pixel `disc` still paints one pixel, which gives the hairline tips.
const BRANCH_LEAST: f32 = 0.1;

const CARRY_SHRINK: f32 = 0.90;

/// As a fraction of the parent's run.
const ALONG_LEAST: f32 = 0.46;

const ALONG_LEAST_LIMB: f32 = 0.30;

const ALONG_MOST: f32 = 0.94;

/// Exponent on a uniform draw; above one crowds branches towards the limb's
/// base.
const ALONG_BIAS: f32 = 1.45;

const MINOR_LATE: f32 = 0.72;

/// Radius in pixels above which a limb puts out two minor children rather than
/// one.
const BRANCH_BUSHY: f32 = 4.5;

const TWIG_FAN: f32 = 1.15;
const TWIG_REACH: f32 = 0.90;

/// Probabilities at the last split; the rest put out two twigs.
const TWIG_NONE: f32 = 0.14;
const TWIG_ONE: f32 = 0.32;

/// Multipliers on the elastic-law length for the leading and the lateral twig
/// of a pair.
const TWIG_LONG: f32 = 1.55;
const TWIG_SHORT: f32 = 0.80;
const TWIG_RUN_LEAST: f32 = 0.35;
const TWIG_RUN_BIAS: f32 = 1.6;

/// In pixels; below this a difference in length cannot show at this resolution.
const TWIG_SHORTEST: f32 = 2.5;

const TWIG_LIFT: f32 = 0.45;

/// Twig heading search: crowding radius in pixels, headings tried, the most it
/// may swing in radians, and how much of the choice is luck.
const TWIG_ROOM: f32 = 6.5;
const TWIG_TRIES: u32 = 5;
const TWIG_SWING: f32 = 0.60;
const TWIG_LUCK: f32 = 0.45;

/// Stamps are under a pixel apart, so every third answers the same question.
const TWIG_PROBE: usize = 3;
/// Fraction of a limb's length it bends towards vertical.
const BRANCH_CURL: f32 = 0.28;
const YOUNG_CURL: f32 = 1.35;
const OLD_CURL: f32 = 0.85;
const PHOTOTROPISM: f32 = 0.20;

/// At the weight of the trunk's foot, scaled down in proportion below it.
const GRAVITY: f32 = 0.42;

/// Fraction of a limb's length it bows down, at the weight of the trunk's foot.
const SAG: f32 = 0.30;
const YOUNG_SAG: f32 = 0.45;
const OLD_SAG: f32 = 1.40;

/// The steepest downward heading allowed, as a fraction of run.
const BRANCH_DROOP: f32 = 0.22;

/// In pixels.
const BRANCH_WANDER: f32 = 1.6;

/// Drift samples along a limb, whatever its length. Fixed rather than one per
/// stamped step: a limb that grew longer has to wander the way it always did
/// over the part it already had.
const WANDER_SAMPLES: u32 = 24;

/// Radius at which a stroke gets the full wander, and the share the finest wood
/// keeps: a pixel of wander on a one-pixel twig moves the whole twig.
const TWIG_STEADY: f32 = 1.5;
const TWIG_SHAKE: f32 = 0.28;

/// As a fraction of length.
const LIMB_BOW: f32 = 0.10;

/// `BOUGH_FOOT * LIMB_HAUNCH` must stay under one, or the shoulder is wider
/// than the stem and the join reads as a fork between two trunks.
const LIMB_HAUNCH: f32 = 1.20;

/// The most of its trunk's width a bough's drawn shoulder may take.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
const SUBORDINATE: f32 = 0.75;
const LIMB_TAPER: f32 = 0.5;

/// Below [`LIMB_TAPER`], so a twig is thin over most of its run.
const TWIG_TAPER: f32 = 0.45;

/// The trunk's continuation: reach against a bough, foot against the trunk's
/// top, and lean off vertical.
const CROWN_REACH: f32 = 0.72;
const CROWN_FOOT: f32 = 0.94;
const CROWN_LEAN: f32 = 0.5;

/// Spread wider than real bark: at sixteen pixels across, closer tones turn to
/// mud.
pub const BARK_LIT: [u8; 3] = [132, 106, 92];
pub const BARK: [u8; 3] = [101, 79, 74];
pub const BARK_SHADE: [u8; 3] = [72, 55, 58];
pub const BARK_CREVICE: [u8; 3] = [45, 45, 56];

/// Its own ramp: [`darker`] walks the bark palette and would turn sapwood into
/// a bark tone.
pub const SAPWOOD_LIT: [u8; 3] = [214, 184, 134];
pub const SAPWOOD: [u8; 3] = [186, 156, 112];
pub const SAPWOOD_SHADE: [u8; 3] = [148, 118, 82];
pub const SAPWOOD_DEEP: [u8; 3] = [106, 82, 58];
pub const HEARTWOOD: [u8; 3] = [78, 56, 42];

pub const OPEN_WOOD: [[u8; 3]; 5] = [SAPWOOD_LIT, SAPWOOD, SAPWOOD_SHADE, SAPWOOD_DEEP, HEARTWOOD];

/// The west face catches the light; the east face starts a step down the ramp.
const CUT_WEST: [[u8; 3]; 4] = [SAPWOOD_LIT, SAPWOOD, SAPWOOD_SHADE, HEARTWOOD];
const CUT_EAST: [[u8; 3]; 4] = [SAPWOOD, SAPWOOD_SHADE, SAPWOOD_DEEP, HEARTWOOD];

/// In pixels; wide enough that neighbouring rings do not dither.
const RING_STEP: f32 = 2.1;

/// Radius of the heartwood, in pixels.
const PITH: f32 = 2.4;

/// One more than [`BLOWS_MOST`] so every blow gets a fresh depth; fewer steps
/// than blows makes the ramp stall.
pub const CHOP_STEPS: u32 = BLOWS_MOST + 1;

/// In pixels; wide enough for the stoutest trunk.
pub const CUT_WIDE: u32 = 32;
pub const CUT_HIGH: u32 = 13;

/// Which face the player swung from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side {
    #[default]
    West,
    East,
}

/// In pixels above the ground, clear of the root flare.
const NOTCH_AT: f32 = 13.0;
const NOTCH_TALL: f32 = 9.0;

/// Fraction of the trunk's width; the felling blow takes the rest.
const NOTCH_DEEP: f32 = 0.72;

/// Up and left, matching the ground and the stones. A direction rather than
/// band edges, so every limb is lit by the way it faces.
pub(crate) const LIGHT_2D: Vec2 = Vec2::new(-0.62, -0.42);
pub(crate) const LIGHT_DEPTH: f32 = 0.55;

/// Thresholds on `across * (normal . light) + sqrt(1 - across^2) * depth`:
/// Lambert light on a cylinder, sampled across the stroke.
const TONE_LIT: f32 = 0.70;
const TONE_BODY: f32 = 0.42;
const TONE_SHADE: f32 = 0.05;

/// In pixels of radius; below this every pixel is a rim pixel and the rim rules
/// clobber each other.
const RIM_LEAST: f32 = 1.1;

/// In pixels of radius.
const FURROW_LEAST: f32 = 3.2;

/// Counted along the stroke, so a furrow follows a bough rather than running
/// down the canvas.
const FURROW_STEPS: f32 = 10.0;

/// In pixels.
const CROTCH_REACH: f32 = 1.5;

/// In pixels of radius.
const CROTCH_LEAST: f32 = 2.0;

/// In pixels.
const FOOT_SHADE: f32 = 6.0;

const FEWEST_FURROWS: u32 = 2;
const MOST_FURROWS: u32 = 4;
const FURROW_WIDTH: f32 = 0.055;
const FURROW_WANDER: f32 = 0.16;

/// The roots' shade only; the crown casts its own in
/// [`crate::scenery::canopy`].
const SHADOW_ALPHA: u8 = 104;
const SHADOW_THROW: f32 = 5.0;
const SHADOW_SPREAD: f32 = 0.80;

const POOL_SPREAD: f32 = 11.0;
const POOL_DEPTH: f32 = 1.85;

const POOL_ALPHA: u8 = 150;

/// Each pixel carries its stroke's frame, so one lighting rule serves trunk,
/// boughs, twigs and roots.
#[derive(Clone, Copy, Debug)]
pub struct Grain {
    pub normal: Vec2,
    /// `-1` to `1`.
    pub across: f32,
    /// `0` at the foot, `1` at the tip.
    pub along: f32,
    pub radius: f32,
    /// Within one stroke the stamp nearest its centre wins; otherwise
    /// neighbouring pixels hold frames from distant stamps and shade as
    /// blotches.
    pub stroke: u32,
}

pub type Wood = Vec<Option<Grain>>;

pub struct Growth {
    pub points: Vec<Vec2>,
    pub foot_radius: f32,
    pub tip_radius: f32,
    /// Exponent on the radius lerp: below one thins early (roots), above one
    /// holds and then drops (boughs).
    pub taper: f32,
    pub rough: f32,
    /// Slow variation in width, as a fraction of it; unlike `rough`, this is
    /// what keeps a trunk from reading as a plank.
    pub swell: f32,
    /// Vertical flattening: one for standing wood, less for anything lying on
    /// the ground.
    pub squash: f32,
    pub seed: u32,
}

impl Growth {
    /// Discs rather than a filled outline, so a stroke can bend hard without
    /// leaking or pinching off.
    pub fn stamp(&self, wood: &mut Wood, stroke: u32) {
        // Walked between the points, not at them: a curved path outruns its
        // point count and the stamps gap on thin twigs.
        let last = (self.points.len() - 1).max(1) as f32;
        let mut walk = Vec::with_capacity(self.points.len());
        for (index, pair) in self.points.windows(2).enumerate() {
            let (from, to) = (pair[0], pair[1]);
            let gap = from.distance(to);
            let between = (gap / STAMP_SPACING).ceil().max(1.0) as usize;
            for sub in 0..between {
                let t = sub as f32 / between as f32;
                // The heading travels with the stamp because only the
                // centerline knows it.
                let heading = (to - from).normalize_or(Vec2::NEG_Y);
                walk.push((from.lerp(to, t), (index as f32 + t) / last, index, heading));
            }
        }
        let tail = self.points.len() - 1;
        walk.push((
            self.points[tail],
            1.0,
            tail,
            if tail > 0 {
                (self.points[tail] - self.points[tail - 1]).normalize_or(Vec2::NEG_Y)
            } else {
                Vec2::NEG_Y
            },
        ));

        for (point, along, index, heading) in walk {
            let radius = lerp(self.foot_radius, self.tip_radius, along.powf(self.taper));
            // Per step rather than per pixel, so the edge is chewed not fuzzy;
            // scaled by thickness so twigs do not break into dotted lines.
            let wobble = noise(self.seed, index as i32) - 0.5;
            let radius = radius + wobble * self.rough * (radius / self.foot_radius).sqrt();
            let radius = radius * (1.0 + self.swell * 2.0 * swell_at(self.seed, along));

            // Floored at `TRACE`: a negative radius drops a stamp and breaks a
            // thin twig in two.
            // The normal is always on the same hand, so `across` runs one way
            // along the stroke.
            let normal = Vec2::new(-heading.y, heading.x);
            disc(
                wood,
                point,
                radius.max(TRACE),
                self.squash,
                normal,
                along,
                stroke,
            );
        }
    }
}

/// In `-0.5..0.5`, eased between a few samples per stroke.
fn swell_at(seed: u32, along: f32) -> f32 {
    let at = along * SWELL_CYCLES;
    let first = at.floor();
    let t = at - first;
    let t = t * t * (3.0 - 2.0 * t);
    let seed = seed ^ 0x5B17;
    lerp(noise(seed, first as i32), noise(seed, first as i32 + 1), t) - 0.5
}

const SWELL_CYCLES: f32 = 2.4;

/// Later strokes overwrite earlier ones, so stamp order (collar, limbs, trunk)
/// decides who owns a shared pixel.
fn disc(
    wood: &mut Wood,
    at: Vec2,
    radius: f32,
    squash: f32,
    normal: Vec2,
    along: f32,
    stroke: u32,
) {
    if radius <= 0.0 {
        return;
    }

    // Against the stroke's own radius, so `across` is -1..1 at any width.
    let scale = radius.max(TRACE);

    // The centre pixel is always painted, so a sub-pixel stroke stays
    // continuous.
    let squash = squash.max(0.05);
    let (cx, cy) = (at.x.floor() as i32, at.y.floor() as i32);

    let mut mark = |index: usize, grain: Grain| match wood[index] {
        Some(held) if held.stroke == grain.stroke && held.across.abs() <= grain.across.abs() => {}
        _ => wood[index] = Some(grain),
    };

    if on_canvas(cx, cy) {
        mark(
            (cy * CANVAS_WIDTH as i32 + cx) as usize,
            Grain {
                normal,
                across: 0.0,
                along,
                radius,
                stroke,
            },
        );
    }

    // Measured to pixel centres, to agree with the floored centre-pixel rule
    // above.
    let reach = Vec2::new(radius.ceil() + 1.0, (radius * squash).ceil() + 1.0);
    for y in (cy - reach.y as i32)..=(cy + reach.y as i32) {
        for x in (cx - reach.x as i32)..=(cx + reach.x as i32) {
            if !on_canvas(x, y) {
                continue;
            }
            let off = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - at;
            // Unsquashed first: a root is a round thing lying down, and the
            // light falls on the round thing.
            let off = Vec2::new(off.x, off.y / squash);
            if off.length() <= radius {
                mark(
                    (y * CANVAS_WIDTH as i32 + x) as usize,
                    Grain {
                        normal,
                        across: (off.dot(normal) / scale).clamp(-1.0, 1.0),
                        along,
                        radius,
                        stroke,
                    },
                );
            }
        }
    }
}

pub(crate) fn on_canvas(x: i32, y: i32) -> bool {
    (0..CANVAS_WIDTH as i32).contains(&x) && (0..CANVAS_HEIGHT as i32).contains(&y)
}

pub(crate) fn base() -> Vec2 {
    Vec2::new(CANVAS_WIDTH as f32 / 2.0, GROUND)
}

/// The stem this shape reaches when it is done growing, in canvas pixels.
///
/// Per shape and not per stage: it is the line every stage of this tree is a
/// bottom slice of, and the ladder its boughs hang on.
fn full_stem(drawing: u32) -> f32 {
    stem_of(shape_of(drawing))
}

/// The same figure off the shape alone, which `habit` needs before there is a
/// drawing to ask about.
fn stem_of(shape: u32) -> f32 {
    let seed = shape.wrapping_mul(7919).wrapping_add(13);
    TRUNK_HEIGHT + (noise(seed, 0) - 0.5) * 2.0 * TRUNK_HEIGHT_VARY
}

/// How tall this stage's stem stands, before the fork takes the top off it.
fn stem_height(drawing: u32) -> f32 {
    full_stem(drawing) * habit(drawing).maturity
}

pub fn trunk(drawing: u32) -> Growth {
    let seed = shape_of(drawing).wrapping_mul(7919).wrapping_add(13);
    let full = full_stem(drawing);
    let habit = habit(drawing);
    // A forked tree's trunk stops at the fork and stays there while the leaders
    // carry the height; `crown` grows them. The fork is an absolute height
    // rather than a fraction of today's stem, or the trunk would shorten on the
    // stage the fork appeared.
    let height = match habit.fork_high {
        Some(fork) => fork,
        None => stem_height(drawing),
    };
    let lean = (noise(seed, 1) - 0.5) * 2.0 * TRUNK_WANDER;

    // Every figure is read at the height above the foot rather than the
    // fraction along, so the stem a stage draws is the bottom of the stem the
    // mature tree draws and the wander does not slide up it as it grows.
    let steps = steps_for(height).max(2);
    let points = (0..=steps)
        .map(|step| {
            let up = height * step as f32 / steps as f32;
            let along = (up / full).min(1.0);
            let belly = (along * std::f32::consts::PI).sin();
            base() + Vec2::new(lean * along + wander_at(seed, up) * belly * 1.1, -up)
        })
        .collect();

    Growth {
        points,
        foot_radius: TRUNK_FOOT * girth(drawing),
        tip_radius: TRUNK_FOOT * girth(drawing) * habit.head,
        taper: 1.05,
        rough: 0.55,
        swell: TRUNK_SWELL,
        squash: 1.0,
        seed: seed ^ 0x51ED,
    }
}

fn limbs(drawing: u32) -> (Vec<(u32, Growth)>, Vec<Vec2>, Vec<Twig>) {
    let habit = habit(drawing);
    let trunk = trunk(drawing);
    let seed = shape_of(drawing).wrapping_mul(55_921).wrapping_add(17);
    let foot = trunk.points[0];
    let head = *trunk.points.last().expect("a trunk has a top");
    let full = full_stem(drawing);
    let stem = foot.y - head.y;

    let mut out = Vec::new();
    let mut forks = Vec::new();
    let mut tips = Vec::new();

    // A ladder against the mature stem rather than a count against the age.
    // Every rung keeps its height for the tree's whole life and a stage grows
    // the rungs it has reached, so putting on height adds a bough at the top
    // instead of re-spacing the ones already there.
    for bough in 0..MOST_BOUGHS {
        let step = (habit.bough_high - habit.bough_low) / MOST_BOUGHS as f32;
        let jitter = (noise(seed, 600 + bough as i32) - 0.5) * step * 0.7;
        let up = (habit.bough_low + step * (bough as f32 + 0.5) + jitter) * full;
        if up > stem - BOUGH_CLEAR {
            continue;
        }

        let at = Vec2::new(trunk_at(&trunk, foot.y - up).0, foot.y - up);
        let side = if bough % 2 == 0 { -1.0 } else { 1.0 };
        let reach = (BOUGH_REACH
            + (noise(seed, 700 + bough as i32) - 0.5) * 2.0 * BOUGH_REACH_VARY)
            * habit.reach
            * lerp(YOUNG_REACH, 1.0, habit.maturity);

        let climb = (up / full - habit.bough_low) / (habit.bough_high - habit.bough_low);
        let steepness = habit.rise
            + climb * BOUGH_RISE_VARY
            + (noise(seed, 800 + bough as i32) - 0.5) * BOUGH_RISE_VARY;

        let (_, half) = trunk_at(&trunk, at.y);

        let out_at = Vec2::new(side, -steepness).normalize();
        let entry = tangent_at_y(&trunk, at.y);

        grow(
            &mut out,
            &mut forks,
            &mut tips,
            &habit,
            at,
            entry,
            out_at,
            reach.min(room_above(at, out_at)),
            half * BOUGH_FOOT,
            0,
            seed ^ bough.wrapping_mul(1_597_334_677),
        );
    }

    (out, forks, tips)
}

fn crown(drawing: u32) -> (Vec<(u32, Growth)>, Vec<Vec2>, Vec<Twig>) {
    let habit = habit(drawing);
    // The leaders carry the tree's height: sagging like a bough, a low-forked
    // crown would come down as it grew. Past its fork they keep the lift they
    // had when it forked.
    let lifted = habit
        .fork_high
        .map_or(habit.maturity, |high| high / full_stem(drawing));
    let habit = Habit {
        curl: habit.curl / lerp(YOUNG_CURL, OLD_CURL, habit.maturity)
            * lerp(YOUNG_CURL, OLD_CURL, lifted),
        sag: habit.sag / lerp(YOUNG_SAG, OLD_SAG, habit.maturity) * YOUNG_SAG * thrift(lifted)
            / habit.thrift,
        ..habit
    };
    let trunk = trunk(drawing);
    let seed = shape_of(drawing).wrapping_mul(55_921).wrapping_add(17);
    let head = *trunk.points.last().expect("a trunk has a top");

    let lean = Vec2::new((noise(seed, 90) - 0.5) * CROWN_LEAN, -1.0).normalize();

    let mut out = Vec::new();
    let mut forks = Vec::new();
    let mut tips = Vec::new();

    let entry = tangent_at_y(&trunk, head.y);
    let reach = BOUGH_REACH * CROWN_REACH * habit.reach * lerp(YOUNG_REACH, 1.0, habit.maturity);
    let foot = trunk.tip_radius * CROWN_FOOT;

    if !habit.forked {
        grow(
            &mut out,
            &mut forks,
            &mut tips,
            &habit,
            head,
            entry,
            lean,
            reach.min(room_above(head, lean)),
            foot,
            0,
            seed ^ 0x3F17,
        );
        return (out, forks, tips);
    }

    // By Murray an equal fork gives each leader the parent over the cube root
    // of two; the balance angle is narrowed because both leaders also reach up.
    let (each, _) = shed(foot, 1.0);
    let (apart, _) = fork_angles(foot, each, each);
    let apart = apart * FORK_NARROW;

    forks.push(head);

    for side in [-1.0, 1.0] {
        let away = pulled(turn(lean, side * apart), each);
        grow(
            &mut out,
            &mut forks,
            &mut tips,
            &habit,
            head,
            entry,
            away,
            (reach * LEADER_REACH).min(room_above(head, away)),
            each,
            0,
            seed ^ if side < 0.0 { 0x3F17 } else { 0x7C21 },
        );
    }

    (out, forks, tips)
}

/// Murray's law exponent. It ties fork widths to fork angles, so the crown
/// agrees with itself.
const MURRAY: f32 = 3.0;

/// Branch width against the continuing limb. Near one the tree has no leader;
/// near zero it is a pole with bristles.
const SIBLING: f32 = 0.34;

const TIP_UNDER_FOOT: f32 = 0.92;

/// Global scale on [`length_of`], so the tree fits its atlas cell.
const VIGOUR: f32 = 1.0;

const CHAIN_STRAIGHT: f32 = 0.42;

/// Branching builds. The dials move together; rolled independently they drew
/// brooms.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Build {
    /// Oak-like: a wide crown on heavy low boughs.
    Spreading,
    /// A stem that carries on to the top, with shorter boughs off it.
    Upright,
}

struct Bearing {
    /// Fractions of the stem's height.
    bough_low: f32,
    bough_high: f32,
    rise: f32,
    reach: f32,
    sibling: f32,
    forked_share: f32,
    /// Too high and the crown sits on a column that stops flat.
    veteran_head: f32,
}

impl Build {
    fn of(shape: u32) -> Self {
        if rareicon_world::props::upright(shape) {
            Build::Upright
        } else {
            Build::Spreading
        }
    }

    fn bearing(self) -> Bearing {
        match self {
            Build::Spreading => Bearing {
                bough_low: 0.36,
                bough_high: 0.84,
                rise: 0.16,
                reach: 1.12,
                sibling: 0.42,
                forked_share: 0.62,
                veteran_head: 0.40,
            },
            Build::Upright => Bearing {
                bough_low: 0.46,
                bough_high: 0.94,
                rise: 0.30,
                reach: 0.88,
                sibling: 0.28,
                forked_share: 0.10,
                veteran_head: 0.58,
            },
        }
    }
}

/// Per-tree figures, with the species constants as the middle of each range. A
/// pure function of the drawing, so every client derives the same grove.
#[derive(Clone, Copy)]
pub struct Habit {
    /// `0..1`, spread evenly across the drawings rather than rolled, so the set
    /// covers sapling to veteran.
    maturity: f32,
    forked: bool,
    /// Canvas pixels above the foot, where this shape's stem gives out to two
    /// leaders. `None` until the stem has grown that tall: a fork is a height
    /// a tree reaches, not an age it turns.
    fork_high: Option<f32>,
    sibling: f32,
    build: Build,
    /// Resolved from the build, so the pair always agree.
    bough_low: f32,
    bough_high: f32,
    reach: f32,
    /// A sapling is columnar whatever its build; only with age does a spreading
    /// tree give its stem up to its limbs.
    head: f32,
    rise: f32,
    curl: f32,
    sag: f32,
    twig_fan: f32,
    along_bias: f32,
    bushy: f32,
    /// This stage's girth over the mature one. Every radius in the tree scales
    /// with it, so dividing by it recovers the width a node will end up at --
    /// which is what decides how many children it has.
    thrift: f32,
}

impl Habit {
    /// From `0` to `1`.
    pub fn age(self) -> f32 {
        self.maturity
    }

    pub fn build(self) -> Build {
        self.build
    }
}

/// Fraction of the species figure; past about a third the extremes stop being
/// trees.
const HABIT_SPREAD: f32 = 0.30;

/// Fraction of height; below about half a young tree reads as a bush.
const FORK_LOW: f32 = 0.52;
const FORK_HIGH: f32 = 0.70;

const FORK_NARROW: f32 = 0.62;

/// Over one because the pair start lower down the stem.
const LEADER_REACH: f32 = 1.3;

pub fn habit(drawing: u32) -> Habit {
    // Off the shape, not the drawing: every stage of one tree has to roll the
    // same figures, or a tree would change species as it grew.
    let shape = shape_of(drawing);
    rolled(shape, habit_seed(shape), stage_of(drawing).maturity())
}

/// Nearer than this on every figure, as a fraction of its middle, two shapes
/// are one tree drawn twice.
const HABIT_APART: f32 = 0.05;

/// Rolled again until it differs from every shape before it. Among a dozen
/// shapes a twin is luck; among a few hundred it is all but certain.
fn habit_seed(shape: u32) -> u32 {
    static SEEDS: once_cell::race::OnceBox<Vec<u32>> = once_cell::race::OnceBox::new();
    let seeds = SEEDS.get_or_init(|| {
        let grown = Stage::Mature.maturity();
        let mut held: Vec<Habit> = Vec::with_capacity(SHAPES as usize);
        let mut seeds = Vec::with_capacity(SHAPES as usize);
        for shape in 0..SHAPES {
            let first = shape.wrapping_mul(2_246_822_519).wrapping_add(101);
            let (seed, habit) = (0u32..)
                .map(|again| {
                    let seed = first ^ again.wrapping_mul(0x9E37_79B9);
                    (seed, rolled(shape, seed, grown))
                })
                .find(|(_, habit)| held.iter().all(|other| apart(habit, other) > HABIT_APART))
                .expect("some roll differs from a finite set");
            seeds.push(seed);
            held.push(habit);
        }
        Box::new(seeds)
    });
    seeds[(shape % SHAPES) as usize]
}

fn apart(one: &Habit, other: &Habit) -> f32 {
    [
        (one.sibling - other.sibling) / SIBLING,
        (one.rise - other.rise) / BOUGH_RISE,
        (one.curl - other.curl) / BRANCH_CURL,
        (one.sag - other.sag) / SAG,
        (one.bushy - other.bushy) / BRANCH_BUSHY,
    ]
    .into_iter()
    .map(f32::abs)
    .fold(0.0, f32::max)
}

fn rolled(shape: u32, seed: u32, maturity: f32) -> Habit {
    // Each figure gets its own draw, so they do not correlate.
    let spread =
        |step: i32, middle: f32| middle * (1.0 + (noise(seed, step) - 0.5) * 2.0 * HABIT_SPREAD);

    let build = Build::of(shape);
    let bearing = build.bearing();

    let forked = noise(seed, 8) < bearing.forked_share;
    // Against the mature stem, so the fork sits at one height for the tree's
    // whole life rather than climbing with it.
    let fork_at = lerp(FORK_LOW, FORK_HIGH, noise(seed, 9));
    let full = stem_of(shape);
    let fork_high = (forked && maturity >= fork_at).then_some(full * fork_at);
    // Boughs grow off the trunk, and a forked trunk stops at the fork: a ladder
    // reaching past it lost every rung but the lowest, all on one side.
    let under = if forked {
        ((fork_at - BOUGH_CLEAR / full) / bearing.bough_high).min(1.0)
    } else {
        1.0
    };

    Habit {
        maturity,
        forked,
        fork_high,
        build,
        bough_low: bearing.bough_low * under,
        bough_high: bearing.bough_high * under,
        reach: bearing.reach,
        head: lerp(YOUNG_HEAD, bearing.veteran_head, maturity),
        sibling: spread(1, bearing.sibling),
        rise: spread(2, bearing.rise),
        // Curl and sag both come off maturity, so a sapling does not sag like a
        // veteran.
        curl: spread(3, BRANCH_CURL) * lerp(YOUNG_CURL, OLD_CURL, maturity),
        sag: spread(4, SAG) * lerp(YOUNG_SAG, OLD_SAG, maturity),
        twig_fan: spread(5, TWIG_FAN),
        along_bias: spread(6, ALONG_BIAS),
        bushy: spread(7, BRANCH_BUSHY),
        thrift: thrift(maturity),
    }
}

fn thrift(maturity: f32) -> f32 {
    lerp(GIRTH_LEAST, GIRTH_MOST, maturity.powf(1.5)) / GIRTH_MOST
}

/// [`MURRAY`] conserved: `parent^3 = carried^3 + branch^3`, with the branch a
/// `sibling` fraction of what carries on.
fn shed(parent: f32, sibling: f32) -> (f32, f32) {
    let carried = parent / (1.0 + sibling.powf(MURRAY)).powf(1.0 / MURRAY);
    (carried, carried * sibling)
}

/// Balance of cross-sections: `cos A = (p^4 + a^4 - b^4) / (2 p^2 a^2)`.
fn fork_angles(parent: f32, carried: f32, branch: f32) -> (f32, f32) {
    let area = |d: f32| d * d;
    let square = |d: f32| area(d) * area(d);
    let carry = ((square(parent) + square(carried) - square(branch))
        / (2.0 * area(parent) * area(carried)))
    .clamp(-1.0, 1.0)
    .acos();
    let leave = ((square(parent) + square(branch) - square(carried))
        / (2.0 * area(parent) * area(branch)))
    .clamp(-1.0, 1.0)
    .acos();
    (carry, leave)
}

/// Radians. The raw balance is too wide to draw (past ninety degrees at the
/// twigs), so it is remapped into this range, keeping its ordering.
const SIDE_ANGLE_LEAST: f32 = 0.48;
const SIDE_ANGLE_MOST: f32 = 0.92;
const TWIG_ANGLE_MOST: f32 = 1.05;

const BALANCE_SHARE: f32 = 0.18;

fn branch_angle(raw: f32, branch: f32, parent: f32) -> f32 {
    let relative = (branch / parent).clamp(0.0, 1.0);
    let shaped = lerp(SIDE_ANGLE_MOST, SIDE_ANGLE_LEAST, relative.sqrt());
    lerp(shaped, raw, BALANCE_SHARE)
}

/// McMahon's elastic similarity: length goes as diameter to the two-thirds.
fn length_of(parent_length: f32, parent_radius: f32, radius: f32) -> f32 {
    parent_length * (radius / parent_radius).powf(2.0 / 3.0) * VIGOUR
}

/// Fraction of a limb's run spent turning off its parent's heading. A bough
/// gets longer: leaving a vertical trunk is the widest turn in the tree.
const TURN_OVER: f32 = 0.20;
const TURN_OVER_LIMB: f32 = 0.28;

/// Canvas pixels between drift samples along a stem.
const WANDER_PITCH: f32 = 4.5;

/// The stem's sideways drift at a height above the foot, from `-1` to `1`.
/// Off absolute height, or every bough slides sideways as the tree grows.
fn wander_at(seed: u32, up: f32) -> f32 {
    let at = up / WANDER_PITCH;
    let step = at.floor();
    let t = smootherstep(at - step);
    lerp(
        noise(seed, 10 + step as i32),
        noise(seed, 11 + step as i32),
        t,
    ) * 2.0
        - 1.0
}

/// Zero slope and curvature at both ends; smoothstep leaves a visible pixel
/// crease at the join.
fn smootherstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn tangent_at_y(growth: &Growth, y: f32) -> Vec2 {
    let nearest = growth
        .points
        .windows(2)
        .min_by(|a, b| {
            let mid = |pair: &[Vec2]| ((pair[0].y + pair[1].y) * 0.5 - y).abs();
            mid(a).total_cmp(&mid(b))
        })
        .expect("a stroke has at least two points");
    (nearest[1] - nearest[0]).normalize_or(Vec2::NEG_Y)
}

/// Recursive; stops on width rather than depth, so heavy boughs carry more
/// generations than slight ones.
// Every argument is a stroke parameter; a struct would only move the list.
#[allow(clippy::too_many_arguments)]
fn grow(
    out: &mut Vec<(u32, Growth)>,
    forks: &mut Vec<Vec2>,
    tips: &mut Vec<Twig>,
    habit: &Habit,
    from: Vec2,
    // `entry` is the parent's heading at the join, `dir` the heading this limb
    // settles on.
    entry: Vec2,
    dir: Vec2,
    length: f32,
    radius: f32,
    depth: u32,
    seed: u32,
) {
    // Lift and sag are both quadratic along the run, so they simply subtract.
    let lift = habit.curl * length;
    let sag = habit.sag * length * (radius / TRUNK_FOOT).min(1.0);
    let curl = lift - sag;

    let bow = (noise(seed, 30) - 0.5) * 2.0 * LIMB_BOW * length;

    let steps = steps_for(length + curl.abs() + bow.abs() * 2.0);

    // Walked rather than plotted: the limb leaves on its parent's heading and
    // turns over the first part of its run, or it reads as a stick pushed into
    // another.
    let over = if depth == 0 {
        TURN_OVER_LIMB
    } else {
        TURN_OVER
    };
    let mut points = Vec::with_capacity(steps + 1);
    let mut point = from;
    points.push(point);
    for step in 1..=steps {
        let at = (step as f32 - 0.5) / steps as f32;
        let turning = smootherstep(at / over);
        let heading = entry.lerp(dir, turning).normalize_or(entry);
        let across = Vec2::new(-heading.y, heading.x);

        // Curl and bow as derivatives, since they are integrated.
        // Wander scales down with width: a pixel of it on a one-pixel twig
        // moves the whole twig.
        let steady = (radius / TWIG_STEADY).clamp(TWIG_SHAKE, 1.0);
        let wander =
            (noise(seed, 40 + (at * WANDER_SAMPLES as f32) as i32) - 0.5) * BRANCH_WANDER * steady;
        let rise = -Vec2::Y * curl * 2.0 * at;
        let bowing = across * bow * std::f32::consts::PI * (at * std::f32::consts::PI).cos();
        let step_dir =
            (heading + (rise + bowing + across * wander) / length.max(1.0)).normalize_or(heading);

        point += step_dir * (length / steps as f32);
        points.push(point);
    }

    // Checked on the width the limb would carry on at, before the count below
    // changes it.
    let spraying = ends_here(
        shed(radius, habit.sibling).0 * BRANCH_THIN,
        depth + 1,
        habit.sibling,
    );
    // Against the width this node ends up at, not today's. A stage that split
    // a limb its elders did not would put the children somewhere else, and the
    // limb would rearrange itself as the tree grew.
    let grown_to = radius / habit.thrift;
    let minors = if spraying {
        twigs_at(seed)
    } else if grown_to > habit.bushy && depth <= 1 {
        2
    } else {
        1
    };
    let mut carried = radius;
    let mut leaving = Vec::with_capacity(minors);
    for _ in 0..minors {
        let (on, off) = shed(carried, habit.sibling);
        carried = on;
        leaving.push(off);
    }
    // Stands in for the sub-pixel branches the model does not draw; without it
    // limbs end as clubs.
    let tip = carried * BRANCH_THIN;

    // Only limbs off the trunk get a shoulder; a fork in the crown is two
    // near-equal limbs parting.
    let haunch = if depth == 0 { LIMB_HAUNCH } else { 1.0 };

    // No floor on the tip, since `disc` paints a pixel anyway; the ceiling
    // stops a stroke ending wider than its shoulder.
    let drawn_tip = tip.min(radius * haunch * TIP_UNDER_FOOT);
    let foot = radius * haunch;

    // Decided before the stroke is pushed, so the last one in a chain can taper
    // to nothing.
    let ending = depth >= BRANCH_DEPTH || tip < BRANCH_LEAST;

    let drawn_tip = if ending { 0.0 } else { drawn_tip };

    let taper = if depth == 0 {
        LIMB_TAPER
    } else {
        lerp(
            LIMB_TAPER + 0.3,
            TWIG_TAPER,
            depth as f32 / BRANCH_DEPTH as f32,
        )
    };

    out.push((
        depth,
        Growth {
            points: points.clone(),
            foot_radius: foot,
            tip_radius: drawn_tip,
            taper,
            rough: 0.5,
            swell: LIMB_SWELL,
            squash: 1.0,
            seed,
        },
    ));

    if ending {
        tips.push(Twig {
            at: *points.last().expect("a limb has a tip"),
            heading: (points[points.len() - 1] - points[points.len() - 2]).normalize_or(dir),
            radius: foot,
        });
        return;
    }

    // One child carries the limb on; the minor one leaves at a real angle,
    // shorter and thinner. Its side alternates with depth.
    let at = *points.last().expect("a limb has a tip");
    let side = if (depth + seed).is_multiple_of(2) {
        -1.0
    } else {
        1.0
    };

    // From the limb's actual end heading, not `dir`, or every tip kinks.
    let terminal = (points[points.len() - 1] - points[points.len() - 2]).normalize_or(dir);
    grow(
        out,
        forks,
        tips,
        habit,
        at,
        terminal,
        pulled(terminal, tip),
        // Shortened per generation too: the elastic law alone keeps the leader
        // at 99% of its length.
        length_of(length, radius, tip)
            * lerp(
                CARRY_SHRINK,
                CARRY_SHRINK * 0.92,
                depth as f32 / BRANCH_DEPTH as f32,
            ),
        tip,
        depth + 1,
        seed.wrapping_mul(2_654_435_761).wrapping_add(depth),
    );

    // Only forks with wood to shade; darkening twig forks pocks the crown.
    if radius > CROTCH_LEAST {
        forks.push(at);
    }
    for minor in 0..minors {
        let side = if minor == 0 { side } else { -side };

        // `t = least + (most - least) * u^bias`, stratified so two never
        // coincide.
        let least = if depth == 0 {
            ALONG_LEAST_LIMB
        } else {
            ALONG_LEAST
        };
        let slice = (minor as f32 + noise(seed, 80 + minor as i32)) / minors as f32;
        let along = least + (ALONG_MOST - least) * slice.powf(habit.along_bias);
        let step = (along * steps as f32)
            .round()
            .clamp(1.0, steps as f32 - 1.0) as usize;
        let at = points[step];

        // The parent's heading here, not at its start, or the child crosses
        // back over it.
        let run = (points[step + 1] - points[step - 1]).normalize_or(dir);

        // The parent's width here, with no floor, so `shed` stays faithful to
        // the taper.
        let width = lerp(radius * haunch, tip, along.powf(taper));

        let (kept, branch) = shed(width, habit.sibling);

        // Judged on width, not depth.
        let tipwards = ends_here(branch, depth + 1, habit.sibling);
        let fan = if tipwards { habit.twig_fan } else { 1.0 };
        let reach = if tipwards { TWIG_REACH } else { 1.0 };

        let (_, raw) = fork_angles(width, kept, branch);
        let leave = branch_angle(raw, branch, width);

        // Fan applied before the clamp; multiplying after pushed twigs past
        // ninety degrees.
        let leave = if tipwards { leave * fan } else { leave };
        let vary = (noise(seed, 60 + minor as i32) - 0.5) * 2.0 * BRANCH_SPLIT_VARY;
        let split = (leave + vary).clamp(
            SIDE_ANGLE_LEAST,
            if tipwards {
                TWIG_ANGLE_MOST
            } else {
                SIDE_ANGLE_MOST
            },
        );
        let turned = turn(run, side * split);
        let dir = pulled(turned.normalize(), branch);

        // The first twig carries the line on and lifts; the second stays
        // lateral and short.
        let dir = if tipwards && minor == 0 {
            (dir - Vec2::Y * TWIG_LIFT).normalize_or(dir)
        } else {
            dir
        };

        // Shorter the further along it leaves, so it cannot outrun its parent.
        let late = lerp(1.0, MINOR_LATE, along);
        let run_of = length_of(length, width, branch) * reach * late;

        let roll = noise(seed, 70 + minor as i32);
        let run_of = if tipwards {
            let most = if minor == 0 { TWIG_LONG } else { TWIG_SHORT };
            (run_of * lerp(TWIG_RUN_LEAST, most, roll.powf(TWIG_RUN_BIAS))).max(TWIG_SHORTEST)
        } else {
            run_of * (0.85 + roll * 0.3)
        };

        // Only twigs: nudging a bough towards gaps would undo its build.
        let dir = if tipwards {
            airiest(out, at, dir, run_of, seed ^ minor as u32)
        } else {
            dir
        };

        if width > CROTCH_LEAST {
            forks.push(at);
        }

        grow(
            out,
            forks,
            tips,
            habit,
            at,
            run,
            dir,
            run_of,
            branch,
            depth + 1,
            seed ^ (minor as u32)
                .wrapping_mul(1_597_334_677)
                .wrapping_add(depth),
        );
    }
}

/// Chains mostly end on [`BRANCH_LEAST`], not [`BRANCH_DEPTH`], so rules keyed
/// on depth barely fire.
fn ends_here(radius: f32, depth: u32, sibling: f32) -> bool {
    depth >= BRANCH_DEPTH || shed(radius, sibling).0 * BRANCH_THIN < BRANCH_LEAST
}

fn twigs_at(seed: u32) -> usize {
    match noise(seed, 91) {
        roll if roll < TWIG_NONE => 0,
        roll if roll < TWIG_NONE + TWIG_ONE => 1,
        _ => 2,
    }
}

/// Against the strokes grown so far, not a raster: it sees the parent and
/// earlier wood, not later twigs.
fn crowding(out: &[(u32, Growth)], at: Vec2) -> f32 {
    let mut near = 0.0;
    for (_, limb) in out {
        for point in limb.points.iter().step_by(TWIG_PROBE) {
            let gap = at.distance(*point);
            if gap < TWIG_ROOM {
                near += 1.0 - gap / TWIG_ROOM;
            }
        }
    }
    near
}

/// Luck multiplies the crowding rather than adding to it, so it stays
/// proportionate anywhere in the crown.
fn airiest(out: &[(u32, Growth)], from: Vec2, dir: Vec2, run: f32, seed: u32) -> Vec2 {
    let mut best = dir;
    let mut least = f32::MAX;
    for try_at in 0..TWIG_TRIES {
        let swing = lerp(
            -TWIG_SWING,
            TWIG_SWING,
            try_at as f32 / (TWIG_TRIES - 1) as f32,
        );
        let aim = turn(dir, swing);
        let luck = 1.0 + (noise(seed, 120 + try_at as i32) - 0.5) * 2.0 * TWIG_LUCK;
        let score = crowding(out, from + aim * run) * luck;
        if score < least {
            least = score;
            best = aim;
        }
    }
    best
}

/// Recorded while growing so leaf hangs from real buds rather than guessed
/// pixels.
#[derive(Clone, Copy, Debug)]
#[allow(
    dead_code,
    reason = "the shape a twig is, whether or not a caller reads all of it"
)]
pub struct Twig {
    /// In canvas pixels.
    pub at: Vec2,
    pub heading: Vec2,
    /// In pixels.
    pub radius: f32,
}

/// `normalize(d + w_l * l + w_g * g)`, weight scaled by width against the
/// trunk's foot. The clamp stops the angle law aiming a branch at the ground.
fn pulled(dir: Vec2, radius: f32) -> Vec2 {
    // Canvas y runs down, so up is -Y and gravity is +Y.
    let weight = (radius / TRUNK_FOOT).min(1.0);
    let dir = (dir - Vec2::Y * PHOTOTROPISM + Vec2::Y * GRAVITY * weight).normalize();
    if dir.y <= BRANCH_DROOP {
        return dir;
    }
    Vec2::new(dir.x, BRANCH_DROOP).normalize()
}

/// Bounds a limb so its whole chain fits the canvas, which is every tree's
/// atlas cell and so cannot grow to fit the tallest.
fn room_above(at: Vec2, dir: Vec2) -> f32 {
    let mut total = 0.0;
    let mut carried = 1.0;
    for _ in 0..=BRANCH_DEPTH {
        total += carried;
        carried *= CARRY_SHRINK;
    }

    // Bounded sideways too, or a low flat limb walks out through the wall.
    let sideways = if dir.x.abs() > 1e-3 {
        let wall = if dir.x > 0.0 {
            CANVAS_WIDTH as f32 - CANVAS_MARGIN - at.x
        } else {
            at.x - CANVAS_MARGIN
        };
        wall.max(2.0) / dir.x.abs()
    } else {
        f32::INFINITY
    };

    let upwards = (at.y - CANVAS_MARGIN).max(2.0) / (1.0 + BRANCH_CURL);

    // Divided by [`CHAIN_STRAIGHT`]: the chain never runs straight, and
    // bounding by the worst case starved the crown. The canvas test catches
    // overruns.
    sideways.min(upwards) / (total * CHAIN_STRAIGHT)
}

/// In pixels; anything touching the edge is visibly cut off.
const CANVAS_MARGIN: f32 = 4.0;

/// Anticlockwise on a canvas whose rows run down.
fn turn(v: Vec2, angle: f32) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

#[cfg(test)]
fn boughs(drawing: u32) -> Vec<Growth> {
    limbs(drawing)
        .0
        .into_iter()
        .filter(|(depth, _)| *depth == 0)
        .map(|(_, limb)| limb)
        .collect()
}

pub fn branches(drawing: u32) -> Vec<Growth> {
    limbs(drawing)
        .0
        .into_iter()
        .chain(crown(drawing).0)
        .map(|(_, limb)| limb)
        .collect()
}

pub fn forks(drawing: u32) -> Vec<Vec2> {
    let (_, mut out, _) = limbs(drawing);
    out.extend(crown(drawing).1);
    out
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn twigs(drawing: u32) -> Vec<Twig> {
    let (_, _, mut out) = limbs(drawing);
    out.extend(crown(drawing).2);
    out
}

/// A seedling's stem is shorter than a grown collar, and one that tall is a
/// stump with a twig in it.
fn collar_rise(drawing: u32) -> f32 {
    let trunk = trunk(drawing);
    let height = trunk.points[0].y - trunk.points.last().expect("a trunk has a top").y;
    COLLAR_RISE.min(height * COLLAR_SHARE)
}

pub fn collar(drawing: u32) -> Growth {
    let trunk = trunk(drawing);
    let rise = collar_rise(drawing);
    let points = (0..=6)
        .map(|step| {
            let along = step as f32 / 6.0;
            // Follows the trunk's line, so a leaning trunk leans out of its
            // collar.
            let (middle, _) = trunk_at(&trunk, base().y - rise * along);
            Vec2::new(middle, base().y - rise * along)
        })
        .collect();

    Growth {
        points,
        foot_radius: trunk.foot_radius * COLLAR_FLARE,
        tip_radius: trunk.foot_radius,
        taper: 0.55,
        rough: 1.1,
        swell: 0.0,
        squash: 0.72,
        seed: shape_of(drawing).wrapping_mul(9173).wrapping_add(41),
    }
}

/// Shared with the tests so the two cannot drift apart.
fn root_count(drawing: u32) -> u32 {
    FEWEST_ROOTS + (habit(drawing).maturity * (MOST_ROOTS - FEWEST_ROOTS) as f32).round() as u32
}

pub fn roots(drawing: u32) -> Vec<Growth> {
    let seed = shape_of(drawing).wrapping_mul(104_729).wrapping_add(7);
    let count = root_count(drawing);

    let spread = lerp(ROOT_YOUNG, 1.0, habit(drawing).maturity);

    let mut grown = Vec::new();
    for root in 0..count {
        let turn = root_turn(seed, root, count);
        let reach =
            (ROOT_REACH + (noise(seed, 200 + root as i32) - 0.5) * 2.0 * ROOT_REACH_VARY) * spread;

        let out = Vec2::new(turn.sin(), turn.cos() * ROOT_TRAVEL_SQUASH);
        let across = Vec2::new(out.y, -out.x);
        let bend = (noise(seed, 300 + root as i32) - 0.5) * 2.0 * ROOT_BEND;
        // A root leaving sideways has little forward travel to spend, and a
        // bend the other way curled it round behind the trunk.
        let bend = if bend * across.y < 0.0 {
            bend.clamp(-out.y / across.y.abs(), out.y / across.y.abs())
        } else {
            bend
        };
        let rise = ROOT_RISE * noise(seed, 600 + root as i32) * spread;

        let steps = steps_for(reach * (1.0 + ROOT_BEND));
        let points: Vec<Vec2> = (0..=steps)
            .map(|step| {
                let along = step as f32 / steps as f32;
                let sink = rise * (1.0 - along).powf(2.4);
                // The bend grows with the square of the distance, or the collar
                // looks like a spiral.
                base() + out * reach * along + across * bend * reach * along * along
                    - Vec2::Y * sink
            })
            .collect();

        let heft = (0.7 + noise(seed, 500 + root as i32) * 0.7) * (1.0 + rise / ROOT_RISE * 0.3);

        let foot = ROOT_FOOT * heft * girth(drawing);

        if heft > FORK_HEFT && noise(seed, 800 + root as i32) < FORK_SHARE {
            let at = (points.len() as f32 * FORK_ALONG) as usize;
            let off = (noise(seed, 900 + root as i32) - 0.5) * 2.0 * FORK_TURN;
            // Off a side root, turned away from the viewer it runs behind.
            let turn = if (turn + off).abs() > ROOT_SPREAD {
                turn - off
            } else {
                turn + off
            };
            let out = Vec2::new(turn.sin(), turn.cos() * ROOT_TRAVEL_SQUASH);
            let run = reach * (1.0 - FORK_ALONG) * FORK_REACH;

            let steps = steps_for(run);
            grown.push(Growth {
                points: (0..=steps)
                    .map(|step| {
                        let along = step as f32 / steps as f32;
                        points[at] + out * run * along
                    })
                    .collect(),
                foot_radius: lerp(foot, ROOT_TIP, FORK_ALONG.powf(1.15)) * FORK_FOOT,
                tip_radius: ROOT_TIP,
                taper: 1.15,
                rough: 0.5,
                swell: 0.0,
                squash: GROUND_SQUASH,
                seed: seed ^ root.wrapping_mul(40_503),
            });
        }

        grown.push(Growth {
            points,
            foot_radius: foot,
            tip_radius: ROOT_TIP,
            // Not too fast, or a root is gone before it clears the collar.
            taper: 1.35,
            rough: 0.55,
            swell: LIMB_SWELL,
            squash: GROUND_SQUASH,
            seed: seed ^ root.wrapping_mul(2_654_435_761),
        });
    }
    grown
}

/// Spread evenly and then jittered; at random, roots overlap and leave a bald
/// side.
fn root_turn(seed: u32, root: u32, count: u32) -> f32 {
    let step = ROOT_SPREAD * 2.0 / count as f32;
    let jitter = (noise(seed, 400 + root as i32) - 0.5) * step * 0.8;
    -ROOT_SPREAD + step * (root as f32 + 0.5) + jitter
}

pub fn draw(drawing: u32) -> Vec<[u8; 4]> {
    let pixels = (CANVAS_WIDTH * CANVAS_HEIGHT) as usize;
    let mut wood: Wood = vec![None; pixels];

    // Roots and trunk share one mask, so there is no shading seam at the
    // collar.
    for (stroke, root) in roots(drawing).into_iter().enumerate() {
        root.stamp(&mut wood, stroke as u32);
    }

    for (index, standing) in standing_wood(drawing).into_iter().enumerate() {
        if standing.is_some() {
            wood[index] = standing;
        }
    }

    settle(&mut wood);

    let mut canvas = vec![[0u8; 4]; pixels];
    cast_shadow(&mut canvas, drawing);
    shade(&mut canvas, &wood, &forks(drawing), drawing);
    canvas
}

const BRANCH_STROKE: u32 = 2_000;

/// Cut at the ground, or the trunk's end disc bulges below the line like a
/// stake.
fn standing_wood(drawing: u32) -> Wood {
    let pixels = (CANVAS_WIDTH * CANVAS_HEIGHT) as usize;
    let mut standing: Wood = vec![None; pixels];
    // Stroke ids well past the roots', so standing wood never shares one with a
    // root.
    collar(drawing).stamp(&mut standing, 1_000);
    // Before the trunk, so the trunk covers each bough's foot.
    for (stroke, branch) in branches(drawing).into_iter().enumerate() {
        branch.stamp(&mut standing, BRANCH_STROKE + stroke as u32);
    }
    trunk(drawing).stamp(&mut standing, 1_001);

    standing.truncate((GROUND + STANDING_SINK) as usize * CANVAS_WIDTH as usize);
    standing.resize(pixels, None);
    standing
}

/// Files single-pixel spurs and fills single-pixel notches, which fractional
/// disc positions leave.
fn settle(wood: &mut Wood) {
    for _ in 0..2 {
        let before = wood.clone();
        let grain = |x: i32, y: i32| {
            on_canvas(x, y)
                .then(|| before[(y * CANVAS_WIDTH as i32 + x) as usize])
                .flatten()
        };
        let solid = |x: i32, y: i32| grain(x, y).is_some();
        for y in 0..CANVAS_HEIGHT as i32 {
            for x in 0..CANVAS_WIDTH as i32 {
                let index = (y * CANVAS_WIDTH as i32 + x) as usize;

                // A spur has no neighbour in any of the eight directions;
                // judged on four, diagonal one-pixel twigs were eaten.
                let touching = [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (1, -1),
                    (-1, 1),
                    (-1, -1),
                ]
                .into_iter()
                .filter(|(dx, dy)| solid(x + dx, y + dy))
                .count();
                if solid(x, y) && touching == 0 {
                    wood[index] = None;
                }

                // Notches are judged on four, or every twig fattens back up.
                let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .filter(|(dx, dy)| solid(x + dx, y + dy))
                    .count();
                if !solid(x, y) && beside >= 3 {
                    // Takes a neighbour's frame: a frameless pixel has no
                    // shading rule.
                    wood[index] = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .into_iter()
                        .find_map(|(dx, dy)| grain(x + dx, y + dy));
                }
            }
        }
    }
}

fn cast_shadow(canvas: &mut [[u8; 4]], drawing: u32) {
    let spread = (ROOT_REACH + ROOT_REACH_VARY * 0.5) * SHADOW_SPREAD;
    let middle = base() - Vec2::new(LIGHT.x, -LIGHT.y) * SHADOW_THROW;

    for y in 0..CANVAS_HEIGHT {
        for x in 0..CANVAS_WIDTH {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let off = (at - middle) / Vec2::new(spread, spread * GROUND_SQUASH);
            let away = off.length();
            if away >= 1.0 {
                continue;
            }
            let edge = noise(
                shape_of(drawing).wrapping_mul(31).wrapping_add(5),
                (y * CANVAS_WIDTH + x) as i32,
            ) * 0.22;
            let spill = (1.0 - away * away) - edge;

            // A tighter, darker pool at the foot; one ellipse cannot be both.
            let close = (at - middle) / Vec2::new(POOL_SPREAD, POOL_SPREAD * GROUND_SQUASH);
            let pool = (1.0 - close.length()).max(0.0).powf(0.7) * POOL_DEPTH;

            let depth = (spill.clamp(0.0, 1.0) * SHADOW_ALPHA as f32)
                .max(pool.clamp(0.0, 1.0) * POOL_ALPHA as f32);
            canvas[(y * CANVAS_WIDTH + x) as usize] = [0, 0, 0, depth as u8];
        }
    }
}

/// Coloured in each stroke's own frame, not by canvas position, since the trunk
/// wanders.
fn shade(canvas: &mut [[u8; 4]], wood: &Wood, forks: &[Vec2], drawing: u32) {
    let seed = shape_of(drawing)
        .wrapping_mul(2_246_822_519)
        .wrapping_add(3);

    // A few fixed lines per tree; per-pixel noise reads as woodworm.
    let furrows = FEWEST_FURROWS
        + hash(IVec2::new(shape_of(drawing) as i32, 71)) % (MOST_FURROWS - FEWEST_FURROWS + 1);
    let channels: Vec<f32> = (0..furrows)
        .map(|furrow| {
            let step = 1.6 / furrows as f32;
            let jitter = (noise(seed, 700 + furrow as i32) - 0.5) * step * 0.7;
            -0.8 + step * (furrow as f32 + 0.5) + jitter
        })
        .collect();

    for y in 0..CANVAS_HEIGHT {
        for x in 0..CANVAS_WIDTH {
            let index = (y * CANVAS_WIDTH + x) as usize;
            let Some(grain) = wood[index] else {
                continue;
            };

            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let across = grain.across;

            // Lambert on a cylinder in the stroke's frame; the square root is
            // the surface bulging towards the viewer.
            let facing = grain.normal.dot(LIGHT_2D);
            let light = across * facing + (1.0 - across * across).max(0.0).sqrt() * LIGHT_DEPTH;

            let mut tone = if light > TONE_LIT {
                BARK_LIT
            } else if light > TONE_BODY {
                BARK
            } else if light > TONE_SHADE {
                BARK_SHADE
            } else {
                BARK_CREVICE
            };

            let solid = |dx: i32, dy: i32| {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                on_canvas(nx, ny) && wood[(ny * CANVAS_WIDTH as i32 + nx) as usize].is_some()
            };

            // Counted in pixels from the edge along the stroke's normal, so
            // narrow limbs get a rim and it wraps round a limb rather than
            // along it.
            if grain.radius > RIM_LEAST {
                let away = grain.normal * if facing > 0.0 { -1.0 } else { 1.0 };
                let step = |n: f32| ((away.x * n).round() as i32, (away.y * n).round() as i32);
                let (ax, ay) = step(1.0);
                let (bx, by) = step(2.0);
                let (lx, ly) = (-ax, -ay);

                if !solid(lx, ly) && light > TONE_SHADE {
                    tone = BARK_LIT;
                } else if !solid(ax, ay) {
                    // Rim lifted by bounce; ending dark reads as a flat board.
                    tone = BARK_SHADE;
                } else if !solid(bx, by) && light < TONE_BODY {
                    // The core shadow sits a pixel inside the rim.
                    tone = BARK_CREVICE;
                }
            }

            // Lit half only; on the dark side it just thickens the shade.
            if grain.radius > FURROW_LEAST && light > TONE_SHADE {
                for (furrow, channel) in channels.iter().enumerate() {
                    // Per furrow and in steps along the stroke: shared drift
                    // kinks the trunk, per-row drift zigzags.
                    let step = (grain.along * FURROW_STEPS) as i32;
                    let drift =
                        (noise(seed, 900 + furrow as i32 * 131 + step) - 0.5) * FURROW_WANDER;
                    if (across - (channel + drift)).abs() < FURROW_WIDTH {
                        tone = darker(tone);
                    }
                }
            }

            if at.y >= GROUND && !solid(0, 1) {
                tone = BARK_CREVICE;
            }

            let into_ground = ((at.y - (GROUND - FOOT_SHADE)) / FOOT_SHADE).clamp(0.0, 1.0);
            if into_ground > 0.0 && noise(seed, 400 + index as i32) < into_ground {
                tone = darker(tone);
            }

            canvas[index] = crotch(tone, at, forks);
        }
    }
}

fn crotch(tone: [u8; 3], at: Vec2, forks: &[Vec2]) -> [u8; 4] {
    // Below the fork point: the dark gathers in the V under it.
    let inside = forks
        .iter()
        .any(|fork| at.y >= fork.y - 1.0 && at.distance(*fork) < CROTCH_REACH);
    let tone = if inside { darker(tone) } else { tone };
    [tone[0], tone[1], tone[2], 255]
}

/// Steps down the existing palette; mixing a new shade muddies pixel art.
fn darker(tone: [u8; 3]) -> [u8; 3] {
    match tone {
        BARK_LIT => BARK,
        BARK => BARK_SHADE,
        _ => BARK_CREVICE,
    }
}

/// Below the collar it holds the collar's middle and width.
fn trunk_at(trunk: &Growth, y: f32) -> (f32, f32) {
    let last = trunk.points.len() - 1;

    // Interpolated within the segment; snapping to control points gave stepped
    // answers downstream.
    let mut segment = 0;
    let mut u = 0.0;
    for index in 0..last {
        let (top, bottom) = (trunk.points[index], trunk.points[index + 1]);
        let span = bottom.y - top.y;
        if span.abs() < f32::EPSILON {
            continue;
        }
        let at = (y - top.y) / span;
        if (0.0..=1.0).contains(&at) {
            segment = index;
            u = at;
            break;
        }
        if at > 1.0 {
            segment = index;
            u = 1.0;
        }
    }

    let (top, bottom) = (trunk.points[segment], trunk.points[segment + 1]);
    let middle = lerp(top.x, bottom.x, u);
    let along = (segment as f32 + u) / last as f32;

    // Same taper law as `Growth::stamp`, so this matches the drawn trunk. Swell
    // is left out so a bough's wood does not depend on a wobble.
    (
        middle,
        lerp(trunk.foot_radius, trunk.tip_radius, along.powf(trunk.taper)).max(1.0),
    )
}

/// Sets how often the edge is chewed; connectivity comes from `Growth::stamp`'s
/// walk.
fn steps_for(length: f32) -> usize {
    (length / STAMP_SPACING).ceil().max(6.0) as usize
}

/// Under a pixel, so stamps overlap even on one-pixel strokes.
const STAMP_SPACING: f32 = 0.7;

/// Covers no pixel by area; it keeps the centre pixel `disc` always paints.
const TRACE: f32 = 0.01;

pub(crate) fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// In `0.0..1.0`.
pub(crate) fn noise(seed: u32, step: i32) -> f32 {
    hash(IVec2::new(step, seed as i32)) as f32 / u32::MAX as f32
}

// ---------------------------------------------------------------------------
// Planting
// ---------------------------------------------------------------------------

use rareicon_world::props::{GIRTH_LEAST, GIRTH_MOST, GROUND_SQUASH, TRUNK_FOOT, girth};
pub use rareicon_world::props::{GROVE, roots_at, shape_at};

/// Chebyshev radius, in chunks.
const TREE_RADIUS: i32 = 1;

#[derive(Component, Clone, Copy)]
pub struct Rooted {
    /// The lattice cell, which identifies it.
    pub cell: IVec2,
    pub drawing: u32,
    /// Whether somebody put it there, as against the world growing it. A
    /// field, so no observer can read the tree before the answer arrives.
    pub planted: bool,
    /// World units above its foot, filled in from the atlas at spawn.
    pub top: f32,
    /// World units either side of the trunk, filled in from the atlas at spawn.
    pub wide: f32,
}

/// `docs/itemdb` names. Nothing reads them yet; the `crate::docs` tests hold
/// each to a row.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub const YIELDS: [&str; 3] = ["log", "bark", "branches"];

/// Age class without the build: a sapling of either build is the same armful of
/// sticks. The world crate's, so the server pays for the same tree.
pub use rareicon_world::yields::Bulk;
use rareicon_world::yields::{GROWN, SAPLING};

impl Rooted {
    pub fn bulk(self) -> Bulk {
        rareicon_world::yields::bulk(self.drawing)
    }

    /// The `docs/mapdb` node; [`YIELDS`] are what felling it gives.
    pub fn node(self) -> &'static str {
        rareicon_world::yields::tree_node(self.drawing)
    }
}

impl Rooted {
    /// Title case, to match the flower names beside it in the readout.
    pub fn name(self) -> &'static str {
        let habit = habit(self.drawing);
        match (habit.build, habit.maturity) {
            (_, age) if age < SAPLING => "Sapling",
            (Build::Spreading, age) if age < GROWN => "Young Oak",
            (Build::Spreading, _) => "Old Oak",
            (Build::Upright, age) if age < GROWN => "Young Elm",
            (Build::Upright, _) => "Old Elm",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Cell {
    /// World units, measured off the drawing: the canvas leaves room for a
    /// canopy.
    pub top: f32,
    /// World units, measured off the drawing, for placing things inside the
    /// crown.
    pub wide: f32,
}

/// The day each felled tree went, by lattice cell, a tree respawning as a new
/// entity; past [`STUMP_DAYS`] the cell is generation's again.
#[derive(Resource, Default)]
pub struct Felled(pub HashMap<IVec2, u32>);

/// What a felled tree leaves where it stood until a seedling comes up on it.
///
/// Not a [`Rooted`]: there is nothing here to fell, and what streams trees
/// counts those against generation to see what has changed.
#[derive(Component)]
pub struct Stump {
    pub drawing: u32,
}

/// The felled cells whose trunk stood in `coord` and that nothing has come
/// up on yet, with the drawing of what generation grew there.
#[cfg(test)]
fn stumps_in(
    coord: ChunkCoord,
    now: rareicon_world::WorldTime,
    felled: &Felled,
    fed: &Fed,
) -> impl Iterator<Item = (IVec2, Stump)> {
    stumps_of(&grove_of(coord), now, felled, fed)
        .collect::<Vec<_>>()
        .into_iter()
}

/// [`stumps_in`] off a grove already worked out.
fn stumps_of<'a>(
    grove: &'a Grove,
    now: rareicon_world::WorldTime,
    felled: &'a Felled,
    fed: &'a Fed,
) -> impl Iterator<Item = (IVec2, Stump)> + 'a {
    let unfelled = Felled::default();
    grove.0.iter().filter_map(move |&(cell, shape)| {
        if !felled.0.contains_key(&cell) || grown_at(cell, now, felled, fed).is_some() {
            return None;
        }
        let was = rooted(cell, shape, grown_at(cell, now, &unfelled, fed)?);
        Some((
            cell,
            Stump {
                drawing: was.drawing,
            },
        ))
    })
}

/// Dressed once the drawing it was cut from is painted, as a tree is.
fn dress_stumps(
    mut commands: Commands,
    canopies: Res<Canopies>,
    bare: Query<(Entity, &Stump), Without<Form>>,
) {
    for (entity, stump) in &bare {
        let Some(held) = canopies.get(stump.drawing) else {
            continue;
        };
        commands
            .entity(entity)
            .insert((Form(held.stump.clone()), Paint(canopies.material.clone())));
    }
}

/// Where a stump stands, and what it is drawn with, ready to spawn.
pub fn stump_at(cell: IVec2, drawing: u32) -> (Stump, Transform) {
    let at = roots_at(cell);
    (
        Stump { drawing },
        Transform::from_translation(at.extend(sort_z_at(at.y))),
    )
}

/// Growing weather given by hand, in days of it, by lattice cell: mirrored,
/// so this client draws the tree the server is pricing.
#[derive(Resource, Default)]
pub struct Fed(pub HashMap<IVec2, f32>);

/// Keyed by cell, so a half-cut tree streams back half cut.
#[derive(Resource, Default)]
pub struct Cuts(pub HashMap<IVec2, Cut>);

/// Mirrored in [`Cuts`] so it survives the chunk despawning; the face is kept
/// too, so a notch does not change sides.
#[derive(Component, Clone, Copy, Default)]
pub struct Cut {
    pub blows: u32,
    pub side: Side,
    /// The drawing the first blow landed on: a tree grows while it is felled,
    /// and a stage costs more blows than the one before.
    pub drawing: u32,
}

/// A child of the trunk, so it sorts, despawns and falls with it.
#[derive(Component)]
pub struct CutMark;

/// Despawning it takes the chunk's trees with it in one command.
#[derive(Component, Default)]
struct Planted;

impl Scatter for Planted {
    const RADIUS: i32 = TREE_RADIUS;
}

pub struct TreePlugin;

impl Plugin for TreePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Felled>()
            .init_resource::<Fed>()
            .init_resource::<Cuts>()
            .init_resource::<Spread<Planted>>()
            .init_resource::<Pending<Grove>>()
            .init_resource::<Groves>()
            .add_message::<Restream>()
            .add_systems(
                Update,
                (
                    grow_overnight,
                    widen::<Planted>,
                    stream_trees,
                    dress_unpainted,
                    dress_cuts,
                    dress_stumps,
                )
                    .chain()
                    .in_set(GameSet::Streaming)
                    .run_if(not(crate::museum::open)),
            );
    }
}

/// Measured with leaf on; the drawing itself is the canopy material's job.
pub fn measured(in_leaf: &[[u8; 4]]) -> Cell {
    Cell {
        top: top_of(in_leaf),
        wide: half_width_of(in_leaf),
    }
}

/// The wider side rather than half the span, so a leaning crown is covered.
fn half_width_of(tree: &[[u8; 4]]) -> f32 {
    let mut out: f32 = 0.0;
    for y in 0..CANVAS_HEIGHT {
        for x in 0..CANVAS_WIDTH {
            if tree[(y * CANVAS_WIDTH + x) as usize][3] == 255 {
                out = out.max((x as f32 + 0.5 - base().x).abs());
            }
        }
    }
    out
}

/// Recolours rather than removes, so silhouette, collision and sorting do not
/// change.
fn notch(tree: &[[u8; 4]], drawing: u32, step: u32, side: Side) -> Vec<[u8; 4]> {
    let mut cut = tree.to_vec();
    if step == 0 {
        return cut;
    }

    let trunk = trunk(drawing);
    let share = step as f32 / (CHOP_STEPS - 1) as f32;
    let middle = GROUND - NOTCH_AT;

    for step in 0..NOTCH_TALL as i32 {
        let y = (middle - NOTCH_TALL / 2.0 + step as f32).round();
        let row = y as i32;
        if !on_canvas(0, row) {
            continue;
        }
        let (centre, _) = trunk_at(&trunk, y);

        // Found from the drawn edges: the nominal width ignores swell and
        // roughness and put the notch off the wood.
        let solid =
            |x: i32| on_canvas(x, row) && tree[(row * CANVAS_WIDTH as i32 + x) as usize][3] == 255;
        let from = centre.round() as i32;
        if !solid(from) {
            continue;
        }
        let left = (0..=from)
            .rev()
            .take_while(|x| solid(*x))
            .last()
            .unwrap_or(from);
        let right = (from..CANVAS_WIDTH as i32)
            .take_while(|x| solid(*x))
            .last()
            .unwrap_or(from);

        // Cubed so the cut keeps its depth across most of its height.
        let up = (y - middle).abs() / (NOTCH_TALL / 2.0);
        let across = (right - left + 1) as f32;
        let into = across * NOTCH_DEEP * share * (1.0 - up.powi(3)).max(0.0);
        if into < 1.0 {
            continue;
        }

        for step in 0..into.round() as i32 {
            let x = match side {
                Side::West => left + step,
                Side::East => right - step,
            };
            if !solid(x) {
                break;
            }
            let index = (row * CANVAS_WIDTH as i32 + x) as usize;
            // Rings are concentric about the pith, nudged per row so they do
            // not read as a target.
            let from_pith = (x as f32 + 0.5 - centre).abs();
            let wander = (noise(trunk.seed ^ 0x9E37, row) - 0.5) * 0.7;
            let ring = ((from_pith + wander) / RING_STEP).floor() as i32;

            let ramp = match side {
                Side::West => CUT_WEST,
                Side::East => CUT_EAST,
            };

            let tone = if from_pith < PITH {
                ramp[3]
            } else if (step as f32) > into - 1.5 {
                ramp[2]
            } else if ring.rem_euclid(2) == 0 {
                ramp[0]
            } else {
                ramp[1]
            };
            cut[index] = [tone[0], tone[1], tone[2], 255];
        }
    }

    cut
}

/// Scales with age, so a veteran takes real work.
pub use rareicon_world::props::{BLOWS_MOST, blows_to_fell};

/// The streamer calls this too, to restore a half-cut tree.
pub fn step_of(blows: u32, drawing: u32) -> u32 {
    if blows == 0 {
        return 0;
    }
    // Scaled so the felling blow lands on the deepest cut and every swing
    // shows.
    let needed = blows_to_fell(drawing).max(1);
    let through = (blows.min(needed) as f32 / needed as f32 * (CHOP_STEPS - 1) as f32).ceil();
    (through as u32).clamp(1, CHOP_STEPS - 1)
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn draw_stage(drawing: u32, step: u32, side: Side) -> Vec<[u8; 4]> {
    notch(&draw(drawing), drawing, step, side)
}

/// Against the slot the drawing is held in, not the drawing.
pub fn cut_cell(slot: u32, step: u32, side: Side) -> usize {
    let row = side as u32 * CHOP_STEPS + step.min(CHOP_STEPS - 1);
    (row * SLOTS + slot) as usize
}

pub fn cut_layout() -> TextureAtlasLayout {
    TextureAtlasLayout::from_grid(
        UVec2::new(CUT_WIDE, CUT_HIGH),
        SLOTS,
        CHOP_STEPS * 2,
        None,
        None,
    )
}

/// World units from the foot, following the trunk's centerline so a leaning
/// tree's cut sits on the bole.
pub fn cut_at(drawing: u32) -> Vec2 {
    let (centre, _) = trunk_at(&trunk(drawing), GROUND - NOTCH_AT);
    Vec2::new(centre - base().x, NOTCH_AT)
}

/// A drawing's notch at every depth, one small cell above the next, side then
/// step. Separate from the tree atlas, so each depth costs a small cell rather
/// than a whole canvas.
pub fn cut_frames(drawing: u32, tree: &[[u8; 4]]) -> Vec<[u8; 4]> {
    let mut frames = vec![[0u8; 4]; (CUT_WIDE * CUT_HIGH * CHOP_STEPS * 2) as usize];
    let at = cut_at(drawing);
    let left = (base().x + at.x).round() as i32 - CUT_WIDE as i32 / 2;
    let top = (base().y - at.y).round() as i32 - CUT_HIGH as i32 / 2;

    for side in [Side::West, Side::East] {
        for step in 0..CHOP_STEPS {
            let cut = notch(tree, drawing, step, side);
            let row = (side as u32 * CHOP_STEPS + step) as usize;
            for y in 0..CUT_HIGH as i32 {
                for x in 0..CUT_WIDE as i32 {
                    let (from_x, from_y) = (left + x, top + y);
                    if !on_canvas(from_x, from_y) {
                        continue;
                    }
                    let from = (from_y * CANVAS_WIDTH as i32 + from_x) as usize;
                    // Only opened wood; copying the rest would draw a stale
                    // trunk over the real one.
                    if !OPEN_WOOD.contains(&[tree[from][0], tree[from][1], tree[from][2]])
                        && !OPEN_WOOD.contains(&[cut[from][0], cut[from][1], cut[from][2]])
                    {
                        continue;
                    }
                    frames
                        [(row * CUT_HIGH as usize + y as usize) * CUT_WIDE as usize + x as usize] =
                        cut[from];
                }
            }
        }
    }
    frames
}

/// In pixels.
fn top_of(tree: &[[u8; 4]]) -> f32 {
    let highest = (0..CANVAS_HEIGHT)
        .find(|&y| (0..CANVAS_WIDTH).any(|x| tree[(y * CANVAS_WIDTH + x) as usize][3] == 255))
        .unwrap_or(0);
    base().y - highest as f32
}

/// The tree in a cell as it stands after `grown` days of growing weather.
///
/// `since` is the growing weather the tree itself has had, which is not the
/// world's: a tree that came up on a stump started from nothing.
#[cfg(test)]
pub fn tree_at(cell: IVec2, since: f32) -> Option<Rooted> {
    Some(rooted(cell, shape_at(cell)?, since))
}

/// [`tree_at`] with the cell's shape already asked.
fn rooted(cell: IVec2, shape: u32, since: f32) -> Rooted {
    Rooted {
        cell,
        drawing: drawing_of(shape, Stage::at(rareicon_world::props::age_of(since))),
        // Generation grew it; an orchard arrives by another road.
        planted: false,
        top: 0.0,
        wide: 0.0,
    }
}

/// Driven off [`Cut`], so a fresh hit and a tree streamed back half cut take
/// the same path.
fn dress_cuts(
    mut commands: Commands,
    canopies: Res<Canopies>,
    cut: Query<(Entity, &Rooted, &Cut, Option<&Children>), Changed<Cut>>,
    mut marks: Query<&mut Sprite, With<CutMark>>,
) {
    for (entity, rooted, cut, children) in &cut {
        if cut.blows == 0 {
            continue;
        }
        // Against the drawing the felling was priced at, so the notch and the
        // blows left agree.
        let step = step_of(cut.blows, cut.drawing);
        let Some(held) = canopies.get(rooted.drawing) else {
            continue;
        };
        let index = cut_cell(held.slot, step, cut.side);

        let worn = children
            .into_iter()
            .flatten()
            .find(|child| marks.contains(**child))
            .copied();

        if let Some(worn) = worn {
            if let Ok(mut sprite) = marks.get_mut(worn)
                && let Some(atlas) = sprite.texture_atlas.as_mut()
            {
                atlas.index = index;
            }
            continue;
        }

        let at = cut_at(rooted.drawing);
        commands.entity(entity).with_children(|tree| {
            tree.spawn((
                CutMark,
                Sprite {
                    image: canopies.cuts.clone(),
                    texture_atlas: Some(TextureAtlas {
                        layout: canopies.cut_layout.clone(),
                        index,
                    }),
                    ..default()
                },
                // A small z step: a whole unit would clear the next tree south
                // too.
                Transform::from_translation(at.extend(CUT_Z)),
            ));
        });
    }
}

/// Smaller than the gap between two trees' sort keys.
const CUT_Z: f32 = 0.0005;

/// The world crate's footprint, so the server stops a walker at the same bark.
pub fn blocking_for_trunk(drawing: u32) -> Blocking {
    Blocking {
        half: rareicon_world::props::trunk_half(drawing),
    }
}

fn grow_overnight(
    clock: Res<crate::world::clock::Clock>,
    felled: Res<Felled>,
    fed: Res<Fed>,
    spread: Res<Spread<Planted>>,
    groves: Res<Groves>,
    mut last: Local<Option<u32>>,
    standing: Query<&Rooted, Without<crate::scenery::chop::Falling>>,
    mut restream: MessageWriter<Restream>,
) {
    let now = clock.0;
    if last.replace(now.day()).is_none_or(|was| was == now.day()) {
        return;
    }
    let mut drawn: HashMap<ChunkCoord, Vec<(IVec2, u32)>> = HashMap::default();
    for tree in standing.iter().filter(|tree| !tree.planted) {
        drawn
            .entry(ChunkCoord::from_world(roots_at(tree.cell)))
            .or_default()
            .push((tree.cell, tree.drawing));
    }
    for coord in spread.held() {
        let Some(grove) = groves.0.get(&coord) else {
            continue;
        };
        let mut want: Vec<_> = standing_in(grove, now, &felled, &fed)
            .map(|tree| (tree.cell, tree.drawing))
            .collect();
        let mut have = drawn.remove(&coord).unwrap_or_default();
        want.sort_by_key(|(cell, _)| (cell.x, cell.y));
        have.sort_by_key(|(cell, _)| (cell.x, cell.y));
        if want != have {
            restream.write(Restream(coord));
        }
    }
}

fn stream_trees(
    mut commands: Commands,
    mut canopies: ResMut<Canopies>,
    felled: Res<Felled>,
    fed: Res<Fed>,
    cuts: Res<Cuts>,
    clock: Res<crate::world::clock::Clock>,
    mut spread: ResMut<Spread<Planted>>,
    mut planning: ResMut<Pending<Grove>>,
    mut groves: ResMut<Groves>,
    mut restream: MessageReader<Restream>,
    player: Query<&Transform, With<Player>>,
    pan: Res<crate::actor::camera::Pan>,
    mut held: Local<Vec<ChunkCoord>>,
) {
    spread.forget_planned(&mut commands, &mut restream, &mut planning);
    let Some(centre) = viewed_from(&player, &pan) else {
        return;
    };
    let now = clock.0;

    let plan = |coord| move || grove_of(coord);
    spread.around_planned(
        &mut commands,
        centre,
        &mut planning,
        plan,
        |commands, coord, parent, grove| {
            let planting: Vec<_> = standing_in(&grove, now, &felled, &fed)
                .map(|tree| {
                    canopies.want(tree.drawing);
                    let at = roots_at(tree.cell);
                    let cut = cuts.0.get(&tree.cell).copied().unwrap_or_default();
                    (
                        ChildOf(parent),
                        tree,
                        Unpainted,
                        // Pinned at the foot, so the tree sorts by the point it
                        // stands on.
                        cut,
                        Transform::from_translation(at.extend(sort_z_at(at.y))),
                        blocking_for_trunk(tree.drawing),
                    )
                })
                .collect();

            commands.spawn_batch(planting);

            let stumps: Vec<_> = stumps_of(&grove, now, &felled, &fed)
                .map(|(cell, stump)| {
                    canopies.want(stump.drawing);
                    (ChildOf(parent), stump_at(cell, stump.drawing))
                })
                .collect();
            commands.spawn_batch(stumps);
            groves.0.insert(coord, grove);
        },
    );
    held.clear();
    held.extend(spread.held());
    if groves.0.keys().any(|coord| !held.contains(coord)) {
        groves.0.retain(|coord, _| held.contains(coord));
    }
}

/// Where generation stands a tree in a chunk, and the tree's shape: a cell's
/// question asks the world about water, edges, structures and roads, and in a
/// region nothing has asked yet that is seconds. So it is worked out on a
/// worker, and only how far each tree has grown is decided on the frame.
pub struct Grove(Vec<(IVec2, u32)>);

fn grove_of(coord: ChunkCoord) -> Grove {
    let origin = coord.origin_tile();
    let first = origin.div_euclid(IVec2::splat(GROVE)) - IVec2::ONE;
    let last =
        (origin + IVec2::splat(CHUNK_TILES as i32)).div_euclid(IVec2::splat(GROVE)) + IVec2::ONE;
    Grove(
        (first.y..=last.y)
            .flat_map(|y| (first.x..=last.x).map(move |x| IVec2::new(x, y)))
            // The chunk first: it is a hash, and the shape is the world's.
            .filter(|cell| ChunkCoord::from_world(roots_at(*cell)) == coord)
            .filter_map(|cell| Some((cell, shape_at(cell)?)))
            .collect(),
    )
}

/// The grove of every chunk on the ground, so the overnight check asks the
/// world nothing.
#[derive(Resource, Default)]
struct Groves(HashMap<ChunkCoord, Grove>);

/// The trees standing in a grove as of `now`.
fn standing_in<'a>(
    grove: &'a Grove,
    now: rareicon_world::WorldTime,
    felled: &'a Felled,
    fed: &'a Fed,
) -> impl Iterator<Item = Rooted> + 'a {
    grove.0.iter().filter_map(move |&(cell, shape)| {
        Some(rooted(cell, shape, grown_at(cell, now, felled, fed)?))
    })
}

/// A tree whose drawing is still being painted: it stands, and blocks, but is
/// not drawn yet.
#[derive(Component)]
pub struct Unpainted;

/// Measured off the painting, so a tree waiting on one is a point until then.
fn dress_unpainted(
    mut commands: Commands,
    canopies: Res<Canopies>,
    mut waiting: Query<(Entity, &mut Rooted, Option<&mut Cut>, Has<Paint>), With<Unpainted>>,
) {
    for (entity, mut rooted, cut, apart) in &mut waiting {
        let Some(held) = canopies.get(rooted.drawing) else {
            continue;
        };
        rooted.top = held.cell.top;
        rooted.wide = held.cell.wide;
        let mut tree = commands.entity(entity);
        tree.remove::<Unpainted>().insert(Form(held.plain.clone()));
        // A blow or a fall may have handed it a material of its own already.
        if !apart {
            tree.insert(Paint(canopies.material.clone()));
        }
        // Its notch waited on the cut atlas too.
        if let Some(mut cut) = cut {
            cut.set_changed();
        }
    }
}

/// Cells straddle chunks, so each tree is claimed by the chunk its trunk stands
/// in.
#[cfg(test)]
fn trees_in(
    coord: ChunkCoord,
    now: rareicon_world::WorldTime,
    felled: &Felled,
    fed: &Fed,
) -> impl Iterator<Item = Rooted> {
    standing_in(&grove_of(coord), now, felled, fed)
        .collect::<Vec<_>>()
        .into_iter()
}

/// The world crate's rule, asked with what this client knows about fellings
/// and feedings.
pub(crate) fn grown_at(
    cell: IVec2,
    now: rareicon_world::WorldTime,
    felled: &Felled,
    fed: &Fed,
) -> Option<f32> {
    rareicon_world::props::grown_at(
        cell,
        now,
        felled.0.get(&cell).copied(),
        fed.0.get(&cell).copied().unwrap_or_default(),
    )
}

/// Rise over run.
const PERCH_SLOPE: f32 = 0.85;

/// Canvas pixels above the foot, clear of the player's head.
const PERCH_LOWEST: f32 = 26.0;

/// Enough points that the centerline's wander does not drown out the limb's
/// direction.
const PERCH_SPAN: usize = 4;

/// In canvas pixels of radius.
const PERCH_THICK: f32 = 0.7;

/// In canvas pixels; a bird is eight across.
const PERCH_APART: f32 = 9.0;

/// Bounds the search; past a handful another perch adds nothing.
const MOST_PERCHES: usize = 8;

/// Offsets from the tree's foot in world units, y up. Taken from the drawn
/// limbs, so a bird lands on real wood.
pub fn perches(drawing: u32) -> Vec<Vec2> {
    let base = base();
    let mut found: Vec<Vec2> = Vec::new();

    for limb in branches(drawing) {
        let last = (limb.points.len() - 1).max(1) as f32;
        // Direction read over several points; per-step wander makes flat limbs
        // look steep.
        let span = PERCH_SPAN.min(limb.points.len().saturating_sub(1)).max(1);
        for (index, run) in limb.points.windows(span + 1).enumerate() {
            let (from, to) = (run[0], run[span]);
            let along_limb = to - from;
            if along_limb.x.abs() < 1.0 || along_limb.y.abs() > along_limb.x.abs() * PERCH_SLOPE {
                continue;
            }

            // Same thickness rule as `Growth::stamp`, minus the wobble.
            let along = (index as f32 + span as f32 / 2.0) / last;
            let radius = lerp(limb.foot_radius, limb.tip_radius, along.powf(limb.taper));
            if radius < PERCH_THICK {
                continue;
            }

            let at = from.midpoint(to);
            // The canvas runs down and the world runs up.
            let perch = Vec2::new(at.x - base.x, base.y - at.y);
            if perch.y < PERCH_LOWEST {
                continue;
            }
            if found
                .iter()
                .any(|taken| taken.distance(perch) < PERCH_APART)
            {
                continue;
            }

            found.push(perch);
            if found.len() == MOST_PERCHES {
                return found;
            }
        }
    }

    found
}

#[cfg(test)]
mod tests {
    /// Frames until every grove round the player has landed from the workers
    /// and been planted.
    fn planted(app: &mut bevy::app::App) {
        use crate::world::scatter::Spread;

        let side = (super::TREE_RADIUS * 2 + 1) as usize;
        let waited = std::time::Instant::now();
        loop {
            app.update();
            let world = app.world();
            if world.resource::<super::Pending<super::Grove>>().in_flight() == 0
                && world.resource::<Spread<super::Planted>>().loaded() == side * side
            {
                return;
            }
            assert!(waited.elapsed().as_secs() < 60, "the groves never landed");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn every_tree_has_branches_a_bird_can_sit_on() {
        for drawing in grown() {
            let perches = perches(drawing);
            assert!(
                !perches.is_empty(),
                "drawing {drawing} is a tree with nowhere to land"
            );
            assert!(
                perches.len() <= MOST_PERCHES,
                "drawing {drawing} offers {} perches",
                perches.len()
            );

            for perch in &perches {
                assert!(
                    perch.y >= PERCH_LOWEST,
                    "drawing {drawing} has a perch {} off the ground",
                    perch.y
                );
                assert!(
                    perch.x.abs() < CANVAS_WIDTH as f32 / 2.0,
                    "drawing {drawing} has a perch {} out from the trunk",
                    perch.x
                );
            }

            for (which, perch) in perches.iter().enumerate() {
                for other in &perches[which + 1..] {
                    assert!(
                        perch.distance(*other) >= PERCH_APART,
                        "drawing {drawing} has two perches {perch} and {other} in one place"
                    );
                }
            }
        }
    }

    /// The only check that catches a coordinate system flipped the wrong way
    /// up.
    #[test]
    fn a_perch_lands_on_the_tree_it_came_from() {
        for drawing in 0..DRAWINGS {
            let pixels = draw(drawing);
            let base = base();
            for perch in perches(drawing) {
                let at = Vec2::new(base.x + perch.x, base.y - perch.y);
                let near = (-1..=1)
                    .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                    .any(|(dx, dy)| {
                        let x = at.x.round() as i32 + dx;
                        let y = at.y.round() as i32 + dy;
                        if x < 0 || y < 0 || x >= CANVAS_WIDTH as i32 || y >= CANVAS_HEIGHT as i32 {
                            return false;
                        }
                        pixels[(y as u32 * CANVAS_WIDTH + x as u32) as usize][3] > 0
                    });
                assert!(near, "drawing {drawing} perches at {perch}, off the tree");
            }
        }
    }

    use super::*;
    use crate::scenery::leaf;
    use crate::world::chunk::TILE_SIZE;

    /// A felled tree leaves a stump until the seedling comes up on it, and
    /// none where nothing was felled.
    #[test]
    fn a_stump_stands_until_the_seedling_does() {
        let centre = wooded();
        let tree = trees_in(centre, fresh(), &Felled::default(), &Fed::default())
            .next()
            .expect("a wooded chunk with no tree");
        let went = fresh().day();
        let felled = Felled(HashMap::from_iter([(tree.cell, went)]));
        let fed = Fed::default();
        let stumps = |day: u32| {
            stumps_in(
                centre,
                rareicon_world::WorldTime::from_days(day as f64),
                &felled,
                &fed,
            )
            .map(|(cell, _)| cell)
            .collect::<Vec<_>>()
        };

        assert_eq!(
            stumps(went),
            vec![tree.cell],
            "no stump where it was felled"
        );
        assert!(
            stumps(went + rareicon_world::props::STUMP_DAYS).is_empty(),
            "the stump outlived the seedling that came up on it"
        );
        assert_eq!(
            stumps_in(centre, fresh(), &Felled::default(), &fed).count(),
            0,
            "a stump where nothing was felled"
        );
    }

    #[test]
    fn a_stump_in_view_sprouts_when_the_day_turns() {
        use crate::scenery::canopy::{CanopyMaterial, build as build_canopies};
        use crate::world::clock::Clock;

        let centre = wooded();
        let cell = trees_in(centre, fresh(), &Felled::default(), &Fed::default())
            .next()
            .expect("a wooded chunk with no tree")
            .cell;
        let went = fresh().day();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<TextureAtlasLayout>>()
            .init_resource::<Assets<CanopyMaterial>>()
            .init_resource::<Clock>()
            .insert_resource(Felled(HashMap::from_iter([(cell, went)])))
            .init_resource::<Fed>()
            .init_resource::<Cuts>()
            .init_resource::<Spread<Planted>>()
            .init_resource::<Pending<Grove>>()
            .init_resource::<Groves>()
            .add_message::<Restream>()
            .add_systems(Startup, build_canopies)
            .init_resource::<crate::actor::camera::Pan>()
            .add_systems(Update, (grow_overnight, stream_trees).chain());
        app.world_mut().spawn((
            Player,
            Transform::from_translation(centre.center().extend(0.0)),
        ));
        let stood = |app: &mut App| {
            let world = app.world_mut();
            world
                .query::<&Rooted>()
                .iter(world)
                .any(|tree| tree.cell == cell)
        };

        planted(&mut app);
        assert!(!stood(&mut app), "the stump was drawn as a tree");

        app.world_mut().resource_mut::<Clock>().0 =
            rareicon_world::WorldTime::from_days((went + rareicon_world::props::STUMP_DAYS) as f64);
        app.update();
        planted(&mut app);
        assert!(
            stood(&mut app),
            "the seedling waited for the chunk to stream back"
        );
    }

    #[test]
    fn a_grove_is_planted_with_trees_that_can_be_drawn() {
        use crate::scenery::canopy::{CanopyMaterial, build as build_canopies};
        use crate::world::scatter::Spread;

        let centre = wooded();
        let ring: Vec<ChunkCoord> = (-TREE_RADIUS..=TREE_RADIUS)
            .flat_map(|y| (-TREE_RADIUS..=TREE_RADIUS).map(move |x| IVec2::new(x, y)))
            .map(|step| ChunkCoord(centre.0 + step))
            .collect();
        let expected: usize = ring
            .iter()
            .map(|coord| trees_in(*coord, fresh(), &Felled::default(), &Fed::default()).count())
            .sum();
        assert!(expected > 0, "no trees to plant round {}", centre.0);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<TextureAtlasLayout>>()
            .init_resource::<Assets<CanopyMaterial>>()
            .init_resource::<crate::world::clock::Clock>()
            .init_resource::<Felled>()
            .init_resource::<crate::actor::camera::Pan>()
            .init_resource::<Fed>()
            .init_resource::<Cuts>()
            .init_resource::<Spread<Planted>>()
            .init_resource::<Pending<Grove>>()
            .init_resource::<Groves>()
            .add_message::<crate::world::scatter::Restream>()
            .add_systems(Startup, build_canopies)
            .add_systems(
                Update,
                (stream_trees, crate::scenery::canopy::hang, dress_unpainted).chain(),
            );
        app.world_mut().spawn((
            Player,
            Transform::from_translation(centre.center().extend(0.0)),
        ));

        // The groves land from the workers, then the paintings.
        planted(&mut app);
        let waited = std::time::Instant::now();
        while waited.elapsed().as_secs() < 60 {
            let world = app.world_mut();
            if world.query::<&Unpainted>().iter(world).next().is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }

        let world = app.world_mut();
        let planted: Vec<(Vec3, Handle<Mesh>)> = world
            .query::<(&Rooted, &Transform, &Form)>()
            .iter(world)
            .map(|(_, at, mesh)| (at.translation, mesh.0.clone()))
            .collect();
        assert_eq!(planted.len(), expected, "the ring was not planted");

        let meshes = world.resource::<Assets<Mesh>>();
        for (at, mesh) in &planted {
            let drawn = meshes.get(mesh).expect("a tree with no mesh asset");
            assert!(drawn.count_vertices() > 0, "a tree drawn with no vertices");
            assert!(
                at.z > crate::world::GROUND_TOP,
                "a tree at z {} is under the ground",
                at.z
            );
        }
    }

    /// A long walk streams in more drawings than the atlases hold, so slots
    /// are taken back; none may be taken from under a tree still standing.
    #[test]
    fn a_long_walk_never_draws_a_tree_with_another_drawing() {
        use crate::scenery::canopy::{CanopyMaterial, SLOTS, build as build_canopies};
        use crate::world::scatter::Spread;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<TextureAtlasLayout>>()
            .init_resource::<Assets<CanopyMaterial>>()
            .init_resource::<crate::world::clock::Clock>()
            .init_resource::<Felled>()
            .init_resource::<crate::actor::camera::Pan>()
            .init_resource::<Fed>()
            .init_resource::<Cuts>()
            .init_resource::<Spread<Planted>>()
            .init_resource::<Pending<Grove>>()
            .init_resource::<Groves>()
            .add_message::<crate::world::scatter::Restream>()
            .add_systems(Startup, build_canopies)
            .add_systems(
                Update,
                (stream_trees, crate::scenery::canopy::hang, dress_unpainted).chain(),
            );
        let walker = app.world_mut().spawn((Player, Transform::default())).id();

        let mut seen = std::collections::HashSet::new();
        for stop in 0..12 {
            let at = ChunkCoord(IVec2::new(stop * (TREE_RADIUS * 2 + 2), stop % 3));
            app.world_mut()
                .get_mut::<Transform>(walker)
                .expect("the walker")
                .translation = at.center().extend(0.0);
            planted(&mut app);
            let waited = std::time::Instant::now();
            while waited.elapsed().as_secs() < 60 {
                let world = app.world_mut();
                if world.query::<&Unpainted>().iter(world).next().is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
                app.update();
            }

            let world = app.world_mut();
            let standing: Vec<(u32, Handle<Mesh>)> = world
                .query::<(&Rooted, &Form)>()
                .iter(world)
                .map(|(tree, mesh)| (tree.drawing, mesh.0.clone()))
                .collect();
            let canopies = world.resource::<crate::scenery::canopy::Canopies>();
            for (drawing, mesh) in standing {
                seen.insert(drawing);
                let held = canopies
                    .get(drawing)
                    .expect("a standing tree's drawing was let go");
                assert!(
                    mesh == held.plain || mesh == held.ringed,
                    "a tree of drawing {drawing} wears a mesh its drawing no longer holds"
                );
            }
            assert_eq!(
                world.query::<&Unpainted>().iter(world).count(),
                0,
                "a tree at stop {stop} was never drawn"
            );
        }
        if DRAWINGS > SLOTS {
            assert!(
                seen.len() > SLOTS as usize,
                "the walk saw only {} drawings, so no slot was ever taken back",
                seen.len()
            );
        }
    }

    /// The drawings of trees big enough to have the thing being measured,
    /// which a seedling is not.
    fn grown() -> impl Iterator<Item = u32> {
        (0..SHAPES).flat_map(|shape| {
            [Stage::Young, Stage::Mature]
                .into_iter()
                .map(move |stage| drawing_of(shape, stage))
        })
    }

    /// One drawing per shape, full grown. What the tests that measure pixels of
    /// bark, shading or a notch want: the thinner stages have too few to read.
    fn mature() -> impl Iterator<Item = u32> {
        (0..SHAPES).map(|shape| drawing_of(shape, Stage::Mature))
    }

    /// A world that has just begun, which is what the placement tests mean by
    /// "the grove": where a tree stands never depends on the clock, only how
    /// far along it is.
    fn fresh() -> rareicon_world::WorldTime {
        rareicon_world::WorldTime::default()
    }

    /// The tree in a cell in a world nobody has felled anything in.
    fn standing_now(cell: IVec2) -> Option<Rooted> {
        tree_at(
            cell,
            grown_at(cell, fresh(), &Felled::default(), &Fed::default())?,
        )
    }

    /// The chunk of the densest grove near the origin, so the test is not tied
    /// to a hand-picked coordinate the noise may move.
    fn wooded() -> ChunkCoord {
        let mut best = (0, ChunkCoord(IVec2::ZERO));
        for y in -4..4 {
            for x in -4..4 {
                let coord = ChunkCoord(IVec2::new(x, y));
                let standing =
                    trees_in(coord, fresh(), &Felled::default(), &Fed::default()).count();
                if standing > best.0 {
                    best = (standing, coord);
                }
            }
        }
        best.1
    }

    fn drawn() -> Vec<Vec<[u8; 4]>> {
        (0..DRAWINGS).map(draw).collect()
    }

    fn wood_of(pixels: &[[u8; 4]]) -> Vec<bool> {
        pixels.iter().map(|p| p[3] == 255).collect()
    }

    #[test]
    fn a_tree_stands_on_the_ground_and_stays_on_its_canvas() {
        for (drawing, tree) in drawn().iter().enumerate() {
            let wood = wood_of(tree);
            for x in 0..CANVAS_WIDTH as usize {
                assert!(!wood[x], "drawing {drawing} touches the top");
                assert!(
                    !wood[(CANVAS_HEIGHT as usize - 1) * CANVAS_WIDTH as usize + x],
                    "drawing {drawing} touches the bottom"
                );
            }
            for y in 0..CANVAS_HEIGHT as usize {
                assert!(
                    !wood[y * CANVAS_WIDTH as usize],
                    "drawing {drawing} touches the left"
                );
                assert!(
                    !wood[y * CANVAS_WIDTH as usize + CANVAS_WIDTH as usize - 1],
                    "drawing {drawing} touches the right"
                );
            }
        }
    }

    #[test]
    fn the_wood_is_one_piece() {
        // Eight-neighbour fill: diagonal one-pixel twigs touch only at corners.
        for (drawing, tree) in drawn().iter().enumerate() {
            let wood = wood_of(tree);
            let start = wood.iter().position(|solid| *solid).expect("some wood");

            let mut seen = vec![false; wood.len()];
            let mut stack = vec![start];
            seen[start] = true;
            let mut reached = 0;
            while let Some(index) = stack.pop() {
                reached += 1;
                let (x, y) = (
                    (index % CANVAS_WIDTH as usize) as i32,
                    (index / CANVAS_WIDTH as usize) as i32,
                );
                for (dx, dy) in [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (1, -1),
                    (-1, 1),
                    (-1, -1),
                ] {
                    let (nx, ny) = (x + dx, y + dy);
                    if !on_canvas(nx, ny) {
                        continue;
                    }
                    let next = (ny * CANVAS_WIDTH as i32 + nx) as usize;
                    if wood[next] && !seen[next] {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }

            let total = wood.iter().filter(|solid| **solid).count();
            assert_eq!(reached, total, "drawing {drawing} is in pieces");
        }
    }

    #[test]
    fn the_trunk_tapers_from_the_collar_up() {
        // Measured on the stroke: on the drawing a joining bough makes the
        // trunk look wider higher up.
        for drawing in grown() {
            let trunk = trunk(drawing);
            assert!(
                trunk.foot_radius > trunk.tip_radius,
                "drawing {drawing} widens as it climbs"
            );
        }

        for drawing in mature() {
            let wood = wood_of(&draw(drawing));
            let trunk = trunk(drawing);
            let height = trunk.points[0].y - trunk.points.last().expect("a trunk").y;
            let run_at = |y: u32| {
                (0..CANVAS_WIDTH)
                    .filter(|x| wood[(y * CANVAS_WIDTH + x) as usize])
                    .count()
            };
            let low = run_at((GROUND - COLLAR_RISE - 1.0) as u32);
            // Midway up the bare stem: a fixed offset lands in a spreading
            // tree's bough haunch or a young tree's collar.
            let bare = GROUND - height * habit(drawing).bough_low;
            let high = run_at(((bare + (GROUND - COLLAR_RISE)) / 2.0) as u32);
            // Not strictly narrower: the taper can be under a pixel a side.
            assert!(
                low >= high,
                "drawing {drawing} is {low} above the collar and {high} under its lowest bough"
            );
        }
    }

    #[test]
    fn the_collar_is_the_widest_part_of_the_tree() {
        for drawing in 0..DRAWINGS {
            let wood = wood_of(&draw(drawing));
            let width_at = |y: u32| {
                (0..CANVAS_WIDTH)
                    .filter(|x| wood[(y * CANVAS_WIDTH + x) as usize])
                    .count()
            };
            let height = trunk(drawing).points[0].y
                - trunk(drawing).points.last().expect("a trunk has a top").y;
            let rise = collar_rise(drawing);
            let bare = GROUND - height * habit(drawing).bough_low;
            // A seedling has no rows of bare stem between collar and bough.
            let above = if bare < GROUND - rise - 2.0 {
                bare
            } else {
                GROUND - height
            };
            let collar = width_at(GROUND as u32 - 2);
            let midway = width_at(((above + (GROUND - rise)) / 2.0) as u32);
            assert!(
                collar > midway,
                "drawing {drawing} is {collar} at the collar and {midway} up the trunk"
            );
        }
    }

    #[test]
    fn roots_spread_in_front_of_the_trunk_rather_than_behind_it() {
        // Measured on the strokes: on the drawing the collar flare looks like a
        // root behind the trunk.
        for drawing in 0..DRAWINGS {
            let mut front = 0.0;
            let mut total = 0.0;
            for root in roots(drawing) {
                for point in &root.points {
                    total += 1.0;
                    if point.y >= base().y {
                        front += 1.0;
                    }
                }
            }
            let share = front / total;
            assert!(
                share > 0.6,
                "drawing {drawing} keeps {share:.2} of its root in front of the trunk"
            );
        }
    }

    /// A finder, not a test: writes every shape across and every stage along
    /// to `dist/tree/growth-strip.png`.
    #[test]
    #[ignore = "a finder, not a test"]
    fn the_growth_strip() {
        let cell = (CANVAS_WIDTH as usize, CANVAS_HEIGHT as usize);
        let across = rareicon_world::props::STAGES as usize;
        let down = SHAPES as usize;
        let (wide, high) = (cell.0 * across, cell.1 * down);
        let mut sheet = vec![0u8; wide * high * 4];

        for shape in 0..SHAPES {
            for stage in rareicon_world::props::GROWING {
                let drawing = drawing_of(shape, stage);
                let tree = leaf::over(
                    &draw(drawing),
                    &leaf::baked(drawing),
                    drawing,
                    leaf::Season::HIGH_SUMMER,
                );
                let (ox, oy) = (stage.step() as usize * cell.0, shape as usize * cell.1);
                for y in 0..cell.1 {
                    for x in 0..cell.0 {
                        let from = y * cell.0 + x;
                        let into = ((oy + y) * wide + ox + x) * 4;
                        sheet[into..into + 4].copy_from_slice(&tree[from]);
                    }
                }
            }
        }

        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dist/tree");
        std::fs::create_dir_all(path).expect("somewhere to write");
        image::save_buffer(
            format!("{path}/growth-strip.png"),
            &sheet,
            wide as u32,
            high as u32,
            image::ColorType::Rgba8,
        )
        .expect("a written strip");
    }

    /// A finder, not a test: writes every stage across and the turning year
    /// down to `dist/tree/year-strip.png`.
    #[test]
    #[ignore = "a finder, not a test"]
    fn the_year_strip() {
        let shape = 1;
        let year = [0.05, 0.30, 0.62, 0.78, 0.95];
        let cell = (CANVAS_WIDTH as usize, CANVAS_HEIGHT as usize);
        let across = rareicon_world::props::STAGES as usize;
        let (wide, high) = (cell.0 * across, cell.1 * year.len());
        let mut sheet = vec![0u8; wide * high * 4];

        for (row, through) in year.iter().enumerate() {
            let season = crate::scenery::canopy::year(*through);
            for stage in rareicon_world::props::GROWING {
                let drawing = drawing_of(shape, stage);
                let tree = leaf::over(&draw(drawing), &leaf::baked(drawing), drawing, season);
                let (ox, oy) = (stage.step() as usize * cell.0, row * cell.1);
                for y in 0..cell.1 {
                    for x in 0..cell.0 {
                        let into = ((oy + y) * wide + ox + x) * 4;
                        sheet[into..into + 4].copy_from_slice(&tree[y * cell.0 + x]);
                    }
                }
            }
        }

        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dist/tree");
        std::fs::create_dir_all(path).expect("somewhere to write");
        image::save_buffer(
            format!("{path}/year-strip.png"),
            &sheet,
            wide as u32,
            high as u32,
            image::ColorType::Rgba8,
        )
        .expect("a written strip");
    }

    /// Offline the cycle closes with no server in it: fell a tree, the stump
    /// sits, and a seedling comes up on the cell.
    #[test]
    fn a_felled_tree_comes_back_as_a_seedling_with_nobody_to_ask() {
        let now = fresh();
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| {
                standing_now(*cell).is_some_and(|tree| stage_of(tree.drawing) == Stage::Mature)
            })
            .expect("no full grown tree in six thousand cells");

        let felled = Felled(HashMap::from_iter([(cell, now.day())]));
        let fed = Fed::default();

        // The stump, for as long as it sits.
        for day in 0..rareicon_world::props::STUMP_DAYS {
            let at = rareicon_world::WorldTime::from_days((now.day() + day) as f64);
            assert!(
                grown_at(cell, at, &felled, &fed).is_none(),
                "something stood on the stump on day {day}"
            );
        }

        // And what comes up when it has.
        let sprouted = rareicon_world::WorldTime::from_days(
            (now.day() + rareicon_world::props::STUMP_DAYS) as f64,
        );
        let grown = grown_at(cell, sprouted, &felled, &fed).expect("a seedling");
        let tree = tree_at(cell, grown).expect("a seedling");
        assert_eq!(
            stage_of(tree.drawing),
            Stage::Seedling,
            "the tree that was felled came straight back"
        );
        assert_eq!(
            shape_of(tree.drawing),
            shape_at(cell).expect("a shape"),
            "the cell grew a different kind of tree"
        );

        // And it goes on growing from there rather than sitting as a sprout.
        let later = rareicon_world::WorldTime::from_days(sprouted.days() + 40.0);
        let older = grown_at(cell, later, &felled, &fed).expect("a tree");
        assert!(older > grown, "the seedling never grew");
    }

    /// The whole of growth in one property: a tree at one stage has to be the
    /// tree at the next with the outside taken off. Anything that slides is a
    /// tree that rearranges itself while somebody is looking at it.
    #[test]
    fn a_stem_is_the_bottom_of_the_stem_it_grows_into() {
        for shape in 0..SHAPES {
            for pair in rareicon_world::props::GROWING.windows(2) {
                let (young, older) = (
                    trunk(drawing_of(shape, pair[0])),
                    trunk(drawing_of(shape, pair[1])),
                );
                let shared = young.points[0].y - young.points.last().expect("a top").y;
                let mut worst = 0.0f32;
                for step in 0..=20 {
                    let up = shared * step as f32 / 20.0;
                    let y = base().y - up;
                    worst = worst.max((trunk_at(&young, y).0 - trunk_at(&older, y).0).abs());
                }
                assert!(
                    worst < 0.5,
                    "shape {shape} moves its stem by {worst:.2}px between {:?} and {:?}",
                    pair[0],
                    pair[1]
                );
            }
        }
    }

    /// A bough keeps the height it grew at. Growing adds one above; it never
    /// shuffles the ones already there.
    #[test]
    fn boughs_keep_their_height_and_are_only_ever_added_to() {
        for shape in 0..SHAPES {
            let mut before: Vec<f32> = Vec::new();
            for stage in rareicon_world::props::GROWING {
                let heights: Vec<f32> = boughs(drawing_of(shape, stage))
                    .iter()
                    .map(|bough| base().y - bough.points[0].y)
                    .collect();
                assert!(
                    heights.len() >= before.len(),
                    "shape {shape} lost a bough growing into {stage:?}"
                );
                for (was, now) in before.iter().zip(&heights) {
                    assert!(
                        (was - now).abs() < 1.0,
                        "shape {shape} moved a bough from {was:.1} to {now:.1} at {stage:?}"
                    );
                }
                before = heights;
            }
        }
    }

    /// Height, girth and reach all have to go one way, or a tree shrinks under
    /// somebody who walked away and came back.
    #[test]
    fn nothing_about_a_tree_goes_backwards() {
        for shape in 0..SHAPES {
            let mut stem = 0.0f32;
            let mut wood = 0.0f32;
            for stage in rareicon_world::props::GROWING {
                let drawing = drawing_of(shape, stage);
                let tree = trunk(drawing);
                let top = base().y - tree.points.last().expect("a top").y;
                let reach = branches(drawing)
                    .iter()
                    .flat_map(|limb| limb.points.iter())
                    .fold(0.0f32, |most, point| most.max(base().y - point.y))
                    .max(top);
                assert!(
                    reach >= stem - 0.5,
                    "shape {shape} came down from {stem:.1} to {reach:.1} at {stage:?}"
                );
                stem = reach;

                let girth = tree.foot_radius;
                assert!(
                    girth >= wood - 0.01,
                    "shape {shape} thinned from {wood:.2} to {girth:.2} at {stage:?}"
                );
                wood = girth;
            }
        }
    }

    /// A seedling is a sprout and a mature tree fills the canvas. Without this
    /// the stages are five drawings of the same tree.
    #[test]
    fn the_stages_are_plainly_different_sizes() {
        for shape in 0..SHAPES {
            let seedling = trunk(drawing_of(shape, Stage::Seedling));
            let mature = trunk(drawing_of(shape, Stage::Mature));
            let height = |tree: &Growth| base().y - tree.points.last().expect("a top").y;
            assert!(
                height(&mature) > height(&seedling) * 8.0,
                "shape {shape} grows from {:.1} to only {:.1}",
                height(&seedling),
                height(&mature)
            );
            assert!(
                height(&seedling) < 12.0,
                "shape {shape} starts life {:.1}px tall",
                height(&seedling)
            );
        }
    }

    #[test]
    fn boughs_leave_the_trunk_on_both_sides_and_climb() {
        for drawing in mature() {
            let trunk = trunk(drawing);
            let (mut left, mut right) = (0, 0);
            for bough in boughs(drawing) {
                let foot = bough.points[0];
                let tip = *bough.points.last().expect("a bough");
                assert!(tip.y < foot.y, "drawing {drawing} has a bough heading down");
                assert!(
                    (tip.x - foot.x).abs() > 4.0,
                    "drawing {drawing} has a bough that hugs the stem"
                );
                if tip.x < trunk_at(&trunk, tip.y).0 {
                    left += 1;
                } else {
                    right += 1;
                }
            }
            assert!(
                left > 0 && right > 0,
                "drawing {drawing} sends {left} boughs left and {right} right"
            );
        }
    }

    #[test]
    fn some_trees_fork_and_most_do_not() {
        let forked = (0..DRAWINGS).filter(|d| habit(*d).forked).count();
        assert!(forked > 0, "no tree anywhere forks its stem");
        assert!(
            forked * 2 < DRAWINGS as usize,
            "{forked} of {DRAWINGS} trees fork, which is a coppice"
        );

        for drawing in 0..DRAWINGS {
            if !habit(drawing).forked {
                continue;
            }
            let trunk = trunk(drawing);
            let head = trunk.points.last().expect("a trunk has a top").y;
            let (crown, _, _) = crown(drawing);
            let leaders = crown
                .iter()
                .filter(|(depth, stroke)| {
                    *depth == 0 && stroke.points.last().expect("a stroke").y < head - 4.0
                })
                .count();
            assert_eq!(
                leaders, 2,
                "drawing {drawing} forked into {leaders} leaders"
            );
        }
    }

    #[test]
    fn no_two_shapes_have_the_same_habit() {
        // Per shape, not per drawing: the stages of one tree are meant to share
        // a habit, and the thing worth holding is that the shapes do not.
        let habits: Vec<Habit> = (0..SHAPES)
            .map(|shape| habit(drawing_of(shape, Stage::Mature)))
            .collect();

        // Both builds drawn, which is the thing a handful of shapes can most
        // easily lose: a world of nothing but oaks leaves half of this module
        // never rasterised. A spread over three values would be luck, so what
        // is held here is the build, and the pairwise check below does the rest.
        assert!(
            habits.iter().any(|h| h.build == Build::Spreading),
            "no shape spreads"
        );
        assert!(
            habits.iter().any(|h| h.build == Build::Upright),
            "no shape stands upright"
        );

        for (first, one) in habits.iter().enumerate() {
            for (second, other) in habits.iter().enumerate().skip(first + 1) {
                let apart = [
                    (one.sibling - other.sibling) / SIBLING,
                    (one.rise - other.rise) / BOUGH_RISE,
                    (one.curl - other.curl) / BRANCH_CURL,
                    (one.sag - other.sag) / SAG,
                    (one.bushy - other.bushy) / BRANCH_BUSHY,
                ]
                .into_iter()
                .map(f32::abs)
                .fold(0.0, f32::max);
                assert!(
                    apart > 0.05,
                    "shapes {first} and {second} are the same tree"
                );
            }
        }
    }

    #[test]
    fn a_bough_is_thinner_than_the_trunk_it_leaves() {
        for drawing in 0..DRAWINGS {
            let trunk = trunk(drawing);
            for bough in boughs(drawing) {
                let at = bough.points[0];
                let (_, half) = trunk_at(&trunk, at.y);

                // Against a fraction of the trunk: this is the drawn shoulder,
                // haunch included.
                assert!(
                    bough.foot_radius < half * SUBORDINATE,
                    "drawing {drawing} has a bough shoulder {} against a trunk {half}",
                    bough.foot_radius
                );
                assert!(
                    bough.tip_radius < bough.foot_radius,
                    "drawing {drawing} has a bough that thickens as it goes"
                );
            }
        }
    }

    #[test]
    fn boughs_leave_the_middle_of_the_trunk_alone_at_both_ends() {
        for drawing in 0..DRAWINGS {
            let foot = trunk(drawing).points[0].y;
            // The ladder's own measure: a forked trunk stops short of it.
            let height = full_stem(drawing);
            let habit = habit(drawing);
            for bough in boughs(drawing) {
                let up = (foot - bough.points[0].y) / height;
                assert!(
                    (habit.bough_low - 0.1..habit.bough_high + 0.1).contains(&up),
                    "drawing {drawing} ({:?}) has a bough {up:.2} of the way up",
                    habit.build
                );
            }
        }
    }

    #[test]
    fn the_axe_takes_a_deeper_bite_every_stage() {
        for drawing in grown() {
            let sound = draw_stage(drawing, 0, Side::West);
            assert_eq!(
                sound,
                draw(drawing),
                "drawing {drawing} is notched before it is cut"
            );

            let open = |step| {
                draw_stage(drawing, step, Side::West)
                    .iter()
                    .filter(|p| p[3] == 255 && is_open_wood(**p))
                    .count()
            };

            let mut last = 0;
            for step in 1..CHOP_STEPS {
                let cut = open(step);
                assert!(
                    cut >= last,
                    "drawing {drawing} shows {cut} pixels of open wood at step \
                     {step} against {last} at the step before"
                );
                last = cut;
            }
            assert!(
                last >= 8,
                "drawing {drawing} is cut through and shows {last} pixels of it"
            );
        }
    }

    #[test]
    fn the_notch_opens_on_the_face_the_axe_went_in() {
        for drawing in grown() {
            let trunk = trunk(drawing);
            let (centre, _) = trunk_at(&trunk, GROUND - NOTCH_AT);

            let leans = |side| {
                let cut = draw_stage(drawing, CHOP_STEPS - 1, side);
                let mut sum = 0.0;
                let mut count = 0.0;
                for y in 0..CANVAS_HEIGHT {
                    for x in 0..CANVAS_WIDTH {
                        let pixel = cut[(y * CANVAS_WIDTH + x) as usize];
                        if pixel[3] == 255 && is_open_wood(pixel) {
                            sum += x as f32 + 0.5 - centre;
                            count += 1.0;
                        }
                    }
                }
                assert!(count > 0.0, "drawing {drawing} has no cut at all");
                sum / count
            };

            assert!(
                leans(Side::West) < 0.0,
                "drawing {drawing} cut from the west opens east of its trunk"
            );
            assert!(
                leans(Side::East) > 0.0,
                "drawing {drawing} cut from the east opens west of its trunk"
            );
        }
    }

    fn is_open_wood(pixel: [u8; 4]) -> bool {
        OPEN_WOOD.contains(&[pixel[0], pixel[1], pixel[2]])
    }

    #[test]
    fn a_notch_never_leaves_the_wood() {
        for drawing in 0..DRAWINGS {
            let sound = draw(drawing);
            let cut = draw_stage(drawing, CHOP_STEPS - 1, Side::West);
            for (index, pixel) in cut.iter().enumerate() {
                if !is_open_wood(*pixel) {
                    continue;
                }
                assert_eq!(
                    sound[index][3], 255,
                    "drawing {drawing} has open wood where the tree is not"
                );
            }
        }
    }

    #[test]
    fn bark_wears_every_tone_it_has() {
        for (drawing, tree) in drawn().iter().enumerate() {
            for tone in [BARK_LIT, BARK, BARK_SHADE, BARK_CREVICE] {
                let count = tree
                    .iter()
                    .filter(|p| p[3] == 255 && p[..3] == tone)
                    .count();
                assert!(
                    count > 8,
                    "drawing {drawing} has {count} pixels of {tone:?}"
                );
            }
        }
    }

    #[test]
    fn the_lit_side_of_the_trunk_is_the_side_the_light_is_on() {
        // Over the bare trunk only; limbs are lit by their own facing. Full
        // grown, because a seedling's stem is one pixel across and has no two
        // sides to light differently.
        for drawing in mature() {
            let tree = draw(drawing);
            // Trunk pixels picked via `trunk_at`: some builds have no bare
            // stretch below the lowest bough.
            let trunk = trunk(drawing);
            let head = trunk.points.last().expect("a trunk has a top").y;
            let middle_of = |tone: [u8; 3]| {
                let mut sum = 0.0;
                let mut count = 0.0;
                for y in (head as u32 + 2)..(GROUND - COLLAR_RISE) as u32 {
                    let (centre, half) = trunk_at(&trunk, y as f32 + 0.5);
                    for x in 0..CANVAS_WIDTH {
                        if (x as f32 + 0.5 - centre).abs() > half * 0.9 {
                            continue;
                        }
                        let pixel = tree[(y * CANVAS_WIDTH + x) as usize];
                        if pixel[3] == 255 && pixel[..3] == tone {
                            sum += x as f32 + 0.5 - centre;
                            count += 1.0;
                        }
                    }
                }
                sum / count
            };
            let (lit, shade) = (middle_of(BARK_LIT), middle_of(BARK_SHADE));
            assert!(
                shade - lit > 2.0,
                "drawing {drawing} is lit from the wrong side: \
                 lit at {lit:.1}, shaded at {shade:.1}"
            );
        }
    }

    #[test]
    fn a_limb_is_lit_across_itself() {
        let mut checked = 0;
        for drawing in grown() {
            let tree = draw(drawing);
            // A short bough's foot lies under the trunk, whose flanks are lit
            // for the trunk and not for the bough.
            let owner = standing_wood(drawing);
            let limbs = limbs(drawing).0;
            let boughs = limbs
                .iter()
                .enumerate()
                .filter(|(_, (depth, _))| *depth == 0)
                .map(|(stroke, (_, limb))| (BRANCH_STROKE + stroke as u32, limb));
            for (stroke, limb) in boughs {
                if limb.foot_radius < 2.5 || limb.points.len() < 4 {
                    continue;
                }
                // Each slice in its own frame, since the limb bows; the sign of
                // `facing` puts the lit side positive.
                let mut lit_at = (0.0, 0.0);
                let mut shade_at = (0.0, 0.0);
                let mut ambiguous = true;

                for slice in [0.35, 0.5, 0.65, 0.8] {
                    let step = ((limb.points.len() - 1) as f32 * slice) as usize;
                    if step == 0 || step + 1 >= limb.points.len() {
                        continue;
                    }
                    let at = limb.points[step];
                    let run = (limb.points[step + 1] - limb.points[step - 1]).normalize_or(Vec2::X);
                    let normal = Vec2::new(-run.y, run.x);
                    let facing = normal.dot(LIGHT_2D);

                    if facing.abs() < 0.25 {
                        continue;
                    }
                    ambiguous = false;

                    // Only as far out as the limb is thick here, or it samples
                    // the stem behind.
                    let reach =
                        lerp(limb.foot_radius, limb.tip_radius, slice.powf(limb.taper)) + 0.5;

                    let mut along = -reach;
                    while along <= reach {
                        let on = at + normal * along;
                        let (x, y) = (on.x as i32, on.y as i32);
                        if on_canvas(x, y) {
                            let index = (y * CANVAS_WIDTH as i32 + x) as usize;
                            let pixel = tree[index];
                            let mine = owner[index].is_some_and(|grain| grain.stroke == stroke);
                            if pixel[3] == 255 && mine {
                                let toward = along * facing.signum();
                                if pixel[..3] == BARK_LIT {
                                    lit_at = (lit_at.0 + toward, lit_at.1 + 1.0);
                                } else if pixel[..3] == BARK_SHADE {
                                    shade_at = (shade_at.0 + toward, shade_at.1 + 1.0);
                                }
                            }
                        }
                        along += 0.25;
                    }
                }

                if ambiguous {
                    continue;
                }
                let across = |(sum, count): (f32, f32)| (count >= 6.0).then_some(sum / count);
                let (Some(lit), Some(shade)) = (across(lit_at), across(shade_at)) else {
                    continue;
                };

                assert!(
                    lit > shade,
                    "drawing {drawing}: a limb is lit on the wrong flank -- \
                     lit at {lit:.2}, shaded at {shade:.2}, measured towards \
                     the light"
                );
                checked += 1;
            }
        }

        // A guard on the sample rather than a property: a sapling's boughs are
        // too thin to assert on, so only the grown stages are counted here.
        assert!(
            checked > 6,
            "only {checked} limbs were wide enough to check across"
        );
    }

    #[test]
    fn the_standing_wood_does_not_bulge_below_the_ground() {
        for drawing in mature() {
            let standing = standing_wood(drawing);
            let below = (GROUND + STANDING_SINK) as u32;
            for y in below..CANVAS_HEIGHT {
                let across = (0..CANVAS_WIDTH)
                    .filter(|x| standing[(y * CANVAS_WIDTH + x) as usize].is_some())
                    .count();
                assert_eq!(
                    across,
                    0,
                    "drawing {drawing} still stands {} rows under the ground",
                    y as f32 - GROUND
                );
            }

            assert!(
                (0..CANVAS_WIDTH)
                    .any(|x| standing[((below - 1) * CANVAS_WIDTH + x) as usize].is_some()),
                "drawing {drawing} does not reach the ground"
            );
        }
    }

    #[test]
    fn a_tree_is_not_the_same_tree_as_the_next_one() {
        let girths: Vec<f32> = (0..DRAWINGS).map(girth).collect();
        let least = girths.iter().copied().fold(f32::MAX, f32::min);
        let most = girths.iter().copied().fold(f32::MIN, f32::max);
        assert!(
            most - least > (GIRTH_MOST - GIRTH_LEAST) * 0.6,
            "every tree is about as thick as every other: {least:.2} to {most:.2}"
        );

        let drawn: Vec<_> = (0..DRAWINGS).map(draw).collect();
        for a in 0..drawn.len() {
            for b in a + 1..drawn.len() {
                assert!(drawn[a] != drawn[b], "drawings {a} and {b} are one tree");
            }
        }
    }

    #[test]
    fn some_roots_fork_and_most_do_not() {
        let mut forked = 0;
        let mut roots = 0;
        for drawing in mature() {
            let count = root_count(drawing);
            let grown = super::roots(drawing).len() as u32;
            roots += count;
            forked += grown - count;
        }
        assert!(forked > 0, "no root anywhere forks");
        assert!(
            forked * 2 < roots,
            "{forked} of {roots} roots fork, which is a diagram"
        );
    }

    fn brightness(tone: [u8; 4]) -> u32 {
        tone[0] as u32 + tone[1] as u32 + tone[2] as u32
    }

    #[test]
    fn the_trunk_is_darkest_just_inside_its_shaded_edge() {
        // Counted over rows: where the trunk is narrowest the core and the
        // bounce compete for one pixel.
        for drawing in grown() {
            let pixels = draw(drawing);
            let trunk = trunk(drawing);
            let top = trunk.points.last().expect("a trunk has a top").y;

            let mut rows = 0;
            let mut lifted = 0;
            for y in (top as u32 + 4)..(GROUND - COLLAR_RISE) as u32 {
                let (middle, _) = trunk_at(&trunk, y as f32);

                // The drawn run of wood, not the nominal width, which misses
                // the swell.
                let solid = |x: u32| pixels[(y * CANVAS_WIDTH + x) as usize][3] == 255;
                let at = middle as u32;
                if !solid(at) {
                    continue;
                }
                let first = (0..=at).rev().take_while(|x| solid(*x)).last().unwrap();
                let last = (at..CANVAS_WIDTH).take_while(|x| solid(*x)).last().unwrap();
                if last - first < 5 {
                    continue;
                }

                let row: Vec<(u32, [u8; 4])> = (first..=last)
                    .map(|x| (x, pixels[(y * CANVAS_WIDTH + x) as usize]))
                    .collect();
                let darkest = row
                    .iter()
                    .min_by_key(|(_, p)| brightness(*p))
                    .expect("a row of wood");
                let edge = row.last().expect("a row of wood").1;

                rows += 1;
                if darkest.0 < last && brightness(edge) > brightness(darkest.1) {
                    lifted += 1;
                }
            }

            assert!(rows > 8, "drawing {drawing} has almost no trunk to measure");
            assert!(
                lifted * 2 > rows,
                "drawing {drawing} ends on its darkest tone on {} of {rows} rows",
                rows - lifted
            );
        }
    }

    #[test]
    fn the_foot_of_the_trunk_is_darker_than_its_middle() {
        for drawing in mature() {
            let pixels = draw(drawing);
            let trunk = trunk(drawing);

            let lit = |y: u32| {
                let (middle, half) = trunk_at(&trunk, y as f32);
                let row: Vec<u32> = (0..CANVAS_WIDTH)
                    .filter(|x| (*x as f32 - middle).abs() <= half)
                    .map(|x| pixels[(y * CANVAS_WIDTH + x) as usize])
                    .filter(|p| p[3] == 255)
                    .map(brightness)
                    .collect();
                row.iter().sum::<u32>() as f32 / row.len().max(1) as f32
            };

            let foot = lit((GROUND - 2.0) as u32);
            let waist = lit((GROUND - FOOT_SHADE - 8.0) as u32);
            assert!(
                foot < waist,
                "drawing {drawing} is as bright at the foot ({foot:.0}) as at the waist ({waist:.0})"
            );
        }
    }

    const PLANK: f32 = 0.25;

    #[test]
    fn a_trunk_is_not_a_plank() {
        for drawing in grown() {
            let standing = standing_wood(drawing);
            let trunk = trunk(drawing);
            let top = trunk.points.last().expect("a trunk has a top").y;

            // The drawn run of wood, not the nominal width, which clips the
            // rows the swell widens.
            let widths: Vec<usize> = ((top as u32 + 4)..(GROUND - COLLAR_RISE) as u32)
                .filter_map(|y| {
                    let (middle, _) = trunk_at(&trunk, y as f32);
                    let solid = |x: u32| standing[(y * CANVAS_WIDTH + x) as usize].is_some();
                    let at = middle as u32;
                    if !solid(at) {
                        return None;
                    }
                    let first = (0..=at).rev().take_while(|x| solid(*x)).last()?;
                    let last = (at..CANVAS_WIDTH).take_while(|x| solid(*x)).last()?;
                    Some((last - first + 1) as usize)
                })
                .collect();

            let narrow = widths.iter().min().expect("a trunk has rows");
            let wide = widths.iter().max().expect("a trunk has rows");
            let wanted = trunk.foot_radius * PLANK;
            assert!(
                (wide - narrow) as f32 >= wanted,
                "drawing {drawing} runs {narrow} to {wide} wide, which is a plank"
            );
        }
    }

    #[test]
    fn every_limb_forks_into_shorter_thinner_ones() {
        for drawing in grown() {
            let all = limbs(drawing).0;
            let deepest = all.iter().map(|(depth, _)| *depth).max().unwrap();
            assert!(deepest >= 2, "drawing {drawing} forks only {deepest} deep");

            // Extremes, not averages: a generation's average can rise when it
            // holds more carrying children.
            let run = |limb: &Growth| limb.points[0].distance(*limb.points.last().unwrap());
            for depth in 1..=deepest {
                let of = |want: u32| -> (f32, f32) {
                    let these: Vec<&Growth> = all
                        .iter()
                        .filter(|(d, _)| *d == want)
                        .map(|(_, limb)| limb)
                        .collect();
                    let length = these.iter().map(|l| run(l)).fold(0.0, f32::max);
                    let width = these.iter().map(|l| l.foot_radius).fold(0.0, f32::max);
                    (length, width)
                };
                let (parent_long, parent_wide) = of(depth - 1);
                let (child_long, child_wide) = of(depth);
                assert!(
                    child_long < parent_long,
                    "drawing {drawing}: longest of generation {depth} runs {child_long:.1} against {parent_long:.1}"
                );
                assert!(
                    child_wide < parent_wide,
                    "drawing {drawing}: widest of generation {depth} is {child_wide:.1} against {parent_wide:.1}"
                );
            }
        }
    }

    #[test]
    fn the_stem_carries_on_into_the_crown() {
        for drawing in 0..DRAWINGS {
            let trunk = trunk(drawing);
            let head = *trunk.points.last().expect("a trunk has a top");
            let crown = crown(drawing).0;

            assert!(crown.len() > 1, "drawing {drawing} has a capped trunk");
            let stem = &crown
                .iter()
                .find(|(depth, _)| *depth == 0)
                .expect("the crown starts at the stem")
                .1;
            assert!(
                stem.points[0].distance(head) < 1.0,
                "drawing {drawing} starts its crown away from the trunk"
            );
            assert!(
                stem.points.last().unwrap().y < head.y,
                "drawing {drawing} grows its crown downwards"
            );
        }
    }

    #[test]
    fn a_limb_never_reaches_further_than_the_canvas_allows() {
        let up = Vec2::new(0.0, -1.0);
        let tall = Vec2::new(CANVAS_WIDTH as f32 / 2.0, CANVAS_MARGIN + 2.0);
        assert!(
            room_above(tall, up) < BOUGH_REACH,
            "the bound never shortens anything"
        );

        let low = Vec2::new(CANVAS_WIDTH as f32 / 2.0, GROUND - 4.0);
        let flat = Vec2::new(-1.0, -0.1).normalize();
        assert!(
            room_above(low, flat) < room_above(low, up),
            "a flat limb is bound by the wall it is heading for"
        );

        assert!(room_above(Vec2::ZERO, up) > 0.0);
        assert!(room_above(Vec2::ZERO, flat) > 0.0);
    }

    #[test]
    fn a_limb_does_not_always_end_in_the_same_little_fan() {
        let mut seen = [0usize; 3];
        for seed in 0..2_000u32 {
            seen[twigs_at(seed.wrapping_mul(2_654_435_761))] += 1;
        }
        for (count, times) in seen.iter().enumerate() {
            assert!(
                *times * 20 > 2_000,
                "only {times} of 2000 last splits put out {count} twigs"
            );
        }
        assert!(
            seen[2] > seen[0],
            "a bare tip is commoner than a pair, which is a tree of stubs"
        );
    }

    #[test]
    fn a_twig_takes_the_side_with_the_room_on_it() {
        let wall = Growth {
            points: (0..12).map(|step| Vec2::new(6.0, step as f32)).collect(),
            foot_radius: 1.0,
            tip_radius: 1.0,
            taper: 1.0,
            rough: 0.0,
            swell: 0.0,
            squash: 1.0,
            seed: 1,
        };
        let out = vec![(3u32, wall)];
        let from = Vec2::new(0.0, 6.0);

        let away = airiest(&out, from, Vec2::X, 5.0, 7);
        assert!(
            crowding(&out, from + away * 5.0) < crowding(&out, from + Vec2::X * 5.0),
            "the twig aimed at the wood it was standing next to"
        );

        assert!(
            away.dot(Vec2::X) > TWIG_SWING.cos() - 0.01,
            "the twig turned further than it is allowed to"
        );
    }

    #[test]
    fn every_twig_end_is_on_the_tree_it_came_from() {
        for drawing in 0..DRAWINGS {
            let pixels = draw(drawing);
            let ends = twigs(drawing);
            // A young leader that splits once rather than twice runs out into
            // half the spray, and still reads as a tree.
            let least = match stage_of(drawing) {
                Stage::Seedling | Stage::Sapling => 5,
                _ => 8,
            };
            assert!(
                ends.len() > least,
                "drawing {drawing} runs out into {} twigs",
                ends.len()
            );
            for twig in &ends {
                let near = (-1..=1)
                    .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                    .any(|(dx, dy)| {
                        let (x, y) = (twig.at.x as i32 + dx, twig.at.y as i32 + dy);
                        on_canvas(x, y) && pixels[(y * CANVAS_WIDTH as i32 + x) as usize][3] == 255
                    });
                assert!(
                    near,
                    "drawing {drawing} ends a twig at {} with no wood there",
                    twig.at
                );
                assert!(
                    (twig.heading.length() - 1.0).abs() < 0.01,
                    "drawing {drawing} has a twig heading nowhere"
                );
            }
        }
    }

    #[test]
    fn the_spray_is_found_by_width_rather_than_by_depth() {
        let mut by_depth = 0;
        let mut by_width = 0;
        for drawing in 0..DRAWINGS {
            for (depth, limb) in limbs(drawing).0 {
                if ends_here(limb.foot_radius, depth, habit(drawing).sibling) {
                    by_width += 1;
                    if depth + 1 >= BRANCH_DEPTH {
                        by_depth += 1;
                    }
                }
            }
        }
        assert!(by_width > 0, "no limb anywhere ends");
        assert!(
            by_depth * 4 < by_width,
            "{by_depth} of {by_width} chains end on depth, so depth would have done"
        );
    }

    #[test]
    fn a_tree_is_the_same_tree_every_time_it_is_drawn() {
        assert_eq!(draw(3), draw(3));
    }

    #[test]
    fn two_trees_never_grow_out_of_each_other() {
        let mut standing = Vec::new();
        for y in -20..20 {
            for x in -20..20 {
                let cell = IVec2::new(x, y);
                if standing_now(cell).is_some() {
                    standing.push(roots_at(cell));
                }
            }
        }
        assert!(standing.len() > 100, "too few trees to say anything");

        let clear = TRUNK_FOOT * 2.0;
        for (index, here) in standing.iter().enumerate() {
            for there in &standing[index + 1..] {
                assert!(
                    here.distance(*there) > clear,
                    "trunks at {here} and {there} overlap"
                );
            }
        }
    }

    #[test]
    fn every_tree_is_planted_by_exactly_one_chunk() {
        let mut planted = std::collections::HashMap::new();
        for y in -1..=1 {
            for x in -1..=1 {
                let coord = ChunkCoord(IVec2::new(x, y));
                for tree in trees_in(coord, fresh(), &Felled::default(), &Fed::default()) {
                    let already = planted.insert(tree.cell, coord);
                    assert!(already.is_none(), "cell {} planted twice", tree.cell);
                }
            }
        }

        let middle = ChunkCoord(IVec2::ZERO);
        let origin = middle.origin_tile();
        let first = origin.div_euclid(IVec2::splat(GROVE)) - IVec2::ONE;
        let last = (origin + IVec2::splat(CHUNK_TILES as i32)).div_euclid(IVec2::splat(GROVE))
            + IVec2::ONE;
        for y in first.y..=last.y {
            for x in first.x..=last.x {
                let cell = IVec2::new(x, y);
                if standing_now(cell).is_some() && ChunkCoord::from_world(roots_at(cell)) == middle
                {
                    assert_eq!(planted.get(&cell), Some(&middle), "cell {cell} lost");
                }
            }
        }
    }

    #[test]
    fn a_tree_blocks_its_trunk_and_not_its_canopy() {
        let half = blocking_for_trunk(0).half;
        let trunk = trunk(0).foot_radius;

        assert!(half.x > trunk, "the footprint leaves the collar walkable");

        assert!(
            half.x < trunk * COLLAR_FLARE,
            "the footprint reaches past the flare"
        );

        // Against the stoutest tree, since the footprint scales with girth.
        let stoutest = (0..DRAWINGS)
            .max_by(|a, b| girth(*a).total_cmp(&girth(*b)))
            .expect("there is at least one tree");
        let held = blocking_for_trunk(stoutest).half.y + crate::actor::solid::FEET;
        assert!(held < TILE_SIZE as f32, "held {held} from the trunk");
        assert!(
            held < (TRUNK_HEIGHT - TRUNK_HEIGHT_VARY) / 3.0,
            "held {held} from a trunk that is mostly above you"
        );
    }

    #[test]
    fn walking_north_of_a_trunk_puts_you_behind_it() {
        // If this reverses, walking behind a tree leaves the player drawn on
        // top of it.
        let trunk = 8.0 * CHUNK_TILES as f32; // Mid-chunk, away from the seam.
        let stoutest = (0..DRAWINGS)
            .max_by(|a, b| girth(*a).total_cmp(&girth(*b)))
            .expect("there is at least one tree");
        let held = blocking_for_trunk(stoutest).half.y + crate::actor::solid::FEET;
        let behind = trunk + held;

        assert!(
            sort_z_at(behind) < sort_z_at(trunk),
            "a player behind the trunk sorts in front of it"
        );
        assert!(
            sort_z_at(trunk - held) > sort_z_at(trunk),
            "a player in front of the trunk sorts behind it"
        );
    }

    #[test]
    fn trees_are_a_scattering_rather_than_a_forest() {
        // The middle of a block rather than one chunk: the one at the origin
        // has the road from the gate through it, and a road is cleared.
        let mut planted: Vec<usize> = (-3..3)
            .flat_map(|y| (-3..3).map(move |x| ChunkCoord(IVec2::new(x, y))))
            .map(|chunk| trees_in(chunk, fresh(), &Felled::default(), &Fed::default()).count())
            .collect();
        planted.sort_unstable();
        let middle = planted[planted.len() / 2];
        assert!(
            (3..=20).contains(&middle),
            "{middle} trees in a chunk is not a scattering"
        );
    }

    #[test]
    fn no_tree_stands_in_the_water() {
        let mut dry = 0;
        for y in -16..16 {
            for x in -16..16 {
                let cell = IVec2::new(x, y);
                if standing_now(cell).is_none() {
                    continue;
                }
                dry += 1;
                let tile = crate::world::chunk::world_to_tile(roots_at(cell));
                assert!(
                    !crate::world::terrain::is_water(tile),
                    "a tree is standing in a pond at {cell}"
                );
            }
        }
        assert!(dry > 50, "only {dry} trees planted at all");
    }

    #[test]
    fn a_tree_and_a_stone_never_share_their_ground() {
        for y in -12..12 {
            for x in -12..12 {
                let cell = IVec2::new(x, y);
                if standing_now(cell).is_none() {
                    continue;
                }
                let tile = crate::world::chunk::world_to_tile(roots_at(cell));
                assert!(
                    crate::scenery::stone::stone_at(tile).is_none(),
                    "a stone stands in the trunk at {cell}"
                );
            }
        }
    }
}
