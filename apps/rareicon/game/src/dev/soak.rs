//! The game played without a player, off unless `RAREICON_SOAK` names how many
//! seconds: the keys a player would hold, pressed for them, along a loop that
//! runs out past the town and back, then the game quits. With the hitch log
//! this measures a change unattended -- see `game/soak.sh`.

use bevy::input::InputSystems;
use bevy::prelude::*;

pub struct SoakPlugin;

impl Plugin for SoakPlugin {
    fn build(&self, app: &mut App) {
        let Some(seconds) = super::asked("soak").and_then(|s| s.trim().parse::<f32>().ok()) else {
            return;
        };
        app.insert_resource(Soak { seconds })
            .add_systems(PreUpdate, walk.after(InputSystems));
    }
}

#[derive(Resource)]
struct Soak {
    seconds: f32,
}

/// Seconds for the world to stream in before the first step.
const SETTLE: f32 = 8.0;

/// Each leg's keys and seconds: running far enough to cross into ground
/// nobody has loaded, walking where the town is thick, and standing still.
const LEGS: &[(&[KeyCode], f32)] = &[
    (&[KeyCode::KeyD, KeyCode::ShiftLeft], 20.0),
    (&[KeyCode::KeyW], 8.0),
    (&[], 3.0),
    (&[KeyCode::KeyW, KeyCode::ShiftLeft], 20.0),
    (&[KeyCode::KeyA], 8.0),
    (&[KeyCode::KeyA, KeyCode::ShiftLeft], 20.0),
    (&[], 3.0),
    (&[KeyCode::KeyS, KeyCode::ShiftLeft], 20.0),
    (&[KeyCode::KeyD, KeyCode::KeyS], 8.0),
];

/// Pressed again every frame: a window that loses focus lets every key go.
fn walk(
    soak: Res<Soak>,
    time: Res<Time<Real>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut quit: MessageWriter<AppExit>,
    player: Query<&Transform, With<crate::actor::player::Player>>,
    mut from: Local<Option<Vec2>>,
) {
    let now = time.elapsed_secs();
    let at = player.single().ok().map(|at| at.translation.truncate());
    // Where the body was first seen, which under load can be after the
    // settle: taken at it, a body not there yet read as one that never moved.
    if from.is_none() {
        *from = at;
    }
    if now > SETTLE + soak.seconds {
        // The report says how far the body went, so a soak that stood still
        // -- keys unread, the body held -- reads as one.
        let went = from.zip(at).map_or(0.0, |(from, at)| from.distance(at));
        info!(
            "soak: {:.0}s played, ended {went:.0} from the start, quitting",
            soak.seconds
        );
        quit.write(AppExit::Success);
        return;
    }
    let held: &[KeyCode] = if now < SETTLE {
        &[]
    } else {
        let lap: f32 = LEGS.iter().map(|(_, s)| s).sum();
        let mut into = (now - SETTLE) % lap;
        LEGS.iter()
            .find(|(_, s)| {
                into -= s;
                into < 0.0
            })
            .map_or(&[], |(keys, _)| *keys)
    };
    for (keys_of, _) in LEGS {
        for key in *keys_of {
            if !held.contains(key) && keys.pressed(*key) {
                keys.release(*key);
            }
        }
    }
    for key in held {
        keys.press(*key);
    }
}
