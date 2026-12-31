//! `characters.lpc` is the ron manifest. `*.lsi` is a greyscale png whose samples
//! are palette positions, decoded to bytes because colour substitution runs on
//! the cpu. Sheets that could not be indexed stay `.png` for bevy's own loader.

// Written but not yet added to the app: `actor::mod` declares the module and
// nothing builds `LpcAssetPlugin`. Kept whole rather than trimmed to the part
// that compiles, because half a loader is harder to finish than none.
#![allow(dead_code)]

use bevy::asset::io::Reader;
use bevy::asset::{Asset, AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use lpc::manifest::Pack;

#[derive(Asset, TypePath, Debug)]
pub struct PackAsset(pub Pack);

#[derive(Asset, TypePath, Debug)]
pub struct IndexSheet {
    pub width: u32,
    pub height: u32,
    /// Row-major, `width * height` long. See `lpc::manifest::decode_sample`.
    pub samples: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum LpcLoadError {
    #[error("reading asset: {0}")]
    Io(#[from] std::io::Error),
    #[error("parsing the pack manifest: {0}")]
    Manifest(#[from] postcard::Error),
    #[error("decoding an indexed sheet: {0}")]
    Image(#[from] image::ImageError),
    #[error("{0} is not a greyscale image, so its samples are not palette indices")]
    NotIndexed(String),
}

#[derive(Default, TypePath)]
pub struct PackLoader;

impl AssetLoader for PackLoader {
    type Asset = PackAsset;
    type Settings = ();
    type Error = LpcLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _context: &mut LoadContext<'_>,
    ) -> Result<PackAsset, LpcLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(PackAsset(lpc::parse_manifest(&bytes)?))
    }

    fn extensions(&self) -> &[&str] {
        &["lpc"]
    }
}

#[derive(Default, TypePath)]
pub struct IndexSheetLoader;

impl AssetLoader for IndexSheetLoader {
    type Asset = IndexSheet;
    type Settings = ();
    type Error = LpcLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<IndexSheet, LpcLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?;

        // `to_luma8` would silently average rgb into greys that index nothing; the
        // ingest only writes greyscale, so anything else is a bug to surface.
        let image::DynamicImage::ImageLuma8(grey) = decoded else {
            return Err(LpcLoadError::NotIndexed(context.path().to_string()));
        };

        Ok(IndexSheet {
            width: grey.width(),
            height: grey.height(),
            samples: grey.into_raw(),
        })
    }

    fn extensions(&self) -> &[&str] {
        &[lpc::INDEX_SHEET_EXTENSION]
    }
}

pub struct LpcAssetPlugin;

impl Plugin for LpcAssetPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<PackAsset>()
            .init_asset::<IndexSheet>()
            .init_asset_loader::<PackLoader>()
            .init_asset_loader::<IndexSheetLoader>();
    }
}
