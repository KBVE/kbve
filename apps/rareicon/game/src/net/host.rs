//! Alone, against `apps/rareicon/server`'s rules: the server runs in this
//! process, so the offline game is decided by the same code as the online one.
//!
//! It runs as the deployed server does, an app of its own on a thread of its
//! own at its own tick, and this end dials it as any client dials, over a pair
//! of in-process channels rather than a socket. Its ticks cost the frame
//! nothing and the frame's cost them nothing. In a browser that thread is one
//! of the pool's workers, kept for it; a page with no pool hosts it inside this
//! app as lightyear's host-client instead, on the frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::server::{NetcodeConfig, ServerPlugins, Start};
use lightyear::prelude::*;

use super::connect::{Greeted, on_accepted, say_hello};
use crate::front::{Adventure, Hosting, Keeping, WarSetup, WarSim, Way};
use crate::i18n::keys::front;
use crate::ui::start::{Menu, Page};

/// Natively, unless something names a server to dial; in a browser, unless the
/// page does.
pub fn wanted() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        cfg!(not(feature = "steam")) && super::unnamed()
    }
    #[cfg(target_arch = "wasm32")]
    {
        super::connect::server_meta().is_none()
    }
}

/// Workers a browser's pool needs before one is the server's: the second
/// takes only quick work, so with fewer the server would hold the one worker
/// long work has.
const POOL_FOR_SERVER: usize = 3;

/// Whether the server lives inside this app, as lightyear's host-client: only
/// in a browser whose page started no pool that can lend it a worker. Built
/// into the app rather than chosen later, which a browser can afford, since
/// its page always chose before the module started.
pub fn within() -> bool {
    cfg!(target_arch = "wasm32") && crate::threads::started() < POOL_FOR_SERVER
}

/// Whether the pool has filled enough to take the server. Asked rather than
/// assumed: workers join after the app starts, and `bevy_tasker::spawn` with
/// none joined runs the work on this thread, where a server that never
/// returns would be the end of the frame.
fn pooled() -> bool {
    #[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
    return bevy_tasker::worker_count() >= POOL_FOR_SERVER;
    #[cfg(not(all(target_arch = "wasm32", target_feature = "atomics")))]
    true
}

/// The server has been started.
#[derive(Resource)]
pub(super) struct Hosted;

/// Raised to end the server's loop: leaving for the menu must not leave a
/// world ticking behind it, nor its Steam port held.
#[derive(Resource)]
struct Halt {
    halted: Arc<AtomicBool>,
    /// Raised by the world when its save has gone to another game.
    lost: Arc<AtomicBool>,
    /// Joined rather than let go: the world writes its last save as it stops,
    /// and a process that ended first would cut that save short.
    serving: Option<std::thread::JoinHandle<()>>,
}

impl Halt {
    fn stop(&mut self) {
        self.halted.store(true, Ordering::Relaxed);
        if let Some(serving) = self.serving.take()
            && serving.join().is_err()
        {
            error!("the hosted world's thread panicked as it stopped");
        }
    }
}

/// What a lobby adds to the server's app when this world is open to friends.
#[derive(Resource, Clone)]
pub(super) struct Listen(pub Arc<dyn Fn(&mut App) + Send + Sync>);

pub struct HostPlugin;

impl Plugin for HostPlugin {
    fn build(&self, app: &mut App) {
        let alone = in_state(Way::Alone);
        if within() {
            serve_within(app);
        } else {
            app.add_systems(
                Update,
                // Not before the ground is: a server waiting on it ticks
                // nothing, and its client's handshake runs out meanwhile.
                host.run_if(
                    alone
                        .clone()
                        .and_then(not(resource_exists::<Hosted>))
                        .and_then(pooled)
                        .and_then(crate::world::ground_ready),
                ),
            );
        }
        app.add_systems(
            Update,
            (
                say_hello.run_if(not(resource_exists::<Greeted>)),
                on_accepted,
            )
                .chain()
                .run_if(alone),
        );
        if !within() {
            crate::front::on_leaving(app, halt);
            // Closing the window ends the process without leaving for the
            // menu, so `halt` never runs then.
            app.add_systems(Last, halt_on_exit).add_systems(
                Update,
                save_lost.run_if(in_state(Way::Alone).and_then(resource_exists::<Halt>)),
            );
        }
    }
}

/// The server built into the game's own app, on the frame's thread.
fn serve_within(app: &mut App) {
    // The server's group and its rooms in the order its own binary
    // adds them, ahead of the protocol both halves register.
    super::connect::client(app, |app, tick| {
        app.add_plugins((
            ServerPlugins {
                tick_duration: tick,
            },
            RoomPlugin,
        ));
    });
    app.add_plugins(rareicon_server::RareiconServer)
        .add_systems(Startup, host_within);
}

fn halt(halt: Option<ResMut<Halt>>, mut commands: Commands) {
    if let Some(mut halt) = halt {
        halt.stop();
        info!("the hosted world stops");
    }
    commands.remove_resource::<Halt>();
    commands.remove_resource::<Hosted>();
    commands.remove_resource::<Keeping>();
    commands.remove_resource::<mmorpg_net::dim2::Pace>();
}

/// A deployed server whose save is taken over exits; this one cannot end the
/// game it is in, so the game leaves the world for the menu and says why.
fn save_lost(
    halt: Res<Halt>,
    time: Res<Time<Real>>,
    mut menu: ResMut<Menu>,
    mut next: ResMut<NextState<Way>>,
) {
    if halt.lost.load(Ordering::Relaxed) {
        error!("the hosted world's save went to another game; leaving it");
        menu.turn_to(Page::Front);
        menu.say(front::SAVE_FAILED, time.elapsed_secs());
        next.set(Way::Choosing);
    }
}

fn halt_on_exit(mut exits: MessageReader<AppExit>, halt: Option<ResMut<Halt>>) {
    if exits.read().next().is_some()
        && let Some(mut halt) = halt
    {
        halt.stop();
    }
}

/// The netcode config both halves of a hosted game agree on. Nothing dials
/// this server from outside, so its key never signs anything a stranger holds.
/// Seconds either end of a hosted world waits on the other before dropping
/// it, and both ends hold to it. In one process a peer cannot be lost, only
/// stalled. Netcode's 3s had a stalled frame despawn the player and everything
/// round them. The server's end was left at 3s when the client's was raised,
/// and a browser on software GL stalled a frame for 57s while laying the
/// world: it dropped the player, and the cover never lifted.
const STALLED_FOR: i32 = 600;

fn netcode() -> NetcodeConfig {
    let mut config = NetcodeConfig::default()
        .with_protocol_id(mmorpg_net::dim2::PROTOCOL_ID)
        .with_key([0; 32])
        .with_client_timeout_secs(STALLED_FOR);
    // It reads a `LocalAddr`, and a server with no socket has none to read.
    config.server_addr_check = false;
    config
}

/// The client this process dials its own server with. Its token never runs
/// out: the first frame may take longer than any life it could be given.
fn own_client() -> lightyear::prelude::client::NetcodeClient {
    lightyear::prelude::client::NetcodeClient::new(
        Authentication::Manual {
            server_addr: std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
            client_id: 1,
            private_key: [0; 32],
            protocol_id: mmorpg_net::dim2::PROTOCOL_ID,
        },
        lightyear::prelude::client::NetcodeConfig {
            client_timeout_secs: STALLED_FOR,
            token_expire_secs: -1,
            ..default()
        },
    )
    .expect("could not build the netcode client")
}

/// Starts the server on its own thread and dials it. The same `JoinRequest`
/// a remote player sends follows once this connects, answered by the same
/// `session`.
fn host(
    hosting: Option<Res<Hosting>>,
    listen: Option<Res<Listen>>,
    war: Option<Res<WarSim>>,
    adventure: Option<Res<Adventure>>,
    setup: Option<Res<WarSetup>>,
    name: Option<Res<rareicon_server::HostName>>,
    key: Option<Res<rareicon_server::HostKey>>,
    opened: Option<Res<Opened>>,
    mut commands: Commands,
) {
    use lightyear::crossbeam::CrossbeamIo;

    let war = war.map(|_| setup.as_deref().copied().unwrap_or_default());
    let lost = Arc::new(AtomicBool::new(false));
    let steam = match key.as_deref() {
        Some(rareicon_server::HostKey::Steam(id)) => Some(*id),
        _ => None,
    };
    let asked = Asked {
        listen: listen
            .filter(|_| hosting.is_some())
            .map(|listen| listen.clone()),
        war,
        name: name.map(|name| name.clone()),
        // A war is a match, kept by nobody, and its general is nobody's body.
        key: war
            .is_none()
            .then(|| key.map_or_else(minted, |key| Some(*key)))
            .flatten(),
        // Never writes over a world someone plays Solo.
        shelf: (war.is_none() && adventure.is_none())
            .then(|| shelf(opened.as_deref(), steam))
            .flatten(),
        alone: adventure.is_some(),
        lost: lost.clone(),
    };
    commands.remove_resource::<Opened>();
    if asked.alone {
        commands.insert_resource(mmorpg_net::dim2::Pace::ADVENTURER);
    }
    if asked.shelf.is_some() {
        commands.insert_resource(Keeping);
    }

    let halted = Arc::new(AtomicBool::new(false));
    commands.insert_resource(Hosted);
    // The server's first tick raises the watch: worked out here, under the
    // cover, which waits on it, rather than on that tick.
    rareicon_world::warm::WATCH.want();
    bevy_tasker::spawn(async {
        rareicon_world::warm::watch();
    })
    .detach();

    let (ours, theirs) = CrossbeamIo::new_pair();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let stopping = halted.clone();
        let serving = std::thread::Builder::new()
            .name("rareicon-server".into())
            .spawn(move || serve(theirs, asked, stopping))
            .expect("the server's thread starts");
        commands.insert_resource(Halt {
            halted,
            lost,
            serving: Some(serving),
        });
    }
    // Never finishes, so the worker it lands on is the server's from then on;
    // between ticks it sleeps, which a worker may.
    #[cfg(target_arch = "wasm32")]
    {
        commands.insert_resource(Halt {
            halted: halted.clone(),
            lost,
            serving: None,
        });
        bevy_tasker::spawn(async move { serve(theirs, asked, halted) }).detach();
    }

    let client = commands
        .spawn((Name::from("host"), own_client(), ReplicationReceiver, ours))
        .id();
    commands.trigger(Connect { entity: client });
    info!("hosting the world on a thread of its own");
}

#[cfg(not(target_arch = "wasm32"))]
use crate::saves::Opened;

/// Nothing is opened where nothing is kept.
#[cfg(target_arch = "wasm32")]
#[derive(Resource)]
struct Opened(Arc<dyn rareicon_server::vault::Shelf>);

/// Where this world is kept: the slot the menu opened, or else the last one
/// played -- a lobby's host, or a run that raised no menu. A slot that cannot
/// be opened then is played unkept rather than not at all.
#[cfg(not(target_arch = "wasm32"))]
fn shelf(
    opened: Option<&Opened>,
    steam: Option<u64>,
) -> Option<Arc<dyn rareicon_server::vault::Shelf>> {
    if let Some(opened) = opened {
        return Some(opened.0.clone());
    }
    let saves = crate::saves::Saves::here(steam)?;
    let slot = saves.last();
    match saves.open(slot, crate::saves::ground()) {
        Ok(shelf) => {
            info!("keeping the world in {slot}");
            Some(shelf)
        }
        Err(unopened) => {
            error!("{slot} could not be opened, so this world is not kept: {unopened}");
            None
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn shelf(
    opened: Option<&Opened>,
    _: Option<u64>,
) -> Option<Arc<dyn rareicon_server::vault::Shelf>> {
    opened.map(|opened| opened.0.clone())
}

/// A key nobody else will have, where one can be drawn: a browser's host is
/// left keyless, its draw being the page's to wire up, and keeps nothing.
fn minted() -> Option<rareicon_server::HostKey> {
    cfg!(not(target_arch = "wasm32")).then(rareicon_server::HostKey::mint)
}

/// What the hosted world is asked to be, beyond its link.
#[derive(Default)]
struct Asked {
    listen: Option<Listen>,
    /// A war, set up as War Sim's page left it.
    war: Option<WarSetup>,
    name: Option<rareicon_server::HostName>,
    key: Option<rareicon_server::HostKey>,
    /// Where the world is kept. With none, it is kept nowhere.
    shelf: Option<Arc<dyn rareicon_server::vault::Shelf>>,
    /// No party raised.
    alone: bool,
    /// Raised if the save goes to another game while this one plays.
    lost: Arc<AtomicBool>,
}

/// The deployed server's app, less its sockets, its door and its reports,
/// with `link` its one way in, run at its own tick until `halted`.
fn serve(link: lightyear::crossbeam::CrossbeamIo, asked: Asked, halted: Arc<AtomicBool>) {
    use bevy::platform::time::Instant;

    let tick = server_tick();
    let mut app = server(link);
    let lost = asked.lost.clone();
    asked.apply(&mut app);
    app.finish();
    app.cleanup();
    while !halted.load(Ordering::Relaxed) {
        let began = Instant::now();
        app.update();
        if app.should_exit().is_some_and(|exit| exit.is_error()) {
            lost.store(true, Ordering::Relaxed);
        }
        if let Some(rest) = tick.checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    // What a world keeps as it closes is written on `AppExit`, which a loop
    // that only stopped would never send.
    app.world_mut().write_message(AppExit::Success);
    app.update();
}

impl Asked {
    fn apply(self, app: &mut App) {
        if let Some(name) = self.name {
            app.insert_resource(name);
        }
        if let Some(key) = self.key {
            app.insert_resource(key);
        }
        if let Some(shelf) = self.shelf {
            app.insert_resource(rareicon_server::vault::Vault::new(shelf));
        }
        if let Some(listen) = self.listen {
            (listen.0)(app);
        }
        if let Some(setup) = self.war {
            rareicon_server::war::stage(app, setup.sky, setup.hour.clock());
        }
        if self.alone {
            app.insert_resource(rareicon_server::Unaccompanied)
                .insert_resource(mmorpg_net::dim2::Pace::ADVENTURER);
        }
    }
}

fn server_tick() -> std::time::Duration {
    std::time::Duration::from_secs_f64(1.0 / f64::from(mmorpg_net::TICK_HZ))
}

fn server(link: lightyear::crossbeam::CrossbeamIo) -> App {
    let tick = server_tick();
    let mut app = App::new();
    // Order as the server's own binary has it: the group, the rooms, the
    // protocol, then the game.
    app.add_plugins(MinimalPlugins)
        .add_plugins(bevy::state::app::StatesPlugin)
        .add_plugins(ServerPlugins {
            tick_duration: tick,
        })
        .add_plugins(RoomPlugin)
        .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
        .add_plugins(rareicon_server::RareiconServer)
        .add_plugins(rareicon_server::TickPlugin { budget: tick })
        .insert_resource(Link(Some(link)))
        .add_systems(Startup, open);
    // An app of its own, so the hour a shot pins this end to is not its own:
    // given here, or every shot was taken at the hour the world started at.
    if let Some(held) = crate::dev::shot::held() {
        app.insert_resource(mmorpg_net::dim2::HeldHour(held));
    }
    // And the spot a shot or a dev's play stands at: moving the body this
    // end shows only its own copy there, and the server goes on sending what
    // is round the spot it really stands on.
    if let Some(at) = crate::dev::shot::spawn() {
        app.insert_resource(rareicon_server::ArriveAt(at));
    }
    app
}

/// The server's half of the channel pair, until [`open`] takes it.
#[derive(Resource)]
struct Link(Option<lightyear::crossbeam::CrossbeamIo>);

/// The server, and the one link this process's client arrives by.
fn open(mut link: ResMut<Link>, mut commands: Commands) {
    let Some(io) = link.0.take() else {
        return;
    };
    let server = commands
        .spawn((Name::from("rareicon"), NetcodeServer::new(netcode())))
        .id();
    commands.trigger(Start { entity: server });
    let arrival = commands.spawn((LinkOf { endpoint: server }, io)).id();
    commands.trigger(LinkStart { entity: arrival });
}

/// Nothing dials this server, so it has no IO; netcode is here only because
/// it is what marks a `Server` started.
fn host_within(mut commands: Commands) {
    let server = commands
        .spawn((Name::from("rareicon"), NetcodeServer::new(netcode())))
        .id();
    commands.trigger(Start { entity: server });

    let client = commands
        .spawn((Name::from("host"), Client, LinkOf { endpoint: server }))
        .id();
    commands.trigger(Connect { entity: client });
    info!("hosting the world in this process");
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::time::{Duration, Instant};

    use lightyear::connection::client_of::{ClientOf, SkipNetcode};
    use lightyear::crossbeam::CrossbeamIo;
    use lightyear::prelude::client::NetcodeClient;
    use mmorpg_net::dim2::{March, Soldier, WarTally};
    use mmorpg_net::{Health, JoinAccepted, PlayerId};
    use rareicon_server::vault::Shelf;

    use super::super::connect::{Greeted, say_hello};
    use super::*;

    const ONE: u64 = 76_561_197_960_287_930;
    const TWO: u64 = 76_561_197_960_287_931;
    const STRANGER: u64 = 76_561_197_960_287_932;

    #[derive(Resource, Default)]
    struct Accepted(Option<JoinAccepted>);

    fn note(
        mut receivers: Query<&mut MessageReceiver<JoinAccepted>>,
        mut accepted: ResMut<Accepted>,
    ) {
        for mut receiver in &mut receivers {
            for said in receiver.receive() {
                accepted.0 = Some(said);
            }
        }
    }

    fn peer() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin);
        super::super::connect::client(&mut app, |_, _| {});
        app.init_resource::<Accepted>().add_systems(
            Update,
            (say_hello.run_if(not(resource_exists::<Greeted>)), note).chain(),
        );
        app.finish();
        app.cleanup();
        app
    }

    /// What `lightyear_steam` makes of a client: linked, and so connected, by
    /// Steam rather than by netcode.
    fn steam_peer(id: u64, io: CrossbeamIo) -> App {
        let mut app = peer();
        let link = app
            .world_mut()
            .spawn((
                Client,
                ReplicationReceiver,
                LocalId(PeerId::Steam(id)),
                RemoteId(PeerId::Steam(ONE - 1)),
                io,
            ))
            .id();
        app.world_mut().trigger(LinkStart { entity: link });
        app.world_mut().flush();
        app.world_mut().entity_mut(link).insert(Connected);
        app
    }

    fn netcode_peer(io: CrossbeamIo) -> App {
        dialling(own_client(), io).0
    }

    fn dialling(client: NetcodeClient, io: CrossbeamIo) -> (App, Entity) {
        let mut app = peer();
        let link = app
            .world_mut()
            .spawn((client, ReplicationReceiver, io))
            .id();
        app.world_mut().trigger(Connect { entity: link });
        (app, link)
    }

    /// A frame longer than lightyear's 30 s token, by the clock the client is
    /// given, between its `Connect` and any answer.
    fn stall(app: &mut App) {
        use bevy::time::TimeUpdateStrategy;

        // The first update only starts the clock.
        app.update();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(60)));
        app.update();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(server_tick()));
    }

    #[test]
    fn a_first_frame_longer_than_a_token_still_gets_into_ones_own_world() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);
        let (host_end, server_end) = CrossbeamIo::new_pair();
        let mut server = server(server_end);
        server.finish();
        server.cleanup();
        let (mut host, _) = dialling(own_client(), host_end);
        stall(&mut host);

        let deadline = Instant::now() + Duration::from_secs(120);
        while host.world().resource::<Accepted>().0.is_none() {
            assert!(Instant::now() < deadline, "the host never got in");
            server.update();
            host.update();
            std::thread::sleep(server_tick());
        }
    }

    #[test]
    fn a_token_for_another_server_still_runs_out() {
        let (ours, _theirs) = CrossbeamIo::new_pair();
        let auth = Authentication::Manual {
            server_addr: std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
            client_id: 1,
            private_key: [0; 32],
            protocol_id: mmorpg_net::dim2::PROTOCOL_ID,
        };
        let (mut app, link) = dialling(super::super::connect::remote_client(auth), ours);
        stall(&mut app);
        let dropped = app.world().get::<Disconnected>(link).map(|it| &it.reason);
        assert!(
            format!("{dropped:?}").contains("ConnectTokenExpired"),
            "{dropped:?}"
        );
    }

    /// What `lightyear_steam`'s endpoint spawns for a session Steam opened.
    fn arrive_by_steam(server: &mut App, id: u64, io: CrossbeamIo) -> Entity {
        let world = server.world_mut();
        let endpoint = world
            .query_filtered::<Entity, With<NetcodeServer>>()
            .single(world)
            .unwrap();
        let link = world
            .spawn((
                LinkOf { endpoint },
                ClientOf,
                Connected,
                RemoteId(PeerId::Steam(id)),
                SkipNetcode,
                io,
            ))
            .id();
        world.trigger(LinkStart { entity: link });
        world.flush();
        link
    }

    fn sees_own_body(app: &mut App) -> bool {
        let Some(me) = app
            .world()
            .resource::<Accepted>()
            .0
            .as_ref()
            .map(|said| said.player_id)
        else {
            return false;
        };
        let world = app.world_mut();
        world
            .query::<&PlayerId>()
            .iter(world)
            .any(|body| body.0 == me)
    }

    #[derive(Resource, Default)]
    struct Tallied(Option<WarTally>);

    fn tally(mut links: Query<&mut MessageReceiver<WarTally>>, mut last: ResMut<Tallied>) {
        for mut link in &mut links {
            for said in link.receive() {
                last.0 = Some(said);
            }
        }
    }

    /// The deployed server's app as its binary orders it, less its sockets.
    fn deployed() -> App {
        let tick = server_tick();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(ServerPlugins {
                tick_duration: tick,
            })
            .add_plugins(RoomPlugin)
            .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
            .add_plugins(rareicon_server::RareiconServer)
            .add_plugins(rareicon_server::TickPlugin { budget: tick });
        app
    }

    /// What `app` stands up round a body at the spawn and some far off,
    /// a line each: every generated house, warship and trooper.
    fn stood_up(mut app: App) -> Vec<String> {
        use mmorpg_net::dim2::{Driven, Position, Storey, Velocity};
        use rareicon_server::census;
        use rareicon_world::generated::{COME_IN, Streamed, within_into};

        app.finish();
        app.cleanup();
        let tile = rareicon_world::TILE_SIZE as f32;
        // Far enough out that a seed moves what is built there.
        let bodies = [
            Vec2::ZERO,
            Vec2::new(3_000.0, -2_600.0) * tile,
            Vec2::new(6_100.0, 5_200.0) * tile,
            Vec2::new(-7_000.0, -3_800.0) * tile,
        ];
        for (nth, at) in bodies.into_iter().enumerate() {
            app.world_mut().spawn((
                PlayerId(9_000 + nth as u64),
                Health::full(1000),
                Position(at),
                (Velocity(Vec2::ZERO), Storey::GROUND),
                Driven,
            ));
        }
        let deadline = Instant::now() + Duration::from_secs(600);
        let mut near = Vec::new();
        loop {
            app.update();
            let known = within_into(&bodies, COME_IN, &mut near);
            let up = (app.world().get_resource::<Streamed>())
                .is_some_and(|up| near.iter().all(|region| up.get(*region).is_some()));
            let airborne = census::airborne(app.world_mut());
            if known && up && !airborne.is_empty() {
                let houses = census::houses(app.world_mut());
                assert!(!houses.is_empty(), "no place stands, so this shows nothing");
                let houses = houses.iter().map(|house| format!("{house:?}"));
                return houses.chain(airborne).collect();
            }
            assert!(Instant::now() < deadline, "it never stood up");
            std::thread::sleep(server_tick());
        }
    }

    /// Set to a seed and an end in the processes the test below starts.
    const COMPARED: &str = "RAREICON_COMPARED_WORLD";

    /// The same places, warships and troopers on the server and offline, for
    /// the same seed. A process an end and a seed: what is worked out of a
    /// world is kept for the whole process, and would be compared with itself.
    #[test]
    fn a_seed_stands_up_the_same_offline_and_on_the_server() {
        if let Ok(asked) = std::env::var(COMPARED) {
            let (seed, end) = asked.split_once(' ').expect("a seed and an end");
            let seed = seed.parse().expect("a seed");
            rareicon_world::realm::enter(rareicon_world::realm::Realm::of(seed));
            let app = match end {
                "offline" => {
                    let mut app = server(CrossbeamIo::new_pair().1);
                    Asked::default().apply(&mut app);
                    app
                }
                _ => deployed(),
            };
            for line in stood_up(app) {
                println!("STANDS {line}");
            }
            return;
        }
        let stands = |seed: u32, end: &str| {
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["a_seed_stands_up_the_same_offline_and_on_the_server"])
                .args(["--nocapture", "--test-threads=1"])
                .env(COMPARED, format!("{seed} {end}"))
                .output()
                .expect("this test's binary runs again");
            let said = String::from_utf8_lossy(&ran.stdout);
            assert!(
                ran.status.success(),
                "seed {seed} {end}: {said}{}",
                String::from_utf8_lossy(&ran.stderr)
            );
            let lines = said.lines().filter_map(|line| line.split_once("STANDS "));
            lines
                .map(|(_, line)| line.to_string())
                .collect::<Vec<String>>()
        };
        let mut worlds: Vec<Vec<String>> = Vec::new();
        for seed in [rareicon_world::realm::Realm::DEFAULT.seed, 7, 12_345] {
            let (offline, served) = std::thread::scope(|both| {
                let offline = both.spawn(|| stands(seed, "offline"));
                let served = stands(seed, "server");
                (offline.join().unwrap(), served)
            });
            assert!(!offline.is_empty(), "seed {seed} stood nothing up");
            let apart = (offline.iter().zip(&served)).find(|(one, other)| one != other);
            assert_eq!(apart, None, "seed {seed}");
            assert_eq!(offline.len(), served.len(), "seed {seed}");
            assert!(!worlds.contains(&offline), "seed {seed} is another's world");
            worlds.push(offline);
        }
    }

    /// Only the deployed server lays ground ahead of anybody; its own tests
    /// hold it to that.
    #[test]
    fn neither_server_inside_the_game_is_the_deployed_one() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);
        let (_host_end, server_end) = CrossbeamIo::new_pair();
        let mut offline = server(server_end);
        Asked::default().apply(&mut offline);
        let mut page = App::new();
        page.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin);
        serve_within(&mut page);
        for app in [&mut offline, &mut page] {
            app.finish();
            app.cleanup();
            app.update();
            assert!(!app.world().contains_resource::<rareicon_server::Deployed>());
        }
    }

    #[test]
    fn a_halted_world_stops_ticking_and_lets_its_thread_go() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);

        let (_host_end, server_end) = CrossbeamIo::new_pair();
        let halted = Arc::new(AtomicBool::new(false));
        let serving = std::thread::spawn({
            let halted = halted.clone();
            move || serve(server_end, Asked::default(), halted)
        });
        std::thread::sleep(server_tick() * 4);
        assert!(!serving.is_finished());
        halted.store(true, Ordering::Relaxed);
        let deadline = Instant::now() + Duration::from_secs(120);
        while !serving.is_finished() {
            assert!(Instant::now() < deadline, "the world went on ticking");
            std::thread::sleep(server_tick());
        }
    }

    /// What the world asked of its shelf, so a test can tell it closed.
    #[derive(Default)]
    struct Watched {
        kept: rareicon_server::vault::Memory,
        closed: AtomicBool,
    }

    impl rareicon_server::vault::Shelf for Watched {
        fn write(&self, changes: Vec<rareicon_server::vault::Change>) {
            self.kept.write(changes);
        }

        fn read(&self, scope: &str) -> Vec<rareicon_server::vault::Record> {
            self.kept.read(scope)
        }

        fn close(&self) {
            self.closed.store(true, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_halted_world_closes_its_save() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);

        let shelf = Arc::new(Watched::default());
        let (_host_end, server_end) = CrossbeamIo::new_pair();
        let halted = Arc::new(AtomicBool::new(true));
        let asked = Asked {
            shelf: Some(shelf.clone()),
            ..default()
        };
        serve(server_end, asked, halted);
        assert!(
            shelf.closed.load(Ordering::Relaxed),
            "the save was left open"
        );
        assert!(
            !shelf.kept.read("closed").is_empty(),
            "it closed without saying it closed in good order"
        );
    }

    fn purse_of(server: &mut App, player: u64) -> Option<rareicon_world::money::Purse> {
        let world = server.world_mut();
        world
            .query::<(&PlayerId, &rareicon_world::money::Purse)>()
            .iter(world)
            .find(|(body, _)| body.0 == player)
            .map(|(_, purse)| *purse)
    }

    /// One run of a kept world: the host joins, and `then` is done to the
    /// server's world with their id before it closes as a halt closes it.
    fn play_kept(saves: &crate::saves::Saves, then: impl FnOnce(&mut App, u64)) {
        let (host_end, server_end) = CrossbeamIo::new_pair();
        let mut server = server(server_end);
        Asked {
            key: minted(),
            shelf: Some(
                saves
                    .open("world-1", crate::saves::ground())
                    .expect("the slot opens"),
            ),
            ..default()
        }
        .apply(&mut server);
        server.finish();
        server.cleanup();
        server.update();
        let mut host = netcode_peer(host_end);
        let deadline = Instant::now() + Duration::from_secs(120);
        while !sees_own_body(&mut host) {
            assert!(Instant::now() < deadline, "the host never joined");
            server.update();
            host.update();
            std::thread::sleep(server_tick());
        }
        let me = host
            .world()
            .resource::<Accepted>()
            .0
            .as_ref()
            .unwrap()
            .player_id;
        then(&mut server, me);
        server.world_mut().write_message(AppExit::Success);
        server.update();
    }

    #[test]
    fn the_hosts_own_character_is_there_when_the_world_is_opened_again() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);
        let place = crate::saves::tests::Place::new("host");
        let saves = place.saves();

        let mut was = None;
        play_kept(&saves, |server, me| {
            let world = server.world_mut();
            let body = world
                .query::<(Entity, &PlayerId)>()
                .iter(world)
                .find(|(_, body)| body.0 == me)
                .map(|(body, _)| body)
                .expect("the host has a body");
            world
                .entity_mut(body)
                .insert(rareicon_world::money::Purse(777));
            server.update();
            was = Some(me);
        });
        play_kept(&saves, |server, me| {
            assert_eq!(Some(me), was, "the host came back as somebody else");
            assert_eq!(
                purse_of(server, me),
                Some(rareicon_world::money::Purse(777))
            );
        });
    }

    #[test]
    fn the_host_is_given_a_character_kept_for_them() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);

        let (host_end, server_end) = CrossbeamIo::new_pair();
        let mut server = server(server_end);
        Asked {
            key: minted(),
            ..default()
        }
        .apply(&mut server);
        server.finish();
        server.cleanup();
        server.update();
        let mut host = netcode_peer(host_end);

        let deadline = Instant::now() + Duration::from_secs(120);
        while !sees_own_body(&mut host) {
            assert!(Instant::now() < deadline, "the host never joined");
            server.update();
            host.update();
            std::thread::sleep(server_tick());
        }
        let me = host
            .world()
            .resource::<Accepted>()
            .0
            .as_ref()
            .unwrap()
            .player_id;
        let world = server.world_mut();
        let lifetime = world
            .query::<(&PlayerId, &ControlledBy)>()
            .iter(world)
            .find(|(body, _)| body.0 == me)
            .map(|(_, by)| by.lifetime);
        // Kept past its link is what a claimed body is, and only a keyed one is claimed.
        assert_eq!(lifetime, Some(Lifetime::Persistent));
    }

    #[derive(Resource, Default)]
    struct Told(Option<mmorpg_net::dim2::Hour>);

    fn told(
        mut links: Query<&mut MessageReceiver<mmorpg_net::dim2::Hour>>,
        mut last: ResMut<Told>,
    ) {
        for mut link in &mut links {
            if let Some(hour) = link.receive().last() {
                last.0 = Some(hour);
            }
        }
    }

    /// The menu's setup goes the way a hosted war goes: into the server this
    /// process runs, and out to whoever joins it.
    #[test]
    fn a_peer_of_a_hosted_war_is_told_the_sky_and_hour_it_was_set_up_under() {
        use crate::front::WarHour;
        use rareicon_world::weather::{Sky, Weather};

        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);

        let setup = WarSetup {
            sky: Sky::Held(Weather::Rain),
            hour: WarHour::Dusk,
        };
        let (host_end, server_end) = CrossbeamIo::new_pair();
        let mut server = server(server_end);
        Asked {
            war: Some(setup),
            ..default()
        }
        .apply(&mut server);
        server.finish();
        server.cleanup();
        server.update();
        let mut host = netcode_peer(host_end);
        host.init_resource::<Told>().add_systems(Update, told);

        let deadline = Instant::now() + Duration::from_secs(120);
        while host.world().resource::<Told>().0.is_none() {
            assert!(
                Instant::now() < deadline,
                "the host was never told the hour"
            );
            server.update();
            host.update();
            std::thread::sleep(server_tick());
        }
        let hour = host.world().resource::<Told>().0.unwrap();
        assert_eq!(hour.sky, setup.sky);
        assert!(hour.held, "told a clock that runs");
        let dusk = setup.hour.clock().unwrap();
        assert!((hour.world.clock() - dusk).abs() < 1e-4, "{hour:?}");
    }

    #[test]
    fn an_army_marched_at_the_enemy_fights_it() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);

        let (host_end, server_end) = CrossbeamIo::new_pair();
        let mut server = server(server_end);
        rareicon_server::war::stage(&mut server, Default::default(), None);
        server.finish();
        server.cleanup();
        server.update();

        let mut host = netcode_peer(host_end);
        host.init_resource::<Tallied>().add_systems(Update, tally);

        let foes = rareicon_server::war::field() + Vec2::X * 192.0;
        let middle = |server: &mut App, side: u8| {
            let world = server.world_mut();
            let mut ours = world.query::<(&Soldier, &mmorpg_net::dim2::Position)>();
            let (sum, count) = ours
                .iter(world)
                .filter(|(soldier, _)| soldier.side == side && soldier.squad < 6)
                .fold((Vec2::ZERO, 0.0_f32), |(sum, count), (_, at)| {
                    (sum + at.0, count + 1.0)
                });
            sum / count.max(1.0)
        };
        // Short of a march, and straight back from the foes: the line steps
        // back as it stands rather than wheeling round, and an army that went
        // at the foes at once only ever gets further from it.
        let back = rareicon_world::array::marching().shortest * 0.9;
        let mut first = None;
        let mut short = None;
        let mut nearest = f32::INFINITY;
        let mut blow = false;
        let deadline = Instant::now() + Duration::from_secs(150);
        loop {
            server.update();
            host.update();
            let said = host.world().resource::<Tallied>().0;
            if let Some(said) = said {
                let was = *first.get_or_insert(said.theirs);
                let stop = match short {
                    Some(stop) => stop,
                    None => {
                        let at = middle(&mut server, said.side);
                        let stop = at + (at - foes).normalize_or_zero() * back;
                        let world = host.world_mut();
                        let mut senders = world.query::<&mut MessageSender<March>>();
                        for mut sender in senders.iter_mut(world) {
                            for (to, queued) in [(stop, false), (foes, true)] {
                                sender.send::<mmorpg_net::GameChannel>(March {
                                    squads: (0..6).collect(),
                                    to,
                                    queued,
                                    shape: mmorpg_net::dim2::Shape::Line,
                                    facing: None,
                                    engages: false,
                                    foe: None,
                                });
                            }
                        }
                        *short.insert(stop)
                    }
                };
                nearest = nearest.min(middle(&mut server, said.side).distance(stop));
                // Soldiers spread out trade blows and mend for a minute or more
                // before one falls, and either side may lose the first.
                let world = server.world_mut();
                let mut soldiers = world.query::<(&Soldier, &Health)>();
                let struck = soldiers.iter(world).any(|(soldier, health)| {
                    soldier.side != said.side && health.current < health.max
                });
                blow |= said.theirs < was || struck;
                if blow && nearest < back / 2.0 {
                    return;
                }
            }
            if Instant::now() >= deadline {
                assert!(
                    nearest < back / 2.0,
                    "the short stop was never walked, came no nearer than {nearest}: {said:?}"
                );
                panic!("no blow landed: {said:?}");
            }
            std::thread::sleep(server_tick());
        }
    }

    /// Where a body driven east from `from` stands after `ticks`, walked by
    /// `rule` alone in an app of its own, and `marks` on it besides.
    fn driven_east<F: bevy::ecs::query::QueryFilter + 'static>(
        from: Vec2,
        ticks: usize,
        marks: impl Bundle,
    ) -> Vec2 {
        use lightyear::input::native::prelude::ActionState;
        use mmorpg_net::dim2::{Driven, MoveIntent, PlayerInput, Position, Velocity, walk};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, walk::<F, ()>);
        let body = app
            .world_mut()
            .spawn((
                ActionState(PlayerInput::Move(MoveIntent {
                    right: true,
                    ..default()
                })),
                Position(from),
                Velocity(Vec2::ZERO),
                Driven,
                marks,
            ))
            .id();
        for _ in 0..ticks {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(server_tick());
            // The schedule alone: `update` would also run the clock on the
            // wall's time, and a busy machine walked one end further.
            app.world_mut().run_schedule(Update);
        }
        app.world().get::<Position>(body).unwrap().0
    }

    /// The client predicts a wade by the very walk the server rules it by, so
    /// the same keys from the same spot in a pond end in the same place on
    /// both ends, and short of where they end on dry ground by the share.
    ///
    /// Asked of the two ends' own walks rather than over a link: a host and
    /// its client ticked in turn on one thread keep no lead between them, so
    /// rollbacks and corrections there count the harness's timing, the same
    /// with a client that walked the water at its own pace or by the rule.
    #[test]
    fn a_wade_is_predicted_as_the_server_walks_it() {
        use mmorpg_net::dim2::{Driven, Soldier};
        use rareicon_world::chunk::TILE_SIZE;
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let pond = (0..400)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |y| {
                    (-ring..=ring)
                        .filter(move |x| x.abs() == ring || y.abs() == ring)
                        .map(move |x| IVec2::new(x, y) * 3)
                })
            })
            .find(|tile| {
                (0..6).all(|k| {
                    let along = *tile + IVec2::X * k;
                    rareicon_world::height::walkable(along)
                        && rareicon_world::wade::depth(along) == 1.0
                        && !rareicon_world::bridge::on_deck(centre(along))
                })
            })
            .expect("a pond near the origin six tiles across");
        let ticks = 30;
        let from = centre(pond);
        let predicted = driven_east::<(With<Predicted>, With<Driven>)>(from, ticks, Predicted);
        let ruled = driven_east::<(With<Driven>, Without<Soldier>)>(from, ticks, ());
        assert_eq!(predicted, ruled, "the client walked the pond its own way");
        // A side's line, off the field's ford, which runs through its middle.
        let dry = rareicon_world::field::field()
            .expect("docs/mapdb holds the war field")
            .line(0);
        let walked = driven_east::<(With<Driven>, Without<Soldier>)>(dry, ticks, ()) - dry;
        let wading = rareicon_world::rule::Rule::Wading.share().less;
        assert!(walked.x > 0.0, "never set off");
        assert!(
            ((ruled - from).x / walked.x - wading).abs() < 0.05,
            "waded {} against {} walked",
            (ruled - from).x,
            walked.x
        );
    }

    #[test]
    fn friends_by_steam_and_the_host_by_netcode_share_one_server() {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);

        let (host_end, server_end) = CrossbeamIo::new_pair();
        let (one_end, one_server) = CrossbeamIo::new_pair();
        let (two_end, two_server) = CrossbeamIo::new_pair();
        let (stranger_end, stranger_server) = CrossbeamIo::new_pair();

        let roster = rareicon_server::Roster::default();
        roster.set([(ONE, "ada".to_string()), (TWO, "grace".to_string())]);
        let mut server = server(server_end);
        server.insert_resource(roster);
        server.finish();
        server.cleanup();
        server.update();
        arrive_by_steam(&mut server, ONE, one_server);
        arrive_by_steam(&mut server, TWO, two_server);
        let refused = arrive_by_steam(&mut server, STRANGER, stranger_server);

        let mut host = netcode_peer(host_end);
        let mut one = steam_peer(ONE, one_end);
        let mut two = steam_peer(TWO, two_end);
        let mut stranger = steam_peer(STRANGER, stranger_end);

        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            server.update();
            host.update();
            one.update();
            two.update();
            stranger.update();
            if sees_own_body(&mut host) && sees_own_body(&mut one) && sees_own_body(&mut two) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "joined: host {:?}, one {:?}, two {:?}",
                host.world().resource::<Accepted>().0,
                one.world().resource::<Accepted>().0,
                two.world().resource::<Accepted>().0,
            );
            std::thread::sleep(server_tick());
        }

        let id = |app: &App| {
            app.world()
                .resource::<Accepted>()
                .0
                .as_ref()
                .unwrap()
                .player_id
        };
        assert_ne!(id(&one), id(&two));
        assert_ne!(id(&host), id(&one));
        assert_ne!(id(&host), id(&two));
        let name = |app: &App| {
            let accepted = app.world().resource::<Accepted>();
            accepted.0.as_ref().unwrap().name.clone()
        };
        assert_eq!(name(&one), "ada");
        assert_eq!(name(&two), "grace");

        assert!(stranger.world().resource::<Accepted>().0.is_none());
        assert!(server.world().get::<Linked>(refused).is_none());
    }
}
