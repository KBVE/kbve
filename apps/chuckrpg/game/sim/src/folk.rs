//! Those of the village who are not about their day: how hurt each is, whether
//! they lie struck down or keep their bed, and where one in danger is.

use bevy_ecs::prelude::*;

use crate::creature::{CreatureState, Does, Kind};
use crate::foe::{FoeState, Named, REACH, SILENT, Stood};
use crate::zone::{PlayerId, TICK_HZ};

/// The number of the first, and how many `FOLK` of `src/folk.ts` has.
pub const FIRST: u32 = 1000;
pub const MANY: u32 = 24;
/// What one takes until they go down; the page tells its blows as shares of it.
pub const VIGOUR: f32 = 40.0;

/// As `src/systems/folk.ts` has them, seconds: how long after a blow one begins
/// to mend, how long that takes, and how long one lies where they fell.
const CALMS: u64 = 10;
const HEALS: f32 = 240.0;
const LIES: u64 = 15;
/// As `src/clock.ts` and `src/folk.ts` have them: how long a day is, in seconds,
/// the hour a zone begins at, the one they are about again, and how many hours
/// they lie in at least.
pub const DAY: f64 = 1440.0;
const MORNING: f64 = 8.4;
const MENDED: f64 = 5.0;
const LAID_UP: f64 = 6.0;

const HOUR: f64 = DAY / 24.0 * TICK_HZ as f64;

pub(crate) fn hour(tick: u64) -> f64 {
    MORNING + tick as f64 / HOUR
}

/// The tick at which it is `hour`, counted on from the first midnight.
pub(crate) fn at(hour: f64) -> u64 {
    ((hour - MORNING) * HOUR).ceil().max(0.0) as u64
}

/// The tick at which one struck down at `tick` is well.
fn well(tick: u64) -> u64 {
    let until = ((hour(tick) + LAID_UP - MENDED) / 24.0).ceil() * 24.0 + MENDED;
    at(until)
}

#[derive(Clone, Copy, Debug)]
struct Ail {
    now: f32,
    struck: u64,
    /// Until when they are laid up, if they are down.
    until: Option<u64>,
    begun: u32,
    /// Where whoever struck them last stood: the zone has no days of theirs.
    by: [f32; 3],
}

/// One who runs or fights, as the page that moves them tells.
#[derive(Clone, Copy, Debug)]
struct Roused {
    by: PlayerId,
    at: Stood,
    heard: u64,
}

/// What `ZoneFoe` has for one of the village: their id before their place in
/// `FOLK`, and their kind.
const NAMED: &str = "folk ";
const KIND: &str = "villager";

fn numbered(id: &str) -> Option<usize> {
    let n = id.strip_prefix(NAMED)?.parse().ok()?;
    (n < MANY as usize).then_some(n)
}

/// Whether an id is one of the village's, and not a foe's.
pub fn is(id: &str) -> bool {
    id.starts_with(NAMED)
}

#[derive(Resource, Default)]
pub struct Folk {
    ails: [Option<Ail>; MANY as usize],
    roused: [Option<Roused>; MANY as usize],
}

impl Folk {
    /// Takes from one's health. Returns whether there was anything to take.
    pub fn strike(&mut self, id: u32, by: [f32; 3], harm: f32, tick: u64) -> bool {
        let one = id.checked_sub(FIRST).map(|i| i as usize);
        let Some(one) = one.and_then(|i| self.ails.get_mut(i)) else {
            return false;
        };
        if !harm.is_finite() || harm <= 0.0 || one.is_some_and(|a| a.until.is_some()) {
            return false;
        }
        let was = one.map_or((VIGOUR, 0), |a| (a.now, a.begun));
        let now = (was.0 - harm).max(0.0);
        *one = Some(Ail {
            now,
            struck: tick,
            until: (now <= 0.0).then(|| well(tick)),
            begun: was.1.wrapping_add(1),
            by,
        });
        true
    }

    /// Takes in those in danger whom a player's page moves; whom it no longer
    /// speaks of is about their day. Gives those it was theirs to move.
    pub fn lead(
        &mut self,
        (by, foot): (PlayerId, [f32; 3]),
        told: Vec<(Named, Stood)>,
        tick: u64,
    ) -> Vec<String> {
        let mut theirs = [false; MANY as usize];
        for (name, at) in told {
            let Some(n) = numbered(&name.id) else {
                continue;
            };
            let free = self.roused[n].is_none_or(|r| r.by == by);
            let down = self.ails[n].is_some_and(|a| a.until.is_some());
            if free && !down && at.sound() && at.far(foot, false) <= REACH {
                theirs[n] = true;
                self.roused[n] = Some(Roused {
                    by,
                    at,
                    heard: tick,
                });
            }
        }
        for (one, still) in self.roused.iter_mut().zip(theirs) {
            if !still && one.is_some_and(|r| r.by == by) {
                *one = None;
            }
        }
        (0..theirs.len())
            .filter(|&n| theirs[n])
            .map(|n| format!("{NAMED}{n}"))
            .collect()
    }

    /// Those in danger whom any of `eyes` is near.
    pub fn roused(&self, eyes: &[([f32; 3], bool)]) -> impl Iterator<Item = FoeState> {
        self.roused.iter().enumerate().filter_map(|(n, one)| {
            let Roused { by, at, .. } = (*one)?;
            let near = |&(foot, below)| at.shows(foot, below);
            eyes.iter().any(near).then(|| FoeState {
                id: format!("{NAMED}{n}"),
                kind: KIND.into(),
                led_by: Some(by),
                at,
            })
        })
    }

    /// Where each of those in danger is, by their creature's id.
    pub(crate) fn afoot(&self) -> impl Iterator<Item = (u32, [f32; 3])> {
        (FIRST..)
            .zip(&self.roused)
            .filter_map(|(id, one)| Some((id, (*one)?.at.foot)))
    }

    pub(crate) fn mend(&mut self, tick: u64) {
        for (one, ail) in self.roused.iter_mut().zip(&self.ails) {
            let down = ail.is_some_and(|a| a.until.is_some());
            if down || one.is_some_and(|r| tick > r.heard + SILENT) {
                *one = None;
            }
        }
        for one in &mut self.ails {
            let Some(ail) = one else { continue };
            let whole = match ail.until {
                Some(until) => tick >= until,
                None => {
                    if tick >= ail.struck + CALMS * u64::from(TICK_HZ) {
                        ail.now += VIGOUR / (HEALS * TICK_HZ as f32);
                    }
                    ail.now >= VIGOUR
                }
            };
            if whole {
                *one = None;
            }
        }
    }

    /// Everyone who is hurt, in the order of their numbers.
    pub fn seen(&self, tick: u64) -> impl Iterator<Item = CreatureState> {
        (FIRST..).zip(&self.ails).filter_map(move |(id, one)| {
            let ail = (*one)?;
            let does = match ail.until {
                None => Does::Idle,
                Some(_) if tick < ail.struck + LIES * u64::from(TICK_HZ) => Does::Down,
                Some(_) => Does::Abed,
            };
            Some(CreatureState {
                id,
                kind: Kind::Villager,
                foot: ail.by,
                yaw: 0.0,
                left: ail.now / VIGOUR,
                does,
                begun: ail.begun,
                after: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: [f32; 3] = [1.0, 2.0, 3.0];
    const SMITH: u32 = FIRST + 1;

    fn told(folk: &Folk, tick: u64) -> Vec<(u32, Does, f32)> {
        folk.seen(tick).map(|c| (c.id, c.does, c.left)).collect()
    }

    #[test]
    fn blows_add_up_and_one_mends_once_it_is_calm() {
        let mut folk = Folk::default();
        assert!(folk.strike(SMITH, AT, 10.0, 0));
        assert!(folk.strike(SMITH, AT, 10.0, 5));
        assert_eq!(told(&folk, 5), [(SMITH, Does::Idle, 0.5)]);
        let calm = 5 + CALMS * u64::from(TICK_HZ);
        folk.mend(calm - 1);
        assert_eq!(told(&folk, calm)[0].2, 0.5);
        for tick in calm..calm + 60 * u64::from(TICK_HZ) {
            folk.mend(tick);
        }
        assert!((told(&folk, calm)[0].2 - 0.75).abs() < 0.01);
        for tick in 0..61 * u64::from(TICK_HZ) {
            folk.mend(calm + 9999 + tick);
        }
        assert!(told(&folk, calm).is_empty());
    }

    #[test]
    fn one_struck_down_lies_and_is_abed_until_five_the_next_morning() {
        let mut folk = Folk::default();
        assert!(folk.strike(SMITH, AT, VIGOUR, 100));
        assert!(!folk.strike(SMITH, AT, VIGOUR, 101));
        assert_eq!(told(&folk, 110), [(SMITH, Does::Down, 0.0)]);
        let later = 100 + LIES * u64::from(TICK_HZ);
        assert_eq!(told(&folk, later), [(SMITH, Does::Abed, 0.0)]);
        let until = well(100);
        assert!((hour(until) - 29.0).abs() < 0.01, "{}", hour(until));
        folk.mend(until - 1);
        assert_eq!(told(&folk, until).len(), 1);
        folk.mend(until);
        assert!(told(&folk, until).is_empty());
    }

    #[test]
    fn nobody_is_well_in_less_than_six_hours_or_more_than_thirty() {
        for tick in (0..2 * 24 * HOUR as u64).step_by(777) {
            let laid = hour(well(tick)) - hour(tick);
            assert!((5.99..=30.01).contains(&laid), "{laid}");
        }
    }

    fn runs(n: u32, x: f32) -> (Named, Stood) {
        let name = Named {
            id: format!("{NAMED}{n}"),
            kind: KIND.into(),
        };
        let at = Stood {
            foot: [x, 0.0, 0.0],
            yaw: 0.0,
            pitch: 0.0,
            below: false,
        };
        (name, at)
    }

    #[test]
    fn one_page_moves_one_in_danger_until_it_lets_go_or_they_fall() {
        let mut folk = Folk::default();
        let here = [([0.0; 3], false)];
        let whose = |folk: &Folk| -> Vec<_> {
            folk.roused(&here)
                .map(|f| (f.led_by, f.at.foot[0]))
                .collect()
        };
        assert_eq!(folk.lead((1, [0.0; 3]), vec![runs(1, 5.0)], 0), ["folk 1"]);
        assert!(folk.lead((2, [0.0; 3]), vec![runs(1, 9.0)], 1).is_empty());
        assert_eq!(whose(&folk), [(Some(1), 5.0)]);
        folk.lead((1, [0.0; 3]), vec![], 2);
        assert_eq!(folk.lead((2, [0.0; 3]), vec![runs(1, 9.0)], 3).len(), 1);
        assert_eq!(whose(&folk), [(Some(2), 9.0)]);
        folk.mend(3 + SILENT);
        assert_eq!(whose(&folk).len(), 1);
        folk.mend(4 + SILENT);
        assert!(whose(&folk).is_empty());
        folk.lead((2, [0.0; 3]), vec![runs(1, 9.0)], 50);
        assert!(folk.strike(SMITH, AT, VIGOUR, 50));
        folk.mend(51);
        assert!(whose(&folk).is_empty());
        assert!(folk.lead((2, [0.0; 3]), vec![runs(1, 9.0)], 52).is_empty());
    }

    #[test]
    fn nobody_moves_one_there_is_not_or_from_afar() {
        let mut folk = Folk::default();
        let far = runs(1, REACH + 1.0);
        let none = runs(1, f32::NAN);
        assert!(
            folk.lead((1, [0.0; 3]), vec![runs(MANY, 1.0), far, none], 0)
                .is_empty()
        );
    }

    #[test]
    fn only_those_there_are_can_be_struck() {
        let mut folk = Folk::default();
        for id in [0, FIRST - 1, FIRST + MANY, u32::MAX] {
            assert!(!folk.strike(id, AT, 5.0, 0));
        }
        for harm in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(!folk.strike(SMITH, AT, harm, 0));
        }
        assert!(told(&folk, 0).is_empty());
    }
}
