//! Operations of Zeta's server, town and people, for Godot.

mod figures;
mod link;
mod map;
mod painters;
pub mod predict;

use godot::prelude::*;

struct Opsz;

#[gdextension]
unsafe impl ExtensionLibrary for Opsz {}
