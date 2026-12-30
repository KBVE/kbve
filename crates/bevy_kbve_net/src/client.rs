//! Client-side transport and connection lifecycle.
//!
//! Follows lightyear's example pattern: spawn a [`GameClient`] entity with a
//! [`ClientTransport`] variant, and the `on_add` hook inserts the correct
//! `NetcodeClient` + IO component. The game never imports lightyear transport
//! types directly.
//!
//! # Usage
//!
//! ```ignore
//! let entity = commands.spawn(GameClient {
//!     transport: ClientTransport::WebSocket {
//!         url: "wss://example.com/ws".into(),
//!     },
//!     token_bytes: token,
//! }).id();
//! ```
//!
//! The `on_add` hook handles the rest — inserts `NetcodeClient` + IO component
//! and triggers `Connect`. If the connection fails, the game observes
//! `Disconnected` and decides what to do (retry with a different transport,
//! return to title screen, etc.). **No fallback logic lives in this crate.**

use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use lightyear::netcode::ConnectToken;
use lightyear::netcode::NetcodeClient;
use lightyear::netcode::client_plugin::NetcodeConfig;
use lightyear::prelude::client::*;
use lightyear::prelude::*;

/// Transport selection — one variant per connection attempt.
/// Mirrors lightyear's `ClientTransports` enum from the examples.
/// Each variant maps 1:1 to a lightyear IO component.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ClientTransport {
    /// Connect via UDP (native only — not available on WASM).
    /// Uses `PeerAddr` on the entity to find the server.
    #[cfg(not(target_family = "wasm"))]
    Udp,
    /// Connect via WebSocket (works on all platforms).
    WebSocket { url: String },
    /// Connect via WebTransport (QUIC).
    WebTransport {
        url: String,
        /// SHA-256 cert digest (hex). Empty for CA-signed ("trusted") certs.
        cert_digest: String,
        /// "trusted" (CA-signed, no pinning) or "self-signed" (hash pinning).
        cert_type: String,
    },
}

/// Spawn this component on an entity to connect to a game server.
///
/// The `on_add` hook reads the transport + token, inserts the correct
/// lightyear `NetcodeClient` + IO component, then triggers `Connect`.
/// Follows the exact pattern from lightyear's `ExampleClient`.
///
/// If the connection fails (Disconnected/Unlinked), the **game** is
/// responsible for deciding what to do — despawn the entity and spawn a
/// new `GameClient` with a different transport, return to the title
/// screen, etc. This crate does not own fallback logic because the
/// server keeps entity IDs isolated per transport.
#[derive(Component)]
#[component(on_add = GameClient::on_add)]
pub struct GameClient {
    pub transport: ClientTransport,
    pub token_bytes: [u8; 2048],
}

impl GameClient {
    fn on_add(mut world: DeferredWorld, context: HookContext) {
        let entity = context.entity;
        world.commands().queue(move |world: &mut World| {
            let mut entity_mut = world.entity_mut(entity);
            let Some(settings) = entity_mut.take::<GameClient>() else {
                return;
            };

            // Parse token + create NetcodeClient (shared across all transports)
            let token = match ConnectToken::try_from_bytes(&settings.token_bytes) {
                Ok(t) => t,
                Err(e) => {
                    error!("[GameClient] invalid ConnectToken: {e}");
                    return;
                }
            };
            let netcode =
                match NetcodeClient::new(Authentication::Token(token), NetcodeConfig::default()) {
                    Ok(n) => n,
                    Err(e) => {
                        error!("[GameClient] NetcodeClient init failed: {e}");
                        return;
                    }
                };

            // Insert shared components.
            //
            // `Client` is not decoration: `lightyear_sync` hangs the
            // `RemoteTimeline` off it, and without a remote timeline the
            // connection never synchronises -- every `Ping` the server sends
            // arrives as "Unhandled messages", and every system gated on a
            // synced timeline silently does nothing. Replication still flows,
            // which is what made it look like a working connection, but inputs
            // are buffered and sent only while synced, so no client input ever
            // left the machine.
            //
            // `PingManager` is what answers the pings that synchronise it. The
            // server gets one for free on every `ClientOf`; lightyear has no
            // equivalent hook on the client side and says so in its own source
            // -- it "hopes" the app adds one to whatever carries the transport.
            entity_mut.insert((netcode, ReplicationReceiver, Client, PingManager::default()));

            // Insert transport-specific IO component — one match arm per
            // transport, each inserts exactly one IO component.
            match settings.transport {
                #[cfg(not(target_family = "wasm"))]
                ClientTransport::Udp => {
                    info!("[GameClient] UDP (uses PeerAddr for server address)");
                    entity_mut.insert(UdpIo::default());
                }
                ClientTransport::WebTransport {
                    url,
                    cert_digest,
                    cert_type,
                } => {
                    use lightyear::webtransport::prelude::client::*;

                    let is_trusted = cert_type == "trusted";
                    let digest = if is_trusted {
                        String::new()
                    } else {
                        cert_digest
                    };

                    let addr_str = url
                        .trim_start_matches("https://")
                        .trim_start_matches("http://");

                    let server_addr: std::net::SocketAddr =
                        if let Ok(addr) = addr_str.parse::<std::net::SocketAddr>() {
                            addr
                        } else {
                            #[cfg(not(target_family = "wasm"))]
                            {
                                use std::net::ToSocketAddrs;
                                addr_str
                                    .to_socket_addrs()
                                    .ok()
                                    .and_then(|mut addrs| addrs.find(|a| a.is_ipv4()))
                                    .unwrap_or_else(|| "127.0.0.1:5001".parse().unwrap())
                            }
                            #[cfg(target_family = "wasm")]
                            {
                                let port = addr_str
                                    .rsplit(':')
                                    .next()
                                    .and_then(|p| p.parse::<u16>().ok())
                                    .unwrap_or(5001);
                                std::net::SocketAddr::new(
                                    std::net::IpAddr::V4(std::net::Ipv4Addr::new(0, 0, 0, 0)),
                                    port,
                                )
                            }
                        };

                    info!(
                        "[GameClient] WebTransport → {url} (cert={cert_type}, addr={server_addr})"
                    );
                    entity_mut.insert((
                        PeerAddr(server_addr),
                        WebTransportClientIo {
                            certificate_digest: digest,
                            target: None,
                        },
                    ));

                    #[cfg(target_family = "wasm")]
                    {
                        let full_url = if url.starts_with("https://") {
                            url
                        } else {
                            format!("https://{url}")
                        };
                        entity_mut.insert(WtHostnameUrl(full_url));
                    }
                }
                ClientTransport::WebSocket { url } => {
                    info!("[GameClient] WebSocket → {url}");

                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        use lightyear::websocket::prelude::client::*;

                        let ws_config = ClientConfig::builder().with_no_cert_validation();
                        entity_mut.insert(WebSocketClientIo::from_url(ws_config, url));
                    }

                    // Not aeronet's WebSocket io, which does not work in a
                    // browser: its send loop is spawned with `spawn_local` and
                    // never polled by bevy's schedule, so packets queue in the
                    // transport and not one byte reaches the socket. The
                    // failure is quiet and looks like a network fault -- the
                    // browser opens the connection, netcode's request times
                    // out, the client retries and eventually gives up offline.
                    //
                    // `wasm_ws` drives `web_sys::WebSocket` from the schedule
                    // instead, so the send is an ordinary system rather than a
                    // task waiting for an executor that never runs it.
                    #[cfg(target_arch = "wasm32")]
                    match crate::wasm_ws::open_wasm_ws(&url) {
                        Ok(socket) => {
                            entity_mut.insert((Link::default(), socket, Linking));
                        }
                        Err(e) => {
                            error!("[GameClient] WebSocket open failed: {e:?}");
                            return;
                        }
                    }
                }
            }

            // Trigger the connection — same as examples
            world.trigger(Connect { entity });
            info!("[GameClient] Connect triggered for entity {entity:?}");
        });
    }
}

/// On WASM, stores the original hostname-based WebTransport URL so our
/// `wasm_wt_hostname_link` observer can connect to the hostname instead
/// of the IP that `PeerAddr` holds.
#[cfg(target_family = "wasm")]
#[derive(Component, Clone, Debug)]
pub struct WtHostnameUrl(pub String);

/// Marker: a connection attempt has begun (Connecting was reached).
/// Distinguishes "initial Disconnected from #[require]" vs "real disconnect".
#[derive(Component)]
pub struct ConnectionAttempted;

/// Timestamp when the connection attempt started (for handshake timeout).
/// Uses `Time::elapsed_secs_f64()` instead of `Instant` (WASM-safe).
#[derive(Component)]
pub struct HandshakeStartedAt(pub f64);

/// Marker: the client reached Connected at least once.
#[derive(Component)]
pub struct WasConnected;

/// Marker: entity should be despawned next frame (deferred cleanup).
#[derive(Component)]
pub struct PendingDespawn;

/// Maximum seconds to wait for the netcode handshake before aborting.
pub const HANDSHAKE_TIMEOUT_SECS: f64 = 10.0;

/// Linking started.
pub fn on_linking(trigger: On<Add, Linking>) {
    info!(
        "[net][link] LINKING — entity {:?} transport connection starting",
        trigger.entity
    );
}

/// Connection established — mark entity so we can distinguish real
/// disconnects from the initial Disconnected state.
pub fn on_connected(trigger: On<Add, Connected>, mut commands: Commands) {
    let entity = trigger.entity;
    commands.entity(entity).insert(WasConnected);
    info!("[net][lifecycle] CONNECTED — entity {entity:?} fully connected!");
}

/// Connecting started — record attempt time for handshake timeout.
pub fn on_connecting(trigger: On<Add, Connecting>, mut commands: Commands, time: Res<Time>) {
    let entity = trigger.entity;
    commands.entity(entity).insert((
        ConnectionAttempted,
        HandshakeStartedAt(time.elapsed_secs_f64()),
    ));
    info!("[net][lifecycle] CONNECTING — entity {entity:?} lightyear handshake in progress");
}

/// Link layer failed or closed.
pub fn on_unlinked(trigger: On<Add, Unlinked>) {
    warn!(
        "[net][link] UNLINKED — entity {:?} transport failed or closed",
        trigger.entity
    );
}

/// Handshake timeout — abort if netcode doesn't complete in time.
/// WASM-only: intercepts LinkStart for WebTransport entities that have a
/// `WtHostnameUrl`. Connects to the hostname URL instead of the IP from
/// PeerAddr. Inserts `Linking` so lightyear's default WT observer won't fire.
#[cfg(target_family = "wasm")]
pub fn wasm_wt_hostname_link(
    trigger: On<LinkStart>,
    query: Query<
        (
            Entity,
            &lightyear::webtransport::prelude::client::WebTransportClientIo,
            &WtHostnameUrl,
        ),
        (Without<Linking>, Without<Linked>),
    >,
    mut commands: Commands,
) {
    let Ok((entity, client, hostname_url)) = query.get(trigger.entity) else {
        return;
    };

    let digest = client.certificate_digest.clone();
    let url = hostname_url.0.clone();

    info!("[GameClient] WASM WT hostname override → {url}");

    commands.queue(move |world: &mut World| {
        use aeronet_webtransport::client::{ClientConfig, WebTransportClient};
        use aeronet_webtransport::xwt_web::{CertificateHash, HashAlgorithm};
        use lightyear_aeronet::AeronetLinkOf;

        let server_certificate_hashes = if digest.is_empty() {
            Vec::new()
        } else {
            let hash: Vec<u8> = (0..digest.len())
                .step_by(2)
                .filter_map(|i| u8::from_str_radix(&digest[i..i + 2], 16).ok())
                .collect();
            vec![CertificateHash {
                algorithm: HashAlgorithm::Sha256,
                value: hash,
            }]
        };

        let config = ClientConfig {
            server_certificate_hashes,
            ..Default::default()
        };

        let entity_mut = world.spawn((AeronetLinkOf(entity), Name::from("WebTransportClient")));
        WebTransportClient::connect(config, url).apply(entity_mut);
    });

    // Insert Linking AND remove WebTransportClientIo so lightyear's
    // default WT observer (which queries &WebTransportClientIo) won't
    // also fire and create a duplicate connection to the wrong URL.
    commands
        .entity(entity)
        .insert(Linking)
        .remove::<lightyear::webtransport::prelude::client::WebTransportClientIo>();
}

#[allow(clippy::type_complexity)]
pub fn check_handshake_timeout(
    mut commands: Commands,
    time: Res<Time>,
    query: Query<(Entity, &HandshakeStartedAt), (With<Connecting>, Without<Connected>)>,
) {
    for (entity, started) in &query {
        let elapsed = time.elapsed_secs_f64() - started.0;
        if elapsed >= HANDSHAKE_TIMEOUT_SECS {
            warn!("[net] handshake timeout after {elapsed:.1}s — aborting entity {entity:?}");
            commands.entity(entity).insert(PendingDespawn);
        }
    }
}

/// Deferred cleanup: despawn PendingDespawn entities after one frame so
/// lightyear's deferred commands have time to flush.
pub fn cleanup_pending_despawn(mut commands: Commands, query: Query<Entity, With<PendingDespawn>>) {
    for entity in &query {
        commands.entity(entity).despawn();
        info!("[net] deferred despawn of client entity {entity:?}");
    }
}

/// Registers what [`GameClient`] needs in order to actually move bytes.
///
/// The component's `on_add` hook can insert a transport, but it cannot add
/// systems, and on wasm the transport is only half a transport without them:
/// `wasm_ws` is a socket plus three systems that drive it, and a socket with no
/// systems opens the connection and then sits there. That failure is invisible
/// -- no panic, no error, just a handshake that times out -- so the systems are
/// registered here rather than left for each game to remember.
///
/// Native needs nothing from this plugin, and adding it there is free.
pub struct GameClientPlugin;

impl Plugin for GameClientPlugin {
    fn build(&self, _app: &mut App) {
        #[cfg(target_arch = "wasm32")]
        {
            use crate::wasm_ws;

            // In lightyear's own link sets, so receiving lands before the
            // protocol reads it and sending after the protocol has written.
            _app.add_systems(
                PreUpdate,
                wasm_ws::wasm_ws_recv.in_set(LinkSystems::Receive),
            );
            _app.add_systems(PostUpdate, wasm_ws::wasm_ws_send.in_set(LinkSystems::Send));
            _app.add_systems(Update, wasm_ws::wasm_ws_lifecycle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn handshake_timeout_starts_at_connecting_and_cleanup_is_deferred() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_observer(on_connecting)
            .add_systems(Update, check_handshake_timeout);
        let world = app.world_mut();
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(42));
        let client = world.spawn(Connecting).id();
        world.flush();
        assert!(world.entity(client).contains::<ConnectionAttempted>());
        let timeout = Duration::from_secs_f64(HANDSHAKE_TIMEOUT_SECS);
        let tick = Duration::from_millis(1);
        world.resource_mut::<Time>().advance_by(timeout - tick);
        app.update();
        assert!(!app.world().entity(client).contains::<PendingDespawn>());
        app.world_mut().resource_mut::<Time>().advance_by(tick);
        app.update();
        assert!(app.world().entity(client).contains::<PendingDespawn>());
        app.add_systems(PreUpdate, cleanup_pending_despawn);
        app.update();
        assert!(app.world().get_entity(client).is_err());
    }

    #[test]
    fn connected_peer_is_not_cleaned_up_after_its_handshake_deadline() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_observer(on_connecting)
            .add_observer(on_connected)
            .add_systems(Update, check_handshake_timeout);
        let world = app.world_mut();
        let client = world.spawn((RemoteId(PeerId::Local(7)), Connecting)).id();
        world.flush();
        world.entity_mut(client).insert(Connected);
        world.flush();
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f64(HANDSHAKE_TIMEOUT_SECS + 1.0));
        app.update();
        let peer = app.world().entity(client);
        assert!(peer.contains::<WasConnected>());
        assert!(!peer.contains::<PendingDespawn>());
    }
}
