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
use lightyear::input::native::prelude::ActionState;
use lightyear::prelude::client::ClientPlugins;
use lightyear::prelude::{Connected, Controlled, Disconnected};
use mmorpg_net::{Guest, MoveIntent, PlayerInput, PlayerName, TICK_HZ};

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

/// How far apart a remote player's capsule stands from the ground plane.
const REMOTE_CAPSULE_HALF_HEIGHT: f32 = 0.55;
const REMOTE_CAPSULE_RADIUS: f32 = 0.35;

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
        app.init_resource::<Session>();
        app.add_systems(Startup, open_session);
        app.add_observer(note_connected);
        app.add_observer(note_disconnected);
        app.add_systems(
            Update,
            (
                connect_when_token_arrives,
                retry_when_due,
                give_remote_players_a_body,
                send_input,
            ),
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

/// Give every replicated player something visible.
///
/// A capsule, not the full character rig: the rig is driven by the local
/// animation and IK systems, and pointing those at a replicated transform is its
/// own piece of work. A capsule with a name over it is enough to see that two
/// people are in the same world, which is what a playtest is asking.
///
/// `Without<Controlled>` leaves your own character alone. The server spawns one
/// entity per player and replicates all of them back, this one included, so
/// without the filter every player would walk around inside a capsule of
/// themselves.
fn give_remote_players_a_body(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    arrivals: Query<(Entity, &PlayerName, &Guest), JustArrived>,
) {
    for (entity, name, guest) in &arrivals {
        // Guests are tinted so a playtest can tell at a glance who is signed in.
        let colour = if guest.0 {
            Color::srgb(0.55, 0.62, 0.78)
        } else {
            Color::srgb(0.86, 0.72, 0.36)
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Capsule3d::new(
                REMOTE_CAPSULE_RADIUS,
                REMOTE_CAPSULE_HALF_HEIGHT * 2.0,
            ))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: colour,
                perceptual_roughness: 0.9,
                ..default()
            })),
            Visibility::default(),
        ));
        info!("[mmorpg/net] {} joined", name.0);
    }
}

/// Ship the keys being held, once per tick.
///
/// The camera's yaw travels with them: the server resolves `forward` into world
/// space and has no other way to know which way the player is looking.
fn send_input(
    keys: Res<ButtonInput<KeyCode>>,
    camera: Query<&Transform, With<Camera3d>>,
    mut action: Query<&mut ActionState<PlayerInput>>,
) {
    let Ok(mut action) = action.single_mut() else {
        return;
    };
    let yaw = camera
        .single()
        .map(|t| t.rotation.to_euler(EulerRot::YXZ).0)
        .unwrap_or(0.0);

    let intent = MoveIntent {
        forward: keys.pressed(KeyCode::KeyW),
        back: keys.pressed(KeyCode::KeyS),
        left: keys.pressed(KeyCode::KeyA),
        right: keys.pressed(KeyCode::KeyD),
        jump: keys.pressed(KeyCode::Space),
        sprint: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        yaw,
    };

    action.0 = if intent.forward || intent.back || intent.left || intent.right || intent.jump {
        PlayerInput::Move(intent)
    } else {
        // Idle rather than a zeroed Move: the server stops a character on Idle,
        // and sending Move(zero) every frame a player stands still would make
        // every one of those frames a rollback candidate.
        PlayerInput::Idle
    };
}
