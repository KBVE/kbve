//! The world's clock, and the only one there is.
//!
//! `rareicon_world::clock` explains why time is a number both ends hold rather
//! than a thing each end keeps: generation is a pure function of a coordinate,
//! and anything that grows is a function of a coordinate *and* a day. A client
//! that counted its own days would disagree with the server about how big a
//! tree is, and since age is what a felling costs, about the rules.
//!
//! Until this existed nothing anywhere read that clock. The client ran a
//! `world::daylight::TimeOfDay` of its own from the moment its window opened,
//! so a player who joined an hour-old server got their own morning.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{HOUR_SENT, HeldHour, Hour, Now, Sky};
use rareicon_world::WorldTime;

/// Seconds since the world's epoch, as the server has it.
///
/// A newtype only because `WorldTime` lives in a crate that knows nothing
/// about bevy; every question is asked of the clock inside.
#[derive(Resource, Default, Debug)]
pub struct Hours(pub WorldTime);

pub struct HourPlugin;

impl Plugin for HourPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hours>()
            .init_resource::<Sky>()
            .init_resource::<Now>()
            .add_systems(FixedFirst, advance.after(TimelineSystems::IncrementLocal))
            .add_systems(FixedUpdate, (catch_up, keep_up).chain());
    }
}

/// On the fixed schedule rather than `Update`, so the clock moves with the
/// tick everything else is decided on.
///
/// First in the tick, as the client's own hour is: in `FixedUpdate` with the
/// walk rule and nothing ordering the two, the walk read this tick's hour on
/// some ticks and the last one's on others, and a ship carried a body aboard
/// by none of a tick's way or by two.
pub(crate) fn advance(
    time: Res<Time<Fixed>>,
    held: Option<Res<HeldHour>>,
    mut hours: ResMut<Hours>,
    mut now: ResMut<Now>,
) {
    match held {
        Some(held) => hours.0 = held.0,
        None => hours.0.advance(time.delta_secs_f64()),
    }
    // What the walk rule reads the lifts' timetable off.
    now.0 = hours.0;
}

/// A client that has been told the time at least once.
#[derive(Component)]
struct Told;

/// The hour as sent: the clock and the tick it is the end of.
fn hour(hours: &Hours, timeline: Option<&LocalTimeline>, held: bool, sky: Sky) -> Hour {
    Hour {
        sky: sky.0,
        world: hours.0,
        tick: timeline.map_or(0, |timeline| timeline.tick().0),
        held,
    }
}

/// The hour, before the first tick a new client draws anything on.
fn catch_up(
    mut commands: Commands,
    hours: Res<Hours>,
    timeline: Option<Res<LocalTimeline>>,
    held: Option<Res<HeldHour>>,
    sky: Option<Res<Sky>>,
    mut arriving: Query<(Entity, &mut MessageSender<Hour>), Without<Told>>,
) {
    for (link, mut sender) in arriving.iter_mut() {
        let said = hour(
            &hours,
            timeline.as_deref(),
            held.is_some(),
            sky.as_deref().copied().unwrap_or_default(),
        );
        sender.send::<GameChannel>(said);
        commands.entity(link).insert(Told);
    }
}

/// And again every [`HOUR_SENT`] seconds, which corrects drift rather than
/// carrying the time: the client advances its own copy in between.
fn keep_up(
    time: Res<Time<Fixed>>,
    hours: Res<Hours>,
    timeline: Option<Res<LocalTimeline>>,
    held: Option<Res<HeldHour>>,
    sky: Option<Res<Sky>>,
    mut since: Local<f32>,
    mut senders: Query<&mut MessageSender<Hour>>,
) {
    *since += time.delta_secs();
    if *since < HOUR_SENT {
        return;
    }
    *since = 0.0;
    let said = hour(
        &hours,
        timeline.as_deref(),
        held.is_some(),
        sky.as_deref().copied().unwrap_or_default(),
    );
    for mut sender in senders.iter_mut() {
        sender.send::<GameChannel>(said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_runs_forwards_at_one_second_a_second() {
        let mut hours = Hours::default();
        let was = hours.0.elapsed;
        hours.0.advance(90.0);
        assert_eq!(hours.0.elapsed - was, 90.0);
    }

    /// Held, the clock stays where it was put however long the server runs,
    /// and that is the hour the walk rule reads.
    #[test]
    fn a_held_clock_stands_still() {
        let midnight = WorldTime::from_days(3.0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Hours>()
            .init_resource::<Now>()
            .insert_resource(HeldHour(midnight))
            .add_systems(Update, advance);
        for _ in 0..5 {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs(60));
            app.update();
        }
        assert_eq!(app.world().resource::<Hours>().0, midnight);
        assert_eq!(app.world().resource::<Now>().0, midnight);
        assert!(midnight.is_night());
    }

    /// A held sky goes out with the hour, so a client walks through the
    /// weather the server does.
    #[test]
    fn the_hour_carries_the_sky() {
        use rareicon_world::weather::{Sky as Held, Weather};
        let rain = Sky(Held::Held(Weather::Rain));
        assert_eq!(hour(&Hours::default(), None, false, rain).sky, rain.0);
        assert_eq!(
            hour(&Hours::default(), None, false, Sky::default()).sky,
            Held::Forecast
        );
    }

    /// A war staged under `sky` at `clock`, run `spells` of the forecast on
    /// half a spell at a time: the hour, the weather and what goes out at each.
    fn a_war_run(
        sky: rareicon_world::weather::Sky,
        clock: Option<f32>,
        spells: u32,
    ) -> Vec<(WorldTime, rareicon_world::weather::Weather, Hour)> {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Hours>()
            .init_resource::<Now>();
        crate::war::stage(&mut app, sky, clock);
        app.init_resource::<Sky>().add_systems(Update, advance);
        let half = std::time::Duration::from_secs_f64(rareicon_world::weather::spell() / 2.0);
        (0..spells * 2)
            .map(|_| {
                app.world_mut()
                    .resource_mut::<Time<Fixed>>()
                    .advance_by(half);
                app.update();
                let world = app.world();
                let hours = world.resource::<Hours>();
                let sky = world.get_resource::<Sky>();
                let held = world.contains_resource::<HeldHour>();
                (
                    hours.0,
                    Sky::over(sky, hours.0),
                    hour(hours, None, held, sky.copied().unwrap_or_default()),
                )
            })
            .collect()
    }

    #[test]
    fn a_war_set_up_in_a_fog_at_midnight_stays_there() {
        use rareicon_world::weather::{Sky as Held, Weather};
        let midnight = WorldTime::on_day(WorldTime::default().day(), 0.0);
        let run = a_war_run(Held::Held(Weather::Fog), Some(0.0), 40);
        for (at, weather, said) in run {
            assert_eq!(at, midnight);
            assert_eq!(weather, Weather::Fog);
            assert_eq!(said.sky, Held::Held(Weather::Fog));
            assert!(said.held, "the hour went out as a clock that runs");
            assert_eq!(said.world, midnight);
        }
    }

    #[test]
    fn a_war_with_nothing_held_follows_the_forecast() {
        use rareicon_world::weather::{Sky as Held, forecast};
        let run = a_war_run(Held::Forecast, None, 40);
        let mut seen = std::collections::HashSet::new();
        for pair in run.windows(2) {
            assert!(pair[1].0 > pair[0].0, "the clock stood still");
        }
        for (at, weather, said) in run {
            assert_eq!(weather, forecast(at));
            assert_eq!(said.sky, Held::Forecast);
            assert!(!said.held);
            seen.insert(weather);
        }
        assert!(seen.len() > 1, "forty spells of one weather: {seen:?}");
    }

    /// Mid-morning, so the first frame anybody sees is the art unfiltered.
    #[test]
    fn a_fresh_world_opens_in_the_morning() {
        assert!(!Hours::default().0.is_night(), "the world began after dark");
    }
}
