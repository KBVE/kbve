//! The valley's ground as triangles.

use psx_sim::Valley;

#[derive(Default)]
pub struct Mesh {
    pub points: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub corners: Vec<i32>,
}

/// Its corners are the baked ones and its triangles are cut as `Valley::height`
/// cuts them, so that feet are on what is seen.
pub fn ground(valley: &Valley) -> Mesh {
    let cell = valley.cell();
    let out = valley.reach() + cell * 2.0;
    let side = (out * 2.0 / cell) as usize + 1;
    let at = |i: usize| i as f32 * cell - out;
    let mut mesh = Mesh::default();
    for (x, z) in (0..side).flat_map(|j| (0..side).map(move |i| (at(i), at(j)))) {
        mesh.points.push([x, valley.height(x, z), z]);
        let dx = valley.height(x + cell, z) - valley.height(x - cell, z);
        let dz = valley.height(x, z + cell) - valley.height(x, z - cell);
        let long = dx.hypot(dz).hypot(cell * 2.0);
        mesh.normals
            .push([-dx / long, cell * 2.0 / long, -dz / long]);
    }
    for j in 0..side - 1 {
        for i in 0..side - 1 {
            let o = (j * side + i) as i32;
            let (right, down) = (o + 1, o + side as i32);
            // Clockwise from above, which is Godot's front.
            mesh.corners.extend([o, right, down, right, down + 1, down]);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_seen_is_what_is_walked_on() {
        let valley = Valley::baked();
        let mesh = ground(&valley);
        assert_eq!(mesh.points.len(), mesh.normals.len());
        for corners in mesh.corners.as_chunks::<3>().0.iter().step_by(97) {
            let [a, b, c] = corners.map(|i| mesh.points[i as usize]);
            let mid = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
            let walked = valley.height(mid[0], mid[2]);
            assert!((mid[1] - walked).abs() < 1e-3, "{mid:?} {walked}");
            let turn = (b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0]);
            assert!(turn > 0.0, "not clockwise from above");
        }
    }
}
