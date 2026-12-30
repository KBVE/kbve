use std::time::Duration;

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::RunSystemOnce;
use bevy::math::Isometry3d;
use bevy::prelude::*;
use bevy_bvh::{BvhPlugin, MeshTree, MeshTrees, Scene, SceneHit, SceneRays, Traced, Triangles};

const FIGURE: Traced = Traced::Capsule {
    a: Vec3::new(0.0, 0.3, 0.0),
    b: Vec3::new(0.0, 1.5, 0.0),
    radius: 0.3,
};

fn world() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        TransformPlugin,
        BvhPlugin,
    ))
    .init_asset::<Mesh>();
    app
}

fn settle(app: &mut App) {
    for _ in 0..5_000 {
        app.update();
        let world = app.world();
        if world.resource::<Scene>().settled() && world.resource::<MeshTrees>().waiting() == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the trees never settled");
}

/// Along -Z from 10 m off, a metre up.
fn look(app: &mut App, x: f32) -> Option<SceneHit> {
    let ray = Ray3d::new(Vec3::new(x, 1.0, 10.0), Dir3::NEG_Z);
    app.world_mut()
        .run_system_once(move |rays: SceneRays| rays.cast(ray, 100.0))
        .unwrap()
}

fn mesh(app: &mut App, mesh: Mesh) -> Handle<Mesh> {
    app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh)
}

fn wall() -> Mesh {
    Cuboid::new(4.0, 4.0, 0.5).into()
}

#[test]
fn a_wall_in_front_hides_a_figure_until_it_is_moved_or_gone() {
    let mut app = world();
    assert_eq!(look(&mut app, 0.0), None, "nothing before the first frame");
    let wall = mesh(&mut app, wall());
    let figure = app.world_mut().spawn((FIGURE, Transform::default())).id();
    let wall = app
        .world_mut()
        .spawn((
            Traced::Mesh,
            Mesh3d(wall),
            Transform::from_xyz(0.0, 0.0, 3.0),
        ))
        .id();
    settle(&mut app);
    let hit = look(&mut app, 0.0).unwrap();
    assert_eq!((hit.entity, hit.distance), (wall, 6.75));
    assert!(hit.triangle.is_some());

    let mut at = app.world_mut().get_mut::<Transform>(wall).unwrap();
    at.translation.x = 20.0;
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0).unwrap().entity, figure);
    assert_eq!(look(&mut app, 20.0).unwrap().entity, wall);

    app.world_mut().despawn(wall);
    settle(&mut app);
    assert_eq!(look(&mut app, 20.0), None);
    app.world_mut().entity_mut(figure).remove::<Traced>();
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0), None);
}

#[test]
fn rays_strike_where_things_are_through_a_rebase_with_a_build_under_way() {
    let mut app = world();
    let figure = app
        .world_mut()
        .spawn((FIGURE, Transform::from_xyz(4_000.0, 0.0, 0.0)))
        .id();
    settle(&mut app);
    let by = Isometry3d::new(
        Vec3::new(-4_000.0, 0.0, 0.0),
        Quat::from_rotation_y(std::f32::consts::PI),
    );
    let turned = Isometry3d::new(Vec3::new(1.0, 0.0, 2.0), Quat::IDENTITY);
    let mut now = Isometry3d::from_xyz(4_000.0, 0.0, 0.0);
    // Each comes between the start of one build and its swap.
    for n in 0..40 {
        let by = if n % 2 == 0 { turned } else { turned.inverse() };
        now = by * now;
        app.world_mut().resource_mut::<Scene>().carry(by);
        *app.world_mut().get_mut::<Transform>(figure).unwrap() = Transform::from_isometry(now);
        let x = now.translation.x;
        assert_eq!(look(&mut app, x).map(|hit| hit.entity), Some(figure));
        app.update();
        assert_eq!(look(&mut app, x).map(|hit| hit.entity), Some(figure));
    }
    now = by * now;
    app.world_mut().resource_mut::<Scene>().carry(by);
    *app.world_mut().get_mut::<Transform>(figure).unwrap() = Transform::from_isometry(now);
    for _ in 0..2 {
        let seen = look(&mut app, now.translation.x).unwrap();
        assert_eq!(seen.entity, figure);
        settle(&mut app);
    }
}

#[test]
fn a_thing_always_moving_is_still_followed() {
    let mut app = world();
    let figure = app.world_mut().spawn((FIGURE, Transform::default())).id();
    for step in 0..500 {
        let x = step as f32 * 0.1;
        app.world_mut()
            .get_mut::<Transform>(figure)
            .unwrap()
            .translation
            .x = x;
        app.update();
        std::thread::sleep(Duration::from_millis(1));
        if step > 100 && look(&mut app, x - 0.1).is_some() {
            return;
        }
    }
    panic!("every build was thrown away for the next");
}

#[test]
fn a_mesh_changed_is_traced_as_it_is_now_and_one_let_go_of_is_forgotten() {
    let mut app = world();
    let handle = mesh(&mut app, wall());
    let one = app
        .world_mut()
        .spawn((Traced::Mesh, Mesh3d(handle.clone()), Transform::default()))
        .id();
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0).unwrap().distance, 9.75);
    let thick = Mesh::from(Cuboid::new(4.0, 4.0, 2.0));
    *app.world_mut()
        .resource_mut::<Assets<Mesh>>()
        .get_mut(&handle)
        .unwrap() = thick;
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0).unwrap().distance, 9.0);

    app.world_mut().entity_mut(one).remove::<Mesh3d>();
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0), None);
    assert!(app.world().resource::<MeshTrees>().bytes() > 0);
    drop(handle);
    for _ in 0..3 {
        settle(&mut app);
    }
    assert_eq!(app.world().resource::<MeshTrees>().bytes(), 0);
}

#[test]
fn a_mesh_only_on_the_gpu_is_traced_by_the_tree_it_is_given() {
    let mut app = world();
    let tree = MeshTree::from(&Triangles::of(&wall()).unwrap());
    let mut gone = wall();
    gone.asset_usage = RenderAssetUsages::RENDER_WORLD;
    gone.take_gpu_data().unwrap();
    let handle = mesh(&mut app, gone);
    app.world_mut()
        .spawn((Traced::Mesh, Mesh3d(handle.clone()), Transform::default()));
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0), None);
    app.world_mut()
        .resource_mut::<MeshTrees>()
        .insert(handle.id(), tree);
    settle(&mut app);
    assert_eq!(look(&mut app, 0.0).unwrap().distance, 9.75);
}
