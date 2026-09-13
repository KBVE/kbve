//! What a frame costs, reported once a second.
//!
//! `MMORPG_PROFILE=1`, the same switch the pose playback already reads. Pair it
//! with `MMORPG_VSYNC=0`: with vsync on, every frame under budget reports the
//! refresh interval, so the numbers below say whether the budget was blown and
//! nothing at all about how close it came.
//!
//! Mean frame time is close to useless on its own: a game that holds 60fps and
//! stalls for 80ms once a second reads as 74fps and feels broken. So the line
//! carries the worst frame in the window and the 99th percentile beside the
//! median, and the counts that ought to explain them -- if the worst frame
//! doubles when the character count doubles, the cost is per-character, and
//! that is a different fix from a cost that tracks the chunk queue.
//!
//! `worst` is a field of its own rather than something p99 subsumes. A single
//! stall in a one-second window is the maximum, not the 99th percentile, and it
//! is the one a player feels; p99 is for a stall that repeats often enough to
//! be a pattern.
//!
//! Sampling is a ring of the last second's frames rather than a running mean,
//! because a percentile needs the distribution and a second of frames is 8KB.

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;

use super::character::Character;

/// How long a reporting window is.
const WINDOW: f32 = 1.0;

/// Frames kept for the percentile. A second at 240fps, so the ring never wraps
/// within a window on any machine this runs on.
const SAMPLES: usize = 256;

#[derive(Resource)]
pub struct FrameProfile {
    on: bool,
    frames: Vec<f32>,
    elapsed: f32,
    last_report: u32,
}

impl Default for FrameProfile {
    fn default() -> Self {
        Self {
            on: std::env::var("MMORPG_PROFILE").is_ok(),
            frames: Vec::with_capacity(SAMPLES),
            elapsed: 0.0,
            last_report: 0,
        }
    }
}

pub struct ProfilePlugin;

impl Plugin for ProfilePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FrameProfile>()
            .add_systems(Update, report);
    }
}

/// The value at `fraction` through a sorted sample, nearest-rank.
///
/// Nearest-rank rather than interpolated: with a few hundred samples the
/// interpolation is noise, and a percentile that is an actual observed frame is
/// easier to go and find in a trace.
fn percentile(sorted: &[f32], fraction: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((sorted.len() as f32 - 1.0) * fraction).round() as usize;
    sorted[rank]
}

fn report(
    time: Res<Time>,
    frames: Res<FrameCount>,
    characters: Query<(), With<Character>>,
    entities: Query<()>,
    mut profile: ResMut<FrameProfile>,
) {
    if !profile.on {
        return;
    }

    let delta = time.delta_secs();
    if profile.frames.len() < SAMPLES {
        profile.frames.push(delta * 1000.0);
    }
    profile.elapsed += delta;
    if profile.elapsed < WINDOW {
        return;
    }

    let counted = profile.frames.len();
    let mut sorted = std::mem::take(&mut profile.frames);
    sorted.sort_unstable_by(f32::total_cmp);

    let window = profile.elapsed;
    info!(
        "frame p50 {:.2}ms p99 {:.2}ms worst {:.2}ms | {:.0} fps over {counted} frames | {} characters, {} entities",
        percentile(&sorted, 0.5),
        percentile(&sorted, 0.99),
        sorted.last().copied().unwrap_or(0.0),
        counted as f32 / window,
        characters.iter().count(),
        entities.iter().count(),
    );

    sorted.clear();
    profile.frames = sorted;
    profile.elapsed = 0.0;
    profile.last_report = frames.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percentile_is_an_observed_frame() {
        let sorted = [1.0, 2.0, 3.0, 4.0, 100.0];
        assert_eq!(percentile(&sorted, 0.0), 1.0);
        assert_eq!(percentile(&sorted, 0.5), 3.0);
        assert_eq!(percentile(&sorted, 1.0), 100.0);
    }

    /// One stall in a hundred frames is the *maximum*, not the 99th
    /// percentile -- nearest-rank p99 of 100 samples is the second worst. This
    /// is why the report carries `worst` as its own field: at the frame rates
    /// this game runs at, a percentile alone can hide exactly the single hitch
    /// a player notices.
    #[test]
    fn a_lone_stall_shows_up_as_the_worst_not_the_ninety_ninth() {
        let mut frames: Vec<f32> = (0..99).map(|_| 16.0).collect();
        frames.push(90.0);
        frames.sort_unstable_by(f32::total_cmp);

        assert_eq!(percentile(&frames, 0.99), 16.0);
        assert_eq!(frames.last().copied(), Some(90.0));
    }

    /// With a full window it does catch a repeated one, which is the case p99
    /// is actually for: a stall that happens often enough to be a pattern.
    #[test]
    fn a_repeated_stall_reaches_the_ninety_ninth() {
        let mut frames: Vec<f32> = (0..236).map(|_| 16.0).collect();
        frames.extend([90.0; 4]);
        frames.sort_unstable_by(f32::total_cmp);

        assert_eq!(percentile(&frames, 0.99), 90.0);
        assert_eq!(percentile(&frames, 0.5), 16.0);
    }

    #[test]
    fn an_empty_window_does_not_panic() {
        assert_eq!(percentile(&[], 0.5), 0.0);
    }
}
