//! Clouds as a shader library only, `rareicon::clouds`: the shown canvas reads
//! it for a shadow and the water for a reflection. Built here rather than loaded, so
//! the sun and the wind it is put together with are the ones the tilesets and
//! the leaves already use, and the view the one the iso camera looks down.

use bevy::asset::uuid_handle;
use bevy::prelude::*;

use crate::scenery::wind::PREVAILING;
use crate::world::tileset::LIGHT;

const LIBRARY: Handle<Shader> = uuid_handle!("5e0b7c31-92d4-4a6f-b8e1-0d3f6a2c9e47");

pub struct CloudsPlugin;

impl Plugin for CloudsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, compile);
    }
}

fn library() -> String {
    let v = |name: &str, at: Vec2| format!("const {name} = vec2<f32>({:?}, {:?});\n", at.x, at.y);
    let toward = crate::iso::along_the_ground() * Vec3::Z;
    let away = Vec2::new(-toward.x, toward.z).normalize();
    let to_sun = LIGHT.normalize();
    format!(
        "{}{}{}{}const SQUASH: f32 = {:?};\n{}",
        v("TO_SUN", to_sun),
        v("TO_SUN_MIRRORED", to_sun - 2.0 * away * to_sun.dot(away)),
        v("WIND", Vec2::from_angle(PREVAILING)),
        v("AWAY", away),
        crate::iso::squash(),
        include_str!("clouds.wesl"),
    )
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &LIBRARY,
        crate::iso::wesl(library(), "embedded://rareicon/clouds.wesl"),
    );
}
