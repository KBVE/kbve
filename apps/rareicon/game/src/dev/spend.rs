//! Per-[`GameSet`] frame timing, off unless `RAREICON_CLOCK` is set.
//!
//! ```sh
//! RAREICON_CLOCK=1 cargo run        # a report every second
//! RAREICON_CLOCK=0.25 cargo run     # four a second
//! ```
//!
//! The sets are chained, so a span between barriers is a real share of the
//! frame; within a set systems run in parallel, so a span is the critical
//! path, not total work. Only `Update` is measured: the gap to the whole
//! frame is the renderer. For per-system detail use
//! `cargo run --features bevy/trace_chrome`.

use bevy::platform::time::Instant;
use bevy::prelude::*;

use crate::GameSet;

/// Report period in seconds.
pub fn every() -> Option<f32> {
    let asked = super::asked("clock")?;
    let asked = asked.trim();
    if asked.is_empty() || asked == "0" {
        return None;
    }
    Some(asked.parse::<f32>().unwrap_or(1.0).max(0.05))
}

/// In chain order; see [`GameSet`].
pub const SETS: [(GameSet, &str); 6] = [
    (GameSet::Input, "input"),
    (GameSet::Movement, "movement"),
    (GameSet::Camera, "camera"),
    (GameSet::Simulate, "simulate"),
    (GameSet::Present, "present"),
    (GameSet::Streaming, "streaming"),
];

/// One before the first set and one after each.
const MARKS: usize = SETS.len() + 1;

#[derive(Clone, Copy, Default)]
struct Tally {
    total: f32,
    /// An average hides the one bad frame in sixty that the player sees.
    worst: f32,
    frames: u32,
}

impl Tally {
    fn add(&mut self, ms: f32) {
        self.total += ms;
        self.worst = self.worst.max(ms);
        self.frames += 1;
    }

    fn mean(&self) -> f32 {
        match self.frames {
            0 => 0.0,
            frames => self.total / frames as f32,
        }
    }
}

/// The spans of the frame just finished, for anything that wants them at the
/// frame's own resolution rather than in a report.
///
/// [`super::frames`] hands these to the page one frame at a time: a mean over a
/// second is the wrong shape for finding which set owns the one frame in sixty
/// that a player feels.
#[derive(Resource, Default, Clone, Copy)]
pub struct LastFrame {
    pub sets: [f32; SETS.len()],
    /// From bevy's clock, so the renderer's share is the remainder.
    pub frame: f32,
}

#[derive(Resource)]
struct Spent {
    /// `None` until taken, which matters on the first frame and after a report.
    marks: [Option<Instant>; MARKS],
    sets: [Tally; SETS.len()],
    /// From bevy's clock, not the marks, so the unmeasured remainder shows.
    frame: Tally,
    left: Timer,
    /// `None` when nothing asked for a report and the marks are being taken
    /// only so [`super::frames`] can have them.
    reporting: bool,
}

impl Spent {
    fn new(every: Option<f32>) -> Self {
        Spent {
            marks: [None; MARKS],
            sets: [Tally::default(); SETS.len()],
            frame: Tally::default(),
            left: Timer::from_seconds(every.unwrap_or(1.0), TimerMode::Repeating),
            reporting: every.is_some(),
        }
    }

    /// Keeps the marks: they belong to the frame still in progress.
    fn clear(&mut self) {
        self.sets = [Tally::default(); SETS.len()];
        self.frame = Tally::default();
    }
}

pub struct SpendPlugin;

impl Plugin for SpendPlugin {
    fn build(&self, app: &mut App) {
        let every = every();
        // The marks are also what `frames` reports per frame, so they are taken
        // for either caller -- the log line is the part `RAREICON_CLOCK` and
        // `?clock=` decide on.
        if every.is_none() && !super::frames::wanted() {
            return;
        }
        app.insert_resource(Spent::new(every))
            .init_resource::<LastFrame>();

        // One mark pinned between each pair of named sets: a bare
        // `before(Movement)` may be scheduled before `Input` too and swallow it.
        for mark in 0..SETS.len() {
            let stamp = move |mut spent: ResMut<Spent>| {
                spent.marks[mark] = Some(Instant::now());
            };
            match mark {
                0 => app.add_systems(Update, stamp.before(SETS[0].0.clone())),
                between => app.add_systems(
                    Update,
                    stamp
                        .after(SETS[between - 1].0.clone())
                        .before(SETS[between].0.clone()),
                ),
            };
        }

        // The last mark is taken inside `tally`: there is no named set after
        // `Streaming` to order a separate mark system against.
        app.add_systems(Update, tally.after(SETS[SETS.len() - 1].0.clone()));
    }
}

fn tally(time: Res<Time>, mut spent: ResMut<Spent>, mut last: ResMut<LastFrame>) {
    spent.marks[MARKS - 1] = Some(Instant::now());

    // Every mark or none: a skipped system (state change, `run_if`) makes
    // the spans nonsense, and one bad frame poisons the worst column.
    let marks: Option<Vec<Instant>> = spent.marks.iter().copied().collect();
    spent.marks = [None; MARKS];
    if let Some(marks) = marks {
        for set in 0..SETS.len() {
            let span = marks[set + 1].duration_since(marks[set]).as_secs_f32() * 1000.0;
            spent.sets[set].add(span);
            last.sets[set] = span;
        }
        spent.frame.add(time.delta_secs() * 1000.0);
        last.frame = time.delta_secs() * 1000.0;
    }

    if !spent.reporting {
        return;
    }

    if !spent.left.tick(time.delta()).is_finished() {
        return;
    }
    if spent.frame.frames == 0 {
        return;
    }
    report(&spent);
    spent.clear();
}

/// One log line holding the whole table, so it can't be interleaved.
fn report(spent: &Spent) {
    let mut said = format!(
        "where the frame went, over {} frames -- mean, worst, in ms\n",
        spent.frame.frames
    );
    let counted: f32 = spent.sets.iter().map(|tally| tally.mean()).sum();
    for (set, (_, name)) in spent.sets.iter().zip(SETS.iter()) {
        let share = match counted {
            0.0 => 0.0,
            counted => set.mean() / counted * 100.0,
        };
        said.push_str(&format!(
            "  {name:<10} {:>7.3}  {:>7.3}   {share:>4.0}% of Update\n",
            set.mean(),
            set.worst
        ));
    }
    said.push_str(&format!(
        "  {:<10} {counted:>7.3}\n  {:<10} {:>7.3}  {:>7.3}   the rest is the renderer",
        "Update",
        "frame",
        spent.frame.mean(),
        spent.frame.worst
    ));
    info!("{said}");
}
