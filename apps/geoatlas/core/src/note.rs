//! What a driver wrote down about a restaurant, and when it matters.

use serde::Serialize;

use crate::geo::Geo;

/// Another branch of the same name is further away than this.
const NEAR_M: f64 = 8_000.0;
/// A time this long past no longer says anything about an offer.
const PAST_MIN: i32 = 30;
const DAY_MIN: i32 = 24 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Note {
    pub id: u64,
    pub place: String,
    pub words: String,
    /// Minutes past local midnight after which it is no use going.
    pub stops: Option<u16>,
    /// Where it was written, when it is about that branch only.
    pub near: Option<Geo>,
    pub changed_ms: i64,
}

/// A note as it bears on one pickup.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct About {
    pub id: u64,
    pub words: String,
    /// "15 min to 11:00 AM", when the trip runs into it.
    pub hurry: Option<String>,
}

fn words(of: &str) -> Vec<String> {
    let plain: String = of
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\'' | '’' | '‘' | '`'))
        .collect();
    plain
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn names_a_place(text: &str) -> bool {
    !words(text).is_empty()
}

impl Note {
    /// "McDonald's" is about every "McDonald's (...)", but not the other way round.
    pub fn is_about(&self, pickup: &str, here: Option<Geo>) -> bool {
        let mine = words(&self.place);
        let near = match (self.near, here) {
            (Some(near), Some(here)) => near.metres_to(here) <= NEAR_M,
            _ => true,
        };
        near && !mine.is_empty() && words(pickup).starts_with(&mine)
    }

    /// `minute` is the local time of day, `trip` how long the offer takes.
    pub fn hurry(&self, minute: i32, trip: u32) -> Option<String> {
        let stops = self.stops?;
        let left = (i32::from(stops) - minute + DAY_MIN / 2).rem_euclid(DAY_MIN) - DAY_MIN / 2;
        let trip = trip.min(DAY_MIN as u32 / 2) as i32;
        (-PAST_MIN..=trip).contains(&left).then(|| {
            let way = if left < 0 { "past" } else { "to" };
            format!("{} min {way} {}", left.abs(), clock(stops))
        })
    }
}

pub fn clock(minute: u16) -> String {
    let (h, m) = (minute / 60, minute % 60);
    let half = if h < 12 { "AM" } else { "PM" };
    format!("{}:{m:02} {half}", (h + 11) % 12 + 1)
}

/// "11am", "11:30 PM", "14:00". An hour that could be either half needs its AM or PM.
pub fn read_clock(text: &str) -> Option<u16> {
    let low: String = text
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .collect();
    let (digits, half) = match low.strip_suffix('m').unwrap_or(&low) {
        t if t.ends_with('a') => (&t[..t.len() - 1], Some(0)),
        t if t.ends_with('p') => (&t[..t.len() - 1], Some(12)),
        _ => (low.as_str(), None),
    };
    let (h, m) = digits.split_once(':').unwrap_or((digits, "0"));
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    let h = match half {
        Some(add) if (1..=12).contains(&h) => h % 12 + add,
        None if h == 0 || (13..24).contains(&h) => h,
        _ => return None,
    };
    (m < 60).then_some(h * 60 + m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(place: &str, stops: Option<u16>) -> Note {
        Note {
            place: place.into(),
            stops,
            ..Note::default()
        }
    }

    #[test]
    fn a_name_covers_its_branches_and_a_branch_only_itself() {
        let all = note("mcdonalds", None);
        for pickup in ["McDonald's", "McDonald’s® (Westheimer)", "MCDONALD'S 1204"] {
            assert!(all.is_about(pickup, None), "{pickup}");
        }
        for pickup in ["", "Old McDonald's", "McDonaldson Deli"] {
            assert!(!all.is_about(pickup, None), "{pickup}");
        }
        let one = note("McDonald's (Westheimer)", None);
        assert!(one.is_about("McDonald's® (Westheimer Rd)", None));
        assert!(!one.is_about("McDonald's (Kirby)", None) && !one.is_about("McDonald's", None));
        assert!(!note("--", None).is_about("--", None));
    }

    #[test]
    fn a_note_from_around_here_stays_around_here() {
        let at = |lat| Some(Geo { lat, lon: -95.4 });
        let here = Note {
            near: at(29.74),
            ..note("McDonald's", None)
        };
        assert!(here.is_about("McDonald's", at(29.77)));
        assert!(!here.is_about("McDonald's", at(29.95)));
        assert!(here.is_about("McDonald's", None), "better told than missed");
    }

    #[test]
    fn a_time_is_told_only_when_the_trip_runs_into_it() {
        let breakfast = note("McDonald's", Some(11 * 60));
        let at = |h: i32, m: i32| breakfast.hurry(h * 60 + m, 20);
        assert_eq!(at(10, 45).unwrap(), "15 min to 11:00 AM");
        assert_eq!(at(11, 5).unwrap(), "5 min past 11:00 AM");
        assert_eq!([at(10, 30), at(12, 0), at(20, 0)], [None, None, None]);
        let midnight = note("Tacos", Some(5));
        assert_eq!(
            midnight.hurry(23 * 60 + 55, 20).unwrap(),
            "10 min to 12:05 AM"
        );
    }

    #[test]
    fn times_are_read_as_drivers_type_them() {
        for (text, minute) in [
            ("11am", 660),
            ("11:30 PM", 1410),
            ("12 a.m.", 0),
            ("12 pm", 720),
            ("9p", 1260),
            ("14:00", 840),
        ] {
            assert_eq!(read_clock(text), Some(minute), "{text}");
            assert_eq!(read_clock(&clock(minute)), Some(minute));
        }
        for text in [
            "", "11", "9:00", "25:00", "13pm", "11:75am", "am", "noon", "é",
        ] {
            assert_eq!(read_clock(text), None, "{text}");
        }
    }
}
