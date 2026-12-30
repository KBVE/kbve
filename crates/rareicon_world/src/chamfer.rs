//! A plateau's outer corners cut on the diagonal. Levels are kept a tile at a
//! time, so an edge that runs at 45 degrees was a staircase of square steps;
//! cut through each step's corner, the steps line up into one straight wall.
//!
//! The rule both ends walk by: a body may stand on the high half of a cut
//! tile, never the low one, so the wall is met where it is drawn.

use bevy_math::{IVec2, Vec2};

use crate::height::height;

/// The low half of a tile cut on its diagonal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// The corner the low half holds, each of `x` and `y` nought or one.
    pub low: IVec2,
    /// The level the low half is at: the ground beside it.
    pub to: i32,
}

impl Cut {
    /// Whether `inside`, a point within the tile from nought to one, is on the
    /// low half. A point on the diagonal is on the high half.
    pub fn holds(&self, inside: Vec2) -> bool {
        let toward = |low: i32, at: f32| if low == 1 { at } else { 1.0 - at };
        toward(self.low.x, inside.x) + toward(self.low.y, inside.y) > 1.0
    }
}

/// The cut on `tile`, if it is a step's outer corner: higher than both
/// neighbours on two adjacent sides, which stand level with each other and
/// with the tile between them, and no lower than the other two.
pub fn cut(tile: IVec2) -> Option<Cut> {
    // Heights first: nearly every tile is no corner, and `flight_at` and
    // `beside_road` both search the roads.
    let corner = corner(tile)?;
    let kept = crate::height::flight_at(tile).is_some()
        || crate::terrain::is_water(tile)
        || crate::settle::beside_road(tile.as_vec2() + Vec2::splat(0.5), ROAD_CLEAR)
        || crate::transport::stations::under_a_dock(tile);
    (!kept).then_some(corner)
}

/// The cut `tile`'s heights alone make of it.
fn corner(tile: IVec2) -> Option<Cut> {
    let here = height(tile);
    for low in [
        IVec2::new(1, 0),
        IVec2::new(0, 0),
        IVec2::new(1, 1),
        IVec2::new(0, 1),
    ] {
        let sx = IVec2::new(low.x * 2 - 1, 0);
        let sy = IVec2::new(0, low.y * 2 - 1);
        let to = height(tile + sx);
        if to < here
            && height(tile + sy) == to
            && height(tile + sx + sy) <= to
            && height(tile - sx) >= here
            && height(tile - sy) >= here
        {
            return Some(Cut { low, to });
        }
    }
    None
}

/// Tiles either side of a road kept uncut, so its ramp is not cut into.
const ROAD_CLEAR: f32 = 1.0;

/// The level at a point in tiles, the cut's low half at the level beside it.
pub fn level_at(at: Vec2) -> i32 {
    let tile = at.floor().as_ivec2();
    match cut(tile) {
        Some(cut) if cut.holds(at - tile.as_vec2()) => cut.to,
        _ => height(tile),
    }
}

/// Whether a body may stand at `at`, in tiles: on ground [`crate::walkable`]
/// allows, or on the high half of a cut tile whose whole it does not.
pub fn walkable_at(at: Vec2) -> bool {
    let tile = at.floor().as_ivec2();
    if crate::height::walkable(tile) {
        return true;
    }
    match cut(tile) {
        Some(cut) => crate::height::walkable_whole(tile) && !cut.holds(at - tile.as_vec2()),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_holds_the_triangle_at_its_corner() {
        let cut = Cut {
            low: IVec2::new(1, 0),
            to: 0,
        };
        assert!(cut.holds(Vec2::new(0.9, 0.1)));
        assert!(!cut.holds(Vec2::new(0.1, 0.9)));
        assert!(!cut.holds(Vec2::new(0.5, 0.5)));
    }

    /// The staircase a diagonal edge is made of, cut, is one straight line:
    /// every cut's low corner points the same way along a run.
    /// Over ground with corners on and off the roads, asking the heights first
    /// answers as asking what keeps a tile uncut first did.
    #[test]
    fn a_cut_is_the_same_whichever_is_asked_first() {
        let kept_first = |tile: IVec2| {
            if crate::height::flight_at(tile).is_some()
                || crate::terrain::is_water(tile)
                || crate::settle::beside_road(tile.as_vec2() + Vec2::splat(0.5), ROAD_CLEAR)
                || crate::transport::stations::under_a_dock(tile)
            {
                return None;
            }
            corner(tile)
        };
        let (mut cuts, mut kept) = (0, 0);
        for y in -300..300 {
            for x in -300..300 {
                let tile = IVec2::new(x, y);
                assert_eq!(cut(tile), kept_first(tile), "{tile}");
                cuts += usize::from(cut(tile).is_some());
                kept += usize::from(cut(tile).is_none() && corner(tile).is_some());
            }
        }
        assert!(cuts > 50, "only {cuts} cuts");
        assert!(kept > 0, "no corner was ever kept uncut");
    }

    #[test]
    fn a_diagonal_edge_is_cut_at_every_step() {
        let mut cuts = 0;
        let mut runs = 0;
        for y in -150..150 {
            for x in -150..150 {
                let tile = IVec2::new(x, y);
                let Some(here) = cut(tile) else { continue };
                cuts += 1;
                // A cut at the south-east or north-west corner runs south-west to
                // north-east, and the other two the other way.
                let along = IVec2::new(1, if here.low.x == here.low.y { -1 } else { 1 });
                if cut(tile + along).is_some_and(|next| next.low == here.low) {
                    runs += 1;
                }
            }
        }
        assert!(cuts > 50, "only {cuts} cuts");
        assert!(runs > 10, "no cut goes on into the next step: {runs}");
    }

    #[test]
    fn nobody_stands_on_a_cut_tile_but_on_its_high_half() {
        for y in -150..150 {
            for x in -150..150 {
                let tile = IVec2::new(x, y);
                let Some(cut) = cut(tile) else { continue };
                assert!(!crate::walkable(tile), "the whole of {tile} is walkable");
                let corner = tile.as_vec2()
                    + cut.low.as_vec2() * 0.9
                    + (IVec2::ONE - cut.low).as_vec2() * 0.1;
                assert!(!walkable_at(corner), "the low corner of {tile} is walkable");
                assert_eq!(level_at(corner), cut.to);
            }
        }
    }
}
