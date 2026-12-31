//! Day count, as a view of [`crate::world::clock::Clock`]. Seasonal code reads
//! the continuous [`Calendar::through`], never the named [`Quarter`].
//!
//! The figures are the world crate's, because the day a tree's age is counted
//! in has to be the same day the server counts it in.

use bevy::prelude::*;

pub use rareicon_world::clock::{DAYS_IN_YEAR, Quarter, SEASONS};

#[derive(Resource, Debug, Default)]
pub struct Calendar {
    /// Grows forever; the year is the remainder. Written from the clock.
    pub day: u32,
}

impl Calendar {
    pub fn day_of_year(&self) -> u32 {
        self.day % DAYS_IN_YEAR
    }

    pub fn year(&self) -> u32 {
        self.day / DAYS_IN_YEAR + 1
    }

    /// Fraction of the year, hours included; continuous across midnight and
    /// the new year.
    pub fn through(&self, clock: f32) -> f32 {
        (self.day_of_year() as f32 + clock.rem_euclid(1.0)) / DAYS_IN_YEAR as f32
    }

    pub fn season(&self, clock: f32) -> Quarter {
        Quarter::at(self.through(clock))
    }
}

pub struct CalendarPlugin;

impl Plugin for CalendarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Calendar>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seasons are named off the same fraction the leaves are drawn from,
    /// so the two have to divide the year the same way.
    #[test]
    fn the_seasons_come_round_in_order() {
        let calendar = Calendar { day: 0 };
        assert_eq!(calendar.season(0.0), Quarter::Spring);
        assert_eq!(Calendar { day: 4 }.season(0.0), Quarter::Summer);
        assert_eq!(Calendar { day: 7 }.season(0.0), Quarter::Autumn);
        assert_eq!(Calendar { day: 11 }.season(0.5), Quarter::Winter);
    }

    #[test]
    fn a_year_of_days_is_a_year() {
        assert_eq!(Calendar { day: 0 }.year(), 1);
        assert_eq!(Calendar { day: DAYS_IN_YEAR }.year(), 2);
        assert_eq!(
            Calendar {
                day: DAYS_IN_YEAR + 3
            }
            .day_of_year(),
            3
        );
    }
}
