use godot::classes::base_material_3d::CullMode;
use godot::classes::mesh::{ArrayType, PrimitiveType};
use godot::classes::multi_mesh::TransformFormat;
use godot::classes::{
    ArrayMesh, BoxMesh, INode3D, Mesh, MeshInstance3D, MultiMesh, MultiMeshInstance3D, Node3D,
    StandardMaterial3D,
};
use godot::prelude::*;
use psx_sim::Valley;

use crate::mesh::ground;

/// How thick a floor is drawn, and how tall a trunk, metres.
const FLOOR: f32 = 0.12;
const TRUNK: f32 = 6.0;

/// The valley, plain: its ground, and a block for each thing walked on or into.
#[derive(GodotClass)]
#[class(init, base=Node3D)]
pub struct Land {
    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for Land {
    fn ready(&mut self) {
        let valley = Valley::baked();
        let made = ground(&valley);
        let v3 = |all: &[[f32; 3]]| -> PackedVector3Array {
            all.iter().map(|&[x, y, z]| Vector3::new(x, y, z)).collect()
        };
        let mut arrays = VarArray::new();
        arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
        let mut lay = |of: ArrayType, what: Variant| arrays.set(of.ord() as usize, &what);
        lay(ArrayType::VERTEX, v3(&made.points).to_variant());
        lay(ArrayType::NORMAL, v3(&made.normals).to_variant());
        lay(
            ArrayType::INDEX,
            PackedInt32Array::from(made.corners).to_variant(),
        );
        let mut mesh = ArrayMesh::new_gd();
        mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
        mesh.surface_set_material(0, &paint(Color::from_rgb(0.25, 0.36, 0.17)));
        let mut node = MeshInstance3D::new_alloc();
        node.set_name("Ground");
        node.set_mesh(&mesh);
        self.base_mut().add_child(&node);

        let block = |x, z, yaw, (w, d): (f32, f32), (low, high): (f32, f32)| {
            let size = Vector3::new(w, (high - low).max(0.02), d);
            let turned = Basis::from_axis_angle(Vector3::UP, yaw);
            Transform3D::new(
                turned * Basis::from_scale(size),
                Vector3::new(x, (low + high) / 2.0, z),
            )
        };
        let walls = valley
            .walls()
            .map(|w| block(w.x, w.z, w.yaw, (w.w, w.d), (w.low, w.high)));
        self.blocks("Walls", walls.collect(), Color::from_rgb(0.55, 0.5, 0.42));
        let floors = valley
            .floors()
            .map(|f| block(f.x, f.z, f.yaw, (f.w, f.d), (f.high - FLOOR, f.high)));
        self.blocks("Floors", floors.collect(), Color::from_rgb(0.4, 0.28, 0.17));
        let trunks = valley.trunks().map(|[x, z, r]| {
            let y = valley.height(x, z);
            block(x, z, 0.0, (r * 2.0, r * 2.0), (y - 0.5, y + TRUNK))
        });
        self.blocks(
            "Trunks",
            trunks.collect(),
            Color::from_rgb(0.27, 0.18, 0.11),
        );
    }
}

impl Land {
    fn blocks(&mut self, name: &str, all: Vec<Transform3D>, color: Color) {
        let mut shape = BoxMesh::new_gd();
        shape.set_material(&paint(color));
        let mut many = MultiMesh::new_gd();
        many.set_transform_format(TransformFormat::TRANSFORM_3D);
        many.set_mesh(&shape.upcast::<Mesh>());
        many.set_instance_count(all.len() as i32);
        for (i, at) in all.into_iter().enumerate() {
            many.set_instance_transform(i as i32, at);
        }
        let mut node = MultiMeshInstance3D::new_alloc();
        node.set_name(name);
        node.set_multimesh(&many);
        self.base_mut().add_child(&node);
    }
}

fn paint(color: Color) -> Gd<StandardMaterial3D> {
    let mut paint = StandardMaterial3D::new_gd();
    paint.set_albedo(color);
    paint.set_cull_mode(CullMode::BACK);
    paint.set_roughness(0.95);
    paint
}
