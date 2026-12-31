//! A connection becomes a character. Deliberately transport-agnostic: UDP and
//! browser clients are the same player once netcode accepts them.

use std::sync::{Arc, PoisonError, RwLock};

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use lightyear::input::native::prelude::NativeStateSequence;
use lightyear::input::prelude::server::{InputValidationAppExt, authorize_controlled_targets};
use lightyear::prelude::RemoteId;
use lightyear::prelude::server::TokenUserData;
use lightyear::prelude::*;
use lightyear::prelude::{RoomAllocator, Rooms};
use mmorpg_net::dim2::{Companion, FEET, PlayerInput, Position, Storey, Velocity};

use crate::ground::Footing;
use crate::identity::{Identity, Kind, PlayerKey, seed_of};
use crate::sight::{Parish, Standing, cell_of};
use mmorpg_net::{Guest, Health, JoinAccepted, JoinRequest, Outfit, PlayerId, PlayerName};
use rareicon_world::deed::Deed;

/// The adventurer's, as the client draws it offline, in the wire's tenths.
static STARTING_HEALTH: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| {
    (rareicon_world::sheet::PLAYER.max_hp as u32 * rareicon_world::sheet::SCALE) as u16
});

/// Seconds dead before rising: time to read what the death cost, short of
/// a wait that keeps a player from walking back for their bag.
const RISE_AFTER: f32 = 6.0;

/// Seconds before one of the watch that fell is replaced by a fresh one out
/// of its hall: a scout's barracks, a mage's tower. Long enough that losing
/// one is felt, and a squad fights on short-handed meanwhile.
const TRAINS_FOR: f32 = 90.0;

/// Seconds a dropped guest's body waits for them: long enough for a reload or a
/// flaky train, short enough that the world is not littered with the absent.
const KEEP_FOR: f32 = 60.0;

/// World pixels. The world generates outward from the origin, so it is the one
/// point guaranteed to have ground.
pub(crate) const SPAWN: Vec2 = Vec2::ZERO;

/// World pixels from [`SPAWN`] a guest may arrive. Well inside the sanctuary so
/// nobody lands where they can be struck, and near enough to the origin that
/// the ground is still the ground that is guaranteed.
const SPREAD: f32 = 192.0;

/// A resource, not a component on the link: lightyear despawns the link before
/// the disconnect observer could read it.
///
/// By link, not by peer: a Steam guest who redials comes back as the same
/// `PeerId` on a second link while the host has yet to notice the first one
/// drop. Keyed by peer, the second hello was ignored as a twin, and the first
/// link to go set aside the body the other was playing.
#[derive(Resource, Default)]
pub struct Characters {
    live: HashMap<Entity, Entity>,
    /// Every keyed body, live or away, so a guest can only ever own one.
    kept: HashMap<PlayerKey, Entity>,
}

impl Characters {
    /// Only the exact key: a guest with any other secret is somebody new.
    fn waiting(&self, key: Option<PlayerKey>) -> Option<Entity> {
        self.kept.get(&key?).copied()
    }
}

/// Server-only: never replicated, so nobody else learns what to claim.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Claim(pub(crate) PlayerKey);

/// Where this body arrived and rises again.
///
/// `pub(crate)` for `companions`, which keeps a companion's on its owner so
/// one that fell gets up beside them rather than back at the spawn.
#[derive(Component, Debug, Clone, Copy)]
pub struct Home(pub Vec2);

/// The body is still in the world with nobody in it.
#[derive(Component)]
pub(crate) struct Away(pub(crate) Timer);

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        // lightyear applies an input to whatever entity it names unless asked
        // to check: without this a modified client steers anybody's body, or
        // a party it does not own, by naming it.
        app.add_input_validator(authorize_controlled_targets::<NativeStateSequence<PlayerInput>>);
        app.init_resource::<Characters>()
            .add_observer(on_link)
            .add_observer(on_disconnect)
            .add_message::<crate::lying::Spill>()
            .add_message::<Lost>()
            .add_systems(Update, (on_join, fall, (strip, tell).chain(), rise, forget))
            .add_systems(Update, turn_out.run_if(resource_exists::<Roster>));
    }
}

/// Who a hosted lobby holds, by SteamID, with the names Steam knows them by,
/// and who its host has turned out of it. Kept by the host's end of the
/// lobby, on another thread. With none, nobody comes in by Steam.
#[derive(Resource, Clone, Default)]
pub struct Roster(Arc<RwLock<Held>>);

#[derive(Default)]
struct Held {
    members: HashMap<u64, String>,
    /// Kept out for as long as the lobby is open: Steam lets its owner kick
    /// nobody, so a barred guest can still be in its member list.
    barred: HashSet<u64>,
    /// Turned out since the world last looked.
    out: Vec<u64>,
}

impl Roster {
    pub fn set(&self, members: impl IntoIterator<Item = (u64, String)>) {
        self.write().members = members.into_iter().collect();
    }

    /// Out of the world now; back in if they come back.
    pub fn kick(&self, id: u64) {
        self.write().out.push(id);
    }

    /// Out of the world now, and refused until the lobby closes.
    pub fn bar(&self, id: u64) {
        let mut held = self.write();
        held.barred.insert(id);
        held.out.push(id);
    }

    /// Let back in: a ban lifted.
    pub fn unbar(&self, id: u64) {
        self.write().barred.remove(&id);
    }

    /// The lobby gone: nobody in it, and nobody barred from the next one.
    pub fn close(&self) {
        *self.write() = Held::default();
    }

    fn name(&self, id: u64) -> Option<String> {
        let held = self.0.read().unwrap_or_else(PoisonError::into_inner);
        if held.barred.contains(&id) {
            return None;
        }
        held.members.get(&id).cloned()
    }

    fn turned_out(&self) -> Vec<u64> {
        std::mem::take(&mut self.write().out)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Held> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A Steam guest in the world who was turned out, or is no longer in the
/// lobby, is dropped from it, their body set aside as any leaver's is.
fn turn_out(
    roster: Res<Roster>,
    characters: Res<Characters>,
    links: Query<(Entity, &RemoteId)>,
    mut commands: Commands,
) {
    let out = roster.turned_out();
    for (link, remote) in &links {
        let PeerId::Steam(id) = remote.0 else {
            continue;
        };
        if !characters.live.contains_key(&link) {
            continue;
        }
        let why = match (out.contains(&id), roster.name(id).is_some()) {
            (true, _) => "turned out by the host",
            (false, false) => "no longer in the lobby",
            (false, true) => continue,
        };
        info!("dropped steam peer {id}: {why}");
        commands.trigger(Unlink {
            entity: link,
            reason: UnlinkReason::UserRequested(Some(why.into())),
        });
    }
}

/// What the player hosting this world in this process goes by. Their link is
/// netcode's with no token, so nothing on it names them; the host knows.
#[derive(Resource, Clone)]
pub struct HostName(pub String);

/// Who the player hosting this world in this process is, for the same reason
/// as [`HostName`]. Without a key their character is a guest's, which nothing
/// keeps: a saved world would come back with them in it as somebody new.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKey {
    /// Steam vouched for them, so they are one body in every world they host.
    Steam(u64),
    /// Nobody vouched for them: minted once for the world, and kept with it.
    Minted(PlayerKey),
}

impl HostKey {
    pub fn mint() -> Self {
        Self::Minted(rand::random())
    }
}

/// The replication sender must exist before anything replicates; link-add is
/// the only moment guaranteed early enough.
fn on_link(trigger: On<Add<LinkOf>>, mut commands: Commands) {
    commands
        .entity(trigger.entity)
        .insert((ReplicationSender, Name::from("client")));
}

/// On `JoinRequest` rather than `Connected`, so a client still loading assets
/// has no body in the world yet.
#[allow(clippy::too_many_arguments)]
fn on_join(
    mut receivers: Query<(
        Entity,
        &RemoteId,
        Option<&TokenUserData>,
        &mut MessageReceiver<JoinRequest>,
    )>,
    mut senders: Query<&mut MessageSender<JoinAccepted>>,
    mut characters: ResMut<Characters>,
    bodies: Query<(&PlayerId, &Standing)>,
    companions: Query<(Entity, &Companion)>,
    // Rooms assigned here, not by `sight` next tick: a roomless tick would
    // replicate the body to everybody.
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    arrive_at: Option<Res<ArriveAt>>,
    roster: Option<Res<Roster>>,
    host: Option<Res<HostName>>,
    host_key: Option<Res<HostKey>>,
    mut commands: Commands,
) {
    for (link, remote, user_data, mut receiver) in receivers.iter_mut() {
        let peer = &remote.0;
        for JoinRequest in receiver.receive() {
            // A second hello on one link is a UI reconnecting, not a request
            // for a twin.
            if characters.live.contains_key(&link) {
                continue;
            }

            let steam = match *peer {
                PeerId::Steam(id) => {
                    let Some(identity) = lobby_identity(id, roster.as_deref()) else {
                        warn!("refused steam peer {id}: not in the lobby");
                        commands.trigger(Unlink {
                            entity: link,
                            reason: UnlinkReason::UserRequested(Some("not in the lobby".into())),
                        });
                        continue;
                    };
                    Some(identity)
                }
                _ => None,
            };

            let number = peer_number(*peer);

            // Fallback rather than refusal: dev-client tokens carry empty user
            // data but are still signed.
            let identity = user_data
                .and_then(|data| Identity::from_user_data(&data.0))
                .or(steam)
                .or_else(|| hosts_identity(*peer, host_key.as_deref(), host.as_deref()));
            let key = identity.as_ref().and_then(|identity| identity.key);
            // From the key, so what names them outlasts the connection: a deed,
            // a vault and what they built are all theirs by this number.
            let id = key.as_ref().map_or(number, seed_of);
            // A token with no user data is the development client's, and the
            // development client is nobody signed in.
            let account = identity.as_ref().is_some_and(Identity::signed_in);
            let name = identity
                .map(|identity| identity.name)
                .or_else(|| hosts_name(*peer, host.as_deref()))
                .unwrap_or_else(|| unnamed(id));

            let returning = characters
                .waiting(key)
                .and_then(|body| bodies.get(body).ok().map(|(was, at)| (body, *was, *at)));

            let (character, player_id) = match returning {
                Some((body, was, standing)) => {
                    // Latest wins: a reload lands before the old link times out.
                    characters.live.retain(|_, held| *held != body);
                    let party: Vec<Entity> = companions
                        .iter()
                        .filter(|(_, companion)| companion.owner == was)
                        .map(|(entity, _)| entity)
                        .collect();
                    take_back(&mut commands, body, &party, link, *peer, standing);
                    info!("{name} came back to {body}");
                    (body, was.0)
                }
                None => {
                    let seed = id;
                    let home = arrive_at.as_ref().map_or_else(|| home_of(seed), |at| at.0);
                    let spawn_cell = cell_of(home);
                    let spawn_room = parish.room(spawn_cell, &mut allocator);

                    let mut body = commands.spawn((
                        PlayerId(id),
                        PlayerName(name.clone()),
                        Guest(true),
                        // From the name, not the clock-minted id, so it survives relogin.
                        Outfit(wardrobe_of(&name)),
                        Health::full(*STARTING_HEALTH),
                        Position(home),
                        Home(home),
                        // Every body joins on the ground's floor: a home is
                        // never up a tower.
                        (Velocity(Vec2::ZERO), Storey::GROUND),
                        // Present from the first tick so movement has something to
                        // read before the first packet.
                        lightyear::input::native::prelude::ActionState::<PlayerInput>::default(),
                        // Rooms narrow this to who is near enough. See `sight`.
                        Replicate::to_clients(NetworkTarget::All),
                        Standing(spawn_cell),
                        Rooms::single(spawn_room),
                        PredictionTarget::to_clients(NetworkTarget::Single(*peer)),
                        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(*peer)),
                        ControlledBy {
                            owner: link,
                            lifetime: lifetime_for(key.is_some()),
                        },
                    ));
                    if let Some(key) = key {
                        body.insert(Claim(key));
                        characters.kept.insert(key, body.id());
                    }
                    let body = body.id();
                    info!("{name} joined as {body}");
                    (body, id)
                }
            };

            characters.live.insert(link, character);

            if let Ok(mut sender) = senders.get_mut(link) {
                sender.send::<mmorpg_net::GameChannel>(JoinAccepted {
                    player_id,
                    name: name.clone(),
                    guest: !account,
                });
            }
        }
    }
}

/// A keyless body has nobody to come back for it, so it goes with its link.
fn lifetime_for(keyed: bool) -> Lifetime {
    if keyed {
        Lifetime::Persistent
    } else {
        Lifetime::SessionBased
    }
}

/// The targets are re-inserted, not edited: lightyear re-evaluates who sees
/// what on insertion, and all three still name the peer that left. `Standing`
/// is re-inserted so `sight` hands the new link its rooms.
///
/// The party in the same breath as the body. Left on the link that went, a
/// companion was steered by nobody: `deeds::travel` left it at the gate, and
/// the new screen neither predicted it nor could take it over.
fn take_back(
    commands: &mut Commands,
    body: Entity,
    party: &[Entity],
    link: Entity,
    peer: PeerId,
    standing: Standing,
) {
    let owned = (
        ControlledBy {
            owner: link,
            lifetime: Lifetime::Persistent,
        },
        PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
    );
    for companion in party {
        commands.entity(*companion).insert(owned.clone());
    }
    commands
        .entity(body)
        .remove::<Away>()
        .insert((owned, standing));
}

/// Where every new guest arrives instead of its own spot: a screenshot's,
/// given by the host that links this server, which runs in a world of its own.
#[derive(Resource, Clone, Copy, Debug)]
pub struct ArriveAt(pub Vec2);

/// Deterministic from the guest, so a player arrives where they did last time
/// and a crowd does not stand on one pixel.
fn home_of(seed: u64) -> Vec2 {
    let turn = (seed & 0xFFFF) as f32 / 65_536.0 * std::f32::consts::TAU;
    // The root spreads arrivals evenly over the disc rather than bunching them at its middle.
    let reach = (((seed >> 16) & 0xFFFF) as f32 / 65_535.0).sqrt() * SPREAD;
    SPAWN + Vec2::from_angle(turn) * reach
}

/// A component so it despawns with the body. Every system that walks, works
/// or fights a companion skips one that has it, as offline skips the dead.
#[derive(Component)]
pub(crate) struct Fallen(Timer);

impl Fallen {
    pub(crate) fn now() -> Self {
        Fallen(Timer::from_seconds(RISE_AFTER, TimerMode::Once))
    }

    /// One of the watch, down until a replacement is trained.
    pub(crate) fn replaced() -> Self {
        Fallen(Timer::from_seconds(TRAINS_FOR, TimerMode::Once))
    }
}

/// What falling needs of a body.
type Falling = (
    Entity,
    &'static Health,
    &'static PlayerName,
    Option<&'static mut Velocity>,
    Has<crate::squads::Posted>,
    Option<&'static Position>,
    Option<&'static SlainBy>,
);

/// `Without<Fallen>` limits this to the moment of death; health stays at zero
/// for the whole count, and nobody dies without their health being written. The job and the fight go with it, or a companion
/// rises at home and walks straight back to a slime that killed it.
fn fall(
    mut bodies: Query<Falling, (Changed<Health>, Without<Fallen>)>,
    names: Query<Named>,
    mut commands: Commands,
) {
    for (body, health, name, velocity, watch, at, by) in bodies.iter_mut() {
        if health.is_dead() {
            let by = by
                .filter(|by| by.0 != body)
                .and_then(|by| name_of(by.0, &names));
            info!(
                "{} fell at {:?} to {}",
                name.0,
                at.map(|at| rareicon_world::chunk::world_to_tile(at.0)),
                by.as_deref().unwrap_or("no blow")
            );
            if let Some(mut velocity) = velocity {
                crate::walk::head(&mut velocity, Vec2::ZERO);
            }
            let fallen = match watch {
                true => Fallen::replaced(),
                false => Fallen::now(),
            };
            commands
                .entity(body)
                .insert(fallen)
                .remove::<crate::labour::Labouring>();
        }
    }
}

/// Whose blow felled this body, put on by `combat::Kills`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct SlainBy(pub(crate) Entity);

/// What a player loses where they fall, and who to tell.
type Stripped = (
    Entity,
    Option<&'static SlainBy>,
    Option<&'static ControlledBy>,
    &'static Position,
    Option<&'static Storey>,
    &'static mut crate::pack::Carrying,
    Option<&'static mut mmorpg_net::dim2::Wearing>,
);

/// A player's own body, the tick it falls.
type JustFell = (Added<Fallen>, With<PlayerId>, Without<Companion>);

/// The name a killer goes by: a body's own, else its creature row's.
type Named = (
    Option<&'static PlayerName>,
    Option<&'static mmorpg_net::dim2::Beast>,
    Option<&'static mmorpg_net::NpcId>,
);

fn name_of(killer: Entity, names: &Query<Named>) -> Option<String> {
    let (name, beast, row) = names.get(killer).ok()?;
    if let Some(name) = name {
        return Some(name.0.clone());
    }
    beast
        .map(|beast| beast.npc)
        .or_else(|| row.map(|row| rareicon_world::sheet::NpcId(row.0)))
        .and_then(|row| row.name_if_known())
        .map(str::to_string)
}

/// What one player's fall cost, for [`tell`] to send down `link`.
#[derive(Message, Clone, Debug, PartialEq)]
pub(crate) struct Lost {
    link: Entity,
    slain: mmorpg_net::dim2::Slain,
}

/// A player who falls leaves their bag where they fell, for them or anyone
/// to pick up, and everything they wear takes a scorch's wear. A companion
/// keeps its bag; it falls in the player's service.
fn strip(
    hours: Option<Res<crate::hours::Hours>>,
    mut fallen: Query<Stripped, JustFell>,
    names: Query<Named>,
    mut spills: MessageWriter<crate::lying::Spill>,
    mut lost: MessageWriter<Lost>,
) {
    let now = crate::combat::now_of(hours.as_deref());
    for (body, slain_by, link, at, storey, mut bag, wearing) in &mut fallen {
        let storey = storey
            .copied()
            .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0));
        let mut dropped = 0u16;
        for stack in bag.0.slots.iter_mut().filter_map(Option::take) {
            dropped = dropped.saturating_add(1);
            spills.write(crate::lying::Spill {
                stack,
                at: at.0,
                storey,
            });
        }
        let mut worn = 0u8;
        if let Some(mut wearing) = wearing {
            for garb in &mut wearing.0.kit {
                garb.scorched(rareicon_world::wear::Where::Worn, now);
                worn = worn.saturating_add(1);
            }
        }
        let by = slain_by
            .filter(|by| by.0 != body)
            .and_then(|by| name_of(by.0, &names));
        if let Some(link) = link {
            lost.write(Lost {
                link: link.owner,
                slain: mmorpg_net::dim2::Slain { by, dropped, worn },
            });
        }
    }
}

fn tell(
    mut lost: MessageReader<Lost>,
    mut senders: Query<&mut MessageSender<mmorpg_net::dim2::Slain>>,
) {
    for Lost { link, slain } in lost.read() {
        if let Ok(mut sender) = senders.get_mut(*link) {
            sender.send::<mmorpg_net::GameChannel>(slain.clone());
        }
    }
}

/// What getting a fallen body up again resets.
type Rising = (
    Entity,
    &'static mut Fallen,
    &'static mut Health,
    &'static mut Position,
    &'static mut Velocity,
    Option<&'static mut Storey>,
    &'static PlayerName,
    Option<&'static PlayerId>,
    Has<Companion>,
);

/// The front step of the house `player` holds, if it still stands and a
/// body can stand there.
fn doorstep(player: u64, deeds: &Query<&Deed>, footing: &Footing) -> Option<Vec2> {
    deeds
        .iter()
        .filter(|deed| deed.holder == player && deed.house().is_some())
        .filter_map(|deed| deed.holding.front_step())
        .find(|step| {
            rareicon_world::airdrop::safe(*step)
                && !footing.in_goods(*step, FEET)
                && rareicon_world::props::clear_of_props(*step, FEET, &footing.today()) == *step
        })
}

/// The room is left to `sight`, which owns it.
fn rise(
    time: Res<Time>,
    mut bodies: Query<Rising, Without<mmorpg_net::dim2::Soldier>>,
    homes: Query<&Home>,
    deeds: Query<&Deed>,
    footing: Footing,
    mut commands: Commands,
) {
    for (
        body,
        mut fallen,
        mut health,
        mut position,
        mut velocity,
        storey,
        name,
        player,
        companion,
    ) in bodies.iter_mut()
    {
        if !fallen.0.tick(time.delta()).is_finished() {
            continue;
        }

        info!("{} is up again", name.0);
        // Its own whole, not a player's: a scout's row has less to it.
        *health = Health::full(health.max);
        position.0 = player
            .filter(|_| !companion)
            .and_then(|player| doorstep(player.0, &deeds, &footing))
            .unwrap_or_else(|| homes.get(body).map_or(SPAWN, |home| home.0));
        crate::walk::head(&mut velocity, Vec2::ZERO);
        if let Some(mut storey) = storey {
            storey.set_if_neq(Storey::GROUND);
        }
        commands.entity(body).remove::<(
            Fallen,
            SlainBy,
            mmorpg_net::dim2::Afflicted,
            mmorpg_net::dim2::Downed,
        )>();
    }
}

/// A keyed body is set aside for [`KEEP_FOR`] rather than despawned; a keyless
/// one [`Lifetime::SessionBased`] despawns. Either way [`Characters`] drops the
/// peer so it does not leak a key per past connection.
fn on_disconnect(
    trigger: On<Remove<Connected>>,
    claimed: Query<(), With<Claim>>,
    mut characters: ResMut<Characters>,
    mut commands: Commands,
) {
    let Some(body) = characters.live.remove(&trigger.entity) else {
        return;
    };
    if claimed.contains(body) {
        // The last keys held would otherwise walk the empty body off.
        commands.entity(body).insert((
            Away(Timer::from_seconds(KEEP_FOR, TimerMode::Once)),
            lightyear::input::native::prelude::ActionState::<PlayerInput>::default(),
            Velocity(Vec2::ZERO),
        ));
    }
}

fn forget(
    time: Res<Time>,
    mut away: Query<(Entity, &mut Away, &Claim, &PlayerName)>,
    mut characters: ResMut<Characters>,
    mut commands: Commands,
) {
    for (body, mut away, claim, name) in away.iter_mut() {
        if !away.0.tick(time.delta()).is_finished() {
            continue;
        }
        info!("{} did not come back", name.0);
        if characters.kept.get(&claim.0) == Some(&body) {
            characters.kept.remove(&claim.0);
        }
        commands.entity(body).despawn();
    }
}

/// FNV-1a, not `DefaultHasher`, whose output may change between std releases
/// and would re-dress every player on a toolchain bump. Any byte is valid; the
/// client wraps it.
fn wardrobe_of(name: &str) -> u8 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x1000_0000_01b3;

    let mut hash = OFFSET;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    (hash & 0xFF) as u8
}

/// Peers of any other kind get zero rather than a panic.
fn peer_number(peer: PeerId) -> u64 {
    match peer {
        PeerId::Netcode(id) | PeerId::Steam(id) => id,
        _ => 0,
    }
}

/// A friend in the lobby comes by Steam; only the host's own link is not.
fn hosts_name(peer: PeerId, host: Option<&HostName>) -> Option<String> {
    match peer {
        PeerId::Steam(_) => None,
        _ => host
            .map(|host| host.0.clone())
            .filter(|name| !name.is_empty()),
    }
}

/// Only the host's own link: a friend comes by Steam, and anybody else by a
/// token that names them.
fn hosts_identity(
    peer: PeerId,
    key: Option<&HostKey>,
    host: Option<&HostName>,
) -> Option<Identity> {
    if matches!(peer, PeerId::Steam(_)) {
        return None;
    }
    let identity = match *key? {
        HostKey::Steam(id) => Identity::steam(id, String::new()),
        HostKey::Minted(key) => Identity {
            name: String::new(),
            key: Some(key),
            kind: Kind::Guest,
        },
    };
    let name =
        hosts_name(peer, host).unwrap_or_else(|| unnamed(identity.key.as_ref().map_or(0, seed_of)));
    Some(Identity { name, ..identity })
}

fn unnamed(id: u64) -> String {
    format!("guest-{:06x}", id & 0xFF_FFFF)
}

/// A Steam link carries no token: Steam vouched for the peer when it opened,
/// and the lobby says whether they were asked.
fn lobby_identity(id: u64, roster: Option<&Roster>) -> Option<Identity> {
    let name = roster?.name(id)?;
    let name = if name.is_empty() { unnamed(id) } else { name };
    Some(Identity::steam(id, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    #[test]
    fn the_host_plays_under_their_own_name() {
        let host = HostName("Ann".into());
        assert_eq!(
            hosts_name(PeerId::Netcode(1), Some(&host)).as_deref(),
            Some("Ann")
        );
        assert_eq!(hosts_name(PeerId::Steam(7), Some(&host)), None);
        assert_eq!(hosts_name(PeerId::Netcode(1), None), None);
        assert_eq!(
            hosts_name(PeerId::Netcode(1), Some(&HostName(String::new()))),
            None
        );
    }

    #[test]
    fn the_host_is_keyed_and_nobody_else_is_by_their_key() {
        let ann = HostName("Ann".into());
        let minted = HostKey::Minted([3; 16]);
        let host = hosts_identity(PeerId::Netcode(1), Some(&minted), Some(&ann)).unwrap();
        assert_eq!(host.key, Some([3; 16]));
        assert_eq!(host.name, "Ann");
        assert!(!host.signed_in());

        let steam = hosts_identity(PeerId::Netcode(1), Some(&HostKey::Steam(9)), None).unwrap();
        assert_eq!(steam.key, Identity::steam(9, String::new()).key);
        assert!(steam.signed_in());
        assert_eq!(steam.name, unnamed(seed_of(&steam.key.unwrap())));

        assert_eq!(
            hosts_identity(PeerId::Steam(7), Some(&minted), Some(&ann)),
            None
        );
        assert_eq!(hosts_identity(PeerId::Netcode(1), None, Some(&ann)), None);
        assert_ne!(HostKey::mint(), HostKey::mint());
    }

    #[test]
    fn a_name_always_wears_the_same_thing() {
        assert_eq!(wardrobe_of("guest-4f2a91"), wardrobe_of("guest-4f2a91"));
        assert_ne!(wardrobe_of("guest-4f2a91"), wardrobe_of("guest-4f2a92"));
    }

    /// Pinned so a change to the hash has to be deliberate.
    #[test]
    fn the_hash_is_the_one_players_already_have() {
        assert_eq!(wardrobe_of("guest-4f2a91"), 0xC3);
        assert_eq!(wardrobe_of(""), 0x25);
    }

    fn fallen_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<crate::hours::Hours>();
        app.add_systems(Update, (fall, rise));

        let body = app
            .world_mut()
            .spawn((
                PlayerId(1),
                PlayerName("tester".to_string()),
                Health {
                    current: 0,
                    max: *STARTING_HEALTH,
                },
                Position(Vec2::new(500.0, -300.0)),
                Velocity(Vec2::new(60.0, 0.0)),
            ))
            .id();

        (app, body)
    }

    #[test]
    fn a_corpse_stays_down_for_the_count() {
        let (mut app, body) = fallen_app();

        app.update();

        assert!(
            app.world().get::<Fallen>(body).is_some(),
            "nothing started counting"
        );
        assert_eq!(app.world().get::<Health>(body).unwrap().current, 0);
    }

    /// A fallen player's bag lies where they fell, and what they wear is
    /// worn by it; neither breaks.
    #[test]
    fn a_fall_leaves_the_bag_and_wears_the_kit() {
        use rareicon_world::items::{Garb, Item, Slot, Stack, WOODEN, WOODEN_SWORD, item};
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<crate::lying::Spill>()
            .add_message::<Lost>()
            .add_systems(Update, strip);
        let bag = rareicon_world::items::Pack {
            slots: vec![Some(Stack::new(Item::Thing(item::RUBY), 2)), None],
        };
        let sword = Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN);
        let wardrobe = rareicon_world::items::Wardrobe { kit: vec![sword] };
        let at = Vec2::new(40.0, 8.0);
        let body = app
            .world_mut()
            .spawn((
                PlayerId(1),
                Position(at),
                crate::pack::Carrying(bag),
                mmorpg_net::dim2::Wearing(wardrobe),
                Fallen::now(),
            ))
            .id();
        app.update();
        let world = app.world();
        let left = &world.get::<crate::pack::Carrying>(body).unwrap().0;
        assert!(
            left.slots.iter().all(Option::is_none),
            "the bag went with them"
        );
        let spilled: Vec<_> = world
            .resource::<Messages<crate::lying::Spill>>()
            .iter_current_update_messages()
            .map(|spill| (spill.stack.item, spill.stack.count, spill.at))
            .collect();
        assert_eq!(spilled, vec![(Item::Thing(item::RUBY), 2, at)]);
        let worn = world.get::<mmorpg_net::dim2::Wearing>(body).unwrap().0.kit[0];
        assert_ne!(worn.worn, sword.worn, "the kit took no wear");
    }

    /// Strips one player who fell with two stacks and one worn piece, felled
    /// by whatever `killer` spawns, and returns what they were told.
    fn told(killer: impl FnOnce(&mut World, Entity) -> Option<Entity>) -> Vec<Lost> {
        use rareicon_world::items::{Garb, Item, Slot, Stack, WOODEN, WOODEN_SWORD, item};
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<crate::lying::Spill>()
            .add_message::<Lost>()
            .add_systems(Update, strip);
        let link = app.world_mut().spawn_empty().id();
        let bag = rareicon_world::items::Pack {
            slots: vec![
                Some(Stack::new(Item::Thing(item::RUBY), 2)),
                None,
                Some(Stack::new(Item::Thing(item::RUBY), 1)),
            ],
        };
        let wardrobe = rareicon_world::items::Wardrobe {
            kit: vec![Garb::new(Slot::Sword, WOODEN_SWORD, WOODEN)],
        };
        let body = app
            .world_mut()
            .spawn((
                PlayerId(1),
                ControlledBy {
                    owner: link,
                    lifetime: Lifetime::Persistent,
                },
                Position(Vec2::new(40.0, 8.0)),
                crate::pack::Carrying(bag),
                mmorpg_net::dim2::Wearing(wardrobe),
                Fallen::now(),
            ))
            .id();
        if let Some(by) = killer(app.world_mut(), body) {
            app.world_mut().entity_mut(body).insert(SlainBy(by));
        }
        app.update();
        let lost: Vec<_> = app
            .world()
            .resource::<Messages<Lost>>()
            .iter_current_update_messages()
            .cloned()
            .collect();
        assert!(
            lost.iter().all(|lost| lost.link == link),
            "told the wrong link"
        );
        lost
    }

    fn slain(by: Option<&str>) -> Vec<mmorpg_net::dim2::Slain> {
        vec![mmorpg_net::dim2::Slain {
            by: by.map(str::to_string),
            dropped: 2,
            worn: 1,
        }]
    }

    fn what(lost: Vec<Lost>) -> Vec<mmorpg_net::dim2::Slain> {
        lost.into_iter().map(|lost| lost.slain).collect()
    }

    #[test]
    fn the_fallen_hear_which_creature_felled_them_and_what_it_cost() {
        let beast = mmorpg_net::dim2::Beast {
            npc: rareicon_world::sheet::NpcId::of("poison-slime"),
            born: IVec2::ZERO,
            brood: 0,
        };
        let lost = told(|world, _| Some(world.spawn(beast).id()));
        assert_eq!(what(lost), slain(Some("Poison Slime")));
    }

    #[test]
    fn the_fallen_hear_which_player_felled_them() {
        let lost = told(|world, _| Some(world.spawn(PlayerName("ada".into())).id()));
        assert_eq!(what(lost), slain(Some("ada")));
    }

    #[test]
    fn a_fall_nobody_dealt_names_nobody() {
        assert_eq!(what(told(|_, _| None)), slain(None));
        assert_eq!(
            what(told(|_, body| Some(body))),
            slain(None),
            "not themself"
        );
        let gone = told(|world, _| {
            let killer = world.spawn(PlayerName("ada".into())).id();
            world.despawn(killer);
            Some(killer)
        });
        assert_eq!(what(gone), slain(None));
    }

    #[test]
    fn the_killer_is_forgotten_on_rising() {
        let (mut app, body) = fallen_app();
        let killer = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(body).insert(SlainBy(killer));
        app.update();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(RISE_AFTER + 0.5));
        app.world_mut().run_schedule(Update);
        assert!(app.world().get::<Fallen>(body).is_none(), "still down");
        assert!(
            app.world().get::<SlainBy>(body).is_none(),
            "the killer stayed"
        );
    }

    #[test]
    fn a_corpse_rises_whole_and_at_the_spawn() {
        let (mut app, body) = fallen_app();
        app.update();

        // Run `Update` directly: `app.update()` would recompute the delta from
        // the real clock in `First` and discard this advance.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(RISE_AFTER + 0.5));
        app.world_mut().run_schedule(Update);

        let world = app.world();
        assert_eq!(
            world.get::<Health>(body).unwrap(),
            &Health::full(*STARTING_HEALTH)
        );
        assert_eq!(world.get::<Position>(body).unwrap().0, SPAWN);
        assert_eq!(world.get::<Velocity>(body).unwrap().0, Vec2::ZERO);
        assert!(
            world.get::<Fallen>(body).is_none(),
            "the count outlived the death"
        );
    }

    /// One of the watch that falls is down until a replacement is trained,
    /// and the replacement comes out at its hall's door.
    #[test]
    fn one_of_the_watch_is_replaced_from_its_hall() {
        let (mut app, body) = fallen_app();
        let scout = rareicon_world::squad::squads()
            .into_iter()
            .next()
            .expect("some town has a squad");
        let hall = Vec2::new(64.0, 96.0);
        app.world_mut()
            .entity_mut(body)
            .insert((crate::squads::Posted(scout), Home(hall)));
        app.update();
        let advance = |app: &mut App, seconds: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(seconds));
            app.world_mut().run_schedule(Update);
        };
        advance(&mut app, RISE_AFTER + 0.5);
        assert!(
            app.world().get::<Fallen>(body).is_some(),
            "it got up again as a player does"
        );
        advance(&mut app, TRAINS_FOR);
        assert!(app.world().get::<Fallen>(body).is_none(), "never replaced");
        assert_eq!(app.world().get::<Position>(body).unwrap().0, hall);
    }

    #[test]
    fn a_corpse_rises_to_its_own_whole_and_at_home() {
        let (mut app, body) = fallen_app();
        let post = Vec2::new(64.0, 96.0);
        app.world_mut().entity_mut(body).insert((
            Health {
                current: 0,
                max: 350,
            },
            Home(post),
        ));
        app.update();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(RISE_AFTER + 0.5));
        app.world_mut().run_schedule(Update);

        let world = app.world();
        assert_eq!(world.get::<Health>(body).unwrap(), &Health::full(350));
        assert_eq!(world.get::<Position>(body).unwrap().0, post);
    }

    fn risen_at(mut app: App, body: Entity) -> Vec2 {
        app.update();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(RISE_AFTER + 0.5));
        app.world_mut().run_schedule(Update);
        assert!(app.world().get::<Fallen>(body).is_none(), "still down");
        app.world().get::<Position>(body).unwrap().0
    }

    fn deed_to(house: u16, holder: u64) -> Deed {
        Deed {
            holding: rareicon_world::deed::Holding::House(house),
            holder,
        }
    }

    fn house_for_sale() -> (u16, Vec2) {
        let house = rareicon_world::homes::for_sale()
            .next()
            .expect("a house for sale");
        (house.id, rareicon_world::homes::front_step(&house))
    }

    const POST: Vec2 = Vec2::new(64.0, 96.0);

    #[test]
    fn a_householder_rises_at_their_own_door() {
        let (house, step) = house_for_sale();
        let (mut app, body) = fallen_app();
        app.world_mut().entity_mut(body).insert(Home(POST));
        app.world_mut().spawn(deed_to(house, 1));
        assert_eq!(risen_at(app, body), step);
    }

    #[test]
    fn every_house_for_sale_can_be_risen_at() {
        for house in rareicon_world::homes::for_sale() {
            let (mut app, body) = fallen_app();
            app.world_mut().spawn(deed_to(house.id, 1));
            let step = rareicon_world::homes::front_step(&house);
            assert_eq!(risen_at(app, body), step, "house {}", house.id);
        }
    }

    #[test]
    fn a_companion_and_a_stranger_do_not_rise_at_a_householders_door() {
        let (house, _) = house_for_sale();
        let (mut app, body) = fallen_app();
        app.world_mut().entity_mut(body).insert(Home(POST));
        app.world_mut().spawn(deed_to(house, 2));
        assert_eq!(risen_at(app, body), POST);

        let (mut app, body) = fallen_app();
        app.world_mut().entity_mut(body).insert((
            Home(POST),
            Companion {
                owner: PlayerId(1),
                slot: 1,
            },
        ));
        app.world_mut().spawn(deed_to(house, 1));
        assert_eq!(risen_at(app, body), POST);
    }

    #[test]
    fn a_house_that_is_gone_is_not_risen_at() {
        let (mut app, body) = fallen_app();
        app.world_mut().entity_mut(body).insert(Home(POST));
        app.world_mut().spawn(deed_to(u16::MAX, 1));
        assert_eq!(risen_at(app, body), POST);
    }

    #[test]
    fn a_blocked_door_is_not_risen_at() {
        let (house, step) = house_for_sale();
        let (mut app, body) = fallen_app();
        app.world_mut().entity_mut(body).insert(Home(POST));
        app.world_mut().spawn(deed_to(house, 1));
        app.world_mut().spawn(rareicon_world::vessel::Laid {
            vessel: rareicon_world::vessel::Vessel::at(step, Storey::GROUND),
            item: rareicon_world::items::item::BARREL,
            owner: 2,
        });
        assert_eq!(risen_at(app, body), POST);
    }

    use crate::identity::{Identity, guest_key};
    use lightyear::prelude::{Connected, PeerId, RemoteId};
    use mmorpg_net::Outfit;

    #[test]
    fn a_crowd_arrives_spread_out_and_safe() {
        let homes: Vec<Vec2> = (0..64u64)
            .map(|n| home_of(seed_of(&guest_key(&[0; 32], &format!("{n:032}")))))
            .collect();

        for home in &homes {
            assert!(
                home.distance(SPAWN) <= SPREAD + 0.01,
                "{home} is past the spread"
            );
            assert!(
                mmorpg_net::dim2::in_sanctuary(*home),
                "{home} is in the open"
            );
        }
        let apart = homes
            .iter()
            .enumerate()
            .all(|(at, home)| homes[..at].iter().all(|other| other.distance(*home) > 0.5));
        assert!(apart, "two guests stand on each other");
    }

    #[test]
    fn a_guest_arrives_where_they_did_before() {
        assert_eq!(home_of(12345), home_of(12345));
    }

    #[test]
    fn two_steam_players_are_two_players_and_each_keeps_their_key() {
        const ONE: u64 = 76_561_197_960_287_930;
        const TWO: u64 = 76_561_197_960_287_931;
        assert_ne!(
            peer_number(PeerId::Steam(ONE)),
            peer_number(PeerId::Steam(TWO))
        );

        let roster = Roster::default();
        roster.set([(ONE, "ada".to_string()), (TWO, String::new())]);
        let one = lobby_identity(ONE, Some(&roster)).unwrap();
        let two = lobby_identity(TWO, Some(&roster)).unwrap();
        assert_ne!(one.key, two.key);
        assert_eq!(one.name, "ada");
        assert_eq!(two.name, unnamed(TWO));
        assert!(one.signed_in());
    }

    #[test]
    fn nobody_comes_in_by_steam_unless_the_lobby_holds_them() {
        const STRANGER: u64 = 76_561_197_960_287_999;
        assert_eq!(lobby_identity(STRANGER, None), None);
        let roster = Roster::default();
        assert_eq!(lobby_identity(STRANGER, Some(&roster)), None);
        roster.set([(STRANGER, "ada".to_string())]);
        assert!(lobby_identity(STRANGER, Some(&roster)).is_some());
        roster.set([]);
        assert_eq!(lobby_identity(STRANGER, Some(&roster)), None);
    }

    #[test]
    fn a_barred_guest_is_refused_until_the_lobby_closes() {
        const FRIEND: u64 = 76_561_197_960_287_931;
        let roster = Roster::default();
        roster.set([(FRIEND, "ada".to_string())]);
        roster.kick(FRIEND);
        assert!(
            lobby_identity(FRIEND, Some(&roster)).is_some(),
            "a kick is not a ban"
        );
        roster.bar(FRIEND);
        assert_eq!(lobby_identity(FRIEND, Some(&roster)), None);
        roster.set([(FRIEND, "ada".to_string())]);
        assert_eq!(
            lobby_identity(FRIEND, Some(&roster)),
            None,
            "rejoining the lobby"
        );
        roster.unbar(FRIEND);
        assert!(
            lobby_identity(FRIEND, Some(&roster)).is_some(),
            "a ban lifted"
        );
        roster.bar(FRIEND);
        roster.close();
        roster.set([(FRIEND, "ada".to_string())]);
        assert!(
            lobby_identity(FRIEND, Some(&roster)).is_some(),
            "a new lobby forgets"
        );
    }

    #[derive(Resource, Default)]
    struct Unlinked(Vec<(Entity, String)>);

    /// Two Steam guests playing and a third still dialling, under a roster
    /// holding all three.
    fn steam_guests() -> (App, Roster, [Entity; 3]) {
        let roster = Roster::default();
        roster.set((1..=3).map(|id| (id, format!("guest {id}"))));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Characters>()
            .init_resource::<Unlinked>()
            .insert_resource(roster.clone())
            .add_observer(|unlink: On<Unlink>, mut seen: ResMut<Unlinked>| {
                let why = match &unlink.reason {
                    UnlinkReason::UserRequested(Some(why)) => why.to_string(),
                    other => format!("{other:?}"),
                };
                seen.0.push((unlink.entity, why));
            })
            .add_systems(Update, turn_out);
        let links = [1, 2, 3].map(|id| app.world_mut().spawn(RemoteId(PeerId::Steam(id))).id());
        for link in &links[..2] {
            let body = app.world_mut().spawn_empty().id();
            app.world_mut()
                .resource_mut::<Characters>()
                .live
                .insert(*link, body);
        }
        (app, roster, links)
    }

    fn unlinked(app: &App) -> Vec<(Entity, String)> {
        app.world().resource::<Unlinked>().0.clone()
    }

    #[test]
    fn a_kicked_guest_leaves_the_world_and_says_why() {
        let (mut app, roster, [one, ..]) = steam_guests();
        app.update();
        assert!(unlinked(&app).is_empty(), "nobody was turned out");
        roster.kick(1);
        app.update();
        assert_eq!(
            unlinked(&app),
            [(one, "turned out by the host".to_string())]
        );
        app.update();
        assert_eq!(unlinked(&app).len(), 1, "a kick is carried out once");
    }

    #[test]
    fn a_guest_who_leaves_the_steam_lobby_leaves_the_world() {
        let (mut app, roster, [_, two, _]) = steam_guests();
        roster.set([(1, "guest 1".to_string())]);
        app.update();
        assert_eq!(
            unlinked(&app),
            [(two, "no longer in the lobby".to_string())]
        );
    }

    const PEER: PeerId = PeerId::Netcode(5);

    struct Left {
        app: App,
        body: Entity,
        key: PlayerKey,
    }

    /// A keyed body whose link has just dropped, hurt and away from the middle
    /// so a reset would show.
    fn left() -> Left {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Characters>()
            .add_observer(on_disconnect)
            .add_systems(Update, forget);

        let key = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdef")
            .key
            .unwrap();
        let link = app.world_mut().spawn((RemoteId(PEER), Connected)).id();
        let body = app
            .world_mut()
            .spawn((
                PlayerId(5),
                PlayerName("guest-returning".to_string()),
                Outfit(9),
                Health {
                    current: 40,
                    max: *STARTING_HEALTH,
                },
                Position(Vec2::new(90.0, -40.0)),
                Velocity(Vec2::new(60.0, 0.0)),
                Standing(IVec2::ZERO),
                Claim(key),
            ))
            .id();
        let mut characters = app.world_mut().resource_mut::<Characters>();
        characters.live.insert(link, body);
        characters.kept.insert(key, body);

        app.world_mut().entity_mut(link).remove::<Connected>();
        app.world_mut().flush();

        Left { app, body, key }
    }

    fn wait(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(seconds));
        app.world_mut().run_schedule(Update);
    }

    #[test]
    fn a_dropped_guest_is_kept_standing_still() {
        let Left { mut app, body, .. } = left();

        let world = app.world();
        assert!(
            world.get::<Away>(body).is_some(),
            "the body was not set aside"
        );
        assert_eq!(world.get::<Velocity>(body).unwrap().0, Vec2::ZERO);
        assert!(world.resource::<Characters>().live.is_empty());

        wait(&mut app, KEEP_FOR / 2.0);
        assert!(
            app.world().get_entity(body).is_ok(),
            "gone before the window closed"
        );
    }

    #[test]
    fn a_guest_back_in_time_gets_the_same_body() {
        let Left { mut app, body, key } = left();
        wait(&mut app, KEEP_FOR / 2.0);

        let found = app.world().resource::<Characters>().waiting(Some(key));
        assert_eq!(found, Some(body));

        let link = app.world_mut().spawn(RemoteId(PeerId::Netcode(6))).id();
        let follower = app
            .world_mut()
            .spawn(Companion {
                owner: PlayerId(5),
                slot: 1,
            })
            .id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                take_back(
                    &mut commands,
                    body,
                    &[follower],
                    link,
                    PeerId::Netcode(6),
                    Standing(IVec2::ZERO),
                );
            })
            .unwrap();

        let world = app.world();
        assert!(world.get::<Away>(body).is_none(), "still marked away");
        assert_eq!(world.get::<ControlledBy>(body).unwrap().owner, link);
        assert_eq!(
            world
                .get::<ControlledBy>(follower)
                .map(|control| control.owner),
            Some(link),
            "the party stayed on the link that went"
        );
        assert_eq!(world.get::<Health>(body).unwrap().current, 40);
        assert_eq!(
            world.get::<Position>(body).unwrap().0,
            Vec2::new(90.0, -40.0)
        );
        assert_eq!(world.get::<Outfit>(body).unwrap().0, 9);

        wait(&mut app, KEEP_FOR);
        assert!(
            app.world().get_entity(body).is_ok(),
            "a reclaimed body expired"
        );
    }

    #[test]
    fn a_guest_who_does_not_come_back_is_forgotten() {
        let Left { mut app, body, key } = left();

        wait(&mut app, KEEP_FOR + 1.0);

        assert!(
            app.world().get_entity(body).is_err(),
            "the body outlived the window"
        );
        assert_eq!(
            app.world().resource::<Characters>().waiting(Some(key)),
            None
        );
    }

    #[test]
    fn a_second_link_of_one_steam_peer_dropping_leaves_the_first_one_playing() {
        const FRIEND: PeerId = PeerId::Steam(76_561_197_960_287_930);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Characters>()
            .add_observer(on_disconnect);
        let key = Identity::steam(76_561_197_960_287_930, "ada".into())
            .key
            .unwrap();
        let playing = app.world_mut().spawn((RemoteId(FRIEND), Connected)).id();
        let redialled = app.world_mut().spawn((RemoteId(FRIEND), Connected)).id();
        let body = app
            .world_mut()
            .spawn((PlayerName("ada".into()), Velocity(Vec2::X), Claim(key)))
            .id();
        let mut characters = app.world_mut().resource_mut::<Characters>();
        characters.live.insert(playing, body);
        characters.kept.insert(key, body);

        app.world_mut().entity_mut(redialled).remove::<Connected>();
        app.world_mut().flush();
        assert!(
            app.world().get::<Away>(body).is_none(),
            "a link that never joined set aside the body another is playing"
        );
        assert_eq!(
            app.world().resource::<Characters>().live.get(&playing),
            Some(&body)
        );

        app.world_mut().entity_mut(playing).remove::<Connected>();
        app.world_mut().flush();
        assert!(app.world().get::<Away>(body).is_some());
    }

    #[test]
    fn nobody_steers_a_body_their_link_does_not_control() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(SessionPlugin);
        let validated = app
            .get_schedule(PreUpdate)
            .unwrap()
            .graph()
            .systems
            .iter()
            .any(|(_, system, _)| {
                format!("{}", system.name()).contains("authorize_controlled_targets")
            });
        assert!(validated, "inputs are applied to whatever they name");
    }

    #[test]
    fn another_secret_cannot_take_the_body() {
        let Left { app, key, .. } = left();
        let kept = app.world().resource::<Characters>();

        let stranger = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdee").key;
        assert_ne!(stranger, Some(key));
        assert_eq!(kept.waiting(stranger), None);
        assert_eq!(kept.waiting(None), None, "a keyless guest took a body");
    }
}
