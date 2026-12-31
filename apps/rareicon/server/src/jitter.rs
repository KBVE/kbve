//! How a squad's bodies walk over a run: heading flips, stalls short of a goal,
//! give-ups and same-side overlaps, read off the world a tick at a time.

use std::collections::VecDeque;

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::TICK_HZ;
use mmorpg_net::dim2::{Downed, Position, Soldier, Storey, Velocity};
use rareicon_world::line::LEAVES_STATION;
use rareicon_world::sheet::GUARD_REACH;

use crate::conduct::{Conduct, Goal, Style};
use crate::crowd::APART;
use crate::route::Headway;
use crate::session::Fallen;
use crate::squads::{MemberOf, Posted};

/// A step reversing the last by more than this cosine is a flip.
pub const FLIPS_BELOW: f32 = -0.5;

/// World pixels a tick under which a body is standing, not walking.
const MOVES: f32 = 0.1;

/// Less than this over [`WINDOW`] short of a goal is a stall.
const STALL_PX: f32 = 1.0;

const WINDOW: usize = TICK_HZ as usize;

/// Short of a quarry by more than this is not yet at it.
const AT_QUARRY: f32 = GUARD_REACH * 1.5;

const KINDS: [&str; 4] = ["slot", "march", "fight", "other"];

#[derive(Default)]
struct Track {
    side: u8,
    squad: u8,
    trail: VecDeque<Vec2>,
    step: Vec2,
    heading: Vec2,
    ticks: u32,
    moving: u32,
    flips: u32,
    stalled: u32,
    stalls: u32,
    was_stalled: bool,
    give_ups: u32,
    was_given_up: bool,
    overlapped: u32,
    flips_by: [u32; 4],
    /// Flips where the heading itself reversed, rather than the body being
    /// moved against a heading it kept.
    steered: u32,
    /// Flips of a body with no heading at all: moved by the crowd alone.
    standing: u32,
    /// Fight flips within reach of the quarry.
    in_reach: u32,
    stalled_by: [u32; 4],
}

impl Track {
    fn stepped(&mut self, at: Vec2, heading: Vec2, kind: usize, in_reach: bool) {
        if let Some(&last) = self.trail.back() {
            let step = at - last;
            let moving = step.length() > MOVES;
            self.moving += u32::from(moving);
            if moving
                && self.step.length() > MOVES
                && step.normalize().dot(self.step.normalize()) < FLIPS_BELOW
            {
                self.flips += 1;
                self.flips_by[kind] += 1;
                let turned = heading != Vec2::ZERO
                    && self.heading != Vec2::ZERO
                    && heading.normalize().dot(self.heading.normalize()) < FLIPS_BELOW;
                self.steered += u32::from(turned);
                self.standing += u32::from(heading == Vec2::ZERO);
                self.in_reach += u32::from(in_reach);
            }
            self.step = step;
            self.heading = heading;
        }
        self.trail.push_back(at);
    }

    fn score(&self) -> f32 {
        self.flips as f32 + self.stalled as f32 / f32::from(TICK_HZ)
    }
}

/// The counts so far, kept between ticks by whoever runs the app.
#[derive(Default)]
pub struct Jitter {
    tracks: EntityHashMap<Track>,
    ticks: u32,
    overlap_pairs: u64,
}

/// A body, where, on which floor, its side and squad, its goal's kind, the
/// goal and how near counts as there, whether it stands given up, and its
/// heading.
type Row = (
    Entity,
    Vec2,
    Storey,
    u8,
    u8,
    usize,
    Option<(Vec2, f32)>,
    bool,
    Vec2,
);

impl Jitter {
    /// Reads every soldier up this tick, or every squad member where there are
    /// no soldiers. Called once after each update.
    pub fn watch(&mut self, world: &mut World) {
        self.ticks += 1;
        let mut bodies = world.query_filtered::<(
            Entity,
            &Position,
            Option<&Storey>,
            &Conduct,
            Option<&Posted>,
            Option<&Soldier>,
            Option<&Headway>,
            Option<&Velocity>,
        ), (With<MemberOf>, Without<Fallen>, Without<Downed>)>();
        let mut rows: Vec<Row> = Vec::new();
        let mut quarries = Vec::new();
        let mut foes = Vec::new();
        let soldiers = bodies
            .iter(world)
            .any(|(.., soldier, _, _)| soldier.is_some());
        for (body, at, storey, conduct, posted, soldier, headway, velocity) in bodies.iter(world) {
            if soldiers && soldier.is_none() {
                continue;
            }
            let place = posted.map_or(conduct.post, |posted| posted.0.post.at);
            let (kind, goal) = match conduct.goal {
                Goal::Idle => (0, Some((place, LEAVES_STATION))),
                Goal::March(to) => (1, Some((to, LEAVES_STATION))),
                Goal::Fight(them) => {
                    foes.push((rows.len(), them));
                    if conduct.walks_itself() && conduct.style == Style::Close {
                        quarries.push((rows.len(), them));
                    }
                    (2, None)
                }
                Goal::FallBack(to) | Goal::Visit(to) => (3, Some((to, LEAVES_STATION))),
                Goal::Tend(mate) | Goal::Carry(mate) => {
                    quarries.push((rows.len(), mate));
                    (3, None)
                }
            };
            rows.push((
                body,
                at.0,
                storey.copied().unwrap_or(Storey::GROUND),
                soldier.map_or(0, |soldier| soldier.side),
                soldier.map_or(0, |soldier| soldier.squad),
                kind,
                goal,
                headway.is_some_and(|headway| headway.gave_up_on().is_some()),
                velocity.map_or(Vec2::ZERO, |velocity| velocity.0),
            ));
        }
        for (nth, them) in quarries {
            if let Some(there) = world.get::<Position>(them) {
                rows[nth].6 = Some((there.0, AT_QUARRY));
            }
        }
        let mut foe_at = vec![None; rows.len()];
        for (nth, them) in foes {
            foe_at[nth] = world.get::<Position>(them).map(|there| there.0);
        }

        for (nth, &(body, at, _, side, squad, kind, goal, given_up, heading)) in
            rows.iter().enumerate()
        {
            let track = self.tracks.entry(body).or_default();
            track.side = side;
            track.squad = squad;
            track.ticks += 1;
            let in_reach = foe_at[nth].is_some_and(|foe| at.distance(foe) <= AT_QUARRY);
            track.stepped(at, heading, kind, in_reach);
            if track.trail.len() > WINDOW + 1 {
                track.trail.pop_front();
            }
            let short = goal.is_some_and(|(to, arrives)| at.distance(to) > arrives);
            let stalled = short
                && track.trail.len() > WINDOW
                && track
                    .trail
                    .front()
                    .is_some_and(|was| was.distance(at) < STALL_PX);
            if stalled {
                track.stalled += 1;
                track.stalled_by[kind] += 1;
                track.stalls += u32::from(!track.was_stalled);
            }
            track.was_stalled = stalled;
            track.give_ups += u32::from(given_up && !track.was_given_up);
            track.was_given_up = given_up;
        }

        let mut cells: HashMap<(IVec2, Storey, u8), Vec<usize>> = HashMap::default();
        for (nth, row) in rows.iter().enumerate() {
            let cell = (row.1 / APART).floor().as_ivec2();
            cells.entry((cell, row.2, row.3)).or_default().push(nth);
        }
        let mut overlapped = vec![false; rows.len()];
        for (&(cell, storey, side), here) in &cells {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let Some(there) = cells.get(&(cell + IVec2::new(dx, dy), storey, side)) else {
                        continue;
                    };
                    for &one in here {
                        for &two in there {
                            if one < two && rows[one].1.distance(rows[two].1) < APART {
                                self.overlap_pairs += 1;
                                overlapped[one] = true;
                                overlapped[two] = true;
                            }
                        }
                    }
                }
            }
        }
        for (nth, row) in rows.iter().enumerate() {
            if overlapped[nth]
                && let Some(track) = self.tracks.get_mut(&row.0)
            {
                track.overlapped += 1;
            }
        }
    }

    pub fn soldiers(&self) -> usize {
        self.tracks.len()
    }

    /// Soldier-minutes watched.
    pub fn minutes(&self) -> f32 {
        let ticks: u32 = self.tracks.values().map(|track| track.ticks).sum();
        ticks as f32 / f32::from(TICK_HZ) / 60.0
    }

    pub fn flips(&self) -> u32 {
        self.tracks.values().map(|track| track.flips).sum()
    }

    pub fn give_ups(&self) -> u32 {
        self.tracks.values().map(|track| track.give_ups).sum()
    }

    /// One JSON line: totals, rates a soldier-minute, by goal kind, and the
    /// worst five by flips plus stalled seconds.
    pub fn summary(&self) -> String {
        let hz = f32::from(TICK_HZ);
        let minutes = self.minutes().max(f32::EPSILON);
        let sum = |of: fn(&Track) -> u32| self.tracks.values().map(of).sum::<u32>();
        let ticks = sum(|track| track.ticks).max(1) as f32;
        let flips = sum(|track| track.flips);
        let stalled = sum(|track| track.stalled);
        let stalls = sum(|track| track.stalls);
        let give_ups = sum(|track| track.give_ups);
        let moving = sum(|track| track.moving);
        let overlapped = sum(|track| track.overlapped);
        let steered = sum(|track| track.steered);
        let standing = sum(|track| track.standing);
        let in_reach = sum(|track| track.in_reach);
        let by = |pick: fn(&Track) -> [u32; 4], scale: f32| {
            KINDS
                .iter()
                .enumerate()
                .map(|(nth, kind)| {
                    let total: u32 = self.tracks.values().map(|track| pick(track)[nth]).sum();
                    format!("\"{kind}\":{:.1}", total as f32 / scale)
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut worst: Vec<(&Entity, &Track)> = self.tracks.iter().collect();
        worst.sort_by(|a, b| b.1.score().total_cmp(&a.1.score()));
        let worst = worst
            .iter()
            .take(5)
            .map(|(body, track)| {
                let kind = (0..4)
                    .filter(|&nth| track.flips_by[nth] + track.stalled_by[nth] > 0)
                    .max_by_key(|&nth| track.flips_by[nth] + track.stalled_by[nth]);
                format!(
                    "{{\"body\":\"{body}\",\"side\":{},\"squad\":{},\"flips\":{},\"stalled_s\":{:.1},\"stalls\":{},\"give_ups\":{},\"overlap_s\":{:.1},\"mostly\":\"{}\"}}",
                    track.side,
                    track.squad,
                    track.flips,
                    track.stalled as f32 / hz,
                    track.stalls,
                    track.give_ups,
                    track.overlapped as f32 / hz,
                    kind.map_or("none", |nth| KINDS[nth]),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"jitter\":true,\"ticks\":{},\"soldiers\":{},\"soldier_min\":{minutes:.2},\"flips\":{flips},\"flips_per_min\":{:.2},\"flips_steered\":{steered},\"flips_standing\":{standing},\"fight_flips_in_reach\":{in_reach},\"moving_share\":{:.3},\"stalled_s\":{:.1},\"stalled_share\":{:.3},\"stalls\":{stalls},\"stalls_per_min\":{:.2},\"give_ups\":{give_ups},\"give_ups_per_min\":{:.2},\"overlap_pairs_mean\":{:.2},\"overlapped_share\":{:.3},\"flips_by\":{{{}}},\"stalled_s_by\":{{{}}},\"worst\":[{worst}]}}",
            self.ticks,
            self.tracks.len(),
            flips as f32 / minutes,
            moving as f32 / ticks,
            stalled as f32 / hz,
            stalled as f32 / ticks,
            stalls as f32 / minutes,
            give_ups as f32 / minutes,
            self.overlap_pairs as f32 / self.ticks.max(1) as f32,
            overlapped as f32 / ticks,
            by(|track| track.flips_by, 1.0),
            by(|track| track.stalled_by, hz),
        )
    }
}

#[cfg(test)]
mod steps {
    use super::*;

    #[test]
    fn a_flip_after_standing_still_is_not_steered() {
        let mut track = Track::default();
        for (x, heading) in [(0.0, 0.0), (-1.0, -1.0), (-2.0, 0.0), (-1.0, 1.0)] {
            track.stepped(Vec2::new(x, 0.0), Vec2::new(heading, 0.0), 0, false);
        }
        assert_eq!(track.flips, 1);
        assert_eq!(track.steered, 0);
    }

    #[test]
    fn a_flip_against_the_last_heading_is_steered() {
        let mut track = Track::default();
        for (x, heading) in [(0.0, 0.0), (-1.0, -1.0), (-2.0, -1.0), (-1.0, 1.0)] {
            track.stepped(Vec2::new(x, 0.0), Vec2::new(heading, 0.0), 0, false);
        }
        assert_eq!(track.flips, 1);
        assert_eq!(track.steered, 1);
    }
}

#[cfg(all(test, feature = "bench"))]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use lightyear::input::native::prelude::ActionState;
    use lightyear::prelude::RoomPlugin;
    use lightyear::prelude::server::ServerPlugins;
    use mmorpg_net::dim2::{self, Driven, PlayerInput, Velocity};
    use mmorpg_net::{Health, Outfit, PlayerId, PlayerName};

    /// Two squads of five a side, 96 pixels apart, through the whole server for
    /// ten seconds. Prints the line; asserts only that it was measured.
    #[test]
    #[ignore = "a minute: the whole server starts"]
    fn a_small_clash_is_measured() {
        let tick = std::time::Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(ServerPlugins {
                tick_duration: tick,
            })
            .add_plugins(RoomPlugin)
            .add_plugins(dim2::ProtocolPlugin)
            .add_plugins(crate::RareiconServer)
            .insert_resource(crate::ArriveAt(crate::war::field()));
        app.finish();
        app.cleanup();
        let middle = crate::war::field();
        app.world_mut().spawn((
            PlayerId(9_000),
            PlayerName("jitter".into()),
            Outfit(0),
            Health::full(1000),
            Position(middle),
            (Velocity(Vec2::ZERO), Storey::GROUND),
            ActionState::<PlayerInput>::default(),
            Driven,
        ));
        for _ in 0..30 {
            app.update();
        }
        crate::bench_world::clash(
            app.world_mut(),
            middle,
            5,
            96.0,
            crate::bench_world::SQUAD_PITCH,
            0,
        );
        let mut jitter = Jitter::default();
        for _ in 0..300 {
            app.update();
            jitter.watch(app.world_mut());
        }
        let line = jitter.summary();
        println!("{line}");
        assert_eq!(jitter.soldiers(), 10);
        assert!(jitter.minutes() > 0.0);
        assert!(line.starts_with("{\"jitter\":true"));
    }
}
