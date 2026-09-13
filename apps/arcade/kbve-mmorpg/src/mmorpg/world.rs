//! The height field every other system samples, plus the fixed scenery sitting on it.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::nav::NavBlocker;
use super::terrain::TerrainPlugin;
use mmorpg_world::height_at;

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(TerrainPlugin)
            .add_systems(Startup, (spawn_sky_light, spawn_landmarks));
    }
}

fn spawn_sky_light(mut commands: Commands) {
    commands.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(60.0, 120.0, 40.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn spawn_landmarks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // One size, quoted once: the mesh, the collider and the footprint the nav
    // grid blocks out all have to agree, and three separate literals is how
    // they stop agreeing.
    const PILLAR: Vec3 = Vec3::new(4.0, 18.0, 4.0);

    let pillar = meshes.add(Cuboid::new(PILLAR.x, PILLAR.y, PILLAR.z));
    let stone = materials.add(StandardMaterial {
        base_color: Color::srgb(0.58, 0.55, 0.52),
        perceptual_roughness: 0.85,
        ..default()
    });

    for index in 0..12 {
        let angle = index as f32 / 12.0 * std::f32::consts::TAU;
        let x = angle.cos() * 42.0;
        let z = angle.sin() * 42.0;
        commands.spawn((
            Mesh3d(pillar.clone()),
            MeshMaterial3d(stone.clone()),
            Transform::from_xyz(x, height_at(x, z) + 9.0, z),
            RigidBody::Static,
            Collider::cuboid(PILLAR.x, PILLAR.y, PILLAR.z),
            NavBlocker {
                half_extents: Vec2::new(PILLAR.x, PILLAR.z) * 0.5,
            },
        ));
    }
}
