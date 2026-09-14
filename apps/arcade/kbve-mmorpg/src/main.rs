use avian3d::prelude::*;
use bevy::asset::{AssetMetaCheck, AssetPlugin};
use bevy::prelude::*;
use bevy::window::PresentMode;

mod mmorpg;

use kinetree::KinetreePlugin;
use mmorpg::MmorpgPlugin;

/// How frames are handed to the display.
///
/// `MMORPG_VSYNC=0` uncaps it. Not a quality setting -- it is the only way to
/// see how much of a frame the game is actually using. With vsync on, a frame
/// that costs 4ms and one that costs 15ms both report 16.6ms, so the profiler
/// can say the budget was blown but never how much room is left before it is.
fn present_mode() -> PresentMode {
    match std::env::var("MMORPG_VSYNC").as_deref() {
        Ok("0") => PresentMode::AutoNoVsync,
        _ => PresentMode::AutoVsync,
    }
}

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                // Every asset load otherwise begins with a request for a `.meta`
                // sidecar carrying loader settings for that file. This game has
                // none -- there is not one `.meta` in the tree -- so each of those
                // is a round trip that 404s before the real load starts.
                //
                // Harmless, and it does not look harmless: a browser console full
                // of red 404s is where a real error goes to hide, and it is what
                // players report instead of the thing that actually broke.
                //
                // `Never` means a `.meta` added later is ignored rather than
                // honoured. If one is ever needed, this becomes
                // `AssetMetaCheck::Paths` naming it, not `Always`.
                .set(AssetPlugin {
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "MMORPG".into(),
                        canvas: Some("#mmorpg".into()),
                        fit_canvas_to_parent: true,
                        prevent_default_event_handling: false,
                        present_mode: present_mode(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        // Physics steps at a fixed rate while rendering does not, so without
        // easing a body teleports between ticks. It is visible as a shaking
        // camera, and because the character model is a child of the body, as
        // choppy animation -- the clip is smooth, the thing carrying it is not.
        //
        // The plugin is already in PhysicsPlugins::default(), but opted out of
        // per entity until told otherwise.
        //
        // Translation only: rotation on these bodies is locked and driven by
        // `face_travel_direction`, so easing it would have physics reset the
        // facing to the locked value every fixed step and the slerp restart
        // from scratch -- a character that leans toward its heading and never
        // arrives.
        .add_plugins(
            PhysicsPlugins::default()
                .set(PhysicsInterpolationPlugin::interpolate_translation_all()),
        )
        .insert_resource(Gravity(Vec3::NEG_Y * mmorpg_world::movement::GRAVITY))
        // The neutral sky. `style` overrides it; with the art direction turned
        // off this is what the renderer falls back to, rather than bevy's grey.
        .insert_resource(ClearColor(Color::srgb(0.52, 0.68, 0.85)))
        .add_plugins(KinetreePlugin)
        .add_plugins(MmorpgPlugin)
        .run();
}
