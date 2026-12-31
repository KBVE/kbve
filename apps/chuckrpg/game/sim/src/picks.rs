//! What grows wild in the valley and has been picked, for all alike.

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;

use crate::dungeon::{Kind, Mark};
use crate::rows::WILD_PLANT_RESPAWN_TIME_SECS;
use crate::zone::{PlayerId, TICK_HZ};

/// How long a stem takes to put up another, seconds.
pub const GROWS: u64 = WILD_PLANT_RESPAWN_TIME_SECS as u64;
/// The same of a berry bush of the woods: `BARE` in src/forage.ts.
pub const BEARS: u64 = 720;
/// How far from one who picks it may stand, metres: a patch is named by its middle.
const NEAR: f32 = 6.0;
/// How many are kept, of all and of one player, as pages name them.
const MOST: usize = 2048;
const EACH: usize = 512;
/// How far apart the valley's own flowers are, metres: `SPOT` in src/flowers.ts.
const SPOT: f32 = 0.42;

const NAMED: &str = "pick ";

struct Picked {
    until: u64,
    by: PlayerId,
}

/// What is bare, by the page's name for it.
#[derive(Resource, Default)]
pub struct Picks(BTreeMap<String, Picked>);

/// Where one is: `p<x>,<z>/<plant>.<stem>` of a patch, `s<x>,<z>` of the
/// valley's own flowers by its spot, or `b<x>,<z>` of its bushes. A number has
/// one way to be written, or each other way would be another plant.
fn place(name: &str) -> Option<(f32, f32)> {
    if let Some(spot) = name.strip_prefix(['s', 'b']) {
        let (x, z) = spot.split_once(',')?;
        let (x, z): (i32, i32) = (x.parse().ok()?, z.parse().ok()?);
        return (format!("{x},{z}") == spot).then_some((x as f32 * SPOT, z as f32 * SPOT));
    }
    let rest = name.strip_prefix('p')?;
    let (patch, stem) = rest.split_once('/')?;
    let (x, z) = patch.split_once(',')?;
    let (plant, stem) = stem.split_once('.')?;
    let (x, z): (f64, f64) = (x.parse().ok()?, z.parse().ok()?);
    let (plant, stem): (u8, u8) = (plant.parse().ok()?, stem.parse().ok()?);
    // Patches are set out in tenths of a metre.
    let tenths = |v: f64| v.is_finite() && (v * 10.0 - (v * 10.0).round()).abs() < 1e-6;
    (tenths(x) && tenths(z) && format!("{x},{z}/{plant}.{stem}") == rest)
        .then_some((x as f32, z as f32))
}

/// Whether what is asked for grows wild, rather than lies in a house.
pub fn named(id: &str) -> bool {
    id.starts_with(NAMED)
}

fn told(name: &str, until: u64, tick: u64) -> Mark {
    let left = until.saturating_sub(tick).div_ceil(TICK_HZ.into());
    Mark {
        id: format!("{NAMED}{name}"),
        kind: Kind::Worked,
        value: left.try_into().unwrap_or(0),
        at: None,
    }
}

impl Picks {
    /// `by`, who stands at `foot`, has picked one. Gives how it then is, if it
    /// was there to pick.
    pub fn pick(&mut self, by: PlayerId, foot: [f32; 3], id: &str, tick: u64) -> Option<Mark> {
        let name = id.strip_prefix(NAMED)?;
        let (x, z) = place(name)?;
        if (x - foot[0]).hypot(z - foot[2]) > NEAR {
            return None;
        }
        self.0.retain(|_, p| p.until > tick);
        if self.0.contains_key(name) {
            return None;
        }
        // Nobody can have what others picked forgotten by picking more.
        let own = self.0.values().filter(|p| p.by == by).count() >= EACH;
        if own || self.0.len() >= MOST {
            let all = self.0.iter().filter(|(_, p)| !own || p.by == by);
            let oldest = all.min_by_key(|(_, p)| p.until);
            let oldest = oldest.map(|(name, _)| name.clone())?;
            self.0.remove(&oldest);
        }
        let long = if name.starts_with('b') { BEARS } else { GROWS };
        let until = tick + long * u64::from(TICK_HZ);
        self.0.insert(name.to_owned(), Picked { until, by });
        Some(told(name, until, tick))
    }

    /// All that are bare, and for how many seconds yet.
    pub fn all(&self, tick: u64) -> impl Iterator<Item = Mark> {
        let left = self.0.iter().filter(move |(_, p)| p.until > tick);
        left.map(move |(name, p)| told(name, p.until, tick))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fruit_is_picked_once_by_who_stands_at_it_until_another_has_grown() {
        let mut picks = Picks::default();
        let second = u64::from(TICK_HZ);
        let (id, by) = ("pick p9.1,86.4/0.3", [9.0, 2.0, 85.0]);
        assert_eq!(picks.pick(1, [0.0, 0.0, 40.0], id, 0), None);
        let made = picks.pick(1, by, id, 0).unwrap();
        assert_eq!((made.id.as_str(), made.value), (id, GROWS as i32));
        assert_eq!(picks.pick(1, by, id, second), None);
        assert!(picks.pick(1, by, "pick p9.1,86.4/0.4", second).is_some());
        assert_eq!(picks.all(GROWS * second).count(), 1);
        assert!(picks.pick(1, by, id, GROWS * second).is_some());
    }

    #[test]
    fn a_flower_of_the_valley_has_one_name_and_nonsense_has_none() {
        let mut picks = Picks::default();
        let by = [4.2, 0.0, -8.4];
        assert!(picks.pick(1, by, "pick s10,-20", 0).is_some());
        let bush = picks.pick(1, by, "pick b10,-20", 0).unwrap();
        assert_eq!(bush.value, BEARS as i32);
        for id in [
            "pick s10,-20",
            "pick s+10,-20",
            "pick s010,-20",
            "pick s10",
            "pick p4.2,-8.4",
            "pick p4.2,-8.4/0.x",
            "pick pNaN,1/0.0",
            "pick p4.20,-8.4/0.0",
            "pick p4.21,-8.4/0.0",
            "pick p4.2,-8.4/00.0",
            "pick ",
        ] {
            assert_eq!(picks.pick(1, by, id, 1), None, "{id}");
        }
    }

    #[test]
    fn who_picks_more_than_anyone_could_loses_their_own_first() {
        let mut picks = Picks::default();
        let by = [0.0, 0.0, 0.0];
        assert!(picks.pick(1, by, "pick p-1.5,2/0.0", 0).is_some());
        for k in 0..EACH as i32 + 40 {
            let (kind, k) = (["s", "b"][k as usize % 2], k / 2);
            let id = format!("pick {kind}{},{}", k % 17 - 8, k / 17 - 8);
            picks.pick(2, by, &id, 1).unwrap();
        }
        assert_eq!(picks.all(2).count(), EACH + 1);
        assert_eq!(picks.pick(1, by, "pick p-1.5,2/0.0", 2), None);
    }
}
