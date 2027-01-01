//! Operations of Zeta's server and town as Godot nodes.

mod link;
mod map;
pub mod predict;

use godot::prelude::*;

struct Opsz;

#[gdextension]
unsafe impl ExtensionLibrary for Opsz {}
