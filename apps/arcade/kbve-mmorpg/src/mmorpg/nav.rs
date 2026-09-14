//! What this end of the game adds to the shared walkable grid.
//!
//! The grid itself is `mmorpg_ai::nav` -- deriving a cell's walkability from
//! the height field and the river, stamping obstacles into it, and converting
//! between cells and world space. It moved there when the dedicated server
//! started routing NPCs too: a grid built by two pieces of code is two grids,
//! and a dummy that walks around a pillar on the server and through it on the
//! client is the disagreement the move exists to prevent.
//!
//! What stays here is the part that needs an ECS: the marker that says a spawned
//! thing is solid enough to route around.

use bevy::prelude::*;

pub use mmorpg_ai::nav::{block_out, build_grid, world_to_cell};

/// A solid thing standing on the ground, which a route has to go around.
///
/// The grid is derived from the height field, so it knows about slopes and
/// water and nothing whatever about what has been placed on top of them. A
/// pillar is solid to physics the moment it has a collider, and stays invisible
/// to the flow field until it is stamped in -- so the field routes straight
/// through it, and a dummy chasing the player grinds against the stone for as
/// long as the player stands on the far side.
///
/// Carried as a component rather than read off the colliders, because the
/// terrain chunks are static bodies too and blocking those would block the
/// whole world.
#[derive(Component, Clone, Copy)]
pub struct NavBlocker {
    /// Half the footprint on X and Z, in metres, before rotation.
    pub half_extents: Vec2,
}
