use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::WindowFocused;

pub mod action;
pub mod blood;
pub mod camera;
pub mod character;
pub mod click_move;
pub mod combat;
pub mod foot_ik;
pub mod gaze;
pub mod inventory;
#[cfg(test)]
mod measure;
pub mod nav;
#[cfg(feature = "net")]
pub mod net;
pub mod npc;
pub mod player;
pub mod pose;
pub mod profile;
pub mod rig;
pub mod skills;
pub mod style;
pub mod target_ring;
pub mod terrain;
pub mod terrain_material;
pub mod theme;
pub mod title;
pub mod touch_sticks;
pub mod ui;
pub mod wardrobe;
pub mod water_material;
pub mod world;

pub struct MmorpgPlugin;

impl Plugin for MmorpgPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            world::WorldPlugin,
            rig::RigPlugin,
            character::CharacterPlugin,
            action::ActionPlugin,
            combat::GameCombatPlugin,
            inventory::GameInventoryPlugin,
            skills::GameSkillsPlugin,
            npc::NpcPlugin,
            player::PlayerPlugin,
            foot_ik::FootIkPlugin,
            gaze::GazePlugin,
            pose::PosePlugin,
            camera::CameraPlugin,
            target_ring::TargetRingPlugin,
            ui::UiPlugin,
        ))
        .add_plugins((
            click_move::ClickMovePlugin,
            touch_sticks::TouchSticksPlugin,
            title::TitlePlugin,
            blood::BloodPlugin,
            style::StylePlugin,
            wardrobe::WardrobePlugin,
            profile::ProfilePlugin,
        ))
        .add_systems(Startup, slow_motion)
        // Before anything reads the mouse, and after bevy has finished writing
        // it for the frame.
        .add_systems(PreUpdate, forget_the_mouse_across_focus.after(InputSystems));

        // Multiplayer, when this build has it. Added after the game plugins so
        // a replicated player arrives in a world that already exists.
        #[cfg(feature = "net")]
        app.add_plugins(net::NetPlugin);
    }
}

/// Drops held buttons and pending motion whenever the window gains or loses
/// focus.
///
/// bevy resets the keyboard when a window loses focus and deliberately does not
/// do the same for the mouse, so a button held as the window goes away never
/// receives its release: the press event arrived and the matching release was
/// delivered to whatever the player switched to. `ButtonInput<MouseButton>`
/// goes on reporting that button as held for as long as the process lives.
///
/// Both mouse buttons steer the camera while held, so the symptom is a camera
/// that turns with the bare mouse on returning to the window, with no button
/// down and no way to stop it short of clicking that button again. The click to
/// walk has the same root: a press that is already held when the window comes
/// back has no beginning to measure travel from, and the first motion after
/// focus reads as a drag.
///
/// The accumulated motion goes too. The cursor moved while the window was not
/// watching, and the delta waiting on return is the whole of that journey in
/// one frame -- which is a camera that whips round even when the button state
/// is honest.
fn forget_the_mouse_across_focus(
    mut focus: MessageReader<WindowFocused>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
) {
    // On the way out as well as the way in: clearing only on return leaves a
    // frame of the old state for anything that runs while the window is going.
    if focus.read().next().is_none() {
        return;
    }
    focus.clear();
    buttons.reset_all();
    motion.delta = Vec2::ZERO;
}

/// `MMORPG_SLOW=0.2` runs the whole game at that fraction of real time for frame-by-frame capture.
fn slow_motion(mut time: ResMut<Time<Virtual>>) {
    if let Some(factor) = std::env::var("MMORPG_SLOW")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    {
        time.set_relative_speed(factor.clamp(0.01, 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .add_message::<WindowFocused>()
            .add_systems(Update, forget_the_mouse_across_focus);
        app
    }

    fn focus_changed(app: &mut App, focused: bool) {
        let window = app.world_mut().spawn_empty().id();
        app.world_mut()
            .write_message(WindowFocused { window, focused });
    }

    /// The camera steers on a held button, and a button held as the window goes
    /// away never gets its release -- so without this the player comes back to a
    /// camera that turns with the bare mouse and will not stop.
    #[test]
    fn a_button_held_when_the_window_goes_away_is_let_go_of() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);

        focus_changed(&mut app, false);
        app.update();

        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left),
            "the button survived the window losing focus"
        );
    }

    /// The cursor travelled while the window was not watching, and the whole of
    /// that journey is waiting as one delta on return.
    #[test]
    fn the_journey_taken_while_away_does_not_arrive_as_one_turn() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::new(900.0, -400.0);

        focus_changed(&mut app, true);
        app.update();

        assert_eq!(
            app.world().resource::<AccumulatedMouseMotion>().delta,
            Vec2::ZERO,
            "a window regaining focus whipped the camera round"
        );
    }

    /// The other half of the fix: a drag in progress is ordinary input and must
    /// survive every frame that is not a focus change. Clearing unconditionally
    /// would trade a camera that moves on its own for one that cannot be moved.
    #[test]
    fn an_ordinary_frame_leaves_a_real_drag_alone() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::new(4.0, 2.0);

        app.update();

        assert!(
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left),
            "a drag in progress was cancelled"
        );
        assert_eq!(
            app.world().resource::<AccumulatedMouseMotion>().delta,
            Vec2::new(4.0, 2.0)
        );
    }
}
