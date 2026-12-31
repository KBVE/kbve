//! The starship's turrets, worked by its crew. Each is the kit's two pieces,
//! a base and a head (`states.json`'s turret rig): the head turns on its own,
//! about its own up, and its barrels pitch about their roots, toward the
//! nearest foe in reach while a companion sits aboard, led by how it goes;
//! it fires what its mount is fitted with when it bears, and comes back to
//! rest when there is none.

use bevy::prelude::*;

use crate::actors::people::Ally;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Foe, Hostile, Shootable};
use crate::craft::aboard::{Fixture, Ships, item_row, module};
use crate::craft::drone::dogfight::lead;
use crate::craft::drone::rogue::Rogue;
use crate::craft::drone::shot::{Fire, Side, TURRETS};
use crate::craft::launch::Rig;
use crate::craft::seat::Sitting;
use crate::craft::ship::{METRES_A_UNIT, Ship};
use crate::craft::starship::states;
use crate::places::scene::pieces::Placed;
use kbve_proto::kbve::vehicle::v1::ModuleKind;

/// Degrees a second a turret turns and pitches, how far its barrels pitch
/// down and up, and how near a foe it bears to fire.
const TURNS: f32 = 90.0;
const PITCHES: f32 = 60.0;
const PITCH: (f32, f32) = (-10.0, 80.0);
const BEARS: f32 = 4.0;
/// Where its module's `docs/itemdb` row has no weapon: metres it reaches,
/// seconds between shots and what each takes.
const REACH: f32 = 220.0;
const EVERY: f32 = 0.3;
const DAMAGE: f32 = 6.0;
/// How much longer between the shots of one wholly worn.
const WORN_SLOWS: f32 = 1.0;
/// Of how far off it is, what the foe it is on counts as, so it stays on it.
const STAYS: f32 = 0.7;

pub struct TurretPlugin;

impl Plugin for TurretPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (fit, arm, work).chain().in_set(crate::base::Phase::React),
        );
    }
}

/// What a turret fires, as the module fitted at its mount has it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gun {
    reach: f32,
    every: f32,
    damage: f32,
}

/// The gun at `mount`: none with nothing there, or nothing that shoots, or
/// with it broken or the ship with no power. A worn one fires slower.
fn gun(ships: &Ships, mount: &str) -> Option<Gun> {
    ships.serves(mount).ok()?;
    let (item, wear) = ships.at(mount)?;
    (module(item)?.kind == ModuleKind::Weapon as i32).then_some(())?;
    let weapon = item_row(item).and_then(|row| row.weapon.as_ref());
    let every = weapon
        .and_then(|w| w.attack_speed)
        .map_or(EVERY, |rate| 1.0 / rate.max(0.01));
    Some(Gun {
        reach: weapon
            .and_then(|w| w.range)
            .map_or(REACH, |range| range * METRES_A_UNIT),
        every: every * (1.0 + WORN_SLOWS * wear),
        damage: weapon
            .and_then(|w| Some((w.min_damage? + w.max_damage?) as f32 / 2.0))
            .unwrap_or(DAMAGE),
    })
}

/// On a turret's head: its pose at rest under the hull, where it is turned
/// and pitched to, its pivot and muzzle in its own frame, seconds until its
/// next shot, what it fires and the foe it is on.
#[derive(Component)]
pub struct Turret {
    rest: Transform,
    yaw: f32,
    pitch: f32,
    pivot: Vec3,
    muzzle: Vec3,
    cool: f32,
    gun: Option<Gun>,
    on: Option<Entity>,
}

impl Turret {
    /// Its head's pose turned and pitched: about its up, then its barrels
    /// about their roots.
    fn posed(&self) -> Transform {
        let pitched = Transform::from_translation(self.pivot)
            * Transform::from_rotation(Quat::from_rotation_x(-self.pitch))
            * Transform::from_translation(-self.pivot);
        self.rest * Transform::from_rotation(Quat::from_rotation_y(self.yaw)) * pitched
    }
}

fn fit(
    mut commands: Commands,
    rig: Option<Res<Rig>>,
    heads: Query<(Entity, &Placed, &Transform, &ChildOf)>,
    came: Query<(), Added<Placed>>,
    mut done: Local<bool>,
) {
    let (false, Some(rig), Some(turrets)) = (*done, rig, states().and_then(|s| s.turrets.as_ref()))
    else {
        return;
    };
    // Looked for again only when the ship or some placement has come in.
    if !rig.is_added() && came.is_empty() {
        return;
    }
    let mut fitted = 0;
    for (head, placed, at, parent) in &heads {
        if parent.parent() == rig.hull && placed.piece == turrets.head {
            commands.entity(head).insert(Turret {
                rest: *at,
                yaw: 0.0,
                pitch: 0.0,
                pivot: Vec3::from_array(turrets.pivot),
                muzzle: Vec3::from_array(turrets.muzzle),
                cool: 0.0,
                gun: None,
                on: None,
            });
            fitted += 1;
        }
    }
    if fitted > 0 {
        *done = true;
        info!("turret: {fitted} fitted");
    }
}

/// The turn about its up and the pitch of its barrels that point them from
/// the pivot at `target`, the turret's rest pose undone by `into`.
fn aim_at(into: &bevy::math::Affine3A, pivot: Vec3, target: Vec3) -> (f32, f32) {
    let local = into.transform_point3(target) - pivot;
    (
        local.x.atan2(local.z),
        local.y.atan2(Vec2::new(local.x, local.z).length()),
    )
}

/// Turned one step toward `to` at `rate` a second.
fn toward(from: f32, to: f32, rate: f32) -> f32 {
    let gap =
        (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    from + gap.clamp(-rate, rate)
}

/// Each turret given the gun its mount is fitted with, as that changes.
fn arm(ships: Option<Res<Ships>>, mut turrets: Query<(&mut Turret, Ref<Fixture>)>) {
    let Some(ships) = ships else {
        return;
    };
    for (mut turret, at) in &mut turrets {
        if ships.is_changed() || turret.is_added() || at.is_added() {
            turret.gun = gun(&ships, &at.0);
        }
    }
}

/// The best of what it could fire at (who, and how far): the nearest within
/// `reach`, the one it is on before another not much nearer.
fn best<K: Ord + Copy>(
    on: Option<K>,
    reach: f32,
    seen: impl Iterator<Item = (K, f32)>,
) -> Option<K> {
    let counts = |(who, far): (K, f32)| match on == Some(who) {
        true => far * STAYS,
        false => far,
    };
    seen.filter(|(_, far)| *far <= reach)
        .min_by(|a, b| counts(*a).total_cmp(&counts(*b)).then(a.0.cmp(&b.0)))
        .map(|(who, _)| who)
}

/// What a turret fires at.
type Enemy = (
    Or<(With<Foe>, With<Hostile>)>,
    Without<crate::craft::drone::Drone>,
);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn work(
    time: Res<Time>,
    rig: Option<Res<Rig>>,
    mut fire: MessageWriter<Fire>,
    crew: Query<&Sitting, With<Ally>>,
    parents: Query<&ChildOf>,
    ships: Query<&Ship>,
    frames: Query<&Transform, Without<Turret>>,
    mut turrets: Query<(&mut Turret, &mut Transform)>,
    foes: Query<
        (
            Entity,
            &GlobalTransform,
            &Vitals,
            Option<&Shootable>,
            Option<&Rogue>,
        ),
        Enemy,
    >,
) {
    let Some(rig) = rig else {
        return;
    };
    let Some(frame) = rig.frame(&frames) else {
        return;
    };
    let dt = time.delta_secs();
    let manned = crew
        .iter()
        .any(|s| parents.get(s.chair).is_ok_and(|p| p.parent() == rig.hull));
    let carried = ships.get(rig.root).map_or(Vec3::ZERO, |ship| ship.velocity);
    for (mut turret, mut at) in &mut turrets {
        turret.cool = (turret.cool - dt).max(0.0);
        let rest = frame.mul_transform(turret.rest);
        let into = rest.compute_affine().inverse();
        // Where a shot meets each foe, as it goes and the ship does. The
        // drones that have not turned on the ship are let be.
        let aimed = |place: &GlobalTransform, shot: Option<&Shootable>, rogue: Option<&Rogue>| {
            if rogue.is_some_and(|rogue| !rogue.roused()) {
                return None;
            }
            let middle = place.translation() + Vec3::Y * shot.map_or(0.0, |s| s.centre);
            let goes = rogue.map_or(Vec3::ZERO, Rogue::velocity) - carried;
            let meets = lead(rest.translation, middle, goes, TURRETS)?;
            let (yaw, pitch) = aim_at(&into, turret.pivot, meets);
            let lifts = (PITCH.0.to_radians()..=PITCH.1.to_radians()).contains(&pitch);
            lifts.then_some((yaw, pitch, meets))
        };
        let on = turret.gun.filter(|_| manned).and_then(|gun| {
            let seen = foes
                .iter()
                .filter(|(_, _, vitals, ..)| vitals.health.now > 0.0)
                .filter_map(|(entity, place, _, shot, rogue)| {
                    aimed(place, shot, rogue)?;
                    Some((entity, rest.translation.distance(place.translation())))
                });
            Some((best(turret.on, gun.reach, seen)?, gun))
        });
        let aim = on.and_then(|(who, gun)| {
            let (_, place, _, shot, rogue) = foes.get(who).ok()?;
            Some((aimed(place, shot, rogue)?, gun))
        });
        turret.on = on.map(|(who, _)| who);
        let (yaw, pitch) = aim.map_or((0.0, 0.0), |((y, p, _), _)| (y, p));
        turret.yaw = toward(turret.yaw, yaw, TURNS.to_radians() * dt);
        turret.pitch = toward(turret.pitch, pitch, PITCHES.to_radians() * dt);
        at.set_if_neq(turret.posed());
        let Some(((yaw, pitch, meets), gun)) = aim else {
            continue;
        };
        let off = turned_off(turret.yaw, yaw).max((turret.pitch - pitch).abs());
        if off > BEARS.to_radians() || turret.cool > 0.0 {
            continue;
        }
        turret.cool = gun.every;
        let from = frame
            .mul_transform(turret.posed())
            .transform_point(turret.muzzle);
        fire.write(Fire {
            side: Side::Ship,
            from,
            velocity: (meets - from).normalize_or(Vec3::Y) * TURRETS + carried,
            damage: gun.damage,
        });
    }
}

/// Radians between two turns, the short way.
fn turned_off(a: f32, b: f32) -> f32 {
    let gap = (a - b + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
    (gap - std::f32::consts::PI).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turned and pitched as aimed, its barrels point from their roots at
    /// the foe, wherever the turret stands and however it is mounted.
    #[test]
    fn a_turret_aimed_at_a_foe_points_its_barrels_at_it() {
        let mounts = [
            Transform::IDENTITY,
            Transform::from_xyz(5.0, 11.4, -7.0).with_scale(Vec3::splat(1.17)),
            Transform::from_xyz(8.2, 6.5, 21.9)
                .with_rotation(Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2)),
        ];
        for rest in mounts {
            let mut turret = Turret {
                rest,
                yaw: 0.0,
                pitch: 0.0,
                pivot: Vec3::new(0.0, 0.4, 0.0),
                muzzle: Vec3::new(0.0, 0.4, 4.9),
                cool: 0.0,
                gun: None,
                on: None,
            };
            let into = rest.compute_affine().inverse();
            for target in [Vec3::new(30.0, 20.0, 40.0), Vec3::new(-50.0, 25.0, -10.0)] {
                (turret.yaw, turret.pitch) = aim_at(&into, turret.pivot, target);
                let posed = turret.posed();
                let root = posed.transform_point(turret.pivot);
                let tip = posed.transform_point(turret.muzzle);
                let off = (tip - root)
                    .normalize()
                    .angle_between((target - root).normalize());
                assert!(off < 0.01, "{rest:?} at {target}: {off}");
            }
        }
    }

    #[test]
    fn a_turret_fires_what_its_mount_is_fitted_with() {
        let mut ships = Ships::of(Default::default());
        let sound = gun(&ships, "turret-dorsal").expect("the stock has one there");
        assert_eq!((sound.reach, sound.damage), (REACH, DAMAGE));
        let worn = gun(&ships, "turret-port").expect("worn, it still fires");
        assert!(worn.every > sound.every, "but slower");
        ships.wear("turret-port", 1.0);
        assert_eq!(gun(&ships, "turret-port"), None);
        ships.take_out("turret-dorsal");
        assert_eq!(gun(&ships, "turret-dorsal"), None);
        ships.fit_in("turret-dorsal", "hull-turret", 0.0).unwrap();
        assert_eq!(gun(&ships, "turret-dorsal"), Some(sound));
        assert_eq!(gun(&ships, "engine-port"), None, "a drive does not shoot");
        ships.wear("core", 1.0);
        assert_eq!(gun(&ships, "turret-dorsal"), None, "nor anything unpowered");
    }

    #[test]
    fn a_turret_goes_for_the_nearest_and_stays_on_it() {
        let pick = |on, seen: &[(u32, f32)]| best(on, 200.0, seen.iter().copied());
        assert_eq!(pick(None, &[(1, 90.0), (2, 60.0)]), Some(2));
        assert_eq!(pick(Some(1), &[(1, 80.0), (2, 60.0)]), Some(1));
        assert_eq!(pick(Some(1), &[(1, 180.0), (2, 60.0)]), Some(2));
        assert_eq!(pick(None, &[(1, 260.0)]), None);
        assert_eq!(pick(None, &[(2, 60.0), (1, 60.0)]), Some(1));
    }
}
