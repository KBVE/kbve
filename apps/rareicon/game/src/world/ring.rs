//! Which chunks round a view are laid: a square, and under the least stop what
//! of the ground the window draws, a diamond of it under `iso`'s turn.

use bevy::prelude::*;
use rareicon_world::height::MAX_DROP;

use crate::iso::{K, PITCH};
use crate::world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};

const CHUNK: f32 = (CHUNK_TILES * TILE_SIZE) as f32;

/// The ground a window draws, in world pixels from the view: a step (x, y) is
/// drawn at (x + y, (y - x) / 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Footprint {
    /// The most `x + y` comes to either way, and the most `y - x` does.
    across: f32,
    down: f32,
}

impl Footprint {
    /// Of a window `window` logical pixels across drawn at `drawn`, the ground
    /// at its top and bottom as far over or under the view's as ground goes.
    pub(crate) fn of(window: Vec2, drawn: f32) -> Self {
        let drawn = drawn.max(0.01);
        let rise = MAX_DROP as f32 * PITCH.to_radians().cos() * K;
        Self {
            across: window.x / 2.0 / drawn,
            down: window.y / drawn + 2.0 * rise,
        }
    }

    /// Chebyshev radius in chunks that reaches its corners.
    fn reach(self) -> i32 {
        ((self.across + self.down) / 2.0 / CHUNK).ceil() as i32
    }

    /// Whether the chunk `step` from the view's own meets it from anywhere in
    /// that chunk, or comes within `spare` chunks of one that does.
    fn meets(self, step: IVec2, spare: i32) -> bool {
        let at = step.as_vec2() * CHUNK;
        let slack = 2.0 * CHUNK * (1 + spare) as f32;
        step.abs().max_element() <= self.reach() + spare
            && (at.x + at.y).abs() < self.across + slack
            && (at.y - at.x).abs() < self.down + slack
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ring {
    /// Chebyshev radius in chunks laid whatever the view.
    pub radius: i32,
    /// Laid besides, with `spare` chunks round it.
    pub view: Option<Footprint>,
    pub spare: i32,
}

impl Ring {
    fn has(self, step: IVec2) -> bool {
        step.abs().max_element() <= self.radius
            || self.view.is_some_and(|view| view.meets(step, self.spare))
    }

    pub(crate) fn holds(self, centre: ChunkCoord, coord: ChunkCoord) -> bool {
        self.has(coord.0 - centre.0)
    }

    /// Every chunk it holds round `centre`.
    pub(crate) fn round(self, centre: ChunkCoord) -> impl Iterator<Item = ChunkCoord> {
        let out = self
            .view
            .map_or(0, |view| view.reach() + self.spare)
            .max(self.radius);
        (-out..=out)
            .flat_map(move |y| (-out..=out).map(move |x| IVec2::new(x, y)))
            .filter(move |step| self.has(*step))
            .map(move |step| ChunkCoord(centre.0 + step))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const LAPTOP: Vec2 = Vec2::new(1470.0, 956.0);

    /// A laptop's, a square and a portrait window.
    pub(crate) const WINDOWS: [Vec2; 3] =
        [LAPTOP, Vec2::new(956.0, 956.0), Vec2::new(956.0, 1470.0)];

    /// The chunks a window draws, corner to corner, by the camera's own axes:
    /// from each corner of the chunk at the origin, over ground level with the
    /// view and as far over and under it as ground goes.
    pub(crate) fn seen(window: Vec2, drawn: f32) -> Vec<ChunkCoord> {
        const ACROSS: i32 = 32;
        let view = crate::iso::view();
        let (right, up, back) = (view * Vec3::X, view * Vec3::Y, view * Vec3::Z);
        let mut seen = Vec::new();
        for height in [-MAX_DROP, 0, MAX_DROP] {
            for (x, y) in (0..=ACROSS).flat_map(|y| (0..=ACROSS).map(move |x| (x, y))) {
                let of = Vec2::new(x as f32, y as f32) / ACROSS as f32 - 0.5;
                let art = of * window / drawn;
                let on_the_view = (right * art.x + up * art.y) / K;
                let ground = on_the_view + back * ((height as f32 - on_the_view.y) / back.y);
                let off = Vec2::new(ground.x, -ground.z) * TILE_SIZE as f32;
                for from in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
                    let from = Vec2::from(from) * (CHUNK - 1.0);
                    seen.push(ChunkCoord::from_world(from + off));
                }
            }
        }
        seen
    }

    fn laid(window: Vec2, drawn: f32, radius: i32, spare: i32) -> usize {
        let view = Some(Footprint::of(window, drawn));
        let ring = Ring {
            radius,
            view,
            spare,
        };
        ring.round(ChunkCoord(IVec2::ZERO)).count()
    }

    #[test]
    fn a_quarter_view_lays_the_windows_diamond_and_not_the_square_round_it() {
        assert_eq!(laid(LAPTOP, 0.25, 1, 0), 149);
        assert_eq!(laid(LAPTOP, 0.25, crate::world::LOAD_RADIUS, 1), 213);
        for window in WINDOWS {
            let scenery = laid(window, 0.25, 1, 0);
            assert!(scenery < 169, "{scenery} chunks: {window}");
        }
    }

    #[test]
    fn a_ring_with_no_view_under_the_least_stop_is_its_square() {
        let ring = Ring {
            radius: 2,
            view: None,
            spare: 1,
        };
        let centre = ChunkCoord(IVec2::new(-3, 7));
        assert_eq!(ring.round(centre).count(), 25);
        assert!(ring.round(centre).all(|c| centre.ring_distance(c) <= 2));
    }
}
