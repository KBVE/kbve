//! The woods past where each tree is drawn: cards of whole trees, thinner
//! on the ground and broader, out to the far hills.

use bevy::light::NotShadowCaster;
use bevy::math::DVec2;
use bevy::prelude::*;

use super::flora::{FAR, Frames, Nursery, WOODS};
use super::{Cards, Thing, chosen, hash, home_of};
use crate::actors::camera::Eye;
use crate::world::anchor::{Carried, Rebased, Shown};
use crate::world::planet::Globe;
use crate::world::terrain::{EDGE, SEA, biome_at, height_at};

/// Metres a side of a cell, between its trees, and between the heights its
/// ground is read at.
const CELL: f32 = 512.0;
const APART: f32 = 13.0;
const STEP: f32 = 16.0;
/// How many times its size a tree is drawn, standing for its neighbours.
const BROAD: f32 = 1.35;
/// Metres the eye moves before the cells are worked out again.
const MOVED: f32 = 64.0;
/// Metres over the ground an eye has no far woods drawn under it.
const ALOFT: f32 = 4_000.0;

struct Built {
    cell: IVec2,
    mesh: Option<Mesh>,
}

#[derive(Resource, Default)]
struct Woods {
    shown: Shown<IVec2>,
    building: crate::base::Offloads<Built>,
    from: Option<Vec3>,
}

impl Carried for Woods {
    fn carry(&mut self, by: &Rebased) {
        self.shown.carry(by);
        self.from = None;
        if by.shift().is_none() {
            self.building.clear();
        }
    }
}

pub struct WoodsPlugin;

impl Plugin for WoodsPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Woods>()
            .carry_resource::<Woods>()
            .add_systems(Update, spread);
    }
}

#[allow(clippy::too_many_arguments)]
fn spread(
    mut commands: Commands,
    mut woods: ResMut<Woods>,
    nursery: Option<Res<Nursery>>,
    space: Option<Res<crate::world::space::Space>>,
    globe: Res<Globe>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(nursery), Ok(eye)) = (nursery, eye.single()) else {
        return;
    };
    if space.is_some_and(|space| space.at.is_some()) {
        return;
    }
    let woods = &mut *woods;
    let done = woods.building.done();
    if !done.is_empty() || woods.building.is_empty() {
        woods.shown.sweep(&mut commands);
    }
    if globe.land.life <= 0.0 {
        return;
    }
    for built in done {
        if !matches!(woods.shown.get(&built.cell), Some(None)) {
            continue;
        }
        let entity = built.mesh.map(|mesh| {
            let corner = globe.from_plane(built.cell.as_dvec2() * CELL as f64);
            commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(nursery.woods.clone()),
                    Transform::from_xyz(corner.x, 0.0, corner.y),
                    NotShadowCaster,
                ))
                .id()
        });
        woods.shown.insert(built.cell, entity);
    }
    let at = eye.translation();
    if woods.from.is_some_and(|from| from.distance(at) < MOVED) {
        return;
    }
    woods.from = Some(at);
    let on = globe.plane(at).as_vec2();
    let near = |cell: IVec2| {
        let corner = cell.as_vec2() * CELL;
        on.distance(on.clamp(corner, corner + CELL)) < WOODS && at.y < ALOFT
    };
    woods.shown.retain(|cell, entity| {
        let kept = near(*cell);
        if !kept && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        kept
    });
    let (from, to) = (
        ((on - WOODS) / CELL).floor().as_ivec2(),
        ((on + WOODS) / CELL).floor().as_ivec2(),
    );
    for z in from.y..=to.y {
        for x in from.x..=to.x {
            let cell = IVec2::new(x, z);
            if near(cell) && !woods.shown.contains_key(&cell) {
                woods.shown.insert(cell, None);
                let (globe, frames) = (*globe, nursery.frames.clone());
                woods.building.start(move || build(cell, &globe, &frames));
            }
        }
    }
}

fn build(cell: IVec2, globe: &Globe, frames: &Frames) -> Built {
    let corner = cell.as_dvec2() * CELL as f64;
    let side = (CELL / STEP) as usize + 1;
    let heights: Vec<f32> = (0..side * side)
        .map(|k| {
            let off = DVec2::new((k % side) as f64, (k / side) as f64) * STEP as f64;
            height_at(globe, corner + off)
        })
        .collect();
    let mut cards = Cards::default();
    if heights.iter().all(|y| *y < SEA) {
        return Built { cell, mesh: None };
    }
    let climate = super::climate(globe, corner + DVec2::splat(CELL as f64 / 2.0));
    let across = (CELL / APART) as i32;
    for k in 0..across * across {
        let place = IVec2::new(k % across, k / across);
        let g = cell * across + place;
        let jitter = Vec2::new(hash(g.x, g.y, 41), hash(g.x, g.y, 42));
        let off = (place.as_vec2() + jitter) * CELL / across as f32;
        // The ground there as the coarse tiles draw it.
        let on_grid = off / STEP;
        let (i, j) = (on_grid.x as usize, on_grid.y as usize);
        let (i, j) = (i.min(side - 2), j.min(side - 2));
        let f = on_grid - Vec2::new(i as f32, j as f32);
        let h = |x: usize, z: usize| heights[(j + z) * side + i + x];
        let y = h(0, 0)
            .lerp(h(1, 0), f.x)
            .lerp(h(0, 1).lerp(h(1, 1), f.x), f.y);
        if y < SEA + 1.0 {
            continue;
        }
        let up = Vec3::new(h(0, 0) - h(1, 0), STEP, h(0, 0) - h(0, 1)).normalize();
        let on = corner + off.as_dvec2();
        let home = home_of(globe, on);
        if globe.land.island && home.length() < 1.5 * EDGE as f64 {
            continue;
        }
        let cover = biome_at(globe, on, y, up.y, -40.0);
        let Some((kind, size)) = chosen(&cover, &climate, globe, y, g, home, 1.0) else {
            continue;
        };
        if !kind.tree() {
            continue;
        }
        let thing = Thing {
            at: Vec3::new(off.x, y - 0.5, off.y),
            size: size * BROAD,
            turn: 0.0,
            kind,
            tone: hash(g.x, g.y, 46),
            slope: 0.0,
            moss: 0.0,
        };
        cards.stand(&thing, frames);
    }
    Built {
        cell,
        mesh: cards.mesh(),
    }
}

const _: () = assert!(WOODS > FAR);
