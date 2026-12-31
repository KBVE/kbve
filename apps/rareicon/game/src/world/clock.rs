//! The world's clock, as the game holds it: [`TimeOfDay`] and [`Calendar`]
//! are views written from here once a frame. Online, `net::hours` fills
//! [`ServerHour`] and this takes it.

use bevy::prelude::*;
use rareicon_world::clock::WorldTime;

use crate::GameSet;
use crate::world::calendar::Calendar;
use crate::world::daylight::TimeOfDay;

/// Seconds since the world's epoch.
///
/// The one number a tree's age is counted from, which is why it is a world
/// figure and not a client one: two clients on different days would draw
/// different trees and disagree about what felling one costs.
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct Clock(pub WorldTime);

/// The server's hour at this frame's tick, as far past it as the frame is.
/// `None` offline, where nobody else has a clock.
#[derive(Resource, Debug, Default)]
pub struct ServerHour(pub Option<WorldTime>);

/// The fixed seconds -- the last tick's, and as far past it as the frame is --
/// at which [`Clock`] last moved: how a tick run between two frames works out
/// its own hour from the frame's.
#[derive(Resource, Default)]
pub struct ClockSetAt(pub f64);

/// The hour of this frame's tick, never held: the server's online, the
/// clock's offline. What the walk rule's `Now` is worked out from. [`Clock`]
/// waits for a server hour that came in behind it, which the sky and the
/// trees want; the lift's timetable read off a held clock stood still while
/// the server's ran on, and a boarding near a departure was predicted wrong
/// by a whole car's height.
#[derive(Resource, Debug, Default)]
pub struct TickHour(pub WorldTime);

/// Further behind than this and the clock is set back to the server's rather
/// than held: ticks resynced backward a few, it waits for them; a clock that
/// is simply wrong does not wait for minutes.
const HELD_AT_MOST: f64 = 1.0;

pub struct ClockPlugin;

impl Plugin for ClockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Clock>()
            .init_resource::<ServerHour>()
            .init_resource::<ClockSetAt>()
            .init_resource::<TickHour>()
            .add_systems(
                Update,
                // First in the frame, so everything after it reads one time:
                // ticked after the camera had followed, a ship and the body on
                // its deck moved by the last frame's length while the view eased
                // by this one's, and the ship shook in the view as unevenly as
                // the frames came.
                tick.before(GameSet::Input),
            );
    }
}

/// Moves the clock on, and writes the two views off it.
///
/// Online it is the server's hour of this frame's tick: a hitch, a late
/// message or a resync is the tick's business, and both ends count ticks
/// alike. A frozen hour is a dev key and does not hold a server's clock.
pub(crate) fn tick(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    server: Res<ServerHour>,
    mut clock: ResMut<Clock>,
    mut set_at: ResMut<ClockSetAt>,
    mut ticked: ResMut<TickHour>,
    mut hour: ResMut<TimeOfDay>,
    mut calendar: ResMut<Calendar>,
) {
    set_at.0 = fixed.elapsed_secs_f64() + fixed.overstep().as_secs_f64();
    match server.0 {
        // Never back by a hair, which would take a tree back a day at
        // midnight: held instead, until the server's hour passes it.
        Some(theirs)
            if theirs.elapsed < clock.0.elapsed
                && clock.0.elapsed - theirs.elapsed < HELD_AT_MOST => {}
        Some(theirs) => clock.0 = theirs,
        None if !hour.frozen => clock.0.advance(time.delta_secs() as f64),
        None => {}
    }
    ticked.0 = server.0.unwrap_or(clock.0);
    hour.clock = clock.0.clock();
    calendar.day = clock.0.day();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .init_resource::<TimeOfDay>()
            .init_resource::<Calendar>()
            .add_plugins(ClockPlugin);
        // The first frame has no delta to give.
        app.update();
        app
    }

    fn elapsed(app: &App) -> f64 {
        app.world().resource::<Clock>().0.elapsed
    }

    #[test]
    fn offline_the_clock_runs_at_a_second_a_second() {
        let mut app = app();
        let was = elapsed(&app);
        for _ in 0..100 {
            app.update();
        }
        let ran = elapsed(&app) - was;
        assert!((ran - 10.0).abs() < 1e-4, "ran {ran}s in 10");
    }

    #[test]
    fn online_the_clock_is_the_servers_hour() {
        let mut app = app();
        let theirs = WorldTime {
            elapsed: elapsed(&app) + 30.0,
        };
        app.insert_resource(ServerHour(Some(theirs)));
        app.update();
        assert_eq!(elapsed(&app), theirs.elapsed);
    }

    /// A hair behind -- ticks resynced back -- it waits rather than going
    /// back; well behind, it is simply wrong and is set.
    #[test]
    fn online_the_clock_never_goes_back_by_a_hair() {
        let mut app = app();
        let was = elapsed(&app);
        app.insert_resource(ServerHour(Some(WorldTime { elapsed: was - 0.1 })));
        app.update();
        assert_eq!(elapsed(&app), was);
        app.insert_resource(ServerHour(Some(WorldTime {
            elapsed: was - 2.0 * HELD_AT_MOST,
        })));
        app.update();
        assert_eq!(elapsed(&app), was - 2.0 * HELD_AT_MOST);
    }

    /// While the clock waits for a server hour that came in behind it, the
    /// tick's own hour is the server's and runs on: the walk rule reads it,
    /// and the lift's timetable with it.
    #[test]
    fn a_held_clock_does_not_hold_the_tick() {
        let mut app = app();
        let was = elapsed(&app);
        for behind in [0.3, 0.2, 0.1] {
            app.insert_resource(ServerHour(Some(WorldTime {
                elapsed: was - behind,
            })));
            app.update();
            assert_eq!(elapsed(&app), was, "the clock waits");
            assert_eq!(app.world().resource::<TickHour>().0.elapsed, was - behind);
        }
    }

    #[test]
    fn online_a_frozen_hour_does_not_hold_the_clock() {
        let mut app = app();
        app.world_mut().resource_mut::<TimeOfDay>().frozen = true;
        let was = elapsed(&app);
        app.insert_resource(ServerHour(Some(WorldTime { elapsed: was + 0.1 })));
        app.update();
        assert!(elapsed(&app) > was, "the server's clock stood still");
    }
}
