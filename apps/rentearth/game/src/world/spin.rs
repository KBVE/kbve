//! Home turns once a day in space's frame, where the Sun, Ochre and the
//! station hold still. A ship is carried round with it in the air and let go
//! of it with height, so from orbit the planet turns under a ship at rest.

use std::f64::consts::TAU;

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

use crate::world::planet::Globe;
use crate::world::sky::Day;
use crate::world::space::{SPACE_AT, Space};

/// Metres up from which a ship is wholly let go of the planet's turn.
const LET_GO: f64 = 2_000_000.0;

/// How far home has turned in space at `hour`: none at noon.
pub fn angle(hour: f32) -> f64 {
    (f64::from(hour) - 12.0) / 24.0 * TAU
}

/// Toward the Sun from home's middle, in space's axes, where it stands still:
/// on the equator, as the sky's arc has it.
pub fn sun() -> DVec3 {
    let home = Globe::home().at_home();
    (home.planetward_ground(crate::world::sky::on_the_arc(12.0)))
        .with_y(0.0)
        .normalize()
}

/// Home's turn by `angle`, from its own axes into space's.
pub fn turn(angle: f64) -> DQuat {
    DQuat::from_rotation_y(angle)
}

/// How much of the planet's turn a ship `up` metres over it is not carried
/// with: none in the air, all of it from [`LET_GO`].
pub fn drift(up: f64) -> f64 {
    let t = ((up - f64::from(SPACE_AT)) / (LET_GO - f64::from(SPACE_AT))).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Home's turn now, for what reads the globe without the world.
#[cfg(not(test))]
pub fn now() -> f64 {
    f64::from_bits(NOW.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(not(test))]
static NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(not(test))]
fn publish(angle: f64) {
    NOW.store(angle.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

// Tests run side by side and keep home still unless one turns it itself.
#[cfg(test)]
thread_local! {
    static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

#[cfg(test)]
pub fn now() -> f64 {
    NOW.with(std::cell::Cell::get)
}

#[cfg(test)]
pub fn publish(angle: f64) {
    NOW.with(|now| now.set(angle));
}

/// Home's turn this frame and how far it went since the last.
#[derive(Resource, Default, Debug)]
pub struct Spin {
    pub angle: f64,
    pub step: f64,
}

pub struct SpinPlugin;

impl Plugin for SpinPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spin>()
            .add_systems(First, follow)
            .add_systems(Update, carry.after(crate::base::Phase::Fly));
    }
}

fn follow(day: Option<Res<Day>>, mut spin: ResMut<Spin>, mut begun: Local<bool>) {
    let Some(day) = day else {
        return;
    };
    // `RENTEARTH_SPIN=0` holds home still in space.
    let angle = match crate::base::dev::get("RENTEARTH_SPIN") {
        Some("0") => 0.0,
        _ => angle(day.hour),
    };
    let step = match *begun {
        true => (angle - spin.angle + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0,
        false => 0.0,
    };
    *begun = true;
    *spin = Spin { angle, step };
    publish(angle);
}

/// A ship out of the air over home: its place carried round as the planet
/// turns, and its bearing held among the stars, each by its height.
fn carry(
    spin: Res<Spin>,
    globe: Option<Res<Globe>>,
    space: Option<ResMut<Space>>,
    docking: Option<Res<crate::places::station::Docking>>,
    mut ships: Query<&mut crate::craft::ship::Ship, With<crate::actors::camera::Followed>>,
) {
    let (Some(globe), Some(mut space)) = (globe, space) else {
        return;
    };
    let docked = docking.is_some_and(|docking| docking.zone.is_some());
    let Some(at) = space
        .at
        .filter(|_| globe.body == 0 && !docked && spin.step != 0.0)
    else {
        return;
    };
    let let_go = drift(at.length() - globe.planet.radius);
    space.at = Some(carried(at, spin.step, let_go));
    if let_go <= 0.0 {
        return;
    }
    let north = globe.turned(DVec3::Y);
    let held = Quat::from_axis_angle(north, (-let_go * spin.step) as f32);
    for mut ship in &mut ships {
        ship.velocity = held * ship.velocity;
        if let Some(free) = ship.free {
            ship.free = Some((held * free).normalize());
        }
    }
}

/// Where a ship `at` in space is once home has turned `step`, carried with it
/// but for the share it is `let_go`.
fn carried(at: DVec3, step: f64, let_go: f64) -> DVec3 {
    turn((1.0 - let_go) * step) * at
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f64 = crate::world::planet::RADIUS;

    #[test]
    fn a_ship_in_the_air_turns_with_the_ground_and_one_far_out_holds_still() {
        let low = DVec3::new(0.0, 0.0, R + f64::from(SPACE_AT));
        let high = DVec3::new(0.0, 0.0, R + 36_000_000.0);
        let step = 0.01;
        assert!(carried(low, step, drift(low.length() - R)).distance(turn(step) * low) < 1e-6);
        assert!(carried(high, step, drift(high.length() - R)).distance(high) < 1e-6);
    }

    #[test]
    fn the_ships_let_go_eases_with_height_and_never_jumps() {
        assert_eq!(drift(0.0), 0.0);
        assert_eq!(drift(f64::from(SPACE_AT)), 0.0);
        assert_eq!(drift(LET_GO), 1.0);
        let mut was = 0.0;
        for km in 0..4_000 {
            let now = drift(f64::from(km) * 1_000.0);
            assert!(now >= was && now - was < 2e-3, "{km} km: {was} -> {now}");
            was = now;
        }
    }

    #[test]
    fn a_place_turned_out_into_space_comes_back_to_the_same_ground() {
        let globe = Globe::starter();
        let place = Vec3::new(120.0, crate::world::terrain::SEA + 30_000.0, -40.0);
        let way = Vec3::new(0.3, 0.5, -0.8).normalize();
        publish(1.1);
        let out = globe.out(place);
        assert!(out.distance(turn(1.1) * globe.out_ground(place)) < 1e-3);
        assert!(globe.back(out).unwrap().distance(place) < 0.05);
        assert!(globe.turned(globe.planetward(way)).distance(way) < 1e-5);
        assert!(globe.grounded(out).distance(globe.out_ground(place)) < 1e-3);
        publish(0.0);
    }

    /// The Sun is one in space: a quarter of the way round to the east its
    /// noon comes six hours before home's, and over home it is home's.
    #[test]
    fn noon_comes_earlier_to_the_east() {
        let home = Globe::home().at_home();
        let up = home.planetward_ground(Vec3::Y);
        let east = home.planetward_ground(Vec3::X);
        let noon = |globe: &Globe| {
            let turned = crate::world::sky::sky_turned(globe);
            (0..96)
                .map(|n| n as f32 / 4.0)
                .max_by(|a, b| {
                    let high = |h: f32| (turned * crate::world::sky::on_the_arc(h)).y;
                    high(*a).total_cmp(&high(*b))
                })
                .unwrap()
        };
        assert!((noon(&home) - 12.0).abs() < 0.3, "{}", noon(&home));
        let quarter = [turn(TAU / 4.0), turn(-TAU / 4.0)]
            .map(|q| q * up)
            .into_iter()
            .max_by(|a, b| a.dot(east).total_cmp(&b.dot(east)))
            .unwrap();
        let away = home.laid_over(quarter);
        assert!((noon(&away) - 6.0).abs() < 0.3, "{}", noon(&away));
    }

    #[test]
    fn home_turns_once_a_day_the_way_the_sun_crosses_its_sky() {
        assert_eq!(angle(12.0), 0.0);
        assert!((angle(18.0) - TAU / 4.0).abs() < 1e-9);
        // The Sun holds still in space: turned back into home's axes it
        // crosses home's sky from east at six to west at eighteen.
        let globe = Globe::starter();
        let sun = turn(angle(12.0)) * globe.planetward(Vec3::new(0.0, 1.0, 0.0).normalize());
        for hour in [6.0f32, 9.0, 12.0, 15.0, 18.0] {
            let seen = globe.turned_ground(turn(-angle(hour)) * sun);
            let east = seen.x;
            match hour {
                h if h < 12.0 => assert!(east > 0.1, "{hour}: {seen}"),
                h if h > 12.0 => assert!(east < -0.1, "{hour}: {seen}"),
                _ => assert!(east.abs() < 1e-4, "{hour}: {seen}"),
            }
        }
    }
}
