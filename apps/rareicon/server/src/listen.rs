//! Opening the sockets, and the key that signs the tokens reaching them. UDP
//! and WebSocket links are told apart nowhere after this module.

// A build with neither transport is a server nobody can reach. That is a
// mistake in a deployment's feature list, and the cheapest place to say so is
// here rather than in a log line on a pod that came up healthy and silent.
#[cfg(not(any(feature = "udp", feature = "websocket")))]
compile_error!("rareicon-server needs at least one of the `udp` or `websocket` features");

use std::net::{Ipv4Addr, SocketAddr};

use bevy::prelude::*;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::server::{NetcodeConfig, Start};
use lightyear::prelude::*;
use mmorpg_net::dim2::PROTOCOL_ID;

/// Where UDP listens unless `RAREICON_UDP_PORT` says otherwise.
pub const DEFAULT_UDP_PORT: u16 = 5010;

/// Where WebSocket listens unless `RAREICON_WS_PORT` says otherwise. Not
/// UDP's number, so a firewall rule for one does not silently cover the
/// other.
#[cfg(feature = "websocket")]
const DEFAULT_WS_PORT: u16 = 5011;

/// Thirty-two zero bytes. Fine on a laptop, a vulnerability anywhere else --
/// see [`private_key`].
const DEV_PRIVATE_KEY: [u8; 32] = [0u8; 32];

/// Opens every enabled transport at startup.
pub struct ListenPlugin;

impl Plugin for ListenPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(crate::Deployed(()))
            .add_systems(Startup, listen);
    }
}

/// The netcode signing key, from `RAREICON_PRIVATE_KEY` as 32 hex-encoded
/// bytes. A player's identity travels inside what it signs, and
/// [`DEV_PRIVATE_KEY`] lets anybody mint one, so the fallback needs
/// `RAREICON_DEV` and anything else panics.
pub fn private_key() -> [u8; 32] {
    // Read once per process. Both the game port and the HTTP door need it, and
    // the second caller should not repeat the development key's warning as
    // though a second server were starting.
    static KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *KEY.get_or_init(read_private_key)
}

fn read_private_key() -> [u8; 32] {
    match std::env::var("RAREICON_PRIVATE_KEY") {
        Ok(hex_str) => {
            let bytes =
                hex::decode(hex_str.trim()).expect("RAREICON_PRIVATE_KEY must be hex-encoded");
            let key: [u8; 32] = bytes
                .try_into()
                .expect("RAREICON_PRIVATE_KEY must be exactly 32 bytes");
            key
        }
        Err(_) => {
            // A sidecar port means a pod, and a pod means players who are not
            // the person who set `RAREICON_DEV`. The flag is a convenience for
            // a laptop; in a cluster it is a mistake, and one that would
            // otherwise be invisible because everything works.
            assert!(
                std::env::var_os("AGONES_SDK_GRPC_PORT").is_none(),
                "RAREICON_PRIVATE_KEY is unset and this process is running under \
                 Agones. The development key is thirty-two zero bytes published \
                 in this crate's source: a server using it accepts connect tokens \
                 anyone can mint. Mount the netcode secret."
            );
            assert!(
                std::env::var_os("RAREICON_DEV").is_some(),
                "RAREICON_PRIVATE_KEY is unset and RAREICON_DEV is not set. \
                 The development key is thirty-two zero bytes published in this \
                 crate's source: a server using it accepts connect tokens anyone \
                 can mint. Set RAREICON_PRIVATE_KEY to 32 hex-encoded bytes."
            );
            warn!("running on the development netcode key -- do not expose this port");
            DEV_PRIVATE_KEY
        }
    }
}

/// Reads a port from the environment, falling back to the default rather than
/// failing: a malformed port is a typo worth shouting about, an unset one is
/// the ordinary case.
pub fn port(var: &str, fallback: u16) -> u16 {
    match std::env::var(var) {
        Ok(raw) => raw
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("{var} is not a port number: {raw:?}")),
        Err(_) => fallback,
    }
}

fn netcode(key: [u8; 32]) -> NetcodeServer {
    let mut config = NetcodeConfig::default()
        .with_protocol_id(PROTOCOL_ID)
        .with_key(key);

    // netcode's check that the token lists the socket a packet arrived on
    // reads the server's single `LocalAddr`, and this server has two sockets
    // behind it: left on, one transport is refused at the handshake. What
    // stops a token being replayed at another server is a signing key of its
    // own.
    config.server_addr_check = false;

    NetcodeServer::new(config)
}

fn listen(mut commands: Commands) {
    // Read once and handed to the one server. Two calls would be two chances
    // for the environment to change underneath them.
    let key = private_key();

    // One entity, however many transports: lightyear refuses an app with more
    // than one started `Server`.
    let mut server = commands.spawn(Name::from("rareicon"));

    #[cfg(feature = "udp")]
    let udp = SocketAddr::from((
        Ipv4Addr::UNSPECIFIED,
        port("RAREICON_UDP_PORT", DEFAULT_UDP_PORT),
    ));
    #[cfg(feature = "websocket")]
    let ws = SocketAddr::from((
        Ipv4Addr::UNSPECIFIED,
        port("RAREICON_WS_PORT", DEFAULT_WS_PORT),
    ));

    // What netcode checks a `ConnectToken` against: the server, not a socket,
    // so UDP's when there is one. lightyear logs it as the WebSocket's
    // address too; the two `info!` lines here print the ports actually
    // opened.
    #[cfg(feature = "udp")]
    let addr = udp;
    #[cfg(all(feature = "websocket", not(feature = "udp")))]
    let addr = ws;

    server.insert((netcode(key), LocalAddr(addr)));

    #[cfg(feature = "udp")]
    {
        use lightyear::prelude::server::ServerUdpIo;

        server.insert(ServerUdpIo);
        info!("udp listening on {udp}");
    }

    #[cfg(feature = "websocket")]
    {
        use lightyear::prelude::server::{ServerConfig as WsConfig, WebSocketEndpoint};

        server.insert(WebSocketEndpoint {
            // No TLS here: a deployed server terminates it at the ingress.
            config: WsConfig::builder()
                .with_bind_address(ws)
                .with_no_encryption(),
        });
        info!("websocket listening on {ws}");
    }

    let server = server.id();
    commands.trigger(Start { entity: server });
}
