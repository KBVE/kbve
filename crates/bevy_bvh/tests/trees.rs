use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy_bvh::{MeshTree, NoTriangles, Placed, SceneTree, Shape, Triangles};

mod common;
use common::{Dice, every, ground};

fn entity(n: usize) -> Entity {
    Entity::from_raw_u32(n as u32).unwrap()
}

fn ray(from: Vec3, way: Vec3) -> Ray3d {
    Ray3d::new(from, Dir3::new(way).unwrap())
}

#[test]
fn a_mesh_tree_strikes_what_trying_every_triangle_strikes() {
    let mut dice = Dice(1);
    let soup = (0..3_000)
        .map(|_| {
            let at = dice.within(10.0);
            [0; 3].map(|_| at + dice.within(0.8))
        })
        .collect();
    let level = ground(40, 20.0)
        .into_iter()
        .map(|corners| corners.map(|at| at.with_y(0.0)))
        .collect();
    for triangles in [soup, ground(40, 20.0), level] {
        let triangles: Vec<[Vec3; 3]> = triangles;
        let tree = MeshTree::new(&triangles);
        assert_eq!(tree.len(), triangles.len());
        let mut struck = 0;
        for n in 0..3_000 {
            let from = dice.within(12.0);
            let way = match n % 4 {
                0 => Vec3::NEG_Y,
                _ => dice.within(8.0) - from,
            };
            let ray = ray(from, way);
            let reach = if n % 3 == 0 { 4.0 } else { f32::INFINITY };
            let (found, right) = (tree.cast(ray, reach), every(&triangles, ray, reach));
            assert_eq!(found.is_some(), right.is_some(), "{ray:?}");
            if let (Some(found), Some((number, off))) = (found, right) {
                struck += 1;
                assert_eq!(found.triangle, number, "{ray:?}");
                assert!((found.distance - off).abs() < 1e-3, "{found:?} for {off}");
            }
        }
        assert!(struck > 500, "only {struck} rays struck anything");
    }
}

#[test]
fn a_mesh_tree_is_struck_from_both_sides_and_no_further_than_asked() {
    let tree = MeshTree::new(&[[Vec3::ZERO, Vec3::X, Vec3::Y]]);
    let at = Vec3::new(0.2, 0.2, 0.0);
    for side in [Vec3::Z, Vec3::NEG_Z] {
        let hit = tree.cast(ray(at + side * 3.0, -side), 3.5).unwrap();
        assert_eq!((hit.triangle, hit.distance), (0, 3.0));
        assert_eq!(tree.cast(ray(at + side * 3.0, -side), 2.5), None);
        assert_eq!(tree.cast(ray(at + side * 3.0, side), 100.0), None);
    }
}

#[test]
fn what_is_not_a_triangle_is_left_out_and_the_rest_keep_their_numbers() {
    let good = [Vec3::ZERO, Vec3::X, Vec3::Y];
    let tree = MeshTree::new(&[[Vec3::NAN; 3], good]);
    let down = ray(Vec3::new(0.2, 0.2, 1.0), Vec3::NEG_Z);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree.cast(down, 9.0).unwrap().triangle, 1);
    for none in [MeshTree::new(&[]), MeshTree::new(&[[Vec3::NAN; 3]])] {
        assert!(none.is_empty() && none.bounds().is_none());
        assert_eq!(none.cast(down, 9.0), None);
    }
}

#[test]
fn a_meshs_triangles_are_read_listed_stripped_indexed_or_not() {
    let square = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]].to_vec();
    let mesh = |topology, positions: Vec<[f32; 3]>, usage| {
        Mesh::new(topology, usage).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    };
    let (list, strip) = (
        PrimitiveTopology::TriangleList,
        PrimitiveTopology::TriangleStrip,
    );
    let both = RenderAssetUsages::default();
    let indexed = mesh(list, square.clone(), both)
        .with_inserted_indices(Indices::U16(vec![0, 1, 2, 2, 1, 3, 0, 1, 99]));
    let spread = [0, 1, 2, 2, 1, 3].map(|n: usize| square[n]).to_vec();
    for read in [
        indexed,
        mesh(list, spread, both),
        mesh(strip, square.clone(), both),
    ] {
        let tree = MeshTree::from(&Triangles::of(&read).unwrap());
        assert_eq!(tree.len(), 2);
        for (at, number) in [(0.1, 0), (0.9, 1)] {
            let down = ray(Vec3::new(at, at, 1.0), Vec3::NEG_Z);
            assert_eq!(tree.cast(down, 9.0).unwrap().triangle, number);
        }
    }
    let lines = mesh(PrimitiveTopology::LineList, square.clone(), both);
    assert_eq!(
        Triangles::of(&lines).unwrap_err(),
        NoTriangles::NotTriangles
    );
    let mut gone = mesh(list, square, RenderAssetUsages::RENDER_WORLD);
    gone.take_gpu_data().unwrap();
    assert_eq!(Triangles::of(&gone).unwrap_err(), NoTriangles::NotHere);
}

#[test]
fn a_scene_tree_strikes_what_trying_every_placed_triangle_strikes() {
    let mut dice = Dice(2);
    let triangles = ground(6, 4.0);
    let shared = Arc::new(MeshTree::new(&triangles));
    let (mut placed, mut world) = (Vec::new(), Vec::new());
    for n in 0..200 {
        let scale = Vec3::new(1.0, 2.0, 0.3) * (1.5 + dice.roll());
        let at = Affine3A::from_scale_rotation_translation(scale, dice.turn(), dice.within(30.0));
        placed.push(Placed {
            entity: entity(n),
            shape: Shape::Mesh(shared.clone()),
            at,
        });
        let stood = |corners: &[Vec3; 3]| corners.map(|corner| at.transform_point3(corner));
        world.extend(triangles.iter().map(stood));
    }
    let tree = SceneTree::new(placed);
    let mut struck = 0;
    for n in 0..3_000 {
        let from = dice.within(40.0);
        let ray = ray(from, dice.within(25.0) - from);
        let reach = if n % 3 == 0 { 15.0 } else { f32::INFINITY };
        let (found, right) = (tree.cast(ray, reach, |_| true), every(&world, ray, reach));
        assert_eq!(found.is_some(), right.is_some(), "{ray:?}");
        if let (Some(found), Some((number, off))) = (found, right) {
            struck += 1;
            let (thing, triangle) = (number / 72, number % 72);
            assert_eq!(found.entity, entity(thing as usize), "{ray:?}");
            assert_eq!(found.triangle, Some(triangle));
            assert!((found.distance - off).abs() < 1e-3, "{found:?} for {off}");
        }
    }
    assert!(struck > 500, "only {struck} rays struck anything");
}

/// How far `at` is from a capsule's skin, less than nought within.
fn off_capsule(at: Vec3, a: Vec3, b: Vec3, radius: f32) -> f32 {
    let along = b - a;
    let share = (at - a).dot(along) / along.length_squared();
    at.distance(a + along * share.clamp(0.0, 1.0)) - radius
}

#[test]
fn a_capsule_is_struck_where_walking_up_to_its_skin_stops() {
    let (a, b, radius) = (Vec3::Y * 0.3, Vec3::Y * 1.5, 0.3);
    let one = |shape| {
        SceneTree::new([Placed {
            entity: entity(0),
            shape,
            at: Affine3A::IDENTITY,
        }])
    };
    let tree = one(Shape::Capsule { a, b, radius });
    let mut dice = Dice(3);
    let (mut struck, mut grazed) = (0, 0);
    for n in 0..4_000 {
        let from = dice.within(if n % 2 == 0 { 3.0 } else { 900.0 });
        let at = Vec3::Y * 0.9 + dice.within(0.8);
        let ray = ray(from, at - from);
        let (mut gone, mut nearest) = (0.0, f32::INFINITY);
        for _ in 0..4_000 {
            let left = off_capsule(ray.get_point(gone), a, b, radius);
            nearest = nearest.min(left);
            if left < 1e-4 || gone > 2_000.0 {
                break;
            }
            gone += left;
        }
        // From 900 m an f32 places to a tenth of a millimetre: what only
        // grazes the skin may go either way.
        if (1e-4..5e-3).contains(&nearest) {
            grazed += 1;
            continue;
        }
        let found = tree.cast(ray, f32::INFINITY, |_| true);
        if nearest < 1e-4 {
            let Some(hit) = found else {
                let deep = (0..200)
                    .map(|n| off_capsule(ray.get_point(gone + n as f32 * 0.01), a, b, radius))
                    .fold(f32::INFINITY, f32::min);
                assert!(deep > -5e-3, "missed, {deep} deep: {ray:?}");
                continue;
            };
            struck += 1;
            let left = off_capsule(ray.get_point(hit.distance), a, b, radius);
            assert!(left.abs() < 5e-3 || hit.distance == 0.0, "{left}: {ray:?}");
            assert!((hit.distance - gone).abs() < 0.1, "{hit:?} for {gone}");
            assert_eq!(hit.triangle, None);
        } else {
            assert_eq!(found, None, "{ray:?}");
        }
    }
    assert!(struck > 1_000 && grazed < 200, "{struck} struck, {grazed}");

    let ball = one(Shape::Capsule { a, b: a, radius });
    let along = ball.cast(ray(Vec3::new(5.0, 0.3, 0.0), Vec3::NEG_X), 9.0, |_| true);
    assert!((along.unwrap().distance - 4.7).abs() < 1e-5);
    let down = tree.cast(ray(Vec3::Y * 5.0, Vec3::NEG_Y), 9.0, |_| true);
    assert!((down.unwrap().distance - 3.2).abs() < 1e-5);
    let within = tree.cast(ray(Vec3::Y, Vec3::X), 9.0, |_| true);
    assert_eq!(within.unwrap().distance, 0.0);
}

#[test]
fn a_scaled_cuboid_is_measured_in_the_worlds_metres_and_one_not_wanted_is_gone_through() {
    let cuboid = |n, x: f32, scale: f32| Placed {
        entity: entity(n),
        shape: Shape::Cuboid {
            min: Vec3::splat(-0.5),
            max: Vec3::splat(0.5),
        },
        at: Affine3A::from_scale_rotation_translation(
            Vec3::splat(scale),
            Quat::IDENTITY,
            Vec3::X * x,
        ),
    };
    let tree = SceneTree::new([
        cuboid(1, 10.0, 4.0),
        cuboid(2, 20.0, 0.5),
        cuboid(3, 5.0, 0.0),
    ]);
    assert_eq!(tree.len(), 2, "one scaled to nothing is left out");
    let along = ray(Vec3::ZERO, Vec3::X);
    let hit = tree.cast(along, 50.0, |_| true).unwrap();
    assert_eq!((hit.entity, hit.distance), (entity(1), 8.0));
    let past = tree.cast(along, 50.0, |it| it != entity(1)).unwrap();
    assert_eq!((past.entity, past.distance), (entity(2), 19.75));
    assert_eq!(tree.cast(along, 7.5, |_| true), None);
    let within = tree.cast(ray(Vec3::X * 10.0, Vec3::Y), 50.0, |_| true);
    assert_eq!(within.unwrap().distance, 0.0);
}

#[test]
fn invalid_u32_indices_and_a_trailing_pair_keep_the_valid_face_number() {
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    )
    .with_inserted_indices(Indices::U32(vec![0, 1, u32::MAX, 0, 1, 2, 1, 2]));
    let tree = MeshTree::from(&Triangles::of(&mesh).unwrap());
    let down = ray(Vec3::new(0.25, 0.25, 1.0), Vec3::NEG_Z);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree.cast(down, 2.0).unwrap().triangle, 1);
}

#[test]
fn a_collapsed_capsule_behaves_like_a_sphere() {
    let scene = SceneTree::new([Placed {
        entity: entity(1),
        shape: Shape::Capsule {
            a: Vec3::ZERO,
            b: Vec3::ZERO,
            radius: 1.0,
        },
        at: Affine3A::from_translation(Vec3::X * 5.0),
    }]);
    let along = ray(Vec3::ZERO, Vec3::X);
    assert_eq!(scene.cast(along, 3.9, |_| true), None);
    let hit = scene.cast(along, 4.1, |_| true).unwrap();
    assert_eq!(hit.distance, 4.0);
    assert_eq!(hit.triangle, None);
    assert_eq!(scene.cast(along, 10.0, |_| false), None);
}
