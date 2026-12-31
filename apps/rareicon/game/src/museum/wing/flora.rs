//! Flowers and stones.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;
use rareicon_world::props::STONE_KINDS;

use crate::iso::Sprite;
use crate::museum::{Exhibit, Hall, Knob, Shown, Wing, open, plinth};
use crate::scenery::flora::{FLOWERS, Flora, VARIANTS};
use crate::scenery::stone::{self, LOOKS, Stones};

pub struct FloraPlugin;

impl Plugin for FloraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                (plant, dress_flowers)
                    .chain()
                    .run_if(resource_exists::<Flora>),
                (strew, dress_stones)
                    .chain()
                    .run_if(resource_exists::<Stones>),
            )
                .run_if(open)
                // A flower stands at the ground's height, which a frame never waits on.
                .run_if(crate::world::ground_ready),
        );
    }
}

const VARIANT: &str = "variant";
const DRAWING: &str = "drawing";
const RING: &str = "ring";

#[derive(Component)]
struct Flower {
    species: usize,
}

#[derive(Component)]
struct Stone;

fn ring() -> Knob {
    Knob {
        name: RING.into(),
        options: vec!["off".into(), "on".into()],
        at: 0,
    }
}

/// Every stone drawing by its size, smallest first.
fn stone_drawings() -> Vec<String> {
    const SIZES: [&str; STONE_KINDS.len()] = ["small", "middling", "big"];
    STONE_KINDS
        .iter()
        .zip(SIZES)
        .flat_map(|(kind, size)| (1..=kind.drawings).map(move |nth| format!("{size} {nth}")))
        .collect()
}

fn flower(species: usize) -> Exhibit {
    let flower = FLOWERS[species];
    Exhibit {
        wing: Wing::Flora,
        n: species,
        name: flower.name().into(),
        slug: flower.node.into(),
        sheet: String::new(),
    }
}

fn stone(nth: usize) -> Exhibit {
    let (node, name, _) = LOOKS[nth];
    Exhibit {
        wing: Wing::Flora,
        n: FLOWERS.len() + nth,
        name: name.into(),
        slug: node.into(),
        sheet: String::new(),
    }
}

fn plant(mut commands: Commands, flora: Res<Flora>, planted: Query<(), With<Flower>>) {
    if !planted.is_empty() {
        return;
    }
    for species in 0..FLOWERS.len() {
        let exhibit = flower(species);
        let drawing = &flora.drawings[species * VARIANTS as usize];
        commands.spawn((
            Hall,
            Shown {
                knobs: vec![
                    Knob {
                        name: VARIANT.into(),
                        options: (1..=VARIANTS).map(|nth| nth.to_string()).collect(),
                        at: 0,
                    },
                    ring(),
                ],
                ..Shown::still()
            },
            Flower { species },
            Mesh3d(drawing.plain.clone()),
            MeshMaterial3d(flora.material.clone()),
            Transform::from_translation(crate::iso::standing(plinth(Wing::Flora, exhibit.n))),
            NoFrustumCulling,
            exhibit,
        ));
    }
}

fn dress_flowers(
    flora: Res<Flora>,
    mut flowers: Query<(&Flower, &Shown, &mut Mesh3d), Changed<Shown>>,
) {
    for (flower, shown, mut mesh) in &mut flowers {
        let variant = shown.knob(VARIANT).unwrap_or(0).min(VARIANTS as usize - 1);
        let drawing = &flora.drawings[flower.species * VARIANTS as usize + variant];
        let wanted = match shown.knob(RING) == Some(1) {
            true => &drawing.outlined,
            false => &drawing.plain,
        };
        if mesh.0 != *wanted {
            mesh.0 = wanted.clone();
        }
    }
}

fn strew(mut commands: Commands, stones: Res<Stones>, strewn: Query<(), With<Stone>>) {
    if !strewn.is_empty() {
        return;
    }
    for (nth, (_, _, tint)) in LOOKS.into_iter().enumerate() {
        let exhibit = stone(nth);
        let at = plinth(Wing::Flora, exhibit.n);
        commands.spawn((
            Hall,
            Shown {
                knobs: vec![
                    Knob {
                        name: DRAWING.into(),
                        options: stone_drawings(),
                        at: stone_drawings().len() - 1,
                    },
                    ring(),
                ],
                ..Shown::still()
            },
            Stone,
            Sprite {
                image: stones.atlas.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: stones.layout.clone(),
                    index: stones.cells[stone::DRAWINGS as usize - 1].plain,
                }),
                color: tint,
                ..default()
            },
            stone::anchor_at_foot(),
            Transform::from_translation(at.extend(stone::sort_z(0))),
            exhibit,
        ));
    }
}

fn dress_stones(
    stones: Res<Stones>,
    mut shown: Query<(&Shown, &mut Sprite), (With<Stone>, Changed<Shown>)>,
) {
    for (shown, mut sprite) in &mut shown {
        let drawing = shown
            .knob(DRAWING)
            .unwrap_or(0)
            .min(stone::DRAWINGS as usize - 1);
        let cell = stones.cells[drawing];
        let wanted = match shown.knob(RING) == Some(1) {
            true => cell.ringed,
            false => cell.plain,
        };
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::platform::collections::HashSet;

    #[test]
    fn every_flower_and_stone_has_a_plinth_of_its_own() {
        let plinths: HashSet<usize> = (0..FLOWERS.len())
            .map(|species| flower(species).n)
            .chain((0..LOOKS.len()).map(|nth| stone(nth).n))
            .collect();
        assert_eq!(plinths.len(), FLOWERS.len() + LOOKS.len());
    }

    #[test]
    fn the_stone_knob_names_every_drawing() {
        assert_eq!(stone_drawings().len(), stone::DRAWINGS as usize);
    }

    #[test]
    fn every_variant_of_a_flower_is_one_turn_of_its_knob() {
        assert_eq!(
            FLOWERS.len() as u32 * VARIANTS,
            crate::scenery::flora::DRAWINGS
        );
    }
}
