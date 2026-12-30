//! The pack manifest: what the ingest writes and the game reads.
//!
//! The source data comes in three shapes -- a base sheet plus a palette, a
//! folder of pre-coloured files, and a single tall sheet holding every
//! animation at once -- and the ingest flattens all three into the one shape
//! here: a sheet is always one animation, one body type, one colour. The game
//! never learns that the other shapes existed.
//!
//! Identifiers are numeric and stable. A saved character stores ids, and the
//! wire protocol will replicate them, so the ingest must assign the same id to
//! the same asset on every run regardless of directory order -- see
//! [`Asset::key`], which is what the ids are sorted by.

use serde::{Deserialize, Serialize};

use crate::layout::{Anim, FRAME_SIZE};

pub type AssetId = u32;
pub type SheetId = u32;
pub type PaletteId = u32;

/// A body build. The art is drawn per build, and coverage is uneven: plate
/// armour ships male, female and teen only, and `child` is missing from most
/// of the catalogue.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default,
)]
pub enum BodyType {
    #[default]
    Male,
    Female,
    Muscular,
    Pregnant,
    Teen,
    Child,
}

impl BodyType {
    pub const ALL: [BodyType; 6] = [
        BodyType::Male,
        BodyType::Female,
        BodyType::Muscular,
        BodyType::Pregnant,
        BodyType::Teen,
        BodyType::Child,
    ];

    pub fn key(self) -> &'static str {
        match self {
            BodyType::Male => "male",
            BodyType::Female => "female",
            BodyType::Muscular => "muscular",
            BodyType::Pregnant => "pregnant",
            BodyType::Teen => "teen",
            BodyType::Child => "child",
        }
    }

    pub fn from_key(key: &str) -> Option<BodyType> {
        BodyType::ALL.into_iter().find(|b| b.key() == key)
    }
}

/// Sample meaning `no colour here`. Ramps run to six entries and there are at
/// most three channels, so 255 can never be a real sample.
pub const TRANSPARENT: u8 = 255;

/// Bits an indexed sample gives to the channel. The low nibble is the
/// position within that channel's ramp, the high nibble the channel.
pub const CHANNEL_SHIFT: u32 = 4;

/// Mask for the ramp position within an indexed sample.
pub const INDEX_MASK: u8 = 0x0f;

/// Channel meaning "not from any ramp -- take the colour from
/// [`Sheet::extras`]".
///
/// The art is not perfectly disciplined. Hair is painted in a six-colour ramp
/// plus a shared outline that belongs to no ramp, and here and there a pixel
/// is simply the wrong shade -- `#a02600` beside the ramp's `#a42600`. The
/// upstream generator leaves such pixels untouched when it recolours, so the
/// pack stores them literally rather than rejecting the sheet over them.
pub const LITERAL_CHANNEL: usize = 15;

/// Most literal colours a sheet may carry. Position 15 of the literal channel
/// would encode as 255, which is already [`TRANSPARENT`].
pub const MAX_EXTRAS: usize = 15;

/// Splits an indexed sample into `(channel, ramp position)`, or `None` for
/// transparent. A channel of [`LITERAL_CHANNEL`] means the position indexes
/// [`Sheet::extras`] rather than a palette ramp.
pub fn decode_sample(sample: u8) -> Option<(usize, usize)> {
    if sample == TRANSPARENT {
        return None;
    }
    Some((
        (sample >> CHANNEL_SHIFT) as usize,
        (sample & INDEX_MASK) as usize,
    ))
}

/// How a sheet's pixels are stored.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    /// Greyscale png whose sample is an index into a palette ramp, with 255
    /// meaning transparent. Every colour of this asset is the same file.
    Indexed,
    /// Ordinary RGBA png. Used for the assets whose variants are not palette
    /// ramps and so cannot be reduced to an index.
    Rgba,
}

/// One animation of one asset, for one body type and one colour.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Sheet {
    pub id: SheetId,
    /// Path under the pack root, forward-slashed.
    pub path: String,
    pub kind: SheetKind,
    /// Frames across. May be fewer than the animation's cycle needs if the
    /// source art is short; the ingest rejects that rather than emitting it.
    pub columns: u32,
    /// Directional rows: 4, or 1 for the head-on animations.
    pub rows: u32,
    /// Colours the sheet uses that belong to no ramp, addressed through
    /// [`LITERAL_CHANNEL`]. Almost always empty or a single outline colour.
    #[serde(default)]
    pub extras: Vec<[u8; 3]>,
}

impl Sheet {
    pub fn width(&self) -> u32 {
        self.columns * FRAME_SIZE
    }

    pub fn height(&self) -> u32 {
        self.rows * FRAME_SIZE
    }
}

/// A named colour ramp. Indexed sheets store positions into one of these.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Palette {
    pub id: PaletteId,
    /// The material class the ramp belongs to: body, cloth, hair, eye, metal,
    /// wood. An asset recolours only from its own class.
    pub material: String,
    pub name: String,
    pub ramp: Vec<[u8; 3]>,
}

/// One sheet of a layer, keyed by the three things that select it.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SheetRef {
    pub body_type: BodyType,
    pub anim: Anim,
    /// Index into [`Layer::variants`]. Always 0 for an indexed layer, which
    /// has exactly one base sheet and gets its colours from palettes.
    pub variant: u16,
    pub sheet: SheetId,
}

/// One independently tintable part of a layer.
///
/// A plain shirt has one channel. Leather armour has two -- the cloth body and
/// the metal belt -- and each takes its own palette, which is why a channel
/// carries its own material rather than the layer doing so.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Channel {
    /// Material class: body, cloth, hair, eye, metal, wood.
    pub material: String,
    /// Palettes this channel may take, already filtered to its material.
    pub palettes: Vec<PaletteId>,
    /// The palette the art is painted in, and so the one a character shows
    /// when nothing has been chosen.
    pub default: PaletteId,
}

/// One drawn layer of an asset.
///
/// Most assets are a single layer, but 168 of them are two or more -- a shield
/// with a foreground and a background half, armour that draws over the arms as
/// well as the torso -- and each layer sorts independently by `z`.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Layer {
    /// Draw order within a character. The body is 10; plate armour is 60.
    pub z: i32,
    /// Tintable parts, in the order their ramps are packed into a sample's
    /// channel bits. Empty when the sheets are [`SheetKind::Rgba`] and the
    /// colours are baked in.
    pub channels: Vec<Channel>,
    /// Names of the pre-coloured variants, in `SheetRef::variant` order. A
    /// single unnamed entry for a recoloured layer.
    pub variants: Vec<String>,
    pub sheets: Vec<SheetRef>,
}

impl Layer {
    pub fn sheet_for(&self, body: BodyType, anim: Anim, variant: u16) -> Option<SheetId> {
        self.sheets
            .iter()
            .find(|s| s.body_type == body && s.anim == anim && s.variant == variant)
            .map(|s| s.sheet)
    }
}

/// One selectable thing: a body, a hairstyle, a breastplate.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Asset {
    pub id: AssetId,
    /// Stable identity, from the sheet definition's path. Ids are assigned by
    /// sorting on this, so adding an asset never renumbers the others.
    pub key: String,
    /// Display name, as the generator shows it.
    pub name: String,
    /// Top-level category: body, hair, torso, weapons, ...
    pub category: String,
    /// The generator's `type_name`: armour, hair, dress, ... This is the
    /// closest thing the source data has to an equipment slot.
    pub type_name: String,
    pub layers: Vec<Layer>,
    /// Animations every layer of this asset covers. An asset is only
    /// selectable for animations in here.
    pub animations: Vec<Anim>,
    /// Body types every layer of this asset covers.
    pub body_types: Vec<BodyType>,
    /// Head names this asset is drawn for, when it is art that varies by head
    /// shape -- faces and expressions. Empty means it fits any head.
    #[serde(default)]
    pub head_match: Vec<String>,
}

impl Asset {
    pub fn supports(&self, body: BodyType, anim: Anim) -> bool {
        self.body_types.contains(&body) && self.animations.contains(&anim)
    }

    /// The spelling other assets refer to this one by. Upstream writes head
    /// names with underscores in its lookup tables but with spaces in `name`.
    pub fn name_key(&self) -> String {
        self.name.replace(' ', "_")
    }

    /// Whether this asset can be worn beside the given head.
    pub fn fits_head(&self, head: Option<&Asset>) -> bool {
        if self.head_match.is_empty() {
            return true;
        }
        head.is_some_and(|head| self.head_match.contains(&head.name_key()))
    }
}

/// Everything the ingest produced.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Pack {
    pub frame_size: u32,
    pub palettes: Vec<Palette>,
    pub sheets: Vec<Sheet>,
    pub assets: Vec<Asset>,
}

impl Pack {
    pub fn sheet(&self, id: SheetId) -> Option<&Sheet> {
        self.sheets.get(id as usize).filter(|s| s.id == id)
    }

    pub fn palette(&self, id: PaletteId) -> Option<&Palette> {
        self.palettes.get(id as usize).filter(|p| p.id == id)
    }

    pub fn asset(&self, id: AssetId) -> Option<&Asset> {
        self.assets.get(id as usize).filter(|a| a.id == id)
    }

    pub fn asset_by_key(&self, key: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.key == key)
    }

    /// Palettes of one material class, which is what a colour picker lists.
    pub fn palettes_for(&self, material: &str) -> impl Iterator<Item = &Palette> {
        self.palettes.iter().filter(move |p| p.material == material)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_type_keys_round_trip() {
        for body in BodyType::ALL {
            assert_eq!(BodyType::from_key(body.key()), Some(body));
        }
    }

    /// `Pack::sheet` indexes the vector directly and then checks the id
    /// matches, so a pack whose ids are not its indices would return wrong
    /// rows rather than `None`. The ingest guarantees the invariant; this
    /// pins the accessor's half of it.
    #[test]
    fn dense_ids_resolve_and_sparse_ones_do_not() {
        let pack = Pack {
            frame_size: FRAME_SIZE,
            sheets: vec![
                Sheet {
                    id: 0,
                    path: "a.png".into(),
                    kind: SheetKind::Indexed,
                    columns: 9,
                    rows: 4,
                    extras: Vec::new(),
                },
                Sheet {
                    id: 7,
                    path: "b.png".into(),
                    kind: SheetKind::Rgba,
                    columns: 6,
                    rows: 1,
                    extras: Vec::new(),
                },
            ],
            ..Default::default()
        };
        assert!(pack.sheet(0).is_some());
        assert!(pack.sheet(1).is_none());
        assert!(pack.sheet(7).is_none());
    }

    #[test]
    fn sheet_dimensions_are_frames_times_frame_size() {
        let sheet = Sheet {
            id: 0,
            path: "walk.png".into(),
            kind: SheetKind::Indexed,
            columns: 9,
            rows: 4,
            extras: Vec::new(),
        };
        assert_eq!(sheet.width(), 576);
        assert_eq!(sheet.height(), 256);
    }
}
