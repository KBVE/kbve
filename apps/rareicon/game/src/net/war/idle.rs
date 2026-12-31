//! A key that steps through our squads with nothing under way, taking each and
//! looking at it, so none is left standing forgotten at the edge of a fight.

use bevy::prelude::*;
use mmorpg_net::dim2::SquadDoing;

use super::Order;

/// The key that steps to the next squad with nothing to do.
pub(super) const IDLE: KeyCode = KeyCode::Period;

/// Our squads on their feet, unbroken and about nothing, by number, and where
/// the roll says each one's point is.
fn idle(order: &Order) -> Vec<(u8, Vec2)> {
    let squads = order.roll.iter().flat_map(|roll| &roll.squads);
    squads
        .filter(|one| one.doing == SquadDoing::Stand && one.standing > 0 && !one.broken)
        .map(|one| (one.squad, one.at))
        .collect()
}

/// Takes the idle squad after the one chosen alone, or the first, and looks at
/// it.
pub(super) fn next(order: &mut Order) {
    let idle = idle(order);
    let after = match order.chosen.as_slice() {
        [one] => Some(*one),
        _ => None,
    };
    let later = idle
        .iter()
        .find(|(squad, _)| after.is_some_and(|after| *squad > after));
    let (Some((squad, at)), Some(field)) = (
        later.or(idle.first()).copied(),
        order.roll.as_ref().map(|roll| roll.field),
    ) else {
        return;
    };
    order.chosen = vec![squad];
    order.view = at - field;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::{SquadRoll, SquadStance};

    fn squad(squad: u8, doing: SquadDoing, standing: u8, broken: bool) -> SquadRoll {
        SquadRoll {
            squad,
            at: Vec2::new(f32::from(squad) * 100.0, 0.0),
            standing,
            stance: SquadStance::Aggressive,
            broken,
            doing,
            road: Vec::new(),
        }
    }

    #[test]
    fn the_idle_key_steps_round_squads_about_nothing_and_looks_at_each() {
        let mut order = super::super::tests::with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.squads = vec![
            squad(0, SquadDoing::March, 5, false),
            squad(1, SquadDoing::Stand, 5, false),
            squad(2, SquadDoing::Stand, 0, false),
            squad(3, SquadDoing::Stand, 3, true),
            squad(4, SquadDoing::Hold, 5, false),
            squad(5, SquadDoing::Stand, 2, false),
        ];
        let field = roll.field;
        order.heard(roll);
        order.chosen = vec![0, 4];
        next(&mut order);
        assert_eq!(order.chosen, vec![1]);
        assert_eq!(order.view, Vec2::new(100.0, 0.0) - field);
        next(&mut order);
        assert_eq!(order.chosen, vec![5]);
        next(&mut order);
        assert_eq!(order.chosen, vec![1], "it goes round");
    }

    #[test]
    fn with_nobody_idle_the_key_changes_nothing() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![2];
        let view = order.view;
        next(&mut order);
        assert_eq!((order.chosen.clone(), order.view), (vec![2], view));
    }
}
