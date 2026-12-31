//! Real lightyear clients for `rareicon-bench`, each on a pair of channels the
//! bench carries by hand, so what the server sends is counted rather than
//! worked out from component sizes as `bench_world::sent_to` does.
//!
//! The first arrives by netcode, as the hosted client does, so its count holds
//! netcode's own bytes. The rest arrive as a lobby's friends do, past netcode,
//! since netcode tells peers apart by an address that channels do not have.
//!
//! A client's app is built and run under no subscriber, or its systems would
//! land in the server's `bevy_span_clock` counts.

use std::time::{Duration, Instant};

use bevy::log::tracing::dispatcher::{self, Dispatch};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, unbounded};
use lightyear::connection::client_of::{ClientOf, SkipNetcode};
use lightyear::crossbeam::CrossbeamIo;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::client::{
    ClientPlugins, InputDelayConfig, NetcodeClient, NetcodeConfig as ClientNetcode,
};
use lightyear::prelude::server::{NetcodeConfig, Start};
use lightyear::prelude::*;
use mmorpg_net::dim2::{CastRequest, DRAWN_LATE, Gait, PROTOCOL_ID, Position, ProtocolPlugin};
use mmorpg_net::{GameChannel, JoinRequest};

use crate::bench_budget::Meter;
use crate::session::Roster;

const FRIEND: u64 = 76_561_197_960_287_930;
const STALLED_FOR: i32 = 600;

fn silent<T>(run: impl FnOnce() -> T) -> T {
    dispatcher::with_default(&Dispatch::none(), run)
}

pub struct BenchClient {
    app: App,
    down: (Receiver<Bytes>, Sender<Bytes>),
    up: (Receiver<Bytes>, Sender<Bytes>),
    pub meter: Meter,
}

impl BenchClient {
    /// What the server sent since the last call handed on, counted; then this
    /// client's frame, and what it had to say carried back. How long the frame
    /// took, in milliseconds.
    pub fn pump(&mut self) -> f32 {
        for payload in self.down.0.try_iter() {
            self.meter.count(payload.len());
            let _ = self.down.1.send(payload);
        }
        let began = Instant::now();
        silent(|| self.app.update());
        let took = began.elapsed().as_secs_f32() * 1000.0;
        for payload in self.up.0.try_iter() {
            let _ = self.up.1.send(payload);
        }
        took
    }

    /// Asks for `ask` as a player's screen does, carried on the next pump.
    pub fn cast(&mut self, ask: CastRequest) {
        let world = self.app.world_mut();
        let mut senders =
            world.query_filtered::<&mut MessageSender<CastRequest>, With<Connected>>();
        if let Ok(mut sender) = senders.single_mut(world) {
            sender.send::<GameChannel>(ask);
        }
    }

    /// Bodies this client has been told of: a paced body is sent as a [`Gait`]
    /// and no `Position`.
    pub fn seen(&mut self) -> usize {
        let world = self.app.world_mut();
        world
            .query_filtered::<(), Or<(With<Position>, With<Gait>)>>()
            .iter(world)
            .count()
    }
}

/// `connect::client`'s app, less everything that draws.
fn bare(tick: Duration) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
        .add_plugins(bevy::state::app::StatesPlugin)
        .add_plugins(ClientPlugins {
            tick_duration: tick,
        })
        .insert_resource(PredictionManager::default())
        .insert_resource(
            InputTimelineConfig::default().with_input_delay(InputDelayConfig {
                minimum_input_delay_ticks: 0,
                maximum_input_delay_before_prediction: 0,
                maximum_predicted_ticks: 20,
            }),
        )
        .insert_resource(InterpolationConfig::default().with_min_delay(DRAWN_LATE))
        .add_plugins(ProtocolPlugin)
        .add_systems(Update, hello);
    app.finish();
    app.cleanup();
    app
}

fn hello(
    mut senders: Query<&mut MessageSender<JoinRequest>, With<Connected>>,
    mut said: Local<bool>,
) {
    if *said {
        return;
    }
    if let Ok(mut sender) = senders.single_mut() {
        sender.send::<GameChannel>(JoinRequest);
        *said = true;
    }
}

/// Opens `server` to `count` clients and dials it with each. Call after
/// `finish`, with the server's first update still to come.
pub fn open(server: &mut App, count: usize, tick: Duration) -> Vec<BenchClient> {
    if count == 0 {
        return Vec::new();
    }
    let roster = Roster::default();
    roster.set((1..count as u64).map(|nth| (FRIEND + nth, format!("friend-{nth}"))));
    server.insert_resource(roster);

    let mut config = NetcodeConfig::default()
        .with_protocol_id(PROTOCOL_ID)
        .with_key([0; 32])
        .with_client_timeout_secs(STALLED_FOR);
    config.server_addr_check = false;
    let world = server.world_mut();
    let endpoint = world
        .spawn((Name::from("bench"), NetcodeServer::new(config)))
        .id();
    world.trigger(Start { entity: endpoint });
    server.update();

    (0..count)
        .map(|nth| {
            let (to_server, from_client) = unbounded();
            let (to_bench, from_server) = unbounded();
            let (to_client, to_read) = unbounded();
            let (up_tx, up_rx) = unbounded();
            let theirs = CrossbeamIo::new(to_bench, up_rx);
            let ours = CrossbeamIo::new(to_server, to_read);

            let world = server.world_mut();
            let link = match nth {
                0 => world.spawn((LinkOf { endpoint }, theirs)).id(),
                _ => world
                    .spawn((
                        LinkOf { endpoint },
                        ClientOf,
                        Connected,
                        RemoteId(PeerId::Steam(FRIEND + nth as u64)),
                        SkipNetcode,
                        theirs,
                    ))
                    .id(),
            };
            world.trigger(LinkStart { entity: link });
            world.flush();

            let app = silent(|| dial(nth, ours, tick));
            BenchClient {
                app,
                down: (from_server, to_client),
                up: (from_client, up_tx),
                meter: Meter::default(),
            }
        })
        .collect()
}

fn dial(nth: usize, io: CrossbeamIo, tick: Duration) -> App {
    let mut app = bare(tick);
    let world = app.world_mut();
    if nth == 0 {
        let auth = Authentication::Manual {
            server_addr: std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
            client_id: 1,
            private_key: [0; 32],
            protocol_id: PROTOCOL_ID,
        };
        let client = world
            .spawn((
                NetcodeClient::new(
                    auth,
                    ClientNetcode {
                        client_timeout_secs: STALLED_FOR,
                        ..default()
                    },
                )
                .expect("a netcode client"),
                ReplicationReceiver,
                io,
            ))
            .id();
        world.trigger(Connect { entity: client });
    } else {
        let link = world
            .spawn((
                Client,
                ReplicationReceiver,
                LocalId(PeerId::Steam(FRIEND + nth as u64)),
                RemoteId(PeerId::Steam(FRIEND)),
                io,
            ))
            .id();
        world.trigger(LinkStart { entity: link });
        world.flush();
        world.entity_mut(link).insert(Connected);
    }
    app
}
