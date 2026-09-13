//! Flow-field-aware behavior tree leaf nodes.
//!
//! These nodes read the `FlowFieldHint` on the `NpcObservation` to make
//! terrain-aware movement decisions. When no flow field data is available
//! (Java hasn't sent map data yet, or the NPC is outside the grid), they
//! return `Failure` so the behavior tree falls through to the classic
//! blind `Wander` / `Flee` nodes.

use crate::types::{BehaviorContext, BehaviorNode, NodeStatus, NpcCommand, NpcObservation};

/// Move toward the nearest player using the precomputed flow field.
///
/// Unlike the blind `Wander` which orbits at a fixed radius, this node
/// follows the BFS-optimal path around walls, water, and cliffs. Falls
/// through to `Failure` if no flow field data is available so the tree
/// can try classic movement as a fallback.
pub struct FlowApproach;

impl BehaviorNode<NpcObservation, NpcCommand> for FlowApproach {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        let Some(target) = observation.flow_hint.approach_target else {
            return (NodeStatus::Failure, vec![]);
        };

        (
            NodeStatus::Success,
            vec![NpcCommand::MoveTo { target, speed: 1.0 }],
        )
    }
}

/// Flee from all players using the precomputed flee flow field.
///
/// Unlike the blind `Flee` which runs in a straight line away from the
/// nearest hostile, this follows the flow field to find paths that
/// actually lead somewhere safe (around walls, through doors, etc.).
pub struct FlowFlee;

impl BehaviorNode<NpcObservation, NpcCommand> for FlowFlee {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        let Some(target) = observation.flow_hint.flee_target else {
            return (NodeStatus::Failure, vec![]);
        };

        (
            NodeStatus::Success,
            vec![NpcCommand::MoveTo { target, speed: 1.4 }],
        )
    }
}

/// Move toward the nearest detected chokepoint / flow gate.
///
/// Useful for ambush behavior — the skeleton moves to a strategically
/// important narrow passage and waits for players to come through.
/// Falls through if no gates are detected in the current grid.
pub struct PatrolGate;

impl BehaviorNode<NpcObservation, NpcCommand> for PatrolGate {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        let Some(gate_pos) = observation.flow_hint.nearest_gate else {
            return (NodeStatus::Failure, vec![]);
        };

        (
            NodeStatus::Success,
            vec![NpcCommand::MoveTo {
                target: gate_pos,
                speed: 1.0,
            }],
        )
    }
}

/// Condition node: check if the flow field data is available.
///
/// Succeeds if the NPC has a valid flow field hint (Java has sent map
/// data and the NPC is within the scanned region). Useful as a guard
/// before flow-aware nodes in a Sequence.
pub struct HasFlowField;

impl BehaviorNode<NpcObservation, NpcCommand> for HasFlowField {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        if observation.flow_hint.approach_target.is_some() {
            (NodeStatus::Success, vec![])
        } else {
            (NodeStatus::Failure, vec![])
        }
    }
}

/// Condition node: check if a player is within a certain BFS distance.
///
/// Uses the flow field distance (terrain-aware, not straight line).
/// Succeeds if the nearest player is within `max_distance` BFS steps.
pub struct PlayerWithinFlowDistance {
    pub max_distance: u32,
}

impl BehaviorNode<NpcObservation, NpcCommand> for PlayerWithinFlowDistance {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        match observation.flow_hint.player_distance {
            Some(d) if d <= self.max_distance => (NodeStatus::Success, vec![]),
            _ => (NodeStatus::Failure, vec![]),
        }
    }
}

/// Condition node: check if there are chokepoints nearby.
///
/// Succeeds if at least `min_gates` flow gates are within patrol range.
/// Useful to gate whether the NPC should attempt tactical patrolling
/// or fall back to basic wandering in open terrain.
pub struct HasNearbyGates {
    pub min_gates: u32,
}

impl BehaviorNode<NpcObservation, NpcCommand> for HasNearbyGates {
    fn evaluate(
        &self,
        observation: &NpcObservation,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcCommand>) {
        if observation.flow_hint.gates_in_range >= self.min_gates {
            (NodeStatus::Success, vec![])
        } else {
            (NodeStatus::Failure, vec![])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval;
    use crate::tree::test_support::observation;

    /// The whole point of these nodes: an NPC outside the scanned region, or
    /// one whose Java side has not sent map data yet, must fall through to the
    /// blind nodes rather than stand still.
    #[test]
    fn every_flow_node_fails_without_a_field() {
        let obs = observation();

        assert_eq!(eval!(FlowApproach, obs).0, NodeStatus::Failure);
        assert_eq!(eval!(FlowFlee, obs).0, NodeStatus::Failure);
        assert_eq!(eval!(PatrolGate, obs).0, NodeStatus::Failure);
        assert_eq!(eval!(HasFlowField, obs).0, NodeStatus::Failure);
        assert_eq!(
            eval!(PlayerWithinFlowDistance { max_distance: 8 }, obs).0,
            NodeStatus::Failure
        );
        assert_eq!(
            eval!(HasNearbyGates { min_gates: 1 }, obs).0,
            NodeStatus::Failure
        );
    }

    #[test]
    fn flow_approach_walks_to_the_field_target() {
        let mut obs = observation();
        obs.flow_hint.approach_target = Some([12.0, 64.0, -3.0]);

        let (status, commands) = eval!(FlowApproach, obs);

        assert_eq!(status, NodeStatus::Success);
        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::MoveTo {
                target: [12.0, 64.0, -3.0],
                speed
            }] if *speed == 1.0
        ));
    }

    /// Fleeing is a sprint and approaching is not; the two nodes emit the same
    /// command otherwise, so the speed is the only thing separating them.
    #[test]
    fn flow_flee_sprints() {
        let mut obs = observation();
        obs.flow_hint.flee_target = Some([-8.0, 64.0, 0.0]);

        let (status, commands) = eval!(FlowFlee, obs);

        assert_eq!(status, NodeStatus::Success);
        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::MoveTo { speed, .. }] if *speed == 1.4
        ));
    }

    #[test]
    fn patrol_gate_walks_to_the_nearest_chokepoint() {
        let mut obs = observation();
        obs.flow_hint.nearest_gate = Some([4.0, 64.0, 9.0]);

        let (status, commands) = eval!(PatrolGate, obs);

        assert_eq!(status, NodeStatus::Success);
        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::MoveTo {
                target: [4.0, 64.0, 9.0],
                ..
            }]
        ));
    }

    /// `HasFlowField` reads the approach target specifically: a flee-only hint
    /// is not a field as far as the guard is concerned.
    #[test]
    fn has_flow_field_reads_the_approach_target() {
        let mut obs = observation();
        obs.flow_hint.flee_target = Some([1.0, 64.0, 1.0]);
        assert_eq!(eval!(HasFlowField, obs).0, NodeStatus::Failure);

        obs.flow_hint.approach_target = Some([1.0, 64.0, 1.0]);
        assert_eq!(eval!(HasFlowField, obs).0, NodeStatus::Success);
    }

    #[test]
    fn player_within_flow_distance_includes_its_bound() {
        let mut obs = observation();

        obs.flow_hint.player_distance = Some(8);
        assert_eq!(
            eval!(PlayerWithinFlowDistance { max_distance: 8 }, obs).0,
            NodeStatus::Success
        );

        obs.flow_hint.player_distance = Some(9);
        assert_eq!(
            eval!(PlayerWithinFlowDistance { max_distance: 8 }, obs).0,
            NodeStatus::Failure
        );
    }

    /// BFS distance, not straight line: a player one block away through a wall
    /// is far, and that is the number this node is meant to read.
    #[test]
    fn player_within_flow_distance_ignores_straight_line_proximity() {
        let mut obs = observation();
        obs.nearby_entities = vec![crate::tree::test_support::hostile(10, [1.0, 64.0, 0.0])];
        obs.flow_hint.player_distance = Some(64);

        assert_eq!(
            eval!(PlayerWithinFlowDistance { max_distance: 8 }, obs).0,
            NodeStatus::Failure
        );
    }

    #[test]
    fn has_nearby_gates_includes_its_bound() {
        let mut obs = observation();

        obs.flow_hint.gates_in_range = 1;
        assert_eq!(
            eval!(HasNearbyGates { min_gates: 2 }, obs).0,
            NodeStatus::Failure
        );

        obs.flow_hint.gates_in_range = 2;
        assert_eq!(
            eval!(HasNearbyGates { min_gates: 2 }, obs).0,
            NodeStatus::Success
        );
    }
}
