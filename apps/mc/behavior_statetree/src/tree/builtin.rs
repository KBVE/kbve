//! Built-in behavior tree leaf nodes.

use crate::types::{BehaviorContext, BehaviorNode, NodeStatus, NpcCommand, NpcObservation};

/// Wander randomly within a radius of the NPC's current position.
pub struct Wander {
    pub radius: f64,
}

impl BehaviorNode<NpcObservation, NpcCommand> for Wander {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        let [x, y, z] = observation.position;
        // Simple deterministic offset based on tick for reproducibility
        let angle = (observation.tick as f64 * 0.1) % std::f64::consts::TAU;
        let target = [
            x + angle.cos() * self.radius,
            y,
            z + angle.sin() * self.radius,
        ];
        (
            NodeStatus::Success,
            vec![NpcCommand::MoveTo { target, speed: 1.0 }],
        )
    }
}

/// Flee from the nearest hostile entity.
pub struct Flee {
    pub flee_distance: f64,
}

impl BehaviorNode<NpcObservation, NpcCommand> for Flee {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        let nearest_hostile = observation
            .nearby_entities
            .iter()
            .filter(|e| e.is_hostile)
            .min_by(|a, b| {
                let da = dist_sq(&observation.position, &a.position);
                let db = dist_sq(&observation.position, &b.position);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });

        let Some(hostile) = nearest_hostile else {
            return (NodeStatus::Failure, vec![]);
        };

        let [nx, ny, nz] = observation.position;
        let [hx, _hy, hz] = hostile.position;
        let dx = nx - hx;
        let dz = nz - hz;
        let dist = (dx * dx + dz * dz).sqrt().max(0.001);
        let target = [
            nx + (dx / dist) * self.flee_distance,
            ny,
            nz + (dz / dist) * self.flee_distance,
        ];

        (
            NodeStatus::Success,
            // Flee at a sprint — being chased by something hostile means
            // base walk speed isn't going to cut it.
            vec![NpcCommand::MoveTo { target, speed: 1.4 }],
        )
    }
}

/// Attack the nearest hostile entity if within range.
pub struct AttackNearest {
    pub range: f64,
}

impl BehaviorNode<NpcObservation, NpcCommand> for AttackNearest {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        let nearest_hostile = observation
            .nearby_entities
            .iter()
            .filter(|e| e.is_hostile)
            .filter(|e| dist_sq(&observation.position, &e.position).sqrt() <= self.range)
            .min_by(|a, b| {
                let da = dist_sq(&observation.position, &a.position);
                let db = dist_sq(&observation.position, &b.position);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });

        match nearest_hostile {
            Some(hostile) => (
                NodeStatus::Success,
                vec![NpcCommand::Attack {
                    target_entity: hostile.entity_id,
                }],
            ),
            None => (NodeStatus::Failure, vec![]),
        }
    }
}

/// Check if the NPC's health is below a threshold (condition node).
pub struct IsHealthLow {
    pub threshold: f32,
}

impl BehaviorNode<NpcObservation, NpcCommand> for IsHealthLow {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        if observation.health < self.threshold {
            (NodeStatus::Success, vec![])
        } else {
            (NodeStatus::Failure, vec![])
        }
    }
}

/// Call for reinforcements when health is in danger range.
///
/// Reads both the per-NPC and global cooldowns from the context. Only emits
/// commands when *both* are clear, then bumps both. The chat broadcast and
/// the reinforcement spawn flow as a single atomic decision in Rust — Java
/// just executes whatever it receives.
pub struct CallAllies {
    pub health_threshold: f32,
    pub reinforcement_count: u32,
}

impl BehaviorNode<NpcObservation, NpcCommand> for CallAllies {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        // Gating: hostiles nearby + low HP + cooldowns clear.
        let has_hostiles = observation.nearby_entities.iter().any(|e| e.is_hostile);
        if !has_hostiles || observation.health >= self.health_threshold {
            return (NodeStatus::Failure, vec![]);
        }

        let tick = ctx.current_tick;
        if !ctx.per_npc.can_fire(tick) || !ctx.global.can_fire(tick) {
            // Throttle silently — no spam, no chat, no spawn.
            return (NodeStatus::Failure, vec![]);
        }

        // Cooldowns satisfied — fire the call. Bump both before returning.
        ctx.per_npc.mark_fired(tick);
        ctx.global.mark_fired(tick);

        (
            NodeStatus::Success,
            vec![
                NpcCommand::Speak {
                    message: "Skeleton roars and calls for his allies!".to_string(),
                },
                NpcCommand::CallForHelp {
                    count: self.reinforcement_count,
                },
            ],
        )
    }
}

/// Idle for a number of ticks.
pub struct Idle {
    pub ticks: u32,
}

impl BehaviorNode<NpcObservation, NpcCommand> for Idle {
    fn evaluate(
        &self,
        _observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        (
            NodeStatus::Success,
            vec![NpcCommand::Idle { ticks: self.ticks }],
        )
    }
}

fn dist_sq(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval;
    use crate::tree::test_support::{cooldowns, friendly, hostile, observation};
    use bevy_behavior::{CooldownState, TickCooldown};

    fn move_target(commands: &[NpcCommand]) -> ([f64; 3], f64) {
        match commands {
            [NpcCommand::MoveTo { target, speed }] => (*target, *speed),
            other => panic!("expected a single MoveTo, got {other:?}"),
        }
    }

    #[test]
    fn wander_is_a_function_of_the_tick() {
        let mut obs = observation();
        obs.tick = 7;

        let (status, first) = eval!(Wander { radius: 8.0 }, obs);
        let (_, again) = eval!(Wander { radius: 8.0 }, obs);

        assert_eq!(status, NodeStatus::Success);
        let (target, _) = move_target(&first);
        let (repeat, _) = move_target(&again);
        assert_eq!(target, repeat);

        obs.tick = 8;
        let (_, later) = eval!(Wander { radius: 8.0 }, obs);
        assert_ne!(move_target(&later).0, target);
    }

    #[test]
    fn wander_stays_on_the_radius_and_keeps_its_height() {
        let mut obs = observation();
        obs.position = [10.0, 64.0, -4.0];
        obs.tick = 3;

        let (_, commands) = eval!(Wander { radius: 6.0 }, obs);
        let (target, speed) = move_target(&commands);

        let dx = target[0] - obs.position[0];
        let dz = target[2] - obs.position[2];
        assert!((dx.hypot(dz) - 6.0).abs() < 1e-9);
        assert_eq!(target[1], obs.position[1]);
        assert_eq!(speed, 1.0);
    }

    #[test]
    fn flee_runs_from_the_nearest_hostile_at_a_sprint() {
        let mut obs = observation();
        obs.nearby_entities = vec![
            hostile(10, [5.0, 64.0, 0.0]),
            hostile(11, [-20.0, 64.0, 0.0]),
        ];

        let (status, commands) = eval!(
            Flee {
                flee_distance: 12.0
            },
            obs
        );
        let (target, speed) = move_target(&commands);

        assert_eq!(status, NodeStatus::Success);
        // Away from entity 10 at x=5, so downhill in x rather than toward -20.
        assert!(target[0] < 0.0);
        assert!((target[0] + 12.0).abs() < 1e-9);
        assert_eq!(target[1], obs.position[1]);
        assert_eq!(speed, 1.4);
    }

    #[test]
    fn flee_ignores_friendly_neighbours() {
        let mut obs = observation();
        obs.nearby_entities = vec![friendly(10, [1.0, 64.0, 0.0])];

        let (status, commands) = eval!(
            Flee {
                flee_distance: 12.0
            },
            obs
        );

        assert_eq!(status, NodeStatus::Failure);
        assert!(commands.is_empty());
    }

    #[test]
    fn flee_survives_a_hostile_standing_inside_the_npc() {
        let mut obs = observation();
        obs.nearby_entities = vec![hostile(10, obs.position)];

        let (status, commands) = eval!(
            Flee {
                flee_distance: 12.0
            },
            obs
        );
        let (target, _) = move_target(&commands);

        assert_eq!(status, NodeStatus::Success);
        assert!(target.iter().all(|c| c.is_finite()));
    }

    #[test]
    fn attack_nearest_picks_the_closest_hostile_in_range() {
        let mut obs = observation();
        obs.nearby_entities = vec![
            hostile(10, [3.0, 64.0, 0.0]),
            hostile(11, [1.0, 64.0, 0.0]),
            friendly(12, [0.5, 64.0, 0.0]),
        ];

        let (status, commands) = eval!(AttackNearest { range: 4.0 }, obs);

        assert_eq!(status, NodeStatus::Success);
        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::Attack { target_entity: 11 }]
        ));
    }

    #[test]
    fn attack_nearest_fails_when_every_hostile_is_out_of_range() {
        let mut obs = observation();
        obs.nearby_entities = vec![hostile(10, [4.5, 64.0, 0.0])];

        let (status, commands) = eval!(AttackNearest { range: 4.0 }, obs);

        assert_eq!(status, NodeStatus::Failure);
        assert!(commands.is_empty());
    }

    #[test]
    fn attack_range_counts_height() {
        let mut obs = observation();
        // Four blocks up a wall: inside the range horizontally, outside it in 3D.
        obs.nearby_entities = vec![hostile(10, [0.0, 68.0, 0.0])];

        let (status, _) = eval!(AttackNearest { range: 3.0 }, obs);

        assert_eq!(status, NodeStatus::Failure);
    }

    #[test]
    fn is_health_low_is_a_strict_threshold() {
        let mut obs = observation();

        obs.health = 6.0;
        assert_eq!(
            eval!(IsHealthLow { threshold: 6.0 }, obs).0,
            NodeStatus::Failure
        );

        obs.health = 5.9;
        assert_eq!(
            eval!(IsHealthLow { threshold: 6.0 }, obs).0,
            NodeStatus::Success
        );
    }

    #[test]
    fn idle_passes_its_tick_count_through() {
        let obs = observation();

        let (status, commands) = eval!(Idle { ticks: 40 }, obs);

        assert_eq!(status, NodeStatus::Success);
        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::Idle { ticks: 40 }]
        ));
    }

    fn call_allies() -> CallAllies {
        CallAllies {
            health_threshold: 10.0,
            reinforcement_count: 3,
        }
    }

    fn wounded_and_cornered() -> NpcObservation {
        let mut obs = observation();
        obs.health = 4.0;
        obs.nearby_entities = vec![hostile(10, [2.0, 64.0, 0.0])];
        obs
    }

    #[test]
    fn call_allies_speaks_and_calls_when_wounded() {
        let obs = wounded_and_cornered();

        let (status, commands) = eval!(call_allies(), obs);

        assert_eq!(status, NodeStatus::Success);
        assert!(matches!(
            commands.as_slice(),
            [
                NpcCommand::Speak { .. },
                NpcCommand::CallForHelp { count: 3 }
            ]
        ));
    }

    #[test]
    fn call_allies_needs_both_a_wound_and_a_hostile() {
        let mut healthy = wounded_and_cornered();
        healthy.health = 20.0;
        assert_eq!(eval!(call_allies(), healthy).0, NodeStatus::Failure);

        let mut alone = wounded_and_cornered();
        alone.nearby_entities.clear();
        assert_eq!(eval!(call_allies(), alone).0, NodeStatus::Failure);
    }

    /// Firing bumps both cooldowns, and either one still running blocks the
    /// next call: the global one is what stops a pack of skeletons from
    /// broadcasting the same line together.
    #[test]
    fn call_allies_is_throttled_by_either_cooldown() {
        let obs = wounded_and_cornered();
        let mut per_npc = TickCooldown::new(100);
        let mut global = TickCooldown::new(40);

        let fire = |per_npc: &mut TickCooldown, global: &mut TickCooldown, tick: u64| {
            let mut ctx = BehaviorContext {
                current_tick: tick,
                per_npc,
                global,
            };
            call_allies().evaluate(&obs, &mut ctx).0
        };

        assert_eq!(fire(&mut per_npc, &mut global, 0), NodeStatus::Success);
        assert_eq!(per_npc.last_fired, Some(0));
        assert_eq!(global.last_fired, Some(0));

        assert_eq!(fire(&mut per_npc, &mut global, 50), NodeStatus::Failure);
        assert_eq!(fire(&mut per_npc, &mut global, 99), NodeStatus::Failure);
        assert_eq!(fire(&mut per_npc, &mut global, 100), NodeStatus::Success);
    }

    /// A blocked call must leave the cooldowns alone, or a throttled NPC would
    /// push its own next chance further out every tick it tried.
    #[test]
    fn a_throttled_call_does_not_extend_its_own_cooldown() {
        let obs = wounded_and_cornered();
        let mut per_npc = TickCooldown::new(100);
        per_npc.mark_fired(0);
        let (_, mut global) = cooldowns();

        let mut ctx = BehaviorContext {
            current_tick: 60,
            per_npc: &mut per_npc,
            global: &mut global,
        };
        let (status, _) = call_allies().evaluate(&obs, &mut ctx);

        assert_eq!(status, NodeStatus::Failure);
        assert_eq!(per_npc.last_fired, Some(0));
    }
}
