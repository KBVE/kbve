//! Liberated Pixel Cup spritesheets, as this workspace consumes them.
//!
//! The upstream project is a web character generator: it ships ~88,000 pngs
//! and composites them in a browser canvas. What is useful here is not that
//! renderer but the data underneath it -- the frame layout every LPC sheet
//! obeys, the colour ramps the art is drawn against, and the ~650 definitions
//! saying which files make up a hairstyle or a breastplate and in what order
//! they stack.
//!
//! So this crate is two halves. [`layout`] and [`manifest`] are the reading
//! half, linked into the game: pure data, no io. [`ingest`] is the writing
//! half behind the `ingest` feature, a one-shot tool that reads an upstream
//! checkout and emits a pack a tenth its size. The source repository is never
//! vendored; only the pack it produces is.
//!
//! Upstream: <https://github.com/LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator>
//! The art is licensed CC-BY-SA 3.0 / GPL 3.0 / OGA-BY 3.0 depending on the
//! piece, and every piece names its authors. The ingest carries those through
//! into a generated credits file; see `ingest::emit`.

pub mod layout;
pub mod manifest;

#[cfg(feature = "ingest")]
pub mod ingest;

pub use layout::{Anim, FRAME_SIZE, Facing};
pub use manifest::{Asset, BodyType, Layer, Pack, Palette, Sheet, SheetKind};

/// Filename of the manifest within a pack directory.
///
/// Binary, and with a bespoke extension. Binary because the full catalogue is
/// ~192,000 sheet references and the same data as ron text is a 16 MB file to
/// parse before the first frame. Bespoke because bevy resolves asset loaders
/// by extension, and one claiming `ron` would claim every other ron asset the
/// game ever adds. `lpc-ingest --ron` writes a readable copy beside it when
/// something needs reading by eye.
pub const MANIFEST_FILE: &str = "characters.lpc";

/// Extension of an indexed sheet. The bytes are a greyscale png; the
/// extension exists so a loader can claim these without claiming every png.
pub const INDEX_SHEET_EXTENSION: &str = "lsi";

/// Parses a pack manifest.
pub fn parse_manifest(bytes: &[u8]) -> Result<Pack, postcard::Error> {
    postcard::from_bytes(bytes)
}

/// Serialises a pack manifest.
pub fn write_manifest(pack: &Pack) -> Result<Vec<u8>, postcard::Error> {
    postcard::to_allocvec(pack)
}
