//! What a stall a player set down sells its wares for, by the market stall
//! row's tags, and what the houses of its town want of them.

use crate::items::{self, ItemKey, item};
use crate::make;
use crate::structures::House;
use crate::treasury::rate_on;

/// Copper a stall asks for one of `key`: the row's `asks-<n>` hundredths of
/// its price, and never more than any shop asks, or a ware bought in one
/// would sell here for gain.
pub fn asks(key: ItemKey) -> u64 {
    let price = u64::from(items::price(key));
    (price * rate_on(item::MARKET_STALL, "asks-") / 100).clamp(1, price)
}

/// How many things one house buys from its town's stalls in a day.
pub fn buys() -> u64 {
    rate_on(item::MARKET_STALL, "buys-")
}

/// Copper of takings kept waiting for one owner, at most.
pub fn keeps() -> u64 {
    rate_on(item::MARKET_STALL, "takings-keep-")
}

/// Whether `house`, fed on by `eaters`, has a use for `key`: food where
/// anybody eats, and what a trade worked there is made from.
pub fn wants(house: &House, eaters: u16, key: ItemKey) -> bool {
    if eaters > 0 && make::is_food(key) {
        return true;
    }
    let mut used = false;
    make::each_maker(house, |maker| used |= maker.recipe.uses.contains(&key));
    used
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock;

    /// No shop sells a thing for less than a stall gets for it, however full
    /// its shelf.
    #[test]
    fn nothing_bought_in_a_shop_sells_at_a_stall_for_gain() {
        assert!(buys() > 0 && keeps() > 0);
        for key in items::keys() {
            let cheapest = u64::from(stock::price_now(key, u16::MAX));
            assert!((1..=cheapest).contains(&asks(key)), "{key:?}");
        }
        let bread = items::key_of("bread").expect("bread's row");
        assert!(asks(bread) >= u64::from(items::offer(bread)), "no use");
    }

    #[test]
    fn a_house_wants_what_it_eats_and_what_its_trade_uses() {
        let bread = items::key_of("bread").expect("bread's row");
        let (bakery, used) = crate::structures::houses()
            .find_map(|house| {
                let (_, recipe) = make::workshop(&house)?;
                let used = recipe.uses.iter().find(|key| !make::is_food(**key))?;
                Some((house, *used))
            })
            .expect("a trade that uses something");
        assert!(wants(&bakery, 0, used));
        assert!(wants(&bakery, 1, bread));
        assert!(!wants(&bakery, 1, item::MARKET_STALL));
    }
}
