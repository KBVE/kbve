//! How long each tick of the run loop takes, held for whatever sends reports.
//!
//! Players have seen snapping that was the server's tick stalling, and the pod
//! is never throttled: the only place an overrun shows is here.

use std::time::Duration;

use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
// std's panics in a browser, which hosts a world too.
use bevy::platform::time::Instant;
use bevy::prelude::*;

/// Ticks this many budgets long are worth a line in the log on their own.
const LOUD: u32 = 4;
const QUIET_FOR: Duration = Duration::from_secs(10);

/// `<5ms`, `<10ms`, `<budget`, `<2×budget`, and the rest.
pub const BUCKETS: usize = 5;

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct TickBegins;

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct TickEnds;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub ticks: u32,
    pub over: u32,
    pub worst: Duration,
    pub buckets: [u32; BUCKETS],
}

#[derive(Resource)]
pub struct Ticks {
    budget: Duration,
    edges: [Duration; BUCKETS - 1],
    began: Option<Instant>,
    warned: Option<Instant>,
    tally: Tally,
}

impl Ticks {
    pub fn new(budget: Duration) -> Self {
        Self {
            budget,
            edges: [
                Duration::from_millis(5),
                Duration::from_millis(10),
                budget,
                budget * 2,
            ],
            began: None,
            warned: None,
            tally: Tally::default(),
        }
    }

    pub fn budget(&self) -> Duration {
        self.budget
    }

    pub fn note(&mut self, took: Duration) {
        let tally = &mut self.tally;
        tally.ticks = tally.ticks.saturating_add(1);
        if took > self.budget {
            tally.over = tally.over.saturating_add(1);
        }
        tally.worst = tally.worst.max(took);
        let bucket = self
            .edges
            .iter()
            .position(|edge| took < *edge)
            .unwrap_or(BUCKETS - 1);
        tally.buckets[bucket] = tally.buckets[bucket].saturating_add(1);
    }

    /// Whether a tick this long, ending `now`, is to be logged: past
    /// [`LOUD`] budgets, and not within [`QUIET_FOR`] of the last one logged.
    fn loud(&mut self, took: Duration, now: Instant) -> bool {
        if took <= self.budget * LOUD {
            return false;
        }
        if self
            .warned
            .is_some_and(|at| now.duration_since(at) < QUIET_FOR)
        {
            return false;
        }
        self.warned = Some(now);
        true
    }

    /// Everything counted since the last take.
    pub fn take(&mut self) -> Tally {
        std::mem::take(&mut self.tally)
    }
}

fn begin(mut ticks: ResMut<Ticks>) {
    ticks.began = Some(Instant::now());
}

fn end(mut ticks: ResMut<Ticks>) {
    let Some(began) = ticks.began.take() else {
        return;
    };
    let now = Instant::now();
    let took = now.duration_since(began);
    ticks.note(took);
    if ticks.loud(took, now) {
        warn!(
            "a tick took {:.1}ms, {:.1}x its budget",
            took.as_secs_f64() * 1000.0,
            took.as_secs_f64() / ticks.budget.as_secs_f64()
        );
    }
}

/// Times the whole of `Main`, from before `First` to after `Last`: a tick of
/// the deployed server, the bench, or a client's hosted server thread. And
/// runs every schedule on one thread: see [`on_one_thread`].
pub struct TickPlugin {
    pub budget: Duration,
}

impl Plugin for TickPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Ticks::new(self.budget))
            .add_systems(TickBegins, begin)
            .add_systems(TickEnds, end);
        let mut order = app
            .world_mut()
            .resource_mut::<bevy::app::MainScheduleOrder>();
        order.insert_before(First, TickBegins);
        order.insert_after(Last, TickEnds);
    }

    fn cleanup(&self, app: &mut App) {
        on_one_thread(app);
    }
}

/// Every schedule run on one thread. Most of a tick's ~150 systems take
/// under 2 µs, less than the multi-threaded executor's hand-off: the bench's
/// tick p50 fell 0.12-0.38 ms this way. A system's own `par_iter` still fans out.
pub fn on_one_thread(app: &mut App) {
    let mut schedules = app.world_mut().resource_mut::<Schedules>();
    for (_, schedule) in schedules.iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: Duration = Duration::from_micros(33_333);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn each_tick_lands_in_one_bucket() {
        let mut ticks = Ticks::new(BUDGET);
        for took in [
            ms(1),
            ms(7),
            ms(20),
            ms(34),
            ms(50),
            ms(66),
            ms(67),
            ms(200),
        ] {
            ticks.note(took);
        }
        let tally = ticks.take();
        assert_eq!(tally.ticks, 8);
        assert_eq!(tally.over, 5);
        assert_eq!(tally.worst, ms(200));
        assert_eq!(tally.buckets, [1, 1, 1, 3, 2]);
    }

    #[test]
    fn a_take_starts_the_count_again() {
        let mut ticks = Ticks::new(BUDGET);
        ticks.note(ms(90));
        ticks.take();
        assert_eq!(ticks.take(), Tally::default());
    }

    #[test]
    fn a_long_tick_is_logged_once_in_ten_seconds() {
        let mut ticks = Ticks::new(BUDGET);
        let now = Instant::now();
        assert!(!ticks.loud(ms(133), now));
        assert!(ticks.loud(ms(140), now));
        assert!(!ticks.loud(ms(140), now + Duration::from_secs(9)));
        assert!(ticks.loud(ms(140), now + Duration::from_secs(10)));
    }

    #[test]
    fn the_whole_frame_is_timed() {
        let mut app = App::new();
        app.add_plugins(TickPlugin { budget: BUDGET })
            .add_systems(Update, || std::thread::sleep(ms(2)));
        app.update();
        app.update();
        let tally = app.world_mut().resource_mut::<Ticks>().take();
        assert_eq!(tally.ticks, 2);
        assert!(tally.worst >= ms(2));
    }
}
