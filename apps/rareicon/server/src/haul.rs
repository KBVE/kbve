//! Goods carried across a place: a workshop's makings to the trade that
//! uses them, a farm's produce to the stall that sells it, a bakery's bread
//! to the inn. The goods leave the store they were in when the porter sets
//! out and land where they were going by the clock, whether anybody is near
//! to see the porter walk it or not.

use bevy::prelude::*;
use mmorpg_net::dim2::{Position, Storey};
use rareicon_world::WorldTime;
use rareicon_world::estate::Town;
use rareicon_world::items::{ItemKey, Stack};
use rareicon_world::memo::TileMap;
use rareicon_world::settlement::{Building, Services};
use rareicon_world::stock::{self, LARDER_HOLDS};
use rareicon_world::structures::{House, HouseKey};
use rareicon_world::transport::trip::Trip;
use rareicon_world::villagers::Doing;
use rareicon_world::wear::Where;
use std::collections::HashMap;

use crate::hours::Hours;
use crate::purse::{Purses, Till};
use crate::session::Fallen;
use crate::stow::{Beds, Stalls};
use crate::supply::Larders;
use crate::trips::{Errand, Journeys, Travelling, Who};
use crate::villagers::Lives;

/// Ticks between a place looking over what it is short of.
const LOOKS_EVERY: u32 = mmorpg_net::TICK_HZ as u32 * 5;

/// Most a porter carries at once.
pub const LOAD: u16 = 12;

/// Of what its trade uses, a workshop below this many sends for more.
pub const USES_BELOW: u16 = 4;

/// Where a haul is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// The stores of a house, by its key, for its trade to use.
    House(HouseKey),
    /// The counter of the stall on this tile.
    Stall(IVec2),
    /// The larder of the inn with this corner.
    Larder(IVec2),
    /// The drinks of the store with this corner.
    Store(IVec2),
}

/// Goods on their way.
#[derive(Clone, Debug)]
pub struct Haul {
    pub to: Bound,
    pub item: ItemKey,
    /// What is carried, each square's share as it was taken: a tool or a
    /// coat lands as worn as it set out, and food as stale as it got on the
    /// way, carried loose.
    pub goods: Vec<Stack>,
    /// The house they were taken from, which takes back what is not wanted.
    pub from: HouseKey,
    pub arrives: WorldTime,
    /// Whose body carries them, which lands them when it gets there.
    pub by: Option<Who>,
}

/// Every haul under way.
#[derive(Resource, Default)]
pub struct Hauls(pub Vec<Haul>);

impl Hauls {
    /// Every haul to or from a generated house whose place `streamed_out`:
    /// with nowhere to land or go back to, it is called off.
    pub fn forget_houses(&mut self, streamed_out: impl Fn(HouseKey) -> bool) {
        self.0.retain(|haul| {
            !streamed_out(haul.from) && !matches!(haul.to, Bound::House(key) if streamed_out(key))
        });
    }

    /// The goods `who` carries arrive when its journey, set out again, now
    /// has it there.
    pub fn delayed(&mut self, who: Who, arrives: WorldTime) {
        for haul in self.0.iter_mut().filter(|haul| haul.by == Some(who)) {
            haul.arrives = arrives;
        }
    }

    /// Whether `item` is already on its way to `to`.
    pub fn bound(&self, to: Bound, item: ItemKey) -> bool {
        self.0.iter().any(|haul| haul.to == to && haul.item == item)
    }
}

pub struct HaulPlugin;

impl Plugin for HaulPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hauls>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .init_resource::<crate::upkeep::Stocks>()
            .init_resource::<crate::places::Movers>()
            .add_message::<crate::places::Moved>()
            .add_systems(
                FixedUpdate,
                (
                    down_tools,
                    ready,
                    land,
                    send,
                    crate::places::count_present,
                    crate::places::arrive,
                    crate::places::announce,
                )
                    .chain(),
            );
    }
}

/// How far a place sends to another for what none of its own makes, in
/// world pixels: a day's walk or so.
const BUYS_WITHIN: f32 = 600.0 * rareicon_world::TILE_SIZE as f32;

/// A body of a house that could carry: its worker, home or about, up and
/// going nowhere.
type Idle = (Without<Travelling>, Without<Fallen>);

/// What sending a haul looks over.
#[derive(bevy::ecs::system::SystemParam)]
struct Looks<'w, 's> {
    hours: Res<'w, Hours>,
    beds: ResMut<'w, Beds>,
    stalls: Res<'w, Stalls>,
    larders: ResMut<'w, Larders>,
    stocks: ResMut<'w, crate::upkeep::Stocks>,
    hauls: ResMut<'w, Hauls>,
    journeys: ResMut<'w, Journeys>,
    purses: ResMut<'w, Purses>,
    places: ResMut<'w, crate::places::Places>,
    movers: ResMut<'w, crate::places::Movers>,
    moved: MessageWriter<'w, crate::places::Moved>,
    payroll: Option<Res<'w, crate::wages::Payroll>>,
    buildings: Query<'w, 's, (&'static Building, &'static Services)>,
    workers: Query<'w, 's, (Entity, &'static Lives, &'static Position), Idle>,
    hands: Query<'w, 's, (&'static Lives, &'static mmorpg_net::dim2::Wearing)>,
    bodies: Query<'w, 's, &'static Lives>,
    #[cfg(test)]
    scans: Option<Res<'w, ScansEveryHouse>>,
}

/// Each house whose worker has walked out for want of pay stops making, as
/// the payroll says, and starts again once they are paid.
fn down_tools(
    hours: Res<Hours>,
    payroll: Option<Res<crate::wages::Payroll>>,
    mut beds: ResMut<Beds>,
) {
    let Some(payroll) = payroll.filter(|payroll| payroll.is_changed()) else {
        return;
    };
    let idle = rareicon_world::villagers::villagers()
        .iter()
        .filter(|villager| payroll.walked_out(villager))
        .filter_map(|villager| villager.works_in)
        .map(crate::wages::baked)
        .filter_map(|till| match till {
            Till::House(key) => Some(key),
            _ => None,
        })
        .collect();
    beds.down_tools(idle, hours.0);
}

/// Houses a look has yet to set up, readied this many a tick: a place's two
/// hundred at once held the look's tick for 20 to 30ms.
const READIED_A_TICK: usize = 8;

fn ready(
    hours: Res<Hours>,
    mut beds: ResMut<Beds>,
    raised: Query<Entity, Added<Building>>,
    standing: Query<&Building>,
    mut due: Local<std::collections::VecDeque<Entity>>,
) {
    due.extend(raised.iter());
    for _ in 0..READIED_A_TICK.min(due.len()) {
        let Some(entity) = due.pop_front() else {
            return;
        };
        let Ok(building) = standing.get(entity) else {
            continue;
        };
        if let Some(house) = rareicon_world::structures::house_at(middle(building)) {
            beds.ready(&house, hours.0);
        } else if let Town::Region(region) = building.lot.town
            && !rareicon_world::generated::is_ready(region)
        {
            due.push_back(entity);
        }
    }
}

/// A look's lists, kept from one look to the next.
#[derive(Default)]
struct Kept {
    houses: Vec<(House, Vec2, HouseKey, Town)>,
    stock: Vec<TileMap<ItemKey, u16>>,
    holders: TileMap<ItemKey, Vec<usize>>,
    standing_at: TileMap<(u32, u32), usize>,
    uses: Vec<ItemKey>,
    wants: Vec<(Bound, Vec2, ItemKey, u16)>,
    households: HashMap<Town, Vec<rareicon_world::figures::Household>>,
    made_here: Vec<ItemKey>,
}

fn send(mut commands: Commands, mut tick: Local<u32>, mut kept: Local<Kept>, mut looks: Looks) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(LOOKS_EVERY) {
        return;
    }
    let now = looks.hours.0;
    let Kept {
        houses,
        stock,
        holders,
        standing_at,
        uses,
        wants,
        households,
        made_here,
    } = &mut *kept;
    houses.clear();
    houses.extend(looks.buildings.iter().filter_map(|(building, _)| {
        let house = rareicon_world::structures::house_at(middle(building))?;
        let key = house.key();
        Some((house, middle(building), key, building.lot.town))
    }));
    let houses = &*houses;
    // Each house's stores made up and counted once a look: asked again for
    // every thing and every house that might send it, the look made every
    // house's stores up again for every other, and took a second.
    stock.resize_with(houses.len(), TileMap::default);
    for ((house, ..), held) in houses.iter().zip(stock.iter_mut()) {
        looks.beds.stock_into(house, now, held);
    }
    let holds = |stock: &[TileMap<ItemKey, u16>], at: usize, item: ItemKey| {
        stock[at].get(&item).copied().unwrap_or(0)
    };
    // Who holds what, and which house stands where, once a look: walked
    // over every house of the realm for every want and every hungry
    // household, they were most of a look once the stores were cheap. Stock
    // only falls from here, so a house that held none holds none after.
    #[cfg(test)]
    let indexed = looks.scans.is_none();
    #[cfg(not(test))]
    let indexed = true;
    let every: Vec<usize> = match indexed {
        true => Vec::new(),
        false => (0..houses.len()).collect(),
    };
    holders.values_mut().for_each(Vec::clear);
    standing_at.clear();
    if indexed {
        for (k, held) in stock.iter().enumerate() {
            for (item, count) in held {
                if *count > 0 {
                    holders.entry(*item).or_default().push(k);
                }
            }
        }
        for (k, (_, at, ..)) in houses.iter().enumerate() {
            standing_at
                .entry((at.x.to_bits(), at.y.to_bits()))
                .or_insert(k);
        }
    }
    let held_by = |item: ItemKey| match indexed {
        true => holders.get(&item).map_or(&[][..], Vec::as_slice),
        false => &every[..],
    };
    // Two houses' middles are a tile or more apart or the same, so a house
    // whose middle is `at` is nearest it, and the first such is the one the
    // walk finds.
    let town_of = |at: Vec2| match standing_at.get(&(at.x.to_bits(), at.y.to_bits())) {
        Some(k) => Some(houses[*k].3),
        None => houses
            .iter()
            .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
            .map(|(.., town)| *town),
    };
    wants.clear();
    for (k, (house, at, id, _)) in houses.iter().enumerate() {
        uses.clear();
        rareicon_world::make::each_maker(house, |maker| uses.extend(maker.recipe.uses));
        uses.sort_by_key(|key| key.0);
        uses.dedup();
        for item in uses.iter() {
            // Short of it, and with somewhere to put it: a workshop crammed
            // with what it made has no room for more to make it from.
            if holds(stock, k, *item) < USES_BELOW && looks.beds.room_in(house, *item, now) {
                wants.push((Bound::House(*id), *at, *item, LOAD));
            }
        }
    }
    // A house whose worker has no tool for its work, in hand or in store,
    // sends for one, as a player without an axe buys one.
    for (k, (house, at, id, _)) in houses.iter().enumerate() {
        let Some(deed) = crate::tools::wanted_by(house) else {
            continue;
        };
        let Some(tool) = crate::tools::tool_for(deed) else {
            continue;
        };
        let in_hand = looks.hands.iter().any(|(lives, wearing)| {
            lives.0.works_at(*id) && crate::tools::holds_tool(wearing, deed)
        });
        if holds(stock, k, tool) == 0 && !in_hand {
            wants.push((Bound::House(*id), *at, tool, 1));
        }
    }
    // A household down to less than a day's food sends for whatever is
    // made in its place to eat.
    households.retain(|_, homes| {
        let read = !homes.is_empty();
        homes.clear();
        read
    });
    for (house, at, id, town) in houses {
        let (mut eaters, held) = looks.beds.larder_of(house, now);
        let mut household = rareicon_world::figures::Household {
            eaters,
            food: u32::from(held),
            hungry_days: looks.beds.hungry_of(house, now),
            coins: looks.purses.peek(Till::House(*id)),
        };
        if household.leaves() {
            looks.beds.move_out(house, *town, now);
            let bound = looks
                .movers
                .bound_for(house, &looks.beds, &looks.places, now);
            looks.moved.write(crate::places::Moved {
                house: *id,
                back: false,
                bound,
            });
            (household.eaters, household.hungry_days, eaters) = (0, 0.0, 0);
        }
        households.entry(*town).or_default().push(household);
        let keeps = (f64::from(eaters)
            * rareicon_world::make::MEALS_A_DAY
            * rareicon_world::make::KEEPS_DAYS) as u16;
        if eaters == 0
            || held >= keeps
            || looks.hauls.0.iter().any(|haul| {
                haul.to == Bound::House(*id) && rareicon_world::make::is_food(haul.item)
            })
        {
            continue;
        }
        made_here.clear();
        made_here.extend(
            rareicon_world::make::foods()
                .iter()
                .copied()
                .filter(|food| {
                    held_by(*food).iter().any(|k| {
                        let (_, _, other, there) = &houses[*k];
                        other != id && there == town && holds(stock, *k, *food) > 0
                    })
                }),
        );
        let short = (keeps - held).clamp(1, LOAD);
        let coins = looks.purses.coins(Till::House(*id));
        if let Some((food, count)) = within_means(made_here, short, coins) {
            wants.push((Bound::House(*id), *at, food, count));
        }
    }
    looks.places.read(
        households
            .iter()
            .filter(|(_, homes)| !homes.is_empty())
            .map(|(town, homes)| (*town, homes.iter().copied())),
        now,
    );
    looks.places.keep_watch(&looks.journeys);
    // A place that draws a household brings one to an empty house a look:
    // first to one whose household works a trade, so the work comes back
    // before the mouths, and of those the one longest empty.
    for (town, figures) in &looks.places.0 {
        let Some(after) = figures.draws_after() else {
            continue;
        };
        let emptiest = houses
            .iter()
            .filter(|(.., there)| there == town)
            .filter(|(_, _, id, _)| !looks.movers.claims(*id))
            .filter_map(|(house, _, id, _)| Some((house, *id, looks.beds.left_since(*id)?)))
            .filter(|(.., left)| now.days() - left.days() >= after)
            .min_by(|a, b| {
                let idle = |id| !looks.beds.works_a_trade(id);
                idle(a.1)
                    .cmp(&idle(b.1))
                    .then(a.2.days().total_cmp(&b.2.days()))
            });
        if let Some((house, id, _)) = emptiest {
            looks.beds.move_in(house, now);
            looks.moved.write(crate::places::Moved {
                house: id,
                back: true,
                bound: None,
            });
        }
    }
    for (tile, ware, short) in looks.stalls.short() {
        let at = (tile.as_vec2() + Vec2::splat(0.5)) * rareicon_world::TILE_SIZE as f32;
        wants.push((Bound::Stall(tile), at, ware, short.min(LOAD)));
    }
    for (building, services) in &looks.buildings {
        let Some(most) = stock::larder(&services.0) else {
            continue;
        };
        let larder = looks.larders.of(building.corner, most, now);
        if larder.low(most, now) {
            for meal in stock::meals() {
                wants.push((
                    Bound::Larder(building.corner),
                    middle(building),
                    *meal,
                    LOAD,
                ));
            }
        }
    }
    // A store half drunk is brought what a trade of its place makes.
    for (building, services) in &looks.buildings {
        let Some(most) = stock::holds(&services.0) else {
            continue;
        };
        let held = looks.stocks.of(building.corner, now, most).now(most, now);
        if held < most / 2 {
            wants.push((
                Bound::Store(building.corner),
                middle(building),
                rareicon_world::items::DRINKS[0],
                (most - held).min(LOAD),
            ));
        }
    }
    for (to, at, item, count) in wants.drain(..) {
        if looks.hauls.bound(to, item) {
            continue;
        }
        // Anywhere in the same place first: a town's farms lie out past its
        // houses. A place that makes none of it buys from the nearest that
        // does, within a day's walk.
        let Some(town) = town_of(at) else {
            continue;
        };
        let nearest = |here: bool| {
            held_by(item)
                .iter()
                .map(|k| (*k, &houses[*k]))
                .filter(|(_, (_, _, id, _))| Bound::House(*id) != to)
                .filter(|(_, (_, there, _, from))| match here {
                    true => *from == town,
                    false => *from != town && there.distance(at) <= BUYS_WITHIN,
                })
                .filter(|(k, _)| holds(stock, *k, item) > 0)
                .min_by(|a, b| a.1.1.distance(at).total_cmp(&b.1.1.distance(at)))
        };
        let source = nearest(true).or_else(|| nearest(false));
        let Some((k, (house, there, id, _))) = source else {
            continue;
        };
        let walked_out = |villager: &rareicon_world::villagers::Villager| {
            looks
                .payroll
                .as_ref()
                .is_some_and(|payroll| payroll.walked_out(villager))
        };
        let porter = looks.workers.iter().find(|(_, lives, _)| {
            lives.0.works_at(*id)
                && lives.0.station.is_some()
                && lives.0.doing(now) != Doing::Sleep
                && !walked_out(&lives.0)
        });
        // A porter with no body, its place never peopled for want of a
        // player, carries by the clock all the same, one load at a time: a
        // town nobody has come to would otherwise eat its stores bare.
        let carrier = match porter {
            Some((body, lives, from)) => lives.0.station.map(|home| {
                let who = Who::Dweller(lives.0.settlement, lives.0.nth);
                (Some((body, who)), home, from.0, lives.0.speed)
            }),
            None => rareicon_world::make::porter_of(house)
                .filter(|hand| {
                    !looks.bodies.iter().any(|lives| {
                        (lives.0.settlement, lives.0.nth) == (hand.settlement, hand.nth)
                    }) && hand.doing(now) != Doing::Sleep
                        && !walked_out(hand)
                        && !looks.beds.has_left(hand)
                        && !looks.hauls.0.iter().any(|haul| haul.from == *id)
                })
                .and_then(|hand| Some((None, hand.station?, *there, hand.speed))),
        };
        let Some((body, home, from, pace)) = carrier else {
            continue;
        };
        let goods = looks.beds.take_stacks(house, item, count, now);
        let carried = counted(&goods);
        if carried == 0 {
            continue;
        }
        if let Some(left) = stock[k].get_mut(&item) {
            *left = left.saturating_sub(carried);
        }
        let travelling = Travelling::new(
            Trip {
                from,
                to: at,
                set_out: now,
                pace,
            },
            Storey::GROUND,
            Errand::Haul { home, back: false },
        );
        looks.hauls.0.push(Haul {
            to,
            item,
            goods,
            from: *id,
            arrives: travelling.arrives(),
            by: body.map(|(_, who)| who),
        });
        if let Some((body, who)) = body {
            looks.journeys.set(who, travelling.clone());
            commands.entity(body).insert(travelling);
        }
    }
}

/// A look walks every house for every question, as it did before it kept who
/// holds what: for a test to hold the index to. A resource rather than a
/// thread's, as the schedule runs a look on whichever thread it likes.
#[cfg(test)]
#[derive(Resource)]
struct ScansEveryHouse;

/// What a household with `coins` sends for, of `foods` its place has, in
/// the order it would rather: `short` of the first it can pay for, else as
/// much as it can pay for of the cheapest, else nothing.
fn within_means(foods: &[ItemKey], short: u16, coins: u64) -> Option<(ItemKey, u16)> {
    let cost = |food: ItemKey| u64::from(rareicon_world::items::offer(food).max(1));
    if let Some(food) = foods
        .iter()
        .find(|food| cost(**food) * u64::from(short) <= coins)
    {
        return Some((*food, short));
    }
    let cheapest = foods.iter().min_by_key(|food| cost(**food))?;
    let afford = u16::try_from(coins / cost(*cheapest))
        .unwrap_or(u16::MAX)
        .min(short);
    (afford > 0).then_some((*cheapest, afford))
}

/// Every haul whose time has come put where it was going; what is not
/// wanted there goes back to the house it came from.
#[allow(clippy::too_many_arguments)]
fn land(
    hours: Res<Hours>,
    mut hauls: ResMut<Hauls>,
    mut beds: ResMut<Beds>,
    mut stalls: ResMut<Stalls>,
    mut larders: ResMut<Larders>,
    mut stocks: ResMut<crate::upkeep::Stocks>,
    mut purses: ResMut<Purses>,
    buildings: Query<(&Building, &Services)>,
) {
    let now = hours.0;
    let (due, under_way): (Vec<Haul>, Vec<Haul>) = hauls
        .0
        .drain(..)
        .partition(|haul| haul.arrives.elapsed <= now.elapsed);
    hauls.0 = under_way;
    let house = |key: HouseKey| {
        rareicon_world::structures::houses()
            .find(|house| house.key() == key)
            .or_else(|| {
                buildings
                    .iter()
                    .filter(|(building, _)| building.house == key.id)
                    .filter_map(|(building, _)| {
                        rareicon_world::structures::house_at(middle(building))
                    })
                    .find(|house| house.key() == key)
            })
    };
    for haul in due {
        // Paid for at what a stall would give, by whoever it was brought to,
        // who takes no more than it can pay for: the rest goes back.
        let buyer = match haul.to {
            Bound::House(id) => Till::House(id),
            Bound::Stall(tile) => Till::Shop(tile),
            Bound::Larder(corner) | Bound::Store(corner) => Till::Shop(corner),
        };
        let each = u64::from(rareicon_world::items::offer(haul.item));
        let afford = purses.coins(buyer).checked_div(each).unwrap_or(u64::MAX);
        // What turned on the way is thrown out by the porter, and nobody
        // pays for it.
        let goods: Vec<Stack> = haul
            .goods
            .iter()
            .filter_map(|stack| stack.spoiled(Where::Open, now))
            .filter(|stack| stack.item.is(haul.item))
            .map(|mut stack| {
                stack.settle(Where::Open, now);
                stack
            })
            .collect();
        let bought = counted(&goods).min(afford.min(u64::from(u16::MAX)) as u16);
        let (offered, mut back) = split(goods, bought);
        let taken = match haul.to {
            Bound::House(id) => match house(id) {
                Some(into) => {
                    let mut taken = 0;
                    for stack in offered {
                        let over = beds.put_stack(&into, stack);
                        taken += stack.count - over;
                        if over > 0 {
                            back.push(Stack {
                                count: over,
                                ..stack
                            });
                        }
                    }
                    taken
                }
                None => {
                    back.extend(offered);
                    0
                }
            },
            Bound::Stall(tile) => {
                let taken = stalls.deliver(tile, haul.item, &offered);
                back.extend(split(offered, taken).1);
                taken
            }
            Bound::Larder(corner) => {
                let most = buildings
                    .iter()
                    .find(|(building, _)| building.corner == corner)
                    .and_then(|(_, services)| stock::larder(&services.0))
                    .unwrap_or(LARDER_HOLDS);
                let taken = larders
                    .of(corner, most, now)
                    .deliver_stacks(&offered, most, now);
                back.extend(split(offered, taken).1);
                taken
            }
            Bound::Store(corner) => {
                let most = buildings
                    .iter()
                    .find(|(building, _)| building.corner == corner)
                    .and_then(|(_, services)| stock::holds(&services.0))
                    .unwrap_or(stock::STORE_HOLDS);
                let taken = stocks
                    .of(corner, now, most)
                    .deliver(counted(&offered), most, now);
                back.extend(split(offered, taken).1);
                taken
            }
        };
        purses.pay(buyer, Till::House(haul.from), each * u64::from(taken));
        if let Some(home) = house(haul.from) {
            for stack in back {
                beds.put_stack(&home, stack);
            }
        }
    }
}

/// How many `goods` hold between them.
fn counted(goods: &[Stack]) -> u16 {
    goods
        .iter()
        .map(|stack| stack.count)
        .fold(0, u16::saturating_add)
}

/// The first `count` of `goods`, and the rest, a square cut where the line
/// falls in it, each part keeping its age.
fn split(goods: Vec<Stack>, count: u16) -> (Vec<Stack>, Vec<Stack>) {
    let (mut first, mut rest) = (Vec::new(), Vec::new());
    let mut left = count;
    for stack in goods {
        let part = stack.count.min(left);
        left -= part;
        if part > 0 {
            first.push(Stack {
                count: part,
                ..stack
            });
        }
        if part < stack.count {
            rest.push(Stack {
                count: stack.count - part,
                ..stack
            });
        }
    }
    (first, rest)
}

fn middle(building: &Building) -> Vec2 {
    let tile = rareicon_world::TILE_SIZE as f32;
    (building.corner.as_vec2() + building.size.as_vec2() / 2.0) * tile
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::Velocity;
    use rareicon_world::estate::Style;
    use rareicon_world::items::Item;
    use rareicon_world::items::item::GRAIN;
    use rareicon_world::settlement::standing;
    use rareicon_world::structures::Side;
    use rareicon_world::villagers::villagers;
    use rareicon_world::wear::Stamp;

    use crate::route::Headway;

    /// A household sends for the food it would rather while it can pay for
    /// all it is short, else as much of the cheapest as it can pay for, and
    /// broke, for nothing.
    #[test]
    fn a_household_sends_for_what_it_can_pay_for() {
        let bread = rareicon_world::items::item::BREAD;
        let greens = rareicon_world::items::item::GREENS;
        let cost = |food| u64::from(rareicon_world::items::offer(food).max(1));
        let (dear, cheap) = match cost(bread) >= cost(greens) {
            true => (bread, greens),
            false => (greens, bread),
        };
        let foods = [dear, cheap];
        assert_eq!(within_means(&foods, 4, cost(dear) * 4), Some((dear, 4)));
        let spare = cost(cheap) * 2;
        if cost(dear) * 4 > spare {
            assert_eq!(within_means(&foods, 4, spare), Some((cheap, 2)));
        }
        assert_eq!(within_means(&foods, 4, 0), None);
        assert_eq!(within_means(&[], 4, 1_000), None);
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.05));
        app.world_mut().run_schedule(FixedUpdate);
    }

    fn building_of(house: u16) -> (Building, Services) {
        let at = standing()
            .find(|standing| standing.house == house)
            .expect("a standing house");
        (
            Building {
                id: at.building.id,
                house,
                lot: at.at,
                corner: at.lot.corner,
                size: at.plan.size(),
                storeys: 1,
                facing: Side::South,
                style: Style::ROW,
            },
            Services(at.building.services.clone()),
        )
    }

    /// A smithy whose village makes no ore is sent it from the nearest
    /// town that has some, by a worker of the house that holds it.
    #[test]
    fn a_village_with_no_mine_is_sent_ore_from_the_next_town() {
        let ore = rareicon_world::items::item::IRON_ORE;
        let worker = |slug: &str, smith: bool| {
            villagers()
                .iter()
                .find(|villager| {
                    villager.settlement == rareicon_world::settlement::RowId::of(slug)
                        && villager.station.is_some()
                        && villager.works_in.is_some()
                        && rareicon_world::make::workshop(
                            &rareicon_world::homes::house(villager.works_in.unwrap()).unwrap(),
                        )
                        .is_some_and(|(_, recipe)| recipe.uses.contains(&ore))
                            == smith
                })
                .cloned()
                .expect("a worker")
        };
        let (smith, porter) = (
            worker("long-field-village", true),
            worker("rareford", false),
        );
        let smithy = rareicon_world::homes::house(smith.works_in.unwrap()).unwrap();
        let store = rareicon_world::homes::house(porter.works_in.unwrap()).unwrap();
        let morning = WorldTime::from_days(4.0 + 9.0 / 24.0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(morning))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .add_plugins((
                crate::trips::TripPlugin,
                HaulPlugin,
                crate::navigate::NavPlugin,
            ));
        app.world_mut().spawn(building_of(smithy.id));
        app.world_mut().spawn(building_of(store.id));
        let station = porter.station.unwrap();
        app.world_mut().spawn((
            Lives(porter.clone()),
            Position(station.at),
            Velocity(Vec2::ZERO),
            Storey::GROUND,
            Headway::default(),
        ));
        {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.take_from(&smithy, ore, u16::MAX, morning);
            assert!(
                beds.put_in_house(&store, ore, LOAD, morning) < LOAD,
                "nowhere to keep ore"
            );
        }
        for _ in 0..=LOOKS_EVERY {
            tick(&mut app);
        }
        let haul = app
            .world()
            .resource::<Hauls>()
            .0
            .iter()
            .find(|haul| haul.item == ore)
            .cloned()
            .expect("no ore sent for");
        assert_eq!(haul.to, Bound::House(smithy.key()));
        assert_eq!(haul.from, store.key());
    }

    /// A mine head whose miner has no pick sends for one, and the smith
    /// who forged it carries it over.
    #[test]
    fn a_mine_head_with_no_pick_is_sent_one_by_the_smith() {
        let pick = rareicon_world::items::item::PICKAXE;
        let town = rareicon_world::settlement::RowId::of("rareford");
        let in_town = |villager: &&rareicon_world::villagers::Villager| {
            villager.settlement == town && villager.station.is_some() && villager.works_in.is_some()
        };
        let house_of = |villager: &rareicon_world::villagers::Villager| {
            rareicon_world::homes::house(villager.works_in.unwrap()).unwrap()
        };
        let miner = villagers()
            .iter()
            .filter(in_town)
            .find(|villager| {
                rareicon_world::make::gatherer_of(&house_of(villager))
                    == Some(rareicon_world::villagers::Gathers::Mines)
            })
            .cloned()
            .expect("a miner in Rareford");
        let smith = villagers()
            .iter()
            .filter(in_town)
            .find(|villager| {
                rareicon_world::make::workshop(&house_of(villager))
                    .is_some_and(|(_, recipe)| recipe.makes.contains(&pick))
            })
            .cloned()
            .expect("a smith in Rareford");
        let (mine, smithy) = (house_of(&miner), house_of(&smith));
        let morning = WorldTime::from_days(4.0 + 9.0 / 24.0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(morning))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .add_plugins((
                crate::trips::TripPlugin,
                HaulPlugin,
                crate::navigate::NavPlugin,
            ));
        app.world_mut().spawn(building_of(mine.id));
        app.world_mut().spawn(building_of(smithy.id));
        app.world_mut().spawn((
            Lives(smith.clone()),
            Position(smith.station.unwrap().at),
            Velocity(Vec2::ZERO),
            Storey::GROUND,
            Headway::default(),
        ));
        let worn = Stamp {
            milli: 123_000,
            since: 600,
        };
        {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.take_from(&mine, pick, u16::MAX, morning);
            beds.take_from(&smithy, pick, u16::MAX, morning);
            beds.put_back(&smithy, Item::worn(pick, worn));
        }
        for _ in 0..=LOOKS_EVERY {
            tick(&mut app);
        }
        let haul = app
            .world()
            .resource::<Hauls>()
            .0
            .iter()
            .find(|haul| haul.item == pick)
            .cloned()
            .expect("no pick sent for");
        assert_eq!(haul.to, Bound::House(mine.key()));
        assert_eq!(haul.from, smithy.key());
        assert_eq!(counted(&haul.goods), 1);
        assert!(
            matches!(
                haul.goods[..],
                [Stack { item: Item::Garb(garb), .. }] if garb.worn.milli >= worn.milli
            ),
            "the pick set out new"
        );
    }

    /// Meat carried a quarter of a day loose lands a quarter of a day
    /// staler than it set out.
    #[test]
    fn a_stack_keeps_its_age_across_a_haul() {
        use bevy::ecs::system::RunSystemOnce;
        let meat = rareicon_world::items::item::MEAT;
        let houses: Vec<House> = rareicon_world::structures::houses()
            .filter(|house| !rareicon_world::make::stores_of(house).is_empty())
            .take(2)
            .collect();
        let (from, to) = (&houses[0], &houses[1]);
        let set_out = WorldTime::from_days(3.0);
        let lands = WorldTime::from_days(3.25);
        let mut app = App::new();
        app.init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .init_resource::<crate::upkeep::Stocks>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .insert_resource(Hours(lands));
        app.world_mut()
            .resource_mut::<Purses>()
            .pay_in(Till::House(to.key()), 1_000);
        {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.take_stacks(from, meat, u16::MAX, set_out);
            beds.take_stacks(to, meat, u16::MAX, set_out);
        }
        app.insert_resource(Hauls(vec![Haul {
            to: Bound::House(to.key()),
            item: meat,
            goods: vec![Stack::fresh(Item::Thing(meat), 2, set_out)],
            from: from.key(),
            arrives: lands,
            by: None,
        }]));
        app.world_mut().run_system_once(land).unwrap();
        let landed = app
            .world_mut()
            .resource_mut::<Beds>()
            .take_stacks(to, meat, u16::MAX, lands);
        assert_eq!(counted(&landed), 2, "the meat went elsewhere");
        let left = landed[0].left(Where::Open, lands).unwrap();
        assert!((left - 0.75).abs() < 1e-3, "landed {left} fresh");
    }

    /// A bakery with no grain sends for it; the farmer near it carries it
    /// over, it lands by the clock, and the farmer walks home.
    #[test]
    fn a_farmer_carries_grain_to_a_bakery_and_goes_home() {
        farm_to_bakery(true);
    }

    /// A town no player has come to, its people never raised, still has
    /// its goods carried by the clock.
    #[test]
    fn a_farmer_with_no_body_carries_grain_all_the_same() {
        farm_to_bakery(false);
    }

    fn farm_to_bakery(raised: bool) {
        let shops: Vec<(House, rareicon_world::make::Recipe)> =
            rareicon_world::structures::houses()
                .filter_map(|house| Some((house, rareicon_world::make::workshop(&house)?.1)))
                .collect();
        let town = |house: &House| {
            standing()
                .find(|standing| standing.house == house.id)
                .map(|standing| standing.settlement.id)
        };
        let near = |a: &House, b: &House| town(a).is_some() && town(a) == town(b);
        let (bakery, farm) = shops
            .iter()
            .filter(|(_, recipe)| recipe.uses.contains(&GRAIN))
            .find_map(|(bakery, _)| {
                rareicon_world::structures::houses()
                    .find(|farm| {
                        !rareicon_world::farming::fields_of(farm).is_empty() && near(bakery, farm)
                    })
                    .map(|farm| (*bakery, farm))
            })
            .expect("a farm within reach of a bakery");
        let farmer = villagers()
            .iter()
            .find(|villager| villager.works_in == Some(farm.id))
            .expect("the farm's farmer")
            .clone();
        let station = farmer.station.expect("at the plough");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.25)))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .add_plugins((
                crate::trips::TripPlugin,
                HaulPlugin,
                crate::navigate::NavPlugin,
            ));
        app.world_mut().spawn(building_of(bakery.id));
        app.world_mut().spawn(building_of(farm.id));
        let body = raised.then(|| {
            app.world_mut()
                .spawn((
                    Lives(farmer),
                    Position(station.at),
                    Velocity(Vec2::ZERO),
                    Storey::GROUND,
                    Headway::default(),
                ))
                .id()
        });

        // A day of the farm's growing, from when its stores were first seen.
        let start = WorldTime::from_days(3.0 + 6.0 / 24.0);
        let mut beds = app.world_mut().resource_mut::<Beds>();
        // Its grain used up: what a bakery is found with comes first.
        beds.take_from(&bakery, GRAIN, u16::MAX, start);
        let had = beds.held_in(&bakery, GRAIN, start);
        // The farm's grain is its harvest's, brought in already.
        beds.put_in_house(&farm, GRAIN, LOAD, start);
        let morning = WorldTime::from_days(4.0 + 9.0 / 24.0);
        app.insert_resource(Hours(morning));
        for _ in 0..=LOOKS_EVERY {
            tick(&mut app);
        }
        let haul = app
            .world()
            .resource::<Hauls>()
            .0
            .first()
            .cloned()
            .expect("a haul sent");
        assert_eq!((haul.to, haul.item), (Bound::House(bakery.key()), GRAIN));
        if let Some(body) = body {
            let out = app
                .world()
                .get::<Travelling>(body)
                .expect("the farmer set out")
                .clone();
            assert!(matches!(out.errand, Errand::Haul { back: false, .. }));
        }

        app.insert_resource(Hours(WorldTime {
            elapsed: haul.arrives.elapsed + 1.0,
        }));
        tick(&mut app);
        assert!(app.world().resource::<Hauls>().0.is_empty(), "never landed");
        let now = app.world().resource::<Hours>().0;
        let mut beds = app.world_mut().resource_mut::<Beds>();
        assert!(
            beds.held_in(&bakery, GRAIN, now) > had,
            "no grain at the bakery"
        );
        let paid = app
            .world_mut()
            .resource_mut::<Purses>()
            .coins(Till::House(farm.key()));
        assert!(paid > crate::purse::HOUSE_FLOAT, "the farm was never paid");
        if let Some(body) = body {
            let back = app
                .world()
                .get::<Travelling>(body)
                .expect("walking home")
                .clone();
            assert!(matches!(back.errand, Errand::Haul { back: true, .. }));
        }
    }

    /// A town's households eat through their food, and its makers send
    /// them more of what they make, paid for out of their purse.
    #[test]
    fn a_hungry_household_is_brought_food_from_the_farm() {
        let farm = rareicon_world::structures::houses()
            .find(|house| !rareicon_world::farming::fields_of(house).is_empty())
            .expect("a farm");
        let town = standing()
            .find(|standing| standing.house == farm.id)
            .map(|standing| standing.settlement.id);
        let farmer = villagers()
            .iter()
            .find(|villager| villager.works_in == Some(farm.id))
            .expect("the farmer")
            .clone();
        let station = farmer.station.expect("at the plough");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.25)))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .add_plugins((
                crate::trips::TripPlugin,
                HaulPlugin,
                crate::navigate::NavPlugin,
            ));
        for standing in standing().filter(|standing| Some(standing.settlement.id) == town) {
            app.world_mut().spawn(building_of(standing.house));
        }
        let homes: Vec<u16> = standing()
            .filter(|standing| Some(standing.settlement.id) == town)
            .map(|standing| standing.house)
            .collect();
        for worker in villagers().iter().filter(|villager| {
            villager
                .works_in
                .is_some_and(|house| homes.contains(&house))
        }) {
            let at = worker.station.map_or(station.at, |spot| spot.at);
            app.world_mut().spawn((
                Lives(worker.clone()),
                Position(at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ));
        }
        {
            let start = WorldTime::from_days(3.25);
            let mut beds = app.world_mut().resource_mut::<Beds>();
            for standing in standing().filter(|standing| Some(standing.settlement.id) == town) {
                if let Some(house) =
                    rareicon_world::structures::houses().find(|house| house.id == standing.house)
                {
                    beds.larder_of(&house, start);
                    // Its trades' grain in already, so the farmer is free to
                    // carry food rather than grain.
                    if rareicon_world::make::workshop(&house)
                        .is_some_and(|(_, recipe)| recipe.uses.contains(&GRAIN))
                    {
                        beds.put_in_house(&house, GRAIN, LOAD, start);
                    }
                }
            }
        }
        app.insert_resource(Hours(WorldTime::from_days(6.0 + 9.0 / 24.0)));
        for _ in 0..=LOOKS_EVERY {
            tick(&mut app);
        }
        let fed = app.world().resource::<Hauls>().0.iter().any(|haul| {
            matches!(haul.to, Bound::House(id) if id != haul.from)
                && rareicon_world::make::is_food(haul.item)
        });
        assert!(fed, "no household was brought food");
        let figures = *app
            .world()
            .resource::<crate::places::Places>()
            .of(Town::Row(town.expect("the farm's town")))
            .expect("the town was looked over and has no figures");
        assert!(figures.people > 0, "nobody lives in the town");
        assert!(
            figures.going_hungry() && figures.hungriest_days > 0.0,
            "three days on a day's food and nobody went without: {figures:?}"
        );
    }

    #[test]
    fn a_household_long_without_leaves_and_a_fed_place_takes_another_in() {
        let farm = rareicon_world::structures::houses()
            .find(|house| !rareicon_world::farming::fields_of(house).is_empty())
            .expect("a farm");
        let town = standing()
            .find(|standing| standing.house == farm.id)
            .map(|standing| standing.settlement.id)
            .expect("the farm's town");
        let houses: Vec<House> = standing()
            .filter(|standing| standing.settlement.id == town)
            .filter_map(|standing| {
                rareicon_world::structures::houses().find(|house| house.id == standing.house)
            })
            .collect();
        let target = houses
            .iter()
            .find(|house| rareicon_world::make::eaters(house) > 0)
            .copied()
            .expect("a household in the town");
        let food = rareicon_world::make::foods()[0];

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.25)))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .add_plugins((crate::trips::TripPlugin, HaulPlugin));
        for house in &houses {
            app.world_mut().spawn(building_of(house.id));
        }
        let looked = |app: &mut App, days: f64, starve: bool| {
            let now = WorldTime::from_days(days);
            {
                let mut beds = app.world_mut().resource_mut::<Beds>();
                for house in &houses {
                    beds.larder_of(house, now);
                    if house.id != target.id {
                        beds.put_in_house(house, food, 40, now);
                    } else if starve {
                        for store in rareicon_world::make::stores_of(house) {
                            beds.empty(store);
                        }
                    }
                }
            }
            app.insert_resource(Hours(now));
            for _ in 0..=LOOKS_EVERY {
                tick(app);
            }
        };
        let mut day = 3.25;
        while day < 3.25 + rareicon_world::figures::leaves_after_days() + 1.0 {
            looked(&mut app, day, true);
            day += 0.25;
        }
        let left = app.world().resource::<Beds>().left_since(target.key());
        assert!(left.is_some(), "a household days without food stayed");
        for house in houses.iter().filter(|house| house.id != target.id) {
            assert!(
                app.world()
                    .resource::<Beds>()
                    .left_since(house.key())
                    .is_none(),
                "a fed household in {} left",
                house.id
            );
        }
        let gone = app
            .world_mut()
            .resource_mut::<bevy::ecs::message::Messages<crate::places::Moved>>()
            .drain()
            .any(|moved| moved.house == target.key() && !moved.back);
        assert!(gone, "its bodies were never told to go");

        let until = day + rareicon_world::figures::stands_empty_days() + 0.5;
        while day < until
            && app
                .world()
                .resource::<Beds>()
                .left_since(target.key())
                .is_some()
        {
            looked(&mut app, day, false);
            day += 0.25;
        }
        let figures = *app
            .world()
            .resource::<crate::places::Places>()
            .of(Town::Row(town))
            .expect("the town has figures");
        assert!(
            app.world()
                .resource::<Beds>()
                .left_since(target.key())
                .is_none(),
            "a fed place never took a household in: {figures:?}"
        );
        let back = app
            .world_mut()
            .resource_mut::<bevy::ecs::message::Messages<crate::places::Moved>>()
            .drain()
            .any(|moved| moved.house == target.key() && moved.back);
        assert!(back, "its new household was never put up");
    }

    /// What a look decided: every haul under way after it, and every
    /// household it moved.
    type Looked = (
        Vec<(Bound, ItemKey, HouseKey, u16, f64, Option<Who>)>,
        Vec<crate::places::Moved>,
    );

    /// Every town's houses and half their workers raised, looked over from
    /// the first look on through days of hauls landing, households going
    /// hungry and leaving: what each look decided.
    fn every_town_looked_over(scanning: bool) -> Vec<Looked> {
        let mut app = App::new();
        if scanning {
            app.insert_resource(ScansEveryHouse);
        }
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.25)))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .init_resource::<Purses>()
            .init_resource::<crate::places::Places>()
            .add_plugins((
                crate::trips::TripPlugin,
                HaulPlugin,
                crate::navigate::NavPlugin,
            ));
        let mut homes = Vec::new();
        for standing in standing() {
            app.world_mut().spawn(building_of(standing.house));
            homes.push(standing.house);
        }
        // Half raised, so porters with bodies and porters by the clock both
        // carry.
        let everybody = villagers();
        let workers = everybody.iter().filter(|villager| {
            villager
                .works_in
                .is_some_and(|house| homes.contains(&house))
        });
        for worker in workers.step_by(2) {
            let Some(spot) = worker.station else { continue };
            app.world_mut().spawn((
                Lives(worker.clone()),
                Position(spot.at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ));
        }
        let mut looked = Vec::new();
        for nth in 0..10 {
            app.insert_resource(Hours(WorldTime::from_days(3.25 + f64::from(nth) * 0.3)));
            for _ in 0..LOOKS_EVERY {
                tick(&mut app);
            }
            let hauls = app.world().resource::<Hauls>().0.iter().map(|haul| {
                let carried = counted(&haul.goods);
                (
                    haul.to,
                    haul.item,
                    haul.from,
                    carried,
                    haul.arrives.elapsed,
                    haul.by,
                )
            });
            let hauls = hauls.collect();
            let moved = app
                .world_mut()
                .resource_mut::<bevy::ecs::message::Messages<crate::places::Moved>>()
                .drain()
                .collect();
            looked.push((hauls, moved));
        }
        looked
    }

    /// A look that knows who holds what and where each house stands sends
    /// what one walking every house for every question sent: from the first
    /// look, its stores fresh, through looks with hauls under way and
    /// landing and households leaving.
    #[test]
    fn a_look_sends_as_one_walking_every_house() {
        let indexed = every_town_looked_over(false);
        let scanned = every_town_looked_over(true);
        let (first, steady) = (&indexed[0].0, indexed.iter().skip(1));
        assert!(!first.is_empty(), "the first look sent nothing");
        assert!(
            steady
                .clone()
                .any(|(hauls, _)| hauls.iter().any(|haul| haul.5.is_some()))
                && steady
                    .clone()
                    .any(|(hauls, _)| hauls.iter().any(|haul| haul.5.is_none())),
            "porters raised and by the clock did not both carry"
        );
        for (nth, (indexed, scanned)) in indexed.iter().zip(&scanned).enumerate() {
            assert_eq!(indexed, scanned, "look {nth}");
        }
    }

    #[test]
    fn a_town_everybody_left_is_settled_again_from_outside() {
        let town = standing().next().expect("a town").settlement.id;
        let houses: Vec<House> = standing()
            .filter(|standing| standing.settlement.id == town)
            .filter_map(|standing| {
                rareicon_world::structures::houses().find(|house| house.id == standing.house)
            })
            .filter(|house| rareicon_world::make::eaters(house) > 0)
            .collect();
        assert!(!houses.is_empty(), "nobody lives in the first town");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.25)))
            .init_resource::<Beds>()
            .init_resource::<Stalls>()
            .init_resource::<Larders>()
            .add_plugins((crate::trips::TripPlugin, HaulPlugin));
        for standing in standing().filter(|standing| standing.settlement.id == town) {
            app.world_mut().spawn(building_of(standing.house));
        }
        let emptied = 3.25;
        {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            for house in &houses {
                beds.move_out(house, Town::Row(town), WorldTime::from_days(emptied));
            }
        }
        let working: Vec<HouseKey> = houses
            .iter()
            .map(House::key)
            .filter(|key| app.world().resource::<Beds>().works_a_trade(*key))
            .collect();
        let gone = |app: &App| {
            houses
                .iter()
                .filter(|house| {
                    app.world()
                        .resource::<Beds>()
                        .left_since(house.key())
                        .is_some()
                })
                .count()
        };
        let mut day = emptied;
        while gone(&app) == houses.len() && day < emptied + 10.0 {
            app.insert_resource(Hours(WorldTime::from_days(day)));
            for _ in 0..=LOOKS_EVERY {
                tick(&mut app);
            }
            day += 0.25;
        }
        assert_eq!(
            gone(&app),
            houses.len() - 1,
            "an emptied town was never settled again"
        );
        assert!(
            day - emptied > rareicon_world::figures::resettled_after_days(),
            "settled again after only {} days",
            day - emptied
        );
        let settled = houses
            .iter()
            .find(|house| {
                app.world()
                    .resource::<Beds>()
                    .left_since(house.key())
                    .is_none()
            })
            .expect("the settled house");
        assert!(
            !working.is_empty() && working.len() < houses.len(),
            "the town has no choice of trades to settle first"
        );
        assert!(
            working.contains(&settled.key()),
            "a household with no trade came first"
        );
    }
}
