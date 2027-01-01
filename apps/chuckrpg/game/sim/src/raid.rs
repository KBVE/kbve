//! Raiders who come down the road into the village after dark. The zone sets
//! them out and walks them; the page of a player near one moves it, as any foe.

use bevy_ecs::prelude::*;

use crate::creature::Preys;
use crate::foe::{self, Dead, Led, Named, Stood};
use crate::folk::hour;
use crate::woods::{Spot, Woods, apart};
use crate::zone::{Land, TICK_HZ};

const DT: f32 = 1.0 / TICK_HZ as f32;

/// The road through the village, as `road` of src/valley.ts has it every ten
/// metres. The middle one is the square, and they come from either end.
pub const ROAD: [Spot; 19] = [
    [12.58, 7.0],
    [15.67, 17.0],
    [17.62, 27.0],
    [18.44, 37.0],
    [18.21, 47.0],
    [17.07, 57.0],
    [15.26, 67.0],
    [13.03, 77.0],
    [10.66, 87.0],
    [8.40, 97.0],
    [6.46, 107.0],
    [5.01, 117.0],
    [4.13, 127.0],
    [3.83, 137.0],
    [4.03, 147.0],
    [4.60, 157.0],
    [5.34, 167.0],
    [6.01, 177.0],
    [6.40, 187.0],
];
const LAST: usize = ROAD.len() - 1;
const SQUARE: usize = LAST / 2;
const EACH: f32 = 10.0;

/// Between which hours they set out, until when they may yet if nobody was
/// there to be raided, and when they go home, hours.
const SETS_OUT: [f64; 2] = [18.6, 19.1];
const LATEST: f64 = 23.0;
const HOME: f64 = 4.0;
/// They come every so many nights.
pub(crate) const NIGHTS: u64 = 2;
/// How many come for one player, for each more, and at most.
const MANY: [usize; 3] = [3, 1, 6];
/// How near the square someone must be for them to come, and how far from where
/// they come everyone, metres.
const NEAR: f32 = 130.0;
const UNSEEN: f32 = 85.0;
/// How fast they go, m/s, how far apart, and how near a place is there, metres.
const WALKS: f32 = 1.9;
const APART: f32 = 1.6;
const THERE: f32 = 2.5;
/// Seconds between one look for a way round and the next.
const REROUTES: f32 = 1.0;

const NAMED: &str = "raid ";

/// Whether an id is a raider's.
pub fn is(id: &str) -> bool {
    id.starts_with(NAMED)
}

/// How fast one goes for whoever struck it from afar, m/s, and for how long,
/// seconds.
const RUNS: f32 = 3.4;
const SEEKS: f32 = 12.0;

/// The last night there was a raid.
#[derive(Resource, Default)]
pub struct Raids(Option<u64>);

#[derive(Component, Debug)]
pub struct Raider {
    /// The end of the road it is from, and how far aside of the middle it goes.
    from: usize,
    aside: f32,
    way: Vec<Spot>,
    routed: f32,
    /// Where whoever struck it stood, and for how long it still goes there.
    after: Option<(Spot, f32)>,
}

/// Sets one on whoever struck it from `foot`.
pub(crate) fn rouse(world: &mut World, id: &str, foot: [f32; 3]) {
    let mut all = world.query::<(&Named, &mut Raider)>();
    if let Some((_, mut raider)) = all.iter_mut(world).find(|(n, _)| n.id == id) {
        raider.after = Some(([foot[0], foot[2]], SEEKS));
    }
}

/// 0 to 1, the same for a night every time.
fn chance(night: u64) -> f64 {
    let n = (night as u32 ^ 0x5bd1).wrapping_mul(0x9e37_79b9);
    f64::from(n ^ (n >> 15)) / f64::from(u32::MAX)
}

pub(crate) fn step(world: &mut World, tick: u64) {
    if tick.is_multiple_of(TICK_HZ.into()) {
        set_out(world, tick);
    }
    march(world, tick);
}

fn set_out(world: &mut World, tick: u64) {
    let hours = hour(tick);
    let (night, now) = ((hours / 24.0) as u64, hours % 24.0);
    let begins = SETS_OUT[0] + chance(night) * (SETS_OUT[1] - SETS_OUT[0]);
    let had = world.resource::<Raids>().0 == Some(night);
    if had || !night.is_multiple_of(NIGHTS) || !(begins..LATEST).contains(&now) {
        return;
    }
    let players: Vec<Spot> = world
        .resource::<Preys>()
        .0
        .iter()
        .filter(|p| p.who.ally.is_none())
        .map(|p| p.at)
        .collect();
    let about = players
        .iter()
        .filter(|&&p| apart(p, ROAD[SQUARE]) < NEAR)
        .count();
    let off = |end: usize| {
        let all = players.iter().map(|&p| apart(p, ROAD[end]));
        all.fold(f32::INFINITY, f32::min)
    };
    let from = if off(0) > off(LAST) { 0 } else { LAST };
    if about == 0 || off(from) < UNSEEN {
        return;
    }
    world.resource_mut::<Raids>().0 = Some(night);
    let many = (MANY[0] + (about - 1) * MANY[1]).min(MANY[2]);
    for n in 0..many {
        let aside = if n.is_multiple_of(2) { 0.8 } else { -0.8 };
        let back = n as f32 * APART * if from == 0 { -1.0 } else { 1.0 };
        let (x, z) = (ROAD[from][0] + aside, ROAD[from][1] + back);
        let name = Named {
            id: format!("{NAMED}{night} {n}"),
            kind: "bandit".into(),
        };
        let at = Stood {
            foot: [x, world.resource::<Land>().0.height(x, z), z],
            yaw: 0.0,
            pitch: 0.0,
            below: false,
        };
        if let Some(raider) = foe::lay(world, name, at, tick) {
            world.entity_mut(raider).insert(Raider {
                from,
                aside,
                way: Vec::new(),
                routed: 0.0,
                after: None,
            });
        }
    }
}

/// Where one at `at` who is bound for the place `goal` of the road goes next,
/// or none once they are there.
fn next(at: Spot, goal: usize, aside: f32) -> Option<Spot> {
    let near = ((at[1] - ROAD[0][1]) / EACH).clamp(0.0, LAST as f32);
    let k = if goal as f32 > near {
        (near + 0.3).floor() as usize + 1
    } else {
        ((near - 0.3).ceil() as usize).saturating_sub(1)
    };
    let k = if goal as f32 > near {
        k.min(goal)
    } else {
        k.max(goal)
    };
    let to = [ROAD[k][0] + aside, ROAD[k][1]];
    (k != goal || apart(at, to) > THERE).then_some(to)
}

/// Walks those whom no page moves: into the village, and home before day.
fn march(world: &mut World, tick: u64) {
    let now = hour(tick) % 24.0;
    let leaves = (HOME..SETS_OUT[0]).contains(&now);
    let mut gone = Vec::new();
    world.resource_scope(|world, woods: Mut<Woods>| {
        world.resource_scope(|world, land: Mut<Land>| {
            let mut all = world
                .query_filtered::<(Entity, &mut Stood, &mut Raider), (Without<Led>, Without<Dead>)>(
                );
            for (entity, mut stood, mut raider) in all.iter_mut(world) {
                // One who followed someone down is nowhere on the road.
                if stood.below {
                    continue;
                }
                let at = [stood.foot[0], stood.foot[2]];
                let goal = if leaves { raider.from } else { SQUARE };
                raider.after = raider
                    .after
                    .map(|(to, left)| (to, left - DT))
                    .filter(|&(to, left)| left > 0.0 && apart(at, to) > THERE);
                let sought = raider.after.map(|(to, _)| to);
                let pace = if sought.is_some() { RUNS } else { WALKS };
                let Some(to) = sought.or_else(|| next(at, goal, raider.aside)) else {
                    if leaves {
                        gone.push(entity);
                    }
                    continue;
                };
                let to = raider.steer(&woods, at, to);
                let yaw = (to[0] - at[0]).atan2(to[1] - at[1]);
                let far = (pace * DT).min(apart(at, to));
                let [x, z] = [at[0] + yaw.sin() * far, at[1] + yaw.cos() * far];
                stood.foot = [x, land.0.height(x, z), z];
                (stood.yaw, stood.pitch) = (yaw, 0.0);
            }
        });
    });
    for entity in gone {
        foe::lose(world, entity);
    }
}

impl Raider {
    /// Where to head for `to`: straight at it, or along a way round.
    fn steer(&mut self, woods: &Woods, at: Spot, to: Spot) -> Spot {
        self.routed -= DT;
        if woods.clear(at, to) {
            self.way.clear();
            return to;
        }
        if self.routed <= 0.0
            && let Some(way) = woods.turn(at, to)
        {
            (self.way, self.routed) = (way, REROUTES);
        }
        // Among walls none may be clear, and then it is one after another.
        while self.way.first().is_some_and(|&p| apart(at, p) < 0.1) {
            self.way.remove(0);
        }
        let seen = self.way.iter().rev().find(|&&p| woods.clear(at, p));
        seen.or(self.way.first()).copied().unwrap_or(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foe::FoeState;
    use crate::zone::Zone;

    /// A zone in which it is that hour, with a player in the square.
    fn evening(hour: f64) -> Zone {
        let mut zone = Zone::peopled();
        zone.wait(hour);
        zone.join(1, [ROAD[SQUARE][0], 0.0, ROAD[SQUARE][1]]);
        zone
    }

    fn run(zone: &mut Zone, seconds: u32) {
        (0..seconds * TICK_HZ).for_each(|_| zone.step());
    }

    fn raiders(zone: &mut Zone) -> Vec<FoeState> {
        zone.foes()
            .into_iter()
            .filter(|f| f.id.starts_with("raid"))
            .collect()
    }

    #[test]
    fn raiders_come_down_the_road_into_the_square() {
        let mut zone = evening(SETS_OUT[1]);
        run(&mut zone, 2);
        for r in raiders(&mut zone) {
            let at = [r.at.foot[0], r.at.foot[2]];
            assert!(apart(at, ROAD[SQUARE]) > UNSEEN, "{at:?}");
        }
        assert_eq!(zone.fates().len(), MANY[0]);
        run(&mut zone, 70);
        let there = raiders(&mut zone);
        assert_eq!(there.len(), MANY[0]);
        for r in &there {
            let at = [r.at.foot[0], r.at.foot[2]];
            assert!(apart(at, ROAD[SQUARE]) < 5.0, "{at:?}");
            assert_eq!(r.led_by, None);
        }
        run(&mut zone, 60);
        assert_eq!(zone.fates().len(), MANY[0], "one raid a night");
    }

    #[test]
    fn nobody_raids_by_day_or_where_nobody_is() {
        let mut zone = evening(12.0);
        run(&mut zone, 60);
        assert!(zone.fates().is_empty());
        let mut zone = Zone::peopled();
        zone.wait(SETS_OUT[1]);
        run(&mut zone, 5);
        assert!(zone.fates().is_empty());
        zone.join(1, [ROAD[SQUARE][0], 0.0, ROAD[SQUARE][1]]);
        run(&mut zone, 2);
        assert_eq!(zone.fates().len(), MANY[0]);
    }

    #[test]
    fn one_a_page_moves_goes_where_it_has_it_and_on_from_there() {
        let mut zone = evening(SETS_OUT[1]);
        run(&mut zone, 40);
        let one = raiders(&mut zone).remove(0);
        let name = Named {
            id: one.id.clone(),
            kind: one.kind,
        };
        let [x, z] = [ROAD[SQUARE][0] + 6.0, ROAD[SQUARE][1] + 14.0];
        let at = Stood {
            foot: [x, one.at.foot[1], z],
            ..one.at
        };
        assert_eq!(zone.lead(1, vec![(name, at)]), [one.id.as_str()]);
        zone.step();
        let of = |zone: &mut Zone| {
            let mut all = raiders(zone).into_iter();
            all.find(|r| r.id == one.id).unwrap().at.foot
        };
        assert_eq!(of(&mut zone), at.foot);
        run(&mut zone, 30);
        let [x, _, z] = of(&mut zone);
        assert!(apart([x, z], ROAD[SQUARE]) < 5.0);
    }

    #[test]
    fn one_struck_from_afar_comes_for_whoever_did() {
        let mut zone = evening(SETS_OUT[1]);
        run(&mut zone, 25);
        let one = raiders(&mut zone).remove(0);
        let far = |zone: &mut Zone| {
            let mut all = raiders(zone).into_iter();
            let at = all.find(|r| r.id == one.id).unwrap().at.foot;
            apart([at[0], at[2]], ROAD[SQUARE])
        };
        let was = far(&mut zone);
        let blow = foe::Blow {
            foe: one.id.clone(),
            limb: 5,
            harm: 0.5,
            gone: 0,
        };
        assert!(zone.hit(1, &blow));
        run(&mut zone, 4);
        assert!(was - far(&mut zone) > RUNS * 3.5, "{was}");
    }

    #[test]
    fn a_page_brings_back_no_raider_that_is_gone() {
        let mut zone = evening(12.0);
        let name = Named {
            id: "raid 0 0".into(),
            kind: "bandit".into(),
        };
        let at = Stood {
            foot: [ROAD[SQUARE][0], 0.0, ROAD[SQUARE][1]],
            yaw: 0.0,
            pitch: 0.0,
            below: false,
        };
        assert!(zone.lead(1, vec![(name, at)]).is_empty());
        assert!(zone.fates().is_empty());
    }

    #[test]
    fn those_left_are_gone_by_day() {
        let mut zone = evening(SETS_OUT[1]);
        run(&mut zone, 60);
        zone.wait(24.0 + HOME);
        run(&mut zone, 5);
        assert_eq!(zone.fates().len(), MANY[0]);
        run(&mut zone, 90);
        assert!(zone.fates().is_empty());
        assert!(zone.fated().iter().all(|f| f.was.is_none()));
    }

    #[test]
    fn the_road_can_be_walked_from_end_to_end() {
        let woods = Woods::of(&crate::ground::Valley::baked());
        for two in ROAD.windows(2) {
            assert!(woods.path(two[0], two[1]).is_some(), "{two:?}");
        }
    }
}
