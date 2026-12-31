//! Waits for [`super::admission`] to produce an `Authentication`, then opens
//! the socket and asks for a character. A socket that drops, or never opens,
//! is torn down and admission starts over after a [`backoff`].

#[cfg(not(target_arch = "wasm32"))]
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use lightyear::prelude::client::InputDelayConfig;
use lightyear::prelude::client::{ClientPlugins, NetcodeClient, NetcodeConfig};
use lightyear::prelude::*;
use mmorpg_net::{GameChannel, JoinAccepted, JoinRequest, TICK_HZ};

use super::admission::Admitted;
use super::status::{Rotating, Status, Tries, Updating, wait};

const DEFAULT_SERVER: &str = "127.0.0.1:5010";

/// Seconds from opening the socket to being handed a body. A websocket that
/// never links leaves netcode waiting forever without one.
const JOIN_WITHIN: f64 = 15.0;

/// Read from the page because a tab has no environment and a compiled-in
/// address would need a rebuild to change.
#[cfg(target_arch = "wasm32")]
const SERVER_META: &str = "rareicon:server-url";

/// A resource so a login screen can write it before the connection is made.
#[derive(Resource, Debug, Clone)]
pub struct ServerEndpoint {
    pub addr: SocketAddr,
    /// Ignored once tokens are minted server-side.
    pub client_id: u64,
}

impl Default for ServerEndpoint {
    fn default() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let raw = std::env::var("RAREICON_SERVER").unwrap_or_else(|_| DEFAULT_SERVER.to_string());
        // The browser dials [`websocket_url`]; netcode still wants an address,
        // and against a deployed server the signed token's one wins anyway.
        #[cfg(target_arch = "wasm32")]
        let raw = DEFAULT_SERVER.to_string();

        let addr = raw
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("RAREICON_SERVER is not an address: {raw:?}"));

        Self {
            addr,
            client_id: fresh_id(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fresh_id() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or(1)
}

/// `SystemTime::now` compiles on `wasm32-unknown-unknown` but panics at runtime.
#[cfg(target_arch = "wasm32")]
fn fresh_id() -> u64 {
    // Two tabs in the same millisecond would collide; tolerable because every
    // deployment mints ids server-side.
    (js_sys::Date::now() * 1_000.0) as u64
}

/// Also decides whether to play online at all; see [`super::wanted`]. The tag
/// carries the scheme, an https page not opening `ws://`. Deliberately no
/// fallback to the address bar, which dials the site's own dev server.
#[cfg(target_arch = "wasm32")]
pub(super) fn server_meta() -> Option<String> {
    crate::page::meta(SERVER_META)
}

#[cfg(target_arch = "wasm32")]
fn websocket_url() -> String {
    // `wanted` gated plugin registration on this, so a miss is a bug there.
    server_meta().expect("the page named no server, so nothing should have connected")
}

pub struct ConnectPlugin;

impl Plugin for ConnectPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, name_the_player);
        app.init_resource::<ServerEndpoint>()
            .add_plugins(super::admission::AdmissionPlugin)
            // Not `Startup`: the credential may still be in flight on the first frame.
            .add_systems(
                Update,
                (
                    connect.run_if(not(resource_exists::<Opened>)),
                    say_hello.run_if(not(resource_exists::<Greeted>)),
                    on_accepted,
                    watch,
                )
                    .chain()
                    .after(super::admission::AdmissionSystems)
                    .run_if(
                        in_state(crate::front::Way::Realm).and_then(crate::world::ground_ready),
                    ),
            );
        #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
        app.add_systems(
            Update,
            (
                super::lobby::dial.run_if(not(resource_exists::<Opened>)),
                say_hello.run_if(not(resource_exists::<Greeted>)),
                on_accepted,
                watch,
            )
                .chain()
                .run_if(in_state(crate::front::Way::Lobby).and_then(crate::world::ground_ready)),
        );
    }
}

/// lightyear's client half, for a client that dials and for one that hosts.
/// Order matters (plugins, protocol, client entity) and is only checked at
/// runtime; `between` is where a host puts the server's group, before the
/// protocol.
pub(super) fn client(app: &mut App, between: impl FnOnce(&mut App, Duration)) {
    let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));

    app.add_plugins(ClientPlugins {
        tick_duration: tick,
    });
    between(app, tick);
    // `PredictionPlugin` does not insert this itself; without it no
    // `Predicted` entity is created and no input is ever sent.
    app.insert_resource(PredictionManager::default())
        .insert_resource(timeline_config())
        .insert_resource(interpolation_config())
        .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
        .add_systems(Update, revisit_input_delay.run_if(on_timer(REVISIT)));
}

/// How much of the link is covered by holding this client's input back, and
/// how much by prediction. Spelled out because `balanced()` caps prediction
/// at seven ticks, past which every rollback is refused and a body cannot be
/// steered; twenty is lightyear's own limit, 666 ms of round trip.
///
/// A function because [`revisit_input_delay`] needs it again and lightyear's
/// own is not `Clone`.
fn timeline_config() -> InputTimelineConfig {
    InputTimelineConfig::default().with_input_delay(InputDelayConfig {
        minimum_input_delay_ticks: 0,
        maximum_input_delay_before_prediction: delay_cap(),
        maximum_predicted_ticks: 20,
    })
}

/// Ticks of its own input this client holds back before it predicts. The
/// slide a player feels on a stop is this many ticks of walking: measured at
/// 254 ms, nought slid least (2 px) and corrected least (4.6 px). `?delay=N`
/// in the browser, `RAREICON_DELAY` at a terminal.
const DELAY_CAP: u16 = 0;

fn delay_cap() -> u16 {
    crate::dev::asked("delay")
        .and_then(|value| value.parse().ok())
        .unwrap_or(DELAY_CAP)
}

/// How far behind the server another body is drawn, so there is always a next
/// update to glide toward. A browser's socket is TCP, whose late packets land
/// in clumps the ping jitter does not see. A floor, so a bad link still
/// widens it.
const INTERPOLATION_FLOOR: Duration = mmorpg_net::dim2::DRAWN_LATE;

/// `?interp=<ms>` in the browser, `RAREICON_INTERP` at a terminal, so the
/// trade can be felt side by side rather than argued.
fn interpolation_config() -> InterpolationConfig {
    InterpolationConfig::default().with_min_delay(interpolation_floor(crate::dev::asked("interp")))
}

fn interpolation_floor(asked: Option<String>) -> Duration {
    asked
        .and_then(|value| value.parse().ok())
        .map_or(INTERPOLATION_FLOOR, Duration::from_millis)
}

/// How often the delay above is asked to be recomputed.
const REVISIT: Duration = Duration::from_secs(1);

/// Reinserts the config, which is lightyear's own trigger for working out the
/// input delay again: in a browser its first pings are measured while the
/// main thread is stalled, and it would keep that figure for the session.
/// Measured by `apps/rareicon/web/e2e/e2e/netplay.spec.ts`.
fn revisit_input_delay(mut commands: Commands) {
    commands.insert_resource(timeline_config());
}

/// Not named `Connected`: that would shadow lightyear's component and make
/// `With<Connected>` in [`say_hello`] silently match nothing.
#[derive(Resource)]
pub(super) struct Opened {
    client: Entity,
    since: f64,
    /// A new client is `Disconnected` until its `Connect` lands, which is not
    /// a drop; [`watch`] skips the frame it was opened on.
    fresh: bool,
}

/// A client of a server that is not in this process, whose token runs out.
pub(super) fn remote_client(auth: Authentication) -> NetcodeClient {
    NetcodeClient::new(auth, NetcodeConfig::default()).expect("could not build the netcode client")
}

fn connect(
    endpoint: Res<ServerEndpoint>,
    admitted: Option<Res<Admitted>>,
    time: Res<Time<Real>>,
    mut status: ResMut<Status>,
    mut commands: Commands,
) {
    let Some(admitted) = admitted else {
        return;
    };
    let auth = admitted.auth.clone();
    // Spent: a token is good for one connection, and a retry asks for another.
    commands.remove_resource::<Admitted>();

    let mut client = commands.spawn((
        Name::from("server"),
        remote_client(auth),
        ReplicationReceiver,
        PeerAddr(endpoint.addr),
    ));

    // A browser has no UDP API, so it takes the WebSocket the server also
    // listens on.
    #[cfg(not(target_arch = "wasm32"))]
    {
        client.insert((
            UdpIo::default(),
            // `UdpIo` refuses to start without a local address; port zero so two
            // clients can run on one machine.
            LocalAddr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))),
        ));
        info!("connecting to {}", endpoint.addr);
    }
    #[cfg(target_arch = "wasm32")]
    {
        use lightyear::prelude::client::WebSocketClientIo;

        // The deployed server is behind an ingress path, which a `SocketAddr`
        // cannot express.
        let url = websocket_url();
        info!("connecting to {url}");
        client.insert(WebSocketClientIo::from_url(Default::default(), url));
    }

    let client = client.id();
    commands.trigger(Connect { entity: client });
    commands.insert_resource(Opened {
        client,
        since: time.elapsed_secs_f64(),
        fresh: true,
    });
    *status = Status::Dialing;
}

#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
impl Opened {
    pub(super) fn new(client: Entity, since: f64) -> Self {
        Self {
            client,
            since,
            fresh: true,
        }
    }
}

#[derive(Resource)]
pub(super) struct Greeted;

/// A polling system, not an observer on `Add, Connected`: the observer can fire
/// before lightyear adds the `MessageSender`, and that miss is silent and
/// permanent.
pub(super) fn say_hello(
    mut senders: Query<&mut MessageSender<JoinRequest>, With<Connected>>,
    mut commands: Commands,
) {
    let Ok(mut sender) = senders.single_mut() else {
        return;
    };

    sender.send::<GameChannel>(JoinRequest);
    commands.insert_resource(Greeted);
}

/// Lets `net::bodies` tell our own body apart; nothing on the wire says so.
#[derive(Resource, Debug, Clone)]
pub struct Me(pub JoinAccepted);

/// Who a villager's `{{player}}` is: the name the server settled on, not
/// "traveller".
fn name_the_player(me: Option<Res<Me>>, talk: Option<ResMut<crate::ui::converse::Conversation>>) {
    if let (Some(me), Some(mut talk)) = (me, talk)
        && me.is_changed()
    {
        talk.name_player(&me.0.name);
    }
}

pub(super) fn on_accepted(
    mut receivers: Query<&mut MessageReceiver<JoinAccepted>>,
    mut status: ResMut<Status>,
    mut tries: ResMut<Tries>,
    mut commands: Commands,
) {
    for mut receiver in receivers.iter_mut() {
        for accepted in receiver.receive() {
            info!("joined as {} ({})", accepted.name, accepted.player_id);
            commands.insert_resource(Me(accepted));
            commands.remove_resource::<Rotating>();
            *status = Status::Joined;
            tries.0 = 0;
        }
    }
}

/// Polled rather than observed so a drop between two frames, or a client that
/// never leaves `Connecting`, is still seen.
fn watch(
    time: Res<Time<Real>>,
    opened: Option<ResMut<Opened>>,
    clients: Query<Has<Disconnected>>,
    mut status: ResMut<Status>,
    mut tries: ResMut<Tries>,
    updating: Option<Res<Updating>>,
    rotating: Option<Res<Rotating>>,
    leftovers: Query<Entity, Or<(With<Replicated>, With<Predicted>, With<Interpolated>)>>,
    mut commands: Commands,
) {
    let Some(mut opened) = opened else {
        return;
    };
    if opened.fresh {
        opened.fresh = false;
        return;
    }

    let now = time.elapsed_secs_f64();
    let joined = *status == Status::Joined;
    let rotating = rotating.is_some() || updating.is_some();
    let why = match clients.get(opened.client) {
        Ok(false) if joined || now - opened.since < JOIN_WITHIN => return,
        _ if rotating => crate::i18n::keys::net::why::UPDATING,
        Ok(false) => crate::i18n::keys::net::why::NOT_LET_IN,
        _ if joined => crate::i18n::keys::net::why::LOST,
        _ => crate::i18n::keys::net::why::UNREACHABLE,
    };
    warn!("{why}; trying again");

    hang_up(&mut commands, opened.client, &leftovers);
    if rotating {
        commands.insert_resource(Rotating);
    }
    tries.0 += 1;
    *status = Status::Waiting {
        until: now + wait(tries.0, rotating),
        why,
    };
}

/// Play left for the menu: every link this end holds is hung up, whichever
/// way dialled it, and the next way starts from nothing tried.
pub(super) fn leave(
    clients: Query<Entity, With<Client>>,
    leftovers: Query<Entity, Or<(With<Replicated>, With<Predicted>, With<Interpolated>)>>,
    mut status: ResMut<Status>,
    mut tries: ResMut<Tries>,
    mut commands: Commands,
) {
    for client in &clients {
        hang_up(&mut commands, client, &leftovers);
    }
    commands.remove_resource::<Rotating>();
    *status = Status::Asking;
    tries.0 = 0;
}

/// The sweep backs up lightyear's own cleanup on losing `Connected`: a body
/// left behind would stand beside its own twin after the rejoin.
fn hang_up(
    commands: &mut Commands,
    client: Entity,
    leftovers: &Query<Entity, Or<(With<Replicated>, With<Predicted>, With<Interpolated>)>>,
) {
    commands.entity(client).try_despawn();
    for entity in leftovers.iter() {
        commands.entity(entity).try_despawn();
    }
    commands.remove_resource::<Opened>();
    commands.remove_resource::<Greeted>();
    commands.remove_resource::<Me>();
    commands.remove_resource::<Admitted>();
    commands.remove_resource::<Updating>();
    // Its rollback bookkeeping counts ticks of a session that is gone.
    commands.insert_resource(PredictionManager::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interpolation_floor_is_asked_in_milliseconds_or_left_alone() {
        assert_eq!(interpolation_floor(None), INTERPOLATION_FLOOR);
        assert_eq!(
            interpolation_floor(Some("150".into())),
            Duration::from_millis(150)
        );
        assert_eq!(
            interpolation_floor(Some("soon".into())),
            INTERPOLATION_FLOOR,
            "a value that is not a number falls back rather than to nothing"
        );
    }

    fn dialled() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Status::Dialing)
            .init_resource::<Tries>()
            .add_systems(Update, watch);
        let client = app.world_mut().spawn_empty().id();
        app.insert_resource(Opened {
            client,
            since: 0.0,
            fresh: false,
        });
        (app, client)
    }

    #[test]
    fn a_client_on_its_way_is_left_alone() {
        let (mut app, client) = dialled();
        app.update();

        assert!(app.world().get_entity(client).is_ok());
        assert_eq!(*app.world().resource::<Status>(), Status::Dialing);
    }

    #[test]
    fn a_drop_clears_the_session_and_waits_to_retry() {
        let (mut app, client) = dialled();
        let body = app.world_mut().spawn(Replicated).id();
        app.world_mut()
            .entity_mut(client)
            .insert(Disconnected::default());
        app.insert_resource(Greeted);
        app.insert_resource(Me(JoinAccepted {
            player_id: 7,
            name: "guest".into(),
            guest: true,
        }));
        app.insert_resource(Status::Joined);

        app.update();

        let world = app.world();
        assert!(world.get_entity(client).is_err(), "the dead client stayed");
        assert!(
            world.get_entity(body).is_err(),
            "a body from the last session stayed"
        );
        for gone in [
            world.contains_resource::<Opened>(),
            world.contains_resource::<Greeted>(),
            world.contains_resource::<Me>(),
        ] {
            assert!(!gone, "a resource from the last session stayed");
        }
        assert_eq!(world.resource::<Tries>().0, 1);
        assert!(matches!(
            world.resource::<Status>(),
            Status::Waiting { why, .. } if *why == crate::i18n::keys::net::why::LOST
        ));
    }

    #[test]
    fn a_drop_after_an_update_notice_is_waited_out_as_a_rotation() {
        let (mut app, client) = dialled();
        app.world_mut()
            .entity_mut(client)
            .insert(Disconnected::default());
        app.insert_resource(Status::Joined);
        app.insert_resource(Updating { closes_at: 0.0 });
        app.world_mut().resource_mut::<Tries>().0 = 8;

        app.update();

        let world = app.world();
        assert!(
            !world.contains_resource::<Updating>(),
            "the notice outlived its link"
        );
        assert!(world.contains_resource::<Rotating>());
        assert!(matches!(
            world.resource::<Status>(),
            Status::Waiting { why, until }
                if *why == crate::i18n::keys::net::why::UPDATING && *until <= 3.5
        ));
    }

    #[test]
    fn a_client_that_never_joins_is_given_up_on() {
        let (mut app, client) = dialled();
        app.world_mut().resource_mut::<Opened>().since = -JOIN_WITHIN - 1.0;

        app.update();

        assert!(app.world().get_entity(client).is_err());
        assert!(matches!(
            app.world().resource::<Status>(),
            Status::Waiting { .. }
        ));
    }

    #[test]
    fn the_first_frame_of_a_new_client_is_not_a_drop() {
        let (mut app, client) = dialled();
        app.world_mut()
            .entity_mut(client)
            .insert(Disconnected::default());
        app.world_mut().resource_mut::<Opened>().fresh = true;

        app.update();

        assert!(app.world().get_entity(client).is_ok());
    }
}
