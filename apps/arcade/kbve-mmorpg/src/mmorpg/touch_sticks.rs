//! Two thumbs on glass.
//!
//! The left half of the screen walks and the right half looks, which is the
//! arrangement every third-person game on a phone already uses -- so it needs
//! no explaining, and getting clever with it would.
//!
//! Touches are read from bevy's [`Touches`] rather than through egui. egui's
//! pointer is one pointer: it has a notion of *the* cursor position, and two
//! thumbs down at once is exactly the case it collapses. `Touches` keeps every
//! finger separately with an id that lives as long as the contact does, which
//! is what makes a dual stick possible at all. egui still draws them -- input
//! and drawing are different problems and only one of them is hard here.
//!
//! The sticks float: each one is born where the thumb lands rather than at a
//! fixed spot on the glass. A fixed stick has to be found by feel on a screen
//! the player is also looking through, and missing it does nothing at all.
//!
//! Nothing here is gated on a platform. A stick exists while a finger is on the
//! glass and not otherwise, so a desktop browser never draws one and a phone
//! never has to be detected. The same touch that raises a stick also puts
//! [`ClickMove`](super::click_move::ClickMove) away.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use combat::Dead;

use super::camera::{CameraSystems, OrbitCamera};
use super::character::MoveIntent;
use super::player::Player;
use super::theme::ACTIVE;

/// How far from its base a thumb has to travel for the stick to read as fully
/// pushed, in logical pixels. Roughly a thumb's comfortable reach without
/// moving the hand.
const STICK_REACH: f32 = 72.0;

/// Travel below this is treated as no input. A thumb resting on glass drifts,
/// and without a dead zone the character walks slowly forever wherever the
/// finger happens to be.
const DEAD_ZONE: f32 = 0.18;

/// How far the move stick has to be pushed to run rather than walk.
///
/// The wire carries speed as a single `sprint` flag rather than a number, so
/// this is where an analog push becomes the two speeds the game actually has.
/// Direction is not quantised in the same way -- that rides in the yaw and
/// stays exact.
const RUN_AT: f32 = 0.75;

/// Radians per second at full push. Slower than it sounds: a thumb held at the
/// edge for a second should be most of a turn, not several.
const LOOK_RATE: f32 = 2.6;

pub struct TouchSticksPlugin;

impl Plugin for TouchSticksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sticks>()
            .add_systems(Update, track_sticks.run_if(super::title::playing))
            // After the keys, and before the click order is walked, so a thumb
            // takes the order back the same way a key does rather than fighting
            // it for a frame.
            .add_systems(
                Update,
                drive_movement
                    .after(track_sticks)
                    .after(super::player::read_input)
                    .before(super::click_move::walk_the_order),
            )
            // The camera's own handle, which exists for exactly this.
            .add_systems(PostUpdate, drive_look.before(CameraSystems))
            .add_systems(EguiPrimaryContextPass, draw_sticks);
    }
}

/// The two sticks, when a thumb is on them.
#[derive(Resource, Default)]
pub struct Sticks {
    /// Left half of the glass: walks.
    move_stick: Option<Stick>,
    /// Right half: looks.
    look_stick: Option<Stick>,
}

/// One finger, and where it started.
#[derive(Clone, Copy)]
struct Stick {
    /// The contact this stick belongs to. Held so a second finger landing on
    /// the same half is ignored rather than snatching the stick mid-push.
    touch: u64,
    base: Vec2,
    at: Vec2,
}

impl Stick {
    /// The push, as a vector no longer than one, with screen Y flipped so up is
    /// forward. Zero inside the dead zone.
    fn push(&self) -> Vec2 {
        let travel = Vec2::new(self.at.x - self.base.x, self.base.y - self.at.y);
        let amount = (travel.length() / STICK_REACH).min(1.0);
        if amount < DEAD_ZONE {
            return Vec2::ZERO;
        }
        travel.normalize_or_zero() * amount
    }
}

/// Raises a stick under each new thumb, follows it, and drops it on release.
fn track_sticks(
    touches: Res<Touches>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut sticks: ResMut<Sticks>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let middle = window.width() * 0.5;
    // Borrowed apart once: the two are distinct fields, but taking them from
    // the resource twice in one expression is two mutable borrows of it.
    let Sticks {
        move_stick,
        look_stick,
    } = &mut *sticks;

    // Release first. A thumb lifted and replaced within a frame should find the
    // stick free, and a stale id would hold it for the life of the session --
    // the same shape of bug as a mouse button that never got its release.
    for stick in [&mut *move_stick, &mut *look_stick] {
        if let Some(held) = stick
            && touches.get_pressed(held.touch).is_none()
        {
            *stick = None;
        }
    }

    for touch in touches.iter_just_pressed() {
        let side = if touch.position().x < middle {
            &mut *move_stick
        } else {
            &mut *look_stick
        };
        if side.is_none() {
            *side = Some(Stick {
                touch: touch.id(),
                base: touch.position(),
                at: touch.position(),
            });
        }
    }

    for stick in [&mut *move_stick, &mut *look_stick] {
        if let Some(held) = stick.as_mut()
            && let Some(touch) = touches.get_pressed(held.touch)
        {
            held.at = touch.position();
        }
    }
}

/// Walks where the left thumb points.
fn drive_movement(
    sticks: Res<Sticks>,
    camera: Single<&OrbitCamera>,
    mut controlled: Query<&mut MoveIntent, (With<Player>, Without<Dead>)>,
) {
    let Some(stick) = sticks.move_stick else {
        return;
    };
    let push = stick.push();
    if push == Vec2::ZERO {
        return;
    }

    // Resolved against the camera exactly as the keys are, so a thumb and a key
    // pushed the same way produce the same world direction.
    let yaw = Quat::from_rotation_y(camera.yaw);
    let wish = (yaw * Vec3::NEG_Z * push.y + yaw * Vec3::X * push.x).normalize_or_zero();

    for mut intent in &mut controlled {
        intent.wish = wish;
        intent.run = push.length() > RUN_AT;
    }
}

/// Turns the camera with the right thumb.
fn drive_look(time: Res<Time>, sticks: Res<Sticks>, mut camera: Single<&mut OrbitCamera>) {
    let Some(stick) = sticks.look_stick else {
        return;
    };
    let push = stick.push();
    if push == Vec2::ZERO {
        return;
    }

    // Per second rather than per frame: a stick held still is a constant rate
    // of turn, and tying it to the frame would turn faster on a better phone.
    let step = LOOK_RATE * time.delta_secs();
    camera.steer(-push.x * step, push.y * step);
}

/// Draws a stick under each thumb that is down.
fn draw_sticks(mut contexts: EguiContexts, sticks: Res<Sticks>) -> Result {
    let held: Vec<Stick> = [sticks.move_stick, sticks.look_stick]
        .into_iter()
        .flatten()
        .collect();
    if held.is_empty() {
        return Ok(());
    }

    let ctx = contexts.ctx_mut()?;
    // A bare painter rather than a window or an area: these are drawn on top of
    // everything and take no input of their own, because the input was already
    // taken from the touch that raised them. An egui widget here would also eat
    // the very touches it is drawn from.
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("touch-sticks"),
    ));

    for stick in held {
        let base = egui::pos2(stick.base.x, stick.base.y);
        let knob = stick.push();
        let knob = egui::pos2(
            base.x + knob.x * STICK_REACH,
            // Back to screen space, where Y grows downward.
            base.y - knob.y * STICK_REACH,
        );

        painter.circle_stroke(
            base,
            STICK_REACH,
            egui::Stroke::new(2.0, ACTIVE.overlay0.gamma_multiply(0.7)),
        );
        painter.circle_filled(knob, 26.0, ACTIVE.lavender.gamma_multiply(0.55));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stick(dx: f32, dy: f32) -> Stick {
        let base = Vec2::new(200.0, 400.0);
        Stick {
            touch: 1,
            base,
            at: base + Vec2::new(dx, dy),
        }
    }

    /// A thumb resting on glass drifts. Without a dead zone the character walks
    /// slowly forever toward wherever the finger happened to settle, which
    /// reads as the game moving on its own.
    #[test]
    fn a_resting_thumb_is_not_a_push() {
        assert_eq!(stick(0.0, 0.0).push(), Vec2::ZERO);
        assert_eq!(stick(STICK_REACH * 0.1, 0.0).push(), Vec2::ZERO);
    }

    /// Screen Y grows downward and forward is up the glass, so a stick that
    /// did not flip would walk the player backwards.
    #[test]
    fn pushing_up_the_glass_is_forward() {
        let push = stick(0.0, -STICK_REACH).push();
        assert!(push.y > 0.9, "pushing up gave {push:?}");
        assert!(push.x.abs() < 0.01);
    }

    /// Past the edge of the ring is still just fully pushed; a thumb dragged
    /// across the whole screen must not outrun a thumb at the rim.
    #[test]
    fn a_push_past_the_rim_is_still_one() {
        let push = stick(STICK_REACH * 4.0, 0.0).push();
        assert!((push.length() - 1.0).abs() < 0.01, "{push:?}");
        assert!(push.x > 0.9);
    }

    fn app_with(stick: Stick) -> App {
        let mut app = App::new();
        app.add_systems(Update, drive_movement);
        app.insert_resource(Sticks {
            move_stick: Some(stick),
            look_stick: None,
        });
        app.world_mut().spawn(OrbitCamera::default());
        app
    }

    /// The same resolution the keys get. A thumb and a key pushed the same way
    /// have to produce the same world direction, or the two schemes disagree
    /// about which way forward is.
    #[test]
    fn the_move_stick_walks_where_the_camera_faces() {
        let mut app = app_with(stick(0.0, -STICK_REACH));
        let player = app.world_mut().spawn((Player, MoveIntent::default())).id();
        app.update();

        // Yaw zero: forward is -Z, exactly as read_input resolves it.
        let wish = app.world().get::<MoveIntent>(player).unwrap().wish;
        assert!((wish - Vec3::NEG_Z).length() < 0.01, "walked {wish:?}");
    }

    /// Speed is one flag on the wire, so the analog push has to become the two
    /// speeds the game actually has somewhere -- here.
    #[test]
    fn a_gentle_push_walks_and_a_full_one_runs() {
        let mut app = app_with(stick(0.0, -STICK_REACH * 0.4));
        let player = app.world_mut().spawn((Player, MoveIntent::default())).id();
        app.update();
        assert!(!app.world().get::<MoveIntent>(player).unwrap().run);

        let mut app = app_with(stick(0.0, -STICK_REACH));
        let player = app.world_mut().spawn((Player, MoveIntent::default())).id();
        app.update();
        assert!(app.world().get::<MoveIntent>(player).unwrap().run);
    }

    /// A dead player does not walk, and the query says so rather than the
    /// system remembering to check.
    #[test]
    fn a_dead_player_ignores_the_stick() {
        let mut app = app_with(stick(0.0, -STICK_REACH));
        let player = app
            .world_mut()
            .spawn((Player, MoveIntent::default(), Dead))
            .id();
        app.update();

        assert_eq!(
            app.world().get::<MoveIntent>(player).unwrap().wish,
            Vec3::ZERO
        );
    }
}
