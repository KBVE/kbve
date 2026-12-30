//! A row's traits and side as components, so a system asks for the bodies
//! that burrow rather than for the bodies that are worms.

use bevy_ecs::prelude::{Component, EntityCommands};

use crate::sheet::{NpcId, Trait};

/// See [`Trait::Flies`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Flies;

/// See [`Trait::Splits`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Splits;

/// See [`Trait::Burrows`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Burrows;

/// See [`Trait::Shell`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Shell;

/// See [`Trait::Soars`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Soars;

/// See [`Trait::Packs`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Packs;

/// A party's foe, by its row's faction; see [`NpcId::is_foe`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Foe;

/// Puts on `body` a marker for each of its row's traits, and [`Foe`] if it is
/// one.
pub fn mark(body: &mut EntityCommands, npc: NpcId) {
    for trait_ in npc.traits() {
        match trait_ {
            Trait::Flies => body.insert(Flies),
            Trait::Splits => body.insert(Splits),
            Trait::Burrows => body.insert(Burrows),
            Trait::Shell => body.insert(Shell),
            Trait::Soars => body.insert(Soars),
            Trait::Packs => body.insert(Packs),
        };
    }
    if npc.is_foe() {
        body.insert(Foe);
    }
}
