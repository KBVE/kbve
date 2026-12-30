//! What a farm grows: each `docs/itemdb` row with a `crop` block is a plant a
//! field can be sown with. How far a sown field has grown is worked out from
//! when it was sown and the year's growing weather ([`clock::growth_days`]),
//! the same on every end, so nothing about it need be sent but when it was
//! sown. See `docs/plans/rareicon-farming`.

use once_cell::race::OnceBox;

use crate::clock::{self, WorldTime};
use crate::items::{self, ItemKey};

/// A plant a field can be sown with, as its row's `crop` block says.
#[derive(Clone, Debug, PartialEq)]
pub struct Crop {
    /// Its row.
    pub plant: ItemKey,
    /// What is sown, one a tile.
    pub seed: ItemKey,
    /// What is reaped.
    pub yields: ItemKey,
    /// How many are reaped from a ripe tile.
    pub per_tile: u16,
    /// Days of full growing weather from sowing to ripe.
    pub grow_days: f32,
    /// The first day of the year it may be sown.
    pub sown_from: u32,
    /// The last day of the year it may be sown.
    pub sown_until: u32,
    /// The kit pieces a tile is drawn as, sown through ripe.
    pub stages: Vec<String>,
    /// The kit piece a reaped tile is drawn as.
    pub stubble: Option<String>,
}

/// Every crop the item rows define, in key order.
pub fn crops() -> &'static [Crop] {
    static CROPS: OnceBox<Vec<Crop>> = OnceBox::new();
    CROPS.get_or_init(|| {
        let mut crops: Vec<Crop> = items::keys()
            .filter_map(|plant| {
                let crop = items::get(plant).crop.as_ref()?;
                Some(Crop {
                    plant,
                    seed: items::key_of(&crop.seed_ref)?,
                    yields: items::key_of(&crop.yield_ref)?,
                    per_tile: u16::try_from(crop.yield_per_tile.max(0)).unwrap_or(u16::MAX),
                    grow_days: crop.grow_days.max(0.01),
                    sown_from: u32::try_from(crop.sow_from).ok()?,
                    sown_until: u32::try_from(crop.sow_until).ok()?,
                    stages: crop.stages.clone(),
                    stubble: crop.stubble.clone(),
                })
            })
            .collect();
        crops.sort_by_key(|crop| crop.plant.0);
        Box::new(crops)
    })
}

/// The crop `plant`'s row defines, if it is one.
pub fn of(plant: ItemKey) -> Option<&'static Crop> {
    crops().iter().find(|crop| crop.plant == plant)
}

/// Where a sown field has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Growth {
    /// Growing, at this many of its stages in (nought just sown).
    Growing(usize),
    /// Ready to reap.
    Ripe,
}

impl Crop {
    /// Whether it may be sown on the day `now` falls on.
    pub fn may_sow(&self, now: WorldTime) -> bool {
        let day = now.day_of_year();
        match self.sown_from <= self.sown_until {
            true => (self.sown_from..=self.sown_until).contains(&day),
            false => day >= self.sown_from || day <= self.sown_until,
        }
    }

    /// How far a field of it sown at `sown` has grown by `now`.
    pub fn growth(&self, sown: WorldTime, now: WorldTime) -> Growth {
        let grown = clock::growth_days(now.days()) - clock::growth_days(sown.days());
        if grown >= self.grow_days {
            return Growth::Ripe;
        }
        let growing = self.stages.len().saturating_sub(1).max(1);
        let stage = (grown.max(0.0) / self.grow_days * growing as f32) as usize;
        Growth::Growing(stage.min(growing - 1))
    }

    /// The kit piece a tile of it is drawn as at `growth`.
    pub fn piece(&self, growth: Growth) -> Option<&str> {
        let at = match growth {
            Growth::Growing(stage) => stage,
            Growth::Ripe => self.stages.len().checked_sub(1)?,
        };
        self.stages.get(at).map(String::as_str)
    }

    /// What `tiles` of it ripe yield.
    pub fn harvest(&self, tiles: u32) -> u32 {
        tiles.saturating_mul(u32::from(self.per_tile))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheat() -> &'static Crop {
        crops()
            .iter()
            .find(|crop| crop.plant == items::item::WHEAT)
            .expect("wheat is a crop")
    }

    #[test]
    fn the_registry_counts_the_year_as_the_clock_does() {
        assert_eq!(kbve_registry::itemdb::YEAR_DAYS, clock::DAYS_IN_YEAR as i32);
    }

    #[test]
    fn wheat_is_sown_from_grain_and_reaped_for_it() {
        let wheat = wheat();
        assert_eq!(
            (wheat.seed, wheat.yields),
            (items::item::GRAIN, items::item::GRAIN)
        );
        assert!(wheat.per_tile > 0);
        assert!(wheat.stages.len() >= 2);
        assert!(wheat.stubble.is_some());
    }

    /// Sown in spring, wheat comes up through its stages in order and is ripe
    /// by summer; it is not sown in winter.
    #[test]
    fn wheat_sown_in_spring_is_ripe_by_summer() {
        let wheat = wheat();
        let year = |day: f64| WorldTime::from_days(f64::from(clock::DAYS_IN_YEAR) * 2.0 + day);
        let sown = year(0.5);
        assert!(wheat.may_sow(sown));
        assert!(!wheat.may_sow(year(10.5)));
        let mut was = Growth::Growing(0);
        let mut ripe_on = None;
        for hour in 0..(12 * 24) {
            let now = WorldTime::from_days(sown.days() + f64::from(hour) / 24.0);
            let growth = wheat.growth(sown, now);
            if let (Growth::Growing(a), Growth::Growing(b)) = (was, growth) {
                assert!(b >= a, "went back a stage");
            }
            if growth == Growth::Ripe && ripe_on.is_none() {
                ripe_on = Some(now.day_of_year());
            }
            was = growth;
        }
        let ripe_on = ripe_on.expect("never ripened");
        assert!((3..=6).contains(&ripe_on), "ripe on day {ripe_on}");
        assert_eq!(
            wheat.piece(Growth::Growing(0)),
            wheat.stages.first().map(String::as_str)
        );
        assert_eq!(
            wheat.piece(Growth::Ripe),
            wheat.stages.last().map(String::as_str)
        );
    }
}
