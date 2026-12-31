//! Surfaces that do more than a StandardMaterial: holograms with sliding
//! scanlines, panels whose light slides, cloth and grass in the wind.
//!
//! Modular three ways:
//! - **Data, not code, says which surface does what.** A scene's
//!   `surfaces.json` (`bake/surfaces_to_game.py`, from the pack's own
//!   material graphs and its rules file `bake/packs/<name>.json`) lists
//!   effects by glTF material name. A new pack is a new bake, not a change
//!   here.
//! - **Effects compose.** One material, [`Surfaced`]: the StandardMaterial
//!   the glTF made, plus [`Surface`], whose slots switch each effect on.
//!   A hologram is `glow` and `scanlines`; anything may also `sway`.
//! - **An effect is one piece in each place:** a field of [`Effects`], its
//!   slots in [`Effects::slots`], its function in `surface.wesl`. Effects
//!   this build does not know are ignored, so newer data still loads.
//!
//! A mesh is restyled once its glTF scene is in: every mesh whose material
//! is named in a loaded `surfaces.json` has its StandardMaterial swapped for
//! the [`Surfaced`] one made of it (once per material, shared).

use std::collections::HashMap;

use bevy::asset::uuid_handle;
use bevy::gltf::GltfMaterialName;
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::world_serialization::WorldInstanceReady;
use serde::Deserialize;

pub struct SurfacePlugin;

impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Surfaced>::default())
            .init_resource::<Surfaces>()
            .add_systems(Startup, (compile, treads))
            .add_systems(Update, follow_wind)
            .add_observer(restyle);
    }
}

/// A glTF's StandardMaterial with the surface's effects on top.
pub type Surfaced = ExtendedMaterial<StandardMaterial, Surface>;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct Surface {
    /// What `surface.wesl` reads; see [`Effects::slots`].
    #[uniform(100)]
    slots: [Vec4; SLOTS],
    #[texture(101)]
    #[sampler(102)]
    base: Option<Handle<Image>>,
    #[texture(103)]
    band: Option<Handle<Image>>,
    #[texture(104)]
    noise: Option<Handle<Image>>,
    /// Who treads through grass: [`TREADS`], one buffer for every surface.
    #[storage(105, read_only)]
    tread: Handle<ShaderBuffer>,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            slots: default(),
            base: None,
            band: None,
            noise: None,
            tread: TREADS,
        }
    }
}

/// Where grass is trodden aside, and how far about (`base::held`).
pub const TREADS: Handle<ShaderBuffer> = uuid_handle!("7d41c2e9-5b83-4f6a-a0d7-93e15c28b4f6");

fn treads(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    crate::base::held::put(&mut buffers, &TREADS, Vec4::ZERO);
}

const SLOTS: usize = 11;
/// The slot with the world's origin on the patterns, which the wind's gusts
/// and the grass's patches are read from.
const ORIGIN: usize = 10;

impl Surface {
    /// A surface of `effects` alone, in `wind`: no textures.
    pub fn of(effects: &Effects, wind: &crate::world::wind::Wind) -> Self {
        let mut slots = effects.slots();
        slots[WIND_SLOTS].copy_from_slice(&wind.slots());
        slots[ORIGIN] = origin_slot(&crate::world::planet::now(), wind);
        Self { slots, ..default() }
    }
}
/// The slots the wind fills ([`crate::world::wind::Wind::slots`]), the same in
/// every surface: written when a surface is made and when the wind changes,
/// never per frame; the shader works the wind out from the time.
const WIND_SLOTS: std::ops::Range<usize> = 7..9;

impl MaterialExtension for Surface {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("b3c94e21-7a5d-4f08-9e6b-2d81c0f7a3e5");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("surface.wesl"),
            "rentearth/surface/surface.wesl".to_owned(),
        ),
    );
}

/// One material's effects, as `surfaces.json` lists them.
#[derive(Deserialize, Default, Clone, Debug)]
pub struct Effects {
    pub glow: Option<Glow>,
    pub scanlines: Option<Scanlines>,
    pub uv_scroll: Option<Scroll>,
    pub sway: Option<Sway>,
}

/// Emitted light, linear: an unlit surface's colour.
#[derive(Deserialize, Clone, Debug)]
pub struct Glow {
    pub colour: [f32; 3],
    pub strength: f32,
}

/// Opacity: mix(base, band, mix) * noise ^ exp, each texture's red.
#[derive(Deserialize, Clone, Debug)]
pub struct Scanlines {
    pub base: Layer,
    pub band: Layer,
    pub mix: f32,
    pub noise: Layer,
    pub exp: f32,
}

/// A texture sampled over one of the mesh's UV sets, tiled and sliding.
#[derive(Deserialize, Clone, Debug)]
pub struct Layer {
    pub texture: String,
    #[serde(default)]
    pub uv: u32,
    #[serde(default = "one")]
    pub tile: f32,
    #[serde(default)]
    pub speed: [f32; 2],
}

fn one() -> f32 {
    1.0
}

/// The surface's textures slide over it, UV units a second.
#[derive(Deserialize, Clone, Debug)]
pub struct Scroll {
    pub speed: [f32; 2],
}

#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Sway {
    /// Unreal's cloth: along `wind`, by height, in a wave climbing it.
    Flutter {
        wind: [f32; 3],
        #[serde(default = "one")]
        exp: f32,
    },
    /// Leaning with the wind by height over the piece's foot.
    Grass { strength: f32 },
    /// A banner hung from the piece's foot: across its face, by the depth
    /// under it.
    Banner { strength: f32 },
}

impl Effects {
    /// What `surface.wesl` reads, slot by slot (its header says the same).
    pub fn slots(&self) -> [Vec4; SLOTS] {
        let mut s = [Vec4::ZERO; SLOTS];
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        if let Some(glow) = &self.glow {
            s[1] = (Vec3::from_array(glow.colour) * glow.strength).extend(0.0);
        }
        if let Some(lines) = &self.scanlines {
            let layer = |l: &Layer| Vec4::new(l.tile, l.speed[0], l.speed[1], l.uv as f32);
            s[2] = layer(&lines.band);
            s[3] = layer(&lines.noise);
            s[4] = Vec4::new(lines.mix, lines.exp, lines.base.uv as f32, 0.0);
        }
        if let Some(scroll) = &self.uv_scroll {
            s[5] = Vec4::new(scroll.speed[0], scroll.speed[1], 0.0, 0.0);
        }
        let sway = match &self.sway {
            None => 0.0,
            Some(Sway::Flutter { wind, exp }) => {
                s[6] = Vec3::from_array(*wind).extend(*exp);
                1.0
            }
            Some(Sway::Grass { strength }) => {
                s[6] = Vec4::new(0.0, 0.0, 0.0, *strength);
                2.0
            }
            Some(Sway::Banner { strength }) => {
                s[6] = Vec4::new(0.0, 0.0, 0.0, *strength);
                3.0
            }
        };
        s[0] = Vec4::new(
            flag(self.glow.is_some()),
            flag(self.scanlines.is_some()),
            flag(self.uv_scroll.is_some()),
            sway,
        );
        s
    }
}

#[derive(Deserialize)]
struct SurfacesFile {
    surfaces: HashMap<String, Effects>,
}

/// Every surface a loaded scene named, by glTF material name, ready to
/// draw; and the material made of each StandardMaterial restyled so far.
#[derive(Resource, Default)]
pub struct Surfaces {
    by_name: HashMap<String, Surface>,
    made: HashMap<AssetId<StandardMaterial>, Handle<Surfaced>>,
    /// Each banner's mesh cut finer, once: a quad cannot bend.
    finer: HashMap<AssetId<Mesh>, Handle<Mesh>>,
}

/// Banners are cut this many times over, each triangle into four, where
/// they have fewer vertices than [`BENDS`].
const FINER: u32 = 4;
const BENDS: usize = 200;

/// `mesh` with each triangle cut into four `levels` times over, every
/// attribute of float components carried along; None if it is not a
/// triangle list or carries another kind.
fn finer(mesh: &Mesh, levels: u32) -> Option<Mesh> {
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues as V};
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let corners: Vec<usize> = match mesh.indices() {
        Some(Indices::U16(i)) => i.iter().map(|i| *i as usize).collect(),
        Some(Indices::U32(i)) => i.iter().map(|i| *i as usize).collect(),
        None => (0..mesh.count_vertices()).collect(),
    };
    // Each attribute as rows of floats, its width kept to write it back.
    let mut kept = Vec::new();
    for (attribute, values) in mesh.attributes() {
        let (width, rows): (usize, Vec<Vec<f32>>) = match values {
            V::Float32x2(v) => (2, v.iter().map(|r| r.to_vec()).collect()),
            V::Float32x3(v) => (3, v.iter().map(|r| r.to_vec()).collect()),
            V::Float32x4(v) => (4, v.iter().map(|r| r.to_vec()).collect()),
            _ => return None,
        };
        kept.push((*attribute, width, rows));
    }
    // A vertex is its row in every attribute; a triangle, three of them.
    let vertex = |i: usize| {
        kept.iter()
            .map(|(_, _, rows)| rows[i].clone())
            .collect::<Vec<_>>()
    };
    let mut triangles: Vec<[Vec<Vec<f32>>; 3]> = corners
        .as_chunks::<3>()
        .0
        .iter()
        .map(|[a, b, c]| [vertex(*a), vertex(*b), vertex(*c)])
        .collect();
    let half = |a: &Vec<Vec<f32>>, b: &Vec<Vec<f32>>| {
        a.iter()
            .zip(b)
            .map(|(a, b)| a.iter().zip(b).map(|(a, b)| (a + b) / 2.0).collect())
            .collect::<Vec<Vec<f32>>>()
    };
    for _ in 0..levels {
        triangles = triangles
            .into_iter()
            .flat_map(|[a, b, c]| {
                let (ab, bc, ca) = (half(&a, &b), half(&b, &c), half(&c, &a));
                [
                    [a, ab.clone(), ca.clone()],
                    [ab.clone(), b, bc.clone()],
                    [ca.clone(), bc.clone(), c],
                    [ab, bc, ca],
                ]
            })
            .collect();
    }
    let mut made = Mesh::new(PrimitiveTopology::TriangleList, mesh.asset_usage);
    for (n, (attribute, width, _)) in kept.iter().enumerate() {
        let rows = triangles
            .iter()
            .flat_map(|t| t.iter().map(|v| v[n].clone()));
        let values = match width {
            2 => V::Float32x2(rows.map(|r| [r[0], r[1]]).collect()),
            3 => V::Float32x3(rows.map(|r| [r[0], r[1], r[2]]).collect()),
            _ => V::Float32x4(rows.map(|r| [r[0], r[1], r[2], r[3]]).collect()),
        };
        made.insert_attribute(*attribute, values);
    }
    Some(made)
}

/// A scene folder's `surfaces.json` (under `assets/`), its textures asked
/// for; empty where there is none.
pub fn read(folder: &str, assets: &AssetServer) -> HashMap<String, Surface> {
    let path = crate::assets_dir().join(folder).join("surfaces.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return HashMap::new();
    };
    let file: SurfacesFile = match serde_json::from_str(&text) {
        Ok(file) => file,
        Err(error) => {
            warn!("surface: {} not read ({error})", path.display());
            return HashMap::new();
        }
    };
    let mut textures: HashMap<String, Handle<Image>> = HashMap::new();
    let mut texture = |name: &str| -> Handle<Image> {
        textures
            .entry(name.to_string())
            .or_insert_with(|| {
                assets
                    .load_builder()
                    .with_settings(|s: &mut ImageLoaderSettings| {
                        s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                            address_mode_u: ImageAddressMode::Repeat,
                            address_mode_v: ImageAddressMode::Repeat,
                            ..ImageSamplerDescriptor::linear()
                        });
                    })
                    .load(format!("{folder}/{name}"))
            })
            .clone()
    };
    let found: HashMap<String, Surface> = file
        .surfaces
        .into_iter()
        .map(|(name, effects)| {
            let lines = effects.scanlines.as_ref();
            let surface = Surface {
                slots: effects.slots(),
                base: lines.map(|l| texture(&l.base.texture)),
                band: lines.map(|l| texture(&l.band.texture)),
                noise: lines.map(|l| texture(&l.noise.texture)),
                ..default()
            };
            (name, surface)
        })
        .collect();
    info!("surface: {} surfaces from {folder}", found.len());
    found
}

impl Surfaces {
    pub fn add(&mut self, found: HashMap<String, Surface>) {
        self.by_name.extend(found);
    }
}

/// A new wind, from the weather, written into every surface once.
/// The world's origin on the patterns, and on the gusts' fronts.
fn origin_slot(globe: &crate::world::planet::Globe, wind: &crate::world::wind::Wind) -> Vec4 {
    let tiled = globe.tiled_origin();
    Vec4::new(
        tiled.x,
        tiled.y,
        wind.gust_origin(globe.pattern_origin()),
        0.0,
    )
}

fn follow_wind(
    wind: Res<crate::world::wind::Wind>,
    globe: Res<crate::world::planet::Globe>,
    mut moved: MessageReader<crate::world::anchor::Rebased>,
    mut surfaced: ResMut<Assets<Surfaced>>,
) {
    let moved = moved.read().count() > 0;
    let blew = wind.is_changed() && !wind.is_added();
    if !moved && !blew {
        return;
    }
    let (slots, origin) = (wind.slots(), origin_slot(&globe, &wind));
    for (_, material) in surfaced.iter_mut() {
        material.extension.slots[WIND_SLOTS].copy_from_slice(&slots);
        material.extension.slots[ORIGIN] = origin;
    }
}

type Stores<'w> = (
    Res<'w, Assets<StandardMaterial>>,
    ResMut<'w, Assets<Surfaced>>,
    ResMut<'w, Assets<Mesh>>,
);

/// A scene in, every mesh in it whose material is a named surface takes
/// that surface's material.
fn restyle(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    mut surfaces: ResMut<Surfaces>,
    children: Query<&Children>,
    meshes: Query<(
        &GltfMaterialName,
        &MeshMaterial3d<StandardMaterial>,
        &Mesh3d,
    )>,
    (standard, mut surfaced, mut drawn): Stores,
    wind: Res<crate::world::wind::Wind>,
) {
    if surfaces.by_name.is_empty() {
        return;
    }
    let Surfaces {
        by_name,
        made,
        finer: cut,
    } = &mut *surfaces;
    for part in children.iter_descendants(ready.entity) {
        let Ok((name, material, mesh)) = meshes.get(part) else {
            continue;
        };
        let Some(surface) = by_name.get(&name.0) else {
            continue;
        };
        let handle = match made.get(&material.id()) {
            Some(handle) => handle.clone(),
            None => {
                let Some(base) = standard.get(&material.0) else {
                    continue;
                };
                let mut extension = surface.clone();
                extension.slots[WIND_SLOTS].copy_from_slice(&wind.slots());
                let handle = surfaced.add(Surfaced {
                    base: base.clone(),
                    extension,
                });
                made.insert(material.id(), handle.clone());
                debug!("surface: {} restyled", name.0);
                handle
            }
        };
        commands
            .entity(part)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle));
        if surface.slots[0].w > 2.5 {
            let bent = match cut.get(&mesh.id()) {
                Some(bent) => Some(bent.clone()),
                None => drawn
                    .get(&mesh.0)
                    .filter(|whole| whole.count_vertices() < BENDS)
                    .and_then(|whole| finer(whole, FINER))
                    .map(|bent| {
                        let bent = drawn.add(bent);
                        cut.insert(mesh.id(), bent.clone());
                        bent
                    }),
            };
            if let Some(bent) = bent {
                commands.entity(part).insert(Mesh3d(bent));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_cut_finer_keeps_its_shape_and_has_sixteen_times_the_triangles() {
        use bevy::asset::RenderAssetUsages;
        use bevy::mesh::{Indices, PrimitiveTopology};
        let mut quad = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        quad.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, -4.0, 0.0],
                [0.0, -4.0, 0.0],
            ],
        );
        quad.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        );
        quad.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
        let cut = finer(&quad, 2).unwrap();
        assert_eq!(cut.count_vertices(), 2 * 16 * 3);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(places)) =
            cut.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("positions");
        };
        assert!(
            places
                .iter()
                .all(|p| (0.0..=1.0).contains(&p[0]) && (-4.0..=0.0).contains(&p[1]))
        );
        assert!(places.iter().any(|p| p[1] == -1.0));
    }

    #[test]
    fn a_banner_sways_as_kind_three() {
        let banner: Effects =
            serde_json::from_str(r#"{"sway": {"kind": "banner", "strength": 0.05}}"#).unwrap();
        assert_eq!(banner.slots()[0].w, 3.0);
        assert!((banner.slots()[6].w - 0.05).abs() < 1e-6);
    }

    #[test]
    fn a_surface_with_no_effects_switches_none_on() {
        assert_eq!(Effects::default().slots(), [Vec4::ZERO; SLOTS]);
    }

    #[test]
    fn a_hologram_glows_and_slides_its_lines() {
        let effects: Effects = serde_json::from_str(
            r#"{"glow": {"colour": [0, 0.5, 1], "strength": 4},
                "scanlines": {"base": {"texture": "a", "uv": 0},
                              "band": {"texture": "b", "uv": 1, "tile": 5, "speed": [0.1, -0.1]},
                              "mix": 0.5,
                              "noise": {"texture": "c", "uv": 1, "tile": 15, "speed": [0, 0.1]},
                              "exp": 0.5},
                "a_later_effect": {"anything": 1}}"#,
        )
        .expect("parses, the unknown effect ignored");
        let s = effects.slots();
        assert_eq!(s[0], Vec4::new(1.0, 1.0, 0.0, 0.0));
        assert_eq!(s[1], Vec4::new(0.0, 2.0, 4.0, 0.0));
        assert_eq!(s[2], Vec4::new(5.0, 0.1, -0.1, 1.0));
        assert_eq!(s[4], Vec4::new(0.5, 0.5, 0.0, 0.0));
    }

    #[test]
    fn sway_names_its_kind() {
        let flutter: Effects =
            serde_json::from_str(r#"{"sway": {"kind": "flutter", "wind": [0.02, 0.1, 0]}}"#)
                .expect("parses");
        assert_eq!(flutter.slots()[0].w, 1.0);
        assert_eq!(flutter.slots()[6], Vec4::new(0.02, 0.1, 0.0, 1.0));
        let grass: Effects =
            serde_json::from_str(r#"{"sway": {"kind": "grass", "strength": 0.2}}"#)
                .expect("parses");
        assert_eq!(grass.slots()[0].w, 2.0);
        assert!((grass.slots()[6].w - 0.2).abs() < 1e-6);
    }

    #[test]
    fn the_city_surfaces_read_and_their_textures_are_there() {
        let Some(data) = crate::places::scene::data() else {
            return;
        };
        let dir = crate::assets_dir().join(&data.folder);
        let Ok(text) = std::fs::read_to_string(dir.join("surfaces.json")) else {
            return;
        };
        let file: SurfacesFile = serde_json::from_str(&text).expect("surfaces.json parses");
        assert!(!file.surfaces.is_empty());
        for (name, effects) in &file.surfaces {
            if let Some(lines) = &effects.scanlines {
                for layer in [&lines.base, &lines.band, &lines.noise] {
                    assert!(
                        dir.join(&layer.texture).exists(),
                        "{name}: {} missing",
                        layer.texture
                    );
                }
            }
        }
    }
}
