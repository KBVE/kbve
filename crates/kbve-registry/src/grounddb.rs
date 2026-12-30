//! `docs/grounddb` as a `GroundRegistry`: what each biome's ground is made of
//! -- its rock and earth, the stones it sheds, how a face cut into it reads --
//! as the game paints it and `tools/kit` grows it.
//!
//! Loud about a row it cannot read, as every table is: a ground short a tone
//! is one the painter would index past.

use kbve_proto::kbve::common::v1::Color;
use kbve_proto::kbve::map::v1::{Biome, FaceBand, FaceLayer, Ground, GroundRegistry, StoneRecipe};

use crate::front::Front;
use crate::mapdb::colour;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows};

/// Tones of rock and of earth a ground is painted in, and of moss.
const TONES: usize = 5;
const MOSS_TONES: usize = 2;

/// Reads every row in `docs/grounddb` into a registry.
pub fn read(table: &std::path::Path) -> Result<GroundRegistry, Fault> {
    let mut grounds = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        grounds.push(reflect::row("kbve.map.v1.Ground", hand, &name, &text)?);
    }
    grounds.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(GroundRegistry {
        meta: Some(meta("docs/grounddb")),
        grounds,
    })
}

/// One row as a ground.
pub fn read_row(name: &str, row: &Front) -> Result<Ground, Fault> {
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
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    let mut biomes = Vec::new();
    while let Some(biome) = row.get(&format!("biomes.{}", biomes.len())) {
        biomes.push(coded!(Biome, "BIOME", name, "biomes", biome)?);
    }
    if biomes.is_empty() {
        return Err(Fault::Missing(name.to_string(), "biomes".into()));
    }

    let mut face = Vec::new();
    while let Some(layer) = row.get(&format!("face.{}.layer", face.len())) {
        let at = face.len();
        let tiles = row
            .float(&format!("face.{at}.from_tiles"))
            .ok_or_else(|| Fault::Missing(name.to_string(), format!("face.{at}.from_tiles")))?;
        face.push(FaceBand {
            layer: coded!(FaceLayer, "FACE_LAYER", name, "face", layer)?,
            from_share: share(&format!("face.{at}.from_share"))?,
            from_tiles: tiles as f32,
        });
    }
    if face.is_empty() {
        return Err(Fault::Missing(name.to_string(), "face".into()));
    }

    let longest = row
        .float("stones.longest")
        .ok_or_else(|| Fault::Missing(name.to_string(), "stones.longest".into()))?;
    if longest < 1.0 {
        return Err(Fault::Malformed(
            name.to_string(),
            "stones.longest".into(),
            format!("{longest} is shorter than broad"),
        ));
    }

    Ok(Ground {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        biomes,
        rock: ramp("rock", TONES)?,
        rock_line: Some(colour(name, row, "rock_line")?),
        earth: ramp("earth", TONES)?,
        moss: ramp("moss", MOSS_TONES)?,
        stones: Some(StoneRecipe {
            slab_share: share("stones.slab_share")?,
            tall_share: share("stones.tall_share")?,
            longest: longest as f32,
            roughness: share("stones.roughness")?,
            crease: share("stones.crease")?,
            moss_share: share("stones.moss_share")?,
        }),
        face,
    })
}

/// A biome is one ground's at most, or which ground a tile of it is made of
/// would depend on which row was read first.
pub fn check(grounds: &GroundRegistry) -> Result<(), Fault> {
    for (at, ground) in grounds.grounds.iter().enumerate() {
        for biome in &ground.biomes {
            if let Some(first) = grounds.grounds[..at]
                .iter()
                .find(|earlier| earlier.biomes.contains(biome))
            {
                return Err(Fault::Malformed(
                    ground.r#ref.clone(),
                    "biomes".into(),
                    format!("{biome} is {}'s already", first.r#ref),
                ));
            }
        }
    }
    Ok(())
}
