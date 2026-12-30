//! The world's clock, and the growing season it turns. A tree is a function
//! of a coordinate and a day, so the day is a number both ends hold: one
//! counter, seconds since the world's epoch.
//!
//! [`growth_days`] is how much growing weather has passed, closed form so
//! nothing is integrated, stored or sent.

/// Real seconds in a world day. One real second per world minute, so a
/// duration in world minutes reads as a stopwatch.
pub const DAY_SECONDS: f64 = 24.0 * 60.0;

/// Three days a season; at a 24-minute day a year is just under five hours.
pub const DAYS_IN_YEAR: u32 = 12;

/// Spring, summer, autumn, winter.
pub const SEASONS: u32 = 4;

/// How hard a client's clock is pulled towards the server's, as a share of the
/// gap a second. Slewed rather than snapped: a jump would step every tree in
/// sight.
pub const SLEW: f64 = 0.25;

/// Past this a client's clock is set rather than slewed. One that has been
/// away or has just arrived is not drifting, it is wrong.
pub const SNAP: f64 = DAY_SECONDS / 4.0;

/// Where the clock starts: mid-morning, so a fresh world's first frame shows
/// the art unfiltered.
const MORNING: f64 = 0.42;

/// Fractions of a day between which a creature that keeps to the light is
/// asleep, off the game's own light table. The server decides it and the
/// client draws it.
pub const NIGHT_FALLS: f32 = 0.84;
/// And the hour it ends. See [`NIGHT_FALLS`].
pub const DAWN_BREAKS: f32 = 0.29;

/// Whether `clock` is after dark. The day wraps, so night is the stretch
/// either side of midnight rather than a range.
pub fn is_night(clock: f32) -> bool {
    let clock = clock.rem_euclid(1.0);
    clock >= NIGHT_FALLS || clock < DAWN_BREAKS
}

/// Seconds since the world's epoch.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WorldTime {
    /// Seconds since the epoch. Grows forever.
    pub elapsed: f64,
}

impl Default for WorldTime {
    fn default() -> Self {
        Self {
            elapsed: MORNING * DAY_SECONDS,
        }
    }
}

impl WorldTime {
    /// A clock that has been running for this many days.
    pub fn from_days(days: f64) -> Self {
        Self {
            elapsed: days * DAY_SECONDS,
        }
    }

    /// `clock` of a day, a fraction of it as [`WorldTime::clock`] reads one.
    pub fn on_day(day: u32, clock: f32) -> Self {
        Self::from_days(f64::from(day) + f64::from(clock.rem_euclid(1.0)))
    }

    /// Days since the epoch. Grows forever; the year is the remainder.
    pub fn day(self) -> u32 {
        self.days() as u32
    }

    /// Days since the epoch, fraction included.
    pub fn days(self) -> f64 {
        (self.elapsed / DAY_SECONDS).max(0.0)
    }

    /// Which day of the year it is, from nought.
    pub fn day_of_year(self) -> u32 {
        self.day() % DAYS_IN_YEAR
    }

    /// Which year it is, counting from one.
    pub fn year(self) -> u32 {
        self.day() / DAYS_IN_YEAR + 1
    }

    /// Fraction of a day; zero is midnight, a half is noon.
    pub fn clock(self) -> f32 {
        self.days().rem_euclid(1.0) as f32
    }

    /// Fraction of the year, hours included; continuous across midnight and
    /// across the new year.
    pub fn through_year(self) -> f32 {
        ((self.day_of_year() as f64 + self.days().rem_euclid(1.0)) / DAYS_IN_YEAR as f64) as f32
    }

    /// Moves the clock on. Never backwards: the world's age is the one number
    /// growth is counted from, and a tree that ungrew would be a tree that
    /// changed what it costs to fell.
    pub fn advance(&mut self, seconds: f64) {
        self.elapsed += seconds.max(0.0);
    }

    /// This clock moved on by `seconds` and pulled towards `theirs`, the
    /// server's time at the end of the same step. For every frame, not only
    /// the one a message lands on. It slows rather than going back, see
    /// [`WorldTime::advance`], and never overshoots.
    pub fn slewed(mut self, theirs: WorldTime, seconds: f64) -> WorldTime {
        let seconds = seconds.max(0.0);
        let gap = theirs.elapsed - (self.elapsed + seconds);
        if gap.abs() > SNAP {
            return theirs;
        }
        self.advance(seconds + gap * (SLEW * seconds).min(1.0));
        self
    }

    /// Growing weather passed since the epoch, in days of it, to the second:
    /// for drawing the year. What grows is measured by
    /// [`WorldTime::grown_today`].
    pub fn grown(self) -> f32 {
        growth_days(self.days())
    }

    /// The same, counted only to the last midnight: two slewed clocks agree
    /// on a whole day and not on a fraction, so a tree is one stage on both
    /// ends.
    pub fn grown_today(self) -> f32 {
        growth_days(self.day() as f64)
    }

    /// Whether it is after dark. See [`is_night`].
    pub fn is_night(self) -> bool {
        is_night(self.clock())
    }
}

/// How much growing a day of the year is worth, from nought to one: most in
/// late spring, none in winter.
#[rustfmt::skip]
const GROWTH_RATE: [f32; DAYS_IN_YEAR as usize] = [
    // Spring.
    0.80, 1.00, 1.00,
    // Summer.
    1.00, 0.80, 0.50,
    // Autumn.
    0.30, 0.10, 0.00,
    // Winter.
    0.00, 0.00, 0.00,
];

/// Days of growing weather in one year. Less than a year, which is the point.
pub fn growth_days_in_year() -> f32 {
    GROWTH_RATE.iter().sum()
}

/// Growing weather in the days before `day_of_year`, within that year.
fn grown_by(day_of_year: u32) -> f32 {
    GROWTH_RATE[..(day_of_year as usize).min(GROWTH_RATE.len())]
        .iter()
        .sum()
}

/// Growing weather since the epoch, in days of it, at `days` days old.
///
/// Monotone and continuous: a partial day is worth its own day's rate, so the
/// figure never steps.
pub fn growth_days(days: f64) -> f32 {
    let days = days.max(0.0);
    let whole = days.floor();
    let within = (days - whole) as f32;
    let day = whole as u32;
    let years = day / DAYS_IN_YEAR;
    let day_of_year = day % DAYS_IN_YEAR;

    years as f32 * growth_days_in_year()
        + grown_by(day_of_year)
        + GROWTH_RATE[day_of_year as usize] * within
}

/// Which quarter of the year a fraction of it falls in.
///
/// For naming only; nothing in the world switches on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quarter {
    /// The growing season opens.
    Spring,
    /// Full leaf.
    Summer,
    /// The turn, and the fall.
    Autumn,
    /// Bare, and nothing grows.
    Winter,
}

impl Quarter {
    /// The quarter a fraction of the year falls in.
    pub fn at(through: f32) -> Self {
        match (through.rem_euclid(1.0) * SEASONS as f32) as u32 {
            0 => Self::Spring,
            1 => Self::Summer,
            2 => Self::Autumn,
            _ => Self::Winter,
        }
    }

    /// Title case, for a readout.
    pub fn name(self) -> &'static str {
        match self {
            Self::Spring => "Spring",
            Self::Summer => "Summer",
            Self::Autumn => "Autumn",
            Self::Winter => "Winter",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seasons_divide_the_year() {
        assert_eq!(
            DAYS_IN_YEAR % SEASONS,
            0,
            "{DAYS_IN_YEAR} days does not divide into {SEASONS} seasons"
        );
    }

    #[test]
    fn a_day_of_seconds_is_a_day() {
        let mut time = WorldTime { elapsed: 0.0 };
        assert_eq!(time.day(), 0);
        time.advance(DAY_SECONDS);
        assert_eq!(time.day(), 1);
        assert_eq!(time.day_of_year(), 1);
        assert_eq!(time.year(), 1);
        time.advance(DAY_SECONDS * DAYS_IN_YEAR as f64);
        assert_eq!(time.year(), 2);
    }

    #[test]
    fn night_is_the_stretch_either_side_of_midnight() {
        assert!(is_night(0.0), "midnight is daytime");
        assert!(is_night(NIGHT_FALLS));
        assert!(is_night(0.95));
        assert!(!is_night(DAWN_BREAKS), "the sun is up and nothing woke");
        assert!(!is_night(0.5), "noon is night");
        const {
            assert!(
                DAWN_BREAKS < NIGHT_FALLS,
                "the night swallowed the day whole"
            )
        };
    }

    #[test]
    fn a_clock_knows_its_own_hour() {
        assert!(WorldTime::from_days(3.0).is_night(), "midnight is daytime");
        assert!(!WorldTime::from_days(3.5).is_night(), "noon is night");
    }

    #[test]
    fn the_clock_reads_noon_at_noon() {
        let time = WorldTime::from_days(3.5);
        assert!((time.clock() - 0.5).abs() < 1e-5, "{}", time.clock());
    }

    /// The whole reason for one counter: the year must not step where the day
    /// does.
    #[test]
    fn the_year_does_not_lurch() {
        let mut worst = 0.0f32;
        let steps = DAYS_IN_YEAR * 240;
        let mut previous = WorldTime::from_days(0.0).through_year();
        for step in 1..=steps {
            let now = WorldTime::from_days(step as f64 / 240.0).through_year();
            worst = worst.max((now - previous).rem_euclid(1.0));
            previous = now;
        }
        assert!(worst < 0.01, "the year jumped by {worst} in one step");
    }

    /// Steps a client at 60fps against a server running at a second a second,
    /// and says how long until they agree to within `close` seconds.
    fn settles(mut ours: WorldTime, mut theirs: WorldTime, close: f64) -> Option<f64> {
        let frame = 1.0 / 60.0;
        for step in 1..=(60 * 120) {
            theirs.advance(frame);
            let was = ours.elapsed;
            ours = ours.slewed(theirs, frame);
            assert!(ours.elapsed >= was, "the clock went back");
            if (theirs.elapsed - ours.elapsed).abs() < close {
                return Some(step as f64 * frame);
            }
        }
        None
    }

    #[test]
    fn a_client_behind_catches_up_within_seconds() {
        let theirs = WorldTime::from_days(4.0);
        let ours = WorldTime {
            elapsed: theirs.elapsed - 30.0,
        };
        let took = settles(ours, theirs, 0.1).expect("never caught up");
        assert!(took < 30.0, "took {took}s to close 30s");
    }

    #[test]
    fn a_client_ahead_is_held_until_the_server_catches_up() {
        let theirs = WorldTime::from_days(4.0);
        let ours = WorldTime {
            elapsed: theirs.elapsed + 30.0,
        };
        let took = settles(ours, theirs, 0.1).expect("never fell back");
        // Mostly standing still: it can only give time back by waiting.
        assert!(took < 45.0, "took {took}s to give back 30s");
    }

    #[test]
    fn a_client_behind_never_overshoots() {
        let theirs = WorldTime::from_days(4.0);
        let ours = WorldTime {
            elapsed: theirs.elapsed - 100.0,
        };
        assert!(ours.slewed(theirs, 10.0).elapsed <= theirs.elapsed);
    }

    #[test]
    fn a_client_a_long_way_out_is_set_rather_than_slewed() {
        let theirs = WorldTime::from_days(4.0);
        for off in [SNAP * 2.0, -SNAP * 2.0] {
            let ours = WorldTime {
                elapsed: theirs.elapsed + off,
            };
            assert_eq!(ours.slewed(theirs, 1.0 / 60.0), theirs);
        }
    }

    #[test]
    fn a_client_in_step_runs_at_a_second_a_second() {
        let mut theirs = WorldTime::from_days(4.0);
        let ours = theirs;
        theirs.advance(0.5);
        assert_eq!(ours.slewed(theirs, 0.5), theirs);
    }

    #[test]
    fn the_seasons_come_round_in_order() {
        assert_eq!(Quarter::at(0.0), Quarter::Spring);
        assert_eq!(Quarter::at(0.3), Quarter::Summer);
        assert_eq!(Quarter::at(0.6), Quarter::Autumn);
        assert_eq!(Quarter::at(0.9), Quarter::Winter);
        assert_eq!(Quarter::at(0.999), Quarter::Winter);
    }

    /// The property the whole derived design rests on: two clocks that do not
    /// agree to the second still answer the same about how much has grown, so
    /// long as they are in the same day.
    #[test]
    fn two_clocks_in_one_day_have_grown_the_same() {
        let morning = WorldTime::from_days(5.05);
        let evening = WorldTime::from_days(5.95);
        assert_eq!(morning.grown_today(), evening.grown_today());
        assert_ne!(
            morning.grown_today(),
            WorldTime::from_days(6.05).grown_today(),
            "a new day was worth no growing"
        );
        assert!(
            morning.grown() != evening.grown(),
            "the continuous figure stopped being continuous"
        );
    }

    #[test]
    fn nothing_grows_in_winter() {
        let winter = WorldTime::from_days((DAYS_IN_YEAR - 2) as f64);
        let later = WorldTime::from_days((DAYS_IN_YEAR - 1) as f64);
        assert_eq!(
            winter.grown(),
            later.grown(),
            "a winter day was worth growing"
        );
        assert_eq!(Quarter::at(winter.through_year()), Quarter::Winter);
    }

    #[test]
    fn a_year_of_growing_is_less_than_a_year() {
        let gain = growth_days_in_year();
        assert!(
            (1.0..DAYS_IN_YEAR as f32).contains(&gain),
            "a year grew {gain} days' worth"
        );
    }

    #[test]
    fn growing_never_goes_backwards() {
        let mut previous = 0.0;
        for step in 0..(DAYS_IN_YEAR * 3 * 24) {
            let now = growth_days(step as f64 / 24.0);
            assert!(now >= previous, "{now} after {previous}");
            previous = now;
        }
    }

    /// Whole years have to land on the same figure the daily sum does, or a
    /// tree's age would depend on how the question was asked.
    #[test]
    fn a_year_of_days_is_a_year_of_growing() {
        let by_day: f32 = grown_by(DAYS_IN_YEAR - 1) + GROWTH_RATE[DAYS_IN_YEAR as usize - 1];
        assert!(
            (by_day - growth_days_in_year()).abs() < 1e-5,
            "{by_day} against {}",
            growth_days_in_year()
        );
        assert!(
            (growth_days(DAYS_IN_YEAR as f64) - growth_days_in_year()).abs() < 1e-5,
            "a year's worth is not a year's worth"
        );
    }
}
