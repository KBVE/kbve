//! The NPCs, decided here rather than on each client.
//!
//! A dummy the client spawns for itself is a dummy only that client can see.
//! Two testers in the same world each fought a private copy standing in the
//! same spot -- one could kill it while the other watched it swing -- which is
//! the disagreement replication exists to end. So the bodies are spawned here,
//! steered here, and put on the wire with the ids and health the protocol
//! already carries.
//!
//! The decision itself is `mmorpg_ai`, the same crate the client runs, for the
//! same reason movement is `mmorpg_world`: a second implementation of a
//! behaviour tree is a second set of answers.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_behavior::EntitySnapshot;
use bevy_pathfinder::flow_field::FlowField;
use bevy_pathfinder::grid::BlockGrid;
use combat::UseAbility;
use lightyear::prelude::*;
use mmorpg_ai::nav::{block_out, build_grid, field_step, world_to_cell};
use mmorpg_ai::tuning::{
    AGGRO_RANGE, DIRECT_STEER_RANGE, GRID_RADIUS, SEPARATION_WEIGHT, STANDOFF, STANDOFF_BAND,
};
use mmorpg_ai::{DummyView, NpcAction, planar, separation};
use mmorpg_net::{Health, NpcId, Outfit, PlayerId};
use mmorpg_rules::{AUTO_ATTACK, DUMMY_HEALTH};
use mmorpg_world::movement;

use crate::sim::{CAPSULE_LENGTH, CAPSULE_RADIUS, STAND_HEIGHT};

/// How many dummies stand in the ring, matching what the client used to spawn
/// for itself.
const DUMMIES: usize = 3;

/// How far from the origin the ring of posts sits.
const RING_RADIUS: f32 = 9.0;

/// Where a dummy belongs when nothing is attacking it.
///
/// The brain leashes against this, so it is the post rather than the spawn: a
/// body dragged across the field walks back to where it was stationed, not to
/// wherever it happened to be created.
#[derive(Component, Clone, Copy)]
pub struct Post(pub Vec3);

/// The shared behaviour tree.
///
/// One for every dummy, as on the client: the tree keeps cooldowns keyed by the
/// entity it is deciding for, so a single instance answers for the whole ring
/// without the per-body state that would have to be replicated.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Brain(mmorpg_ai::DummyBrain);

/// Where one dummy is walking, when the destination is its own.
///
/// The routing is `mmorpg_ai::nav`, the same code the client predicts with.
#[derive(Component, Default, Deref, DerefMut)]
pub struct Route(pub mmorpg_ai::nav::Route);

/// The walkable grid, with the landmarks stamped into it.
///
/// Built once. The terrain is a pure function of position and the pillars never
/// move, so the grid the server routes on is the grid the client built from the
/// same two facts.
#[derive(Resource)]
pub struct NavGrid(pub BlockGrid);

/// The shared route to the player, recomputed when they change cell.
///
/// One sweep of the grid answers "which way from here" for every dummy heading
/// at the same player, so a crowd costs what one of them would. Rebuilt only on
/// a cell change: the field is the same field until the goal moves, and
/// recomputing per tick would be that sweep paid for thirty times a second.
#[derive(Resource, Default)]
pub struct Pursuit {
    goal: Option<(i32, i32)>,
    field: Option<FlowField>,
}

/// Builds the walkable grid, with the pillars blocked out.
///
/// The blockers are read from `mmorpg_world::landmarks` rather than from the
/// spawned colliders, because the ground chunks are static bodies too and
/// blocking those would block the world. The client stamps the same pillars
/// from a marker component on the same list.
pub fn build_nav_grid(mut commands: Commands) {
    let span = (GRID_RADIUS * 2) as u32;
    let mut grid = build_grid(-GRID_RADIUS, -GRID_RADIUS, span, span);
    let half = Vec2::new(mmorpg_world::PILLAR.x, mmorpg_world::PILLAR.z) * 0.5;
    for at in mmorpg_world::landmarks() {
        block_out(&mut grid, at, Quat::IDENTITY, half);
    }
    commands.insert_resource(NavGrid(grid));
}

/// Recomputes the shared field when the player changes cell.
pub fn route_to_player(
    grid: Option<Res<NavGrid>>,
    players: Query<&Position, With<PlayerId>>,
    mut pursuit: ResMut<Pursuit>,
) {
    let Some(grid) = grid else {
        return;
    };

    // The nearest player would be the better goal with a crowd in the world,
    // but one field is one goal: the first is what the client's single player
    // is, and a field per player is the sweep this exists to avoid. Whoever is
    // not the goal is routed for individually, which is what `Route` is.
    let Some(at) = players.iter().next() else {
        pursuit.goal = None;
        pursuit.field = None;
        return;
    };

    let goal = world_to_cell(at.0);
    if pursuit.goal == Some(goal) {
        return;
    }

    if !grid.0.in_bounds(goal.0, goal.1) || !grid.0.is_walkable(goal.0, goal.1) {
        pursuit.goal = None;
        pursuit.field = None;
        return;
    }

    pursuit.goal = Some(goal);
    pursuit.field = Some(FlowField::compute(&grid.0, &[goal]));
}

/// Stations the ring of dummies.
///
/// The posts are computed the way the client computed them, so a build with an
/// older client still finds its dummies where it expects them rather than
/// beside them.
pub fn spawn_dummies(mut commands: Commands) {
    for index in 0..DUMMIES {
        let angle = index as f32 / DUMMIES as f32 * core::f32::consts::TAU;
        let (x, z) = (angle.cos() * RING_RADIUS, angle.sin() * RING_RADIUS);
        let post = Vec3::new(x, mmorpg_world::height_at(x, z) + STAND_HEIGHT, z);

        let dummy = commands
            .spawn((
                NpcId(index as u64),
                Health::full(DUMMY_HEALTH as u16),
                // The same counted outfit a player gets, so a dummy is dressed from
                // the pack rather than arriving as an untextured body.
                Outfit(index as u8),
                Post(post),
                RigidBody::Kinematic,
                Collider::capsule(CAPSULE_RADIUS, CAPSULE_LENGTH),
                Position(post),
                Rotation::default(),
                LinearVelocity::default(),
                Route::default(),
                Replicate::to_clients(NetworkTarget::All),
            ))
            .id();

        crate::combat::arm_dummy(&mut commands, dummy, DUMMY_HEALTH, post);
    }
}

/// What the steering needs from one dummy.
type Dummy = (
    Entity,
    &'static Position,
    &'static Post,
    &'static Health,
    &'static mut LinearVelocity,
    &'static mut Route,
);

/// Decides where every dummy is walking, once per tick.
///
/// Velocity out, not position: height and the fall that ends a step are
/// `stand_on_ground`'s, exactly as they are for a player, and a system that
/// moved a body here as well would apply the same tick twice.
///
/// Routed the way the client routes: the shared flow field for the chase, a
/// search of its own for the walk home, and a straight line only when the
/// target is close enough that there is nothing in between. All three are
/// `mmorpg_ai::nav`, so a dummy takes the same way round a pillar on the server
/// as the client drew it taking.
pub fn steer_dummies(
    mut brain: ResMut<Brain>,
    time: Res<Time<Fixed>>,
    pursuit: Res<Pursuit>,
    grid: Option<Res<NavGrid>>,
    players: Query<(Entity, &Position), With<PlayerId>>,
    mut dummies: Query<Dummy, With<NpcId>>,
    mut requests: MessageWriter<UseAbility>,
) {
    let dt = time.delta_secs();
    // Spent across the whole ring, not per dummy: a crowd that all went stale
    // on the same tick would otherwise pay for a full search each.
    let mut searched = 0;
    let tick = time.elapsed_secs_f64() as u64;

    let seen: Vec<EntitySnapshot> = players
        .iter()
        .map(|(entity, at)| EntitySnapshot {
            entity_id: entity.to_bits(),
            entity_type: "player".to_string(),
            position: [at.0.x as f64, at.0.y as f64, at.0.z as f64],
            health: 1.0,
            is_hostile: true,
        })
        .collect();

    // Read before any of it is steered, so separation sees one frame's crowd
    // rather than half of this one and half of the last.
    let crowd: Vec<(u64, Vec3)> = dummies
        .iter()
        .map(|(entity, at, ..)| (entity.to_bits(), at.0))
        .collect();

    for (me, at, post, health, mut velocity, mut route) in &mut dummies {
        if health.is_dead() {
            velocity.0.x = 0.0;
            velocity.0.z = 0.0;
            route.clear();
            continue;
        }

        let view = DummyView::new(
            at.0,
            post.0,
            f32::from(health.current),
            f32::from(health.max),
            seen.clone(),
            tick,
        );

        let actions = brain.decide(&view);
        let goal = actions.iter().find_map(|action| match action {
            NpcAction::Approach(target) => Some((*target, 0.0)),
            NpcAction::Engage(target) => Some((*target, STANDOFF)),
            NpcAction::Hold | NpcAction::Strike(_) => None,
        });

        // The swing the tree asked for, aimed at the entity its snapshot named.
        // Asked for every tick it is in reach, exactly as a held key is: the
        // cooldown refuses the rest, and the refusal is dropped rather than
        // queued -- a dummy has nothing to retry for.
        if let Some(victim) = actions.iter().find_map(|action| match action {
            NpcAction::Strike(id) => Entity::try_from_bits(*id),
            _ => None,
        }) {
            requests.write(UseAbility {
                caster: me,
                slot: AUTO_ATTACK,
                target: Some(victim),
            });
        }

        let apart = separation(me.to_bits(), at.0, &crowd);

        // Still pushed apart while holding: a ring that arrives at its posts
        // overlapping has nothing else to sort it out.
        let wish = match goal {
            None => {
                route.clear();
                apart
            }
            Some((target, standoff)) => {
                let gap = planar(target - at.0).length();
                // Inside the band, close enough is close enough -- otherwise a
                // dummy steps in and out across the boundary every tick.
                if standoff > 0.0 && gap <= standoff + STANDOFF_BAND {
                    route.clear();
                    apart
                } else {
                    // Close in there is nothing to route around, and the
                    // field's last step is the player's own cell, so following
                    // it to the end is what walks a dummy into them.
                    let step = if gap <= DIRECT_STEER_RANGE {
                        route.clear();
                        target
                    } else if let Some(step) = pursuit
                        .field
                        .as_ref()
                        .zip(pursuit.goal)
                        .and_then(|(field, goal)| field_step(field, goal, at.0, target))
                    {
                        // The shared chase. One sweep already answers this for
                        // everyone heading at the player, so no dummy pays for
                        // its own.
                        route.clear();
                        step
                    } else {
                        // A destination of this dummy's own -- its post, most
                        // of the time. The field knows nothing about it, and
                        // without this the dummy walked at it through whatever
                        // stood between.
                        grid.as_deref()
                            .and_then(|grid| route.follow(&grid.0, at.0, target, &mut searched))
                            .unwrap_or(target)
                    };

                    let toward = planar(step - at.0).normalize_or_zero();
                    (toward + apart * SEPARATION_WEIGHT).normalize_or_zero()
                }
            }
        };

        let speed = if view.intruder(AGGRO_RANGE).is_some() {
            movement::RUN_SPEED
        } else {
            movement::WALK_SPEED
        };

        // The shared acceleration, the same call `drive_players` makes: a body
        // that snapped to full speed in a new direction would cut every corner
        // a player watches it walk around.
        let here = Vec3::new(velocity.0.x, 0.0, velocity.0.z);
        let next = movement::steer(here, wish * speed, dt);
        velocity.0.x = next.x;
        velocity.0.z = next.z;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::TICK_HZ;

    /// Steers one dummy for a second of ticks against a player standing at
    /// `player`, and answers with the velocity it settled on.
    fn steer(dummy_at: Vec3, post: Vec3, health: Health, player: Option<Vec3>) -> Vec3 {
        let mut world = World::new();
        let mut time = Time::<Fixed>::default();
        time.advance_by(core::time::Duration::from_secs_f64(
            1.0 / f64::from(TICK_HZ),
        ));
        world.insert_resource(time);
        world.init_resource::<Brain>();
        world.init_resource::<Pursuit>();
        // The steering asks for a swing through this, so the queue has to exist
        // even when the test is only reading where a dummy walked.
        world.init_resource::<Messages<UseAbility>>();

        if let Some(player) = player {
            world.spawn((PlayerId(0), Position(player)));
        }
        let dummy = world
            .spawn((
                NpcId(0),
                health,
                Post(post),
                Position(dummy_at),
                LinearVelocity::default(),
                Route::default(),
            ))
            .id();

        let mut schedule = Schedule::default();
        schedule.add_systems(steer_dummies);
        for _ in 0..TICK_HZ {
            schedule.run(&mut world);
        }

        world.get::<LinearVelocity>(dummy).expect("velocity").0
    }

    #[test]
    fn a_dummy_walks_at_a_player_who_came_close() {
        let post = Vec3::new(9.0, 0.0, 0.0);
        let velocity = steer(
            post,
            post,
            Health::full(DUMMY_HEALTH as u16),
            Some(Vec3::ZERO),
        );

        // Toward the origin, which is where the intruder is standing.
        assert!(
            velocity.x < -0.5,
            "expected the dummy to close on the player, got {velocity:?}"
        );
    }

    #[test]
    fn a_dummy_alone_at_its_post_stands_still() {
        let post = Vec3::new(9.0, 0.0, 0.0);
        let velocity = steer(post, post, Health::full(DUMMY_HEALTH as u16), None);

        assert!(
            velocity.length() < 0.1,
            "expected the dummy to hold its post, got {velocity:?}"
        );
    }

    #[test]
    fn a_dead_dummy_is_not_steered() {
        let post = Vec3::new(9.0, 0.0, 0.0);
        let dead = Health {
            current: 0,
            max: DUMMY_HEALTH as u16,
        };
        let velocity = steer(post, post, dead, Some(Vec3::ZERO));

        assert_eq!(
            velocity,
            Vec3::ZERO,
            "a corpse walked at the player who killed it"
        );
    }

    /// A dummy with a pillar between it and the player walks around the stone
    /// rather than into it.
    ///
    /// The whole point of the routing being here: before it, the server steered
    /// straight at the player and pushed a body into a collider it could not
    /// pass, while the client -- which has routed for months -- drew it walking
    /// neatly round. Two worlds, one of them wrong.
    #[test]
    fn a_dummy_walks_around_the_pillar_between_it_and_the_player() {
        let pillar = mmorpg_world::landmarks().next().expect("a landmark");
        // Out along the ring's own radius, so the pillar sits squarely between
        // the two of them.
        let outward = Vec3::new(pillar.x, 0.0, pillar.z).normalize();
        let ground = |at: Vec3| Vec3::new(at.x, mmorpg_world::height_at(at.x, at.z), at.z);
        let player = ground(Vec3::new(pillar.x, 0.0, pillar.z) + outward * 4.0);
        let dummy_at = ground(Vec3::new(pillar.x, 0.0, pillar.z) - outward * 4.0);

        let mut world = World::new();
        let mut time = Time::<Fixed>::default();
        time.advance_by(core::time::Duration::from_secs_f64(
            1.0 / f64::from(TICK_HZ),
        ));
        world.insert_resource(time);
        world.init_resource::<Brain>();
        world.init_resource::<Pursuit>();
        world.init_resource::<Messages<UseAbility>>();

        world.spawn((PlayerId(0), Position(player)));
        let dummy = world
            .spawn((
                NpcId(0),
                Health::full(DUMMY_HEALTH as u16),
                // Posted where it stands, so the only reason to move is the
                // intruder rather than a walk home.
                Post(dummy_at),
                Position(dummy_at),
                LinearVelocity::default(),
                Route::default(),
            ))
            .id();

        let mut startup = Schedule::default();
        startup.add_systems(build_nav_grid);
        startup.run(&mut world);

        let mut schedule = Schedule::default();
        schedule.add_systems((route_to_player, steer_dummies).chain());
        schedule.run(&mut world);

        let velocity = world.get::<LinearVelocity>(dummy).expect("velocity").0;
        let steered = Vec3::new(velocity.x, 0.0, velocity.z).normalize_or_zero();
        let straight = planar(player - dummy_at).normalize_or_zero();

        assert!(
            steered.length() > 0.1,
            "the dummy did not move at all: {velocity:?}"
        );
        assert!(
            steered.dot(straight) < 0.9,
            "the dummy steered straight at the player through the pillar \
             (steered {steered:?}, straight line {straight:?})"
        );
    }

    #[test]
    fn the_ring_puts_every_dummy_on_the_ground() {
        let mut world = World::new();
        let mut schedule = Schedule::default();
        schedule.add_systems(spawn_dummies);
        schedule.run(&mut world);

        let mut found = world.query::<(&NpcId, &Position, &Health)>();
        let all: Vec<(u64, Vec3, Health)> = found
            .iter(&world)
            .map(|(id, at, health)| (id.0, at.0, *health))
            .collect();

        assert_eq!(all.len(), DUMMIES, "the ring is the wrong size");
        for (id, at, health) in all {
            let ground = mmorpg_world::height_at(at.x, at.z) + STAND_HEIGHT;
            assert!(
                (at.y - ground).abs() < 0.01,
                "dummy {id} was stationed at {at:?}, not on the ground at {ground}"
            );
            assert_eq!(health, Health::full(DUMMY_HEALTH as u16));
        }
    }
}
