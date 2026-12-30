//! What a held house pays its holder a day.

use crate::deed::Holding;
use crate::treasury::{self, Coffer};

/// Copper `holding` pays its holder a day, and whose money it is: a house its
/// town's, and a town's charter or a cart nothing.
pub fn due(holding: Holding) -> Option<(Coffer, u64)> {
    match holding {
        Holding::House(_) => Some((treasury::coffer_of(holding)?, treasury::rent())),
        Holding::Town(_) | Holding::Cart(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_pays_rent_out_of_its_towns_treasury_and_a_charter_none() {
        let house = crate::homes::for_sale().next().expect("a house for sale");
        let town = treasury::town_of(house.id).expect("its town");
        assert!(treasury::rent() > 0 && treasury::rent_keeps() > 0);
        assert_eq!(
            due(Holding::House(house.id)),
            Some((Coffer::Town(town), treasury::rent()))
        );
        assert_eq!(due(Holding::House(u16::MAX)), None, "no such house");
        assert_eq!(due(Holding::Town(town)), None);
        assert_eq!(due(Holding::Cart(crate::transport::cart::CartId(0))), None);
    }
}
