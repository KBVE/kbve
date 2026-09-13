//! Behavior tree nodes — MC-specific extensions.
//!
//! The generic tree engine (BehaviorNode trait, Selector, Sequence, cooldowns,
//! built-in leaves) lives in `bevy_behavior`. This module holds Minecraft-
//! specific leaf nodes that depend on `NpcObservation` fields like `flow_hint`
//! and MC-specific `NpcCommand` variants.
//!
//! `builtin.rs` contains MC-hardcoded leaves (Wander, Flee, etc.) that
//! implement `bevy_behavior::BehaviorNode<NpcObservation, BehaviorContext, NpcCommand>`.
//! A future PR can migrate these to the closure-driven versions in bevy_behavior.

pub mod archetype_nodes;
pub mod builtin;
pub mod flow_nodes;

#[cfg(test)]
pub mod test_support;

#[cfg(test)]
mod tests {
    use crate::eval;
    use crate::tree::builtin::Wander;
    use crate::tree::flow_nodes::{FlowApproach, HasFlowField};
    use crate::tree::test_support::observation;
    use crate::types::{McSelector, McSequence, NodeStatus, NpcCommand};

    /// The arrangement the flow nodes are written for: try the terrain-aware
    /// move, and when there is no field, fall through to the blind orbit
    /// rather than emit nothing.
    #[test]
    fn a_selector_falls_through_a_missing_flow_field_to_wander() {
        let tree = McSelector {
            children: vec![Box::new(FlowApproach), Box::new(Wander { radius: 8.0 })],
        };
        let obs = observation();

        let (status, commands) = eval!(tree, obs);

        assert_eq!(status, NodeStatus::Success);
        assert_eq!(commands.len(), 1);
        // Wander orbits the NPC's own position; FlowApproach would have named
        // the field target instead.
        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::MoveTo { target, .. }] if *target != obs.position
        ));
    }

    #[test]
    fn a_selector_stops_at_the_first_child_that_succeeds() {
        let tree = McSelector {
            children: vec![Box::new(FlowApproach), Box::new(Wander { radius: 8.0 })],
        };
        let mut obs = observation();
        obs.flow_hint.approach_target = Some([5.0, 64.0, 5.0]);

        let (_, commands) = eval!(tree, obs);

        assert!(matches!(
            commands.as_slice(),
            [NpcCommand::MoveTo {
                target: [5.0, 64.0, 5.0],
                ..
            }]
        ));
    }

    /// A guard in front of a flow node: without the field the sequence emits
    /// nothing at all, which is what lets a Selector try the next branch.
    #[test]
    fn a_guarded_sequence_emits_nothing_without_a_field() {
        let tree = McSequence {
            children: vec![Box::new(HasFlowField), Box::new(FlowApproach)],
        };
        let obs = observation();

        let (status, commands) = eval!(tree, obs);

        assert_eq!(status, NodeStatus::Failure);
        assert!(commands.is_empty());
    }

    #[test]
    fn a_guarded_sequence_runs_when_the_field_is_there() {
        let tree = McSequence {
            children: vec![Box::new(HasFlowField), Box::new(FlowApproach)],
        };
        let mut obs = observation();
        obs.flow_hint.approach_target = Some([2.0, 64.0, 2.0]);

        let (status, commands) = eval!(tree, obs);

        assert_eq!(status, NodeStatus::Success);
        assert_eq!(commands.len(), 1);
    }
}
