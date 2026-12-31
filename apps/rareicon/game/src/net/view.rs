//! Telling the server where a commander is looking, which decides what it
//! sends: a pan is a stream of frames, and the link hears a few words of it.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::view::ViewAt;

use crate::actor::camera::Pan;
use crate::actor::player::Player;
use crate::front::WarSim;

/// Seconds between two words: a cell is crossed in over a second at a pan's
/// speed, and sight only moves on a crossing.
const TOLD_EVERY: f32 = 0.2;

/// World pixels the view moves before it is worth a word: well inside the
/// slack a cell allows before sight moves.
const WORTH_TELLING: f32 = 32.0;

#[derive(Default)]
struct Told {
    at: Option<Vec2>,
    since: f32,
}

impl Told {
    /// Takes the view's place and the seconds since last asked, and says
    /// whether the server has to hear of it.
    fn due(&mut self, at: Vec2, seconds: f32) -> bool {
        self.since += seconds;
        let moved = self
            .at
            .is_none_or(|told| told.distance(at) >= WORTH_TELLING);
        if !moved || self.since < TOLD_EVERY {
            return false;
        }
        self.at = Some(at);
        self.since = 0.0;
        true
    }
}

fn tell(
    time: Res<Time<Real>>,
    pan: Res<Pan>,
    player: Query<&Transform, With<Player>>,
    mut senders: Query<&mut MessageSender<ViewAt>, With<Connected>>,
    mut told: Local<Told>,
) {
    // A new link has heard nothing, however much the last one did.
    if senders.is_empty() {
        told.at = None;
        return;
    }
    let Ok(player) = player.single() else {
        return;
    };
    let at = player.translation.truncate() + pan.0;
    if told.due(at, time.delta_secs()) {
        for mut sender in &mut senders {
            sender.send::<GameChannel>(ViewAt { at });
        }
    }
}

pub struct NetViewPlugin;

impl Plugin for NetViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, tell.run_if(resource_exists::<WarSim>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pan_is_told_a_few_times_a_second_however_many_frames_it_takes() {
        let mut told = Told::default();
        let frame = 1.0 / 120.0;
        let mut at = Vec2::ZERO;
        let mut words = 0;
        for _ in 0..240 {
            at.x += 4.0;
            words += u32::from(told.due(at, frame));
        }
        assert!((8..=11).contains(&words), "{words} words in two seconds");
    }

    #[test]
    fn a_view_at_rest_says_nothing_more() {
        let mut told = Told::default();
        assert!(told.due(Vec2::ONE, TOLD_EVERY));
        for _ in 0..100 {
            assert!(!told.due(Vec2::ONE, TOLD_EVERY));
        }
    }

    /// Where a pan stops is told even though it stopped between two words.
    #[test]
    fn the_end_of_a_pan_is_heard() {
        let mut told = Told::default();
        assert!(told.due(Vec2::ZERO, TOLD_EVERY));
        let end = Vec2::X * WORTH_TELLING;
        assert!(!told.due(end, TOLD_EVERY / 2.0));
        assert!(told.due(end, TOLD_EVERY / 2.0));
        assert_eq!(told.at, Some(end));
    }
}

/// Over the channels a hosted game dials, against the server's whole app.
#[cfg(all(test, feature = "host", not(target_arch = "wasm32")))]
pub(super) mod link {
    use std::time::{Duration, Instant};

    use bevy::time::TimeUpdateStrategy;

    use lightyear::connection::client_of::ClientOf;
    use lightyear::crossbeam::CrossbeamIo;
    use lightyear::netcode::NetcodeServer;
    use lightyear::prelude::client::NetcodeClient;
    use lightyear::prelude::server::{NetcodeConfig, ServerPlugins, Start};
    use mmorpg_net::dim2::Soldier;
    use mmorpg_net::dim2::{Gait, March, PROTOCOL_ID, Position, WarSighting, WarTally};
    use mmorpg_net::{Health, PlayerId};

    use super::super::connect::{Greeted, say_hello};
    use super::*;

    const STALLED_FOR: i32 = 600;

    fn tick() -> Duration {
        Duration::from_secs_f64(1.0 / f64::from(mmorpg_net::TICK_HZ))
    }

    #[derive(Resource)]
    struct Arrival(Vec<CrossbeamIo>);

    fn open(mut arrival: ResMut<Arrival>, mut commands: Commands) {
        if arrival.0.is_empty() {
            return;
        }
        let mut config = NetcodeConfig::default()
            .with_protocol_id(PROTOCOL_ID)
            .with_key([0; 32])
            .with_client_timeout_secs(STALLED_FOR);
        config.server_addr_check = false;
        let server = commands
            .spawn((Name::from("rareicon"), NetcodeServer::new(config)))
            .id();
        commands.trigger(Start { entity: server });
        for io in arrival.0.drain(..) {
            let arrived = commands.spawn((LinkOf { endpoint: server }, io)).id();
            commands.trigger(LinkStart { entity: arrived });
        }
    }

    pub(in crate::net) fn server(io: CrossbeamIo, war: bool) -> App {
        server_of(vec![io], war)
    }

    /// The server, with a link for each of `ios`.
    pub(in crate::net) fn server_of(ios: Vec<CrossbeamIo>, war: bool) -> App {
        let war = war.then_some((rareicon_world::weather::Sky::Forecast, None));
        server_set_up(ios, war)
    }

    /// The server, with a war under a sky and at an hour when there is one.
    pub(in crate::net) fn server_set_up(
        ios: Vec<CrossbeamIo>,
        war: Option<(rareicon_world::weather::Sky, Option<f32>)>,
    ) -> App {
        rareicon_world::warm::WATCH.want();
        std::thread::spawn(rareicon_world::warm::watch);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick()))
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(ServerPlugins {
                tick_duration: tick(),
            })
            .add_plugins(RoomPlugin)
            .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
            .add_plugins(rareicon_server::RareiconServer)
            .insert_resource(Arrival(ios))
            .add_systems(Startup, open);
        if let Some((sky, clock)) = war {
            rareicon_server::war::stage(&mut app, sky, clock);
        }
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    pub(in crate::net) fn commander(io: CrossbeamIo) -> App {
        commander_as(io, 1)
    }

    pub(in crate::net) fn commander_as(io: CrossbeamIo, client_id: u64) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick()))
            .add_plugins(bevy::state::app::StatesPlugin);
        super::super::connect::client(&mut app, |_, _| {});
        app.add_systems(Update, say_hello.run_if(not(resource_exists::<Greeted>)));
        app.finish();
        app.cleanup();
        let auth = Authentication::Manual {
            server_addr: std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
            client_id,
            private_key: [0; 32],
            protocol_id: PROTOCOL_ID,
        };
        let link = app
            .world_mut()
            .spawn((
                NetcodeClient::new(
                    auth,
                    lightyear::prelude::client::NetcodeConfig {
                        client_timeout_secs: STALLED_FOR,
                        ..default()
                    },
                )
                .unwrap(),
                ReplicationReceiver,
                io,
            ))
            .id();
        app.world_mut().trigger(Connect { entity: link });
        app
    }

    pub(in crate::net) fn run_until(
        server: &mut App,
        peer: &mut App,
        what: &str,
        done: impl Fn(&mut App) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(150);
        while !done(peer) {
            assert!(Instant::now() < deadline, "never: {what}");
            server.update();
            peer.update();
            std::thread::sleep(tick());
        }
    }

    pub(in crate::net) fn run_for(server: &mut App, peer: &mut App, ticks: u32) {
        for _ in 0..ticks {
            server.update();
            peer.update();
            std::thread::sleep(tick());
        }
    }

    pub(in crate::net) fn has_body(peer: &mut App) -> bool {
        let world = peer.world_mut();
        world.query::<&PlayerId>().iter(world).next().is_some()
    }

    /// A walker is sent its gait and no position, and only `net::bodies` turns
    /// one into the other, which this end does not run. Not the commander's own
    /// body, a general who is sent wherever the view goes.
    fn soldiers_at(peer: &mut App, at: Vec2, within: f32) -> usize {
        let world = peer.world_mut();
        world
            .query_filtered::<(Option<&Position>, Option<&Gait>), (With<Soldier>, Without<PlayerId>)>()
            .iter(world)
            .filter_map(|(body, gait)| body.map(|body| body.0).or(gait.map(|gait| gait.from)))
            .filter(|place| place.distance(at) <= within)
            .count()
    }

    fn say(peer: &mut App, at: Vec2) {
        let world = peer.world_mut();
        let mut senders = world.query::<&mut MessageSender<ViewAt>>();
        for mut sender in senders.iter_mut(world) {
            sender.send::<GameChannel>(ViewAt { at });
        }
    }

    fn rooms_of<F: bevy::ecs::query::QueryFilter>(server: &mut App) -> Vec<Rooms> {
        let world = server.world_mut();
        world
            .query_filtered::<&Rooms, F>()
            .iter(world)
            .cloned()
            .collect()
    }

    /// Like [`soldiers_at`], of one side only.
    fn of_side_at(peer: &mut App, side: u8, at: Vec2, within: f32) -> usize {
        let world = peer.world_mut();
        world
            .query_filtered::<(&Soldier, Option<&Position>, Option<&Gait>), Without<PlayerId>>()
            .iter(world)
            .filter(|(soldier, ..)| soldier.side == side)
            .filter_map(|(_, body, gait)| body.map(|body| body.0).or(gait.map(|gait| gait.from)))
            .filter(|place| place.distance(at) <= within)
            .count()
    }

    fn on_server_at(server: &mut App, side: u8, at: Vec2, within: f32) -> usize {
        let world = server.world_mut();
        world
            .query::<(&Soldier, &Position)>()
            .iter(world)
            .filter(|(soldier, body)| soldier.side == side && body.0.distance(at) <= within)
            .count()
    }

    /// Moves one soldier of `side`'s first squad to `to`: never a general, and
    /// never an outrider, who sees further and falls sooner than a soldier.
    fn send_one(server: &mut App, side: u8, to: Vec2) {
        let world = server.world_mut();
        let mut soldiers = world.query_filtered::<(&mut Position, &Soldier), Without<PlayerId>>();
        let (mut at, _) = soldiers
            .iter_mut(world)
            .find(|(_, soldier)| soldier.side == side && soldier.squad == 0)
            .unwrap();
        at.0 = to;
    }

    #[test]
    fn a_commander_is_sent_their_own_anywhere_and_the_enemy_only_where_their_own_see() {
        let (ours, theirs) = CrossbeamIo::new_pair();
        let mut server = server(theirs, true);
        let mut peer = commander(ours);
        let field = rareicon_server::war::field();
        // Well clear of everything round the field, and further than a set
        // down soldier walks back towards its squad in the ticks run here.
        const FAR_OFF: f32 = 1200.0;
        run_until(&mut server, &mut peer, "the army in sight", |peer| {
            has_body(peer) && of_side_at(peer, 0, field, 1000.0) > 0
        });

        let away = field + Vec2::new(3000.0, 0.0);
        send_one(&mut server, 0, away);
        run_until(
            &mut server,
            &mut peer,
            "our soldier far off, unlooked at",
            |peer| of_side_at(peer, 0, away, FAR_OFF) > 0,
        );

        let hidden = field + Vec2::new(-3000.0, 0.0);
        send_one(&mut server, 1, hidden);
        say(&mut peer, hidden);
        run_for(&mut server, &mut peer, 90);
        assert!(
            on_server_at(&mut server, 1, hidden, FAR_OFF) > 0,
            "the enemy walked out of where it was hidden"
        );
        assert_eq!(
            of_side_at(&mut peer, 1, hidden, FAR_OFF),
            0,
            "the enemy was sent where none of ours could see it"
        );
        assert!(
            has_body(&mut peer),
            "the commander's body went with the view"
        );

        send_one(&mut server, 0, hidden + Vec2::new(40.0, 0.0));
        run_until(
            &mut server,
            &mut peer,
            "the enemy seen by one of ours",
            |peer| of_side_at(peer, 1, hidden, FAR_OFF) > 0,
        );
    }

    /// Open ground for a walk, further from the field than anything is kept
    /// awake round the commander.
    fn walk_away_from(field: Vec2) -> (Vec2, Vec2) {
        let tile = rareicon_world::TILE_SIZE as f32;
        let open = |at: Vec2| {
            rareicon_world::height::walkable((at / tile).floor().as_ivec2())
                && !mmorpg_net::dim2::in_sanctuary(at)
        };
        (0..64)
            .map(|turn| Vec2::from_angle(turn as f32 / 64.0 * std::f32::consts::TAU))
            .find_map(|way| {
                let (from, to) = (field + way * 3400.0, field + way * 3800.0);
                (0..=20)
                    .all(|step| open(from.lerp(to, step as f32 / 20.0)))
                    .then_some((from, to))
            })
            .expect("some open ground round the field")
    }

    /// Where a side's soldiers stand. The first to arrive leads side nought.
    fn soldiers(server: &mut App, side: u8) -> Vec<Vec2> {
        let world = server.world_mut();
        world
            .query::<(&Position, &Soldier)>()
            .iter(world)
            .filter(|(_, soldier)| soldier.side == side)
            .map(|(at, _)| at.0)
            .collect()
    }

    fn put(server: &mut App, side: u8, to: Vec2) {
        let world = server.world_mut();
        let mut bodies = world.query::<(&mut Position, &Soldier)>();
        for (mut at, soldier) in bodies.iter_mut(world) {
            if soldier.side == side {
                at.0 = to;
            }
        }
    }

    fn wounds(server: &mut App) -> Vec<(Entity, u16)> {
        let world = server.world_mut();
        world
            .query_filtered::<(Entity, &Health), With<Soldier>>()
            .iter(world)
            .map(|(body, health)| (body, health.current))
            .collect()
    }

    /// No view and no body near: asleep, a soldier stands where it was and
    /// lets a blow land.
    #[test]
    fn a_soldier_out_of_sight_marches_and_fights_on() {
        let (ours, theirs) = CrossbeamIo::new_pair();
        let mut server = server(theirs, true);
        let mut peer = commander(ours);
        let field = rareicon_server::war::field();
        run_until(&mut server, &mut peer, "the army in sight", |peer| {
            has_body(peer) && soldiers_at(peer, field, 1000.0) > 0
        });

        let (from, to) = walk_away_from(field);
        put(&mut server, 0, from);
        let world = peer.world_mut();
        let mut senders = world.query::<&mut MessageSender<March>>();
        for mut sender in senders.iter_mut(world) {
            sender.send::<GameChannel>(March {
                squads: (0..6).collect(),
                to,
                queued: false,
                shape: mmorpg_net::dim2::Shape::Line,
                facing: None,
                engages: false,
                foe: None,
            });
        }
        run_for(&mut server, &mut peer, 150);
        let gone = soldiers(&mut server, 0)
            .iter()
            .filter(|at| at.distance(from) > 32.0 && at.distance(to) < at.distance(field))
            .count();
        assert!(gone > 0, "nobody marched out of sight");

        let was = wounds(&mut server);
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            // Held there, or the general walks them back at the army's middle.
            let front = soldiers(&mut server, 0)[0];
            put(&mut server, 1, front + Vec2::X * 32.0);
            let now = wounds(&mut server);
            let struck = was.iter().any(|(body, health)| {
                now.iter()
                    .find(|(one, _)| one == body)
                    .is_none_or(|(_, then)| then < health)
            });
            if struck {
                break;
            }
            assert!(Instant::now() < deadline, "nobody out of sight fought");
            run_for(&mut server, &mut peer, 1);
        }
    }

    #[test]
    fn outside_a_war_a_view_changes_nothing() {
        let (ours, theirs) = CrossbeamIo::new_pair();
        let mut server = server(theirs, false);
        let mut peer = commander(ours);
        run_until(&mut server, &mut peer, "the body in sight", has_body);
        run_for(&mut server, &mut peer, 30);
        let seen = rooms_of::<With<ClientOf>>(&mut server);
        let stood = rooms_of::<With<PlayerId>>(&mut server);
        assert_eq!(seen.len(), 1);

        say(&mut peer, Vec2::splat(100_000.0));
        run_for(&mut server, &mut peer, 60);
        assert_eq!(rooms_of::<With<ClientOf>>(&mut server), seen);
        assert_eq!(rooms_of::<With<PlayerId>>(&mut server), stood);
        assert!(has_body(&mut peer));
    }

    /// Moves `side`'s soldiers of `squad` to round `to`, a pace apart.
    fn put_squad(server: &mut App, side: u8, squad: u8, to: Vec2) {
        let world = server.world_mut();
        let mut bodies = world.query::<(&mut Position, &Soldier)>();
        let mut nth = 0.0;
        for (mut at, soldier) in bodies.iter_mut(world) {
            if soldier.side == side && soldier.squad == squad {
                at.0 = to + Vec2::Y * nth * 12.0;
                nth += 1.0;
            }
        }
    }

    /// What the outriders told this end, kept from inside its frame: a
    /// receiver is cleared in `Last`, before a test could read it.
    #[derive(Resource, Default)]
    struct Heard(Vec<WarSighting>);

    fn listen(mut links: Query<&mut MessageReceiver<WarSighting>>, mut heard: ResMut<Heard>) {
        for mut link in &mut links {
            heard.0.extend(link.receive());
        }
    }

    fn heard(peer: &mut App) -> Vec<WarSighting> {
        std::mem::take(&mut peer.world_mut().resource_mut::<Heard>().0)
    }

    #[derive(Resource, Default)]
    struct Led(Option<u8>);

    fn led(mut links: Query<&mut MessageReceiver<WarTally>>, mut side: ResMut<Led>) {
        for mut link in &mut links {
            for tally in link.receive() {
                side.0 = Some(tally.side);
            }
        }
    }

    fn run_both(server: &mut App, peers: &mut [App; 2], ticks: u32) {
        for _ in 0..ticks {
            server.update();
            for peer in peers.iter_mut() {
                peer.update();
            }
            std::thread::sleep(tick());
        }
    }

    /// Both sides commanded, so the enemy's outriders have a commander of
    /// their own to tell: one told nothing would pass for one told only ours.
    #[test]
    fn an_outrider_tells_its_own_commander_what_it_sees_and_the_enemy_s_tell_them_nothing() {
        let (first, first_end) = CrossbeamIo::new_pair();
        let (second, second_end) = CrossbeamIo::new_pair();
        let mut server = server_of(vec![first_end, second_end], true);
        let mut peers = [commander_as(first, 1), commander_as(second, 2)];
        for peer in &mut peers {
            peer.init_resource::<Heard>()
                .init_resource::<Led>()
                .add_systems(Update, (listen, led));
        }
        let field = rareicon_server::war::field();
        let side_of = |peer: &App| peer.world().resource::<Led>().0;
        let deadline = Instant::now() + Duration::from_secs(150);
        while !peers.iter_mut().all(|peer| {
            side_of(peer).is_some() && has_body(peer) && soldiers_at(peer, field, 1000.0) > 0
        }) {
            assert!(Instant::now() < deadline, "never: both armies in sight");
            run_both(&mut server, &mut peers, 1);
        }
        assert_ne!(side_of(&peers[0]), side_of(&peers[1]));
        if side_of(&peers[0]) != Some(0) {
            peers.swap(0, 1);
        }
        let rider = rareicon_world::array::squads() - 1;
        assert!(rareicon_world::array::rides_out(rider));

        let (far, _) = walk_away_from(field);
        let away = 2.0 * field - far;
        for _ in 0..30 {
            put_squad(&mut server, 0, rider, far);
            put_squad(&mut server, 1, rider, away);
            run_both(&mut server, &mut peers, 1);
        }
        let ranks: Vec<Vec2> = soldiers(&mut server, 0)
            .into_iter()
            .filter(|at| at.distance(far) > 1000.0)
            .collect();
        let line = ranks.iter().sum::<Vec2>() / ranks.len() as f32;
        for peer in &mut peers {
            heard(peer);
        }
        let mut theirs_told = false;
        for _ in 0..120 {
            put_squad(&mut server, 0, rider, far);
            put_squad(&mut server, 1, rider, line + Vec2::X * 60.0);
            run_both(&mut server, &mut peers, 1);
            assert_eq!(
                heard(&mut peers[0]),
                [],
                "told of the enemy's outriders' sighting, or of one ours never saw"
            );
            theirs_told |= heard(&mut peers[1])
                .iter()
                .any(|report| report.squad == rider && report.at.distance(line) < 600.0);
        }
        assert!(theirs_told, "the enemy's outriders never told their own");

        let enemy = soldiers(&mut server, 1)[0];
        put_squad(&mut server, 0, rider, enemy + Vec2::X * 80.0);
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let told = heard(&mut peers[0]);
            if let Some(report) = told.iter().find(|one| one.squad == rider) {
                assert!(report.foes > 0);
                assert!(
                    report.at.distance(enemy) < 600.0,
                    "told of foes at {}",
                    report.at
                );
                break;
            }
            assert!(Instant::now() < deadline, "our outriders never told us");
            run_both(&mut server, &mut peers, 1);
        }
    }

    /// Where each of `side`'s soldiers is, generals aside.
    fn ranks_of(peer: &mut App, side: u8) -> Vec<Vec2> {
        let world = peer.world_mut();
        world
            .query_filtered::<(&Soldier, Option<&Position>, Option<&Gait>), Without<PlayerId>>()
            .iter(world)
            .filter(|(soldier, ..)| soldier.side == side && soldier.squad < 6)
            .filter_map(|(_, body, gait)| body.map(|body| body.0).or(gait.map(|gait| gait.from)))
            .collect()
    }

    /// Asked of the client, not the server: a body never sent, or sent onto
    /// another's place, is a soldier the commander cannot see.
    #[test]
    fn a_commander_is_sent_every_soldier_of_their_army_each_on_a_place_of_its_own() {
        let (ours, theirs) = CrossbeamIo::new_pair();
        let mut server = server(theirs, true);
        let mut peer = commander(ours);
        let raised = 6 * rareicon_world::squad::SCOUTS;
        run_until(&mut server, &mut peer, "the whole army sent", |peer| {
            has_body(peer) && ranks_of(peer, 0).len() == raised
        });
        let ranks = ranks_of(&mut peer, 0);
        let closest = ranks
            .iter()
            .enumerate()
            .flat_map(|(nth, one)| {
                ranks[nth + 1..]
                    .iter()
                    .map(move |other| one.distance(*other))
            })
            .fold(f32::INFINITY, f32::min);
        assert!(
            closest >= rareicon_world::array::drilled().file - 0.5,
            "two soldiers {closest} apart"
        );
    }

    /// The numbers of `side`'s generals the peer has been sent, its own among them.
    fn generals_of(peer: &mut App, side: u8) -> Vec<u8> {
        let world = peer.world_mut();
        let mut generals: Vec<u8> = world
            .query::<&Soldier>()
            .iter(world)
            .filter(|soldier| soldier.side == side && soldier.squad >= 6)
            .map(|soldier| soldier.squad)
            .collect();
        generals.sort_unstable();
        generals
    }

    /// The watch warmed first, as the menu's cover warms it: the army is raised
    /// the tick the commander arrives, and its stand-ins were seen and gone
    /// before their side's room was theirs.
    #[test]
    fn a_commander_is_sent_all_three_of_their_generals() {
        rareicon_world::warm::watch();
        let (ours, theirs) = CrossbeamIo::new_pair();
        let mut server = server(theirs, true);
        let mut peer = commander(ours);
        run_until(&mut server, &mut peer, "a general sent", |peer| {
            has_body(peer) && !generals_of(peer, 0).is_empty()
        });
        run_for(&mut server, &mut peer, 120);
        assert_eq!(generals_of(&mut peer, 0), [6, 7, 8]);
    }
}
