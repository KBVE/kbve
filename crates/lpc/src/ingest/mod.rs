//! Building a pack from an upstream checkout.
//!
//! One pass over the sheet definitions. For each one, work out how its art is
//! stored, cut every animation out of it, reduce it to palette indices where
//! the colours allow, and write the result. What comes out is a manifest plus
//! a tree of small pngs -- about 27 MB against the source tree's 367 MB.
//!
//! The pass is deliberately forgiving about missing art and strict about wrong
//! art. Upstream references ~110 directories that do not exist and ships many
//! sheets that stop short of the longer animations, so a missing file narrows
//! an asset's coverage and is reported. A file that exists but does not match
//! the ramp it claims is different: it means the ingest has misread the data,
//! so the sheet is kept as rgba and counted, and a run that does that a lot is
//! a run to investigate.

pub mod defs;
pub mod emit;
pub mod palette;
pub mod sheets;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};

use crate::layout::Anim;
use crate::manifest::{Asset, BodyType, Channel, Layer, Pack, PaletteId, SheetKind, SheetRef};
use sheets::SheetWriter;

/// Counters worth seeing at the end of a run.
#[derive(Default, Debug)]
pub struct Report {
    pub assets: usize,
    pub sheets_indexed: usize,
    pub sheets_rgba: usize,
    pub missing_dirs: Vec<String>,
    pub unmatched_ramp: Vec<String>,
    pub dropped_animations: usize,
    pub skipped_assets: Vec<String>,
    /// Assets that ended up covering each animation. This is what decides
    /// which animations the game can actually ship: an animation only a
    /// handful of assets cover will leave most characters unable to play it.
    pub coverage: BTreeMap<&'static str, usize>,
}

/// A channel worked out for one definition, before it becomes a
/// [`Channel`] in the manifest. Carries the ramp lookup too, which the
/// manifest has no use for but every sheet of the asset needs.
struct ChannelPlan {
    material: String,
    ramp: sheets::Ramp,
    palettes: Vec<PaletteId>,
    default: PaletteId,
}

/// Which definitions to build. A prefix filter keeps the edit-run-look loop
/// short: the whole catalogue takes minutes, one armour set takes a second,
/// and both exercise identical code.
pub struct Options {
    pub only: Vec<String>,
    /// Also write a readable copy of the manifest beside the binary one.
    pub debug_ron: bool,
}

impl Options {
    fn wants(&self, key: &str) -> bool {
        self.only.is_empty() || self.only.iter().any(|prefix| key.starts_with(prefix))
    }
}

pub fn run(source: &Path, out_root: &Path, options: &Options) -> Result<(Pack, Report)> {
    let palettes = palette::load(source).context("loading palette definitions")?;
    let definitions = defs::load(source).context("loading sheet definitions")?;
    let spritesheets = source.join("spritesheets");

    let mut report = Report::default();
    let mut writer = SheetWriter::default();
    let mut assets = Vec::new();
    let mut credits = Vec::new();

    for definition in &definitions {
        if !options.wants(&definition.key) {
            continue;
        }

        // Colouring decides everything downstream: whether one file covers
        // every colour, or whether each colour is its own file.
        //
        // Two routes reach the same place. A definition with `recolors` names
        // its tintable parts outright. A definition with `variants` may still
        // be reducible, if every variant name happens to be a palette ramp --
        // and for 133 of the 223 variant definitions it does, which is most of
        // what keeps the pack small.
        let channels: Vec<ChannelPlan> = if !definition.recolors.is_empty() {
            definition
                .recolors
                .iter()
                .filter_map(|recolor| {
                    let ramp =
                        sheets::ramp_lookup(&palettes, &recolor.material, recolor.base.as_deref())?;
                    let default = sheets::base_palette(
                        &palettes,
                        &recolor.material,
                        recolor.base.as_deref(),
                    )?;
                    let mut ids = Vec::new();
                    for reference in &recolor.palettes {
                        if let Some(found) = palettes.resolve(&recolor.material, reference) {
                            ids.extend_from_slice(found);
                        }
                    }
                    ids.sort_unstable();
                    ids.dedup();
                    Some(ChannelPlan {
                        material: recolor.material.clone(),
                        ramp,
                        palettes: ids,
                        default,
                    })
                })
                .collect()
        } else if let Some(material) = palettes.material_covering(&definition.variants) {
            let base = definition.variants.first().map(String::as_str);
            match (
                sheets::ramp_lookup(&palettes, &material, base),
                sheets::base_palette(&palettes, &material, base),
            ) {
                (Some(ramp), Some(default)) => {
                    let ids = definition
                        .variants
                        .iter()
                        .filter_map(|n| palettes.id_of(&material, n))
                        .collect();
                    vec![ChannelPlan {
                        material,
                        ramp,
                        palettes: ids,
                        default,
                    }]
                }
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let indexed = !channels.is_empty();
        let ramps: Vec<_> = channels.iter().map(|c| c.ramp.clone()).collect();
        let variants: Vec<String> = if definition.variants.is_empty() {
            vec![String::new()]
        } else if indexed {
            // The art is painted in one of its own ramps, so one file stands
            // in for all of them.
            vec![definition.variants[0].clone()]
        } else {
            definition.variants.clone()
        };

        let mut layers = Vec::new();
        let mut covered_anims: Option<BTreeSet<Anim>> = None;
        let mut covered_bodies: Option<BTreeSet<BodyType>> = None;

        for def_layer in &definition.layers {
            let mut refs = Vec::new();
            let mut layer_anims = BTreeSet::new();
            let mut layer_bodies = BTreeSet::new();

            for (body, relative) in &def_layer.paths {
                let dir = spritesheets.join(relative);
                let Some(shape) = sheets::shape_of(&dir) else {
                    report.missing_dirs.push(relative.clone());
                    continue;
                };

                for anim in &definition.animations {
                    for (slot, variant) in variants.iter().enumerate() {
                        let Some(source_ref) = sheets::source_for(&dir, shape, *anim, variant)
                        else {
                            continue;
                        };
                        let Some(cutout) = sheets::cut(&source_ref, *anim)? else {
                            report.dropped_animations += 1;
                            continue;
                        };

                        // Indexed where the ramp covers the art, rgba where it
                        // does not. Per sheet rather than per asset, because a
                        // few assets mix hand-painted detail into ramped art.
                        let as_index = sheets::to_indexed(&cutout, &ramps);
                        let kind = if as_index.is_some() {
                            SheetKind::Indexed
                        } else {
                            SheetKind::Rgba
                        };
                        let extras = as_index
                            .as_ref()
                            .map(|(_, e)| e.clone())
                            .unwrap_or_default();
                        if as_index.is_none() && indexed {
                            report.unmatched_ramp.push(format!(
                                "{} ({})",
                                source_ref.path.display(),
                                anim.key()
                            ));
                        }

                        // Indexed sheets carry `.lsi` so the game can register a
                        // loader for them that does not also claim every
                        // ordinary png in the tree. The bytes inside are still
                        // a greyscale png; only the extension differs.
                        let extension = match kind {
                            SheetKind::Indexed => "lsi",
                            SheetKind::Rgba => "png",
                        };
                        let name = if indexed || variant.is_empty() {
                            format!("sheets/{relative}/{}.{extension}", anim.key())
                        } else {
                            format!("sheets/{relative}/{variant}/{}.{extension}", anim.key())
                        };

                        let rgba = cutout.rgba.clone();
                        let verbatim = cutout.whole_source.clone();
                        let id = writer.add(
                            out_root,
                            sheets::SheetSpec {
                                path: name,
                                kind,
                                columns: cutout.columns,
                                rows: cutout.rows,
                                extras,
                            },
                            move |path| match as_index {
                                Some((image, _)) => {
                                    image.save_with_format(path, image::ImageFormat::Png)?;
                                    Ok(())
                                }
                                // Copying beats re-encoding: the source is a
                                // colormap png and `image` would write back
                                // rgba, several times the size for identical
                                // pixels.
                                None => match verbatim {
                                    Some(source) => {
                                        std::fs::copy(source, path)?;
                                        Ok(())
                                    }
                                    None => {
                                        rgba.save_with_format(path, image::ImageFormat::Png)?;
                                        Ok(())
                                    }
                                },
                            },
                        )?;
                        match kind {
                            SheetKind::Indexed => report.sheets_indexed += 1,
                            SheetKind::Rgba => report.sheets_rgba += 1,
                        }

                        refs.push(SheetRef {
                            body_type: *body,
                            anim: *anim,
                            variant: slot as u16,
                            sheet: id,
                        });
                        layer_anims.insert(*anim);
                        layer_bodies.insert(*body);
                    }
                }
            }

            if refs.is_empty() {
                continue;
            }

            layers.push(Layer {
                z: def_layer.z,
                channels: channels
                    .iter()
                    .map(|c| Channel {
                        material: c.material.clone(),
                        palettes: c.palettes.clone(),
                        default: c.default,
                    })
                    .collect(),
                variants: if indexed {
                    vec![String::new()]
                } else {
                    variants.clone()
                },
                sheets: refs,
            });

            // An asset is only usable where *every* layer is present -- a
            // breastplate whose arm layer is missing for a body type would
            // render as a floating torso.
            covered_anims = Some(match covered_anims {
                Some(existing) => &existing & &layer_anims,
                None => layer_anims,
            });
            covered_bodies = Some(match covered_bodies {
                Some(existing) => &existing & &layer_bodies,
                None => layer_bodies,
            });
        }

        let animations: Vec<Anim> = covered_anims.unwrap_or_default().into_iter().collect();
        let body_types: Vec<BodyType> = covered_bodies.unwrap_or_default().into_iter().collect();
        if layers.is_empty() || animations.is_empty() || body_types.is_empty() {
            report.skipped_assets.push(definition.key.clone());
            continue;
        }

        credits.extend(definition.credits.iter().cloned());
        assets.push(Asset {
            id: assets.len() as u32,
            key: definition.key.clone(),
            name: definition.name.clone(),
            category: definition.category.clone(),
            type_name: definition.type_name.clone(),
            layers,
            animations,
            body_types,
            head_match: definition.head_match.clone(),
        });
    }

    report.assets = assets.len();
    for asset in &assets {
        for anim in &asset.animations {
            *report.coverage.entry(anim.key()).or_default() += 1;
        }
    }

    let pack = Pack {
        frame_size: crate::FRAME_SIZE,
        palettes: palettes.all,
        sheets: writer.sheets,
        assets,
    };
    emit::write_manifest(out_root, &pack, options.debug_ron)?;
    emit::write_credits(out_root, &credits)?;
    Ok((pack, report))
}
