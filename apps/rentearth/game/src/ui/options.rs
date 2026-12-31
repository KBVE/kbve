//! What the player has set put into effect: the view widened, the sun's
//! shadows cut down, the screens held still, the window synced and filled, the sound turned
//! up and down.

use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::{
    Monitor, MonitorSelection, OnMonitor, PresentMode, PrimaryMonitor, PrimaryWindow, VideoMode,
    VideoModeSelection, WindowMode,
};
use kbve_i18n::I18n;

use crate::actors::camera::{Eye, Fixed};
use crate::base::{Phase, Screen};
use crate::sound::Volume;
use crate::ui::language::keys::menu::settings as said;
use crate::ui::settings::{Quality, Settings};

pub struct OptionsPlugin;

impl Plugin for OptionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Widened>()
            .add_systems(First, narrow)
            .add_systems(
                PostUpdate,
                widen
                    .after(Phase::Framed)
                    .before(bevy::camera::CameraUpdateSystems),
            )
            .add_systems(
                Update,
                (
                    (|set: Res<Settings>| crate::ui::hold_still(set.still))
                        .run_if(resource_exists_and_changed::<Settings>),
                    shadows,
                    listed,
                    window,
                    volume.run_if(resource_exists_and_changed::<Settings>),
                ),
            );
    }
}

/// The camera's own lens and what it was widened to, so that what eases the
/// lens eases its own.
#[derive(Resource, Default)]
struct Widened(Option<(f32, f32)>);

fn narrow(widened: Res<Widened>, mut eye: Query<&mut Projection, With<Eye>>) {
    let Some((own, drawn)) = widened.0 else {
        return;
    };
    let Ok(mut lens) = eye.single_mut() else {
        return;
    };
    if let Projection::Perspective(lens) = lens.bypass_change_detection()
        && lens.fov == drawn
    {
        lens.fov = own;
    }
}

/// The eye's view opened out in play by as much as the player's setting is
/// wider than the camera's own.
fn widen(
    set: Option<Res<Settings>>,
    screen: Res<State<Screen>>,
    fixed: Option<Res<Fixed>>,
    mut widened: ResMut<Widened>,
    mut eye: Query<&mut Projection, With<Eye>>,
) {
    let view = set.map_or(Settings::VIEWS[0], |set| set.view);
    let wide = view != Settings::VIEWS[0] && *screen.get() == Screen::Playing && fixed.is_none();
    let was = widened.0;
    if !wide && was.is_none() {
        return;
    }
    let Ok(mut lens) = eye.single_mut() else {
        return;
    };
    let Projection::Perspective(at) = lens.bypass_change_detection() else {
        return;
    };
    let own = at.fov;
    let drawn = match wide {
        true => opened(own, view),
        false => own,
    };
    at.fov = drawn;
    if was.is_none_or(|(_, was)| was != drawn) {
        lens.set_changed();
    }
    widened.0 = wide.then_some((own, drawn));
}

/// A lens of `own` opened as much as `view` degrees are past the camera's.
fn opened(own: f32, view: u32) -> f32 {
    let half = |degrees: u32| (degrees.clamp(20, 80) as f32 * 0.5).to_radians().tan();
    2.0 * ((own * 0.5).tan() * half(view) / half(Settings::VIEWS[0])).atan()
}

/// The sun's shadow maps made smaller, in fewer cascades over the same reach:
/// cut short, shadows ended in a ring about the eye. What the sky laid is kept
/// to go back to.
fn shadows(
    set: Option<Res<Settings>>,
    map: Option<ResMut<DirectionalLightShadowMap>>,
    mut lamps: Query<&mut CascadeShadowConfig>,
    mut own: Local<Option<(usize, Vec<f32>)>>,
    mut cut_to: Local<Option<Vec<f32>>>,
) {
    let (Some(set), Some(mut map), Ok(mut lamp)) = (set, map, lamps.single_mut()) else {
        return;
    };
    if !set.is_changed() && !lamp.is_changed() {
        return;
    }
    if cut_to.as_ref() != Some(&lamp.bounds) {
        let size = own.as_ref().map_or(map.size, |(size, _)| *size);
        *own = Some((size, lamp.bounds.clone()));
    }
    let Some((size, bounds)) = own.as_ref() else {
        return;
    };
    let (size, cascades) = match set.shadows {
        Quality::Low => (size / 4, 2),
        Quality::Medium => (size / 2, 3),
        Quality::High => (*size, bounds.len()),
    };
    let wanted = match (cascades.min(bounds.len()), bounds.last()) {
        (cascades, Some(&reach)) if cascades < bounds.len() => {
            CascadeShadowConfigBuilder {
                num_cascades: cascades,
                first_cascade_far_bound: bounds[0],
                maximum_distance: reach,
                overlap_proportion: lamp.overlap_proportion,
                minimum_distance: lamp.minimum_distance,
            }
            .build()
            .bounds
        }
        _ => bounds.clone(),
    };
    if map.size != size {
        map.size = size;
    }
    if lamp.bounds != wanted {
        lamp.bounds.clone_from(&wanted);
    }
    *cut_to = Some(wanted);
}

fn volume(set: Res<Settings>, volume: Option<ResMut<Volume>>) {
    let Some(mut volume) = volume else {
        return;
    };
    let share = |hundredths: u32| hundredths.min(100) as f32 / 100.0;
    let set = set.volume;
    volume.set_if_neq(Volume {
        master: share(set.master),
        world: share(set.world),
        ship: share(set.ship),
        effects: share(set.effects),
        ui: share(set.ui),
    });
}

/// The screens there are, by name, for the settings to offer.
pub(crate) static SCREENS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Each screen's size as first seen, before a mode was asked of it.
static SIZES: std::sync::Mutex<Vec<(String, UVec2)>> = std::sync::Mutex::new(Vec::new());

pub fn screens() -> Vec<String> {
    SCREENS.lock().map(|s| s.clone()).unwrap_or_default()
}

/// A screen as the settings say it: winit names a Mac's only by model
/// number, so the built-in one is found and the rest given their size.
pub fn label(name: &str, words: &I18n) -> String {
    if builtin(name) {
        return words.get(said::SCREEN_BUILTIN).to_owned();
    }
    let size = SIZES
        .lock()
        .ok()
        .and_then(|sizes| sizes.iter().find(|(n, _)| n == name).map(|(_, s)| *s));
    match size {
        Some(size) => {
            let size = format!("{}x{}", size.x, size.y);
            words.fmt(said::SCREEN_EXTERNAL, &[("size", &size)])
        }
        None => name.to_owned(),
    }
}

/// Whether the screen winit calls `name` ("Monitor #<model>") is the
/// machine's own.
#[cfg(target_os = "macos")]
fn builtin(name: &str) -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(most: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayModelNumber(display: u32) -> u32;
        fn CGDisplayIsBuiltin(display: u32) -> u32;
    }
    let Some(model) = name
        .strip_prefix("Monitor #")
        .and_then(|n| n.parse::<u32>().ok())
    else {
        return false;
    };
    let mut displays = [0u32; 16];
    let mut count = 0u32;
    // SAFETY: the list is as long as it is said to be, and the count is ours.
    if unsafe { CGGetActiveDisplayList(16, displays.as_mut_ptr(), &mut count) } != 0 {
        return false;
    }
    displays[..count.min(16) as usize].iter().any(|&display| {
        // SAFETY: each is a display CoreGraphics has just listed.
        unsafe { CGDisplayModelNumber(display) == model && CGDisplayIsBuiltin(display) != 0 }
    })
}

#[cfg(not(target_os = "macos"))]
fn builtin(_: &str) -> bool {
    false
}

fn named(n: usize, monitor: &Monitor) -> String {
    monitor
        .name
        .clone()
        .unwrap_or_else(|| format!("Screen {}", n + 1))
}

/// The screens' names, kept as screens come and go.
fn listed(
    monitors: Query<&Monitor>,
    changed: Query<(), Changed<Monitor>>,
    mut gone: RemovedComponents<Monitor>,
) {
    if changed.is_empty() && gone.read().count() == 0 {
        return;
    }
    let names = monitors
        .iter()
        .enumerate()
        .map(|(n, m)| named(n, m))
        .collect();
    if let Ok(mut sizes) = SIZES.lock() {
        for (n, monitor) in monitors.iter().enumerate() {
            let name = named(n, monitor);
            if !sizes.iter().any(|(had, _)| *had == name) {
                sizes.push((name, monitor.physical_size()));
            }
        }
    }
    if let Ok(mut screens) = SCREENS.lock() {
        *screens = names;
    }
}

/// The window as it is set; a run that shoots, benches or keeps out of the
/// way keeps the window it opened.
fn window(
    set: Res<Settings>,
    screen: Res<State<Screen>>,
    mut windows: Query<(&mut Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<(Entity, &Monitor, Has<PrimaryMonitor>)>,
    mut native: Local<HashMap<Entity, UVec2>>,
) {
    let own = ["RENTEARTH_BACKGROUND", "RENTEARTH_SHOT", "RENTEARTH_BENCH"];
    if own.into_iter().any(crate::base::dev::set) {
        return;
    }
    let Ok((mut window, on)) = windows.single_mut() else {
        return;
    };
    let present = match set.vsync && crate::base::dev::get("RENTEARTH_VSYNC") != Some("0") {
        true => PresentMode::AutoVsync,
        false => PresentMode::AutoNoVsync,
    };
    // Each screen's size before any mode was asked of it: switched, it reads
    // as the mode, and half of that again.
    for (entity, monitor, _) in &monitors {
        native.entry(entity).or_insert_with(|| {
            debug!(
                "window: {:?} is {}, offering {} modes",
                monitor.name,
                monitor.physical_size(),
                monitor.video_modes.len()
            );
            monitor.physical_size()
        });
    }
    let named_one = set.screen.as_ref().and_then(|name| {
        monitors
            .iter()
            .enumerate()
            .find(|(n, (_, monitor, _))| named(*n, monitor) == *name)
            .map(|(_, (entity, ..))| entity)
    });
    let chosen = named_one
        .or(on.map(|on| on.0))
        .or_else(|| monitors.iter().find(|m| m.2).map(|m| m.0));
    let selection = match named_one {
        Some(entity) => MonitorSelection::Entity(entity),
        None => MonitorSelection::Current,
    };
    let smaller = chosen
        .and_then(|e| Some((monitors.get(e).ok()?.1, *native.get(&e)?)))
        .filter(|_| set.resolution < 100)
        .and_then(|(monitor, own)| nearest_mode(&monitor.video_modes, own, set.resolution));
    // The title is a window, whatever is set: fullscreen is the game's.
    // A mode of its own captures the screen (`CGDisplayCapture`) and keeps
    // the keyboard from every other app, so it is held only while played
    // with the window in front; paused or away it is borderless.
    let full = set.fullscreen && *screen.get() != Screen::Title;
    let held = *screen.get() == Screen::Playing && window.focused;
    let mode = match (full, smaller.filter(|_| held)) {
        (true, Some(mode)) => WindowMode::Fullscreen(selection, VideoModeSelection::Specific(mode)),
        (true, None) => WindowMode::BorderlessFullscreen(selection),
        (false, _) => WindowMode::Windowed,
    };
    if window.present_mode != present {
        window.present_mode = present;
    }
    if window.mode != mode {
        info!(
            "window: {mode:?} on {:?}",
            chosen.and_then(|e| monitors.get(e).ok()).map(|m| &m.1.name)
        );
        window.mode = mode;
    }
}

/// Of a screen's modes, the one nearest `percent` of its own size each way,
/// of the same shape, at its fastest refresh. Not of its largest mode: a Mac
/// offers modes past its panel, and half of those was two thirds of it.
fn nearest_mode(modes: &[VideoMode], own: UVec2, percent: u32) -> Option<VideoMode> {
    let shape = own.x as f32 / own.y.max(1) as f32;
    let wanted = own.as_vec2() * percent as f32 / 100.0;
    modes
        .iter()
        .filter(|m| {
            let s = m.physical_size.as_vec2();
            (s.x / s.y - shape).abs() < 0.03
        })
        .min_by(|a, b| {
            let off = |m: &VideoMode| (m.physical_size.as_vec2() - wanted).length();
            off(a)
                .total_cmp(&off(b))
                .then(b.refresh_rate_millihertz.cmp(&a.refresh_rate_millihertz))
                .then(b.bit_depth.cmp(&a.bit_depth))
        })
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(x: u32, y: u32, hz: u32) -> VideoMode {
        VideoMode {
            physical_size: UVec2::new(x, y),
            bit_depth: 32,
            refresh_rate_millihertz: hz * 1000,
        }
    }

    #[test]
    fn a_smaller_fullscreen_is_the_nearest_mode_of_the_screen_s_shape_at_its_fastest() {
        let own = UVec2::new(3456, 2234);
        let modes = [
            mode(4672, 3020, 120),
            mode(3456, 2234, 120),
            mode(3024, 1964, 120),
            mode(2560, 1440, 60),
            mode(1728, 1117, 60),
            mode(1728, 1117, 120),
            mode(1512, 982, 120),
        ];
        assert_eq!(nearest_mode(&modes, own, 50), Some(mode(1728, 1117, 120)));
        // 2560x1440 is nearer, but wider than the screen: it would stretch.
        assert_eq!(nearest_mode(&modes, own, 75), Some(mode(3024, 1964, 120)));
        assert_eq!(nearest_mode(&[], own, 50), None);
    }

    #[test]
    fn a_wider_view_opens_every_lens_and_the_first_leaves_it() {
        let own = 30.0_f32.to_radians();
        assert!((opened(own, 30) - own).abs() < 1e-5);
        assert!((opened(own, 45).to_degrees() - 45.0).abs() < 1e-3);
        let close = 42.0_f32.to_radians();
        assert!(opened(close, 55) > opened(close, 45));
        assert!(opened(close, 55) < 90.0_f32.to_radians());
    }

    #[test]
    fn the_sound_is_as_loud_as_it_is_set() {
        let mut app = App::new();
        app.insert_resource(Settings::default())
            .init_resource::<Volume>()
            .add_systems(Update, volume);
        app.update();
        assert_eq!(*app.world().resource::<Volume>(), Volume::default());
        app.world_mut().resource_mut::<Settings>().volume.master = 0;
        app.update();
        assert_eq!(app.world().resource::<Volume>().master, 0.0);
    }

    #[test]
    fn shadows_cut_down_come_back_as_the_sky_laid_them() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Settings::default())
            .insert_resource(DirectionalLightShadowMap { size: 4096 })
            .add_systems(Update, shadows);
        let laid = vec![8.0, 27.0, 90.0, 300.0];
        let lamp = app
            .world_mut()
            .spawn(CascadeShadowConfig {
                bounds: laid.clone(),
                overlap_proportion: 0.2,
                minimum_distance: 0.1,
            })
            .id();
        let set = |app: &mut App, quality| {
            app.world_mut().resource_mut::<Settings>().shadows = quality;
            app.update();
            app.update();
            (
                app.world().resource::<DirectionalLightShadowMap>().size,
                app.world()
                    .get::<CascadeShadowConfig>(lamp)
                    .unwrap()
                    .bounds
                    .len(),
            )
        };
        app.update();
        assert_eq!(set(&mut app, Quality::Low), (1024, 2));
        assert_eq!(set(&mut app, Quality::Medium), (2048, 3));
        assert_eq!(
            app.world()
                .get::<CascadeShadowConfig>(lamp)
                .unwrap()
                .bounds
                .last(),
            Some(&300.0)
        );
        app.world_mut()
            .get_mut::<CascadeShadowConfig>(lamp)
            .unwrap()
            .bounds = vec![10.0, 40.0];
        assert_eq!(set(&mut app, Quality::Low), (1024, 2));
        app.world_mut()
            .get_mut::<CascadeShadowConfig>(lamp)
            .unwrap()
            .bounds = laid.clone();
        assert_eq!(set(&mut app, Quality::High), (4096, 4));
        assert_eq!(
            app.world().get::<CascadeShadowConfig>(lamp).unwrap().bounds,
            laid
        );
    }
}
