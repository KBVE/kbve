//! How a ship robot is kept, over the one model's maps: its [`Finish`], and
//! the face its LCD shows by its [`Mood`] (`look.wesl`).

use std::collections::HashMap;

use bevy::asset::uuid_handle;
use bevy::gltf::GltfMaterialName;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

pub type Looked = ExtendedMaterial<StandardMaterial, Look>;

#[derive(Asset, AsBindGroup, Reflect, Clone, Default)]
pub struct Look {
    /// rgb the paint, or the face's ink; a how much it covers, or how bright.
    #[uniform(100)]
    paint: Vec4,
    /// x how clean, y roughness scaled, z the face (below 0 none), w how
    /// open its eyes are.
    #[uniform(101)]
    look: Vec4,
}

impl MaterialExtension for Look {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("c4a1e8d2-5f37-4b90-a6e3-1d82f05b7c49");
/// The LCD's green, as the pack's own screen shader had it, and how bright.
const INK: Vec4 = Vec4::new(0.04, 1.0, 0.23, 7.0);

pub(super) struct LookPlugin;

impl Plugin for LookPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Looked>::default())
            .add_systems(Startup, compile);
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("look.wesl"),
            "rentearth/robot/look.wesl".to_owned(),
        ),
    );
}

/// How a robot's metal is kept: as the pack has it, dirty and damaged; or
/// refurbished, or painted over in a ship's colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Finish {
    #[default]
    Worn,
    Refurbished,
    Hauler,
    Navy,
}

impl Finish {
    pub const ALL: [Finish; 4] = [
        Finish::Worn,
        Finish::Refurbished,
        Finish::Hauler,
        Finish::Navy,
    ];

    /// Paint (rgb, cover) and how clean and how rough, for a part painted
    /// or only cleaned; none as the pack has it.
    fn on(self, painted: bool) -> Option<Look> {
        let (paint, clean, rough) = match self {
            Finish::Worn => return None,
            Finish::Refurbished => (Vec4::ZERO, 0.85, 0.7),
            Finish::Hauler => (Vec4::new(0.7, 0.28, 0.04, 0.7), 0.6, 0.8),
            Finish::Navy => (Vec4::new(0.05, 0.1, 0.3, 0.7), 0.6, 0.75),
        };
        Some(Look {
            paint: if painted { paint } else { Vec4::ZERO },
            look: Vec4::new(clean, rough, -1.0, 1.0),
        })
    }
}

/// The face it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mood {
    #[default]
    Idle,
    Happy,
    Alert,
    Sleepy,
}

impl Mood {
    pub const ALL: [Mood; 4] = [Mood::Idle, Mood::Happy, Mood::Alert, Mood::Sleepy];

    fn face(self, open: bool) -> Look {
        let open = match (self, open) {
            (Mood::Sleepy, _) | (_, true) => 1.0,
            _ => 0.0,
        };
        Look {
            paint: INK,
            look: Vec4::new(0.0, 1.0, self as u8 as f32, open),
        }
    }
}

/// Whether a part of the model takes paint, or is only cleaned; none for
/// the tyres, lenses and glass, which no finish touches.
fn painted(part: &str) -> Option<bool> {
    match part {
        "main_body" | "side_body" | "head" => Some(true),
        "rim" | "rim_1" | "rim_2" | "min_head" => Some(false),
        _ => None,
    }
}

/// Its parts' materials made its own: the face's, to change, and the parts
/// a finish touches. The face's handle.
pub(super) fn keep(
    commands: &mut Commands,
    finish: Finish,
    parts: impl Iterator<Item = (Entity, String, Handle<StandardMaterial>)>,
    standard: &Assets<StandardMaterial>,
    looked: &mut Assets<Looked>,
) -> Option<Handle<Looked>> {
    let mut made: HashMap<String, Handle<Looked>> = HashMap::new();
    let mut face = None;
    for (part, name, was) in parts {
        let extension = match name.as_str() {
            "face" => Mood::Idle.face(true),
            other => match painted(other).and_then(|painted| finish.on(painted)) {
                Some(look) => look,
                None => continue,
            },
        };
        let Some(base) = standard.get(&was) else {
            continue;
        };
        let handle = made
            .entry(name.clone())
            .or_insert_with(|| {
                looked.add(Looked {
                    base: base.clone(),
                    extension,
                })
            })
            .clone();
        if name == "face" {
            face = Some(handle.clone());
        }
        commands
            .entity(part)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle));
    }
    face
}

/// The parts of a model, by their glTF material's name.
pub(super) fn parts<'a>(
    under: impl Iterator<Item = Entity> + 'a,
    meshes: &'a Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
) -> impl Iterator<Item = (Entity, String, Handle<StandardMaterial>)> + 'a {
    under.filter_map(|e| {
        let (name, material) = meshes.get(e).ok()?;
        Some((e, name.0.clone(), material.0.clone()))
    })
}

/// Shows `mood` on a face, its eyes `open` or blinking.
pub(super) fn show(looked: &mut Assets<Looked>, face: &Handle<Looked>, mood: Mood, open: bool) {
    if let Some(mut material) = looked.get_mut(face) {
        material.extension = mood.face(open);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As found it is left as the pack made it; every other finish cleans
    /// the rims and paints only the shell, or nothing.
    #[test]
    fn finishes_touch_only_their_parts() {
        assert!(Finish::Worn.on(true).is_none());
        for finish in &Finish::ALL[1..] {
            let shell = finish.on(true).unwrap();
            let rim = finish.on(false).unwrap();
            assert_eq!(rim.paint, Vec4::ZERO);
            assert!(shell.look.x > 0.0 && shell.look.z < 0.0);
        }
        assert_eq!(painted("tyre"), None);
        assert_eq!(painted("head_glass"), None);
    }

    /// Each mood is its own face; asleep it does not blink.
    #[test]
    fn moods_are_faces() {
        let faces: Vec<f32> = Mood::ALL.iter().map(|m| m.face(true).look.z).collect();
        assert_eq!(faces, [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(Mood::Idle.face(false).look.w, 0.0);
        assert_eq!(Mood::Sleepy.face(false).look.w, 1.0);
    }
}
