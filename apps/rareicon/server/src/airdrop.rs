//! A city's airborne squads, and the warship that drops them on a fight.
//!
//! Who they are, where the warship flies and how a glide comes down are
//! `rareicon_world::airdrop`; this is the drill, each step of it a component
//! a trooper carries while it is at that step, so every system asks for the
//! troopers at its own step and no other:
//!
//! - at its post, with none of them, walking back to it;
//! - [`Boarding`]: called up, and on its way up its tower to the warship;
//! - [`Embarked`]: in the hold, carried with it, seen by nobody;
//! - [`Descent`]: out of the door and coming down, out of every blow's reach;
//! - [`Engaged`]: down, and fighting round where it landed until nothing is
//!   left to fight, when it is back to its post.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Downed, Position, Storey, Velocity, Wearing};
use mmorpg_net::{Health, Mana, NpcId, Outfit, PlayerId, PlayerName};
use rareicon_world::WorldTime;
use rareicon_world::airdrop::{
    ALERT, Coming, Descent, Embarked, Sortie, Wing, airborne, landing, outside, wing_of,
};
use rareicon_world::items::{Wardrobe, kit_companion};
use rareicon_world::settlement::{RowId, settlements};
use rareicon_world::sheet::{RUN_SPEED, WALK_SPEED};
use rareicon_world::squad::Scout;

use crate::conduct::{Acts, Can, Conduct, Style};
use crate::hours::Hours;
use crate::pack::Carrying;
use crate::route::Headway;
use crate::session::{Fallen, Home};
use crate::sight::{Parish, Standing, cell_of};
use crate::spells::{Gathering, HealsSelf};
use crate::squads::{Foe, fair_game, mana_of, outfit_of};
use crate::vitals::{Mending, whole};

/// A city's warship, whose troopers are its [`Stick`].
#[derive(Component, Debug, Clone, Copy)]
pub struct Warship {
    /// The city it flies for.
    pub town: RowId,
    /// Where it lies and is boarded.
    pub wing: Wing,
}

/// A trooper's warship.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Stick)]
pub struct CarriedBy(pub Entity);

/// A warship's troopers.
#[derive(Component, Debug, Default, PartialEq, Eq)]
#[relationship_target(relationship = CarriedBy, linked_spawn)]
pub struct Stick(Vec<Entity>);

/// One of a city's airborne troopers, and its post on the square.
#[derive(Component, Debug, Clone, PartialEq)]
#[require(crate::navigate::Navigating)]
pub struct Trooper(pub Scout);

/// A warship called out, and the creature it was called out against.
#[derive(Component, Debug, Clone, Copy)]
pub struct Called {
    foe: Entity,
    since: WorldTime,
}

/// Where each of a sortie's stick lands, in the order they jump.
#[derive(Component, Debug, Clone)]
struct Drop(Vec<Vec2>);

/// Called up and making for the warship.
#[derive(Component, Debug, Default)]
pub struct Boarding;

/// Which of its stick a trooper is, in the order they go out of the door.
#[derive(Component, Debug, Clone, Copy)]
struct Jumps(usize);

/// Down and fighting round where it landed.
#[derive(Component, Debug, Clone, Copy)]
pub struct Engaged {
    zone: Vec2,
    /// Seconds with nothing left to fight.
    quiet: f32,
}

/// How long a warship waits for its stick to board before it goes with
/// whoever is aboard, in seconds.
const BOARD_WAIT: f64 = 90.0;

/// How near the boarding spot a trooper has to be to step aboard, in world
/// pixels.
const ABOARD_AT: f32 = 12.0;

/// How near a creature has to be for a trooper on the ground to go for it, in
/// world pixels: twelve tiles, it having been sent to fight.
const NOTICE: f32 = 192.0;

/// How far a chase may take a trooper from where it landed, in world pixels.
const LEASH: f32 = 320.0;

/// Seconds with nothing to fight before a trooper walks home.
const STAND_DOWN: f32 = 4.0;

/// Present once the airborne squads are raised.
#[derive(Resource)]
struct Raised;

pub struct AirdropPlugin;

impl Plugin for AirdropPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            raise.run_if(
                not(resource_exists::<Raised>).and_then(|| rareicon_world::warm::WATCH.done()),
            ),
        )
        .add_systems(
            FixedUpdate,
            (
                stand_down_the_fallen,
                alert,
                board,
                launch,
                carry,
                jump,
                glide,
                stand_down.before(crate::conduct::decide),
                march,
                dock,
            )
                .chain()
                .after(crate::movement::come_down_walls)
                .in_set(crate::navigate::NavSet::Decide),
        );
    }
}

/// Each city's warship at its tower and its troopers at their posts, the
/// first time anybody is here to see them, as `squads::raise` does.
fn raise(
    mut commands: Commands,
    players: Query<(), With<PlayerId>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    if players.is_empty() {
        return;
    }
    let mut warships: Vec<(RowId, Entity)> = Vec::new();
    for scout in airborne() {
        let carried_by = match warships.iter().find(|(town, _)| *town == scout.town) {
            Some((_, warship)) => *warship,
            None => {
                let Some(wing) = settlements()
                    .iter()
                    .find(|row| row.id == scout.town)
                    .and_then(wing_of)
                else {
                    continue;
                };
                let warship = commands
                    .spawn(Warship {
                        town: scout.town,
                        wing,
                    })
                    .id();
                warships.push((scout.town, warship));
                warship
            }
        };
        let cell = cell_of(scout.post.at);
        let room = parish.room(cell, &mut allocator);
        let rage = crate::vitals::rage_of(scout.npc);
        let lungs = crate::lungs::lungs_of(scout.npc);
        let mut body = commands.spawn((
            // Its stick is the band that comes for it.
            (CarriedBy(carried_by), crate::band::InBand(carried_by)),
            NpcId(scout.npc.0),
            PlayerName(scout.name.to_string()),
            Outfit(outfit_of(&scout)),
            (
                Health::full(whole(scout.npc)),
                Home(scout.post.at),
                Mana::full(mana_of(scout.npc)),
                Mending::default(),
                HealsSelf,
            ),
            Carrying(kit_companion()),
            Wearing(Wardrobe::of(scout.kit())),
            Position(scout.post.at),
            (Velocity(Vec2::ZERO), scout.post.storey),
            (Headway::default(), crate::walk::Paced::default()),
            Replicate::to_clients(NetworkTarget::All),
            Standing(cell),
            Rooms::single(room),
            InterpolationTarget::to_clients(NetworkTarget::All),
            (
                Conduct {
                    can: Can::TEND,
                    ..Conduct::fighter(Style::Close, NOTICE, scout.post.at, LEASH)
                },
                Acts,
                Trooper(scout),
            ),
        ));
        if let Some(rage) = rage {
            body.insert(rage);
        }
        if let Some(lungs) = lungs {
            body.insert(lungs);
        }
    }
    commands.insert_resource(Raised);
}

/// At none of the drill's steps.
type AtEase = (
    Without<Boarding>,
    Without<Embarked>,
    Without<Descent>,
    Without<Engaged>,
);

/// Up, and not stopped to gather a heal on itself.
type Up = (
    Without<Fallen>,
    Without<Downed>,
    Without<crate::bear::Bearing>,
    Without<Gathering>,
);

/// A warship at its tower and not called out.
type AtRest = (Without<Called>, Without<Sortie>);

/// A trooper ready to be called up.
type Ready = (With<Trooper>, AtEase, Without<Fallen>, Without<Downed>);

/// A trooper making for its warship.
type Running = (With<Boarding>, Up);

/// A trooper that falls is out of the drill: `session::rise` stands it up at
/// its post, from where it is a trooper at ease.
fn stand_down_the_fallen(
    mut commands: Commands,
    fallen: Query<Entity, (With<Trooper>, Added<Fallen>)>,
) {
    for trooper in &fallen {
        commands
            .entity(trooper)
            .remove::<(Boarding, Engaged, Jumps)>();
    }
}

/// A warship at rest whose whole stick is at ease is called out by the
/// nearest hostile creature within [`ALERT`] of its city, and its troopers
/// make for it.
fn alert(
    mut commands: Commands,
    hours: Res<Hours>,
    warships: Query<(Entity, &Warship, &Stick), AtRest>,
    troopers: Query<(), Ready>,
    foes: Query<Foe>,
) {
    for (warship, ship, stick) in &warships {
        if stick.iter().any(|trooper| !troopers.contains(trooper)) {
            continue;
        }
        let Some(town) = settlements().iter().find(|row| row.id == ship.town) else {
            continue;
        };
        let nearest = foes
            .iter()
            .filter(|(_, beast, _, health, up)| fair_game(beast, health, *up))
            .map(|(them, _, there, ..)| (them, outside(town, there.0)))
            .filter(|(_, away)| *away <= ALERT)
            .min_by(|one, other| one.1.total_cmp(&other.1));
        let Some((foe, _)) = nearest else {
            continue;
        };
        info!("{}'s warship is called out", town.name);
        commands.entity(warship).insert(Called {
            foe,
            since: hours.0,
        });
        for trooper in stick.iter() {
            commands.entity(trooper).insert(Boarding);
        }
    }
}

/// A trooper running for its warship: where it is, and where it is asked to go.
type Runner = (
    Entity,
    &'static CarriedBy,
    &'static Position,
    &'static Storey,
    &'static mut Velocity,
    &'static mut crate::navigate::Navigating,
    Option<&'static crate::lungs::Lungs>,
);

/// A trooper called up runs for its warship: out of its town by a door, along
/// the roads to the dock and through it to the foot of the tower's lift, by
/// `navigate`. There it goes into the hold.
fn board(
    mut commands: Commands,
    asking: crate::navigate::Asking,
    warships: Query<&Warship>,
    mut troopers: Query<Runner, Running>,
) {
    for (trooper, carried_by, at, storey, mut velocity, mut navigating, lungs) in &mut troopers {
        let Ok(ship) = warships.get(carried_by.0) else {
            continue;
        };
        let boards = ship.wing.boards;
        if *storey == boards.storey && at.0.distance(boards.at) <= ABOARD_AT {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            commands
                .entity(trooper)
                .remove::<Boarding>()
                .insert(Embarked);
            continue;
        }
        let pace = match mmorpg_net::dim2::breathing(lungs.map(|lungs| &lungs.0)) {
            true => RUN_SPEED,
            false => WALK_SPEED,
        };
        navigating.ask(boards, pace, asking.tick());
    }
}

/// A warship whose stick is all aboard, or that has waited long enough for
/// it, casts off against its creature with whoever is in the hold, and hands
/// each a turn at the door. A creature dead or gone before then stands the
/// stick down where it is.
fn launch(
    mut commands: Commands,
    hours: Res<Hours>,
    warships: Query<(Entity, &Warship, &Called, &Stick), Without<Sortie>>,
    troopers: Query<(Entity, &Trooper, Has<Embarked>, Has<Fallen>)>,
    foes: Query<Foe>,
) {
    let now = hours.0;
    for (warship, ship, called, stick) in &warships {
        let foe = foes
            .get(called.foe)
            .ok()
            .filter(|(_, beast, _, health, up)| fair_game(beast, health, *up))
            .map(|(_, _, there, ..)| there.0);
        let mut aboard: Vec<(Entity, &Trooper)> = Vec::new();
        let mut waiting = false;
        for trooper in stick.iter() {
            let Ok((who, posted, embarked, fallen)) = troopers.get(trooper) else {
                continue;
            };
            match embarked {
                true => aboard.push((who, posted)),
                false => waiting |= !fallen,
            }
        }
        let Some(foe) = foe else {
            commands.entity(warship).remove::<Called>();
            for trooper in stick.iter() {
                match troopers.get(trooper) {
                    Ok((_, _, true, _)) => set_ashore(&mut commands, trooper, ship),
                    _ => {
                        commands.entity(trooper).remove::<Boarding>();
                    }
                }
            }
            continue;
        };
        if waiting && now.elapsed - called.since.elapsed < BOARD_WAIT {
            continue;
        }
        if aboard.is_empty() {
            commands.entity(warship).remove::<Called>();
            continue;
        }
        aboard.sort_by_key(|(_, trooper)| (trooper.0.squad, trooper.0.nth));
        let sortie = Sortie::against(ship.wing.home, foe, now, aboard.len() as u8);
        commands
            .entity(warship)
            .insert((sortie, Drop(landing(sortie.over, aboard.len()))));
        for (turn, (trooper, _)) in aboard.into_iter().enumerate() {
            commands.entity(trooper).insert(Jumps(turn));
        }
        for trooper in stick.iter() {
            commands.entity(trooper).remove::<Boarding>();
        }
    }
}

/// Out of the hold onto the tower's deck by the berth, at ease, and out of
/// the stick: a sortie that never flew.
fn set_ashore(commands: &mut Commands, trooper: Entity, ship: &Warship) {
    commands
        .entity(trooper)
        .remove::<(Boarding, Embarked, Jumps)>()
        .insert((Position(ship.wing.boards.at), ship.wing.boards.storey));
}

/// A trooper in the hold goes where its warship does.
fn carry(
    hours: Res<Hours>,
    warships: Query<(&Warship, Option<&Sortie>)>,
    mut troopers: Query<(&CarriedBy, &mut Position, &mut Velocity), With<Embarked>>,
) {
    for (carried_by, mut at, mut velocity) in &mut troopers {
        let Ok((ship, sortie)) = warships.get(carried_by.0) else {
            continue;
        };
        let to = sortie.map_or(ship.wing.boards.at, |sortie| sortie.pose(hours.0).at);
        if at.0 != to {
            at.0 = to;
        }
        velocity.set_if_neq(Velocity(Vec2::ZERO));
    }
}

/// On its turn a trooper goes out of the door, onto the spot its stick was
/// given for it.
fn jump(
    mut commands: Commands,
    hours: Res<Hours>,
    warships: Query<(&Sortie, &Drop)>,
    mut troopers: Query<(Entity, &CarriedBy, &Jumps, &mut Position, &mut Storey), With<Embarked>>,
) {
    let now = hours.0;
    for (trooper, carried_by, turn, mut at, mut storey) in &mut troopers {
        let Ok((sortie, drop)) = warships.get(carried_by.0) else {
            continue;
        };
        if now.elapsed < sortie.jumps_at(turn.0).elapsed {
            continue;
        }
        let descent = Descent {
            from: sortie.door(turn.0, now),
            to: drop.0.get(turn.0).copied().unwrap_or(sortie.over),
            up: sortie.deck_up(now),
            jumped: now,
        };
        at.0 = descent.from;
        storey.set_if_neq(Storey::GROUND);
        commands
            .entity(trooper)
            .remove::<(Embarked, Jumps)>()
            .insert(descent);
    }
}

/// A trooper under its canopy drifts down onto its spot, kneels a moment
/// where it lands, and gets up to fight round it.
fn glide(
    mut commands: Commands,
    hours: Res<Hours>,
    mut troopers: Query<(Entity, &Descent, &mut Position, &mut Velocity)>,
) {
    let now = hours.0;
    for (trooper, descent, mut at, mut velocity) in &mut troopers {
        at.0 = descent.at(now);
        let coming = descent.coming(now);
        velocity.set_if_neq(Velocity(match coming {
            Coming::Gliding => descent.drift(),
            _ => Vec2::ZERO,
        }));
        if coming == Coming::Down {
            commands
                .entity(trooper)
                .remove::<Descent>()
                .insert(Engaged {
                    zone: descent.to,
                    quiet: 0.0,
                });
        }
    }
}

/// A trooper is armed only while it is down and fighting round where it
/// landed, which is its post until then; with nothing to fight for long
/// enough, the fight is won and it stands down.
fn stand_down(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut troopers: Query<(Entity, &mut Conduct, Option<&mut Engaged>), With<Trooper>>,
) {
    for (trooper, mut conduct, engaged) in &mut troopers {
        let Some(mut engaged) = engaged else {
            if conduct.can != Can::TEND {
                conduct.can = Can::TEND;
            }
            continue;
        };
        let armed = Can::FIGHT.union(Can::TEND);
        if conduct.can != armed || conduct.post != engaged.zone {
            conduct.can = armed;
            conduct.post = engaged.zone;
        }
        match conduct.engaged() {
            true => engaged.quiet = 0.0,
            false => {
                engaged.quiet += time.delta_secs();
                if engaged.quiet >= STAND_DOWN {
                    commands.entity(trooper).remove::<Engaged>();
                }
            }
        }
    }
}

/// A trooper at ease walks back to its post on the square, by the router.
fn march(
    asking: crate::navigate::Asking,
    mut troopers: Query<
        (&Trooper, &mut crate::navigate::Navigating),
        (AtEase, Up, Without<crate::dormant::Dormant>),
    >,
) {
    for (trooper, mut navigating) in &mut troopers {
        navigating.ask(trooper.0.post, WALK_SPEED, asking.tick());
    }
}

/// A warship home again is ready to be called out once its stick is.
fn dock(
    mut commands: Commands,
    hours: Res<Hours>,
    warships: Query<(Entity, &Warship, &Sortie, &Stick)>,
    embarked: Query<(), With<Embarked>>,
) {
    for (warship, ship, sortie, stick) in &warships {
        if hours.0.elapsed < sortie.back_at().elapsed {
            continue;
        }
        commands.entity(warship).remove::<(Sortie, Drop, Called)>();
        for trooper in stick.iter().filter(|trooper| embarked.contains(*trooper)) {
            set_ashore(&mut commands, trooper, ship);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::Beast;
    use rareicon_world::airdrop::LANDING;

    fn a_beast(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Beast {
                    npc: rareicon_world::sheet::NpcId::of("goblin"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at),
                Health::full(100),
            ))
            .id()
    }

    fn rareford() -> (Warship, Vec<Scout>) {
        let town = RowId::of("rareford");
        let row = settlements().iter().find(|row| row.id == town).unwrap();
        let wing = wing_of(row).expect("rareford has a dock");
        let stick = airborne()
            .into_iter()
            .filter(|scout| scout.town == town)
            .collect();
        (Warship { town, wing }, stick)
    }

    fn at(app: &mut App, days: f64) {
        app.insert_resource(Hours(WorldTime::from_days(days)));
        app.update();
    }

    /// Every city's warship at its tower and its troopers at their posts, in
    /// their own warship's stick, and raised once.
    #[test]
    fn the_airborne_are_raised_at_their_posts() {
        let mut app = App::new();
        app.init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .add_systems(Update, raise.run_if(not(resource_exists::<Raised>)));
        app.update();
        assert!(crate::census::airborne(app.world_mut()).is_empty());
        app.world_mut().spawn(PlayerId(1));
        app.update();
        app.update();

        let mut wanted: Vec<String> = Vec::new();
        let mut towns: Vec<RowId> = Vec::new();
        for scout in airborne() {
            if !towns.contains(&scout.town) {
                towns.push(scout.town);
                let row = settlements().iter().find(|row| row.id == scout.town);
                let wing = row.and_then(wing_of).expect("its city has a wing");
                let town = scout.town;
                wanted.push(format!("{:?}", Warship { town, wing }));
            }
            let (town, at, storey) = (scout.town, scout.post.at, scout.post.storey);
            wanted.push(format!("{scout:?} {:?} {at:?} {storey:?}", Some(town)));
        }
        wanted.sort_unstable();
        assert!(!wanted.is_empty(), "no city keeps any");
        assert_eq!(crate::census::airborne(app.world_mut()), wanted);
    }

    /// The drill with no walking in it: boarding is the router's, which
    /// `squads` already proves.
    fn a_drill() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.5)))
            .init_resource::<crate::near::Near>()
            .add_systems(
                Update,
                (
                    alert,
                    launch,
                    carry,
                    jump,
                    glide,
                    stand_down,
                    crate::near::answer,
                    crate::near::gather,
                    crate::conduct::decide,
                    dock,
                )
                    .chain(),
            );
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        app
    }

    #[test]
    fn a_creature_near_the_city_calls_the_stick_up_and_it_is_dropped_on_it() {
        let mut app = a_drill();
        let (ship, stick) = rareford();
        let town = settlements()
            .iter()
            .find(|row| row.id == ship.town)
            .unwrap();
        let warship = app.world_mut().spawn(ship).id();
        let troopers: Vec<Entity> = stick
            .iter()
            .map(|scout| {
                app.world_mut()
                    .spawn((
                        CarriedBy(warship),
                        Trooper(scout.clone()),
                        Conduct {
                            can: Can::TEND,
                            ..Conduct::fighter(Style::Close, NOTICE, scout.post.at, LEASH)
                        },
                        Position(scout.post.at),
                        Velocity(Vec2::ZERO),
                        Storey::GROUND,
                    ))
                    .id()
            })
            .collect();
        let low = town.origin.as_vec2() * 16.0;
        let goblin = a_beast(&mut app, low - Vec2::new(0.0, 160.0));
        at(&mut app, 3.5);
        assert!(
            app.world().get::<Called>(warship).is_some(),
            "nobody was called out"
        );
        for trooper in &troopers {
            assert!(app.world().get::<Boarding>(*trooper).is_some());
            app.world_mut()
                .entity_mut(*trooper)
                .remove::<Boarding>()
                .insert(Embarked);
        }
        at(&mut app, 3.5);
        let sortie = *app
            .world()
            .get::<Sortie>(warship)
            .expect("it never cast off");
        let foe = app.world().get::<Position>(goblin).unwrap().0;
        assert!(sortie.over.distance(foe) < 100.0);

        let first = sortie.jumps_at(0);
        app.insert_resource(Hours(first));
        app.update();
        let descent = *app
            .world()
            .get::<Descent>(troopers[0])
            .expect("the first never jumped");
        assert!(
            app.world().get::<Embarked>(troopers[1]).is_some(),
            "the stick went out at once"
        );
        assert!(descent.up > 10.0, "jumped from {} tiles", descent.up);

        let down = WorldTime {
            elapsed: first.elapsed + descent.glide() + LANDING + 0.1,
        };
        app.insert_resource(Hours(down));
        for _ in 0..4 {
            app.update();
        }
        assert!(app.world().get::<Descent>(troopers[0]).is_none());
        let conduct = app.world().get::<Conduct>(troopers[0]).unwrap();
        assert_eq!(
            conduct.goal,
            crate::conduct::Goal::Fight(goblin),
            "it landed and let the goblin be"
        );
    }

    /// From its post on the square, out of the city by its south door, along
    /// the road to the dock and to the foot of its tower's lift.
    #[test]
    fn a_trooper_called_up_runs_aboard() {
        let (ship, stick) = rareford();
        let scout = stick[0].clone();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.5)))
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(FixedUpdate, board.in_set(crate::navigate::NavSet::Decide));
        let warship = app.world_mut().spawn(ship).id();
        let trooper = app
            .world_mut()
            .spawn((
                CarriedBy(warship),
                Trooper(scout.clone()),
                Boarding,
                Position(scout.post.at),
                Velocity(Vec2::ZERO),
                scout.post.storey,
                Headway::default(),
            ))
            .id();
        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        let mut now = WorldTime::from_days(3.5);
        for _ in 0..(240.0 / step) as usize {
            now.elapsed += f64::from(step);
            app.insert_resource(Hours(now));
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
            if app.world().get::<Embarked>(trooper).is_some() {
                return;
            }
        }
        let at = app.world().get::<Position>(trooper).unwrap().0;
        let on = *app.world().get::<Storey>(trooper).unwrap();
        panic!(
            "four minutes on it was at {at} on {on:?}, {} from the berth",
            at.distance(ship.wing.boards.at)
        );
    }

    #[test]
    fn a_creature_far_from_the_city_calls_nobody_out() {
        let mut app = a_drill();
        let (ship, stick) = rareford();
        let warship = app.world_mut().spawn(ship).id();
        for scout in &stick {
            app.world_mut().spawn((
                CarriedBy(warship),
                Trooper(scout.clone()),
                Position(scout.post.at),
            ));
        }
        let town = settlements()
            .iter()
            .find(|row| row.id == ship.town)
            .unwrap();
        a_beast(
            &mut app,
            town.origin.as_vec2() * 16.0 - Vec2::splat(ALERT * 2.0),
        );
        at(&mut app, 3.5);
        assert!(app.world().get::<Called>(warship).is_none());
    }

    #[test]
    fn a_stick_whose_creature_dies_before_it_casts_off_stands_down() {
        let mut app = a_drill();
        let (ship, stick) = rareford();
        let warship = app.world_mut().spawn(ship).id();
        let trooper = app
            .world_mut()
            .spawn((
                CarriedBy(warship),
                Trooper(stick[0].clone()),
                Position(stick[0].post.at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
            ))
            .id();
        let town = settlements()
            .iter()
            .find(|row| row.id == ship.town)
            .unwrap();
        let goblin = a_beast(
            &mut app,
            town.origin.as_vec2() * 16.0 - Vec2::new(0.0, 160.0),
        );
        at(&mut app, 3.5);
        app.world_mut()
            .entity_mut(trooper)
            .remove::<Boarding>()
            .insert(Embarked);
        app.world_mut().get_mut::<Health>(goblin).unwrap().current = 0;
        at(&mut app, 3.5);
        assert!(app.world().get::<Sortie>(warship).is_none());
        assert!(
            app.world().get::<Embarked>(trooper).is_none(),
            "left in the hold"
        );
        assert_eq!(
            app.world().get::<Position>(trooper).unwrap().0,
            ship.wing.boards.at
        );
    }

    #[test]
    fn a_stood_down_stick_leaves_a_runner_on_the_road() {
        let mut app = a_drill();
        let (ship, stick) = rareford();
        let warship = app.world_mut().spawn(ship).id();
        let [hold, road] = [0, 1].map(|i| {
            app.world_mut()
                .spawn((
                    CarriedBy(warship),
                    Trooper(stick[i].clone()),
                    Position(stick[i].post.at),
                    Velocity(Vec2::ZERO),
                    Storey::GROUND,
                ))
                .id()
        });
        let town = settlements()
            .iter()
            .find(|row| row.id == ship.town)
            .unwrap();
        let goblin = a_beast(
            &mut app,
            town.origin.as_vec2() * 16.0 - Vec2::new(0.0, 160.0),
        );
        at(&mut app, 3.5);
        assert!(app.world().get::<Boarding>(road).is_some());
        app.world_mut()
            .entity_mut(hold)
            .remove::<Boarding>()
            .insert(Embarked);
        app.world_mut().get_mut::<Health>(goblin).unwrap().current = 0;
        at(&mut app, 3.5);
        assert_eq!(
            app.world().get::<Position>(hold).unwrap().0,
            ship.wing.boards.at
        );
        assert!(app.world().get::<Boarding>(road).is_none());
        assert_ne!(
            app.world().get::<Position>(road).unwrap().0,
            ship.wing.boards.at
        );
    }
}
