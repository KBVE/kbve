//! Joining the dedicated server.
//!
//! Three steps, in order, because each needs the one before it:
//!
//! 1. ask the server's HTTP door for a `ConnectToken`, presenting a Supabase
//!    access token if the player has one and nothing if they do not;
//! 2. open the WebSocket lightyear connects over, using that token;
//! 3. send held keys every tick, and give every other player a body.
//!
//! The token step exists because a browser cannot put an Authorization header
//! on a WebSocket. It is also where guest play comes from: the same request
//! with the account half missing.
//!
//! Every step can fail, and none of them is fatal: the world is single-player
//! until the socket opens and stays playable if it never does. What must not
//! happen is failing *silently*, so the outcome of each step is written into
//! [`Session::link`] and the HUD reads it.
//!
//! Behind the `net` feature. Without it this module is not compiled and the
//! game is the single-player build it was before a server existed.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy_kbve_net::client::{ClientTransport, GameClient};
use combat::{ActiveEffects, Combatant, Dead};
use lightyear::input::input_buffer::InputBuffer;
use lightyear::input::native::prelude::{ActionState, InputMarker};
use lightyear::prelude::client::ClientPlugins;
use lightyear::prelude::client::input::InputSystems;
use lightyear::prelude::{Connected, Controlled, Disconnected};
use mmorpg_net::{
    Guest, Health, MoveIntent, NpcId, Outfit, PlayerId, PlayerInput, PlayerName, Strike, TICK_HZ,
    TargetId,
};
use mmorpg_rules::{RESOURCE, dummy_stats};

use avian3d::prelude::Position;

use super::character::{Grounded, MoveIntent as CharMoveIntent, puppet_character};
use super::combat::{Faction, LocalDummy, PendingStrike, ServerResolves, Target};
use super::player::Player;
use super::wardrobe::{self, Rewear, Wardrobe};

/// Where to ask for a token.
///
/// `MMORPG_SERVER` overrides it: read from the environment natively, and baked
/// in at compile time for the browser, which has no environment to read. That
/// is what points a wasm build at a laptop -- `MMORPG_SERVER=http://...
/// moon run kbve-mmorpg:build-web`.
const DEFAULT_TOKEN_URL: &str = "https://mmorpg.kbve.com/token";

/// How long to wait before asking again after a failure, and the ceiling that
/// wait doubles towards.
///
/// Retried at all because the server is a single pod: a rolling update takes it
/// away and brings it back, and a player who happened to load during that
/// window would otherwise sit in a single-player world until they thought to
/// refresh.
///
/// Backed off because of the same fact. Every open tab retrying on a fixed five
/// second timer is a thundering herd pointed at one process at the moment it is
/// least able to answer -- the instant it finishes rolling. Doubling spreads
/// the return out, and the ceiling keeps a tab left open overnight from giving
/// up entirely.
const RETRY_SECS: f64 = 5.0;
const RETRY_CEILING_SECS: f64 = 60.0;

/// A player this client has not drawn yet and does not control.
type JustArrived = (Added<PlayerName>, Without<Controlled>);

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        // Order is load-bearing, and lightyear says so: the plugin group first,
        // the protocol second, the client entity last. `MmorpgProtocolPlugin`
        // registers components against resources this group inserts, so with
        // the group missing the first `component::<PlayerId>()` panics inside
        // replicon on a resource that was never added -- which is exactly how
        // the first bundle built with `net` behaved: it linked, it booted, and
        // it died before the canvas was sized.
        app.add_plugins(ClientPlugins {
            tick_duration: std::time::Duration::from_secs_f64(1.0 / f64::from(TICK_HZ)),
        });
        app.add_plugins(mmorpg_net::MmorpgProtocolPlugin);
        // What drives the socket in a browser. Without it the wasm build opens
        // the connection, sends nothing, and reports itself offline.
        app.add_plugins(bevy_kbve_net::client::GameClientPlugin);
        app.init_resource::<Session>();
        app.init_resource::<Leap>();
        app.add_systems(Startup, open_session);
        app.add_observer(note_connected);
        app.add_observer(note_disconnected);
        app.add_systems(
            Update,
            (
                connect_when_token_arrives,
                retry_when_due,
                take_control,
                take_control_of_the_body,
                note_jumps,
                wear_what_the_server_says,
                give_remote_players_a_rig,
                give_replicated_npcs_a_body,
                retire_local_dummies,
                mirror_replicated_health,
                hand_the_fight_to_the_server,
            ),
        );
        // Where lightyear reads it: an input written anywhere else is written
        // after the buffer for this tick has already been sent, which is a
        // client whose keys never leave the machine.
        app.add_systems(
            FixedPreUpdate,
            send_input.in_set(InputSystems::WriteClientInputs),
        );
    }
}

/// How far along joining the server has got.
///
/// One value rather than a pair of booleans because the states are exclusive
/// and the HUD renders exactly one of them; two flags would allow "asking and
/// playing", which is a state this can never be in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Waiting on the token endpoint.
    Asking,
    /// Token in hand, socket opening.
    Joining,
    /// Replicating.
    Playing,
    /// Not connected, and why. Retried on a timer.
    Offline(String),
}

/// What the token endpoint said, once it has said it.
///
/// A mutex rather than a channel because the reply arrives on whatever thread
/// `ehttp` finished on -- the browser's callback on wasm, a worker thread
/// natively -- and bevy reads it from the main one.
#[derive(Resource)]
pub struct Session {
    pending: Arc<Mutex<Option<Result<Credential, String>>>>,
    pub link: Link,
    /// The name the server gave this player, for the HUD.
    pub name: Option<String>,
    pub guest: bool,
    /// When to ask again, on `Time<Real>`. `None` while a request is in flight
    /// or the session is up.
    retry_at: Option<f64>,
    /// The current wait, doubled on each consecutive failure.
    retry_backoff: f64,
    /// The entity carrying the transport, so a retry replaces it rather than
    /// spawning a second client beside the dead one.
    client: Option<Entity>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            pending: Arc::default(),
            link: Link::Asking,
            name: None,
            guest: true,
            retry_at: None,
            retry_backoff: RETRY_SECS,
            client: None,
        }
    }
}

/// The parts of the token response this client acts on.
#[derive(Clone)]
pub struct Credential {
    token: Vec<u8>,
    url: String,
    name: String,
    guest: bool,
}

fn token_url() -> String {
    // Native: the environment, so a developer can repoint a running build.
    #[cfg(not(target_family = "wasm"))]
    if let Ok(url) = std::env::var("MMORPG_SERVER") {
        return url;
    }
    // Both: whatever the build was given, else production.
    option_env!("MMORPG_SERVER")
        .unwrap_or(DEFAULT_TOKEN_URL)
        .to_owned()
}

/// Ask for a token.
///
/// No account token is attached yet: signing in happens in the browser shell and
/// is not wired to this build, so every player currently arrives as a guest --
/// which is what a public playtest wants. The server accepts both, so adding a
/// bearer header here later changes nothing else.
fn open_session(session: Res<Session>) {
    request_token(&session);
}

fn request_token(session: &Session) {
    let slot = session.pending.clone();
    let url = token_url();
    info!("[mmorpg/net] asking {url} for a connect token");

    let mut request = ehttp::Request::post(&url, Vec::new());
    request
        .headers
        .insert("Content-Type".to_owned(), "application/json".to_owned());

    ehttp::fetch(request, move |result| {
        let parsed = match result {
            Ok(response) if response.ok => parse_token(&response.bytes),
            Ok(response) => Err(format!(
                "the server refused to issue a token ({})",
                response.status
            )),
            Err(e) => Err(format!("could not reach the server: {e}")),
        };
        if let Ok(mut guard) = slot.lock() {
            *guard = Some(parsed);
        }
    });
}

fn parse_token(body: &[u8]) -> Result<Credential, String> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("unreadable token response: {e}"))?;
    let token = value
        .get("token")
        .and_then(|t| t.as_str())
        .ok_or("the token response carried no token")?;
    let url = value
        .get("server_url")
        .and_then(|u| u.as_str())
        .ok_or("the token response carried no server url")?;
    let bytes = bevy_kbve_net::net_config::base64_to_token_bytes(token)?;
    Ok(Credential {
        token: bytes.to_vec(),
        url: url.to_owned(),
        name: value
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("player")
            .to_owned(),
        guest: value
            .get("guest")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true),
    })
}

/// Open the socket once the token is in hand.
fn connect_when_token_arrives(
    mut commands: Commands,
    mut session: ResMut<Session>,
    time: Res<Time<Real>>,
) {
    if session.link != Link::Asking {
        return;
    }
    let taken = session.pending.lock().ok().and_then(|mut g| g.take());
    let Some(result) = taken else {
        return;
    };

    match result {
        Ok(credential) => {
            let mut token_bytes = [0u8; 2048];
            let len = credential.token.len().min(token_bytes.len());
            token_bytes[..len].copy_from_slice(&credential.token[..len]);

            info!(
                "[mmorpg/net] joining {} as {}{}",
                credential.url,
                credential.name,
                if credential.guest { " (guest)" } else { "" }
            );
            session.name = Some(credential.name);
            session.guest = credential.guest;
            session.link = Link::Joining;

            let client = commands
                .spawn(GameClient {
                    transport: ClientTransport::WebSocket {
                        url: credential.url,
                    },
                    token_bytes,
                })
                .id();
            session.client = Some(client);
        }
        Err(reason) => {
            // Not fatal. The world is already running single-player, and a
            // player who cannot reach the server should get a world they can
            // walk around rather than a black screen.
            warn!("[mmorpg/net] playing offline: {reason}");
            go_offline(&mut session, reason, &time);
        }
    }
}

/// Drop the session and arm a retry.
fn go_offline(session: &mut Session, reason: String, time: &Time<Real>) {
    session.link = Link::Offline(reason);
    session.retry_at = Some(time.elapsed_secs_f64() + session.retry_backoff);
    session.retry_backoff = (session.retry_backoff * 2.0).min(RETRY_CEILING_SECS);
}

/// The socket came up.
fn note_connected(_: On<Add, Connected>, mut session: ResMut<Session>) {
    info!("[mmorpg/net] connected");
    session.link = Link::Playing;
    session.retry_at = None;
    // A session that lasted is not evidence of a healthy server, but it is
    // evidence that this client is not the problem, so the next outage starts
    // its backoff from the bottom rather than from wherever the last one ended.
    session.retry_backoff = RETRY_SECS;
}

/// The socket went away -- refused, dropped, or the pod rolled underneath us.
///
/// The token is single-use and short-lived, so reconnecting means asking for a
/// new one rather than reopening the socket with the old.
fn note_disconnected(
    _: On<Add, Disconnected>,
    mut session: ResMut<Session>,
    time: Res<Time<Real>>,
) {
    if session.link == Link::Playing {
        warn!("[mmorpg/net] disconnected");
    }
    go_offline(&mut session, "lost the connection".to_owned(), &time);
}

/// Ask again, once the timer is up.
fn retry_when_due(mut commands: Commands, mut session: ResMut<Session>, time: Res<Time<Real>>) {
    let Some(due) = session.retry_at else {
        return;
    };
    if time.elapsed_secs_f64() < due {
        return;
    }

    // The old transport entity is despawned rather than reused: its netcode
    // client holds a token that has already been presented, and lightyear keeps
    // per-connection state the server has now forgotten.
    if let Some(client) = session.client.take() {
        commands.entity(client).despawn();
    }
    session.retry_at = None;
    session.link = Link::Asking;
    if let Ok(mut guard) = session.pending.lock() {
        *guard = None;
    }
    request_token(&session);
}

/// Claim the character the server says is ours.
///
/// lightyear sends the input buffer from entities carrying an
/// [`ActionState`] and an [`InputMarker`], and neither is replicated -- the
/// server spawns its own `ActionState` to read into, and the client is expected
/// to put one on the entity it controls. Nothing did, so the client had no
/// action state at all, `send_input` returned on its first line every tick, and
/// the server saw `Idle` from every player for the whole of a session: everyone
/// stood on their spawn point, which is exactly how multiplayer has looked.
fn take_control(mut commands: Commands, mine: Query<Entity, (Added<Controlled>, With<PlayerId>)>) {
    for entity in &mine {
        commands.entity(entity).insert((
            ActionState::<PlayerInput>::default(),
            InputMarker::<PlayerInput>::default(),
            InputBuffer::<ActionState<PlayerInput>, PlayerInput>::default(),
            // A body avian owns, for the same reason a remote player needs one:
            // a replicated `Position` on an entity with no rigid body is not
            // synced, it is *overwritten* from a `Transform` nobody maintains.
            // The server's copy of you flipped between where the server had put
            // it and the world origin, every other frame.
            avian3d::prelude::RigidBody::Kinematic,
        ));
    }
}

/// How far the body you steer may be from the server's copy of it before it is
/// put back on top of it.
///
/// Generous, because the two are not meant to be identical and cannot be: the
/// server is behind whatever you last pressed, and the body you steer is partly
/// walked by mocap root motion during a turn clip, which the server has no
/// notion of. A client circling continuously measures about 3.8 m of it, and it
/// is steady -- it does not grow.
/// What it is not allowed to be is a different place -- you spawn at the origin
/// and the server spawns you on a ring, and without this the two never met at
/// all: everyone else watched a copy of you walking a parallel world.
const BODY_SNAP: f32 = 8.0;

/// Keep the body you steer and the body everyone else sees in the same place.
///
/// A snap, not a pull. A pull would fight the player for the whole time it was
/// closing a gap, and the ordinary gap -- a fraction of a second of travel --
/// is one nobody can see on someone else's screen anyway. What is worth fixing
/// is the case where the two are somewhere else entirely, which is the join
/// itself and anything that has since gone wrong.
///
/// Height comes along with it: both halves sample the same terrain, so the
/// server's answer is the ground here too.
/// The body a player steers, which is the one that gets moved.
type LocalBody<'w, 's> = Query<
    'w,
    's,
    (&'static mut Position, &'static mut Transform),
    (With<Player>, Without<Controlled>),
>;

fn take_control_of_the_body(
    ghost: Query<&Position, (With<Controlled>, With<PlayerId>)>,
    mut local: LocalBody,
) {
    let (Ok(ghost), Ok((mut at, mut transform))) = (ghost.single(), local.single_mut()) else {
        return;
    };
    if ghost.0.distance(at.0) <= BODY_SNAP {
        return;
    }
    info!(
        "[mmorpg/net] putting your body back where the server has it ({:.0} m out)",
        ghost.0.distance(at.0)
    );
    // Both, and this is not belt and braces: avian syncs `Transform` back onto
    // `Position` for a body whose transform was written, so a `Position` moved
    // on its own is undone on the next sync and the snap repeats every frame
    // forever -- which is exactly what it did.
    at.0 = ghost.0;
    transform.translation = ghost.0;
}

/// Give every replicated player the same body the local player has.
///
/// Not a capsule any more. Everything that animates a character -- the gait
/// ladder, the baked pose playback, the foot solver -- reads velocity, ground
/// contact and intent off the entity and never asks who is steering, so a
/// replicated player only has to be marked a [`Puppet`](super::character::Puppet)
/// and the whole stack follows. `puppet_character` is the entire difference
/// between a local body and this one.
///
/// The outfit comes off the wire, so every viewer dresses a player the same
/// way and -- with [`wear_what_the_server_says`] -- so does that player.
///
/// `Without<Controlled>` leaves your own character alone. The server spawns one
/// entity per player and replicates all of them back, this one included, so
/// without the filter every player would walk around inside a copy of
/// themselves.
fn give_remote_players_a_rig(
    mut commands: Commands,
    arrivals: Query<(Entity, &PlayerName, &PlayerId, &Guest, Option<&Outfit>), JustArrived>,
) {
    for (entity, name, id, guest, outfit) in &arrivals {
        puppet_character(&mut commands, entity);
        // The server's answer if it has arrived, and the old guess if it has
        // not -- the two are replicated together, so the fallback is for a
        // server that predates the outfit rather than for a slow packet.
        let worn = outfit.map_or(id.0 as usize, |outfit| outfit.0 as usize);
        commands
            .entity(entity)
            .insert(Wardrobe(wardrobe::nth(worn)));
        info!(
            "[mmorpg/net] {} joined{}",
            name.0,
            if guest.0 { " (guest)" } else { "" }
        );
    }
}

/// Hand the fight over, and take it back.
///
/// Tied to the link rather than set once on connect: a session that drops goes
/// back to resolving its own swings, because the alternative is a player whose
/// abilities silently stop working while the world still looks playable.
fn hand_the_fight_to_the_server(session: Res<Session>, mut remote: ResMut<ServerResolves>) {
    let playing = session.link == Link::Playing;
    if remote.0 != playing {
        remote.0 = playing;
        info!(
            "[mmorpg/net] combat is now resolved {}",
            if playing { "by the server" } else { "locally" }
        );
    }
}

/// An NPC this client has not drawn yet.
type NpcArrived = (Added<NpcId>, Without<Controlled>);

/// Give every replicated NPC the body a local dummy used to have.
///
/// The same treatment a remote player gets, and for the same reason: nothing in
/// the animation stack asks who is steering, so a body marked a `Puppet` and
/// dressed is a body that walks. What it does *not* get is an `AbilityBar` --
/// this client does not resolve what a dummy does, it watches it.
///
/// A `Combatant` it does get, seeded from the replicated health, because that
/// is what the nameplate, the target ring and Tab all read. It is a view of the
/// server's number rather than a second opinion about it: only
/// [`mirror_replicated_health`] ever writes to it.
fn give_replicated_npcs_a_body(
    mut commands: Commands,
    arrivals: Query<(Entity, &NpcId, &Health, Option<&Outfit>), NpcArrived>,
) {
    for (entity, id, health, outfit) in &arrivals {
        puppet_character(&mut commands, entity);
        let worn = outfit.map_or(id.0 as usize, |outfit| outfit.0 as usize);
        commands.entity(entity).insert((
            Wardrobe(wardrobe::nth(worn)),
            Combatant::new(i32::from(health.max), RESOURCE, dummy_stats()),
            ActiveEffects::default(),
            Target::default(),
            Faction::Hostile,
        ));
        info!("[mmorpg/net] a dummy arrived from the server");
    }
}

/// Retire the dummies this client spawned for itself.
///
/// The server sends the same three, so a client that keeps its own has every
/// dummy twice -- one that fights back and one that cannot be hurt, standing in
/// the same place. Done when the first replicated NPC arrives rather than on
/// connect, so a session that connects to a server with no NPCs in it is not
/// left with an empty clearing.
fn retire_local_dummies(
    mut commands: Commands,
    arrived: Query<(), NpcArrived>,
    local: Query<Entity, With<LocalDummy>>,
) {
    if arrived.is_empty() {
        return;
    }
    for dummy in &local {
        commands.entity(dummy).despawn();
    }
}

/// Put the server's number on the body this client draws.
///
/// Two of them, because the player's own body is not the entity the server
/// replicates: the ghost carries the health and the local body carries the
/// `Combatant` the HUD reads, so the player's own bar comes across as well as
/// everyone else's.
///
/// One-way. Nothing here ever writes back to [`Health`] -- that is the server's
/// component, and a client that edited it would be disagreeing with the only
/// copy that counts.
fn mirror_replicated_health(
    mut commands: Commands,
    wire: Query<(Entity, &Health, Option<&Controlled>), Changed<Health>>,
    mine: Query<Entity, (With<Player>, Without<Controlled>)>,
    mut bodies: Query<&mut Combatant>,
) {
    for (entity, health, controlled) in &wire {
        // Your own health arrives on the ghost and is drawn on the body.
        let body = if controlled.is_some() {
            let Ok(body) = mine.single() else {
                continue;
            };
            body
        } else {
            entity
        };

        let Ok(mut combatant) = bodies.get_mut(body) else {
            continue;
        };

        let wanted = i32::from(health.current);
        let current = combatant.health.current();
        if wanted == current {
            continue;
        }

        if wanted > current {
            if combatant.health.is_dead() {
                combatant.health.revive(wanted);
                commands.entity(body).remove::<Dead>();
            } else {
                combatant.health.heal(wanted - current);
            }
        } else {
            combatant.health.damage(current - wanted);
            if combatant.health.is_dead() {
                commands.entity(body).insert(Dead);
            }
        }
    }
}

/// The body you steer, and what it has on -- skipped while it is already being
/// dressed again.
type DressedBody<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Wardrobe),
    (With<Player>, Without<Controlled>, Without<Rewear>),
>;

/// Put your own body in the outfit the server gave it.
///
/// You are dressed before you are connected, because the world is playable
/// without a server and a character cannot wait for one. So the outfit the
/// server picks arrives after your body is already wearing something else, and
/// the body has to be built again to change it -- which is what [`Rewear`] is
/// for. It happens once, on the join.
///
/// The comparison is by name rather than by pointer: the table is static, so
/// two lookups of the same outfit are the same reference today, and a name is
/// what still means the same thing if that ever stops being true.
fn wear_what_the_server_says(
    mut commands: Commands,
    mine: Query<&Outfit, (With<Controlled>, With<PlayerId>)>,
    body: DressedBody,
) {
    let (Ok(outfit), Ok((body, worn))) = (mine.single(), body.single()) else {
        return;
    };
    let wanted = wardrobe::nth(outfit.0 as usize);
    if worn.0.name != wanted.name {
        info!("[mmorpg/net] the server has you in {}", wanted.name);
        commands.entity(body).insert(Rewear(wanted));
    }
}

/// A jump the wire has not carried yet.
///
/// `MoveIntent::jump` is an edge -- one frame of `just_pressed`, or one frame of
/// an autowalk's timer coming round -- written in `Update` at whatever rate the
/// screen refreshes. The input is sampled in `FixedPreUpdate` at 30 Hz, so most
/// of those frames are never looked at and the press falls between two samples:
/// the server saw a jump roughly never, and other players watched you walk
/// along the ground while you were in the air.
///
/// Latched rather than sampled, and cleared only when it has been sent.
#[derive(Resource, Default)]
struct Leap(bool);

/// Catch the press on the frame it happens.
fn note_jumps(mut leap: ResMut<Leap>, player: Query<(&CharMoveIntent, &Grounded), With<Player>>) {
    let Ok((intent, grounded)) = player.single() else {
        return;
    };
    // Only from the ground: a jump held down in mid-air is not a second jump
    // here either, and latching it would fire one on landing.
    if intent.jump && grounded.0 {
        leap.0 = true;
    }
}

/// Ship what the local player is trying to do, once per tick.
///
/// Taken from the character's own [`MoveIntent`](super::character::MoveIntent)
/// rather than from the keyboard, because the keyboard is not the only thing
/// that writes it: `MMORPG_AUTOWALK` drives the local character without one,
/// and reading keys here meant an autowalking client stood perfectly still on
/// every other screen -- which is also why two clients could not be pointed at
/// a server and watched without two people to hold the keys.
///
/// The wish is world-space and the wire carries keys, so it goes back as a
/// forward press along the yaw that means it. That is exact -- `to_world_dir`
/// resolves a lone `forward` to `(sin yaw, 0, -cos yaw)` -- and it keeps the
/// server's half of the protocol unchanged.
fn send_input(
    mut leap: ResMut<Leap>,
    mut pending: ResMut<PendingStrike>,
    player: Query<(&CharMoveIntent, &Grounded), With<Player>>,
    named: Query<(Option<&NpcId>, Option<&PlayerId>)>,
    mut action: Query<&mut ActionState<PlayerInput>>,
) {
    let Ok(mut action) = action.single_mut() else {
        return;
    };
    let Ok((intent, grounded)) = player.single() else {
        return;
    };

    let wish = Vec3::new(intent.wish.x, 0.0, intent.wish.z);
    let moving = wish.length_squared() > f32::EPSILON;
    let jump = core::mem::take(&mut leap.0) || (intent.jump && grounded.0);

    // Taken rather than read: a press goes out on exactly one tick. Left in
    // place it would be sent again every tick until the next press, which is a
    // player swinging forever at whatever they last clicked.
    let strike = core::mem::take(&mut pending.0).map(|(slot, target)| {
        // The target is translated out of this client's entities and into the
        // ids the wire names bodies by, because the server has never heard of
        // an `Entity` allocated here. A selection it cannot name is sent as a
        // swing at nothing rather than dropped, so the cooldown and the
        // animation still happen.
        let target = target.and_then(|target| match named.get(target) {
            Ok((Some(npc), _)) => Some(TargetId::Npc(npc.0)),
            Ok((_, Some(player))) => Some(TargetId::Player(player.0)),
            _ => None,
        });
        Strike {
            slot: slot as u8,
            target,
        }
    });

    action.0 = if moving || jump || strike.is_some() {
        PlayerInput::Move(MoveIntent {
            forward: moving,
            back: false,
            left: false,
            right: false,
            jump,
            sprint: intent.run,
            yaw: wish.x.atan2(-wish.z),
            strike,
        })
    } else {
        // Idle rather than a zeroed Move: the server stops a character on Idle,
        // and sending Move(zero) every frame a player stands still would make
        // every one of those frames a rollback candidate.
        PlayerInput::Idle
    };
}
