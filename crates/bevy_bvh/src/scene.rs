//! The tree over the things placed in the world.

use std::sync::Arc;

use bevy::math::Affine3A;
use bevy::prelude::*;
use bevy::shape::{Aabb3d, BoundingVolume};
use obvhs::BvhBuildParams;
use obvhs::aabb::Aabb;
use obvhs::bvh2::Bvh2;
use obvhs::ray::RayHit;

use crate::mesh::{MeshTree, traced, tree};

/// What a ray meets of a thing, in the thing's own space.
#[derive(Clone)]
pub enum Shape {
    Mesh(Arc<MeshTree>),
    /// All within `radius` of the line from `a` to `b`.
    Capsule {
        a: Vec3,
        b: Vec3,
        radius: f32,
    },
    Cuboid {
        min: Vec3,
        max: Vec3,
    },
}

impl Shape {
    fn bounds(&self) -> Option<Aabb3d> {
        Some(match self {
            Self::Mesh(mesh) => mesh.bounds()?,
            Self::Capsule { a, b, radius } => Aabb3d {
                min: (a.min(*b) - *radius).into(),
                max: (a.max(*b) + *radius).into(),
            },
            Self::Cuboid { min, max } => Aabb3d {
                min: (*min).into(),
                max: (*max).into(),
            },
        })
    }

    /// The triangle, if it has them, and how far. From within a capsule or a
    /// cuboid that is nought.
    fn cast(&self, ray: Ray3d, reach: f32) -> Option<(Option<u32>, f32)> {
        match self {
            Self::Mesh(mesh) => mesh
                .cast(ray, reach)
                .map(|hit| (Some(hit.triangle), hit.distance)),
            Self::Capsule { a, b, radius } => capsule(ray, *a, *b, *radius)
                .filter(|off| *off <= reach)
                .map(|off| (None, off)),
            Self::Cuboid { min, max } => {
                let all = Aabb::new(min.to_array().into(), max.to_array().into());
                let off = all.intersect_ray(&traced(ray, reach)).max(0.0);
                (off.is_finite() && off <= reach).then_some((None, off))
            }
        }
    }
}

fn capsule(ray: Ray3d, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    let way = *ray.direction;
    let along = b - a;
    let long = along.length_squared();
    let nearest = match long > 0.0 {
        true => a + along * ((ray.origin - a).dot(along) / long).clamp(0.0, 1.0),
        false => a,
    };
    if ray.origin.distance_squared(nearest) <= radius * radius {
        return Some(0.0);
    }
    // Measured from beside the capsule: from far off the squares would leave
    // an f32 nothing of the radius.
    let beside = ((a + b) * 0.5 - ray.origin).dot(way);
    let from = ray.origin + way * beside;
    let cap = |centre: Vec3| {
        let off = from - centre;
        let half = off.dot(way);
        let under = half * half - off.length_squared() + radius * radius;
        (under >= 0.0).then(|| -half - under.sqrt())
    };
    let side = || {
        let off = from - a;
        let (slant, up) = (along.dot(way), off.dot(along));
        let across = long - slant * slant;
        if across <= long * 1e-6 {
            return None;
        }
        let half = long * off.dot(way) - up * slant;
        let past = long * (off.length_squared() - radius * radius) - up * up;
        let under = half * half - across * past;
        let t = (under >= 0.0).then(|| (-half - under.sqrt()) / across)?;
        (0.0..=long).contains(&(up + t * slant)).then_some(t)
    };
    [cap(a), cap(b), side()]
        .into_iter()
        .flatten()
        .map(|t| beside + t)
        .filter(|t| *t >= 0.0)
        .min_by(f32::total_cmp)
}

/// A thing and where it stands.
#[derive(Clone)]
pub struct Placed {
    pub entity: Entity,
    pub shape: Shape,
    pub at: Affine3A,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneHit {
    pub entity: Entity,
    /// Its number in the mesh, of a thing that has one.
    pub triangle: Option<u32>,
    pub distance: f32,
}

struct Thing {
    entity: Entity,
    shape: Shape,
    /// From the world into its own space.
    into: Affine3A,
}

/// The tree over every placed thing, as they stood when it was built.
#[derive(Default)]
pub struct SceneTree {
    bvh: Bvh2,
    /// In the order of the tree's leaves.
    things: Vec<Thing>,
}

impl SceneTree {
    /// What is empty, or squashed flat by its own scale, is left out.
    pub fn new(placed: impl IntoIterator<Item = Placed>) -> Self {
        let (mut boxes, mut things) = (Vec::new(), Vec::new());
        for Placed { entity, shape, at } in placed {
            let into = at.inverse();
            let Some(bounds) = shape.bounds().filter(|_| into.is_finite()) else {
                continue;
            };
            let bounds = stood(&bounds, &at);
            if !(bounds.min.is_finite() && bounds.max.is_finite()) {
                continue;
            }
            boxes.push(Aabb::new(
                bounds.min.to_array().into(),
                bounds.max.to_array().into(),
            ));
            things.push(Some(Thing {
                entity,
                shape,
                into,
            }));
        }
        let mut bvh = tree(&boxes, BvhBuildParams::very_fast_build());
        let things = std::mem::take(&mut bvh.primitive_indices)
            .into_iter()
            .filter_map(|n| things[n as usize].take())
            .collect();
        Self { bvh, things }
    }

    /// The nearest thing within `reach` that `wanted` says yes to.
    pub fn cast(
        &self,
        ray: Ray3d,
        reach: f32,
        wanted: impl Fn(Entity) -> bool,
    ) -> Option<SceneHit> {
        let mut struck = None;
        self.bvh
            .ray_traverse(traced(ray, reach), &mut RayHit::none(), |now, n| {
                let thing = &self.things[n];
                if !wanted(thing.entity) {
                    return f32::INFINITY;
                }
                // Its own space may be scaled: its ray is made of length one
                // again, and what it finds measured back.
                let way = thing.into.transform_vector3(*ray.direction);
                let Ok((direction, scale)) = Dir3::new_and_length(way) else {
                    return f32::INFINITY;
                };
                let own = Ray3d {
                    origin: thing.into.transform_point3(ray.origin),
                    direction,
                };
                let Some((triangle, off)) = thing.shape.cast(own, now.tmax * scale) else {
                    return f32::INFINITY;
                };
                let distance = off / scale;
                if distance < now.tmax {
                    struck = Some(SceneHit {
                        entity: thing.entity,
                        triangle,
                        distance,
                    });
                }
                distance
            });
        struck
    }

    /// Things in it.
    pub fn len(&self) -> usize {
        self.things.len()
    }

    pub fn is_empty(&self) -> bool {
        self.things.is_empty()
    }

    /// Bytes of memory it holds, the meshes' own trees aside.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.bvh.nodes[..]) + size_of_val(&self.things[..])
    }
}

/// The box round a box as it is placed.
fn stood(own: &Aabb3d, at: &Affine3A) -> Aabb3d {
    let half = own.half_size();
    let middle = at.transform_point3a(own.center());
    let turned = at.matrix3.abs() * half;
    Aabb3d {
        min: middle - turned,
        max: middle + turned,
    }
}
