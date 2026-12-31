//! What a blow throws up: chips of the rock and of the ore, sparks off the
//! pick, and dust.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::Looks;
use super::rock::Dice;
use super::work::Blow;
use crate::actors::camera::Eye;

/// Metres from the eye past which a blow throws up nothing.
const SEEN: f32 = 70.0;
/// How many steps the dust thins away in.
const THINS: usize = 5;
const CHIPS: usize = 9;
const SPARKS: usize = 7;
const PUFFS: usize = 3;

#[derive(Resource)]
pub struct Flecks {
    chip: Handle<Mesh>,
    spark: (Handle<Mesh>, Handle<StandardMaterial>),
    puff: Handle<Mesh>,
    dust: [Handle<StandardMaterial>; THINS],
}

/// On a bit in the air: how it goes, and how long it has and had.
#[derive(Component)]
pub struct Fleck {
    way: Vec3,
    falls: f32,
    floor: f32,
    left: f32,
    life: f32,
    size: f32,
    what: What,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Chip,
    Spark,
    Puff,
}

pub fn ready(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cloud = images.add(cloud());
    commands.insert_resource(Flecks {
        chip: meshes.add(Cuboid::new(1.0, 0.6, 0.8)),
        spark: (
            meshes.add(Cuboid::new(0.012, 0.012, 0.11)),
            materials.add(StandardMaterial {
                base_color: Color::BLACK,
                emissive: LinearRgba::rgb(9.0, 4.2, 1.1),
                ..default()
            }),
        ),
        puff: meshes.add(Rectangle::new(1.0, 1.0)),
        dust: std::array::from_fn(|n| {
            let thick = 0.5 * (1.0 - n as f32 / THINS as f32).powf(1.3);
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.72, 0.56, 0.42, thick),
                base_color_texture: Some(cloud.clone()),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        }),
    });
}

/// A soft round patch, ragged at its edge.
fn cloud() -> Image {
    const SIDE: usize = 64;
    let mut dice = Dice(31);
    let lumps: [(Vec2, f32); 9] = std::array::from_fn(|_| {
        let at = Vec2::new(dice.within(-0.4, 0.4), dice.within(-0.4, 0.4));
        (at, dice.within(0.22, 0.45))
    });
    let mut data = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let at = (Vec2::new(x as f32, y as f32) + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let thin = (1.0 - at.length()).clamp(0.0, 1.0);
            let lumpy: f32 = lumps
                .iter()
                .map(|(middle, wide)| (1.0 - at.distance(*middle) / wide).max(0.0))
                .sum();
            let alpha = (thin * lumpy).clamp(0.0, 1.0) * 255.0;
            data.extend([255, 255, 255, alpha as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn burst(
    mut commands: Commands,
    mut blows: MessageReader<Blow>,
    flecks: Option<Res<Flecks>>,
    looks: Option<Res<Looks>>,
    globe: Res<crate::world::planet::Globe>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut dice: Local<u64>,
) {
    let (Some(flecks), Some(looks), Ok(eye)) = (flecks, looks, eye.single()) else {
        blows.clear();
        return;
    };
    for blow in blows.read() {
        if eye.translation().distance(blow.at) > SEEN {
            continue;
        }
        *dice += 1;
        let mut dice = Dice(*dice * 6_151);
        let (stone, ore) = looks.of(globe.body, blow.kind);
        let chips = CHIPS + usize::from(blow.paid) * CHIPS;
        for n in 0..chips + SPARKS + PUFFS {
            let what = match n {
                n if n < chips => What::Chip,
                n if n < chips + SPARKS => What::Spark,
                _ => What::Puff,
            };
            let spread = dice.way();
            let (speed, falls, life, size) = match what {
                What::Chip => (
                    dice.within(1.2, 3.4),
                    9.8,
                    dice.within(0.7, 1.3),
                    dice.within(0.018, 0.055),
                ),
                What::Spark => (dice.within(2.5, 6.0), 6.0, dice.within(0.15, 0.4), 1.0),
                What::Puff => (
                    dice.within(0.25, 0.6),
                    -0.12,
                    dice.within(0.8, 1.4),
                    dice.within(0.3, 0.45),
                ),
            };
            let way = (blow.out * 0.8 + spread * 0.75 + Vec3::Y * 0.45).normalize() * speed;
            let fleck = Fleck {
                way,
                falls,
                floor: blow.at.y - super::rock::STRUCK - 0.05,
                left: life,
                life,
                size,
                what,
            };
            let (mesh, material) = match what {
                What::Chip if n % 3 == 0 || blow.paid => (&flecks.chip, ore),
                What::Chip => (&flecks.chip, stone),
                What::Spark => (&flecks.spark.0, &flecks.spark.1),
                What::Puff => (&flecks.puff, &flecks.dust[0]),
            };
            let turn = match what {
                What::Spark => Quat::from_rotation_arc(Vec3::Z, way.normalize()),
                What::Chip => Quat::from_axis_angle(dice.way(), dice.within(0.0, 6.0)),
                What::Puff => eye.rotation(),
            };
            let mut bit = commands.spawn((
                fleck,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform {
                    translation: blow.at + spread * 0.06,
                    rotation: turn,
                    scale: Vec3::splat(size),
                },
                NoFrustumCulling,
                NotShadowCaster,
            ));
            if what == What::Puff {
                bit.insert(NotShadowReceiver);
            }
        }
    }
}

pub fn drift(
    mut commands: Commands,
    time: Res<Time>,
    flecks: Option<Res<Flecks>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut bits: Query<(
        Entity,
        &mut Fleck,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let (Some(flecks), Ok(eye)) = (flecks, eye.single()) else {
        return;
    };
    let dt = time.delta_secs();
    for (entity, mut fleck, mut at, mut material) in &mut bits {
        fleck.left -= dt;
        if fleck.left <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        fleck.way.y -= fleck.falls * dt;
        at.translation += fleck.way * dt;
        let gone = 1.0 - fleck.left / fleck.life;
        match fleck.what {
            What::Chip if at.translation.y < fleck.floor => {
                at.translation.y = fleck.floor;
                fleck.way = Vec3::new(fleck.way.x * 0.4, -fleck.way.y * 0.25, fleck.way.z * 0.4);
            }
            What::Chip => {
                let spin = fleck.way.cross(Vec3::Y) * dt * 4.0;
                at.rotation = Quat::from_scaled_axis(spin) * at.rotation;
                let shrunk = (fleck.left / fleck.life * 4.0).min(1.0);
                at.scale = Vec3::splat(fleck.size * shrunk);
            }
            What::Spark => {
                at.rotation = Quat::from_rotation_arc(Vec3::Z, fleck.way.normalize_or(Vec3::Z));
                at.scale = Vec3::splat(1.0 - gone);
            }
            What::Puff => {
                fleck.way *= 1.0 - (1.6 * dt).min(1.0);
                at.rotation = eye.rotation();
                at.scale = Vec3::splat(fleck.size * (1.0 + gone * 2.4));
                let thin = &flecks.dust[((gone * THINS as f32) as usize).min(THINS - 1)];
                if material.0 != *thin {
                    material.0 = thin.clone();
                }
            }
        }
    }
}
