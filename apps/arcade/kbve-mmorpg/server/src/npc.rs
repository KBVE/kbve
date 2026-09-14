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
use combat::UseAbility;
use lightyear::prelude::*;
use mmorpg_ai::tuning::{AGGRO_RANGE, SEPARATION_WEIGHT, STANDOFF, STANDOFF_BAND};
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
);

/// Decides where every dummy is walking, once per tick.
///
/// Velocity out, not position: height and the fall that ends a step are
/// `stand_on_ground`'s, exactly as they are for a player, and a system that
/// moved a body here as well would apply the same tick twice.
///
/// No routing around the pillars yet -- the client steers a nav grid and this
/// steers straight at its goal, so a dummy chasing a player past a landmark
/// takes the long way round on one screen and the short way on the server. It
/// is the next thing this file needs; a dummy that walks into a pillar is
/// readable, a dummy nobody else can see was not.
pub fn steer_dummies(
    mut brain: ResMut<Brain>,
    time: Res<Time<Fixed>>,
    players: Query<(Entity, &Position), With<PlayerId>>,
    mut dummies: Query<Dummy, With<NpcId>>,
    mut requests: MessageWriter<UseAbility>,
) {
    let dt = time.delta_secs();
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

    for (me, at, post, health, mut velocity) in &mut dummies {
        if health.is_dead() {
            velocity.0.x = 0.0;
            velocity.0.z = 0.0;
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
            None => apart,
            Some((target, standoff)) => {
                let gap = planar(target - at.0).length();
                // Inside the band, close enough is close enough -- otherwise a
                // dummy steps in and out across the boundary every tick.
                if standoff > 0.0 && gap <= standoff + STANDOFF_BAND {
                    apart
                } else {
                    let toward = planar(target - at.0).normalize_or_zero();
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
