//! Who holds a place's coins: each shop's till and each house's purse, in
//! copper as a player's [`Purse`] is. A coin paid to a shop is in its till,
//! a coin a stall pays out leaves it, and goods carried from one house to
//! another are paid for by whoever they were carried to. A till's float is
//! drawn from its town's treasury the first time it is asked of, and a
//! treasury is the one thing here that starts with money of its own: what
//! [`rareicon_world::treasury::seed`] gives it, once, counted as it
//! is struck. A generated house has no town's treasury to draw on: its
//! household's float is struck as its place streams in and burnt with what
//! it holds as its place streams out, since its stores go with it. The rest
//! is what has changed hands.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::estate::Town;
use rareicon_world::money::Purse;
use rareicon_world::settlement::RowId;
use rareicon_world::structures::HouseKey;
use rareicon_world::treasury::{self, Coffer};

/// Whose coins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Till {
    /// The shop or stall at this tile: a building's corner, a stall's tile.
    Shop(IVec2),
    /// A house's household, by its key.
    House(HouseKey),
    /// A town's treasury.
    Treasury(Town),
    /// A faction's own coffer.
    Faction(RowId),
}

impl Till {
    /// The till a holding is bought into and sold back out of.
    pub fn of_coffer(coffer: Coffer) -> Till {
        match coffer {
            Coffer::Town(town) => Till::Treasury(town),
            Coffer::Faction(faction) => Till::Faction(faction),
        }
    }

    /// The town whose treasury a shop's or household's float comes from.
    fn town(self) -> Option<Town> {
        match self {
            Till::House(HouseKey { id, region: None }) => treasury::town_of(id),
            Till::House(_) => None,
            Till::Shop(tile) => treasury::town_near((tile.as_vec2() + Vec2::splat(0.5)) * TILE),
            Till::Treasury(_) | Till::Faction(_) => None,
        }
    }
}

const TILE: f32 = rareicon_world::TILE_SIZE as f32;

/// Copper a shop's till starts with, to pay for what it is first sold.
pub const SHOP_FLOAT: u64 = 60;

/// Copper a household starts with.
pub const HOUSE_FLOAT: u64 = 30;

/// Every till anything has asked of, its float the first time.
#[derive(Resource, Default, Debug)]
pub struct Purses {
    tills: HashMap<Till, Purse>,
    minted: u64,
    burnt: u64,
}

impl Purses {
    /// Every till but a generated household's, which is struck again as its
    /// place streams in, so what it held is counted burnt as if its place
    /// had streamed out; and what has been minted and burnt.
    #[cfg(feature = "sqlite")]
    pub(crate) fn kept(&self) -> (Vec<(Till, Purse)>, u64, u64) {
        let mut burnt = self.burnt;
        let mut tills = Vec::new();
        for (till, purse) in &self.tills {
            match till {
                Till::House(HouseKey {
                    region: Some(_), ..
                }) => burnt += purse.0,
                _ => tills.push((*till, *purse)),
            }
        }
        (tills, self.minted, burnt)
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn lay_back(&mut self, tills: Vec<(Till, Purse)>, minted: u64, burnt: u64) {
        self.tills.extend(tills);
        self.minted = minted;
        self.burnt = burnt;
    }

    fn of(&mut self, till: Till) -> &mut Purse {
        if !self.tills.contains_key(&till) {
            let opened = self.opened(till);
            self.tills.insert(till, Purse(opened));
        }
        self.tills.get_mut(&till).expect("opened above")
    }

    /// What `till` starts with: a treasury its seed, a faction nothing, and
    /// a shop or household as much of its float as its town's treasury has
    /// left; one with no town to draw on starts with nothing.
    fn opened(&mut self, till: Till) -> u64 {
        let float = match till {
            Till::Treasury(town) => {
                let seed = treasury::seed(town);
                self.minted += seed;
                return seed;
            }
            Till::Faction(_) => return 0,
            Till::House(HouseKey {
                region: Some(_), ..
            }) => {
                self.minted += HOUSE_FLOAT;
                return HOUSE_FLOAT;
            }
            Till::Shop(_) => SHOP_FLOAT,
            Till::House(_) => HOUSE_FLOAT,
        };
        let Some(town) = till.town() else {
            return 0;
        };
        let treasury = self.of(Till::Treasury(town));
        let drawn = float.min(treasury.0);
        treasury.pay(drawn);
        drawn
    }

    /// Whether `till` has been asked of: a shop that has traded.
    pub fn has(&self, till: Till) -> bool {
        self.tills.contains_key(&till)
    }

    /// Copper in every till, treasury and coffer there is.
    pub fn total(&self) -> u64 {
        self.tills.values().map(|purse| purse.0).sum()
    }

    /// Copper ever struck: every treasury's seed, once, and each generated
    /// household's float.
    pub fn minted(&self) -> u64 {
        self.minted
    }

    /// Copper let go with the generated households whose place went.
    pub fn burnt(&self) -> u64 {
        self.burnt
    }

    /// Every household's purse of a generated house whose place
    /// `streamed_out`: its coins stay with its stores, which go too.
    pub fn forget_houses(&mut self, streamed_out: impl Fn(HouseKey) -> bool) {
        let mut burnt = 0;
        self.tills.retain(|till, purse| {
            let gone = matches!(till, Till::House(key) if streamed_out(*key));
            if gone {
                burnt += purse.0;
            }
            !gone
        });
        self.burnt += burnt;
    }

    /// Copper in `till`.
    pub fn coins(&mut self, till: Till) -> u64 {
        self.of(till).0
    }

    /// What `till` holds, without opening it: one nothing has asked of yet
    /// is counted at its float.
    pub fn peek(&self, till: Till) -> u64 {
        match (self.tills.get(&till), till) {
            (Some(purse), _) => purse.0,
            (None, Till::House(_)) => HOUSE_FLOAT,
            (None, Till::Shop(_)) => SHOP_FLOAT,
            (None, Till::Treasury(_) | Till::Faction(_)) => 0,
        }
    }

    /// `coins` paid into `till`.
    pub fn pay_in(&mut self, till: Till, coins: u64) {
        self.of(till).take(coins);
    }

    /// `coins` paid out of `till`, if it holds them.
    pub fn pay_out(&mut self, till: Till, coins: u64) -> bool {
        self.of(till).pay(coins)
    }

    /// Up to `coins` paid from `from` to `to`: as much as `from` holds.
    pub fn pay(&mut self, from: Till, to: Till, coins: u64) -> u64 {
        let paid = coins.min(self.coins(from));
        if paid > 0 {
            self.of(from).pay(paid);
            self.pay_in(to, paid);
        }
        paid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coins_change_hands_and_none_are_made() {
        let (shop, farm) = (
            Till::Shop(IVec2::new(3, 4)),
            Till::House(HouseKey {
                id: 9,
                region: None,
            }),
        );
        let mut purses = Purses::default();
        let before = purses.coins(shop) + purses.coins(farm);
        assert_eq!(purses.pay(shop, farm, 25), 25);
        assert_eq!(purses.pay(farm, shop, 1000), HOUSE_FLOAT + 25);
        assert_eq!(purses.coins(shop) + purses.coins(farm), before);
        assert!(!purses.pay_out(farm, 1));
        assert_eq!(
            purses.total(),
            purses.minted(),
            "floats are drawn, not made"
        );
    }

    /// A till's float comes out of its town's treasury, and a treasury run
    /// dry opens its next till empty.
    #[test]
    fn a_float_is_drawn_from_its_towns_treasury() {
        let house = rareicon_world::homes::for_sale()
            .next()
            .expect("a house")
            .id;
        let town = treasury::town_of(house).expect("its town");
        let mut purses = Purses::default();
        let seed = treasury::seed(town);
        let baked = |id| Till::House(HouseKey { id, region: None });
        assert_eq!(purses.coins(baked(house)), HOUSE_FLOAT);
        assert_eq!(purses.coins(Till::Treasury(town)), seed - HOUSE_FLOAT);
        assert!(purses.pay_out(Till::Treasury(town), seed - HOUSE_FLOAT));
        let neighbour = rareicon_world::settlement::standing()
            .find(|standing| {
                standing.house != house && treasury::town_of(standing.house) == Some(town)
            })
            .expect("a neighbour")
            .house;
        assert_eq!(purses.coins(baked(neighbour)), 0);
        assert_eq!(purses.minted(), seed);
    }

    /// Two generated households of one number sixteen regions apart keep
    /// purses of their own, and the one whose place streams out is let go.
    #[test]
    fn a_household_purse_is_its_own_and_goes_with_its_place() {
        let (here, there) = (IVec2::new(2, 3), IVec2::new(18, 3));
        let (near, far) = (
            Till::House(HouseKey {
                id: 0x8001,
                region: Some(here),
            }),
            Till::House(HouseKey {
                id: 0x8001,
                region: Some(there),
            }),
        );
        let mut purses = Purses::default();
        purses.pay_in(near, 10);
        assert_eq!(purses.coins(far), HOUSE_FLOAT, "paid into its namesake");
        purses.forget_houses(|key| key.region == Some(there));
        assert_eq!(purses.coins(near), HOUSE_FLOAT + 10, "kept's purse let go");
        assert_eq!(purses.tills.len(), 1);
        assert_eq!(purses.burnt(), HOUSE_FLOAT);
        assert_eq!(purses.total(), purses.minted() - purses.burnt() + 10);
    }
}
