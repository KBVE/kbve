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

use super::rig::Rig;
use super::terrain::{GroundReady, GroundTextured};
use super::theme::ACTIVE;

/// The four things worth waiting for, so progress is a fraction of something
/// real rather than a bar that moves at a made-up rate.
const STEPS: f32 = 4.0;

pub struct TitlePlugin;

impl Plugin for TitlePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Boot>()
            .add_systems(Update, watch_loading)
            .add_systems(EguiPrimaryContextPass, draw_title);
    }
}

/// How far along the boot is, and whether the player has left it.
#[derive(Resource, Default)]
pub struct Boot {
    /// Ready steps out of [`STEPS`], recomputed each frame.
    done: f32,
    /// Set when the player asks to go in, and never cleared. The curtain is not
    /// a menu to come back to; there is nothing behind it to come back for.
    entered: bool,
}

impl Boot {
    /// Whether the world behind the curtain is whole.
    pub fn loaded(&self) -> bool {
        self.done >= STEPS
    }

    /// Whether the game is being played rather than waited for.
    pub fn playing(&self) -> bool {
        self.entered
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
        painter.text(
            centre + egui::vec2(0.0, 30.0),
            egui::Align2::CENTER_CENTER,
            "Tap or click to play",
            egui::FontId::proportional(18.0),
            ACTIVE.green,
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
