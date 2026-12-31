//! What the stalls players set down sell in a day. The houses of a stall's
//! town come in turn, each paying out of its own purse for goods that go
//! into its own stores; the copper waits for the stall's owner in
//! [`crate::rents::Rents`], which settles the day.

use std::collections::BTreeMap;

use bevy::prelude::*;
use rareicon_world::WorldTime;
use rareicon_world::deed::Deed;
use rareicon_world::estate::Town;
use rareicon_world::memo::TileMap;
use rareicon_world::settlement::standing;
use rareicon_world::structures::{House, house_at, houses};
use rareicon_world::vessel::{Laid, Vessel};
use rareicon_world::{takings, treasury};

use crate::haul::LOAD;
use crate::purse::{Purses, Till};
use crate::stow::Beds;

/// A stall that sells for its owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pitch {
    at: Vessel,
    owner: u64,
    town: Town,
}

/// Every stall in `laid` that stands in a house its owner holds, by `deeds`,
/// in an order a restart does not change.
pub(crate) fn pitches<'a>(laid: impl Iterator<Item = &'a Laid>, deeds: &[Deed]) -> Vec<Pitch> {
    let mut found: Vec<Pitch> = laid
        .filter(|laid| laid.sells())
        .filter_map(|laid| {
            let house = house_at(laid.vessel.middle())?.id;
            deeds
                .iter()
                .any(|deed| deed.holds_house(house, laid.owner))
                .then_some(Pitch {
                    at: laid.vessel,
                    owner: laid.owner,
                    town: treasury::town_of(house)?,
                })
        })
        .collect();
    found.sort_by_key(|pitch| {
        let Vessel { tile, storey } = pitch.at;
        (pitch.owner, storey.0, tile.x, tile.y)
    });
    found
}

/// The houses of `town` that buy: lived in or worked in, and no player's.
fn buyers(town: Town, beds: &Beds) -> Vec<House> {
    let Town::Row(row) = town else {
        return Vec::new();
    };
    let here: Vec<u16> = standing()
        .filter(|standing| standing.settlement.id == row)
        .map(|standing| standing.house)
        .collect();
    houses()
        .filter(|house| here.contains(&house.id))
        .filter(|house| beds.holder_of(house.id).is_none())
        .filter(|house| beds.left_since(house.key()).is_none())
        .collect()
}

/// Day `day`'s sales off `pitches` as of `now`, what each owner is owed put
/// in `waiting`. Whether anything was sold.
pub(crate) fn sell_day(
    day: u32,
    pitches: &[Pitch],
    beds: &mut Beds,
    purses: &mut Purses,
    waiting: &mut BTreeMap<u64, u64>,
    now: WorldTime,
) -> bool {
    let mut any = false;
    let mut towns: Vec<Town> = Vec::new();
    for pitch in pitches {
        if !towns.contains(&pitch.town) {
            towns.push(pitch.town);
        }
    }
    let mut stock = TileMap::default();
    for town in towns {
        let mut here: Vec<Pitch> = pitches
            .iter()
            .filter(|pitch| pitch.town == town && !beds.on_sale(pitch.at, now).is_empty())
            .copied()
            .collect();
        if here.is_empty() {
            continue;
        }
        // Each day another stall is come to first.
        let first = day as usize % here.len();
        here.rotate_left(first);
        for house in buyers(town, beds) {
            if here
                .iter()
                .all(|pitch| beds.on_sale(pitch.at, now).is_empty())
            {
                break;
            }
            let (eaters, _) = beds.larder_of(&house, now);
            beds.stock_into(&house, now, &mut stock);
            let till = Till::House(house.key());
            let mut left = takings::buys();
            for pitch in &here {
                for ware in beds.on_sale(pitch.at, now) {
                    if !takings::wants(&house, eaters, ware) {
                        continue;
                    }
                    let asks = takings::asks(ware);
                    while left > 0 {
                        let owed = waiting.get(&pitch.owner).copied().unwrap_or(0);
                        let held = stock.get(&ware).copied().unwrap_or(0);
                        if held >= LOAD
                            || asks > takings::keeps().saturating_sub(owed)
                            || purses.coins(till) < asks
                            || !beds.sell_one(pitch.at, &house, ware, now)
                        {
                            break;
                        }
                        purses.pay_out(till, asks);
                        *waiting.entry(pitch.owner).or_default() += asks;
                        *stock.entry(ware).or_default() += 1;
                        left -= 1;
                        any = true;
                    }
                }
            }
        }
    }
    any
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rareicon_world::deed::Holding;
    use rareicon_world::homes;
    use rareicon_world::items::{Item, ItemKey, Stack, item, key_of};
    use rareicon_world::structures::Storey;
    use rareicon_world::vessel::set_down_as;

    const OWNER: u64 = 7;

    pub(crate) fn bread() -> ItemKey {
        key_of("bread").expect("bread's row")
    }

    fn noon() -> WorldTime {
        WorldTime::from_days(3.5)
    }

    /// `kind` set down in `house` by `owner`, holding `count` of `ware`.
    pub(crate) fn stocked(
        beds: &mut Beds,
        (house, owner): (&House, u64),
        kind: ItemKey,
        (ware, count): (ItemKey, u16),
        now: WorldTime,
    ) -> Laid {
        let size = house.plan.size();
        let vessel = (0..size.y)
            .flat_map(|y| (0..size.x).map(move |x| IVec2::new(x, y)))
            .map(|step| Vessel {
                tile: house.corner + step,
                storey: Storey::GROUND,
            })
            .find(|at| {
                house_at(at.middle()).is_some_and(|there| there.id == house.id)
                    && at.piece().is_none()
                    && beds.on_sale(*at, now).is_empty()
            })
            .expect("a free tile");
        let (_, squares) = set_down_as(kind).expect("it holds things");
        assert!(beds.set_down(vessel, owner, squares));
        if count > 0 {
            assert!(beds.put_in(vessel, Stack::fresh(Item::Thing(ware), count, now)));
        }
        Laid {
            vessel,
            item: kind,
            owner,
        }
    }

    pub(crate) fn left_in(beds: &Beds, at: Vessel, ware: ItemKey) -> u16 {
        beds.goods_in(at)
            .flatten()
            .filter(|held| held.item.is(ware))
            .map(|held| held.count)
            .sum()
    }

    struct Market {
        beds: Beds,
        purses: Purses,
        waiting: BTreeMap<u64, u64>,
        pitches: Vec<Pitch>,
        town: Town,
    }

    impl Market {
        fn of(ware: ItemKey, count: u16) -> Market {
            let house = homes::for_sale().next().expect("a house for sale");
            let mut beds = Beds::default();
            beds.held(house.id, OWNER);
            let ware = (ware, count);
            let laid = stocked(&mut beds, (&house, OWNER), item::MARKET_STALL, ware, noon());
            let pitches = pitches([&laid].into_iter(), &[deed(&house, OWNER)]);
            assert_eq!(pitches.len(), 1);
            Market {
                beds,
                purses: Purses::default(),
                waiting: BTreeMap::new(),
                town: pitches[0].town,
                pitches,
            }
        }

        fn day(&mut self, day: u32) -> bool {
            sell_day(
                day,
                &self.pitches,
                &mut self.beds,
                &mut self.purses,
                &mut self.waiting,
                noon(),
            )
        }

        fn left(&self, ware: ItemKey) -> u16 {
            left_in(&self.beds, self.pitches[0].at, ware)
        }

        fn owed(&self) -> u64 {
            self.waiting.get(&OWNER).copied().unwrap_or(0)
        }

        fn town_holds(&mut self, ware: ItemKey) -> u16 {
            buyers(self.town, &self.beds)
                .iter()
                .map(|house| self.beds.held_in(house, ware, noon()))
                .sum()
        }

        fn town_coins(&mut self) -> u64 {
            buyers(self.town, &self.beds)
                .iter()
                .map(|house| self.purses.coins(Till::House(house.key())))
                .sum()
        }
    }

    fn deed(house: &House, holder: u64) -> Deed {
        Deed {
            holding: Holding::House(house.id),
            holder,
        }
    }

    /// Every loaf sold is one fewer on the stall and one more in a house of
    /// the town, and every copper owed came out of one of their purses.
    #[test]
    fn a_days_takings_come_out_of_the_towns_purses_for_the_stalls_own_goods() {
        let mut market = Market::of(bread(), 12);
        let (held, coins) = (market.town_holds(bread()), market.town_coins());
        assert!(market.day(3), "nothing sold");
        let sold = 12 - market.left(bread());
        assert!(sold > 0);
        assert_eq!(market.owed(), u64::from(sold) * takings::asks(bread()));
        assert_eq!(market.town_holds(bread()), held + sold);
        assert_eq!(market.town_coins(), coins - market.owed());
        assert_eq!(
            market.purses.total() + market.owed(),
            market.purses.minted(),
            "struck"
        );
    }

    #[test]
    fn the_last_of_a_ware_is_sold_to_one_house() {
        let mut market = Market::of(bread(), 1);
        assert!(buyers(market.town, &market.beds).len() > 1);
        let held = market.town_holds(bread());
        assert!(market.day(3));
        assert_eq!(market.left(bread()), 0);
        assert_eq!(market.town_holds(bread()), held + 1);
        assert_eq!(market.owed(), takings::asks(bread()));
        assert!(!market.day(4), "sold again");
        assert_eq!(market.owed(), takings::asks(bread()));
    }

    /// Two stalls of one town share its custom: a house buys no more for
    /// there being two.
    #[test]
    fn a_house_buys_only_its_days_worth_off_every_stall_together() {
        let mut market = Market::of(bread(), 12);
        let other = buyers(market.town, &market.beds)[0];
        market.beds.held(other.id, 8);
        let kind = item::MARKET_STALL;
        let ware = (bread(), 12);
        let laid = stocked(&mut market.beds, (&other, 8), kind, ware, noon());
        market
            .pitches
            .extend(pitches([&laid].into_iter(), &[deed(&other, 8)]));
        assert_eq!(market.pitches.len(), 2);
        let homes = buyers(market.town, &market.beds).len() as u64;
        market.day(3);
        let taken: u64 = market.waiting.values().sum();
        assert!(taken > 0 && taken <= homes * takings::buys() * takings::asks(bread()));
    }

    /// A house a player holds, the owner's own first of all, buys nothing.
    #[test]
    fn no_players_house_buys_so_an_owner_cannot_sell_to_themselves() {
        let mut market = Market::of(bread(), 12);
        for house in buyers(market.town, &market.beds) {
            market.beds.held(house.id, OWNER);
        }
        assert!(!market.day(3));
        assert_eq!((market.left(bread()), market.owed()), (12, 0));
    }

    #[test]
    fn a_house_with_no_coin_buys_nothing() {
        let mut market = Market::of(bread(), 12);
        for house in buyers(market.town, &market.beds) {
            let till = Till::House(house.key());
            let coins = market.purses.coins(till);
            assert!(market.purses.pay_out(till, coins));
        }
        assert!(!market.day(3));
        assert_eq!((market.left(bread()), market.owed()), (12, 0));
    }

    /// Takings stop at what is kept, the goods staying on the stall, however
    /// many days go by and however much was owed already.
    #[test]
    fn takings_never_pass_what_is_kept() {
        let asks = takings::asks(bread());
        let mut market = Market::of(bread(), 12);
        market.waiting.insert(OWNER, takings::keeps() - asks);
        for day in 3..9 {
            market.day(day);
        }
        assert_eq!(market.owed(), takings::keeps());
        assert_eq!(market.left(bread()), 11);
        market.waiting.insert(OWNER, u64::MAX);
        assert!(!market.day(9));
        assert_eq!((market.left(bread()), market.owed()), (11, u64::MAX));
    }

    #[test]
    fn what_nobody_has_a_use_for_stays_on_the_stall() {
        let mut market = Market::of(item::MARKET_STALL, 1);
        assert!(!market.day(3));
        assert_eq!(market.left(item::MARKET_STALL), 1);
    }

    #[test]
    fn only_a_stall_in_its_owners_own_house_sells() {
        let house = homes::for_sale().next().expect("a house for sale");
        let mut beds = Beds::default();
        let ware = (bread(), 1);
        let barrel = stocked(&mut beds, (&house, OWNER), item::BARREL, ware, noon());
        let stall = stocked(&mut beds, (&house, OWNER), item::MARKET_STALL, ware, noon());
        let selling = |laid: &Laid, deeds: &[Deed]| pitches([laid].into_iter(), deeds).len();
        assert_eq!(selling(&barrel, &[deed(&house, OWNER)]), 0);
        assert_eq!(selling(&stall, &[]), 0);
        assert_eq!(selling(&stall, &[deed(&house, 8)]), 0);
        assert_eq!(selling(&stall, &[deed(&house, OWNER)]), 1);
    }
}
