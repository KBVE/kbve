//! What stands over each spot about the eye: the height of the first thing
//! met coming down on it, looked for a few rays a frame. Nothing falls on
//! what is under it, and what falls splashes there.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::asset::uuid_handle;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

use super::Fallen;
use super::falling::Falling;
use crate::actors::camera::Eye;
use crate::places::solid::Layer;
use crate::world::anchor::Rebased;
use crate::world::planet::Globe;
use crate::world::sky::Roofed;
use crate::world::terrain::SEA;

/// Spots a side of each grid, and metres across a spot of the near one and
/// of the far one (`falling.wesl`, `soak.wesl`). The far one carries the near
/// one's answer out to where puddles are still seen, so a roof is a roof
/// however far off it is.
const SIDE: i32 = 128;
const NEAR: f32 = 0.5;
const FAR: f32 = 4.0;
/// Spots looked at a frame in each grid; a far spot takes [`FAR_LOOKS`]
/// rays, the lowest kept, so a post or a lamp does not roof it.
const RAYS: usize = 64;
const FAR_RAYS: usize = 16;
const FAR_LOOKS: [Vec2; 4] = [
    Vec2::new(0.25, 0.25),
    Vec2::new(0.75, 0.25),
    Vec2::new(0.25, 0.75),
    Vec2::new(0.75, 0.75),
];
/// Metres over and under the eye the rays run.
const OVER: f32 = 120.0;
const UNDER: f32 = 60.0;
/// Heights a spot not yet looked at is given, with nothing over it and with
/// everything.
const OPEN: f32 = -1.0e5;
const SHUT: f32 = 1.0e5;
/// Metres a spot's height changes by before the GPU is told.
const TOLD: f32 = 0.01;
const SPOTS: usize = (SIDE * SIDE) as usize;

/// The heights, four to a slot: the near grid's, then the far one's, each
/// spot's place its own cell of the world's grid wrapped at [`SIDE`].
pub const COVER: Handle<ShaderBuffer> = uuid_handle!("f2d8136b-94ae-4c70-a5e1-3b97c60d48f2");

#[derive(Resource)]
pub struct Cover {
    near: Grid,
    far: Grid,
    heights: Vec<Vec4>,
}

struct Grid {
    /// Where in the heights its spots start.
    base: usize,
    /// Which cell each slot's height is of, and whether it was looked for.
    of: Vec<(IVec2, bool)>,
    /// Every cell about the middle, the nearest first.
    order: Vec<IVec2>,
    again: usize,
    middle: IVec2,
}

impl Grid {
    fn new(base: usize) -> Self {
        let half = SIDE / 2;
        let mut order: Vec<IVec2> = (-half..half)
            .flat_map(|z| (-half..half).map(move |x| IVec2::new(x, z)))
            .collect();
        order.sort_by_key(|off| off.length_squared());
        Self {
            base,
            of: vec![(IVec2::MAX, false); SPOTS],
            order,
            again: 0,
            middle: IVec2::ZERO,
        }
    }

    fn put(&mut self, heights: &mut [Vec4], cell: IVec2, height: f32, looked: bool) -> bool {
        let at = slot(cell);
        self.of[at] = (cell, looked);
        let at = self.base + at;
        let held = &mut heights[at / 4][at % 4];
        let changed = (*held - height).abs() > TOLD;
        if changed {
            *held = height;
        }
        changed
    }

    /// The cells to look at next: those not looked at yet, the nearest
    /// first, then round again over the rest. Cells come newly within reach
    /// are given `unknown` until they are; whether any was.
    fn next(
        &mut self,
        heights: &mut [Vec4],
        unknown: f32,
        rays: usize,
        want: &mut Vec<IVec2>,
    ) -> bool {
        let mut told = false;
        for n in 0..self.order.len() {
            let cell = self.middle + self.order[n];
            let (of, looked) = self.of[slot(cell)];
            if of != cell {
                told |= self.put(heights, cell, unknown, false);
            }
            if (of != cell || !looked) && want.len() < rays {
                want.push(cell);
            }
        }
        while want.len() < rays / 2 {
            self.again = (self.again + 1) % self.order.len();
            want.push(self.middle + self.order[self.again]);
        }
        told
    }
}

impl Default for Cover {
    fn default() -> Self {
        Self {
            near: Grid::new(0),
            far: Grid::new(SPOTS),
            heights: vec![Vec4::splat(OPEN); SPOTS * 2 / 4],
        }
    }
}

fn slot(cell: IVec2) -> usize {
    (cell.y.rem_euclid(SIDE) * SIDE + cell.x.rem_euclid(SIDE)) as usize
}

impl Cover {
    /// The near cell the eye is over.
    pub fn middle(&self) -> IVec2 {
        self.near.middle
    }
}

#[allow(clippy::too_many_arguments)]
pub fn look(
    (falling, fallen): (Res<Falling>, Res<Fallen>),
    (globe, roofed): (Option<Res<Globe>>, Option<Res<Roofed>>),
    spatial: SpatialQuery,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut moved: MessageReader<Rebased>,
    mut cover: ResMut<Cover>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut want: Local<Vec<IVec2>>,
) {
    if moved.read().count() > 0 {
        cover.near.of.fill((IVec2::MAX, false));
        cover.far.of.fill((IVec2::MAX, false));
    }
    let (Some(globe), Ok(eye)) = (globe, eye.single()) else {
        return;
    };
    if !falling.any() && !fallen.any() {
        return;
    }
    let at = eye.translation();
    let Cover { near, far, heights } = &mut *cover;
    near.middle = (at.xz() / NEAR).floor().as_ivec2();
    far.middle = (at.xz() / FAR).floor().as_ivec2();
    let solid = SpatialQueryFilter::from_mask([Layer::Prop, Layer::Default]);
    let down = |on: Vec2| {
        let from = Vec3::new(on.x, at.y + OVER, on.y);
        let hit = spatial.cast_ray(from, Dir3::NEG_Y, OVER + UNDER, true, &solid);
        let height = hit.map_or(OPEN, |hit| from.y - hit.distance);
        match globe.land.sea && from.y - SEA < OVER + UNDER {
            true => height.max(SEA),
            false => height,
        }
    };
    let under = roofed.is_some_and(|roofed| roofed.0 > 0.5);
    let unknown = if under { SHUT } else { OPEN };
    want.clear();
    let mut told = near.next(heights, unknown, RAYS, &mut want);
    for cell in want.iter() {
        let height = down((cell.as_vec2() + 0.5) * NEAR);
        told |= near.put(heights, *cell, height, true);
    }
    want.clear();
    told |= far.next(heights, OPEN, FAR_RAYS, &mut want);
    for cell in want.iter() {
        let height = FAR_LOOKS
            .iter()
            .map(|by| down((cell.as_vec2() + *by) * FAR))
            .fold(f32::INFINITY, f32::min);
        told |= far.put(heights, *cell, height, true);
    }
    if told {
        crate::base::held::put_all(&mut buffers, &COVER, heights);
    }
}

pub fn lay(cover: Res<Cover>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    crate::base::held::put_all(&mut buffers, &COVER, &cover.heights);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_spots_are_looked_at_first_and_each_once() {
        let mut cover = Cover::default();
        cover.near.middle = IVec2::new(-300, 77);
        let Cover { near, heights, .. } = &mut cover;
        let mut want = Vec::new();
        assert!(!near.next(heights, OPEN, RAYS, &mut want));
        assert_eq!(want[0], near.middle);
        assert_eq!(want.len(), RAYS);
        for cell in want.clone() {
            near.put(heights, cell, 3.0, true);
        }
        let mut next = Vec::new();
        near.next(heights, OPEN, RAYS, &mut next);
        assert!(next.iter().all(|cell| !want.contains(cell)));
    }

    #[test]
    fn a_spot_gone_out_of_reach_gives_its_place_to_the_one_come_in() {
        let mut cover = Cover::default();
        let Cover { near, heights, .. } = &mut cover;
        let mut want = Vec::new();
        near.next(heights, OPEN, RAYS, &mut want);
        near.put(heights, IVec2::new(-64, 0), 5.0, true);
        near.middle.x += 1;
        want.clear();
        assert!(near.next(heights, SHUT, RAYS, &mut want));
        assert_eq!(slot(IVec2::new(-64, 0)), slot(IVec2::new(64, 0)));
        let at = slot(IVec2::new(64, 0));
        assert_eq!(heights[at / 4][at % 4], SHUT);
    }

    #[test]
    fn the_far_grid_keeps_its_own_spots() {
        let mut cover = Cover::default();
        let Cover { near, far, heights } = &mut cover;
        far.put(heights, IVec2::ZERO, 7.0, true);
        near.put(heights, IVec2::ZERO, 2.0, true);
        assert_eq!(heights[0][0], 2.0);
        assert_eq!(heights[SPOTS / 4][0], 7.0);
        assert_eq!(heights.len(), SPOTS / 2);
    }
}
