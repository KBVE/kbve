//! A stack lying on the ground: put down out of a bag on purpose, or what a
//! full bag had no room for. Picked up again by whoever reaches it, and gone
//! once it has lain long enough that the ground does not fill up.

use bevy_math::Vec2;

use crate::TILE_SIZE;
use crate::items::{Heap, Pack, Stack};
use crate::structures::Storey;

/// A stack where it lies: the authority's, told to every end. `id` names it
/// on every end, so a client can ask for it back.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lying {
    /// Which, the same on every end.
    pub id: u64,
    /// What, and how many.
    pub stack: Stack,
    /// Where, in world pixels.
    pub at: Vec2,
    /// On what floor.
    pub storey: Storey,
}

/// How far from a body a stack lying is picked up, in world pixels.
pub const PICKED_UP_WITHIN: f32 = 1.5 * TILE_SIZE as f32;

/// Seconds a stack lies before it is gone.
pub const LIES_FOR: f32 = 300.0;

/// How far ahead of a body a stack is put down, in world pixels: where its
/// feet would not cover it.
pub const PUT_DOWN_AHEAD: f32 = 0.6 * TILE_SIZE as f32;

/// Whether a body on `storey` at `at` reaches what lies as `lying`.
pub fn reaches(lying: &Lying, at: Vec2, storey: Storey) -> bool {
    lying.storey == storey && lying.at.distance(at) <= PICKED_UP_WITHIN
}

/// `stack` put into `bag` as far as it has room, and what is left over to
/// lie on the ground: nothing a bag cannot hold is lost.
pub fn into_or_over(bag: &mut Pack<Stack>, stack: Stack) -> Option<Stack> {
    let left = bag.fill(stack);
    (left > 0).then(|| {
        let mut over = stack;
        over.set_count(left);
        over
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{Item, item, max_stack};

    fn rubies(count: u16) -> Stack {
        Stack::new(Item::Thing(item::RUBY), count)
    }

    #[test]
    fn what_a_full_bag_has_no_room_for_is_left_over() {
        let cap = max_stack(item::RUBY);
        let mut bag = Pack::of(1);
        assert_eq!(into_or_over(&mut bag, rubies(cap - 2)), None);
        assert_eq!(into_or_over(&mut bag, rubies(5)), Some(rubies(3)));
        assert_eq!(bag.slots[0], Some(rubies(cap)));
    }

    #[test]
    fn a_stack_is_reached_only_near_and_on_its_own_floor() {
        let lying = Lying {
            id: 1,
            stack: rubies(2),
            at: Vec2::new(100.0, 100.0),
            storey: Storey::GROUND,
        };
        assert!(reaches(&lying, Vec2::new(110.0, 100.0), Storey::GROUND));
        assert!(!reaches(&lying, Vec2::new(110.0, 100.0), Storey(1)));
        assert!(!reaches(&lying, Vec2::new(200.0, 100.0), Storey::GROUND));
    }
}
