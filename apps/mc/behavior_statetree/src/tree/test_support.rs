//! Fixtures for the leaf-node tests.
//!
//! Every leaf reads an `NpcObservation` and a `BehaviorContext`, so building
//! those by hand in each test would bury the one field the test is about in
//! twelve that it is not.

use bevy_behavior::{EntitySnapshot, TickCooldown};

use crate::types::{FlowFieldHint, NpcObservation};

/// An observation with nothing interesting in it: full health, at the origin,
/// no neighbours, no flow field. Tests set the field they are about.
pub fn observation() -> NpcObservation {
    NpcObservation {
        entity_id: 1,
        epoch: 0,
        position: [0.0, 64.0, 0.0],
        health: 20.0,
        nearby_entities: vec![],
        nearby_blocks: vec![],
        current_goal: None,
        tick: 0,
        entity_kind: "skeleton".to_string(),
        owner_entity: None,
        flow_hint: FlowFieldHint::default(),
    }
}

/// A hostile neighbour at `position`. `entity_id` is what the attack and shoot
/// nodes are expected to name, so it is the first argument.
pub fn hostile(entity_id: u64, position: [f64; 3]) -> EntitySnapshot {
    EntitySnapshot {
        entity_id,
        entity_type: "player".to_string(),
        position,
        health: 20.0,
        is_hostile: true,
    }
}

/// A neighbour the NPC has no quarrel with.
pub fn friendly(entity_id: u64, position: [f64; 3]) -> EntitySnapshot {
    EntitySnapshot {
        is_hostile: false,
        ..hostile(entity_id, position)
    }
}

/// Two cooldowns that have never fired, for the nodes that take a context but
/// do not read it.
pub fn cooldowns() -> (TickCooldown, TickCooldown) {
    (TickCooldown::new(0), TickCooldown::new(0))
}

/// Run a node against an observation at `tick` with fresh cooldowns.
///
/// `macro` rather than a function: `BehaviorContext` borrows both cooldowns
/// mutably, so a helper returning one would be returning a borrow of its own
/// locals.
#[macro_export]
macro_rules! eval {
    ($node:expr, $observation:expr) => {{
        let (mut per_npc, mut global) = $crate::tree::test_support::cooldowns();
        let mut ctx = $crate::types::BehaviorContext {
            current_tick: $observation.tick,
            per_npc: &mut per_npc,
            global: &mut global,
        };
        $crate::types::BehaviorNode::evaluate(&$node, &$observation, &mut ctx)
    }};
}
