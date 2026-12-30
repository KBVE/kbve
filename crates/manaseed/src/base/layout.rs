//! Which cells of which page make up which animation.
//!
//! The Character Base splits its animations across *pages*. A page is one
//! 512x512 png -- an 8x8 grid of 64x64 cells -- and a paper-doll layer has to
//! come from the same page as the body it dresses. That is the one structural
//! difference from the Farmer base, whose every garment is a single sheet.
//!
//! Within a page the shape is regular, which is what lets this table be short:
//!
//! * rows 0-3 are the top half, rows 4-7 the bottom half,
//! * the four rows of a half are the four facings, in the order [`Facing`]
//!   declares them,
//! * an animation is a run of columns across one half, the same columns for
//!   every facing.
//!
//! So an animation names a page, a half, and a list of columns, and the facing
//! picks the row. Compare the Farmer base, which draws three directions and
//! mirrors the fourth and so needs a separate column list per facing with the
//! flips written out.
//!
//! # Where this comes from
//!
//! Upstream documents the frame ranges and the timings as *text*, in
//! `guides/using this base.txt` and `guides/using sword & shield.txt`, so this
//! table is transcribed from prose rather than read off a picture. The row
//! order is the one thing they do not state; it was read off the art, and
//! [`Facing`] records what was found.

use serde::{Deserialize, Serialize};

/// The side of one cell, in pixels.
pub const CELL: u32 = 64;

/// Cells across a page, and down it.
pub const COLUMNS: u32 = 8;
pub const ROWS: u32 = 8;

/// Where the feet sit within a cell, as a row.
///
/// Measured off the standing and walking cells, which bottom out at rows 44
/// and 45. The same as the Farmer base, which is not a coincidence -- the two
/// products are drawn to one scale so that their add-ons interoperate.
pub const GROUND_ROW: u32 = 45;

/// How tall the figure stands, in pixels.
///
/// From the alpha bounding box of the standing cells: 29 rows, against LPC's
/// 47. At a 16 pixel tile that is under two tiles rather than three.
pub const FIGURE_HEIGHT: f32 = 29.0;

/// Which way the character faces, in the order the rows of a half run.
///
/// All four are *drawn*. Row 3 is an exact pixel mirror of row 2 in every
/// column of every page checked, so upstream has done the mirroring and there
/// is nothing to flip at runtime -- unlike the Farmer base, where west is east
/// flipped and the table has to say so.
///
/// The order was read off the art rather than from the guides, which do not
/// state it: row 0 faces the viewer, row 1 shows the back of the head, row 2
/// has the face on its right and row 3 on its left.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default,
)]
pub enum Facing {
    #[default]
    South,
    North,
    East,
    West,
}

impl Facing {
    /// Which row of a half this facing draws on.
    pub fn row(self) -> u32 {
        self as u32
    }
}

/// Which page an animation lives on.
///
/// Every paper-doll layer exists once per page, so dressing a character is
/// picking the same garment off whichever page the current animation needs.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Page {
    /// Movement: stand, walk, run, push, pull, jump.
    P1,
    /// The same movement page redrawn with a long weapon carried in both
    /// hands -- a spear, a halberd, a hoe. Upstream files it under "optional
    /// files (unsupported)" and ships no layer-order guide for it.
    P1B,
    /// The same again with a two-handed tool shouldered: the woodcutting axe.
    P1C,
    /// Working the ground: hoe and chop and mine, sow, water, pull up.
    P2,
    /// Fishing.
    P3,
    /// Everything else: smithing, climbing, drinking, waiting.
    P4,
    /// Sword and shield: drawing and stowing, and being on the receiving end.
    POne1,
    /// Sword and shield: the ready stance, the shuffle, the two dashes.
    POne2,
    /// Sword and shield: the attacks.
    POne3,
    PBow1,
    PBow2,
    PBow3,
    PPol1,
    PPol2,
    PPol3,
}

impl Page {
    /// The token this page is written with in a filename.
    pub fn tag(self) -> &'static str {
        match self {
            Page::P1 => "p1",
            Page::P1B => "p1B",
            Page::P1C => "p1C",
            Page::P2 => "p2",
            Page::P3 => "p3",
            Page::P4 => "p4",
            Page::POne1 => "pONE1",
            Page::POne2 => "pONE2",
            Page::POne3 => "pONE3",
            Page::PBow1 => "pBOW1",
            Page::PBow2 => "pBOW2",
            Page::PBow3 => "pBOW3",
            Page::PPol1 => "pPOL1",
            Page::PPol2 => "pPOL2",
            Page::PPol3 => "pPOL3",
        }
    }

    /// Every page, for iterating.
    pub const ALL: [Page; 15] = [
        Page::P1,
        Page::P1B,
        Page::P1C,
        Page::P2,
        Page::P3,
        Page::P4,
        Page::POne1,
        Page::POne2,
        Page::POne3,
        Page::PBow1,
        Page::PBow2,
        Page::PBow3,
        Page::PPol1,
        Page::PPol2,
        Page::PPol3,
    ];
}

/// What the character is holding, which decides which pages it animates on.
///
/// The three armed stances have *identical* page structure -- drawing and
/// being hit on the first page, the ready stance and the shuffle on the
/// second, the attacks on the third -- because upstream sells them as three
/// packs cut to one pattern. So the shared animations name a slot rather than
/// a page, and the stance resolves it. Written out three times instead, a fix
/// to the shuffle would have to be made three times.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default,
)]
pub enum Stance {
    #[default]
    Unarmed,
    Sword,
    Bow,
    Spear,
}

impl Stance {
    /// Which page this stance uses for one of the three combat slots.
    ///
    /// `None` unarmed: there is no page to draw a weapon on when there is no
    /// weapon, which is what stops a bare hand playing a parry.
    pub fn page(self, slot: u8) -> Option<Page> {
        let pages = match self {
            Stance::Unarmed => return None,
            Stance::Sword => [Page::POne1, Page::POne2, Page::POne3],
            Stance::Bow => [Page::PBow1, Page::PBow2, Page::PBow3],
            Stance::Spear => [Page::PPol1, Page::PPol2, Page::PPol3],
        };
        pages.get(slot as usize - 1).copied()
    }

    /// The page on which this stance's gear is drawn *stowed*, or `None` if
    /// upstream drew no such art.
    ///
    /// Not an armed walk. The sword pack ships weapon and shield layers for
    /// the ordinary movement page as "optional files", and the art on them is
    /// the sword slung across the character's back and the shield hung beside
    /// it -- carrying the gear, not wielding it. So this is what lets a
    /// character walk around visibly equipped, and it is still true that
    /// nobody runs with a weapon in hand, because nobody drew that.
    ///
    /// The depth table for the page reads inverted against every other, and
    /// that is the tell: facing the viewer the gear is *behind* the body,
    /// facing away it is *in front*. Which is exactly right for something worn
    /// on a back, and exactly wrong for something held in a hand.
    pub fn stowed_page(self) -> Option<Page> {
        match self {
            Stance::Sword => Some(Page::P1),
            Stance::Unarmed | Stance::Bow | Stance::Spear => None,
        }
    }

    /// Whether this stance can move about with the weapon still in its hands.
    ///
    /// True only where upstream drew it. [`Page::P1B`] is the movement page
    /// redrawn with a polearm carried across the body, and the spear pack
    /// ships its weapon layer, so a spear walks and runs and jumps. Nobody
    /// drew a sword and shield or a bow that way, so those two still shuffle
    /// -- see [`Anim::CombatMove`].
    pub fn walks_armed(self) -> bool {
        matches!(self, Stance::Spear)
    }

    pub const ALL: [Stance; 4] = [Stance::Unarmed, Stance::Sword, Stance::Bow, Stance::Spear];
}

/// Which page an animation draws on: one fixed page, or one of the three
/// combat slots, which only a [`Stance`] can resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRef {
    Fixed(Page),
    Combat(u8),
}

impl PageRef {
    pub fn page(self, stance: Stance) -> Option<Page> {
        match self {
            PageRef::Fixed(page) => Some(page),
            PageRef::Combat(slot) => stance.page(slot),
        }
    }
}

/// Which half of a page an animation draws on.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Half {
    Top,
    Bottom,
}

impl Half {
    /// The first row of this half.
    pub fn first_row(self) -> u32 {
        match self {
            Half::Top => 0,
            Half::Bottom => 4,
        }
    }
}

/// What the character is doing.
///
/// Thirty, across ten of the thirteen pages. The paid asset adds roughly
/// fifteen more pages -- farming, fishing, mining, smithing, bow and spear --
/// and each is more entries in [`CONFIGS`] rather than any new machinery.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default,
)]
pub enum Anim {
    // Page 1: getting about.
    #[default]
    Stand,
    Walk,
    Run,
    Push,
    Pull,
    Jump,
    // Page 2: working the ground. Four quadrants of four frames -- the page
    // is quartered rather than halved, which the half-and-columns model
    // already covers.
    Hoe,
    Sow,
    Water,
    Uproot,
    // The combat slots, shared by every armed stance.
    Draw,
    Sheathe,
    Parry,
    Evade,
    Hurt,
    Knockdown,
    // Page ONE-2: being in combat.
    CombatIdle,
    CombatMove,
    Retreat,
    Lunge,
    // Sword and shield only.
    Slash1,
    Slash2,
    Thrust,
    ShieldBash,
    Block,
    // Bow only. Two eight-frame draws: one loosed at forty-five degrees, one
    // flat.
    LooseHigh,
    LooseFlat,
    // Spear only. One slash, and two thrusts of three frames each.
    SpearSlash,
    SpearThrust,
    SpearLunge,
    // Page 4: everything else. Only the climb is wired so far.
    //
    // Last on purpose. `config` indexes [`CONFIGS`] by this enum's own
    // order, so a variant added in the middle silently hands every
    // animation after it somebody else's frames.
    Climb,
}

/// Everything about how one animation is drawn and paced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimConfig {
    pub page: PageRef,
    pub half: Half,
    /// Columns of the half, in playing order. A column may repeat -- a jump
    /// lands on the crouch it launched from.
    pub cols: &'static [u8],
    /// How long each column holds. The same length as `cols`.
    pub millis: &'static [u16],
    pub loops: bool,
}

impl AnimConfig {
    /// The cell one step of this animation draws, facing this way.
    pub fn cell(&self, facing: Facing, step: usize) -> u8 {
        let col = self.cols[step.min(self.cols.len() - 1)] as u32;
        let row = self.half.first_row() + facing.row();
        (row * COLUMNS + col) as u8
    }

    /// How long one full pass takes, in milliseconds.
    pub fn duration(&self) -> u32 {
        self.millis.iter().map(|&m| m as u32).sum()
    }
}

// Timings are upstream's own, from `guides/using this base.txt`, which lists
// them per animation in milliseconds. Where it gives none, the value here is a
// guess and says so.

/// Held forever, so the number is only what a caller divides by.
const STILL: [u16; 1] = [400];

const WALK_MS: [u16; 6] = [135, 135, 135, 135, 135, 135];
/// Uneven, and that unevenness is the run. Nearly half the cycle is the two
/// long frames, which are the airborne ones.
const RUN_MS: [u16; 6] = [80, 55, 125, 80, 55, 125];
const PUSH_MS: [u16; 2] = [300, 300];
const PULL_MS: [u16; 2] = [400, 400];
/// The middle two hold for as long as the jump is meant to last; these are the
/// starting point upstream suggests.
const JUMP_MS: [u16; 4] = [300, 150, 100, 300];
/// Upstream gives no timing for the draw. Even and quick, so that it can run
/// in reverse to sheathe without looking different.
const DRAW_MS: [u16; 3] = [120, 120, 120];
const HIT_MS: [u16; 1] = [220];
const KNOCKDOWN_MS: [u16; 3] = [160, 200, 400];
const COMBAT_IDLE_MS: [u16; 4] = [200, 200, 200, 200];
const COMBAT_MOVE_MS: [u16; 4] = [140, 140, 200, 240];
const DASH_MS: [u16; 3] = [140, 220, 140];
/// Every attack shares one rhythm: wind up, two quick frames through the
/// swing, then hold the follow-through.
const ATTACK_MS: [u16; 4] = [160, 65, 65, 200];

// Page 2, all four of upstream's own numbers.
const HOE_MS: [u16; 4] = [180, 60, 60, 180];
const SOW_MS: [u16; 4] = [300, 100, 100, 100];
/// Watering and pulling up are timed alike: a long reach, then the work.
const DRAW_OUT_MS: [u16; 4] = [400, 240, 180, 300];

/// Nocking and loosing, upstream's timing. The long fifth frame is the hold
/// at full draw, which is where an aim would sit.
const LOOSE_MS: [u16; 8] = [180, 100, 100, 100, 400, 50, 50, 100];

/// A spear thrust is three frames, so it cannot share the four-frame attack
/// rhythm; the shape is the same though -- wind up, strike, recover.
const SPEAR_THRUST_MS: [u16; 3] = [160, 65, 200];

// Page 1. Upstream: "Push ... the 2nd and 3rd columns of the first four rows",
// "Pull ... the 4th and 5th columns", "Jump ... the last three columns", and
// "the first 6 frames on rows 5 through 8 are the walk".
const STAND_COLS: [u8; 1] = [0];
const WALK_COLS: [u8; 6] = [0, 1, 2, 3, 4, 5];
/// Upstream: "the run cycle would look like this: frames 1,2,7,4,5,8". The
/// run borrows four of its six frames from the walk and differs only in the
/// two airborne ones and in its timing.
const RUN_COLS: [u8; 6] = [0, 1, 6, 3, 4, 7];
const PUSH_COLS: [u8; 2] = [1, 2];
const PULL_COLS: [u8; 2] = [3, 4];
/// "The first frame is a brief crouch, followed by a rising frame, then an
/// airborne frame. Then you repeat the crouch frame again."
const JUMP_COLS: [u8; 4] = [5, 6, 7, 5];

// Page ONE-1.
const DRAW_COLS: [u8; 3] = [0, 1, 2];
/// Upstream: "Run this animation in reverse to stow your weapon."
///
/// Written out rather than reversed at playback, because a reversal flag
/// would have to be threaded through the frame lookup, the timing and the
/// depth table -- and because the three frames run reach-back, blade
/// clearing, settle. Forwards, a stow ends on the pose where the weapon is
/// most deployed and then the sheets vanish, which is the visible fault.
/// Backwards it ends on the reach-back, where the blade is already close to
/// the body, and the cut to an unarmed page is not a pop.
const SHEATHE_COLS: [u8; 3] = [2, 1, 0];
const PARRY_COLS: [u8; 1] = [3];
const EVADE_COLS: [u8; 1] = [4];
/// Getting hit is the first frame of the knockdown, used on its own.
const HURT_COLS: [u8; 1] = [5];
const KNOCKDOWN_COLS: [u8; 3] = [5, 6, 7];

// Page ONE-2.
const COMBAT_IDLE_COLS: [u8; 4] = [0, 1, 2, 3];
/// Four frames, though upstream's text says two.
///
/// Their guide reads "Combat move. Columns 5 through 6, top half" and then
/// gives four timings for it, 140/140/200/240, which is the tell. The art
/// settles it: all eight columns of the top half are distinct drawings, and
/// the head bobs 16/17/17/16 across columns 4 to 7 -- the same arc it makes
/// across the four columns of the combat idle beside it. Two frames would
/// leave the second half of that arc belonging to nothing, on a page whose
/// note claims the rest is "intentionally left blank".
///
/// So the columns are 5 through 8 in upstream's own counting, and the "6" is
/// theirs to correct.
const COMBAT_MOVE_COLS: [u8; 4] = [4, 5, 6, 7];
/// "Hold column 1 for a beat, then use column 2 to leap backwards, then play
/// column 1 again before returning to idle."
const RETREAT_COLS: [u8; 3] = [0, 1, 0];
const LUNGE_COLS: [u8; 3] = [0, 2, 0];

// Page 2. Quartered: two animations across the top half and two across the
// bottom, each four columns wide.
const QUAD_LEFT: [u8; 4] = [0, 1, 2, 3];
const QUAD_RIGHT: [u8; 4] = [4, 5, 6, 7];

// Bow page 3. Eight frames across a whole half, twice over: the top half
// looses at forty-five degrees, the bottom flat.
const LOOSE_COLS: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

// Spear page 3. The guide reads "Attack, slash. Columns 4 through 3", which
// cannot be read at all; the art has four drawn columns across the top half
// and nothing past them, so the slash is those four. The two thrusts are
// three columns each across the bottom, which is what the guide says and what
// the art shows.
const SPEAR_SLASH_COLS: [u8; 4] = [0, 1, 2, 3];
const SPEAR_THRUST_COLS: [u8; 3] = [0, 1, 2];
const SPEAR_LUNGE_COLS: [u8; 3] = [3, 4, 5];

// Page ONE-3.
const SLASH1_COLS: [u8; 4] = [0, 1, 2, 3];
const SLASH2_COLS: [u8; 4] = [4, 5, 6, 7];
const THRUST_COLS: [u8; 4] = [0, 1, 2, 3];
const BASH_COLS: [u8; 4] = [4, 5, 6, 7];
/// "Column 5 all by itself can be used as a block frame."
const BLOCK_COLS: [u8; 1] = [4];

// Page 4, row three: the climb, drawn from behind and only from behind.
//
// Five frames read off the sheet rather than out of the guide, which does
// not cover this page: the row holds a back view reaching up with one arm
// and then the other, with the legs following. Every other row of the top
// half is a different act seen from one side -- this page is four
// animations in four rows rather than one animation in four facings,
// which is why the climb has a row of its own and no facings at all. See
// [`Anim::drawn_facing`].
const CLIMB_COLS: [u8; 5] = [0, 1, 2, 3, 4];

/// A shade slower than a walk. Hauling yourself up is not a stroll, and
/// the frames are far enough apart that a walk's cadence reads as
/// scrabbling.
const CLIMB_MS: [u16; 5] = [170, 170, 170, 170, 170];

/// Every animation, in the order [`Anim`] declares them.
pub const CONFIGS: [AnimConfig; 31] = [
    AnimConfig {
        page: PageRef::Fixed(Page::P1),
        half: Half::Top,
        cols: &STAND_COLS,
        millis: &STILL,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P1),
        half: Half::Bottom,
        cols: &WALK_COLS,
        millis: &WALK_MS,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P1),
        half: Half::Bottom,
        cols: &RUN_COLS,
        millis: &RUN_MS,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P1),
        half: Half::Top,
        cols: &PUSH_COLS,
        millis: &PUSH_MS,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P1),
        half: Half::Top,
        cols: &PULL_COLS,
        millis: &PULL_MS,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P1),
        half: Half::Top,
        cols: &JUMP_COLS,
        millis: &JUMP_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P2),
        half: Half::Top,
        cols: &QUAD_LEFT,
        millis: &HOE_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P2),
        half: Half::Top,
        cols: &QUAD_RIGHT,
        millis: &SOW_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P2),
        half: Half::Bottom,
        cols: &QUAD_LEFT,
        millis: &DRAW_OUT_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P2),
        half: Half::Bottom,
        cols: &QUAD_RIGHT,
        millis: &DRAW_OUT_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(1),
        half: Half::Top,
        cols: &DRAW_COLS,
        millis: &DRAW_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(1),
        half: Half::Top,
        cols: &SHEATHE_COLS,
        millis: &DRAW_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(1),
        half: Half::Top,
        cols: &PARRY_COLS,
        millis: &HIT_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(1),
        half: Half::Top,
        cols: &EVADE_COLS,
        millis: &HIT_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(1),
        half: Half::Top,
        cols: &HURT_COLS,
        millis: &HIT_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(1),
        half: Half::Top,
        cols: &KNOCKDOWN_COLS,
        millis: &KNOCKDOWN_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(2),
        half: Half::Top,
        cols: &COMBAT_IDLE_COLS,
        millis: &COMBAT_IDLE_MS,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Combat(2),
        half: Half::Top,
        cols: &COMBAT_MOVE_COLS,
        millis: &COMBAT_MOVE_MS,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Combat(2),
        half: Half::Bottom,
        cols: &RETREAT_COLS,
        millis: &DASH_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Combat(2),
        half: Half::Bottom,
        cols: &LUNGE_COLS,
        millis: &DASH_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::POne3),
        half: Half::Top,
        cols: &SLASH1_COLS,
        millis: &ATTACK_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::POne3),
        half: Half::Top,
        cols: &SLASH2_COLS,
        millis: &ATTACK_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::POne3),
        half: Half::Bottom,
        cols: &THRUST_COLS,
        millis: &ATTACK_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::POne3),
        half: Half::Bottom,
        cols: &BASH_COLS,
        millis: &ATTACK_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::POne3),
        half: Half::Bottom,
        cols: &BLOCK_COLS,
        millis: &STILL,
        loops: true,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::PBow3),
        half: Half::Top,
        cols: &LOOSE_COLS,
        millis: &LOOSE_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::PBow3),
        half: Half::Bottom,
        cols: &LOOSE_COLS,
        millis: &LOOSE_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::PPol3),
        half: Half::Top,
        cols: &SPEAR_SLASH_COLS,
        millis: &ATTACK_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::PPol3),
        half: Half::Bottom,
        cols: &SPEAR_THRUST_COLS,
        millis: &SPEAR_THRUST_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::PPol3),
        half: Half::Bottom,
        cols: &SPEAR_LUNGE_COLS,
        millis: &SPEAR_THRUST_MS,
        loops: false,
    },
    AnimConfig {
        page: PageRef::Fixed(Page::P4),
        half: Half::Top,
        cols: &CLIMB_COLS,
        millis: &CLIMB_MS,
        loops: true,
    },
];

impl Anim {
    /// How this animation is drawn and paced.
    pub fn config(self) -> &'static AnimConfig {
        &CONFIGS[self as usize]
    }

    /// How many frames it plays.
    pub fn frames(self) -> usize {
        self.config().cols.len()
    }

    /// Whether it repeats, or plays once and hands back.
    pub fn loops(self) -> bool {
        self.config().loops
    }

    /// Which facing's row this animation is actually drawn on.
    ///
    /// Almost always the one asked for: a page holds four rows per half,
    /// one per facing, and a walk drawn facing north is the north row.
    ///
    /// The climb is the exception. Page four is four *acts* in four rows
    /// rather than one act in four facings, and the climb is drawn from
    /// behind alone -- which is the only view that makes sense, since a
    /// climber faces what they are climbing. So whichever way the body
    /// thinks it is facing, the climb draws on the row it exists on.
    pub fn drawn_facing(self, facing: Facing) -> Facing {
        match self {
            Anim::Climb => Facing::East,
            _ => facing,
        }
    }

    /// Whether the character has a weapon out during it.
    ///
    /// Everything on a `pONE` page is drawn holding one, which is what makes
    /// this a property of the page rather than a list to maintain.
    pub fn is_armed(self) -> bool {
        !matches!(
            self.config().page,
            PageRef::Fixed(Page::P1 | Page::P2 | Page::P3 | Page::P4)
        )
    }

    /// Which page this animation draws on in a given stance, or `None` if
    /// that stance cannot play it -- a bow has no shield to bash with, and a
    /// bare hand has no weapon to parry with.
    pub fn page(self, stance: Stance) -> Option<Page> {
        let page = self.config().page.page(stance)?;
        match self.config().page {
            // A class-specific attack belongs to whichever stance owns its
            // page, so it is playable only in that one.
            PageRef::Fixed(fixed) if self.is_armed() => {
                (stance.page(3) == Some(fixed)).then_some(page)
            }
            _ => Some(page),
        }
    }

    /// How far the character travels in one cycle of this gait, or `None` if
    /// it is not a gait.
    pub fn cycle_pixels(self) -> Option<f32> {
        match self {
            Anim::Walk => Some(WALK_CYCLE_PIXELS),
            Anim::Run => Some(RUN_CYCLE_PIXELS),
            Anim::CombatMove => Some(COMBAT_CYCLE_PIXELS),
            _ => None,
        }
    }

    /// Every animation, for iterating.
    pub const ALL: [Anim; 31] = [
        Anim::Stand,
        Anim::Walk,
        Anim::Run,
        Anim::Push,
        Anim::Pull,
        Anim::Jump,
        Anim::Hoe,
        Anim::Sow,
        Anim::Water,
        Anim::Uproot,
        Anim::Draw,
        Anim::Sheathe,
        Anim::Parry,
        Anim::Evade,
        Anim::Hurt,
        Anim::Knockdown,
        Anim::CombatIdle,
        Anim::CombatMove,
        Anim::Retreat,
        Anim::Lunge,
        Anim::Slash1,
        Anim::Slash2,
        Anim::Thrust,
        Anim::ShieldBash,
        Anim::Block,
        Anim::LooseHigh,
        Anim::LooseFlat,
        Anim::SpearSlash,
        Anim::SpearThrust,
        Anim::SpearLunge,
        Anim::Climb,
    ];
}

/// One step of a walk, in pixels of ground.
///
/// Measured the way the Farmer base's was, off the feet: a walk always has one
/// down, so the art bounds the stride.
pub const WALK_STEP_PIXELS: f32 = 7.0;
pub const WALK_CYCLE_PIXELS: f32 = WALK_STEP_PIXELS * 2.0;

/// One step of a run.
///
/// Inferred, not measured. A run has a flight phase -- the two long frames are
/// the airborne ones -- so it covers ground the art does not draw and no
/// reading of the frames can say how much. LPC runs 42 to its walk's 26, and
/// 1.6 times this walk's 7 is 11.5. Tune by eye.
pub const RUN_STEP_PIXELS: f32 = 11.5;
pub const RUN_CYCLE_PIXELS: f32 = RUN_STEP_PIXELS * 2.0;

/// One cycle of the combat shuffle.
///
/// Upstream's own design note: "movement is restricted to a relatively slow
/// shuffle" with the weapon drawn. Shorter than a walk because a shuffle does
/// not commit its weight.
pub const COMBAT_STEP_PIXELS: f32 = 4.5;
pub const COMBAT_CYCLE_PIXELS: f32 = COMBAT_STEP_PIXELS * 2.0;

/// How fast a gait travels if its frames play at the pace upstream times them.
///
/// The animation advances on distance, so how fast the legs turn over is the
/// speed divided by the stride. That leaves the speed free -- and the way to
/// fix it is not to pick a number but to notice that upstream has already
/// picked the cadence, by timing every frame. A walk is 135ms six times over,
/// so 810ms a cycle; over a 14 pixel stride that is 17.3 pixels a second, and
/// any other speed plays the artist's own animation at the wrong rate.
///
/// `None` for anything that is not a gait, which is the same answer
/// [`Anim::cycle_pixels`] gives, so the two cannot disagree about what
/// locomotion is.
pub fn natural_speed(anim: Anim) -> Option<f32> {
    let cycle = anim.cycle_pixels()?;
    let seconds = anim.config().duration() as f32 / 1000.0;
    Some(cycle / seconds)
}

/// Which steps of a gait put a foot down.
///
/// Read off the feet by which frames reach the ground line rather than by
/// which spread the legs widest: for a run those are different, and the widest
/// are the airborne ones.
pub fn plant_steps(anim: Anim) -> &'static [usize] {
    match anim {
        Anim::Walk => &[2, 5],
        Anim::Run => &[0, 3],
        // The shuffle is the one that is not measured. Its feet never
        // separate -- they read as a single blob at the ground line in every
        // frame, which is what makes it a shuffle -- so there is no contact
        // to find in the art. Alternate frames of a four-frame cycle is the
        // ordinary reading, and footprints do not yet watch this rig anyway.
        Anim::CombatMove => &[0, 2],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACINGS: [Facing; 4] = [Facing::South, Facing::North, Facing::East, Facing::West];

    /// The table is indexed by the enum, so the two must stay the same length
    /// and the same order. Getting this wrong plays the wrong animation
    /// rather than failing.
    #[test]
    fn every_animation_has_exactly_one_config() {
        assert_eq!(CONFIGS.len(), Anim::ALL.len());
        for (index, anim) in Anim::ALL.iter().enumerate() {
            assert_eq!(*anim as usize, index, "{anim:?} is out of order");
        }
    }

    /// A column has to land on the page, and a cell has to land on the grid.
    #[test]
    fn every_cell_is_on_its_page() {
        for anim in Anim::ALL {
            let config = anim.config();
            for &col in config.cols {
                assert!(
                    (col as u32) < COLUMNS,
                    "{anim:?} names column {col} of {COLUMNS}"
                );
            }
            for facing in FACINGS {
                for step in 0..anim.frames() {
                    let cell = config.cell(facing, step);
                    assert!(
                        (cell as u32) < COLUMNS * ROWS,
                        "{anim:?}/{facing:?} step {step} names cell {cell}"
                    );
                }
            }
        }
    }

    /// Every frame needs a duration, or an animation silently holds on its
    /// last timing for the rest of its length.
    #[test]
    fn every_frame_is_timed() {
        for anim in Anim::ALL {
            let config = anim.config();
            assert_eq!(
                config.cols.len(),
                config.millis.len(),
                "{anim:?} has {} frames and {} timings",
                config.cols.len(),
                config.millis.len()
            );
            assert!(!config.cols.is_empty(), "{anim:?} draws nothing");
        }
    }

    /// An animation occupies one half of one page. Two facings of the same
    /// animation must differ by whole rows and nothing else.
    #[test]
    fn a_facing_only_changes_the_row() {
        for anim in Anim::ALL {
            let config = anim.config();
            for step in 0..anim.frames() {
                let south = config.cell(Facing::South, step) as u32;
                for facing in FACINGS {
                    let cell = config.cell(facing, step) as u32;
                    assert_eq!(
                        cell % COLUMNS,
                        south % COLUMNS,
                        "{anim:?} changes column with facing"
                    );
                    assert_eq!(
                        cell / COLUMNS - config.half.first_row(),
                        facing.row(),
                        "{anim:?} puts {facing:?} on the wrong row"
                    );
                }
            }
        }
    }

    /// The run borrows four of its six frames from the walk, which is what
    /// upstream's note about frames 1,2,7,4,5,8 means. If that stops being
    /// true the table has been mistranscribed.
    #[test]
    fn the_run_borrows_four_frames_from_the_walk() {
        let walk = Anim::Walk.config().cols;
        let run = Anim::Run.config().cols;
        assert_eq!(walk.len(), run.len());
        let shared = walk.iter().zip(run).filter(|(a, b)| a == b).count();
        assert_eq!(shared, 4, "the run shares {shared} frames with the walk");
        // And the two it does not share are the ones past the walk's columns.
        for (w, r) in walk.iter().zip(run) {
            if w != r {
                assert!(*r >= walk.len() as u8, "run frame {r} is not a run frame");
            }
        }
    }

    /// Nearly half a run's cycle is airborne, and that is the difference
    /// between a run and a walk played fast.
    #[test]
    fn a_run_spends_its_longest_frames_airborne() {
        let config = Anim::Run.config();
        let airborne: u32 = [2, 5].iter().map(|&i| config.millis[i] as u32).sum();
        assert!(
            airborne * 2 > config.duration() - airborne,
            "only {airborne}ms of {}ms is airborne",
            config.duration()
        );
    }

    /// A gait must never plant during its flight phase. The run's widest
    /// frames are the airborne ones, so choosing plants by leg spread puts
    /// footprints in mid-air.
    #[test]
    fn a_gait_never_plants_in_mid_air() {
        const RUN_FLIGHT: [usize; 2] = [2, 5];
        for &step in plant_steps(Anim::Run) {
            assert!(
                !RUN_FLIGHT.contains(&step),
                "the run plants on flight {step}"
            );
        }
        for anim in [Anim::Walk, Anim::Run, Anim::CombatMove] {
            assert_eq!(plant_steps(anim).len(), 2, "{anim:?}");
            for &step in plant_steps(anim) {
                assert!(step < anim.frames(), "{anim:?} plants past its cycle");
            }
        }
    }

    /// Only gaits advance on distance; anything else would have its timings
    /// silently ignored.
    #[test]
    fn only_a_gait_measures_itself_in_pixels() {
        for anim in Anim::ALL {
            let gait = matches!(anim, Anim::Walk | Anim::Run | Anim::CombatMove);
            assert_eq!(
                anim.cycle_pixels().is_some(),
                gait,
                "{anim:?} disagrees about being a gait"
            );
        }
    }

    /// A gait's speed is its stride over upstream's own timing, so the legs
    /// turn over at the rate the frames were drawn for. Anything else plays
    /// the artist's animation at the wrong rate.
    #[test]
    fn a_gait_moves_at_the_pace_its_frames_are_timed_for() {
        for anim in Anim::ALL {
            match (anim.cycle_pixels(), natural_speed(anim)) {
                (Some(cycle), Some(speed)) => {
                    let seconds = anim.config().duration() as f32 / 1000.0;
                    assert!((speed * seconds - cycle).abs() < 1e-3, "{anim:?}");
                    assert!(speed > 0.0, "{anim:?} does not move");
                }
                (None, None) => {}
                _ => panic!("{anim:?} disagrees about being a gait"),
            }
        }
    }

    /// Ordered as the gaits are: a shuffle is slower than a walk and a walk
    /// than a run. This falls out of the strides and the timings rather than
    /// being chosen, so it is worth checking that it does.
    #[test]
    fn the_gaits_come_out_in_the_right_order() {
        let shuffle = natural_speed(Anim::CombatMove).unwrap();
        let walk = natural_speed(Anim::Walk).unwrap();
        let run = natural_speed(Anim::Run).unwrap();
        assert!(shuffle < walk, "{shuffle} is not slower than {walk}");
        assert!(walk < run, "{walk} is not slower than {run}");
    }

    /// A run outreaches a walk, and a combat shuffle reaches less than either.
    #[test]
    fn a_shuffle_is_shorter_than_a_walk_and_a_walk_than_a_run() {
        const { assert!(COMBAT_STEP_PIXELS < WALK_STEP_PIXELS) };
        const { assert!(WALK_STEP_PIXELS < RUN_STEP_PIXELS) };
    }

    /// Everything armed is on a combat page, and nothing on page 1 is armed.
    /// The weapon layers only exist on the `pONE` pages, so drawing one over a
    /// page 1 frame would hang a sword in the air.
    #[test]
    fn only_combat_pages_are_armed() {
        for anim in Anim::ALL {
            assert_eq!(
                anim.is_armed(),
                !matches!(
                    anim.config().page,
                    PageRef::Fixed(Page::P1 | Page::P2 | Page::P3 | Page::P4)
                ),
                "{anim:?} disagrees about being armed"
            );
        }
        assert!(!Anim::Walk.is_armed());
        assert!(Anim::Slash1.is_armed());
    }

    /// Attacks share one rhythm, and it is not an even one: the wind-up and
    /// the follow-through hold while the swing itself is two quick frames.
    #[test]
    fn an_attack_winds_up_and_follows_through() {
        for anim in [Anim::Slash1, Anim::Slash2, Anim::Thrust, Anim::ShieldBash] {
            let ms = anim.config().millis;
            assert_eq!(ms.len(), 4, "{anim:?}");
            assert!(ms[0] > ms[1], "{anim:?} does not wind up");
            assert!(ms[3] > ms[2], "{anim:?} does not follow through");
            assert!(!anim.loops(), "{anim:?} loops");
        }
    }

    /// The combat page's top half is two four-frame cycles side by side, and
    /// between them they use every column of it. This is what catches the
    /// shuffle being read as two frames again: upstream's text says two, and
    /// the art and the timings both say four.
    #[test]
    fn the_combat_page_is_two_full_cycles() {
        let idle = Anim::CombatIdle.config();
        let shuffle = Anim::CombatMove.config();
        assert_eq!(idle.page, PageRef::Combat(2));
        assert_eq!(shuffle.page, PageRef::Combat(2));
        assert_eq!(idle.half, Half::Top);
        assert_eq!(shuffle.half, Half::Top);
        assert_eq!(idle.cols.len(), 4);
        assert_eq!(shuffle.cols.len(), 4);

        let mut used: Vec<u8> = idle.cols.iter().chain(shuffle.cols).copied().collect();
        used.sort_unstable();
        used.dedup();
        assert_eq!(
            used.len(),
            COLUMNS as usize,
            "the combat page's top half leaves columns undrawn: {used:?}"
        );
    }

    /// Stowing is the draw run backwards, which is upstream's own
    /// instruction. Same page, same half, same cells, opposite order -- so if
    /// the draw is ever retimed or recut, this fails rather than drifting.
    #[test]
    fn stowing_is_the_draw_backwards() {
        let draw = Anim::Draw.config();
        let sheathe = Anim::Sheathe.config();
        assert_eq!(draw.page, sheathe.page);
        assert_eq!(draw.half, sheathe.half);
        assert_eq!(draw.millis, sheathe.millis);
        assert!(!draw.loops && !sheathe.loops);

        let reversed: Vec<u8> = draw.cols.iter().rev().copied().collect();
        assert_eq!(sheathe.cols, reversed.as_slice());

        // And the point of doing it at all: a stow must not end on the frame
        // a draw ends on, because that is the one where the weapon is most
        // deployed and the next page has no weapon to draw.
        assert_ne!(
            sheathe.cols.last(),
            draw.cols.last(),
            "stowing ends where drawing ends"
        );
        assert_eq!(sheathe.cols.last(), draw.cols.first());
    }

    /// The two dashes are the same three-frame shape off the same ready
    /// frame, differing only in which way the character leaps.
    #[test]
    fn the_dashes_mirror_each_other() {
        let back = Anim::Retreat.config();
        let forward = Anim::Lunge.config();
        assert_eq!(back.page, forward.page);
        assert_eq!(back.half, forward.half);
        assert_eq!(back.cols[0], forward.cols[0], "different ready frame");
        assert_eq!(back.cols[2], forward.cols[2], "different return frame");
        assert_ne!(back.cols[1], forward.cols[1], "both leap the same way");
    }

    /// Standing still and blocking are held rather than played, so they loop
    /// on a single frame.
    #[test]
    fn the_held_poses_are_single_frames_that_loop() {
        for anim in [Anim::Stand, Anim::Block] {
            assert_eq!(anim.frames(), 1, "{anim:?}");
            assert!(anim.loops(), "{anim:?}");
        }
    }

    /// Every armed stance uses the same three-slot shape, which is what lets
    /// the shared combat animations name a slot instead of a page. If a pack
    /// ever breaks that pattern this is where it shows.
    #[test]
    fn every_armed_stance_fills_all_three_slots() {
        for stance in Stance::ALL {
            for slot in 1..=3 {
                let page = stance.page(slot);
                if stance == Stance::Unarmed {
                    assert!(page.is_none(), "unarmed has a slot {slot} page");
                } else {
                    assert!(page.is_some(), "{stance:?} has no slot {slot}");
                }
            }
            assert!(stance.page(4).is_none(), "{stance:?} has a fourth slot");
        }

        // And no two stances share a page, or drawing a bow would animate a
        // sword.
        let mut pages: Vec<Page> = Stance::ALL
            .iter()
            .filter(|s| **s != Stance::Unarmed)
            .flat_map(|s| (1..=3).filter_map(|slot| s.page(slot)))
            .collect();
        pages.sort_unstable();
        pages.dedup();
        assert_eq!(pages.len(), 9, "two stances share a page");
    }

    /// An unarmed character can play the unarmed animations and nothing else.
    /// This is what stops a bare hand parrying.
    #[test]
    fn a_bare_hand_can_only_play_the_unarmed_animations() {
        for anim in Anim::ALL {
            let page = anim.page(Stance::Unarmed);
            assert_eq!(
                page.is_some(),
                !anim.is_armed(),
                "{anim:?} disagrees about needing a weapon"
            );
        }
    }

    /// A class-specific attack belongs to one stance. A bow has no shield to
    /// bash with, and asking for one must answer nothing rather than draw a
    /// sword frame out of a bow page.
    #[test]
    fn a_class_attack_belongs_to_one_stance() {
        let cases = [
            (Anim::ShieldBash, Stance::Sword),
            (Anim::LooseHigh, Stance::Bow),
            (Anim::SpearThrust, Stance::Spear),
        ];
        for (anim, owner) in cases {
            for stance in Stance::ALL {
                assert_eq!(
                    anim.page(stance).is_some(),
                    stance == owner,
                    "{anim:?} in {stance:?}"
                );
            }
        }
    }

    /// The shared combat animations play in every armed stance, on that
    /// stance's own pages. This is the property the whole slot model exists
    /// for.
    #[test]
    fn the_shared_combat_animations_play_in_every_stance() {
        for anim in [
            Anim::Draw,
            Anim::Sheathe,
            Anim::Parry,
            Anim::Evade,
            Anim::Hurt,
            Anim::Knockdown,
            Anim::CombatIdle,
            Anim::CombatMove,
            Anim::Retreat,
            Anim::Lunge,
        ] {
            let mut seen = Vec::new();
            for stance in [Stance::Sword, Stance::Bow, Stance::Spear] {
                let page = anim.page(stance).unwrap_or_else(|| {
                    panic!("{anim:?} cannot be played with a {stance:?}");
                });
                seen.push(page);
            }
            seen.dedup();
            assert_eq!(seen.len(), 3, "{anim:?} draws the same page in two stances");
        }
    }

    /// Working the ground is four quarters of one page, and between them they
    /// use every column of it.
    #[test]
    fn the_farming_page_is_four_quarters() {
        let work = [Anim::Hoe, Anim::Sow, Anim::Water, Anim::Uproot];
        for anim in work {
            assert_eq!(anim.config().page, PageRef::Fixed(Page::P2));
            assert_eq!(anim.frames(), 4, "{anim:?}");
            assert!(!anim.is_armed(), "{anim:?} should not need a weapon");
        }
        for half in [Half::Top, Half::Bottom] {
            let mut cols: Vec<u8> = work
                .iter()
                .filter(|a| a.config().half == half)
                .flat_map(|a| a.config().cols.iter().copied())
                .collect();
            cols.sort_unstable();
            cols.dedup();
            assert_eq!(
                cols.len(),
                COLUMNS as usize,
                "{half:?} leaves columns unused"
            );
        }
    }

    /// Stowed gear is drawn on a page the ordinary movement lives on, since
    /// the whole point of it is to be visible while walking about.
    #[test]
    fn stowed_gear_is_drawn_on_a_movement_page() {
        for stance in Stance::ALL {
            let Some(page) = stance.stowed_page() else {
                continue;
            };
            for anim in [Anim::Walk, Anim::Run, Anim::Stand] {
                assert_eq!(
                    anim.config().page,
                    PageRef::Fixed(page),
                    "{stance:?} stows on {page:?}, which has no {anim:?}"
                );
            }
            // And never on a combat page, where the weapon is in hand.
            assert!(
                (1..=3).all(|slot| stance.page(slot) != Some(page)),
                "{stance:?} stows its gear on one of its own combat pages"
            );
        }
        // Nothing to stow with empty hands.
        assert!(Stance::Unarmed.stowed_page().is_none());
    }

    /// A page tag has to match what the filenames actually say, since that is
    /// how a sheet is found on disk.
    #[test]
    fn page_tags_match_the_filenames() {
        assert_eq!(Page::P1.tag(), "p1");
        assert_eq!(Page::POne1.tag(), "pONE1");
        assert_eq!(Page::PBow3.tag(), "pBOW3");
        assert_eq!(Page::PPol1.tag(), "pPOL1");
        assert_eq!(Page::P1B.tag(), "p1B");
        assert_eq!(Page::P1C.tag(), "p1C");
        assert_eq!(Page::ALL.len(), 15);

        // Tags have to be distinct, since a tag is how a sheet is found on
        // disk and two pages sharing one would silently load the wrong art.
        let mut tags: Vec<&str> = Page::ALL.iter().map(|p| p.tag()).collect();
        tags.sort_unstable();
        tags.dedup();
        assert_eq!(tags.len(), Page::ALL.len(), "two pages share a tag");
    }
}
