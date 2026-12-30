//! Which cells of a sheet make up which animation.
//!
//! Every Mana Seed sheet is the same shape: 1024x1024, a 16x16 grid of 64x64
//! cells numbered row-major, 0 in the top-left and 255 in the bottom-right.
//! That is true of the body and of every garment alike, which is the system's
//! defining property -- a hat covers exactly the cells the body does, so no
//! animation can strip a character of its clothes the way an LPC animation
//! with partial coverage can.
//!
//! What the grid does *not* carry is which cells belong to which animation, in
//! what order, or which of them are drawn mirrored. Upstream ships that as a
//! picture -- `_supporting files/farmer base animation guide.png` -- so this
//! table is transcribed from it by eye and is the one thing here that cannot
//! be re-derived from the art.
//!
//! Three directions are drawn, not four: front, back and side. Left is the
//! side frames mirrored, which is why [`Facing::West`] repeats [`Facing::East`]
//! with every `flip` inverted rather than deriving it. Written out, a wrong
//! entry is visible; derived, it would be a sign error somewhere else.

use serde::{Deserialize, Serialize};

/// The side of one cell, in pixels.
pub const CELL: u32 = 64;

/// Cells across a sheet, and down it. Every sheet is this shape.
pub const COLUMNS: u32 = 16;
pub const ROWS: u32 = 16;

/// Where the feet sit within a cell, as a row.
///
/// Measured off the shoe sheet, whose only pixels are feet: the standing and
/// walking cells all bottom out at row 44 or 45. A character's transform is
/// its feet, so the sprite is lifted by the distance from the middle of the
/// cell down to this row. See `FOOT_OFFSET` on the game side.
pub const GROUND_ROW: u32 = 45;

/// How tall the figure stands, in pixels.
///
/// From the alpha bounding box of the standing cells: 28 rows. An LPC figure
/// is 47, so the same world reads about 1.7 times bigger in Mana Seed -- at a
/// 16 pixel tile this character is under two tiles tall rather than three.
pub const FIGURE_HEIGHT: f32 = 28.0;

/// Which way the character faces.
///
/// Only three of these are drawn. `West` is `East` mirrored, and the table
/// says so explicitly.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default,
)]
pub enum Facing {
    North,
    West,
    #[default]
    South,
    East,
}

/// What the character is doing.
///
/// Four, because that is what the free sample draws. Upstream's readme says
/// the sample holds "only the walk cycle and jump animation" and that is not
/// what is in the files: the run is there in full, at every direction and on
/// every garment. It reads as absent because it is mostly not its own art --
/// eight of its twelve cells are the walk's, and it differs in four (51, 55,
/// 70, 71) and in its timing, which is uneven where the walk's is flat.
///
/// The full asset fills in roughly forty more -- carry, the tool swings,
/// fishing, riding, sitting -- and every one of them is another entry in
/// [`Anim::frames`] rather than any new machinery.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default,
)]
pub enum Anim {
    #[default]
    Idle,
    Walk,
    Run,
    Jump,
}

/// One drawn frame: which cell, whether it is mirrored, how long it holds.
///
/// `millis` is the timing the animation guide prints above each frame. It is
/// what drives the animations that are not locomotion; a gait ignores it and
/// advances by distance travelled instead, so that the legs cannot outrun the
/// ground the character covers.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub cell: u8,
    pub flip: bool,
    pub millis: u16,
}

const fn f(cell: u8, millis: u16) -> Frame {
    Frame {
        cell,
        flip: false,
        millis,
    }
}

const fn m(cell: u8, millis: u16) -> Frame {
    Frame {
        cell,
        flip: true,
        millis,
    }
}

// Walk: six frames, 135ms apiece by the guide, two steps to the cycle.
//
// Front and back draw only half of it -- three cells -- and mirror those three
// for the other leg, which is why the second half of each repeats the first
// with `flip` set. The side view draws all six, because a mirrored side view
// would be facing the other way.
const WALK_S: [Frame; 6] = [
    f(48, 135),
    f(49, 135),
    f(50, 135),
    m(48, 135),
    m(49, 135),
    m(50, 135),
];
const WALK_N: [Frame; 6] = [
    f(52, 135),
    f(53, 135),
    f(54, 135),
    m(52, 135),
    m(53, 135),
    m(54, 135),
];
const WALK_E: [Frame; 6] = [
    f(64, 135),
    f(65, 135),
    f(66, 135),
    f(67, 135),
    f(68, 135),
    f(69, 135),
];
const WALK_W: [Frame; 6] = [
    m(64, 135),
    m(65, 135),
    m(66, 135),
    m(67, 135),
    m(68, 135),
    m(69, 135),
];

// Run: six frames, and the timings are the animation. 80ms into the stride,
// 55ms through the push, then 125ms hanging in the air -- so nearly half the
// 520ms cycle is airborne, which is the whole difference between a run and a
// fast walk. An even six would read as scurrying.
//
// Eight of the twelve cells are the walk's, over again. Only the third of each
// half differs: 51 and 55 head-on, 70 and 71 from the side, which are the
// frames with both feet off the ground.
const RUN_S: [Frame; 6] = [
    f(48, 80),
    f(49, 55),
    f(51, 125),
    m(48, 80),
    m(49, 55),
    m(51, 125),
];
const RUN_N: [Frame; 6] = [
    f(52, 80),
    f(53, 55),
    f(55, 125),
    m(52, 80),
    m(53, 55),
    m(55, 125),
];
const RUN_E: [Frame; 6] = [
    f(64, 80),
    f(65, 55),
    f(70, 125),
    f(67, 80),
    f(68, 55),
    f(71, 125),
];
const RUN_W: [Frame; 6] = [
    m(64, 80),
    m(65, 55),
    m(70, 125),
    m(67, 80),
    m(68, 55),
    m(71, 125),
];

// Jump: crouch, air, land. The guide gives it uneven timings, and they matter
// -- an even three would read as a hop rather than a jump.
const JUMP_S: [Frame; 3] = [f(1, 200), f(2, 350), f(1, 300)];
const JUMP_N: [Frame; 3] = [f(17, 200), f(18, 350), f(17, 300)];
const JUMP_E: [Frame; 3] = [f(33, 200), f(34, 350), f(33, 300)];
const JUMP_W: [Frame; 3] = [m(33, 200), m(34, 350), m(33, 300)];

// Idle: one cell. The full asset breathes across 000/192/208; the sample ships
// only the first, so standing still is a single frame here.
const IDLE_S: [Frame; 1] = [f(0, 200)];
const IDLE_N: [Frame; 1] = [f(16, 200)];
const IDLE_E: [Frame; 1] = [f(32, 200)];
const IDLE_W: [Frame; 1] = [m(32, 200)];

impl Anim {
    /// The frames this animation plays, facing this way.
    pub fn frames(self, facing: Facing) -> &'static [Frame] {
        match (self, facing) {
            (Anim::Idle, Facing::South) => &IDLE_S,
            (Anim::Idle, Facing::North) => &IDLE_N,
            (Anim::Idle, Facing::East) => &IDLE_E,
            (Anim::Idle, Facing::West) => &IDLE_W,
            (Anim::Walk, Facing::South) => &WALK_S,
            (Anim::Walk, Facing::North) => &WALK_N,
            (Anim::Walk, Facing::East) => &WALK_E,
            (Anim::Walk, Facing::West) => &WALK_W,
            (Anim::Run, Facing::South) => &RUN_S,
            (Anim::Run, Facing::North) => &RUN_N,
            (Anim::Run, Facing::East) => &RUN_E,
            (Anim::Run, Facing::West) => &RUN_W,
            (Anim::Jump, Facing::South) => &JUMP_S,
            (Anim::Jump, Facing::North) => &JUMP_N,
            (Anim::Jump, Facing::East) => &JUMP_E,
            (Anim::Jump, Facing::West) => &JUMP_W,
        }
    }

    /// Whether this animation loops, or plays once and hands back.
    pub fn loops(self) -> bool {
        matches!(self, Anim::Idle | Anim::Walk | Anim::Run)
    }

    /// How far the character travels in one full cycle of this gait, or
    /// `None` if it is not a gait at all.
    ///
    /// Measured off the shoe sheet, where the only pixels are feet: the widest
    /// side-walk cell spans 15 pixels heel to toe against an 8 pixel shoe, so
    /// a step reaches about 7 and a two-step cycle covers 14. That is the
    /// same proportion of the figure as LPC's 13 against 47, which is the
    /// check worth making -- a stride is a fraction of a leg, and the leg is
    /// what changed between the two systems.
    pub fn cycle_pixels(self) -> Option<f32> {
        match self {
            Anim::Walk => Some(WALK_CYCLE_PIXELS),
            Anim::Run => Some(RUN_CYCLE_PIXELS),
            _ => None,
        }
    }
}

/// One step of a walk, in pixels of ground.
pub const WALK_STEP_PIXELS: f32 = 7.0;

/// One full walk cycle: two steps, left and right.
pub const WALK_CYCLE_PIXELS: f32 = WALK_STEP_PIXELS * 2.0;

/// One step of a run, in pixels of ground.
///
/// Inferred, not measured, and that distinction matters. A walk always has a
/// foot down, so its stride is bounded by how far the art spreads the legs and
/// can be read straight off the shoe sheet. A run has a flight phase -- steps
/// 2 and 5 bottom out seven pixels above the ground line -- so it covers
/// ground the art does not draw, and no measurement of the frames can say how
/// much. LPC hits the same wall.
///
/// So this is a ratio carried over rather than a number found: LPC runs 42 to
/// its walk's 26, which is 1.6, and 1.6 times this walk's 7 is 11.5. Tune it
/// by eye; there is nothing to derive it from.
pub const RUN_STEP_PIXELS: f32 = 11.5;

/// One full run cycle: two steps.
pub const RUN_CYCLE_PIXELS: f32 = RUN_STEP_PIXELS * 2.0;

/// Which steps of a gait put a foot down.
///
/// Read off the shoe sheet, whose only pixels are feet, by which frames reach
/// the ground line rather than by which spread the legs widest. The two differ
/// for a run and the difference is the whole trap: its widest frames are 2 and
/// 5, which bottom out at rows 37 and 38 against a ground line of 44 -- they
/// are the widest *because* the character is in the air. Its contacts are 0
/// and 3.
///
/// A walk has no flight phase, so for it the two readings agree: 2 and 5 are
/// both the widest and on the ground.
pub fn plant_steps(anim: Anim) -> &'static [usize] {
    match anim {
        Anim::Walk => &[2, 5],
        Anim::Run => &[0, 3],
        _ => &[],
    }
}

/// Cells that hold upstream's advertisement rather than a character.
///
/// The sample bakes a "Buy the full asset" banner into every sheet across
/// these cells. Nothing in this table names them, and this is here so that
/// nothing added later does either by accident.
pub const ADVERT_CELLS: [u8; 8] = [186, 187, 188, 189, 202, 203, 204, 205];

#[cfg(test)]
mod tests {
    use super::*;

    const FACINGS: [Facing; 4] = [Facing::North, Facing::West, Facing::South, Facing::East];
    const ANIMS: [Anim; 4] = [Anim::Idle, Anim::Walk, Anim::Run, Anim::Jump];

    /// Every animation must draw something in every direction. A missing arm
    /// of the match would be a character that vanishes when it turns.
    #[test]
    fn every_animation_faces_every_way() {
        for anim in ANIMS {
            for facing in FACINGS {
                assert!(
                    !anim.frames(facing).is_empty(),
                    "{anim:?} facing {facing:?} draws nothing"
                );
            }
        }
    }

    /// A cell number has to land on the sheet. Transcribing a table by eye off
    /// a picture is exactly the place a digit gets dropped.
    #[test]
    fn every_cell_is_on_the_sheet() {
        let cells = (COLUMNS * ROWS) as usize;
        for anim in ANIMS {
            for facing in FACINGS {
                for frame in anim.frames(facing) {
                    assert!(
                        (frame.cell as usize) < cells,
                        "{anim:?}/{facing:?} names cell {}",
                        frame.cell
                    );
                }
            }
        }
    }

    /// West is East mirrored -- same cells, every flip inverted. Written out
    /// rather than derived, so this is what holds the two halves together.
    #[test]
    fn west_is_east_mirrored() {
        for anim in ANIMS {
            let east = anim.frames(Facing::East);
            let west = anim.frames(Facing::West);
            assert_eq!(east.len(), west.len(), "{anim:?} has uneven sides");
            for (e, w) in east.iter().zip(west) {
                assert_eq!(e.cell, w.cell, "{anim:?} draws different cells per side");
                assert_ne!(e.flip, w.flip, "{anim:?} draws the same side twice");
                assert_eq!(e.millis, w.millis, "{anim:?} is timed unevenly per side");
            }
        }
    }

    /// The front and back walks draw three cells and mirror them, so the two
    /// halves of the cycle must name the same cells in the same order.
    #[test]
    fn a_head_on_walk_mirrors_its_own_first_half() {
        for facing in [Facing::South, Facing::North] {
            let frames = Anim::Walk.frames(facing);
            let (first, second) = frames.split_at(frames.len() / 2);
            for (a, b) in first.iter().zip(second) {
                assert_eq!(a.cell, b.cell, "{facing:?} walk does not mirror itself");
                assert_ne!(a.flip, b.flip, "{facing:?} walk leads with the same leg");
            }
        }
    }

    /// A gait plants once per step, and a cycle is two steps.
    #[test]
    fn a_gait_plants_twice_a_cycle() {
        for anim in [Anim::Walk, Anim::Run] {
            let steps = plant_steps(anim);
            assert_eq!(steps.len(), 2, "{anim:?}");
            for &step in steps {
                assert!(
                    step < anim.frames(Facing::South).len(),
                    "{anim:?} plants on step {step}, past the end of its cycle"
                );
            }
        }
        assert!(plant_steps(Anim::Idle).is_empty());
        assert!(plant_steps(Anim::Jump).is_empty());
    }

    /// Only gaits advance by distance. Anything else would have its timing
    /// silently ignored.
    #[test]
    fn only_a_gait_measures_itself_in_pixels() {
        assert!(Anim::Walk.cycle_pixels().is_some());
        assert!(Anim::Run.cycle_pixels().is_some());
        assert!(Anim::Idle.cycle_pixels().is_none());
        assert!(Anim::Jump.cycle_pixels().is_none());
    }

    /// A run outreaches a walk, or there is no reason to draw it.
    #[test]
    fn a_run_outreaches_a_walk() {
        const { assert!(RUN_STEP_PIXELS > WALK_STEP_PIXELS) };
        assert_eq!(RUN_CYCLE_PIXELS, RUN_STEP_PIXELS * 2.0);
        assert_eq!(WALK_CYCLE_PIXELS, WALK_STEP_PIXELS * 2.0);
    }

    /// A gait must never plant during its flight phase. The run's widest
    /// frames are airborne -- steps 2 and 5 bottom out at rows 37 and 38
    /// against a ground line of 45 -- so picking plants by leg spread puts
    /// footprints in mid-air. This is the check that says the contacts were
    /// read off the ground line instead.
    #[test]
    fn a_run_does_not_plant_in_mid_air() {
        const AIRBORNE: [usize; 2] = [2, 5];
        for &step in plant_steps(Anim::Run) {
            assert!(
                !AIRBORNE.contains(&step),
                "the run plants on step {step}, which is a flight frame"
            );
        }
    }

    /// Nearly half a run's cycle is spent in the air, and that is what makes
    /// it a run rather than a walk played fast. If the flight frames ever
    /// stop being the longest, the timings have been flattened.
    #[test]
    fn a_run_spends_its_longest_frames_airborne() {
        let frames = Anim::Run.frames(Facing::East);
        let airborne: u32 = [2, 5].iter().map(|&i| frames[i].millis as u32).sum();
        let total: u32 = frames.iter().map(|f| f.millis as u32).sum();
        assert!(
            airborne * 2 > total - airborne,
            "only {airborne}ms of {total}ms is airborne"
        );
    }

    /// A run turns its legs over faster than a walk in wall-clock terms, even
    /// though both are six frames.
    #[test]
    fn a_run_cycles_faster_than_a_walk() {
        let millis =
            |a: Anim| -> u32 { a.frames(Facing::East).iter().map(|f| f.millis as u32).sum() };
        assert!(
            millis(Anim::Run) < millis(Anim::Walk),
            "run {}ms is not quicker than walk {}ms",
            millis(Anim::Run),
            millis(Anim::Walk)
        );
    }

    /// Upstream bakes a "buy the full asset" banner into every sheet. Drawing
    /// one of those cells would put the advertisement on the character.
    #[test]
    fn nothing_draws_the_advertisement() {
        for anim in ANIMS {
            for facing in FACINGS {
                for frame in anim.frames(facing) {
                    assert!(
                        !ADVERT_CELLS.contains(&frame.cell),
                        "{anim:?}/{facing:?} draws advert cell {}",
                        frame.cell
                    );
                }
            }
        }
    }

    /// A stride is a proportion of the figure that walks it, and that
    /// proportion does not change between art styles. LPC walks 13 pixels on
    /// a 47 pixel figure; this figure is 28, so the step has to land near 7.
    #[test]
    fn a_stride_is_a_human_proportion_of_the_figure() {
        let ratio = WALK_STEP_PIXELS / FIGURE_HEIGHT;
        assert!(
            (0.2..0.35).contains(&ratio),
            "a step of {WALK_STEP_PIXELS} is {ratio:.2} of a {FIGURE_HEIGHT}px figure"
        );
    }

    /// The guide's timings are what makes a jump read as a jump: hanging in
    /// the air longer than the crouch that launched it.
    #[test]
    fn a_jump_hangs_in_the_air() {
        let frames = Anim::Jump.frames(Facing::South);
        assert!(
            frames[1].millis > frames[0].millis,
            "the jump does not hang"
        );
    }

    /// Looping and one-shot are different enough that getting it backwards is
    /// a character stuck crouching.
    #[test]
    fn locomotion_loops_and_a_jump_does_not() {
        assert!(Anim::Idle.loops());
        assert!(Anim::Walk.loops());
        assert!(Anim::Run.loops());
        assert!(!Anim::Jump.loops());
    }
}
