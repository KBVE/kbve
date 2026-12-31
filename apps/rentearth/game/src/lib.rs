pub mod actors;
pub mod base;
pub mod combat;
pub mod craft;
pub mod items;
pub mod places;
pub mod sound;
pub mod tools;
pub mod ui;
pub mod world;

/// The game's moon project id, as the tables name the games a row is for.
pub const GAME: &str = "rentearth";

use std::path::PathBuf;

use bevy::prelude::*;

/// Where the game's assets are read from: the crate's own `assets/`, since
/// the binary runs from `target/` where there is none.
pub fn assets_dir() -> PathBuf {
    crate::base::dev::get("RENTEARTH_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")))
}

pub fn run() {
    io_pool();
    let mut app = App::new();
    // `RENTEARTH_DIAG=1` logs frame times each second, and what the GPU can do.
    if crate::base::dev::set("RENTEARTH_DIAG") {
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::LogDiagnosticsPlugin::default(),
        ))
        .add_systems(Startup, gpu_features);
    }
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "RentEarth".into(),
                    // `RENTEARTH_VSYNC=0` shows frames as fast as they are
                    // made, so a bench reads the work and not the display.
                    // `RENTEARTH_WINDOW=<width>x<height>` opens it that size.
                    resolution: crate::base::dev::get("RENTEARTH_WINDOW")
                        .and_then(|v| {
                            let (w, h) = v.split_once('x')?;
                            Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))
                        })
                        .map_or_else(default, |(w, h)| (w, h).into()),
                    present_mode: match crate::base::dev::get("RENTEARTH_VSYNC") {
                        Some("0") => bevy::window::PresentMode::AutoNoVsync,
                        _ => bevy::window::PresentMode::AutoVsync,
                    },
                    // `RENTEARTH_BACKGROUND` opens it without taking the
                    // keyboard and pointer from whoever is at the machine,
                    // and over their windows: one covered is never drawn,
                    // and its film and shots came back black.
                    focused: !crate::base::dev::set("RENTEARTH_BACKGROUND"),
                    window_level: match crate::base::dev::set("RENTEARTH_BACKGROUND") {
                        true => bevy::window::WindowLevel::AlwaysOnTop,
                        false => bevy::window::WindowLevel::Normal,
                    },
                    ..default()
                }),
                ..default()
            })
            .set(bevy::log::LogPlugin {
                custom_layer: tools::costs::layer,
                ..default()
            })
            .set(AssetPlugin {
                file_path: assets_dir().to_string_lossy().into_owned(),
                ..default()
            })
            // It opens the sound device: `sound` adds it when it may play.
            .disable::<bevy::audio::AudioPlugin>(),
    )
    .add_plugins(Meshlets)
    .insert_resource(bevy::pbr::DefaultOpaqueRendererMethod::deferred())
    .add_plugins(avian3d::PhysicsPlugins::default())
    // Transforms are propagated once a frame, not again before each
    // physics step: that walked every figure's skeleton two or three times
    // a frame for nothing physics moves.
    .insert_resource(avian3d::physics_transform::PhysicsTransformConfig {
        propagate_before_physics: false,
        ..default()
    })
    .add_plugins((
        base::BasePlugin,
        ui::UiPlugin,
        world::WorldPlugin,
        places::PlacesPlugin,
        actors::ActorsPlugin,
        items::ItemsPlugin,
        combat::CombatPlugin,
        craft::CraftPlugin,
        sound::SoundPlugin,
        tools::ToolsPlugin,
    ))
    .run();
}

/// The asset loaders' threads, made before Bevy's TaskPoolPlugin would make
/// them (it keeps a pool already made), with a larger stack: a glTF waiting
/// on its textures loads others on top of itself, deep enough on a busy
/// machine to overflow 8 MB. A quarter of the cores, one to four, as Bevy.
fn io_pool() {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    bevy::tasks::IoTaskPool::get_or_init(|| {
        bevy::tasks::TaskPoolBuilder::new()
            .thread_name("IO Task Pool".to_string())
            .num_threads((cores / 4).clamp(1, 4))
            .stack_size(64 * 1024 * 1024)
            .build()
    });
}

/// Bevy's meshlet renderer, when built with the `meshlets` feature. Added
/// after DefaultPlugins: it loads its shaders through the asset server they
/// set up, and panicked at startup added before them.
struct Meshlets;

impl Plugin for Meshlets {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "meshlets")]
        _app.add_plugins(bevy::pbr::experimental::meshlet::MeshletPlugin {
            // 4 bytes of VRAM each; enough for a few million triangles in view.
            cluster_buffer_slots: 1 << 16,
        });
    }
}

/// Whether the GPU has what meshlets need (64-bit texture atomics) and what
/// mesh shaders need, logged once.
fn gpu_features(device: Res<bevy::render::renderer::RenderDevice>) {
    use bevy::render::settings::WgpuFeatures;
    let features = device.features();
    info!(
        "gpu: meshlets (TEXTURE_INT64_ATOMIC) {}, SHADER_INT64_ATOMIC_MIN_MAX {}, mesh shaders {}",
        features.contains(WgpuFeatures::TEXTURE_INT64_ATOMIC),
        features.contains(WgpuFeatures::SHADER_INT64_ATOMIC_MIN_MAX),
        features.contains(WgpuFeatures::EXPERIMENTAL_MESH_SHADER),
    );
}
