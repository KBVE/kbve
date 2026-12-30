//! Reading `sheet_definitions/`.
//!
//! One json file per selectable thing, ~650 of them under ten category
//! directories. A definition names its layers (`layer_1`, `layer_2`, ... up to
//! `layer_8`), each with a draw order and one source path per body type, and
//! says how it is coloured: either `recolors`, naming a material class and the
//! palette sets it may use, or `variants`, listing pre-coloured filenames.
//! The two are mutually exclusive across the whole catalogue.
//!
//! `meta_*.json` files sit alongside and hold shared defaults rather than an
//! asset; they are skipped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::layout::Anim;
use crate::manifest::BodyType;

/// The `credits` entry upstream attaches to each source path. Carried through
/// verbatim: the licences require attribution, so dropping a field here is a
/// licence problem, not a cosmetic one.
#[derive(Deserialize, Debug, Clone)]
pub struct Credit {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub licenses: Vec<String>,
    #[serde(default)]
    pub urls: Vec<String>,
}

/// One independently tintable part of an asset.
///
/// Most assets have exactly one: a shirt is cloth, a sword blade is metal. But
/// 40 of them name several -- leather armour is a cloth body with a metal belt
/// -- and each part recolours separately. Upstream writes the single case as a
/// flat object and the multi case as `color_1`, `color_2`, ..., so both are
/// parsed into this and the single case is just a list of one.
#[derive(Debug, Clone)]
pub struct Recolor {
    pub material: String,
    /// Ramp the art for this part is painted in, when it is not the
    /// material's own default base.
    pub base: Option<String>,
    pub palettes: Vec<String>,
}

fn parse_recolors(value: &serde_json::Value) -> Vec<Recolor> {
    let Some(object) = value.as_object() else {
        return Vec::new();
    };
    let one = |v: &serde_json::Value| -> Option<Recolor> {
        let material = v.get("material")?.as_str()?.to_string();
        Some(Recolor {
            material,
            base: v.get("base").and_then(|b| b.as_str()).map(str::to_string),
            palettes: v
                .get("palettes")
                .and_then(|p| p.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|p| p.as_str())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        })
    };

    if object.contains_key("material") {
        return one(value).into_iter().collect();
    }
    // `color_1`, `color_2`, ... in order: the key order decides which channel
    // a pixel is attributed to, and that must not depend on map iteration.
    let mut keys: Vec<&String> = object.keys().collect();
    keys.sort();
    keys.into_iter().filter_map(|k| one(&object[k])).collect()
}

/// A definition as it appears on disk.
#[derive(Debug, Clone)]
pub struct Definition {
    /// Path under `sheet_definitions/` without extension. The stable identity
    /// an asset id is derived from.
    pub key: String,
    /// First path segment: body, hair, torso, weapons, ...
    pub category: String,
    pub name: String,
    pub type_name: String,
    pub animations: Vec<Anim>,
    pub recolors: Vec<Recolor>,
    pub variants: Vec<String>,
    pub layers: Vec<DefLayer>,
    pub credits: Vec<Credit>,
    /// Head names this definition is the art for, when it was expanded from a
    /// `${head}` path template. Empty for everything else.
    pub head_match: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DefLayer {
    pub z: i32,
    /// Source path prefix per body type, relative to `spritesheets/`.
    pub paths: BTreeMap<BodyType, String>,
}

/// Animations assumed when a definition omits the list, matching the
/// generator's `ANIMATION_DEFAULTS`.
const ANIMATION_DEFAULTS: [Anim; 6] = [
    Anim::Spellcast,
    Anim::Thrust,
    Anim::Walk,
    Anim::Slash,
    Anim::Shoot,
    Anim::Hurt,
];

/// Expands a `${head}` path template into one definition per head shape.
///
/// Twelve definitions -- the faces and expressions -- are drawn per head
/// rather than once, and upstream writes that as a path variable plus a table
/// mapping each head's display name to a path segment. Several heads share a
/// segment, so `Human_Male` and `Human_Male_Small` both resolve to `male/` and
/// become one definition that matches either.
///
/// Expanding here rather than at runtime keeps the manifest's model intact: an
/// asset still has one path per body type, and the only new idea the game has
/// to hold is that some assets are only valid beside a particular head.
fn expand_head_template(definition: Definition, replace: &serde_json::Value) -> Vec<Definition> {
    let Some(table) = replace.get("head").and_then(|v| v.as_object()) else {
        return vec![definition];
    };

    // Segment to the head names that select it, in a stable order.
    let mut by_segment: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (head_name, segment) in table {
        let Some(segment) = segment.as_str() else {
            continue;
        };
        by_segment
            .entry(segment.to_string())
            .or_default()
            .push(head_name.clone());
    }

    by_segment
        .into_iter()
        .map(|(segment, heads)| {
            let layers = definition
                .layers
                .iter()
                .map(|layer| DefLayer {
                    z: layer.z,
                    paths: layer
                        .paths
                        .iter()
                        .map(|(body, path)| (*body, path.replace("${head}", &segment)))
                        .collect(),
                })
                .collect();
            Definition {
                // Suffixed so each expansion is its own stable id. `#` cannot
                // occur in a path, so the key stays unambiguous.
                key: format!("{}#{segment}", definition.key),
                layers,
                head_match: heads,
                ..definition.clone()
            }
        })
        .collect()
}

fn parse_one(path: &Path, key: String) -> Result<Option<Definition>> {
    let raw: serde_json::Value = serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
    )?;
    let object = raw.as_object().context("definition is not a json object")?;

    let category = key.split('/').next().unwrap_or_default().to_string();

    let mut layers = Vec::new();
    // `layer_1`..`layer_8`, in order. A gap would silently reorder the stack,
    // so they are collected by index rather than by iterating the map.
    for n in 1..=8 {
        let Some(layer) = object
            .get(&format!("layer_{n}"))
            .and_then(|v| v.as_object())
        else {
            continue;
        };
        let z = layer.get("zPos").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let mut paths = BTreeMap::new();
        for (body_key, value) in layer {
            let (Some(body), Some(path)) = (BodyType::from_key(body_key), value.as_str()) else {
                // `zPos`, `custom_animation` and the occasional `is_mask` are
                // not body types.
                continue;
            };
            paths.insert(body, path.trim_end_matches('/').to_string());
        }
        if !paths.is_empty() {
            layers.push(DefLayer { z, paths });
        }
    }

    if layers.is_empty() {
        return Ok(None);
    }

    let animations = match object.get("animations").and_then(|v| v.as_array()) {
        Some(list) => list
            .iter()
            .filter_map(|v| v.as_str())
            .filter_map(Anim::from_key)
            .collect(),
        None => ANIMATION_DEFAULTS.to_vec(),
    };

    let definition = Definition {
        key,
        category,
        name: object
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unnamed")
            .to_string(),
        type_name: object
            .get("type_name")
            .and_then(|v| v.as_str())
            .unwrap_or("misc")
            .to_string(),
        animations,
        recolors: object
            .get("recolors")
            .map(parse_recolors)
            .unwrap_or_default(),
        variants: object
            .get("variants")
            .and_then(|v| v.as_array())
            .map(|list| {
                let mut seen = Vec::new();
                for name in list.iter().filter_map(|v| v.as_str()) {
                    // A few lists repeat a name; duplicates would become
                    // duplicate variant slots pointing at one file.
                    if !seen.iter().any(|s: &String| s == name) {
                        seen.push(name.to_string());
                    }
                }
                seen
            })
            .unwrap_or_default(),
        credits: object
            .get("credits")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default(),
        layers,
        head_match: Vec::new(),
    };

    Ok(Some(definition))
}

/// Reads every definition under `root/sheet_definitions`, sorted by key so
/// asset ids are stable run to run.
pub fn load(root: &Path) -> Result<Vec<Definition>> {
    let dir = root.join("sheet_definitions");
    let mut paths: Vec<PathBuf> = walkdir::WalkDir::new(&dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter(|p| {
            // meta_*.json holds category defaults, not an asset.
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("meta_"))
        })
        .collect();
    paths.sort();

    let mut definitions = Vec::new();
    for path in paths {
        let key = path
            .strip_prefix(&dir)?
            .with_extension("")
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(definition) = parse_one(&path, key)? {
            // A path template yields several definitions, one per head shape.
            let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
            match raw.get("replace_in_path") {
                Some(replace) => definitions.extend(expand_head_template(definition, replace)),
                None => definitions.push(definition),
            }
        }
    }
    Ok(definitions)
}
