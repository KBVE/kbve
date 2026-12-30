//! What each system costs a fixed tick, read off the span bevy opens round
//! every system when its `trace` feature is on.
//!
//! [`layer`] goes into `LogPlugin::custom_layer`. A system's span is made once,
//! when the system is, and its name is kept then; after that entering and
//! leaving it is a clock read and an atomic add, so a warm tick allocates
//! nothing. [`SpanClockPlugin`] reads the counts at the end of every fixed tick
//! into [`TickSpans`] and [`FixedTick`], and every frame into [`FrameSpans`].
//!
//! Everything run between a tick's first and last schedule is counted, on
//! whatever thread: a renderer running its own world alongside, as a
//! pipelined client's does, is counted with it.
//!
//! A binary that installs [`Counting`] as its global allocator has every
//! system's allocations counted the same way, into the `allocs` beside each
//! time.

use bevy::platform::time::Instant;
use std::alloc::{GlobalAlloc, Layout, System as Heap};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bevy::app::{App, First, FixedFirst, FixedLast, Plugin};
use bevy::log::BoxedLayer;
use bevy::prelude::*;
use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

/// The most systems told apart; past it a system goes uncounted rather than
/// a table grow under the clock.
pub const MOST_SYSTEMS: usize = 4096;

/// How many of a tick's dearest systems [`FixedTick`] names.
pub const TOP: usize = 5;

/// The counts every system's spans add to, shared by the layer and the plugin.
#[derive(Clone)]
pub struct SpanClock(Arc<Counts>);

struct Counts {
    names: Mutex<Vec<&'static str>>,
    spent: Box<[AtomicU64]>,
    allocs: Box<[AtomicU64]>,
    bytes: Box<[AtomicU64]>,
}

fn zeroed() -> Box<[AtomicU64]> {
    (0..MOST_SYSTEMS).map(|_| AtomicU64::new(0)).collect()
}

impl Default for SpanClock {
    fn default() -> Self {
        SpanClock(Arc::new(Counts {
            names: Mutex::new(Vec::new()),
            spent: zeroed(),
            allocs: zeroed(),
            bytes: zeroed(),
        }))
    }
}

/// What a system did while it ran: nanoseconds, allocations, bytes allocated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    pub nanos: u64,
    pub allocs: u64,
    pub bytes: u64,
}

thread_local! {
    /// This thread's allocations and their bytes, ever. Const and with no
    /// destructor, so the allocator may read it from any thread at any time.
    static MADE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn made() -> (u64, u64) {
    MADE.try_with(Cell::get).unwrap_or((0, 0))
}

/// This thread's allocations and their bytes so far, under [`Counting`]: the
/// difference across a call is what it allocated. Noughts without it.
pub fn allocated() -> (u64, u64) {
    made()
}

fn note(bytes: usize) {
    let _ = MADE.try_with(|made| {
        let (count, total) = made.get();
        made.set((count + 1, total + bytes as u64));
    });
}

/// The system allocator, counting each thread's allocations for the clock.
/// `#[global_allocator] static HEAP: Counting = Counting;`
pub struct Counting;

// SAFETY: every call is passed to the system allocator unchanged; counting
// touches only a const thread-local `Cell`, which never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { Heap.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { Heap.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        unsafe { Heap.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { Heap.dealloc(ptr, layout) }
    }
}

impl SpanClock {
    fn intern(&self, name: String) -> Option<u32> {
        let mut names = self.0.names.lock().ok()?;
        if let Some(at) = names.iter().position(|was| *was == name) {
            return Some(at as u32);
        }
        if names.len() >= MOST_SYSTEMS {
            return None;
        }
        names.push(Box::leak(name.into_boxed_str()));
        Some((names.len() - 1) as u32)
    }

    fn add(&self, system: u32, spent: Spent) {
        let at = system as usize;
        for (counts, by) in [
            (&self.0.spent, spent.nanos),
            (&self.0.allocs, spent.allocs),
            (&self.0.bytes, spent.bytes),
        ] {
            if let Some(count) = counts.get(at)
                && by > 0
            {
                count.fetch_add(by, Ordering::Relaxed);
            }
        }
    }

    /// A system's name, as bevy gave it.
    pub fn name(&self, system: u32) -> &'static str {
        self.0
            .names
            .lock()
            .ok()
            .and_then(|names| names.get(system as usize).copied())
            .unwrap_or("?")
    }

    /// Every system that spent anything since the last take, and what; each
    /// count back to nought. Into `out`, cleared first.
    pub fn take(&self, out: &mut Vec<(u32, Spent)>) {
        out.clear();
        let known = self.0.names.lock().map_or(0, |names| names.len());
        for system in 0..known {
            let take = |counts: &[AtomicU64]| counts[system].swap(0, Ordering::Relaxed);
            let spent = Spent {
                nanos: take(&self.0.spent),
                allocs: take(&self.0.allocs),
                bytes: take(&self.0.bytes),
            };
            if spent != Spent::default() {
                out.push((system as u32, spent));
            }
        }
    }
}

/// The system a span is, kept on the span when it is made.
struct System(u32);

#[derive(Default)]
struct NameOf(Option<String>);

impl Visit for NameOf {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "name" {
            self.0 = Some(value.to_string());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "name" && self.0.is_none() {
            self.0 = Some(format!("{value:?}"));
        }
    }
}

type Opened = (u32, Instant, (u64, u64));

thread_local! {
    /// The systems this thread is inside, since when, and its allocations then.
    static OPEN: RefCell<Vec<Opened>> = RefCell::new(Vec::with_capacity(16));
}

struct SpanLayer(SpanClock);

impl<S> Layer<S> for SpanLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if attrs.metadata().name() != "system" {
            return;
        }
        let mut name = NameOf::default();
        attrs.record(&mut name);
        let Some(system) = name.0.and_then(|name| self.0.intern(name)) else {
            return;
        };
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(System(system));
        }
    }

    fn on_enter(&self, id: &Id, ctx: Context<'_, S>) {
        let Some(system) = ctx
            .span(id)
            .and_then(|span| span.extensions().get::<System>().map(|system| system.0))
        else {
            return;
        };
        OPEN.with(|open| open.borrow_mut().push((system, Instant::now(), made())));
    }

    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        let Some(system) = ctx
            .span(id)
            .and_then(|span| span.extensions().get::<System>().map(|system| system.0))
        else {
            return;
        };
        let opened = OPEN.with(|open| {
            let mut open = open.borrow_mut();
            let at = open.iter().rposition(|(was, ..)| *was == system)?;
            let (_, at, then) = open.remove(at);
            Some((at, then))
        });
        if let Some((opened, (allocs, bytes))) = opened {
            let (now_allocs, now_bytes) = made();
            self.0.add(
                system,
                Spent {
                    nanos: opened.elapsed().as_nanos() as u64,
                    allocs: now_allocs.saturating_sub(allocs),
                    bytes: now_bytes.saturating_sub(bytes),
                },
            );
        }
    }
}

/// The layer that times every system span into `clock`, for
/// `LogPlugin::custom_layer`.
pub fn layer(clock: SpanClock) -> BoxedLayer {
    Box::new(SpanLayer(clock))
}

/// The clock a `LogPlugin::custom_layer` hook hands its layer, put on the app
/// so [`SpanClockPlugin`] reads the same counts: `custom_layer: span_clock`.
pub fn span_clock(app: &mut App) -> Option<BoxedLayer> {
    let clock = SpanClock::default();
    app.insert_resource(Clocked(clock.clone()));
    Some(layer(clock))
}

#[derive(Resource)]
struct Clocked(SpanClock);

/// The last fixed tick, system by system, in milliseconds, dearest first.
#[derive(Resource, Default, Debug, Clone)]
pub struct TickSpans {
    /// The whole tick, first schedule to last.
    pub ms: f32,
    pub systems: Vec<(&'static str, f32)>,
    /// Allocations and bytes, every system that made any, most first; empty
    /// unless the binary allocates through [`Counting`].
    pub allocs: Vec<(&'static str, u64, u64)>,
    /// Fixed ticks run in the frame this one was: two or three is a frame
    /// catching up, a hitch of its own.
    pub ticks_this_frame: u32,
}

/// The last fixed tick in short, for a hitch record: what it cost, how many
/// ran this frame, and its dearest systems.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct FixedTick {
    pub ms: f32,
    pub ticks_this_frame: u32,
    pub top: [(&'static str, f32); TOP],
}

/// The last whole frame, system by system, in milliseconds, dearest first:
/// every schedule from one `First` to the next, the fixed ticks and a renderer
/// sharing the thread included.
#[derive(Resource, Default, Debug, Clone)]
pub struct FrameSpans {
    /// `First` to `First`, so it holds whatever the frame waited on too.
    pub ms: f32,
    /// Every system span summed. On a single-threaded schedule, as wasm's is,
    /// it splits work from waiting against `ms`; on many threads it overcounts.
    pub busy: f32,
    pub systems: Vec<(&'static str, f32)>,
    /// As [`TickSpans::allocs`].
    pub allocs: Vec<(&'static str, u64, u64)>,
    pub ticks: u32,
}

#[derive(Resource)]
struct Window {
    opened: Option<Instant>,
    ticks_this_frame: u32,
    taken: Vec<(u32, Spent)>,
    frame_opened: Option<Instant>,
    frame: Box<[Spent]>,
}

impl Default for Window {
    fn default() -> Self {
        Window {
            opened: None,
            ticks_this_frame: 0,
            taken: Vec::new(),
            frame_opened: None,
            frame: vec![Spent::default(); MOST_SYSTEMS].into_boxed_slice(),
        }
    }
}

impl Window {
    fn fold_taken(&mut self) {
        for (system, taken) in &self.taken {
            if let Some(spent) = self.frame.get_mut(*system as usize) {
                spent.nanos += taken.nanos;
                spent.allocs += taken.allocs;
                spent.bytes += taken.bytes;
            }
        }
    }
}

/// Fills [`TickSpans`] and [`FixedTick`] every fixed tick. Needs
/// [`span_clock`] as the `LogPlugin`'s `custom_layer`, and bevy's `trace`
/// feature; without either it reports ticks with no systems in them.
pub struct SpanClockPlugin;

impl Plugin for SpanClockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Window>()
            .init_resource::<TickSpans>()
            .init_resource::<FixedTick>()
            .init_resource::<FrameSpans>()
            .add_systems(First, new_frame)
            .add_systems(FixedFirst, open)
            .add_systems(FixedLast, close);
    }
}

fn new_frame(
    mut window: ResMut<Window>,
    clock: Option<Res<Clocked>>,
    mut spans: ResMut<FrameSpans>,
) {
    let window = &mut *window;
    if let Some(clock) = &clock {
        clock.0.take(&mut window.taken);
        window.fold_taken();
    }
    let now = Instant::now();
    spans.ms = window
        .frame_opened
        .replace(now)
        .map_or(0.0, |opened| (now - opened).as_secs_f32() * 1000.0);
    spans.ticks = window.ticks_this_frame;
    spans.systems.clear();
    spans.allocs.clear();
    let mut busy = 0;
    for (system, spent) in window.frame.iter_mut().enumerate() {
        if *spent == Spent::default() {
            continue;
        }
        busy += spent.nanos;
        if let Some(clock) = &clock {
            let name = clock.0.name(system as u32);
            if spent.nanos > 0 {
                spans.systems.push((name, spent.nanos as f32 / 1.0e6));
            }
            if spent.allocs > 0 {
                spans.allocs.push((name, spent.allocs, spent.bytes));
            }
        }
        *spent = Spent::default();
    }
    spans.busy = busy as f32 / 1.0e6;
    spans.systems.sort_by(|a, b| b.1.total_cmp(&a.1));
    spans.allocs.sort_by_key(|alloc| std::cmp::Reverse(alloc.1));
    window.ticks_this_frame = 0;
}

fn open(mut window: ResMut<Window>, clock: Option<Res<Clocked>>) {
    // What ran between two ticks is not either tick's, but it is the frame's.
    if let Some(clock) = clock {
        clock.0.take(&mut window.taken);
        window.fold_taken();
    }
    window.opened = Some(Instant::now());
    window.ticks_this_frame += 1;
}

fn close(
    mut window: ResMut<Window>,
    clock: Option<Res<Clocked>>,
    mut spans: ResMut<TickSpans>,
    mut tick: ResMut<FixedTick>,
) {
    let ms = window
        .opened
        .take()
        .map_or(0.0, |opened| opened.elapsed().as_secs_f32() * 1000.0);
    let window = &mut *window;
    spans.systems.clear();
    spans.allocs.clear();
    if let Some(clock) = clock {
        clock.0.take(&mut window.taken);
        window.fold_taken();
        for (system, spent) in &window.taken {
            let name = clock.0.name(*system);
            if spent.nanos > 0 {
                spans.systems.push((name, spent.nanos as f32 / 1.0e6));
            }
            if spent.allocs > 0 {
                spans.allocs.push((name, spent.allocs, spent.bytes));
            }
        }
    }
    spans.systems.sort_by(|a, b| b.1.total_cmp(&a.1));
    spans.allocs.sort_by_key(|alloc| std::cmp::Reverse(alloc.1));
    spans.ms = ms;
    spans.ticks_this_frame = window.ticks_this_frame;
    let mut top = [("", 0.0); TOP];
    for (slot, system) in top.iter_mut().zip(&spans.systems) {
        *slot = *system;
    }
    *tick = FixedTick {
        ms,
        ticks_this_frame: window.ticks_this_frame,
        top,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nanos(nanos: u64) -> Spent {
        Spent {
            nanos,
            ..Spent::default()
        }
    }

    #[test]
    fn a_count_is_taken_once_and_named() {
        let clock = SpanClock::default();
        let walk = clock.intern("walk".into()).unwrap();
        assert_eq!(clock.intern("walk".into()), Some(walk), "named twice");
        clock.add(walk, nanos(1_500));
        clock.add(walk, nanos(500));
        let mut taken = Vec::new();
        clock.take(&mut taken);
        assert_eq!(taken, vec![(walk, nanos(2_000))]);
        assert_eq!(clock.name(walk), "walk");
        clock.take(&mut taken);
        assert!(taken.is_empty(), "taken twice");
    }

    #[test]
    fn a_system_span_is_timed_through_the_layer() {
        use tracing_subscriber::layer::SubscriberExt;

        let clock = SpanClock::default();
        let subscriber = tracing_subscriber::registry().with(SpanLayer(clock.clone()));
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("system", name = "a::slow_system");
            let _in = span.enter();
            std::thread::sleep(std::time::Duration::from_millis(2));
        });
        let mut taken = Vec::new();
        clock.take(&mut taken);
        assert_eq!(taken.len(), 1);
        assert_eq!(clock.name(taken[0].0), "a::slow_system");
        assert!(taken[0].1.nanos >= 2_000_000, "{:?}", taken[0].1);
    }

    #[global_allocator]
    static HEAP: Counting = Counting;

    #[test]
    fn a_system_span_counts_what_it_allocates() {
        use tracing_subscriber::layer::SubscriberExt;

        let clock = SpanClock::default();
        let subscriber = tracing_subscriber::registry().with(SpanLayer(clock.clone()));
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("system", name = "a::allocating_system");
            let _in = span.enter();
            let made: Vec<Box<u64>> = (0..10).map(Box::new).collect();
            std::hint::black_box(made);
        });
        let mut taken = Vec::new();
        clock.take(&mut taken);
        assert_eq!(taken.len(), 1);
        assert!(taken[0].1.allocs >= 11, "{:?}", taken[0].1);
        assert!(taken[0].1.bytes >= 10 * 8, "{:?}", taken[0].1);
    }

    #[test]
    fn a_frame_keeps_what_its_ticks_took() {
        use bevy::ecs::system::RunSystemOnce;

        let clock = SpanClock::default();
        let mut app = App::new();
        app.insert_resource(Clocked(clock.clone()))
            .add_plugins(SpanClockPlugin);
        let before = clock.intern("before".into()).unwrap();
        let ticked = clock.intern("ticked".into()).unwrap();
        let after = clock.intern("after".into()).unwrap();
        let world = app.world_mut();
        world.run_system_once(new_frame).unwrap();

        clock.add(before, nanos(1_000_000));
        world.run_system_once(open).unwrap();
        clock.add(ticked, nanos(2_000_000));
        world.run_system_once(close).unwrap();
        clock.add(after, nanos(3_000_000));
        world.run_system_once(new_frame).unwrap();

        assert_eq!(world.resource::<TickSpans>().systems, vec![("ticked", 2.0)]);
        let frame = world.resource::<FrameSpans>();
        assert_eq!(
            frame.systems,
            vec![("after", 3.0), ("ticked", 2.0), ("before", 1.0)]
        );
        assert_eq!(frame.busy, 6.0);
        assert_eq!(frame.ticks, 1);
    }
}
