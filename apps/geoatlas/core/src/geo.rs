//! Places on the globe, and the flat metres the map is drawn in.

use serde::{Deserialize, Serialize};

const EARTH_M: f64 = 6_371_008.8;
pub const METRES_PER_MILE: f64 = 1_609.344;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
}

impl Geo {
    pub fn metres_to(self, to: Geo) -> f64 {
        let (a, b) = (self.lat.to_radians(), to.lat.to_radians());
        let (dlat, dlon) = (b - a, (to.lon - self.lon).to_radians());
        let h = (dlat / 2.0).sin().powi(2) + a.cos() * b.cos() * (dlon / 2.0).sin().powi(2);
        2.0 * EARTH_M * h.sqrt().min(1.0).asin()
    }
}

/// Metres east (x) and south (y) of an origin. Over one city the error against
/// the globe stays under half a percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub origin: Geo,
}

impl Plane {
    fn metres_per_degree(self) -> (f64, f64) {
        let lat = EARTH_M.to_radians();
        (lat * self.origin.lat.to_radians().cos(), lat)
    }

    pub fn flat(self, g: Geo) -> [f32; 2] {
        let (x, y) = self.metres_per_degree();
        [
            ((g.lon - self.origin.lon) * x) as f32,
            ((self.origin.lat - g.lat) * y) as f32,
        ]
    }

    pub fn globe(self, p: [f32; 2]) -> Geo {
        let (x, y) = self.metres_per_degree();
        Geo {
            lat: self.origin.lat - f64::from(p[1]) / y,
            lon: self.origin.lon + f64::from(p[0]) / x,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWNTOWN: Geo = Geo {
        lat: 29.7604,
        lon: -95.3698,
    };
    const HOBBY: Geo = Geo {
        lat: 29.6454,
        lon: -95.2789,
    };

    #[test]
    fn the_flat_map_agrees_with_the_globe() {
        let plane = Plane { origin: DOWNTOWN };
        let [x, y] = plane.flat(HOBBY);
        let flat = f64::from(x).hypot(f64::from(y));
        assert!((flat / DOWNTOWN.metres_to(HOBBY) - 1.0).abs() < 0.005);
        assert!(x > 0.0 && y > 0.0, "Hobby is south-east of downtown");
        assert!(plane.globe([x, y]).metres_to(HOBBY) < 1.0);
    }
}
