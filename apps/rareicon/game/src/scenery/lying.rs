//! A stack lying on the ground, drawn where the authority says it lies: its
//! row's picture, small, or a plain mark where it has none.

use crate::iso::Sprite;
use bevy::prelude::*;
use rareicon_world::lying::Lying;

use crate::ui::icons::Icons;

pub struct LyingPlugin;

impl Plugin for LyingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw);
    }
}

/// World pixels across a stack lying is drawn.
const DRAWN: f32 = 0.6 * rareicon_world::TILE_SIZE as f32;

/// A mark for a stack whose row has no picture, or before the atlas loads.
const MARK: Color = Color::srgb(0.85, 0.75, 0.45);

/// Each stack not drawn yet, and each whose count or place changed.
fn draw(mut commands: Commands, icons: Icons, lying: Query<(Entity, Ref<Lying>, Option<&Sprite>)>) {
    for (entity, there, drawn) in &lying {
        if drawn.is_some() && !there.is_changed() {
            continue;
        }
        let sprite = there
            .stack
            .item
            .key()
            .and_then(|key| icons.sprite(key, DRAWN))
            .unwrap_or_else(|| Sprite::from_color(MARK, Vec2::splat(DRAWN / 2.0)));
        commands.entity(entity).insert((
            sprite,
            Transform::from_translation(there.at.extend(0.0)),
            Visibility::default(),
        ));
    }
}
