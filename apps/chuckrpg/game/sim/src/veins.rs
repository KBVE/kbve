//! The veins of ore in the valley that are worked out, for all alike.

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;

use crate::dungeon::{Kind, Mark};
use crate::rows::ORE_SEAM_RESPAWN_TIME_SECS;
use crate::zone::TICK_HZ;

/// How long one is rubble, seconds.
pub const GONE: u64 = ORE_SEAM_RESPAWN_TIME_SECS as u64;
/// How far from the middle of one its miner may stand, metres.
const NEAR: f32 = 6.0;
/// How many are kept: far more than there are, as pages name them.
const MOST: usize = 256;

const NAMED: &str = "vein ";

/// Until which tick each is rubble, by where it is in whole metres.
#[derive(Resource, Default)]
pub struct Veins(BTreeMap<(i32, i32), u64>);

fn read(id: &str) -> Option<(i32, i32)> {
    let (x, z) = id.strip_prefix(NAMED)?.split_once(',')?;
    Some((x.parse().ok()?, z.parse().ok()?))
}

pub fn named(id: &str) -> bool {
    id.starts_with(NAMED)
}

fn told((x, z): (i32, i32), until: u64, tick: u64) -> Mark {
    Mark {
        id: format!("{NAMED}{x},{z}"),
        kind: Kind::Worked,
        value: until
            .saturating_sub(tick)
            .div_ceil(TICK_HZ.into())
            .try_into()
            .unwrap_or(0),
        at: None,
    }
}

impl Veins {
    /// One who stands at `foot` has worked one out. Gives how it then is, if it
    /// was whole.
    pub fn work(&mut self, foot: [f32; 3], id: &str, tick: u64) -> Option<Mark> {
        let at = read(id)?;
        if (at.0 as f32 - foot[0]).hypot(at.1 as f32 - foot[2]) > NEAR {
            return None;
        }
        self.0.retain(|_, until| *until > tick);
        if self.0.contains_key(&at) {
            return None;
        }
        if self.0.len() >= MOST {
            let oldest = self.0.iter().min_by_key(|(_, until)| **until);
            let oldest = oldest.map(|(&at, _)| at)?;
            self.0.remove(&oldest);
        }
        let until = tick + GONE * u64::from(TICK_HZ);
        self.0.insert(at, until);
        Some(told(at, until, tick))
    }

    /// All that are rubble, and for how many seconds yet.
    pub fn all(&self, tick: u64) -> impl Iterator<Item = Mark> {
        let left = self.0.iter().filter(move |(_, until)| **until > tick);
        left.map(move |(&at, &until)| told(at, until, tick))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_worked_out_once_by_who_stands_at_it_until_it_is_whole_again() {
        let mut veins = Veins::default();
        let second = u64::from(TICK_HZ);
        let id = "vein -12,40";
        assert_eq!(veins.work([0.0, 0.0, 40.0], id, 0), None);
        assert_eq!(veins.work([-12.0, 0.0, 40.0], "vein x,40", 0), None);
        let made = veins.work([-10.0, 3.0, 41.0], id, 0).unwrap();
        assert_eq!((made.id.as_str(), made.value), (id, 720));
        assert_eq!(veins.work([-10.0, 3.0, 41.0], id, second), None);
        assert_eq!(veins.all(20 * second).next().unwrap().value, 700);
        assert_eq!(veins.all(GONE * second).count(), 0);
        assert!(veins.work([-10.0, 3.0, 41.0], id, GONE * second).is_some());
    }

    #[test]
    fn made_up_ones_do_not_keep_a_real_one_from_being_told_of() {
        let mut veins = Veins::default();
        for x in 0..MOST as i32 {
            let id = format!("vein {x},0");
            assert!(veins.work([x as f32, 0.0, 0.0], &id, x as u64).is_some());
        }
        assert!(veins.work([0.0, 0.0, 40.0], "vein 0,40", 999).is_some());
        assert_eq!(veins.all(999).count(), MOST);
    }
}
