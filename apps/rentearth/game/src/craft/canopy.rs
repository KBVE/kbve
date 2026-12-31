//! A ship's canopy: the `canopy` node of its model, pivoted at its rear edge,
//! swung up and back as the pilot gets in or out, then shut.

use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::craft::ship::{Aboard, Ship};

/// Radians it swings up, seconds a full swing takes, and seconds it is held
/// open from when someone gets in or out, its swing up included.
const OPEN: f32 = 1.1;
const SWING: f32 = 0.8;
const HELD: f32 = 1.6;

pub struct CanopyPlugin;

impl Plugin for CanopyPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(found)
            .add_observer(boarded)
            .add_observer(left)
            .add_systems(Update, swing.in_set(crate::base::Phase::React));
    }
}

/// On a ship whose model has a canopy: its node and that node's shut pose,
/// how far open it is drawn, and seconds it is still held open.
#[derive(Component)]
pub(crate) struct Canopy {
    node: Entity,
    shut: Quat,
    share: f32,
    held: f32,
}

fn found(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    parents: Query<&ChildOf>,
    ships: Query<(), With<Ship>>,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: Query<&Transform>,
) {
    let Ok(ship) = parents.get(ready.entity).map(|of| of.parent()) else {
        return;
    };
    if !ships.contains(ship) {
        return;
    }
    let Some(node) = children
        .iter_descendants(ready.entity)
        .find(|&part| names.get(part).is_ok_and(|n| n.as_str() == "canopy"))
    else {
        return;
    };
    commands.entity(ship).insert(Canopy {
        node,
        shut: transforms.get(node).map_or(Quat::IDENTITY, |t| t.rotation),
        share: 0.0,
        held: 0.0,
    });
}

fn boarded(add: On<Add<Aboard>>, pilots: Query<&Aboard>, mut canopies: Query<&mut Canopy>) {
    if let Ok(aboard) = pilots.get(add.entity) {
        hold(&mut canopies, aboard.ship());
    }
}

fn left(remove: On<Remove<Aboard>>, pilots: Query<&Aboard>, mut canopies: Query<&mut Canopy>) {
    if let Ok(aboard) = pilots.get(remove.entity) {
        hold(&mut canopies, aboard.ship());
    }
}

fn hold(canopies: &mut Query<&mut Canopy>, ship: Entity) {
    if let Ok(mut canopy) = canopies.get_mut(ship) {
        canopy.held = HELD;
    }
}

/// How far open it is `dt` after `share`, moving toward `wanted` at a full
/// swing in [`SWING`] seconds.
fn toward(share: f32, wanted: f32, dt: f32) -> f32 {
    let most = dt / SWING;
    share + (wanted - share).clamp(-most, most)
}

/// Radians up it is turned at `share` open, eased in and out.
fn lift(share: f32) -> f32 {
    let x = share.clamp(0.0, 1.0);
    OPEN * x * x * (3.0 - 2.0 * x)
}

fn swing(time: Res<Time>, mut canopies: Query<&mut Canopy>, mut nodes: Query<&mut Transform>) {
    let dt = time.delta_secs();
    for mut canopy in &mut canopies {
        canopy.held = (canopy.held - dt).max(0.0);
        let wanted = if canopy.held > 0.0 { 1.0 } else { 0.0 };
        if canopy.share == wanted {
            continue;
        }
        canopy.share = toward(canopy.share, wanted, dt);
        if let Ok(mut at) = nodes.get_mut(canopy.node) {
            at.rotation = canopy.shut * Quat::from_rotation_x(lift(canopy.share));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It opens fully in one swing, without passing open, and shuts again.
    #[test]
    fn a_canopy_swings_open_in_its_time_and_shuts() {
        let steps = 60;
        let dt = SWING / steps as f32;
        let mut share = 0.0;
        for _ in 0..steps {
            share = toward(share, 1.0, dt);
            assert!(share <= 1.0);
        }
        assert!((share - 1.0).abs() < 1e-4);
        for _ in 0..steps + 5 {
            share = toward(share, 0.0, dt);
            assert!(share >= 0.0);
        }
        assert_eq!(share, 0.0);
    }

    /// Shut it is at rest, open it is turned its full swing, and it never
    /// turns back on itself between.
    #[test]
    fn a_canopy_lifts_from_rest_to_open() {
        assert_eq!(lift(0.0), 0.0);
        assert!((lift(1.0) - OPEN).abs() < 1e-6);
        let angles: Vec<f32> = (0..=20).map(|i| lift(i as f32 / 20.0)).collect();
        assert!(angles.windows(2).all(|w| w[1] >= w[0]));
    }
}
