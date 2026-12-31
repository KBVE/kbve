//! What a scan takes and what it finds: its readings in their order, the sky
//! named and forecast, and the ground under the way in surveyed for places.

use bevy::math::DVec3;
use kbve_proto::kbve::map::v1::SiteKind;

use crate::world::clouds::Weather;
use crate::world::terrain::land::Land;

/// What a scan reads of a world, one after another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Weather,
    Ground,
    Heights,
}

/// Each reading, the seconds it takes and how near the ship must be.
pub const READINGS: [(Reading, f32, f64); 3] = [
    (Reading::Weather, 12.0, f64::INFINITY),
    (Reading::Ground, 25.0, 250_000_000.0),
    (Reading::Heights, 25.0, 100_000_000.0),
];

/// What a scan with `taken` readings does next, `away` metres over the
/// ground: reads for so many seconds, or waits to be so near.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    Read(Reading, f32),
    Wait(Reading, f64),
    Whole,
}

pub fn next(taken: u32, away: f64) -> Next {
    match READINGS.get(taken as usize) {
        None => Next::Whole,
        Some(&(reading, secs, within)) if away <= within => Next::Read(reading, secs),
        Some(&(reading, _, within)) => Next::Wait(reading, within),
    }
}

/// A sky by the name a forecast gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Fair,
    Broken,
    Overcast,
    Rain,
    Storm,
    Calm,
    Haze,
    DustStorm,
}

impl Sky {
    pub fn of(weather: &Weather) -> Self {
        match weather {
            w if w.dust >= 4.0 => Self::DustStorm,
            w if w.dust >= 1.75 => Self::Haze,
            w if w.dust > 0.5 => Self::Calm,
            w if w.kind >= 0.85 && w.dark >= 0.6 => Self::Storm,
            w if w.rain() >= 0.4 => Self::Rain,
            w if w.cover >= 0.72 => Self::Overcast,
            w if w.cover >= 0.42 => Self::Broken,
            _ => Self::Fair,
        }
    }
}

/// How often and how far on a forecast looks, in seconds.
const LOOKS: f32 = 15.0;
const LOOKS_TO: f32 = 900.0;

/// The sky now, and the next one with the seconds till it, by the weather
/// `at` so many seconds on.
pub fn forecast(at: impl Fn(f32) -> Weather) -> (Sky, Option<(Sky, f32)>) {
    let now = Sky::of(&at(0.0));
    let turns = (1..=(LOOKS_TO / LOOKS) as u32)
        .map(|n| n as f32 * LOOKS)
        .map(|on| (Sky::of(&at(on)), on))
        .find(|(sky, _)| *sky != now);
    (now, turns)
}

/// A place found on the ground: the way out to it and its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub kind: SiteKind,
    pub way: DVec3,
    pub up: f32,
}

/// Metres either way of the middle that are surveyed, and how many steps.
const REACH: f64 = 12_000.0;
const STEPS: i32 = 20;
/// Metres off a spot its slope is taken at, and the most rise there over
/// which nothing is set down.
const LEGS: f64 = 60.0;
const LEVEL: f32 = 9.0;
/// Metres over a sea that are dry.
const DRY: f32 = 2.0;
/// Metres about home's middle the island is made by hand.
const ISLAND: f64 = 3_000.0;
/// Metres apart two places must lie to be two.
const APART: f64 = 1_500.0;

/// The places worth marking about `way`: the levellest ground, the highest
/// and the lowest. None where it is all sea.
pub fn survey(land: &Land, radius: f64, way: DVec3) -> Vec<Site> {
    let east = way.any_orthonormal_vector();
    let north = way.cross(east);
    let out = |x: f64, y: f64| (way + (east * x + north * y) / radius).normalize();
    let height = |way: DVec3| land.height(way * radius);
    let spots: Vec<(f64, f64, f32)> = (-STEPS..=STEPS)
        .flat_map(|i| (-STEPS..=STEPS).map(move |j| (i, j)))
        .map(|(i, j)| (f64::from(i), f64::from(j)))
        .map(|(i, j)| (i * REACH / f64::from(STEPS), j * REACH / f64::from(STEPS)))
        .filter(|&(x, y)| {
            let off = (out(x, y) - land.home).length() * radius;
            x.hypot(y) <= REACH && !(land.island && off < ISLAND)
        })
        .map(|(x, y)| (x, y, height(out(x, y))))
        .filter(|&(_, _, up)| !land.sea || up >= DRY)
        .collect();
    let rough = |x: f64, y: f64, up: f32| {
        [(LEGS, 0.0), (-LEGS, 0.0), (0.0, LEGS), (0.0, -LEGS)]
            .map(|(dx, dy)| (height(out(x + dx, y + dy)) - up).abs())
            .into_iter()
            .fold(0.0, f32::max)
    };
    let landing = spots
        .iter()
        .map(|&(x, y, up)| (x, y, up, rough(x, y, up)))
        .filter(|(.., rough)| *rough <= LEVEL)
        // A little rough near is as good as level far.
        .min_by(|a, b| {
            let cost = |(x, y, _, rough): &(f64, f64, f32, f32)| *rough + x.hypot(*y) as f32 / 4e3;
            cost(a).total_cmp(&cost(b))
        });
    let summit = spots.iter().max_by(|a, b| a.2.total_cmp(&b.2));
    let hollow = spots.iter().min_by(|a, b| a.2.total_cmp(&b.2));
    let mut found: Vec<Site> = Vec::new();
    for (kind, spot) in [
        (SiteKind::Landing, landing.map(|(x, y, up, _)| (x, y, up))),
        (SiteKind::Summit, summit.copied()),
        (SiteKind::Hollow, hollow.copied()),
    ] {
        let Some((x, y, up)) = spot else {
            continue;
        };
        let way = out(x, y);
        if (found.iter()).all(|site| site.way.distance(way) * radius >= APART) {
            found.push(Site { kind, way, up });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::clouds::{CALM, DUST_STORM, FAIR, HAZE, Held, NAMED, OVERCAST, RAIN, STORM};
    use crate::world::space::{ochre_at, ochre_radius};
    use crate::world::terrain::land::OCHRE;

    #[test]
    fn readings_are_taken_in_turn_as_the_ship_comes_near() {
        let far = 390_000_000.0;
        assert_eq!(next(0, far), Next::Read(Reading::Weather, 12.0));
        assert!(matches!(next(1, far), Next::Wait(Reading::Ground, _)));
        assert!(matches!(
            next(1, 200_000_000.0),
            Next::Read(Reading::Ground, _)
        ));
        assert!(matches!(
            next(2, 200_000_000.0),
            Next::Wait(Reading::Heights, _)
        ));
        assert!(matches!(next(2, 50_000.0), Next::Read(Reading::Heights, _)));
        assert_eq!(next(3, 50_000.0), Next::Whole);
        assert!(
            READINGS.windows(2).all(|two| two[0].2 >= two[1].2),
            "each reading is nearer than the last"
        );
    }

    #[test]
    fn a_sky_is_named_as_it_is_seen() {
        let names = NAMED.map(|(_, weather)| Sky::of(&weather));
        assert_eq!(
            names,
            [Sky::Fair, Sky::Broken, Sky::Overcast, Sky::Rain, Sky::Storm]
        );
        let dry = [CALM, HAZE, DUST_STORM].map(|w| Sky::of(&w));
        assert_eq!(dry, [Sky::Calm, Sky::Haze, Sky::DustStorm]);
        assert_eq!(Sky::of(&FAIR), Sky::Fair);
        assert_eq!(Sky::of(&OVERCAST), Sky::Overcast);
        assert_eq!(Sky::of(&RAIN), Sky::Rain);
        assert_eq!(Sky::of(&STORM), Sky::Storm);
    }

    #[test]
    fn a_forecast_is_the_weather_that_comes() {
        for dry in [false, true] {
            let round = Held(None);
            let (now, turns) = forecast(|on| round.weather_on(on, dry));
            assert_eq!(now, Sky::of(&round.weather_on(0.0, dry)));
            let (then, on) = turns.expect("the weathers come round");
            assert_eq!(then, Sky::of(&round.weather_on(on, dry)));
            assert_ne!(then, now);
        }
        let held = Held(Some(4));
        assert_eq!(
            forecast(|on| held.weather_on(on, true)),
            (Sky::DustStorm, None),
            "one held stays"
        );
    }

    #[test]
    fn ochre_has_ground_to_land_on_and_a_summit_over_it() {
        let way = (-ochre_at()).normalize();
        let sites = survey(&OCHRE, ochre_radius(), way);
        let of = |kind| sites.iter().find(|site| site.kind == kind);
        let landing = of(SiteKind::Landing).expect("somewhere level");
        let summit = of(SiteKind::Summit).expect("somewhere high");
        assert!(summit.up > landing.up);
        for site in &sites {
            let off = site.way.distance(way) * ochre_radius();
            assert!(off <= REACH + 1.0, "{off} m off");
            assert_eq!(site.up, OCHRE.height(site.way * ochre_radius()));
        }
        assert_eq!(sites, survey(&OCHRE, ochre_radius(), way), "the same again");
    }

    #[test]
    fn open_sea_has_nowhere_to_land() {
        let drowned = Land {
            coast: 2.0,
            ..crate::world::terrain::land::STARTER
        };
        assert!(survey(&drowned, crate::world::planet::RADIUS, DVec3::Z).is_empty());
    }
}
