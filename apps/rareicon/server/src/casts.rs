//! How long each angler has had a line in the water, by the casts this end
//! counted: a catch lands on work this end saw, never on a client saying a
//! fish bit. A player's casts arrive as `DeedRequest`s and land a catch every
//! [`CASTS_TO_CATCH`].

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Casts to a catch, whoever casts.
pub const CASTS_TO_CATCH: u32 = 6;

/// The least time between two counted casts, in seconds: under the strike
/// clip, so an honest cast always counts.
const CASTS_EVERY: f32 = 0.4;

/// How long a line may lie still before the next cast starts over.
const LAPSES: f32 = 3.0;

#[derive(Clone, Copy)]
struct Line {
    first: f32,
    last: f32,
    counted: u32,
}

/// Each angler's line, by its link.
#[derive(Resource, Default)]
pub struct Casts(HashMap<Entity, Line>);

impl Casts {
    /// Whether a cast by `who` at `now` seconds would count.
    pub fn due(&self, who: Entity, now: f32) -> bool {
        self.0.get(&who).is_none_or(|line| {
            now - line.last > LAPSES || line.counted < 1 + ((now - line.first) / CASTS_EVERY) as u32
        })
    }

    /// Counts the cast if it is [`Casts::due`], and says whether it landed a
    /// catch.
    pub fn cast(&mut self, who: Entity, now: f32) -> bool {
        if !self.due(who, now) {
            return false;
        }
        let line = self.0.entry(who).or_insert(Line {
            first: now,
            last: now,
            counted: 0,
        });
        if now - line.last > LAPSES {
            *line = Line {
                first: now,
                last: now,
                counted: 0,
            };
        }
        line.last = now;
        line.counted += 1;
        line.counted.is_multiple_of(CASTS_TO_CATCH)
    }

    pub fn forget(&mut self, who: Entity) {
        self.0.remove(&who);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who() -> Entity {
        Entity::from_raw_u32(1).unwrap()
    }

    #[test]
    fn a_catch_lands_every_so_many_casts() {
        let mut casts = Casts::default();
        let caught = (0..CASTS_TO_CATCH * 2)
            .filter(|cast| casts.cast(who(), *cast as f32 * 0.5))
            .count();
        assert_eq!(caught, 2);
    }

    #[test]
    fn a_cast_a_tick_lands_no_sooner_than_casting_can() {
        let mut casts = Casts::default();
        let caught = (0..30 * 2)
            .filter(|tick| casts.cast(who(), *tick as f32 / 30.0))
            .count();
        assert_eq!(caught, 0, "a fish in two seconds of claimed casts");
    }

    #[test]
    fn a_link_that_left_keeps_no_line() {
        let mut casts = Casts::default();
        casts.cast(who(), 0.0);
        casts.forget(who());
        assert!(casts.0.is_empty());
    }

    #[test]
    fn a_line_left_lying_starts_over() {
        let mut casts = Casts::default();
        for cast in 0..CASTS_TO_CATCH - 1 {
            assert!(!casts.cast(who(), cast as f32 * 0.5));
        }
        assert!(!casts.cast(who(), 100.0), "caught on a line left lying");
    }
}
