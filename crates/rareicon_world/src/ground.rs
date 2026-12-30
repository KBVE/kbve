//! What the ground is made of where it stands, read from the baked
//! `docs/grounddb` registry: each biome's rock, earth and moss, the stones it
//! sheds, and how a face cut into it reads. A cliff, a stone, a flight of
//! stairs all ask here, so a landform holds no colours of its own.
//!
//! Which biome a tile is in: the mountains wherever a range rises, and
//! elsewhere a field of regions scores of tiles across, mostly grassland, their
//! edges ragged a tile at a time. Only the biomes whose ground sits under a
//! green lawn are laid: the lawn does not follow the biome yet, and desert
//! stone in grass reads as a mistake.

use bevy_math::{IVec2, Vec2};
pub use kbve_proto::kbve::common::v1::Color;
use kbve_proto::kbve::map::v1::GroundRegistry;
pub use kbve_proto::kbve::map::v1::{Biome, FaceBand, FaceLayer, Ground, StoneRecipe};
use prost::Message;

use crate::live::Table;
use crate::noise::{hash, unit};

/// Every ground, in the registry's own order: the index a painter keeps.
/// Raced, not waited on: chunk workers and the frame both ask.
pub fn all() -> &'static [Ground] {
    &GROUNDS
}

static GROUNDS: Table<Vec<Ground>> = Table::new(|| {
    GroundRegistry::decode(kbve_registry::GROUNDDB)
        .expect("the baked ground registry decodes")
        .grounds
});

/// Puts the grounds `registry` holds in place of every ground, for every
/// later [`all`].
#[cfg(feature = "dev")]
pub fn swap(registry: GroundRegistry) {
    GROUNDS.replace(registry.grounds);
}

/// Tiles across a region of one biome, and how ragged its edge is.
const REGION: f32 = 72.0;
const RAGGED: f32 = 0.05;

/// How far into a range its stone is the mountain's: under its first terrace, so its foothills
/// are already grey.
const MOUNTAINS: f32 = 0.08;

/// The biome a tile is in.
pub fn biome_at(tile: IVec2) -> Biome {
    let ragged = (unit(hash(tile + IVec2::new(77, 7))) - 0.5) * RAGGED;
    if crate::height::massif(tile.as_vec2()) + ragged > MOUNTAINS {
        return Biome::Mountain;
    }
    let q = tile.as_vec2() / REGION;
    let cell = q.floor().as_ivec2();
    let f = q - q.floor();
    let t = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let corner = |dx: i32, dy: i32| unit(hash(cell + IVec2::new(dx, dy) + IVec2::new(0, 9001)));
    let south = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * t.x;
    let north = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * t.x;
    match south + (north - south) * t.y + ragged {
        n if n < 0.65 => Biome::Grassland,
        _ => Biome::Forest,
    }
}

/// The index in [`all`] of the ground a biome is made of; the first ground
/// for a biome no row claims.
pub fn index_of(biome: Biome) -> usize {
    all()
        .iter()
        .position(|ground| ground.biomes.contains(&(biome as i32)))
        .unwrap_or(0)
}

/// The index in [`all`] of the ground a tile stands on.
pub fn index_at(tile: IVec2) -> usize {
    index_of(biome_at(tile))
}

/// The ground a tile stands on.
pub fn at(tile: IVec2) -> &'static Ground {
    &all()[index_at(tile)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ground_is_painted_whole() {
        assert!(!all().is_empty());
        for ground in all() {
            assert_eq!(ground.rock.len(), 5, "{}", ground.r#ref);
            assert_eq!(ground.earth.len(), 5, "{}", ground.r#ref);
            assert_eq!(ground.moss.len(), 2, "{}", ground.r#ref);
            assert!(ground.stones.is_some(), "{}", ground.r#ref);
            assert!(!ground.face.is_empty(), "{}", ground.r#ref);
        }
    }

    #[test]
    fn every_biome_the_world_lays_has_its_own_ground() {
        for biome in [
            Biome::Mountain,
            Biome::Grassland,
            Biome::Forest,
            Biome::Desert,
        ] {
            let ground = &all()[index_of(biome)];
            assert!(
                ground.biomes.contains(&(biome as i32)),
                "{biome:?} fell back to {}",
                ground.r#ref
            );
        }
    }

    #[test]
    fn the_world_has_more_than_one_ground_near_the_spawn() {
        // Out to the foot of the range south of the spawn: the mountains' ground is a walk off.
        let mut seen = std::collections::HashSet::new();
        for y in (-600..600).step_by(13) {
            for x in (-600..600).step_by(13) {
                seen.insert(index_at(IVec2::new(x, y)));
            }
        }
        assert!(seen.len() >= 3, "only {} grounds", seen.len());
    }
}
