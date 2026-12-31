//! Hosts a Bevy `App` on an externally provided surface.
//!
//! This is the engine half of the bridge and it knows nothing about any
//! particular game: it builds the wgpu device from the platform surface, hands
//! those resources to Bevy as `RenderCreation::Manual`, stands up the base
//! plugin set, and then calls back into the caller to add whatever the game is.
//! One `render()` is one `App::update()`.
//!
//! The same host serves the mobile FFI path and the Tauri desktop path. Both
//! start from something implementing `raw-window-handle` 0.6 -- a CAMetalLayer,
//! an ANativeWindow, or a Tauri window -- and neither needs a winit event loop,
//! because the platform already owns one.

use bevy::app::{App, PluginsState};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::renderer::{
    RenderAdapter, RenderAdapterInfo, RenderDevice, RenderInstance, RenderQueue,
};
use bevy::render::settings::{RenderCreation, RenderResources};
use bevy::window::{CompositeAlphaMode, PrimaryWindow, RawHandleWrapper, WindowWrapper};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use super::{RenderError, SurfaceRenderer};

/// How the hosted app should present itself on the surface it was handed.
#[derive(Clone, Debug)]
pub struct HostConfig {
    /// Window title. Invisible on mobile; the desktop shell shows it.
    pub title: String,
    /// On-device path the asset server reads from.
    pub asset_root: String,
    pub width: u32,
    pub height: u32,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    pub transparent: bool,
    pub composite_alpha_mode: CompositeAlphaMode,
}

impl Default for HostConfig {
    fn default() -> Self {
        // iOS Metal layers support PostMultiplied, which is what lets the
        // surface composite over a React Native view. Android Adreno surfaces
        // only advertise Inherit, so wgpu picks a supported mode there instead
        // of being told one it will reject.
        let android = cfg!(target_os = "android");
        Self {
            title: "kbve_wgpu".to_string(),
            asset_root: "assets".to_string(),
            width: 1,
            height: 1,
            scale: 1.0,
            transparent: !android,
            composite_alpha_mode: if android {
                CompositeAlphaMode::Auto
            } else {
                CompositeAlphaMode::PostMultiplied
            },
        }
    }
}

/// A Bevy `App` bound to a platform surface, driven one frame at a time.
///
/// Implements [`SurfaceRenderer`], so it can be handed straight to the FFI
/// layer. A game that wants the input and auth callbacks wraps this in its own
/// type and forwards `render` and `resize` -- those hooks are where a game's
/// own systems live, and the host has no opinion about them.
pub struct BevyHost {
    app: App,
    width: u32,
    height: u32,
    paused: bool,
}

#[derive(Resource)]
struct PendingRawHandle(RawHandleWrapper);

#[derive(Resource, Clone, Copy)]
struct SurfaceSize {
    width: u32,
    height: u32,
    scale: f32,
}

impl BevyHost {
    /// Build an app on `window` and run `build` against it before the plugins
    /// are finalised. That closure is the whole extension point: add the game's
    /// plugin group, its physics, its states.
    ///
    /// `window` must outlive the host -- the native view owns the layer or
    /// window this borrows a handle from.
    pub fn new<W, F>(window: W, config: HostConfig, build: F) -> Self
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
        F: FnOnce(&mut App),
    {
        let width = config.width.max(1);
        let height = config.height.max(1);
        let scale = if config.scale > 0.0 {
            config.scale
        } else {
            1.0
        };

        // GPU init borrows the window before it is moved into the wrapper. The
        // RawHandleWrapper copies the raw handle values, so the wrapper need
        // not outlive this call.
        let (device, queue, adapter_info, adapter, instance) = create_render_resources(&window);
        let wrapper = WindowWrapper::new(window);
        let raw_handle =
            RawHandleWrapper::new(&wrapper).expect("failed to extract raw window handle");

        let mut app = App::new();
        app.insert_resource(ClearColor(Color::srgba(0.0, 0.0, 0.0, 0.0)));
        app.insert_resource(PendingRawHandle(raw_handle));
        app.insert_resource(SurfaceSize {
            width,
            height,
            scale,
        });

        // On Android, Bevy's default asset source is the APK AssetManager
        // reader, which needs the `ANDROID_APP` global that only a
        // `#[bevy_main]` NativeActivity entry sets. Hosting happens over a
        // plain JNI surface here, so read the extracted asset_root from the
        // filesystem instead.
        #[cfg(target_os = "android")]
        {
            use bevy::asset::AssetApp;
            let root = config.asset_root.clone();
            app.register_asset_source(
                bevy::asset::io::AssetSourceId::Default,
                bevy::asset::io::AssetSourceBuilder::new(move || {
                    Box::new(bevy::asset::io::file::FileAssetReader::new(root.clone()))
                        as Box<dyn bevy::asset::io::ErasedAssetReader>
                }),
            );
        }

        // WinitPlugin is deliberately absent from all of this: the platform
        // owns the event loop, and the surface arrives as a raw handle.
        app.add_plugins((
            bevy::app::PanicHandlerPlugin,
            bevy::log::LogPlugin::default(),
            bevy::app::TaskPoolPlugin::default(),
            bevy::diagnostic::FrameCountPlugin,
            bevy::time::TimePlugin,
            bevy::transform::TransformPlugin,
            bevy::diagnostic::DiagnosticsPlugin,
            bevy::input::InputPlugin,
            bevy::window::WindowPlugin {
                primary_window: Some(bevy::window::Window {
                    title: config.title.clone(),
                    transparent: config.transparent,
                    composite_alpha_mode: config.composite_alpha_mode,
                    ..default()
                }),
                ..default()
            },
            bevy::a11y::AccessibilityPlugin,
            bevy::asset::AssetPlugin {
                file_path: config.asset_root.clone(),
                meta_check: bevy::asset::AssetMetaCheck::Never,
                ..default()
            },
            bevy::state::app::StatesPlugin,
        ));
        app.add_plugins(bevy::picking::DefaultPickingPlugins);
        app.add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default());

        app.add_plugins(RenderPlugin {
            render_creation: RenderCreation::Manual(Box::new(RenderResources(
                device,
                queue,
                adapter_info,
                adapter,
                instance,
            ))),
            ..default()
        });

        app.add_plugins((
            bevy::image::ImagePlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::camera::CameraPlugin,
            bevy::light::LightPlugin,
            bevy::core_pipeline::CorePipelinePlugin,
            bevy::sprite::SpritePlugin,
            bevy::sprite_render::SpriteRenderPlugin,
            bevy::text::TextPlugin,
            bevy::ui::UiPlugin,
            bevy::ui_render::UiRenderPlugin,
            bevy::pbr::PbrPlugin::default(),
            bevy::gizmos::GizmoPlugin,
        ));

        build(&mut app);

        app.add_systems(Startup, mount_window_handle);

        while app.plugins_state() != PluginsState::Ready {
            bevy::tasks::tick_global_task_pools_on_main_thread();
        }
        app.finish();
        app.cleanup();

        Self {
            app,
            width,
            height,
            paused: false,
        }
    }

    /// The hosted app, for a game that needs to reach in after construction.
    pub fn app_mut(&mut self) -> &mut App {
        &mut self.app
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }
}

impl SurfaceRenderer for BevyHost {
    fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        if let Ok(mut window) = self
            .app
            .world_mut()
            .query_filtered::<&mut bevy::window::Window, With<PrimaryWindow>>()
            .single_mut(self.app.world_mut())
        {
            window.resolution.set(self.width as f32, self.height as f32);
        }
    }

    /// One frame. Called from CADisplayLink, Choreographer, or the desktop
    /// shell's own timer.
    fn render(&mut self) -> Result<(), RenderError> {
        if self.paused {
            return Ok(());
        }
        self.app.update();
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }
}

/// Copies the surface size onto the primary window and attaches the raw handle
/// the platform gave us, which is what makes Bevy's render graph target it.
fn mount_window_handle(
    mut commands: Commands,
    size: Res<SurfaceSize>,
    pending: Option<Res<PendingRawHandle>>,
    mut windows: Query<(Entity, &mut bevy::window::Window), With<PrimaryWindow>>,
) {
    let Some(pending) = pending else {
        return;
    };
    if let Ok((entity, mut window)) = windows.single_mut() {
        window.resolution.set(size.width as f32, size.height as f32);
        window.resolution.set_scale_factor(size.scale);
        commands.entity(entity).insert(pending.0.clone());
    }
    commands.remove_resource::<PendingRawHandle>();
}

type ManualRenderResources = (
    RenderDevice,
    RenderQueue,
    RenderAdapterInfo,
    RenderAdapter,
    RenderInstance,
);

/// Stands up wgpu against the surface and wraps the result in the types Bevy's
/// `RenderCreation::Manual` expects. The surface itself is dropped: it exists
/// only so the adapter is chosen for a device that can actually present to it.
fn create_render_resources<W>(window: &W) -> ManualRenderResources
where
    W: HasWindowHandle + HasDisplayHandle + Send + Sync,
{
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });

    let surface = instance
        .create_surface(window)
        .expect("failed to create wgpu surface from the host window");

    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .expect("failed to find a wgpu adapter");

    let adapter_info = adapter.get_info();

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("kbve-wgpu-device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("failed to create the wgpu device");

    drop(surface);

    (
        RenderDevice::from(device),
        RenderQueue::new(queue),
        RenderAdapterInfo::new(adapter_info),
        RenderAdapter::new(adapter),
        RenderInstance::new(instance),
    )
}
