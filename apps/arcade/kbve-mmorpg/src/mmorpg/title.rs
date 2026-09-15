//! The curtain over the first few seconds.
//!
//! `index.html` has a boot screen of its own, but it can only speak for the
//! download: it hides the moment the wasm instantiates, which is the earliest
//! point at which nothing is ready. The rig has not arrived, the ground
//! textures are still a stack of strips, and the terrain is being built on
//! workers. What the player sees in that gap is a world assembling around them
//! a piece at a time, which reads as a broken game rather than a loading one.
//!
//! So this covers it from the other side: the first frame bevy draws until the
//! world behind it is whole.
//!
//! Nothing is paused behind the curtain, and that is the point. The world is
//! only finished when the curtain lifts *because* it kept building while the
//! curtain was down. Gating the game on a state would mean the loading screen
//! stops the loading it is waiting for.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use super::player::Player;
use super::rig::Rig;
use super::terrain::{GroundReady, GroundTextured};
use super::theme::ACTIVE;

/// The four things worth waiting for, so progress is a fraction of something
/// real rather than a bar that moves at a made-up rate.
const STEPS: f32 = 4.0;

/// The longest the curtain will ever stay up, whatever is outstanding.
///
/// A loading screen that can trap the player is worse than one that lifts too
/// early. Watched live against an unhydrated asset tree, the bar sat at three
/// quarters and stayed there: the textures had *failed*, not stalled, and
/// nothing was ever going to finish them. From outside, a slow load and a dead
/// one look identical -- so after this the door opens regardless and the player
/// gets whatever the game managed to build.
const MAX_WAIT_SECS: f32 = 20.0;

/// On the player while the curtain is still up.
///
/// The world is deliberately not paused behind the curtain -- that is what
/// makes it whole when the curtain lifts -- but "the world keeps running" and
/// "the world may kill you" are not the same permission. Watched live, the
/// player standing idle at the spawn was set upon by the hostile dummies and
/// died before ever pressing play: the first frame of the game was a death
/// notice for a fight the player never saw.
///
/// So the simulation goes on and the player is simply not in it yet.
#[derive(Component)]
pub struct Sheltered;

pub struct TitlePlugin;

impl Plugin for TitlePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Boot>()
            .add_systems(Update, (watch_loading, shelter_until_entry))
            .add_systems(EguiPrimaryContextPass, draw_title);
    }
}

/// How far along the boot is, and whether the player has left it.
#[derive(Resource, Default)]
pub struct Boot {
    /// Ready steps out of [`STEPS`], recomputed each frame.
    done: f32,
    /// Seconds the curtain has been up, against [`MAX_WAIT_SECS`].
    waited: f32,
    /// Set when the player asks to go in, and never cleared. The curtain is not
    /// a menu to come back to; there is nothing behind it to come back for.
    entered: bool,
}

impl Boot {
    /// Whether the player may go in: the world is whole, or waiting any longer
    /// has stopped being honest.
    pub fn loaded(&self) -> bool {
        self.done >= STEPS || self.waited >= MAX_WAIT_SECS
    }

    /// Whether everything actually arrived, as opposed to the wait being given
    /// up on.
    pub fn complete(&self) -> bool {
        self.done >= STEPS
    }

    /// Whether the game is being played rather than waited for.
    pub fn playing(&self) -> bool {
        self.entered
    }
}

/// Keeps the player out of the fight until they have gone in.
///
/// Reconciled every frame rather than inserted once at startup: the player is
/// spawned by another plugin's `Startup` system, and a marker added before
/// that entity exists is a marker on nothing.
fn shelter_until_entry(
    mut commands: Commands,
    boot: Res<Boot>,
    players: Query<(Entity, Has<Sheltered>), With<Player>>,
) {
    let playing = boot.playing();
    for (entity, sheltered) in &players {
        match (playing, sheltered) {
            (false, false) => {
                commands.entity(entity).insert(Sheltered);
            }
            (true, true) => {
                commands.entity(entity).remove::<Sheltered>();
            }
            _ => {}
        }
    }
}

/// Run condition for anything that takes input from the player.
///
/// The curtain is drawn over the world but it does not swallow the tap that
/// dismisses it, so without this the same press enters the game, raises a
/// thumb stick under the title and walks the character off before the player
/// has seen it. Both input schemes are held off until the curtain is gone.
pub fn playing(boot: Res<Boot>) -> bool {
    boot.playing()
}

/// Counts what has arrived.
///
/// The rig is a chain rather than one asset -- the profile names the library,
/// the gaits and the poses, so the last three cannot even begin until the first
/// has parsed -- and it is counted as one step because a player has no use for
/// knowing which link is outstanding.
fn watch_loading(
    time: Res<Time>,
    mut boot: ResMut<Boot>,
    rig: Option<Res<Rig>>,
    ground: Res<GroundReady>,
    textured: Res<GroundTextured>,
    assets: Res<AssetServer>,
) {
    let rig_started = rig.is_some();
    let rig_ready = rig.as_deref().is_some_and(|rig| {
        assets.is_loaded_with_dependencies(&rig.profile)
            && rig.library.is_some()
            && rig.gaits.is_some()
            && rig.poses.is_some()
    });

    boot.done = [rig_started, rig_ready, textured.0, ground.0]
        .into_iter()
        .filter(|step| *step)
        .count() as f32;

    if !boot.entered {
        boot.waited += time.delta_secs();
    }
}

/// Draws the curtain, or nothing once the player has gone in.
fn draw_title(mut contexts: EguiContexts, mut boot: ResMut<Boot>) -> Result {
    if boot.playing() {
        return Ok(());
    }

    let ctx = contexts.ctx_mut()?;
    let loaded = boot.loaded();
    let progress = (boot.done / STEPS).clamp(0.0, 1.0);

    // Above everything: this is a curtain, and anything drawn over it would be
    // a control the player cannot use yet.
    //
    // The paint covers the viewport and the words sit inside the content rect.
    // On a phone those differ by the notch and the home indicator, and a title
    // centred on the viewport is a title sitting under the camera cut-out.
    let screen = ctx.input(|input| input.viewport_rect());
    let content = ctx.input(|input| input.content_rect());
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("title"),
    ));
    // Opaque rather than a tint. The half-built world is the thing being
    // hidden, so letting it through defeats the curtain.
    painter.rect_filled(screen, 0.0, ACTIVE.base);

    let centre = content.center();
    painter.text(
        centre - egui::vec2(0.0, 40.0),
        egui::Align2::CENTER_CENTER,
        "KBVE MMORPG",
        egui::FontId::proportional(38.0),
        ACTIVE.mauve,
    );

    if loaded {
        // A tap rather than a countdown. The player arrives when they are
        // looking at the screen, which is not the same moment the assets
        // finished, and on a phone the first touch is also what tells the game
        // there are fingers rather than a mouse.
        // Said plainly rather than hidden. Something is missing and the player
        // is about to walk into a world without it, which is worth a line.
        let (words, colour) = if boot.complete() {
            ("Tap or click to play", ACTIVE.green)
        } else {
            (
                "Tap or click to play -- some of the world is missing",
                ACTIVE.peach,
            )
        };
        painter.text(
            centre + egui::vec2(0.0, 30.0),
            egui::Align2::CENTER_CENTER,
            words,
            egui::FontId::proportional(18.0),
            colour,
        );

        // A touch is asked about separately: a tap that lands on no widget is
        // not always a click, and this curtain is deliberately made of paint
        // rather than widgets.
        let pressed = ctx.input(|input| {
            input.pointer.any_click() || input.any_touches() || input.key_pressed(egui::Key::Space)
        });
        if pressed {
            boot.entered = true;
        }
        return Ok(());
    }

    let bar = egui::Rect::from_center_size(
        centre + egui::vec2(0.0, 30.0),
        egui::vec2((content.width() * 0.5).min(420.0), 8.0),
    );
    painter.rect_filled(bar, 4.0, ACTIVE.surface0);
    painter.rect_filled(
        egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * progress, bar.height())),
        4.0,
        ACTIVE.blue,
    );
    painter.text(
        centre + egui::vec2(0.0, 60.0),
        egui::Align2::CENTER_CENTER,
        "Building the world",
        egui::FontId::proportional(15.0),
        ACTIVE.subtext0,
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every step counted, and not one more: a curtain that lifts at three
    /// quarters shows the player the assembly it exists to hide.
    #[test]
    fn the_curtain_stays_down_until_everything_has_arrived() {
        let mut boot = Boot::default();
        assert!(!boot.loaded());

        boot.done = STEPS - 1.0;
        assert!(!boot.loaded(), "lifted one step early");

        boot.done = STEPS;
        assert!(boot.loaded());
    }

    /// Loading and entering are different questions. A world that is ready is
    /// not a world the player has asked to be in yet, and drawing has to keep
    /// happening in between or there is nothing to tap.
    #[test]
    fn being_ready_is_not_the_same_as_having_gone_in() {
        let mut boot = Boot {
            done: STEPS,
            waited: 0.0,
            entered: false,
        };

        assert!(boot.loaded());
        assert!(!boot.playing());

        boot.entered = true;
        assert!(boot.playing());
    }

    /// The tap that dismisses the curtain is a real press that the curtain does
    /// not swallow, so the input schemes have to be held off until it is gone
    /// or that same press raises a stick and walks the character.
    #[test]
    fn input_is_held_off_until_the_player_has_gone_in() {
        let mut app = App::new();
        app.init_resource::<Boot>();

        let mut gate = IntoSystem::into_system(playing);
        gate.initialize(app.world_mut());

        let open = gate.run((), app.world_mut()).expect("the gate did not run");
        assert!(!open, "input was live under the curtain");

        app.world_mut().resource_mut::<Boot>().entered = true;
        let open = gate.run((), app.world_mut()).expect("the gate did not run");
        assert!(open, "input never came back");
    }

    /// Watched live: with the ground textures unhydrated the bar sat at three
    /// quarters and stayed there, because the assets had failed rather than
    /// stalled. A player cannot tell those apart, so the door has to open on
    /// its own eventually -- a loading screen that traps is worse than one that
    /// lifts early.
    #[test]
    fn a_wait_that_will_never_finish_still_opens_the_door() {
        let mut boot = Boot {
            done: STEPS - 1.0,
            waited: MAX_WAIT_SECS - 0.1,
            entered: false,
        };
        assert!(!boot.loaded(), "opened before the wait was up");

        boot.waited = MAX_WAIT_SECS;
        assert!(boot.loaded(), "the player was trapped behind a dead load");
        assert!(
            !boot.complete(),
            "giving up on the wait was reported as everything having arrived"
        );
    }

    /// The clock only runs while the player is still outside; counting past
    /// entry would be measuring nothing.
    #[test]
    fn the_wait_stops_being_counted_once_the_player_is_in() {
        let mut app = app();
        // A clock reading is not asserted on: the first frame's delta is zero
        // under MinimalPlugins and every later one is whatever the machine
        // took. What has to hold is that entry freezes it.
        app.world_mut().resource_mut::<Boot>().waited = 5.0;
        app.world_mut().resource_mut::<Boot>().entered = true;

        app.update();
        app.update();

        assert_eq!(
            app.world().resource::<Boot>().waited,
            5.0,
            "the wait kept running after the player was already in"
        );
    }

    fn app() -> App {
        let mut app = App::new();
        // AssetPlugin rather than init_resource: the AssetServer is built by
        // its plugin and cannot be conjured from the world on its own.
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_resource::<Boot>()
            .init_resource::<GroundReady>()
            .init_resource::<GroundTextured>()
            .add_systems(Update, watch_loading);
        app
    }

    /// Nothing loaded is zero progress, not a bar that starts part-full to look
    /// busy.
    #[test]
    fn a_cold_start_has_made_no_progress() {
        let mut app = app();
        app.update();

        let boot = app.world().resource::<Boot>();
        assert_eq!(boot.done, 0.0);
        assert!(!boot.loaded());
    }

    /// The ground is two separate waits -- the textures are sliced on the main
    /// thread and the chunks are built on workers -- so one arriving must not
    /// be mistaken for both.
    #[test]
    fn each_part_of_the_ground_counts_once() {
        let mut app = app();
        app.world_mut().resource_mut::<GroundTextured>().0 = true;
        app.update();
        assert_eq!(app.world().resource::<Boot>().done, 1.0);

        app.world_mut().resource_mut::<GroundReady>().0 = true;
        app.update();
        assert_eq!(app.world().resource::<Boot>().done, 2.0);
        assert!(
            !app.world().resource::<Boot>().loaded(),
            "the rig was skipped"
        );
    }
}
