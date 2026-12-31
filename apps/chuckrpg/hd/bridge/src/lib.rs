//! ChuckRPG's zone and valley as Godot nodes.

mod land;
mod link;
pub mod mesh;
pub mod pace;

use godot::prelude::*;

struct Hd;

#[gdextension]
unsafe impl ExtensionLibrary for Hd {}
