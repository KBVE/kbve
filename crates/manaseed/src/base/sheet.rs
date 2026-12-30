//! Reading a Character Base sheet's filename, and knowing where it draws.
//!
//! As with the Farmer base there is no manifest: the filename is the whole of
//! it. The convention is upstream's, from `guides/using this base.txt`.
//!
//! ```text
//! char_a_p1_1out_pfpn_v01
//! |    | |  |    |    |
//! |    | |  |    |    +-- variant, which here means palette
//! |    | |  |    +------- peasant farmer pants
//! |    | |  +------------ layer 1, the outfit
//! |    | +--------------- page 1
//! |    +----------------- character type A, the only one so far
//! +---------------------- a character sheet
//! ```
//!
//! The page matters in a way the Farmer base has no equivalent for: a garment
//! exists once per page, and dressing a character means taking the same
//! garment off whichever page the current animation lives on.

use super::layout::{Anim, COLUMNS, Facing, Page};

/// The prefix every character sheet carries.
pub const PREFIX: &str = "char";

/// The only character type there is.
pub const TYPE: &str = "a";

/// How many layers the system stacks.
pub const LAYERS: usize = 11;

/// The layers, bottom to top, as upstream draws them.
///
/// In order: whatever falls behind the whole figure; the body; the outfit,
/// which here is one piece rather than a separable top and bottom; cloaks and
/// mantles; face items; hair; hats; the primary hand, holding a weapon or a
/// tool; the off hand, holding a shield or a second weapon; and a top layer
/// upstream reserves for special uses. Between the body and the outfit sits
/// what is worn on the hands.
///
/// The hands layer is this game's, not upstream's. Mana Seed draws hands as
/// part of the body and gives nothing to put on them, so `1hnd` is a rail
/// added here and filled by `apps/rareicon/game/tools/hands.py`, which works
/// out where the hands are from the art and bakes a sheet on that rail.
///
/// It sits directly over the body and *under* every garment, which is the
/// opposite of where a gauntlet belongs on a real arm and is the right answer
/// here anyway. The sheet is baked by subtracting the outfits from the body,
/// so where its idea of the hand ends depends on which outfits were consulted
/// rather than on which one is worn -- put it on top and the join between
/// steel and sleeve lands in a different place on every frame of a walk, and
/// the hand appears to flicker between the two. Underneath, the worn garment
/// always wins that join, the steel shows exactly where the garment leaves
/// skin, and the sheet is free to overshoot into cloth that covers it.
///
/// Written on one line because rustfmt packs short array literals and will
/// reflow a per-entry comment onto the wrong entry.
#[rustfmt::skip]
pub const SLOTS: [&str; LAYERS] = [
    "bot", "bas", "hnd", "out", "clo", "fac", "har", "hat", "tla", "tlb", "top",
];

/// The digit upstream writes each layer with.
///
/// Not the index, and that is the whole reason this table exists. A cloak
/// draws in two places -- `2clo` in front of the body and `0bot` behind the
/// entire figure -- and upstream gave the second one the same digit as the
/// body, `0`. So the filename's digit does not identify a layer on its own.
///
/// The hands rail shares `1` with the outfits for the same reason from the
/// other end: it is a rail this game added between two of upstream's, and the
/// digits have to keep running in draw order for a sheet to sort by its own
/// name.
///
/// Written on one line for the same reason as [`SLOTS`], and read alongside
/// it: position for position.
#[rustfmt::skip]
const DIGITS: [u8; LAYERS] = [
    0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8,
];

/// The layers by name, so nothing has to spell a draw-order index.
pub const BOT: usize = 0;
pub const BAS: usize = 1;
/// What is worn on the hands, which is this game's layer rather than
/// upstream's. See [`SLOTS`].
pub const HND: usize = 2;
pub const OUT: usize = 3;
pub const CLO: usize = 4;
pub const FAC: usize = 5;
pub const HAR: usize = 6;
pub const HAT: usize = 7;
/// The primary hand.
pub const TLA: usize = 8;
/// The off hand.
pub const TLB: usize = 9;
pub const TOP: usize = 10;

/// Everything a sheet's filename says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetName {
    pub page: Page,
    /// Index into [`SLOTS`], which is also the draw order.
    pub layer: usize,
    /// The four-character item code: `humn`, `pfpn`, `sw01`, `sh01`.
    pub item: String,
    pub variant: u8,
}

impl SheetName {
    /// Reads a sheet's stem, with no extension and no directory.
    pub fn parse(stem: &str) -> Option<Self> {
        let mut parts = stem.split('_');
        if parts.next()? != PREFIX || parts.next()? != TYPE {
            return None;
        }

        let page_tag = parts.next()?;
        let page = Page::ALL.into_iter().find(|p| p.tag() == page_tag)?;

        // The layer is one digit then a three-character tag, always four
        // characters -- unlike the Farmer base, which drops a leading zero on
        // the body and has to be parsed loosely.
        //
        // Both halves are checked against the tables rather than the digit
        // being used as an index, because `0bas` and `0bot` share a digit.
        let slot = parts.next()?;
        if slot.len() != 4 {
            return None;
        }
        let (digit, tag) = slot.split_at(1);
        let digit: u8 = digit.parse().ok()?;
        let layer = (0..LAYERS).find(|&i| DIGITS[i] == digit && SLOTS[i] == tag)?;

        let item = parts.next()?.to_string();
        if item.len() != 4 {
            return None;
        }

        let variant_part = parts.next()?;
        let digits = variant_part.strip_prefix('v')?;
        let variant: u8 = digits.parse().ok()?;

        if parts.next().is_some() {
            return None;
        }

        Some(SheetName {
            page,
            layer,
            item,
            variant,
        })
    }

    /// The stem this sheet would be written as.
    ///
    /// The round trip is what lets a garment be followed from one page to
    /// another: the same layer, item and variant, a different page.
    pub fn stem(&self) -> String {
        format!(
            "{PREFIX}_{TYPE}_{}_{}{}_{}_v{:02}",
            self.page.tag(),
            DIGITS[self.layer],
            SLOTS[self.layer],
            self.item,
            self.variant
        )
    }

    /// The same garment on another page.
    pub fn on_page(&self, page: Page) -> Self {
        Self {
            page,
            ..self.clone()
        }
    }

    /// The slot tag, as upstream writes it.
    pub fn slot(&self) -> &'static str {
        SLOTS[self.layer]
    }

    /// The directory this sheet sits in, which upstream names for the layer:
    /// the digit and the tag, as they appear in the filename.
    pub fn slot_dir(&self) -> String {
        format!("{}{}", DIGITS[self.layer], SLOTS[self.layer])
    }

    pub fn is_body(&self) -> bool {
        self.layer == BAS
    }

    /// Whether this is held rather than worn, and so has to sort in front of
    /// or behind the character rather than always above it.
    pub fn is_equipment(&self) -> bool {
        matches!(self.slot(), "tla" | "tlb")
    }
}

/// Which pages an item is actually drawn on.
///
/// This is the one place Mana Seed's coverage is *not* uniform, and the
/// distinction matters. Within a page every sheet occupies the same cells, so
/// no animation can leave a character half-dressed -- that is the property
/// that makes this system worth using. Across pages it is different: upstream
/// sells the movement base and each weapon class apart, and an outfit drawn
/// for one is not automatically drawn for another.
///
/// Measured from the vendored art rather than assumed, because the shape of it
/// is not guessable: the two non-human bodies exist on the movement page and
/// nowhere else, so a goblin cannot fight; the twin-blade sword exists on the
/// sword pages but not the movement one, so it cannot be carried at a walk;
/// and the outfits that came with the free demo cover the movement and sword
/// pages only.
///
/// An empty answer means the item was not recognised, which is treated the
/// same as "drawn nowhere" -- better a missing garment than a request for a
/// file that is not there.
pub fn pages_for(item: &str) -> &'static [Page] {
    use Page::*;
    const ALL: [Page; 15] = Page::ALL;
    /// Everything that is not a weapon class: the three movement pages and
    /// the three working ones. What a general-purpose garment covers.
    const ORDINARY: [Page; 6] = [P1, P1B, P1C, P2, P3, P4];
    /// The movement page and the three sword pages: what a one-handed weapon
    /// reaches, since the sword pack draws it stowed for the walk as well.
    const MOVE_AND_SWORD: [Page; 4] = [P1, POne1, POne2, POne3];
    const SWORD: [Page; 3] = [POne1, POne2, POne3];
    const BOW: [Page; 3] = [PBow1, PBow2, PBow3];
    /// A polearm, plus the carrying page that lets it be walked with.
    const SPEAR: [Page; 4] = [P1B, PPol1, PPol2, PPol3];
    /// The three movement pages, which is as far as the non-human bodies go.
    const MOVEMENT: [Page; 3] = [P1, P1B, P1C];

    match item {
        // Drawn everywhere: the human body, the underclothes, and the two
        // hairstyles and two outfits whose combat add-ons were bought.
        "humn" | "boxr" | "undi" | "bob1" | "dap1" => &ALL,
        "pfpn" | "pfht" | "fstr" | "pnty" => &ALL,
        // Ours, and everywhere by construction: the baker walks every page
        // it finds and writes a sheet for each one, in each metal.
        "gaun" | "gbrz" | "glth" | "gwiz" => &ALL,
        // Upstream's non-human bodies, to match the goblin and demon add-ons.
        // Movement only, so they cannot be taken into combat.
        "demn" | "gbln" => &MOVEMENT,
        // Outfits, hats, faces, cloaks and hair with no combat add-on: fully
        // dressed for walking and for every kind of work, and undressed the
        // moment a weapon comes out.
        "alch" | "angl" | "bksm" | "pfdr" => &ORDINARY,
        "band" | "hddn" | "hdpl" | "pfbn" | "rnht" => &ORDINARY,
        "gogl" | "lnpl" | "mnpl" => &ORDINARY,
        "bob2" | "flat" | "fro1" | "pon1" | "spk2" => &ORDINARY,
        // One-handed weapons and shields, which the sword pack also draws for
        // the movement page as "optional files" -- stowed on the back rather
        // than in hand.
        "sw01" | "ax01" | "mc01" | "sh01" | "sh02" | "sh03" => &MOVE_AND_SWORD,
        // The twin-blade is a later add-on and was not drawn for the movement
        // page, so a character carrying one cannot walk with it out.
        "sw02" => &SWORD,
        "bo01" | "bo02" | "bo03" | "qv01" => &BOW,
        "sp01" | "sp02" | "hb01" => &SPEAR,
        // Tools, each drawn only for the work it does -- and the two long
        // ones also for the page that carries them about.
        "roda" => &[P3],
        "bnet" | "mine" => &[P2],
        "farm" => &[P1B, P2, P4],
        "wood" => &[P1C, P2, P4],
        "smth" => &[P4],
        _ => &[],
    }
}

/// Which layers of the paper doll an item occupies.
///
/// One each, with a single exception: the lined cloak draws twice, as `2clo`
/// over the body and `0bot` behind the whole figure, which is what the tenth
/// slot in [`SLOTS`] exists for.
///
/// Measured off the vendored art, like [`pages_for`] and [`variants`]. An
/// unknown item occupies nothing, and so cannot be put on.
pub fn layers_of(item: &str) -> &'static [usize] {
    match item {
        // The cloak, both halves of it.
        "lnpl" => &[BOT, CLO],
        "mnpl" => &[CLO],
        "demn" | "gbln" | "humn" => &[BAS],
        "alch" | "angl" | "bksm" | "boxr" | "fstr" | "pfdr" | "pfpn" | "undi" => &[OUT],
        "gogl" => &[FAC],
        // Ours. See [`SLOTS`].
        "gaun" | "gbrz" | "glth" | "gwiz" => &[HND],
        "bob1" | "bob2" | "dap1" | "flat" | "fro1" | "pon1" | "spk2" => &[HAR],
        "band" | "hddn" | "hdpl" | "pfbn" | "pfht" | "pnty" | "rnht" => &[HAT],
        // The primary hand: weapons and tools alike.
        "ax01" | "bo01" | "bo02" | "bo03" | "hb01" | "mc01" | "sp01" | "sp02" => &[TLA],
        "sw01" | "sw02" | "bnet" | "farm" | "mine" | "roda" | "smth" | "wood" => &[TLA],
        // The off hand.
        "qv01" | "sh01" | "sh02" | "sh03" => &[TLB],
        _ => &[],
    }
}

/// Which palette variants of an item can be worn.
///
/// Upstream ships a recolour as a whole sheet rather than as a ramp to remap,
/// so a colour is a file and this is the list of files that exist. Measured
/// off the vendored art, like [`pages_for`], and for the same reason: the
/// shape of it is not guessable.
///
/// Two gaps are baked in here rather than discovered at load:
///
/// * `v00` is missing from every item. It is upstream's colour-ramp
///   reference rather than a colour anyone would wear, and they left it out
///   of the two carrying pages -- so a character wearing one would lose that
///   garment the moment it picked up a spear.
/// * `pon1` skips `v11`. That variant ships as `v11a` and `v11b`, a two-part
///   sheet the naming convention has no room for, and neither is vendored.
///
/// An unknown item has no variants, which is the same answer [`pages_for`]
/// gives it: better a missing garment than a request for a file that is not
/// there.
pub fn variants(item: &str) -> &'static [u8] {
    /// One colour, because upstream drew one.
    const ONE: [u8; 1] = [1];
    const FIVE: [u8; 5] = [1, 2, 3, 4, 5];
    const EIGHT: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
    const TEN: [u8; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    const THIRTEEN: [u8; 13] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
    /// The ponytail, minus the variant that ships in two parts.
    const PONYTAIL: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13];

    match item {
        // Bodies. Ten skins for the human; the non-human ones are what they
        // are.
        "humn" => &TEN,
        "demn" => &[1, 2],
        "gbln" => &ONE,
        // Hair. Thirteen colours apiece, which is the widest choice in the
        // whole system.
        "pon1" => &PONYTAIL,
        "bob1" | "bob2" | "dap1" | "flat" | "fro1" | "spk2" => &THIRTEEN,
        // Cloaks and hoods, which upstream drew ten ways.
        "hddn" | "hdpl" | "lnpl" | "mnpl" => &TEN,
        // Underclothes and tools: one colour each.
        "boxr" | "undi" => &ONE,
        // What goes on the hands. One colour each, because the four of
        // them *are* the colours: iron, bronze, leather and the wizard's
        // cyan are baked as four sheets rather than as four variants of
        // one, so that each can be its own item with its own worth. See
        // `tools/hands.py`.
        "gaun" | "gbrz" | "glth" | "gwiz" => &ONE,
        "bnet" | "farm" | "mine" | "roda" | "smth" | "wood" => &ONE,
        // The quiver, which follows the bows it holds arrows for.
        "qv01" => &EIGHT,
        // Everything else upstream drew five ways: outfits, hats, faces,
        // weapons and shields.
        _ if !pages_for(item).is_empty() => &FIVE,
        _ => &[],
    }
}

/// Whether an item is drawn on a page at all.
pub fn covers(item: &str, page: Page) -> bool {
    pages_for(item).contains(&page)
}

/// Whether a held item draws in front of the character or behind them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Front,
    Behind,
}

// Which side of the character the weapon and the off-hand draw on, per cell.
//
// Upstream ships this as six colour-coded pictures rather than as text -- blue
// for behind, red for front, one square per cell -- so these were read out of
// the images by sampling each cell's background rather than transcribed by
// eye. Each row is one row of the page, so the first four are the top half in
// facing order and the last four the bottom half.
//
// There is no rule in here. A sword is behind the character through most of a
// slash and in front for two frames of it, and which two depends on the
// facing. That is why it is a table.
//
// The `B`s in the blank halves are filler: page ONE-1's bottom half is empty
// by design, and page ONE-2's bottom half is only three columns wide.
const ONE1_WEAPON: [&str; 8] = [
    "BFBFFFBB", "FBBBBBBB", "BFFBFFBB", "BFFBFFBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const ONE1_OFFHAND: [&str; 8] = [
    "BFBBFBBB", "FBFFBFBB", "BBBFFBBB", "BBBFFBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const ONE2_WEAPON: [&str; 8] = [
    "FFFFFFFF", "BBBBBBBB", "FFFFFFFF", "FFFFFFFF", "FFFBBBBB", "BBBBBBBB", "FFFBBBBB", "FFFBBBBB",
];
const ONE2_OFFHAND: [&str; 8] = [
    "FFFFFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "FFFBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const ONE3_WEAPON: [&str; 8] = [
    "BBBBBBBB", "BBBBBBBB", "BFBBBBBB", "BFBBBBBB", "FFBBBBBB", "BBBBBBBB", "FFBBFFFF", "FFBBFFFF",
];
const ONE3_OFFHAND: [&str; 8] = [
    "FBBBBBFF", "BBFFFFBB", "BBBBBBBB", "BBBBBBBB", "FBBBFFBB", "BBFFBFFF", "BBBBFBFF", "BBBBFBFF",
];

// Page 1, with a sword and shield still in hand. From the sword pack's
// "optional files", which add weapon layers to the ordinary movement page so
// that an armed character can walk and run rather than only shuffle.
//
// The two came out of the sampling identical, and that is not a mistake: on
// this page the weapon and the shield are both simply held at the character's
// sides, so they sort together. Both are kept so that a later correction to
// one does not silently apply to the other.
const P1_WEAPON: [&str; 8] = [
    "BBBBBBBB", "FFFFFFFF", "BFFBBBBB", "BFFBBBBB", "BBBBBBBB", "FFFFFFFF", "BFFFBBFB", "BFFFBBFB",
];
const P1_OFFHAND: [&str; 8] = [
    "BBBBBBBB", "FFFFFFFF", "BFFBBBBB", "BFFBBBBB", "BBBBBBBB", "FFFFFFFF", "BFFFBBFB", "BFFFBBFB",
];

// The bow. Its off-hand slot is the quiver, which is worn rather than held --
// so it is behind the character in every frame except the one where their back
// is to us, which is the opposite of everything else here and is exactly what
// you would expect of something strapped to a back.
const BOW1_WEAPON: [&str; 8] = [
    "BFFFFBBB", "FBBBBBFB", "BBFBFBBB", "BBFBFBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const BOW1_OFFHAND: [&str; 8] = [
    "BBBBBBBB", "FFFFFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const BOW2_WEAPON: [&str; 8] = [
    "FFFFFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "FFBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const BOW2_OFFHAND: [&str; 8] = [
    "BBBBBBBB", "FFFFFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "FFFBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const BOW3_WEAPON: [&str; 8] = [
    "FFFFFFFF", "BBBBBBBB", "BFFFFFFF", "BFFFFFFF", "FFFFFFFF", "BBBBBBBB", "BFFFFFFF", "BFFFFFFF",
];
const BOW3_OFFHAND: [&str; 8] = [
    "BBBBBBBB", "FFFFFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "FFFFFFFF", "BBBBBBBB", "BBBBBBBB",
];

// The spear. One table apiece rather than two: a polearm is held in both
// hands, so upstream ships no off-hand sheets for it at all and the `7tlb`
// folders in that pack are empty.
const POL1_WEAPON: [&str; 8] = [
    "BFFFFFFF", "FBBBBBBB", "BFFBFFFF", "BFFBFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB",
];
const POL2_WEAPON: [&str; 8] = [
    "FFFFFFFF", "BBBBBBBB", "FFFFFFFF", "FFFFFFFF", "FFFBBBBB", "FFFBBBBB", "FFFBBBBB", "FFFBBBBB",
];
const POL3_WEAPON: [&str; 8] = [
    "BBBBBBBB", "FBBBBBBB", "BBFFBBBB", "BBFFBBBB", "FFFFFFBB", "FBBFBBBB", "FFFFFFBB", "FFFFFFBB",
];

// Pages 1B and 1C, where a long weapon is carried in both hands while the
// character gets about.
//
// Behind, except facing away, where it is in front -- which is the same rule
// [`P1_WEAPON`] follows and for the same reason: a long weapon is worn across
// the back here, and a thing on a back is hidden by the body when you face it
// and shown by it when you do not.
//
// Upstream ships no layer-order picture for these two -- they are filed under
// "optional files (unsupported)" -- so there is nothing to sample and this was
// read off the art. It took two corrections to get there.
//
// The first reading had the side-on facings in front, on the reasoning that a
// weapon carried on the near side of the body would otherwise "disappear into
// the legs". It does not: the shaft is drawn as one unbroken line from the
// head, over the shoulder, down to the butt, and against the body silhouette
// only 27 to 43 of its 136 to 156 pixels are ever covered. Behind, it keeps
// between 72 and 93 per cent of itself at every facing, and what it loses is
// the stretch across the torso, which is the stretch that should be lost. In
// front, that unbroken shaft is painted over the arm carrying it.
//
// The second reading then put *every* facing behind, which is right for three
// of them and wrong facing north. There the body is between the viewer and the
// weapon's own middle, so behind cuts 27 pixels out of the centre of the shaft
// and leaves the head floating at one end and the butt at the other with a gap
// between them. Nothing is worn on the front of a character walking away.
//
// One table for both hands and both pages: a polearm occupies both hands, so
// the off-hand slot is empty on 1B, and 1C ships only the woodcutting axe.
const CARRY_WEAPON: [&str; 8] = [
    "BBBBBBBB", "FFFFFFFF", "BBBBBBBB", "BBBBBBBB", "BBBBBBBB", "FFFFFFFF", "BBBBBBBB", "BBBBBBBB",
];

/// How far an item has to be shifted from where its own sheet draws it, in
/// world pixels, x then y with y up.
///
/// Almost always nothing, and that is the point: every sheet in the system is
/// drawn on the same 64px cell against the same body, so layers register
/// against each other without anybody moving them. This exists for the cases
/// where two pieces of art disagree anyway.
///
/// `pnty`, the pointed hat, is the one so far. Its crown is drawn to sit on a
/// bare head, and every hairstyle in the pack is taller than that, so the hair
/// comes through above the brim -- measured against the two hairstyles a
/// player may have, 105 stray pixels across the walk for `bob1` and 489 for
/// `dap1`. Three pixels of lift takes both to nothing, and three is what it
/// wears.
///
/// Four was tried and looked worse. There is room for it -- the thinnest frame
/// still keeps 23 pixels of hat on the skull at four, against 33 at three --
/// but the hat reads as perched rather than worn, which is the fault at the
/// other end of the same axis. The measurement finds the floor, where the hair
/// stops coming through; the ceiling is where it stops looking like it is
/// being worn, and only an eye finds that one.
///
/// A nudge is a last resort and not a tuning knob. It moves one piece of art
/// out of the registration everything else shares, so it wants a measurement
/// behind it rather than an eye.
pub fn nudge(item: &str) -> (i8, i8) {
    match item {
        "pnty" => (0, 3),
        _ => (0, 0),
    }
}

/// Where a held item draws, for one frame of one animation on one page.
///
/// The page is passed rather than derived, because it is not a function of
/// the animation alone: a walk is drawn on [`Page::P1`] empty-handed and on
/// [`Page::P1B`] with a spear carried, and the two sort differently.
///
/// Answers `Behind` for anything it has no table for: most unarmed pages ship
/// no weapon layers at all, so there is nothing to sort.
pub fn depth_of(slot: &str, page: Page, anim: Anim, facing: Facing, step: usize) -> Depth {
    let config = anim.config();
    let offhand = slot == "tlb";
    let table = match (page, offhand) {
        // Page 1 sorts stowed gear -- a sword across the back, a shield hung
        // beside it. Inverted against every other page, because something worn
        // on a back is behind the body when you face it and in front when you
        // do not. It is the only unarmed page that ships weapon layers at all
        // besides the two carrying pages below.
        (Page::P1, false) => &P1_WEAPON,
        (Page::P1, true) => &P1_OFFHAND,
        (Page::P1B | Page::P1C, _) => &CARRY_WEAPON,
        (Page::P2 | Page::P3 | Page::P4, _) => return Depth::Behind,
        (Page::POne1, false) => &ONE1_WEAPON,
        (Page::POne1, true) => &ONE1_OFFHAND,
        (Page::POne2, false) => &ONE2_WEAPON,
        (Page::POne2, true) => &ONE2_OFFHAND,
        (Page::POne3, false) => &ONE3_WEAPON,
        (Page::POne3, true) => &ONE3_OFFHAND,
        (Page::PBow1, false) => &BOW1_WEAPON,
        (Page::PBow1, true) => &BOW1_OFFHAND,
        (Page::PBow2, false) => &BOW2_WEAPON,
        (Page::PBow2, true) => &BOW2_OFFHAND,
        (Page::PBow3, false) => &BOW3_WEAPON,
        (Page::PBow3, true) => &BOW3_OFFHAND,
        // A polearm has no off-hand sheet, so the slot draws nothing and
        // where it would have sorted does not matter.
        (Page::PPol1, _) => &POL1_WEAPON,
        (Page::PPol2, _) => &POL2_WEAPON,
        (Page::PPol3, _) => &POL3_WEAPON,
    };
    let cell = config.cell(facing, step) as u32;
    let row = (cell / COLUMNS) as usize;
    let col = (cell % COLUMNS) as usize;
    match table[row].as_bytes()[col] {
        b'F' => Depth::Front,
        _ => Depth::Behind,
    }
}

pub fn offhand_draws_behind_weapon() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::layout::Stance;

    #[test]
    fn reads_the_convention_upstream_documents() {
        let it = SheetName::parse("char_a_p1_1out_pfpn_v01").expect("documented example");
        assert_eq!(it.page, Page::P1);
        assert_eq!(it.layer, OUT);
        assert_eq!(it.slot(), "out");
        assert_eq!(it.item, "pfpn");
        assert_eq!(it.variant, 1);
        assert!(!it.is_body());
        assert!(!it.is_equipment());
    }

    /// The sheets the demo actually ships, one of each shape.
    #[test]
    fn reads_every_shape_in_the_demo() {
        let cases = [
            ("char_a_p1_0bas_humn_v00", Page::P1, BAS, "humn", 0),
            ("char_a_pONE1_6tla_sw01_v01", Page::POne1, TLA, "sw01", 1),
            ("char_a_pONE1_7tlb_sh03_v05", Page::POne1, TLB, "sh03", 5),
            ("char_a_pONE3_4har_dap1_v13", Page::POne3, HAR, "dap1", 13),
            ("char_a_pONE2_5hat_pnty_v02", Page::POne2, HAT, "pnty", 2),
            ("char_a_p1_1out_fstr_v05", Page::P1, OUT, "fstr", 5),
            // The cloak's back half, which shares its digit with the body and
            // is the reason the digit is not the index.
            ("char_a_p1_0bot_lnpl_v01", Page::P1, BOT, "lnpl", 1),
        ];
        for (stem, page, layer, item, variant) in cases {
            let it = SheetName::parse(stem).unwrap_or_else(|| panic!("{stem} did not parse"));
            assert_eq!(it.page, page, "{stem}");
            assert_eq!(it.layer, layer, "{stem}");
            assert_eq!(it.item, item, "{stem}");
            assert_eq!(it.variant, variant, "{stem}");
        }
    }

    /// Writing a name back has to give the name it was read from, because
    /// following a garment onto another page is done by rewriting its stem.
    #[test]
    fn a_name_survives_a_round_trip() {
        for stem in [
            "char_a_p1_0bas_humn_v00",
            "char_a_p1_0bot_lnpl_v01",
            "char_a_pONE3_7tlb_sh01_v05",
            "char_a_pONE2_4har_bob1_v13",
        ] {
            let it = SheetName::parse(stem).unwrap();
            assert_eq!(it.stem(), stem);
        }
    }

    /// The same garment on another page differs only in the page.
    #[test]
    fn a_garment_can_be_followed_across_pages() {
        let on_one = SheetName::parse("char_a_p1_1out_pfpn_v01").unwrap();
        let on_three = on_one.on_page(Page::POne3);
        assert_eq!(on_three.stem(), "char_a_pONE3_1out_pfpn_v01");
        assert_eq!(on_three.layer, on_one.layer);
        assert_eq!(on_three.item, on_one.item);
        assert_eq!(on_three.variant, on_one.variant);
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        for stem in [
            // Farmer base, not this one.
            "fbas_14head_headscarf_00b",
            // No such page.
            "char_a_p9_0bas_humn_v00",
            // Digit and tag disagree.
            "char_a_p1_1bas_humn_v00",
            // Layer past the end of the stack.
            "char_a_p1_8xyz_humn_v00",
            // Item code is not four characters.
            "char_a_p1_0bas_hum_v00",
            // Variant is not marked.
            "char_a_p1_0bas_humn_01",
            // Truncated, and trailing.
            "char_a_p1_0bas_humn",
            "char_a_p1_0bas_humn_v00_x",
        ] {
            assert!(SheetName::parse(stem).is_none(), "{stem} should not parse");
        }
    }

    #[test]
    fn the_stack_has_eleven_distinct_slots() {
        let mut seen = SLOTS;
        seen.sort_unstable();
        seen.windows(2)
            .for_each(|w| assert_ne!(w[0], w[1], "duplicate slot {}", w[0]));
        assert_eq!(SLOTS[0], "bot");
        assert_eq!(SLOTS[BAS], "bas");
        assert_eq!(SLOTS[LAYERS - 1], "top");
        // The digit is not the index, and the two pairs that share a digit
        // are the only ones that may: the cloak's second half with the body,
        // and this game's hands rail with the outfits it was slotted under.
        assert_eq!(DIGITS[BOT], DIGITS[BAS]);
        assert_eq!(DIGITS[HND], DIGITS[OUT]);
        let shared = (1..LAYERS).filter(|&l| DIGITS[l] == DIGITS[l - 1]).count();
        assert_eq!(shared, 2, "an unexpected pair of layers shares a digit");
        for layer in 1..LAYERS {
            assert!(DIGITS[layer] >= DIGITS[layer - 1], "digits run backwards");
        }
    }

    /// Only the two hands are held. Everything else is worn, and worn things
    /// always draw above the body.
    #[test]
    fn only_the_hands_hold_things() {
        for (layer, tag) in SLOTS.iter().enumerate() {
            let name = SheetName {
                page: Page::P1,
                layer,
                item: "xxxx".into(),
                variant: 0,
            };
            assert_eq!(
                name.is_equipment(),
                matches!(*tag, "tla" | "tlb"),
                "{tag} disagrees about being held"
            );
        }
    }

    /// The items that have to be everywhere, because a character without a
    /// body or hair is not a character.
    #[test]
    fn the_essentials_are_drawn_on_every_page() {
        for item in ["humn", "boxr", "undi", "bob1", "dap1"] {
            assert_eq!(
                pages_for(item).len(),
                Page::ALL.len(),
                "{item} is not drawn everywhere"
            );
            for page in Page::ALL {
                assert!(covers(item, page), "{item} misses {page:?}");
            }
        }
    }

    /// The gaps that are real, each one measured off the art. Written down so
    /// that a change to the vendored packs shows up here rather than as a
    /// missing garment on screen.
    #[test]
    fn the_coverage_gaps_are_the_ones_the_art_has() {
        // A goblin or a demon cannot fight: upstream drew them for the
        // movement page only.
        for item in ["gbln", "demn"] {
            assert_eq!(pages_for(item), &[Page::P1, Page::P1B, Page::P1C]);
            assert!(!covers(item, Page::POne1));
        }
        // The twin-blade cannot be carried at a walk.
        assert!(!covers("sw02", Page::P1));
        assert!(covers("sw02", Page::POne3));
        // The plain sword can, because the sword pack draws it for page 1.
        assert!(covers("sw01", Page::P1));
        // A bow is not a spear.
        assert!(covers("bo01", Page::PBow2));
        assert!(!covers("bo01", Page::PPol2));
        assert!(!covers("sp01", Page::PBow2));
        // An unknown item is drawn nowhere rather than assumed everywhere.
        assert!(pages_for("zzzz").is_empty());
    }

    /// A weapon has to be drawn on every page of the stance that carries it,
    /// or drawing it would leave an empty hand partway through a fight.
    #[test]
    fn a_weapon_covers_every_page_of_its_stance() {
        let kits = [
            (Stance::Sword, ["sw01", "sh01"].as_slice()),
            (Stance::Bow, &["bo01", "qv01"]),
            (Stance::Spear, &["sp01", "hb01"]),
        ];
        for (stance, items) in kits {
            for item in items {
                for slot in 1..=3 {
                    let page = stance.page(slot).unwrap();
                    assert!(covers(item, page), "{item} misses {page:?} of {stance:?}");
                }
            }
        }
    }

    /// Every table has to cover the whole page, or a lookup reads off the end
    /// of a row for a frame nobody tested.
    #[test]
    fn every_layer_table_covers_the_whole_page() {
        for table in [
            &ONE1_WEAPON,
            &ONE1_OFFHAND,
            &ONE2_WEAPON,
            &ONE2_OFFHAND,
            &ONE3_WEAPON,
            &ONE3_OFFHAND,
            &P1_WEAPON,
            &P1_OFFHAND,
            &CARRY_WEAPON,
            &BOW1_WEAPON,
            &BOW1_OFFHAND,
            &BOW2_WEAPON,
            &BOW2_OFFHAND,
            &BOW3_WEAPON,
            &BOW3_OFFHAND,
            &POL1_WEAPON,
            &POL2_WEAPON,
            &POL3_WEAPON,
        ] {
            assert_eq!(table.len(), 8);
            for row in table.iter() {
                assert_eq!(row.len(), COLUMNS as usize, "row {row} is the wrong width");
                assert!(
                    row.bytes().all(|b| b == b'F' || b == b'B'),
                    "row {row} has something that is not front or behind"
                );
            }
        }
    }

    /// East and west are the same art mirrored, so they must sort the same
    /// way. This is what catches a row of a table being read off by one.
    #[test]
    fn the_two_sides_sort_alike() {
        for slot in ["tla", "tlb"] {
            for anim in Anim::ALL {
                for step in 0..anim.frames() {
                    for page in Page::ALL {
                        assert_eq!(
                            depth_of(slot, page, anim, Facing::East, step),
                            depth_of(slot, page, anim, Facing::West, step),
                            "{slot} {anim:?} step {step} sorts differently on each side"
                        );
                    }
                }
            }
        }
    }

    /// A lookup must never run off a table, for any animation, facing or step.
    #[test]
    fn every_frame_has_a_depth() {
        for slot in ["tla", "tlb"] {
            for anim in Anim::ALL {
                for facing in [Facing::South, Facing::North, Facing::East, Facing::West] {
                    for step in 0..anim.frames() {
                        for page in Page::ALL {
                            let _ = depth_of(slot, page, anim, facing, step);
                        }
                    }
                }
            }
        }
    }

    /// Spot checks against the guides, so that a wholesale mistranscription
    /// shows up. Facing north the character's back is to us, so a weapon held
    /// in front of them is hidden behind them on screen -- and the guides
    /// agree, marking almost all of page ONE-2's north row as behind.
    #[test]
    fn a_weapon_hides_behind_a_character_facing_away() {
        for step in 0..Anim::CombatIdle.frames() {
            assert_eq!(
                depth_of("tla", Page::POne2, Anim::CombatIdle, Facing::North, step),
                Depth::Behind
            );
            assert_eq!(
                depth_of("tla", Page::POne2, Anim::CombatIdle, Facing::South, step),
                Depth::Front
            );
        }
    }
    /// Page 1 draws stowed gear, and it sorts inverted against every page
    /// that draws gear in hand.
    ///
    /// Facing the viewer, a sword across the back is *behind* the body;
    /// facing away it is in front. That is the tell that told these layers
    /// apart from an armed walk, so it is worth a test of its own.
    #[test]
    fn page_one_sorts_its_gear_like_something_worn_on_a_back() {
        for anim in [Anim::Stand, Anim::Walk, Anim::Run, Anim::Jump] {
            for step in 0..anim.frames() {
                assert_eq!(
                    depth_of("tla", Page::P1, anim, Facing::South, step),
                    Depth::Behind,
                    "{anim:?} step {step}"
                );
                assert_eq!(
                    depth_of("tla", Page::P1, anim, Facing::North, step),
                    Depth::Front,
                    "{anim:?} step {step}"
                );
            }
        }
    }

    /// Nudging is the exception. If it ever stops being a short list, the
    /// registration itself is wrong and moving pieces one at a time is the
    /// wrong repair.
    #[test]
    fn almost_nothing_is_nudged() {
        let moved = crate::base::palette::ITEMS
            .iter()
            .filter(|item| nudge(item) != (0, 0))
            .count();
        assert!(moved <= 3, "{moved} items are being moved by hand");
        // And the one that is, is lifted rather than dropped: the fault it
        // answers is hair coming through the top of a hat.
        // Three: the least that stops the hair coming through. Four has the
        // room and was tried, and the hat looked perched -- see `nudge`.
        assert_eq!(nudge("pnty"), (0, 3));
        assert_eq!(
            nudge("pfht"),
            (0, 0),
            "the farmer's hat sits where it is drawn"
        );
    }

    /// A carried weapon is worn across the back, so it hides behind the figure
    /// except when the figure is walking away.
    ///
    /// Both halves of this were wrong at some point. Requiring the side-on
    /// facings in front put a polearm's shaft over the arm carrying it; then
    /// requiring every facing behind cut the middle out of the shaft when the
    /// character walked north, because there the body sits between the viewer
    /// and the weapon.
    #[test]
    fn a_carried_weapon_is_worn_on_the_back() {
        for page in [Page::P1B, Page::P1C] {
            for anim in [Anim::Stand, Anim::Walk, Anim::Run, Anim::Jump] {
                for step in 0..anim.frames() {
                    assert_eq!(
                        depth_of("tla", page, anim, Facing::North, step),
                        Depth::Front,
                        "walking away, {page:?} {anim:?} step {step}"
                    );
                    for facing in [Facing::South, Facing::East, Facing::West] {
                        assert_eq!(
                            depth_of("tla", page, anim, facing, step),
                            Depth::Behind,
                            "{page:?} {anim:?} {facing:?} step {step}"
                        );
                    }
                }
            }
        }
    }

    /// And it sorts the same way stowed gear does, because it is the same
    /// fact about backs rather than two decisions that happen to agree.
    #[test]
    fn carrying_and_stowing_agree_about_backs() {
        for anim in [Anim::Stand, Anim::Walk] {
            for step in 0..anim.frames() {
                for facing in [Facing::South, Facing::North] {
                    assert_eq!(
                        depth_of("tla", Page::P1B, anim, facing, step),
                        depth_of("tla", Page::P1, anim, facing, step),
                        "{anim:?} {facing:?} step {step}"
                    );
                }
            }
        }
    }

    /// Which stances can get about with the weapon still in hand, and which
    /// only carry it stowed. Upstream drew the carrying page for polearms and
    /// for nothing else, so this is a record of the art rather than a rule.
    #[test]
    fn only_a_polearm_walks_with_its_weapon_in_hand() {
        assert!(Stance::Spear.walks_armed());
        assert!(!Stance::Sword.walks_armed());
        assert!(!Stance::Bow.walks_armed());
        assert!(!Stance::Unarmed.walks_armed());

        // And the art has to back it up: a spear on the carrying page, a
        // sword stowed on the ordinary one and nowhere near 1B.
        assert!(covers("sp01", Page::P1B));
        assert!(covers("hb01", Page::P1B));
        assert!(covers("sw01", Page::P1));
        assert!(!covers("sw01", Page::P1B));
        assert!(!covers("bo01", Page::P1B));
    }

    /// A slash is mostly behind the character and comes in front for part of
    /// its arc, which is the whole reason this is a per-frame table rather
    /// than a per-facing rule.
    #[test]
    fn a_weapon_changes_sides_within_one_animation() {
        let sides: Vec<Depth> = (0..Anim::Thrust.frames())
            .map(|step| depth_of("tla", Page::POne3, Anim::Thrust, Facing::East, step))
            .collect();
        assert!(
            sides.contains(&Depth::Front) && sides.contains(&Depth::Behind),
            "the thrust never changes sides: {sides:?}"
        );
    }
}
