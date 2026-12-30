//! The trees against trying every triangle, what they take to build, and what
//! the plugin takes of a frame. `cargo bench -p bevy_bvh`.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::asset::AssetEventSystems;
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::math::Affine3A;
use bevy::prelude::*;
use bevy_bvh::{BvhPlugin, BvhSystems, MeshTree, Placed, Scene, SceneTree, Shape, Traced};
use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};

#[path = "../tests/common/mod.rs"]
mod common;
use common::{Dice, every, ground};

const RAYS: usize = 64;
/// About what a city's scene holds: things, and the different meshes of them.
const THINGS: usize = 5_000;
const MESHES: usize = 200;
/// Those that move every frame: the ships and figures, or after a rebase all.
const MOVING: [usize; 2] = [300, THINGS];

fn over(dice: &mut Dice, wide: f32) -> Vec<Ray3d> {
    (0..RAYS)
        .map(|_| {
            let from = dice.within(wide * 0.5) * Vec3::new(1.0, 0.0, 1.0) + Vec3::Y * wide * 0.3;
            let to = dice.within(wide * 0.5) * Vec3::new(1.0, 0.0, 1.0);
            Ray3d::new(from, Dir3::new(to - from).unwrap())
        })
        .collect()
}

fn one_mesh(c: &mut Criterion) {
    let mut group = c.benchmark_group("one mesh, one ray");
    for side in [32, 100, 316] {
        let triangles = ground(side, 100.0);
        let tree = MeshTree::new(&triangles);
        let rays = over(&mut Dice(7), 100.0);
        println!(
            "{} triangles: {} bytes each",
            triangles.len(),
            tree.bytes() / triangles.len()
        );
        let mut next = 0;
        group.bench_function(BenchmarkId::new("tree", triangles.len()), |b| {
            b.iter(|| {
                next = (next + 1) % RAYS;
                black_box(tree.cast(rays[next], f32::INFINITY))
            })
        });
        group.bench_function(BenchmarkId::new("every triangle", triangles.len()), |b| {
            b.iter(|| {
                next = (next + 1) % RAYS;
                black_box(every(&triangles, rays[next], f32::INFINITY))
            })
        });
        group.bench_function(BenchmarkId::new("build", triangles.len()), |b| {
            b.iter(|| MeshTree::new(black_box(&triangles)))
        });
    }
    group.finish();
}

fn city(dice: &mut Dice) -> Vec<Placed> {
    let meshes: Vec<_> = (0..MESHES)
        .map(|n| Arc::new(MeshTree::new(&ground(8 + n % 40, 12.0))))
        .collect();
    (0..THINGS)
        .map(|n| Placed {
            entity: Entity::from_raw_u32(n as u32).unwrap(),
            shape: Shape::Mesh(meshes[n % MESHES].clone()),
            at: Affine3A::from_rotation_translation(dice.turn(), dice.within(500.0)),
        })
        .collect()
}

fn one_scene(c: &mut Criterion) {
    let mut dice = Dice(11);
    let placed = city(&mut dice);
    let tree = SceneTree::new(placed.clone());
    let rays = over(&mut dice, 1_000.0);
    let mut group = c.benchmark_group("a scene of 5000 things");
    let mut next = 0;
    group.bench_function("one ray", |b| {
        b.iter(|| {
            next = (next + 1) % RAYS;
            black_box(tree.cast(rays[next], f32::INFINITY, |_| true))
        })
    });
    group.bench_function("build", |b| {
        b.iter_batched(|| placed.clone(), SceneTree::new, BatchSize::LargeInput)
    });
    group.finish();
}

#[derive(Component)]
struct Moves;

#[derive(Resource)]
struct Began(Instant);

#[derive(Resource, Default)]
struct Took(Vec<Duration>);

fn app(moving: usize) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        TransformPlugin,
        BvhPlugin,
    ))
    .init_asset::<Mesh>()
    .insert_resource(Began(Instant::now()))
    .init_resource::<Took>();
    let meshes: Vec<Handle<Mesh>> = (0..MESHES)
        .map(|_| {
            let cuboid = Mesh::from(Cuboid::from_length(6.0));
            app.world_mut().resource_mut::<Assets<Mesh>>().add(cuboid)
        })
        .collect();
    let mut dice = Dice(13);
    for n in 0..THINGS {
        let at = Transform::from_translation(dice.within(500.0));
        let mesh = Mesh3d(meshes[n % MESHES].clone());
        let mut thing = app.world_mut().spawn((Traced::Mesh, mesh, at));
        if n < moving {
            thing.insert(Moves);
        }
    }
    app.add_systems(Update, |mut moving: Query<&mut Transform, With<Moves>>| {
        for mut at in &mut moving {
            at.translation.x += 0.01;
        }
    });
    // One system at a time, so that nothing but the crate is between the two.
    app.edit_schedule(PostUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    app.add_systems(
        PostUpdate,
        (
            (|mut began: ResMut<Began>| began.0 = Instant::now())
                .after(TransformSystems::Propagate)
                .after(AssetEventSystems)
                .before(BvhSystems),
            (|began: Res<Began>, mut took: ResMut<Took>| took.0.push(began.0.elapsed()))
                .after(BvhSystems),
        ),
    );
    app
}

/// What the plugin takes of the main thread, with a build begun and swapped
/// in nearly every frame. Not criterion's, which would time whole frames.
fn a_frame(_: &mut Criterion) {
    for moving in MOVING {
        let mut app = app(moving);
        for _ in 0..1_000 {
            app.update();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.world().resource::<Scene>().tree().len(), THINGS);
        let mut took = std::mem::take(&mut app.world_mut().resource_mut::<Took>().0);
        let first = took[0];
        let took = &mut took[200..];
        took.sort();
        let at = |share: usize| took[(took.len() - 1) * share / 100];
        println!(
            "a frame with {moving} of {THINGS} moving: half under {:?}, 99% under {:?}, \
             the worst {:?}; the first, with all of it new, {first:?}",
            at(50),
            at(99),
            at(100),
        );
    }
}

criterion_group!(benches, one_mesh, one_scene, a_frame);
criterion_main!(benches);
