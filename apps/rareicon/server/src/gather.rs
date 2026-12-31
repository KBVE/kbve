//! Villagers who take from the land: a woodcutter fells the standing trees
//! nearest its work, a miner breaks the stones, each out of the town and by
//! the same rules a player's axe and pick are held to. What it takes goes
//! into the stores of the house it works in; what it felled or broke grows
//! back by the clock, as anybody's does. A gatherer nobody is near gathers
//! by the clock, so many a day. Like a player, it works only with the tool
//! for it in hand (`crate::tools`). See `docs/plans/rareicon-trades`.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use mmorpg_net::dim2::{Deed, Wearing};
use rareicon_world::WorldTime;
use rareicon_world::chunk::TILE_SIZE;
use rareicon_world::props::{GATHER_REACH, Takings};
use rareicon_world::settlement::RowId;
use rareicon_world::structures::HouseKey;
use rareicon_world::villagers::{Doing, Gathers, Villager};

use crate::dormant::Dormant;
use crate::ground::Ground;
use crate::hours::Hours;
use crate::job::{Job, JobKind, Worked};
use crate::session::Fallen;
use crate::stow::Beds;
use crate::trips::Travelling;
use crate::villagers::Lives;

/// Ticks between a gatherer with nothing in hand looking for more.
const LOOKS_EVERY: u32 = mmorpg_net::TICK_HZ as u32 * 2;

/// Trees a woodcutter nobody is near fells in a full day's work.
const FELLS_A_DAY: f64 = 6.0;

/// Stones a miner nobody is near breaks in a full day's work.
const MINES_A_DAY: f64 = 10.0;

/// Fish a fisher nobody is near lands in a full day's work.
const FISHES_A_DAY: f64 = 12.0;

/// Most a gatherer nobody is near takes at one look: a long absence is
/// caught up over a few looks rather than all at once.
const CATCHES_UP: u32 = 4;

/// Ticks between catching up the gatherers nobody is near.
const AWAY_EVERY: u32 = mmorpg_net::TICK_HZ as u32 * 10;

/// When each gatherer nobody is near was last caught up to, by its
/// settlement and number.
#[derive(Resource, Default)]
struct Away(HashMap<(RowId, u16), WorldTime>);

/// What a villager goes out to take from the land, as its row says.
#[derive(Component, Clone, Copy, Debug)]
pub struct Gatherer(pub Gathers);

pub struct GatherPlugin;

impl Plugin for GatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Worked>()
            .init_resource::<Away>()
            .init_resource::<Reach>()
            .init_resource::<crate::dice::Dice>()
            .add_observer(hire)
            // Both hand out tiles off the claims the other has made, and a claim
            // is a component put in by `Commands`: run apart, both can claim
            // one tile on the tick they both look.
            .add_systems(
                FixedUpdate,
                (hand_out, bring_in, gather_away)
                    .chain()
                    .before(crate::labour::look_for_work),
            );
    }
}

/// A villager whose row gathers is a gatherer.
fn hire(added: On<Add<Lives>>, lives: Query<&Lives>, mut commands: Commands) {
    let Ok(lives) = lives.get(added.entity) else {
        return;
    };
    if let Some(gathers) = rareicon_world::villagers::gathers(lives.0.npc) {
        commands.entity(added.entity).insert(Gatherer(gathers));
    }
}

/// The deed a gatherer works with.
pub(crate) fn deed_of(gathers: Gathers) -> Deed {
    match gathers {
        Gathers::Fells => Deed::Chop,
        Gathers::Mines => Deed::Mine,
        Gathers::Fishes => Deed::Fish,
    }
}

/// A gatherer up, at work, and with nothing in hand.
type Free = (
    Without<Job>,
    Without<Travelling>,
    Without<Dormant>,
    Without<Fallen>,
);

/// What lies round each place a gatherer works from, kept between looks.
#[derive(Resource, Default, Deref, DerefMut)]
struct Reach(Takings);

/// Each free gatherer in its working hours given the nearest thing to take
/// that nobody else is set to, a companion's work included.
#[allow(clippy::too_many_arguments)]
fn hand_out(
    mut commands: Commands,
    mut tick: Local<u32>,
    hours: Res<Hours>,
    ground: Res<Ground>,
    mut beds: ResMut<Beds>,
    mut reach: ResMut<Reach>,
    mut free: Query<(Entity, &Lives, &Gatherer, &mut Wearing), Free>,
    gatherers: Query<(&Lives, &Gatherer), Without<Dormant>>,
    (jobs, labouring): (Query<&Job>, Query<&crate::labour::Labouring>),
) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(LOOKS_EVERY) {
        // One gatherer's round worked out a tick between looks, so a look
        // that frees a place's gatherers together finds theirs made: it
        // reads what generation laid, which a look's time does not move.
        let unknown = gatherers
            .iter()
            .filter_map(|(lives, gatherer)| Some((gatherer.0, lives.0.station?.at)))
            .find(|(gathers, at)| !reach.knows(*gathers, *at, GATHER_REACH));
        if let Some((gathers, at)) = unknown {
            reach.round(gathers, at, GATHER_REACH);
        }
        return;
    }
    let now = hours.0;
    let mut claimed: HashSet<IVec2> = jobs
        .iter()
        .flat_map(Job::tiles)
        .chain(labouring.iter().map(crate::labour::Labouring::tile))
        .collect();
    for (body, lives, gatherer, mut wearing) in &mut free {
        if lives.0.doing(now) != Doing::Work {
            continue;
        }
        let Some(station) = lives.0.station else {
            continue;
        };
        let Some(house) = rareicon_world::structures::house_at(station.at) else {
            continue;
        };
        let found = nearest_kept(&mut reach, gatherer.0, station.at, &ground, now, &claimed);
        let Some((tile, at)) = found else {
            continue;
        };
        let deed = deed_of(gatherer.0);
        if !crate::tools::take_up(&mut beds, &house, &mut wearing, deed, now) {
            continue;
        }
        let kind = match gatherer.0 {
            Gathers::Fells => JobKind::Fell { house: house.key() },
            Gathers::Mines => JobKind::Mine { house: house.key() },
            Gathers::Fishes => JobKind::Fish { house: house.key() },
        };
        let blows =
            crate::labour::blows_for(deed, tile, crate::tools::bite(Some(&wearing)), now, &ground);
        claimed.insert(tile);
        commands.entity(body).insert(Job::new(
            kind,
            deed,
            vec![(tile, at)],
            u16::try_from(blows).unwrap_or(u16::MAX),
            lives.0.speed,
        ));
    }
}

/// The nearest standing thing `gathers` takes within [`GATHER_REACH`] of `from`,
/// out of any town and not `claimed`: its tile and where to stand to work it.
fn nearest_kept(
    takings: &mut Takings,
    gathers: Gathers,
    from: Vec2,
    ground: &Ground,
    now: rareicon_world::WorldTime,
    claimed: &HashSet<IVec2>,
) -> Option<(IVec2, Vec2)> {
    takings
        .round(gathers, from, GATHER_REACH)
        .iter()
        .find(|lying| {
            !claimed.contains(&lying.tile)
                && lying.there(ground, now)
                && crate::payout::hand_may(deed_of(gathers), lying.tile, ground, now)
        })
        .map(|lying| (lying.tile, lying.at))
}

/// [`nearest_kept`] as it was before anything was kept, every tile and cell
/// in range asked on every look: what the keeping is held to.
#[cfg(test)]
fn nearest(
    gathers: Gathers,
    from: Vec2,
    ground: &Ground,
    now: rareicon_world::WorldTime,
    claimed: &HashSet<IVec2>,
) -> Option<(IVec2, Vec2)> {
    use rareicon_world::chunk::world_to_tile;
    use rareicon_world::props::{
        Felling, GROVE, grove_at, helpers_fell, helpers_gather, off_a_bank, roots_at, stage_of,
        standing, standing_at, stone_at, trunk_tile,
    };
    let free = |tile: IVec2| !claimed.contains(&tile) && helpers_gather(tile);
    let middle = world_to_tile(from);
    let found: Vec<(IVec2, Vec2)> = match gathers {
        Gathers::Mines => (-GATHER_REACH..=GATHER_REACH)
            .flat_map(|y| (-GATHER_REACH..=GATHER_REACH).map(move |x| middle + IVec2::new(x, y)))
            .filter(|tile| stone_at(*tile).is_some() && free(*tile) && standing(ground, *tile, now))
            .map(|tile| (tile, (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32))
            .collect(),
        // The water off a bank, which never runs out.
        Gathers::Fishes => (-GATHER_REACH..=GATHER_REACH)
            .flat_map(|y| (-GATHER_REACH..=GATHER_REACH).map(move |x| middle + IVec2::new(x, y)))
            .filter(|tile| !claimed.contains(tile) && off_a_bank(*tile))
            .map(|tile| (tile, (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32))
            .collect(),
        Gathers::Fells => {
            let cells = GATHER_REACH / GROVE + 1;
            let home = grove_at(from);
            (-cells..=cells)
                .flat_map(|y| (-cells..=cells).map(move |x| home + IVec2::new(x, y)))
                .filter_map(|cell| {
                    let tile = trunk_tile(cell);
                    let drawing =
                        standing_at(cell, now, ground.removed_on(tile), ground.grown(tile))?;
                    let fells = helpers_fell(Felling {
                        stage: stage_of(drawing),
                        planted: ground.standing(tile).is_some(),
                    });
                    (fells && free(tile)).then(|| (tile, roots_at(cell)))
                })
                .collect()
        }
    };
    found
        .into_iter()
        .filter(|(_, at)| at.distance(from) <= GATHER_REACH as f32 * TILE_SIZE as f32)
        .min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from)))
}

/// What each felled tree and broken stone came to, put in the stores of the
/// house its gatherer works in, and the thing gone from the ground until it
/// grows back. What there is no room for is left where it fell.
fn bring_in(
    hours: Res<Hours>,
    mut done: MessageReader<Worked>,
    mut ground: ResMut<Ground>,
    mut cracks: ResMut<crate::cracks::Cracks>,
    mut beds: ResMut<Beds>,
    mut dice: ResMut<crate::dice::Dice>,
) {
    let now = hours.0;
    for work in done.read() {
        let (deed, house) = match work.kind {
            JobKind::Fell { house } => (Deed::Chop, house),
            JobKind::Mine { house } => (Deed::Mine, house),
            JobKind::Fish { house } => (Deed::Fish, house),
            _ => continue,
        };
        let at = (work.tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        let goods = crate::payout::earned_by(deed, work.tile, at, &ground, now, None)
            .map_or_else(Vec::new, |earned| earned.goods(work.tile, &mut dice));
        if let Some(into) = workplace(house) {
            for (item, count) in goods {
                beds.put_in_house(&into, item, count, now);
            }
        }
        if deed == Deed::Fish {
            continue;
        }
        ground.remove(work.tile, now.day());
        cracks.broken(work.tile);
    }
}

/// Each gatherer of a laid town nobody is near, caught up to now by the
/// clock: so many a day worked, each the nearest thing standing, as if it
/// had walked out to it. One raised near a player is left to its walking.
#[allow(clippy::too_many_arguments)]
fn gather_away(
    mut tick: Local<u32>,
    hours: Res<Hours>,
    mut away: ResMut<Away>,
    mut ground: ResMut<Ground>,
    mut beds: ResMut<Beds>,
    mut reach: ResMut<Reach>,
    mut dice: ResMut<crate::dice::Dice>,
    raised: Query<&Lives, Without<Dormant>>,
) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(AWAY_EVERY) {
        return;
    }
    let now = hours.0;
    for villager in rareicon_world::villagers::villagers().iter() {
        let Some(gathers) = rareicon_world::villagers::gathers(villager.npc) else {
            continue;
        };
        let who = (villager.settlement, villager.nth);
        let up = raised
            .iter()
            .any(|lives| (lives.0.settlement, lives.0.nth) == who);
        let since = away.0.entry(who).or_insert(now);
        if up {
            *since = now;
            continue;
        }
        *since = catch_up(
            villager,
            gathers,
            *since,
            now,
            &mut ground,
            &mut beds,
            &mut reach,
            &mut dice,
        );
    }
}

/// `villager`'s gathering since `since`, nobody near, taken up to now as
/// far as [`CATCHES_UP`] allows: what it took put in the stores of the
/// house it works in. When it is caught up to.
#[allow(clippy::too_many_arguments)]
fn catch_up(
    villager: &Villager,
    gathers: Gathers,
    since: WorldTime,
    now: WorldTime,
    ground: &mut Ground,
    beds: &mut Beds,
    takings: &mut Takings,
    dice: &mut crate::dice::Dice,
) -> WorldTime {
    let a_day = match gathers {
        Gathers::Fells => FELLS_A_DAY,
        Gathers::Mines => MINES_A_DAY,
        Gathers::Fishes => FISHES_A_DAY,
    };
    let owed = rareicon_world::make::days_worked(
        villager.routine(),
        (villager.rota(), villager.nth),
        since,
        now,
    ) * a_day;
    let taking = (owed.floor() as u32).min(CATCHES_UP);
    let (Some(station), true) = (villager.station, taking > 0) else {
        return match owed < 1.0 {
            true => since,
            false => now,
        };
    };
    let Some(house) = rareicon_world::structures::house_at(station.at) else {
        return now;
    };
    let deed = deed_of(gathers);
    for _ in 0..taking {
        let nobody = HashSet::default();
        let Some((tile, at)) = nearest_kept(takings, gathers, station.at, ground, now, &nobody)
        else {
            return now;
        };
        // Its tool waits in the house while it is away, and wears as by
        // hand: without one, or broken short of the last blow, it stands
        // idle and the days go by unworked.
        let blows = crate::labour::blows_for(deed, tile, 0, now, ground);
        let care = crate::payout::hand_care(deed, tile, ground, now);
        let worn = (blows as f32 * (1.0 - care)).ceil() as u32;
        if crate::tools::wear_in_store(beds, &house, deed, worn, now) < worn {
            return now;
        }
        let goods = crate::payout::earned_by(deed, tile, at, ground, now, None)
            .map_or_else(Vec::new, |earned| earned.goods(tile, dice));
        for (item, count) in goods {
            beds.put_in_house(&house, item, count, now);
        }
        if deed != Deed::Fish {
            ground.remove(tile, now.day());
        }
    }
    let caught = f64::from(taking) / owed;
    WorldTime::from_days(since.days() + (now.days() - since.days()) * caught)
}

/// The house keyed `key`, laid by a row.
fn workplace(key: HouseKey) -> Option<rareicon_world::structures::House> {
    rareicon_world::structures::houses().find(|house| house.key() == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::Headway;
    use mmorpg_net::dim2::{Position, Storey, Velocity};
    use rareicon_world::WorldTime;

    fn tick(app: &mut App, seconds: f32) {
        let step = 1.0 / 30.0;
        for _ in 0..(seconds / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    /// Where every village gatherer works from, with each thing a gatherer
    /// takes.
    fn stations() -> Vec<(Gathers, Vec2)> {
        let mut stations: Vec<(Gathers, Vec2)> = Vec::new();
        for villager in rareicon_world::villagers::villagers().iter() {
            let (Some(_), Some(station)) = (
                rareicon_world::villagers::gathers(villager.npc),
                villager.station,
            ) else {
                continue;
            };
            for gathers in [Gathers::Fells, Gathers::Mines, Gathers::Fishes] {
                if !stations.contains(&(gathers, station.at)) {
                    stations.push((gathers, station.at));
                }
            }
        }
        stations
    }

    /// The thing a kept round sends a gatherer to is the one a walk of every
    /// tile in range finds: on the first ask, its round made then, and on
    /// every ask after from what was kept, as things are claimed, felled and
    /// mined, stumps sprout and trees grow on.
    #[test]
    fn a_kept_round_sends_a_gatherer_where_a_walk_does() {
        let stations = stations();
        assert!(!stations.is_empty(), "no village gatherer");
        for (gathers, from) in stations {
            let (mut takings, mut ground) = (Takings::default(), Ground::default());
            let mut claimed: HashSet<IVec2> = HashSet::default();
            for day in [3.0, 3.4, 6.0, 9.5, 40.0] {
                let now = WorldTime::from_days(day);
                for take in 0..8 {
                    let kept = nearest_kept(&mut takings, gathers, from, &ground, now, &claimed);
                    let walked = nearest(gathers, from, &ground, now, &claimed);
                    assert_eq!(kept, walked, "{gathers:?} from {from} on day {day}");
                    assert!(
                        takings.knows(gathers, from, GATHER_REACH),
                        "{gathers:?} not kept"
                    );
                    let Some((tile, _)) = kept else {
                        break;
                    };
                    match take % 2 {
                        0 => {
                            claimed.insert(tile);
                        }
                        _ => {
                            claimed.clear();
                            ground.remove(tile, now.day());
                        }
                    }
                }
            }
        }
    }

    /// Between looks each gatherer's round is worked out, a tick each, so
    /// the look that frees them finds every one made.
    #[test]
    fn rounds_are_made_between_looks() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<Ground>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<Beds>()
            .init_resource::<crate::cracks::Cracks>()
            .insert_resource(Hours(WorldTime::from_days(3.0)))
            .add_plugins((
                crate::navigate::NavPlugin,
                crate::job::JobPlugin,
                GatherPlugin,
                crate::tools::ToolPlugin,
            ));
        let mut raised = Vec::new();
        for villager in rareicon_world::villagers::villagers().iter() {
            let (Some(gathers), Some(station)) = (
                rareicon_world::villagers::gathers(villager.npc),
                villager.station,
            ) else {
                continue;
            };
            raised.push((gathers, station.at));
            app.world_mut().spawn((
                Lives(villager.clone()),
                Gatherer(gathers),
                Wearing(rareicon_world::items::Wardrobe::default()),
                Position(station.at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ));
        }
        assert!(
            raised.len() < LOOKS_EVERY as usize,
            "more gatherers than ticks between looks"
        );
        for _ in 0..LOOKS_EVERY - 1 {
            app.world_mut().resource_mut::<Time<Fixed>>().advance_by(
                std::time::Duration::from_secs_f64(1.0 / f64::from(mmorpg_net::TICK_HZ)),
            );
            app.world_mut().run_schedule(FixedUpdate);
        }
        let reach = app.world().resource::<Reach>();
        for (gathers, at) in raised {
            assert!(
                reach.knows(gathers, at, GATHER_REACH),
                "{gathers:?} at {at} not made"
            );
        }
    }

    /// A woodcutter nobody is near fells by the clock: a day's work since
    /// it was last caught up takes trees from the wood nearest its work and
    /// brings their wood in, no more at one look than it may catch up.
    #[test]
    fn a_woodcutter_nobody_is_near_fells_by_the_clock() {
        let log = rareicon_world::items::item::LOG;
        let start = WorldTime::from_days(3.0);
        let worker = rareicon_world::villagers::villagers()
            .iter()
            .find(|villager| {
                villager.station.is_some_and(|station| {
                    rareicon_world::structures::house_at(station.at).is_some()
                        && nearest(
                            Gathers::Fells,
                            station.at,
                            &Ground::default(),
                            start,
                            &HashSet::default(),
                        )
                        .is_some()
                })
            })
            .expect("a worker with trees within reach of its work")
            .clone();
        let house = rareicon_world::structures::house_at(worker.station.unwrap().at).unwrap();
        let (mut ground, mut beds) = (Ground::default(), Beds::default());
        let mut takings = Takings::default();
        let mut dice = crate::dice::Dice::default();
        let before = beds.held_in(&house, log, start);
        let next = WorldTime::from_days(5.0);
        let axe = crate::tools::tool_for(Deed::Chop).expect("an axe row");
        while beds.take_one(&house, axe, start).is_some() {}
        let fells = Gathers::Fells;
        assert_eq!(
            catch_up(
                &worker,
                fells,
                start,
                next,
                &mut ground,
                &mut beds,
                &mut takings,
                &mut dice,
            )
            .days(),
            next.days()
        );
        assert_eq!(
            beds.held_in(&house, log, next),
            before,
            "felled with no axe"
        );
        beds.put_in_house(&house, axe, 1, start);
        let caught = catch_up(
            &worker,
            fells,
            start,
            next,
            &mut ground,
            &mut beds,
            &mut takings,
            &mut dice,
        );
        assert!(caught.days() > start.days() && caught.days() <= next.days());
        assert!(beds.held_in(&house, log, next) > before, "no wood came in");
        let again = catch_up(
            &worker,
            fells,
            caught,
            caught,
            &mut ground,
            &mut beds,
            &mut takings,
            &mut dice,
        );
        assert_eq!(again.days(), caught.days(), "took from no time at all");
    }

    /// A worker set to fell, out by the wood, is sent to the nearest
    /// standing tree to its work, fells it, brings its wood into the stores
    /// of the house it works in, and leaves a stump.
    #[test]
    fn a_woodcutter_fells_the_nearest_tree_and_brings_in_its_wood() {
        let log = rareicon_world::items::item::LOG;
        let (worker, house, now, by) = rareicon_world::villagers::villagers()
            .iter()
            .filter_map(|villager| {
                let station = villager.station?;
                let house = rareicon_world::structures::house_at(station.at)?;
                let now = (0..48)
                    .map(|half| WorldTime::from_days(3.0 + f64::from(half) / 48.0))
                    .find(|now| villager.doing(*now) == Doing::Work)?;
                let claimed = HashSet::default();
                let (_, at) = nearest(
                    Gathers::Fells,
                    station.at,
                    &Ground::default(),
                    now,
                    &claimed,
                )?;
                Some((villager.clone(), house, now, at))
            })
            .next()
            .expect("a worker with trees within reach of its work");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<Ground>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<Beds>()
            .init_resource::<crate::cracks::Cracks>()
            .insert_resource(Hours(now))
            .add_plugins((
                crate::navigate::NavPlugin,
                crate::job::JobPlugin,
                GatherPlugin,
                crate::tools::ToolPlugin,
            ));
        let axe = crate::tools::tool_for(Deed::Chop).expect("an axe row");
        let before = {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            while beds.take_one(&house, axe, now).is_some() {}
            beds.held_in(&house, log, now)
        };
        let body = app
            .world_mut()
            .spawn((
                Lives(worker),
                Gatherer(Gathers::Fells),
                Wearing(rareicon_world::items::Wardrobe::default()),
                Position(by + Vec2::X * 2.0 * TILE_SIZE as f32),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ))
            .id();
        tick(&mut app, 2.5);
        assert!(
            app.world().get::<Job>(body).is_none(),
            "sent to fell with no axe"
        );
        app.world_mut()
            .resource_mut::<Beds>()
            .put_in_house(&house, axe, 1, WorldTime::default());
        tick(&mut app, 2.5);
        assert!(
            crate::tools::holds_tool(app.world().get::<Wearing>(body).unwrap(), Deed::Chop),
            "the axe was not taken up"
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Beds>()
                .held_in(&house, axe, now),
            0
        );
        let tree = app
            .world()
            .get::<Job>(body)
            .and_then(|job| job.tiles().next())
            .expect("sent to a tree");
        tick(&mut app, 60.0);
        let after = app
            .world_mut()
            .resource_mut::<Beds>()
            .held_in(&house, log, now);
        assert!(after > before, "no wood brought in: {before} -> {after}");
        assert!(
            app.world().resource::<Ground>().removed_on(tree).is_some(),
            "the tree still stands"
        );
        app.world_mut().despawn(body);
        assert_eq!(
            app.world_mut()
                .resource_mut::<Beds>()
                .held_in(&house, axe, now),
            1,
            "the axe went with the body"
        );
    }

    /// A fisher nobody is near lands its catch into the fish market by the
    /// clock, off the water nearest its work, and only with a rod there.
    #[test]
    fn a_fisher_nobody_is_near_lands_its_catch_with_a_rod_to_hand() {
        let salmon = rareicon_world::items::item::SALMON;
        let start = WorldTime::from_days(3.0);
        let fisher = rareicon_world::villagers::villagers()
            .iter()
            .find(|villager| {
                rareicon_world::villagers::gathers(villager.npc) == Some(Gathers::Fishes)
                    && villager.station.is_some_and(|station| {
                        rareicon_world::structures::house_at(station.at).is_some()
                            && nearest(
                                Gathers::Fishes,
                                station.at,
                                &Ground::default(),
                                start,
                                &HashSet::default(),
                            )
                            .is_some()
                    })
            })
            .expect("a fisher with water within reach of its work")
            .clone();
        let house = rareicon_world::structures::house_at(fisher.station.unwrap().at).unwrap();
        let (mut ground, mut beds) = (Ground::default(), Beds::default());
        let mut takings = Takings::default();
        let mut dice = crate::dice::Dice::default();
        let next = WorldTime::from_days(5.0);
        let rod = crate::tools::tool_for(Deed::Fish).expect("a rod row");
        assert_eq!(rod, rareicon_world::items::item::FISHING_ROD);
        while beds.take_one(&house, rod, start).is_some() {}
        let before = beds.held_in(&house, salmon, start);
        catch_up(
            &fisher,
            Gathers::Fishes,
            start,
            next,
            &mut ground,
            &mut beds,
            &mut takings,
            &mut dice,
        );
        assert_eq!(
            beds.held_in(&house, salmon, next),
            before,
            "fished with no rod"
        );
        beds.put_in_house(&house, rod, 1, start);
        catch_up(
            &fisher,
            Gathers::Fishes,
            start,
            next,
            &mut ground,
            &mut beds,
            &mut takings,
            &mut dice,
        );
        assert!(
            beds.held_in(&house, salmon, next) > before,
            "nothing landed"
        );
    }

    #[test]
    fn a_gatherer_works_with_the_tool_a_player_starts_with() {
        assert_eq!(
            crate::tools::tool_for(Deed::Chop),
            Some(rareicon_world::items::item::FELLING_AXE)
        );
        assert_eq!(
            crate::tools::tool_for(Deed::Mine),
            Some(rareicon_world::items::item::PICKAXE)
        );
    }
}
