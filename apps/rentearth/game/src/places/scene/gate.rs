//! The city's great gates: the pack's two-leaved doors (`doors__sm_doors*`),
//! each set through seven metres of wall. One opens as a figure comes near
//! and shuts behind them, letting gas go as its seal breaks and is made
//! (`seal.wesl`).
//!
//! The pack has a gate as one mesh. Here its leaves are cut from it where
//! they lie inside its opening and parted at its seam, to draw back to the
//! opening's edge either side; what is left is its frame and the lining of the way through.
//! It is solid as its frame with a panel across the opening that goes when
//! the leaves have.
//!
//! `RENTEARTH_GATES=open` holds every gate open, for a shot of one, and
//! `RENTEARTH_GATES=cycle` opens them all for four seconds in every eight.

use std::collections::HashMap;

use avian3d::prelude::{Collider, ColliderDisabled, CollisionLayers, LayerMask, RigidBody};
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::gltf::{Gltf, GltfMesh};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::Material;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::city_frame;
use super::pieces::Part;
use crate::actors::figure::Figure;
use crate::places::solid::Layer;

/// The pieces that are gates.
const PIECES: &str = "doors__sm_doors";
/// A gate's opening, measured off the pack's doors in the piece's own frame:
/// a stadium this far either side of its middle, from this high to this
/// high, through a wall this thick either way.
pub const HALF: f32 = 8.29;
pub const SILL: f32 = 0.66;
pub const HEAD: f32 = 7.74;
pub const DEEP: f32 = 3.67;
/// How much of its width a leaf gives up as it opens.
const SLIDES: f32 = 0.97;
/// Seconds a gate takes to open or shut, and to wait before it shuts.
const TAKES: f32 = 1.4;
const WAITS: f32 = 1.5;
/// How near its middle, in its own metres, a figure opens it.
const NEAR: f32 = 14.0;
const LEVEL: f32 = 9.0;
/// How far open before its opening can be walked through.
const CLEAR: f32 = 0.85;
/// The slope up to its sill either side, this long.
const RAMP: f32 = 2.2;
/// Seconds between looks for who is near: a crowd is many to ask of.
const LOOKS: f32 = 0.2;
/// Its gas: seconds it hangs and how thick, as the seal breaks and as it is
/// made; and how far before a face its sheet stands.
const BREAKS: (f32, f32) = (2.6, 1.0);
const SEALS: (f32, f32) = (1.3, 0.55);
const BEFORE: f32 = 0.35;

const SHADER: Handle<Shader> = uuid_handle!("7a41c9e2-0d5b-4f37-b8a6-91e3c2d04f6b");

pub fn is(piece: &str) -> bool {
    piece.starts_with(PIECES)
}

/// On a gate's placement.
#[derive(Component)]
pub struct Gate {
    gltf: Handle<Gltf>,
    path: String,
    /// Whether a hall stands behind it: one on a building's face with
    /// nothing built inside stays shut, rather than open on a wall.
    leads: bool,
    /// Nought shut, one open.
    open: f32,
    /// Seconds since anyone was near, and since it last looked.
    alone: f32,
    looked: f32,
    /// Seconds its gas has left to hang.
    gassed: f32,
    parts: Option<Parts>,
}

struct Parts {
    leaves: [Entity; 2],
    panel: Entity,
    /// Its gas: a sheet before each face, and what draws them.
    sheets: [Entity; 2],
    gas: Handle<SealMaterial>,
}

/// A gate's gas (`seal.wesl`): when it was let go, how long it hangs, how
/// thick, and the gate's seed.
#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct SealMaterial {
    #[uniform(0)]
    state: Vec4,
}

impl Material for SealMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
}

pub fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("seal.wesl"),
            "rentearth/scene/seal.wesl".to_owned(),
        ),
    );
}

/// Whether a gate opens for a figure: one that leads somewhere does. A
/// lock or an owner is asked here too, in time.
fn admits(gate: &Gate) -> bool {
    gate.leads
}

impl Gate {
    pub fn of(assets: &AssetServer, path: String, leads: bool) -> Self {
        Self {
            gltf: assets.load(path.clone()),
            path,
            leads,
            open: 0.0,
            alone: WAITS,
            looked: 0.0,
            gassed: 0.0,
            parts: None,
        }
    }
}

/// How far a point of a gate's own frame is inside its opening's edge, a
/// stadium: less than nought, outside it.
fn within(at: Vec3) -> f32 {
    let radius = (HEAD - SILL) / 2.0;
    let middle = Vec2::new(at.x.clamp(-(HALF - radius), HALF - radius), SILL + radius);
    radius - at.xy().distance(middle)
}

/// Whether a triangle is of a leaf: in the opening, and not lying along its
/// edge from face to face, as the lining of the way through does.
fn of_a_leaf(corners: [Vec3; 3]) -> bool {
    let middle = (corners[0] + corners[1] + corners[2]) / 3.0;
    // A plate drawn from one point of the edge to another lies along it too,
    // but flat in the wall's face: the lining runs through the wall.
    let depths = corners.map(|corner| corner.z);
    let through = depths.iter().copied().fold(f32::MIN, f32::max)
        - depths.iter().copied().fold(f32::MAX, f32::min);
    let lining = through > 0.5 && corners.iter().all(|corner| within(*corner).abs() < 0.06);
    within(middle) >= -0.02 && !lining
}

/// A vertex as every attribute it has, end to end.
type Vertex = Vec<f32>;

/// A triangle's part on the side of the seam `side` names: left of it for
/// minus one, right for one. Its vertices are laid end to end.
fn parted(triangle: &[Vertex; 3], side: f32) -> Vec<Vertex> {
    let mut kept: Vec<Vertex> = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (&triangle[i], &triangle[(i + 1) % 3]);
        let (ax, bx) = (a[0] * side, b[0] * side);
        if ax >= 0.0 {
            kept.push(a.clone());
        }
        if (ax > 0.0 && bx < 0.0) || (ax < 0.0 && bx > 0.0) {
            let t = ax / (ax - bx);
            kept.push(a.iter().zip(b).map(|(a, b)| a + (b - a) * t).collect());
        }
    }
    match kept.len() {
        3 => kept,
        4 => vec![
            kept[0].clone(),
            kept[1].clone(),
            kept[2].clone(),
            kept[0].clone(),
            kept[2].clone(),
            kept[3].clone(),
        ],
        _ => Vec::new(),
    }
}

/// A gate's mesh as its frame, its left leaf and its right.
fn split(mesh: &Mesh) -> [Option<Mesh>; 3] {
    let none = || [None, None, None];
    // Position first, then whatever else is floats.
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
        return none();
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
    let mut groups: [Vec<Vertex>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for corner in indices.as_chunks::<3>().0 {
        let triangle = [vertex(corner[0]), vertex(corner[1]), vertex(corner[2])];
        let at = |v: &Vertex| Vec3::new(v[0], v[1], v[2]);
        if !of_a_leaf([at(&triangle[0]), at(&triangle[1]), at(&triangle[2])]) {
            groups[0].extend(triangle);
            continue;
        }
        groups[1].extend(parted(&triangle, -1.0));
        groups[2].extend(parted(&triangle, 1.0));
    }
    groups.map(|vertices| {
        if vertices.is_empty() {
            return None;
        }
        let mut made = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        let mut from = 0;
        for (attribute, width) in &layout {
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
    })
}

/// A piece's gate, cut: each part's meshes with their materials, and how
/// far its frame reaches either side and up.
struct Cut {
    parts: [Vec<(Handle<Mesh>, Handle<StandardMaterial>)>; 3],
    reach: Vec2,
}

/// Each piece's gate as cut, shared by its placements, and the sheet their
/// gas is drawn on.
#[derive(Default)]
pub struct Made(HashMap<AssetId<Gltf>, Cut>, Option<Handle<Mesh>>);

/// Each gate built once its piece is in: frame, leaves, and what of it is
/// solid.
#[allow(clippy::too_many_arguments)]
pub fn build(
    mut commands: Commands,
    assets: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut gases: ResMut<Assets<SealMaterial>>,
    mut made: Local<Made>,
    mut gates: Query<(Entity, &mut Gate, &Transform)>,
) {
    for (entity, mut gate, at) in &mut gates {
        if gate.parts.is_some() {
            continue;
        }
        let id = gate.gltf.id();
        if let std::collections::hash_map::Entry::Vacant(empty) = made.0.entry(id) {
            let Some(cut) = cut(&gate, &assets, &gltfs, &gltf_meshes, &mut meshes) else {
                continue;
            };
            empty.insert(cut);
        }
        let cut = &made.0[&id];
        let part = |commands: &mut Commands, which: usize| {
            let part = commands
                .spawn((Transform::IDENTITY, Visibility::Inherited, ChildOf(entity)))
                .id();
            for (mesh, material) in &cut.parts[which] {
                commands.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    ChildOf(part),
                ));
            }
            part
        };
        part(&mut commands, 0);
        let leaves = [part(&mut commands, 1), part(&mut commands, 2)];

        // Solid under no parent, as the city's pieces are.
        let frame = city_frame().mul_transform(*at);
        let solid = |commands: &mut Commands, size: Vec3, middle: Vec3, tilt: f32| {
            let within =
                Transform::from_translation(middle).with_rotation(Quat::from_rotation_x(tilt));
            commands
                .spawn((
                    RigidBody::Static,
                    Collider::cuboid(size.x, size.y, size.z),
                    CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                    frame.mul_transform(within),
                    Part(entity),
                ))
                .id()
        };
        let (wide, tall, deep) = (
            cut.reach.x.max(HALF + 0.2),
            cut.reach.y.max(HEAD + 0.2),
            DEEP * 2.0,
        );
        for side in [-1.0, 1.0] {
            let jamb = wide - HALF;
            let middle = Vec3::new(side * (HALF + jamb / 2.0), tall / 2.0, 0.0);
            solid(&mut commands, Vec3::new(jamb, tall, deep), middle, 0.0);
            // Up to the sill from the floor either side of the wall.
            let slope = (SILL / RAMP).atan();
            let long = (SILL * SILL + RAMP * RAMP).sqrt();
            let foot = Vec3::new(0.0, SILL / 2.0 - 0.05, side * (DEEP + RAMP / 2.0));
            solid(
                &mut commands,
                Vec3::new(HALF * 2.0, 0.1, long),
                foot,
                side * slope,
            );
        }
        let lintel = Vec3::new(0.0, (HEAD + tall) / 2.0, 0.0);
        solid(
            &mut commands,
            Vec3::new(HALF * 2.0, tall - HEAD, deep),
            lintel,
            0.0,
        );
        let sill = Vec3::new(0.0, SILL / 2.0, 0.0);
        solid(&mut commands, Vec3::new(HALF * 2.0, SILL, deep), sill, 0.0);
        let across = Vec3::new(0.0, (SILL + HEAD) / 2.0, 0.0);
        let panel = solid(
            &mut commands,
            Vec3::new(HALF * 2.0, HEAD - SILL, deep),
            across,
            0.0,
        );
        let sheet = made
            .1
            .get_or_insert_with(|| meshes.add(Rectangle::new(HALF * 2.0, HEAD - SILL)))
            .clone();
        let gas = gases.add(SealMaterial {
            state: Vec4::new(-1e3, 1.0, 0.0, entity.index_u32() as f32 * 0.37),
        });
        let sheets = [1.0, -1.0].map(|face: f32| {
            let before = Vec3::new(0.0, (SILL + HEAD) / 2.0, face * (DEEP + BEFORE));
            let turned = Quat::from_rotation_y(if face > 0.0 {
                0.0
            } else {
                std::f32::consts::PI
            });
            commands
                .spawn((
                    Mesh3d(sheet.clone()),
                    MeshMaterial3d(gas.clone()),
                    Transform::from_translation(before).with_rotation(turned),
                    Visibility::Hidden,
                    NotShadowCaster,
                    NotShadowReceiver,
                    ChildOf(entity),
                ))
                .id()
        });
        gate.parts = Some(Parts {
            leaves,
            panel,
            sheets,
            gas,
        });
    }
}

/// A piece's primitives cut into frame and leaves, once they are all in.
fn cut(
    gate: &Gate,
    assets: &AssetServer,
    gltfs: &Assets<Gltf>,
    gltf_meshes: &Assets<GltfMesh>,
    meshes: &mut Assets<Mesh>,
) -> Option<Cut> {
    let gltf = gltfs.get(&gate.gltf)?;
    let mut parts: [Vec<(Handle<Mesh>, Handle<StandardMaterial>)>; 3] = default();
    let mut reach = Vec2::ZERO;
    let mut whole = Vec::new();
    for handle in &gltf.meshes {
        for primitive in &gltf_meshes.get(handle)?.primitives {
            whole.push((
                meshes.get(&primitive.mesh)?.clone(),
                primitive.material.clone(),
            ));
        }
    }
    for (mesh, material) in whole {
        // The glTF's own material, as the StandardMaterial bevy made of it.
        let index =
            material.and_then(|material| gltf.materials.iter().position(|m| *m == material));
        let material: Handle<StandardMaterial> = index.map_or_else(Handle::default, |index| {
            assets.load(format!("{}#Material{index}/std", gate.path))
        });
        if let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        {
            for at in positions {
                reach = reach.max(Vec2::new(at[0].abs(), at[1]));
            }
        }
        for (which, made) in split(&mesh).into_iter().enumerate() {
            if let Some(made) = made {
                parts[which].push((meshes.add(made), material.clone()));
            }
        }
    }
    Some(Cut { parts, reach })
}

/// A gate opens while a figure it admits is near it, waits a little once
/// they have gone, and shuts; and lets its gas go as it starts to open and
/// as it comes shut.
pub fn work(
    time: Res<Time>,
    mut commands: Commands,
    figures: Query<&GlobalTransform, With<Figure>>,
    mut gases: ResMut<Assets<SealMaterial>>,
    mut gates: Query<(&mut Gate, &GlobalTransform)>,
    mut leaves: Query<&mut Transform>,
    mut shown: Query<&mut Visibility>,
) {
    static HELD: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let held = match HELD
        .get_or_init(|| {
            crate::base::dev::get("RENTEARTH_GATES")
                .unwrap_or_default()
                .to_string()
        })
        .as_str()
    {
        "open" => Some(true),
        "cycle" => Some(time.elapsed_secs() % 8.0 < 4.0),
        _ => None,
    };
    let dt = time.delta_secs();
    for (mut gate, at) in &mut gates {
        let Some(parts) = &gate.parts else {
            continue;
        };
        let (leaves_of, panel, sheets, gas) =
            (parts.leaves, parts.panel, parts.sheets, parts.gas.clone());
        gate.looked += dt;
        if gate.looked >= LOOKS {
            let into = at.affine().inverse();
            let near = held.unwrap_or_else(|| {
                admits(&gate)
                    && figures.iter().any(|one| {
                        let off = into.transform_point3(one.translation());
                        off.xz().length() <= NEAR && off.y > -LEVEL && off.y < LEVEL + HEAD
                    })
            });
            gate.alone = if near { 0.0 } else { gate.alone + gate.looked };
            gate.looked = 0.0;
        }
        if gate.gassed > 0.0 {
            gate.gassed -= dt;
            if gate.gassed <= 0.0 {
                for sheet in sheets {
                    if let Ok(mut seen) = shown.get_mut(sheet) {
                        seen.set_if_neq(Visibility::Hidden);
                    }
                }
            }
        }
        let wanted = f32::from(u8::from(gate.alone < WAITS));
        if gate.open == wanted {
            continue;
        }
        let was = gate.open;
        let step = dt / TAKES;
        gate.open = if was < wanted {
            (was + step).min(wanted)
        } else {
            (was - step).max(wanted)
        };
        // Its seal breaks as it starts to open, and is made as it comes shut.
        let let_go = match (was == 0.0, gate.open == 0.0) {
            (true, false) => Some(BREAKS),
            (false, true) => Some(SEALS),
            _ => None,
        };
        if let Some((lasts, thick)) = let_go {
            if let Some(mut gas) = gases.get_mut(&gas) {
                gas.state.x = time.elapsed_secs_wrapped();
                gas.state.y = lasts;
                gas.state.z = thick;
            }
            gate.gassed = lasts;
            for sheet in sheets {
                if let Ok(mut seen) = shown.get_mut(sheet) {
                    seen.set_if_neq(Visibility::Inherited);
                }
            }
        }
        // Eased: it starts and stops gently.
        let eased = gate.open * gate.open * (3.0 - 2.0 * gate.open);
        for (leaf, side) in leaves_of.into_iter().zip([-1.0, 1.0]) {
            if let Ok(mut place) = leaves.get_mut(leaf) {
                // Drawn in toward its own edge of the opening: slid whole
                // it stood out of the wall either side, which is no wider
                // than the frame.
                place.scale.x = 1.0 - eased * SLIDES;
                place.translation.x = side * HALF * eased * SLIDES;
            }
        }
        match (was >= CLEAR, gate.open >= CLEAR) {
            (false, true) => {
                commands.entity(panel).insert(ColliderDisabled);
            }
            (true, false) => {
                commands.entity(panel).remove::<ColliderDisabled>();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(corners: [[f32; 3]; 4]) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners.to_vec())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 4])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
    }

    fn xs(mesh: &Mesh) -> Vec<f32> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(at)) => at.iter().map(|at| at[0]).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_opening_is_a_stadium() {
        assert!(within(Vec3::new(0.0, 4.0, 3.0)) > 0.0);
        assert!(
            within(Vec3::new(HALF - 0.1, 4.2, 0.0)) > 0.0,
            "its round end's tip"
        );
        assert!(
            within(Vec3::new(HALF - 0.1, SILL + 0.2, 0.0)) < 0.0,
            "nor its corner"
        );
        assert!(within(Vec3::new(0.0, HEAD + 0.5, 0.0)) < 0.0);
        assert!(within(Vec3::new(HALF + 0.5, 4.2, 0.0)) < 0.0);
    }

    #[test]
    fn the_lining_of_the_way_through_stays_with_the_frame() {
        let along = |z: f32, x: f32| Vec3::new(x, HEAD, z);
        assert!(!of_a_leaf([
            along(-DEEP, 1.0),
            along(DEEP, 1.0),
            along(DEEP, 1.4)
        ]));
        let face = |x: f32, y: f32| Vec3::new(x, y, 2.5);
        assert!(of_a_leaf([
            face(1.0, HEAD),
            face(1.4, HEAD),
            face(1.2, 7.0)
        ]));
        // A plate strung between points of the edge is a leaf's.
        assert!(of_a_leaf([
            face(1.0, HEAD),
            face(1.4, HEAD),
            face(1.2, SILL)
        ]));
    }

    #[test]
    fn a_plate_across_the_seam_is_parted_at_it_and_the_frame_left_whole() {
        let plate = quad([
            [-4.0, 2.0, 0.0],
            [4.0, 2.0, 0.0],
            [4.0, 6.0, 0.0],
            [-4.0, 6.0, 0.0],
        ]);
        let [frame, left, right] = split(&plate);
        assert!(frame.is_none());
        let (left, right) = (left.unwrap(), right.unwrap());
        assert!(xs(&left).iter().all(|x| *x <= 1e-5) && !xs(&left).is_empty());
        assert!(xs(&right).iter().all(|x| *x >= -1e-5) && !xs(&right).is_empty());
        assert!(
            left.attribute(Mesh::ATTRIBUTE_UV_0).is_some(),
            "with all it had"
        );

        let above = quad([
            [-4.0, 8.0, 0.0],
            [4.0, 8.0, 0.0],
            [4.0, 8.3, 0.0],
            [-4.0, 8.3, 0.0],
        ]);
        let [frame, left, right] = split(&above);
        assert!(frame.is_some() && left.is_none() && right.is_none());
    }
}
