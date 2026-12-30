//! What the mmorpg fights by, in one place both ends read.
//!
//! The `combat` crate owns the maths and knows nothing about this game; this
//! crate is this game's answers to the questions that maths asks. The ability
//! bar, the stat blocks and the health a body starts with are here because the
//! moment the server resolves a swing, a table that lives only in the client is
//! a table the two ends can disagree about -- and a player whose auto-attack
//! hits for 12 locally and 9 on the server watches their own damage numbers lie.
//!
//! Plain data, no ECS. The client hangs these on its entities and the server
//! hangs them on its own, and neither has to agree about what a component is in
//! order to agree about what a hit is worth.
#![deny(missing_docs)]

use combat::{Ability, EffectKind, Millis, Payload, Stats};

/// What a player starts and respawns with.
pub const PLAYER_HEALTH: i32 = 300;

/// What a training dummy starts and respawns with.
pub const DUMMY_HEALTH: i32 = 220;

/// The resource pool every combatant is given.
pub const RESOURCE: i32 = 100;

/// The starting bar.
///
/// Deliberately four different shapes of ability rather than four damage
/// numbers: an instant, a cast, a cooldown, and one that applies an effect
/// instead of dealing damage. Each exercises a different path through the
/// crate, so a regression in any of them shows up by playing rather than only
/// in a test.
pub fn starting_abilities() -> [Ability; 4] {
    [
        // 1 -- the auto-attack. Instant, free, and within arm's length.
        //
        // 150cm, not the 300 it was: two capsules touching are 64cm apart and
        // the arm reaches 55cm past the shoulder, measured out of the clips. A
        // punch thrown from three metres cannot connect with anything, and no
        // amount of IK correction fixes a target outside the arm's reach.
        Ability {
            cooldown: Millis(600),
            ..Ability::attack(12, 150)
        },
        // 2 -- a heavier strike on a real cooldown.
        Ability {
            cost: 10,
            cooldown: Millis(4000),
            ..Ability::attack(34, 150)
        },
        // 3 -- a ranged bolt that has to be stood still for.
        Ability {
            cost: 20,
            cast_time: Millis(1200),
            cooldown: Millis(1500),
            ..Ability::attack(45, 2500)
        },
        // 4 -- a poison, which deals nothing on impact and everything after.
        Ability {
            cost: 15,
            cooldown: Millis(8000),
            payload: Payload::Apply {
                kind: EffectKind::Poison,
                stacks: 3,
                duration: Millis(9000),
            },
            ..Ability::attack(0, 2000)
        },
    ]
}

/// What a player hits and is hit for.
pub fn player_stats() -> Stats {
    Stats {
        power: 6,
        accuracy: 950,
        crit_chance: 150,
        ..Stats::default()
    }
}

/// What a training dummy hits and is hit for.
pub fn dummy_stats() -> Stats {
    Stats {
        armor: 3,
        evasion: 50,
        ..Stats::default()
    }
}

/// The slot the auto-attack sits in.
///
/// Named rather than written as `0` at both ends, because the server reads a
/// slot number off the wire and the client writes one onto it, and the two
/// agreeing is the entire contract.
pub const AUTO_ATTACK: usize = 0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_auto_attack_is_free_and_instant() {
        let bar = starting_abilities();
        let auto = bar[AUTO_ATTACK];
        assert_eq!(
            auto.cost, 0,
            "a free swing is what makes it the auto-attack"
        );
        assert_eq!(auto.cast_time, Millis::ZERO);
    }

    #[test]
    fn a_dummy_outlasts_a_few_swings() {
        // Not a balance assertion -- a guard on the tables being swapped. A
        // dummy that dies to one auto-attack is a typo, not a design.
        let auto = starting_abilities()[AUTO_ATTACK];
        assert!(
            DUMMY_HEALTH > auto.power * 4,
            "a dummy should survive four swings"
        );
    }

    #[test]
    fn starting_abilities_respect_range_and_resource_limits() {
        use combat::{Aim, Denial, Health, Readiness, Resource, Timer, usable};

        for (slot, ability) in starting_abilities().iter().enumerate() {
            assert!((0..=RESOURCE).contains(&ability.cost), "slot {slot}");
            let mut state = Readiness {
                cooldown: Timer::READY,
                global_cooldown: Timer::READY,
                health: Health::new(PLAYER_HEALTH),
                resource: Resource::new(ability.cost),
                stunned: false,
                casting: false,
            };
            let edge = Aim::at(ability.range_cm);
            assert_eq!(usable(ability, &state, edge), Ok(()), "slot {slot}");
            assert_eq!(
                usable(ability, &state, Aim::at(ability.range_cm + 1)),
                Err(Denial::OutOfRange),
                "slot {slot}"
            );
            if ability.cost > 0 {
                state.resource = Resource::new(ability.cost - 1);
                assert_eq!(
                    usable(ability, &state, edge),
                    Err(Denial::NotEnoughResource),
                    "slot {slot}"
                );
            }
        }
    }
}
