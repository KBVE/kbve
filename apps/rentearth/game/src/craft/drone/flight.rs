//! Where the drone flies, what it goes for, how it leans and turns, and its aim.

use crate::actors::figure::Selected;
use crate::actors::people::Player;
use crate::actors::vitals::Vitals;
use crate::places::solid::Layer;
use crate::world::terrain::{height, waterline};
use avian3d::prelude::{Collider, ShapeCastConfig, ShapeHitData, SpatialQuery, SpatialQueryFilter};

use super::*;

/// Where it flies, what it keeps under its gun and which way it faces.
#[allow(clippy::too_many_arguments)]
pub(super) fn follow(
    time: Res<Time>,
    solids: Option<SpatialQuery>,
    player: Query<Entity, With<Player>>,
    owners: Query<Owner, Without<Drone>>,
    selected: Query<(Entity, &GlobalTransform), Picked>,
    sighting: Option<Res<crate::actors::people::Sighting>>,
    foes: Query<(Entity, &GlobalTransform), Marks>,
    places: Query<&GlobalTransform>,
    mut drones: Query<(
        Entity,
        &mut Drone,
        &mut Transform,
        &mut Visibility,
        Option<&Vitals>,
    )>,
    doors: Query<(&crate::places::station::inside::Sliding, &ChildOf)>,
    mut assaults: MessageReader<crate::combat::hostile::Assault>,
) {
    let dt = time.delta_secs();
    let assaults: Vec<_> = assaults.read().copied().collect();
    static SHOT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let shot = *SHOT.get_or_init(|| crate::base::dev::set("RENTEARTH_DRONE_TARGET"));
    let armed = shot || sighting.is_some_and(|sighting| sighting.armed);
    for (entity, mut drone, mut at, mut seen, vitals) in &mut drones {
        let owned_by = drone.ally.or_else(|| player.single().ok());
        let struck = assaults
            .iter()
            .rfind(|assault| assault.on == entity || Some(assault.on) == owned_by);
        drone.grudge = match struck {
            Some(assault) => Some((assault.by, GRUDGE)),
            None => (drone.grudge)
                .filter(|(_, left)| *left > dt)
                .map(|(by, left)| (by, left - dt)),
        };
        let Some((owner, figure, aboard, fight)) =
            owned_by.and_then(|owner| owners.get(owner).ok())
        else {
            if drone.linked {
                if drone.stowed {
                    drone.stowed = false;
                    *seen = Visibility::Inherited;
                }
                drone.lost = true;
                come_down(&mut drone, &mut at, solids.as_ref(), dt);
            }
            continue;
        };
        drone.linked = true;
        drone.lost = false;
        let facing = Quat::from_rotation_y(figure.yaw);
        let shoulder = owner.translation + facing * SHOULDER;
        if aboard || (drone.recalled && drone.deployed <= 0.0) {
            // Stowed: it comes back out at the shoulder.
            drone.down = false;
            drone.landed = false;
            seen.set_if_neq(Visibility::Hidden);
            drone.stowed = true;
            drone.target = None;
            drone.velocity = Vec3::ZERO;
            if at.translation != shoulder {
                at.translation = shoulder;
            }
            continue;
        }
        if drone.stowed {
            drone.stowed = false;
            *seen = Visibility::Inherited;
        }
        // Down, it stays down until it is sound enough to fly again.
        drone.down = vitals.is_some_and(|vitals| {
            vitals.health.now <= 0.0 || (drone.down && vitals.health.share() < FLIES)
        });
        if drone.down && !drone.recalled {
            come_down(&mut drone, &mut at, solids.as_ref(), dt);
            continue;
        }
        drone.landed = false;
        // It is the player's, wherever the player is put: left to fly there
        // at its own pace it was minutes behind a start in the city, and
        // hours behind a fall from it.
        if at.translation.distance(shoulder) > LOST {
            at.translation = shoulder;
            drone.velocity = Vec3::ZERO;
        }
        // The player's has what the player picked; an ally's, what she
        // is fighting.
        let near =
            |target: &GlobalTransform| target.translation().distance(owner.translation) <= SENSE;
        let grudge = drone.grudge.and_then(|(by, _)| foes.get(by).ok());
        drone.target = match drone.ally {
            _ if drone.recalled || drone.fallen_back => None,
            Some(_) => fight
                .and_then(|fight| fight.target)
                .filter(|target| places.get(*target).is_ok_and(near)),
            None => selected
                .iter()
                .filter(|_| armed)
                .find(|(_, target)| near(target))
                .or_else(|| grudge.filter(|(_, foe)| near(foe)))
                .or_else(|| {
                    let off = |t: &GlobalTransform| t.translation().distance(owner.translation);
                    foes.iter()
                        .filter(|(_, foe)| off(foe) <= GUARD)
                        .min_by(|a, b| off(a.1).total_cmp(&off(b.1)))
                })
                .map(|(entity, _)| entity),
        };
        let target = drone
            .target
            .and_then(|e| places.get(e).ok())
            .map(|t| t.translation() + Vec3::Y * CHEST);
        let mut goal = match target {
            Some(target) => closing(owner.translation, shoulder, target),
            None => shoulder,
        };
        goal.y += BOB * (time.elapsed_secs() * BOB_RATE).sin();
        let mut pace = 1.0;
        drone.dart = drone.dart.and_then(|(way, left)| {
            goal += way * DART;
            pace = DART_PACE;
            (left > dt).then_some((way, left - dt))
        });
        goal.y = goal.y.max(height(goal.x, goal.z).max(waterline()) + CLEAR);
        if let Some(solids) = solids.as_ref() {
            goal = kept_in(solids, owner.translation + Vec3::Y * CHEST, goal);
            // Walled off from it, it goes round by a door between.
            let walled = Dir3::new(goal - at.translation).is_ok_and(|way| {
                swept(solids, at.translation, way, at.translation.distance(goal)).is_some()
            });
            let door = doors
                .iter()
                .filter_map(|(leaf, of)| Some(leaf.doorway(places.get(of.parent()).ok()?)))
                .filter(|(sill, _)| sill.distance(at.translation) < ROUTES)
                .min_by(|a, b| {
                    a.0.distance(at.translation)
                        .total_cmp(&b.0.distance(at.translation))
                });
            if walled && let Some((sill, way)) = door {
                goal = through_door(at.translation, goal, sill, way);
            }
        }

        // Critically damped: it arrives without swinging past.
        let brisk = FOLLOW * pace;
        let pull = (goal - at.translation) * brisk * brisk - drone.velocity * 2.0 * brisk;
        drone.velocity = (drone.velocity + pull * dt).clamp_length_max(TOP * pace);
        at.translation = match solids.as_ref() {
            Some(solids) => flown(solids, at.translation, &mut drone.velocity, dt),
            None => at.translation + drone.velocity * dt,
        };

        let wanted = match target {
            Some(target) => yaw_toward(at.translation, target).unwrap_or(drone.yaw),
            None if drone.velocity.xz().length() > 1.5 => {
                yaw_toward(at.translation, at.translation + drone.velocity).unwrap_or(drone.yaw)
            }
            None => figure.yaw,
        };
        drone.yaw = turned(drone.yaw, wanted, TURN * dt);
        at.rotation = Quat::from_rotation_y(drone.yaw);
    }
}

/// Metres off a door a drone walled off from its owner looks to go through
/// it; how far before and past the doorway it goes, how near its middle it
/// must come to go through, and how high over the sill.
const ROUTES: f32 = 30.0;
const BEFORE: f32 = 1.5;
const PAST: f32 = 2.0;
const LINED_UP: f32 = 0.35;
const OVER_SILL: f32 = 1.3;

/// Where a drone at `at` makes for to reach `goal` by a doorway whose sill's
/// middle is `sill`, gone through along `way`: before it on the drone's
/// side, and once lined up with it, through and past; `goal` itself if the
/// two are on one side of it.
pub(super) fn through_door(at: Vec3, goal: Vec3, sill: Vec3, way: Vec3) -> Vec3 {
    let (mine, theirs) = ((at - sill).dot(way), (goal - sill).dot(way));
    if mine.signum() == theirs.signum() {
        return goal;
    }
    let aside = ((at - sill) - way * mine).with_y(0.0).length();
    let middle = sill + Vec3::Y * OVER_SILL;
    match aside < LINED_UP && mine.abs() < BEFORE + 0.5 {
        true => middle + way * theirs.signum() * PAST,
        false => middle + way * mine.signum() * BEFORE,
    }
}

/// A sweep of the drone's body from `from` along `way` up to `reach`, past
/// whatever it starts in.
fn swept(solids: &SpatialQuery, from: Vec3, way: Dir3, reach: f32) -> Option<ShapeHitData> {
    let config = ShapeCastConfig {
        ignore_origin_penetration: true,
        ..ShapeCastConfig::from_max_distance(reach)
    };
    solids.cast_shape(
        &Collider::sphere(BODY),
        from,
        Quat::IDENTITY,
        way,
        &config,
        &SpatialQueryFilter::from_mask(Layer::Prop),
    )
}

/// `goal`, or short of whatever stands between it and `from`: at the
/// shoulder of an owner indoors, it was in the wall or the ceiling.
pub(super) fn kept_in(solids: &SpatialQuery, from: Vec3, goal: Vec3) -> Vec3 {
    let Ok(way) = Dir3::new(goal - from) else {
        return goal;
    };
    match swept(solids, from, way, from.distance(goal)) {
        Some(hit) => from + way * (hit.distance - SKIRTS).max(0.0),
        None => goal,
    }
}

/// Where it gets to going `velocity` for `dt`: up to what is in the way, and
/// along it, what it was going into it taken off.
pub(super) fn flown(solids: &SpatialQuery, at: Vec3, velocity: &mut Vec3, dt: f32) -> Vec3 {
    let step = *velocity * dt;
    let Ok(way) = Dir3::new(step) else {
        return at;
    };
    let Some(hit) = swept(solids, at, way, step.length()) else {
        return at + step;
    };
    let normal = match hit.normal1.dot(step) > 0.0 {
        true => -hit.normal1,
        false => hit.normal1,
    };
    *velocity -= normal * velocity.dot(normal).min(0.0);
    at + way * (hit.distance - SKIRTS).max(0.0)
}

/// Its signal lost or its health gone, it sinks where it is onto what is under it and stays.
pub(super) fn come_down(
    drone: &mut Drone,
    at: &mut Mut<Transform>,
    solids: Option<&SpatialQuery>,
    dt: f32,
) {
    drone.target = None;
    drone.velocity = drone.velocity.with_y(0.0) * (-FOLLOW * dt).exp();
    // Come to rest, it is left alone: a touched root is carried again.
    if drone.velocity.length_squared() < 1e-6 {
        drone.velocity = Vec3::ZERO;
    } else {
        at.translation += drone.velocity * dt;
    }
    if drone.landed {
        return;
    }
    let step = SINK * dt;
    let ground = height(at.translation.x, at.translation.z).max(waterline());
    let under = solids
        .and_then(|solids| {
            solids.cast_ray(
                at.translation,
                Dir3::NEG_Y,
                step + RESTS,
                true,
                &SpatialQueryFilter::from_mask(Layer::Prop),
            )
        })
        .map_or(ground, |hit| at.translation.y - hit.distance)
        .max(ground);
    at.translation.y = (at.translation.y - step).max(under + RESTS);
    drone.landed = at.translation.y <= under + RESTS;
}

/// `RENTEARTH_DRONE_TARGET`: the wanderer nearest the player selected, once.
pub(super) fn pick_for_shot(
    time: Res<Time>,
    mut commands: Commands,
    mut done: Local<bool>,
    player: Query<&Transform, With<Player>>,
    figures: Query<(Entity, &Transform), Others>,
) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    if !crate::base::dev::set("RENTEARTH_DRONE_TARGET") {
        return;
    }
    let Ok(owner) = player.single() else {
        return;
    };
    let nearest = figures.iter().min_by(|a, b| {
        a.1.translation
            .distance(owner.translation)
            .total_cmp(&b.1.translation.distance(owner.translation))
    });
    if let Some((entity, at)) = nearest {
        info!(
            "drone: target picked {:.1} m off",
            at.translation.distance(owner.translation)
        );
        commands.entity(entity).insert(Selected);
    }
}

/// Where it hovers to close on a target: toward it from the player until it
/// is within firing range, no further than its leash, at shoulder height.
pub(super) fn closing(owner: Vec3, shoulder: Vec3, target: Vec3) -> Vec3 {
    let toward = (target - owner).with_y(0.0);
    let distance = toward.length();
    let out = (distance - FIRE * 0.75).clamp(0.0, LEASH);
    if out <= 0.0 || distance < 1e-3 {
        return shoulder;
    }
    let along = owner + toward / distance * out;
    Vec3::new(along.x, shoulder.y, along.z)
}

/// The yaw that faces from `from` to `to` on the ground, as a figure's.
pub(super) fn yaw_toward(from: Vec3, to: Vec3) -> Option<f32> {
    let heading = (to - from).xz();
    (heading.length() > 1e-3).then(|| crate::actors::figure::yaw_of(heading))
}

/// `from` turned toward `to` by at most `step`, the short way round.
pub(super) fn turned(from: f32, to: f32, step: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let gap = (to - from + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI;
    from + gap.clamp(-step, step)
}

/// The weights of the idle and the eight leans for a velocity in the drone's
/// own frame (x right, z back): the two leans either side of its way, shared
/// by how near each is, and the idle the rest.
pub(super) fn leans(local: Vec3) -> (f32, [f32; 8]) {
    let flat = Vec2::new(local.x, -local.z);
    let pace = (flat.length() / LEANED).clamp(0.0, 1.0);
    let mut weights = [0.0; 8];
    if pace <= 0.0 {
        return (1.0, weights);
    }
    // Clockwise from forward, in eighths of a turn.
    let eighths = (flat.x.atan2(flat.y) / std::f32::consts::FRAC_PI_4).rem_euclid(8.0);
    let below = eighths.floor() as usize % 8;
    let share = eighths.fract();
    weights[below] = pace * (1.0 - share);
    weights[(below + 1) % 8] += pace * share;
    (1.0 - pace, weights)
}

pub(super) fn animate(
    time: Res<Time>,
    mut commands: Commands,
    clips: Option<Res<Clips>>,
    mut drones: Query<(&mut Drone, &Transform)>,
    mut players: Query<&mut AnimationPlayer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(clips) = clips else {
        return;
    };
    let dt = time.delta_secs();
    for (mut drone, at) in &mut drones {
        let Some(player_entity) = drone.rig.as_ref().map(|rig| rig.player) else {
            continue;
        };
        let Ok(mut player) = players.get_mut(player_entity) else {
            continue;
        };
        if !drone.started {
            commands
                .entity(player_entity)
                .insert(AnimationGraphHandle(clips.graph.clone()));
            for node in std::iter::once(clips.idle).chain(clips.leans) {
                player.play(node).repeat().set_weight(0.0);
            }
            // Unfolded and folded by hand, held where they are.
            for (node, _) in [clips.deploy, clips.arm] {
                player.play(node).pause().set_weight(1.0);
            }
            drone.started = true;
        }
        let folded = drone.stowed || drone.landed || drone.recalled;
        drone.deployed = approach(
            drone.deployed,
            f32::from(u8::from(!folded)),
            dt / clips.deploy.1,
        );
        let arming = drone.target.is_some() && drone.deployed >= 1.0;
        drone.armed = approach(drone.armed, f32::from(u8::from(arming)), dt / clips.arm.1);

        let local = at.rotation.inverse() * drone.velocity;
        let (idle, leaned) = leans(local);
        if let Some(active) = player.animation_mut(clips.idle) {
            active.set_weight(idle);
        }
        for (node, weight) in clips.leans.iter().zip(leaned) {
            if let Some(active) = player.animation_mut(*node) {
                active.set_weight(weight);
            }
        }
        for ((node, length), through) in [(clips.deploy, drone.deployed), (clips.arm, drone.armed)]
        {
            if let Some(active) = player.animation_mut(node) {
                active.seek_to(through * length);
            }
        }

        let led = drone.rig.as_ref().and_then(|rig| rig.led.clone());
        // Only when it changes: a touched material has every mesh re-checked.
        let lit = if drone.lost || drone.down {
            LinearRgba::BLACK
        } else {
            SKILL * (0.5 + drone.armed * 7.5)
        };
        let stale = led
            .as_ref()
            .and_then(|h| materials.get(h))
            .is_some_and(|led| led.emissive != lit);
        if stale && let Some(mut led) = led.as_ref().and_then(|h| materials.get_mut(h)) {
            led.emissive = lit;
        }
    }
}

pub(super) fn approach(now: f32, wanted: f32, step: f32) -> f32 {
    if now < wanted {
        (now + step).min(wanted)
    } else {
        (now - step).max(wanted)
    }
}

/// The arm turned onto the target, after the animation has posed the rest:
/// the muzzle's way last frame is swung onto the target, and the arm's root
/// takes that turn. Settled each frame, it converges as the arm comes round.
pub(super) fn aim(
    time: Res<Time>,
    drones: Query<&Drone>,
    targets: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
) {
    let settle = 1.0 - (-AIM_RATE * time.delta_secs()).exp();
    for drone in &drones {
        let Some(rig) = drone.rig.as_ref() else {
            continue;
        };
        let rest = rig.arm_rest;
        let wanted = drone
            .target
            .filter(|_| drone.armed >= READY)
            .and_then(|target| {
                let target = targets.get(target).ok()?.translation() + Vec3::Y * CHEST;
                let muzzle = targets.get(rig.muzzle).ok()?;
                let arm = targets.get(rig.arm).ok()?;
                let parent = targets.get(parents.get(rig.arm).ok()?.parent()).ok()?;
                let (_, muzzle_turn, muzzle_at) = muzzle.to_scale_rotation_translation();
                let way = (muzzle_turn * Vec3::NEG_Z).normalize_or_zero();
                let to = (target - muzzle_at).normalize_or_zero();
                if way == Vec3::ZERO || to == Vec3::ZERO {
                    return None;
                }
                let swing = Quat::from_rotation_arc(way, to);
                let (_, arm_turn, _) = arm.to_scale_rotation_translation();
                let (_, parent_turn, _) = parent.to_scale_rotation_translation();
                Some((parent_turn.inverse() * swing * arm_turn).normalize())
            })
            .unwrap_or(rest);
        if let Ok(mut arm) = transforms.get_mut(rig.arm) {
            arm.rotation = arm.rotation.slerp(wanted, settle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walled off from its owner inside, a drone goes before the door, then
    /// through it once lined up, and straight on once on the owner's side.
    #[test]
    fn a_drone_walled_off_goes_round_by_the_door() {
        let (sill, way) = (Vec3::new(10.0, 0.0, 0.0), Vec3::Z);
        let inside = Vec3::new(14.0, 1.3, 6.0);
        let before = through_door(Vec3::new(4.0, 1.3, -5.0), inside, sill, way);
        assert!(
            before.distance(Vec3::new(10.0, OVER_SILL, -BEFORE)) < 1e-4,
            "{before}"
        );
        let through = through_door(Vec3::new(10.1, 1.3, -1.5), inside, sill, way);
        assert!(
            through.distance(Vec3::new(10.0, OVER_SILL, PAST)) < 1e-4,
            "{through}"
        );
        let past = through_door(Vec3::new(10.0, 1.3, 1.0), inside, sill, way);
        assert_eq!(past, inside);
    }
}
