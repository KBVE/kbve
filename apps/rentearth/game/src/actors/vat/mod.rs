//! Vertex animation textures: a creature drawn with no skeleton, its every
//! vertex read out of a texture at its sequence's moment (`vat.wesl`). The
//! bake samples a level of detail through the sequences a crowd needs
//! (`bake/creature_to_glb.py`, the spec's "vat"); here they are loaded
//! ([`VatBake`]) and drawn through a [`VatMaterial`], a StandardMaterial whose
//! vertex stage is the VAT's.
//!
//! Every creature of a kind, level and skin is the same mesh and material,
//! so a crowd of them is one instanced draw. What one plays is its
//! [`MeshTag`] ([`tag`]): no animation player, no bones, nothing on the CPU
//! a frame but a tag written when it changes what it does.

use std::collections::HashMap;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::ImageSampler;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

pub struct VatPlugin;

impl Plugin for VatPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<VatMaterial>::default())
            .add_systems(Startup, compile);
    }
}

pub type VatMaterial = ExtendedMaterial<StandardMaterial, Vat>;

/// The most sequences one bake holds.
pub const CLIPS: usize = 32;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct Vat {
    /// Each sequence: first frame, frames, frames a second, loops (0 or 1).
    #[uniform(100)]
    pub clips: [Vec4; CLIPS],
    /// Texels across, rows a frame.
    #[uniform(101)]
    pub layout: Vec4,
    #[texture(102, sample_type = "float", filterable = false)]
    pub positions: Handle<Image>,
    #[texture(103, sample_type = "float", filterable = false)]
    pub normals: Handle<Image>,
}

impl MaterialExtension for Vat {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("5f0c8e3a-91d4-4b6e-a2c7-3e8d14b9f602");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        SHADER.id(),
        Shader::from_wesl(
            include_str!("vat.wesl"),
            "rentearth/vat/vat.wesl".to_owned(),
        ),
    );
}

/// A bake's layout, as `vat<lod>.json` has it.
#[derive(serde::Deserialize)]
struct Layout {
    width: u32,
    rows: u32,
    frames: u32,
    clips: HashMap<String, ClipRow>,
    meshes: Vec<String>,
}

#[derive(serde::Deserialize)]
struct ClipRow {
    first: u32,
    frames: u32,
    fps: f32,
    #[serde(rename = "loop")]
    looped: bool,
}

/// One level of a creature's VAT bake, ready to draw with.
#[derive(Clone, Debug)]
pub struct VatBake {
    pub positions: Handle<Image>,
    pub normals: Handle<Image>,
    /// Each sequence's row in [`Vat::clips`], by name, and its length in
    /// seconds.
    pub clips: HashMap<String, (u32, f32)>,
    pub table: [Vec4; CLIPS],
    pub layout: Vec4,
    /// The glTF meshes it was baked from, by name.
    pub meshes: Vec<String>,
}

impl VatBake {
    /// `<dir>/vat<level>.json` and its two textures, read now.
    pub fn read(dir: &std::path::Path, level: u32, images: &mut Assets<Image>) -> Option<Self> {
        let layout: Layout = serde_json::from_str(
            &std::fs::read_to_string(dir.join(format!("vat{level}.json"))).ok()?,
        )
        .ok()?;
        let size = Extent3d {
            width: layout.width,
            height: layout.frames * layout.rows,
            depth_or_array_layers: 1,
        };
        let texels = (size.width * size.height) as usize;
        let mut texture = |kind: &str, format: TextureFormat, bytes: usize| {
            let expected = texels * bytes;
            let data = std::fs::read(dir.join(format!("vat{level}_{kind}.bin"))).ok()?;
            if data.len() != expected {
                warn!(
                    "vat: vat{level}_{kind}.bin is {} bytes, not {expected}",
                    data.len()
                );
                return None;
            }
            let mut image = Image::new(
                size,
                TextureDimension::D2,
                data,
                format,
                RenderAssetUsages::RENDER_WORLD,
            );
            image.sampler = ImageSampler::nearest();
            Some(images.add(image))
        };
        let positions = texture("pos", TextureFormat::Rgba16Float, 8)?;
        let normals = texture("nrm", TextureFormat::Rgba8Snorm, 4)?;
        let mut table = [Vec4::ZERO; CLIPS];
        let mut clips = HashMap::new();
        let mut named: Vec<_> = layout.clips.into_iter().collect();
        named.sort_by_key(|(_, c)| c.first);
        for (i, (name, clip)) in named.into_iter().take(CLIPS).enumerate() {
            table[i] = Vec4::new(
                clip.first as f32,
                clip.frames as f32,
                clip.fps,
                if clip.looped { 1.0 } else { 0.0 },
            );
            clips.insert(name, (i as u32, clip.frames as f32 / clip.fps.max(1.0)));
        }
        Some(Self {
            positions,
            normals,
            clips,
            table,
            layout: Vec4::new(layout.width as f32, layout.rows as f32, 0.0, 0.0),
            meshes: layout.meshes,
        })
    }

    /// A material drawing this bake over a StandardMaterial.
    pub fn material(&self, base: StandardMaterial) -> VatMaterial {
        VatMaterial {
            base: matt(base),
            extension: Vat {
                clips: self.table,
                layout: self.layout,
                positions: self.positions.clone(),
                normals: self.normals.clone(),
            },
        }
    }
}

/// A material without its fine relief and polish: far off they only sparkle,
/// and antialiasing smears that over the whole of a creature as it moves.
fn matt(base: StandardMaterial) -> StandardMaterial {
    if base.metallic_roughness_texture.is_none() {
        return base;
    }
    StandardMaterial {
        normal_map_texture: None,
        metallic_roughness_texture: None,
        metallic: 0.0,
        perceptual_roughness: 0.75,
        ..base
    }
}

/// Milliseconds the shader's time wraps at (`Time::elapsed_secs_wrapped`).
const HOUR_MS: u32 = 3_600_000;

/// What an instance plays: sequence `clip` at `speed` times, begun at
/// `began` (seconds, the wrapped time the shader sees).
pub fn tag(clip: u32, speed: f32, began: f32) -> MeshTag {
    let tenths = (speed * 10.0).round().clamp(1.0, 31.0) as u32;
    let ms = ((began.rem_euclid(3600.0)) * 1000.0) as u32 % HOUR_MS;
    MeshTag::new((clip & 31) | (tenths << 5) | (ms << 10))
}

/// The tag's parts back: clip, speed, began.
pub fn untag(value: u32) -> (u32, f32, f32) {
    (
        value & 31,
        ((value >> 5) & 31) as f32 * 0.1,
        (value >> 10) as f32 * 0.001,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_holds_its_clip_speed_and_start() {
        let t = tag(7, 1.3, 3599.25);
        let (clip, speed, began) = untag(t.value);
        assert_eq!(clip, 7);
        assert!((speed - 1.3).abs() < 1e-4);
        assert!((began - 3599.25).abs() < 0.002);
        // Twenty-two bits hold an hour of milliseconds.
        const { assert!(HOUR_MS < 1 << 22) };
    }
}
