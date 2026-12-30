//! What a place keeps for those who serve it, and what they go back to it
//! for: drinks from its store, mending from its chapel or barracks.
//!
//! A store's drinks and an inn's meals are squares of real stacks, worked out
//! from the clock only when somebody looks: what was brewed or eaten since it
//! was last drawn on is put on or taken off then, so a shelf nobody is near
//! costs nothing and is right whenever somebody comes.

use bevy_math::{IVec2, Vec2};
use once_cell::race::OnceBox;

use crate::clock::WorldTime;
use crate::estate::Style;
use crate::items::{self, DRINKS, Item, ItemKey, Pack, Stack};
use crate::settlement::{Offer, RowId, Service};
use crate::structures::Side;
use crate::wear::Where;

/// Drinks a store holds full, where its row gives it no capacity.
pub const STORE_HOLDS: u16 = 24;

/// Below this share of its health, a body nobody steers goes to be mended
/// once nothing else needs it.
pub const MENDS_BELOW: f32 = 0.6;

/// Share of its health a body being mended gets back a second.
pub const MENDS_PER_SECOND: f32 = 0.05;

/// How far from where a body belongs, in world pixels, it will go to a
/// building for what it needs: across a city, not to the next one.
pub const GOES_WITHIN: f32 = 60.0 * crate::chunk::TILE_SIZE as f32;

/// Squares a store's shelf holds: one a drink, which does not stack.
fn store_squares(most: u16) -> usize {
    usize::from(most.max(1))
}

/// Squares of an inn's larder: three rows, as a hand cart's bed.
pub const LARDER_SQUARES: usize = 18;

fn drink() -> Stack {
    Stack::new(Item::Thing(DRINKS[0]), 1)
}

/// What an inn serves: the rows tagged `meal` in `docs/itemdb`.
pub fn meals() -> &'static [ItemKey] {
    static MEALS: OnceBox<Vec<ItemKey>> = OnceBox::new();
    MEALS.get_or_init(|| Box::new(items::tagged("meal")))
}

/// A store's drinks, a square each: drawn on by those it serves, and
/// filled only by what porters bring from the trade that makes them.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct Stock {
    goods: Pack<Stack>,
}

impl Stock {
    /// A store holding `most`, as it is first found.
    pub fn full(most: u16, _now: WorldTime) -> Stock {
        let mut goods = Pack::of(store_squares(most));
        for _ in 0..most {
            goods.take_in(drink());
        }
        Stock { goods }
    }

    /// A store holding `most` as it is first looked in: half full of what
    /// a trade of its place makes, as if porters had been bringing it, and
    /// empty if no trade makes its drink.
    pub fn found(most: u16, now: WorldTime) -> Stock {
        let mut store = Stock::full(most, now);
        let made = match crate::villagers::made_by_a_trade(DRINKS[0]) {
            true => most / 2,
            false => 0,
        };
        let over = store.drinks().saturating_sub(made);
        store.take(over, most, now);
        store
    }

    fn drinks(&self) -> u16 {
        self.goods.count(|held| held.item.drink().is_some())
    }

    /// Whole drinks it holds, of `most`.
    pub fn now(&mut self, _most: u16, _now: WorldTime) -> u16 {
        self.drinks()
    }

    /// Up to `wanted` drinks taken; what it could give.
    pub fn take(&mut self, wanted: u16, _most: u16, _now: WorldTime) -> u16 {
        let mut given = 0;
        while given < wanted && self.goods.spend_one(|held| held.item.drink().is_some()) {
            given += 1;
        }
        given
    }

    /// Its shelf, to be looked in and drawn on.
    pub fn goods(&mut self, _most: u16, _now: WorldTime) -> &mut Pack<Stack> {
        &mut self.goods
    }

    /// Drinks a porter brings, up to `most`: how many it took.
    pub fn deliver(&mut self, count: u16, most: u16, _now: WorldTime) -> u16 {
        let mut taken = 0;
        while taken < count && self.drinks() < most && self.goods.take_in(drink()) {
            taken += 1;
        }
        taken
    }
}

/// Of each ware, how many a stall lays out full.
pub const STALL_HOLDS: u16 = 6;

/// How much dearer a ware is when its shelf is all but bare: half again.
pub const SCARCE: f32 = 0.5;

/// What a shelf holding `held` of a ware charges for one, as a share of its
/// row's price: the row's price while it has [`STALL_HOLDS`] or more, and up
/// to [`SCARCE`] dearer as it runs out. Worked out from what is on the shelf,
/// so a client shows the price the server asks.
pub fn dearer(held: u16) -> f32 {
    let short = STALL_HOLDS.saturating_sub(held);
    1.0 + SCARCE * f32::from(short) / f32::from(STALL_HOLDS)
}

/// What one of `key` costs off a shelf holding `held` of it.
pub fn price_now(key: ItemKey, held: u16) -> u32 {
    (items::price(key) as f32 * dearer(held)).ceil() as u32
}

/// What a stall holding `held` of `key` gives for one: its offer leaned as
/// its price is, never more than it would ask.
pub fn offer_now(key: ItemKey, held: u16) -> u32 {
    ((items::offer(key) as f32 * dearer(held)).floor() as u32).min(price_now(key, held))
}

/// Of each ware, how many come back to a stall in a day, where its keeper's
/// row does not say.
pub const STALL_RESTOCKS: f64 = 12.0;

/// A stall's wares as of a moment: what is bought goes, and its keeper lays
/// out more through the day, each up to [`STALL_HOLDS`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct Stall {
    goods: Pack<Stack>,
    /// Wares come but not yet laid out: the part of one owed.
    restocked: f64,
    at: WorldTime,
}

impl Stall {
    /// A stall laid out full of `wares` at `now`.
    pub fn full(wares: &[ItemKey], now: WorldTime) -> Stall {
        Stall::laid(wares, now, |_| STALL_HOLDS)
    }

    /// A stall laid out with `of(ware)` of each of `wares`, front squares
    /// first, so a counter of wares that do not stack has no gaps.
    fn laid(wares: &[ItemKey], now: WorldTime, of: impl Fn(ItemKey) -> u16) -> Stall {
        // A square a ware laid out, for wares that do not stack.
        let mut goods = Pack::of((wares.len() * usize::from(STALL_HOLDS)).max(1));
        for ware in wares {
            goods.take_in(Stack::new(Item::of(*ware), of(*ware)));
        }
        Stall {
            goods,
            restocked: 0.0,
            at: now,
        }
    }

    /// A stall as it is first looked at: half of each ware a trade makes,
    /// as if porters had been bringing it, and a full counter of any ware no
    /// trade makes yet, which it lays out itself.
    pub fn found(wares: &[ItemKey], now: WorldTime) -> Stall {
        Stall::laid(wares, now, |ware| {
            match crate::villagers::made_by_a_trade(ware) {
                true => STALL_HOLDS / 2,
                false => STALL_HOLDS,
            }
        })
    }

    /// Brought up to `now`: `per_day` of each ware laid out a day, none past
    /// full. A ware a trade makes is only ever brought ([`Stall::deliver`]),
    /// never laid out of nowhere.
    fn settle(&mut self, wares: &[ItemKey], per_day: f64, now: WorldTime) {
        if self.goods.spoil(Where::Open, now) {
            throw_out(&mut self.goods, |key| wares.contains(&key));
        }
        self.goods.settle(Where::Open, now);
        let days = (now.days() - self.at.days()).max(0.0);
        self.at = WorldTime::from_days(now.days().max(self.at.days()));
        self.restocked += days * per_day;
        let whole = self.restocked.floor().min(f64::from(STALL_HOLDS));
        self.restocked -= whole;
        let mut full = true;
        for ware in wares {
            if crate::villagers::made_by_a_trade(*ware) {
                continue;
            }
            let item = Item::of(*ware);
            let held = self.held(*ware);
            let laid = STALL_HOLDS.saturating_sub(held).min(whole as u16);
            if laid > 0 {
                self.goods.take_in(Stack::new(item, laid));
            }
            full &= held + laid >= STALL_HOLDS;
        }
        if full {
            self.restocked = 0.0;
        }
    }

    /// Of `ware`, how many it has laid out.
    pub fn held(&self, ware: ItemKey) -> u16 {
        self.goods.count(|stack| stack.item.is(ware))
    }

    /// What a porter brings it, laid out up to full: how many it took.
    pub fn deliver(&mut self, ware: ItemKey, count: u16) -> u16 {
        let taken = STALL_HOLDS.saturating_sub(self.held(ware)).min(count);
        if taken == 0 {
            return 0;
        }
        match self.goods.take_in(Stack::new(Item::of(ware), taken)) {
            true => taken,
            false => 0,
        }
    }

    /// What a porter brings it as it is, `ware` all of it -- a tool with
    /// its wear, food as stale as it got -- laid out up to full: how many it
    /// took, the first of them.
    pub fn deliver_stacks(&mut self, ware: ItemKey, stacks: &[Stack]) -> u16 {
        let mut room = STALL_HOLDS.saturating_sub(self.held(ware));
        let mut taken = 0;
        for stack in stacks {
            let part = Stack {
                count: stack.count.min(room),
                ..*stack
            };
            if part.count == 0 || !self.goods.take_in(part) {
                break;
            }
            room -= part.count;
            taken += part.count;
        }
        taken
    }

    /// Its counter as of `now`, to be looked at and bought from.
    pub fn goods(&mut self, wares: &[ItemKey], per_day: f64, now: WorldTime) -> &mut Pack<Stack> {
        self.settle(wares, per_day, now);
        &mut self.goods
    }
}

/// Whatever on a shelf is no longer what `sold` says it serves cleared off
/// it: a keeper throws out what has turned rather than sell it.
fn throw_out(goods: &mut Pack<Stack>, sold: impl Fn(ItemKey) -> bool) {
    for slot in &mut goods.slots {
        if slot.is_some_and(|held| held.item.row().is_none_or(|key| !sold(key))) {
            *slot = None;
        }
    }
}

/// Meals an inn's larder holds full, where its row gives it no capacity.
pub const LARDER_HOLDS: u16 = 40;

/// Meals an inn serves in a day.
pub const EATEN_PER_DAY: f64 = 30.0;

/// Share of its larder below which an inn sends to the city for more.
pub const SENDS_BELOW: f64 = 0.35;

/// An inn's food as of a moment, its [`meals`] in squares: eaten through by
/// the clock, and filled only by what is fetched.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct Larder {
    goods: Pack<Stack>,
    /// Meals eaten but not yet taken off the shelf: the part of one owed.
    eaten: f64,
    at: WorldTime,
}

impl Larder {
    /// A larder full at `now`.
    pub fn full(most: u16, now: WorldTime) -> Larder {
        let mut larder = Larder {
            goods: Pack::of(LARDER_SQUARES),
            eaten: 0.0,
            at: now,
        };
        larder.fill(most);
        larder
    }

    /// A larder holding up to `most` as it is first looked in: a day's
    /// eating of the meals some trade makes, as if porters had been bringing
    /// them, and nothing nobody makes.
    pub fn found(most: u16, now: WorldTime) -> Larder {
        let mut larder = Larder {
            goods: Pack::of(LARDER_SQUARES),
            eaten: 0.0,
            at: now,
        };
        let menu: Vec<ItemKey> = meals()
            .iter()
            .copied()
            .filter(|meal| crate::villagers::made_by_a_trade(*meal))
            .collect();
        let want = (EATEN_PER_DAY as u16).min(most);
        let mut refused = 0;
        let mut turn = 0;
        while !menu.is_empty() && larder.held() < want && refused < menu.len() {
            let one = Stack::new(Item::Thing(menu[turn % menu.len()]), 1);
            turn += 1;
            refused = match larder.goods.take_in(one) {
                true => 0,
                false => refused + 1,
            };
        }
        larder
    }

    fn held(&self) -> u16 {
        self.goods.count(|_| true)
    }

    /// A meal of each kind in turn until it holds `most`, or its squares
    /// are full.
    fn fill(&mut self, most: u16) {
        let menu = meals();
        if menu.is_empty() {
            return;
        }
        let mut turn = usize::from(self.held());
        // Stops once a whole round of the menu finds no room.
        let mut refused = 0;
        while self.held() < most && refused < menu.len() {
            let meal = Stack::new(Item::Thing(menu[turn % menu.len()]), 1);
            turn += 1;
            refused = match self.goods.take_in(meal) {
                true => 0,
                false => refused + 1,
            };
        }
    }

    /// Brought up to `now`, what has been eaten since it was last looked in.
    fn settle(&mut self, now: WorldTime) {
        if self.goods.spoil(Where::Open, now) {
            throw_out(&mut self.goods, |key| meals().contains(&key));
        }
        self.goods.settle(Where::Open, now);
        let days = (now.days() - self.at.days()).max(0.0);
        self.at = WorldTime::from_days(now.days().max(self.at.days()));
        self.eaten += days * EATEN_PER_DAY;
        while self.eaten >= 1.0 && self.goods.spend_one(|_| true) {
            self.eaten -= 1.0;
        }
        if self.held() == 0 {
            self.eaten = 0.0;
        }
    }

    /// Meals it holds at `now`.
    pub fn now(&mut self, now: WorldTime) -> f64 {
        self.settle(now);
        f64::from(self.held())
    }

    /// Whether it is low enough at `now` to send for more.
    pub fn low(&mut self, most: u16, now: WorldTime) -> bool {
        self.now(now) < f64::from(most) * SENDS_BELOW
    }

    /// Meals a porter brings at `now`, up to `most`: how many it took.
    pub fn deliver(&mut self, meal: ItemKey, count: u16, most: u16, now: WorldTime) -> u16 {
        self.deliver_stacks(&[Stack::fresh(Item::Thing(meal), count, now)], most, now)
    }

    /// Meals a porter brings at `now` as they are, up to `most`: how many
    /// it took, the first of them.
    pub fn deliver_stacks(&mut self, stacks: &[Stack], most: u16, now: WorldTime) -> u16 {
        self.settle(now);
        let mut taken = 0;
        for stack in stacks {
            let one = Stack { count: 1, ..*stack };
            for _ in 0..stack.count {
                if self.held() >= most || !self.goods.take_in(one) {
                    return taken;
                }
                taken += 1;
            }
        }
        taken
    }

    /// Its shelf as of `now`, to be looked in and drawn on.
    pub fn goods(&mut self, now: WorldTime) -> &mut Pack<Stack> {
        self.settle(now);
        &mut self.goods
    }
}

/// How many meals an inn offering `services` keeps full: one that offers food
/// and beds both.
pub fn larder(services: &[Service]) -> Option<u16> {
    if !offers(services, Offer::Sleep) {
        return None;
    }
    services
        .iter()
        .find(|service| service.kind == Offer::Food)
        .map(|service| match u16::try_from(service.capacity) {
            Ok(0) | Err(_) => LARDER_HOLDS,
            Ok(most) => most,
        })
}

/// How many drinks a store offering `services` holds full.
pub fn holds(services: &[Service]) -> Option<u16> {
    services
        .iter()
        .find(|service| service.kind == Offer::Storage)
        .map(|service| match u16::try_from(service.capacity) {
            Ok(0) | Err(_) => STORE_HOLDS,
            Ok(most) => most,
        })
}

/// Squares in a player's vault.
pub const VAULT_SQUARES: usize = 36;

/// Whether `at` is inside a bank: a house whose row offers banking, laid by
/// a settlement's row or by a generated place.
pub fn bank_at(at: Vec2) -> bool {
    let tile = crate::world_to_tile(at);
    let within =
        |corner: IVec2, size: IVec2| tile.cmpge(corner).all() && tile.cmplt(corner + size).all();
    crate::settlement::standing().any(|standing| {
        offers(&standing.building.services, Offer::Bank)
            && within(standing.lot.corner, standing.plan.size())
    }) || crate::generated::find(tile, |place| {
        place
            .houses
            .iter()
            .any(|raised| {
                offers(&raised.building.services, Offer::Bank)
                    && within(raised.house.corner, raised.house.plan.size())
            })
            .then_some(())
    })
    .is_some()
}

/// Whether `services` include `offer`.
pub fn offers(services: &[Service], offer: Offer) -> bool {
    services.iter().any(|service| service.kind == offer)
}

/// Where a building of row `id` is walked to: the middle of the tile inside
/// its way in, as it stands at `corner` facing `facing` in `style`.
pub fn way_in(id: RowId, corner: IVec2, facing: Side, style: Style) -> Option<Vec2> {
    let plan = crate::estate::plan_of(crate::settlement::building(id), facing, style).ok()?;
    let door = plan.entrance()?.tile;
    let tile = corner + door;
    let size = crate::chunk::TILE_SIZE as f32;
    Some((tile.as_vec2() + Vec2::splat(0.5)) * size)
}

/// Where the wounded are put to bed in a building of row `id`, as it stands
/// at `corner` facing `facing` in `style`: beside each of its infirmary's
/// beds, none where it has none.
pub fn sickbeds(
    id: RowId,
    corner: IVec2,
    facing: Side,
    style: Style,
) -> Vec<crate::villagers::Spot> {
    crate::estate::plan_of(crate::settlement::building(id), facing, style).map_or_else(
        |_| Vec::new(),
        |plan| {
            crate::villagers::sickbeds(&crate::structures::House {
                id: 0,
                corner,
                plan,
            })
        },
    )
}

/// How much of [`MENDS_PER_SECOND`] a body is mended at a door rather than
/// abed: what a building with no bed free, or none at all, can do for it.
pub const AT_THE_DOOR: f32 = 0.5;

/// Whether a body with `now` of `most` health wants mending.
pub fn wants_mending(now: u32, most: u32) -> bool {
    most > 0 && (now as f32) < most as f32 * MENDS_BELOW
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store, a stall and a larder are first found holding only what a
    /// trade of their place makes: half a store's drinks, half of each
    /// stall ware a trade makes, and a day's eating of meals somebody makes.
    #[test]
    fn what_is_first_found_was_made_by_somebody() {
        let dawn = WorldTime::from_days(3.0);
        assert_eq!(
            Stock::found(STORE_HOLDS, dawn).now(STORE_HOLDS, dawn),
            STORE_HOLDS / 2
        );
        let greens = items::item::GREENS;
        assert_eq!(Stall::found(&[greens], dawn).held(greens), STALL_HOLDS / 2);
        let mut larder = Larder::found(LARDER_HOLDS, dawn);
        assert!(larder.now(dawn) > 0.0);
        assert!(larder.now(dawn) <= EATEN_PER_DAY);
        assert!(larder.goods(dawn).slots.iter().flatten().all(|stack| {
            matches!(stack.item, Item::Thing(key) if crate::villagers::made_by_a_trade(key))
        }));
    }

    /// A store hands out real drinks, holds only what it is brought once
    /// drawn dry, and never more than full.
    #[test]
    fn a_store_hands_out_real_drinks_and_holds_what_it_is_brought() {
        let dawn = WorldTime::from_days(3.0);
        let mut store = Stock::full(STORE_HOLDS, dawn);
        assert_eq!(store.now(STORE_HOLDS, dawn), STORE_HOLDS);
        assert_eq!(store.take(30, STORE_HOLDS, dawn), STORE_HOLDS);
        assert_eq!(store.goods(STORE_HOLDS, dawn).used(), 0);
        let later = WorldTime::from_days(9.0);
        assert_eq!(store.now(STORE_HOLDS, later), 0, "brewed from nothing");
        assert_eq!(store.deliver(5, STORE_HOLDS, later), 5);
        assert!(
            store
                .goods(STORE_HOLDS, later)
                .slots
                .iter()
                .flatten()
                .all(|held| held.item.drink().is_some())
        );
        assert_eq!(store.deliver(99, STORE_HOLDS, later), STORE_HOLDS - 5);
        assert_eq!(store.now(STORE_HOLDS, later), STORE_HOLDS);
        assert!(crate::villagers::made_by_a_trade(DRINKS[0]));
    }

    #[test]
    fn a_larder_holds_a_menu_of_real_meals() {
        assert!(
            meals().len() >= 3,
            "the itemdb has too few meals: {:?}",
            meals()
        );
        let mut larder = Larder::full(LARDER_HOLDS, WorldTime::from_days(1.0));
        let shelf = larder.goods(WorldTime::from_days(1.0));
        let mut kinds: Vec<Item> = Vec::new();
        for held in shelf.slots.iter().flatten() {
            if !kinds.contains(&held.item) {
                kinds.push(held.item);
            }
        }
        assert!(kinds.len() >= 3, "one meal on the menu: {kinds:?}");
        assert!(
            kinds
                .iter()
                .all(|item| matches!(item, Item::Thing(key) if meals().contains(key)))
        );
    }

    /// A larder is eaten through by the day, sends for more once low, and
    /// holds only what is brought it.
    #[test]
    fn a_larder_runs_low_and_holds_what_is_brought() {
        let dawn = WorldTime::from_days(3.0);
        let mut larder = Larder::full(LARDER_HOLDS, dawn);
        assert!(!larder.low(LARDER_HOLDS, dawn));
        let late = WorldTime::from_days(3.0 + 1.0);
        assert!(larder.low(LARDER_HOLDS, late));
        assert_eq!(larder.now(WorldTime::from_days(9.0)), 0.0);
        let later = WorldTime::from_days(9.0);
        assert_eq!(larder.deliver(meals()[0], 5, LARDER_HOLDS, later), 5);
        assert_eq!(larder.now(later), 5.0);
    }

    /// A stall bought out is laid out again through the day, the ware it is
    /// shortest of first, and never past full.
    #[test]
    fn a_stall_bought_out_is_laid_out_again() {
        let wares = [items::item::COIN, DRINKS[0]];
        let dawn = WorldTime::from_days(3.0);
        let mut stall = Stall::full(&wares, dawn);
        let held = |stall: &mut Stall, ware: ItemKey, now: WorldTime| {
            stall
                .goods(&wares, 12.0, now)
                .count(|stack| stack.item == Item::Thing(ware))
        };
        assert_eq!(held(&mut stall, wares[0], dawn), STALL_HOLDS);
        for _ in 0..STALL_HOLDS {
            assert!(
                stall
                    .goods(&wares, 12.0, dawn)
                    .spend_one(|stack| stack.item == Item::Thing(wares[0]))
            );
        }
        assert_eq!(held(&mut stall, wares[0], dawn), 0);
        let later = WorldTime::from_days(3.0 + 6.0 / 24.0);
        assert_eq!(
            held(&mut stall, wares[0], later),
            3,
            "half a day's worth back by midday"
        );
        assert_eq!(held(&mut stall, wares[1], later), STALL_HOLDS);
        assert_eq!(
            held(&mut stall, wares[0], WorldTime::from_days(9.0)),
            STALL_HOLDS
        );
    }

    /// What a farm grows comes back to a stall only when it is brought,
    /// never by the clock, and no more than a full counter's worth.
    #[test]
    fn a_stalls_greens_come_only_from_the_farm() {
        let greens = items::item::GREENS;
        assert!(crate::villagers::made_by_a_trade(greens));
        let wares = [greens];
        let dawn = WorldTime::from_days(3.0);
        let mut stall = Stall::full(&wares, dawn);
        for _ in 0..STALL_HOLDS {
            stall
                .goods(&wares, 12.0, dawn)
                .spend_one(|stack| stack.item == Item::Thing(greens));
        }
        stall.goods(&wares, 12.0, WorldTime::from_days(9.0));
        assert_eq!(stall.held(greens), 0, "greens out of nowhere");
        assert_eq!(stall.deliver(greens, 4), 4);
        assert_eq!(stall.deliver(greens, 40), STALL_HOLDS - 4);
        assert_eq!(stall.held(greens), STALL_HOLDS);
    }

    /// A ware is its row's price on a full shelf and dearer as it runs out,
    /// and a stall never offers more for one than it asks.
    #[test]
    fn a_ware_runs_dearer_as_it_runs_short() {
        let key = items::item::APPLE;
        assert_eq!(price_now(key, STALL_HOLDS), items::price(key));
        assert_eq!(price_now(key, 40), items::price(key));
        assert!(price_now(key, 0) > items::price(key));
        for held in 0..=STALL_HOLDS {
            assert!(price_now(key, held) >= price_now(key, held + 1));
            assert!(offer_now(key, held) <= price_now(key, held));
        }
    }

    /// Inside a bank a vault is reached; out in the square it is not.
    #[test]
    fn a_bank_is_where_its_house_stands() {
        let bank = crate::settlement::standing()
            .find(|standing| offers(&standing.building.services, Offer::Bank))
            .expect("a bank stands somewhere");
        let tile = crate::TILE_SIZE as f32;
        let inside = (bank.lot.corner.as_vec2() + bank.plan.size().as_vec2() / 2.0) * tile;
        assert!(bank_at(inside));
        let outside = (bank.lot.corner.as_vec2() - Vec2::splat(3.0)) * tile;
        assert!(!bank_at(outside));
    }

    /// A barracks puts its wounded to bed upstairs in its infirmary, and
    /// those beds are nobody's household's.
    #[test]
    fn a_barracks_puts_its_wounded_to_bed_in_its_infirmary() {
        let row = crate::settlement::buildings()
            .iter()
            .find(|row| row.id == RowId::of("barracks"))
            .expect("a barracks row");
        let beds = sickbeds(row.id, IVec2::ZERO, Side::South, Style::ROW);
        assert!(beds.len() >= 2, "an infirmary of {} beds", beds.len());
        let (first, second) = (beds[0], beds[1]);
        assert_ne!(first, second, "two beds stand as one");
        assert!(first.storey.0 > 0, "the infirmary is upstairs");
        let plan = crate::estate::plan_of(row, Side::South, Style::ROW).unwrap();
        let house = crate::structures::House {
            id: 0,
            corner: IVec2::ZERO,
            plan,
        };
        let sleeps = crate::villagers::sleepers_beds(&house);
        assert!(
            !sleeps.contains(&first),
            "a household sleeps in the infirmary"
        );
    }

    /// The church keeps an infirmary too: a chapel by its door, a cathedral
    /// over its porch.
    #[test]
    fn a_chapel_and_a_cathedral_keep_an_infirmary() {
        for slug in ["chapel", "cathedral"] {
            let beds = sickbeds(RowId::of(slug), IVec2::ZERO, Side::South, Style::ROW);
            assert!(beds.len() >= 2, "a {slug} of {} sickbeds", beds.len());
        }
    }

    /// A storehouse row's way in is found, and stands on its door tile.
    #[test]
    fn a_storehouse_is_walked_in_at_its_door() {
        let row = crate::settlement::buildings()
            .iter()
            .find(|row| holds(&row.services).is_some())
            .expect("a building keeps a store");
        let at = way_in(row.id, IVec2::ZERO, Side::South, Style::ROW).expect("no way in");
        assert!(at.is_finite());
    }
}
