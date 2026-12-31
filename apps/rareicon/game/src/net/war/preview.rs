//! While a march is pointed at and not yet let go, a ghost of where each
//! soldier will stand and which way each squad will face, by the rule the
//! server stands them by: `array`'s headings, places and slots.

use bevy::prelude::*;
use rareicon_world::array;

use super::{CLICK_REACH, Order, middle};
use crate::net::war_marks::Marks;

/// World pixels ahead of a squad's point its facing is marked.
const AHEAD: f32 = 28.0;

/// Where the march pointed at `to`, facing `told` if dragged, would stand
/// each soldier, and a mark ahead of each squad the way it faces.
fn ghosts(order: &Order, to: Vec2, told: Option<Vec2>) -> (Vec<Vec2>, Vec<Vec2>) {
    let side = order.tally.map_or(0, |tally| tally.side);
    let squads: Vec<(u8, Vec2)> = order
        .named()
        .into_iter()
        .filter_map(|squad| {
            let mine = order.seen.iter().filter(|one| one.squad == squad);
            Some((squad, middle(mine.map(|one| one.at))?))
        })
        .collect();
    let middles: Vec<Vec2> = squads.iter().map(|(_, at)| *at).collect();
    let Some(army) = middle(middles.iter().copied()) else {
        return (Vec::new(), Vec::new());
    };
    let (walking, ends) = array::headings(army, to, told, side);
    let dealt = array::dealt(order.shape, &middles, walking);
    let count = squads.len();
    let mut soldiers = Vec::new();
    let mut facings = Vec::new();
    for ((squad, _), place) in squads.iter().zip(dealt) {
        let point = array::across(order.shape, to, ends, place, count);
        let standing = order
            .roll
            .iter()
            .flat_map(|roll| &roll.squads)
            .find(|one| one.squad == *squad)
            .map_or(rareicon_world::squad::SCOUTS, |one| {
                usize::from(one.standing)
            });
        soldiers.extend((0..standing).map(|rank| array::slot(point, ends, rank)));
        facings.push(point + ends * AHEAD);
    }
    (soldiers, facings)
}

/// Lays the ghost over the marks `survey` laid this frame.
pub(super) fn show(order: Res<Order>, mut marks: ResMut<Marks>) {
    let (Some((to, from)), Some(cursor)) = (order.aiming, order.cursor) else {
        return;
    };
    let reach = crate::iso::art_pixel().unwrap_or(1.0) * CLICK_REACH;
    let told = (cursor.distance(from) > reach)
        .then(|| crate::iso::from_window(cursor))
        .flatten()
        .and_then(|toward| (toward - to).try_normalize());
    let (soldiers, facings) = ghosts(&order, to, told);
    for at in soldiers.into_iter().chain(facings) {
        marks.lay(crate::iso::on_the_ground(at), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ghost_stands_every_soldier_of_each_squad_across_the_way_it_is_dragged() {
        let mut order = super::super::tests::with_generals();
        order.chosen = vec![0, 1];
        let to = Vec2::new(150.0, 400.0);
        let (soldiers, facings) = ghosts(&order, to, Some(Vec2::Y));
        assert_eq!(soldiers.len(), 2 * rareicon_world::squad::SCOUTS);
        assert_eq!(facings.len(), 2);
        for (point, ahead) in [soldiers[0], soldiers[rareicon_world::squad::SCOUTS]]
            .into_iter()
            .zip(facings)
        {
            assert!((ahead - point - Vec2::Y * AHEAD).length() < 0.01);
        }
        let (one, other) = (soldiers[0], soldiers[rareicon_world::squad::SCOUTS]);
        assert!((one.y - other.y).abs() < 0.01, "a line along its facing");
        assert!((one.distance(other) - array::lining().across).abs() < 0.01);
    }

    #[test]
    fn with_nobody_to_send_there_is_no_ghost() {
        let order = Order::default();
        assert_eq!(ghosts(&order, Vec2::ZERO, None), (Vec::new(), Vec::new()));
    }
}
