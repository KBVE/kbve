//! What a player holds, as a component: a deed to a house, a town or a cart,
//! and the same deed to a city and a realm as the simulation grows. What
//! holding something means -- whose its barrels are, who its doors admit --
//! follows from the deed, however it was got.

use bevy_math::Vec2;

use crate::estate::Town;
use crate::transport::cart::{self, CartId};

/// What a deed is to.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Holding {
    /// A house, by its number, the same on both ends.
    House(u16),
    /// A town, held under the faction that sold it.
    Town(Town),
    /// A cart, its frame `docs/vehicledb`'s: not an item in a bag.
    Cart(CartId),
}

impl Holding {
    /// Whether it is offered for sale.
    pub fn for_sale(self) -> bool {
        match self {
            Holding::House(id) => crate::homes::house(id).is_some_and(|house| house.for_sale()),
            Holding::Town(town) => crate::charters::sold(town),
            Holding::Cart(_) => false,
        }
    }

    /// What it costs, in copper.
    pub fn price(self) -> u32 {
        match self {
            Holding::House(id) => {
                crate::homes::house(id).map_or(0, |house| crate::homes::price(&house))
            }
            Holding::Town(town) => crate::charters::price(town),
            Holding::Cart(_) => 0,
        }
    }

    /// What it sells back for, in copper.
    pub fn sale_price(self) -> u32 {
        match self {
            Holding::House(id) => {
                crate::homes::house(id).map_or(0, |house| crate::homes::sale_price(&house))
            }
            Holding::Town(town) => crate::charters::sale_price(town),
            Holding::Cart(_) => 0,
        }
    }

    /// Where it is bought and sold back: a front step, in the world.
    pub fn front_step(self) -> Option<Vec2> {
        match self {
            Holding::House(id) => {
                crate::homes::house(id).map(|house| crate::homes::front_step(&house))
            }
            Holding::Town(town) => crate::charters::front_step(town),
            Holding::Cart(_) => None,
        }
    }

    /// What it is offered as, to a buyer.
    pub fn offered(self) -> String {
        match self {
            Holding::House(id) => crate::homes::house(id)
                .map_or_else(String::new, |house| crate::homes::offered(&house)),
            Holding::Town(town) => crate::charters::offered(town),
            Holding::Cart(cart) => cart::named_as(cart).to_string(),
        }
    }

    /// What it is to its holder.
    pub fn held(self) -> String {
        match self {
            Holding::House(id) => {
                crate::homes::house(id).map_or_else(String::new, |house| crate::homes::held(&house))
            }
            Holding::Town(town) => crate::charters::held(town),
            Holding::Cart(cart) => format!("Your {}", cart::named_as(cart).to_lowercase()),
        }
    }

    /// Whether `other` is a holding of the same kind: a player holds one of
    /// each.
    pub fn same_kind(self, other: Holding) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// Every holding offered for sale: each house and each town.
pub fn on_offer() -> impl Iterator<Item = Holding> {
    crate::homes::for_sale()
        .map(|house| Holding::House(house.id))
        .chain(crate::charters::for_sale().map(Holding::Town))
}

/// A holding on offer, at the front step it is sold at, and what it is
/// offered as to a buyer and to its holder.
pub struct Offer {
    /// What is offered.
    pub holding: Holding,
    /// Where.
    pub at: Vec2,
    /// What it is offered as, to a buyer.
    pub offered: String,
    /// What it is to its holder.
    pub held: String,
}

static OFFERS: once_cell::race::OnceBox<Vec<Offer>> = once_cell::race::OnceBox::new();

/// Every [`Offer`], found once for the process: a handful in the world, a
/// fifth of a second to find.
pub fn offers() -> &'static [Offer] {
    OFFERS.get_or_init(|| {
        Box::new(
            on_offer()
                .filter_map(|holding| {
                    Some(Offer {
                        holding,
                        at: holding.front_step()?,
                        offered: holding.offered(),
                        held: holding.held(),
                    })
                })
                .collect(),
        )
    })
}

/// [`offers`] if they are found yet, without finding them: for a frame.
pub fn offers_found() -> &'static [Offer] {
    OFFERS.get().map_or(&[], Vec::as_slice)
}

/// A deed: what is held, and by which player. The authority's, told to
/// every end.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deed {
    /// What it is to.
    pub holding: Holding,
    /// The player who holds it, by the wire's id.
    pub holder: u64,
}

impl Deed {
    /// The house it is to, if it is to one.
    pub fn house(&self) -> Option<u16> {
        match self.holding {
            Holding::House(house) => Some(house),
            Holding::Town(_) | Holding::Cart(_) => None,
        }
    }

    /// The cart it is to, if it is to one.
    pub fn cart(&self) -> Option<CartId> {
        match self.holding {
            Holding::Cart(cart) => Some(cart),
            Holding::House(_) | Holding::Town(_) => None,
        }
    }

    /// Whether it is `holder`'s deed to the house numbered `house`.
    pub fn holds_house(&self, house: u16, holder: u64) -> bool {
        self.holding == Holding::House(house) && self.holder == holder
    }
}

#[cfg(feature = "bevy")]
mod held {
    use std::collections::HashMap;

    use bevy_ecs::prelude::*;

    use super::Deed;
    use crate::access::Access;
    use crate::settlement::Building;

    /// Buildings given their access since last asked.
    type Dressed<'w, 's> = Query<'w, 's, Entity, Added<Access>>;

    /// Every building and its access.
    type Held<'w, 's> = Query<'w, 's, (&'static Building, &'static mut Access)>;

    /// Each house's [`Access`] from the deeds to it: its holder's alone while
    /// one is held, open to anyone once none is. Run by both ends, so the
    /// camera seals a held house to everyone else as the authority would.
    pub fn held(
        deeds: Query<&Deed>,
        changed: Query<(), Changed<Deed>>,
        mut gone: RemovedComponents<Deed>,
        mut buildings: ParamSet<(Dressed, Held)>,
    ) {
        let moved = !changed.is_empty() || gone.read().count() > 0;
        let fresh: Vec<Entity> = buildings.p0().iter().collect();
        if !moved && fresh.is_empty() {
            return;
        }
        let holders: HashMap<u16, u64> = deeds
            .iter()
            .filter_map(|deed| Some((deed.house()?, deed.holder)))
            .collect();
        let keep = |(building, mut access): (&Building, Mut<Access>)| {
            let wanted = match (holders.get(&building.house), *access) {
                (Some(holder), Access::Open | Access::Owned(_)) => Access::Owned(*holder),
                (None, Access::Owned(_)) => Access::Open,
                (_, kept) => kept,
            };
            access.set_if_neq(wanted);
        };
        let mut buildings = buildings.p1();
        match moved {
            true => buildings.iter_mut().for_each(keep),
            false => {
                let mut fresh = buildings.iter_many_mut(&fresh);
                while let Some(building) = fresh.fetch_next() {
                    if let Ok(building) = building {
                        keep(building);
                    }
                }
            }
        }
    }
}

#[cfg(feature = "bevy")]
pub use held::held;
