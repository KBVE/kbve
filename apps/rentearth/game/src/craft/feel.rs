//! What the flown starship is doing, read once a frame for all that shows
//! it: how hot the air round it is, how hard it turns in how damp an air, its
//! drive, the ground its jets blow on (`air.rs`, `entry.rs`), and how far all
//! of that moves the eye that chases it ([`Sway`]).

use avian3d::prelude::{ColliderOf, SpatialQuery};
use bevy::prelude::*;

use crate::actors::camera::{Followed, Sway};
use crate::craft::jets::Thrust;
use crate::craft::launch::{Launch, RISE, Rig};
use crate::craft::ship::{Parked, Ship};
use crate::world::anchor::Rebased;
use crate::world::clouds::Held;
use crate::world::planet::Globe;
use crate::world::space::{Bodies, Drive, Space};
use crate::world::terrain::SEA;

/// How fast what is read is eased toward what it is, as rates.
const FOLLOW: f32 = 3.0;
const TURN_FOLLOW: f32 = 6.0;
const SPOOL_UP: f32 = 1.1;
const SPOOL_DOWN: f32 = 2.5;
const POWER_UP: f32 = 2.5;
/// Metres a second squared across its way at which vapour starts off its
/// tips and is thickest, and the fastest change of way that is a turn.
const TURNS: (f32, f32) = (18.0, 110.0);
const TURN_MOST: f32 = 400.0;
/// The speed of sound, and how far either side of it a cone of vapour stands.
const SOUND: f32 = 343.0;
const SOUND_WIDE: f32 = 55.0;
/// Metres over a sky's floor the damp goes up to, thinning from the first.
const DAMP: (f32, f32) = (1_400.0, 3_200.0);
/// Metres up between which the air is cold enough to freeze an exhaust.
const COLD: (f32, f32) = (4_500.0, 13_500.0);
/// Metres over the ground under which its jets blow it about, and the burn
/// that holds it up.
const BLOWS: f32 = 38.0;
const HOLDS_UP: f32 = 0.4;
/// Of its full push, what its mains show lifting off.
const LIFT_OFF: f32 = 0.3;
/// The eye: radians the lens opens by, flat out and on the drive, and draws
/// in by as the drive spools; radians it is shaken by at most by each; of its
/// distance, how far it falls behind a hard push.
const WIDE: f32 = 8.0_f32.to_radians();
const WIDE_DRIVE: f32 = 5.0_f32.to_radians();
const DRAWN_IN: f32 = 2.5_f32.to_radians();
const SHAKES: f32 = 0.055_f32.to_radians();
const SHAKES_HOT: f32 = 0.2_f32.to_radians();
const SHAKES_SOUND: f32 = 0.12_f32.to_radians();
const BEHIND: f32 = 0.09;
/// Metres a second the lens starts to open at and is open by.
const PACES: (f32, f32) = (60.0, 4_000.0);

pub struct FeelPlugin;

impl Plugin for FeelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Feel>().add_systems(
            Update,
            (sense, lift_off, sway)
                .chain()
                .before(crate::craft::jets::burn)
                .in_set(crate::base::Phase::React),
        );
    }
}

/// What the ship's jets blow on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underfoot {
    #[default]
    Dirt,
    Deck,
    Sea,
}

/// Each nought to one, but where it says.
#[derive(Resource, Default, Debug)]
pub struct Feel {
    /// The way it goes in the world, how fast, and how its way is turning,
    /// in metres a second squared.
    pub way: Vec3,
    pub speed: f32,
    pub turning: Vec3,
    pub heat: f32,
    /// Vapour off its tips, a cone of it about the hull, and its exhaust
    /// frozen behind it.
    pub vapour: f32,
    pub cone: f32,
    pub frozen: f32,
    pub drive: f32,
    pub power: f32,
    pub air: f32,
    /// How hard its jets blow on the ground, where, and what it is.
    pub blown: f32,
    pub ground: Vec3,
    pub underfoot: Underfoot,
    pub heading: f32,
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// `now` brought toward `to` at `rate`, and all the way once it is near.
fn eased(now: f32, to: f32, rate: f32, dt: f32) -> f32 {
    let next = now + (to - now) * (1.0 - (-rate * dt).exp());
    match (next - to).abs() < 1e-3 {
        true => to,
        false => next,
    }
}

/// How damp the air is `up` metres over the sea, under a sky `cover` clouded
/// whose floor stands at `floor`.
fn damp(up: f32, cover: f32, floor: f32) -> f32 {
    (0.35 + 0.65 * cover) * (1.0 - smooth(floor + DAMP.0, floor + DAMP.1, up))
}

/// How hard the jets at `burn` blow the ground `up` metres under them.
fn blows(up: f32, burn: f32) -> f32 {
    let near = (1.0 - up.max(0.0) / BLOWS).clamp(0.0, 1.0);
    near * near * burn
}

/// How far through the lens's opening `speed` is: by its doubling, or from a
/// hover to a fall from space would be all of it.
fn pace(speed: f32) -> f32 {
    let x = (speed.max(1.0) / PACES.0).ln() / (PACES.1 / PACES.0).ln();
    smooth(0.0, 1.0, x)
}

type Flown<'a> = (&'a Transform, &'a Ship, Option<&'a Thrust>, Has<Parked>);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sense(
    time: Res<Time>,
    (rig, launch): (Option<Res<Rig>>, Res<Launch>),
    ships: Query<Flown>,
    (globe, bodies, space, drive, sky): (
        Option<Res<Globe>>,
        Option<Res<Bodies>>,
        Option<Res<Space>>,
        Option<Res<Drive>>,
        Option<Res<Held>>,
    ),
    (solids, owners): (Option<SpatialQuery>, Query<&ColliderOf>),
    mut moved: MessageReader<Rebased>,
    mut was: Local<Option<Vec3>>,
    mut feel: ResMut<Feel>,
) {
    let dt = time.delta_secs();
    let relaid = moved.read().count() > 0;
    let Some((root, (at, ship, thrust, parked))) =
        rig.and_then(|rig| Some((rig.root, ships.get(rig.root).ok()?)))
    else {
        return;
    };
    if dt <= 0.0 {
        return;
    }
    let feel = &mut *feel;
    let out = space.and_then(|space| space.at);
    let here = at.translation;
    let velocity = match parked {
        true => Vec3::ZERO,
        false => ship.velocity,
    };
    feel.speed = velocity.length();
    feel.way = velocity.normalize_or(Vec3::NEG_Y);
    feel.heading = ship.heading;
    feel.air = match (&globe, &bodies) {
        (Some(globe), Some(bodies)) => bodies
            .near(out.unwrap_or_else(|| globe.out(here)))
            .map_or(1.0, |near| near.air),
        _ => 1.0,
    };

    let change = match *was {
        Some(was) if !relaid => (velocity - was) / dt,
        _ => Vec3::ZERO,
    };
    *was = Some(velocity);
    let across = change
        .reject_from_normalized(feel.way)
        .clamp_length_max(TURN_MOST);
    feel.turning += (across - feel.turning) * (1.0 - (-TURN_FOLLOW * dt).exp());

    let wet = out.is_none() && globe.as_ref().is_none_or(|globe| globe.land.rain > 0.0);
    let up = here.y - SEA;
    let moist = match (wet, sky) {
        (true, Some(sky)) => {
            let sky = sky.weather_on(time.elapsed_secs(), false);
            damp(up, sky.cover, sky.floor).max(sky.rain() * smooth(sky.floor, 0.0, up))
        }
        _ => 0.0,
    };
    let power = match thrust {
        Some(thrust) if thrust.running && !parked => {
            ((-thrust.push.z).max(0.0) * thrust.boost.max(1.0) * 0.5).min(1.0)
        }
        _ => 0.0,
    };
    feel.power = eased(feel.power, power, POWER_UP, dt);

    let vapour = moist
        * feel.air
        * smooth(TURNS.0, TURNS.1, feel.turning.length())
        * smooth(60.0, 160.0, feel.speed);
    feel.vapour = eased(feel.vapour, vapour, FOLLOW, dt);
    let sound = 1.0 - ((feel.speed - SOUND).abs() / SOUND_WIDE).min(1.0);
    feel.cone = eased(
        feel.cone,
        (sound * feel.air * moist).max(feel.vapour * 0.35),
        FOLLOW,
        dt,
    );
    let cold = match wet {
        true => smooth(COLD.0, COLD.0 + 1_500.0, up) * smooth(COLD.1, COLD.1 - 2_000.0, up),
        false => 0.0,
    };
    let frozen = cold * smooth(0.1, 0.4, power) * smooth(80.0, 200.0, feel.speed);
    feel.frozen = eased(feel.frozen, frozen, 1.5, dt);

    let hot = match parked {
        true => 0.0,
        false => crate::craft::entry::heat_at(feel.speed, ship.clearance()),
    };
    feel.heat = eased(feel.heat, hot, FOLLOW, dt);

    let driven = !parked && out.is_some() && drive.is_some_and(|drive| drive.0);
    let (wanted, rate) = match driven {
        true => (1.0, SPOOL_UP),
        false => (0.0, SPOOL_DOWN),
    };
    feel.drive = eased(feel.drive, wanted, rate, dt);

    // Looked for only where it could be felt: a ray a frame.
    let low = out.is_none() && (launch.moving() || (!parked && ship.clearance() < BLOWS));
    let blown = match (low, &solids) {
        (true, Some(solids)) => {
            let ours = |e: Entity| owners.get(e).is_ok_and(|of| of.body == root);
            let floor = crate::craft::launch::floor_under(solids, &ours, here).unwrap_or(here.y);
            let land = crate::world::terrain::height(here.x, here.z);
            feel.ground = here.with_y(floor);
            feel.underfoot = match (
                floor <= crate::world::terrain::waterline() + 0.2,
                (floor - land).abs() < 1.0,
            ) {
                (true, _) => Underfoot::Sea,
                (false, true) => Underfoot::Dirt,
                (false, false) => Underfoot::Deck,
            };
            let burn = match parked {
                true => smooth(RISE.0 - 0.8, RISE.0 + 0.2, launch.t),
                false => (HOLDS_UP + feel.power).min(1.0),
            };
            blows(here.y - floor, burn)
        }
        _ => 0.0,
    };
    feel.blown = eased(feel.blown, blown, FOLLOW, dt);
}

/// Parked, its engines are off to `ship::fly`; lifting off or letting itself
/// down, its mains burn.
fn lift_off(
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    mut ships: Query<&mut Thrust, With<Parked>>,
) {
    if !launch.moving() {
        return;
    }
    let Some(mut thrust) = rig.and_then(|rig| ships.get_mut(rig.root).ok()) else {
        return;
    };
    let burn = smooth(RISE.0 - 0.8, RISE.1, launch.t) * LIFT_OFF;
    if burn > 0.0 {
        *thrust = Thrust {
            push: Vec3::NEG_Z * burn,
            boost: 1.0,
            running: true,
            idle: crate::craft::jets::IDLE,
            ..default()
        };
    }
}

/// The eye moved by what the ship it chases does, and stilled when it is not
/// on one.
fn sway(
    time: Res<Time>,
    feel: Res<Feel>,
    rig: Option<Res<Rig>>,
    followed: Query<(Entity, &Ship, Option<&Thrust>), With<Followed>>,
    launch: Res<Launch>,
    mut sway: ResMut<Sway>,
    mut push: Local<(f32, f32)>,
) {
    let dt = time.delta_secs();
    let theirs = rig.is_some_and(|rig| followed.contains(rig.root));
    let (speed, power) = followed.single().map_or((0.0, 0.0), |(_, ship, thrust)| {
        let power = thrust.filter(|t| t.running).map_or(0.0, |t| {
            ((-t.push.z).max(0.0) * t.boost.max(1.0) * 0.5).min(1.0)
        });
        (ship.speed(), power)
    });
    push.0 = eased(push.0, power, POWER_UP, dt);
    push.1 = eased(push.1, push.0, 0.8, dt);
    let of = |x: f32| match theirs {
        true => x,
        false => 0.0,
    };
    let (heat, drive, cone) = (of(feel.heat), of(feel.drive), of(feel.cone));
    let spooling = of((feel.drive * (1.0 - feel.drive) * 4.0).max(0.0));
    let lifting = match launch.moving() {
        true => feel.blown,
        false => 0.0,
    };
    let air = of(feel.air);
    let now = Sway {
        widen: WIDE * pace(speed) + WIDE_DRIVE * drive * drive - DRAWN_IN * spooling,
        back: BEHIND * (push.0 - push.1),
        shake: SHAKES * (push.0 * (0.35 + 0.65 * air) + lifting + spooling)
            + SHAKES_HOT * heat * heat
            + SHAKES_SOUND * cone * cone,
    };
    sway.set_if_neq(now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_blown_only_near_it_and_harder_nearer() {
        assert_eq!(blows(BLOWS, 1.0), 0.0);
        assert_eq!(blows(0.0, 0.0), 0.0);
        assert!(blows(2.0, 1.0) > blows(15.0, 1.0));
    }

    #[test]
    fn the_lens_is_shut_at_a_hover_and_open_flat_out() {
        assert_eq!(pace(0.0), 0.0);
        assert_eq!(pace(PACES.0), 0.0);
        assert!((pace(PACES.1) - 1.0).abs() < 1e-6);
        assert!(pace(200.0) < pace(900.0));
    }

    #[test]
    fn the_air_is_damper_under_cloud_and_dry_over_it() {
        assert!(damp(500.0, 0.9, 1_000.0) > damp(500.0, 0.2, 1_000.0));
        assert_eq!(damp(9_000.0, 1.0, 1_000.0), 0.0);
    }
}
