//! One mesh's triangles and the tree over them, in the mesh's own space.

use std::fmt;

use bevy::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::shape::Aabb3d;
use obvhs::BvhBuildParams;
use obvhs::aabb::Aabb;
use obvhs::bvh2::{Bvh2, leaf_collapser::collapse, reinsertion::ReinsertionOptimizer};
use obvhs::ploc::PlocBuilder;
use obvhs::ray::{Ray, RayHit};
use obvhs::triangle::Triangle;

/// A mesh's corners, copied out of it for a tree to be built elsewhere.
#[derive(Clone, Debug, Default)]
pub struct Triangles {
    positions: Vec<[f32; 3]>,
    indices: Option<Indices>,
    strip: bool,
}

/// Why a mesh has no triangles to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTriangles {
    /// Its vertices went to the render world, or it never had any.
    NotHere,
    /// Not positions of three floats in a triangle list or strip.
    NotTriangles,
}

impl fmt::Display for NoTriangles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotHere => "its vertices are not on the CPU; give it a tree built beforehand",
            Self::NotTriangles => "it is not a triangle list or strip of f32 positions",
        })
    }
}

impl std::error::Error for NoTriangles {}

impl Triangles {
    pub fn of(mesh: &Mesh) -> Result<Self, NoTriangles> {
        let strip = match mesh.primitive_topology() {
            PrimitiveTopology::TriangleList => false,
            PrimitiveTopology::TriangleStrip => true,
            _ => return Err(NoTriangles::NotTriangles),
        };
        let positions = match mesh.try_attribute(Mesh::ATTRIBUTE_POSITION) {
            Ok(VertexAttributeValues::Float32x3(positions)) => positions.clone(),
            Ok(_) => return Err(NoTriangles::NotTriangles),
            Err(_) => return Err(NoTriangles::NotHere),
        };
        let indices = mesh
            .try_indices_option()
            .map_err(|_| NoTriangles::NotHere)?
            .cloned();
        Ok(Self {
            positions,
            indices,
            strip,
        })
    }

    /// Bytes the copy holds.
    pub fn bytes(&self) -> usize {
        let indices = match &self.indices {
            Some(Indices::U16(indices)) => size_of_val(&indices[..]),
            Some(Indices::U32(indices)) => size_of_val(&indices[..]),
            None => 0,
        };
        size_of_val(&self.positions[..]) + indices
    }

    fn corners(&self) -> Vec<[Vec3; 3]> {
        let order: Vec<usize> = match &self.indices {
            Some(indices) => indices.iter().collect(),
            None => (0..self.positions.len()).collect(),
        };
        // An index past the end is left as NaN, which the tree leaves out,
        // so that every other triangle keeps its number.
        let corner = |n: usize| self.positions.get(n).map_or(Vec3::NAN, |at| (*at).into());
        let triangle = |of: &[usize; 3]| of.map(corner);
        if self.strip {
            order.array_windows().map(triangle).collect()
        } else {
            order.as_chunks().0.iter().map(triangle).collect()
        }
    }
}

/// What a ray struck of a mesh: the triangle's number in the mesh, and how
/// far along the ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshHit {
    pub triangle: u32,
    pub distance: f32,
}

/// The tree over one mesh, shared by every copy of it.
pub struct MeshTree {
    bvh: Bvh2,
    /// In the order of the tree's leaves.
    corners: Vec<[Vec3; 3]>,
    /// Each one's number in the mesh.
    numbers: Vec<u32>,
}

impl From<&Triangles> for MeshTree {
    fn from(triangles: &Triangles) -> Self {
        Self::new(&triangles.corners())
    }
}

impl MeshTree {
    /// Slow: not for a frame's thread. Triangles that are not finite are left
    /// out.
    pub fn new(triangles: &[[Vec3; 3]]) -> Self {
        let numbers: Vec<u32> = (0..triangles.len() as u32)
            .filter(|n| triangles[*n as usize].iter().all(|at| at.is_finite()))
            .collect();
        let boxes: Vec<Aabb> = numbers
            .iter()
            .map(|n| laid(&triangles[*n as usize]).aabb())
            .collect();
        let mut bvh = tree(&boxes, BvhBuildParams::medium_build());
        let numbers: Vec<u32> = std::mem::take(&mut bvh.primitive_indices)
            .into_iter()
            .map(|n| numbers[n as usize])
            .collect();
        let corners = numbers.iter().map(|n| triangles[*n as usize]).collect();
        Self {
            bvh,
            corners,
            numbers,
        }
    }

    /// The nearest triangle, struck from either side, within `reach`.
    pub fn cast(&self, ray: Ray3d, reach: f32) -> Option<MeshHit> {
        let mut hit = RayHit::none();
        self.bvh
            .ray_traverse(traced(ray, reach), &mut hit, |ray, n| {
                laid(&self.corners[n]).intersect(ray)
            })
            .then(|| MeshHit {
                triangle: self.numbers[hit.primitive_id as usize],
                distance: hit.t,
            })
    }

    /// What it all fits in; nothing if it is empty.
    pub fn bounds(&self) -> Option<Aabb3d> {
        let root = self.bvh.nodes.first()?.aabb();
        Some(Aabb3d {
            min: root.min.to_array().into(),
            max: root.max.to_array().into(),
        })
    }

    /// Triangles in it.
    pub fn len(&self) -> usize {
        self.corners.len()
    }

    pub fn is_empty(&self) -> bool {
        self.corners.is_empty()
    }

    /// Bytes of memory it holds.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.bvh.nodes[..])
            + size_of_val(&self.corners[..])
            + size_of_val(&self.numbers[..])
    }
}

fn laid([a, b, c]: &[Vec3; 3]) -> Triangle {
    Triangle {
        v0: a.to_array().into(),
        v1: b.to_array().into(),
        v2: c.to_array().into(),
    }
}

pub(crate) fn traced(ray: Ray3d, reach: f32) -> Ray {
    Ray::new(
        ray.origin.to_array().into(),
        ray.direction.to_array().into(),
        0.0,
        reach,
    )
}

/// As obvhs's own `build_bvh2`, which reads a clock that wasm does not have.
pub(crate) fn tree(boxes: &[Aabb], with: BvhBuildParams) -> Bvh2 {
    let mut bvh = PlocBuilder::with_capacity(boxes.len()).build(
        with.ploc_search_distance,
        boxes,
        (0..boxes.len() as u32).collect(),
        with.sort_precision,
        with.search_depth_threshold,
    );
    let mut better = ReinsertionOptimizer::default();
    better.run(&mut bvh, with.reinsertion_batch_ratio, None);
    collapse(
        &mut bvh,
        with.max_prims_per_leaf,
        with.collapse_traversal_cost,
    );
    bvh.parents = Vec::new();
    bvh.primitives_to_nodes = Vec::new();
    bvh
}
