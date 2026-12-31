//! `RENTEARTH_SHOT=<path>` saves one frame once the crowd is dressed and quits,
//! so a look can be checked without a person at the window.
//! `RENTEARTH_YAW=<radians>` turns the camera first, `RENTEARTH_PITCH=<radians>`
//! tilts it, `RENTEARTH_SHOT_AT=<seconds>` waits that long into the run (for
//! frames a wave apart), `RENTEARTH_SHOT_COUNT=<n>` and
//! `RENTEARTH_SHOT_EVERY=<seconds>` take a burst of frames numbered into the
//! path (`shot.png` as `shot-000.png`...), `RENTEARTH_DISTANCE=<m>`
//! brings it closer or further, `RENTEARTH_SHOT_LOOK=<x,y,z>` turns it, where
//! it stands, to look at that point (the home cell's frame),
//! `RENTEARTH_SHOT_FROM=<x,y,z>` stands it there instead, `RENTEARTH_SHOT_SELECT`
//! selects the player. The camera draws into an image of its own rather than
//! the window: a window opened behind another app is never presented, and its
//! screenshot came back black. Input is ignored:
//! the window takes focus on launch, and whatever is being typed elsewhere
//! walks the player out of the shot.
//!
//! `RENTEARTH_BENCH=<seconds>` times frames for that long from the same
//! camera, once the run has settled, prints one line of what they took and
//! quits; with `RENTEARTH_SHOT` too, the picture is taken after the timing,
//! not during it. `RENTEARTH_CANVAS=<width>x<height>` sets the size drawn at,
//! 1920x1080 if not given. A frame is never shown sooner than the display
//! will take it, so anything quicker than that reads the same: to tell two
//! builds apart, draw large enough to stand clear of it (3840x2160 does).
//! With `RENTEARTH_SPACE=<km>` (`world::kept`) the seconds count from when it
//! is out of the air; `RENTEARTH_AIR=0` times it without the sky.
//!
//! In either mode, and under `RENTEARTH_BACKGROUND` (play tests), the window
//! is put on the machine's own screen when there is one. Frames are paced by whichever display the window lies on, and on
//! an outside monitor of sixty a second every build read 16.7 ms.

use bevy::camera::RenderTarget;
use bevy::input::InputSystems;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{Monitor, MonitorSelection, PrimaryWindow, WindowPosition};

use crate::actors::camera::{Eye, Followed};
use crate::actors::figure::Selected;

const SETTLE: f32 = 4.0;
const SAVED: f32 = 1.5;

pub struct ShotPlugin;

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        let read = |name: &str| crate::base::dev::get(name).and_then(|v| v.parse::<f32>().ok());
        let path = crate::base::dev::get("RENTEARTH_SHOT").map(String::from);
        let bench = read("RENTEARTH_BENCH").filter(|seconds| *seconds > 0.0);
        if crate::base::dev::set("RENTEARTH_BACKGROUND") || path.is_some() || bench.is_some() {
            app.init_resource::<OwnScreen>().add_systems(Update, home);
        }
        if path.is_none() && bench.is_none() {
            return;
        }
        let size = crate::base::dev::get("RENTEARTH_CANVAS")
            .and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
            })
            .unwrap_or(CANVAS);
        let yaw = read("RENTEARTH_YAW");
        let distance = read("RENTEARTH_DISTANCE");
        let pitch = read("RENTEARTH_PITCH");
        let at = read("RENTEARTH_SHOT_AT").unwrap_or(SETTLE).max(SETTLE);
        let count = match path {
            Some(_) => read("RENTEARTH_SHOT_COUNT").map_or(1, |n| n.max(1.0) as u32),
            None => 0,
        };
        let every = read("RENTEARTH_SHOT_EVERY").unwrap_or(0.1);
        app.insert_resource(Shot {
            path,
            yaw,
            distance,
            pitch,
            at,
            count,
            every,
            shots: 0,
            taken: None,
            canvas: None,
            size,
            bench,
            frames: Vec::new(),
            space: crate::base::dev::set("RENTEARTH_SPACE"),
            out: None,
        })
        .add_systems(PreUpdate, deaf.after(InputSystems))
        .add_systems(Update, (offscreen, shoot).chain().after(home));
        let point = |name: &str| {
            crate::base::dev::get(name).and_then(|v| {
                let mut parts = v.split(',').map(|p| p.trim().parse::<f32>());
                Some(Vec3::new(
                    parts.next()?.ok()?,
                    parts.next()?.ok()?,
                    parts.next()?.ok()?,
                ))
            })
        };
        let (from, look) = (point("RENTEARTH_SHOT_FROM"), point("RENTEARTH_SHOT_LOOK"));
        if from.is_some() || look.is_some() {
            app.insert_resource(crate::actors::camera::Fixed);
            app.add_systems(
                PostUpdate,
                (move |mut eye: Query<&mut Transform, With<Eye>>| {
                    // Given on home's plane, as the world was first laid.
                    let globe = crate::world::planet::now();
                    let placed = |at: Vec3| globe.from_home_place(at.as_dvec3());
                    for mut at in &mut eye {
                        if let Some(from) = from {
                            at.translation = placed(from);
                        }
                        if let Some(look) = look {
                            at.look_at(placed(look), Vec3::Y);
                        }
                    }
                })
                .in_set(crate::base::Phase::Framed),
            );
        }
        if crate::base::dev::set("RENTEARTH_SHOT_SELECT") {
            app.add_systems(Update, select_player);
        }
    }
}

#[derive(Resource)]
struct Shot {
    path: Option<String>,
    yaw: Option<f32>,
    distance: Option<f32>,
    pitch: Option<f32>,
    at: f32,
    count: u32,
    every: f32,
    shots: u32,
    taken: Option<f32>,
    canvas: Option<Handle<Image>>,
    size: (u32, u32),
    /// Seconds to time frames for, and the frames timed so far, in seconds
    /// each.
    bench: Option<f32>,
    frames: Vec<f32>,
    /// Whether the run is out of the air, and when it got there.
    space: bool,
    out: Option<f32>,
}

/// The screen the window was put on.
#[derive(Resource, Default)]
struct OwnScreen(Option<String>);

/// The window is put on the machine's own screen, if it has one.
fn home(
    mut own: ResMut<OwnScreen>,
    monitors: Query<(Entity, &Monitor)>,
    mut window: Query<&mut Window, With<PrimaryWindow>>,
) {
    if own.0.is_some() {
        return;
    }
    let Ok(mut window) = window.single_mut() else {
        return;
    };
    if monitors.is_empty() {
        return;
    }
    // `RENTEARTH_SCREEN=<n>` names it, counting from nought in the order
    // listed. Otherwise it is the one called built in, where the system
    // says; and where it gives screens only numbers, as macOS does, the one
    // that refreshes fastest, which on a laptop beside a desk monitor is the
    // laptop's.
    let mut screens: Vec<(Entity, &Monitor)> = monitors.iter().collect();
    screens.sort_by_key(|(entity, _)| *entity);
    for (n, (_, monitor)) in screens.iter().enumerate() {
        println!(
            "screen {n}: {} {}x{} from {},{} at {} Hz",
            monitor.name.as_deref().unwrap_or("unnamed"),
            monitor.physical_width,
            monitor.physical_height,
            monitor.physical_position.x,
            monitor.physical_position.y,
            monitor.refresh_rate_millihertz.unwrap_or(0) / 1000,
        );
    }
    let named = crate::base::dev::get("RENTEARTH_SCREEN")
        .and_then(|v| v.parse::<usize>().ok())
        .and_then(|n| screens.get(n).copied());
    let built_in = screens.iter().copied().find(|(_, monitor)| {
        monitor
            .name
            .as_deref()
            .is_some_and(|name| name.contains("Built-in") || name.contains("Color LCD"))
    });
    let fastest = screens
        .iter()
        .copied()
        .max_by_key(|(_, monitor)| monitor.refresh_rate_millihertz.unwrap_or(0));
    let Some((entity, monitor)) = named.or(built_in).or(fastest) else {
        return;
    };
    // A background shot keeps to a corner, small: what it shows is drawn
    // offscreen, and the window is only kept up so it is drawn at all.
    // One that is played or timed keeps its size and hangs off the side, a
    // strip of it showing, clear of whoever is at the machine.
    const STRIP: i32 = 48;
    let offscreen = crate::base::dev::get("RENTEARTH_SHOT").is_some();
    let edge = monitor.physical_position
        + IVec2::new(
            monitor.physical_width as i32,
            monitor.physical_height as i32,
        );
    window.position = match (crate::base::dev::set("RENTEARTH_BACKGROUND"), offscreen) {
        (true, true) => {
            window.resolution.set(256.0, 144.0);
            let size = window.resolution.physical_size().as_ivec2();
            WindowPosition::At(edge - size - IVec2::new(16, 96))
        }
        (true, false) => {
            let high = window.resolution.physical_size().y as i32;
            WindowPosition::At(edge - IVec2::new(STRIP, high + 96))
        }
        (false, _) => WindowPosition::Centered(MonitorSelection::Entity(entity)),
    };
    own.0 = Some(format!(
        "{} {}x{} at {} Hz",
        monitor.name.as_deref().unwrap_or("a screen"),
        monitor.physical_width,
        monitor.physical_height,
        monitor.refresh_rate_millihertz.unwrap_or(0) / 1000,
    ));
}

const CANVAS: (u32, u32) = (1920, 1080);

fn offscreen(
    mut commands: Commands,
    mut shot: ResMut<Shot>,
    mut images: ResMut<Assets<Image>>,
    eye: Query<Entity, With<Eye>>,
) {
    if shot.canvas.is_some() {
        return;
    }
    let Ok(eye) = eye.single() else {
        return;
    };
    let canvas = images.add(Image::new_target_texture(
        shot.size.0,
        shot.size.1,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands
        .entity(eye)
        .insert(RenderTarget::Image(canvas.clone().into()));
    shot.canvas = Some(canvas);
}

fn deaf(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
) {
    keys.reset_all();
    buttons.reset_all();
    motion.delta = Vec2::ZERO;
    scroll.delta = Vec2::ZERO;
}

fn select_player(
    mut commands: Commands,
    player: Query<Entity, (With<Followed>, Without<Selected>)>,
) {
    for entity in &player {
        commands.entity(entity).insert(Selected);
    }
}

#[allow(clippy::too_many_arguments)]
fn shoot(
    mut commands: Commands,
    time: Res<Time>,
    (mut shot, own): (ResMut<Shot>, Res<OwnScreen>),
    mut frames: MessageWriter<crate::actors::camera::Frame>,
    mut exit: MessageWriter<AppExit>,
    real: Res<Time<Real>>,
    window: Query<&Window, With<PrimaryWindow>>,
    replay: Option<Res<crate::tools::views::Replay>>,
    screen: Res<State<crate::base::Screen>>,
    space: Option<Res<crate::world::space::Space>>,
) {
    // A kept view is waited for, and its seconds counted from there.
    let since = match replay.map(|replay| replay.since) {
        Some(None) => return,
        Some(Some(since)) => since,
        None => 0.0,
    };
    if shot.yaw.is_some() || shot.pitch.is_some() || shot.distance.is_some() {
        frames.write(crate::actors::camera::Frame {
            yaw: shot.yaw,
            pitch: shot.pitch,
            distance: shot.distance,
            ..default()
        });
    }
    // Off play the world's clock stops; a shot keeps its own.
    let clock = match screen.get() {
        crate::base::Screen::Playing => time.elapsed_secs(),
        _ => real.elapsed_secs(),
    };
    if shot.space && shot.out.is_none() {
        if space.is_none_or(|space| space.at.is_none()) {
            return;
        }
        shot.out = Some(clock);
    }
    let now = clock - since.max(shot.out.unwrap_or(0.0));
    // Frames are timed first and pictures taken after: saving a picture
    // holds a frame up.
    let timed = shot.bench.unwrap_or(0.0);
    if now > shot.at && now <= shot.at + timed {
        shot.frames.push(real.delta_secs());
        return;
    }
    if !shot.frames.is_empty() {
        let mut frames = std::mem::take(&mut shot.frames);
        frames.sort_by(f32::total_cmp);
        let at = |share: f32| frames[((frames.len() - 1) as f32 * share) as usize] * 1000.0;
        println!(
            "bench: {} frames in {timed} s at {}x{} on {}: median {:.2} ms, p90 {:.2}, p99 {:.2}, slowest {:.2}",
            frames.len(),
            shot.size.0,
            shot.size.1,
            own.0.as_deref().unwrap_or("no screen found"),
            at(0.5),
            at(0.9),
            at(0.99),
            at(1.0),
        );
        if let Ok(window) = window.single() {
            println!("bench: the window lay at {:?}", window.position);
        }
        if shot.count == 0 {
            exit.write(AppExit::Success);
            return;
        }
    }
    let next = shot.at + timed + shot.shots as f32 * shot.every;
    if shot.shots < shot.count && now > next {
        let whole = shot.path.clone().unwrap_or_default();
        let path = match shot.count {
            1 => whole,
            _ => {
                let (stem, ext) = whole.rsplit_once('.').unwrap_or((whole.as_str(), "png"));
                format!("{stem}-{:03}.{ext}", shot.shots)
            }
        };
        commands
            .spawn(match &shot.canvas {
                Some(canvas) => Screenshot::image(canvas.clone()),
                None => Screenshot::primary_window(),
            })
            .observe(save_to_disk(path));
        shot.shots += 1;
        shot.taken = Some(now);
    } else if shot.shots >= shot.count && shot.taken.is_some_and(|at| now - at > SAVED) {
        exit.write(AppExit::Success);
    }
}
