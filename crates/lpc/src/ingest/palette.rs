//! Loading `palette_definitions/` and matching art against a ramp.
//!
//! Upstream stores colours as `<material>/<material>_<set>.json`, each file a
//! map of ramp name to a list of hex colours, alongside a `meta_<material>.json`
//! naming the set the art is actually drawn in (`default`) and the ramp within
//! it (`base`). So the body art is painted in `body/body_ulpc.json`'s `light`
//! ramp, and every other skin tone is that art with its six colours
//! substituted.
//!
//! Which is why the ingest can store an index instead of a colour: the sheets
//! really do contain exactly the base ramp and nothing else. Two details make
//! or break the match -- hex case varies within a single file (`#e4a47c` and
//! `#E4A47C` both occur), and a ramp may list the same colour twice, so the
//! lookup has to resolve to the first position rather than assume uniqueness.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::manifest::{Palette, PaletteId};

/// A material class: body, cloth, hair, eye, metal, wood, all.
pub struct Material {
    pub name: String,
    /// The ramp the source art is painted in.
    pub base: Vec<[u8; 3]>,
    /// Position of each base colour, for turning a pixel into an index.
    base_index: HashMap<[u8; 3], u8>,
    /// Ramps of this material, by `<set>` and by `<dir>.<set>` as the sheet
    /// definitions spell them.
    pub palettes: Vec<PaletteId>,
}

impl Material {
    /// The ramp position of a colour, or `None` if the art uses a colour the
    /// base ramp does not contain.
    pub fn index_of(&self, rgb: [u8; 3]) -> Option<u8> {
        self.base_index.get(&rgb).copied()
    }
}

pub struct Palettes {
    pub all: Vec<Palette>,
    pub materials: HashMap<String, Material>,
    /// `<set>` or `<dir>.<set>` as written in a definition's `recolors`,
    /// resolved to the ids it names within one material.
    by_reference: HashMap<(String, String), Vec<PaletteId>>,
    /// Ramp name to id, used to recognise a `variants` list as palette names.
    by_name: HashMap<(String, String), PaletteId>,
}

impl Palettes {
    /// Ids a definition's `recolors.palettes` entry names, for a material.
    pub fn resolve(&self, material: &str, reference: &str) -> Option<&[PaletteId]> {
        self.by_reference
            .get(&(material.to_string(), reference.to_string()))
            .map(|v| v.as_slice())
    }

    pub fn id_of(&self, material: &str, name: &str) -> Option<PaletteId> {
        self.by_name
            .get(&(material.to_string(), name.to_string()))
            .copied()
    }

    /// Whether every name in a `variants` list is a ramp of some material,
    /// and if so which material covers them all. That is the test for
    /// reducing a folder of pre-coloured files to one indexed sheet.
    pub fn material_covering(&self, names: &[String]) -> Option<String> {
        if names.is_empty() {
            return None;
        }
        self.materials
            .keys()
            .find(|material| {
                names
                    .iter()
                    .all(|name| self.id_of(material, name).is_some())
            })
            .cloned()
    }
}

fn parse_hex(hex: &str) -> Result<[u8; 3]> {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if digits.len() != 6 {
        bail!("colour {hex:?} is not six hex digits");
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16);
    Ok([
        byte(0).with_context(|| format!("colour {hex:?}"))?,
        byte(2).with_context(|| format!("colour {hex:?}"))?,
        byte(4).with_context(|| format!("colour {hex:?}"))?,
    ])
}

/// Reads every palette under `root/palette_definitions`.
pub fn load(root: &Path) -> Result<Palettes> {
    let dir = root.join("palette_definitions");
    let mut all = Vec::new();
    let mut materials = HashMap::new();
    let mut by_reference: HashMap<(String, String), Vec<PaletteId>> = HashMap::new();
    let mut by_name = HashMap::new();

    // Sorted so palette ids are stable across runs and across machines;
    // read_dir order is not.
    let mut material_dirs: Vec<_> = std::fs::read_dir(&dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.path())
        .collect();
    material_dirs.sort();

    for material_dir in material_dirs {
        let material = material_dir
            .file_name()
            .and_then(|n| n.to_str())
            .context("material directory has no name")?
            .to_string();

        let meta_path = material_dir.join(format!("meta_{material}.json"));
        let meta: serde_json::Value = serde_json::from_slice(
            &std::fs::read(&meta_path)
                .with_context(|| format!("reading {}", meta_path.display()))?,
        )?;
        let base_set = meta["default"].as_str().unwrap_or("ulpc").to_string();
        let base_ramp = meta["base"].as_str().map(str::to_string);

        let mut sets: Vec<_> = std::fs::read_dir(&material_dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|e| e == "json")
                    && !p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("meta_"))
            })
            .collect();
        sets.sort();

        let mut base = Vec::new();
        let mut ids_for_material = Vec::new();

        for set_path in sets {
            // `body/body_ulpc.json` is set `ulpc` of material `body`.
            let stem = set_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            let set = stem
                .strip_prefix(&format!("{material}_"))
                .unwrap_or(stem)
                .to_string();

            let ramps: HashMap<String, Vec<String>> = serde_json::from_slice(
                &std::fs::read(&set_path)
                    .with_context(|| format!("reading {}", set_path.display()))?,
            )?;

            let mut names: Vec<_> = ramps.keys().cloned().collect();
            names.sort();

            let mut ids = Vec::new();
            for name in names {
                let ramp = ramps[&name]
                    .iter()
                    .map(|hex| parse_hex(hex))
                    .collect::<Result<Vec<_>>>()
                    .with_context(|| format!("ramp {name:?} in {}", set_path.display()))?;

                if set == base_set && Some(&name) == base_ramp.as_ref() {
                    base = ramp.clone();
                }

                let id = all.len() as PaletteId;
                all.push(Palette {
                    id,
                    material: material.clone(),
                    name: name.clone(),
                    ramp,
                });
                by_name.entry((material.clone(), name)).or_insert(id);
                ids.push(id);
                ids_for_material.push(id);
            }

            // A definition writes either `ulpc` or `all.lpcr`; register both
            // spellings against every material so `resolve` needs no rules.
            by_reference.insert((material.clone(), set.clone()), ids.clone());
            by_reference.insert((material.clone(), format!("{material}.{set}")), ids.clone());
            for other in ["body", "cloth", "hair", "eye", "metal", "wood", "all"] {
                by_reference
                    .entry((other.to_string(), format!("{material}.{set}")))
                    .or_insert_with(|| ids.clone());
            }
        }

        if base.is_empty() {
            bail!(
                "material {material:?} names base ramp {base_ramp:?} in set {base_set:?}, \
                 but no such ramp exists -- indexed sheets for it cannot be built"
            );
        }

        let mut base_index = HashMap::new();
        for (position, rgb) in base.iter().enumerate() {
            // A ramp may repeat a colour; the first position wins so the
            // mapping is deterministic.
            base_index.entry(*rgb).or_insert(position as u8);
        }

        materials.insert(
            material.clone(),
            Material {
                name: material,
                base,
                base_index,
                palettes: ids_for_material,
            },
        );
    }

    Ok(Palettes {
        all,
        materials,
        by_reference,
        by_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses_either_case() {
        assert_eq!(parse_hex("#e4a47c").unwrap(), [0xe4, 0xa4, 0x7c]);
        assert_eq!(parse_hex("#E4A47C").unwrap(), [0xe4, 0xa4, 0x7c]);
        assert_eq!(parse_hex("E4A47C").unwrap(), [0xe4, 0xa4, 0x7c]);
    }

    #[test]
    fn hex_rejects_short_input() {
        assert!(parse_hex("#fff").is_err());
        assert!(parse_hex("").is_err());
    }
}
