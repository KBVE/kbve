//! The game's art, served from one container by every shipped build; `cargo run` reads loose files.
//!
//! Embedded with `include_bytes!` rather than fetched because bevy asks for
//! assets during plugin build, before a fetch could complete. The cost: PNG
//! does not compress further, so the download roughly doubles.

use std::path::Path;

use bevy::asset::io::{AssetReader, AssetReaderError, PathStream, Reader, SliceReader};
use spritepack::Index;

/// Built by `moon run rareicon:game-assets`; `wasm.sh` checks it exists first.
const PACK: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets.pak"));

pub struct PackReader {
    index: Index,
}

impl PackReader {
    /// Panics on a corrupt container: there is no degraded mode worth having.
    pub fn new() -> Self {
        Self {
            index: Index::read(PACK).expect("assets.pak is not a spritepack container"),
        }
    }
}

impl Default for PackReader {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetReader for PackReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        // Keys are the same paths the game asks for, so this is a plain lookup.
        let key = path
            .to_str()
            .ok_or_else(|| AssetReaderError::NotFound(path.to_path_buf()))?;
        self.index
            .get(PACK, key)
            .map(SliceReader::new)
            .ok_or_else(|| AssetReaderError::NotFound(path.to_path_buf()))
    }

    /// Bevy treats `NotFound` as "use the defaults"; nearest sampling is set
    /// once on `ImagePlugin`.
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<SliceReader<'a>, _>(AssetReaderError::NotFound(path.to_path_buf()))
    }

    /// The container is flat and nothing in the game enumerates a directory.
    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Err(AssetReaderError::NotFound(path.to_path_buf()))
    }

    async fn is_directory<'a>(&'a self, _path: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(false)
    }
}

/// Must run before `DefaultPlugins`: a source registered after `AssetPlugin`
/// is silently never used, and every sheet goes missing.
pub fn install(app: &mut bevy::app::App) {
    use bevy::asset::AssetApp;
    use bevy::asset::io::{AssetSourceBuilder, AssetSourceId};

    // The closure runs per source build, re-parsing the index; cheap, startup only.
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(|| Box::new(PackReader::new())),
    );
}
