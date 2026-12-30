//! Turning a decision into a direction.
//!
//! The maths only, with no ECS in it: the caller supplies positions and gets a
//! vector back. Both ends need the same answers for the same reason the tree
//! is shared -- a crowd that spreads one way on the client and another on the
//! server is a crowd that visibly snaps when the two are reconciled.

use glam::Vec3;

use crate::tuning::SEPARATION_RANGE;

/// The vector flattened onto the ground plane.
pub fn planar(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// A unit push away from every dummy standing too close, or zero.
///
/// Weighted by how deep the overlap is, so a dummy barely inside the range
/// drifts and one standing on top of another leaves sharply. Two dummies at
/// exactly the same point cannot agree on a direction from their positions
/// alone, so their ids break the tie -- otherwise a perfectly stacked pair
/// stays stacked.
///
/// The id is a `u64` rather than an ECS entity so this crate stays free of one.
/// Any stable per-NPC identifier works, provided both ends order them the same
/// way: the tie-break is a comparison, so an id that sorts differently on the
/// server than on the client resolves a stack in opposite directions.
pub fn separation(me: u64, here: Vec3, crowd: &[(u64, Vec3)]) -> Vec3 {
    let mut push = Vec3::ZERO;

    for (other, position) in crowd {
        if *other == me {
            continue;
        }

        let offset = planar(here - *position);
        let distance = offset.length();
        if distance >= SEPARATION_RANGE {
            continue;
        }

        push += if distance > 1e-4 {
            offset / distance * (1.0 - distance / SEPARATION_RANGE)
        } else if me > *other {
            Vec3::X
        } else {
            -Vec3::X
        };
    }

    push.normalize_or_zero()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dummy_with_nobody_close_is_not_pushed() {
        let crowd = [(2, Vec3::new(10.0, 0.0, 0.0))];
        assert_eq!(separation(1, Vec3::ZERO, &crowd), Vec3::ZERO);
    }

    #[test]
    fn a_dummy_is_pushed_away_from_a_neighbour() {
        let crowd = [(2, Vec3::new(SEPARATION_RANGE * 0.5, 0.0, 0.0))];
        let push = separation(1, Vec3::ZERO, &crowd);

        assert!(
            push.x < 0.0,
            "the push was toward the neighbour, not away: {push:?}"
        );
    }

    /// Two bodies at the same point have no direction between them, so the id
    /// order is the only thing that can separate them -- and it has to send
    /// them opposite ways or they stay stacked forever.
    #[test]
    fn a_perfectly_stacked_pair_is_broken_apart() {
        let here = Vec3::ZERO;
        let lower = separation(1, here, &[(2, here)]);
        let higher = separation(2, here, &[(1, here)]);

        assert_eq!(lower, -higher, "a stacked pair was pushed the same way");
        assert_ne!(lower, Vec3::ZERO, "a stacked pair was not pushed at all");
    }

    #[test]
    fn separation_ignores_height() {
        let crowd = [(2, Vec3::new(0.1, 50.0, 0.0))];
        let push = separation(1, Vec3::ZERO, &crowd);

        assert_eq!(
            push.y, 0.0,
            "separation pushed a dummy vertically: {push:?}"
        );
    }
    #[test]
    fn self_and_neighbors_at_the_exact_boundary_do_not_move_the_agent() {
        let crowd = [(7, Vec3::ZERO), (8, Vec3::X * SEPARATION_RANGE)];
        assert_eq!(separation(7, Vec3::ZERO, &crowd), Vec3::ZERO);
    }

    #[test]
    fn equal_and_opposite_pushes_cancel_without_nan() {
        let offset = Vec3::Z * (SEPARATION_RANGE * 0.25);
        let crowd = [(1, offset), (2, -offset)];
        assert_eq!(separation(3, Vec3::ZERO, &crowd), Vec3::ZERO);
    }
}
