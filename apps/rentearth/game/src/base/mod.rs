//! What every domain of the game builds on: the frame's order, its states,
//! and the generics they share.

pub mod dev;
pub mod held;
pub mod kept;
pub mod offload;
pub mod phase;
pub mod rows;
pub mod save;
pub mod state;

pub use offload::{Offload, Offloads};
pub use phase::Phase;
pub use state::{Mode, Screen};

use bevy::prelude::*;
use bevy::render::view::NoIndirectDrawing;

pub struct BasePlugin;

impl Plugin for BasePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((phase::PhasePlugin, state::StatePlugin))
            .add_systems(Startup, unknown_switches);
        // Metal has no multi-draw, so indirect drawing only adds buffers per batch.
        if cfg!(target_os = "macos") {
            app.register_required_components::<Camera, NoIndirectDrawing>();
        }
    }
}

fn unknown_switches() {
    for name in dev::unknown() {
        warn!("{name} is set, but the game reads no such switch");
    }
}
