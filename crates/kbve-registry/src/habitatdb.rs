//! `docs/habitatdb` as a `HabitatRegistry`: what lives and grows in each
//! biome -- its lawn, its tufts, its trees and its meadows -- as the game lays
//! and paints it, where `grounddb` says what the biome is made of.
//!
//! Loud about a row it cannot read, as every table is: a lawn short a tone is
//! one the painter would index past.

use kbve_proto::kbve::common::v1::Color;
use kbve_proto::kbve::map::v1::{
    Biome, Flora, FlowerWeight, GroundRegistry, Habitat, HabitatRegistry, Lawn, SeasonTint,
};

use crate::front::Front;
use crate::mapdb::colour;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows};

/// Tones of grass, and of a tuft.
const GRASS_TONES: usize = 3;
const TUFT_TONES: usize = 5;

/// Reads every row in `docs/habitatdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<HabitatRegistry, Fault> {
    let mut habitats = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::nested(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        habitats.push(reflect::row("kbve.map.v1.Habitat", hand, &name, &text)?);
    }
    habitats.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(HabitatRegistry {
        meta: Some(meta("docs/habitatdb")),
        habitats,
    })
}

/// One row as a habitat.
pub fn read_row(name: &str, row: &Front) -> Result<Habitat, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let share = |key: &str| -> Result<f32, Fault> {
        let said = row
            .float(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        if !(0.0..=1.0).contains(&said) {
            return Err(Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("{said} is not a share from nought to one"),
            ));
        }
        Ok(said as f32)
    };
    let ramp = |key: &str, tones: usize| -> Result<Vec<Color>, Fault> {
        let ramp: Vec<Color> = (0..tones)
            .map(|at| colour(name, row, &format!("{key}.{at}")))
            .collect::<Result<_, _>>()?;
        if row.get(&format!("{key}.{tones}")).is_some() {
            return Err(Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("more than {tones} tones"),
            ));
        }
        Ok(ramp)
    };
    let tint = |season: &str| -> Result<SeasonTint, Fault> {
        Ok(SeasonTint {
            toward: Some(colour(name, row, &format!("{season}.toward"))?),
            mix: share(&format!("{season}.mix"))?,
        })
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    let mut flowers = Vec::new();
    while let Some(item) = row.get(&format!("flora.flowers.{}.item", flowers.len())) {
        let at = flowers.len();
        let weight = row
            .float(&format!("flora.flowers.{at}.weight"))
            .ok_or_else(|| {
                Fault::Missing(name.to_string(), format!("flora.flowers.{at}.weight"))
            })?;
        if weight <= 0.0 {
            return Err(Fault::Malformed(
                name.to_string(),
                format!("flora.flowers.{at}.weight"),
                format!("{weight} is no weight"),
            ));
        }
        flowers.push(FlowerWeight {
            item: item.to_string(),
            weight: weight as f32,
        });
    }

    Ok(Habitat {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        biome: coded!(Biome, "BIOME", name, "biome", &want("biome")?)?,
        ground: want("ground")?,
        lawn: Some(Lawn {
            grass: ramp("lawn.grass", GRASS_TONES)?,
            dry: Some(colour(name, row, "lawn.dry")?),
            dry_tip: Some(colour(name, row, "lawn.dry_tip")?),
            dry_mark: share("lawn.dry_mark")?,
            tufts: ramp("lawn.tufts", TUFT_TONES)?,
            tuft_share: share("lawn.tuft_share")?,
            spring: Some(tint("lawn.spring")?),
            autumn: Some(tint("lawn.autumn")?),
            winter: Some(tint("lawn.winter")?),
        }),
        flora: Some(Flora {
            tree_share: share("flora.tree_share")?,
            upright_share: share("flora.upright_share")?,
            meadow_mark: share("flora.meadow_mark")?,
            flowers,
        }),
    })
}

/// A biome is one habitat's at most, and every habitat stands on a ground
/// that is.
pub fn check(habitats: &HabitatRegistry, grounds: &GroundRegistry) -> Result<(), Fault> {
    for (at, habitat) in habitats.habitats.iter().enumerate() {
        if let Some(first) = habitats.habitats[..at]
            .iter()
            .find(|earlier| earlier.biome == habitat.biome)
        {
            return Err(Fault::Malformed(
                habitat.r#ref.clone(),
                "biome".into(),
                format!("{} is {}'s already", habitat.biome, first.r#ref),
            ));
        }
        if !grounds
            .grounds
            .iter()
            .any(|ground| ground.r#ref == habitat.ground)
        {
            return Err(Fault::Malformed(
                habitat.r#ref.clone(),
                "ground".into(),
                format!("no docs/grounddb row {}", habitat.ground),
            ));
        }
    }
    Ok(())
}
