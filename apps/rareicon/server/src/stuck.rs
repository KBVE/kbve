//! Where walkers stop getting anywhere, held as reports for
//! `metrics.rareicon.com`: a map of the ground the router or the walk rule
//! gets wrong, found by the bodies that walk it rather than by a player
//! noticing a companion standing at the foot of a stair.
//!
//! Held here and not sent, so the client's in-process host collects the same
//! reports; what sends them is the process's to choose.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::dim2::{Companion, Position, Storey};
use rareicon_world::chunk::world_to_tile;

use crate::route::Headway;
use crate::villagers::Dweller;

/// Seconds a tile is quiet after a report from it, for each kind of walker. A
/// follower that gives up goes on giving up each time its owner moves a tile,
/// and that is one bad spot, not a hundred reports of it.
const QUIET_FOR: f32 = 300.0;

/// Reports held for a sender, the newest dropped past it: one batch, as much
/// as the ingest takes at once.
pub const HELD: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Walker {
    Companion,
    Villager,
}

impl Walker {
    pub fn name(self) -> &'static str {
        match self {
            Walker::Companion => "companion",
            Walker::Villager => "villager",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub walker: Walker,
    pub tile: IVec2,
    pub storey: u8,
    pub goal: Option<IVec2>,
    /// Whether the route was walking it rather than the straight line.
    pub routed: bool,
    /// On a flight of stairs up a plateau's edge.
    pub on_flight: bool,
    /// On a stair or a floor indoors, where nothing is routed.
    pub indoors: bool,
}

#[derive(Resource, Default)]
pub struct Stuck {
    held: Vec<Report>,
    said: HashMap<(IVec2, Walker), f32>,
    /// Past [`HELD`] before anything took them.
    dropped: u32,
}

impl Stuck {
    /// Held unless the same tile was reported for the same walker in the last
    /// [`QUIET_FOR`] seconds. `now` in seconds.
    pub fn note(&mut self, report: Report, now: f32) -> bool {
        self.said.retain(|_, at| now - *at < QUIET_FOR);
        let key = (report.tile, report.walker);
        if self.said.contains_key(&key) {
            return false;
        }
        self.said.insert(key, now);
        if self.held.len() >= HELD {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.held.push(report);
        true
    }

    /// Everything held, and how many were dropped for want of room since the
    /// last take.
    pub fn take(&mut self) -> (Vec<Report>, u32) {
        (
            std::mem::take(&mut self.held),
            std::mem::take(&mut self.dropped),
        )
    }
}

type Halting = (
    &'static mut Headway,
    &'static Position,
    Option<&'static Storey>,
    Has<Dweller>,
    Has<Companion>,
);

fn gather(
    time: Res<Time>,
    hours: Option<Res<crate::hours::Hours>>,
    mut stuck: ResMut<Stuck>,
    mut walkers: Query<Halting>,
) {
    let now = time.elapsed_secs();
    for (mut headway, at, storey, dweller, companion) in &mut walkers {
        let Some(halt) = headway.halted() else {
            continue;
        };
        // Waiting on a gate let down or a leaf drawn up is the gate's doing,
        // and it opens again: no fault of the ground to map.
        if hours
            .as_ref()
            .is_some_and(|hours| rareicon_world::great_doors::held_at(halt.at, hours.0))
        {
            continue;
        }
        let walker = match (dweller, companion) {
            (true, _) => Walker::Villager,
            (false, true) => Walker::Companion,
            (false, false) => continue,
        };
        let storey = storey.copied().unwrap_or(Storey::GROUND);
        let tile = world_to_tile(halt.at);
        stuck.note(
            Report {
                walker,
                tile,
                storey: storey.0,
                goal: halt.goal.map(world_to_tile),
                routed: halt.routed,
                on_flight: rareicon_world::height::flight_at(tile).is_some(),
                indoors: rareicon_world::structures::walks_straight(at.0, storey),
            },
            now,
        );
    }
}

pub struct StuckPlugin;

impl Plugin for StuckPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stuck>()
            .add_systems(FixedPostUpdate, gather);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::STALLS_AFTER;

    fn report(tile: IVec2, walker: Walker) -> Report {
        Report {
            walker,
            tile,
            storey: 0,
            goal: None,
            routed: false,
            on_flight: false,
            indoors: false,
        }
    }

    #[test]
    fn one_bad_spot_is_one_report_until_it_has_been_quiet() {
        let mut stuck = Stuck::default();
        let here = IVec2::new(-217, 326);
        assert!(stuck.note(report(here, Walker::Companion), 0.0));
        assert!(!stuck.note(report(here, Walker::Companion), 10.0));
        assert!(stuck.note(report(here, Walker::Villager), 10.0));
        assert!(stuck.note(report(here + IVec2::X, Walker::Companion), 10.0));
        assert!(stuck.note(report(here, Walker::Companion), QUIET_FOR + 1.0));
        assert_eq!(stuck.take().0.len(), 4);
        assert!(stuck.take().0.is_empty(), "a take left reports behind");
    }

    #[test]
    fn nothing_past_a_batch_is_held() {
        let mut stuck = Stuck::default();
        for x in 0..HELD as i32 + 5 {
            stuck.note(report(IVec2::new(x, 0), Walker::Companion), 0.0);
        }
        let (held, dropped) = stuck.take();
        assert_eq!(held.len(), HELD);
        assert_eq!(dropped, 5);
    }

    /// A walker held in place halts once, with the goal it then gives up on,
    /// and is taken once.
    #[test]
    fn a_stall_is_halted_once_with_what_it_gave_up() {
        let mut headway = Headway::default();
        let at = Vec2::new(100.0, 0.0);
        let goal = Vec2::new(100.0, 300.0);
        // Given up, a walker stands and is not asked again, as `heel` has it.
        for tick in 0..STALLS_AFTER * 3 {
            if headway.stuck(at + Vec2::Y * (tick % 2) as f32) {
                headway.give_up(goal, rareicon_world::WorldTime::default());
                break;
            }
        }
        let halt = headway.halted().expect("never halted");
        assert_eq!(halt.at, at);
        assert_eq!(halt.goal, Some(goal));
        assert_eq!(headway.halted(), None, "one stall halted twice");
    }

    #[test]
    fn a_stalled_companion_is_reported_and_a_beast_is_not() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(StuckPlugin);
        let at = Vec2::new(100.0, 0.0);
        let stalled = || {
            let mut headway = Headway::default();
            for _ in 0..=STALLS_AFTER {
                headway.stuck(at);
            }
            headway
        };
        let first = stalled();
        let second = stalled();
        app.world_mut().spawn((
            first,
            Position(at),
            Companion {
                owner: mmorpg_net::PlayerId(1),
                slot: 1,
            },
        ));
        app.world_mut().spawn((second, Position(at)));
        app.world_mut().run_schedule(FixedPostUpdate);
        let (held, _) = app.world_mut().resource_mut::<Stuck>().take();
        assert_eq!(held.len(), 1, "{held:?}");
        assert_eq!(held[0].walker, Walker::Companion);
        assert_eq!(held[0].tile, world_to_tile(at));
    }
}
