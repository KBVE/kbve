//! The Moon: a ball on home's equator, round it once a month in space's frame,
//! where the Sun stands still. Its phase and its place in every sky are where
//! it is.

use std::f64::consts::TAU;

use bevy::math::DVec3;
use bevy::prelude::*;

use kbve_proto::kbve::map::v1::BodyOrbit;

use crate::world::sky::Day;
use crate::world::space::{Bodies, row};

/// Its row's ref.
pub const KEY: &str = "moon";

/// Where a body on `orbit` about home is from home's middle, in space's
/// axes, `month` of the way round from new: beside the Sun new, opposite it
/// full.
pub fn round(orbit: &BodyOrbit, month: f64) -> DVec3 {
    crate::world::spin::turn(month * TAU) * crate::world::spin::sun() * orbit.semi_major_m
}

/// Where the Moon is, `month` round from new.
pub fn at(month: f32) -> DVec3 {
    round(&moon_orbit(), f64::from(month))
}

/// Game days it takes to go through its phases.
pub fn month_days() -> f32 {
    moon_orbit().period_days as f32
}

fn moon_orbit() -> BodyOrbit {
    row(KEY).orbit.expect("the reader holds a moon to an orbit")
}

pub struct MoonPlugin;

impl Plugin for MoonPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(First, orbit);
    }
}

fn orbit(day: Option<Res<Day>>, bodies: Option<ResMut<Bodies>>) {
    let (Some(day), Some(mut bodies)) = (day, bodies) else {
        return;
    };
    let now = at(day.month);
    if let Some(moon) = bodies.index(KEY).map(|at| &mut bodies.0[at])
        && moon.centre != now
    {
        moon.centre = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::planet::Globe;
    use crate::world::spin::{angle, sun, turn};

    /// From home's middle the Moon crosses home's sky where the sky's own
    /// arc puts it, at every hour and through the month.
    #[test]
    fn seen_from_home_the_moon_stands_where_the_sky_puts_it() {
        let globe = Globe::home().at_home();
        for month in [0.0f32, 0.1, 0.25, 0.5, 0.8] {
            for hour in [0.0f32, 3.0, 6.5, 12.0, 17.0, 21.5] {
                let seen = globe
                    .turned_ground(turn(-angle(hour)) * at(month))
                    .normalize();
                let day = Day::at(hour, month);
                assert!(
                    seen.dot(day.moon()) > 0.99999,
                    "{hour} h, {month}: {seen} against {}",
                    day.moon()
                );
            }
        }
    }

    #[test]
    fn the_sun_holds_still_in_space_through_the_day() {
        let globe = Globe::home().at_home();
        for hour in [0.0f32, 5.0, 9.0, 12.0, 15.0, 23.0] {
            let seen = globe.turned_ground(turn(-angle(hour)) * sun());
            assert!(
                seen.dot(Day::at(hour, 0.0).sun()) > 0.99999,
                "{hour}: {seen}"
            );
        }
    }

    #[test]
    fn the_moon_keeps_its_distance_and_lies_on_the_equator() {
        for month in [0.0f32, 0.3, 0.7] {
            let moon = at(month);
            assert!((moon.length() - 384_400_000.0).abs() < 1.0);
            assert!(moon.y.abs() < 1.0, "{moon}");
        }
    }
}
