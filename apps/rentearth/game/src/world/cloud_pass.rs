//! The cloud layer marched at one pixel of each 4×4 a frame, a different one
//! each frame, and the rest carried from the frames before to where the layer
//! now stands (Schneider, *Horizon Zero Dawn*, 2015). Two offscreen passes
//! ahead of the eye's: the march, and the whole picture of the layer, which
//! the dome lays over the eye's (`clouds.wesl`).

use bevy::asset::uuid_handle;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraUpdateSystems, Exposure, Hdr, NormalizedRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{Material2d, Material2dPlugin};
use bevy::window::PrimaryWindow;

use crate::actors::camera::Eye;
use crate::world::clouds::{self, Clouds, Sky};

/// The marched sixteenth.
const TRACE: Handle<Image> = uuid_handle!("a9e4c2d7-31b6-4f08-8d5e-6c0b97f2a143");
/// The layer's whole picture, one written each frame while the other is read.
pub(crate) const SEEN: [Handle<Image>; 2] = [
    uuid_handle!("2c7f9a14-e3d8-4b62-90a5-d18e6b3f7c29"),
    uuid_handle!("f05b3e82-7a49-4c1d-b6e3-94a2c8d07f51"),
];
/// How much of the light the layer lets through along each line toward it,
/// over a square across the light about the eye (`cloud_march::shadow_of`).
pub(crate) const SHADOW: Handle<Image> = uuid_handle!("d6a1f3c8-4e20-4b97-a53d-8c0e72b91f45");
/// The same over a square eight times as wide, for the shadow past [`SHADOW`].
pub(crate) const SHADOW_FAR: Handle<Image> = uuid_handle!("3f9c0b72-e85d-4a16-b4c7-61d2e0a8f935");
/// Texels a side of [`SHADOW`], and metres from its middle to an edge, near
/// and far.
const SHADOW_SIDE: u32 = 512;
const SHADOW_REACH: [f32; 2] = [20_000.0, 160_000.0];
/// A step of the eye's in one frame past which both shadows are drawn, metres.
const SHADOW_JUMP: f32 = 300.0;
/// Frames between one drawing of a shadow and its next.
const SHADOW_EVERY: u32 = 8;
pub(crate) const FRAME: Handle<ShaderBuffer> = uuid_handle!("6d81b0f3-a2c5-4e97-8f34-0b7e5d9a2c16");
const RESOLVES: [Handle<Resolve>; 2] = [
    uuid_handle!("b48e2d06-c97a-4f31-a0d5-3e6f1b8c9274"),
    uuid_handle!("17c3f9e5-08b2-4d6a-93e7-c5a40f2d81b8"),
];
/// Render layers of the passes, seen by no other camera.
const LAYERS: [usize; 5] = [28, 29, 30, 31, 27];
/// `RENTEARTH_CLOUDS=full` marches every pixel every frame, as a measure of
/// what the sixteenth costs and loses.
fn stride() -> u32 {
    if crate::base::dev::get("RENTEARTH_CLOUDS").is_some_and(|v| v == "full") {
        1
    } else {
        4
    }
}

/// The order the 4×4's pixels are marched in, each far from the last.
const ORDER: [u32; 16] = [0, 10, 2, 8, 5, 15, 7, 13, 1, 11, 3, 9, 4, 14, 6, 12];

pub struct CloudPassPlugin;

impl Plugin for CloudPassPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            Material2dPlugin::<Clouds>::default(),
            Material2dPlugin::<Resolve>::default(),
        ))
        .init_resource::<Picture>()
        .add_systems(Startup, spawn)
        .add_systems(
            PostUpdate,
            (
                resize.before(CameraUpdateSystems),
                frame
                    .after(CameraUpdateSystems)
                    .after(TransformSystems::Propagate),
            ),
        );
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct Resolve {
    #[texture(0)]
    #[sampler(1)]
    trace: Handle<Image>,
    #[texture(2)]
    #[sampler(3)]
    history: Handle<Image>,
    #[storage(4, read_only)]
    frame: Handle<ShaderBuffer>,
    #[storage(5, read_only)]
    layer: Handle<ShaderBuffer>,
}

impl Material2d for Resolve {
    fn fragment_shader() -> ShaderRef {
        clouds::RESOLVE.into()
    }
}

/// Which pass a camera draws: the march, the picture into `SEEN[n - 1]`, or
/// at 3 and 4 the shadow near and far.
#[derive(Component)]
struct Pass(usize);

fn target(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba16Float, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

fn spawn(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut resolves: ResMut<Assets<Resolve>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    for handle in [&TRACE, &SEEN[0], &SEEN[1]] {
        let _ = images.insert(handle, target(1, 1));
    }
    for handle in [&SHADOW, &SHADOW_FAR] {
        let _ = images.insert(handle, target(SHADOW_SIDE, SHADOW_SIDE));
    }
    crate::base::held::put_all(&mut buffers, &FRAME, &[Vec4::ZERO; 17]);
    for n in 0..2 {
        let _ = resolves.insert(
            &RESOLVES[n],
            Resolve {
                trace: TRACE,
                history: SEEN[1 - n].clone(),
                frame: FRAME,
                layer: clouds::LAYER,
            },
        );
    }
    // Far larger than any picture, so it covers the whole of each.
    let sheet = meshes.add(Rectangle::new(1.0e6, 1.0e6));
    // The shadows' sheets are told from the march's by their texture
    // coordinates, below nought: all share the one material.
    let mut shadow_sheet = |at: f32| {
        meshes.add(
            Mesh::from(Rectangle::new(1.0e6, 1.0e6))
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[at, at]; 4]),
        )
    };
    let shadow_sheets = [shadow_sheet(-1.0), shadow_sheet(-2.0)];
    for (pass, layer) in LAYERS.into_iter().enumerate() {
        let (into, order) = match pass {
            0 => (TRACE, -3),
            3 => (SHADOW, -4),
            4 => (SHADOW_FAR, -5),
            n => (SEEN[n - 1].clone(), -2),
        };
        commands.spawn((
            Pass(pass),
            Camera2d,
            Camera {
                order,
                is_active: pass != 2,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                ..default()
            },
            RenderTarget::Image(into.into()),
            Hdr,
            Msaa::Off,
            Tonemapping::None,
            DebandDither::Disabled,
            RenderLayers::layer(layer),
        ));
        let laid = match pass {
            3 | 4 => shadow_sheets[pass - 3].clone(),
            _ => sheet.clone(),
        };
        // Drawn wherever the ship is, in the air or out of it.
        let sheet = (
            Mesh2d(laid),
            RenderLayers::layer(layer),
            crate::world::space::Aloft,
        );
        match pass {
            0 | 3 | 4 => commands.spawn((sheet, MeshMaterial2d(clouds::MATERIAL))),
            n => commands.spawn((sheet, MeshMaterial2d(RESOLVES[n - 1].clone()))),
        };
    }
}

#[derive(Resource)]
struct Picture {
    size: UVec2,
    number: u32,
    stride: u32,
    /// Frames left to bind the targets afresh: a material prepared before its
    /// images keeps the old ones.
    rebind: u8,
}

impl Default for Picture {
    fn default() -> Self {
        Self {
            size: UVec2::ZERO,
            number: 0,
            stride: stride(),
            rebind: 0,
        }
    }
}

/// Pixels high the layer's picture is at most: it is soft, and on a taller
/// screen is drawn up to it.
const TALLEST: u32 = 1440;

fn drawn_at(full: UVec2) -> UVec2 {
    match full.y > TALLEST {
        true => UVec2::new((full.x * TALLEST / full.y).max(1), TALLEST),
        false => full,
    }
}

/// Sizes the march and the picture written this frame to the eye's; the one
/// read is read by where on it, so the frame before carries over a resize.
#[allow(clippy::too_many_arguments)]
fn resize(
    eye: Query<&RenderTarget, With<Eye>>,
    primary: Query<Entity, With<PrimaryWindow>>,
    windows: Query<&Window>,
    mut passes: Query<&mut Projection, With<Pass>>,
    domes: Query<&MeshMaterial3d<Sky>>,
    mut images: ResMut<Assets<Image>>,
    mut skies: ResMut<Assets<Sky>>,
    mut resolves: ResMut<Assets<Resolve>>,
    mut picture: ResMut<Picture>,
) {
    let full = eye
        .single()
        .ok()
        .and_then(|target| target.normalize(primary.single().ok()))
        .and_then(|target| match target {
            NormalizedRenderTarget::Window(window) => {
                windows.get(window.entity()).ok().map(Window::physical_size)
            }
            NormalizedRenderTarget::Image(image) => images.get(&image.handle).map(Image::size),
            _ => None,
        })
        .filter(|s| s.x > 0 && s.y > 0);
    let Some(full) = full else {
        return;
    };
    let full = drawn_at(full);
    picture.size = full;
    let writes = (picture.number % 2) as usize;
    let mut changed = false;
    for (handle, size) in [
        (&TRACE, (full + picture.stride - 1) / picture.stride),
        (&SEEN[writes], full),
    ] {
        if images.get(handle).is_some_and(|image| image.size() != size) {
            let _ = images.insert(handle, target(size.x, size.y));
            changed = true;
        }
    }
    if changed {
        // So the cameras measure their targets this frame, not the next.
        for mut projection in &mut passes {
            projection.set_changed();
        }
        picture.rebind = 2;
    }
    if picture.rebind > 0 {
        picture.rebind -= 1;
        for handle in &RESOLVES {
            if let Some(resolve) = resolves.get_mut(handle) {
                resolve.into_inner();
            }
        }
        for dome in &domes {
            if let Some(sky) = skies.get_mut(&dome.0) {
                sky.into_inner();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn frame(
    eye: Query<(&Camera, &GlobalTransform, Option<&Exposure>), With<Eye>>,
    mut passes: Query<(&Pass, &mut Camera), Without<Eye>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut picture: ResMut<Picture>,
    mut held: Local<(Mat4, Vec3)>,
    mut squares: Local<[Vec4; 3]>,
    day: Res<crate::world::sky::Day>,
) {
    let Ok((camera, transform, exposure)) = eye.single() else {
        return;
    };
    let full = picture.size;
    if full == UVec2::ZERO {
        return;
    }
    // High out of the air the ball draws all the cloud there is.
    let drawn = (buffers.get(&crate::world::cloud_map::OVERHEAD))
        .and_then(|b| b.cast_slice::<Vec4>().map(|over| over[7].z > 0.0))
        .unwrap_or(true);
    if !drawn {
        picture.number = 0;
        for (_, mut camera) in &mut passes {
            if camera.is_active {
                camera.is_active = false;
            }
        }
        return;
    }
    let number = picture.number;
    let (before, was) = *held;
    let stride = picture.stride;
    // Where a cloud is carried to in the world since the frame before: by
    // the wind and by the world laid out afresh about the eye.
    let laid = buffers
        .get(&clouds::LAYER)
        .and_then(|b| b.cast_slice::<Vec4>().map(|l| (l[0], l[1])));
    let carried = laid.map_or(Vec3::ZERO, |(drift, middle)| {
        Vec3::new(drift.z, middle.y, drift.w)
    });
    let moved = if number == 0 {
        Vec3::ZERO
    } else {
        carried - was
    };
    let clip_from_world = camera.clip_from_view() * transform.to_matrix().inverse();
    let writes = (number % 2) as usize;
    let at = match stride {
        4 => ORDER[(number % 16) as usize],
        _ => 0,
    };
    let exposure = exposure.copied().unwrap_or_default().exposure();
    let turned = Mat4::from_quat(transform.rotation()).inverse();
    let world_from_clip = (camera.clip_from_view() * turned).inverse();
    let mut values = [Vec4::ZERO; 17];
    values[..4].copy_from_slice(&world_from_clip.to_cols_array_2d().map(Vec4::from_array));
    values[4..8].copy_from_slice(&before.to_cols_array_2d().map(Vec4::from_array));
    values[8] = transform.translation().extend(exposure);
    values[9] = Vec4::new(
        full.x as f32,
        full.y as f32,
        (at % 4) as f32,
        (at / 4) as f32,
    );
    values[10] = Vec4::new(
        number as f32,
        writes as f32,
        f32::from(number == 0),
        stride as f32,
    );
    values[11] = moved.extend(0.0);
    // The shadow's square, across the light and held to whole texels of
    // itself, so its edges do not crawl as the eye goes.
    let (toward, _) = clouds::lamp(&day);
    let across = toward.any_orthonormal_vector();
    let along = toward.cross(across);
    let at = transform.translation();
    let middle = |reach: f32| {
        let texel = 2.0 * reach / SHADOW_SIDE as f32;
        let snap = |axis: Vec3| (at.dot(axis) / texel).round() * texel;
        across * snap(across) + along * snap(along) + toward * at.dot(toward)
    };
    values[12] = toward.extend(SHADOW_REACH[0]);
    values[13] = across.extend(SHADOW_SIDE as f32);
    values[14] = along.extend(0.0);
    // The two shadows are drawn in turn, each read where it was last drawn.
    let both = number == 0 || at.distance(squares[2].truncate()) > SHADOW_JUMP;
    let turn = number % SHADOW_EVERY;
    let drawn = [both || turn == 0, both || turn == SHADOW_EVERY / 2];
    for (n, reach) in SHADOW_REACH.into_iter().enumerate() {
        if drawn[n] {
            squares[n] = middle(reach).extend(reach);
        }
        values[15 + n] = squares[n];
    }
    squares[2] = at.extend(0.0);
    crate::base::held::put_all(&mut buffers, &FRAME, &values);
    for (pass, mut camera) in &mut passes {
        let active = match pass.0 {
            0 => true,
            n @ (3 | 4) => drawn[n - 3],
            n => n == writes + 1,
        };
        if camera.is_active != active {
            camera.is_active = active;
        }
    }
    picture.number = number.wrapping_add(1);
    *held = (clip_from_world, carried);
}
