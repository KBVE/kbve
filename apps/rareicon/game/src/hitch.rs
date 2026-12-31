//! Where the frames went, a line every [`ROLLUP`] seconds, for somebody who
//! is not at the keyboard; `ui::readout` is for while playing.
//!
//! ```text
//! hitch: 1794f 30.0s | mean 16.7 worst 74.3ms f3 | slow 4 (1 idle) | ents 1204
//! ```
//!
//! `f3` is how many chunks were being built at the worst frame, and `idle`
//! the slow frames with none; see `iso::GroundBuilding`. `ents` only ever
//! going up is a leak.

use bevy::prelude::*;

use crate::iso::GroundBuilding;
use crate::world::scatter::filled_since_last_asked;

#[cfg(any(feature = "clock", test))]
mod record;

/// How long a frame has to take to be counted slow, in seconds.
///
/// The frame budget of a 120 Hz panel. A frame that misses it is dropped, and
/// a dropped frame is a hitch whatever the cause.
pub const SLOW: f32 = 1.0 / 120.0;

/// A frame's length off vsync lands a hair either side of the refresh, so one
/// that made it can read just over the budget; one that missed reads double.
pub const MISSED: f32 = SLOW * 1.25;

/// How often a line is written, in seconds.
///
/// Long enough that a session is a handful of lines. A line per hitch would
/// be more precise and nobody would read it.
const ROLLUP: f32 = 30.0;

/// The window so far.
#[derive(Resource, Default)]
struct Window {
    frames: u32,
    seconds: f32,
    worst: f32,
    /// Chunks in flight at the instant of the worst frame.
    worst_forging: usize,
    slow: u32,
    /// Slow frames with nothing being generated. The number to chase.
    slow_idle: u32,
    /// Scenery chunks filled across the window, and on the worst frame --
    /// see `scatter::Spread`, the other streamer, which the ground forge
    /// cannot see and which reports `f0` while it works.
    filled: usize,
    worst_filled: usize,
    #[cfg(feature = "clock")]
    made: record::Burst,
}

/// Workers up and runnables pushed but not finished, or `-` with no pool to
/// ask.
fn pool_said(pool: Option<(usize, [usize; 3])>) -> String {
    match pool {
        Some((workers, [pushed, _, finished])) => {
            format!(" pool {workers}w {}q", pushed.saturating_sub(finished))
        }
        None => " pool -".to_string(),
    }
}

/// Workers up, and runnables pushed, popped and finished since the start.
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
fn pool() -> Option<(usize, [usize; 3])> {
    Some((bevy_tasker::worker_count(), bevy_tasker::counters().into()))
}

#[cfg(not(all(target_arch = "wasm32", target_feature = "atomics")))]
fn pool() -> Option<(usize, [usize; 3])> {
    None
}

pub struct HitchPlugin;

impl Plugin for HitchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Window>()
            .init_resource::<work::Began>()
            .add_systems(First, work::begin)
            // In `Last`, so the frame being measured is a whole one.
            .add_systems(Last, watch);
        work::render(app);
        #[cfg(feature = "clock")]
        named::plugin(app);
    }
}

/// Adds this frame to the window, and writes the window out when it is full.
fn watch(
    time: Res<Time<Real>>,
    forge: Res<GroundBuilding>,
    everything: Query<()>,
    began: Res<work::Began>,
    mut window: ResMut<Window>,
    #[cfg(feature = "clock")] mut blamed: ResMut<named::Blamed>,
) {
    // `Time<Virtual>`, the default clock, clamps its delta at 250 ms.
    work::MAIN.add(began.0.map_or(0.0, |began| began.elapsed().as_secs_f32()));
    let took = time.delta_secs();
    let forging = forge.in_flight();
    let filled = filled_since_last_asked();
    window.frames += 1;
    window.seconds += took;
    window.filled += filled;
    if took > window.worst {
        window.worst = took;
        window.worst_forging = forging;
        window.worst_filled = filled;
    }
    if took > MISSED {
        window.slow += 1;
        if forging == 0 {
            window.slow_idle += 1;
        }
    }
    if window.seconds < ROLLUP {
        return;
    }

    // Counted here rather than every frame: walking the world to say how big
    // it is, sixty times a second, is its own frame problem.
    // Built once and then both logged and kept, so the file and the console
    // cannot come to say different things about the same window.
    let mut line = format!(
        "hitch: {}f {:.1}s | mean {:.1} worst {:.1}ms f{} s{} | slow {} ({} idle) | spread {} | ents {} |{}",
        window.frames,
        window.seconds,
        window.seconds * 1000.0 / window.frames.max(1) as f32,
        window.worst * 1000.0,
        window.worst_forging,
        window.worst_filled,
        window.slow,
        window.slow_idle,
        window.filled,
        everything.iter().count(),
        pool_said(pool()),
    );
    #[cfg(feature = "clock")]
    line.push_str(&format!(" |{}", window.made.said()));
    line.push_str(&work::said());
    #[cfg(feature = "clock")]
    line.push_str(&blamed.ranked());
    info!("{line}");
    kept(&line);
    #[cfg(feature = "clock")]
    if let Some(line) = blamed.percentiles() {
        info!("{line}");
        kept(&line);
    }
    *window = Window::default();
}

/// Up while a loading screen of a mode's own, as War Sim's, hides the world:
/// what it hides is counted covered.
#[derive(Resource)]
pub struct Screened;

/// Where a session's lines are kept: off unless `RAREICON_HITCH_LOG` names a
/// file, and appended. Native only.
#[cfg(not(target_arch = "wasm32"))]
fn kept(line: &str) {
    let Ok(path) = std::env::var("RAREICON_HITCH_LOG") else {
        return;
    };
    kept_to(&path, line);
}

/// Apart from [`kept`] so a test need not touch `RAREICON_HITCH_LOG`, which
/// the threaded harness would race on.
#[cfg(not(target_arch = "wasm32"))]
fn kept_to(path: &str, line: &str) {
    use std::io::Write;

    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        // Said once and never again: a warning per rollup about a log nobody
        // can write is its own kind of noise.
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| warn!("hitch: cannot write {path}"));
        return;
    };
    // Best effort throughout. A frame-time log that can fail a frame is worse
    // than no frame-time log.
    let _ = writeln!(file, "{line}");
}

#[cfg(target_arch = "wasm32")]
fn kept(_line: &str) {}

/// Which systems a frame over budget spent itself on, from `bevy_span_clock`.
#[cfg(feature = "clock")]
mod named {
    use std::collections::HashMap;
    use std::fmt::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use bevy::prelude::*;
    use bevy::render::render_resource::PipelineCache;
    use bevy::render::{Render, RenderApp, RenderSystems};
    use bevy_span_clock::FrameSpans;

    use super::record::{Burst, Pool, Record, Spent, added, counted, hundredths};
    use super::{MISSED, SLOW, Window, kept, pool};

    /// How many of a frame's dearest systems its record names.
    const NAMED: usize = 8;

    /// How many of the window's most blamed systems its line names.
    const RANKED: usize = 6;

    /// Records kept on the page, about ten minutes of every frame missing at
    /// 60 Hz; past it the run's start goes first.
    #[cfg(target_arch = "wasm32")]
    const KEPT: u32 = 36_000;

    /// How many of the window's most allocating systems its line names.
    const ALLOCATING: usize = 20;

    /// Frames in play a window keeps for its percentiles; more go uncounted.
    const PLAYED: usize = 1 << 14;

    /// Pipelines the renderer has been asked for since the start.
    static PIPELINES: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn plugin(app: &mut App) {
        app.add_plugins(bevy_span_clock::SpanClockPlugin)
            .init_resource::<Blamed>()
            .init_resource::<Burst>()
            // After `First`, where the clock closes the frame before this one.
            .add_systems(PreUpdate, record)
            .add_systems(Last, (counted, added));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(
                Render,
                (|cache: Res<PipelineCache>| {
                    PIPELINES.store(cache.pipelines().count(), Ordering::Relaxed);
                })
                .in_set(RenderSystems::Cleanup),
            );
        }
    }

    /// Frames so far, and the pool's and the renderer's counts at the last.
    #[derive(Default)]
    struct Were {
        frames: u32,
        pool: [usize; 3],
        pipelines: usize,
    }

    /// Per system: frames over budget it was among the dearest of, and the
    /// time it spent in them; and what it allocated over the window's frames
    /// in play, with how many those were.
    #[derive(Resource, Default)]
    pub(super) struct Blamed {
        over: HashMap<&'static str, (u32, f32)>,
        allocated: HashMap<&'static str, (u64, u64)>,
        played: u64,
        /// `(ms, busy / ms)` of the window's frames in play.
        in_play: Vec<(f32, f32)>,
    }

    /// The p50, p95 and p99 of `frames` by `of`.
    fn ranks(frames: &mut [(f32, f32)], of: fn(&(f32, f32)) -> f32) -> [f32; 3] {
        frames.sort_unstable_by(|a, b| of(a).total_cmp(&of(b)));
        [0.5, 0.95, 0.99].map(|q| of(&frames[((frames.len() - 1) as f32 * q).round() as usize]))
    }

    impl Blamed {
        /// The window's frames in play by length and by busy over length; the
        /// window then forgotten.
        pub(super) fn percentiles(&mut self) -> Option<String> {
            if self.in_play.is_empty() {
                return None;
            }
            let [ms50, ms95, ms99] = ranks(&mut self.in_play, |f| f.0);
            let [busy50, busy95, busy99] = ranks(&mut self.in_play, |f| f.1);
            let line = format!(
                "frames: {} in play | ms p50 {ms50:.1} p95 {ms95:.1} p99 {ms99:.1} | busy/ms p50 {busy50:.2} p95 {busy95:.2} p99 {busy99:.2}",
                self.in_play.len()
            );
            self.in_play.clear();
            Some(line)
        }

        /// Most often blamed first, then the most allocating a frame; the
        /// window then forgotten.
        pub(super) fn ranked(&mut self) -> String {
            let mut blamed: Vec<_> = self.over.drain().collect();
            blamed.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.1.1.total_cmp(&a.1.1)));
            let mut line = String::new();
            for (name, (frames, ms)) in blamed.into_iter().take(RANKED) {
                let _ = write!(line, " | {name} x{frames} {ms:.1}ms");
            }
            let played = std::mem::take(&mut self.played).max(1);
            let mut allocated: Vec<_> = self.allocated.drain().collect();
            allocated.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
            for (name, (count, bytes)) in allocated.into_iter().take(ALLOCATING) {
                let _ = write!(
                    line,
                    " | alloc {name} {}/f {}B/f",
                    count / played,
                    bytes / played
                );
            }
            line
        }
    }

    /// A frame over budget is one that missed the refresh, or whose systems
    /// alone spent the budget even where vsync hid it.
    /// Marked `covered` while the loading cover is up: what it hides is
    /// paid where nobody sees it, and what is not is a hitch in play.
    fn record(
        frame: Res<FrameSpans>,
        time: Res<Time<Real>>,
        mut were: Local<Were>,
        mut burst: ResMut<Burst>,
        mut window: ResMut<Window>,
        mut blamed: ResMut<Blamed>,
        uncovered: Option<Res<crate::world::ready::Uncovered>>,
        screened: Option<Res<super::Screened>>,
    ) {
        were.frames += 1;
        // Here rather than in `Last`: the renderer runs after it.
        let pipelines = PIPELINES.load(Ordering::Relaxed);
        burst.pipelines = pipelines.saturating_sub(were.pipelines);
        were.pipelines = pipelines;
        window.made.add(*burst);
        let pool = pool().map(|(workers, now)| {
            Pool::since(workers, now, std::mem::replace(&mut were.pool, now))
        });

        let in_play = uncovered.is_some() && screened.is_none();
        if in_play {
            blamed.played += 1;
            for (name, count, bytes) in &frame.allocs {
                let seen = blamed.allocated.entry(name).or_default();
                seen.0 += count;
                seen.1 += bytes;
            }
            if blamed.in_play.is_empty() {
                blamed.in_play.reserve_exact(PLAYED);
            }
            if frame.ms > 0.0 && blamed.in_play.len() < PLAYED {
                blamed.in_play.push((frame.ms, frame.busy / frame.ms));
            }
        }
        if frame.ms <= MISSED * 1000.0 && frame.busy <= SLOW * 1000.0 {
            return;
        }
        let mut systems = Vec::with_capacity(NAMED);
        for (name, ms) in frame.systems.iter().take(NAMED) {
            systems.push(Spent {
                name,
                ms: hundredths(*ms),
            });
            let seen = blamed.over.entry(name).or_default();
            seen.0 += 1;
            seen.1 += ms;
        }
        let record = Record {
            frame: were.frames,
            at_s: hundredths(time.elapsed_secs()),
            covered: !in_play,
            ms: hundredths(frame.ms),
            busy: hundredths(frame.busy),
            ticks: frame.ticks,
            made: *burst,
            pool,
            systems,
        };
        let line = record.line();
        debug!("{line}");
        kept(&line);
        publish(&record);
    }

    /// Onto the page's `window.rareiconHitches` as JSON, for the save key
    /// (`play-hitches.ts`) and `web/e2e`. None is kept in the game's worker:
    /// nothing reads it there.
    #[cfg(target_arch = "wasm32")]
    fn publish(record: &Record) {
        let value = wasm_bindgen::JsValue::from_str(&record.json());
        crate::page::mirror("rareiconHitches", &value, true, KEPT);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn publish(_record: &Record) {}

    #[cfg(test)]
    mod tests {
        use super::*;

        fn slow_system() {
            std::thread::sleep(std::time::Duration::from_millis(3));
        }

        #[test]
        fn a_frame_names_the_system_it_spent_itself_on() {
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                bevy::log::LogPlugin {
                    custom_layer: bevy_span_clock::span_clock,
                    ..default()
                },
                bevy_span_clock::SpanClockPlugin,
            ))
            .add_systems(Update, slow_system);
            for _ in 0..3 {
                app.update();
            }
            let frame = app.world().resource::<FrameSpans>();
            let (name, ms) = frame.systems[0];
            assert!(name.ends_with("slow_system"), "{:?}", frame.systems);
            assert!(ms >= 3.0, "{ms}ms");
        }

        #[test]
        fn the_most_often_blamed_ranks_first() {
            let mut blamed = Blamed::default();
            blamed.over.insert("rare_and_dear", (1, 40.0));
            blamed.over.insert("every_frame", (9, 18.0));
            let line = blamed.ranked();
            assert!(
                line.find("every_frame") < line.find("rare_and_dear"),
                "{line}"
            );
            assert!(blamed.ranked().is_empty(), "the window was not forgotten");
        }

        #[test]
        fn the_most_allocating_ranks_first_by_the_frame() {
            let mut blamed = Blamed {
                played: 10,
                ..Blamed::default()
            };
            blamed.allocated.insert("now_and_then", (20, 2_000));
            blamed.allocated.insert("every_frame", (300, 9_000));
            let line = blamed.ranked();
            assert!(line.contains("alloc every_frame 30/f 900B/f"), "{line}");
            assert!(
                line.find("every_frame") < line.find("now_and_then"),
                "{line}"
            );
            assert!(blamed.ranked().is_empty(), "the window was not forgotten");
        }

        #[test]
        fn frames_in_play_rank_by_length_and_by_busy() {
            let mut blamed = Blamed {
                in_play: (1..=100).rev().map(|ms| (ms as f32, 0.5)).collect(),
                ..Blamed::default()
            };
            let line = blamed.percentiles().expect("frames were in play");
            assert_eq!(
                line,
                "frames: 100 in play | ms p50 51.0 p95 95.0 p99 99.0 | busy/ms p50 0.50 p95 0.50 p99 0.50"
            );
            assert!(
                blamed.percentiles().is_none(),
                "the window was not forgotten"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_leaves_lines_somebody_would_actually_read() {
        // The whole design constraint. At a line every thirty seconds, an
        // hour of play is a hundred and twenty lines; at a line per hitch
        // it is however many hitches there were, which is unbounded.
        assert!(ROLLUP >= 10.0, "it writes a line every {ROLLUP}s");
        let an_hour = 3600.0 / ROLLUP;
        assert!(an_hour <= 360.0, "an hour of play is {an_hour} lines");
    }

    /// The file and the console say the same thing, because they are the
    /// same string.
    #[test]
    fn what_is_kept_is_what_was_logged() {
        let source = include_str!("hitch.rs");
        assert!(
            source.contains("info!(\"{line}\")") && source.contains("kept(&line)"),
            "the line is formatted once and then both logged and kept; if that \
             changes, the file and the console can drift",
        );
    }

    /// Off unless asked for. A game that writes a file nobody requested is a
    /// game that writes a file nobody finds.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn nothing_is_written_unless_the_environment_names_a_file() {
        // SAFETY: the environment is process-global, and this is the only
        // test that touches this variable.
        unsafe { std::env::remove_var("RAREICON_HITCH_LOG") };
        // The assertion is that this does not panic and writes nowhere; there
        // is no file to look for, which is the point.
        kept("hitch: nothing should come of this");
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_named_file_collects_the_lines() {
        // Named for this test alone, and written through `kept_to` rather
        // than `kept`, so that nothing here reads or writes the environment.
        // The sibling test below removes `RAREICON_HITCH_LOG`, and these two
        // run on different threads of one process.
        let path = std::env::temp_dir().join(format!("hitch-{}-collects.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let name = path.to_str().expect("a temp path that is utf-8");

        kept_to(name, "hitch: one");
        kept_to(name, "hitch: two");

        let written = std::fs::read_to_string(&path).expect("the log was not written");
        // Appended, not truncated: a stutter that only shows up on the third
        // session has to still be there to read.
        assert_eq!(
            written.lines().collect::<Vec<_>>(),
            ["hitch: one", "hitch: two"]
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_window_says_what_the_pool_holds() {
        assert_eq!(pool_said(Some((0, [9, 5, 2]))), " pool 0w 7q");
        assert_eq!(pool_said(None), " pool -");
    }

    #[test]
    fn slow_is_any_frame_over_the_budget() {
        assert!(SLOW <= 1.0 / 120.0, "a dropped 120 Hz frame goes uncounted");
        assert!(
            SLOW > 1.0 / 240.0,
            "a frame inside the budget counts as slow"
        );
        assert!(
            MISSED > SLOW && MISSED < SLOW * 2.0,
            "a missed refresh reads two of them, a made one barely one"
        );
    }
}

/// What a frame cost the threads that make it, which a 60 Hz screen's frame
/// length cannot say: the main world's schedules, and the render world's less
/// its wait for a drawable.
mod work {
    use std::sync::atomic::{AtomicU32, Ordering};

    use bevy::platform::time::Instant;
    use bevy::prelude::*;

    use super::SLOW;

    /// One thread's frames in the window: microseconds in all, the most,
    /// how many, and how many over budget.
    pub(super) struct Spent {
        total: AtomicU32,
        most: AtomicU32,
        frames: AtomicU32,
        over: AtomicU32,
    }

    impl Spent {
        const fn new() -> Self {
            Spent {
                total: AtomicU32::new(0),
                most: AtomicU32::new(0),
                frames: AtomicU32::new(0),
                over: AtomicU32::new(0),
            }
        }

        pub(super) fn add(&self, seconds: f32) {
            let micros = (seconds * 1e6) as u32;
            self.total.fetch_add(micros, Ordering::Relaxed);
            self.most.fetch_max(micros, Ordering::Relaxed);
            self.frames.fetch_add(1, Ordering::Relaxed);
            if seconds > SLOW {
                self.over.fetch_add(1, Ordering::Relaxed);
            }
        }

        fn said(&self, name: &str) -> String {
            let total = self.total.swap(0, Ordering::Relaxed);
            let most = self.most.swap(0, Ordering::Relaxed);
            let frames = self.frames.swap(0, Ordering::Relaxed).max(1);
            let over = self.over.swap(0, Ordering::Relaxed);
            format!(
                " {name} {:.1} most {:.1} over {over}",
                total as f32 / 1000.0 / frames as f32,
                most as f32 / 1000.0
            )
        }
    }

    pub(super) static MAIN: Spent = Spent::new();
    static RENDER: Spent = Spent::new();

    /// The window's work, for its line.
    pub(super) fn said() -> String {
        format!(" | work{} |{}", MAIN.said("main"), RENDER.said("render"))
    }

    /// When this frame's main world began.
    #[derive(Resource, Default)]
    pub(super) struct Began(pub(super) Option<Instant>);

    pub(super) fn begin(mut began: ResMut<Began>) {
        began.0 = Some(Instant::now());
    }

    /// The render world's frame, and how long of it was the wait for a
    /// drawable, which is the screen's time and not the work's.
    #[derive(Resource, Default)]
    struct Rendering {
        began: Option<Instant>,
        asked: Option<Instant>,
        waited: f32,
    }

    pub(super) fn render(app: &mut App) {
        use bevy::render::view::window::prepare_windows;
        use bevy::render::{Render, RenderApp, RenderSystems};

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.init_resource::<Rendering>().add_systems(
            Render,
            (
                (|mut at: ResMut<Rendering>| {
                    at.began = Some(Instant::now());
                    at.waited = 0.0;
                })
                .in_set(RenderSystems::ExtractCommands),
                (|mut at: ResMut<Rendering>| at.asked = Some(Instant::now()))
                    .in_set(RenderSystems::PrepareViews)
                    .before(prepare_windows),
                (|mut at: ResMut<Rendering>| {
                    at.waited = at.asked.map_or(0.0, |asked| asked.elapsed().as_secs_f32());
                })
                .in_set(RenderSystems::PrepareViews)
                .after(prepare_windows),
                (|at: Res<Rendering>| {
                    if let Some(began) = at.began {
                        RENDER.add((began.elapsed().as_secs_f32() - at.waited).max(0.0));
                    }
                })
                .in_set(RenderSystems::PostCleanup),
            ),
        );
    }
}
