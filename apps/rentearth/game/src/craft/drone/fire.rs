//! The drone's laser: bursts, bolts, beams, the target's sign, and fading out.

use crate::actors::camera::Eye;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::Struck;
use bevy::light::NotShadowCaster;

use super::*;

/// The bursts: in range and aimed, a shot every step, then a pause.
pub(super) fn fire(
    time: Res<Time>,
    mut commands: Commands,
    beam: Option<Res<BeamAssets>>,
    mut drones: Query<(Entity, &mut Drone)>,
    at: Query<&GlobalTransform>,
    mut foes: Query<(&mut Vitals, &mut Struck), Marks>,
) {
    let Some(beam) = beam else {
        return;
    };
    let dt = time.delta_secs();
    for (entity, mut drone) in &mut drones {
        let aimed = drone.target;
        let Some((muzzle, target)) =
            drone
                .rig
                .as_ref()
                .zip(drone.target)
                .and_then(|(rig, target)| {
                    Some((
                        at.get(rig.muzzle).ok()?.translation(),
                        at.get(target).ok()?.translation() + Vec3::Y * CHEST,
                    ))
                })
        else {
            drone.burst.left = 0;
            continue;
        };
        let in_range = drone.armed >= READY && muzzle.distance(target) <= FIRE;
        let seed = entity.index_u32();
        let burst = &mut drone.burst;
        burst.wait -= dt;
        if !in_range {
            burst.left = 0;
            burst.wait = burst.wait.max(0.0);
            continue;
        }
        if burst.wait > 0.0 {
            continue;
        }
        if burst.left == 0 {
            burst.count += 1;
            let roll = mix(seed, burst.count);
            burst.left = STEPS.0 + (roll * (STEPS.1 - STEPS.0 + 1) as f32) as u32;
        }
        burst.left -= 1;
        burst.wait = match burst.left {
            0 => PAUSE.0 + mix(seed ^ 0x9e37, burst.count) * (PAUSE.1 - PAUSE.0),
            _ => STEP,
        };
        if let Some((mut vitals, mut struck)) = aimed.and_then(|foe| foes.get_mut(foe).ok()) {
            vitals.health.spend(LASER);
            struck.from = muzzle;
        }
        bolt(&mut commands, &beam, muzzle, target, 1.0);
    }
}

/// A laser bolt laid from `muzzle` to `target`: the beam, a spark at each end
/// and a flash at the muzzle, all gone in a blink; `wide` times the drone's.
pub(crate) fn bolt(
    commands: &mut Commands,
    beam: &BeamAssets,
    muzzle: Vec3,
    target: Vec3,
    wide: f32,
) {
    let (mesh, ball) = (beam.mesh.clone(), beam.ball.clone());
    let (bolt, spark) = (beam.bolt.clone(), beam.spark.clone());
    commands.queue(move |world: &mut World| {
        let shot = stretched(muzzle, target, BOLT_WIDE * wide);
        let thins = Thins {
            life: BOLT,
            full: shot.scale,
            spent: shot.scale * Vec3::Y,
        };
        let drawn = (Mesh3d(mesh), MeshMaterial3d(bolt), NotShadowCaster);
        lay(world, Pooled::Beam, (drawn, shot, Fading(BOLT), thins));
        for (at, size) in [(muzzle, SPARKS.0 * wide), (target, SPARKS.1 * wide)] {
            let thins = Thins {
                life: BOLT,
                full: Vec3::splat(size),
                spent: Vec3::ZERO,
            };
            let drawn = (Mesh3d(ball.clone()), MeshMaterial3d(spark.clone()));
            let at = Transform::from_translation(at).with_scale(Vec3::splat(size));
            lay(
                world,
                Pooled::Spark,
                (drawn, NotShadowCaster, at, Fading(BOLT), thins),
            );
        }
        let light = PointLight {
            color: Color::LinearRgba(SKILL),
            intensity: FLASH * wide,
            range: 4.0,
            shadow_maps_enabled: false,
            ..default()
        };
        let at = Transform::from_translation(muzzle);
        lay(world, Pooled::Light, (light, at, Fading(BOLT)));
    });
}

/// The parts of shots that have faded, kept hidden to be laid again: a
/// firing drone otherwise spawned and despawned some fifty a second.
#[derive(Resource, Default)]
pub(crate) struct Spent(pub(super) [Vec<Entity>; 3]);

/// Which of [`Spent`]'s a shot's part goes back to.
#[derive(Component, Clone, Copy)]
pub(super) enum Pooled {
    Beam,
    Spark,
    Light,
}

/// `bundle` laid on a spent part of its kind, or on a new one.
fn lay(world: &mut World, kind: Pooled, bundle: impl Bundle) {
    let spare =
        (world.get_resource_mut::<Spent>()).and_then(|mut spent| spent.0[kind as usize].pop());
    match spare.and_then(|spare| world.get_entity_mut(spare).ok()) {
        Some(mut part) => {
            part.insert((bundle, Visibility::Inherited));
        }
        None => {
            world.spawn((bundle, kind, Visibility::Inherited));
        }
    }
}

/// A one-metre cylinder along +Y laid from `from` to `to`, `radius` thick.
pub(super) fn stretched(from: Vec3, to: Vec3, radius: f32) -> Transform {
    let way = to - from;
    let length = way.length().max(1e-3);
    Transform {
        translation: from + way * 0.5,
        rotation: Quat::from_rotation_arc(Vec3::Y, way / length),
        scale: Vec3::new(radius, length, radius),
    }
}

/// Where the targeting laser runs, while the arm is out.
pub(super) fn sighted(drone: &Drone, at: &Query<&GlobalTransform>) -> Option<(Vec3, Vec3)> {
    let (rig, target) = drone.rig.as_ref().zip(drone.target)?;
    (drone.armed > 0.2).then_some(())?;
    Some((
        at.get(rig.laser).ok()?.translation(),
        at.get(target).ok()?.translation() + Vec3::Y * CHEST,
    ))
}

/// The targeting laser, held on the target while the arm is out.
pub(super) fn beams(
    mut commands: Commands,
    beam: Option<Res<BeamAssets>>,
    mut drones: Query<(Entity, &mut Drone)>,
    at: Query<&GlobalTransform>,
    mut traces: Query<(Entity, &Trace, &mut Transform, &mut Visibility)>,
) {
    let Some(beam) = beam else {
        return;
    };
    for (entity, trace, mut transform, mut seen) in &mut traces {
        let Ok((_, drone)) = drones.get(trace.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        match sighted(drone, &at) {
            Some((from, to)) => {
                *transform = stretched(from, to, POINTER_WIDE);
                seen.set_if_neq(Visibility::Inherited);
            }
            None => {
                seen.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for (entity, mut drone) in &mut drones {
        if drone.trace.is_some() {
            continue;
        }
        if let Some((from, to)) = sighted(&drone, &at) {
            let trace = commands.spawn((
                Trace(entity),
                Mesh3d(beam.mesh.clone()),
                MeshMaterial3d(beam.trace.clone()),
                stretched(from, to, POINTER_WIDE),
                Visibility::Inherited,
                NotShadowCaster,
            ));
            drone.trace = Some(trace.id());
        }
    }
}

/// What has brought it down, over each drone that is, on the eye.
pub(super) fn signal(
    mut commands: Commands,
    eye: Query<(Entity, &Camera, &GlobalTransform), With<Eye>>,
    mut drones: Query<(Entity, &mut Drone, &GlobalTransform)>,
    mut signs: Query<(Entity, &Sign, &mut Node, &mut Visibility), Without<Drone>>,
) {
    for (entity, sign, mut node, mut seen) in &mut signs {
        let over = drones
            .get(sign.0)
            .ok()
            .filter(|(_, drone, _)| (drone.lost || drone.down) && drone.down == sign.1)
            .map(|(_, _, at)| at.translation() + Vec3::Y * 0.5);
        let Some(over) = over else {
            commands.entity(entity).despawn();
            if let Ok((_, mut drone, _)) = drones.get_mut(sign.0) {
                drone.sign = None;
            }
            continue;
        };
        let spot = eye.single().ok().and_then(|(_, camera, from)| {
            let size = camera.logical_viewport_size()?;
            let off = over - from.translation();
            (off.dot(*from.forward()) > 0.0 && off.length() <= LOST_SEEN).then_some(())?;
            camera
                .world_to_viewport(from, over)
                .ok()
                .filter(|p| p.x >= 0.0 && p.y >= 0.0 && p.x <= size.x && p.y <= size.y)
        });
        match spot {
            Some(p) => {
                crate::ui::moved(&mut node, p.x - LOST_WIDE / 2.0, p.y - 28.0, None);
                seen.set_if_neq(Visibility::Inherited);
            }
            None => {
                seen.set_if_neq(Visibility::Hidden);
            }
        }
    }
    let Ok((eye, ..)) = eye.single() else {
        return;
    };
    for (entity, mut drone, _) in &mut drones {
        if !(drone.lost || drone.down) || drone.sign.is_some() {
            continue;
        }
        let sign = commands.spawn((
            Sign(entity, drone.down),
            UiTargetCamera(eye),
            GlobalZIndex(80),
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(LOST_WIDE),
                justify_content: JustifyContent::Center,
                ..default()
            },
            children![(
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(crate::ui::PLATE),
                children![(
                    Text::new(if drone.down { DOWN_LINE } else { LOST_LINE }),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(LOST_INK),
                )],
            )],
        ));
        drone.sign = Some(sign.id());
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn fade(
    time: Res<Time>,
    mut commands: Commands,
    mut spent: Option<ResMut<Spent>>,
    mut fading: Query<(
        Entity,
        &mut Fading,
        Option<&Thins>,
        Option<&mut Transform>,
        Option<(&Pooled, &mut Visibility)>,
    )>,
) {
    for (entity, mut left, thins, at, pooled) in &mut fading {
        if left.0 == f32::NEG_INFINITY {
            continue;
        }
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            match (pooled, spent.as_mut()) {
                (Some((kind, mut seen)), Some(spent)) => {
                    *seen = Visibility::Hidden;
                    spent.0[*kind as usize].push(entity);
                    left.0 = f32::NEG_INFINITY;
                }
                _ => commands.entity(entity).despawn(),
            }
        } else if let (Some(thins), Some(mut at)) = (thins, at) {
            at.scale = thins.spent.lerp(thins.full, left.0 / thins.life);
        }
    }
}

/// A number in [0, 1) from a seed and a step, the same each run.
pub(super) fn mix(seed: u32, step: u32) -> f32 {
    let mut z = seed.wrapping_mul(0x27d4_eb2d) ^ step.wrapping_mul(0x1656_67b1);
    z ^= z >> 15;
    z = z.wrapping_mul(0x85eb_ca6b);
    (z ^ (z >> 13)) as f32 / (u32::MAX as f32 + 1.0)
}
