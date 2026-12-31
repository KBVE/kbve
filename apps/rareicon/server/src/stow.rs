//! Stacks moved between stores. A client moves them about one of its bodies'
//! bags, hands them between its own bodies, or opens a cart's bed or a shop's
//! shelf it can reach, is told what is in it while it stays open, and loads
//! and unloads it. A cart is nobody's until a player first loads it, and then
//! shut to everyone else; a barrel is its household's or its town's, shut to
//! every player; a shop sells what it keeps at its row's price. A thief who
//! picks any of their locks takes freely until they shut it or walk off.
//! A garment comes off, or goes on, between a body's back and any of these
//! its bag or an open store under the same rule, so a sword in hand is
//! dragged straight into a wagon.

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Companion, Laden, Look, Position, PutOn, Store, Storey, Stow, TakeOff, Wearing,
};
use mmorpg_net::{GameChannel, PlayerId, TargetId};
use rareicon_world::WorldTime;
use rareicon_world::estate::Town;
use rareicon_world::items::{self, Heap, Item, Pack, Slot, Stack, in_hand_reach};
use rareicon_world::make;
use rareicon_world::money::Purse;
use rareicon_world::settlement::{Building, Services};
use rareicon_world::stock;
use rareicon_world::structures::{House, HouseKey};
use rareicon_world::transport::cart::{self, Cargo, CartId, CartPose};
use rareicon_world::vessel::{self, Keeper, Vessel};
use rareicon_world::wear::Where;

use crate::hours::Hours;
use crate::pack::{Carrying, named};
use crate::purse::{Purses, Till};
use crate::supply::Larders;
use crate::thievery::{Shunned, Warrants};
use crate::upkeep::Stocks;
use rareicon_world::quests::Deed;

pub struct StowPlugin;

impl Plugin for StowPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Beds>()
            .init_resource::<Lookers>()
            .init_resource::<Stalls>()
            .init_resource::<Purses>()
            .init_resource::<Warrants>()
            .add_message::<Picked>()
            .add_message::<Shunned>()
            .add_systems(Update, hear_picks)
            .add_systems(
                FixedUpdate,
                (
                    hear_looks,
                    hear_stows,
                    hear_changes,
                    shut_the_far,
                    tell_lookers,
                )
                    .chain(),
            );
    }
}

/// Every cart's bed anything has been asked of, made empty the first time,
/// every barrel's, found with what its house does the first time, and who
/// has picked what.
#[derive(Resource, Debug, Default)]
pub(crate) struct Beds {
    beds: HashMap<CartId, Cargo>,
    vessels: Barrels,
    /// Each player's vault, made empty the first time it is opened.
    vaults: HashMap<u64, Pack<Stack>>,
    /// Each bought house's owner, by its number: whose its barrels are.
    homes: HashMap<u16, u64>,
    /// Beds and shelves changed since their lookers were last told.
    stirred: HashSet<Store>,
    /// Vessels taken back up since their lookers were last told.
    gone: HashSet<Store>,
    /// Carts, barrels and shops a player has picked the lock of, open to
    /// them free until they shut it or walk off.
    picked: HashSet<(Store, u64)>,
    /// Each house's making, by its key, from the first time one of its
    /// stores was looked in: by its number alone, a generated house sixteen
    /// regions off was given another's stores.
    workshops: HashMap<HouseKey, Workshop>,
    /// Each house whose stores have been found with what it does.
    seeded: HashSet<HouseKey>,
    /// Each house whose worker has walked out for want of pay: it makes
    /// nothing until they are paid.
    idle: HashSet<HouseKey>,
    /// Each house its household left, and when: it eats and makes nothing
    /// until another comes to it.
    left: HashMap<HouseKey, Left>,
    /// Vessels whose goods moved since the last sweep: `stirred` is emptied
    /// every tick, and a look restamps goods nothing moved in.
    moved: HashSet<Vessel>,
    /// Baked houses with something to write since the last sweep.
    unsaved: HashMap<HouseKey, House>,
    /// What a past process left in each store, until it is first looked in:
    /// what stands there is not asked at boot, where it may lay a place out.
    unopened: HashMap<Vessel, Pack<Stack>>,
    /// A past process's making and eating, until the workshop is first made.
    unworked: HashMap<HouseKey, Working>,
    /// Houses a crash may have lost a tool from, until first looked in.
    unchecked: HashSet<HouseKey>,
}

/// A house its household left.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Left {
    /// When they left.
    pub at: WorldTime,
    pub house: House,
    /// The place it stands in.
    pub town: Town,
    /// Whether they worked a trade: work is what a place is settled for
    /// first.
    pub works: bool,
}

/// What a house's trade makes into its stores, and which they are.
#[derive(Debug, Clone)]
struct Workshop {
    house: House,
    /// Who makes here, each with their making as of when last settled: one
    /// makes nothing while their household is gone.
    makers: Vec<(make::Maker, make::Made)>,
    stores: Vec<Vessel>,
    /// Its household, and what they have eaten.
    eaters: u16,
    eaten: make::Eaten,
}

/// A workshop's making and eating as they stood, each maker's by its place
/// among them.
#[derive(Debug, Clone)]
pub(crate) struct Working {
    pub made: Vec<make::Made>,
    pub eaten: make::Eaten,
}

/// All that outlives the process of a baked house, in one piece: goods
/// without `seeded` are found again on top of what is kept, and `seeded`
/// without goods leaves it empty for good.
#[cfg(feature = "sqlite")]
#[derive(Debug, Clone)]
pub(crate) struct Household {
    pub seeded: bool,
    pub stores: Vec<(Vessel, Pack<Stack>)>,
    pub working: Option<Working>,
    pub left: Option<Left>,
}

/// What a barrel holds, and whose it is.
#[derive(Debug, Clone)]
struct Barrel {
    keeper: Keeper,
    goods: Pack<Stack>,
    /// What it keeps, from its piece's row, worked out once: asked of the
    /// piece every time a house's stores were made up, it was most of what
    /// making them up cost.
    kept: Vec<items::ItemKey>,
    /// How fast what is in it wears, from the same row, worked out with it.
    at: Where,
}

/// Every barrel held, by where it stands. In a list indexed by place rather
/// than a map, so any number of a house's are had at once by their keys: a
/// map gave up at twelve, and a house with more -- an inn, a warehouse --
/// walked every barrel in the world each time its stores were made up, which
/// was most of a haul's look.
#[derive(Debug, Default)]
struct Barrels {
    at: rareicon_world::memo::TileMap<Vessel, usize>,
    held: Vec<(Vessel, Barrel)>,
}

impl Barrels {
    fn contains_key(&self, at: &Vessel) -> bool {
        self.at.contains_key(at)
    }

    fn get(&self, at: &Vessel) -> Option<&Barrel> {
        self.at.get(at).map(|k| &self.held[*k].1)
    }

    fn get_mut(&mut self, at: &Vessel) -> Option<&mut Barrel> {
        self.at.get(at).map(|k| &mut self.held[*k].1)
    }

    /// `make` held at `at` unless something is already: whether it was.
    fn insert_vacant(&mut self, at: Vessel, make: impl FnOnce() -> Barrel) -> bool {
        if self.at.contains_key(&at) {
            return false;
        }
        self.at.insert(at, self.held.len());
        self.held.push((at, make()));
        true
    }

    fn remove(&mut self, at: &Vessel) -> Option<Barrel> {
        let k = self.at.remove(at)?;
        let (_, barrel) = self.held.swap_remove(k);
        if let Some((moved, _)) = self.held.get(k) {
            self.at.insert(*moved, k);
        }
        Some(barrel)
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = (&Vessel, &mut Barrel)> {
        self.held.iter_mut().map(|(at, barrel)| (&*at, barrel))
    }

    /// The barrels at `stores` that are held, each once, in the order of
    /// `stores`.
    fn many_mut(&mut self, stores: &[Vessel]) -> Few<&mut Barrel> {
        let mut by_place: Few<(usize, usize)> = Few::new();
        for at in stores {
            if let Some(k) = self.at.get(at)
                && !by_place.iter().any(|(held, _)| held == k)
            {
                by_place.push((*k, by_place.len()));
            }
        }
        let mut found: Few<Option<&mut Barrel>> = by_place.iter().map(|_| None).collect();
        by_place.sort_unstable();
        let (mut rest, mut past) = (&mut self.held[..], 0);
        for (k, order) in by_place {
            let (_, from) = std::mem::take(&mut rest).split_at_mut(k - past);
            let (this, after) = from.split_first_mut().expect("indexed where it is held");
            found[order] = Some(&mut this.1);
            (rest, past) = (after, k + 1);
        }
        found.into_iter().flatten().collect()
    }
}

#[cfg(test)]
impl std::ops::Index<&Vessel> for Barrels {
    type Output = Barrel;

    fn index(&self, at: &Vessel) -> &Barrel {
        self.get(at).expect("a barrel held there")
    }
}

/// A house's stores, or what is in them: a few, so kept off the heap. Of
/// a realm's houses, about one in seventy holds more than 24.
type Few<T> = smallvec::SmallVec<[T; 24]>;

/// The goods of each of some stores, what each is kept with, and how it
/// keeps it.
type Laid<'a> = (
    Few<&'a mut Pack<Stack>>,
    Few<&'a [items::ItemKey]>,
    Few<Where>,
);

/// [`Beds::stores`] of `stores` already held.
fn laid<'a>(vessels: &'a mut Barrels, stores: &[Vessel]) -> Laid<'a> {
    let mut found = (Few::new(), Few::new(), Few::new());
    for Barrel {
        goods, kept, at, ..
    } in vessels.many_mut(stores)
    {
        found.0.push(goods);
        found.1.push(&kept[..]);
        found.2.push(*at);
    }
    found
}

/// What a vessel at `at` keeps, [`vessel::kept_in`], and how it keeps it,
/// [`vessel::keeps`].
fn kept_at(at: Vessel) -> (Vec<items::ItemKey>, Where) {
    at.piece().map_or((Vec::new(), Where::Open), |(piece, _)| {
        (vessel::kept_in(&piece), vessel::keeps(&piece))
    })
}

#[cfg(feature = "sqlite")]
impl Beds {
    pub(crate) fn vaults(&self) -> impl Iterator<Item = (u64, &Pack<Stack>)> {
        self.vaults.iter().map(|(owner, vault)| (*owner, vault))
    }

    pub(crate) fn lay_back_vault(&mut self, owner: u64, vault: Pack<Stack>) {
        self.vaults.insert(owner, vault);
    }

    pub(crate) fn beds(&self) -> impl Iterator<Item = (CartId, &Cargo)> {
        self.beds.iter().map(|(cart, cargo)| (*cart, cargo))
    }

    pub(crate) fn lay_back_bed(&mut self, cart: CartId, cargo: Cargo) {
        self.beds.insert(cart, cargo);
    }

    /// What has moved since this was last asked: vessels, and baked houses.
    pub(crate) fn take_moved(&mut self) -> (HashSet<Vessel>, HashMap<HouseKey, House>) {
        (
            std::mem::take(&mut self.moved),
            std::mem::take(&mut self.unsaved),
        )
    }

    /// What is in the vessel at `at`, looked in yet or not.
    pub(crate) fn goods_at(&self, at: Vessel) -> Option<&Pack<Stack>> {
        self.vessels
            .get(&at)
            .map(|barrel| &barrel.goods)
            .or_else(|| self.unopened.get(&at))
    }

    pub(crate) fn household(&self, house: &House) -> Household {
        let key = house.key();
        let shop = self.workshops.get(&key);
        let stores = shop.map_or_else(|| make::stores_of(house), |shop| shop.stores.clone());
        Household {
            seeded: self.seeded.contains(&key),
            stores: stores
                .into_iter()
                .filter_map(|at| Some((at, self.goods_at(at)?.clone())))
                .collect(),
            working: shop
                .map(|shop| Working {
                    made: shop.makers.iter().map(|(_, made)| *made).collect(),
                    eaten: shop.eaten,
                })
                .or_else(|| self.unworked.get(&key).cloned()),
            left: self.left.get(&key).copied(),
        }
    }

    pub(crate) fn lay_back_household(&mut self, key: HouseKey, kept: Household) {
        if kept.seeded {
            self.seeded.insert(key);
        }
        self.unopened.extend(kept.stores);
        if let Some(working) = kept.working {
            self.unworked.insert(key, working);
        }
        if let Some(left) = kept.left {
            self.left.insert(key, left);
        }
    }

    pub(crate) fn lay_back_barrel(&mut self, at: Vessel, goods: Pack<Stack>) {
        self.unopened.insert(at, goods);
    }

    /// Held at once rather than waiting on a look: nothing is laid at `at`
    /// for [`Beds::unfilled`] to find.
    pub(crate) fn lay_back_set_down(&mut self, at: Vessel, owner: u64, goods: Pack<Stack>) {
        self.vessels.insert_vacant(at, || Barrel {
            keeper: Keeper::Player(owner),
            goods,
            kept: Vec::new(),
            at: Where::Open,
        });
    }

    /// Every house kept so far looked over for its tool as it is first opened.
    pub(crate) fn check_tools(&mut self) {
        self.unchecked.extend(self.seeded.iter().copied());
    }
}

impl Beds {
    fn of(&mut self, cart: CartId) -> Option<&mut Cargo> {
        let kind = cart::laid().get(usize::from(cart.0))?.kind;
        Some(self.beds.entry(cart).or_insert_with(|| Cargo::empty(kind)))
    }

    fn vessel(&mut self, at: Vessel) -> Option<&mut Barrel> {
        if !self.vessels.contains_key(&at) {
            self.unfilled(at)?;
            self.seed_house_of(at);
        }
        self.vessels.get_mut(&at)
    }

    /// `at` as it stands before anything is put in it: empty, and its
    /// house's holder's or its household's or the town's.
    fn unfilled(&mut self, at: Vessel) -> Option<()> {
        let (_, squares) = at.piece()?;
        let keeper = keeper_of(&self.homes, at);
        let goods = self.unopened.remove(&at);
        self.vessels.insert_vacant(at, || {
            let (kept, at) = kept_at(at);
            Barrel {
                keeper,
                goods: goods.unwrap_or_else(|| Pack::of(squares)),
                kept,
                at,
            }
        });
        Some(())
    }

    /// The house `at` is a store of found with what it does
    /// ([`make::seeded`]), once: every store of it there first, so nothing
    /// is found twice.
    fn seed_house_of(&mut self, at: Vessel) {
        let Some(house) = rareicon_world::structures::house_at(at.middle()) else {
            return;
        };
        let stores = make::stores_of(&house);
        if !stores.contains(&at) {
            return;
        }
        let tool = || crate::tools::wanted_by(&house).and_then(crate::tools::tool_for);
        if !self.seeded.insert(house.key()) {
            if self.unchecked.remove(&house.key())
                && let Some(tool) = tool()
            {
                self.find_tool(&house, &stores, tool);
            }
            return;
        }
        self.note(&house);
        for store in &stores {
            self.unfilled(*store);
        }
        for (item, count) in make::seeded(&house) {
            self.put_stack(&house, Stack::new(Item::of(item), count));
        }
        if let Some(tool) = tool() {
            self.put_stack(&house, Stack::new(Item::of(tool), 1));
        }
    }

    /// A tool in hand when a process died went with it, and with `seeded`
    /// kept nothing would give the house another.
    fn find_tool(&mut self, house: &House, stores: &[Vessel], tool: items::ItemKey) {
        for store in stores {
            self.unfilled(*store);
        }
        let held = stores.iter().any(|store| {
            self.vessels
                .get(store)
                .is_some_and(|barrel| barrel.goods.count(|stack| stack.item.is(tool)) > 0)
        });
        if !held {
            self.put_stack(house, Stack::new(Item::of(tool), 1));
        }
    }

    /// `house` to be written at the next sweep, if it outlives the process.
    fn note(&mut self, house: &House) {
        let key = house.key();
        if key.region.is_none() {
            self.unsaved.insert(key, *house);
        }
    }

    /// `stores` of `house` told to whoever has them open, and kept.
    fn stir(&mut self, house: &House, stores: &[Vessel]) {
        self.note(house);
        self.stirred
            .extend(stores.iter().map(|at| Store::Vessel(*at)));
    }

    /// `store`, which something was moved in or out of, told and kept.
    fn stir_one(&mut self, store: Store) {
        self.stirred.insert(store);
        if let Store::Vessel(at) = store {
            self.moved.insert(at);
        }
    }

    /// A vessel `owner` set down at `at`, empty, unless something is held
    /// there already.
    pub(crate) fn set_down(&mut self, at: Vessel, owner: u64, squares: usize) -> bool {
        self.vessels.insert_vacant(at, || {
            let (kept, at) = kept_at(at);
            Barrel {
                keeper: Keeper::Player(owner),
                goods: Pack::of(squares),
                kept,
                at,
            }
        })
    }

    /// `house` held by `owner`: every barrel in it is theirs from now on.
    pub(crate) fn held(&mut self, house: u16, owner: u64) {
        self.homes.insert(house, owner);
        self.rekeep(house);
    }

    /// `house` held by nobody: its barrels back to its town.
    pub(crate) fn let_go(&mut self, house: u16) {
        self.homes.remove(&house);
        self.rekeep(house);
    }

    /// `cart` held by `owner`: its bed theirs and their party's alone.
    pub(crate) fn cart_held(&mut self, cart: CartId, owner: u64) {
        if let Some(cargo) = self.of(cart) {
            cargo.owner = Some(owner);
        }
    }

    /// `cart` held by nobody: its bed open again.
    pub(crate) fn cart_let_go(&mut self, cart: CartId) {
        if let Some(cargo) = self.beds.get_mut(&cart) {
            cargo.owner = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn cart_opens_for(&self, cart: CartId, player: u64) -> bool {
        self.may_open(Store::Cart(cart), player)
    }

    /// Who holds `house`, if anyone.
    pub(crate) fn holder_of(&self, house: u16) -> Option<u64> {
        self.homes.get(&house).copied()
    }

    /// Every barrel in `house` kept as its holding now says.
    fn rekeep(&mut self, house: u16) {
        for (at, barrel) in self.vessels.iter_mut() {
            if rareicon_world::structures::house_at(at.middle()).is_some_and(|it| it.id == house) {
                barrel.keeper = keeper_of(&self.homes, *at);
            }
        }
    }

    /// The vessel `owner` set down at `at` taken back up, if it is theirs and
    /// empty; anyone who had picked its latch loses it with it.
    pub(crate) fn take_up(&mut self, at: Vessel, owner: u64) -> bool {
        let Some(kept) = self.vessels.get(&at) else {
            return false;
        };
        if kept.keeper != Keeper::Player(owner) || kept.goods.used() > 0 {
            return false;
        }
        self.vessels.remove(&at);
        self.picked.retain(|(store, _)| *store != Store::Vessel(at));
        self.gone.insert(Store::Vessel(at));
        true
    }

    /// The house `store` stands in brought up to `now`: what its trade has
    /// made since it was last looked in put in its stores, and what that
    /// used taken out.
    fn make_up(&mut self, store: Store, now: WorldTime) {
        let Store::Vessel(at) = store else {
            return;
        };
        if let Some(house) = rareicon_world::structures::house_at(at.middle()) {
            self.make_up_house(&house, now);
        }
    }

    /// Every workshop of a generated house whose place `streamed_out`.
    pub(crate) fn forget_houses(&mut self, streamed_out: impl Fn(HouseKey) -> bool) {
        self.workshops.retain(|key, _| !streamed_out(*key));
    }

    /// Every house `moved` says no longer stands where it stood let go,
    /// standing empty or not: its lot holds another building now.
    pub(crate) fn forget_moved(&mut self, moved: impl Fn(HouseKey) -> bool) {
        self.workshops.retain(|key, _| !moved(*key));
        self.left.retain(|key, _| !moved(*key));
    }

    fn workshop(&mut self, house: &House, now: WorldTime) -> &mut Workshop {
        let left = self.left.contains_key(&house.key());
        let kept = self.unworked.remove(&house.key());
        self.workshops.entry(house.key()).or_insert_with(|| {
            let makers = make::makers(house);
            // By place among them, so a changed roster starts over.
            let made = kept
                .as_ref()
                .map(|kept| &kept.made)
                .filter(|made| made.len() == makers.len());
            Workshop {
                house: *house,
                makers: makers
                    .into_iter()
                    .enumerate()
                    .map(|(at, maker)| {
                        let made = made.map_or(make::Made::since(now), |made| made[at]);
                        (maker, made)
                    })
                    .collect(),
                stores: make::stores_of(house),
                eaters: if left { 0 } else { make::eaters(house) },
                eaten: kept.map_or(make::Eaten::since(now), |kept| kept.eaten),
            }
        })
    }

    /// Whether `villager`'s household has left its house.
    pub(crate) fn has_left(&self, villager: &rareicon_world::villagers::Villager) -> bool {
        self.left.keys().any(|key| villager.lives_at(*key))
    }

    /// `house` and every workshop whose worker lives in it, settled to `now`
    /// as they stand before its household comes or goes.
    fn make_up_worked_by(&mut self, house: &House, now: WorldTime) {
        let key = house.key();
        let worked: Vec<House> = self
            .workshops
            .values()
            .filter(|shop| {
                shop.house.key() != key && shop.makers.iter().any(|(maker, _)| maker.home == key)
            })
            .map(|shop| shop.house)
            .collect();
        self.make_up_house(house, now);
        for other in &worked {
            self.make_up_house(other, now);
        }
    }

    /// Whether the household that left `key` worked a trade.
    pub(crate) fn works_a_trade(&self, key: HouseKey) -> bool {
        self.left.get(&key).is_some_and(|left| left.works)
    }

    /// When the household of `key` left it, if it stands empty.
    pub(crate) fn left_since(&self, key: HouseKey) -> Option<WorldTime> {
        self.left.get(&key).map(|left| left.at)
    }

    /// Every house standing empty, by its key.
    pub(crate) fn empty_houses(&self) -> impl Iterator<Item = (&HouseKey, &Left)> {
        self.left.iter()
    }

    /// The household of `house`, in `town`, leaves it at `now`, having
    /// eaten what it could till then.
    pub(crate) fn move_out(&mut self, house: &House, town: Town, now: WorldTime) {
        self.make_up_worked_by(house, now);
        self.note(house);
        self.left.insert(
            house.key(),
            Left {
                at: now,
                house: *house,
                town,
                works: make::household_works(house),
            },
        );
        let shop = self.workshop(house, now);
        shop.eaters = 0;
        shop.eaten = make::Eaten::since(now);
    }

    /// A household comes to `house` at `now`, eating from it from then on.
    pub(crate) fn move_in(&mut self, house: &House, now: WorldTime) {
        self.make_up_worked_by(house, now);
        self.note(house);
        self.left.remove(&house.key());
        let shop = self.workshop(house, now);
        shop.eaters = make::eaters(house);
        shop.eaten = make::Eaten::since(now);
    }

    /// [`Beds::make_up`] for every store of `house`: what its trade made and
    /// its household ate since it was last looked in.
    fn make_up_house(&mut self, house: &House, now: WorldTime) {
        let key = house.key();
        let downed = self.idle.contains(&key);
        self.lay(house, now);
        let Some(shop) = self.workshops.get_mut(&key) else {
            return;
        };
        let hungry = shop.eaten.hungry_since();
        let any = {
            let (mut goods, keeps, wheres) = laid(&mut self.vessels, &shop.stores);
            let mut turned = false;
            for (store, at) in goods.iter_mut().zip(&wheres) {
                turned |= store.spoil(*at, now);
                store.settle(*at, now);
            }
            let mut made = 0;
            for (maker, making) in &mut shop.makers {
                let worked = match downed || self.left.contains_key(&maker.home) {
                    true => 0.0,
                    false => make::days_worked(maker.day, maker.rota, making.at(), now),
                };
                made += making.settle(&maker.recipe, worked, now, &mut goods, |at, thing| {
                    keeps[at].contains(&thing)
                });
            }
            let made = made + shop.eaten.settle(shop.eaters, now, &mut goods);
            if made > 0 {
                for (store, at) in goods.iter_mut().zip(&wheres) {
                    store.settle(*at, now);
                }
            }
            turned || made > 0
        };
        let hungered = shop.eaten.hungry_since() != hungry;
        if any {
            self.note(house);
            let stores = &self.workshops[&key].stores;
            self.stirred
                .extend(stores.iter().map(|at| Store::Vessel(*at)));
        } else if hungered {
            self.note(house);
        }
    }

    /// The goods of each of `stores`, laid full the first time, what each
    /// is kept with, and how it keeps it.
    #[allow(
        clippy::type_complexity,
        reason = "three lists in step, each a store's"
    )]
    fn stores(&mut self, stores: &[Vessel]) -> Laid<'_> {
        for store in stores {
            self.vessel(*store);
        }
        laid(&mut self.vessels, stores)
    }

    /// Every store of `house` held, laid full the first time.
    fn lay(&mut self, house: &House, now: WorldTime) {
        let key = house.key();
        for k in 0..self.workshop(house, now).stores.len() {
            let at = self.workshops[&key].stores[k];
            self.vessel(at);
        }
    }

    /// The goods of each store of `house`, laid full the first time.
    fn goods_of(&mut self, house: &House, now: WorldTime) -> Few<&mut Pack<Stack>> {
        self.lay(house, now);
        laid(&mut self.vessels, &self.workshops[&house.key()].stores).0
    }

    /// How many live in `house`, and of what they eat, how many its stores
    /// hold at `now`.
    pub(crate) fn larder_of(&mut self, house: &House, now: WorldTime) -> (u16, u16) {
        self.make_up_house(house, now);
        let eaters = self.workshop(house, now).eaters;
        let goods = self.goods_of(house, now);
        let food = goods
            .iter()
            .map(|store| {
                store.count(|stack| matches!(stack.item, Item::Thing(key) if make::is_food(key)))
            })
            .sum();
        (eaters, food)
    }

    /// Days the household of `house` has gone without by `now`, as of its
    /// last settling.
    pub(crate) fn hungry_of(&mut self, house: &House, now: WorldTime) -> f64 {
        self.workshop(house, now).eaten.hungry_days(now)
    }

    /// Whether one more of `item` would fit in the stores of `house`.
    pub(crate) fn room_in(&mut self, house: &House, item: items::ItemKey, now: WorldTime) -> bool {
        let goods = self.goods_of(house, now);
        let one = Stack::new(Item::Thing(item), 1);
        goods.iter().any(|store| store.fits(&one))
    }

    /// The houses whose workers have walked out: each settled to `now` as it
    /// was before it changes, so the days worked are made and the days out
    /// are not.
    pub(crate) fn down_tools(&mut self, idle: HashSet<HouseKey>, now: WorldTime) {
        if idle == self.idle {
            return;
        }
        let changed: Vec<HouseKey> = idle.symmetric_difference(&self.idle).copied().collect();
        for key in changed {
            if let Some(house) =
                rareicon_world::structures::houses().find(|house| house.key() == key)
            {
                self.make_up_house(&house, now);
            }
        }
        self.idle = idle;
    }

    /// The stores of `house` laid out and made up to `now`, ahead of the look
    /// that would otherwise set up every house of a new place at once.
    pub(crate) fn ready(&mut self, house: &House, now: WorldTime) {
        self.make_up_house(house, now);
    }

    /// Of every thing, how many the stores of `house` hold at `now`, made up
    /// once: what a look over a whole place counts from, rather than making
    /// every house's stores up again for every thing it asks after.
    #[cfg(all(test, feature = "sqlite"))]
    pub(crate) fn stock_of(
        &mut self,
        house: &House,
        now: WorldTime,
    ) -> rareicon_world::memo::TileMap<items::ItemKey, u16> {
        let mut stock = rareicon_world::memo::TileMap::default();
        self.stock_into(house, now, &mut stock);
        stock
    }

    /// [`Self::stock_of`] counted into `stock`, emptied first.
    pub(crate) fn stock_into(
        &mut self,
        house: &House,
        now: WorldTime,
        stock: &mut rareicon_world::memo::TileMap<items::ItemKey, u16>,
    ) {
        stock.clear();
        self.make_up_house(house, now);
        for store in self.goods_of(house, now) {
            for stack in store.slots.iter().flatten() {
                if let Some(key) = stack.item.row() {
                    *stock.entry(key).or_default() += stack.count;
                }
            }
        }
    }

    /// Of `item`, how many the stores of `house` hold at `now`.
    pub(crate) fn held_in(&mut self, house: &House, item: items::ItemKey, now: WorldTime) -> u16 {
        self.make_up_house(house, now);
        let goods = self.goods_of(house, now);
        goods
            .iter()
            .map(|store| store.count(|stack| stack.item.is(item)))
            .sum()
    }

    /// Up to `count` of `item` taken out of the stores of `house` at `now`:
    /// how many.
    pub(crate) fn take_from(
        &mut self,
        house: &House,
        item: items::ItemKey,
        count: u16,
        now: WorldTime,
    ) -> u16 {
        self.make_up_house(house, now);
        let stores = self.workshop(house, now).stores.clone();
        let mut taken = 0;
        {
            let (mut goods, ..) = self.stores(&stores);
            for store in goods.iter_mut() {
                while taken < count && store.spend_one(|stack| stack.item.is(item)) {
                    taken += 1;
                }
            }
        }
        if taken > 0 {
            self.stir(house, &stores);
        }
        taken
    }

    /// One of the row `item` taken out of the stores of `house` at `now`,
    /// as it was there: a tool with its wear.
    pub(crate) fn take_one(
        &mut self,
        house: &House,
        item: items::ItemKey,
        now: WorldTime,
    ) -> Option<Item> {
        self.make_up_house(house, now);
        let stores = self.workshop(house, now).stores.clone();
        let taken = {
            let (mut goods, ..) = self.stores(&stores);
            goods.iter_mut().find_map(|store| {
                let held = store
                    .slots
                    .iter()
                    .flatten()
                    .find(|stack| stack.item.is(item))?
                    .item;
                store.spend_one(|stack| stack.item == held).then_some(held)
            })
        };
        if taken.is_some() {
            self.stir(house, &stores);
        }
        taken
    }

    /// Up to `count` of the row `item` taken out of the stores of `house`
    /// at `now`, each square's share as it was there, settled as it leaves:
    /// a tool with its wear, food as stale as it had got.
    pub(crate) fn take_stacks(
        &mut self,
        house: &House,
        item: items::ItemKey,
        count: u16,
        now: WorldTime,
    ) -> Vec<Stack> {
        self.make_up_house(house, now);
        let stores = self.workshop(house, now).stores.clone();
        let mut taken: Vec<Stack> = Vec::new();
        let mut left = count;
        {
            let (mut goods, ..) = self.stores(&stores);
            for store in goods.iter_mut() {
                for slot in &mut store.slots {
                    let Some(held) = slot.as_mut() else { continue };
                    if left == 0 || !held.item.is(item) {
                        continue;
                    }
                    let part = held.count.min(left);
                    taken.push(Stack {
                        count: part,
                        ..*held
                    });
                    left -= part;
                    held.count -= part;
                    if held.count == 0 {
                        *slot = None;
                    }
                }
            }
        }
        if !taken.is_empty() {
            self.stir(house, &stores);
        }
        taken
    }

    /// What is for sale in the vessel at `at` by `now`, each once: what has
    /// spoiled in it is turned first.
    pub(crate) fn on_sale(&mut self, at: Vessel, now: WorldTime) -> Vec<items::ItemKey> {
        self.settle(Store::Vessel(at), now);
        let mut wares: Vec<items::ItemKey> = Vec::new();
        for held in self.goods_in(at).flatten() {
            if let Item::Thing(key) = held.item
                && !wares.contains(&key)
            {
                wares.push(key);
            }
        }
        wares
    }

    pub(crate) fn goods_in(&self, at: Vessel) -> impl Iterator<Item = Option<Stack>> {
        let slots = self.vessels.get(&at).map(|barrel| &barrel.goods.slots);
        slots.into_iter().flatten().copied()
    }

    /// One `ware` out of the vessel at `at` into the stores of `house`, as it
    /// is: whether there was one, and room for it.
    pub(crate) fn sell_one(
        &mut self,
        at: Vessel,
        house: &House,
        ware: items::ItemKey,
        now: WorldTime,
    ) -> bool {
        let thing = Item::Thing(ware);
        let Some(held) = self.goods_in(at).flatten().find(|held| held.item == thing) else {
            return false;
        };
        if !self.room_in(house, ware, now) || self.put_stack(house, Stack { count: 1, ..held }) > 0
        {
            return false;
        }
        if let Some(goods) = self.bed(Store::Vessel(at)) {
            goods.spend_one(|held| held.item == thing);
        }
        self.stir_one(Store::Vessel(at));
        true
    }

    /// `item` put back in the stores of `house` as it is: whether there was
    /// room.
    pub(crate) fn put_back(&mut self, house: &House, item: Item) -> bool {
        let stores = make::stores_of(house);
        let put = {
            let (mut goods, ..) = self.stores(&stores);
            goods
                .iter_mut()
                .any(|store| store.take_in(Stack::new(item, 1)))
        };
        if put {
            self.stir(house, &stores);
        }
        put
    }

    /// `count` of `item` made or gathered at `now` put in the stores of
    /// `house`, in one kept for it first: how many found no room.
    pub(crate) fn put_in_house(
        &mut self,
        house: &House,
        item: items::ItemKey,
        count: u16,
        now: WorldTime,
    ) -> u16 {
        self.put_stack(house, Stack::fresh(Item::of(item), count, now))
    }

    /// `stack` put in the stores of `house` as it is, in one kept for it
    /// first: how many found no room.
    pub(crate) fn put_stack(&mut self, house: &House, stack: Stack) -> u16 {
        let stores = make::stores_of(house);
        let mut left = stack.count;
        {
            let (mut goods, keeps, _) = self.stores(&stores);
            let mut order: Few<usize> = (0..goods.len()).collect();
            let row = stack.item.row();
            order.sort_by_key(|at| row.is_none_or(|row| !keeps[*at].contains(&row)));
            for at in order {
                while left > 0 {
                    let part = Stack {
                        count: left,
                        ..stack
                    };
                    let over = goods[at].fill(part);
                    let placed = part.count() - over;
                    if placed == 0 {
                        break;
                    }
                    left -= placed;
                }
            }
        }
        if left < stack.count {
            self.stir(house, &stores);
        }
        left
    }

    /// What a cart's or barrel's bed holds.
    fn bed(&mut self, store: Store) -> Option<&mut Pack<Stack>> {
        match store {
            Store::Cart(cart) => self.of(cart).map(|cargo| &mut cargo.goods),
            Store::Vessel(at) => self.vessel(at).map(|barrel| &mut barrel.goods),
            Store::Vault(owner) => Some(
                self.vaults
                    .entry(owner)
                    .or_insert_with(|| Pack::of(stock::VAULT_SQUARES)),
            ),
            Store::Body(_) | Store::Shop(_) => None,
        }
    }

    /// How fast what is in `store` wears: a barrel by its row, a cart by
    /// its, and a vault or a shelf loose.
    fn kept_as(&mut self, store: Store) -> Where {
        match store {
            Store::Cart(cart) => cart::laid()
                .get(usize::from(cart.0))
                .map_or(Where::Open, |laid| laid.kind.keeps()),
            Store::Vessel(at) => self.vessel(at).map_or(Where::Open, |barrel| barrel.at),
            Store::Vault(_) | Store::Shop(_) | Store::Body(_) => Where::Open,
        }
    }

    /// What is in `store` brought up to `now`, and what has spoiled in it
    /// turned, as anything crosses into or out of it.
    fn settle(&mut self, store: Store, now: WorldTime) {
        let at = self.kept_as(store);
        if let Some(goods) = self.bed(store) {
            goods.settle(at, now);
        }
    }

    /// Whether `player`'s bodies may reach into `store`: a shop is anyone's
    /// to look in and buy from.
    fn may_open(&self, store: Store, player: u64) -> bool {
        match store {
            Store::Cart(cart) => {
                self.picked.contains(&(store, player))
                    || self
                        .beds
                        .get(&cart)
                        .is_none_or(|cargo| cargo.opens_for(player))
            }
            Store::Vessel(at) => {
                self.picked.contains(&(store, player))
                    || self
                        .vessels
                        .get(&at)
                        .map_or_else(|| keeper_of(&self.homes, at), |barrel| barrel.keeper)
                        == Keeper::Player(player)
            }
            Store::Shop(_) => true,
            Store::Vault(owner) => owner == player,
            Store::Body(_) => false,
        }
    }

    #[cfg(test)]
    pub(crate) fn put_in(&mut self, at: Vessel, stack: Stack) -> bool {
        self.moved.insert(at);
        self.bed(Store::Vessel(at))
            .is_some_and(|goods| goods.take_in(stack))
    }

    #[cfg(test)]
    pub(crate) fn empty(&mut self, at: Vessel) {
        self.moved.insert(at);
        if let Some(goods) = self.bed(Store::Vessel(at)) {
            goods.slots.fill(None);
        }
    }

    /// Whether `player` may open the vessel at `at`.
    #[cfg(test)]
    pub(crate) fn opens_for(&self, at: Vessel, player: u64) -> bool {
        self.may_open(Store::Vessel(at), player)
    }

    /// Whether what `player` takes from `store` is paid for.
    fn sells(&self, store: Store, player: u64) -> bool {
        matches!(store, Store::Shop(_)) && !self.picked.contains(&(store, player))
    }

    /// Whether `store`'s lock is there for `player` to pick: a cart someone
    /// else owns, or a shop they have not picked yet.
    pub(crate) fn locked_against(&self, store: Store, player: u64) -> bool {
        match store {
            Store::Shop(_) => self.sells(store, player),
            _ => !self.may_open(store, player),
        }
    }
}

/// Whose the vessel at `at` is as laid: a bought house's owner's, else its
/// household's or its town's.
fn keeper_of(homes: &HashMap<u16, u64>, at: Vessel) -> Keeper {
    rareicon_world::structures::house_at(at.middle())
        .and_then(|house| homes.get(&house.id))
        .map_or_else(|| at.keeper(), |owner| Keeper::Player(*owner))
}

/// A lock on a cart or a shop the authority ruled picked, by the player on
/// `link`.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Picked {
    pub(crate) store: Store,
    pub(crate) link: Entity,
    pub(crate) player: u64,
}

/// The cart or shop each link has open.
#[derive(Resource, Debug, Default)]
struct Lookers(HashMap<Entity, Store>);

/// Why a stow moved nothing.
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// A body it names is not the asker's, a cart is someone else's, or a
    /// shop does not buy.
    NotYours,
    /// A body or store it names is not there, or the square is not what it
    /// says.
    NotThere,
    /// No body of theirs can reach it.
    OutOfReach,
    /// The square it was dropped on would not take it, or there is no room.
    NoRoom,
    /// Between two carts or shops.
    Across,
    /// Too few coins in the bag for the price.
    Unpaid,
    /// Too few coins in the shop's till to pay for what it is offered.
    Short,
    /// The watch of the shop's town has the asker named a thief.
    Shunned,
}

/// Every market stall's counter, by the tile it stands on: kept here rather
/// than on the stall, which is laid again whenever its place streams in.
#[derive(Resource, Default)]
pub(crate) struct Stalls(HashMap<IVec2, stock::Stall>);

#[cfg(feature = "sqlite")]
impl Stalls {
    pub(crate) fn all(&self) -> impl Iterator<Item = (IVec2, &stock::Stall)> {
        self.0.iter().map(|(at, stall)| (*at, stall))
    }

    pub(crate) fn lay_back(&mut self, at: IVec2, stall: stock::Stall) {
        self.0.insert(at, stall);
    }
}

impl Stalls {
    /// Of each stall a porter could bring to, the wares a trade makes it is
    /// down to half or less of, and how many short of full.
    pub(crate) fn short(&self) -> Vec<(IVec2, items::ItemKey, u16)> {
        let mut short = Vec::new();
        for (tile, stall) in &self.0 {
            let Some(prop) = rareicon_world::furnished::stall_at(*tile) else {
                continue;
            };
            let Some((wares, _)) = rareicon_world::villagers::wares(&prop) else {
                continue;
            };
            for ware in wares {
                let held = stall.held(*ware);
                if rareicon_world::villagers::made_by_a_trade(*ware)
                    && held <= stock::STALL_HOLDS / 2
                {
                    short.push((*tile, *ware, stock::STALL_HOLDS - held));
                }
            }
        }
        short
    }

    /// `stacks` of `ware`, each as it is, brought to the stall on `tile`:
    /// how many it took, the first of them.
    pub(crate) fn deliver(&mut self, tile: IVec2, ware: items::ItemKey, stacks: &[Stack]) -> u16 {
        self.0
            .get_mut(&tile)
            .map_or(0, |stall| stall.deliver_stacks(ware, stacks))
    }
}

/// Tiles out from a shop's walls a body may stand and be served.
const SERVED_WITHIN: f32 = 2.0;

/// Every shop's shelf, from the buildings that keep one.
#[derive(SystemParam)]
pub(crate) struct Shelves<'w, 's> {
    hours: Res<'w, Hours>,
    stocks: ResMut<'w, Stocks>,
    larders: ResMut<'w, Larders>,
    stalls: ResMut<'w, Stalls>,
    purses: ResMut<'w, Purses>,
    warrants: Res<'w, Warrants>,
    /// Each player's own purse, on the body they drive, by its link: what a
    /// shop is paid from and pays into, apart from its till.
    wallets: Query<'w, 's, (&'static ControlledBy, &'static mut Purse), Without<Companion>>,
    buildings: Query<'w, 's, (&'static Building, &'static Services)>,
    did: crate::quests::Tell<'w>,
}

impl Shelves<'_, '_> {
    /// Whether the shop at `house` turns `player` away.
    fn shuns(&self, house: IVec2, player: u64) -> bool {
        let tile = rareicon_world::TILE_SIZE as f32;
        let at = (house.as_vec2() + Vec2::splat(0.5)) * tile;
        self.warrants.names_at(at, player)
    }

    /// A picked shop's till robbed of its share, into the purse on `link`:
    /// how much.
    pub(crate) fn rob(&mut self, link: Entity, house: IVec2) -> u64 {
        let till = Till::Shop(house);
        let copper = rareicon_world::thievery::till_share(self.purses.coins(till));
        let Some(mut purse) = self.purse_of(link) else {
            return 0;
        };
        if copper == 0 || !self.purses.pay_out(till, copper) {
            return 0;
        }
        purse.take(copper);
        self.set_purse(link, purse);
        copper
    }

    /// The purse of the player on `link`, as it stands.
    fn purse_of(&self, link: Entity) -> Option<Purse> {
        self.wallets
            .iter()
            .find(|(owner, _)| owner.owner == link)
            .map(|(_, purse)| *purse)
    }

    /// The purse of the player on `link`, as a trade left it.
    fn set_purse(&mut self, link: Entity, to: Purse) {
        if let Some((_, mut purse)) = self
            .wallets
            .iter_mut()
            .find(|(owner, _)| owner.owner == link)
        {
            purse.set_if_neq(to);
        }
    }

    /// Whether a body at `at` stands close enough to the shop at `house` to
    /// be served.
    pub(crate) fn reaches(&self, house: IVec2, at: Vec2) -> bool {
        let tile = rareicon_world::TILE_SIZE as f32;
        let Some((building, _)) = self
            .buildings
            .iter()
            .find(|(building, _)| building.corner == house)
        else {
            return rareicon_world::furnished::stall_at(house).is_some_and(|stall| {
                (stall.at * tile).distance(at) <= (SERVED_WITHIN + 0.5) * tile
            });
        };
        let low = (building.corner.as_vec2() - SERVED_WITHIN) * tile;
        let high = ((building.corner + building.size).as_vec2() + SERVED_WITHIN) * tile;
        at.cmpge(low).all() && at.cmplt(high).all()
    }

    /// What the shop at `house` buys: an open stall, its own wares. A shop in
    /// a building buys nothing.
    fn buys(&self, house: IVec2) -> Option<&'static [items::ItemKey]> {
        if self
            .buildings
            .iter()
            .any(|(building, _)| building.corner == house)
        {
            return None;
        }
        let stall = rareicon_world::furnished::stall_at(house)?;
        if !rareicon_world::villagers::stall_open(&stall, self.hours.0) {
            return None;
        }
        rareicon_world::villagers::wares(&stall).map(|(wares, _)| wares)
    }

    /// Whether a body at `at` stands at a bank, where its vault is opened.
    pub(crate) fn at_a_bank(&self, at: Vec2) -> bool {
        self.buildings.iter().any(|(building, services)| {
            stock::offers(&services.0, rareicon_world::settlement::Offer::Bank)
                && self.reaches(building.corner, at)
        })
    }

    /// The shelf of the shop at `house`: an inn's larder, else a store's
    /// drinks, else the counter of the stall on that tile while it is open.
    fn shelf(&mut self, house: IVec2) -> Option<&mut Pack<Stack>> {
        let now = self.hours.0;
        let Some((_, services)) = self
            .buildings
            .iter()
            .find(|(building, _)| building.corner == house)
        else {
            let stall = rareicon_world::furnished::stall_at(house)?;
            if !rareicon_world::villagers::stall_open(&stall, now) {
                return None;
            }
            let (wares, per_day) = rareicon_world::villagers::wares(&stall)?;
            return Some(
                self.stalls
                    .0
                    .entry(house)
                    .or_insert_with(|| stock::Stall::found(wares, now))
                    .goods(wares, per_day, now),
            );
        };
        let services = &services.0;
        match (stock::larder(services), stock::holds(services)) {
            (Some(most), _) => Some(self.larders.of(house, most, now).goods(now)),
            (None, Some(most)) => Some(self.stocks.of(house, now, most).goods(most, now)),
            (None, None) => None,
        }
    }
}

type Body = (
    Entity,
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    Option<&'static Storey>,
    &'static Position,
    &'static mut Carrying,
);

type Bodies<'w, 's> = Query<'w, 's, Body>;

/// The player whose own body `link` drives.
fn player_of(bodies: &Bodies, link: Entity) -> Option<u64> {
    bodies
        .iter()
        .find(|(_, owner, id, companion, ..)| {
            owner.owner == link && companion.is_none() && id.is_some()
        })
        .and_then(|(_, _, id, ..)| id.map(|id| id.0))
}

/// The body `body` names, if it is `link`'s.
fn own(bodies: &Bodies, link: Entity, body: TargetId) -> Option<(Entity, Vec2)> {
    bodies
        .iter()
        .find(|(_, owner, id, companion, ..)| {
            owner.owner == link && named(*id, *companion) == Some(body)
        })
        .map(|(who, .., at, _)| (who, at.0))
}

/// Where cart `cart` stands: its pose once moved, else where it was laid.
fn standing(poses: &Query<&CartPose>, cart: CartId) -> Option<(CartPose, cart::Kind)> {
    let laid = cart::laid().get(usize::from(cart.0))?;
    let pose = poses
        .iter()
        .find(|pose| pose.cart == cart)
        .copied()
        .unwrap_or_else(|| laid.pose(cart));
    Some((pose, laid.kind))
}

/// Whether a body at `at` can reach into `cart`.
pub(crate) fn reaches(poses: &Query<&CartPose>, cart: CartId, at: Vec2) -> bool {
    standing(poses, cart).is_some_and(|(pose, kind)| cart::reaches_in(pose, kind, at))
}

/// Whether a body on `storey` at `at` can reach `store`.
fn store_reached(
    poses: &Query<&CartPose>,
    shelves: &Shelves,
    store: Store,
    at: Vec2,
    storey: Storey,
) -> bool {
    match store {
        Store::Cart(cart) => reaches(poses, cart, at),
        Store::Shop(house) => shelves.reaches(house, at),
        Store::Vessel(vessel) => vessel::reaches_in(vessel, at, storey),
        Store::Vault(_) => shelves.at_a_bank(at),
        Store::Body(_) => false,
    }
}

/// Whether `body` can reach `store`.
fn body_reaches(
    bodies: &Bodies,
    poses: &Query<&CartPose>,
    shelves: &Shelves,
    body: Entity,
    store: Store,
) -> bool {
    bodies.get(body).is_ok_and(|(.., storey, at, _)| {
        store_reached(
            poses,
            shelves,
            store,
            at.0,
            storey.copied().unwrap_or_default(),
        )
    })
}

/// Whether any of `link`'s bodies can reach `store`.
fn in_reach(
    bodies: &Bodies,
    poses: &Query<&CartPose>,
    shelves: &Shelves,
    link: Entity,
    store: Store,
) -> bool {
    bodies
        .iter()
        .filter(|(_, owner, ..)| owner.owner == link)
        .any(|(.., storey, at, _)| {
            store_reached(
                poses,
                shelves,
                store,
                at.0,
                storey.copied().unwrap_or_default(),
            )
        })
}

/// What `link`'s player is told of `store`: what is in it if `open`.
fn laden(beds: &mut Beds, shelves: &mut Shelves, store: Store, player: u64, open: bool) -> Laden {
    beds.make_up(store, shelves.hours.0);
    beds.settle(store, shelves.hours.0);
    let sells = beds.sells(store, player);
    let (owner, slots) = match store {
        Store::Cart(cart) => beds.of(cart).map_or((None, None), |cargo| {
            (cargo.owner, Some(cargo.goods.slots.clone()))
        }),
        Store::Shop(house) => (None, shelves.shelf(house).map(|shelf| shelf.slots.clone())),
        Store::Vessel(at) => beds.vessel(at).map_or((None, None), |barrel| {
            let owner = match barrel.keeper {
                Keeper::Player(player) => Some(player),
                Keeper::Household(_) | Keeper::Town => None,
            };
            (owner, Some(barrel.goods.slots.clone()))
        }),
        Store::Vault(owner) => (
            Some(owner),
            beds.bed(store).map(|vault| vault.slots.clone()),
        ),
        Store::Body(_) => (None, None),
    };
    Laden {
        store,
        owner,
        sells,
        slots: slots.filter(|_| open),
    }
}

fn hear_looks(
    mut links: Query<(
        Entity,
        &mut MessageReceiver<Look>,
        &mut MessageSender<Laden>,
    )>,
    bodies: Bodies,
    poses: Query<&CartPose>,
    mut shelves: Shelves,
    mut beds: ResMut<Beds>,
    mut lookers: ResMut<Lookers>,
) {
    for (link, mut asks, mut sender) in links.iter_mut() {
        for ask in asks.receive() {
            let Some(player) = player_of(&bodies, link) else {
                continue;
            };
            if !ask.open {
                lookers.0.remove(&link);
                beds.picked.remove(&(ask.store, player));
                continue;
            }
            let open = beds.may_open(ask.store, player)
                && in_reach(&bodies, &poses, &shelves, link, ask.store);
            match open {
                true => lookers.0.insert(link, ask.store),
                false => lookers.0.remove(&link),
            };
            sender.send::<GameChannel>(laden(&mut beds, &mut shelves, ask.store, player, open));
        }
    }
}

fn hear_stows(
    mut links: Query<(Entity, &mut MessageReceiver<Stow>)>,
    mut bodies: Bodies,
    poses: Query<&CartPose>,
    mut shelves: Shelves,
    mut beds: ResMut<Beds>,
    mut shunned: MessageWriter<Shunned>,
) {
    for (link, mut asks) in links.iter_mut() {
        for ask in asks.receive() {
            match stow(link, ask, &mut bodies, &poses, &mut shelves, &mut beds) {
                Ok(Some(store)) => beds.stir_one(store),
                Ok(None) => {}
                Err(refused) => {
                    debug!("stow: refused {refused:?}");
                    if refused == Refused::Shunned {
                        shunned.write(Shunned { link });
                    }
                    put_right(link, [ask.from, ask.to], &mut bodies, &mut beds);
                }
            }
        }
    }
}

/// Both sides of a refused stow told again as they stand: the client moved
/// the stack before it asked, and nothing else would put it back.
fn put_right(link: Entity, stores: [Store; 2], bodies: &mut Bodies, beds: &mut Beds) {
    for store in stores {
        match store {
            Store::Body(body) => {
                if let Some((who, _)) = own(bodies, link, body)
                    && let Ok((.., mut bag)) = bodies.get_mut(who)
                {
                    bag.set_changed();
                }
            }
            store => {
                beds.stirred.insert(store);
            }
        }
    }
}

/// `count` of what `square` holds, if it holds that many.
fn portion(bag: &Pack<Stack>, square: usize, count: u16) -> Result<Stack, Refused> {
    let mut stack = bag
        .slots
        .get(square)
        .copied()
        .flatten()
        .ok_or(Refused::NotThere)?;
    if count == 0 || stack.count < count {
        return Err(Refused::NotThere);
    }
    stack.count = count;
    Ok(stack)
}

/// `count` of `square` bought off `shelf` into `bag` at its row's price,
/// paid in copper from `purse`, all or nothing.
fn buy(
    shelf: &mut Pack<Stack>,
    square: usize,
    count: u16,
    bag: &mut Pack<Stack>,
    into: Option<usize>,
    purse: &mut Purse,
) -> Result<u64, Refused> {
    let stack = portion(shelf, square, count)?;
    let Some(key) = stack.item.row() else {
        return Err(Refused::NotThere);
    };
    // Onto an empty square or more of the same: a swap would hand the shop
    // whatever was there for nothing.
    if let Some(Some(there)) = into.and_then(|into| bag.slots.get(into))
        && there.item != stack.item
    {
        return Err(Refused::NoRoom);
    }
    let held = shelf.count(|held| held.item.is(key));
    let cost = u64::from(stock::price_now(key, held)) * u64::from(count);
    if purse.0 < cost {
        return Err(Refused::Unpaid);
    }
    let (mut kept, mut bag_after) = (shelf.clone(), bag.clone());
    let moved = match into {
        Some(into) => kept.drop_all_into(square, count, &mut bag_after, into),
        None => kept.pass(square, count, &mut bag_after),
    };
    if !moved {
        return Err(Refused::NoRoom);
    }
    purse.pay(cost);
    (*shelf, *bag) = (kept, bag_after);
    Ok(cost)
}

/// `count` of the bag's `square` sold onto a stall's `shelf` for what it
/// offers, paid into `purse`, all or nothing: only what it sells, and no
/// more of it than its counter holds.
fn sell(
    bag: &mut Pack<Stack>,
    square: usize,
    count: u16,
    shelf: &mut Pack<Stack>,
    wares: &[items::ItemKey],
    till: u64,
    purse: &mut Purse,
) -> Result<u64, Refused> {
    let stack = portion(bag, square, count)?;
    let Some(key) = wares.iter().copied().find(|ware| stack.item.is(*ware)) else {
        return Err(Refused::NotYours);
    };
    if shelf.count(|held| held.item.is(key)) + count > stock::STALL_HOLDS {
        return Err(Refused::NoRoom);
    }
    let (mut kept, mut bag_after) = (shelf.clone(), bag.clone());
    if !bag_after.pass(square, count, &mut kept) {
        return Err(Refused::NoRoom);
    }
    let held = shelf.count(|held| held.item.is(key));
    let paid = u64::from(stock::offer_now(key, held)) * u64::from(count);
    if paid > till {
        return Err(Refused::Short);
    }
    purse.take(paid);
    (*shelf, *bag) = (kept, bag_after);
    Ok(paid)
}

/// Moves what `ask` says, all or nothing, and names the cart or shop it
/// changed.
fn stow(
    link: Entity,
    ask: Stow,
    bodies: &mut Bodies,
    poses: &Query<&CartPose>,
    shelves: &mut Shelves,
    beds: &mut Beds,
) -> Result<Option<Store>, Refused> {
    let now = shelves.hours.0;
    beds.make_up(ask.from, now);
    beds.make_up(ask.to, now);
    if ask.from != ask.to {
        for store in [ask.from, ask.to] {
            match store {
                Store::Body(body) => {
                    if let Some((who, _)) = own(bodies, link, body)
                        && let Ok((.., mut bag)) = bodies.get_mut(who)
                    {
                        bag.0.settle(Where::Open, now);
                    }
                }
                store => beds.settle(store, now),
            }
        }
    }
    let square = usize::from(ask.square);
    let into = ask.into.map(usize::from);
    let player = player_of(bodies, link).ok_or(Refused::NotThere)?;
    match (ask.from, ask.to) {
        (Store::Body(from), Store::Body(to)) if from == to => {
            let (body, _) = own(bodies, link, from).ok_or(Refused::NotYours)?;
            let (.., mut bag) = bodies.get_mut(body).map_err(|_| Refused::NotThere)?;
            match bag
                .0
                .shift(square, into.ok_or(Refused::NotThere)?, ask.count)
            {
                true => Ok(None),
                false => Err(Refused::NoRoom),
            }
        }
        // One player's bodies share freely, within hand reach of each other.
        (Store::Body(from), Store::Body(to)) => {
            let (giver, giver_at) = own(bodies, link, from).ok_or(Refused::NotYours)?;
            let (taker, taker_at) = own(bodies, link, to).ok_or(Refused::NotYours)?;
            if !in_hand_reach(giver_at, taker_at) {
                return Err(Refused::OutOfReach);
            }
            let Ok([(.., mut giving), (.., mut taking)]) = bodies.get_many_mut([giver, taker])
            else {
                return Err(Refused::NotThere);
            };
            portion(&giving.0, square, ask.count)?;
            let done = match into {
                Some(into) => giving.0.drop_into(square, ask.count, &mut taking.0, into),
                None => giving.0.pass(square, ask.count, &mut taking.0),
            };
            match done {
                true => Ok(None),
                false => Err(Refused::NoRoom),
            }
        }
        (from @ (Store::Cart(_) | Store::Vessel(_) | Store::Vault(_)), to) if from == to => {
            if !in_reach(bodies, poses, shelves, link, from) {
                return Err(Refused::OutOfReach);
            }
            if !beds.may_open(from, player) {
                return Err(Refused::NotYours);
            }
            let bed = beds.bed(from).ok_or(Refused::NotThere)?;
            match bed.shift(square, into.ok_or(Refused::NotThere)?, ask.count) {
                true => Ok(Some(from)),
                false => Err(Refused::NoRoom),
            }
        }
        (
            Store::Cart(_) | Store::Vessel(_) | Store::Vault(_),
            Store::Cart(_) | Store::Vessel(_) | Store::Vault(_),
        ) => Err(Refused::Across),
        (Store::Body(from), to @ (Store::Cart(_) | Store::Vessel(_) | Store::Vault(_))) => {
            let (body, _) = own(bodies, link, from).ok_or(Refused::NotYours)?;
            if !body_reaches(bodies, poses, shelves, body, to) {
                return Err(Refused::OutOfReach);
            }
            if !beds.may_open(to, player) {
                return Err(Refused::NotYours);
            }
            let bed = beds.bed(to).ok_or(Refused::NotThere)?;
            let (.., mut bag) = bodies.get_mut(body).map_err(|_| Refused::NotThere)?;
            let done = match into {
                Some(into) => bag.0.drop_into(square, ask.count, bed, into),
                None => bag.0.pass(square, ask.count, bed),
            };
            if !done {
                return Err(Refused::NoRoom);
            }
            if let Store::Cart(cart) = to
                && let Some(cargo) = beds.of(cart)
            {
                cargo.owner.get_or_insert(player);
            }
            Ok(Some(to))
        }
        (from @ (Store::Cart(_) | Store::Vessel(_) | Store::Vault(_)), Store::Body(to)) => {
            let (body, _) = own(bodies, link, to).ok_or(Refused::NotYours)?;
            if !body_reaches(bodies, poses, shelves, body, from) {
                return Err(Refused::OutOfReach);
            }
            if !beds.may_open(from, player) {
                return Err(Refused::NotYours);
            }
            let bed = beds.bed(from).ok_or(Refused::NotThere)?;
            let (.., mut bag) = bodies.get_mut(body).map_err(|_| Refused::NotThere)?;
            let done = match into {
                Some(into) => bed.drop_into(square, ask.count, &mut bag.0, into),
                None => bed.pass(square, ask.count, &mut bag.0),
            };
            match done {
                true => Ok(Some(from)),
                false => Err(Refused::NoRoom),
            }
        }
        (Store::Shop(house), Store::Body(to)) => {
            let (body, at) = own(bodies, link, to).ok_or(Refused::NotYours)?;
            if !shelves.reaches(house, at) {
                return Err(Refused::OutOfReach);
            }
            let sells = beds.sells(ask.from, player);
            if sells && shelves.shuns(house, player) {
                return Err(Refused::Shunned);
            }
            let mut purse = shelves.purse_of(link).ok_or(Refused::NotThere)?;
            let shelf = shelves.shelf(house).ok_or(Refused::NotThere)?;
            let (.., mut bag) = bodies.get_mut(body).map_err(|_| Refused::NotThere)?;
            match sells {
                true => {
                    let key = shelf
                        .slots
                        .get(square)
                        .copied()
                        .flatten()
                        .and_then(|s| s.item.row());
                    let cost = buy(shelf, square, ask.count, &mut bag.0, into, &mut purse)?;
                    shelves.set_purse(link, purse);
                    shelves.purses.pay_in(Till::Shop(house), cost);
                    if let Some(key) = key {
                        let bought = Deed::Bought(key, u32::from(ask.count));
                        crate::quests::tell(&mut shelves.did, link, bought);
                    }
                }
                false => {
                    let done = match into {
                        Some(into) => shelf.drop_into(square, ask.count, &mut bag.0, into),
                        None => shelf.pass(square, ask.count, &mut bag.0),
                    };
                    if !done {
                        return Err(Refused::NoRoom);
                    }
                }
            }
            Ok(Some(ask.from))
        }
        // An open stall buys its own wares; a shop in a building buys
        // nothing.
        (Store::Body(from), Store::Shop(house)) => {
            let (body, at) = own(bodies, link, from).ok_or(Refused::NotYours)?;
            if !shelves.reaches(house, at) {
                return Err(Refused::OutOfReach);
            }
            let wares = shelves.buys(house).ok_or(Refused::NotYours)?;
            if shelves.shuns(house, player) {
                return Err(Refused::Shunned);
            }
            let till = shelves.purses.coins(Till::Shop(house));
            let mut purse = shelves.purse_of(link).ok_or(Refused::NotThere)?;
            let shelf = shelves.shelf(house).ok_or(Refused::NotThere)?;
            let (.., mut bag) = bodies.get_mut(body).map_err(|_| Refused::NotThere)?;
            let key = bag
                .0
                .slots
                .get(square)
                .copied()
                .flatten()
                .and_then(|s| s.item.row());
            let paid = sell(
                &mut bag.0, square, ask.count, shelf, wares, till, &mut purse,
            )?;
            shelves.set_purse(link, purse);
            shelves.purses.pay_out(Till::Shop(house), paid);
            if let Some(key) = key {
                crate::quests::tell(
                    &mut shelves.did,
                    link,
                    Deed::Sold(key, u32::from(ask.count)),
                );
            }
            Ok(Some(ask.to))
        }
        _ => Err(Refused::Across),
    }
}

/// A garment put on or taken off: one ask either way, since both are the
/// worn slot changed over with a square of `store`.
#[derive(Clone, Copy, Debug)]
struct Change {
    body: TargetId,
    slot: Slot,
    store: Store,
    into: Option<usize>,
}

impl From<PutOn> for Change {
    fn from(ask: PutOn) -> Self {
        Change {
            body: ask.body,
            slot: ask.slot,
            store: ask.from,
            into: Some(usize::from(ask.square)),
        }
    }
}

impl From<TakeOff> for Change {
    fn from(ask: TakeOff) -> Self {
        Change {
            body: ask.body,
            slot: ask.slot,
            store: ask.to,
            into: ask.into.map(usize::from),
        }
    }
}

fn hear_changes(
    mut put_ons: Query<(Entity, &mut MessageReceiver<PutOn>)>,
    mut take_offs: Query<(Entity, &mut MessageReceiver<TakeOff>)>,
    mut bodies: Bodies,
    mut wearing: Query<&mut Wearing>,
    poses: Query<&CartPose>,
    shelves: Shelves,
    mut beds: ResMut<Beds>,
) {
    let mut asks: Vec<(Entity, Change)> = Vec::new();
    for (link, mut on) in put_ons.iter_mut() {
        asks.extend(on.receive().map(|ask| (link, Change::from(ask))));
    }
    for (link, mut off) in take_offs.iter_mut() {
        asks.extend(off.receive().map(|ask| (link, Change::from(ask))));
    }
    for (link, ask) in asks {
        match change(
            link,
            ask,
            &mut bodies,
            &mut wearing,
            &poses,
            &shelves,
            &mut beds,
        ) {
            Ok(Some(store)) => beds.stir_one(store),
            Ok(None) => {}
            Err(refused) => {
                debug!("stow: refused to change {refused:?}");
                put_back_on(link, ask, &mut bodies, &mut wearing, &mut beds);
            }
        }
    }
}

/// A refused change told again on the back as well as both stores, since
/// the client changed it over before it asked.
fn put_back_on(
    link: Entity,
    ask: Change,
    bodies: &mut Bodies,
    wearing: &mut Query<&mut Wearing>,
    beds: &mut Beds,
) {
    if let Some((who, _)) = own(bodies, link, ask.body)
        && let Ok(mut worn) = wearing.get_mut(who)
    {
        worn.set_changed();
    }
    put_right(link, [Store::Body(ask.body), ask.store], bodies, beds);
}

/// What `ask`'s body wears in its slot changed over with its own bag or an
/// open store it reaches, by `Wardrobe::change`, all or nothing.
fn change(
    link: Entity,
    ask: Change,
    bodies: &mut Bodies,
    wearing: &mut Query<&mut Wearing>,
    poses: &Query<&CartPose>,
    shelves: &Shelves,
    beds: &mut Beds,
) -> Result<Option<Store>, Refused> {
    let player = player_of(bodies, link).ok_or(Refused::NotThere)?;
    let (body, _) = own(bodies, link, ask.body).ok_or(Refused::NotYours)?;
    let mut worn = wearing.get_mut(body).map_err(|_| Refused::NotThere)?;
    let had = worn.0.get(ask.slot).is_some();
    let changed = match ask.store {
        Store::Body(whose) if whose == ask.body => {
            let (.., mut bag) = bodies.get_mut(body).map_err(|_| Refused::NotThere)?;
            let done = worn.bypass_change_detection().0.change(
                ask.slot,
                &mut bag.bypass_change_detection().0,
                ask.into,
                shelves.hours.0,
            );
            if done {
                bag.set_changed();
            }
            done.then_some(None)
        }
        store @ (Store::Cart(_) | Store::Vessel(_) | Store::Vault(_)) => {
            beds.make_up(store, shelves.hours.0);
            if !body_reaches(bodies, poses, shelves, body, store) {
                return Err(Refused::OutOfReach);
            }
            if !beds.may_open(store, player) {
                return Err(Refused::NotYours);
            }
            let bed = beds.bed(store).ok_or(Refused::NotThere)?;
            let done =
                worn.bypass_change_detection()
                    .0
                    .change(ask.slot, bed, ask.into, shelves.hours.0);
            if done
                && had
                && let Store::Cart(cart) = store
                && let Some(cargo) = beds.of(cart)
            {
                cargo.owner.get_or_insert(player);
            }
            done.then_some(Some(store))
        }
        // A shop's shelf is paid for, and another body's bag is a hand-over.
        Store::Body(_) | Store::Shop(_) => return Err(Refused::NotYours),
    }
    .ok_or(Refused::NoRoom)?;
    worn.set_changed();
    Ok(changed)
}

/// A cart or shop whose looker has walked off, or a cart pulled away, is
/// shut to them, and a lock they picked is theirs no more.
fn shut_the_far(
    bodies: Bodies,
    poses: Query<&CartPose>,
    mut shelves: Shelves,
    mut beds: ResMut<Beds>,
    mut lookers: ResMut<Lookers>,
    mut senders: Query<&mut MessageSender<Laden>>,
) {
    let far: Vec<(Entity, Store)> = lookers
        .0
        .iter()
        .filter(|(link, store)| !in_reach(&bodies, &poses, &shelves, **link, **store))
        .map(|(link, store)| (*link, *store))
        .collect();
    for (link, store) in far {
        lookers.0.remove(&link);
        let Some(player) = player_of(&bodies, link) else {
            continue;
        };
        beds.picked.remove(&(store, player));
        if let Ok(mut sender) = senders.get_mut(link) {
            sender.send::<GameChannel>(laden(&mut beds, &mut shelves, store, player, false));
        }
    }
}

/// Everyone with a changed bed or shelf open is told what is in it now, or
/// that it has been loaded by someone else and is shut to them.
fn tell_lookers(
    bodies: Bodies,
    mut shelves: Shelves,
    mut beds: ResMut<Beds>,
    mut lookers: ResMut<Lookers>,
    mut senders: Query<&mut MessageSender<Laden>>,
) {
    // Told as their own, so the window shuts rather than offering a lock to
    // pick on nothing.
    for store in std::mem::take(&mut beds.gone) {
        lookers.0.retain(|link, open| {
            if *open != store {
                return true;
            }
            if let (Some(player), Ok(mut sender)) =
                (player_of(&bodies, *link), senders.get_mut(*link))
            {
                sender.send::<GameChannel>(Laden {
                    store,
                    owner: Some(player),
                    sells: false,
                    slots: None,
                });
            }
            false
        });
    }
    if beds.stirred.is_empty() {
        return;
    }
    let stirred = std::mem::take(&mut beds.stirred);
    let told: Vec<(Entity, Store)> = lookers
        .0
        .iter()
        .filter(|(_, store)| stirred.contains(*store))
        .map(|(link, store)| (*link, *store))
        .collect();
    for (link, store) in told {
        let Some(player) = player_of(&bodies, link) else {
            lookers.0.remove(&link);
            continue;
        };
        let open = beds.may_open(store, player);
        if !open {
            lookers.0.remove(&link);
        }
        if let Ok(mut sender) = senders.get_mut(link) {
            sender.send::<GameChannel>(laden(&mut beds, &mut shelves, store, player, open));
        }
    }
}

/// A picked lock opens the bed or shelf to the thief at once, free.
fn hear_picks(
    mut picks: MessageReader<Picked>,
    mut shelves: Shelves,
    mut beds: ResMut<Beds>,
    mut lookers: ResMut<Lookers>,
    mut senders: Query<&mut MessageSender<Laden>>,
) {
    for picked in picks.read() {
        beds.picked.insert((picked.store, picked.player));
        lookers.0.insert(picked.link, picked.store);
        if let Ok(mut sender) = senders.get_mut(picked.link) {
            let told = laden(&mut beds, &mut shelves, picked.store, picked.player, true);
            sender.send::<GameChannel>(told);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::items::{Item, Stack, item};

    /// A house's barrels come back once each, in the order of its stores,
    /// however many it has, and each is still found by its own place after
    /// others are taken up.
    #[test]
    fn barrels_come_back_in_the_order_of_their_stores() {
        let at = |n: i32| Vessel {
            tile: IVec2::new(n, 7),
            storey: rareicon_world::structures::Storey(0),
        };
        let mut barrels = Barrels::default();
        for n in 0..30 {
            barrels.insert_vacant(at(n), || Barrel {
                keeper: Keeper::Player(n as u64),
                goods: Pack::of(1),
                kept: Vec::new(),
                at: Where::Open,
            });
        }
        let keepers = |barrels: &mut Barrels, stores: &[i32]| -> Vec<Keeper> {
            let stores: Vec<Vessel> = stores.iter().map(|n| at(*n)).collect();
            barrels
                .many_mut(&stores)
                .into_iter()
                .map(|barrel| barrel.keeper)
                .collect()
        };
        let stores = [29, 3, 3, 17, 40, 0, 25, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let player = |ns: &[u64]| ns.iter().map(|n| Keeper::Player(*n)).collect::<Vec<_>>();
        assert_eq!(
            keepers(&mut barrels, &stores),
            player(&[29, 3, 17, 0, 25, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12])
        );
        assert!(barrels.remove(&at(3)).is_some() && barrels.remove(&at(0)).is_some());
        assert!(barrels.remove(&at(3)).is_none());
        assert_eq!(
            keepers(&mut barrels, &stores),
            player(&[29, 17, 25, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12])
        );
        for n in (1..30).filter(|n| *n != 3) {
            assert_eq!(barrels[&at(n)].keeper, Keeper::Player(n as u64));
        }
    }

    fn rubies(count: u16) -> Stack {
        Stack::new(Item::Thing(item::RUBY), count)
    }

    /// A player's body beside cart 0, `rubies` in its bag's first square.
    fn beside(app: &mut App, player: u64, rubies_held: u16) -> (Entity, Entity) {
        let laid = cart::laid()[0];
        let link = app.world_mut().spawn_empty().id();
        let mut bag = Carrying::default();
        bag.0.slots[0] = Some(rubies(rubies_held));
        let at = cart::bed_middle(laid.pose(CartId(0)), laid.kind) + Vec2::Y * 12.0;
        let body = app
            .world_mut()
            .spawn((
                ControlledBy {
                    owner: link,
                    lifetime: Default::default(),
                },
                PlayerId(player),
                Position(at),
                bag,
            ))
            .id();
        (link, body)
    }

    fn ask(app: &mut App, link: Entity, ask: Stow) -> Result<Option<Store>, Refused> {
        app.world_mut()
            .run_system_once(
                move |mut bodies: Bodies,
                      poses: Query<&CartPose>,
                      mut shelves: Shelves,
                      mut beds: ResMut<Beds>| {
                    stow(link, ask, &mut bodies, &poses, &mut shelves, &mut beds)
                },
            )
            .unwrap()
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Beds>()
            .init_resource::<Warrants>()
            .init_resource::<Hours>()
            .init_resource::<Stocks>()
            .init_resource::<Larders>()
            .init_resource::<Stalls>()
            .init_resource::<Purses>();
        app
    }

    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn the_first_to_load_a_cart_has_it_and_nobody_else_can_reach_in() {
        let mut app = app();
        let (mine, _) = beside(&mut app, 7, 5);
        let (theirs, _) = beside(&mut app, 8, 5);
        let load = |player: u64| Stow {
            from: Store::Body(TargetId::Player(player)),
            to: Store::Cart(CartId(0)),
            square: 0,
            count: 2,
            into: None,
        };
        assert_eq!(
            ask(&mut app, mine, load(7)),
            Ok(Some(Store::Cart(CartId(0))))
        );
        let bed = &app.world().resource::<Beds>().beds[&CartId(0)];
        assert_eq!(bed.owner, Some(7));
        assert_eq!(bed.goods.slots[0], Some(rubies(2)));

        assert_eq!(ask(&mut app, theirs, load(8)), Err(Refused::NotYours));
        let unload = Stow {
            from: Store::Cart(CartId(0)),
            to: Store::Body(TargetId::Player(8)),
            square: 0,
            count: 1,
            into: Some(3),
        };
        assert_eq!(ask(&mut app, theirs, unload), Err(Refused::NotYours));
    }

    #[test]
    fn a_body_too_far_off_reaches_nothing_in() {
        let mut app = app();
        let (link, body) = beside(&mut app, 7, 5);
        app.world_mut().get_mut::<Position>(body).unwrap().0 += Vec2::X * 400.0;
        let load = Stow {
            from: Store::Body(TargetId::Player(7)),
            to: Store::Cart(CartId(0)),
            square: 0,
            count: 2,
            into: None,
        };
        assert_eq!(ask(&mut app, link, load), Err(Refused::OutOfReach));
    }

    /// A refused stow tells both sides again as they stand, since the client
    /// moved the stack before it asked.
    #[test]
    fn a_refused_stow_is_told_again_on_both_sides() {
        let mut app = app();
        let (link, body) = beside(&mut app, 7, 5);
        app.world_mut().get_mut::<Position>(body).unwrap().0 += Vec2::X * 400.0;
        let load = Stow {
            from: Store::Body(TargetId::Player(7)),
            to: Store::Cart(CartId(0)),
            square: 0,
            count: 2,
            into: None,
        };
        let before = app
            .world()
            .entity(body)
            .get_change_ticks::<Carrying>()
            .unwrap();
        app.world_mut().increment_change_tick();
        app.world_mut()
            .run_system_once(move |mut bodies: Bodies, mut beds: ResMut<Beds>| {
                put_right(link, [load.from, load.to], &mut bodies, &mut beds);
            })
            .unwrap();
        let after = app
            .world()
            .entity(body)
            .get_change_ticks::<Carrying>()
            .unwrap();
        assert_ne!(before.changed, after.changed, "the bag is told again");
        let beds = app.world().resource::<Beds>();
        assert!(
            beds.stirred.contains(&Store::Cart(CartId(0))),
            "the cart is told again"
        );
    }

    #[test]
    fn a_bag_is_rearranged_square_to_square() {
        let mut app = app();
        let (link, body) = beside(&mut app, 7, 5);
        let shift = Stow {
            from: Store::Body(TargetId::Player(7)),
            to: Store::Body(TargetId::Player(7)),
            square: 0,
            count: 5,
            into: Some(9),
        };
        assert_eq!(ask(&mut app, link, shift), Ok(None));
        let bag = app.world().get::<Carrying>(body).unwrap();
        assert_eq!((bag.0.slots[0], bag.0.slots[9]), (None, Some(rubies(5))));
    }

    fn sword(pick: u16) -> items::Garb {
        items::Garb::new(Slot::Sword, pick, items::WOODEN)
    }

    fn worn(pick: u16) -> Stack {
        Stack::new(Item::Garb(sword(pick)), 1)
    }

    /// Which sword `square` holds, however worn it was settled as it moved.
    fn sword_in(square: Option<Stack>) -> Option<u16> {
        match square?.item {
            Item::Garb(garb) if garb.slot == Slot::Sword => Some(garb.pick),
            _ => None,
        }
    }

    /// `body` dressed in nothing but a sword.
    fn armed(app: &mut App, body: Entity) {
        app.world_mut()
            .entity_mut(body)
            .insert(Wearing(items::Wardrobe::of(vec![sword(
                items::WOODEN_SWORD,
            )])));
    }

    fn held(app: &App, body: Entity) -> Option<u16> {
        let wearing = app.world().get::<Wearing>(body).unwrap();
        wearing.0.get(Slot::Sword).map(|garb| garb.pick)
    }

    fn changing(
        app: &mut App,
        link: Entity,
        ask: impl Into<Change>,
    ) -> Result<Option<Store>, Refused> {
        let ask = ask.into();
        app.world_mut()
            .run_system_once(
                move |mut bodies: Bodies,
                      mut wearing: Query<&mut Wearing>,
                      poses: Query<&CartPose>,
                      shelves: Shelves,
                      mut beds: ResMut<Beds>| {
                    change(
                        link,
                        ask,
                        &mut bodies,
                        &mut wearing,
                        &poses,
                        &shelves,
                        &mut beds,
                    )
                },
            )
            .unwrap()
    }

    fn take_off(player: u64, to: Store, into: Option<u8>) -> TakeOff {
        TakeOff {
            body: TargetId::Player(player),
            slot: Slot::Sword,
            to,
            into,
        }
    }

    #[test]
    fn a_sword_in_hand_is_dragged_straight_into_a_wagon() {
        let mut app = app();
        let (mine, me) = beside(&mut app, 7, 5);
        let (theirs, them) = beside(&mut app, 8, 5);
        armed(&mut app, me);
        armed(&mut app, them);
        let cart = Store::Cart(CartId(0));

        assert_eq!(
            changing(&mut app, mine, take_off(7, cart, Some(2))),
            Ok(Some(cart))
        );
        assert_eq!(held(&app, me), None);
        let bed = &app.world().resource::<Beds>().beds[&CartId(0)];
        assert_eq!(sword_in(bed.goods.slots[2]), Some(items::WOODEN_SWORD));
        assert_eq!(bed.owner, Some(7), "loading it with a sword claims it too");

        assert_eq!(
            changing(&mut app, theirs, take_off(8, cart, None)),
            Err(Refused::NotYours)
        );
        assert_eq!(held(&app, them), Some(items::WOODEN_SWORD));

        let back_on = PutOn {
            body: TargetId::Player(7),
            from: cart,
            square: 2,
            slot: Slot::Sword,
        };
        assert_eq!(changing(&mut app, mine, back_on), Ok(Some(cart)));
        assert_eq!(held(&app, me), Some(items::WOODEN_SWORD));

        app.world_mut().get_mut::<Position>(me).unwrap().0 += Vec2::X * 400.0;
        assert_eq!(
            changing(&mut app, mine, take_off(7, cart, None)),
            Err(Refused::OutOfReach)
        );
        assert_eq!(held(&app, me), Some(items::WOODEN_SWORD));
    }

    #[test]
    fn a_sword_comes_off_where_it_is_dropped_or_stays_in_hand() {
        let mut app = app();
        let (link, me) = beside(&mut app, 7, 5);
        armed(&mut app, me);
        let bag = Store::Body(ME);

        assert_eq!(
            changing(&mut app, link, take_off(7, bag, Some(0))),
            Err(Refused::NoRoom),
            "onto the rubies"
        );
        assert_eq!(held(&app, me), Some(items::WOODEN_SWORD));
        assert_eq!(
            changing(&mut app, link, take_off(7, Store::Shop(IVec2::ZERO), None)),
            Err(Refused::NotYours)
        );
        let stranger = app.world_mut().spawn_empty().id();
        assert_eq!(
            changing(&mut app, stranger, take_off(7, bag, Some(5))),
            Err(Refused::NotThere),
            "somebody else undressed my body"
        );

        assert_eq!(
            changing(&mut app, link, take_off(7, bag, Some(5))),
            Ok(None)
        );
        assert_eq!(held(&app, me), None);
        let carrying = app.world().get::<Carrying>(me).unwrap();
        assert_eq!(sword_in(carrying.0.slots[5]), Some(items::WOODEN_SWORD));
    }

    #[test]
    fn a_garment_goes_on_only_in_its_own_slot_and_swaps_with_what_was_worn() {
        let mut app = app();
        let (link, me) = beside(&mut app, 7, 5);
        armed(&mut app, me);
        let hat = Stack::new(Item::Garb(items::Garb::new(Slot::Hat, 1, items::WOODEN)), 1);
        {
            let mut bag = app.world_mut().get_mut::<Carrying>(me).unwrap();
            bag.0.slots[1] = Some(hat);
            bag.0.slots[2] = Some(worn(items::WAND));
        }
        let put_on = |square: u8, slot: Slot| PutOn {
            body: ME,
            from: Store::Body(ME),
            square,
            slot,
        };

        assert_eq!(
            changing(&mut app, link, put_on(1, Slot::Sword)),
            Err(Refused::NoRoom),
            "a hat in the sword hand"
        );
        assert_eq!(
            changing(&mut app, link, put_on(0, Slot::Sword)),
            Err(Refused::NoRoom),
            "rubies in the sword hand"
        );
        assert_eq!(changing(&mut app, link, put_on(2, Slot::Sword)), Ok(None));
        assert_eq!(held(&app, me), Some(items::WAND));
        let carrying = app.world().get::<Carrying>(me).unwrap();
        assert_eq!(sword_in(carrying.0.slots[2]), Some(items::WOODEN_SWORD));
        assert_eq!(changing(&mut app, link, put_on(1, Slot::Hat)), Ok(None));
        let carrying = app.world().get::<Carrying>(me).unwrap();
        assert_eq!(carrying.0.slots[1], None);
    }

    #[test]
    fn a_barrel_takes_a_sword_only_from_whoever_may_open_it() {
        let mut app = app();
        let (link, me, barrel) = by_a_barrel(&mut app, 7);
        armed(&mut app, me);
        let store = Store::Vessel(barrel);
        app.world_mut().resource_mut::<Beds>().empty(barrel);
        assert_eq!(
            changing(&mut app, link, take_off(7, store, None)),
            Err(Refused::NotYours)
        );
        assert_eq!(held(&app, me), Some(items::WOODEN_SWORD));
        app.world_mut()
            .resource_mut::<Beds>()
            .picked
            .insert((store, 7));
        assert_eq!(
            changing(&mut app, link, take_off(7, store, None)),
            Ok(Some(store))
        );
        assert_eq!(held(&app, me), None);
    }

    /// A refused change tells the back and both stores again, since the
    /// client changed it over before it asked.
    #[test]
    fn a_refused_change_is_told_again_on_the_back_and_both_sides() {
        let mut app = app();
        let (link, me) = beside(&mut app, 7, 5);
        armed(&mut app, me);
        let ask = Change::from(take_off(7, Store::Cart(CartId(0)), Some(0)));
        let ticks = |app: &App| {
            let body = app.world().entity(me);
            (
                body.get_change_ticks::<Wearing>().unwrap().changed,
                body.get_change_ticks::<Carrying>().unwrap().changed,
            )
        };
        let before = ticks(&app);
        app.world_mut().increment_change_tick();
        app.world_mut()
            .run_system_once(
                move |mut bodies: Bodies,
                      mut wearing: Query<&mut Wearing>,
                      mut beds: ResMut<Beds>| {
                    put_back_on(link, ask, &mut bodies, &mut wearing, &mut beds);
                },
            )
            .unwrap();
        let after = ticks(&app);
        assert_ne!(before.0, after.0, "the back is told again");
        assert_ne!(before.1, after.1, "the bag is told again");
        assert!(
            app.world()
                .resource::<Beds>()
                .stirred
                .contains(&Store::Cart(CartId(0))),
            "the cart is told again"
        );
    }

    fn body(app: &mut App, link: Entity, at: Vec2, id: Option<u64>, held: u16) -> Entity {
        let mut bag = Carrying::default();
        if held > 0 {
            bag.0.slots[0] = Some(rubies(held));
        }
        let mut body = app.world_mut().spawn((
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
            Position(at),
            bag,
        ));
        match id {
            Some(id) => body.insert(PlayerId(id)),
            None => body.insert(Companion {
                owner: PlayerId(7),
                slot: 1,
            }),
        };
        body.id()
    }

    fn hand(from: TargetId, to: TargetId, count: u16) -> Stow {
        Stow {
            from: Store::Body(from),
            to: Store::Body(to),
            square: 0,
            count,
            into: None,
        }
    }

    const ME: TargetId = TargetId::Player(7);
    const MINE: TargetId = TargetId::Companion { owner: 7, slot: 1 };

    fn rubies_in(app: &App, who: Entity) -> u16 {
        app.world()
            .get::<Carrying>(who)
            .unwrap()
            .count(|held| held.item == Item::Thing(item::RUBY))
    }

    #[test]
    fn a_body_hands_to_its_own_companion() {
        let mut app = app();
        let link = app.world_mut().spawn_empty().id();
        let me = body(&mut app, link, Vec2::ZERO, Some(7), 5);
        let friend = body(&mut app, link, Vec2::new(30.0, 0.0), None, 0);
        assert_eq!(ask(&mut app, link, hand(ME, MINE, 2)), Ok(None));
        assert_eq!((rubies_in(&app, me), rubies_in(&app, friend)), (3, 2));
    }

    /// A companion's bag open beside the player's: part of a stack dragged
    /// onto a chosen square of the other tops up what is there, both ways.
    #[test]
    fn part_of_a_stack_dropped_on_a_companions_square_tops_it_up_and_comes_back() {
        let mut app = app();
        let link = app.world_mut().spawn_empty().id();
        let me = body(&mut app, link, Vec2::ZERO, Some(7), 5);
        let friend = body(&mut app, link, Vec2::new(30.0, 0.0), None, 0);
        app.world_mut().get_mut::<Carrying>(friend).unwrap().0.slots[6] = Some(rubies(1));
        let onto = |from, to, count, into| Stow {
            into: Some(into),
            ..hand(from, to, count)
        };
        assert_eq!(ask(&mut app, link, onto(ME, MINE, 3, 6)), Ok(None));
        let theirs = &app.world().get::<Carrying>(friend).unwrap().0;
        assert_eq!(theirs.slots[6], Some(rubies(4)));
        assert_eq!(
            app.world().get::<Carrying>(me).unwrap().0.slots[0],
            Some(rubies(2))
        );

        let back = Stow {
            square: 6,
            ..onto(MINE, ME, 2, 0)
        };
        assert_eq!(ask(&mut app, link, back), Ok(None));
        assert_eq!((rubies_in(&app, me), rubies_in(&app, friend)), (4, 2));
        assert_eq!(
            app.world().get::<Carrying>(me).unwrap().0.slots[0],
            Some(rubies(4))
        );
    }

    #[test]
    fn a_hand_between_somebody_elses_bodies_is_refused() {
        let mut app = app();
        let link = app.world_mut().spawn_empty().id();
        let theirs = app.world_mut().spawn_empty().id();
        let me = body(&mut app, link, Vec2::ZERO, Some(7), 5);
        body(&mut app, theirs, Vec2::ZERO, Some(8), 0);
        let them = TargetId::Player(8);
        assert_eq!(
            ask(&mut app, link, hand(ME, them, 1)),
            Err(Refused::NotYours)
        );
        assert_eq!(
            ask(&mut app, link, hand(them, ME, 1)),
            Err(Refused::NotYours)
        );
        assert_eq!(rubies_in(&app, me), 5);
    }

    #[test]
    fn a_hand_out_of_reach_is_refused() {
        let mut app = app();
        let link = app.world_mut().spawn_empty().id();
        let me = body(&mut app, link, Vec2::ZERO, Some(7), 5);
        let far = Vec2::new(rareicon_world::items::HAND_REACH + 1.0, 0.0);
        body(&mut app, link, far, None, 0);
        assert_eq!(
            ask(&mut app, link, hand(ME, MINE, 1)),
            Err(Refused::OutOfReach)
        );
        assert_eq!(rubies_in(&app, me), 5);
    }

    #[test]
    fn a_hand_of_more_than_is_there_moves_nothing() {
        let mut app = app();
        let link = app.world_mut().spawn_empty().id();
        let me = body(&mut app, link, Vec2::ZERO, Some(7), 5);
        body(&mut app, link, Vec2::ZERO, None, 0);
        assert_eq!(
            ask(&mut app, link, hand(ME, MINE, 6)),
            Err(Refused::NotThere)
        );
        assert_eq!(rubies_in(&app, me), 5);
    }

    #[test]
    fn a_picked_cart_lets_its_thief_in_until_they_shut_it() {
        let mut app = app();
        let (owner, _) = beside(&mut app, 7, 5);
        let (thief, _) = beside(&mut app, 8, 5);
        let load = |player: u64| Stow {
            from: Store::Body(TargetId::Player(player)),
            to: Store::Cart(CartId(0)),
            square: 0,
            count: 1,
            into: None,
        };
        assert_eq!(
            ask(&mut app, owner, load(7)),
            Ok(Some(Store::Cart(CartId(0))))
        );
        assert!(
            app.world()
                .resource::<Beds>()
                .locked_against(Store::Cart(CartId(0)), 8)
        );
        assert_eq!(ask(&mut app, thief, load(8)), Err(Refused::NotYours));

        app.world_mut()
            .resource_mut::<Beds>()
            .picked
            .insert((Store::Cart(CartId(0)), 8));
        assert!(
            !app.world()
                .resource::<Beds>()
                .locked_against(Store::Cart(CartId(0)), 8)
        );
        let take = Stow {
            from: Store::Cart(CartId(0)),
            to: Store::Body(TargetId::Player(8)),
            square: 0,
            count: 1,
            into: Some(5),
        };
        assert_eq!(ask(&mut app, thief, take), Ok(Some(Store::Cart(CartId(0)))));
        assert_eq!(
            app.world().resource::<Beds>().beds[&CartId(0)].owner,
            Some(7),
            "a thief does not come to own what they rob"
        );
    }

    /// The first barrel the rows lay in a house, and a player's body by it.
    fn by_a_barrel(app: &mut App, player: u64) -> (Entity, Entity, Vessel) {
        let tile = rareicon_world::TILE_SIZE as f32;
        let barrel = rareicon_world::structures::houses()
            .find_map(|house| {
                house
                    .pieces()
                    .into_iter()
                    .find(|(placed, _)| placed.piece == "barrel")
                    .map(|(placed, layer)| {
                        Vessel::at(house.origin() + placed.at * tile, Storey(layer.storey))
                    })
            })
            .expect("a barrel laid in a house");
        let link = app.world_mut().spawn_empty().id();
        let body = body(app, link, barrel.middle(), Some(player), 0);
        app.world_mut().entity_mut(body).insert(barrel.storey);
        (link, body, barrel)
    }

    #[test]
    fn a_barrel_is_shut_to_a_player_until_they_pick_it() {
        let mut app = app();
        let (link, body, barrel) = by_a_barrel(&mut app, 7);
        let store = Store::Vessel(barrel);
        assert!(app.world().resource::<Beds>().locked_against(store, 7));
        let take = Stow {
            from: store,
            to: Store::Body(TargetId::Player(7)),
            square: 0,
            count: 1,
            into: None,
        };
        assert_eq!(ask(&mut app, link, take), Err(Refused::NotYours));

        app.world_mut()
            .resource_mut::<Beds>()
            .picked
            .insert((store, 7));
        let laid = {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            let goods = &mut beds.vessel(barrel).unwrap().goods;
            if goods.used() == 0 {
                goods.take_in(Stack::new(Item::Thing(items::item::GRAIN), 3));
            }
            goods.clone()
        };
        let first = laid
            .slots
            .iter()
            .position(Option::is_some)
            .expect("a barrel with something in it");
        let take = Stow {
            square: first as u8,
            ..take
        };
        assert_eq!(ask(&mut app, link, take), Ok(Some(store)));
        let bag = app.world().get::<Carrying>(body).unwrap();
        assert_eq!(bag.0.used(), 1);
        assert_ne!(
            app.world().resource::<Beds>().vessels[&barrel].keeper,
            Keeper::Player(7),
            "a thief does not come to own what they rob"
        );
    }

    #[test]
    fn a_barrel_is_reached_only_from_its_own_floor() {
        let mut app = app();
        let (link, body, barrel) = by_a_barrel(&mut app, 7);
        let store = Store::Vessel(barrel);
        app.world_mut()
            .resource_mut::<Beds>()
            .picked
            .insert((store, 7));
        app.world_mut()
            .entity_mut(body)
            .insert(Storey(barrel.storey.0 + 1));
        let take = Stow {
            from: store,
            to: Store::Body(TargetId::Player(7)),
            square: 0,
            count: 1,
            into: None,
        };
        assert_eq!(ask(&mut app, link, take), Err(Refused::OutOfReach));
    }

    #[test]
    fn what_a_barrel_holds_is_the_same_for_every_looker() {
        let mut app = app();
        let (_, _, barrel) = by_a_barrel(&mut app, 7);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        let first = beds.vessel(barrel).unwrap().goods.clone();
        assert_eq!(beds.vessel(barrel).unwrap().goods.slots, first.slots);
        beds.vessel(barrel).unwrap().goods.slots[0] = None;
        assert!(
            beds.vessel(barrel).unwrap().goods.slots[0].is_none(),
            "found once, then kept as it is left"
        );
    }

    /// A stall in sight of a watch serves nobody its town has named, and the
    /// till of a picked shop gives up half of what it holds to the thief.
    #[test]
    fn a_named_thief_is_not_served_and_a_picked_till_is_robbed() {
        let tile = rareicon_world::TILE_SIZE as f32;
        let stall = rareicon_world::settlement::settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .find(|prop| {
                rareicon_world::villagers::wares(prop).is_some()
                    && rareicon_world::watch::watching(prop.at * tile).is_some()
            })
            .expect("a let stall in sight of a watch")
            .clone();
        let house = stall.at.floor().as_ivec2();
        let town = rareicon_world::watch::watching(stall.at * tile).unwrap();
        let mut app = app();
        app.insert_resource(Hours(rareicon_world::WorldTime::from_days(
            3.0 + 10.0 / 24.0,
        )));
        let link = app.world_mut().spawn_empty().id();
        let front = stall.at + rareicon_world::villagers::front_of(&stall.piece) * 1.5;
        app.world_mut().spawn((
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
            PlayerId(7),
            Position(front * tile),
            Carrying::default(),
            Purse(100),
        ));
        app.world_mut()
            .resource_mut::<Warrants>()
            .name(town, 7, 0.0);
        let buy_one = Stow {
            from: Store::Shop(house),
            to: Store::Body(TargetId::Player(7)),
            square: 0,
            count: 1,
            into: None,
        };
        assert_eq!(ask(&mut app, link, buy_one), Err(Refused::Shunned));

        let before = app
            .world_mut()
            .resource_mut::<Purses>()
            .coins(Till::Shop(house));
        let robbed = app
            .world_mut()
            .run_system_once(move |mut shelves: Shelves| shelves.rob(link, house))
            .unwrap();
        assert_eq!(robbed, before / 2);
        assert!(robbed > 0, "a till with nothing to rob");
        let mut purses = app.world_mut().query::<&Purse>();
        assert_eq!(purses.single(app.world()).unwrap().0, 100 + robbed);
    }

    /// An open stall sells its first ware to a body at its front, for coins;
    /// shut for the night it sells nothing.
    #[test]
    fn an_open_stall_sells_and_a_shut_one_does_not() {
        let stall = rareicon_world::settlement::settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .find(|prop| rareicon_world::villagers::wares(prop).is_some())
            .expect("a let stall")
            .clone();
        let (wares, _) = rareicon_world::villagers::wares(&stall).unwrap();
        let tile = rareicon_world::TILE_SIZE as f32;
        let mut app = app();
        app.init_resource::<Messages<crate::quests::Did>>();
        let did = |app: &mut App| -> Vec<_> {
            app.world_mut()
                .resource_mut::<Messages<crate::quests::Did>>()
                .drain()
                .map(|did| (did.link, did.deed))
                .collect()
        };
        let morning = rareicon_world::WorldTime::from_days(3.0 + 10.0 / 24.0);
        app.insert_resource(Hours(morning));
        let laid = stock::Stall::found(wares, morning).held(wares[0]);
        let link = app.world_mut().spawn_empty().id();
        let front = stall.at + rareicon_world::villagers::front_of(&stall.piece) * 1.5;
        app.world_mut().spawn((
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
            PlayerId(7),
            Position(front * tile),
            Carrying::default(),
            Purse(100),
        ));
        let buy_one = Stow {
            from: Store::Shop(stall.at.floor().as_ivec2()),
            to: Store::Body(TargetId::Player(7)),
            square: 0,
            count: 1,
            into: None,
        };
        assert!(
            ask(&mut app, link, buy_one).is_ok(),
            "an open stall did not sell"
        );
        assert_eq!(did(&mut app), [(link, Deed::Bought(wares[0], 1))]);
        let held = |app: &mut App| {
            let mut bags = app.world_mut().query::<(&Carrying, &Purse)>();
            let (bag, purse) = bags.single(app.world()).unwrap();
            let square = bag
                .slots
                .iter()
                .position(|held| held.is_some_and(|held| held.item == Item::Thing(wares[0])));
            (square, purse.0)
        };
        let mut bags = app.world_mut().query::<&Carrying>();
        let bag = bags.single(app.world()).unwrap();
        assert_eq!(bag.count(|held| held.item == Item::Thing(wares[0])), 1);
        assert_eq!(
            held(&mut app).1,
            100 - u64::from(stock::price_now(wares[0], laid))
        );

        let (Some(square), paid) = held(&mut app) else {
            panic!("nothing bought");
        };
        let sell_one = Stow {
            from: Store::Body(TargetId::Player(7)),
            to: Store::Shop(stall.at.floor().as_ivec2()),
            square: square as u8,
            count: 1,
            into: None,
        };
        assert!(
            ask(&mut app, link, sell_one).is_ok(),
            "the stall did not buy its own ware"
        );
        assert_eq!(did(&mut app), [(link, Deed::Sold(wares[0], 1))]);
        let (gone, after) = held(&mut app);
        assert_eq!(gone, None);
        assert_eq!(
            after,
            paid + u64::from(stock::offer_now(wares[0], laid - 1))
        );
        assert!(
            items::offer(wares[0]) < items::price(wares[0]),
            "it paid what it asks"
        );

        let mut bags = app.world_mut().query::<&mut Carrying>();
        bags.single_mut(app.world_mut()).unwrap().slots[square] = Some(rubies(1));
        assert_eq!(
            ask(&mut app, link, sell_one),
            Err(Refused::NotYours),
            "it bought what it does not sell"
        );
        // Sold back up to a full counter, and refused past it.
        let refused = (0..=stock::STALL_HOLDS)
            .map(|_| {
                let mut bags = app.world_mut().query::<&mut Carrying>();
                bags.single_mut(app.world_mut()).unwrap().slots[square] =
                    Some(Stack::new(Item::Thing(wares[0]), 1));
                ask(&mut app, link, sell_one)
            })
            .find(Result::is_err);
        assert_eq!(refused, Some(Err(Refused::NoRoom)), "past a full counter");

        app.insert_resource(Hours(rareicon_world::WorldTime::from_days(
            3.0 + 23.0 / 24.0,
        )));
        assert_eq!(ask(&mut app, link, buy_one), Err(Refused::NotThere));
        assert_eq!(ask(&mut app, link, sell_one), Err(Refused::NotYours));
    }

    /// A bakery whose baker has walked out bakes nothing until they are
    /// back, and bakes again after.
    #[test]
    fn a_bakery_whose_baker_walked_out_bakes_nothing() {
        let bread = items::item::BREAD;
        let (bakery, stores) = rareicon_world::structures::houses()
            .find_map(|house| {
                let (_, recipe) = make::workshop(&house)?;
                recipe
                    .makes
                    .contains(&bread)
                    .then(|| (house, make::stores_of(&house)))
            })
            .expect("a bakery");
        let mut beds = Beds::default();
        let held =
            |beds: &mut Beds, at: f64| beds.held_in(&bakery, bread, WorldTime::from_days(at));
        let start = held(&mut beds, 3.0);
        beds.put_in_house(&bakery, items::item::GRAIN, 40, WorldTime::from_days(3.0));
        let idle: HashSet<HouseKey> = [bakery.key()].into_iter().collect();
        beds.down_tools(idle, WorldTime::from_days(3.0));
        assert_eq!(held(&mut beds, 5.0), start, "baked while walked out");
        beds.down_tools(HashSet::default(), WorldTime::from_days(5.0));
        assert!(held(&mut beds, 6.0) > start, "never baked again");
        assert!(!stores.is_empty());
    }

    #[test]
    fn a_workshop_stops_when_its_workers_household_leaves() {
        let bread = items::item::BREAD;
        let bakery = rareicon_world::structures::houses()
            .find(|house| {
                make::workshop(house).is_some_and(|(_, recipe)| recipe.makes.contains(&bread))
            })
            .expect("a bakery");
        let home = make::worker_home(&bakery).expect("the baker lives somewhere");
        let home = rareicon_world::structures::houses()
            .find(|house| house.key() == home)
            .expect("the baker's house");
        let mut beds = Beds::default();
        let held =
            |beds: &mut Beds, at: f64| beds.held_in(&bakery, bread, WorldTime::from_days(at));
        let start = held(&mut beds, 3.0);
        beds.put_in_house(&bakery, items::item::GRAIN, 40, WorldTime::from_days(3.0));
        beds.move_out(&home, Town::Region(IVec2::ZERO), WorldTime::from_days(3.0));
        assert_eq!(held(&mut beds, 5.0), start, "baked with the baker gone");
        assert!(
            beds.works_a_trade(home.key()),
            "the baker's household worked no trade"
        );
        beds.move_in(&home, WorldTime::from_days(5.0));
        assert!(held(&mut beds, 6.0) > start, "never baked again");
    }

    /// A house two trades work in makes what each of them makes, each by
    /// their own day: the second is not lost behind the first.
    #[test]
    fn a_house_two_trades_work_in_makes_what_both_make() {
        let bread = items::item::BREAD;
        let bakery = rareicon_world::structures::houses()
            .find(|house| {
                make::workshop(house).is_some_and(|(_, recipe)| recipe.makes.contains(&bread))
            })
            .expect("a bakery");
        let miller = rareicon_world::structures::houses()
            .find_map(|house| {
                make::makers(&house)
                    .into_iter()
                    .find(|maker| maker.recipe.makes.contains(&items::item::FLOUR))
            })
            .expect("a miller");
        let now = |at: f64| WorldTime::from_days(at);
        let mut beds = Beds::default();
        let baked = beds.held_in(&bakery, bread, now(3.0));
        beds.workshops
            .get_mut(&bakery.key())
            .expect("the bakery made up")
            .makers
            .push((miller, make::Made::since(now(3.0))));
        beds.put_in_house(&bakery, items::item::FLOUR, 12, now(3.0));
        beds.put_in_house(&bakery, items::item::GRAIN, 12, now(3.0));
        let grain = beds.held_in(&bakery, items::item::GRAIN, now(3.0));
        assert!(
            beds.held_in(&bakery, bread, now(5.0)) > baked,
            "nothing baked"
        );
        assert!(
            beds.held_in(&bakery, items::item::GRAIN, now(5.0)) < grain,
            "nothing milled beside the baking"
        );
    }

    #[test]
    fn a_workshop_whose_worker_lives_elsewhere_works_on_when_its_house_is_left() {
        let Some((shop, made)) = rareicon_world::structures::houses().find_map(|house| {
            let (_, recipe) = make::workshop(&house)?;
            (make::worker_home(&house)? != house.key()).then(|| (house, recipe.makes[0]))
        }) else {
            return;
        };
        let mut beds = Beds::default();
        let now = |at: f64| WorldTime::from_days(at);
        let start = beds.held_in(&shop, made, now(3.0));
        for (item, _) in make::workshop(&shop).expect("a trade").1.inputs[0].iter() {
            beds.put_in_house(&shop, *item, 40, now(3.0));
        }
        beds.move_out(&shop, Town::Region(IVec2::ZERO), now(3.0));
        assert!(
            beds.held_in(&shop, made, now(5.0)) > start,
            "a workshop stopped for want of a household that never worked it"
        );
    }

    /// A bakery's stores fill with what its baker bakes from their grain
    /// while nobody looks, worked out when the store is next looked in.
    #[test]
    fn a_bakerys_store_holds_its_bread_a_day_later() {
        let bread = items::item::BREAD;
        let (bakery, stores) = rareicon_world::structures::houses()
            .find_map(|house| {
                let (_, recipe) = make::workshop(&house)?;
                recipe
                    .makes
                    .contains(&bread)
                    .then(|| (house, make::stores_of(&house)))
            })
            .expect("a bakery");
        let mut beds = Beds::default();
        let held = |beds: &mut Beds| -> u16 {
            let mut all = 0;
            for at in &stores {
                if let Some(barrel) = beds.vessel(*at) {
                    all += barrel.goods.count(|stack| stack.item == Item::Thing(bread));
                }
            }
            all
        };
        beds.make_up(Store::Vessel(stores[0]), WorldTime::from_days(3.0));
        beds.put_in_house(&bakery, items::item::GRAIN, 40, WorldTime::from_days(3.0));
        let before = held(&mut beds);
        beds.make_up(Store::Vessel(stores[0]), WorldTime::from_days(4.0));
        assert!(held(&mut beds) > before, "no bread baked in a day");
        assert!(
            stores
                .iter()
                .all(|at| beds.stirred.contains(&Store::Vessel(*at)))
        );
    }

    /// A barrel in a house for sale is the town's until the house is bought,
    /// whether or not it was opened before, and its buyer's after.
    #[test]
    fn a_bought_houses_barrels_are_its_owners() {
        let barrel = rareicon_world::homes::for_sale().find_map(|house| {
            let inside = house.origin() + Vec2::splat(rareicon_world::TILE_SIZE as f32 / 2.0);
            rareicon_world::structures::furniture(inside, Storey::GROUND, |piece| piece == "barrel")
                .first()
                .map(|(_, at)| (house.id, Vessel::at(*at, Storey::GROUND)))
        });
        let (house, opened) = barrel.expect("a barrel in a house for sale");
        let mut beds = Beds::default();
        assert!(!beds.opens_for(opened, 7));
        assert!(beds.bed(Store::Vessel(opened)).is_some());
        beds.held(house, 7);
        assert!(beds.opens_for(opened, 7) && !beds.opens_for(opened, 8));
        let mut fresh = Beds::default();
        fresh.held(house, 7);
        assert!(fresh.opens_for(opened, 7));
    }

    /// At a bank a player's own vault takes from their bag and gives back;
    /// another's is shut to them, and away from a bank theirs is out of reach.
    #[test]
    fn a_vault_is_its_owners_at_any_bank() {
        use rareicon_world::estate::{LotRef, Style, Town};
        use rareicon_world::settlement::{Offer, RowId, buildings};
        use rareicon_world::structures::Side;
        let row = buildings()
            .iter()
            .find(|row| stock::offers(&row.services, Offer::Bank))
            .expect("a bank row");
        let mut app = app();
        let (link, body) = beside(&mut app, 7, 5);
        let at = app.world().get::<Position>(body).unwrap().0;
        let corner = rareicon_world::world_to_tile(at) + IVec2::new(1, 1);
        let bank = app
            .world_mut()
            .spawn((
                Building {
                    id: row.id,
                    house: 0,
                    lot: LotRef {
                        town: Town::Row(RowId::of("long-field-village")),
                        lot: 0,
                    },
                    corner,
                    size: IVec2::new(4, 4),
                    storeys: 1,
                    facing: Side::South,
                    style: Style::ROW,
                },
                Services(row.services.clone()),
            ))
            .id();
        let put = Stow {
            from: Store::Body(TargetId::Player(7)),
            to: Store::Vault(7),
            square: 0,
            count: 2,
            into: None,
        };
        assert_eq!(ask(&mut app, link, put), Ok(Some(Store::Vault(7))));
        let take = Stow {
            from: Store::Vault(7),
            to: Store::Body(TargetId::Player(7)),
            square: 0,
            count: 1,
            into: None,
        };
        assert_eq!(ask(&mut app, link, take), Ok(Some(Store::Vault(7))));
        let theirs = Stow {
            to: Store::Vault(8),
            ..put
        };
        assert_eq!(ask(&mut app, link, theirs), Err(Refused::NotYours));
        app.world_mut().despawn(bank);
        assert_eq!(ask(&mut app, link, put), Err(Refused::OutOfReach));
    }

    #[test]
    fn a_shop_sells_at_its_rows_price_and_not_on_credit() {
        let price = u64::from(stock::price_now(item::RUBY, 3));
        let mut shelf = Pack::of(4);
        shelf.slots[0] = Some(rubies(3));
        let mut bag = Pack::of(6);
        let mut purse = Purse(price * 2);

        let unpaid = buy(&mut shelf, 0, 3, &mut bag, None, &mut purse);
        assert_eq!(unpaid, Err(Refused::Unpaid));
        assert_eq!(shelf.slots[0], Some(rubies(3)), "it moved unpaid for");

        let paid = buy(&mut shelf, 0, 2, &mut bag, Some(4), &mut purse);
        assert_eq!(paid, Ok(price * 2));
        assert_eq!(shelf.slots[0], Some(rubies(1)));
        assert_eq!(bag.slots[4], Some(rubies(2)));
        assert_eq!(purse, Purse(0));
    }

    #[test]
    fn a_stall_with_an_empty_till_buys_nothing() {
        let mut shelf = Pack::of(4);
        let mut bag = Pack::of(12);
        bag.slots[0] = Some(rubies(2));
        let mut purse = Purse::default();
        let short = sell(&mut bag, 0, 2, &mut shelf, &[item::RUBY], 0, &mut purse);
        assert_eq!(short, Err(Refused::Short));
        assert_eq!(bag.slots[0], Some(rubies(2)), "taken unpaid");
        let worth = u64::from(stock::offer_now(item::RUBY, 0)) * 2;
        let sold = sell(&mut bag, 0, 2, &mut shelf, &[item::RUBY], worth, &mut purse);
        assert_eq!(sold, Ok(worth));
        assert_eq!(purse, Purse(worth));
    }

    #[test]
    fn a_purchase_with_no_room_keeps_the_coins() {
        let mut shelf = Pack::of(2);
        shelf.slots[0] = Some(rubies(1));
        let mut bag = Pack::of(2);
        bag.slots[1] = Some(Stack::new(Item::Thing(rareicon_world::items::DRINKS[0]), 1));
        let mut purse = Purse(500);
        let refused = buy(&mut shelf, 0, 1, &mut bag, Some(1), &mut purse);
        assert_eq!(refused, Err(Refused::NoRoom));
        assert_eq!(purse, Purse(500));
    }
}
