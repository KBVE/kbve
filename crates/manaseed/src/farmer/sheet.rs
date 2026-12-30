//! Reading a sheet's filename.
//!
//! Mana Seed has no manifest file. The filename *is* the manifest: upstream
//! documents a strict convention and every sheet obeys it, so a directory of
//! pngs describes itself completely. Compare `lpc`, which needs an ingest to
//! walk thousands of json definitions before anything can be drawn.
//!
//! ```text
//! fbas_14head_headscarf_00b_e
//! |    |      |         |   |
//! |    |      |         |   +-- replaces hair
//! |    |      |         +------ version 00, palette shape b
//! |    |      +---------------- name
//! |    +----------------------- layer 14, headwear
//! +---------------------------- the farmer base
//! ```

use serde::{Deserialize, Serialize};

/// The prefix every farmer base sheet carries.
pub const BASE: &str = "fbas";

/// How many layers the system stacks.
pub const LAYERS: usize = 16;

/// The slots, bottom to top, exactly as upstream numbers them.
///
/// The order is the draw order, and the number in the filename is the index
/// into this: `04lwr1` is `SLOTS[4]`. Three of them -- `lwr1`, `lwr2`, `lwr3`
/// -- are alternatives rather than a stack: pants, overalls and skirts all
/// dress the same part of the character, and wearing two at once is upstream's
/// own example of what not to do.
pub const SLOTS: [&str; LAYERS] = [
    "undr", "body", "sock", "fot1", "lwr1", "shrt", "lwr2", "fot2", "lwr3", "hand", "outr", "neck",
    "face", "hair", "head", "over",
];

/// How a sheet's colours are arranged, from the letter after the version.
///
/// Every ramp ends on the same `#181818` outline, which is shared rather than
/// swappable -- recolouring replaces the stops before it. A sheet with no
/// letter carries no swappable ramp at all; the body is the one that matters,
/// and its skin is recoloured from the separate skin ramps instead.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ramps {
    /// `a`: one three-colour ramp.
    Three,
    /// `b`: one four-colour ramp.
    Four,
    /// `c`: two three-colour ramps.
    ThreeThree,
    /// `d`: one four-colour ramp and one three-colour ramp.
    FourThree,
}

impl Ramps {
    /// The letter upstream writes for this arrangement.
    pub fn code(self) -> char {
        match self {
            Ramps::Three => 'a',
            Ramps::Four => 'b',
            Ramps::ThreeThree => 'c',
            Ramps::FourThree => 'd',
        }
    }

    fn parse(code: char) -> Option<Self> {
        match code {
            'a' => Some(Ramps::Three),
            'b' => Some(Ramps::Four),
            'c' => Some(Ramps::ThreeThree),
            'd' => Some(Ramps::FourThree),
            _ => None,
        }
    }

    /// How many stops each of this sheet's ramps has, not counting the shared
    /// outline every one of them ends on.
    pub fn stops(self) -> &'static [usize] {
        match self {
            Ramps::Three => &[3],
            Ramps::Four => &[4],
            Ramps::ThreeThree => &[3, 3],
            Ramps::FourThree => &[4, 3],
        }
    }
}

/// Everything a sheet's filename says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetName {
    /// Index into [`SLOTS`], which is also the draw order.
    pub layer: usize,
    pub name: String,
    pub version: u8,
    /// `None` where the sheet ships no swappable ramp.
    pub ramps: Option<Ramps>,
    /// Upstream's `_e`: a hat that cannot coexist with a hairstyle, so the
    /// hair layer comes off when it goes on.
    pub replaces_hair: bool,
}

impl SheetName {
    /// Reads a sheet's stem, with no extension and no directory.
    ///
    /// Returns `None` rather than guessing: a stem this does not recognise is
    /// a sheet the game does not know how to place, and drawing it at the
    /// wrong layer would be worse than not drawing it.
    pub fn parse(stem: &str) -> Option<Self> {
        let mut parts = stem.split('_');
        if parts.next()? != BASE {
            return None;
        }

        // The layer is written `04lwr1`, digits then slot. The sample is not
        // quite consistent about it -- the body ships as `1body`, with the
        // leading zero dropped -- so the digits are taken as however many
        // there are rather than as a fixed two.
        let slot = parts.next()?;
        let split = slot.find(|c: char| !c.is_ascii_digit())?;
        let (digits, tag) = slot.split_at(split);
        let layer: usize = digits.parse().ok()?;
        if layer >= LAYERS || SLOTS[layer] != tag {
            return None;
        }

        let name = parts.next()?.to_string();
        if name.is_empty() {
            return None;
        }

        // Version and palette: two digits, then optionally the ramp letter.
        let version_part = parts.next()?;
        let (version, ramps) = match version_part.len() {
            2 => (version_part.parse().ok()?, None),
            3 => {
                let (digits, letter) = version_part.split_at(2);
                let code = letter.chars().next()?;
                (digits.parse().ok()?, Some(Ramps::parse(code)?))
            }
            _ => return None,
        };

        let replaces_hair = match parts.next() {
            None => false,
            Some("e") => true,
            // An ID 5 that is not `_e` is a convention this predates. Refuse
            // it rather than ignore it: the alternative is silently dropping
            // whatever meaning upstream added.
            Some(_) => return None,
        };
        if parts.next().is_some() {
            return None;
        }

        Some(SheetName {
            layer,
            name,
            version,
            ramps,
            replaces_hair,
        })
    }

    /// The slot tag, as upstream writes it.
    pub fn slot(&self) -> &'static str {
        SLOTS[self.layer]
    }

    /// Whether this sheet is the body itself rather than something worn.
    pub fn is_body(&self) -> bool {
        self.slot() == "body"
    }

    /// Whether wearing this would double up on another.
    ///
    /// The three lower-body slots dress the same part of the character even
    /// though they draw at different heights in the stack, so they exclude
    /// each other. Everything else is independent.
    pub fn conflicts_with(&self, other: &SheetName) -> bool {
        const LOWER: [&str; 3] = ["lwr1", "lwr2", "lwr3"];
        if self.layer == other.layer {
            return true;
        }
        LOWER.contains(&self.slot()) && LOWER.contains(&other.slot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_convention_upstream_documents() {
        let it = SheetName::parse("fbas_14head_headscarf_00b_e").expect("documented example");
        assert_eq!(it.layer, 14);
        assert_eq!(it.slot(), "head");
        assert_eq!(it.name, "headscarf");
        assert_eq!(it.version, 0);
        assert_eq!(it.ramps, Some(Ramps::Four));
        assert!(it.replaces_hair);
    }

    /// Every sheet the free sample ships has to parse. These are the actual
    /// filenames, so this is what says the parser meets the art rather than
    /// the readme.
    #[test]
    fn reads_every_sheet_in_the_sample() {
        let sample = [
            ("fbas_1body_human_00", 1, None),
            ("fbas_03fot1_shoes_00a", 3, Some(Ramps::Three)),
            ("fbas_04lwr1_longpants_00a", 4, Some(Ramps::Three)),
            ("fbas_05shrt_shortshirt_00a", 5, Some(Ramps::Three)),
            ("fbas_05shrt_shortshirtboobs_00a", 5, Some(Ramps::Three)),
            ("fbas_13hair_bob1_00a", 13, Some(Ramps::Three)),
            ("fbas_13hair_dapper_00a", 13, Some(Ramps::Three)),
            ("fbas_14head_cowboyhat_00d", 14, Some(Ramps::FourThree)),
        ];
        for (stem, layer, ramps) in sample {
            let it = SheetName::parse(stem).unwrap_or_else(|| panic!("{stem} did not parse"));
            assert_eq!(it.layer, layer, "{stem}");
            assert_eq!(it.ramps, ramps, "{stem}");
            assert!(!it.replaces_hair, "{stem}");
        }
    }

    /// The body drops its leading zero. Reading the digits as a fixed pair
    /// would lose the one sheet nothing else can be drawn without.
    #[test]
    fn the_body_may_drop_its_leading_zero() {
        let it = SheetName::parse("fbas_1body_human_00").expect("the sample's body");
        assert!(it.is_body());
        assert_eq!(it.layer, 1);
        assert_eq!(it.ramps, None);
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        for stem in [
            // Not a farmer base sheet.
            "fchr_14head_hat_00a",
            // Digits and slot disagree.
            "fbas_13head_hat_00a",
            // No such slot.
            "fbas_14wing_hat_00a",
            // Layer past the end of the stack.
            "fbas_16over_thing_00a",
            // No such ramp letter.
            "fbas_14head_hat_00z",
            // An ID 5 that is not the one upstream documents.
            "fbas_14head_hat_00a_q",
            // Truncated.
            "fbas_14head_hat",
            "fbas",
        ] {
            assert!(SheetName::parse(stem).is_none(), "{stem} should not parse");
        }
    }

    /// The slot table is the draw order, so a duplicate or a gap in it would
    /// put two garments at the same height.
    #[test]
    fn the_stack_has_sixteen_distinct_slots() {
        let mut seen = SLOTS;
        seen.sort_unstable();
        seen.windows(2)
            .for_each(|w| assert_ne!(w[0], w[1], "duplicate slot {}", w[0]));
        assert_eq!(SLOTS.len(), LAYERS);
    }

    /// Pants, overalls and skirts dress the same part of the character even
    /// though they draw at different heights.
    #[test]
    fn the_lower_body_slots_exclude_each_other() {
        let pants = SheetName::parse("fbas_04lwr1_longpants_00a").unwrap();
        let overalls = SheetName::parse("fbas_06lwr2_overalls_00a").unwrap();
        let skirt = SheetName::parse("fbas_08lwr3_dress_00a").unwrap();
        let shirt = SheetName::parse("fbas_05shrt_shortshirt_00a").unwrap();

        assert!(pants.conflicts_with(&overalls));
        assert!(overalls.conflicts_with(&skirt));
        assert!(skirt.conflicts_with(&pants));
        assert!(!pants.conflicts_with(&shirt));
        assert!(shirt.conflicts_with(&shirt));
    }

    /// The letter says how many stops there are to replace, and every ramp
    /// ends on the shared outline that is not one of them.
    #[test]
    fn a_ramp_letter_counts_its_stops() {
        assert_eq!(Ramps::Three.stops(), &[3]);
        assert_eq!(Ramps::FourThree.stops(), &[4, 3]);
        for r in [
            Ramps::Three,
            Ramps::Four,
            Ramps::ThreeThree,
            Ramps::FourThree,
        ] {
            assert_eq!(Ramps::parse(r.code()), Some(r));
        }
    }
}
