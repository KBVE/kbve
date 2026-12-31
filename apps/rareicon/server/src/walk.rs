//! A body walking itself to where the simulation has it mean to be, by the
//! way a companion walks to its place: by the router round what is in the way,
//! in at a door, up a stair, and between places by the roads. Villagers,
//! squads and troopers all walk by it.

use bevy::prelude::*;
use mmorpg_net::dim2::{
    FEET, Gait, HOLDS_STATION, LEAVES_STATION, Now, Position, Storey, Velocity,
};
use rareicon_world::WorldTime;
use rareicon_world::villagers::Spot;

use crate::ground::Footing;
use crate::route::{Headway, Routes};

/// How far a body may stand from where its [`Gait`] says before it is sent a
/// new one, in world pixels: under a third of a tile, less than a client draws
/// a step of.
const KEEPS_PACE: f32 = 1.5;

/// A body the server walks by itself, sent as a [`Gait`] rather than a
/// position every tick, and where it stood a tick ago, which is how fast it
/// is really going.
#[derive(Component, Default)]
pub(crate) struct Paced {
    was: Option<Vec2>,
}

pub struct PacePlugin;

impl Plugin for PacePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedPostUpdate, pace);
    }
}

/// Every paced body's gait, kept true to where the body is: a new one only
/// when the body has strayed from the last, set off at the pace it really
/// went this tick -- not its velocity, which a wall or a stride's clamp can
/// leave saying more than it moved, and a sleeping body still says.
fn pace(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    now: Option<Res<Now>>,
    mut bodies: Query<(Entity, &Position, &mut Paced, Option<&mut Gait>)>,
) {
    let now = now.map_or_else(Default::default, |now| now.0);
    let step = time.delta_secs();
    for (body, at, mut paced, gait) in &mut bodies {
        let went = match (paced.was, step > 0.0) {
            (Some(was), true) => (at.0 - was) / step,
            _ => Vec2::ZERO,
        };
        paced.was = Some(at.0);
        let fresh = Gait {
            from: at.0,
            velocity: went,
            since: now.elapsed,
        };
        match gait {
            None => {
                commands.entity(body).insert(fresh);
            }
            Some(mut gait) => {
                if gait.at(now).distance(at.0) > KEEPS_PACE {
                    *gait = fresh;
                }
            }
        }
    }
}

/// How far a heading may drift, in world pixels a second, before it is worth
/// telling anybody: a body's velocity is sent to every client that sees it
/// each time it is written, and a walker recomputed its heading every tick.
const STEADY: f32 = 0.5;

/// Sets `velocity` to `to` when that is news: a stop, a start, or a turn or a
/// change of pace past [`STEADY`]. Written only then, so a body walking on or
/// standing still is not sent again every tick.
pub(crate) fn head<V: std::ops::DerefMut<Target = Velocity>>(velocity: &mut V, to: Vec2) {
    let was = velocity.0;
    let news = match to == Vec2::ZERO || was == Vec2::ZERO {
        true => was != to,
        false => was.distance(to) > STEADY,
    };
    if news {
        velocity.0 = to;
    }
}

/// What walking needs of a body.
pub type Walker<'a> = (
    Mut<'a, Position>,
    Mut<'a, Velocity>,
    Mut<'a, Storey>,
    Mut<'a, Headway>,
);

/// A body's own steering round stones and trunks, if it keeps any, and the
/// scratch it looks about with.
pub(crate) type Veer<'a> = Option<(
    &'a mut crate::companions::Veering,
    &'a mut Vec<(Vec2, Vec2)>,
)>;

/// One fixed step of `body` toward `goal` at `speed` world pixels a second.
#[allow(clippy::too_many_arguments)]
pub fn toward(
    goal: Spot,
    speed: f32,
    (now, weather, room): (WorldTime, rareicon_world::weather::Weather, Vec2),
    step: f32,
    footing: &Footing,
    routes: &Routes,
    body: Walker,
    veer: Veer,
) {
    let (mut at, mut velocity, mut storey, mut headway) = body;
    if velocity.0 == Vec2::ZERO
        && *storey == goal.storey
        && *storey != Storey::ABOARD
        && at.0.distance(goal.at) <= LEAVES_STATION
    {
        headway.after(None);
        headway.rest();
        return;
    }
    let toward = match *storey == Storey::GROUND {
        true => rareicon_world::journey::waypoint(at.0, goal.at),
        false => None,
    }
    .unwrap_or_else(|| {
        rareicon_world::structures::way_to_on(at.0, *storey, goal.at, goal.at, goal.storey, now)
    });
    let away = toward.distance(at.0);
    // Between the two marks it goes on doing what it was, which is what
    // stops somebody on the threshold of their spot shuffling.
    let should = match velocity.0 != Vec2::ZERO {
        true => away > HOLDS_STATION,
        false => away > LEAVES_STATION,
    };
    headway.after(None);
    if !should || headway.given_up(toward, now) {
        velocity.set_if_neq(Velocity(Vec2::ZERO));
        headway.rest();
        return;
    }
    let steps = Steps {
        speed,
        short: 0.0,
        now,
        weather,
        step,
        room,
    };
    let body = (&mut *at, &mut velocity, Some(&mut storey), &mut *headway);
    if !step_to(toward, steps, footing, routes, body, veer) {
        headway.give_up(toward, now);
    }
}

/// How a body steps: its pace, how far short of where it is going it stops,
/// and the clock it steps by.
#[derive(Clone, Copy)]
pub(crate) struct Steps {
    pub speed: f32,
    pub short: f32,
    pub now: WorldTime,
    pub weather: rareicon_world::weather::Weather,
    pub step: f32,
    /// Which way it leans to keep clear of those near it, from
    /// [`crate::crowd::Narrow::room`]: zero for a body that does not.
    pub room: Vec2,
}

/// The share of its pace a walker gives to leaning out of the way when
/// pressed hard by those near it.
const GIVES_WAY: f32 = 0.6;

/// World units from its goal inside which a walker leans less and less, so
/// it still comes onto a place beside another's.
const SETTLES: f32 = crate::crowd::APART * 2.0;

fn settling(away: f32) -> f32 {
    (away / SETTLES).clamp(0.0, 1.0)
}

/// `heading` turned by `lean`, at the same pace. Only the part of the lean
/// across the way is taken: one held back by whoever is ahead of it slowed
/// until it was taken to be stuck, and gave its place up.
fn leaned(heading: Vec2, lean: Vec2) -> Vec2 {
    let pace = heading.length();
    if lean == Vec2::ZERO || pace == 0.0 {
        return heading;
    }
    let way = heading / pace;
    let across = lean - way * lean.dot(way);
    (way + across * GIVES_WAY).normalize_or(way) * pace
}

/// What a step moves of a body. A body with no [`Storey`] keeps to the ground.
pub(crate) type Stepping<'a, 'b> = (
    &'b mut Position,
    &'b mut Mut<'a, Velocity>,
    Option<&'b mut Mut<'a, Storey>>,
    &'b mut Headway,
);

/// One fixed step of a body toward `to`, by the one rule every walker the
/// server moves keeps, whatever it walks for: round what is in the way by
/// the router, along a cliff, up a stair, clear of a stone. A chase and a beat
/// walked by two rules snapped a body between them each time it turned from
/// one to the other. False, standing, once it has stopped getting anywhere
/// and its one [`Headway::retries`] is spent, which the walker answers by its
/// own lights.
pub(crate) fn step_to(
    to: Vec2,
    steps: Steps,
    footing: &Footing,
    routes: &Routes,
    (at, velocity, storey, headway): Stepping,
    veer: Veer,
) -> bool {
    let on = storey.as_deref().map_or(Storey::GROUND, |storey| **storey);
    if headway.stuck(at.0) && !headway.retries(at.0, on, to) {
        velocity.set_if_neq(Velocity(Vec2::ZERO));
        return false;
    }
    let straight = routes.heading_on(at.0, on, to, headway)
        * steps.speed
        * rareicon_world::wade::pace_share(at.0, on, steps.weather);
    // Round a stone or a trunk in the way, for a body that steers round them.
    let heading = match veer {
        Some((veering, nearby)) => {
            veering.round_props(at.0, straight, to.distance(at.0), footing, nearby)
        }
        None => straight,
    };
    let heading = leaned(heading, steps.room * settling(to.distance(at.0)));
    head(velocity, heading);
    let room = (to.distance(at.0) - steps.short).max(0.0);
    let (stepped, stood_on) = headway.stride(
        at.0,
        (velocity.0 * steps.step).clamp_length_max(room),
        to,
        storey.is_some().then_some((steps.now, on)),
    );
    at.0 = match stood_on == Storey::ABOARD {
        true => stepped,
        false => footing.clear_of_goods(
            rareicon_world::props::clear_of_props(stepped, FEET, footing),
            FEET,
        ),
    };
    if let Some(storey) = storey {
        storey.set_if_neq(rareicon_world::structures::stands_on(at.0, stood_on));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lean_turns_a_walker_aside_but_never_slows_or_turns_it_back() {
        let heading = Vec2::new(30.0, 0.0);
        let aside = leaned(heading, Vec2::new(0.0, 1.0));
        assert!((aside.length() - 30.0).abs() < 1e-3);
        assert!(aside.y > 0.0 && aside.x > 0.0);
        let behind = leaned(heading, Vec2::new(-1.0, 0.0));
        assert!((behind - heading).length() < 1e-3, "{behind}");
        assert_eq!(leaned(Vec2::ZERO, Vec2::X), Vec2::ZERO);
    }

    /// A body walking straight keeps the one gait it set off on; a turn
    /// gives it a new one from where it turned.
    #[test]
    fn a_straight_walk_is_one_gait_and_a_turn_another() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .insert_resource(Now(rareicon_world::WorldTime::default()))
            .add_systems(FixedPostUpdate, pace);
        let step = 1.0 / 30.0;
        let body = app
            .world_mut()
            .spawn((Position(Vec2::new(100.0, 100.0)), Paced::default()))
            .id();
        let walk = |app: &mut App, by: Vec2| {
            app.world_mut().get_mut::<Position>(body).unwrap().0 += by;
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().resource_mut::<Now>().0.elapsed += f64::from(step);
            app.world_mut().run_schedule(FixedPostUpdate);
            app.world_mut().flush();
            *app.world().get::<Gait>(body).unwrap()
        };
        walk(&mut app, Vec2::ZERO);
        // Setting off is a stray from standing still, sent once it shows.
        let set_off = (0..3)
            .map(|_| walk(&mut app, Vec2::new(1.0, 0.0)))
            .last()
            .unwrap();
        assert!(set_off.velocity.x > 0.0, "it never set off");
        for _ in 0..60 {
            assert_eq!(
                walk(&mut app, Vec2::new(1.0, 0.0)),
                set_off,
                "a straight walk was sent again"
            );
        }
        let turned = (0..3)
            .map(|_| walk(&mut app, Vec2::new(0.0, 1.0)))
            .last()
            .unwrap();
        assert_ne!(turned, set_off, "a turn was never sent");
        let at = app.world().get::<Position>(body).unwrap().0;
        let now = app.world().resource::<Now>().0;
        assert!(turned.at(now).distance(at) <= KEEPS_PACE);
    }

    /// A heading is written only when it is news: a stop, a start, or a turn
    /// past [`STEADY`]; so a body walking on is not sent again every tick.
    #[test]
    fn a_heading_is_written_only_when_it_is_news() {
        let mut world = World::new();
        let body = world.spawn(Velocity(Vec2::new(40.0, 0.0))).id();
        world.clear_trackers();
        let mut moved = |to: Vec2| {
            let mut velocity = world.get_mut::<Velocity>(body).unwrap();
            head(&mut velocity, to);
            let changed = velocity.is_changed();
            world.clear_trackers();
            changed
        };
        assert!(!moved(Vec2::new(40.2, 0.1)), "a drift was sent");
        assert!(moved(Vec2::new(0.0, 40.0)), "a turn was not");
        assert!(moved(Vec2::ZERO), "a stop was not");
        assert!(!moved(Vec2::ZERO), "standing still was sent again");
        assert!(moved(Vec2::new(0.1, 0.0)), "a start was not");
    }
}
