use avian3d::prelude::{ShapeHitData, ShapeHits};
use bevy::prelude::*;
use bevy_player::{FallDamageEvent, Player, PlayerConfig, PlayerPhysics, detect_ground};

#[derive(Resource, Default)]
struct Damage(Vec<FallDamageEvent>);

fn land(distance: f32, velocity: f32) -> (Entity, Vec<FallDamageEvent>) {
    let mut app = App::new();
    app.insert_resource(PlayerConfig {
        fall_damage_threshold: 5.0,
        fall_damage_per_unit: 3.0,
        ..default()
    })
    .init_resource::<Damage>()
    .add_observer(|event: On<FallDamageEvent>, mut damage: ResMut<Damage>| {
        damage.0.push(event.event().clone());
    })
    .add_systems(Update, detect_ground);
    let player = app
        .world_mut()
        .spawn((
            Player,
            PlayerPhysics::default(),
            Transform::from_xyz(0.0, 12.0, 0.0),
            ShapeHits(vec![]),
        ))
        .id();

    app.update();
    let state = app.world().get::<PlayerPhysics>(player).unwrap();
    assert!(!state.on_ground);
    assert_eq!(state.fall_start_y, 12.0);

    app.world_mut()
        .get_mut::<PlayerPhysics>(player)
        .unwrap()
        .velocity_y = velocity;
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation
        .y -= distance;
    app.world_mut()
        .get_mut::<ShapeHits>(player)
        .unwrap()
        .0
        .push(ShapeHitData {
            entity: Entity::PLACEHOLDER,
            distance: 0.0,
            point1: Vec3::ZERO,
            point2: Vec3::ZERO,
            normal1: Vec3::Y,
            normal2: Vec3::NEG_Y,
        });
    app.update();
    let state = app.world().get::<PlayerPhysics>(player).unwrap();
    assert!(state.on_ground);
    assert_eq!(state.velocity_y, 0.0);

    // A second frame with the same contact must not charge for the fall again.
    app.world_mut()
        .get_mut::<PlayerPhysics>(player)
        .unwrap()
        .velocity_y = -1.0;
    app.update();
    (
        player,
        app.world_mut().remove_resource::<Damage>().unwrap().0,
    )
}

#[test]
fn landing_charges_only_the_excess_distance_once() {
    let (player, events) = land(8.0, -4.0);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].entity, player);
    assert_eq!(events[0].fall_distance, 8.0);
    assert_eq!(events[0].damage, 9.0);
}

#[test]
fn landing_at_the_threshold_or_while_ascending_is_harmless() {
    assert!(land(5.0, -4.0).1.is_empty());
    assert!(land(8.0, 1.0).1.is_empty());
}
