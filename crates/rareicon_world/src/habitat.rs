//! What lives and grows where a tile stands, read from the baked
//! `docs/habitatdb` registry: the lawn's greens and how much of it goes dry,
//! its tufts, how thick its trees stand and which way they grow, and the
//! flowers in its meadows. [`crate::ground`] says what a biome is made of;
//! this says what is alive on it.

use bevy_math::IVec2;
use kbve_proto::kbve::map::v1::HabitatRegistry;
pub use kbve_proto::kbve::map::v1::{Flora, FlowerWeight, Habitat, Lawn};
use prost::Message;

use crate::ground::{Biome, biome_at};
use crate::live::Table;

/// Every habitat, in the registry's own order: the index a painter keeps.
/// Raced, not waited on: chunk workers and the frame both ask.
pub fn all() -> &'static [Habitat] {
    &HABITATS
}

static HABITATS: Table<Vec<Habitat>> = Table::new(|| {
    HabitatRegistry::decode(kbve_registry::HABITATDB)
        .expect("the baked habitat registry decodes")
        .habitats
});

/// Puts the habitats `registry` holds in place of every habitat, for every
/// later [`all`].
#[cfg(feature = "dev")]
pub fn swap(registry: HabitatRegistry) {
    HABITATS.replace(registry.habitats);
}

/// The index in [`all`] of a biome's habitat; the first habitat for a biome
/// no row claims.
pub fn index_of(biome: Biome) -> usize {
    all()
        .iter()
        .position(|habitat| habitat.biome == biome as i32)
        .unwrap_or(0)
}

/// The index in [`all`] of the habitat a tile is in.
pub fn index_at(tile: IVec2) -> usize {
    index_of(biome_at(tile))
}

/// The habitat a tile is in.
pub fn at(tile: IVec2) -> &'static Habitat {
    &all()[index_at(tile)]
}

/// A habitat's lawn and flora, which the reader always fills.
pub fn lawn(habitat: &Habitat) -> &Lawn {
    habitat.lawn.as_ref().expect("a habitat has a lawn")
}

/// See [`lawn`].
pub fn flora(habitat: &Habitat) -> &Flora {
    habitat.flora.as_ref().expect("a habitat has flora")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_biome_the_world_lays_has_its_own_habitat() {
        for biome in [Biome::Mountain, Biome::Grassland, Biome::Forest] {
            let habitat = &all()[index_of(biome)];
            assert_eq!(
                habitat.biome, biome as i32,
                "{biome:?} fell back to {}",
                habitat.r#ref
            );
        }
    }

    #[test]
    fn a_habitat_stands_on_its_own_biomes_ground() {
        for habitat in all() {
            let biome = Biome::try_from(habitat.biome).expect("a known biome");
            let ground = &crate::ground::all()[crate::ground::index_of(biome)];
            assert_eq!(ground.r#ref, habitat.ground, "{}", habitat.r#ref);
        }
    }

    #[test]
    fn every_habitat_is_whole() {
        for habitat in all() {
            assert_eq!(lawn(habitat).grass.len(), 3, "{}", habitat.r#ref);
            assert_eq!(lawn(habitat).tufts.len(), 5, "{}", habitat.r#ref);
            assert!(!flora(habitat).flowers.is_empty(), "{}", habitat.r#ref);
        }
    }

    #[test]
    fn its_flowers_are_ones_the_world_grows() {
        for habitat in all() {
            for flower in &flora(habitat).flowers {
                assert!(
                    crate::items::key_of(&flower.item)
                        .is_some_and(|key| crate::yields::FLOWERS.contains(&key)),
                    "{} grows {}, which no meadow has",
                    habitat.r#ref,
                    flower.item
                );
            }
        }
    }
}
