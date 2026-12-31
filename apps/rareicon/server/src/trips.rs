//! Bodies on a journey between places: walked by their trip's stage while
//! somebody is near, and put where it has them when they wake. A scout killed
//! at its post is replaced from the nearest city, the post standing empty
//! until it arrives; an inn low on food sends one of its own there and back.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::dim2::{Downed, Position, Storey};
use rareicon_world::WorldTime;
use rareicon_world::settlement::RowId;
use rareicon_world::squad::Scout;
use rareicon_world::transport::airship;
use rareicon_world::transport::trip::{self, Plan, Ride, Stage, Trip};
use rareicon_world::villagers::{Spot, Villager};

use crate::conduct::Conduct;
use crate::dormant::Dormant;
use crate::hours::Hours;
use crate::session::{Fallen, Home};
use crate::squads::{MemberOf, Posted, Squad};
use crate::villagers::{Lives, LivesIn};

/// Within this of a post, a place would be sending its own.
pub(crate) const BEYOND: f32 = 60.0 * rareicon_world::TILE_SIZE as f32;

/// Seconds a runner spends at the city buying before it sets out home.
const BUYING: f64 = 60.0;

/// Seconds a porter stands handing over what it carried before it walks home.
const LOADING: f64 = 20.0;

/// What a journey is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Errand {
    /// To take up a post.
    Replace,
    /// To the city for an inn's food, by its corner, and back to `home`.
    Fetch { inn: IVec2, home: Spot, back: bool },
    /// Carrying goods across its place for [`crate::haul::Hauls`], which
    /// lands them by the clock, and back to `home`.
    Haul { home: Spot, back: bool },
    /// Leaving home for good, for a house in another place: there the
    /// place's own household is put up, by the clock, in its stead.
    Move,
    /// To work in the capital, or home from it ([`crate::commuters`]).
    Commute,
}

/// On a journey, the storey it ends on, and what for.
#[derive(Component, Clone, Debug)]
#[require(crate::navigate::Navigating)]
pub struct Travelling {
    trip: Trip,
    plan: Plan,
    ends_on: Storey,
    pub errand: Errand,
}

impl Travelling {
    pub fn new(trip: Trip, ends_on: Storey, errand: Errand) -> Self {
        Travelling {
            plan: trip.plan(),
            trip,
            ends_on,
            errand,
        }
    }

    pub fn stage(&self, now: WorldTime) -> Stage {
        self.trip.stage(&self.plan, now)
    }

    /// Where a body is raised or woken on it: the foot of any rock its
    /// straight way has it in, never the rock.
    pub fn spot(&self, now: WorldTime) -> Spot {
        let stage = self.stage(now);
        let (at, storey) = (stage.at(), stage.storey());
        let foot = (storey == Storey::GROUND)
            .then(|| rareicon_world::height::fall(at))
            .flatten();
        Spot {
            at: foot.map_or(at, |drop| drop.to),
            storey,
        }
    }

    /// When it gets there.
    pub fn arrives(&self) -> WorldTime {
        self.plan.arrives()
    }

    /// Its legs gone by `now` taken in turn by the clock, each way back set
    /// out from where the last ended once its errand there was done: the
    /// errand it ended on, and where, once it is home.
    fn settle(&mut self, now: WorldTime) -> Option<(Errand, Vec2)> {
        loop {
            let Stage::Arrived { at } = self.stage(now) else {
                return None;
            };
            let (errand, pause) = match self.errand {
                Errand::Fetch {
                    inn,
                    home,
                    back: false,
                } => (
                    Errand::Fetch {
                        inn,
                        home,
                        back: true,
                    },
                    BUYING,
                ),
                Errand::Haul { home, back: false } => (Errand::Haul { home, back: true }, LOADING),
                ended => return Some((ended, at)),
            };
            let home = match errand {
                Errand::Fetch { home, .. } | Errand::Haul { home, .. } => home,
                _ => unreachable!("only a way out turns back"),
            };
            *self = Travelling::new(
                Trip {
                    from: at,
                    to: home.at,
                    set_out: WorldTime {
                        elapsed: self.arrives().elapsed + pause,
                    },
                    pace: self.trip.pace,
                },
                home.storey,
                errand,
            );
        }
    }

    /// Set out again from `at` now, the way it was going.
    fn again(&mut self, at: Vec2, now: WorldTime) {
        *self = Travelling::new(
            Trip {
                from: at,
                set_out: now,
                ..self.trip
            },
            self.ends_on,
            self.errand,
        );
    }
}

/// Whose journey: a post by its town, squad and place in the squad, or a
/// villager by its settlement and number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    Post(RowId, u8, u8),
    Dweller(RowId, u16),
}

fn post_of(posted: &Posted) -> Who {
    Who::Post(posted.0.town, posted.0.squad, posted.0.nth)
}

fn who(posted: Option<&Posted>, lives: Option<&Lives>) -> Option<Who> {
    posted
        .map(post_of)
        .or_else(|| lives.map(|lives| Who::Dweller(lives.0.settlement, lives.0.nth)))
}

/// Who a journey between places is made by, so the realm can raise them
/// wherever the clock has them.
#[derive(Clone)]
pub enum Wayfarer {
    Scout(Scout),
    /// A villager, and the town they are away from.
    Dweller(Villager, rareicon_world::estate::Town),
}

/// A body on a journey between places, held by the realm rather than by a
/// place: its home streaming out does not take it off the road, and a place
/// streaming in does not raise it twice.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Afield(pub Who);

/// Every journey under way: kept apart from the bodies, which go when their
/// place streams out, so a place raised again mid-journey raises its traveller
/// where the journey has got to. Those between places are afield, by who
/// makes them.
#[derive(Resource, Default)]
pub struct Journeys(HashMap<Who, Travelling>, HashMap<Who, Wayfarer>);

impl Journeys {
    /// Whether anybody is fetching for the inn at `inn`.
    pub fn fetching(&self, inn: IVec2) -> bool {
        self.0
            .values()
            .any(|journey| matches!(journey.errand, Errand::Fetch { inn: at, .. } if at == inn))
    }

    /// How many of `town`'s posts wait on somebody sent to take them up.
    pub fn on_the_way(&self, town: RowId) -> u16 {
        let sent = self
            .0
            .keys()
            .filter(|who| matches!(who, Who::Post(there, ..) if *there == town))
            .count();
        u16::try_from(sent).unwrap_or(u16::MAX)
    }

    pub fn set(&mut self, who: Who, travelling: Travelling) {
        self.0.insert(who, travelling);
    }

    /// `who` set out for another place, by `wayfarer`.
    pub fn set_afield(&mut self, who: Who, travelling: Travelling, wayfarer: Wayfarer) {
        self.0.insert(who, travelling);
        self.1.insert(who, wayfarer);
    }

    /// Whether `who` is away between places, the realm's to raise.
    pub fn afield(&self, who: &Who) -> bool {
        self.1.contains_key(who)
    }

    /// The town each villager away between places is away from.
    pub fn away_from(&self) -> impl Iterator<Item = rareicon_world::estate::Town> + '_ {
        self.1.values().filter_map(|wayfarer| match wayfarer {
            Wayfarer::Dweller(_, town) => Some(*town),
            Wayfarer::Scout(_) => None,
        })
    }

    fn end(&mut self, who: &Who) {
        self.0.remove(who);
        self.1.remove(who);
    }
}

/// A runner home with an inn's food.
#[derive(Message, Clone, Copy, Debug)]
pub struct Stocked {
    pub inn: IVec2,
}

pub struct TripPlugin;

impl Plugin for TripPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Journeys>()
            .add_message::<Stocked>()
            .add_observer(resume_posted)
            .add_observer(resume_dweller)
            .add_systems(
                FixedUpdate,
                (
                    send_for_a_replacement,
                    come_home,
                    raise_afield
                        .run_if(resource_exists::<crate::villagers::Peopled>)
                        .run_if(resource_exists::<crate::squads::Raised>),
                    travel,
                    carry_on,
                    unraised,
                )
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            );
    }
}

/// A scout down, its squad, and the journey it was on.
type Felled = (
    Entity,
    &'static Posted,
    Option<&'static MemberOf>,
    Option<&'static Travelling>,
);

/// A scout down for good sends for another; one killed on its way sets out
/// again from where it was sent from. Its squad goes with its town, so the
/// one on the road keeps a squad of its own until it gets there.
fn send_for_a_replacement(
    mut commands: Commands,
    hours: Res<Hours>,
    mut journeys: ResMut<Journeys>,
    fallen: Query<Felled, Added<Fallen>>,
    squads: Query<(&Squad, Has<LivesIn>)>,
) {
    let now = hours.0;
    for (body, posted, member, was) in &fallen {
        let post = posted.0.post;
        let from = was
            .map(|was| was.trip.from)
            .unwrap_or_else(|| trip::muster(post.at, BEYOND).unwrap_or(post.at));
        let travelling = Travelling::new(
            Trip {
                from,
                to: post.at,
                set_out: WorldTime {
                    elapsed: now.elapsed + rareicon_world::garrison::replaced_after(post.at),
                },
                pace: rareicon_world::sheet::WALK_SPEED,
            },
            post.storey,
            Errand::Replace,
        );
        let who = post_of(posted);
        journeys.set_afield(who, travelling.clone(), Wayfarer::Scout(posted.0.clone()));
        commands.entity(body).insert((travelling, Home(from)));
        if let Some(Ok((squad, true))) = member.map(|member| squads.get(member.0)) {
            let own = commands.spawn((*squad, Afield(who))).id();
            commands
                .entity(body)
                .insert((MemberOf(own), crate::band::InBand(own), Afield(who)));
        }
    }
}

/// Afield, with its journey made.
type Arrived = (With<Afield>, Without<Travelling>);

/// A body afield with nobody's journey left to make: handed back to its
/// place where that is streamed, and let go where it is not, its place
/// raising it again when it comes.
fn come_home(
    mut commands: Commands,
    bodies: Query<(Entity, Option<&Lives>, Option<&MemberOf>), Arrived>,
    squads: Query<(Entity, &Squad), Without<Afield>>,
    own: Query<(), (With<Squad>, With<Afield>)>,
    places: Query<(Entity, &rareicon_world::settlement::Settlement), With<crate::villagers::Lived>>,
    posted: Query<&Posted>,
) {
    for (body, lives, member) in &bodies {
        if let Some(lives) = lives {
            match places
                .iter()
                .find(|(_, place)| place.id == lives.0.settlement)
            {
                Some((place, _)) => {
                    commands
                        .entity(body)
                        .remove::<Afield>()
                        .insert(LivesIn(place));
                }
                None => {
                    commands.entity(body).despawn();
                }
            }
            continue;
        }
        let Ok(scout) = posted.get(body) else {
            continue;
        };
        let theirs = squads
            .iter()
            .find(|(_, squad)| squad.town == scout.0.town && squad.nth == scout.0.squad);
        match theirs {
            Some((squad, _)) => {
                commands
                    .entity(body)
                    .remove::<Afield>()
                    .insert((MemberOf(squad), crate::band::InBand(squad)));
            }
            None => {
                commands.entity(body).despawn();
            }
        }
        if let Some(member) = member.filter(|member| own.contains(member.0)) {
            commands.entity(member.0).despawn();
        }
    }
}

/// Each journey between places with no body to make it, raised where the
/// clock has it: a runner whose inn nobody is near is seen at the city, and
/// on the ship there and back.
fn raise_afield(
    mut commands: Commands,
    hours: Res<Hours>,
    journeys: Res<Journeys>,
    mut parish: ResMut<crate::sight::Parish>,
    mut allocator: ResMut<lightyear::prelude::RoomAllocator>,
    raised: Query<(Option<&Posted>, Option<&Lives>)>,
) {
    if journeys.1.is_empty() {
        return;
    }
    let up: std::collections::HashSet<Who> = raised
        .iter()
        .filter_map(|(posted, lives)| who(posted, lives))
        .collect();
    for (whose, wayfarer) in &journeys.1 {
        if up.contains(whose) {
            continue;
        }
        let Some(travelling) = journeys.0.get(whose) else {
            continue;
        };
        let spot = travelling.spot(hours.0);
        let body = match wayfarer {
            Wayfarer::Dweller(villager, _) => crate::villagers::put_up_at(
                &mut commands,
                villager,
                spot,
                &mut parish,
                &mut allocator,
            ),
            Wayfarer::Scout(scout) => {
                let own = commands
                    .spawn((
                        Squad {
                            town: scout.town,
                            nth: scout.squad,
                        },
                        Afield(*whose),
                    ))
                    .id();
                crate::squads::stand_watch(
                    &mut commands,
                    &mut parish,
                    &mut allocator,
                    scout.clone(),
                    own,
                )
            }
        };
        commands.entity(body).insert(Afield(*whose));
    }
}

/// What walking a traveller needs of its body.
type Journeying = (
    Entity,
    &'static mut Travelling,
    Option<&'static Posted>,
    Option<&'static Lives>,
    Option<&'static mut Conduct>,
    &'static Position,
    &'static Storey,
    &'static mut crate::navigate::Navigating,
);

/// What a journey's end touches: the journeys kept, and an inn's larder.
#[derive(bevy::ecs::system::SystemParam)]
struct Ends<'w> {
    journeys: ResMut<'w, Journeys>,
    stocked: MessageWriter<'w, Stocked>,
    hauls: Option<ResMut<'w, crate::haul::Hauls>>,
}

/// Up, and near enough somebody to be walked.
type Up = (Without<Fallen>, Without<Downed>, Without<Dormant>);

fn travel(
    mut commands: Commands,
    asking: crate::navigate::Asking,
    mut ends: Ends,
    mut bodies: Query<Journeying, Up>,
) {
    let Ends {
        ref mut journeys,
        ref mut stocked,
        ref mut hauls,
    } = ends;
    let (now, tick) = (asking.now(), asking.tick());
    let then = WorldTime {
        elapsed: now.elapsed - f64::from(asking.step()),
    };
    for (body, mut travelling, posted, lives, conduct, at, storey, mut navigating) in &mut bodies {
        if conduct
            .as_ref()
            .is_some_and(|conduct| conduct.walks_itself())
        {
            continue;
        }
        let whose = who(posted, lives);
        let aboard = *storey == Storey::ABOARD;
        // Where the ship will have carried it by the time it is walked: the
        // walker carries it, and the journey is judged from there.
        let here = match aboard {
            true => rareicon_world::structures::ride(at.0, Storey::ABOARD, then, now),
            false => at.0,
        };
        if missed(&travelling, here, *storey, now) {
            travelling.again(here, now);
            if let Some(whose) = whose {
                journeys.set(whose, travelling.clone());
                if let (Errand::Haul { back: false, .. }, Some(hauls)) =
                    (travelling.errand, hauls.as_mut())
                {
                    hauls.delayed(whose, travelling.arrives());
                }
            }
        }
        let goal = match travelling.stage(now) {
            Stage::Arrived { at: there } => {
                match travelling.errand {
                    Errand::Fetch {
                        inn,
                        home,
                        back: false,
                    } => {
                        *travelling = Travelling::new(
                            Trip {
                                from: here,
                                to: home.at,
                                set_out: WorldTime {
                                    elapsed: now.elapsed + BUYING,
                                },
                                pace: travelling.trip.pace,
                            },
                            home.storey,
                            Errand::Fetch {
                                inn,
                                home,
                                back: true,
                            },
                        );
                        if let Some(whose) = whose {
                            journeys.set(whose, travelling.clone());
                        }
                    }
                    Errand::Haul { home, back: false } => {
                        *travelling = Travelling::new(
                            Trip {
                                from: here,
                                to: home.at,
                                set_out: WorldTime {
                                    elapsed: now.elapsed + LOADING,
                                },
                                pace: travelling.trip.pace,
                            },
                            home.storey,
                            Errand::Haul { home, back: true },
                        );
                        if let Some(whose) = whose {
                            journeys.set(whose, travelling.clone());
                        }
                    }
                    errand => {
                        let mut arrived = commands.entity(body);
                        arrived.remove::<Travelling>();
                        match errand {
                            Errand::Fetch { inn, .. } => {
                                stocked.write(Stocked { inn });
                            }
                            Errand::Replace => {
                                arrived.insert(Home(there));
                            }
                            Errand::Haul { .. } | Errand::Commute => {}
                            Errand::Move => {
                                arrived.despawn();
                            }
                        }
                        if let Some(whose) = whose {
                            journeys.end(&whose);
                        }
                    }
                }
                continue;
            }
            stage => spot_for(
                stage,
                travelling.trip.to,
                travelling.ends_on,
                (here, aboard),
                now,
            ),
        };
        if let Some(mut conduct) = conduct
            && conduct.post != goal.at
        {
            conduct.post = goal.at;
        }
        navigating.ask(goal, travelling.trip.pace, tick);
    }
}

/// Where a body at `at`, aboard or not, walks for `stage` of a journey to
/// `to` that ends on `ends_on`.
pub(crate) fn spot_for(
    stage: Stage,
    to: Vec2,
    ends_on: Storey,
    (at, aboard): (Vec2, bool),
    now: WorldTime,
) -> Spot {
    match stage {
        Stage::Arrived { at: there } => Spot {
            at: there,
            storey: ends_on,
        },
        Stage::Walking { toward, .. } if toward == to => Spot {
            at: toward,
            storey: ends_on,
        },
        Stage::Walking { toward, .. } | Stage::Waiting { at: toward, .. } => Spot {
            at: toward,
            storey: Storey::DECK,
        },
        Stage::Aboard { ship, at: middle } => match aboard {
            true => Spot {
                at: airship::deck(ship, now).keep(at, mmorpg_net::dim2::FEET),
                storey: Storey::ABOARD,
            },
            false => Spot {
                at: middle,
                storey: Storey::ABOARD,
            },
        },
    }
}

/// Asleep, still where its journey has got to: kept where it lay, a traveller
/// passing a player out of sight of where it fell asleep was never woken. Its
/// errand runs on by the clock, so an inn whose runner nobody watches is
/// still stocked.
#[allow(clippy::type_complexity)]
fn carry_on(
    mut commands: Commands,
    hours: Res<Hours>,
    mut ends: Ends,
    mut bodies: Query<
        (
            Entity,
            &mut Travelling,
            Option<&Posted>,
            Option<&Lives>,
            &mut Position,
            &mut Storey,
        ),
        With<Dormant>,
    >,
) {
    for (body, mut travelling, posted, lives, mut at, mut storey) in &mut bodies {
        let whose = who(posted, lives);
        let was = travelling.errand;
        if let Some((errand, there)) = travelling.settle(hours.0) {
            let mut arrived = commands.entity(body);
            arrived.remove::<Travelling>();
            match errand {
                Errand::Fetch { inn, .. } => {
                    ends.stocked.write(Stocked { inn });
                }
                Errand::Replace => {
                    arrived.insert(Home(there));
                }
                Errand::Haul { .. } | Errand::Commute => {}
                Errand::Move => {
                    arrived.despawn();
                }
            }
            if let Some(whose) = whose {
                ends.journeys.end(&whose);
            }
            continue;
        } else if travelling.errand != was
            && let Some(whose) = whose
        {
            ends.journeys.set(whose, travelling.clone());
        }
        let stage = travelling.stage(hours.0);
        if at.0.distance(stage.at()) > 1.0 {
            at.0 = stage.at();
        }
        storey.set_if_neq(stage.storey());
    }
}

/// A villager's journey with no body to walk it, its place never peopled or
/// streamed away, ended by the clock: an inn's runner home with its food.
fn unraised(mut tick: Local<u32>, hours: Res<Hours>, mut ends: Ends, bodies: Query<&Lives>) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(mmorpg_net::TICK_HZ as u32) || ends.journeys.0.is_empty() {
        return;
    }
    let Ends {
        ref mut journeys,
        ref mut stocked,
        ..
    } = ends;
    let raised: std::collections::HashSet<Who> = bodies
        .iter()
        .map(|lives| Who::Dweller(lives.0.settlement, lives.0.nth))
        .collect();
    let Journeys(under_way, afield) = &mut **journeys;
    under_way.retain(|whose, travelling| {
        if !matches!(whose, Who::Dweller(..)) || raised.contains(whose) {
            return true;
        }
        match travelling.settle(hours.0) {
            Some((Errand::Fetch { inn, .. }, _)) => {
                stocked.write(Stocked { inn });
                false
            }
            Some(_) => false,
            None => true,
        }
    });
    afield.retain(|whose, _| under_way.contains_key(whose));
}

/// Whether the body has fallen out of step with its plan past catching up:
/// still ashore when its ship has gone, or still aboard one that has left the
/// tower it was to get off at.
fn missed(travelling: &Travelling, at: Vec2, storey: Storey, now: WorldTime) -> bool {
    let Some(Ride {
        board,
        alight,
        ship,
        boards,
        lands,
        ..
    }) = travelling.plan.ride_at(now)
    else {
        return false;
    };
    let docked = airship::course(ship, now).docked;
    let aboard = storey == Storey::ABOARD && airship::aboard(at, now) == Some(ship);
    let ashore_late = now.elapsed >= boards.elapsed
        && now.elapsed < lands.elapsed
        && !aboard
        && docked != Some(board);
    let carried_on = now.elapsed >= lands.elapsed && aboard && docked != Some(alight);
    ashore_late || carried_on
}

/// A scout raised for a post whose replacement is on its way is that
/// replacement, where its journey has got to.
fn resume_posted(
    added: On<Add<Posted>>,
    hours: Res<Hours>,
    journeys: Res<Journeys>,
    mut bodies: Query<(&Posted, &mut Position, &mut Storey)>,
    mut commands: Commands,
) {
    let Ok((posted, at, storey)) = bodies.get_mut(added.entity) else {
        return;
    };
    let Some(travelling) = journeys.0.get(&post_of(posted)) else {
        return;
    };
    resume(&mut commands, added.entity, travelling, hours.0, at, storey);
    commands
        .entity(added.entity)
        .insert(Home(travelling.trip.from));
}

/// A villager raised while away on an errand is away on it still.
fn resume_dweller(
    added: On<Add<Lives>>,
    hours: Res<Hours>,
    journeys: Res<Journeys>,
    mut bodies: Query<(&Lives, &mut Position, &mut Storey)>,
    mut commands: Commands,
) {
    let Ok((lives, at, storey)) = bodies.get_mut(added.entity) else {
        return;
    };
    let Some(travelling) = journeys
        .0
        .get(&Who::Dweller(lives.0.settlement, lives.0.nth))
    else {
        return;
    };
    resume(&mut commands, added.entity, travelling, hours.0, at, storey);
}

fn resume(
    commands: &mut Commands,
    body: Entity,
    travelling: &Travelling,
    now: WorldTime,
    mut at: Mut<Position>,
    mut storey: Mut<Storey>,
) {
    let spot = travelling.spot(now);
    at.0 = spot.at;
    *storey = spot.storey;
    commands.entity(body).insert(travelling.clone());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::Headway;
    use mmorpg_net::dim2::Velocity;

    fn traveller(from: Vec2, to: Vec2) -> Travelling {
        Travelling::new(
            Trip {
                from,
                to,
                set_out: WorldTime { elapsed: 0.0 },
                pace: rareicon_world::sheet::WALK_SPEED,
            },
            Storey::GROUND,
            Errand::Replace,
        )
    }

    fn long_field_scout() -> rareicon_world::squad::Scout {
        rareicon_world::squad::squads()
            .into_iter()
            .find(|scout| scout.town == RowId::of("long-field-village") && scout.nth == 0)
            .expect("long field keeps a squad")
    }

    fn a_post(now: WorldTime) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(now))
            .add_plugins((TripPlugin, crate::navigate::NavPlugin));
        app
    }

    fn raise(app: &mut App, scout: &rareicon_world::squad::Scout) -> Entity {
        app.world_mut()
            .spawn((
                Position(scout.post.at),
                Velocity(Vec2::ZERO),
                scout.post.storey,
                Headway::default(),
                crate::squads::watch_of(scout),
                Posted(scout.clone()),
            ))
            .id()
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.05));
        app.world_mut().run_schedule(FixedUpdate);
    }

    /// A journey whose straight way crosses rock, and the hour it is in it.
    fn over_a_wall() -> (Travelling, WorldTime) {
        let tile = rareicon_world::TILE_SIZE as f32;
        let (wall, foot) = (-400..400)
            .flat_map(|y| (-400..400).map(move |x| IVec2::new(x, y)))
            .map(|at| (at.as_vec2() + Vec2::splat(0.5)) * tile)
            .find_map(|at| Some((at, rareicon_world::height::fall(at)?)))
            .filter(|(_, drop)| drop.tiles >= 2)
            .map(|(at, drop)| (at, drop.to))
            .expect("a wall two tiles tall");
        let travelling = traveller(wall + (wall - foot), foot - (wall - foot));
        let within = (0..1000)
            .map(|n| WorldTime {
                elapsed: travelling.arrives().elapsed * f64::from(n) / 1000.0,
            })
            .find(|now| rareicon_world::height::fall(travelling.stage(*now).at()).is_some())
            .expect("in the rock on its way");
        (travelling, within)
    }

    /// Asleep, a traveller is where the clock has it and falls down nothing
    /// its straight way crosses.
    #[test]
    fn a_sleeper_carried_over_a_wall_is_not_hurt() {
        let (travelling, _) = over_a_wall();
        for at in [travelling.trip.from, travelling.trip.to] {
            crate::movement::chunks_round(at).for_each(rareicon_world::work_out_levels);
        }
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Hours>()
            .init_resource::<Journeys>()
            .add_message::<Stocked>()
            .add_systems(
                FixedUpdate,
                (
                    carry_on,
                    crate::movement::come_down_walls,
                    crate::movement::pay_for_the_drop,
                )
                    .chain(),
            );
        let body = app
            .world_mut()
            .spawn((
                travelling.clone(),
                Position(travelling.trip.from),
                Storey::GROUND,
                mmorpg_net::Health::full(1000),
                Dormant,
            ))
            .id();
        let step = 1.0 / f64::from(mmorpg_net::TICK_HZ);
        let mut now = 0.0;
        while now < travelling.arrives().elapsed + 1.0 {
            now += step;
            app.insert_resource(Hours(WorldTime { elapsed: now }));
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f64(step));
            app.world_mut().run_schedule(FixedUpdate);
        }
        assert!(app.world().get::<Travelling>(body).is_none(), "not there");
        let health = app.world().get::<mmorpg_net::Health>(body).unwrap();
        assert_eq!(health.current, 1000, "charged for a drop it never took");
    }

    /// Woken where its straight way crosses rock, a traveller stands on the
    /// ground under it.
    #[test]
    fn a_traveller_is_raised_on_ground() {
        let (travelling, within) = over_a_wall();
        let spot = travelling.spot(within);
        assert_eq!(rareicon_world::height::fall(spot.at), None);
        assert_eq!(spot.storey, Storey::GROUND);
        let clear = WorldTime { elapsed: 0.0 };
        assert_eq!(travelling.spot(clear).at, travelling.stage(clear).at());
    }

    /// Killed, a scout is replaced from a city: its journey is kept apart from
    /// its body, a place raised again raises it where the journey has got to,
    /// and once there it is at its post again with nobody left to send.
    #[test]
    fn a_killed_scout_is_replaced_from_a_city() {
        let scout = long_field_scout();
        let now = WorldTime::from_days(3.5);
        let mut app = a_post(now);
        let body = raise(&mut app, &scout);
        app.world_mut().entity_mut(body).insert(Fallen::now());
        tick(&mut app);

        let travelling = app
            .world()
            .get::<Travelling>(body)
            .expect("a replacement on its way")
            .clone();
        let home = app
            .world()
            .get::<Home>(body)
            .expect("sent from somewhere")
            .0;
        assert!(
            home.distance(scout.post.at) > BEYOND,
            "sent from its own place"
        );
        assert_eq!(travelling.trip.to, scout.post.at);
        assert_eq!(
            travelling.trip.set_out.elapsed,
            now.elapsed + rareicon_world::garrison::replaced_after(scout.post.at),
            "not mustered on its garrison's time"
        );
        assert!(
            app.world()
                .resource::<Journeys>()
                .0
                .contains_key(&post_of(&Posted(scout.clone())))
        );
        let town = rareicon_world::estate::Town::Row(scout.town);
        let mut places = crate::places::Places::default();
        places.0.insert(town, Default::default());
        places.keep_watch(app.world().resource::<Journeys>());
        let figures = places.of(town).expect("its figures");
        assert!(figures.posts > 0, "a town with no posts");
        assert_eq!(figures.watch, figures.posts - 1, "the empty post kept");

        let midway = WorldTime {
            elapsed: (travelling.trip.set_out.elapsed + travelling.plan.arrives().elapsed) / 2.0,
        };
        app.world_mut().despawn(body);
        app.insert_resource(Hours(midway));
        let raised = raise(&mut app, &scout);
        app.world_mut().flush();
        assert!(
            app.world().get::<Travelling>(raised).is_some(),
            "raised at its post"
        );
        assert_eq!(
            app.world().get::<Position>(raised).unwrap().0,
            travelling.stage(midway).at()
        );

        app.insert_resource(Hours(WorldTime {
            elapsed: travelling.plan.arrives().elapsed + 1.0,
        }));
        tick(&mut app);
        assert!(
            app.world().get::<Travelling>(raised).is_none(),
            "still travelling"
        );
        assert_eq!(app.world().get::<Home>(raised).unwrap().0, scout.post.at);
        assert!(app.world().resource::<Journeys>().0.is_empty());
    }

    /// A scout on its way to a generated town whose place streams out is
    /// still on the road: its squad goes with the town, so it keeps one of
    /// its own until it gets there.
    #[test]
    fn a_replacement_whose_town_goes_stays_on_the_road() {
        let scout = long_field_scout();
        let mut app = a_post(WorldTime::from_days(3.5));
        let place = app.world_mut().spawn_empty().id();
        let squad = app
            .world_mut()
            .spawn((
                Squad {
                    town: scout.town,
                    nth: scout.squad,
                },
                LivesIn(place),
            ))
            .id();
        let body = raise(&mut app, &scout);
        app.world_mut()
            .entity_mut(body)
            .insert((MemberOf(squad), Fallen::now()));
        tick(&mut app);
        app.world_mut().despawn(place);
        assert!(app.world().get_entity(squad).is_err(), "went with its town");
        let afield = app.world().get::<Afield>(body).expect("still on the road");
        assert_eq!(afield.0, post_of(&Posted(scout.clone())));
        assert!(app.world().get::<Travelling>(body).is_some());
        assert!(
            app.world()
                .resource::<Journeys>()
                .afield(&post_of(&Posted(scout)))
        );
    }

    /// A journey between places nobody's body is making is raised where the
    /// clock has it, by the realm, with a squad of its own.
    #[test]
    fn a_journey_afield_with_no_body_is_raised_where_the_clock_has_it() {
        let scout = long_field_scout();
        let travelling = traveller(scout.hall + Vec2::new(4000.0, 0.0), scout.post.at);
        let midway = WorldTime {
            elapsed: travelling.plan.arrives().elapsed / 2.0,
        };
        let who = post_of(&Posted(scout.clone()));
        let mut journeys = Journeys::default();
        journeys.set_afield(who, travelling.clone(), Wayfarer::Scout(scout));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Hours(midway))
            .insert_resource(journeys)
            .init_resource::<crate::sight::Parish>()
            .init_resource::<lightyear::prelude::RoomAllocator>()
            .add_observer(resume_posted)
            .add_systems(Update, raise_afield);
        app.update();
        let mut raised = app
            .world_mut()
            .query_filtered::<(Entity, &Afield, &Position, &MemberOf), With<Posted>>();
        let found: Vec<_> = raised
            .iter(app.world())
            .map(|(body, afield, at, member)| (body, *afield, at.0, member.0))
            .collect();
        assert_eq!(found.len(), 1, "raised once");
        let (body, afield, at, own) = found[0];
        assert_eq!(afield.0, who);
        assert_eq!(at, travelling.stage(midway).at());
        assert!(app.world().get::<Travelling>(body).is_some());
        assert!(
            app.world().get::<Afield>(own).is_some(),
            "a squad of its own"
        );
        app.update();
        assert_eq!(raised.iter(app.world()).count(), 1, "raised twice");
    }

    /// Home again, a body afield is its place's again where that is streamed,
    /// and let go where it is not.
    #[test]
    fn a_body_home_is_handed_back_or_let_go() {
        let villager = rareicon_world::villagers::villagers()[0].clone();
        let row = rareicon_world::settlement::settlements()
            .iter()
            .find(|row| row.id == villager.settlement)
            .expect("its settlement");
        let who = Who::Dweller(villager.settlement, villager.nth);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, come_home);
        let place = app
            .world_mut()
            .spawn((
                rareicon_world::settlement::Settlement::of(
                    row,
                    rareicon_world::estate::Town::Row(row.id),
                ),
                crate::villagers::Lived,
            ))
            .id();
        let back = app
            .world_mut()
            .spawn((Lives(villager.clone()), Afield(who)))
            .id();
        app.update();
        assert_eq!(app.world().get::<LivesIn>(back), Some(&LivesIn(place)));
        assert!(app.world().get::<Afield>(back).is_none());

        app.world_mut().despawn(place);
        let gone = app.world_mut().spawn((Lives(villager), Afield(who))).id();
        app.update();
        assert!(app.world().get_entity(gone).is_err(), "kept with no place");
    }

    fn a_run(from: Vec2, to: Vec2) -> Travelling {
        Travelling::new(
            Trip {
                from,
                to,
                set_out: WorldTime { elapsed: 0.0 },
                pace: rareicon_world::sheet::WALK_SPEED,
            },
            Storey::GROUND,
            Errand::Fetch {
                inn: IVec2::ZERO,
                home: Spot {
                    at: from,
                    storey: Storey::GROUND,
                },
                back: false,
            },
        )
    }

    /// A runner's way home sets out from the city when it was done buying
    /// there, not when somebody next looks.
    #[test]
    fn a_runner_turns_back_by_the_clock() {
        let mut run = a_run(Vec2::ZERO, Vec2::X * 640.0);
        let there = run.arrives();
        let looked = WorldTime {
            elapsed: there.elapsed + BUYING + 1.0,
        };
        assert_eq!(run.settle(looked), None);
        assert!(matches!(run.errand, Errand::Fetch { back: true, .. }));
        assert_eq!(run.trip.set_out.elapsed, there.elapsed + BUYING);
        let home = WorldTime {
            elapsed: run.arrives().elapsed + 1.0,
        };
        assert!(matches!(
            run.settle(home),
            Some((Errand::Fetch { back: true, .. }, _))
        ));
    }

    /// A runner asleep out of anybody's sight is home with its inn's food
    /// when the clock says, and walking no more.
    #[test]
    fn a_runner_asleep_on_its_errand_is_home_by_the_clock() {
        let keeper = rareicon_world::villagers::villagers()[0].clone();
        let run = a_run(keeper.home.at, keeper.home.at + Vec2::X * 640.0);
        let mut app = a_post(WorldTime { elapsed: 0.0 });
        let body = app
            .world_mut()
            .spawn((
                Lives(keeper),
                Position(run.trip.from),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
                Dormant,
                run.clone(),
            ))
            .id();
        let back = 2.0 * run.arrives().elapsed + BUYING + 1.0;
        app.insert_resource(Hours(WorldTime { elapsed: back }));
        tick(&mut app);
        assert!(app.world().get::<Travelling>(body).is_none(), "still out");
        let messages = app.world().resource::<Messages<Stocked>>();
        assert_eq!(messages.get_cursor().read(messages).count(), 1);
    }

    /// A traveller's kept plan stages it where one worked out afresh does,
    /// between towers far enough apart to ride.
    #[test]
    fn a_kept_plan_stages_a_traveller_as_a_fresh_one() {
        let towers: Vec<Vec2> = rareicon_world::structures::all()
            .map(|tower| tower.boarding())
            .collect();
        let mut rode = 0;
        for (nth, from) in towers.iter().enumerate().step_by(3) {
            let to = towers[(nth * 7 + 5) % towers.len()];
            let travelling = Travelling::new(
                Trip {
                    from: *from + Vec2::splat(40.0),
                    to: to - Vec2::splat(40.0),
                    set_out: WorldTime::from_days(1.25),
                    pace: rareicon_world::sheet::WALK_SPEED,
                },
                Storey::GROUND,
                Errand::Replace,
            );
            let fresh = travelling.trip.worked_out();
            assert_eq!(travelling.plan, fresh);
            rode += usize::from(fresh.rides().next().is_some());
            let (start, end) = (travelling.trip.set_out.elapsed, fresh.arrives().elapsed);
            for step in 0..=64 {
                let now = WorldTime {
                    elapsed: start + (end - start) * f64::from(step) / 64.0,
                };
                assert_eq!(travelling.stage(now), travelling.trip.stage(&fresh, now));
            }
        }
        assert!(rode > 0, "nobody rode a ship");
        assert_eq!(rareicon_world::structures::all().count(), towers.len());
    }

    #[test]
    fn a_walker_never_misses_a_ship() {
        let travelling = traveller(Vec2::ZERO, Vec2::X * 64.0);
        for second in 0..60 {
            let now = WorldTime {
                elapsed: f64::from(second),
            };
            assert!(!missed(&travelling, Vec2::ZERO, Storey::GROUND, now));
        }
    }

    /// Ashore at the hour it should be on a ship that has cast off, it has
    /// missed it, and sets out again from where it stands.
    #[test]
    fn a_traveller_left_ashore_sets_out_again() {
        let towers: Vec<Vec2> = rareicon_world::structures::all()
            .map(|tower| tower.boarding())
            .collect();
        let (from, to) = towers
            .iter()
            .flat_map(|a| towers.iter().map(move |b| (*a, *b)))
            .max_by(|a, b| a.0.distance(a.1).total_cmp(&b.0.distance(b.1)))
            .expect("towers");
        let mut travelling = traveller(from, to);
        let Some(Ride { lands, ship, .. }) = travelling.plan.rides().next() else {
            panic!("walked the realm");
        };
        let mid_flight = WorldTime {
            elapsed: lands.elapsed - 1.0,
        };
        assert!(airship::course(ship, mid_flight).docked.is_none());
        assert!(missed(&travelling, from, Storey::GROUND, mid_flight));
        travelling.again(from, mid_flight);
        assert_eq!(travelling.trip.from, from);
        assert!(travelling.plan.arrives().elapsed > mid_flight.elapsed);
    }

    /// Goods whose porter missed its ship land when the porter, set out
    /// again, gets there, not when it would have.
    #[test]
    fn a_haul_left_ashore_lands_late() {
        let towers: Vec<Vec2> = rareicon_world::structures::all()
            .map(|tower| tower.boarding())
            .collect();
        let (from, to) = towers
            .iter()
            .flat_map(|a| towers.iter().map(move |b| (*a, *b)))
            .max_by(|a, b| a.0.distance(a.1).total_cmp(&b.0.distance(b.1)))
            .expect("towers");
        let porter = rareicon_world::villagers::villagers()[0].clone();
        let who = Who::Dweller(porter.settlement, porter.nth);
        let haul = Travelling::new(
            Trip {
                from,
                to,
                set_out: WorldTime { elapsed: 0.0 },
                pace: rareicon_world::sheet::WALK_SPEED,
            },
            Storey::GROUND,
            Errand::Haul {
                home: Spot {
                    at: from,
                    storey: Storey::GROUND,
                },
                back: false,
            },
        );
        let Some(Ride { lands, .. }) = haul.plan.rides().next() else {
            panic!("walked the realm");
        };
        let was = haul.arrives();
        let mut app = a_post(WorldTime {
            elapsed: lands.elapsed - 1.0,
        });
        app.insert_resource(crate::haul::Hauls(vec![crate::haul::Haul {
            to: crate::haul::Bound::Stall(IVec2::ZERO),
            item: rareicon_world::items::item::GRAIN,
            goods: Vec::new(),
            from: rareicon_world::structures::HouseKey {
                id: 0,
                region: None,
            },
            arrives: was,
            by: Some(who),
        }]));
        app.world_mut().spawn((
            Lives(porter),
            Position(from),
            Velocity(Vec2::ZERO),
            Storey::GROUND,
            Headway::default(),
            haul,
        ));
        tick(&mut app);
        let now = app.world().resource::<crate::haul::Hauls>().0[0].arrives;
        assert!(
            now.elapsed > was.elapsed,
            "landed on time without its porter"
        );
    }
}
