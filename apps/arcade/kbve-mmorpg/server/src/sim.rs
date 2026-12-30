//! The authoritative world.
//!
//! A headless bevy app with avian3d for bodies and lightyear for replication.
//! Movement is server-owned: a client sends what keys it is holding and which
//! way its camera faces, and this decides where the character ends up. The
//! client predicts the same step locally so the character turns on the frame the
//! key goes down, and lightyear rolls it back when the two disagree.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};

use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::input::native::prelude::ActionState;
use lightyear::netcode::prelude::server::TokenUserData;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use mmorpg_net::{
    Guest, MMORPG_PROTOCOL_ID, MmorpgProtocolPlugin, NpcId, Outfit, PlayerId, PlayerInput,
    PlayerName, TICK_HZ,
};

use mmorpg_world::{CHUNK_SIZE, chunk_at, chunk_heights, movement};

use crate::limits::PlayerCount;
use crate::token::unpack_identity;

/// The capsule's radius and the length between its caps, and how far its centre
/// therefore sits above whatever it is standing on.
pub const CAPSULE_RADIUS: f32 = 0.35;
pub const CAPSULE_LENGTH: f32 = 1.1;
pub const STAND_HEIGHT: f32 = CAPSULE_LENGTH / 2.0 + CAPSULE_RADIUS;

/// Players are spread on spawn so two joining at once do not start inside one
/// another and get pushed apart by the solver.
static SPAWN_INDEX: AtomicU32 = AtomicU32::new(0);

/// The netcode private key, kept so the sim and the token endpoint cannot drift.
#[derive(Resource, Clone, Copy)]
pub struct NetcodeKey(pub [u8; 32]);

/// Where the game socket listens.
#[derive(Resource, Clone, Copy)]
pub struct GameAddr(pub SocketAddr);

/// The lightyear server entity.
///
/// Held so that a spawn can tell whether the listener came up before the first
/// client did, and so that the day a second transport is added the replication
/// target can name this entity instead of being resolved by a `single()` that
/// would then panic.
#[derive(Resource, Clone, Copy)]
struct ServerEntity(#[allow(dead_code)] Entity);

/// The connection entity a character belongs to.
#[derive(Component, Clone, Copy)]
struct OwnedBy(Entity);

pub fn build(private_key: [u8; 32], game_addr: SocketAddr, players: PlayerCount) -> App {
    let mut app = App::new();

    let tick = std::time::Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));

    // Headless: no window, no renderer, no audio. `ScheduleRunnerPlugin` drives
    // the loop at the tick rate instead of a compositor doing it.
    app.add_plugins(MinimalPlugins.set(bevy::app::ScheduleRunnerPlugin::run_loop(tick)));
    app.add_plugins(bevy::state::app::StatesPlugin);
    app.add_plugins(bevy::transform::TransformPlugin);

    // avian, with the two plugins lightyear_avian replaces. Leaving them on
    // means two systems writing `Transform` from `Position` on the same frame.
    app.add_plugins(
        PhysicsPlugins::default()
            .build()
            .disable::<PhysicsTransformPlugin>()
            .disable::<PhysicsInterpolationPlugin>(),
    );
    app.add_plugins(lightyear_avian3d::prelude::LightyearAvianPlugin::default());

    app.add_plugins(ServerPlugins {
        tick_duration: tick,
    });
    app.add_plugins(MmorpgProtocolPlugin);

    app.init_resource::<Ground>();
    app.insert_resource(players);
    app.insert_resource(NetcodeKey(private_key));
    app.insert_resource(GameAddr(game_addr));

    app.init_resource::<crate::npc::Brain>();
    app.init_resource::<crate::npc::Pursuit>();

    app.add_systems(
        Startup,
        (start_listening, spawn_landmarks, crate::npc::spawn_dummies),
    );
    // PostStartup, because the grid is stamped with the landmarks and the
    // commands that spawn them have not been applied during `Startup`. It is
    // built from `mmorpg_world::landmarks` rather than from those entities, but
    // keeping the order honest costs nothing and survives the day it is not.
    app.add_systems(PostStartup, crate::npc::build_nav_grid);
    app.add_observer(on_link);
    app.add_observer(on_connected);
    app.add_observer(on_disconnected);
    app.add_systems(
        FixedUpdate,
        (
            drive_players,
            // The shared field is swept before anything reads it, so a dummy
            // steers by this tick's answer rather than last tick's.
            crate::npc::route_to_player,
            crate::npc::steer_dummies,
            stand_on_ground,
            keep_players_apart,
        )
            .chain(),
    );
    // The same plugin the client runs, over bodies this process owns. Its
    // systems sit in `Update`, which this server runs at the tick rate the
    // schedule runner was built with, so a cooldown counts down here at the
    // rate it counts down there.
    app.add_plugins(combat::CombatPlugin);
    app.add_systems(
        Update,
        (
            stream_ground,
            // Before the resolution: a swing asked for this tick is answered
            // this tick, rather than sitting in the queue until the next one.
            crate::combat::swing_from_input.before(combat::CombatSystems),
            (
                crate::combat::publish_health,
                crate::combat::revive_the_dead,
                crate::combat::note_deaths,
            )
                .after(combat::CombatSystems),
        ),
    );

    app
}

/// Open the game port.
fn start_listening(mut commands: Commands, key: Res<NetcodeKey>, addr: Res<GameAddr>) {
    use lightyear::websocket::prelude::endpoint::*;

    // Plaintext on purpose. The pod sits behind the Cilium gateway, which
    // terminates TLS and speaks `ws://` to the backend -- the same shape the
    // other game fleets use. A second certificate inside the pod would be one
    // more thing to rotate for no gain.
    let config = ServerConfig::builder()
        .with_bind_address(addr.0)
        .with_no_encryption();

    let server = commands
        .spawn((
            Server,
            NetcodeServer::new(NetcodeConfig {
                protocol_id: MMORPG_PROTOCOL_ID,
                private_key: key.0,
                client_timeout_secs: 15,
                ..Default::default()
            }),
            LocalAddr(addr.0),
            WebSocketEndpoint { config },
        ))
        .id();

    commands.trigger(Start { entity: server });
    commands.insert_resource(ServerEntity(server));
    info!(
        "[mmorpg-server/sim] listening for players on ws://{}",
        addr.0
    );
}

/// Chebyshev radius in chunks of the ground kept collidable around a player.
///
/// Smaller than the client's view ring on purpose: the server only needs the
/// ground a body can reach before the next tick, not the ground a player can
/// see.
const GROUND_CHUNKS: i32 = 2;

/// The chunk colliders currently spawned, by coordinate.
#[derive(Resource, Default)]
struct Ground(HashMap<IVec2, Entity>);

/// How close two players may stand before the world eases them apart, and how
/// fast it does it.
///
/// Two capsule radii, so they touch rather than overlap. The push is gentle on
/// purpose: this is not collision, it is the world declining to let two bodies
/// occupy one spot, which is what makes a fight readable when several people
/// are swinging at the same thing.
const PERSONAL_SPACE: f32 = CAPSULE_RADIUS * 2.0;
const SEPARATION_SPEED: f32 = 1.5;

/// Ease overlapping players apart.
///
/// Not a collider, and deliberately not: two kinematic bodies do not collide in
/// avian at all -- that is what kinematic means -- and giving players hard
/// collision would mean a body that can be shoved, blocked and wedged by
/// someone else, which is a thing the server would then have to arbitrate.
/// Nudging them is the part that is worth having.
///
/// It runs on the server alone. A client that did this by itself would push its
/// own body somewhere the server does not have it, which is the same disagreement
/// every other part of this file exists to avoid; here it happens once, where
/// everyone can see the result.
fn keep_players_apart(time: Res<Time<Fixed>>, mut players: Query<&mut Position, With<PlayerId>>) {
    let dt = time.delta_secs();
    let mut pairs = players.iter_combinations_mut();
    while let Some([mut a, mut b]) = pairs.fetch_next() {
        let apart = Vec3::new(b.0.x - a.0.x, 0.0, b.0.z - a.0.z);
        let gap = apart.length();
        if gap >= PERSONAL_SPACE {
            continue;
        }
        // Standing in exactly the same spot has no direction to leave by, and
        // two players who spawned on top of each other would otherwise stay
        // there forever. Any direction will do, as long as it is not zero.
        let away = Dir3::new(apart).unwrap_or(Dir3::X);
        let step = (SEPARATION_SPEED * dt).min((PERSONAL_SPACE - gap) * 0.5);
        a.0 -= away * step;
        b.0 += away * step;
    }
}

/// Stand the landmark pillars up, once.
///
/// The client had them and the server did not, so a player who walked into one
/// stopped on their own screen and kept going on everyone else's -- the exact
/// drift that makes a replicated body arrive somewhere its owner never stood.
/// Both halves read the same table out of `mmorpg_world`, so there is nothing
/// to keep in step by hand.
///
/// Unlike the ground these are never streamed: twelve static cuboids cost
/// nothing to keep, and the alternative is a player walking through a pillar
/// during the frame it was being spawned back in.
fn spawn_landmarks(mut commands: Commands) {
    for at in mmorpg_world::landmarks() {
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(
                mmorpg_world::PILLAR.x,
                mmorpg_world::PILLAR.y,
                mmorpg_world::PILLAR.z,
            ),
            Position(at),
        ));
    }
}

/// Keeps a collider under every player and nowhere else.
///
/// The server used to stand everyone on one flat slab while the client walked
/// a heightfield, so every slope was a disagreement the prediction had to lose.
/// Both sides now build from `mmorpg_world::chunk_heights`, so the ground the
/// server simulates is the ground the player sees.
fn stream_ground(
    mut commands: Commands,
    mut ground: ResMut<Ground>,
    players: Query<&Position, With<PlayerId>>,
) {
    let mut wanted: HashSet<IVec2> = HashSet::new();
    for position in &players {
        let center = chunk_at(position.0);
        for dx in -GROUND_CHUNKS..=GROUND_CHUNKS {
            for dz in -GROUND_CHUNKS..=GROUND_CHUNKS {
                wanted.insert(center + IVec2::new(dx, dz));
            }
        }
    }

    ground.0.retain(|coord, entity| {
        let keep = wanted.contains(coord);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });

    for coord in wanted {
        if ground.0.contains_key(&coord) {
            continue;
        }
        let center = mmorpg_world::chunk_center(coord);
        let entity = commands
            .spawn((
                RigidBody::Static,
                Collider::heightfield(chunk_heights(coord), Vec3::new(CHUNK_SIZE, 1.0, CHUNK_SIZE)),
                Position(Vec3::new(center.x, 0.0, center.y)),
            ))
            .id();
        ground.0.insert(coord, entity);
    }
}

/// What `stand_on_ground` moves vertically.
type Standing = (
    &'static mut Position,
    &'static mut LinearVelocity,
    Option<&'static ActionState<PlayerInput>>,
);

/// Anything the world stands on the ground: a player, or one of the server's
/// own bodies.
type IsABody = Or<(With<PlayerId>, With<NpcId>)>;

/// Everything vertical: standing on the ground, leaving it, and coming back.
///
/// A kinematic body is not moved by gravity and is not pushed out of a
/// collider, which is the whole point of one -- so height is entirely this
/// system's to decide, and until it existed every player floated at spawn
/// height for the length of the session. The heightfield under them is the same
/// `mmorpg_world` function the client walks on, so sampling it directly is both
/// cheaper than a cast and exactly what the client will agree with.
///
/// The jump is the protocol's own, finally acted on. Avian integrates a
/// kinematic body's velocity, so the arc is made by setting the upward speed
/// once and subtracting [`movement::GRAVITY`] per tick after -- never by moving
/// the body here as well, which would apply the same fall twice.
///
/// Ground wins ties: a body at or under the terrain is put on it and stopped.
/// That is also what catches a player who walked off something, since nothing
/// here tracks whether they were in the air on purpose. An NPC falls and lands
/// by the same rule; only the jump is a player's.
fn stand_on_ground(time: Res<Time<Fixed>>, mut bodies: Query<Standing, IsABody>) {
    let dt = time.delta_secs();
    for (mut position, mut velocity, action) in &mut bodies {
        let ground = mmorpg_world::height_at(position.0.x, position.0.z) + STAND_HEIGHT;
        // An NPC has no keys to hold. It still falls, still lands, and still
        // stands on the same heightfield -- the jump is the only half of this
        // rule that belongs to a player.
        let wants_up =
            matches!(action.map(|a| a.0), Some(PlayerInput::Move(intent)) if intent.jump);

        if position.0.y <= ground {
            position.0.y = ground;
            velocity.0.y = 0.0;
            if wants_up {
                velocity.0.y = movement::JUMP_SPEED;
            }
        } else {
            velocity.0.y -= movement::GRAVITY * dt;
        }
    }
}

/// lightyear wants a `ReplicationSender` on the connection entity before the
/// connection completes; adding it when the link appears is the documented
/// order.
fn on_link(trigger: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(trigger.entity).insert(ReplicationSender);
}

/// A client finished the netcode handshake: give it a character.
///
/// The name comes out of the token's signed `user_data`, so a client cannot ask
/// to be someone else, and a guest is simply a token that said so.
fn on_connected(
    trigger: On<Add<Connected>>,
    mut commands: Commands,
    server: Option<Res<ServerEntity>>,
    tokens: Query<&TokenUserData>,
    players: Res<PlayerCount>,
) {
    let client = trigger.entity;
    if server.is_none() {
        error!("[mmorpg-server/sim] a client connected before the server entity existed");
        return;
    }

    let who = tokens
        .get(client)
        .map(|data| unpack_identity(&data.0))
        .unwrap_or_else(|_| crate::auth::Identity::guest());

    let index = SPAWN_INDEX.fetch_add(1, Ordering::Relaxed);
    // A ring rather than a line: twenty testers in a row would put the last one
    // forty metres from the first.
    let angle = f32::from(index as u16) * 0.7;
    let radius = 3.0 + (index % 5) as f32;
    let (x, z) = (angle.cos() * radius, angle.sin() * radius);
    let spawn = Vec3::new(x, mmorpg_world::height_at(x, z) + STAND_HEIGHT, z);

    let player = commands
        .spawn((
            PlayerId(index as u64),
            PlayerName(who.name.clone()),
            Guest(who.guest),
            // Counted, for now, which is enough to tell two strangers apart.
            // It is on the wire rather than worked out client-side so that
            // every viewer -- the player themselves included -- is told the
            // same one, and so that an account's saved outfit has somewhere to
            // arrive later without touching the protocol again.
            Outfit(index as u8),
            OwnedBy(client),
            RigidBody::Kinematic,
            Collider::capsule(CAPSULE_RADIUS, CAPSULE_LENGTH),
            Position(spawn),
            Rotation::default(),
            LinearVelocity::default(),
            ActionState::<PlayerInput>::default(),
            // `to_clients` resolves the single `Server` entity in the world,
            // which is exactly what this process has. Adding a second transport
            // later -- WebTransport beside the WebSocket -- turns that lookup
            // into a panic at the first spawn, and the fix then is
            // `ReplicationMode::Server(server, ...)` naming this entity, which
            // is why it is carried in a resource already.
            Replicate::to_clients(NetworkTarget::All),
            ControlledBy {
                owner: client,
                lifetime: Default::default(),
            },
        ))
        .id();

    // Armed after the spawn rather than in it: the bar and the stat block are
    // `mmorpg_rules`' to state, and the spawn should not have to know what a
    // `Combatant` is in order to place a body.
    crate::combat::arm_player(&mut commands, player, spawn);

    players.joined();
    info!(
        name = %who.name,
        guest = who.guest,
        playing = players.get(),
        "[mmorpg-server/sim] {player:?} joined"
    );
}

/// Remove the character when its connection goes.
///
/// Without this a tester who closes the tab leaves a body standing in the world
/// for everyone else, and the next join spawns beside a crowd of ghosts.
fn on_disconnected(
    trigger: On<Add<Disconnected>>,
    mut commands: Commands,
    characters: Query<(Entity, &OwnedBy, &PlayerName)>,
    players: Res<PlayerCount>,
) {
    for (entity, owner, name) in &characters {
        if owner.0 == trigger.entity {
            // Counted down only for a connection that had a character, so a
            // client that dropped mid-handshake -- which never incremented --
            // cannot decrement a slot it never took.
            players.left();
            info!(
                name = %name.0,
                playing = players.get(),
                "[mmorpg-server/sim] {entity:?} left"
            );
            commands.entity(entity).despawn();
        }
    }
}

/// Turn held keys into velocity, once per tick, for every character.
///
/// Speed and the rule that reaches it both come from `mmorpg_world`, so there is
/// nothing here to drift from the client. This server used to walk at 4.2 and
/// sprint at 7.4 while the client walked at 2.2 and ran at 5.5, and since the
/// client picks a remote player's animation from the replicated speed, every
/// stroller was animated as a jogger and every sprinter outran the fastest clip
/// there is.
///
/// Kinematic bodies rather than dynamic: this is a character controller, and a
/// player should not be shoved off a ledge because someone ran into them.
/// Height, jump included, is [`stand_on_ground`]'s and not this one's.
fn drive_players(
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut players: Query<(
        Entity,
        &Position,
        &ActionState<PlayerInput>,
        &mut LinearVelocity,
    )>,
) {
    let dt = time.delta_secs();
    let nose = Collider::sphere(CAPSULE_RADIUS * 0.9);
    for (entity, at, action, mut velocity) in &mut players {
        let wish = match action.0 {
            PlayerInput::Move(intent) => {
                let speed = if intent.sprint {
                    movement::RUN_SPEED
                } else {
                    movement::WALK_SPEED
                };
                intent.to_world_dir() * speed
            }
            PlayerInput::Idle => Vec3::ZERO,
        };
        // Walls, the same way the client finds them. A kinematic body is moved
        // by its velocity and by nothing else -- static colliders do not push
        // one out, which is the whole reason a character controller wants to be
        // kinematic -- so a pillar that stops a player on their own screen did
        // nothing at all here, and the server walked their body clean through
        // it and out the far side of the map.
        let wall = Dir3::new(wish)
            .ok()
            .and_then(|dir| {
                spatial.cast_shape(
                    &nose,
                    at.0,
                    Quat::IDENTITY,
                    dir,
                    &ShapeCastConfig::from_max_distance(movement::WALL_REACH),
                    &SpatialQueryFilter::default().with_excluded_entities([entity]),
                )
            })
            .map(|hit| hit.normal1)
            .filter(|normal| movement::is_wall(*normal))
            .map(|normal| Vec3::new(normal.x, 0.0, normal.z).normalize_or_zero())
            .filter(|normal| normal.length_squared() > 0.5);
        let wish = match wall {
            Some(normal) => {
                let along = movement::slide(wish, normal);
                // A wish that barely survives the slide is a player pressed
                // into a wall, not one walking along it.
                if along.length() < movement::WALL_GLANCE {
                    Vec3::ZERO
                } else {
                    along
                }
            }
            None => wish,
        };

        // Through the shared rule rather than straight to the wish: the client
        // accelerates and swings its heading round over several ticks, and a
        // server that snapped to full speed in the new direction cut every
        // corner its player walked around -- drift that grows with every turn
        // and puts a body where nobody steered it.
        let planar = Vec3::new(velocity.0.x, 0.0, velocity.0.z);
        let next = movement::steer(planar, wish, dt);
        velocity.0.x = next.x;
        velocity.0.z = next.z;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the separation rule for a second of ticks over the given start
    /// positions, and answers with how far apart the two ended up.
    fn settle(a: Vec3, b: Vec3) -> f32 {
        let mut world = World::new();
        let mut time = Time::<Fixed>::default();
        time.advance_by(core::time::Duration::from_secs_f64(
            1.0 / f64::from(TICK_HZ),
        ));
        world.insert_resource(time);
        world.spawn((PlayerId(0), Position(a)));
        world.spawn((PlayerId(1), Position(b)));

        let mut schedule = Schedule::default();
        schedule.add_systems(keep_players_apart);
        for _ in 0..TICK_HZ {
            schedule.run(&mut world);
        }

        let mut found = world.query::<&Position>();
        let all: Vec<Vec3> = found.iter(&world).map(|at| at.0).collect();
        Vec3::new(all[0].x, 0.0, all[0].z).distance(Vec3::new(all[1].x, 0.0, all[1].z))
    }

    /// Two players pressed together end up standing beside each other rather
    /// than inside each other.
    #[test]
    fn overlapping_players_are_eased_apart() {
        let gap = settle(Vec3::ZERO, Vec3::new(0.1, 0.0, 0.0));
        assert!(
            (gap - PERSONAL_SPACE).abs() < 0.01,
            "ended {gap} apart, wanted {PERSONAL_SPACE}"
        );
    }

    /// Two players standing in exactly the same spot have no direction to
    /// leave by, and must not stay there.
    #[test]
    fn players_in_the_same_spot_still_separate() {
        let gap = settle(Vec3::ZERO, Vec3::ZERO);
        assert!(gap > 0.5, "ended {gap} apart, still on top of each other");
    }

    /// Players who are already clear of each other are left alone.
    #[test]
    fn players_with_room_are_not_pushed() {
        let apart = Vec3::new(5.0, 0.0, 0.0);
        let gap = settle(Vec3::ZERO, apart);
        assert!((gap - apart.x).abs() < f32::EPSILON, "moved to {gap} apart");
    }

    /// The push is an ease, not a teleport: a second is long enough to settle
    /// a small overlap and not long enough to hide one that is not settling.
    #[test]
    fn separation_is_gradual() {
        let mut world = World::new();
        let mut time = Time::<Fixed>::default();
        time.advance_by(core::time::Duration::from_secs_f64(
            1.0 / f64::from(TICK_HZ),
        ));
        world.insert_resource(time);
        world.spawn((PlayerId(0), Position(Vec3::ZERO)));
        world.spawn((PlayerId(1), Position(Vec3::new(0.05, 0.0, 0.0))));

        let mut schedule = Schedule::default();
        schedule.add_systems(keep_players_apart);
        schedule.run(&mut world);

        let mut found = world.query::<&Position>();
        let all: Vec<Vec3> = found.iter(&world).map(|at| at.0).collect();
        let moved = all[0].distance(Vec3::ZERO);
        assert!(
            moved <= SEPARATION_SPEED / f32::from(TICK_HZ) + f32::EPSILON,
            "one tick moved a body {moved} m"
        );
    }
}
