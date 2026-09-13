//! Ground material: world-space tiling over mipped layer arrays, blended by slope and height.

use bevy::asset::RenderAssetUsages;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDataOrder, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages,
};
use bevy::shader::ShaderRef;

/// Path of the fragment shader backing [`TerrainExtension`].
pub const TERRAIN_SHADER: &str = "shaders/terrain.wgsl";

/// Strip of stacked ground colours, in the order the shader indexes them.
pub const ALBEDO_STRIP: &str = "terrain/ground_albedo.png";

/// Strip of stacked ground normals, matching [`ALBEDO_STRIP`] layer for layer.
pub const NORMAL_STRIP: &str = "terrain/ground_normal.png";

/// Number of ground layers packed into each array texture.
pub const LAYER_COUNT: u32 = 4;

/// The ground material: a [`StandardMaterial`] with the splat blend layered on top.
pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

/// A correctly shaped stand-in for the two ground arrays.
///
/// The material is built in `seed_terrain`, before the strips it wants have
/// finished loading, and both bindings it declares are `2d_array`.
/// `Handle::default()` resolves to bevy's built-in 1x1 white image, which is a
/// plain 2D texture -- so until the real arrays arrive, every frame that draws
/// ground fails wgpu validation with "dimension e2D doesn't match the expected
/// dimension e2DArray", and bevy 0.19 treats a validation error as fatal and
/// quits the app.
///
/// Whether that window is ever reached is a race between the PNG decode and the
/// first terrain draw. A developer machine with a warm cache wins it every
/// time, which is why this has never been seen; a cold CDN, a slow connection
/// or a software renderer loses it, and the game exits partway through loading
/// with nothing in the log that names the ground.
///
/// One layer of flat colour, at the layer count the shader indexes, so the
/// binding is valid from the first frame and the swap in `adopt_ground_strips`
/// is an upgrade rather than a repair.
pub fn blank_layers(srgb: bool) -> Image {
    // Mid grey reads as unlit ground for the frame or two it is visible;
    // a flat +Z normal leaves the lighting alone.
    let texel: [u8; 4] = if srgb {
        [128, 128, 128, 255]
    } else {
        [128, 128, 255, 255]
    };

    Image {
        data: Some(texel.repeat(LAYER_COUNT as usize)),
        data_order: TextureDataOrder::LayerMajor,
        texture_descriptor: TextureDescriptor {
            label: Some("terrain_layers_blank"),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: LAYER_COUNT,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if srgb {
                TextureFormat::Rgba8UnormSrgb
            } else {
                TextureFormat::Rgba8Unorm
            },
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        sampler: ImageSampler::Default,
        texture_view_descriptor: None,
        asset_usage: RenderAssetUsages::RENDER_WORLD,
        copy_on_resize: false,
    }
}

/// Uniform half of [`TerrainExtension`], mirrored by `TerrainParams` in the shader.
#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct TerrainParams {
    /// Texture repeats per world meter.
    pub tile_scale: f32,
    /// Multiplier applied to `tile_scale` for the repetition-breaking tint tap.
    pub macro_scale: f32,
    /// Slope, as `1 - normal.y`, at which rock takes over.
    pub rock_slope: f32,
    /// World height below which sand takes over.
    pub sand_level: f32,
    /// World height above which snow takes over.
    pub snow_level: f32,
    /// Half-width in meters of every height transition.
    pub blend_range: f32,
    /// How strongly the macro tap modulates the detail blend.
    pub macro_strength: f32,
    /// Albedo multiplier at the water line.
    pub wet_darkening: f32,
    /// Roughness of fully soaked ground.
    pub wet_roughness: f32,
    /// How far the sampled normals tilt the surface.
    pub normal_strength: f32,
    /// Scale of the second, rotated sampling that regions are mixed toward.
    pub variant_scale: f32,
    /// How often the world switches between the two samplings, in cycles per meter.
    pub variant_frequency: f32,
}

impl Default for TerrainParams {
    fn default() -> Self {
        Self {
            tile_scale: 0.09,
            macro_scale: 0.045,
            rock_slope: 0.42,
            sand_level: -8.0,
            snow_level: 30.0,
            blend_range: 5.0,
            macro_strength: 0.55,
            wet_darkening: 0.52,
            wet_roughness: 0.22,
            // Art direction, not a property of the ground: painted layers carry
            // their lighting in the albedo and want almost none of this, while
            // photoscanned ones are mostly relief and want all of it.
            normal_strength: super::style::active().normal_strength,
            variant_scale: 0.43,
            variant_frequency: 0.012,
        }
    }
}

/// Uniform half of the blood mask, mirrored by `BloodParams` in the shader.
///
/// Field order is the layout: the `Vec3` sits on a 16-byte boundary so the struct
/// encodes the same on both sides without hand-written padding.
#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct BloodParams {
    /// World position of the mask's lower corner, in metres.
    pub origin: Vec2,
    /// How many metres of world the mask spans, or zero while no mask is bound.
    pub extent: f32,
    /// Coverage at which the mask starts reading as blood rather than damp ground.
    pub threshold: f32,
    pub color: Vec3,
    /// Roughness of wet blood, well below any ground it covers.
    pub roughness: f32,
    /// How much of the ground beneath still shows through at full coverage.
    pub blending: f32,
}

impl Default for BloodParams {
    fn default() -> Self {
        Self {
            origin: Vec2::ZERO,
            extent: 0.0,
            threshold: 0.22,
            color: Vec3::new(0.24, 0.012, 0.012),
            roughness: 0.12,
            blending: 0.15,
        }
    }
}

/// Extension bindings; indices start at 100 to clear [`StandardMaterial`].
#[derive(Asset, AsBindGroup, Reflect, Clone, Debug)]
pub struct TerrainExtension {
    #[uniform(100)]
    pub params: TerrainParams,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub layers: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    #[sampler(104)]
    pub normals: Handle<Image>,
    #[uniform(105)]
    pub blood_params: BloodParams,
    #[texture(106)]
    #[sampler(107)]
    pub blood: Handle<Image>,
}

impl MaterialExtension for TerrainExtension {
    fn fragment_shader() -> ShaderRef {
        TERRAIN_SHADER.into()
    }
}

/// Loads the two strips; normals must not be read as colour or the vectors are skewed by gamma.
pub fn load_ground_strips(assets: &AssetServer) -> (Handle<Image>, Handle<Image>) {
    (
        assets.load(ALBEDO_STRIP),
        assets
            .load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| settings.is_srgb = false)
            .load(NORMAL_STRIP),
    )
}

/// Decode table for the strips, built once because the slicing does millions of these.
fn srgb_table() -> [f32; 256] {
    let mut table = [0.0; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let value = index as f32 / 255.0;
        *entry = if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        };
    }
    table
}

fn linear_to_srgb(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let encoded = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0 + 0.5) as u8
}

/// Averages one level down to half resolution on each axis.
fn downsample(level: &[[f32; 4]], size: u32) -> Vec<[f32; 4]> {
    let half = (size / 2).max(1);
    let mut next = Vec::with_capacity((half * half) as usize);
    for y in 0..half {
        for x in 0..half {
            let mut sum = [0.0; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let texel = level[((y * 2 + dy) * size + (x * 2 + dx)) as usize];
                for channel in 0..4 {
                    sum[channel] += texel[channel];
                }
            }
            next.push(sum.map(|total| total * 0.25));
        }
    }
    next
}

fn encode(level: &[[f32; 4]], srgb: bool, into: &mut Vec<u8>) {
    for texel in level {
        if srgb {
            into.extend_from_slice(&[
                linear_to_srgb(texel[0]),
                linear_to_srgb(texel[1]),
                linear_to_srgb(texel[2]),
                255,
            ]);
        } else {
            let vector = Vec3::new(texel[0], texel[1], texel[2]) * 2.0 - Vec3::ONE;
            let unit = vector.normalize_or(Vec3::Z) * 0.5 + Vec3::splat(0.5);
            into.extend_from_slice(&[
                (unit.x * 255.0 + 0.5) as u8,
                (unit.y * 255.0 + 0.5) as u8,
                (unit.z * 255.0 + 0.5) as u8,
                255,
            ]);
        }
    }
}

/// Slices a stacked strip into an array texture with a full mip chain.
///
/// Bevy 0.19 generates no mipmaps, and a ground plane at a grazing angle is the worst case for
/// the shimmer you get without them, so the chain is built here rather than left to the loader.
/// Colour is filtered in linear space and normals are re-normalised, because averaging either one
/// in its stored encoding bends it.
pub fn layer_array(strip: &Image, srgb: bool) -> Option<Image> {
    let size = strip.texture_descriptor.size;
    let (width, height) = (size.width, size.height);
    if width == 0 || height != width * LAYER_COUNT {
        return None;
    }
    let source = strip.data.as_ref()?;
    if source.len() < (width * height * 4) as usize {
        return None;
    }

    let decode = srgb_table();
    let mip_level_count = width.ilog2() + 1;
    let mut data = Vec::new();
    for layer in 0..LAYER_COUNT {
        let mut level: Vec<[f32; 4]> = (0..width * width)
            .map(|index| {
                let x = index % width;
                let y = layer * width + index / width;
                let at = ((y * width + x) * 4) as usize;
                if srgb {
                    [
                        decode[source[at] as usize],
                        decode[source[at + 1] as usize],
                        decode[source[at + 2] as usize],
                        1.0,
                    ]
                } else {
                    [
                        source[at] as f32 / 255.0,
                        source[at + 1] as f32 / 255.0,
                        source[at + 2] as f32 / 255.0,
                        1.0,
                    ]
                }
            })
            .collect();

        let mut level_size = width;
        loop {
            encode(&level, srgb, &mut data);
            if level_size == 1 {
                break;
            }
            level = downsample(&level, level_size);
            level_size /= 2;
        }
    }

    Some(Image {
        data: Some(data),
        data_order: TextureDataOrder::LayerMajor,
        texture_descriptor: TextureDescriptor {
            label: Some("terrain_layers"),
            size: Extent3d {
                width,
                height: width,
                depth_or_array_layers: LAYER_COUNT,
            },
            mip_level_count,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if srgb {
                TextureFormat::Rgba8UnormSrgb
            } else {
                TextureFormat::Rgba8Unorm
            },
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        sampler: ImageSampler::Descriptor(ImageSamplerDescriptor {
            label: Some("terrain_layers".into()),
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            address_mode_w: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: 8,
            ..default()
        }),
        texture_view_descriptor: None,
        asset_usage: RenderAssetUsages::RENDER_WORLD,
        copy_on_resize: false,
    })
}
