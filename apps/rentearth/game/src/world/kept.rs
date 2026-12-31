//! The world as kept in the save (`base::save`'s `world`): the hour, the
//! moon, the weather and where the player is, read as the game starts and
//! written now and then and as it closes. Edited by hand, it starts a game
//! where it says: `{"weather": "WEATHER_RAIN", "place": {"over": "ochre",
//! "up": 25000}}` is aboard over Ochre in a dust storm.

use std::sync::OnceLock;

use bevy::math::DVec3;
use bevy::prelude::*;
use kbve_proto::kbve::common::v1::Vec3D;
use kbve_proto::kbve::map::v1::{PlaceKept, WorldKept};
use kbve_proto::kbve::media::v1::Weather;

use crate::actors::camera::Followed;
use crate::world::clouds::{Held, NAMED};
use crate::world::planet::Globe;
use crate::world::sky::Day;
use crate::world::space::{Bodies, Space};

const KEPT_AS: &str = "world";
/// Real seconds between writes.
const EVERY: f32 = 10.0;

pub struct KeptPlugin;

impl Plugin for KeptPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, keep);
    }
}

/// The world as it was kept, read once.
#[cfg(not(test))]
pub fn loaded() -> &'static WorldKept {
    static LOADED: OnceLock<WorldKept> = OnceLock::new();
    LOADED.get_or_init(|| {
        let kept = crate::base::save::read(KEPT_AS, None).unwrap_or_default();
        lifted(kept, crate::base::dev::parse("RENTEARTH_SPACE"))
    })
}

/// `RENTEARTH_SPACE=<km>` starts aboard over home that high, whatever was kept.
fn lifted(kept: WorldKept, km: Option<f64>) -> WorldKept {
    match km {
        Some(km) => WorldKept {
            place: Some(PlaceKept {
                over: "home".into(),
                up: km * 1_000.0,
                way: None,
            }),
            ..kept
        },
        None => kept,
    }
}

/// A new game's world: tests never read the player's.
#[cfg(test)]
pub fn loaded() -> &'static WorldKept {
    static LOADED: OnceLock<WorldKept> = OnceLock::new();
    LOADED.get_or_init(WorldKept::default)
}

/// Which of [`NAMED`] a kept weather holds, if any.
pub fn held_weather(weather: i32) -> Option<usize> {
    let weather = Weather::try_from(weather).ok()?;
    crate::world::clouds::named(&crate::tools::media::word(weather))
}

/// A held weather as it is kept.
fn kept_weather(at: Option<usize>) -> Weather {
    at.and_then(|at| crate::tools::media::weather(NAMED.get(at)?.0))
        .unwrap_or(Weather::Unspecified)
}

/// Set once the kept place has been taken up, or found to be none: before,
/// the world is a new game's and would be kept over it.
#[derive(Resource)]
pub struct Resumed;

/// Where the player is, as kept: none on or over home's ground in its air.
pub fn place(
    globe: &Globe,
    space: &Space,
    bodies: &Bodies,
    at: Vec3,
    docked: bool,
) -> Option<PlaceKept> {
    if docked && space.at.is_some() {
        return Some(PlaceKept {
            over: "station".into(),
            ..default()
        });
    }
    if space.at.is_none() && globe.body == 0 {
        return None;
    }
    let out = space.at.unwrap_or_else(|| globe.out(at));
    let (n, body) = bodies.0.iter().enumerate().min_by(|(_, a), (_, b)| {
        let over = |body: &crate::world::space::Body| (out - body.centre).length() - body.radius;
        over(a).total_cmp(&over(b))
    })?;
    // Over home, the ground under it, which turns.
    let off = match n {
        0 => crate::world::spin::turn(-crate::world::spin::now()) * (out - body.centre),
        _ => out - body.centre,
    };
    let way = off.try_normalize()?;
    Some(PlaceKept {
        over: body.key.to_owned(),
        up: off.length() - body.radius,
        way: Some(Vec3D {
            x: way.x,
            y: way.y,
            z: way.z,
        }),
    })
}

/// How far over Meridian's decks a place by it looks down on them, as a slope.
const OVER_DECKS: f64 = 0.1;

/// Metres off Meridian under which a kept place is on its pad by the cantina.
const ON_PAD: f64 = 100.0;

/// Whether a kept place is on Meridian's pad by the cantina.
pub fn on_station(place: &PlaceKept) -> bool {
    by_station(place) && place.up < ON_PAD
}

/// Whether a kept place is by Meridian rather than over a body.
pub fn by_station(place: &PlaceKept) -> bool {
    place.over.eq_ignore_ascii_case("station")
        || place
            .over
            .eq_ignore_ascii_case(crate::places::station::name())
}

/// Where a kept place is from home's middle in home's axes, which body it is
/// over, and its height, no lower than out of the air. Over "station", `up`
/// is metres off Meridian, on home's side and over its decks unless `way` says.
pub fn taken_up(
    place: &PlaceKept,
    bodies: &Bodies,
    home: DVec3,
    least: f64,
) -> Option<(usize, DVec3, f64)> {
    let way = (place.way.as_ref()).and_then(|way| DVec3::new(way.x, way.y, way.z).try_normalize());
    if by_station(place) {
        let station = crate::places::station::orbit()?;
        let up = home.try_normalize().unwrap_or(DVec3::Y);
        let toward = (up * station.dot(up) - station).try_normalize()? + up * OVER_DECKS;
        let at = station + way.or_else(|| toward.try_normalize())? * place.up.max(0.0);
        let over = |body: &crate::world::space::Body| (at - body.centre).length() - body.radius;
        let (n, body) =
            (bodies.0.iter().enumerate()).min_by(|(_, a), (_, b)| over(a).total_cmp(&over(b)))?;
        return Some((n, at, over(body).max(least)));
    }
    let (n, body) = (bodies.0.iter().enumerate())
        .find(|(_, body)| body.key.eq_ignore_ascii_case(&place.over))?;
    let way = way.or_else(|| match n {
        0 => Some(home),
        _ => (-body.centre).try_normalize(),
    })?;
    let up = place.up.max(least);
    Some((n, body.centre + way * (body.radius + up), up))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keep(
    real: Res<Time<Real>>,
    time: Res<Time>,
    day: Res<Day>,
    held: Option<Res<Held>>,
    (globe, space, bodies): (Option<Res<Globe>>, Option<Res<Space>>, Option<Res<Bodies>>),
    docking: Option<Res<crate::places::station::Docking>>,
    resumed: Option<Res<Resumed>>,
    followed: Query<&Transform, With<Followed>>,
    mut exits: MessageReader<AppExit>,
    mut since: Local<f32>,
) {
    let closing = exits.read().next().is_some();
    *since += real.delta_secs();
    if resumed.is_none() || !(closing || *since >= EVERY) || crate::base::save::folder().is_none() {
        return;
    }
    *since = 0.0;
    let held = held.and_then(|held| held.0);
    let docked = docking.is_some_and(|docking| docking.zone.is_some());
    let place = match (globe, space, bodies, followed.single()) {
        (Some(globe), Some(space), Some(bodies), Ok(at)) => {
            place(&globe, &space, &bodies, at.translation, docked)
        }
        _ => None,
    };
    let kept = WorldKept {
        hour: Some(f64::from(day.hour)),
        moon: Some(f64::from(day.month)),
        weather: kept_weather(held) as i32,
        weather_clock: Some(f64::from(Held::clock(time.elapsed_secs()))),
        place,
    };
    match closing {
        true => crate::base::save::write(KEPT_AS, &kept),
        false => bevy::tasks::IoTaskPool::get()
            .spawn(async move { crate::base::save::write(KEPT_AS, &kept) })
            .detach(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_weather_is_kept_by_its_name() {
        for at in 0..NAMED.len() {
            assert_eq!(held_weather(kept_weather(Some(at)) as i32), Some(at));
        }
        assert_eq!(kept_weather(None), Weather::Unspecified);
        assert_eq!(held_weather(Weather::Unspecified as i32), None);
    }

    #[test]
    fn a_place_over_ochre_is_taken_up_over_ochre_out_of_its_air() {
        let globe = *Globe::home();
        let bodies = Bodies::of(&globe);
        let edited = PlaceKept {
            over: "Ochre".into(),
            up: 5.0,
            way: None,
        };
        let home = DVec3::Y;
        let (n, at, up) = taken_up(&edited, &bodies, home, 21_000.0).unwrap();
        assert_eq!((n, up), (1, 21_000.0));
        let ochre = &bodies.0[1];
        assert!(((at - ochre.centre).length() - ochre.radius - up).abs() < 1.0);
        let space = Space {
            at: Some(at),
            ball: None,
        };
        let kept = place(&globe, &space, &bodies, Vec3::ZERO, false).unwrap();
        assert_eq!(kept.over, "ochre");
        assert!((kept.up - up).abs() < 1.0);
        let (_, again, _) = taken_up(&kept, &bodies, home, 21_000.0).unwrap();
        assert!((again - at).length() < 1.0);
        assert!(place(&globe, &Space::default(), &bodies, Vec3::ZERO, true).is_none());
    }

    #[test]
    fn docked_by_the_station_is_kept_on_its_pad() {
        let globe = *Globe::home();
        let bodies = Bodies::of(&globe);
        let space = Space {
            at: Some(DVec3::X),
            ball: None,
        };
        let kept = place(&globe, &space, &bodies, Vec3::ZERO, true).unwrap();
        assert!(on_station(&kept));
        let off = PlaceKept {
            over: "station".into(),
            up: 1_500.0,
            way: None,
        };
        assert!(by_station(&off) && !on_station(&off));
    }

    #[test]
    fn a_place_by_the_station_is_taken_up_beside_it() {
        let globe = *Globe::home();
        let bodies = Bodies::of(&globe);
        let edited = PlaceKept {
            over: "station".into(),
            up: 3_000.0,
            way: None,
        };
        let (n, at, up) = taken_up(&edited, &bodies, DVec3::Y, 21_000.0).unwrap();
        let station = crate::places::station::orbit().unwrap();
        assert!(((at - station).length() - 3_000.0).abs() < 1.0);
        assert!(at.length() < station.length());
        assert_eq!(n, 0);
        assert!(up > 21_000.0);
    }

    #[test]
    fn a_space_run_is_taken_up_over_home_as_high_as_asked() {
        let globe = *Globe::home();
        let bodies = Bodies::of(&globe);
        let kept = WorldKept {
            hour: Some(11.0),
            ..Default::default()
        };
        assert_eq!(lifted(kept.clone(), None), kept);
        let home = DVec3::from_array(globe.planet.centre(globe.home));
        for km in [20.0, 400.0, 36_000.0] {
            let lifted = lifted(kept.clone(), Some(km));
            assert_eq!(lifted.hour, Some(11.0));
            let (n, at, up) =
                taken_up(lifted.place.as_ref().unwrap(), &bodies, home, 21_000.0).unwrap();
            assert_eq!((n, up), (0, (km * 1_000.0).max(21_000.0)));
            assert!((at.length() - globe.planet.radius - up).abs() < 1.0);
        }
    }
}
