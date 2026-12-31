//! Every look of the crowd drawn once out of sight behind the loading screen,
//! so the pipelines they need are not built as the first is met.

use bevy::prelude::*;

use super::baked::{Baked, DRESSED_AT};
use super::garb::LOOKS;
use crate::places::city::Loading;

#[derive(Component)]
pub(super) struct Rehearsing;

pub(super) fn rehearse(
    mut commands: Commands,
    baked: Option<Res<Baked>>,
    loading: Query<(), With<Loading>>,
    standing: Query<Entity, With<Rehearsing>>,
    mut stood: Local<bool>,
) {
    if loading.is_empty() {
        for entity in &standing {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Some(baked) = baked.filter(|_| !*stood) else {
        return;
    };
    let Some(clip) = baked.clip("idle") else {
        return;
    };
    *stood = true;
    let playing = baked.playing(clip, 1.0, 0.0, 0);
    for look in 0..LOOKS.len() as u32 {
        let one = commands
            .spawn((
                Name::new(format!("crowd: look {look} rehearsed")),
                Rehearsing,
                Transform::from_translation(DRESSED_AT),
                Visibility::Inherited,
            ))
            .id();
        baked.body(&mut commands, one, (look, Vec3::ONE), &playing, true);
    }
}
