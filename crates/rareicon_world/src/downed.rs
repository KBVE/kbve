//! A body with a band -- a party, a squad -- that runs out of health goes
//! down rather than dying, as one rule both ends keep. A downed body dies if
//! it is struck again, if its whole band is down, or once it has bled out;
//! somebody of its band standing over it long enough gets it up.

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;

use crate::clock::WorldTime;
use crate::sheet::SCALE;

/// Seconds a body lies on the ground before it dies there.
pub const BLEEDS_OUT: f32 = 20.0;

/// How near a helper has to stand to lift a body, in world units.
pub const LIFT_REACH: f32 = 20.0;

/// Seconds a helper has to stand over a body to get it up.
pub const LIFTS_IN: f32 = 1.2;

/// The share of the whole pool a body is lifted back to.
pub const HELPED_UP: f32 = 0.25;

/// How near a foe may come to a body on the ground before a band-mate beside
/// it shoulders it and carries it off, in world units: four tiles.
pub const UNSAFE_WITHIN: f32 = 64.0;

/// How far from every foe a carried body has to be before it is set down to
/// be tended, in world units: ten tiles.
pub const SAFE_PAST: f32 = 160.0;

/// The share of a walk a body carrying another keeps to.
pub const CARRIED_AT: f32 = 0.5;

/// Seconds a body is carried at the most before it is set down wherever that
/// is: a carrier with nowhere safer to go stops and tends rather than
/// wandering.
pub const CARRIED_FOR: f32 = 8.0;

/// Whether a body on the ground with its nearest foe `nearest` away is
/// carried off, and whether a carried body that far from one is set down.
pub fn unsafe_at(nearest: Option<f32>) -> bool {
    nearest.is_some_and(|apart| apart <= UNSAFE_WITHIN)
}

/// See [`unsafe_at`].
pub fn safe_at(nearest: Option<f32>) -> bool {
    nearest.is_none_or(|apart| apart >= SAFE_PAST)
}

/// What a body that goes down is left with, in tenths: one whole point, so it
/// is not the nought that means dead.
pub const DOWN_AT: u32 = SCALE;

/// Only a body with somebody to come for it goes down -- the party offline,
/// and online a party, a squad or a warship's stick; a body already down
/// dies instead.
pub fn goes_down(banded: bool, already: bool) -> bool {
    banded && !already
}

/// A body on the ground. Replicated, so a client draws the fall and the time
/// left that the server is counting. All it carries is when it bleeds out on
/// the world's clock, which nothing changes while it lies there: it is sent
/// once when it goes down, not every tick it bleeds.
#[cfg_attr(feature = "bevy", derive(Component, bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Downed {
    /// The world's seconds at which it bleeds out.
    pub until: f64,
}

impl Downed {
    /// A body going down at `now`.
    pub fn at(now: WorldTime) -> Downed {
        Downed {
            until: now.elapsed + f64::from(BLEEDS_OUT),
        }
    }

    /// The share of [`BLEEDS_OUT`] still to run at `now`, from one down to
    /// nought.
    pub fn left(&self, now: WorldTime) -> f32 {
        ((self.until - now.elapsed) as f32 / BLEEDS_OUT).clamp(0.0, 1.0)
    }

    /// Whether it has bled out by `now`.
    pub fn bled_out(&self, now: WorldTime) -> bool {
        now.elapsed >= self.until
    }

    /// What a body of `most` gets back on being lifted, in its own units.
    pub fn helped_up(most: u32) -> u32 {
        (most as f32 * HELPED_UP).ceil() as u32
    }

    /// What a body of `most` gets back on a band-mate pouring a drink into it
    /// that restores `restored`: up at once, and never with less than standing
    /// over it would have given.
    pub fn given_a_drink(most: u32, restored: u32) -> u32 {
        Downed::helped_up(most).max(DOWN_AT + restored).min(most)
    }
}

/// Seconds a helper has stood over a body on the ground; back to nought when
/// they step away, so a rescue is done in one go. Kept where the lifting is
/// done and never sent: a client draws the body down until it is up.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Lifting(pub f32);

impl Lifting {
    /// Runs a lift on by `step` seconds while a helper is in reach, and starts
    /// it over when none is; true on the step it is done.
    pub fn lift(&mut self, step: f32, reached: bool) -> bool {
        if !reached {
            self.0 = 0.0;
            return false;
        }
        let was = self.0;
        self.0 += step;
        was < LIFTS_IN && self.0 >= LIFTS_IN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_is_carried_off_from_a_foe_close_by_and_set_down_well_clear() {
        assert!(unsafe_at(Some(UNSAFE_WITHIN * 0.5)));
        assert!(!unsafe_at(Some(UNSAFE_WITHIN * 2.0)));
        assert!(!unsafe_at(None));
        assert!(!safe_at(Some(UNSAFE_WITHIN)), "set down within reach of it");
        assert!(safe_at(Some(SAFE_PAST)));
        assert!(safe_at(None));
    }

    #[test]
    fn a_drink_gets_a_body_up_with_at_least_a_lift() {
        assert_eq!(Downed::given_a_drink(1000, 0), Downed::helped_up(1000));
        assert_eq!(Downed::given_a_drink(1000, 500), DOWN_AT + 500);
        assert_eq!(Downed::given_a_drink(100, 5000), 100, "past whole");
    }

    #[test]
    fn a_body_bleeds_out_on_time() {
        let fell = WorldTime { elapsed: 500.0 };
        let down = Downed::at(fell);
        assert_eq!(down.left(fell), 1.0);
        let half = WorldTime {
            elapsed: 500.0 + f64::from(BLEEDS_OUT) / 2.0,
        };
        assert!((down.left(half) - 0.5).abs() < 1e-4);
        assert!(!down.bled_out(half));
        let out = WorldTime {
            elapsed: 500.0 + f64::from(BLEEDS_OUT),
        };
        assert!(down.bled_out(out));
    }

    #[test]
    fn a_lift_is_done_in_one_go() {
        let mut lifting = Lifting::default();
        assert!(!lifting.lift(LIFTS_IN * 0.9, true));
        assert!(!lifting.lift(0.1, false), "a lift with nobody there");
        assert!(
            !lifting.lift(LIFTS_IN * 0.9, true),
            "a lift carried on after a step away"
        );
        assert!(lifting.lift(LIFTS_IN * 0.2, true));
        assert_eq!(Downed::helped_up(450), 113);
    }

    #[test]
    fn going_down_is_for_the_party_and_not_for_the_fallen() {
        assert!(goes_down(true, false));
        assert!(!goes_down(true, true));
        assert!(!goes_down(false, false));
    }
}
