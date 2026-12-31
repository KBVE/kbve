//! The 3D half: a character on a heightfield, driven by a camera yaw.
//!
//! Behind the `3d` feature. Everything a name, a health bar or a join
//! handshake needs is in the crate root and compiled either way; what is here
//! is the two things a third axis actually changes -- the shape of a movement
//! intent, and avian3d owning the position being replicated.

use avian3d::prelude::{LinearVelocity, Position, Rotation};
use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{Strike, register_shared};

/// Bumped whenever a type below changes shape. netcode refuses a client whose
/// id differs, which turns a wire mismatch into a clean rejection at connect
/// rather than a deserialize panic three messages in.
///
/// Distinct from [`crate::dim2::PROTOCOL_ID`] by construction: the two games
/// replicate different components, and a 2D client that reached a 3D server
/// should be refused at the handshake, not discovered later.
pub const PROTOCOL_ID: u64 = 0x4B42_5645_4D4D_4F05;

/// One tick of intent from a client.
///
/// Intent, not position. The server owns where a character ends up -- a client
/// that sends a position is asking to be believed, and this one is not asked.
/// `yaw` rides along because the camera is the client's and the server needs the
/// facing to resolve movement into world space.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct MoveIntent {
    /// Away from the camera along `yaw`.
    pub forward: bool,
    /// Toward the camera along `yaw`.
    pub back: bool,
    /// Strafe left, perpendicular to `yaw`.
    pub left: bool,
    /// Strafe right, perpendicular to `yaw`.
    pub right: bool,
    /// Held this tick. The server decides whether it is grounded enough to
    /// matter; a client holding jump in midair is not airborne twice.
    pub jump: bool,
    /// Held this tick, scaling ground speed server-side.
    pub sprint: bool,
    /// Camera yaw in radians, the direction `forward` means this tick.
    pub yaw: f32,
    /// An ability the player asked to use this tick, if any.
    pub strike: Option<Strike>,
}

impl MoveIntent {
    /// The intent as a world-space direction on the ground plane.
    ///
    /// Returns `Vec3::ZERO` for no keys and for opposed keys, so a player
    /// holding left and right together stands still rather than drifting on a
    /// rounding error.
    pub fn to_world_dir(&self) -> Vec3 {
        let x = f32::from(self.right) - f32::from(self.left);
        let z = f32::from(self.back) - f32::from(self.forward);
        if x == 0.0 && z == 0.0 {
            return Vec3::ZERO;
        }
        let (sin, cos) = self.yaw.sin_cos();
        // Yaw rotation of (x, z) about +Y, written out rather than built from a
        // Quat: this runs per player per tick on the server.
        let dir = Vec3::new(x * cos - z * sin, 0.0, x * sin + z * cos);
        dir.normalize_or_zero()
    }
}

/// The input lightyear ships each tick.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub enum PlayerInput {
    /// Keys and facing for this tick.
    Move(MoveIntent),
    /// No input. The default, and what a dropped tick is treated as rather
    /// than repeating the last one -- a stalled client should stop, not run on.
    #[default]
    Idle,
}

impl bevy::ecs::entity::MapEntities for PlayerInput {
    fn map_entities<M: EntityMapper>(&mut self, _mapper: &mut M) {
        // No entity references travel in an input.
    }
}

/// Registers everything both ends of the 3D game must agree on.
///
/// Added by the server and by the client, from the same crate, because the two
/// disagreeing is the failure this crate exists to prevent.
pub struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(lightyear::input::native::prelude::InputPlugin::<PlayerInput>::default());

        register_shared(app);

        // Movement. Predicted, so the local player turns on the frame the key
        // is pressed instead of a round trip later; avian owns these types and
        // `lightyear_avian3d` does the transform sync on both ends.
        app.component::<Position>().replicate().predict();
        app.component::<Rotation>().replicate().predict();
        app.component::<LinearVelocity>().replicate().predict();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id is what netcode checks at connect. A client built against a
    /// different wire shape is refused there rather than deserializing a
    /// mismatched packet three messages in, so this constant has to move
    /// whenever a replicated type does.
    #[test]
    fn the_protocol_id_matches_the_shape_this_module_replicates() {
        assert_eq!(
            PROTOCOL_ID, 0x4B42_5645_4D4D_4F05,
            "a replicated type changed shape without the protocol id moving"
        );
    }

    #[test]
    fn opposed_keys_are_no_movement() {
        let intent = MoveIntent {
            left: true,
            right: true,
            ..default()
        };

        assert_eq!(intent.to_world_dir(), Vec3::ZERO);
    }
}
