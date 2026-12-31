//! The server's half of `rareicon_world::estate`: it holds the authority to
//! swap what stands, and replicates each swap it makes. The same for who
//! holds a town, `rareicon_world::faction`: it alone gives one to another
//! faction.
//!
//! `RAREICON_SWAP` asks for swaps as the server starts, written as
//! `Swap::parse` reads them, for a dev to see one without a client that can
//! ask; `RAREICON_SWAP_AT` that many seconds in instead, to see one made
//! under a running world. `RAREICON_SEIZE` gives a town to a faction the
//! same way, written `town:faction`. And the great doors,
//! `rareicon_world::great_doors`: it alone opens one, for the bodies near it.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::NpcId;
use mmorpg_net::dim2::{Beast, Companion, Hail, Position};
use rareicon_world::estate::{
    self, Bodies, Following, Rebuild, RebuildWay, Rebuilt, Refusal, Swapped, WayRebuilt,
    WayRefusal, WaySwapped, rebuild, rebuild_ways,
};
use rareicon_world::transport::cart::{self, CartPose};

use rareicon_world::access::{self, Door, Key, asked_rest};
use rareicon_world::bridge::{BridgeRebuilt, BridgeSwapped, rebuild_bridges};
use rareicon_world::faction::{Fallen, Holding, HoldingPlugin, Seize, SeizeRefused, seize};
use rareicon_world::great_doors::{
    About, Answer, Comer, DoorOpen, GreatDoorsPlugin, Swinging, decide, decide_houses,
    doors as doors_list, hang, raise,
};
use rareicon_world::thievery::{LockPicked, ThieveryPlugin as ThieveryRules};

use crate::pack::Carrying;
use crate::route::Routes;
use crate::thievery::Warrants;
use crate::villagers::Lives;

/// How long a picked door stands open behind its thief, in seconds.
const SPRUNG_SECS: f32 = 8.0;

pub struct EstatePlugin;

impl Plugin for EstatePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<estate::EstatePlugin>() {
            app.add_plugins(estate::EstatePlugin);
        }
        if !app.is_plugin_added::<HoldingPlugin>() {
            app.add_plugins(HoldingPlugin);
        }
        if !app.is_plugin_added::<GreatDoorsPlugin>() {
            app.add_plugins(GreatDoorsPlugin);
        }
        if !app.is_plugin_added::<ThieveryRules>() {
            app.add_plugins(ThieveryRules);
        }
        app.add_observer(replicate)
            .add_observer(replicate_ways)
            .add_observer(replicate_bridges)
            .add_observer(replicate_growth)
            .add_observer(replicate_falls)
            .add_observer(replicate_doors)
            .add_systems(Startup, raise)
            .add_message::<crate::places::Moved>()
            .add_systems(
                Update,
                (shut_asked, shut_the_empty, spring).before(Swinging),
            )
            .init_resource::<LetIn>()
            .init_resource::<Warrants>()
            .add_systems(FixedUpdate, (swing, swing_houses).chain())
            .add_systems(Update, ask_from_the_environment)
            .add_systems(Update, (seize.before(Holding), refused_seizures))
            .add_systems(
                Update,
                (
                    (bodies, rebuild, rebuild_ways, rebuild_bridges)
                        .chain()
                        .before(Following),
                    refused,
                ),
            )
            .add_systems(Update, forget_routes.after(Following));
    }
}

/// The players each gate's warden has let in by night, each with its door:
/// held while the player stays near it, and let go by day.
#[derive(Resource, Default, Debug)]
pub struct LetIn(Vec<(Entity, u16)>);

/// A door whose lock was picked, left standing open until then, by this end's
/// clock, whoever is by it.
#[derive(Component, Debug)]
struct Sprung(f32);

/// Each door whose lock was picked swung open for a while, and each whose
/// while is up given back to who it opens for.
fn spring(
    mut commands: Commands,
    time: Res<Time>,
    mut picked: MessageReader<LockPicked>,
    mut doors: Query<(Entity, &mut DoorOpen)>,
    sprung: Query<(Entity, &Sprung)>,
) {
    let now = time.elapsed_secs();
    for (door, until) in &sprung {
        if now >= until.0 {
            commands.entity(door).remove::<Sprung>();
        }
    }
    for pick in picked.read() {
        let Some((entity, mut door)) = doors.iter_mut().find(|(_, door)| door.door == pick.door)
        else {
            continue;
        };
        door.open = true;
        commands.entity(entity).insert(Sprung(now + SPRUNG_SECS));
    }
}

/// [`swing`]'s lists, kept from tick to tick.
#[derive(Default)]
struct Swung {
    near: Vec<(Vec2, rareicon_world::sheet::NpcId)>,
    players: Vec<Vec2>,
    standing: Vec<Vec2>,
    carts: Vec<[Vec2; 8]>,
    hailed: Vec<(u16, Vec2)>,
}

/// A player's body, the link it is driven over, where it stands and who it is.
type Hailer = (
    Entity,
    &'static ControlledBy,
    &'static Position,
    &'static mmorpg_net::PlayerId,
);

/// Each great door opened for the bodies near it it is hung for; a
/// portcullis by day for everyone, and by night for the realm's own walkers,
/// for strangers and for the players its warden has let in at their hail,
/// and never let down on anything in its way.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn swing(
    mut doors: Query<&mut DoorOpen, Without<Sprung>>,
    // Not the gates' own wardens, who stand by them all night.
    bodies: Query<
        (&Position, Option<&Beast>, Option<&NpcId>, Has<Lives>),
        Without<crate::wardens::Warden>,
    >,
    walkers: Query<&Position, With<Companion>>,
    hailers: Query<Hailer, With<mmorpg_net::PlayerId>>,
    standing_players: Query<&Position, With<mmorpg_net::PlayerId>>,
    mut hails: Query<(Entity, &mut MessageReceiver<Hail>)>,
    (mut commands, wardens, time, warrants): (
        Commands,
        Query<(Entity, &crate::wardens::Warden)>,
        Res<Time>,
        Res<Warrants>,
    ),
    mut let_in: ResMut<LetIn>,
    carts: Query<&CartPose>,
    hours: Res<crate::hours::Hours>,
    mut swung: Local<Swung>,
) {
    let now = hours.0;
    let Swung {
        near,
        players,
        standing,
        carts: footprints,
        hailed,
    } = &mut *swung;
    near.clear();
    players.clear();
    standing.clear();
    footprints.clear();
    hailed.clear();
    players.extend(walkers.iter().map(|at| at.0));
    for (at, beast, npc, lives) in &bodies {
        standing.push(at.0);
        // A villager's row has no sheet to name a faction; they are the
        // town's, and its gate is theirs as it is a player's.
        if lives {
            players.push(at.0);
        } else if let Some(npc) = beast
            .map(|beast| beast.npc)
            .or(npc.map(|npc| rareicon_world::sheet::NpcId(npc.0)))
        {
            near.push((at.0, npc));
        }
    }
    footprints.extend(
        cart::standing_by(|id| carts.iter().find(|pose| pose.cart == id).copied())
            .map(|(pose, kind)| cart::footprint(pose, kind)),
    );
    let mut about = About {
        bodies: near,
        players,
        standing,
        carts: footprints,
        hailed: &[],
    };
    for (link, mut asked) in &mut hails {
        for hail in asked.receive() {
            let Some((body, _, at, id)) = hailers.iter().find(|(_, by, ..)| by.owner == link)
            else {
                continue;
            };
            let Some(door) = doors_list().get(usize::from(hail.door)) else {
                continue;
            };
            let Some(answer) = door.answer(at.0, now, &about) else {
                continue;
            };
            let town = rareicon_world::estate::Town::Row(door.town);
            let answer = match answer {
                Answer::LetIn if warrants.names(town, id.0) => Answer::KnownThief,
                answer => answer,
            };
            if answer == Answer::LetIn && !let_in.0.contains(&(body, hail.door)) {
                let_in.0.push((body, hail.door));
            }
            crate::wardens::call(
                &mut commands,
                &wardens,
                hail.door,
                answer,
                time.elapsed_secs(),
            );
        }
    }
    // Let in, a player is held to until they are gone from the gate, or day
    // comes and nobody need hail it.
    let reach = rareicon_world::great_doors::LOCKDOWN * rareicon_world::chunk::TILE_SIZE as f32;
    let_in.0.retain(|(body, door)| {
        now.is_night()
            && standing_players.get(*body).is_ok_and(|at| {
                doors_list().get(usize::from(*door)).is_some_and(|door| {
                    let (low, high) = door.bounds();
                    at.0.distance((low + high) / 2.0) <= reach
                })
            })
    });
    hailed.extend(
        let_in
            .0
            .iter()
            .filter_map(|(body, door)| Some((*door, standing_players.get(*body).ok()?.0))),
    );
    about.hailed = hailed;
    decide(&mut doors, &about, now);
}

/// A body by a house door: where, what it carries, and the player it is,
/// follows, or works for.
type Comers = (
    &'static Position,
    Option<&'static Carrying>,
    Option<&'static mmorpg_net::PlayerId>,
    Option<&'static mmorpg_net::dim2::Companion>,
    Option<&'static Lives>,
);

/// Each house door shut or locked opened for whoever comes near it and may
/// pass it: every body but a beast, a locked one only for a body carrying
/// its key in its bag, and a held house's only for its holder, their
/// companions, and those who work in a house of theirs.
fn swing_houses(
    mut doors: Query<&mut DoorOpen, Without<Sprung>>,
    bodies: Query<Comers, Without<Beast>>,
    deeds: Query<&rareicon_world::deed::Deed>,
) {
    let held: HashMap<u16, u64> = deeds
        .iter()
        .filter_map(|deed| Some((deed.house()?, deed.holder)))
        .collect();
    // Only a body by a shut door can open one, and a door is opened from a
    // tile or two off: the rest of the world's bodies are not asked after
    // keys or holders, nor weighed against every door.
    let cell = |at: Vec2| {
        (at / (rareicon_world::great_doors::HOUSE_SHUTS_PAST
            * rareicon_world::chunk::TILE_SIZE as f32))
            .floor()
            .as_ivec2()
    };
    let by_doors: HashSet<IVec2> = doors
        .iter()
        .filter_map(|state| match state.door {
            rareicon_world::great_doors::DoorId::House(hung) => Some(cell(hung.middle())),
            _ => None,
        })
        .flat_map(|at| (-1..=1).flat_map(move |y| (-1..=1).map(move |x| at + IVec2::new(x, y))))
        .collect();
    if by_doors.is_empty() {
        return;
    }
    let carried: Vec<(Vec2, Vec<Key>, Option<u64>)> = bodies
        .iter()
        .filter(|(at, ..)| by_doors.contains(&cell(at.0)))
        .map(|(at, bag, player, companion, lives)| {
            let items = bag
                .into_iter()
                .flat_map(|bag| bag.0.slots.iter().flatten().map(|stack| stack.item));
            let answers = companion
                .map(|companion| companion.owner.0)
                .or(player.map(|player| player.0))
                .or_else(|| held.get(&lives?.0.works_in?).copied());
            (at.0, access::keys_of(items), answers)
        })
        .collect();
    let near: Vec<Comer> = carried
        .iter()
        .map(|(at, keys, player)| Comer {
            at: *at,
            keys,
            player: *player,
        })
        .collect();
    decide_houses(&mut doors, &near);
}

/// `RAREICON_SHUT` shuts the doors of the houses it names -- `all`, or house
/// ids by commas -- and `RAREICON_LOCK` locks them to a key, `unknown-key@all`,
/// as each is first dressed, for a dev to see one before anything can.
fn shut_asked(
    mut commands: Commands,
    added: Query<&Door, Added<Door>>,
    held: Query<(Entity, &DoorOpen)>,
) {
    if added.is_empty() {
        return;
    }
    let shut = std::env::var("RAREICON_SHUT").ok();
    let lock = std::env::var("RAREICON_LOCK").ok();
    for door in &added {
        if let Some(rest) = asked_rest(shut.as_deref(), lock.as_deref(), door.house) {
            hang(&mut commands, &held, door.hung, rest);
        }
    }
}

/// The key of the house a door is hung in.
fn house_of(door: &Door) -> rareicon_world::structures::HouseKey {
    let near = rareicon_world::chunk::world_to_tile(door.hung.middle());
    rareicon_world::structures::HouseKey {
        id: door.house,
        region: rareicon_world::generated::key_of(door.house, near).map(|lot| lot.region),
    }
}

/// A house its household left stands shut, so it shows empty from the
/// street, and stands open again once another comes to it. A door a player
/// holds, or locked, is left as it is.
fn shut_the_empty(
    mut commands: Commands,
    mut moved: MessageReader<crate::places::Moved>,
    beds: Option<Res<crate::stow::Beds>>,
    added: Query<&Door, Added<Door>>,
    every: Query<&Door>,
    held: Query<(Entity, &DoorOpen)>,
) {
    let Some(beds) = beds else {
        return;
    };
    let mut hang_as = |door: &Door, empty: bool| {
        let own = held
            .iter()
            .find(|(_, open)| open.door == rareicon_world::great_doors::DoorId::House(door.hung));
        if own.is_some_and(|(_, open)| open.lock.is_some() || open.holder.is_some()) {
            return;
        }
        let rest = match empty {
            true => access::DoorState::Shut,
            false => access::DoorState::Open,
        };
        hang(&mut commands, &held, door.hung, rest);
    };
    for door in &added {
        if beds.left_since(house_of(door)).is_some() {
            hang_as(door, true);
        }
    }
    for moved in moved.read() {
        for door in every.iter().filter(|door| house_of(door) == moved.house) {
            hang_as(door, !moved.back);
        }
    }
}

fn replicate_doors(made: On<Add<DoorOpen>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn bodies(mut held: ResMut<Bodies>, bodies: Query<&Position>) {
    held.0.clear();
    held.0.extend(bodies.iter().map(|at| at.0));
}

fn replicate(made: On<Add<Swapped>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn replicate_ways(made: On<Add<WaySwapped>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn replicate_bridges(made: On<Add<BridgeSwapped>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn replicate_growth(made: On<Add<rareicon_world::generated::Grew>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn replicate_falls(made: On<Add<Fallen>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

fn ask_from_the_environment(
    time: Res<Time>,
    mut asked_yet: Local<bool>,
    mut asked: MessageWriter<Rebuild>,
    mut asked_ways: MessageWriter<RebuildWay>,
    mut seized: MessageWriter<Seize>,
) {
    if *asked_yet {
        return;
    }
    let due = std::env::var("RAREICON_SWAP_AT")
        .ok()
        .and_then(|at| at.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    if *asked_yet || time.elapsed_secs() < due {
        return;
    }
    *asked_yet = true;
    if let Ok(said) = std::env::var("RAREICON_SEIZE") {
        match Seize::parse(&said) {
            Ok(seize) => {
                info!("asked by RAREICON_SEIZE: {seize:?}");
                seized.write(seize);
            }
            Err(why) => warn!("RAREICON_SEIZE is not a seizure: {why}"),
        }
    }
    let Ok(said) = std::env::var("RAREICON_SWAP") else {
        return;
    };
    match rareicon_world::streets::parse_all(&said) {
        Ok((swaps, ways)) => {
            for swap in swaps {
                info!("asked by RAREICON_SWAP: {swap:?}");
                asked.write(Rebuild(swap));
            }
            for swap in ways {
                info!("asked by RAREICON_SWAP: {swap:?}");
                asked_ways.write(RebuildWay(swap));
            }
        }
        Err(why) => warn!("RAREICON_SWAP is not a swap: {why}"),
    }
}

fn refused(mut refused: MessageReader<Refusal>, mut ways: MessageReader<WayRefusal>) {
    for refusal in refused.read() {
        warn!("swap refused: {:?}: {:?}", refusal.swap, refusal.why);
    }
    for refusal in ways.read() {
        warn!("way swap refused: {:?}: {:?}", refusal.swap, refusal.why);
    }
}

fn refused_seizures(mut refused: MessageReader<SeizeRefused>) {
    for refusal in refused.read() {
        warn!("seizure refused: {:?}: {:?}", refusal.seize, refusal.why);
    }
}

/// A field spread before a swap leads through walls that have moved.
fn forget_routes(
    mut rebuilt: MessageReader<Rebuilt>,
    mut relaid: MessageReader<WayRebuilt>,
    mut bridged: MessageReader<BridgeRebuilt>,
    mut routes: ResMut<Routes>,
) {
    if rebuilt.read().count() + relaid.read().count() + bridged.read().count() > 0 {
        routes.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::NpcId;
    use rareicon_world::WorldTime;
    use rareicon_world::great_doors::{DoorId, Kind, doors};

    use crate::hours::Hours;

    #[test]
    fn a_house_left_empty_stands_shut_till_another_comes() {
        let house = rareicon_world::structures::houses()
            .find(|house| {
                rareicon_world::make::eaters(house) > 0
                    && access::doors(house.id, house.corner, house.plan)
                        .next()
                        .is_some()
            })
            .expect("a lived-in house with a door");
        let door = access::doors(house.id, house.corner, house.plan)
            .next()
            .unwrap();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::stow::Beds>()
            .add_message::<crate::places::Moved>()
            .add_systems(Update, shut_the_empty);
        app.world_mut().spawn(door);
        app.update();
        let rest = |app: &mut App| {
            app.world_mut()
                .query::<&DoorOpen>()
                .iter(app.world())
                .find(|open| open.door == DoorId::House(door.hung))
                .map(|open| (open.open, open.lock))
        };
        assert_eq!(rest(&mut app), None, "a lived-in house stood shut");
        assert_eq!(house_of(&door), house.key());
        let now = WorldTime::from_days(3.0);
        app.world_mut()
            .resource_mut::<crate::stow::Beds>()
            .move_out(
                &house,
                rareicon_world::estate::Town::Region(IVec2::ZERO),
                now,
            );
        let told = |app: &mut App, back: bool| {
            app.world_mut().write_message(crate::places::Moved {
                house: house.key(),
                back,
                bound: None,
            });
            app.update();
        };
        told(&mut app, false);
        assert_eq!(rest(&mut app), Some((false, None)), "left standing open");
        told(&mut app, true);
        assert_eq!(rest(&mut app), None, "shut with a household home");

        app.world_mut()
            .resource_mut::<crate::stow::Beds>()
            .move_out(
                &house,
                rareicon_world::estate::Town::Region(IVec2::ZERO),
                now,
            );
        let dressed: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<Door>>()
            .iter(app.world())
            .collect();
        for entity in dressed {
            app.world_mut().despawn(entity);
        }
        app.world_mut().spawn(door);
        app.update();
        assert_eq!(
            rest(&mut app),
            Some((false, None)),
            "dressed open while it stood empty"
        );
    }

    /// A picked door stands open with nobody it opens for near it, and goes
    /// back to being locked when its while is up.
    #[test]
    fn a_picked_door_stands_open_behind_its_thief_then_shuts() {
        let hung = rareicon_world::great_doors::Hung {
            storey: 0,
            tile: IVec2::new(4, 4),
            along_x: true,
        };
        let id = DoorId::House(hung);
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<LockPicked>()
            .add_systems(Update, (spring, swing_houses).chain());
        let by = app.world_mut().spawn_empty().id();
        let door = app
            .world_mut()
            .spawn(DoorOpen {
                door: id,
                open: false,
                lock: Some(Key::of("unknown-key")),
                holder: None,
            })
            .id();
        let open = |app: &App| app.world().get::<DoorOpen>(door).unwrap().open;
        app.world_mut().spawn(Position(hung.middle()));
        app.update();
        assert!(!open(&app), "opened with no key and no pick");
        app.world_mut().write_message(LockPicked { door: id, by });
        app.update();
        app.update();
        assert!(open(&app), "a picked lock left the door shut");
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(SPRUNG_SECS + 1.0));
        app.update();
        app.update();
        assert!(!open(&app), "it stayed open for good");
    }

    /// A held house's door opens for one who works in it, as for its
    /// holder's companions, and stays shut to any other villager.
    #[test]
    fn a_held_houses_door_opens_for_its_own_worker() {
        let hung = rareicon_world::great_doors::Hung {
            storey: 0,
            tile: IVec2::new(4, 4),
            along_x: true,
        };
        let mut app = App::new();
        let world = app.world_mut();
        let door = world
            .spawn(DoorOpen {
                door: DoorId::House(hung),
                open: false,
                lock: None,
                holder: Some(7),
            })
            .id();
        world.spawn(rareicon_world::deed::Deed {
            holding: rareicon_world::deed::Holding::House(42),
            holder: 7,
        });
        let by_it = hung.middle() + Vec2::Y * rareicon_world::TILE_SIZE as f32;
        let villager = |works_in: u16| {
            let mut villager = rareicon_world::villagers::villagers()[0].clone();
            villager.works_in = Some(works_in);
            Lives(villager)
        };
        let stranger = world.spawn((Position(by_it), villager(41))).id();
        world.run_system_once(swing_houses).unwrap();
        assert!(
            !world.get::<DoorOpen>(door).unwrap().open,
            "opened for another's"
        );
        world.despawn(stranger);
        world.spawn((Position(by_it), villager(42)));
        world.run_system_once(swing_houses).unwrap();
        assert!(world.get::<DoorOpen>(door).unwrap().open, "shut on its own");
    }

    /// A portcullis stands drawn up by day, is let down at nightfall, and is
    /// drawn up again for a dragon of the realm come to it, or a player.
    #[test]
    fn a_portcullis_drops_at_night_and_lifts_for_the_realms_own() {
        let (at, door) = doors()
            .iter()
            .enumerate()
            .find(|(_, door)| matches!(door.kind, Kind::Portcullis { .. }))
            .expect("a portcullis");
        let mut app = App::new();
        app.insert_resource(Hours(WorldTime::default()))
            .init_resource::<LetIn>()
            .init_resource::<Warrants>()
            .init_resource::<Time>();
        let world = app.world_mut();
        world.run_system_once(raise).unwrap();
        let open = |world: &mut World| {
            world
                .query::<&DoorOpen>()
                .iter(world)
                .find(|state| state.door == DoorId::Great(at as u16))
                .expect("its state")
                .open
        };
        assert!(open(world), "raised let down");
        world.run_system_once(swing).unwrap();
        assert!(open(world), "let down by day");
        world.resource_mut::<Hours>().0 = WorldTime::from_days(1.0);
        world.run_system_once(swing).unwrap();
        assert!(!open(world), "drawn up at night with nobody near");
        let (low, high) = door.bounds();
        let dragon = world
            .spawn((
                Beast {
                    npc: NpcId::of("dragon"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position((low + high) / 2.0 + Vec2::Y * 32.0),
            ))
            .id();
        world.run_system_once(swing).unwrap();
        assert!(open(world), "shut on a dragon of the realm");
        world.despawn(dragon);
        world.run_system_once(swing).unwrap();
        assert!(!open(world), "left up with the dragon gone");
        let player = world
            .spawn((
                mmorpg_net::PlayerId(1),
                Position((low + high) / 2.0 - Vec2::Y * 32.0),
            ))
            .id();
        world.run_system_once(swing).unwrap();
        assert!(
            !open(world),
            "drawn up at night for a player who never hailed"
        );
        world.resource_mut::<LetIn>().0.push((player, at as u16));
        world.run_system_once(swing).unwrap();
        assert!(open(world), "shut on a player its warden let in");
    }

    /// By night a portcullis lifts for a squad's magus come to it, and is
    /// not let down on a body in its way, whoever's, once its own have gone.
    #[test]
    fn a_portcullis_lifts_for_a_scout_and_is_not_let_down_on_a_body() {
        let (at, door) = doors()
            .iter()
            .enumerate()
            .find(|(_, door)| matches!(door.kind, Kind::Portcullis { .. }))
            .expect("a portcullis");
        let mut app = App::new();
        app.insert_resource(Hours(WorldTime::from_days(1.0)))
            .init_resource::<LetIn>()
            .init_resource::<Warrants>()
            .init_resource::<Time>();
        let world = app.world_mut();
        world.run_system_once(raise).unwrap();
        let open = |world: &mut World| {
            world
                .query::<&DoorOpen>()
                .iter(world)
                .find(|state| state.door == DoorId::Great(at as u16))
                .expect("its state")
                .open
        };
        world.run_system_once(swing).unwrap();
        assert!(!open(world), "drawn up at night with nobody near");
        let (low, high) = door.bounds();
        let middle = (low + high) / 2.0;
        let scout = world
            .spawn((
                mmorpg_net::NpcId(NpcId::of("goblin-mage").0),
                Position(middle + Vec2::Y * 32.0),
            ))
            .id();
        world.run_system_once(swing).unwrap();
        assert!(open(world), "shut on a scout of the realm");
        world.spawn((
            Beast {
                npc: NpcId::of("poison-slime"),
                born: IVec2::ZERO,
                brood: 0,
            },
            Position(middle),
        ));
        world.despawn(scout);
        world.run_system_once(swing).unwrap();
        assert!(open(world), "let down on a body in its way");
    }
}
