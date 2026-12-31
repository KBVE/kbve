//! Where a body is going, apart from how it gets there.
//!
//! A mover -- a villager's day, a traveller's journey, a scout's beat --
//! decides where its body should be this tick and says so on [`Navigating`].
//! One system walks every body that was asked, by [`crate::walk::toward`]:
//! round what is in the way, in at a door, up a stair, aboard. A mover that
//! stops asking, because something else has the body now, stops it being
//! walked; nothing walks a body twice or toward a goal nobody holds any more.

use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::LocalTimeline;
use mmorpg_net::dim2::{Downed, Driven, Planted, Position, Soldier, Storey, Velocity, tick_of};
use rareicon_world::WorldTime;
use rareicon_world::villagers::Spot;
use rareicon_world::weather::Weather;

use crate::dormant::Dormant;
use crate::hours::Hours;
use crate::route::{Headway, Routes};
use crate::session::Fallen;

/// Where a body is to be walked, how, and at what pace, as asked on one tick;
/// and whether the last chase it was asked for stalled.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
#[require(Storey, Headway)]
pub struct Navigating {
    goal: Option<Spot>,
    pace: f32,
    asked: Option<u32>,
    way: Way,
    stalled: bool,
    /// Whom a close or a chase is after, if the asker named them: led to
    /// where they will be, and shared out round them with whoever else is.
    after: Option<Entity>,
}

/// How a body is walked to its goal.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Way {
    /// To stand at a spot: in at a door, up a stair, aboard, and held there
    /// once it has arrived. See [`crate::walk::toward`].
    #[default]
    Stand,
    /// After somebody, stopping `short` of them. See [`crate::walk::step_to`].
    Close { short: f32 },
    /// A creature `feet` wide over open country: round a house's whole
    /// footprint by a beast's route, never onto built ground, and stalled at
    /// whatever ends its leg.
    Roam { feet: f32 },
    /// On the wing, straight over whatever is below.
    Fly,
    /// A creature `feet` wide after its quarry, stopping `short` of it, by a
    /// beast's route spread on no more than `budget`: stalled where the way
    /// round is further than that.
    Chase { short: f32, feet: f32, budget: u32 },
}

impl Navigating {
    /// Where it was last asked to go, if anywhere.
    #[cfg(test)]
    pub fn goal(&self) -> Option<Spot> {
        self.goal
    }

    /// To stand at `goal`, at `pace` world units a second, this tick.
    pub fn ask(&mut self, goal: Spot, pace: f32, tick: u32) {
        *self = Navigating {
            goal: Some(goal),
            pace,
            asked: Some(tick),
            way: Way::Stand,
            stalled: false,
            after: None,
        };
    }

    /// After whatever is at `to`, stopping `short` of it, this tick.
    pub fn close(&mut self, to: Vec2, pace: f32, short: f32, tick: u32) {
        *self = Navigating {
            goal: Some(Spot {
                at: to,
                storey: Storey::GROUND,
            }),
            pace,
            asked: Some(tick),
            way: Way::Close { short },
            stalled: self.stalled,
            after: None,
        };
    }

    /// A creature `feet` wide across open country to `to`, this tick.
    pub fn roam(&mut self, to: Vec2, pace: f32, feet: f32, tick: u32) {
        self.close(to, pace, 0.0, tick);
        self.way = Way::Roam { feet };
    }

    /// A creature `feet` wide after whatever is at `to`, stopping `short` of
    /// it and going no further round than `budget`, this tick.
    pub fn chase(&mut self, to: Vec2, pace: f32, short: f32, feet: f32, budget: u32, tick: u32) {
        self.close(to, pace, short, tick);
        self.way = Way::Chase {
            short,
            feet,
            budget,
        };
    }

    /// On the wing to `to`, this tick.
    pub fn fly(&mut self, to: Vec2, pace: f32, tick: u32) {
        self.close(to, pace, 0.0, tick);
        self.way = Way::Fly;
    }

    /// The close or chase asked this tick is after `them`: aimed where they
    /// will be by the time it gets there rather than where they stand, which
    /// a body walking off from it has always left by then.
    pub fn after(&mut self, them: Entity) {
        self.after = Some(them);
    }

    /// Whether the last close it was walked by stopped getting anywhere, which
    /// the body that asked answers by its own lights; cleared by reading it.
    pub fn stalled(&mut self) -> bool {
        std::mem::take(&mut self.stalled)
    }
}

/// Deciding where, then walking there.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum NavSet {
    Decide,
    /// The last word on where a body goes, over whatever its day, job or
    /// errand decided: a villager running from a foe.
    Overrule,
    Walk,
}

/// The tick a mover asks on, and the world's hour.
#[derive(SystemParam)]
pub struct Asking<'w> {
    time: Res<'w, Time<Fixed>>,
    timeline: Option<Res<'w, LocalTimeline>>,
    hours: Option<Res<'w, Hours>>,
    held: Option<Res<'w, mmorpg_net::dim2::Now>>,
    sky: Option<Res<'w, mmorpg_net::dim2::Sky>>,
}

impl Asking<'_> {
    pub fn tick(&self) -> u32 {
        tick_of(self.timeline.as_deref(), &self.time)
    }

    /// The walk rule's clock, which `hours::advance` keeps the world's hour.
    pub fn now(&self) -> WorldTime {
        self.held
            .as_deref()
            .map(|now| now.0)
            .or_else(|| self.hours.as_deref().map(|hours| hours.0))
            .unwrap_or_default()
    }

    /// The weather the walk rule steps through.
    pub fn weather(&self) -> Weather {
        mmorpg_net::dim2::Sky::over(self.sky.as_deref(), self.now())
    }

    pub fn step(&self) -> f32 {
        self.time.delta_secs()
    }
}

pub struct NavPlugin;

impl Plugin for NavPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            FixedUpdate,
            (NavSet::Decide, NavSet::Overrule, NavSet::Walk).chain(),
        )
        .add_systems(
            FixedUpdate,
            (ride, share_out, navigate).chain().in_set(NavSet::Walk),
        );
    }
}

/// What walking a navigating body needs of it.
type Navigated = (
    (Entity, Has<Soldier>, Has<crate::movement::Footed>),
    &'static mut Navigating,
    Option<&'static mut crate::companions::Veering>,
    &'static mut Position,
    &'static mut Velocity,
    &'static mut Storey,
    &'static mut Headway,
);

/// Up, near somebody, and not mid-blow: anything else stands where it is.
type Walkable = (
    Without<Fallen>,
    Without<Downed>,
    Without<Dormant>,
    Without<Planted>,
);

/// A body the walker walks, and no player's but a general's, which only orders
/// move.
type Carried = (With<Navigating>, Or<(Without<Driven>, With<Soldier>)>);

/// Every body the walker walks that stands aboard, carried with its ship,
/// whether or not anybody asked it to go anywhere: standing at its place on
/// a deck is still going wherever the ship goes. Not one a player is
/// steering, whose own walk rule carries it.
fn ride(asking: Asking, mut aboard: Query<(&mut Position, &Storey), Carried>) {
    let now = asking.now();
    let then = WorldTime {
        elapsed: now.elapsed - f64::from(asking.step()),
    };
    for (mut at, storey) in &mut aboard {
        if *storey == Storey::ABOARD {
            at.0 = rareicon_world::structures::ride(at.0, Storey::ABOARD, then, now);
        }
    }
}

/// World units apart bodies given places round one goal stand: past the
/// crowd's reach, so they are not eased off their places and walked back on.
pub(crate) const STANDS_APART: f32 = crate::crowd::APART * 1.3;

/// World units apart bodies queue: further than a body at rest lets its place
/// get before it walks to it, so the line steps up as its head leaves.
const QUEUES_APART: f32 = rareicon_world::TILE_SIZE as f32;
const _: () = assert!(QUEUES_APART > mmorpg_net::dim2::LEAVES_STATION);

/// How near a door a body has its place in the queue there kept.
const JOINS_WITHIN: f32 = QUEUES_APART * 5.0;

/// Whether a place round `from` may be stood at: reached from it without
/// going through a wall, and on ground a body can stand on.
pub(crate) fn open_round(from: Vec2) -> impl Fn(Vec2) -> bool {
    move |place: Vec2| {
        !rareicon_world::route::blocked(from, place, &rareicon_world::route::Unknown)
            && rareicon_world::height::walkable(rareicon_world::chunk::world_to_tile(place))
    }
}

/// Bodies asked to one place this tick, each given a place of its own there:
/// round a spot they are all to stand at, in a line at a door or a stair none
/// of them stays at, or round a body they are all closing on, each on the
/// side it comes from. Left alone, every one of them
/// aims at one point and the crowd eases them off it, and a body eased off its
/// spot walks back onto it, for as long as they stand there.
fn share_out(
    asking: Asking,
    mut sharing: Local<SharingOut>,
    mut bodies: Query<(Entity, &mut Navigating, &Position, &Storey), Walkable>,
    quarries: Query<(&Position, &Velocity)>,
    kinds: Query<Staying>,
) {
    let tick = asking.tick();
    let SharingOut {
        standing,
        closing,
        rings,
        inwards,
        lines,
    } = &mut *sharing;
    // Kept from tick to tick with their groups emptied, so a crowd standing
    // round its spots allocates nothing; let go now and then of spots nobody
    // is sent to any more.
    if tick.is_multiple_of(256) {
        standing.retain(|_, group| !group.is_empty());
        closing.retain(|_, group| !group.is_empty());
        lines.retain(|key, _| standing.contains_key(key));
    }
    standing.values_mut().for_each(Vec::clear);
    closing.values_mut().for_each(Vec::clear);
    let stamp = rareicon_world::estate::stamp();
    if rings.len() > RINGS_KEPT {
        rings.clear();
        inwards.clear();
    }
    for (body, navigating, at, storey) in &bodies {
        let (Some(goal), Some(asked)) = (navigating.goal, navigating.asked) else {
            continue;
        };
        if asked != tick || *storey != Storey::GROUND {
            continue;
        }
        let key = (goal.at.x.to_bits(), goal.at.y.to_bits());
        match navigating.way {
            Way::Stand if goal.storey == Storey::GROUND => {
                standing.entry(key).or_default().push(body);
            }
            Way::Close { short } | Way::Chase { short, .. } if short > 0.0 => {
                let on = match navigating.after {
                    Some(them) => Closing::After(them),
                    None => Closing::At(key),
                };
                closing.entry(on).or_default().push((body, at.0));
            }
            _ => {}
        }
    }
    for (key, group) in standing.iter_mut() {
        if group.len() < 2 {
            continue;
        }
        // By who rather than by who is nearest, so a body keeps its place
        // from one tick to the next while the group does.
        group.sort();
        let spot = Vec2::new(f32::from_bits(key.0), f32::from_bits(key.1));
        let inward = match inwards.get(key) {
            Some((was, inward)) if *was == stamp => *inward,
            _ => {
                let inward = rareicon_world::structures::inward_at(spot);
                inwards.insert(*key, (stamp, inward));
                inward
            }
        };
        // A line behind somebody who stays never moves.
        let inward = inward.filter(|_| !group.iter().any(|body| kinds.get(*body).is_ok_and(stays)));
        if inward.is_some() {
            fall_in(lines.entry(*key).or_default(), group, |body| {
                bodies
                    .get(body)
                    .map_or(f32::INFINITY, |(_, _, at, _)| at.0.distance(spot))
            });
        }
        // The same spot and the same number standing round it are the same
        // places, worked out with a line apiece: kept until what is built
        // changes, rather than tried again every tick.
        let ring = (*key, group.len(), inward.is_some());
        let places = match rings.get(&ring) {
            Some((was, places)) if *was == stamp => places,
            _ => {
                use rareicon_world::arrival;
                let (n, open) = (group.len(), open_round(spot));
                let places = match inward {
                    Some(inward) => arrival::queue(spot, inward, n, QUEUES_APART, open),
                    None => arrival::ring(spot, n, STANDS_APART, open),
                };
                rings.insert(ring, (stamp, places));
                &rings[&ring].1
            }
        };
        for (body, place) in group.iter().copied().zip(places.iter().copied()) {
            if let Ok((_, mut navigating, ..)) = bodies.get_mut(body)
                && let Some(goal) = &mut navigating.goal
            {
                goal.at = place;
            }
        }
    }
    for (on, group) in closing.iter_mut() {
        let on = *on;
        if group.len() < 2 {
            continue;
        }
        group.sort_by_key(|(body, _)| *body);
        let Ok((_, first, ..)) = bodies.get(group[0].0) else {
            continue;
        };
        let to = match on {
            Closing::After(them) => quarries
                .get(them)
                .map(|(there, _)| there.0)
                .ok()
                .or(first.goal.map(|goal| goal.at)),
            Closing::At(key) => Some(Vec2::new(f32::from_bits(key.0), f32::from_bits(key.1))),
        };
        let Some(to) = to else {
            continue;
        };
        let (Way::Close { short } | Way::Chase { short, .. }) = first.way else {
            continue;
        };
        let from: Vec<Vec2> = group.iter().map(|(_, at)| *at).collect();
        let places =
            rareicon_world::arrival::surround(to, short, &from, STANDS_APART, open_round(to));
        for ((body, _), place) in group.iter().copied().zip(places) {
            let (Some(place), Ok((_, mut navigating, ..))) = (place, bodies.get_mut(body)) else {
                continue;
            };
            // Stopping on its place rather than short of it: the place is
            // already as far short of the quarry as it was to stop.
            navigating.goal = Some(Spot {
                at: place,
                storey: Storey::GROUND,
            });
            match &mut navigating.way {
                Way::Close { short } | Way::Chase { short, .. } => *short = 0.0,
                _ => {}
            }
        }
    }
    // Led after the sharing out, so a body's place round its quarry goes
    // where the quarry is going with it.
    for (_, mut navigating, at, storey) in &mut bodies {
        if navigating.asked != Some(tick) || *storey != Storey::GROUND {
            continue;
        }
        let (Some(them), Some(goal)) = (navigating.after, navigating.goal) else {
            continue;
        };
        let Ok((there, going)) = quarries.get(them) else {
            continue;
        };
        if going.0 == Vec2::ZERO || navigating.pace <= 0.0 {
            continue;
        }
        let ahead = (at.0.distance(goal.at) / navigating.pace).min(LEADS_AT_MOST);
        let led = goal.at + going.0 * ahead;
        if open_round(there.0)(led) {
            navigating.goal = Some(Spot { at: led, ..goal });
        }
    }
}

/// What says whether a body stays at the spot it is sent to.
type Staying = (
    Option<&'static crate::upkeep::Bound>,
    Has<crate::villagers::Lives>,
    Has<crate::squads::Posted>,
);

/// Whether a body keeps its spot by its hours, its beat or its wounds, rather
/// than leaving it once it has got what it came for.
fn stays((bound, lives, posted): (Option<&crate::upkeep::Bound>, bool, bool)) -> bool {
    bound.map_or(lives || posted, |bound| bound.stays())
}

/// `group`, sorted, put in the order it queues: those `line` already holds as
/// they came, then whoever has come up since, nearest first, then those still
/// on their way, so nobody far off has the head of it kept for them.
fn fall_in(line: &mut Vec<Entity>, group: &mut [Entity], away: impl Fn(Entity) -> f32) {
    line.retain(|body| group.binary_search(body).is_ok());
    let held = line.len();
    for body in group.iter().copied() {
        if !line[..held].contains(&body) && away(body) <= JOINS_WITHIN {
            line.push(body);
        }
    }
    line[held..].sort_by(|a, b| away(*a).total_cmp(&away(*b)));
    group.sort_by_key(|body| {
        line.iter()
            .position(|held| held == body)
            .unwrap_or(usize::MAX)
    });
}

/// What sharing out keeps from tick to tick: each spot's group and each
/// quarry's, emptied rather than dropped, the places round each spot, which
/// way is in at it, and who queues there in what order.
#[derive(Default)]
struct SharingOut {
    standing: HashMap<(u32, u32), Vec<Entity>>,
    closing: HashMap<Closing, Vec<(Entity, Vec2)>>,
    rings: HashMap<((u32, u32), usize, bool), Ring>,
    inwards: HashMap<(u32, u32), (rareicon_world::estate::Stamp, Option<Vec2>)>,
    lines: HashMap<(u32, u32), Vec<Entity>>,
}

/// The places round a spot for so many, and what was built when they were
/// worked out.
type Ring = (rareicon_world::estate::Stamp, Vec<Vec2>);

/// Spots' places kept before they are let go together.
const RINGS_KEPT: usize = 1024;

/// Seconds ahead a quarry is led at most: about as far as a body turns
/// round in, so a quarry that doubles back is not run past by much.
const LEADS_AT_MOST: f32 = 0.75;

/// What closers are grouped round: whom they are after where the asker
/// said, else the one point they were all sent at.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Closing {
    After(Entity),
    At((u32, u32)),
}

thread_local! {
    /// Each thread's scratch for what is round a body that veers.
    static NEARBY: std::cell::RefCell<Vec<(Vec2, Vec2)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What every body steps by this tick.
#[derive(Clone, Copy)]
struct Stepping<'a> {
    tick: u32,
    now: WorldTime,
    weather: Weather,
    step: f32,
    footing: &'a crate::ground::Footing<'a, 'a>,
    routes: &'a Routes,
    narrow: Option<&'a crate::crowd::Narrow>,
}

/// Every body asked this tick, a step toward where it was asked. Each is
/// stepped apart from the others, so on as many threads as there are: they
/// share only the routes, which take that.
fn navigate(
    asking: Asking,
    footing: crate::ground::Footing,
    routes: Res<Routes>,
    narrow: Option<Res<crate::crowd::Narrow>>,
    mut bodies: Query<Navigated, Walkable>,
) {
    let by = Stepping {
        tick: asking.tick(),
        now: asking.now(),
        weather: asking.weather(),
        step: asking.step(),
        footing: &footing,
        routes: &routes,
        narrow: narrow.as_deref(),
    };
    bodies
        .par_iter_mut()
        .for_each(|body| NEARBY.with_borrow_mut(|nearby| step_one(body, by, nearby)));
}

fn step_one(
    (
        (body, soldier, footed),
        mut navigating,
        mut veering,
        mut at,
        mut velocity,
        mut storey,
        mut headway,
    ): bevy::ecs::query::QueryItem<'_, '_, Navigated>,
    by: Stepping,
    nearby: &mut Vec<(Vec2, Vec2)>,
) {
    let Stepping {
        tick,
        now,
        weather,
        step,
        footing,
        routes,
        narrow,
    } = by;
    // Not aboard: what stands below a deck is no stone on it.
    let veer = veering
        .as_deref_mut()
        .filter(|_| *storey != Storey::ABOARD)
        .map(|veering| (veering, nearby));
    let (Some(goal), Some(asked)) = (navigating.goal, navigating.asked) else {
        return;
    };
    if asked != tick {
        return;
    }
    if !footed
        && *storey != Storey::ABOARD
        && !matches!(navigating.way, Way::Fly)
        && routes.waits_for_ground(at.0)
    {
        return;
    }
    // Soldiers in their hundreds lean apart as they go; anybody else is
    // only eased out of whoever it stands in.
    let room = match (soldier, narrow) {
        (true, Some(narrow)) => narrow.room(at.0, *storey, body),
        _ => Vec2::ZERO,
    };
    match navigating.way {
        Way::Stand => crate::walk::toward(
            goal,
            navigating.pace,
            (now, weather, room),
            step,
            footing,
            routes,
            (at, velocity, storey, headway),
            veer,
        ),
        Way::Roam { feet } => {
            if !roam(
                goal.at,
                navigating.pace,
                feet,
                (step, now, weather),
                (&mut at, &mut velocity),
                footing,
                routes,
            ) {
                navigating.stalled = true;
            }
        }
        Way::Chase {
            short,
            feet,
            budget,
        } => {
            let quarry = Quarry {
                to: goal.at,
                short,
                feet,
                budget,
            };
            if !chase(
                quarry,
                navigating.pace,
                (step, now, weather),
                (&mut at, &mut velocity),
                footing,
                routes,
            ) {
                navigating.stalled = true;
            }
        }
        Way::Fly => {
            let toward = goal.at - at.0;
            let away = toward.length();
            if away > 0.0 {
                crate::walk::head(&mut velocity, toward / away * navigating.pace);
                at.0 += (velocity.0 * step).clamp_length_max(away);
            }
        }
        Way::Close { short } => {
            let steps = crate::walk::Steps {
                speed: navigating.pace,
                short,
                now,
                weather,
                step,
                room,
            };
            let body = (&mut *at, &mut velocity, Some(&mut storey), &mut *headway);
            if !crate::walk::step_to(goal.at, steps, footing, routes, body, veer) {
                navigating.stalled = true;
            }
        }
    }
}

/// What a creature on the ground at `at` walks at in `weather`, as a share
/// of its pace.
fn wading(at: Vec2, weather: Weather) -> f32 {
    rareicon_world::wade::pace_share(at, Storey::GROUND, weather)
}

/// Who a creature is after, how far short of it it stops, how wide it is,
/// and how far round it will go.
struct Quarry {
    to: Vec2,
    short: f32,
    feet: f32,
    budget: u32,
}

/// One step of a creature after its quarry, stopped short inside its reach.
/// False, without a step, where the way round is further than it will go.
fn chase(
    quarry: Quarry,
    pace: f32,
    (step, now, weather): (f32, WorldTime, Weather),
    (at, velocity): (&mut Mut<Position>, &mut Mut<Velocity>),
    footing: &crate::ground::Footing,
    routes: &Routes,
) -> bool {
    use rareicon_world::route::{Unknown, Walker, blocked};
    let toward = quarry.to - at.0;
    let away = toward.length();
    let straight = toward.normalize_or_zero();
    let here = at.0;
    let heading = match blocked(here, quarry.to, &Unknown) {
        false => straight,
        true => match routes.field_for(
            rareicon_world::chunk::world_to_tile(quarry.to),
            quarry.budget,
            Walker::Beast,
            |field| field.reach(here).map(|_| field.ahead(here, quarry.feet)),
        ) {
            None => straight,
            Some(None) => {
                crate::walk::head(velocity, Vec2::ZERO);
                return false;
            }
            Some(Some(ahead)) => ahead.unwrap_or(straight),
        },
    };
    crate::walk::head(velocity, heading * pace * wading(at.0, weather));
    let by = (velocity.0 * step).clamp_length_max((away - quarry.short).max(0.0));
    let slid = crate::route::stride_seen(at.0, by, rareicon_world::view::DRAWN, None).0;
    let slid = rareicon_world::structures::keep_out(slid, quarry.feet);
    // A raised leaf is no ground for a beast either.
    let slid = rareicon_world::bridge::clear(slid, quarry.feet, Some(now));
    let clear = rareicon_world::props::clear_of_props(slid, quarry.feet, footing);
    let clear = footing.clear_of_goods(clear, quarry.feet);
    if rareicon_world::fauna::founders(at.0, clear) {
        crate::walk::head(velocity, Vec2::ZERO);
        return false;
    }
    at.0 = clear;
    true
}

/// The share of its stride a creature has to make for the leg to go on.
const LEAST_STRIDE: f32 = 0.25;

/// One step of a creature `feet` wide toward `to`: straight where nothing is
/// in the way, by a beast's route where something is, out of anything built
/// and off a trunk. False where the step was cut short: up against something,
/// or about to step onto built ground, which ends a creature's leg.
fn roam(
    to: Vec2,
    pace: f32,
    feet: f32,
    (step, now, weather): (f32, WorldTime, Weather),
    (at, velocity): (&mut Mut<Position>, &mut Mut<Velocity>),
    footing: &crate::ground::Footing,
    routes: &Routes,
) -> bool {
    use rareicon_world::route::{Unknown, Walker, blocked, budget};
    let toward = to - at.0;
    let away = toward.length();
    if away <= 0.0 {
        return true;
    }
    let straight = toward / away;
    let here = at.0;
    let heading = match blocked(here, to, &Unknown) {
        true => match routes.field_for(
            rareicon_world::chunk::world_to_tile(to),
            budget(here, to, &Unknown),
            Walker::Beast,
            |field| (field.ahead(here, feet), field.reach(here)),
        ) {
            None => straight,
            Some(led) => match led {
                (Some(heading), _) => heading,
                // As near a goal in rock as the way goes: straight on from
                // here only presses into the rock, walking on the spot.
                (None, Some(cost)) if cost > 0 => {
                    crate::walk::head(velocity, Vec2::ZERO);
                    return false;
                }
                (None, _) => straight,
            },
        },
        false => straight,
    };
    crate::walk::head(velocity, heading * pace * wading(at.0, weather));
    let by = (velocity.0 * step).clamp_length_max(away);
    let slid = crate::route::stride_seen(at.0, by, rareicon_world::view::DRAWN, None).0;
    let slid = rareicon_world::structures::keep_out(slid, feet);
    let slid = rareicon_world::bridge::clear(slid, feet, Some(now));
    let clear = rareicon_world::props::clear_of_props(slid, feet, footing);
    let clear = footing.clear_of_goods(clear, feet);
    let clear = match rareicon_world::fauna::strays(at.0, clear)
        || rareicon_world::fauna::founders(at.0, clear)
    {
        true => at.0,
        false => clear,
    };
    // Pressed on rock it still slides by hundredths of a pixel, never nought.
    let cut = slid.distance(at.0) < by.length() * LEAST_STRIDE || clear != slid;
    at.0 = clear;
    !cut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn an_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.5)))
            .add_plugins(NavPlugin);
        app
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.world_mut().run_schedule(FixedFirst);
        app.world_mut().run_schedule(FixedUpdate);
    }

    fn body(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Navigating::default(),
                Position(at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ))
            .id()
    }

    /// A walkable tile as deep as a wader goes, off any deck.
    fn deep_water() -> Vec2 {
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * rareicon_world::chunk::TILE_SIZE as f32;
        (0..400)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |y| {
                    (-ring..=ring)
                        .filter(move |x| x.abs() == ring || y.abs() == ring)
                        .map(move |x| IVec2::new(x, y) * 3)
                })
            })
            .find(|tile| {
                rareicon_world::height::walkable(*tile)
                    && rareicon_world::wade::depth(*tile) == 1.0
                    && !rareicon_world::bridge::on_deck(centre(*tile))
            })
            .map(centre)
            .expect("a pond near the origin")
    }

    /// Every way a body is walked -- stood at a spot, closing on one, roaming
    /// -- goes at the wading share in deep water, as a player's keys do.
    #[test]
    fn every_walker_wades_at_the_share_a_player_does() {
        #[derive(Resource)]
        struct Wanted(Vec2);
        const PACE: f32 = 30.0;
        let deep = deep_water();
        let wading = rareicon_world::rule::Rule::Wading.share().less;
        assert!(wading < 1.0);

        let mut app = an_app();
        app.insert_resource(Wanted(Vec2::new(64.0, 0.0)))
            .add_systems(
                FixedUpdate,
                (|asking: Asking,
                  wanted: Res<Wanted>,
                  mut bodies: Query<(&mut Navigating, &Position, &Name)>| {
                    for (mut navigating, at, way) in &mut bodies {
                        let to = at.0 + wanted.0;
                        match way.as_str() {
                            "stand" => navigating.ask(
                                Spot {
                                    at: to,
                                    storey: Storey::GROUND,
                                },
                                PACE,
                                asking.tick(),
                            ),
                            "close" => navigating.close(to, PACE, 0.0, asking.tick()),
                            "chase" => navigating.chase(to, PACE, 0.0, 4.0, 64, asking.tick()),
                            _ => navigating.roam(to, PACE, 4.0, asking.tick()),
                        }
                    }
                })
                .in_set(NavSet::Decide),
            );
        let walkers: Vec<Entity> = ["stand", "close", "roam", "chase"]
            .into_iter()
            .map(|way| {
                let walker = body(&mut app, deep);
                app.world_mut().entity_mut(walker).insert(Name::new(way));
                walker
            })
            .collect();
        tick(&mut app);
        for walker in walkers {
            let going = app.world().get::<Velocity>(walker).unwrap().0.length();
            let way = app.world().get::<Name>(walker).unwrap().as_str().to_owned();
            assert!(
                (going - PACE * wading).abs() < 1e-3,
                "{way} went {going} in deep water"
            );
        }

        use lightyear::input::native::prelude::ActionState;
        use mmorpg_net::dim2::{MoveIntent, PlayerInput, WALK_SPEED, walk};
        let mut keys = App::new();
        keys.add_plugins(MinimalPlugins)
            .add_systems(Update, walk::<(), ()>);
        let player = keys
            .world_mut()
            .spawn((
                ActionState(PlayerInput::Move(MoveIntent {
                    right: true,
                    ..default()
                })),
                Position(deep),
                Velocity(Vec2::ZERO),
            ))
            .id();
        keys.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        keys.update();
        let going = keys.world().get::<Velocity>(player).unwrap().0.length();
        assert!(
            (going - WALK_SPEED * wading).abs() < 1e-3,
            "a player went {going}"
        );
    }

    /// Asked every tick, a body walks; no longer asked, it stops where it is,
    /// however far its last goal was.
    #[test]
    fn a_body_is_walked_only_while_somebody_asks() {
        #[derive(Resource)]
        struct Wanted(Option<Vec2>);
        let mut app = an_app();
        let from = Vec2::new(904.0, -3720.0 - 7.0 * 16.0);
        let goal = from - Vec2::new(0.0, 160.0);
        app.insert_resource(Wanted(Some(goal))).add_systems(
            FixedUpdate,
            (|asking: Asking, wanted: Res<Wanted>, mut bodies: Query<&mut Navigating>| {
                let Some(at) = wanted.0 else {
                    return;
                };
                for mut navigating in &mut bodies {
                    navigating.ask(
                        Spot {
                            at,
                            storey: Storey::GROUND,
                        },
                        30.0,
                        asking.tick(),
                    );
                }
            })
            .in_set(NavSet::Decide),
        );
        let walker = body(&mut app, from);
        for _ in 0..30 {
            tick(&mut app);
        }
        let walked = app.world().get::<Position>(walker).unwrap().0;
        assert!(walked.distance(from) > 10.0, "never set off");

        app.insert_resource(Wanted(None));
        for _ in 0..30 {
            tick(&mut app);
        }
        let stood = app.world().get::<Position>(walker).unwrap().0;
        assert_eq!(stood, walked, "walked on with nobody asking");
    }

    /// Five asked to one spot each stand at a place of their own there,
    /// clear of one another, and hold still once they are on it.
    #[test]
    fn a_crowd_asked_to_one_spot_stands_round_it() {
        #[derive(Resource)]
        struct Wanted(Vec2);
        let mut app = an_app();
        app.add_plugins(crate::crowd::CrowdPlugin);
        let from = Vec2::new(904.0, -3720.0 - 7.0 * 16.0);
        let spot = from - Vec2::new(0.0, 120.0);
        app.insert_resource(Wanted(spot)).add_systems(
            FixedUpdate,
            (|asking: Asking, wanted: Res<Wanted>, mut bodies: Query<&mut Navigating>| {
                for mut navigating in &mut bodies {
                    let goal = Spot {
                        at: wanted.0,
                        storey: Storey::GROUND,
                    };
                    navigating.ask(goal, 30.0, asking.tick());
                }
            })
            .in_set(NavSet::Decide),
        );
        let crowd: Vec<Entity> = (0..5)
            .map(|n| body(&mut app, from + Vec2::new(n as f32 * 4.0, 0.0)))
            .collect();
        let tick_all = |app: &mut App| {
            tick(app);
            app.world_mut().run_schedule(FixedPostUpdate);
        };
        for _ in 0..300 {
            tick_all(&mut app);
        }
        let stood: Vec<Vec2> = crowd
            .iter()
            .map(|body| app.world().get::<Position>(*body).unwrap().0)
            .collect();
        for (n, one) in stood.iter().enumerate() {
            assert!(one.distance(spot) < STANDS_APART * 2.5, "never got there");
            for other in &stood[n + 1..] {
                assert!(
                    one.distance(*other) > crate::crowd::APART,
                    "standing in one another"
                );
            }
        }
        for _ in 0..30 {
            tick_all(&mut app);
        }
        for (body, was) in crowd.iter().zip(&stood) {
            let now = app.world().get::<Position>(*body).unwrap().0;
            assert!(now.distance(*was) < 0.5, "still shuffling");
        }
    }

    /// A house's door with room for a line before it, every body asked there
    /// every tick: the tile inside it, and which way is in.
    fn a_door(app: &mut App) -> (Vec2, Vec2) {
        #[derive(Resource)]
        struct Door(Vec2);
        let (door, inward) = rareicon_world::structures::houses()
            .filter_map(|house| {
                let tile = house.corner + house.plan.entrance()?.tile;
                let door = (tile.as_vec2() + 0.5) * rareicon_world::TILE_SIZE as f32;
                Some((door, rareicon_world::structures::inward_at(door)?))
            })
            .find(|(door, inward)| {
                (1..4).all(|back| open_round(*door)(*door - *inward * QUEUES_APART * back as f32))
            })
            .expect("a door with room before it");
        app.insert_resource(Door(door)).add_systems(
            FixedUpdate,
            (|asking: Asking, door: Res<Door>, mut bodies: Query<&mut Navigating>| {
                for mut navigating in &mut bodies {
                    let goal = Spot {
                        at: door.0,
                        storey: Storey::GROUND,
                    };
                    navigating.ask(goal, 30.0, asking.tick());
                }
            })
            .in_set(NavSet::Decide),
        );
        (door, inward)
    }

    fn sent_to(app: &App, body: Entity) -> Vec2 {
        let navigating = app.world().get::<Navigating>(body).unwrap();
        navigating.goal().expect("it was asked").at
    }

    /// Four asked to a door line up back from it in the order they came, and
    /// one who comes up late stays last however near it gets.
    #[test]
    fn a_crowd_asked_to_a_door_queues_back_from_it() {
        let mut app = an_app();
        let (door, inward) = a_door(&mut app);
        let late = body(&mut app, door - inward * JOINS_WITHIN * 2.0);
        let mut queue: Vec<Entity> = (1..4)
            .rev()
            .map(|back| body(&mut app, door - inward * QUEUES_APART * back as f32))
            .collect();
        queue.reverse();
        queue.push(late);
        let lined_up = |app: &App, when: &str| {
            for (back, one) in queue.iter().enumerate() {
                let place = door - inward * QUEUES_APART * back as f32;
                let sent = sent_to(app, *one);
                assert!(sent.distance(place) < 0.1, "{when}: {back} sent to {sent}");
            }
        };
        tick(&mut app);
        lined_up(&app, "at first");
        app.world_mut().get_mut::<Position>(late).unwrap().0 = door;
        tick(&mut app);
        lined_up(&app, "with the late one at the door");
    }

    /// Three sent to a door, the first as `first` has it and the rest there
    /// for drinks: whether they line up there rather than ring it.
    fn three_queue(first: impl Bundle) -> bool {
        use crate::upkeep::Bound;
        use rareicon_world::settlement::Offer;
        let mut app = an_app();
        let (door, inward) = a_door(&mut app);
        let crowd: Vec<Entity> = (1..4)
            .map(|back| body(&mut app, door - inward * QUEUES_APART * back as f32))
            .collect();
        for one in &crowd[1..] {
            let bound = Bound::at_door(door, Offer::Storage);
            app.world_mut().entity_mut(*one).insert(bound);
        }
        app.world_mut().entity_mut(crowd[0]).insert(first);
        tick(&mut app);
        let ring = rareicon_world::arrival::ring(door, 3, STANDS_APART, open_round(door));
        let rings = crowd.iter().all(|one| ring.contains(&sent_to(&app, *one)));
        let lined = (0..3).all(|back| {
            let place = door - inward * QUEUES_APART * back as f32;
            crowd
                .iter()
                .any(|one| sent_to(&app, *one).distance(place) < 0.1)
        });
        assert!(rings != lined, "neither a ring nor a line");
        lined
    }

    /// Those in for drinks line up, but nobody is lined up behind a villager
    /// on an errand or one being mended, who keep the head of the line.
    #[test]
    fn nobody_queues_behind_one_who_stays() {
        use crate::upkeep::Bound;
        use rareicon_world::settlement::Offer;
        assert!(three_queue(Bound::at_door(Vec2::ZERO, Offer::Storage)));
        let villager = rareicon_world::villagers::villagers()[0].clone();
        assert!(!three_queue(crate::villagers::Lives(villager)));
        assert!(!three_queue(Bound::at_door(Vec2::ZERO, Offer::Healing)));
    }

    /// Ticks a chaser takes to come within reach of a quarry walking across
    /// its way, leading the quarry or not.
    fn catches(leads: bool) -> usize {
        #[derive(Resource)]
        struct Chase {
            quarry: Entity,
            leads: bool,
        }
        let mut app = an_app();
        let from = Vec2::new(904.0, -3720.0 - 7.0 * 16.0);
        let quarry = app
            .world_mut()
            .spawn((
                Position(from + Vec2::new(-40.0, -100.0)),
                Velocity(Vec2::X * 24.0),
            ))
            .id();
        let chaser = body(&mut app, from);
        app.insert_resource(Chase { quarry, leads }).add_systems(
            FixedUpdate,
            (|asking: Asking,
              chase: Res<Chase>,
              mut quarries: Query<(&mut Position, &Velocity), Without<Navigating>>,
              mut bodies: Query<&mut Navigating>| {
                let Ok((mut there, going)) = quarries.get_mut(chase.quarry) else {
                    return;
                };
                there.0 += going.0 * asking.step();
                for mut navigating in &mut bodies {
                    navigating.close(there.0, 40.0, 8.0, asking.tick());
                    if chase.leads {
                        navigating.after(chase.quarry);
                    }
                }
            })
            .in_set(NavSet::Decide),
        );
        for ticks in 0..600 {
            tick(&mut app);
            let at = app.world().get::<Position>(chaser).unwrap().0;
            let there = app.world().get::<Position>(quarry).unwrap().0;
            if at.distance(there) <= 12.0 {
                return ticks;
            }
        }
        usize::MAX
    }

    /// Led to where it is going, a quarry walking across is caught sooner
    /// than by walking at where it stands each tick.
    #[test]
    fn a_quarry_walking_off_is_led() {
        let led = catches(true);
        let trailed = catches(false);
        assert!(led < usize::MAX, "never caught");
        assert!(led < trailed, "led {led} ticks against {trailed} trailing");
    }

    /// A leg ending in rock leaves its last tiles beside the rock as cheap as
    /// the field goes. Walked from one of them, a slime dithered across their
    /// edge for as long as it was asked, its art flipping left and right; it
    /// goes as near as it can and the leg is given up.
    #[test]
    fn a_leg_into_rock_is_given_up_rather_than_dithered_on() {
        #[derive(Resource)]
        struct Wanted(Vec2);
        let mut app = an_app();
        let goal = Vec2::new(-1423.3374, 986.99316);
        assert!(!rareicon_world::walkable(
            rareicon_world::chunk::world_to_tile(goal)
        ));
        app.insert_resource(Wanted(goal)).add_systems(
            FixedUpdate,
            (|asking: Asking, wanted: Res<Wanted>, mut bodies: Query<&mut Navigating>| {
                for mut navigating in &mut bodies {
                    navigating.roam(wanted.0, 22.0, 5.0, asking.tick());
                }
            })
            .in_set(NavSet::Decide),
        );
        let walker = body(&mut app, Vec2::new(-1407.3204, 1007.6896));
        let mut was = Vec2::ZERO;
        let mut turned = 0;
        let mut stalled = false;
        for _ in 0..60 {
            tick(&mut app);
            let going = app.world().get::<Velocity>(walker).unwrap().0;
            turned += usize::from(going.dot(was) < 0.0);
            was = going;
            stalled |= app
                .world_mut()
                .get_mut::<Navigating>(walker)
                .unwrap()
                .stalled();
        }
        assert!(turned < 3, "turned back {turned} times in two seconds");
        assert!(stalled, "never gave the leg up");
    }
}
