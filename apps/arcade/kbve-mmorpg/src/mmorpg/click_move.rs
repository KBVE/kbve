//! Walking by clicking the ground.
//!
//! A second way to fill the same [`MoveIntent`](super::character::MoveIntent)
//! the keys fill, rather than a movement path of its own: the click picks a
//! destination, and every frame after that this writes the direction toward it
//! into the intent the rest of the game already reads. Nothing downstream --
//! movement, animation, or the tick the network samples -- learns that a click
//! happened.
//!
//! That is also what keeps it off the wire. `net` encodes an arbitrary
//! direction exactly, as a lone `forward` along the yaw that means it, so a
//! destination reached by clicking replicates as the same input a key would
//! have produced and the protocol does not move.
//!
//! Both mouse buttons already steer the camera while held, so a press cannot
//! mean "walk here" on its own. A click is separated from a drag after the
//! fact: a release that travelled less than [`DRAG_SLOP_PX`] and was held for
//! less than [`CLICK_HOLD_SECS`] was a click, and anything else was the camera.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::camera::OrbitCamera;
use super::character::MoveIntent;
use super::npc::{NavGrid, Route};
use super::player::Player;
use combat::Dead;

/// How far the cursor may travel between press and release and still be a
/// click. A mouse moves a pixel or two under a finger that meant to hold still,
/// and a threshold of zero makes the feature fail for the steadiest hands
/// rather than the shakiest.
const DRAG_SLOP_PX: f32 = 6.0;

/// Longest a button may be held and still be a click. A held button with no
/// motion is someone lining up a camera turn they have not started yet.
const CLICK_HOLD_SECS: f32 = 0.4;

/// Close enough to the destination to stop. Smaller than a character's own
/// radius reads as never arriving: the walk overshoots, turns back, and
/// oscillates on the spot.
const ARRIVE_RADIUS: f32 = 0.6;

/// How far into the world a click may reach before it is nothing.
const PICK_RANGE: f32 = 500.0;

pub struct ClickMovePlugin;

impl Plugin for ClickMovePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pointer>()
            .init_resource::<ClickMove>()
            .add_systems(Update, notice_touch)
            .add_systems(Update, take_order.after(notice_touch))
            // After the keys, because a key press is what cancels an order and
            // an order only fills an intent the keys left empty. Before this
            // ran last, a click and a key in the same frame fought and the
            // winner depended on system order.
            .add_systems(Update, walk_the_order.after(super::player::read_input));
    }
}

/// Whether clicking the ground walks there.
///
/// A resource rather than a `cfg`, because the build that most needs the answer
/// cannot know it at compile time: one wasm bundle is served to a desktop and a
/// phone from the same URL, so a `target_arch` test cannot tell them apart.
#[derive(Resource)]
pub struct ClickMove {
    /// Cleared the first time the screen is touched. Keeping it on for a
    /// player who is using their finger would make every tap on a stick also a
    /// walk order somewhere behind it.
    pub enabled: bool,
}

impl Default for ClickMove {
    fn default() -> Self {
        // On until something says otherwise, which is the desktop answer and
        // the one a mouse deserves. A touch turns it off within a frame of the
        // first tap, which is sooner than a player can notice it was ever on.
        Self { enabled: true }
    }
}

/// Where the player asked to walk.
///
/// Carried with a [`Route`] so the walk goes around what is in the way. The
/// straight line is the version that spends thirty seconds grinding on a
/// pillar, which is the bug the shared grid exists to prevent.
#[derive(Component)]
#[require(Route)]
pub struct MoveOrder {
    destination: Vec3,
}

/// A press in progress, and how far it has moved since it started.
#[derive(Resource, Default)]
struct Pointer {
    held: Option<Held>,
}

struct Held {
    travelled: f32,
    since: f32,
}

/// A touch means a finger, and a finger means the stick rather than the ground.
fn notice_touch(touches: Res<Touches>, mut scheme: ResMut<ClickMove>) {
    if scheme.enabled && touches.iter().next().is_some() {
        scheme.enabled = false;
    }
}

/// Whether a finished press was a click on the ground or a turn of the camera.
///
/// Separated from the system so the thresholds can be exercised without a
/// window, a camera and a physics world standing behind them.
fn was_a_click(travelled_px: f32, held_secs: f32) -> bool {
    travelled_px <= DRAG_SLOP_PX && held_secs <= CLICK_HOLD_SECS
}

/// Everything the ground pick needs to turn a cursor into a world position.
#[derive(SystemParam)]
struct Pick<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    camera: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<OrbitCamera>>,
    spatial: SpatialQuery<'w, 's>,
    player: Query<'w, 's, Entity, (With<Player>, Without<Dead>)>,
}

/// Turns a click on the ground into a destination.
fn take_order(
    mut commands: Commands,
    scheme: Res<ClickMove>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    time: Res<Time>,
    mut pointer: ResMut<Pointer>,
    pick: Pick,
) {
    if !scheme.enabled {
        pointer.held = None;
        return;
    }

    if buttons.just_pressed(MouseButton::Left) {
        pointer.held = Some(Held {
            travelled: 0.0,
            since: time.elapsed_secs(),
        });
    }
    if let Some(held) = pointer.held.as_mut() {
        held.travelled += motion.delta.length();
    }

    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some(held) = pointer.held.take() else {
        return;
    };
    if !was_a_click(held.travelled, time.elapsed_secs() - held.since) {
        return;
    }

    let Ok(player) = pick.player.single() else {
        return;
    };
    let Ok(window) = pick.windows.single() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok((camera, camera_at)) = pick.camera.single() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(camera_at, cursor) else {
        return;
    };

    // The player's own collider is the first thing under a cursor aimed at
    // their feet, and a destination on top of yourself is a walk that ends
    // before it starts.
    let filter = SpatialQueryFilter::default().with_excluded_entities([player]);
    let Some(hit) = pick
        .spatial
        .cast_ray(ray.origin, ray.direction, PICK_RANGE, true, &filter)
    else {
        return;
    };

    commands.entity(player).insert(MoveOrder {
        destination: ray.origin + ray.direction * hit.distance,
    });
}

/// The one character an order can be given to, and what steering it needs.
type Ordered<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static mut MoveIntent,
        &'static MoveOrder,
        &'static mut Route,
        Option<&'static Dead>,
    ),
    With<Player>,
>;

/// Steers toward the destination, and gets out of the way of anything else.
fn walk_the_order(mut commands: Commands, grid: Option<Res<NavGrid>>, mut player: Ordered) {
    for (entity, transform, mut intent, order, mut route, dead) in &mut player {
        // A key pressed this frame is the player taking over, and a dead player
        // is not walking anywhere. Both drop the order rather than compete with
        // it: an order that survives a key press is one the player cannot get
        // rid of except by arriving.
        if dead.is_some() || intent.wish.length_squared() > 0.0 {
            route.0.clear();
            commands.entity(entity).remove::<MoveOrder>();
            continue;
        }

        let here = transform.translation;
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        if flat(order.destination - here).length() <= ARRIVE_RADIUS {
            route.0.clear();
            commands.entity(entity).remove::<MoveOrder>();
            continue;
        }

        // One route per frame at most, which is the whole budget because there
        // is only ever one of these.
        let mut searched = 0;
        let step = grid
            .as_deref()
            .and_then(|grid| {
                route
                    .0
                    .follow(&grid.0, here, order.destination, &mut searched)
            })
            .unwrap_or(order.destination);

        intent.wish = flat(step - here).normalize_or_zero();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both buttons already turn the camera, so the only thing separating
    /// "walk here" from "look over there" is how far the cursor went while the
    /// button was down. A mouse drifts a pixel under a hand trying to hold
    /// still, and a threshold of zero fails the steadiest grip rather than the
    /// shakiest.
    #[test]
    fn a_still_short_press_is_a_click_and_a_drag_is_not() {
        assert!(was_a_click(0.0, 0.05));
        assert!(was_a_click(DRAG_SLOP_PX, CLICK_HOLD_SECS));
        assert!(!was_a_click(DRAG_SLOP_PX + 1.0, 0.05), "a drag walked");
        assert!(
            !was_a_click(0.0, CLICK_HOLD_SECS + 0.1),
            "a held button walked"
        );
    }

    fn ordered(app: &mut App, from: Vec3, to: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Player,
                Transform::from_translation(from),
                MoveIntent::default(),
                Route::default(),
                MoveOrder { destination: to },
            ))
            .id()
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, walk_the_order);
        app
    }

    /// With no grid the walk is a straight line, which is what the routing
    /// falls back to anyway when a search is not available.
    #[test]
    fn an_order_steers_the_player_at_the_destination() {
        let mut app = app();
        let player = ordered(&mut app, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        app.update();

        let wish = app.world().get::<MoveIntent>(player).unwrap().wish;
        assert!((wish - Vec3::X).length() < 0.01, "steered {wish:?}");
        assert!(
            app.world().get::<MoveOrder>(player).is_some(),
            "the order was dropped before arriving"
        );
    }

    /// An order that outlives a key press is one the player cannot get rid of
    /// except by arriving, which makes the keys feel broken rather than the
    /// click feel helpful.
    #[test]
    fn a_key_press_takes_the_order_back() {
        let mut app = app();
        let player = ordered(&mut app, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        // What `read_input` leaves behind when a key is held.
        app.world_mut().get_mut::<MoveIntent>(player).unwrap().wish = Vec3::NEG_Z;
        app.update();

        assert!(app.world().get::<MoveOrder>(player).is_none());
        assert_eq!(
            app.world().get::<MoveIntent>(player).unwrap().wish,
            Vec3::NEG_Z,
            "the order overwrote the key it was cancelled by"
        );
    }

    /// Arrival has to be a radius rather than a point: steering at a
    /// destination already underfoot gives a direction that spins.
    #[test]
    fn arriving_clears_the_order() {
        let mut app = app();
        let player = ordered(
            &mut app,
            Vec3::ZERO,
            Vec3::new(ARRIVE_RADIUS * 0.5, 0.0, 0.0),
        );
        app.update();

        assert!(app.world().get::<MoveOrder>(player).is_none());
    }

    /// Height must not count toward arrival: a destination on a slope above or
    /// below the player is reached by walking, and measuring the vertical gap
    /// too would leave the order live and the player grinding into the hill.
    #[test]
    fn arrival_ignores_the_drop_to_the_destination() {
        let mut app = app();
        let player = ordered(&mut app, Vec3::ZERO, Vec3::new(0.0, 25.0, 0.0));
        app.update();

        assert!(app.world().get::<MoveOrder>(player).is_none());
    }
}
