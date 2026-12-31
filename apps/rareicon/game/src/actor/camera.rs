//! The 2D camera and how it follows the local player.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use rareicon_world::view::View;

use crate::GameSet;
use crate::actor::player::Player;
use crate::net::Online;

/// Exponential smoothing rate per second. Lag settles at speed / rate: at 8 a
/// run trailed visibly, and past ~20 the walk cycle shows as camera motion.
pub const FOLLOW_RATE: f32 = 14.0;

/// Screen pixels per texture pixel. Must be whole: at a fractional zoom
/// nearest-neighbour texels come out uneven widths and shimmer as the camera
/// moves, which is why the wheel steps between whole numbers.
const PIXEL_ZOOM: u32 = 3;

pub const MIN_ZOOM: u32 = 1;
pub const MAX_ZOOM: u32 = 6;

/// World pixels across the widest square an online client may draw: the server
/// replicates no further (`sight::VIEW` in rareicon-server, kept equal by hand).
/// A 4K canvas at the default zoom, or a 1440p one at 2.
pub const ONLINE_VIEW: f32 = 1280.0;

/// Browsers disagree on a notch (Chrome 100px, Firefox three lines, trackpads a
/// stream of small deltas), so travel is normalised to notches and the step is
/// rate-limited.
const PIXELS_PER_NOTCH: f32 = 100.0;
const NOTCHES_PER_STEP: f32 = 1.0;

/// At most one step per this many seconds, so a trackpad flick or a Firefox
/// notch does not walk the whole range.
const STEP_COOLDOWN: f32 = 0.09;

/// Travel older than this is a previous gesture, not this one.
const PENDING_DECAY: f32 = 0.25;

/// Rate the drawn scale eases onto the chosen stop; cutting straight between
/// stops reads as a lurch.
const ZOOM_RATE: f32 = 16.0;

/// Below this the tween has arrived, and carrying on would only shimmer.
const ZOOM_SLOP: f32 = 0.002;

#[derive(Resource, Debug)]
pub struct PixelZoom {
    /// The stop the wheel has picked. Always whole.
    pub level: u32,
    /// On screen this frame; between two stops while the tween runs.
    pub shown: f32,
    /// Between the stops, set only by the museum's free camera: drawn at this
    /// rather than at `level`.
    pub between: Option<f32>,
    /// Halvings below [`MIN_ZOOM`] the wheel has taken, and the most it may:
    /// none but in War Sim, where a commander looks over a whole battle.
    pub under: u8,
    pub under_most: u8,
    pending: f32,
    /// Seconds since the last step, and since the last wheel event.
    since_step: f32,
    since_travel: f32,
}

impl Default for PixelZoom {
    fn default() -> Self {
        // `RAREICON_ZOOM` (in the browser `?zoom=`), for screenshots of a
        // zoom the shot cannot scroll to; otherwise the one Options kept.
        let level = crate::settings::asked("zoom")
            .and_then(|raw| raw.trim().parse::<u32>().ok())
            .map_or(PIXEL_ZOOM, |level| level.clamp(MIN_ZOOM, MAX_ZOOM));
        Self {
            level,
            shown: level as f32,
            between: None,
            under: 0,
            under_most: 0,
            pending: 0.0,
            since_step: STEP_COOLDOWN,
            since_travel: PENDING_DECAY,
        }
    }
}

#[derive(Component)]
pub struct MainCamera;

/// Unrounded follow position. Only the drawn transform is snapped: rounding in
/// place would feed the lerp and stall the camera at low speeds.
#[derive(Component, Debug, Default)]
pub struct CameraAnchor(pub Vec2);

/// How far the view stands off the player, on the ground: a commander's.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct Pan(pub Vec2);

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PixelZoom>()
            .init_resource::<Pan>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                Update,
                (allow_under, zoom_camera)
                    .chain()
                    .in_set(GameSet::Input)
                    .run_if(not(crate::museum::camera::free)),
            )
            .add_systems(
                Update,
                (
                    // A war sends a commander their army wherever it stands, and the
                    // enemy by its soldiers' sight, not by the view's reach.
                    hold_in_sight
                        .run_if(resource_exists::<Online>)
                        .run_if(not(resource_exists::<crate::front::WarSim>)),
                    ease_zoom,
                    // A rig on a plinth may be a player's; the museum frames it.
                    follow_player.run_if(not(crate::museum::open)),
                )
                    .chain()
                    .in_set(GameSet::Camera),
            );
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        // `scale` is world units per screen unit, so zooming in divides.
        Projection::from(OrthographicProjection {
            scale: 1.0 / PIXEL_ZOOM as f32,
            ..OrthographicProjection::default_2d()
        }),
        MainCamera,
        CameraAnchor::default(),
        // Nearest-sampled pixel art has no edges to smooth, and bevy's default
        // 4x target is a resolve every frame, dearest on WebGL2.
        Msaa::Off,
    ));
}

fn zoom_camera(
    time: Res<Time>,
    map: Option<Res<crate::ui::map::WorldMap>>,
    over_ui: Option<Res<crate::ui::PointerOverUi>>,
    mut wheel: MessageReader<MouseWheel>,
    mut zoom: ResMut<PixelZoom>,
) {
    // The map's own zoom while it is up, and the interface's scroll over it.
    if map.is_some_and(|map| map.shown()) || over_ui.is_some_and(|over| over.0) {
        wheel.clear();
        return;
    }
    let dt = time.delta_secs();
    zoom.since_step += dt;
    zoom.since_travel += dt;

    let mut travel = 0.0;
    for event in wheel.read() {
        travel += match event.unit {
            MouseScrollUnit::Line => event.y,
            MouseScrollUnit::Pixel => event.y / PIXELS_PER_NOTCH,
        };
    }
    if travel == 0.0 {
        return;
    }

    zoom.take(travel);
}

impl PixelZoom {
    fn take(&mut self, travel: f32) {
        // A gesture that stopped is not part of this one, and neither is
        // travel the other way.
        if self.since_travel > PENDING_DECAY || self.pending * travel < 0.0 {
            self.pending = 0.0;
        }
        self.since_travel = 0.0;

        // One step per burst however much arrived at once: Firefox's notch is
        // three lines and a trackpad flick is dozens of events.
        self.pending = (self.pending + travel).clamp(-NOTCHES_PER_STEP, NOTCHES_PER_STEP);
        if self.pending.abs() < NOTCHES_PER_STEP || self.since_step < STEP_COOLDOWN {
            return;
        }
        let step = self.pending.signum() as i32;
        self.pending = 0.0;
        self.since_step = 0.0;

        match (step < 0, self.level == MIN_ZOOM) {
            (true, true) if self.under < self.under_most => self.under += 1,
            (false, _) if self.under > 0 => self.under -= 1,
            _ => {
                let wanted = self.level as i32 + step;
                self.level = wanted.clamp(MIN_ZOOM as i32, MAX_ZOOM as i32) as u32;
            }
        }
    }

    /// The scale drawn at once eased there: a stop, a museum's between, or a
    /// halving under the least stop.
    pub fn drawn(&self) -> f32 {
        self.between.unwrap_or(match self.under {
            0 => self.level as f32,
            under => MIN_ZOOM as f32 / f32::from(1u8 << under),
        })
    }
}

/// Halvings under the least stop a War Sim view may take: a quarter, which
/// draws a battle's whole field on a laptop's screen.
const WAR_UNDER: u8 = 2;

/// Lets the wheel under the least stop while a war is up, and takes it back
/// to the stop once it is not.
fn allow_under(war: Option<Res<crate::front::WarSim>>, mut zoom: ResMut<PixelZoom>) {
    let most = if war.is_some() { WAR_UNDER } else { 0 };
    if zoom.under_most != most {
        zoom.under_most = most;
        zoom.under = zoom.under.min(most);
    }
}

/// The least zoom that keeps a window of this logical size inside
/// [`ONLINE_VIEW`]. Logical pixels are CSS pixels in the browser, whatever the
/// backbuffer. Past [`MAX_ZOOM`] if it must: an empty edge is worse.
pub fn online_floor(window: Vec2) -> u32 {
    let widest = window.x.max(window.y);
    ((widest / ONLINE_VIEW).ceil() as u32).max(MIN_ZOOM)
}

impl PixelZoom {
    fn hold_at_least(&mut self, floor: u32) -> bool {
        if self.level >= floor && self.shown >= floor as f32 {
            return false;
        }
        self.level = self.level.max(floor);
        // Snapped, not eased: the tween out would show the dark.
        self.shown = self.shown.max(floor as f32);
        true
    }
}

fn hold_in_sight(
    window: Query<&Window, With<PrimaryWindow>>,
    mut zoom: ResMut<PixelZoom>,
    mut camera: Query<&mut Projection, With<MainCamera>>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    let floor = online_floor(Vec2::new(window.width(), window.height()));
    if !zoom.bypass_change_detection().hold_at_least(floor) {
        return;
    }
    zoom.set_changed();
    // `ease_zoom` leaves the projection alone once `shown` sits on the stop.
    if let Ok(mut projection) = camera.single_mut()
        && let Projection::Orthographic(orthographic) = &mut *projection
    {
        orthographic.scale = 1.0 / zoom.shown;
    }
}

fn ease_zoom(
    time: Res<Time>,
    mut zoom: ResMut<PixelZoom>,
    mut camera: Query<&mut Projection, With<MainCamera>>,
) {
    let target = zoom.drawn();
    if (zoom.shown - target).abs() < ZOOM_SLOP {
        if zoom.shown == target {
            return;
        }
        zoom.shown = target;
    } else {
        let t = 1.0 - (-ZOOM_RATE * time.delta_secs()).exp();
        zoom.shown += (target - zoom.shown) * t;
    }

    let Ok(mut projection) = camera.single_mut() else {
        return;
    };
    if let Projection::Orthographic(orthographic) = &mut *projection {
        orthographic.scale = 1.0 / zoom.shown;
    }
}

/// `to_pixel_grid` rounds to whole screen pixels, not texture pixels: world
/// units zigzag three pixels on diagonals at 3x. Dividing by the zoom is
/// inexact, so on-grid holds only to within this.
#[cfg(test)]
pub const GRID_SLOP: f32 = 1e-4;

/// How this build looks at the ground, and so what it tells the server its
/// keys mean.
pub const VIEW: View = rareicon_world::view::DRAWN;

/// A direction on the screen, y up, as a direction on the ground: the rule
/// the server walks a player online by.
pub fn from_screen(direction: Vec2) -> Vec2 {
    VIEW.ground(direction)
}

/// The other way: which way a step on the ground goes on the screen.
pub fn on_screen(direction: Vec2) -> Vec2 {
    crate::iso::on_screen(direction)
}

/// Where a world point is drawn in the window, in logical pixels, raised `up`
/// pixels of art up the screen.
pub fn to_window(
    camera: &Camera,
    camera_at: &GlobalTransform,
    world: Vec2,
    up: f32,
) -> Option<Vec2> {
    let _ = (camera, camera_at);
    crate::iso::to_window(world, up)
}

/// The world point under a place in the window: on the ground, in the
/// isometric view.
pub fn from_window(camera: &Camera, camera_at: &GlobalTransform, at: Vec2) -> Option<Vec2> {
    let _ = (camera, camera_at);
    crate::iso::from_window(at)
}

pub fn to_pixel_grid(at: Vec2, zoom: f32) -> Vec2 {
    (at * zoom).round() / zoom
}

/// Further than a body can move in a frame under its own power, so only a jump
/// it did not walk reaches it. A sprint is a couple of units a frame and the
/// lerp holds the anchor within a few of the player, so nothing short of a
/// teleport comes close.
const TELEPORTED: f32 = 64.0;

fn follow_player(
    time: Res<Time>,
    zoom: Res<PixelZoom>,
    pan: Res<Pan>,
    player: Query<&Transform, With<Player>>,
    mut camera: Query<&mut Transform, (With<MainCamera>, Without<Player>)>,
    mut anchor: Query<&mut CameraAnchor>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let (Ok(mut camera), Ok(mut anchor)) = (camera.single_mut(), anchor.single_mut()) else {
        return;
    };

    // 1 - e^(-rate * dt) makes the catch-up independent of frame rate.
    let t = 1.0 - (-FOLLOW_RATE * time.delta_secs()).exp();
    let target = player.translation.truncate() + pan.0;
    anchor.0 = match anchor.0.distance(target) > TELEPORTED {
        // A gate, a respawn: eased over, the camera sweeps the whole world
        // between the two and arrives long after the player did.
        true => target,
        false => anchor.0.lerp(target, t),
    };

    // z is the camera's render order; only x and y follow.
    let drawn = to_pixel_grid(anchor.0, zoom.shown);
    camera.translation.x = drawn.x;
    camera.translation.y = drawn.y;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default has to be a stop the wheel can also reach, or the first
    /// scroll would jump rather than step.
    #[test]
    fn default_zoom_is_within_range() {
        assert!((MIN_ZOOM..=MAX_ZOOM).contains(&PIXEL_ZOOM));
        assert_eq!(PixelZoom::default().level, PIXEL_ZOOM);
    }

    #[test]
    fn every_stop_is_a_whole_pixel_multiple() {
        for level in MIN_ZOOM..=MAX_ZOOM {
            let scale = 1.0 / level as f32;
            assert_eq!(1.0 / scale, level as f32);
        }
    }

    #[test]
    fn the_drawn_camera_lands_on_whole_screen_pixels() {
        for level in MIN_ZOOM..=MAX_ZOOM {
            for at in [0.0f32, 0.49, 0.5, -0.5, -0.51, 12.3, -400.7] {
                let drawn = to_pixel_grid(Vec2::splat(at), level as f32);
                let screen = drawn.x * level as f32;
                assert!(
                    (screen - screen.round()).abs() < GRID_SLOP,
                    "{at} at {level}x drew {screen} screen pixels"
                );
                // And never further off than half a screen pixel.
                let off = (drawn.x - at).abs();
                assert!(
                    off <= 0.5 / level as f32 + GRID_SLOP,
                    "{at} at {level}x drew {off} away"
                );
            }
        }
    }

    #[test]
    fn the_grid_is_finer_than_a_texture_pixel() {
        // Two thirds of a world unit is off the world grid but on the screen
        // grid at 3x, so it must survive untouched.
        let at = Vec2::splat(2.0 / 3.0);
        assert_eq!(to_pixel_grid(at, 3.0), at);
        assert_eq!(to_pixel_grid(at, 1.0), Vec2::splat(1.0));
    }

    #[test]
    fn smoothing_creeps_where_rounding_in_place_would_stall() {
        let target = Vec2::new(100.0, 0.0);
        let t = 1.0 - (-FOLLOW_RATE * (1.0 / 60.0f32)).exp();

        let mut anchor = Vec2::ZERO;
        let mut stalled = Vec2::ZERO;
        for _ in 0..600 {
            anchor = anchor.lerp(target, t);
            // Rounding in place: the rounded value feeds the next step.
            stalled = stalled.lerp(target, t).round();
        }
        assert!((anchor.x - target.x).abs() < 0.01, "anchor at {}", anchor.x);
        assert!(stalled.x < target.x, "stalled camera reached {}", stalled.x);
    }

    /// Chrome's hundred pixels, Firefox's three lines, and a trackpad flick that
    /// arrives all at once.
    #[test]
    fn one_notch_is_one_stop() {
        for travel in [100.0 / PIXELS_PER_NOTCH, 3.0, 40.0] {
            let mut zoom = PixelZoom::default();
            zoom.take(travel);
            assert_eq!(zoom.level, PIXEL_ZOOM + 1, "{travel} notches");
        }
    }

    /// Holding the wheel keeps stepping: a cooldown, not a lockout.
    #[test]
    fn a_flick_does_not_walk_the_range() {
        let mut zoom = PixelZoom::default();
        // Twelve frames at 60fps, each carrying a notch of travel.
        for _ in 0..12 {
            zoom.take(1.0);
            zoom.since_step += 1.0 / 60.0;
            zoom.since_travel = 0.0;
        }
        assert!(
            (PIXEL_ZOOM + 1..=PIXEL_ZOOM + 3).contains(&zoom.level),
            "a flick reached {}",
            zoom.level
        );
    }

    #[test]
    fn a_war_zooms_under_the_least_stop_and_back_and_nothing_else_does() {
        let mut zoom = PixelZoom {
            level: MIN_ZOOM,
            ..PixelZoom::default()
        };
        let out = |zoom: &mut PixelZoom, notches: f32| {
            zoom.since_step = STEP_COOLDOWN;
            zoom.take(notches);
        };
        out(&mut zoom, -1.0);
        assert_eq!(
            (zoom.level, zoom.under),
            (MIN_ZOOM, 0),
            "under outside a war"
        );
        zoom.under_most = WAR_UNDER;
        for _ in 0..5 {
            out(&mut zoom, -1.0);
        }
        assert_eq!(zoom.under, WAR_UNDER);
        assert_eq!(zoom.drawn(), 0.25);
        out(&mut zoom, 1.0);
        assert_eq!((zoom.level, zoom.drawn()), (MIN_ZOOM, 0.5));
        out(&mut zoom, 1.0);
        out(&mut zoom, 1.0);
        assert_eq!((zoom.level, zoom.under), (MIN_ZOOM + 1, 0));
    }

    #[test]
    fn reversing_does_not_have_to_unwind() {
        let mut zoom = PixelZoom::default();
        zoom.take(0.5);
        zoom.since_step = STEP_COOLDOWN;
        zoom.take(-1.0);
        assert_eq!(zoom.level, PIXEL_ZOOM - 1);
    }

    #[test]
    fn online_the_view_never_outgrows_what_is_replicated() {
        for width in (320..=7680).step_by(16) {
            for height in [240, 720, 1080, 1440, 2160, 4320] {
                let window = Vec2::new(width as f32, height as f32);
                let floor = online_floor(window);
                assert!(
                    window.max_element() / floor as f32 <= ONLINE_VIEW,
                    "{window} at {floor}x"
                );
                if floor > MIN_ZOOM {
                    assert!(
                        window.max_element() / (floor - 1) as f32 > ONLINE_VIEW,
                        "{window} could have zoomed out to {}x",
                        floor - 1
                    );
                }
            }
        }
        assert_eq!(online_floor(Vec2::new(3840.0, 2160.0)), PIXEL_ZOOM);
        assert_eq!(online_floor(Vec2::new(1920.0, 1080.0)), 2);
    }

    fn at_4k_zoomed_out(online: bool) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<MouseWheel>()
            .add_plugins(CameraPlugin);
        if online {
            app.insert_resource(Online);
        }
        app.world_mut().spawn((
            Window {
                resolution: (3840, 2160).into(),
                ..default()
            },
            PrimaryWindow,
        ));
        app.update();
        let mut zoom = app.world_mut().resource_mut::<PixelZoom>();
        zoom.level = MIN_ZOOM;
        zoom.shown = MIN_ZOOM as f32;
        app.update();
        app
    }

    #[test]
    fn offline_zoom_goes_all_the_way_out() {
        let app = at_4k_zoomed_out(false);
        assert_eq!(app.world().resource::<PixelZoom>().level, MIN_ZOOM);
    }

    #[test]
    fn online_zoom_stops_where_the_server_does() {
        let mut app = at_4k_zoomed_out(true);
        assert_eq!(app.world().resource::<PixelZoom>().level, 3);
        let mut projection = app
            .world_mut()
            .query_filtered::<&Projection, With<MainCamera>>();
        let Projection::Orthographic(orthographic) = projection.single(app.world()).unwrap() else {
            panic!("the camera is orthographic");
        };
        assert_eq!(orthographic.scale, 1.0 / 3.0);
    }

    /// A scale left a thousandth off makes texels uneven widths.
    #[test]
    fn the_tween_lands_on_a_whole_stop() {
        let mut shown = 3.0f32;
        let target = 4.0f32;
        for _ in 0..600 {
            if (shown - target).abs() < ZOOM_SLOP {
                shown = target;
                break;
            }
            let t = 1.0 - (-ZOOM_RATE * (1.0 / 60.0f32)).exp();
            shown += (target - shown) * t;
        }
        assert_eq!(shown, target);
    }
}
