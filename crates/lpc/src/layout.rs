//! The LPC frame layout, ported from the generator's `sources/state/constants.ts`.
//!
//! This table is the one piece of LPC that cannot be inferred from the art. A
//! sheet is a grid of 64px frames, but which row an animation starts on, how
//! many directional rows it has, and which frames it plays in which order are
//! all external facts. Guessing any of them produces output that looks almost
//! right, which is the worst kind of wrong: `walk` played as `0..8` instead of
//! `1..8` hitches once per cycle, and reads as a physics bug rather than an
//! indexing one.
//!
//! Four things here are not what a reader would assume:
//!
//! * `walk` starts at frame 1. Frame 0 is the standing pose.
//! * `Hurt` and `Climb` have a single row. They are not drawn per-facing, so
//!   indexing them by direction reads off the end of the sheet.
//! * `Watering` shares a source row with `Thrust`, and `OneHandSlash` with
//!   `OneHandBackslash`. The row does not identify the animation; the cycle
//!   does.
//! * A cycle is a playback list, not a range. `Sit` holds each of three frames
//!   for five ticks, which is why it is written out rather than counted.

use serde::{Deserialize, Serialize};

/// Edge of one animation frame, in pixels. Every LPC sheet is a grid of these.
pub const FRAME_SIZE: u32 = 64;

/// The four facings, in the row order the sheets are drawn in.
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

impl Facing {
    pub const ALL: [Facing; 4] = [Facing::North, Facing::West, Facing::South, Facing::East];

    /// The row this facing occupies within an animation's block of rows.
    pub fn row(self) -> u32 {
        self as u32
    }
}

/// An animation a character can play.
///
/// Seventeen of them, over fifteen source files: [`Anim::Watering`] is drawn
/// into the thrust sheet, and the two one-handed slashes share the backslash
/// sheet. [`Anim::file_stem`] is what resolves that.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Anim {
    Spellcast,
    Thrust,
    Walk,
    Slash,
    Shoot,
    Hurt,
    Watering,
    Idle,
    Jump,
    Run,
    Sit,
    Emote,
    Climb,
    Combat,
    OneHandSlash,
    OneHandBackslash,
    OneHandHalfslash,
}

/// Where an animation lives on a sheet and how it plays.
#[derive(Debug, Clone, Copy)]
pub struct AnimConfig {
    /// First row of the animation on a full universal sheet.
    pub row: u32,
    /// Directional rows: 4 for most, 1 for the animations drawn head-on only.
    pub rows: u32,
    /// Frame indices in playback order. Not necessarily contiguous or unique.
    pub cycle: &'static [u8],
}

impl AnimConfig {
    /// Columns the animation occupies, which is one past its highest frame.
    pub fn frames(&self) -> u32 {
        self.cycle.iter().copied().max().map_or(0, |f| f as u32 + 1)
    }
}

impl Anim {
    pub const ALL: [Anim; 17] = [
        Anim::Spellcast,
        Anim::Thrust,
        Anim::Walk,
        Anim::Slash,
        Anim::Shoot,
        Anim::Hurt,
        Anim::Watering,
        Anim::Idle,
        Anim::Jump,
        Anim::Run,
        Anim::Sit,
        Anim::Emote,
        Anim::Climb,
        Anim::Combat,
        Anim::OneHandSlash,
        Anim::OneHandBackslash,
        Anim::OneHandHalfslash,
    ];

    /// The name the sheet definitions use in their `animations` array.
    pub fn key(self) -> &'static str {
        match self {
            Anim::Spellcast => "spellcast",
            Anim::Thrust => "thrust",
            Anim::Walk => "walk",
            Anim::Slash => "slash",
            Anim::Shoot => "shoot",
            Anim::Hurt => "hurt",
            Anim::Watering => "watering",
            Anim::Idle => "idle",
            Anim::Jump => "jump",
            Anim::Run => "run",
            Anim::Sit => "sit",
            Anim::Emote => "emote",
            Anim::Climb => "climb",
            Anim::Combat => "combat",
            Anim::OneHandSlash => "1h_slash",
            Anim::OneHandBackslash => "1h_backslash",
            Anim::OneHandHalfslash => "1h_halfslash",
        }
    }

    pub fn from_key(key: &str) -> Option<Anim> {
        Anim::ALL.into_iter().find(|a| a.key() == key)
    }

    /// The basename of the per-animation source file this animation is drawn
    /// in, without extension. Several animations share one file.
    pub fn file_stem(self) -> &'static str {
        match self {
            Anim::Spellcast => "spellcast",
            // Watering is drawn into the thrust sheet and selected by cycle.
            Anim::Thrust | Anim::Watering => "thrust",
            Anim::Walk => "walk",
            Anim::Slash => "slash",
            Anim::Shoot => "shoot",
            Anim::Hurt => "hurt",
            Anim::Idle => "idle",
            Anim::Jump => "jump",
            Anim::Run => "run",
            Anim::Sit => "sit",
            Anim::Emote => "emote",
            Anim::Climb => "climb",
            Anim::Combat => "combat_idle",
            Anim::OneHandSlash | Anim::OneHandBackslash => "backslash",
            Anim::OneHandHalfslash => "halfslash",
        }
    }

    pub fn config(self) -> AnimConfig {
        match self {
            Anim::Spellcast => AnimConfig {
                row: 0,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5, 6],
            },
            Anim::Thrust => AnimConfig {
                row: 4,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5, 6, 7],
            },
            // Frame 0 is the standing pose, so the walk cycle begins at 1.
            Anim::Walk => AnimConfig {
                row: 8,
                rows: 4,
                cycle: &[1, 2, 3, 4, 5, 6, 7, 8],
            },
            Anim::Slash => AnimConfig {
                row: 12,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5],
            },
            Anim::Shoot => AnimConfig {
                row: 16,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
            },
            // Drawn head-on only: one row, and no facing to index by.
            Anim::Hurt => AnimConfig {
                row: 20,
                rows: 1,
                cycle: &[0, 1, 2, 3, 4, 5],
            },
            Anim::Climb => AnimConfig {
                row: 21,
                rows: 1,
                cycle: &[0, 1, 2, 3, 4, 5],
            },
            Anim::Idle => AnimConfig {
                row: 22,
                rows: 4,
                cycle: &[0, 0, 1],
            },
            Anim::Jump => AnimConfig {
                row: 26,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 1],
            },
            Anim::Sit => AnimConfig {
                row: 30,
                rows: 4,
                cycle: &[0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2],
            },
            Anim::Emote => AnimConfig {
                row: 34,
                rows: 4,
                cycle: &[0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2],
            },
            Anim::Run => AnimConfig {
                row: 38,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5, 6, 7],
            },
            Anim::Watering => AnimConfig {
                row: 4,
                rows: 4,
                cycle: &[0, 1, 4, 4, 4, 4, 5],
            },
            Anim::Combat => AnimConfig {
                row: 42,
                rows: 4,
                cycle: &[0, 0, 1],
            },
            Anim::OneHandSlash => AnimConfig {
                row: 46,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5, 6],
            },
            Anim::OneHandBackslash => AnimConfig {
                row: 46,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12],
            },
            Anim::OneHandHalfslash => AnimConfig {
                row: 50,
                rows: 4,
                cycle: &[0, 1, 2, 3, 4, 5],
            },
        }
    }
}

/// Every basename that names an animation rather than a colour variant.
///
/// The ingest needs this to tell the two directory shapes apart: a folder of
/// `walk.png`, `hurt.png`, ... is one asset's animations, while a folder of
/// `red.png`, `longsword.png`, ... is one animation's variants. Nothing in the
/// source data marks which is which, so the stem set is the discriminator.
pub const ANIM_FILE_STEMS: [&str; 15] = [
    "spellcast",
    "thrust",
    "walk",
    "slash",
    "shoot",
    "hurt",
    "climb",
    "idle",
    "jump",
    "sit",
    "emote",
    "run",
    "combat_idle",
    "backslash",
    "halfslash",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_anim_maps_to_a_real_file_stem() {
        for anim in Anim::ALL {
            assert!(
                ANIM_FILE_STEMS.contains(&anim.file_stem()),
                "{:?} names a file stem that does not exist on disk",
                anim
            );
        }
    }

    #[test]
    fn keys_round_trip() {
        for anim in Anim::ALL {
            assert_eq!(Anim::from_key(anim.key()), Some(anim));
        }
    }

    /// The shared-file cases are the ones a refactor is most likely to
    /// "clean up" into being distinct, which would silently break them.
    #[test]
    fn shared_sheets_stay_shared() {
        assert_eq!(Anim::Watering.file_stem(), Anim::Thrust.file_stem());
        assert_eq!(
            Anim::OneHandSlash.file_stem(),
            Anim::OneHandBackslash.file_stem()
        );
        assert_ne!(Anim::Watering.config().cycle, Anim::Thrust.config().cycle);
    }

    #[test]
    fn head_on_animations_have_one_row() {
        assert_eq!(Anim::Hurt.config().rows, 1);
        assert_eq!(Anim::Climb.config().rows, 1);
        for anim in Anim::ALL {
            let rows = anim.config().rows;
            assert!(rows == 1 || rows == 4, "{anim:?} has {rows} rows");
        }
    }

    #[test]
    fn walk_skips_the_standing_frame() {
        assert_eq!(Anim::Walk.config().cycle[0], 1);
        assert_eq!(Anim::Walk.config().frames(), 9);
    }

    #[test]
    fn shoot_is_the_widest_animation() {
        assert_eq!(Anim::Shoot.config().frames(), 13);
    }
}
