//! The city's walls by night: the panes of its towers lit one by one as the
//! dusk comes on, a few slots in its plated walls, and the neon in its trim
//! turned up. A pane is a tile of the window's own texture, four metres
//! square.

use bevy::asset::uuid_handle;
use bevy::gltf::GltfMaterialName;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::night::Night;
use super::scene::{Placed, Role};

pub struct FacadePlugin;

impl Plugin for FacadePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Faced>::default())
            .add_systems(Startup, compile)
            .add_systems(
                Update,
                (face, dusk.run_if(resource_changed::<Night>)).chain(),
            );
    }
}

pub type Faced = ExtendedMaterial<StandardMaterial, Facade>;

/// Bindless, as the walls it is on are: bound one by one, they cost the city
/// a third of its frame. Metal binds no buffer so, so the night is told.
#[derive(Asset, AsBindGroup, Reflect, Clone)]
#[data(50, Vec4, binding_array(101))]
#[bindless(index_table(range(50..51), binding(100)))]
pub struct Facade {
    kind: Kind,
    night: f32,
}

impl From<&Facade> for Vec4 {
    fn from(facade: &Facade) -> Self {
        Vec4::new(f32::from(facade.kind as u8), facade.night, 0.0, 0.0)
    }
}

impl MaterialExtension for Facade {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    #[cfg(feature = "meshlets")]
    fn meshlet_mesh_deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("d8b35c70-17ea-4f96-a2c4-0e6f91b7d358");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("facade.wesl"),
            "rentearth/places/facade.wesl".to_owned(),
        ),
    );
}

const BUILDING: &str = "city_buildings__";

/// A lit wall's glow by night over its glTF's (`facade.wesl`).
pub const BY_NIGHT: f32 = 2.6;

/// Whether a material of a piece is drawn lit by the facade.
pub fn faced(piece: &str, material: &str) -> bool {
    Kind::of(piece, material).is_some()
}

/// What a wall shows by night.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Reflect)]
enum Kind {
    Neon,
    Panes,
    Plates,
}

impl Kind {
    /// What a material of a piece is, if anything that lights.
    fn of(piece: &str, material: &str) -> Option<Self> {
        let building = piece.starts_with(BUILDING);
        match material {
            m if building && m.starts_with("MI_window") => Some(Self::Panes),
            m if building && m.starts_with("MI_Metal_plate") => Some(Self::Plates),
            m if m.starts_with("MI_trim") || m.starts_with("MI_neon") => {
                (building || piece.starts_with("city_details__")).then_some(Self::Neon)
            }
            m if m.starts_with("MI_signs") => Some(Self::Neon),
            _ => None,
        }
    }
}

/// What has been learned of the walls: each material faced, and, by its
/// texture, what a wall is that has lost its material's name, as one carved
/// for a gate has.
#[derive(Default)]
struct Walls {
    made: HashMap<AssetId<StandardMaterial>, Handle<Faced>>,
    known: HashMap<AssetId<Image>, Option<Kind>>,
    nameless: Vec<Entity>,
}

type Drawn<'a> = &'a MeshMaterial3d<StandardMaterial>;

/// Each wall as its piece comes in, made to light. A mirrored placement is
/// left as it was: its material is turned over later.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn face(
    mut commands: Commands,
    fresh: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    carved: Query<
        (Entity, &ChildOf),
        (
            Added<MeshMaterial3d<StandardMaterial>>,
            Without<GltfMaterialName>,
        ),
    >,
    drawn: Query<Drawn>,
    parents: Query<&ChildOf>,
    placed: Query<(&Placed, &Transform)>,
    standard: Res<Assets<StandardMaterial>>,
    night: Res<Night>,
    mut faced: ResMut<Assets<Faced>>,
    mut walls: Local<Walls>,
) {
    let Walls {
        made,
        known,
        nameless,
    } = &mut *walls;
    let mut dress = |part: Entity, material: Drawn, kind: Kind| {
        let Some(base) = standard.get(&material.0) else {
            return;
        };
        let handle = made.entry(material.id()).or_insert_with(|| {
            faced.add(Faced {
                base: base.clone(),
                extension: Facade {
                    kind,
                    night: night.0,
                },
            })
        });
        commands
            .entity(part)
            .try_remove::<MeshMaterial3d<StandardMaterial>>()
            .try_insert(MeshMaterial3d(handle.clone()));
    };
    let texture = |material: Drawn| {
        let image = standard.get(&material.0)?.base_color_texture.as_ref()?;
        Some(image.id())
    };
    for (part, name) in &fresh {
        if !name.0.starts_with("MI_") {
            continue;
        }
        let Some((piece, at)) = parents
            .iter_ancestors(part)
            .find_map(|above| placed.get(above).ok())
        else {
            continue;
        };
        let Ok(material) = drawn.get(part) else {
            continue;
        };
        if piece.role != Role::City {
            continue;
        }
        let kind = Kind::of(&piece.piece, &name.0);
        if piece.piece.starts_with(BUILDING)
            && let Some(image) = texture(material)
        {
            known.insert(image, kind);
        }
        if let Some(kind) = kind
            && !super::scene::pieces::mirrored(at)
        {
            dress(part, material, kind);
        }
    }
    nameless.extend(carved.iter().filter_map(|(part, on)| {
        let (piece, _) = placed.get(on.parent()).ok()?;
        piece.piece.starts_with(BUILDING).then_some(part)
    }));
    nameless.retain(|&part| {
        let Some((material, image)) = drawn
            .get(part)
            .ok()
            .and_then(|material| Some((material, texture(material)?)))
        else {
            return false;
        };
        match known.get(&image) {
            Some(kind) => {
                if let Some(kind) = *kind {
                    dress(part, material, kind);
                }
                false
            }
            None => true,
        }
    });
}

fn dusk(night: Res<Night>, mut faced: ResMut<Assets<Faced>>) {
    for (_, wall) in faced.iter_mut() {
        wall.extension.night = night.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buildings_windows_light_and_a_crates_plates_do_not() {
        let tower = "city_buildings__sm_building_02_b";
        assert_eq!(Kind::of(tower, "MI_window_new_02"), Some(Kind::Panes));
        assert_eq!(Kind::of(tower, "MI_Metal_plate_B"), Some(Kind::Plates));
        assert_eq!(Kind::of("crates__sm_crate_11", "MI_Metal_plate_B"), None);
        assert_eq!(Kind::of("signs__sm_sign_01", "MI_signs"), Some(Kind::Neon));
    }
}
