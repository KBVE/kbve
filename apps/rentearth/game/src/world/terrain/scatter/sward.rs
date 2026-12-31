//! The grass past where it is drawn in tufts: broad blades, a mesh to a
//! cell, out to where the ground is too edge on to tell.

use bevy::light::NotShadowCaster;
use bevy::math::DVec2;
use bevy::prelude::*;

use super::flora::{Nursery, SWARD, TUFTS};
use super::grow::Sprout;
use super::paint::Roll;
use super::{hash, laid_at, meadow};
use crate::actors::camera::Eye;
use crate::world::anchor::{Carried, Rebased, Shown};
use crate::world::planet::Globe;
use crate::world::terrain::{SEA, height};

/// Metres a side of a cell, between the places its ground is read at, and
/// between its blades.
const CELL: f32 = 64.0;
const STEP: f32 = 4.0;
const APART: f32 = 1.0;
/// Metres the eye moves before the cells are worked out again, and over the
/// ground it has none drawn under it from.
const MOVED: f32 = 12.0;
const ALOFT: f32 = 80.0;
const UPLOADS: usize = 2;

struct Built {
    cell: IVec2,
    mesh: Option<Mesh>,
}

#[derive(Resource, Default)]
struct Sward {
    shown: Shown<IVec2>,
    building: crate::base::Offloads<Built>,
    waiting: Vec<Built>,
    from: Option<Vec3>,
}

impl Carried for Sward {
    fn carry(&mut self, by: &Rebased) {
        self.shown.carry(by);
        self.from = None;
        if by.shift().is_none() {
            self.building.clear();
            self.waiting.clear();
        }
    }
}

pub struct SwardPlugin;

impl Plugin for SwardPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Sward>()
            .carry_resource::<Sward>()
            .add_systems(Update, spread);
    }
}

#[allow(clippy::too_many_arguments)]
fn spread(
    mut commands: Commands,
    mut sward: ResMut<Sward>,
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
    let sward = &mut *sward;
    let done = sward.building.done();
    sward.waiting.extend(done);
    sward.shown.sweep(&mut commands);
    let drawn = sward.waiting.len().min(UPLOADS);
    for built in sward.waiting.drain(..drawn) {
        if !matches!(sward.shown.get(&built.cell), Some(None)) {
            continue;
        }
        let entity = built.mesh.map(|mesh| {
            let corner = globe.from_plane(built.cell.as_dvec2() * CELL as f64);
            commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(nursery.sward.clone()),
                    Transform::from_xyz(corner.x, 0.0, corner.y),
                    NotShadowCaster,
                ))
                .id()
        });
        sward.shown.insert(built.cell, entity);
    }
    let at = eye.translation();
    if sward.from.is_some_and(|from| from.distance(at) < MOVED) {
        return;
    }
    sward.from = Some(at);
    let on = globe.plane(at).as_vec2();
    let low = globe.land.life > 0.0 && at.y - height(at.x, at.z).max(SEA) < ALOFT;
    let near = |cell: IVec2, reach: f32| {
        let corner = cell.as_vec2() * CELL;
        low && on.distance(on.clamp(corner, corner + CELL)) < reach
    };
    sward.shown.retain(|cell, entity| {
        let kept = near(*cell, SWARD + CELL * 0.5);
        if !kept && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        kept
    });
    if !low {
        sward.building.clear();
        sward.waiting.clear();
        return;
    }
    let (from, to) = (
        ((on - SWARD) / CELL).floor().as_ivec2(),
        ((on + SWARD) / CELL).floor().as_ivec2(),
    );
    for z in from.y..=to.y {
        for x in from.x..=to.x {
            let cell = IVec2::new(x, z);
            if near(cell, SWARD) && !sward.shown.contains_key(&cell) {
                sward.shown.insert(cell, None);
                let globe = *globe;
                sward.building.start(move || build(cell, &globe));
            }
        }
    }
}

fn build(cell: IVec2, globe: &Globe) -> Built {
    let corner = cell.as_dvec2() * CELL as f64;
    let life = super::climate(globe, corner + CELL as f64 / 2.0).life;
    let side = (CELL / STEP) as usize + 1;
    let mut grows = false;
    let ground: Vec<(f32, f32, f32)> = (0..side * side)
        .map(|k| {
            let off = DVec2::new((k % side) as f64, (k / side) as f64) * STEP as f64;
            let (y, _, cover) = laid_at(globe, corner + off);
            let (share, dry) = match y < SEA + 0.7 || meadow::bare(globe, corner + off) {
                true => (0.0, 0.0),
                false => meadow::grassy(&cover, life),
            };
            grows |= share > 0.05;
            (y, share, dry)
        })
        .collect();
    if !grows {
        return Built { cell, mesh: None };
    }
    let mut out = Sprout::default();
    let mut roll = Roll::new((hash(cell.x, cell.y, 51) * 1e6) as u32);
    let across = (CELL / APART) as usize;
    for k in 0..across * across {
        let spot = Vec2::new((k % across) as f32, (k / across) as f32);
        let at = (spot + Vec2::new(roll.next(), roll.next())) * APART;
        let (own, turn) = (roll.next(), roll.next());
        let on = (at / STEP).min(Vec2::splat(side as f32 - 1.001));
        let (i, j) = (on.x as usize, on.y as usize);
        let f = on - Vec2::new(i as f32, j as f32);
        let mixed = |of: fn(&(f32, f32, f32)) -> f32| {
            let h = |x: usize, z: usize| of(&ground[(j + z) * side + i + x]);
            h(0, 0)
                .lerp(h(1, 0), f.x)
                .lerp(h(0, 1).lerp(h(1, 1), f.x), f.y)
        };
        let share = mixed(|g| g.1);
        if own > share * 1.15 {
            continue;
        }
        blade(
            &mut out,
            at,
            mixed(|g| g.0),
            (own, turn),
            share,
            mixed(|g| g.2),
        );
    }
    Built {
        cell,
        mesh: (!out.faces.is_empty()).then(|| out.mesh()),
    }
}

/// A broad blade rooted at `at`, `y` up: its root in its second uv, and its
/// height over that in its first.
fn blade(out: &mut Sprout, at: Vec2, y: f32, (own, turn): (f32, f32), share: f32, dry: f32) {
    let (s, c) = (turn * std::f32::consts::TAU).sin_cos();
    let wide = Vec3::new(c, 0.0, s) * (0.18 + 0.16 * own);
    let tall = 0.38 * share.max(0.5);
    let (low, tip) = (
        Vec3::new(0.16, 0.235, 0.06).lerp(Vec3::new(0.22, 0.2, 0.09), dry),
        Vec3::new(0.25, 0.345, 0.095).lerp(Vec3::new(0.4, 0.34, 0.16), dry),
    );
    let root = Vec3::new(at.x, y, at.y);
    for (off, h, colour) in [(-wide, 0.0, low), (wide, 0.0, low), (Vec3::ZERO, tall, tip)] {
        let up = Vec3::Y * h;
        let n = out.corner(
            root + off + up,
            Vec3::Y,
            Vec2::new(h, 0.0),
            at,
            colour.extend(own),
        );
        out.faces.push(n);
    }
}

const _: () = assert!(SWARD > TUFTS);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_of_far_grass_is_cheap() {
        let globe = Globe::starter();
        let mut grown = 0;
        for x in -90..-80 {
            if let Some(mesh) = build(IVec2::new(x, -8), &globe).mesh {
                let n = mesh.count_vertices() / 3;
                assert!(n <= (CELL * CELL) as usize);
                grown += n;
            }
        }
        assert!(grown > 1_000, "{grown}");
    }
}
