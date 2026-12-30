//! The game's own money: copper, a hundred to a silver and a hundred silver
//! to a gold, kept as one count of copper so every price, purse and till is
//! a single number, and told as gold, silver and copper.

/// Copper in a silver.
pub const SILVER: u64 = 100;
/// Copper in a gold.
pub const GOLD: u64 = 100 * SILVER;

/// What a player has to spend, in copper: kept on the body they drive, not
/// in a bag's squares. A player's own -- not a shop's till or a household's
/// coins, which the server keeps apart.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Purse(pub u64);

impl Purse {
    /// `cost` paid out of it, if it holds that much; nothing taken if not.
    pub fn pay(&mut self, cost: u64) -> bool {
        match self.0.checked_sub(cost) {
            Some(left) => {
                self.0 = left;
                true
            }
            None => false,
        }
    }

    /// `paid` put into it.
    pub fn take(&mut self, paid: u64) {
        self.0 = self.0.saturating_add(paid);
    }
}

/// A coin of the game's money, for a caller that names them its own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coin {
    /// A hundred silver.
    Gold,
    /// A hundred copper.
    Silver,
    /// The one every count is kept in.
    Copper,
}

/// `copper` told as gold, silver and copper, leaving out a part that is
/// nought: `1g 12s 50c`, `3s`, `0c`.
pub fn said(copper: u64) -> String {
    told(copper, " ", |coin, count| {
        let mark = match coin {
            Coin::Gold => 'g',
            Coin::Silver => 's',
            Coin::Copper => 'c',
        };
        format!("{count}{mark}")
    })
}

/// `copper` as [`said`] tells it, each part written by `coin` and the parts
/// joined by `between`. Here and not with the caller so a translated purse
/// still leaves out the same noughts.
pub fn told(copper: u64, between: &str, coin: impl Fn(Coin, u64) -> String) -> String {
    let parts = [
        (Coin::Gold, copper / GOLD),
        (Coin::Silver, copper % GOLD / SILVER),
        (Coin::Copper, copper % SILVER),
    ];
    let told: Vec<String> = parts
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| coin(*kind, *count))
        .collect();
    match told.is_empty() {
        true => coin(Coin::Copper, 0),
        false => told.join(between),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copper_is_told_as_gold_silver_and_copper() {
        assert_eq!(said(0), "0c");
        assert_eq!(said(45), "45c");
        assert_eq!(said(300), "3s");
        assert_eq!(said(25 * 450), "1g 12s 50c");
        assert_eq!(said(GOLD + 7), "1g 7c");
    }

    #[test]
    fn a_caller_names_the_coins_and_the_noughts_stay_out() {
        let worded = |copper| told(copper, ", ", |coin, count| format!("{count} {coin:?}"));
        assert_eq!(worded(0), "0 Copper");
        assert_eq!(worded(GOLD + 7), "1 Gold, 7 Copper");
        assert_eq!(worded(300), "3 Silver");
    }

    #[test]
    fn a_purse_pays_only_what_it_holds() {
        let mut purse = Purse(500);
        assert!(!purse.pay(501));
        assert_eq!(purse, Purse(500));
        assert!(purse.pay(450));
        purse.take(10);
        assert_eq!(purse, Purse(60));
    }
}
