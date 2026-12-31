//! The tones a relic is painted in, one ramp per gem a relic is scribed from
//! (`relic.ramp_ref` in `docs/itemdb`).
//!
//! Three tones and an ink. The ink is the outline, and it is a hue-tinted
//! near-black rather than one shared black: the game's art lets its shadows
//! go cool (the bark ramp in the game README ends on a blue-grey), and a
//! neutral black ring reads as a sticker against the bag's cells
//! (`ui::theme::CELL`, #292B33). Every ink is still darker than that cell, so
//! the outline separates the sprite from the slot it sits in.
//!
//! Tones sit wide apart for the same reason the bark's do: at sixteen pixels
//! tones a few steps apart turn to mud.

/// Light, mid, dark, ink.
pub type Ramp = [[u8; 3]; 4];

pub const LIGHT: usize = 0;
pub const MID: usize = 1;
pub const DARK: usize = 2;
pub const INK: usize = 3;

pub const RAMPS: &[(&str, Ramp)] = &[
    // Mid is `ui::theme::DANGER` (#CC3D33), the game's own red. The light
    // leans orange, the way the ruby row describes a lit face; the dark and
    // ink lean to plum rather than brown, going cool.
    (
        "ruby",
        [
            [0xF2, 0x7D, 0x5E],
            [0xCC, 0x3D, 0x33],
            [0x86, 0x20, 0x34],
            [0x33, 0x14, 0x26],
        ],
    ),
    // Mid is `ui::theme::OURS` (#4D94E0), the blue the game already marks
    // its own side with. Light is the crystal ore tint pushed toward white.
    (
        "sapphire",
        [
            [0xA2, 0xD4, 0xF6],
            [0x4D, 0x94, 0xE0],
            [0x2B, 0x50, 0x9A],
            [0x16, 0x1E, 0x42],
        ],
    ),
    // Mid is the mossy rock tint in `scenery::stone::LOOKS` (#BDEBAD)
    // deepened to a gem's saturation; the shade turns toward teal.
    (
        "emerald",
        [
            [0x96, 0xE0, 0x8C],
            [0x3C, 0xA8, 0x5C],
            [0x1F, 0x6E, 0x52],
            [0x10, 0x2E, 0x2C],
        ],
    ),
    // Light is the crystal ore tint in `scenery::stone::LOOKS` (#C7E6FF)
    // lifted to near white; the dark is a slate, and the ink is
    // `ui::theme::PLATE_EDGE` (#3E374A) taken darker, so a colourless stone
    // still has a cool edge rather than a grey one.
    (
        "diamond",
        [
            [0xF2, 0xFA, 0xFF],
            [0xB4, 0xD6, 0xF0],
            [0x6C, 0x8C, 0xB8],
            [0x24, 0x22, 0x3A],
        ],
    ),
];

pub fn named(name: &str) -> Option<&'static Ramp> {
    RAMPS.iter().find(|(n, _)| *n == name).map(|(_, r)| r)
}
