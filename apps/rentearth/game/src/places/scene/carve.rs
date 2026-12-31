//! Holes cut through the city's shells and halls where a gate leads
//! somewhere: the pack stood its gates against whole walls, and behind eight
//! of them is a hall.
//!
//! The cut is plain geometry on a piece's triangles ([`carved`]): each hole
//! is a gate's opening carried through the wall, and what of a triangle lies
//! inside it is taken away, the rest kept whole. Run here as a piece loads,
//! since the city is drawn from its glTF; a piece drawn from meshlet meshes
//! wants the same cut made ahead of time, in `bin/city_meshlets`.
//!
//! A carved shell is drawn from both sides: the pack gave its walls one, and
//! through a hole the other is seen.

use avian3d::prelude::{Collider, CollisionLayers, LayerMask, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::gltf::{Gltf, GltfMesh};
use bevy::math::Affine3A;
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

use super::pieces::{Part, Solidity};
use super::{Placement, city_frame, gate};
use crate::places::solid::Layer;

/// The pieces that are carved: the buildings' shells.
const SHELLS: &str = "city_buildings__";
/// What a gate leads to, and how near one must stand for it to.
const HALLS: &str = "interior_module";
const LEADS: f32 = 40.0;
/// How far past a gate's faces its hole runs, in its own metres: the shell
/// stands a few off it.
const PAST: f32 = 4.5;

/// A vertex as every attribute it has that is floats, its place first.
pub type Vertex = Vec<f32>;

pub fn at(vertex: &Vertex) -> Vec3 {
    Vec3::new(vertex[0], vertex[1], vertex[2])
}

/// A mesh as loose triangles, and how to make one of them again.
pub struct Soup {
    layout: Vec<(MeshVertexAttribute, usize)>,
    pub triangles: Vec<[Vertex; 3]>,
}

impl Soup {
    pub fn of(mesh: &Mesh) -> Option<Self> {
        let mut layout: Vec<(MeshVertexAttribute, usize)> = Vec::new();
        let mut columns: Vec<Vec<f32>> = Vec::new();
        let mut attributes: Vec<_> = mesh.attributes().collect();
        attributes.sort_by_key(|(attribute, _)| attribute.id != Mesh::ATTRIBUTE_POSITION.id);
        for (attribute, values) in attributes {
            let (width, flat): (usize, Vec<f32>) = match values {
                VertexAttributeValues::Float32x2(v) => (2, v.iter().flatten().copied().collect()),
                VertexAttributeValues::Float32x3(v) => (3, v.iter().flatten().copied().collect()),
                VertexAttributeValues::Float32x4(v) => (4, v.iter().flatten().copied().collect()),
                _ => continue,
            };
            layout.push((*attribute, width));
            columns.push(flat);
        }
        if layout.first().map(|(attribute, _)| attribute.id) != Some(Mesh::ATTRIBUTE_POSITION.id) {
            return None;
        }
        let count = columns[0].len() / 3;
        let vertex = |i: usize| -> Vertex {
            let parts = layout.iter().zip(&columns);
            parts
                .flat_map(|((_, width), column)| column[i * width..(i + 1) * width].iter().copied())
                .collect()
        };
        let indices: Vec<usize> = match mesh.indices() {
            Some(Indices::U16(i)) => i.iter().map(|i| *i as usize).collect(),
            Some(Indices::U32(i)) => i.iter().map(|i| *i as usize).collect(),
            None => (0..count).collect(),
        };
        let corners = indices.as_chunks::<3>().0.iter();
        let triangles = corners
            .map(|c| [vertex(c[0]), vertex(c[1]), vertex(c[2])])
            .collect();
        Some(Self { layout, triangles })
    }

    /// A mesh of these vertices, three to a triangle; none of none.
    pub fn mesh(&self, vertices: &[Vertex]) -> Option<Mesh> {
        if vertices.is_empty() {
            return None;
        }
        let mut made = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        let mut from = 0;
        for (attribute, width) in &self.layout {
            let column = vertices.iter().map(|v| &v[from..from + width]);
            let values = match width {
                2 => VertexAttributeValues::Float32x2(column.map(|v| [v[0], v[1]]).collect()),
                3 => VertexAttributeValues::Float32x3(column.map(|v| [v[0], v[1], v[2]]).collect()),
                _ => VertexAttributeValues::Float32x4(
                    column.map(|v| [v[0], v[1], v[2], v[3]]).collect(),
                ),
            };
            made.insert_attribute(*attribute, values);
            from += width;
        }
        Some(made)
    }
}

/// The part of a polygon, its corners in order, where `side` is not
/// negative: a cut along a plane, each new corner between the two it lies.
pub fn kept(polygon: &[Vertex], side: impl Fn(&Vertex) -> f32) -> Vec<Vertex> {
    let mut out: Vec<Vertex> = Vec::with_capacity(polygon.len() + 1);
    for i in 0..polygon.len() {
        let (a, b) = (&polygon[i], &polygon[(i + 1) % polygon.len()]);
        let (da, db) = (side(a), side(b));
        if da >= 0.0 {
            out.push(a.clone());
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            let t = da / (da - db);
            out.push(a.iter().zip(b).map(|(a, b)| a + (b - a) * t).collect());
        }
    }
    out
}

/// A polygon as triangles fanned from its first corner.
pub fn fan(polygon: &[Vertex]) -> Vec<[Vertex; 3]> {
    (1..polygon.len().saturating_sub(1))
        .map(|i| {
            [
                polygon[0].clone(),
                polygon[i].clone(),
                polygon[i + 1].clone(),
            ]
        })
        .collect()
}

/// A hole through a piece: an outline in the plane of a frame of its own,
/// anticlockwise and bulging nowhere inward, carried `deep` either way along
/// that frame's depth. `into` brings a point of the piece into the frame.
pub struct Hole {
    into: Affine3A,
    outline: Vec<Vec2>,
    deep: f32,
}

impl Hole {
    /// A gate's opening, carried through and past its wall.
    pub fn of_gate(into: Affine3A) -> Self {
        const ROUND: usize = 10;
        let radius = (gate::HEAD - gate::SILL) / 2.0;
        let (flat, middle) = (gate::HALF - radius, gate::SILL + radius);
        let mut outline = Vec::new();
        let half = std::f32::consts::FRAC_PI_2;
        for (centre, from) in [(flat, -half), (-flat, half)] {
            for step in 0..=ROUND {
                let turn = from + std::f32::consts::PI * step as f32 / ROUND as f32;
                outline.push(Vec2::new(centre, middle) + radius * Vec2::from_angle(turn));
            }
        }
        Self {
            into,
            outline,
            deep: gate::DEEP + PAST,
        }
    }

    /// How far outside each of its faces a point of the piece is: inside it
    /// when none is more than nought.
    fn outside(&self, vertex: &Vertex) -> Vec<f32> {
        let p = self.into.transform_point3(at(vertex));
        let mut off = vec![p.z - self.deep, -p.z - self.deep];
        for i in 0..self.outline.len() {
            let (a, b) = (self.outline[i], self.outline[(i + 1) % self.outline.len()]);
            let along = (b - a).normalize_or_zero();
            off.push(Vec2::new(along.y, -along.x).dot(p.xy() - a));
        }
        off
    }
}

/// Triangles with every hole cut out of them, and how many were cut.
pub fn carved(triangles: &[[Vertex; 3]], holes: &[Hole]) -> (Vec<Vertex>, usize) {
    let mut cut = 0;
    let mut out = Vec::with_capacity(triangles.len() * 3);
    for triangle in triangles {
        let mut pieces: Vec<[Vertex; 3]> = vec![triangle.clone()];
        let mut touched = false;
        for hole in holes {
            let mut next = Vec::with_capacity(pieces.len());
            for piece in pieces {
                let off = piece.each_ref().map(|corner| hole.outside(corner));
                // Wholly beyond one face of it: not in it at all.
                let faces = off[0].len();
                if (0..faces).any(|face| off.iter().all(|corner| corner[face] >= 0.0)) {
                    next.push(piece);
                    continue;
                }
                touched = true;
                // What is beyond each face in turn is kept; what is left
                // after the last is inside, and goes.
                let mut left: Vec<Vertex> = piece.to_vec();
                for face in 0..faces {
                    let beyond = kept(&left, |corner| hole.outside(corner)[face]);
                    next.extend(fan(&beyond));
                    left = kept(&left, |corner| -hole.outside(corner)[face]);
                    if left.len() < 3 {
                        break;
                    }
                }
            }
            pieces = next;
        }
        cut += usize::from(touched);
        out.extend(pieces.into_iter().flatten());
    }
    (out, cut)
}

/// Whether a gate leads somewhere: a hall stands near it.
pub fn leads(gate: &Placement, placements: &[Placement]) -> bool {
    placements.iter().any(|other| {
        other.piece.starts_with(HALLS)
            && other.at.translation.distance(gate.at.translation) <= LEADS
    })
}

/// The holes a placement is to have, if it is a shell or a hall with a gate
/// that leads somewhere within its reach: a hall's own wall stands across
/// the gate too.
pub fn holes(placement: &Placement, reach: f32, gates: &[&Placement]) -> Vec<Hole> {
    if !placement.piece.starts_with(SHELLS) && !placement.piece.starts_with(HALLS) {
        return Vec::new();
    }
    let scale = placement.at.scale.abs().max_element();
    let near = gates.iter().filter(|gate| {
        gate.at.translation.distance(placement.at.translation) <= reach * scale + LEADS
    });
    near.map(|gate| {
        Hole::of_gate(gate.at.compute_affine().inverse() * placement.at.compute_affine())
    })
    .collect()
}

/// Loose triangles as what is solid: a mesh with no indices makes no
/// collider of itself.
fn solid_as(vertices: &[Vertex]) -> Collider {
    let corners: Vec<Vec3> = vertices.iter().map(at).collect();
    let faces = (0..corners.len() as u32 / 3).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]);
    Collider::trimesh(corners, faces.collect())
}

/// On a shell waiting to be carved.
#[derive(Component)]
pub struct Carving {
    gltf: Handle<Gltf>,
    path: String,
    holes: Vec<Hole>,
}

impl Carving {
    pub fn of(assets: &AssetServer, path: String, holes: Vec<Hole>) -> Self {
        Self {
            gltf: assets.load(path.clone()),
            path,
            holes,
        }
    }
}

/// Each shell cut once its piece and its materials are in: drawn from what
/// is left, from both sides, and solid as that. One no hole touches is left
/// as the city drew it.
#[allow(clippy::too_many_arguments)]
pub fn build(
    mut commands: Commands,
    assets: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut solidity: Option<ResMut<Solidity>>,
    shells: Query<(Entity, &Carving, &Transform, Option<&Children>)>,
    solid: Query<(Entity, &Part)>,
) {
    'shells: for (entity, carving, place, drawn) in &shells {
        let Some(gltf) = gltfs.get(&carving.gltf) else {
            continue;
        };
        let mut whole = Vec::new();
        for handle in &gltf.meshes {
            let Some(mesh) = gltf_meshes.get(handle) else {
                continue 'shells;
            };
            for primitive in &mesh.primitives {
                let Some(mesh) = meshes.get(&primitive.mesh) else {
                    continue 'shells;
                };
                let index = primitive
                    .material
                    .as_ref()
                    .and_then(|material| gltf.materials.iter().position(|other| other == material));
                let material: Handle<StandardMaterial> = index.map_or_else(Handle::default, |i| {
                    assets.load(format!("{}#Material{i}/std", carving.path))
                });
                let Some(one_sided) = materials.get(&material) else {
                    continue 'shells;
                };
                whole.push((Soup::of(mesh), one_sided.clone()));
            }
        }
        let mut parts = Vec::new();
        let mut cut = 0;
        for (soup, material) in whole {
            let Some(soup) = soup else {
                continue;
            };
            let (vertices, touched) = carved(&soup.triangles, &carving.holes);
            cut += touched;
            if let Some(mesh) = soup.mesh(&vertices) {
                parts.push((mesh, solid_as(&vertices), material));
            }
        }
        commands.entity(entity).remove::<Carving>();
        if cut == 0 {
            continue;
        }
        info!("carve: {} cut through {cut} triangles", carving.path);
        for child in drawn.into_iter().flatten() {
            commands.entity(*child).despawn();
        }
        for (other, part) in &solid {
            if part.0 == entity {
                commands.entity(other).despawn();
            }
        }
        if let Some(solidity) = solidity.as_mut() {
            solidity.forget(entity);
        }
        let frame = city_frame().mul_transform(*place);
        for (mesh, shape, material) in parts {
            commands.spawn((
                RigidBody::Static,
                shape,
                CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                frame,
                Part(entity),
            ));
            let both = StandardMaterial {
                cull_mode: None,
                double_sided: true,
                ..material
            };
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(materials.add(both)),
                ChildOf(entity),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(x: f32, y: f32, z: f32) -> Vertex {
        vec![x, y, z, x * 0.1, y * 0.1]
    }

    /// A wall across a gate's way, a metre behind its back face.
    fn wall() -> Vec<[Vertex; 3]> {
        let z = -(gate::DEEP + 1.0);
        let c = [
            corner(-30.0, -5.0, z),
            corner(30.0, -5.0, z),
            corner(30.0, 20.0, z),
            corner(-30.0, 20.0, z),
        ];
        vec![
            [c[0].clone(), c[1].clone(), c[2].clone()],
            [c[0].clone(), c[2].clone(), c[3].clone()],
        ]
    }

    fn area(vertices: &[Vertex]) -> f32 {
        let triangles = vertices.as_chunks::<3>().0.iter();
        triangles
            .map(|t| {
                (at(&t[1]) - at(&t[0]))
                    .cross(at(&t[2]) - at(&t[0]))
                    .length()
                    / 2.0
            })
            .sum()
    }

    #[test]
    fn a_wall_across_a_gate_has_its_opening_cut_out_and_no_more() {
        let hole = Hole::of_gate(Affine3A::IDENTITY);
        let (left, cut) = carved(&wall(), &[hole]);
        assert_eq!(cut, 2);
        let radius = (gate::HEAD - gate::SILL) / 2.0;
        let opening =
            (gate::HALF - radius) * 2.0 * radius * 2.0 + std::f32::consts::PI * radius * radius;
        let gone = 60.0 * 25.0 - area(&left);
        assert!(
            (gone - opening).abs() < opening * 0.02,
            "{gone} of {opening}"
        );
        // Nothing left in the way, and what it had goes with it.
        let through = Vec3::new(0.0, 4.0, 0.0);
        assert!(left.iter().all(|v| at(v).xy().distance(through.xy()) > 3.0));
        assert!(left.iter().all(|v| (v[3] - v[0] * 0.1).abs() < 1e-4));
    }

    #[test]
    fn a_wall_far_down_the_way_or_off_to_one_side_is_left_whole() {
        let hole = Hole::of_gate(Affine3A::from_translation(Vec3::new(0.0, 0.0, 40.0)));
        let (left, cut) = carved(&wall(), &[hole]);
        assert_eq!((cut, left.len()), (0, 6));
        let hole = Hole::of_gate(Affine3A::from_translation(Vec3::new(80.0, 0.0, 0.0)));
        assert_eq!(carved(&wall(), &[hole]).1, 0);
    }
}
