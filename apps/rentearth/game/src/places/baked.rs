//! The deck's baked light: what the city's glows throw on what is near them,
//! made once by `bin/city_light` into an ambient-cube volume, and added over
//! the lit picture by night in one pass after the deferred lighting.

use std::path::{Path, PathBuf};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::main_opaque_pass_3d;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::image::ImageSampler;
use bevy::pbr::deferred::deferred_lighting;
use bevy::prelude::*;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_3d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

use super::night::Night;
use super::scene::CityRoot;
use crate::actors::camera::Eye;

pub struct BakedPlugin;

impl Plugin for BakedPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<Baked>::default(),
            UniformComponentPlugin::<Baked>::default(),
            ExtractResourcePlugin::<Lightmap>::default(),
        ))
        .add_systems(Startup, (compile, load))
        .add_systems(Update, (arrive, follow).chain());
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .add_systems(RenderStartup, lay_out)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                draw.after(deferred_lighting)
                    .before(main_opaque_pass_3d)
                    .in_set(Core3dSystems::MainPass)
                    .in_set(Glowed),
            );
    }
}

/// The pass adding the volume's light, which the people's fill follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Glowed;

/// Where the deck's volume is kept, under the city's folder.
pub const FILE: &str = "city/mega_city/light/deck.light.bin";
const MAGIC: &[u8; 4] = b"RELV";
/// Of what the glows would throw as bright as they are drawn, the share
/// shown. A lent light at `glow::lend`'s lumens shades `base·power·cos·cos/(π d²)`
/// in Bevy, which is what a cell holds over π.
const SHARE: f32 = super::glow::SHARE;

/// The bake's box and cells in the city's frame, and how far and faint a glow it takes.
pub const LOW: Vec3 = Vec3::new(-130.0, -0.05, -330.0);
pub const HIGH: Vec3 = Vec3::new(500.0, 17.95, 125.0);
pub const CELL: Vec3 = Vec3::new(2.0, 1.5, 2.0);
pub const REACH: f32 = 14.0;
pub const FAINT: f32 = 0.004;
pub const ALBEDO: f32 = 0.3;
pub const BOUNCE_RAYS: usize = 6;

/// A hash of what the bake was made from: the scene, its catalog and glTFs, and how it was baked.
pub fn inputs(folder: &Path) -> Result<[u8; 32], String> {
    let how = format!(
        "{LOW} {HIGH} {CELL} {REACH} {FAINT} {ALBEDO} {BOUNCE_RAYS} {} {} {}",
        super::glow::LIT,
        super::glow::KINDLED,
        super::facade::BY_NIGHT
    );
    hashed(folder, &how)
}

/// A hash of a scene's folder (its scene, additions, removals, catalog and
/// glTFs) and `how` it was baked.
pub fn hashed(folder: &Path, how: &str) -> Result<[u8; 32], String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut take = |name: &str, bytes: &[u8]| {
        hash.update(name.as_bytes());
        hash.update(content_id(bytes));
    };
    for name in [
        "scene.json",
        super::scene::ADDITIONS,
        super::scene::REMOVALS,
    ] {
        let bytes = std::fs::read(folder.join(name)).unwrap_or_default();
        take(name, &bytes);
    }
    let catalog = std::fs::read(folder.join("city.json")).map_err(|e| e.to_string())?;
    take("city.json", &catalog);
    let parsed: serde_json::Value = serde_json::from_slice(&catalog).map_err(|e| e.to_string())?;
    let mut gltfs: Vec<&str> = parsed["pieces"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, piece)| piece["gltf"].as_str())
        .collect();
    gltfs.sort_unstable();
    for gltf in gltfs {
        let bytes = std::fs::read(folder.join(gltf)).map_err(|e| format!("{gltf}: {e}"))?;
        take(gltf, &bytes);
    }
    take("how", how.as_bytes());
    Ok(hash.finalize().into())
}

/// A file's SHA-256, read from its LFS pointer when that is all there is.
fn content_id(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let pointed = std::str::from_utf8(bytes)
        .ok()
        .filter(|text| text.starts_with("version https://git-lfs"))
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("oid sha256:"))
        })
        .filter(|hex| hex.len() == 64)
        .and_then(|hex| {
            let mut id = [0u8; 32];
            for (k, byte) in id.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hex[k * 2..k * 2 + 2], 16).ok()?;
            }
            Some(id)
        });
    pointed.unwrap_or_else(|| Sha256::digest(bytes).into())
}

/// An ambient-cube volume: for each cell, the light arriving on a face turned
/// to each of the six axes, packed as Bevy's irradiance volumes are, a
/// `(x, 2y, 3z)` grid of RGB9E5 texels.
#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub size: UVec3,
    /// [`inputs`] as the bake had them.
    pub made_from: [u8; 32],
    /// The first cell's middle and the step between cells, in the city's
    /// frame.
    pub origin: Vec3,
    pub cell: Vec3,
    pub texels: Vec<u32>,
}

impl Volume {
    pub fn new(size: UVec3, origin: Vec3, cell: Vec3, made_from: [u8; 32]) -> Self {
        let count = (size.x * size.y * size.z * 6) as usize;
        Self {
            size,
            made_from,
            origin,
            cell,
            texels: vec![0; count],
        }
    }

    /// The texel of one cell's side: `side` 0..6 is -x, +x, -y, +y, -z, +z.
    pub fn index(&self, at: UVec3, side: usize) -> usize {
        let (axis, positive) = (side / 2, side % 2 == 1);
        let x = at.x;
        let y = at.y + if positive { self.size.y } else { 0 };
        let z = at.z + axis as u32 * self.size.z;
        ((z * self.size.y * 2 + y) * self.size.x + x) as usize
    }

    /// The box the cells' middles span, grown by half a cell, in the city's
    /// frame.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let low = self.origin - self.cell * 0.5;
        (low, low + self.cell * self.size.as_vec3())
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        for v in self.size.to_array() {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in self
            .origin
            .to_array()
            .into_iter()
            .chain(self.cell.to_array())
        {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.made_from);
        let raw: Vec<u8> = self.texels.iter().flat_map(|t| t.to_le_bytes()).collect();
        out.extend(ruzstd::encoding::compress_to_vec(
            raw.as_slice(),
            ruzstd::encoding::CompressionLevel::Fastest,
        ));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, out).map_err(|e| e.to_string())
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        use std::io::Read;
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if bytes.get(..4) != Some(MAGIC) {
            return Err("not a light volume".into());
        }
        let word = |at: usize| -> Result<[u8; 4], String> {
            bytes
                .get(at..at + 4)
                .and_then(|b| b.try_into().ok())
                .ok_or_else(|| "a short header".to_string())
        };
        let size = UVec3::new(
            u32::from_le_bytes(word(4)?),
            u32::from_le_bytes(word(8)?),
            u32::from_le_bytes(word(12)?),
        );
        let float = |at: usize| word(at).map(f32::from_le_bytes);
        let origin = Vec3::new(float(16)?, float(20)?, float(24)?);
        let cell = Vec3::new(float(28)?, float(32)?, float(36)?);
        let made_from: [u8; 32] = bytes
            .get(40..72)
            .and_then(|b| b.try_into().ok())
            .ok_or("a short header")?;
        let mut raw = Vec::new();
        let mut packed = std::io::Cursor::new(&bytes[72..]);
        ruzstd::decoding::StreamingDecoder::new(&mut packed)
            .map_err(|e| e.to_string())?
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        let texels: Vec<u32> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        if texels.len() != (size.x * size.y * size.z * 6) as usize {
            return Err("its cells do not fill it".into());
        }
        Ok(Self {
            size,
            made_from,
            origin,
            cell,
            texels,
        })
    }
}

/// A colour as RGB9E5: three nine-bit mantissas over one shared exponent.
pub fn rgb9e5(c: Vec3) -> u32 {
    const MOST: f32 = 65408.0;
    let c = c.clamp(Vec3::ZERO, Vec3::splat(MOST));
    let top = c.max_element();
    if top < 1e-7 {
        return 0;
    }
    let mut exponent = (top.log2().floor() as i32).max(-16) + 16;
    let mut step = 2f32.powi(exponent - 24);
    if (top / step + 0.5).floor() >= 512.0 {
        step *= 2.0;
        exponent += 1;
    }
    let part = |v: f32| ((v / step + 0.5).floor() as u32).min(511);
    part(c.x) | part(c.y) << 9 | part(c.z) << 18 | (exponent as u32) << 27
}

pub fn from_rgb9e5(t: u32) -> Vec3 {
    let step = 2f32.powi((t >> 27) as i32 - 24);
    Vec3::new(
        (t & 511) as f32,
        ((t >> 9) & 511) as f32,
        ((t >> 18) & 511) as f32,
    ) * step
}

/// The volume's texture, once it is read.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct Lightmap(Handle<Image>);

/// The read, until it is in.
#[derive(Resource)]
struct Loading(Task<Option<Volume>>);

/// Where the volume stands, in the city's frame, once read.
#[derive(Resource)]
pub struct Bounds(pub (Vec3, Vec3));

fn path() -> PathBuf {
    crate::assets_dir().join(FILE)
}

fn load(mut commands: Commands) {
    let task = AsyncComputeTaskPool::get().spawn(async move {
        Volume::read(&path())
            .map_err(|error| warn!("baked light: {}: {error}", path().display()))
            .ok()
    });
    commands.insert_resource(Loading(task));
}

fn arrive(
    mut commands: Commands,
    loading: Option<ResMut<Loading>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(mut loading) = loading else {
        return;
    };
    let Some(read) = block_on(poll_once(&mut loading.0)) else {
        return;
    };
    commands.remove_resource::<Loading>();
    let Some(volume) = read else {
        return;
    };
    let size = volume.size;
    let mut image = Image::new(
        Extent3d {
            width: size.x,
            height: size.y * 2,
            depth_or_array_layers: size.z * 3,
        },
        TextureDimension::D3,
        volume.texels.iter().flat_map(|t| t.to_le_bytes()).collect(),
        TextureFormat::Rgb9e5Ufloat,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    info!(
        "baked light: {}x{}x{} cells of {} m",
        size.x, size.y, size.z, volume.cell
    );
    commands.insert_resource(Bounds(volume.bounds()));
    commands.insert_resource(Lightmap(images.add(image)));
}

/// What `baked.wesl` reads: the world to the volume's unit box, and how much
/// of it is shown.
#[derive(Component, Clone, Copy, ExtractComponent, ShaderType, PartialEq)]
#[extract_app(RenderApp)]
struct Baked {
    from_world: Mat4,
    share: Vec4,
}

fn follow(
    mut commands: Commands,
    bounds: Option<Res<Bounds>>,
    night: Res<Night>,
    root: Query<&GlobalTransform, With<CityRoot>>,
    mut eyes: Query<(Entity, Option<&mut Baked>), With<Eye>>,
) {
    let (Some(bounds), Ok(root)) = (bounds, root.single()) else {
        return;
    };
    let (low, high) = bounds.0;
    let from_city = Mat4::from_scale(1.0 / (high - low)) * Mat4::from_translation(-low);
    let wanted = Baked {
        from_world: from_city * root.to_matrix().inverse(),
        share: Vec4::new(SHARE * night.0 / std::f32::consts::PI, 0.0, 0.0, 0.0),
    };
    for (eye, held) in &mut eyes {
        match held {
            Some(mut held) => {
                held.set_if_neq(wanted);
            }
            None => {
                commands.entity(eye).insert(wanted);
            }
        }
    }
}

const SHADER: Handle<Shader> = uuid_handle!("6f2c8a41-93d5-4b7e-a0c8-5e17d2b9f364");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("baked.wesl"),
            "rentearth/places/baked.wesl".to_owned(),
        ),
    );
}

#[derive(Resource)]
struct Laid {
    layout: BindGroupLayoutDescriptor,
    fullscreen: FullscreenShader,
    pipeline: Option<(TextureFormat, CachedRenderPipelineId)>,
}

fn lay_out(mut commands: Commands, fullscreen: Res<FullscreenShader>) {
    commands.insert_resource(Laid {
        layout: BindGroupLayoutDescriptor::new(
            "baked_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    uniform_buffer::<ViewUniform>(true),
                    texture_2d(TextureSampleType::Uint),
                    texture_depth_2d(),
                    uniform_buffer::<Baked>(true),
                    texture_3d(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                ),
            ),
        ),
        fullscreen: fullscreen.clone(),
        pipeline: None,
    });
}

fn prepare(
    laid: Option<ResMut<Laid>>,
    cache: Res<PipelineCache>,
    eyes: Query<&ExtractedView, With<Baked>>,
) {
    let (Some(mut laid), Ok(eye)) = (laid, eyes.single()) else {
        return;
    };
    let format = eye.target_format;
    if laid.pipeline.is_some_and(|(of, _)| of == format) {
        return;
    }
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("baked".into()),
        layout: vec![laid.layout.clone()],
        vertex: laid.fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            targets: vec![Some(ColorTargetState {
                format,
                blend: Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent::OVER,
                }),
                write_mask: ColorWrites::COLOR,
            })],
            ..default()
        }),
        ..default()
    });
    laid.pipeline = Some((format, id));
}

#[allow(clippy::too_many_arguments)]
fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Baked>,
    )>,
    laid: Res<Laid>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    baked: Res<ComponentUniforms<Baked>>,
    lightmap: Option<Res<Lightmap>>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (target, textures, offset, index) = view.into_inner();
    let Some(pipeline) = laid
        .pipeline
        .and_then(|(_, id)| cache.get_render_pipeline(id))
    else {
        return;
    };
    let (Some(gbuffer), Some(depths), Some(views), Some(uniforms), Some(volume)) = (
        textures.deferred_view(),
        textures.depth_only_view(),
        views.uniforms.binding(),
        baked.uniforms().binding(),
        lightmap.and_then(|map| images.get(&map.0)),
    ) else {
        return;
    };
    let group = ctx.render_device().create_bind_group(
        "baked",
        &cache.get_bind_group_layout(&laid.layout),
        &BindGroupEntries::sequential((
            views,
            gbuffer,
            depths,
            uniforms,
            &volume.texture_view,
            &volume.sampler,
        )),
    );
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("baked"),
        color_attachments: &[Some(target.get_color_attachment())],
        ..default()
    });
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[offset.offset, index.index()]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_comes_back_from_rgb9e5_near_as_it_went() {
        for c in [
            Vec3::new(0.25, 1.0, 3.5),
            Vec3::new(1200.0, 3.0, 0.0),
            Vec3::splat(0.001),
        ] {
            let back = from_rgb9e5(rgb9e5(c));
            assert!(
                (back - c).abs().max_element() <= c.max_element() / 256.0,
                "{c} {back}"
            );
        }
        assert_eq!(rgb9e5(Vec3::ZERO), 0);
    }

    #[test]
    fn a_volume_is_read_back_as_written() {
        let mut volume = Volume::new(
            UVec3::new(3, 2, 4),
            Vec3::new(1.0, 0.5, -2.0),
            Vec3::ONE,
            [7; 32],
        );
        for (k, t) in volume.texels.iter_mut().enumerate() {
            *t = rgb9e5(Vec3::splat(k as f32 * 0.1));
        }
        let path =
            std::env::temp_dir().join(format!("rentearth-volume-{}.bin", std::process::id()));
        volume.write(&path).unwrap();
        let back = Volume::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(back, volume);
    }

    #[test]
    fn each_side_of_each_cell_has_its_own_texel() {
        let volume = Volume::new(UVec3::new(3, 2, 4), Vec3::ZERO, Vec3::ONE, [0; 32]);
        let mut seen = std::collections::HashSet::new();
        for x in 0..3 {
            for y in 0..2 {
                for z in 0..4 {
                    for side in 0..6 {
                        assert!(seen.insert(volume.index(UVec3::new(x, y, z), side)));
                    }
                }
            }
        }
        assert_eq!(seen.len(), volume.texels.len());
        assert!(seen.iter().all(|&i| i < volume.texels.len()));
    }

    #[test]
    fn a_pointer_and_its_file_are_one_input() {
        let file = b"a piece";
        let id = content_id(file);
        let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let pointer =
            format!("version https://git-lfs.github.com/spec/v1\noid sha256:{hex}\nsize 7\n");
        assert_eq!(content_id(pointer.as_bytes()), id);
    }

    #[test]
    fn the_baked_light_was_made_from_the_city_as_it_is() {
        let path = path();
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!("no baked light at {}", path.display());
            return;
        };
        if bytes.starts_with(b"version https://git-lfs") {
            eprintln!("the baked light is an LFS pointer; not checked");
            return;
        }
        let folder = path
            .ancestors()
            .nth(2)
            .expect("the volume is under the city's folder");
        let volume = Volume::read(&path).expect("the baked light reads");
        assert_eq!(
            volume.made_from,
            inputs(folder).expect("the city's files read"),
            "the city changed since its light was baked: run bin/city_light"
        );
    }
}
