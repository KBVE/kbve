//! GeoAtlas core as Godot classes, and as the calls Android's service makes.

#[cfg(target_os = "android")]
mod droid;
mod roads;
mod shift;

use godot::prelude::*;
use godot_supabase as _;

struct GeoAtlas;

#[gdextension]
unsafe impl ExtensionLibrary for GeoAtlas {}
