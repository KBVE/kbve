//! Turning the three on-disk sheet shapes into one.
//!
//! Nothing upstream records which shape a folder is in, so it is inferred from
//! the filenames. A folder holding `walk.png`, `hurt.png`, ... is one asset's
//! animations. A folder holding `walk/`, `hurt/`, ... is the same thing with a
//! colour chosen one level deeper. A folder holding `red.png`, `longsword.png`
//! is one tall sheet per colour, every animation stacked vertically. The
//! discriminator is [`ANIM_FILE_STEMS`]: a name is either an animation or it
//! is a colour, and there is no third case.
//!
//! All three come out the same way -- one file per animation, per body type,
//! per colour -- so the game only ever implements the simple shape.
//!
//! Colour is dropped wherever it can be. When an asset's variants are palette
//! ramps, one file is enough: each pixel is replaced by its position in that
//! ramp, and the other colours are recovered at draw time by substituting a
//! different ramp. That is what takes 88,000 source files down to ~11,000, and
//! it is also what makes tinting an item by rarity free later.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::{ImageBuffer, Luma, RgbaImage};

use crate::ingest::palette::Palettes;
use crate::layout::{ANIM_FILE_STEMS, Anim, FRAME_SIZE};
use crate::manifest::{
    CHANNEL_SHIFT, LITERAL_CHANNEL, MAX_EXTRAS, Sheet, SheetId, SheetKind, TRANSPARENT,
};

/// How a source folder stores its sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `<dir>/walk.png` -- one file per animation.
    PerAnimation,
    /// `<dir>/walk/red.png` -- one file per animation per colour.
    PerAnimationVariant,
    /// `<dir>/red.png` -- one tall file per colour, every animation stacked.
    Universal,
}

/// Inspects a source folder and says which shape it is in.
pub fn shape_of(dir: &Path) -> Option<Shape> {
    let entries: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .collect();
    let is_anim = |name: &str| ANIM_FILE_STEMS.contains(&name);

    let mut has_anim_file = false;
    let mut has_anim_dir = false;
    let mut has_other_file = false;
    for entry in &entries {
        let path = entry.path();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if path.is_dir() {
            has_anim_dir |= is_anim(&stem);
        } else if path.extension().is_some_and(|e| e == "png") {
            if is_anim(&stem) {
                has_anim_file = true;
            } else {
                has_other_file = true;
            }
        }
    }

    // Checked in this order because one mixed folder exists upstream
    // (`hair/curls_large/adult`, which holds both an animation file and two
    // named halves); treating it as per-animation loses the least.
    if has_anim_file {
        Some(Shape::PerAnimation)
    } else if has_anim_dir {
        Some(Shape::PerAnimationVariant)
    } else if has_other_file {
        Some(Shape::Universal)
    } else {
        None
    }
}

/// Where one (animation, colour) lives in the source tree.
pub struct Source {
    pub path: PathBuf,
    /// Row within the file the animation starts at. Non-zero only for a
    /// universal sheet, where every animation shares one image.
    pub row_offset: u32,
}

/// Resolves the source image for an animation and colour within a folder.
pub fn source_for(dir: &Path, shape: Shape, anim: Anim, variant: &str) -> Option<Source> {
    let stem = anim.file_stem();
    match shape {
        Shape::PerAnimation => {
            let path = dir.join(format!("{stem}.png"));
            path.is_file().then_some(Source {
                path,
                row_offset: 0,
            })
        }
        Shape::PerAnimationVariant => {
            let path = dir.join(stem).join(format!("{variant}.png"));
            path.is_file().then_some(Source {
                path,
                row_offset: 0,
            })
        }
        Shape::Universal => {
            let path = dir.join(format!("{variant}.png"));
            path.is_file().then_some(Source {
                path,
                row_offset: anim.config().row,
            })
        }
    }
}

/// The pixels of one animation, cut out of whatever file holds it.
pub struct Cutout {
    pub rgba: RgbaImage,
    pub columns: u32,
    pub rows: u32,
    /// Set when the cut covers the entire source file, so a sheet that cannot
    /// be reduced to palette indices can be copied byte for byte instead of
    /// re-encoded.
    ///
    /// This matters more than it sounds. Upstream stores its art as 8-bit
    /// colormap pngs; decoding to rgba and writing it back out inflates the
    /// same pixels roughly fivefold, which turned the pack's non-indexed half
    /// into 408 MB. Copying keeps upstream's encoding intact.
    pub whole_source: Option<PathBuf>,
}

/// Reads an animation's frames out of a source image.
///
/// Returns `None` when the source is too small to contain them. That happens
/// legitimately -- plenty of sheets stop at climb, and a 12-column sheet
/// cannot hold the 13-frame shoot cycle -- and the caller drops the animation
/// from the asset's coverage rather than emitting a truncated one.
pub fn cut(source: &Source, anim: Anim) -> Result<Option<Cutout>> {
    let config = anim.config();
    let image = image::open(&source.path)
        .with_context(|| format!("decoding {}", source.path.display()))?
        .to_rgba8();

    let columns = config.frames();
    let rows = config.rows;
    let need_x = columns * FRAME_SIZE;
    let need_y = (source.row_offset + rows) * FRAME_SIZE;
    if image.width() < need_x || image.height() < need_y {
        return Ok(None);
    }

    let whole_source =
        (image.width() == need_x && image.height() == rows * FRAME_SIZE && source.row_offset == 0)
            .then(|| source.path.clone());

    let top = source.row_offset * FRAME_SIZE;
    let mut out = RgbaImage::new(need_x, rows * FRAME_SIZE);
    for y in 0..rows * FRAME_SIZE {
        for x in 0..need_x {
            out.put_pixel(x, y, *image.get_pixel(x, top + y));
        }
    }
    Ok(Some(Cutout {
        rgba: out,
        columns,
        rows,
        whole_source,
    }))
}

/// Replaces every pixel with the channel and ramp position it came from.
///
/// `ramps` is one lookup per channel, in channel order. A colour in more than
/// one ramp is attributed to the earliest channel that contains it, which is
/// what makes the result independent of pixel order -- several ramps share
/// pure black, and without a fixed rule the same art would index differently
/// between runs.
///
/// A colour-to-ramp-position lookup, one per tintable channel.
pub type Ramp = HashMap<[u8; 3], u8>;

/// An indexed sheet and the literal colours it had to keep alongside its ramps.
pub type Indexed = (ImageBuffer<Luma<u8>, Vec<u8>>, Vec<[u8; 3]>);

/// A colour outside every ramp is kept literally rather than rejected, up to
/// [`MAX_EXTRAS`] distinct ones per sheet. Past that the sheet is not really
/// ramped art and `None` sends it down the rgba path intact.
pub fn to_indexed(cutout: &Cutout, ramps: &[Ramp]) -> Option<Indexed> {
    if ramps.is_empty() {
        return None;
    }
    let mut out = ImageBuffer::<Luma<u8>, Vec<u8>>::new(cutout.rgba.width(), cutout.rgba.height());
    let mut extras: Vec<[u8; 3]> = Vec::new();

    for (x, y, pixel) in cutout.rgba.enumerate_pixels() {
        let [r, g, b, a] = pixel.0;
        let sample = if a == 0 {
            TRANSPARENT
        } else {
            // Any partially transparent pixel is treated as opaque. Verified
            // against the catalogue: the art is hard-edged, with no
            // antialiasing to lose.
            let rgb = [r, g, b];
            match ramps
                .iter()
                .enumerate()
                .find_map(|(channel, ramp)| Some((channel, *ramp.get(&rgb)?)))
            {
                Some((channel, position)) => ((channel as u8) << CHANNEL_SHIFT) | position,
                None => {
                    let position = match extras.iter().position(|e| *e == rgb) {
                        Some(position) => position,
                        None if extras.len() < MAX_EXTRAS => {
                            extras.push(rgb);
                            extras.len() - 1
                        }
                        None => return None,
                    };
                    ((LITERAL_CHANNEL as u8) << CHANNEL_SHIFT) | position as u8
                }
            }
        };
        out.put_pixel(x, y, Luma([sample]));
    }
    Some((out, extras))
}

/// Sheets written so far, deduplicated by output path.
///
/// Definitions reuse source folders heavily -- every body type of a mask may
/// point at the same `adult/` directory -- so without this the same image is
/// decoded, converted and written once per reference.
#[derive(Default)]
pub struct SheetWriter {
    pub sheets: Vec<Sheet>,
    by_path: HashMap<String, SheetId>,
}

/// Everything about a sheet except its pixels, which arrive as a closure so
/// they are only produced when the path turns out to be new.
pub struct SheetSpec {
    pub path: String,
    pub kind: SheetKind,
    pub columns: u32,
    pub rows: u32,
    pub extras: Vec<[u8; 3]>,
}

impl SheetWriter {
    /// Records a sheet, writing the file only the first time its path is seen.
    pub fn add(
        &mut self,
        out_root: &Path,
        spec: SheetSpec,
        write: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<SheetId> {
        let SheetSpec {
            path,
            kind,
            columns,
            rows,
            extras,
        } = spec;
        if let Some(id) = self.by_path.get(&path) {
            return Ok(*id);
        }
        let full = out_root.join(&path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write(&full).with_context(|| format!("writing {}", full.display()))?;

        let id = self.sheets.len() as SheetId;
        self.sheets.push(Sheet {
            id,
            path: path.clone(),
            kind,
            columns,
            rows,
            extras,
        });
        self.by_path.insert(path, id);
        Ok(id)
    }
}

/// The ramp an asset's art is painted in, as a colour-to-position lookup.
///
/// `name` is the definition's own `base` override where it has one; otherwise
/// the material's default base is used. A folder of pre-coloured files passes
/// the variant it is taking as its base, because in that case the variant
/// names *are* palette names and the art is painted in one of its own ramps.
pub fn ramp_lookup(palettes: &Palettes, material: &str, name: Option<&str>) -> Option<Ramp> {
    let colours = match name {
        Some(name) => {
            let id = palettes.id_of(material, name)?;
            palettes.all.get(id as usize)?.ramp.clone()
        }
        None => palettes.materials.get(material)?.base.clone(),
    };
    let mut lookup = HashMap::new();
    for (position, rgb) in colours.iter().enumerate() {
        // A ramp may repeat a colour; the first position wins so the mapping
        // is deterministic.
        lookup.entry(*rgb).or_insert(position as u8);
    }
    Some(lookup)
}

/// The palette id an art's base ramp corresponds to, for defaulting a colour.
pub fn base_palette(
    palettes: &Palettes,
    material: &str,
    name: Option<&str>,
) -> Option<crate::manifest::PaletteId> {
    match name {
        Some(name) => palettes.id_of(material, name),
        None => {
            let base = &palettes.materials.get(material)?.base;
            palettes
                .all
                .iter()
                .find(|p| p.material == material && &p.ramp == base)
                .map(|p| p.id)
        }
    }
}
