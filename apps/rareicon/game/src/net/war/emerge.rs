//! An enemy soldier come into sight fades in rather than blinking into place,
//! once the battle is under way.

use bevy::prelude::*;
use mmorpg_net::dim2::Soldier;

use super::Order;
use super::loading::Readying;
use crate::actor::memao::{MemaoAnim, MemaoLayer, MemaoRig};
use crate::iso::Sprite;

/// Seconds an enemy takes to fade in.
const EMERGES: f32 = 0.35;

/// Seconds into its fade.
#[derive(Component, Default)]
pub(super) struct Emerging(f32);

/// How much of a soldier `into` seconds into its fade is drawn.
fn drawn(into: f32) -> f32 {
    (into / EMERGES).clamp(0.0, 1.0)
}

pub(super) fn mark(
    order: Res<Order>,
    loading: Option<Res<Readying>>,
    seen: Query<(Entity, &Soldier), Added<Soldier>>,
    mut commands: Commands,
) {
    let Some(tally) = order.tally.filter(|_| loading.is_none()) else {
        return;
    };
    for (body, soldier) in &seen {
        if soldier.side != tally.side {
            commands.entity(body).insert(Emerging::default());
        }
    }
}

pub(super) fn fade(
    time: Res<Time>,
    mut bodies: Query<(Entity, &mut Emerging, Option<&Children>), With<Soldier>>,
    unrigged: Query<(), Without<MemaoAnim>>,
    rigs: Query<&Children, With<MemaoRig>>,
    mut layers: Query<&mut Sprite, With<MemaoLayer>>,
    mut commands: Commands,
) {
    for (body, mut emerging, children) in &mut bodies {
        if unrigged.contains(body) {
            continue;
        }
        emerging.0 += time.delta_secs();
        let alpha = drawn(emerging.0);
        let stacks = children
            .into_iter()
            .flatten()
            .filter_map(|child| rigs.get(*child).ok());
        for stack in stacks {
            for layer in stack {
                if let Ok(mut sprite) = layers.get_mut(*layer)
                    && sprite.color.alpha() != alpha
                {
                    sprite.color.set_alpha(alpha);
                }
            }
        }
        if alpha >= 1.0 {
            commands.entity(body).remove::<Emerging>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_soldier_fades_in_from_nothing_to_whole() {
        assert_eq!(drawn(0.0), 0.0);
        assert!(drawn(EMERGES / 2.0) > 0.4 && drawn(EMERGES / 2.0) < 0.6);
        assert_eq!(drawn(EMERGES), 1.0);
        assert_eq!(drawn(EMERGES * 3.0), 1.0);
    }
}
