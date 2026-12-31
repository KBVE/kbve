//! The people who live in the villages, walked through their day.
//!
//! Who they are and where they mean to be is `rareicon_world::villagers`,
//! off the world's clock; this puts a body under each and walks it there by
//! the rule a companion walks by, doors, stairs and all. A client draws them
//! as it draws anybody the server sends with a name and an outfit.
//!
//! Spoken to -- a player's [`Deed::Talk`] -- one answers with a line of their
//! row's, which goes on their body as [`Saying`] for everybody near to read.

use std::sync::Arc;

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Deed, Position, REACH_SLACK, Saying, Velocity, Wearing};
use mmorpg_net::{Health, NpcId, Outfit, PlayerId, PlayerName};
use rareicon_world::estate::{Following, Rebuilt};
use rareicon_world::items::Wardrobe;
use rareicon_world::villagers::{Villager, villagers};

use crate::hours::Hours;
use crate::route::Headway;
use crate::session::Home;
use crate::sight::{Parish, Standing, cell_of};
use crate::stow::Beds;
use crate::vitals::whole;

/// Which villager a body is.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dweller(pub u16);

/// Who a villager is and their day: what walks them, what they say and where
/// they wake, carried on the body so a generated place's people are walked
/// by the same rule as a `docs/mapdb` settlement's.
#[derive(Component, Clone)]
#[require(crate::navigate::Navigating)]
pub struct Lives(pub Villager);

/// The settlement a body or a squad belongs to, for a place that comes and
/// goes: its people go when it goes.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Residents)]
pub struct LivesIn(pub Entity);

/// A streamed place's people and squads.
#[derive(Component, Debug, Default, PartialEq, Eq)]
#[relationship_target(relationship = LivesIn, linked_spawn)]
pub struct Residents(Vec<Entity>);

/// Present once the villages have been peopled: who the bodies are.
#[derive(Resource)]
pub(crate) struct Peopled(Arc<[Villager]>);

/// A player speaking, from where their body stands, to whoever is at `at`.
#[derive(Message, Clone, Copy, Debug)]
pub struct SpokenTo {
    /// The client speaking, which a conversation is opened for.
    pub link: Entity,
    pub by: Vec2,
    /// Where the player says the one they speak to stands: a claim, which
    /// picks between villagers in reach and reaches none that is not.
    pub at: Vec2,
}

/// Seconds a line stays said.
const SAID_FOR: f32 = 5.0;

/// When the line on a body was said, by the server's clock.
#[derive(Component)]
struct SaidAt(f32);

pub struct VillagerPlugin;

impl Plugin for VillagerPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SpokenTo>()
            .init_resource::<crate::trips::Journeys>()
            .add_message::<crate::converse::Addressed>()
            .add_message::<crate::places::Moved>()
            .add_systems(Update, people.run_if(not(resource_exists::<Peopled>)))
            .add_systems(Update, (answer, fall_quiet).chain())
            .add_systems(Update, resettle.after(Following))
            .init_resource::<Alarms>()
            .add_observer(doze_off_fright)
            .add_systems(
                FixedUpdate,
                (
                    (people_places, follow_households).chain(),
                    go_about
                        .in_set(crate::navigate::NavSet::Decide)
                        .in_set(GoAbout),
                    take_fright
                        .in_set(crate::navigate::NavSet::Decide)
                        .after(crate::near::NearSet)
                        .before(crate::conduct::menaces),
                    run_for_shelter.in_set(crate::navigate::NavSet::Overrule),
                ),
            );
    }
}

/// A villager whose heart a foe broke, keeping to shelter till it rallies:
/// what their day, job or errand would have them at waits.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Sheltering;

/// The foes a villager has taken fright at.
#[derive(Component, Default)]
pub struct Frights(rareicon_world::villagers::Frights<Entity>);

/// The realm's enemies seen about a town this tick, by its villagers and by
/// its watch, and where: what a villager hears the alarm over and what the
/// watch's scouts come to.
#[derive(Resource, Default)]
pub struct Alarms(pub Vec<(Entity, Vec2)>);

/// A villager who can take fright: up, about, and in the place.
type Startled = (
    With<Dweller>,
    Without<crate::dormant::Dormant>,
    Without<crate::trips::Travelling>,
    Without<crate::session::Fallen>,
    Without<mmorpg_net::dim2::Downed>,
);

/// A villager, what they asked after, and their heart and frights.
type Frightened = (
    Entity,
    &'static Lives,
    &'static Position,
    Option<&'static mut crate::near::Seek>,
    Option<&'static crate::near::Sought>,
    Option<&'static mut rareicon_world::heart::Heart>,
    Option<&'static mut Frights>,
    Has<Sheltering>,
);

/// Every foe a villager sees or the watch sighted raises the alarm, and each
/// new one seen or heard of drains the heart of whoever sees or hears it.
/// Broken, they keep to shelter till it rallies; then their day takes them on
/// from wherever they are.
fn take_fright(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut alarms: ResMut<Alarms>,
    watches: Query<&rareicon_world::watch::Sighted>,
    foes: Query<&Position, With<mmorpg_net::dim2::Beast>>,
    mut villagers: Query<Frightened, Startled>,
) {
    use rareicon_world::heart::Heart;
    use rareicon_world::villagers::{SEES_A_FOE, frighten};
    let seconds = time.delta_secs();
    alarms.0.clear();
    for (.., sought, _, _, _) in &villagers {
        if let Some((foe, away)) = sought.and_then(|sought| sought.foe)
            && away <= SEES_A_FOE
            && let Ok(there) = foes.get(foe)
        {
            alarms.0.push((foe, there.0));
        }
    }
    for seen in &watches {
        alarms.0.extend(seen.0.iter().copied());
    }
    alarms.0.sort_unstable_by_key(|(foe, _)| *foe);
    alarms.0.dedup_by_key(|(foe, _)| *foe);

    for (who, lives, at, seek, sought, heart, frights, sheltering) in &mut villagers {
        crate::near::ask(&mut commands, who, seek, |seek| seek.foe(SEES_A_FOE));
        let seen = sought.and_then(|sought| sought.foe);
        let had = heart.is_some();
        if !had && !sheltering && seen.is_none() && alarms.0.is_empty() {
            continue;
        }
        let start = Heart::of_will(lives.0.npc.will().map(|will| will as f32));
        let (mut fresh, mut new_frights) = (start, Frights::default());
        let heart = heart.map_or(&mut fresh, Mut::into_inner);
        let frights = frights.map_or(&mut new_frights, Mut::into_inner);
        heart.pass(seconds);
        let broken = frighten(heart, &mut frights.0, at.0, seen, &alarms.0);
        // A break leaves the ceiling under a whole start, so mended is the lower of the two.
        let mended = start.left().min(heart.ceiling());
        let settled = !broken && frights.0.is_empty() && heart.left() >= mended;
        let mut body = commands.entity(who);
        match (had, settled) {
            (true, true) => {
                body.remove::<(Heart, Frights)>();
            }
            (false, false) => {
                body.insert((fresh, new_frights));
            }
            _ => {}
        }
        match (broken, sheltering) {
            (true, false) => {
                body.insert(Sheltering);
            }
            (false, true) => {
                body.remove::<Sheltering>();
            }
            _ => {}
        }
    }
}

/// A villager sheltering runs for their door, over whatever else asked to
/// walk them this tick.
fn run_for_shelter(
    asking: crate::navigate::Asking,
    mut runners: Query<(&Lives, &mut crate::navigate::Navigating), (With<Sheltering>, Startled)>,
) {
    use rareicon_world::villagers::RUNS;
    let tick = asking.tick();
    for (lives, mut navigating) in &mut runners {
        navigating.ask(lives.0.shelter(), lives.0.speed * RUNS, tick);
    }
}

/// A place nobody is near has no fright in it: woken, its people are where
/// the clock has them, and nothing of a fear nobody saw carries over.
fn doze_off_fright(added: On<Add<crate::dormant::Dormant>>, mut commands: Commands) {
    if let Ok(mut body) = commands.get_entity(added.entity) {
        body.remove::<(Sheltering, rareicon_world::heart::Heart, Frights)>();
    }
}

/// Where villagers are asked to go about their day: what anything that walks
/// them otherwise (a job, a journey) asks after.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct GoAbout;

/// A streamed place whose people are up.
#[derive(Component)]
pub(crate) struct Lived;

/// A streamed place nobody has been put up in yet.
type Unlived = (With<rareicon_world::settlement::Settlement>, Without<Lived>);

/// A generated place that came near somebody, peopled: its squads at their
/// posts and everybody in it where the hour has them, all of them going when
/// it goes. They are a function of the place and the clock, so a place that
/// goes and comes back has the same people where they would have been.
///
/// Asked again every tick until its layout can be had: peopled once, on the
/// tick it was spawned, a place whose layout was locked that moment stayed
/// empty for as long as it stood.
fn people_places(
    mut commands: Commands,
    places: Query<(Entity, &rareicon_world::generated::Generated), Unlived>,
    hours: Res<Hours>,
    beds: Option<Res<Beds>>,
    journeys: Res<crate::trips::Journeys>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    for (settlement, generated) in &places {
        if let Some(place) = rareicon_world::generated::laid(generated.region) {
            commands.entity(settlement).insert(Lived);
            people_a_place(
                &mut commands,
                settlement,
                &place,
                &hours,
                beds.as_deref(),
                &journeys,
                &mut parish,
                &mut allocator,
            );
        }
    }
}

/// Raised by the realm rather than by their place: a commuter, who is
/// wherever the clock has them, and anybody away between places.
fn kept_by_the_realm(villager: &Villager, journeys: &crate::trips::Journeys) -> bool {
    villager.commute.is_some()
        || journeys.afield(&crate::trips::Who::Dweller(
            villager.settlement,
            villager.nth,
        ))
}

#[allow(clippy::too_many_arguments)]
fn people_a_place(
    commands: &mut Commands,
    settlement: Entity,
    place: &rareicon_world::generated::Place,
    hours: &Hours,
    beds: Option<&Beds>,
    journeys: &crate::trips::Journeys,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
) {
    let mut scouts = rareicon_world::squad::squads_of_place(place);
    scouts.retain(|scout| {
        !journeys.afield(&crate::trips::Who::Post(scout.town, scout.squad, scout.nth))
    });
    crate::squads::raise_watch(commands, scouts, Some(settlement), parish, allocator);
    for villager in rareicon_world::villagers::residents_of(place).iter() {
        if beds.is_some_and(|beds| beds.has_left(villager)) || kept_by_the_realm(villager, journeys)
        {
            continue;
        }
        let body = put_up(commands, villager, hours, parish, allocator);
        commands.entity(body).insert(LivesIn(settlement));
    }
}

/// A household that left is gone from the streets, and one that came is put
/// up where the hour has them.
fn follow_households(
    mut commands: Commands,
    mut moved: MessageReader<crate::places::Moved>,
    hours: Res<Hours>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    dwellers: Query<(Entity, &Lives, &Position)>,
    places: Query<(Entity, &rareicon_world::generated::Generated), With<Lived>>,
) {
    for moved in moved.read() {
        if !moved.back {
            for (body, lives, at) in &dwellers {
                if !lives.0.lives_at(moved.house) {
                    continue;
                }
                match moved.bound {
                    Some(there) => {
                        commands.entity(body).insert(crate::trips::Travelling::new(
                            rareicon_world::transport::trip::Trip {
                                from: at.0,
                                to: there.at,
                                set_out: hours.0,
                                pace: rareicon_world::sheet::WALK_SPEED,
                            },
                            there.storey,
                            crate::trips::Errand::Move,
                        ));
                    }
                    None => commands.entity(body).despawn(),
                }
            }
            continue;
        }
        let (people, settlement): (Arc<[Villager]>, _) = match moved.house.region {
            Some(region) => {
                let Some(place) = rareicon_world::generated::laid(region) else {
                    continue;
                };
                let settlement = places
                    .iter()
                    .find(|(_, generated)| generated.region == region)
                    .map(|(settlement, _)| settlement);
                // An unstreamed place raises its people itself when it streams in.
                let Some(settlement) = settlement else {
                    continue;
                };
                (
                    rareicon_world::villagers::residents_of(&place),
                    Some(settlement),
                )
            }
            None => (villagers(), None),
        };
        for villager in people.iter().filter(|v| v.lives_at(moved.house)) {
            let body = put_up(&mut commands, villager, &hours, &mut parish, &mut allocator);
            if let Some(settlement) = settlement {
                commands.entity(body).insert(LivesIn(settlement));
            }
        }
    }
}

/// The villager or airship hand in reach of the speaker nearest where they
/// spoke, answering; a villager with a line for the hour too.
fn answer(
    mut commands: Commands,
    time: Res<Time>,
    hours: Res<Hours>,
    mut spoken: MessageReader<SpokenTo>,
    mut addressed: MessageWriter<crate::converse::Addressed>,
    dwellers: Query<(Entity, &Lives, &Position)>,
    crew: Query<(Entity, &crate::crew::Crewing, &Position)>,
) {
    let reach = Deed::Talk.reach() + REACH_SLACK;
    for asked in spoken.read() {
        let near =
            |at: &Position| rareicon_world::structures::within(asked.by, at.0, reach, hours.0);
        let away = |at: &Position| at.0.distance_squared(asked.at);
        let heard = dwellers
            .iter()
            .filter(|(.., at)| near(at))
            .min_by(|(.., one), (.., two)| away(one).total_cmp(&away(two)));
        let hand = crew
            .iter()
            .filter(|(.., at)| near(at))
            .min_by(|(.., one), (.., two)| away(one).total_cmp(&away(two)))
            .filter(|(.., at)| heard.is_none_or(|(.., theirs)| away(at) < away(theirs)));
        if let Some((body, crewing, _)) = hand {
            let hand = &crewing.0;
            addressed.write(crate::converse::Addressed {
                link: asked.link,
                body,
                npc: hand.npc,
                name: hand.name,
                graph: hand.graph(),
                words: hand.words(hours.0),
            });
            continue;
        }
        let Some((body, who, _)) = heard else {
            debug!(
                "spoken to at {} from {}: nobody in reach",
                asked.at, asked.by
            );
            continue;
        };
        addressed.write(crate::converse::Addressed {
            link: asked.link,
            body,
            npc: who.0.npc,
            name: who.0.name,
            graph: None,
            words: Vec::new(),
        });
        let Some(line) = who.0.says(hours.0) else {
            continue;
        };
        commands
            .entity(body)
            .insert((Saying::from(line), SaidAt(time.elapsed_secs())));
    }
}

/// `line` said aloud over `body`, as of `now`, for as long as any line is.
pub(crate) fn say(commands: &mut Commands, body: Entity, line: impl Into<Saying>, now: f32) {
    commands.entity(body).try_insert((line.into(), SaidAt(now)));
}

/// A line comes off its speaker once it has been up long enough to read.
fn fall_quiet(mut commands: Commands, time: Res<Time>, said: Query<(Entity, &SaidAt)>) {
    for (body, at) in &said {
        if time.elapsed_secs() - at.0 >= SAID_FOR {
            commands.entity(body).remove::<(Saying, SaidAt)>();
        }
    }
}

/// A look off their number, so a village is not one face, out of the
/// [`crate::squads::LOOKS`] everybody of the realm's bodies is drawn from.
fn outfit_of(villager: &Villager) -> u8 {
    (rareicon_world::noise::hash(IVec2::new(i32::from(villager.nth), 7121)) % crate::squads::LOOKS)
        as u8
}

/// Everybody, where their day has them, the first time anybody is here to
/// see them: a body replicated before the server has a client has nobody to
/// be sent to.
fn people(
    mut commands: Commands,
    hours: Res<Hours>,
    players: Query<(), With<PlayerId>>,
    beds: Option<Res<Beds>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    if players.is_empty() {
        return;
    }
    let all = villagers();
    for villager in all.iter() {
        if beds.as_ref().is_some_and(|beds| beds.has_left(villager)) {
            continue;
        }
        put_up(&mut commands, villager, &hours, &mut parish, &mut allocator);
    }
    commands.insert_resource(Peopled(all));
}

/// A body for `villager`, where their day has them.
fn put_up(
    commands: &mut Commands,
    villager: &Villager,
    hours: &Hours,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
) -> Entity {
    put_up_at(
        commands,
        villager,
        villager.goal(hours.0),
        parish,
        allocator,
    )
}

/// `villager` standing at `spot`, from where their day takes them on.
pub(crate) fn put_up_at(
    commands: &mut Commands,
    villager: &Villager,
    spot: rareicon_world::villagers::Spot,
    parish: &mut Parish,
    allocator: &mut RoomAllocator,
) -> Entity {
    let cell = cell_of(spot.at);
    let room = parish.room(cell, allocator);
    let mut body = commands.spawn((
        Dweller(villager.nth),
        Lives(villager.clone()),
        NpcId(villager.npc.0),
        PlayerName(villager.name.to_string()),
        Outfit(outfit_of(villager)),
        // Dressed in what their row wears, as anybody is: never the starting
        // clothes a body is otherwise drawn in.
        Wearing(Wardrobe::of(rareicon_world::items::worn_by(villager.npc))),
        // A real body like anybody's: it can fall, and gets up at home.
        (Health::full(whole(villager.npc)), Home(villager.home.at)),
        Position(spot.at),
        (Velocity(Vec2::ZERO), spot.storey),
        Headway::default(),
        crate::walk::Paced::default(),
        Replicate::to_clients(NetworkTarget::All),
        Standing(cell),
        Rooms::single(room),
        InterpolationTarget::to_clients(NetworkTarget::All),
    ));
    if let Some(lungs) = crate::lungs::lungs_of(villager.npc) {
        body.insert(lungs);
    }
    body.id()
}

/// Once what stands has changed, everybody is who the villages make them
/// now: a body whose row still lives in its settlement goes on as that
/// villager from where it stands, to wherever their trade is now; one whose
/// row no longer does goes; and somebody new is put up where their day has
/// them.
#[allow(clippy::too_many_arguments)]
fn resettle(
    mut commands: Commands,
    mut rebuilt: MessageReader<Rebuilt>,
    peopled: Option<ResMut<Peopled>>,
    hours: Res<Hours>,
    beds: Option<Res<Beds>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    mut dwellers: Query<(Entity, &mut Dweller, &Lives), Without<LivesIn>>,
) {
    if rebuilt.read().count() == 0 {
        return;
    }
    let Some(mut peopled) = peopled else {
        return;
    };
    let now = villagers();
    let mut taken = vec![false; now.len()];
    let mut became: Vec<Option<u16>> = Vec::with_capacity(peopled.0.len());
    for was in peopled.0.iter() {
        let found = now.iter().enumerate().position(|(at, villager)| {
            !taken[at] && villager.settlement == was.settlement && villager.npc == was.npc
        });
        if let Some(at) = found {
            taken[at] = true;
        }
        became.push(found.map(|at| at as u16));
    }
    for (body, mut who, lives) in &mut dwellers {
        // A generated place's people are numbered off their region.
        let listed = peopled
            .0
            .get(usize::from(who.0))
            .is_some_and(|was| was.settlement == lives.0.settlement && was.npc == lives.0.npc);
        if !listed {
            continue;
        }
        match became.get(usize::from(who.0)).copied().flatten() {
            Some(nth) => {
                who.set_if_neq(Dweller(nth));
                let villager = &now[usize::from(nth)];
                commands
                    .entity(body)
                    .insert((Home(villager.home.at), Lives(villager.clone())));
            }
            None => commands.entity(body).despawn(),
        }
    }
    for (villager, _) in now.iter().zip(&taken).filter(|(_, taken)| !**taken) {
        if beds.as_ref().is_some_and(|beds| beds.has_left(villager)) {
            continue;
        }
        put_up(&mut commands, villager, &hours, &mut parish, &mut allocator);
    }
    peopled.0 = now;
}

/// Who a villager is and where they are asked to go.
type Walking = (&'static Lives, &'static mut crate::navigate::Navigating);

/// Up, near somebody, and not away on a journey or at a job.
type AtHome = (
    Without<crate::session::Fallen>,
    Without<crate::dormant::Dormant>,
    Without<crate::trips::Travelling>,
    Without<crate::job::Job>,
);

/// Asks for each villager to be walked to where the hour has them; `navigate`
/// walks them there by the way a companion walks to its place.
pub(crate) fn go_about(
    asking: crate::navigate::Asking,
    mut walkers: Query<Walking, AtHome>,
    payroll: Option<Res<crate::wages::Payroll>>,
) {
    let (now, tick) = (asking.now(), asking.tick());
    for (who, mut navigating) in &mut walkers {
        let walked_out = || payroll.as_ref().is_some_and(|pay| pay.walked_out(&who.0));
        let goal = match who.0.doing(now) {
            rareicon_world::villagers::Doing::Work if walked_out() => who.0.home,
            _ => who.0.goal(now),
        };
        navigating.ask(goal, who.0.speed, tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::{LEAVES_STATION, Storey};
    use rareicon_world::villagers::{Doing, Spot};
    use rareicon_world::{WorldTime, world_to_tile};

    fn a_village(hour: f32) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.0 + f64::from(hour) / 24.0)))
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                go_about.in_set(crate::navigate::NavSet::Decide),
            );
        app
    }

    fn walk(app: &mut App, seconds: f32) {
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..(seconds / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedFirst);
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    fn put(app: &mut App, villager: &Villager, spot: Spot) -> Entity {
        app.world_mut()
            .spawn((
                Dweller(villager.nth),
                Lives(villager.clone()),
                Position(spot.at),
                Velocity(Vec2::ZERO),
                spot.storey,
                Headway::default(),
            ))
            .id()
    }

    #[test]
    fn a_household_that_leaves_goes_and_one_that_comes_is_put_up() {
        let home = villagers()[0].lives_in;
        let key = rareicon_world::structures::HouseKey {
            id: home,
            region: None,
        };
        let household = villagers().iter().filter(|v| v.lives_at(key)).count();
        let mut app = a_village(10.0);
        app.add_message::<crate::places::Moved>()
            .add_systems(FixedUpdate, follow_households);
        for villager in villagers().iter() {
            put(&mut app, villager, villager.goal(WorldTime::from_days(3.4)));
        }
        let living = |app: &mut App| {
            app.world_mut()
                .query::<&Lives>()
                .iter(app.world())
                .filter(|lives| lives.0.lives_at(key))
                .count()
        };
        assert_eq!(living(&mut app), household);
        app.world_mut().write_message(crate::places::Moved {
            house: key,
            back: false,
            bound: None,
        });
        walk(&mut app, 0.1);
        assert_eq!(living(&mut app), 0, "a household that left is still about");
        app.world_mut().write_message(crate::places::Moved {
            house: key,
            back: true,
            bound: None,
        });
        walk(&mut app, 0.1);
        assert_eq!(
            living(&mut app),
            household,
            "the new household was not put up"
        );
    }

    #[test]
    fn a_household_arriving_in_an_unstreamed_place_is_left_to_the_place() {
        let (region, villager) = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(|region| {
                let place = rareicon_world::generated::place(region)?;
                let villager = rareicon_world::villagers::residents_of(&place)
                    .first()
                    .cloned()?;
                Some((region, villager))
            })
            .next()
            .expect("a generated place with people");
        let key = rareicon_world::structures::HouseKey {
            id: villager.lives_in,
            region: Some(region),
        };
        let mut app = a_village(10.0);
        app.add_message::<crate::places::Moved>()
            .add_systems(FixedUpdate, follow_households);
        let arrive = |app: &mut App| {
            app.world_mut().write_message(crate::places::Moved {
                house: key,
                back: true,
                bound: None,
            });
            walk(app, 0.1);
        };
        let bodies = |app: &mut App| {
            app.world_mut()
                .query::<(&Lives, Option<&LivesIn>)>()
                .iter(app.world())
                .map(|(_, owner)| owner.map(|owner| owner.0))
                .collect::<Vec<_>>()
        };
        arrive(&mut app);
        assert!(bodies(&mut app).is_empty(), "put up with no place to own");

        let settlement = app
            .world_mut()
            .spawn((Lived, rareicon_world::generated::Generated { region }))
            .id();
        arrive(&mut app);
        let owners = bodies(&mut app);
        assert!(!owners.is_empty(), "nobody was put up in a streamed place");
        assert!(owners.iter().all(|owner| *owner == Some(settlement)));
    }

    #[test]
    fn a_household_bound_elsewhere_walks_off_and_is_gone_when_it_gets_there() {
        let walker = villagers()[0].clone();
        let key = rareicon_world::structures::HouseKey {
            id: walker.lives_in,
            region: None,
        };
        let mut app = a_village(10.0);
        app.add_message::<crate::places::Moved>()
            .add_plugins(crate::trips::TripPlugin)
            .add_systems(FixedUpdate, follow_households);
        let at = walker.goal(WorldTime::from_days(3.4));
        let body = put(&mut app, &walker, at);
        let there = Spot {
            at: at.at + Vec2::new(rareicon_world::TILE_SIZE as f32 * 2.0, 0.0),
            storey: at.storey,
        };
        app.world_mut().write_message(crate::places::Moved {
            house: key,
            back: false,
            bound: Some(there),
        });
        walk(&mut app, 0.1);
        assert!(
            app.world()
                .get::<crate::trips::Travelling>(body)
                .is_some_and(|on| on.errand == crate::trips::Errand::Move),
            "it did not set out"
        );
        for _ in 0..60 {
            if app.world().get_entity(body).is_err() {
                break;
            }
            let hours = app.world().resource::<Hours>().0;
            app.insert_resource(Hours(WorldTime {
                elapsed: hours.elapsed + 0.5,
            }));
            walk(&mut app, 0.5);
        }
        assert!(app.world().get_entity(body).is_err(), "it never got there");
    }

    fn long_field() -> &'static rareicon_world::settlement::SettlementRow {
        rareicon_world::settlement::settlements()
            .iter()
            .find(|row| row.slug == "long-field-village")
            .expect("Long Field")
    }

    fn by_slug(slug: &str) -> Villager {
        villagers()
            .iter()
            .filter(|villager| villager.settlement == long_field().id)
            .find(|villager| villager.npc == rareicon_world::sheet::NpcId::of(slug))
            .cloned()
            .expect("a villager of that row")
    }

    /// Nobody is up until somebody is here, and then everybody is, once.
    #[test]
    fn the_village_is_peopled_when_somebody_comes() {
        let mut app = a_village(12.0);
        app.add_systems(Update, people.run_if(not(resource_exists::<Peopled>)));
        app.update();
        let count = |app: &mut App| {
            app.world_mut()
                .query::<&Dweller>()
                .iter(app.world())
                .count()
        };
        assert_eq!(count(&mut app), 0, "peopled for nobody");
        app.world_mut().spawn(PlayerId(1));
        app.update();
        app.update();
        assert_eq!(count(&mut app), villagers().len());
    }

    fn at_eight() -> rareicon_world::WorldTime {
        WorldTime::from_days(3.0 + 8.0 / 24.0)
    }

    /// The bakery stood on the inn's lot and the old bakery made a bothy, the
    /// baker's body goes on as the baker of the new bakery, from where it
    /// stands, and the innkeeper's goes.
    #[test]
    fn a_swapped_business_takes_its_trade_with_it() {
        use bevy::ecs::schedule::SingleThreadedExecutor;
        use rareicon_world::estate::{self, Estate, LotRef, Stand, Swap, Town};
        let town = Town::Row(long_field().id);
        let built_as = |lot: u16, slug: &str| {
            let lot = LotRef { town, lot };
            Swap::Lot {
                lot,
                to: Some(Stand {
                    building: rareicon_world::settlement::RowId::of(slug),
                    ..Estate::rows().stand(lot).unwrap()
                }),
            }
        };
        estate::scoped(Estate::rows(), || {
            let mut app = a_village(8.0);
            app.add_message::<Rebuilt>().add_systems(Update, resettle);
            app.edit_schedule(Update, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
            let all = villagers();
            for villager in all.iter() {
                put(&mut app, villager, villager.goal(at_eight()));
            }
            app.insert_resource(Peopled(all));
            let of = |app: &mut App, slug: &str| -> Vec<(Entity, Villager)> {
                let all = villagers();
                app.world_mut()
                    .query::<(Entity, &Dweller)>()
                    .iter(app.world())
                    .map(|(body, who)| (body, all[usize::from(who.0)].clone()))
                    .filter(|(_, villager)| villager.settlement == long_field().id)
                    .filter(|(_, villager)| villager.npc == rareicon_world::sheet::NpcId::of(slug))
                    .collect()
            };
            let (baker, was) = of(&mut app, "baker").remove(0);
            assert_eq!(was.works_in, Some(4));
            assert_eq!(of(&mut app, "innkeeper").len(), 1);
            for swap in [built_as(4, "bothy"), built_as(2, "bakery")] {
                estate::change(swap);
                app.world_mut().write_message(Rebuilt {
                    swap,
                    touched: Vec::new(),
                });
            }
            app.update();
            let bakers = of(&mut app, "baker");
            assert_eq!(bakers.len(), 1);
            assert_eq!(bakers[0].0, baker, "the baker's body is kept");
            assert_eq!(bakers[0].1.works_in, Some(2));
            assert!(of(&mut app, "innkeeper").is_empty());
            let bodies = app
                .world_mut()
                .query::<&Dweller>()
                .iter(app.world())
                .count();
            assert_eq!(bodies, villagers().len());
        });
    }

    #[test]
    fn a_rebuilt_lot_leaves_a_generated_places_people_alone() {
        use rareicon_world::estate::{Estate, LotRef, Swap, Town};
        let (region, stranger) = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .find_map(|region| {
                let place = rareicon_world::generated::place(region)?;
                let villager = rareicon_world::villagers::residents_of(&place)
                    .first()
                    .cloned()?;
                Some((region, villager))
            })
            .expect("a generated place with people");
        let mut app = a_village(8.0);
        app.add_message::<Rebuilt>().add_systems(Update, resettle);
        let all = villagers();
        app.insert_resource(Peopled(all.clone()));
        let listed = put(&mut app, &all[0], all[0].goal(at_eight()));
        // Numbered as one of the listed, and past the last of them.
        let mut away = Vec::new();
        for nth in [0, u16::MAX] {
            let mut villager = stranger.clone();
            villager.nth = nth;
            let who = crate::trips::Who::Dweller(villager.settlement, nth);
            let spot = villager.goal(at_eight());
            let commuter = put(&mut app, &villager, spot);
            app.world_mut()
                .entity_mut(commuter)
                .insert(crate::commuters::Commuter(region));
            let afield = put(&mut app, &villager, spot);
            app.world_mut()
                .entity_mut(afield)
                .insert(crate::trips::Afield(who));
            away.extend([(commuter, nth), (afield, nth)]);
        }
        let lot = LotRef {
            town: Town::Row(long_field().id),
            lot: 4,
        };
        app.world_mut().write_message(Rebuilt {
            swap: Swap::Lot {
                lot,
                to: Estate::rows().stand(lot),
            },
            touched: Vec::new(),
        });
        app.update();
        assert!(
            app.world().get::<Home>(listed).is_some(),
            "resettle never ran"
        );
        for (body, nth) in away {
            let lives = app.world().get::<Lives>(body).expect("sent away");
            assert_eq!(lives.0.settlement, stranger.settlement);
            assert_eq!(app.world().get::<Dweller>(body), Some(&Dweller(nth)));
            assert!(app.world().get::<Home>(body).is_none(), "rehomed");
        }
    }

    /// The baker, at dawn on the square with the oven waiting, walks in at the
    /// bakery's door to it.
    #[test]
    fn a_baker_walks_in_to_the_oven() {
        let baker = by_slug("baker");
        let mut app = a_village(8.0);
        assert_eq!(baker.doing(app.world().resource::<Hours>().0), Doing::Work);
        let square = long_field()
            .grounds
            .iter()
            .find(|ground| ground.kind == rareicon_world::settlement::Lay::Paving)
            .expect("a square");
        let from =
            (square.low.as_vec2() + square.size.as_vec2() / 2.0) * rareicon_world::TILE_SIZE as f32;
        let body = put(
            &mut app,
            &baker,
            Spot {
                at: from,
                storey: Storey::GROUND,
            },
        );
        walk(&mut app, 40.0);
        let at = app.world().get::<Position>(body).unwrap().0;
        let station = baker.station.unwrap().at;
        assert!(
            at.distance(station) <= LEAVES_STATION,
            "stopped at {at} ({:?}), the oven's spot is {station} ({:?})",
            world_to_tile(at),
            world_to_tile(station)
        );
        assert_eq!(app.world().get::<Velocity>(body).unwrap().0, Vec2::ZERO);
    }

    /// [`a_village`] where a foe can be seen and run from.
    fn a_wary_village(hour: f32) -> App {
        let mut app = a_village(hour);
        app.add_plugins(crate::near::NearPlugin)
            .init_resource::<Alarms>()
            .add_observer(doze_off_fright)
            .add_systems(
                FixedUpdate,
                (
                    take_fright
                        .in_set(crate::navigate::NavSet::Decide)
                        .after(crate::near::NearSet),
                    run_for_shelter.in_set(crate::navigate::NavSet::Overrule),
                ),
            );
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    fn goblin(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                mmorpg_net::dim2::Beast {
                    npc: rareicon_world::sheet::NpcId::of("goblin"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at),
                Storey::GROUND,
                Health::full(100),
            ))
            .id()
    }

    fn sheltering(app: &App, body: Entity) -> bool {
        app.world().get::<Sheltering>(body).is_some()
    }

    /// A baker crossing the square to the oven with a goblin by them runs
    /// home instead, and once it has been clear a while makes for work again.
    #[test]
    fn a_villager_runs_home_from_a_foe_and_back_once_it_is_clear() {
        use rareicon_world::villagers::SEES_A_FOE;
        let baker = by_slug("baker");
        let (station, home) = (baker.station.unwrap(), baker.shelter());
        let mut app = a_wary_village(12.0);
        assert_eq!(baker.goal(app.world().resource::<Hours>().0), station);
        let square = Vec2::new(-296.0, 120.0);
        let body = put(
            &mut app,
            &baker,
            Spot {
                at: square,
                storey: Storey::GROUND,
            },
        );
        let foe = goblin(&mut app, square + Vec2::new(SEES_A_FOE * 0.5, 0.0));
        walk(&mut app, 30.0);
        let at = app.world().get::<Position>(body).unwrap().0;
        assert!(sheltering(&app, body), "the baker never took fright");
        assert!(
            at.distance(home.at) <= LEAVES_STATION,
            "ran for {at}, home is {}",
            home.at
        );

        app.world_mut().despawn(foe);
        walk(&mut app, 45.0);
        assert!(!sheltering(&app, body), "the baker kept to shelter");
        let navigating = app.world().get::<crate::navigate::Navigating>(body);
        assert_eq!(
            navigating.and_then(|navigating| navigating.goal()),
            Some(station),
            "not back to the oven"
        );

        walk(&mut app, 15.0);
        assert!(
            app.world()
                .get::<rareicon_world::heart::Heart>(body)
                .is_none(),
            "the scar outlasted the calm"
        );
    }

    /// One who sees a foe raises the alarm for everybody in earshot, who go in
    /// at the second, and nobody further off.
    #[test]
    fn the_alarm_carries_as_far_as_it_is_heard() {
        use rareicon_world::villagers::{HEARS_THE_ALARM, SEES_A_FOE};
        let baker = by_slug("baker");
        let mut app = a_wary_village(8.0);
        let here = baker.station.unwrap().at;
        let away = |off: f32| Spot {
            at: here + Vec2::new(0.0, off),
            storey: Storey::GROUND,
        };
        let seer = put(&mut app, &baker, away(0.0));
        let hearer = put(&mut app, &baker, away(SEES_A_FOE * 1.5));
        let deaf = put(&mut app, &baker, away(HEARS_THE_ALARM * 1.5));
        goblin(&mut app, here - Vec2::new(0.0, SEES_A_FOE * 0.5));
        walk(&mut app, 0.3);
        assert!(sheltering(&app, seer));
        assert!(!sheltering(&app, hearer), "one alarm sent the hearer in");
        let second = goblin(&mut app, here + Vec2::new(SEES_A_FOE * 1.5, 0.0));
        app.world_mut().spawn(rareicon_world::watch::Sighted(vec![(
            second,
            here + Vec2::new(SEES_A_FOE * 1.5, 0.0),
        )]));
        walk(&mut app, 0.3);
        assert!(sheltering(&app, hearer), "the alarm was not heard");
        assert!(!sheltering(&app, deaf), "the alarm carried too far");
    }

    /// A place gone quiet keeps no fright: woken, its people are where the
    /// clock has them.
    #[test]
    fn dozing_off_ends_a_fright() {
        let baker = by_slug("baker");
        let mut app = a_wary_village(8.0);
        let body = put(&mut app, &baker, baker.station.unwrap());
        let mut heart = rareicon_world::heart::Heart::default();
        heart.sighted();
        app.world_mut()
            .entity_mut(body)
            .insert((Sheltering, heart, Frights::default()));
        app.world_mut()
            .entity_mut(body)
            .insert(crate::dormant::Dormant);
        assert!(!sheltering(&app, body));
        assert!(
            app.world()
                .get::<rareicon_world::heart::Heart>(body)
                .is_none(),
            "a broken heart outlasted the doze"
        );
    }

    /// The baker, at the oven at dusk, walks out round the bakery and home:
    /// the way round costs more than a field spreads, though home is near.
    #[test]
    fn a_baker_walks_home_from_the_oven() {
        let baker = by_slug("baker");
        let mut app = a_village(19.5);
        let body = put(&mut app, &baker, baker.station.unwrap());
        walk(&mut app, 40.0);
        let at = app.world().get::<Position>(body).unwrap().0;
        assert!(
            at.distance(baker.home.at) <= LEAVES_STATION,
            "stopped at {at} ({:?})",
            world_to_tile(at)
        );
    }

    fn talking(hour: f32) -> App {
        let mut app = a_village(hour);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(100),
        ))
        .add_message::<SpokenTo>()
        .add_message::<crate::converse::Addressed>()
        .add_systems(Update, (answer, fall_quiet).chain());
        app
    }

    fn saying(app: &App, body: Entity) -> Option<Saying> {
        app.world().get::<Saying>(body).cloned()
    }

    /// Spoken to at noon the baker answers with a line of the row's, for a
    /// few seconds, and then falls quiet; at night, from bed, with another.
    #[test]
    fn a_villager_spoken_to_answers_and_falls_quiet() {
        let baker = by_slug("baker");
        for hour in [12.0, 0.5] {
            let mut app = talking(hour);
            let stood = baker.goal(app.world().resource::<Hours>().0);
            let body = put(&mut app, &baker, stood);
            app.update();
            app.world_mut().write_message(SpokenTo {
                link: Entity::PLACEHOLDER,
                by: stood.at + Vec2::new(12.0, 0.0),
                at: stood.at,
            });
            app.update();
            let said = baker.says(app.world().resource::<Hours>().0);
            assert!(said.is_some());
            assert_eq!(saying(&app, body), said.map(Saying::from), "at {hour}");
            for _ in 0..((SAID_FOR / 0.1) as usize + 2) {
                app.update();
            }
            assert_eq!(saying(&app, body), None, "still talking at {hour}");
        }
    }

    /// Nobody answers somebody calling from across the village.
    #[test]
    fn nobody_answers_from_out_of_reach() {
        let baker = by_slug("baker");
        let mut app = talking(12.0);
        let stood = baker.goal(app.world().resource::<Hours>().0);
        let body = put(&mut app, &baker, stood);
        app.update();
        app.world_mut().write_message(SpokenTo {
            link: Entity::PLACEHOLDER,
            by: stood.at + Vec2::new(200.0, 0.0),
            at: stood.at,
        });
        app.update();
        assert_eq!(saying(&app, body), None);
    }

    /// The innkeeper goes up the inn's stair to bed.
    #[test]
    fn an_innkeeper_goes_upstairs_to_bed() {
        let innkeeper = by_slug("innkeeper");
        assert_ne!(
            innkeeper.bed.storey,
            Storey::GROUND,
            "the inn's beds are upstairs"
        );
        let mut app = a_village(23.9);
        let body = put(&mut app, &innkeeper, innkeeper.station.unwrap());
        walk(&mut app, 40.0);
        let at = app.world().get::<Position>(body).unwrap().0;
        assert_eq!(
            *app.world().get::<Storey>(body).unwrap(),
            innkeeper.bed.storey
        );
        assert!(
            at.distance(innkeeper.bed.at) <= LEAVES_STATION,
            "in bed at {at}"
        );
    }
}

/// The whole server, as a player meets a generated place: walked into, it is
/// lived in and watched; walked away from, its people go with it.
#[cfg(test)]
mod generated {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use lightyear::prelude::RoomPlugin;
    use lightyear::prelude::server::ServerPlugins;
    use mmorpg_net::dim2::{Driven, PlayerInput, Storey};
    use mmorpg_net::{Outfit, TICK_HZ, dim2};
    use rareicon_world::settle_gen::Tier;

    use super::*;

    #[test]
    #[ignore = "raises the world round a player, a minute: cargo test -- --ignored"]
    fn a_generated_village_is_lived_in_while_somebody_is_near() {
        let place = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(rareicon_world::generated::place)
            .find(|place| place.tier as u8 >= Tier::Village as u8)
            .expect("a generated village near the middle of the world");
        let tile = rareicon_world::chunk::TILE_SIZE as f32;
        let middle = (place.row.origin.as_vec2() + place.row.extent.as_vec2() / 2.0) * tile;

        let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(ServerPlugins {
                tick_duration: tick,
            })
            .add_plugins(RoomPlugin)
            .add_plugins(dim2::ProtocolPlugin)
            .add_plugins(crate::RareiconServer);
        app.finish();
        app.cleanup();
        let player = app
            .world_mut()
            .spawn((
                PlayerId(9_001),
                PlayerName("visitor".into()),
                Outfit(0),
                Health::full(1000),
                Position(middle),
                (Velocity(Vec2::ZERO), Storey::GROUND),
                lightyear::input::native::prelude::ActionState::<PlayerInput>::default(),
                Driven,
            ))
            .id();
        let lived_in = |app: &mut App| {
            let residents = app
                .world_mut()
                .query_filtered::<(), (With<Lives>, With<LivesIn>)>()
                .iter(app.world())
                .count();
            let watch = app
                .world_mut()
                .query::<&crate::squads::Posted>()
                .iter(app.world())
                .filter(|posted| posted.0.town == place.row.id)
                .count();
            (residents, watch)
        };
        crate::waits::answered("the village laid out and spawned", || {
            app.update();
            app.world()
                .get_resource::<rareicon_world::generated::Streamed>()?
                .get(place.site.seed)
        });
        let mut seen = (0, 0);
        for _ in 0..600 {
            app.update();
            seen = lived_in(&mut app);
            if seen.0 > 0 && seen.1 > 0 {
                break;
            }
        }
        assert!(seen.0 > 0, "nobody lives in the generated {:?}", place.tier);
        assert_eq!(
            seen.1,
            rareicon_world::squad::squads_of_place(&place).len(),
            "its watch was not raised"
        );

        app.world_mut().get_mut::<Position>(player).unwrap().0 = middle + Vec2::splat(40_000.0);
        let mut gone = seen;
        for _ in 0..600 {
            app.update();
            gone = lived_in(&mut app);
            if gone == (0, 0) {
                break;
            }
        }
        assert_eq!(gone, (0, 0), "its people stayed after everybody left");
    }

    #[test]
    fn a_dweller_away_between_places_is_kept_by_the_realm() {
        let villager = rareicon_world::villagers::villagers()[0].clone();
        let mut journeys = crate::trips::Journeys::default();
        assert!(!kept_by_the_realm(&villager, &journeys));
        journeys.set_afield(
            crate::trips::Who::Dweller(villager.settlement, villager.nth),
            crate::trips::Travelling::new(
                rareicon_world::transport::trip::Trip {
                    from: villager.home.at,
                    to: villager.home.at + Vec2::new(4000.0, 0.0),
                    set_out: rareicon_world::WorldTime::from_days(1.0),
                    pace: villager.speed,
                },
                villager.home.storey,
                crate::trips::Errand::Replace,
            ),
            crate::trips::Wayfarer::Dweller(
                villager.clone(),
                rareicon_world::estate::Town::Row(villager.settlement),
            ),
        );
        assert!(kept_by_the_realm(&villager, &journeys));
    }
}
