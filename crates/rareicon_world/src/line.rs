//! Where the bodies following a leader stand, and how near their places they
//! have to be before they stop walking.
//!
//! Here for the reason [`crate::gates`] is here: a line is walked by the
//! server online and by `actor::duty` offline, and the two were reading their
//! own copies of one table. `mmorpg_net` cannot hold it because the game links
//! that only with the `net` feature, so the offline half could not see it.

use bevy_math::Vec2;

/// Offsets from the leader per slot; slot nought is the leader's own.
///
/// Fanned out behind rather than straight behind: two figures side by side
/// hide nothing, a figure directly behind another is half a figure, and the
/// camera angle would hide a straight line anyway.
pub const FORMATION: [Vec2; 5] = [
    Vec2::ZERO,
    Vec2::new(-22.0, -14.0),
    Vec2::new(22.0, -14.0),
    Vec2::new(-36.0, -30.0),
    Vec2::new(36.0, -30.0),
];

/// Where the body in `slot` should stand, behind `leader`.
///
/// Slots past the end of [`FORMATION`] share the last place, which is a crowd
/// rather than a line -- and a crowd is a problem nobody has yet.
///
/// Drawn in toward the leader as far as it takes to be walked to from them in
/// a straight line: a place behind a wall or inside a house beside them was
/// routed to, and a follower ran round the whole building to stand at it.
/// Never on a bridge's deck while the leader is off one: a body stood there
/// is in the way of a drawbridge, which rises at night. Nor in a tower's core
/// or a lift's shaft the leader is not in: a place in a shaft was ridden to,
/// and a follower beside the lift boarded whichever car came down.
pub fn station(leader: Vec2, slot: usize) -> Vec2 {
    drawn_in(
        leader,
        leader + FORMATION[slot.min(FORMATION.len() - 1)],
        |_| true,
    )
}

/// `place`, or as far out toward it from `leader` as [`station`]'s rule and
/// `open` allow; `leader` where nothing does.
pub(crate) fn drawn_in(leader: Vec2, place: Vec2, open: impl Fn(Vec2) -> bool) -> Vec2 {
    let decked = crate::bridge::on_deck(leader);
    let towered = crate::structures::tower_at(leader);
    DRAWN_IN
        .iter()
        .map(|share| leader.lerp(place, *share))
        .find(|at| {
            !crate::route::blocked(leader, *at, &crate::route::Unknown)
                && (decked || !crate::bridge::on_deck(*at))
                && crate::structures::tower_at(*at).is_none_or(|kind| Some(kind) == towered)
                && open(*at)
        })
        .unwrap_or(leader)
}

/// How far out along its offset a place is tried, furthest first.
const DRAWN_IN: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

/// The slot `who` walks in: its place in `party`'s order with the driven body
/// left out, counted from one so slot nought stays the leader's. `None` for a
/// body not in the party, which walks at the back.
///
/// The driven body is whoever the player has the keys of, which after a
/// takeover is not the first member.
pub fn slot_of<T: PartialEq>(
    party: impl IntoIterator<Item = T>,
    driven: Option<&T>,
    who: &T,
) -> Option<usize> {
    party
        .into_iter()
        .filter(|member| Some(member) != driven)
        .position(|member| member == *who)
        .map(|place| place + 1)
}

/// How near its place a body has to be before it stops walking.
pub const HOLDS_STATION: f32 = 4.0;

/// How far past its place before it sets off again.
///
/// The gap between this and [`HOLDS_STATION`] is the whole of why a follower
/// stands still rather than shuffling: between the two it goes on doing
/// whatever it was doing.
pub const LEAVES_STATION: f32 = 12.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_behind_a_wall_is_drawn_in_to_the_leaders_side() {
        use crate::route::{Unknown, blocked};
        let house = crate::structures::houses().next().unwrap();
        let tile = crate::chunk::TILE_SIZE as f32;
        let behind = house.corner + bevy_math::IVec2::new(1, house.plan.size().y);
        let leader = (behind.as_vec2() + Vec2::splat(0.5)) * tile;
        assert!(
            (1..FORMATION.len()).any(|slot| blocked(leader, leader + FORMATION[slot], &Unknown)),
            "no slot reaches through the wall, so this tests nothing"
        );
        for slot in 1..FORMATION.len() {
            let place = station(leader, slot);
            assert!(
                !blocked(leader, place, &Unknown),
                "slot {slot} at {place} is through the wall from {leader}"
            );
        }
    }

    /// Beside a tower's lift, no follower's place falls in a shaft or the
    /// core its leader is not in.
    #[test]
    fn no_place_falls_in_a_tower_its_leader_is_not_in() {
        let tile = crate::chunk::TILE_SIZE as f32;
        let tower = crate::structures::all().next().unwrap();
        let mut tried = 0;
        for which in 0..crate::structures::CARS {
            let car = tower.car_of(which);
            for dx in -6..=6 {
                for dy in -6..=6 {
                    let leader = car + Vec2::new(dx as f32, dy as f32) * tile / 2.0;
                    let mine = crate::structures::tower_at(leader);
                    for slot in 1..FORMATION.len() {
                        let place = station(leader, slot);
                        let theirs = crate::structures::tower_at(place);
                        assert!(
                            theirs.is_none() || theirs == mine,
                            "slot {slot} of a leader at {leader} ({mine:?}) at {place} ({theirs:?})"
                        );
                        tried += usize::from(mine.is_none());
                    }
                }
            }
        }
        assert!(
            tried > 100,
            "only {tried} places of a leader outside the tower"
        );
    }

    /// About either end of a bridge, no follower's place falls on its deck
    /// while its leader stands off it.
    #[test]
    fn no_place_falls_on_a_deck_its_leader_is_not_on() {
        use crate::bridge::on_deck;
        let tile = crate::chunk::TILE_SIZE as f32;
        let span = (-3..3)
            .flat_map(|y| (-3..3).map(move |x| bevy_math::IVec2::new(x, y)))
            .flat_map(|province| crate::settle::roads_in(province).to_vec())
            .flat_map(|road| road.bridges)
            .next()
            .expect("a bridge near the spawn");
        let (low, high) = span.ends();
        let mut drawn = 0;
        for end in [low, high] {
            for dx in -8..=8 {
                for dy in -8..=8 {
                    let leader = end * tile + Vec2::new(dx as f32, dy as f32) * tile / 2.0;
                    if on_deck(leader) {
                        continue;
                    }
                    for (slot, offset) in FORMATION.iter().enumerate().skip(1) {
                        let place = station(leader, slot);
                        assert!(
                            !on_deck(place),
                            "slot {slot} of a leader at {leader} off the deck at {place} on it"
                        );
                        drawn += usize::from(on_deck(leader + *offset));
                    }
                }
            }
        }
        assert!(drawn > 0, "no slot fell on the deck, so this tests nothing");
    }

    #[test]
    fn the_leader_stands_where_it_is() {
        let leader = Vec2::new(40.0, -12.0);
        assert_eq!(station(leader, 0), leader);
    }

    #[test]
    fn a_slot_past_the_end_shares_the_last_place() {
        let leader = Vec2::ZERO;
        assert_eq!(station(leader, 99), station(leader, FORMATION.len() - 1));
    }

    #[test]
    fn nobody_shares_a_place_with_anybody_else() {
        for (which, place) in FORMATION.iter().enumerate().skip(1) {
            for (other, theirs) in FORMATION.iter().enumerate().skip(which + 1) {
                assert_ne!(place, theirs, "slots {which} and {other} stand in one spot");
            }
        }
    }

    #[test]
    fn the_body_left_by_a_takeover_closes_up_behind_the_leader() {
        let party = [0, 1, 2];
        assert_eq!(slot_of(party, Some(&1), &0), Some(1));
        assert_eq!(slot_of(party, Some(&1), &2), Some(2));
        assert_eq!(slot_of(party, Some(&0), &1), Some(1));
        assert_eq!(slot_of(party, Some(&0), &9), None);
    }

    /// A follower that stops further out than it sets off from would set off
    /// again the moment it arrived.
    #[test]
    fn it_stops_nearer_than_it_sets_off() {
        const { assert!(HOLDS_STATION < LEAVES_STATION) };
    }
}
