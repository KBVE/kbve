//! The wind: one heading for everything that moves in it, the clouds, the
//! grass, the city's flags and cloth, and whatever comes to drift in it.
//!
//! [`Wind`] is a Resource of parameters only: a mean heading, how fast it
//! blows at the ground and at the cloud layer, how far it veers either side,
//! how strong its gusts are. Everything else is a pure function of time
//! (and place, for gusts): [`Wind::drift`], [`Wind::heading_at`],
//! [`Wind::gust_at`], [`Wind::at`]. So:
//! - nothing integrates and nothing drifts apart: the clouds' drift at any
//!   moment, past or future, is exact (their shading samples them at the
//!   moment it wants);
//! - the GPU computes the same functions from the frame's time
//!   (`surface.wesl`'s `wind_*`), so the shaders are handed the parameters
//!   once, when the weather changes them, and never per frame.
//!
//! Every period here divides an hour, the shaders' time wrapping every hour
//! as Bevy wraps it: a gust or veer never jumps when it does.
//!
//! Weather that changes the wind writes a new [`Wind`]; every reader sees
//! it through `Res<Wind>`, and the surface materials are rewritten once.

use bevy::prelude::*;

pub struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wind>();
    }
}

/// Seconds the heading takes to veer one way and back.
pub const VEER_PERIOD: f32 = 600.0;
/// Seconds between gust fronts passing a place.
pub const GUST_PERIOD: f32 = 12.0;
/// Seconds gusts take to rise and fall away again over a place.
pub const SWELL_PERIOD: f32 = 60.0;
/// Metres over which every scale the clouds are drawn at repeats: the least
/// common multiple of their noise's 31,000, 4,600, 1,333 (430 x 3.1) and
/// 430 metres (`clouds.wesl`). A drift this far on is no drift at all.
pub const CLOUD_REPEAT: f64 = 30_659_000.0;
/// The ground wind the city's surfaces were tuned at: theirs is scaled by
/// the wind's own over this.
pub const REFERENCE_GROUND: f32 = 6.0;

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// Where it blows to, on average: a unit vector, (x, z) of the home
    /// cell's frame (east, south).
    pub heading: Vec2,
    /// Metres a second at the ground (a deck counts) and at the cloud layer.
    /// The clouds' is a gale: the day here is twenty minutes long, and its
    /// clouds cross the sky in keeping.
    pub ground: f32,
    pub aloft: f32,
    /// How far the heading swings either side of its mean, as a share of
    /// the speed across it (the tangent of the angle).
    pub veer: f32,
    /// How much stronger it blows in a gust than between, 0 to 1.
    pub gust: f32,
}

impl Default for Wind {
    fn default() -> Self {
        // The clouds' old constant wind, (34, 12) m/s, as heading and speed.
        let aloft = Vec2::new(34.0, 12.0);
        Self {
            heading: aloft.normalize(),
            ground: REFERENCE_GROUND,
            aloft: aloft.length(),
            veer: 0.15,
            gust: 0.5,
        }
    }
}

fn tau_over(period: f32) -> f32 {
    std::f32::consts::TAU / period
}

impl Wind {
    /// Across the mean heading, to its left.
    fn across(&self) -> Vec2 {
        Vec2::new(-self.heading.y, self.heading.x)
    }

    /// Which way it blows at `t`: the mean heading, veered.
    pub fn heading_at(&self, t: f32) -> Vec2 {
        let swing = self.veer * (tau_over(VEER_PERIOD) * t).cos();
        (self.heading + self.across() * swing).normalize()
    }

    /// Metres the wind aloft has carried the cloud `t` seconds in, east and
    /// south, never wrapped.
    pub fn carried(&self, t: f64) -> bevy::math::DVec2 {
        let w = std::f64::consts::TAU / VEER_PERIOD as f64;
        let (h, a) = (self.heading.as_dvec2(), self.across().as_dvec2());
        (h * t + a * self.veer as f64 * (w * t).sin() / w) * self.aloft as f64
    }

    /// How far the cloud layer has been carried by `t` seconds, metres: the
    /// integral of its velocity, closed-form, worked in f64 and wrapped at
    /// [`CLOUD_REPEAT`], where the clouds' noise repeats: after a day's
    /// play it is as exact as after a minute's.
    pub fn drift(&self, t: f64) -> Vec2 {
        let carried = self.carried(t);
        Vec2::new(
            carried.x.rem_euclid(CLOUD_REPEAT) as f32,
            carried.y.rem_euclid(CLOUD_REPEAT) as f32,
        )
    }

    /// How gusty it is over `p` (x, z) at `t`, 0 to 1: fronts a gust
    /// period apart, moving downwind at the ground wind's speed, rising
    /// and falling over a swell period.
    pub fn gust_at(&self, p: Vec2, t: f32) -> f32 {
        let spacing = self.ground.max(0.1) * GUST_PERIOD;
        let along = p.dot(self.heading);
        let front = 0.5 + 0.5 * (std::f32::consts::TAU * (along / spacing - t / GUST_PERIOD)).sin();
        let swell = 0.5
            + 0.5 * (std::f32::consts::TAU * (along / (spacing * 5.0) - t / SWELL_PERIOD)).sin();
        front * front * swell
    }

    /// The wind's velocity at `p` (x, z) at `t`, metres a second, at
    /// `aloft_share` of the way from the ground's to the clouds' (0 to 1).
    pub fn at(&self, p: Vec2, aloft_share: f32, t: f32) -> Vec3 {
        let speed = self.ground + (self.aloft - self.ground) * aloft_share.clamp(0.0, 1.0);
        let gusting = 1.0 + self.gust * (self.gust_at(p, t) - 0.5);
        let flat = self.heading_at(t) * speed * gusting;
        Vec3::new(flat.x, 0.0, flat.y)
    }

    /// What `surface.wesl`'s `wind_*` functions read, two slots:
    /// (heading x, heading z, veer, ground) and (gust, veer period,
    /// gust period, swell period).
    /// Metres along the heading the world's origin lies on the gusts'
    /// fronts, within the slowest's repeat: added to a place's own, which
    /// `surface.wesl` takes from the world's origin.
    pub fn gust_origin(&self, origin: bevy::math::DVec2) -> f32 {
        let repeat = (self.ground.max(0.1) * GUST_PERIOD * 5.0) as f64;
        let along = origin.x * self.heading.x as f64 + origin.y * self.heading.y as f64;
        along.rem_euclid(repeat) as f32
    }

    pub fn slots(&self) -> [Vec4; 2] {
        [
            Vec4::new(self.heading.x, self.heading.y, self.veer, self.ground),
            Vec4::new(self.gust, VEER_PERIOD, GUST_PERIOD, SWELL_PERIOD),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drift_moves_at_the_clouds_speed_along_the_heading() {
        let wind = Wind::default();
        for t in [37.0f32, 150.0, 1234.0, 86_400.0] {
            // A second either side: the drift is f32 (the GPU's), tens of
            // kilometres on, and a finer step is under its resolution.
            let dt = 1.0;
            let velocity =
                (wind.drift(t as f64 + dt) - wind.drift(t as f64 - dt)) / (2.0 * dt as f32);
            let expected = wind.heading_at(t)
                * wind.aloft
                * (1.0 + (wind.veer * (tau_over(VEER_PERIOD) * t).cos()).powi(2)).sqrt();
            assert!(
                (velocity - expected).length() < 0.2,
                "at {t}: {velocity} vs {expected}"
            );
        }
    }

    #[test]
    fn the_wind_is_the_same_an_hour_on_where_the_shaders_time_wraps() {
        let wind = Wind::default();
        let p = Vec2::new(1033.9, 31.1);
        for t in [0.0, 12.5, 333.3] {
            assert!((wind.heading_at(t) - wind.heading_at(t + 3600.0)).length() < 1e-3);
            assert!((wind.gust_at(p, t) - wind.gust_at(p, t + 3600.0)).abs() < 1e-3);
        }
        for period in [VEER_PERIOD, GUST_PERIOD, SWELL_PERIOD] {
            assert_eq!(
                (3600.0 / period).fract(),
                0.0,
                "{period} must divide an hour"
            );
        }
    }

    #[test]
    fn gusts_stay_in_range_and_travel_downwind() {
        let wind = Wind::default();
        for i in 0..200 {
            let g = wind.gust_at(Vec2::new(i as f32 * 3.7, i as f32 * -1.3), i as f32 * 0.31);
            assert!((0.0..=1.0).contains(&g));
        }
        // A front at the origin is, a second later, the ground speed downwind.
        let p = Vec2::new(5.0, 2.0);
        let later = p + wind.heading * wind.ground;
        assert!((wind.gust_at(p, 3.0) - wind.gust_at(later, 4.0)).abs() < 0.02);
    }

    #[test]
    fn every_cloud_scale_repeats_at_the_wrap() {
        for scale in [31_000.0, 4_600.0, 430.0 * 3.1, 430.0] {
            let turns = CLOUD_REPEAT / scale;
            assert!((turns - turns.round()).abs() < 1e-6, "{scale}");
        }
    }

    #[test]
    fn the_default_carries_the_clouds_as_they_were() {
        let wind = Wind::default();
        assert!((wind.heading * wind.aloft - Vec2::new(34.0, 12.0)).length() < 1e-3);
    }
}
