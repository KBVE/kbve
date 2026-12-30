//! What a trade makes, and from what, in the stores of the house it works
//! in: worked out from the clock when somebody looks in one of them, as a
//! store's drinks are, so a workshop nobody is near costs nothing.
//!
//! A trade's `docs/npcdb` row says it: each `makes-<item>` tag a thing it
//! makes, `makes-<n>` how many in a full day's work. What goes into each is
//! the ProfessionDB recipe its station makes it by, as a player's would be,
//! or else one of each of its `uses-<item>` tags. What it makes is put in the
//! house's stores and what it uses taken from them; a trade with nothing to
//! use, or nowhere to put what it makes, stands idle, and the hours it stood
//! idle are lost rather than owed.

use crate::clock::WorldTime;
use crate::items::{Item, ItemKey, Pack, Stack};
use crate::villagers::Doing;

/// What one trade makes: its row's `makes-` and `uses-` tags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    /// What it makes, in turn.
    pub makes: &'static [ItemKey],
    /// How many things it makes in a full day's work.
    pub per_day: f64,
    /// What goes into each of `makes`, and how many of each.
    pub inputs: &'static [Vec<(ItemKey, u16)>],
    /// Everything any of them uses: what the house is sent.
    pub uses: &'static [ItemKey],
}

/// Hours of a day spent at work by the routine `day`, each stop's doing
/// lasting until the next stop's hour, the last until the first next day.
pub fn hours_at_work(day: &[(f32, Doing)]) -> f32 {
    worked_by(day, 24.0)
}

/// Hours at work by the routine `day` from midnight to `hour`.
fn worked_by(day: &[(f32, Doing)], hour: f32) -> f32 {
    let Some(&(_, overnight)) = day.last() else {
        return 0.0;
    };
    let mut worked = 0.0_f32;
    let mut from = 0.0_f32;
    let mut doing = overnight;
    for &(starts, next) in day {
        let starts = starts.clamp(0.0, 24.0);
        if doing == Doing::Work {
            worked += starts.min(hour) - from.min(hour);
        }
        from = starts;
        doing = next;
    }
    if doing == Doing::Work {
        worked += hour - from.min(hour);
    }
    worked
}

/// Full days' work the routine `day` puts in between `from` and `to`, on
/// the days the `nth` of its row works by `rota`.
pub fn days_worked(
    day: &[(f32, Doing)],
    (rota, nth): (crate::villagers::Rota, u16),
    from: WorldTime,
    to: WorldTime,
) -> f64 {
    let a_day = f64::from(hours_at_work(day));
    if a_day <= 0.0 || to.days() <= from.days() {
        return 0.0;
    }
    let by = |at: WorldTime| {
        let whole = at.days().floor();
        let today = match rota.works(nth, whole as i64) {
            true => f64::from(worked_by(day, (at.days() - whole) as f32 * 24.0)),
            false => 0.0,
        };
        rota.days_on_before(nth, whole as i64) as f64 * a_day + today
    };
    (by(to) - by(from)) / a_day
}

/// One who makes something in a house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Maker {
    /// Their day.
    pub day: &'static [(f32, Doing)],
    /// Which days they work, and their number, which their turn of it is
    /// set by.
    pub rota: (crate::villagers::Rota, u16),
    /// What they make.
    pub recipe: Recipe,
    /// The house they live in, keyed as
    /// [`crate::villagers::Villager::lives_at`] reads it.
    pub home: crate::structures::HouseKey,
}

/// Everybody whose trade makes something in `house`, each at their own
/// work: a baked house's from the world's villagers, a generated one's from
/// its place's residents.
pub fn makers(house: &crate::structures::House) -> Vec<Maker> {
    let mut makers = Vec::new();
    each_maker(house, |maker| makers.push(maker));
    makers
}

/// [`makers`] each handed to `visit`, without a list made of them.
pub fn each_maker(house: &crate::structures::House, mut visit: impl FnMut(Maker)) {
    each_worker_of(
        house,
        |villager| crate::villagers::recipe(villager.npc).is_some(),
        |worker| {
            let Some(recipe) = crate::villagers::recipe(worker.npc) else {
                return;
            };
            visit(Maker {
                day: worker.routine(),
                rota: (worker.rota(), worker.nth),
                recipe,
                home: crate::structures::HouseKey {
                    id: worker.lives_in,
                    region: (worker.lives_in >= crate::generated::FIRST_HOUSE).then(|| {
                        crate::settle::region_of(crate::chunk::world_to_tile(worker.home.at))
                    }),
                },
            });
        },
    );
}

/// The routine of the first of `house`'s [`makers`], and what it makes.
pub fn workshop(house: &crate::structures::House) -> Option<(&'static [(f32, Doing)], Recipe)> {
    let mut first = None;
    each_maker(house, |maker| {
        first.get_or_insert((maker.day, maker.recipe));
    });
    first
}

/// The house the first of `house`'s [`makers`] lives in.
pub fn worker_home(house: &crate::structures::House) -> Option<crate::structures::HouseKey> {
    let mut first = None;
    each_maker(house, |maker| {
        first.get_or_insert(maker.home);
    });
    first
}

/// The worker of `house` who carries its goods: one with a station there.
pub fn porter_of(house: &crate::structures::House) -> Option<crate::villagers::Villager> {
    worker_of(house, |villager| villager.station.is_some())
}

/// What the worker of `house` who goes out to take from the land takes.
pub fn gatherer_of(house: &crate::structures::House) -> Option<crate::villagers::Gathers> {
    let worker = worker_of(house, |villager| {
        crate::villagers::gathers(villager.npc).is_some()
    })?;
    crate::villagers::gathers(worker.npc)
}

/// The first worker of `house` that `keep` picks.
fn worker_of(
    house: &crate::structures::House,
    keep: impl Fn(&crate::villagers::Villager) -> bool,
) -> Option<crate::villagers::Villager> {
    let mut first = None;
    each_worker_of(house, keep, |worker| {
        first.get_or_insert_with(|| worker.clone());
    });
    first
}

/// Every worker of `house` that `keep` picks handed to `visit`: a baked
/// house's from the world's villagers, a generated one's from its place's
/// residents.
fn each_worker_of(
    house: &crate::structures::House,
    keep: impl Fn(&crate::villagers::Villager) -> bool,
    mut visit: impl FnMut(&crate::villagers::Villager),
) {
    let works_here = |villager: &crate::villagers::Villager| {
        villager.works_in == Some(house.id) && keep(villager)
    };
    if house.id < crate::generated::FIRST_HOUSE {
        crate::villagers::villagers()
            .iter()
            .filter(|v| works_here(v))
            .for_each(visit);
        return;
    }
    let tile = (house.origin() / crate::TILE_SIZE as f32)
        .floor()
        .as_ivec2();
    crate::generated::find(tile, |place| {
        let mut any = false;
        for worker in crate::villagers::residents_of(place)
            .iter()
            .filter(|v| works_here(v))
        {
            visit(worker);
            any = true;
        }
        any.then_some(())
    });
}

/// Every store laid in `house`, storey by storey.
pub fn stores_of(house: &crate::structures::House) -> Vec<crate::vessel::Vessel> {
    let tile = crate::TILE_SIZE as f32;
    house
        .pieces()
        .into_iter()
        .filter(|(placed, _)| crate::vessel::squares(placed.piece).is_some())
        .map(|(placed, layer)| {
            crate::vessel::Vessel::at(
                house.origin() + placed.at * tile,
                crate::structures::Storey(layer.storey),
            )
        })
        .collect()
}

/// A workshop's making as of a moment: the part of a thing owed, and which
/// of what it makes comes next.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Made {
    at: WorldTime,
    owed: f64,
    next: usize,
}

impl Made {
    /// When it was last settled.
    pub fn at(&self) -> WorldTime {
        self.at
    }

    /// Nothing owed, from `now`.
    pub fn since(now: WorldTime) -> Made {
        Made {
            at: now,
            owed: 0.0,
            next: 0,
        }
    }

    /// Brought up to `now`: `worked` full days' work of `recipe` made since
    /// it was last settled, taken from and put in `stores`, each thing in a
    /// store `keeps` says is kept with it before any other with room. How
    /// many things were made.
    pub fn settle(
        &mut self,
        recipe: &Recipe,
        worked: f64,
        now: WorldTime,
        stores: &mut [&mut Pack<Stack>],
        keeps: impl Fn(usize, ItemKey) -> bool,
    ) -> u16 {
        if now.days() <= self.at.days() {
            return 0;
        }
        self.at = now;
        if recipe.makes.is_empty() {
            return 0;
        }
        self.owed += worked.max(0.0) * recipe.per_day;
        let mut made = 0;
        while self.owed >= 1.0 {
            let thing_of = |turn: usize| Stack::new(Item::of(recipe.makes[turn]), 1);
            let inputs_of = |turn: usize| recipe.inputs.get(turn).map_or(&[][..], Vec::as_slice);
            let has = |key: ItemKey, count: u16| {
                stores
                    .iter()
                    .map(|store| store.count(|held| held.item.is(key)))
                    .sum::<u16>()
                    >= count
            };
            // Short of what one thing takes, a trade makes the next it can,
            // so a tanner with too little leather to stitch tans more.
            let Some(turn) = (0..recipe.makes.len())
                .map(|ahead| (self.next + ahead) % recipe.makes.len())
                .find(|turn| {
                    inputs_of(*turn)
                        .iter()
                        .all(|(key, count)| has(*key, *count))
                        && stores.iter().any(|store| store.fits(&thing_of(*turn)))
                })
            else {
                // Idle, with nothing to work or nowhere to put it: the
                // hours go by unworked rather than piling up.
                self.owed = self.owed.fract();
                break;
            };
            let (thing, inputs) = (thing_of(turn), inputs_of(turn));
            for (key, count) in inputs {
                for _ in 0..*count {
                    stores
                        .iter_mut()
                        .any(|store| store.spend_one(|held| held.item.is(*key)));
                }
            }
            let kept = (0..stores.len())
                .find(|at| keeps(*at, recipe.makes[turn]) && stores[*at].fits(&thing))
                .or_else(|| (0..stores.len()).find(|at| stores[*at].fits(&thing)));
            if let Some(at) = kept {
                stores[at].take_in(thing);
            }
            self.owed -= 1.0;
            self.next = turn + 1;
            made += 1;
        }
        made
    }
}

/// Meals each body of a household eats in a day.
pub const MEALS_A_DAY: f64 = 2.0;

/// Days of food a household keeps in before it sends for more.
pub const KEEPS_DAYS: f64 = 1.0;

/// Whether `key` is eaten: its row has a `food` block that does no harm.
/// What meat and bread spoil into has one, to say what eating it costs, and
/// a household goes without rather than eat it.
pub fn is_food(key: ItemKey) -> bool {
    crate::items::get(key)
        .food
        .as_ref()
        .is_some_and(|food| food.heals.unwrap_or(0) >= 0 && food.restore_energy.unwrap_or(0) >= 0)
}

/// Whatever a trade makes that is eaten: what a household sends for.
pub fn foods() -> &'static [ItemKey] {
    static FOODS: once_cell::race::OnceBox<Vec<ItemKey>> = once_cell::race::OnceBox::new();
    FOODS.get_or_init(|| {
        let mut foods: Vec<ItemKey> = crate::items::tagged("meal")
            .into_iter()
            .chain(crate::items::tagged("crated"))
            .chain(crate::items::tagged("barrelled"))
            .filter(|key| is_food(*key) && crate::villagers::made_by_a_trade(*key))
            .collect();
        foods.sort_by_key(|key| key.0);
        foods.dedup();
        Box::new(foods)
    })
}

/// Everybody living in `house`: a baked house's from the world's villagers,
/// a generated one's from its place's residents.
fn household_of(house: &crate::structures::House) -> Vec<crate::villagers::Villager> {
    let here = |villager: &crate::villagers::Villager| villager.lives_in == house.id;
    if house.id < crate::generated::FIRST_HOUSE {
        crate::villagers::villagers()
            .iter()
            .filter(|v| here(v))
            .cloned()
            .collect()
    } else {
        let tile = (house.origin() / crate::TILE_SIZE as f32)
            .floor()
            .as_ivec2();
        crate::generated::find(tile, |place| {
            Some(
                crate::villagers::residents_of(place)
                    .iter()
                    .filter(|v| here(v))
                    .cloned()
                    .collect(),
            )
        })
        .unwrap_or_default()
    }
}

/// How many live in `house`: its household, who eat from its stores.
pub fn eaters(house: &crate::structures::House) -> u16 {
    u16::try_from(household_of(house).len()).unwrap_or(u16::MAX)
}

/// Whether anybody living in `house` works at a trade, the land included.
pub fn household_works(house: &crate::structures::House) -> bool {
    household_of(house)
        .iter()
        .any(|villager| villager.works_in.is_some())
}

/// A household's eating as of a moment: the part of a meal owed, and since
/// when it has gone without.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eaten {
    at: WorldTime,
    owed: f64,
    hungry: Option<WorldTime>,
}

impl Eaten {
    /// Nothing owed, from `now`.
    pub fn since(now: WorldTime) -> Eaten {
        Eaten {
            at: now,
            owed: 0.0,
            hungry: None,
        }
    }

    /// Brought up to `now`: what `eaters` have eaten since, taken out of
    /// `stores`, whatever food there is. A household with nothing left goes
    /// without, and is owed nothing for it, but is hungry from the meal it
    /// missed until it eats again. How many meals were eaten.
    pub fn settle(&mut self, eaters: u16, now: WorldTime, stores: &mut [&mut Pack<Stack>]) -> u16 {
        let from = self.at.days();
        let days = (now.days() - from).max(0.0);
        let rate = f64::from(eaters) * MEALS_A_DAY;
        let was_owed = self.owed;
        self.at = WorldTime::from_days(now.days().max(from));
        self.owed += days * rate;
        let mut eaten = 0;
        let mut missed = false;
        while self.owed >= 1.0 {
            let food = |held: &Stack| matches!(held.item, Item::Thing(key) if is_food(key));
            if !stores.iter_mut().any(|store| store.spend_one(food)) {
                self.owed = self.owed.fract();
                missed = true;
                break;
            }
            self.owed -= 1.0;
            eaten += 1;
        }
        if eaters == 0 {
            self.hungry = None;
        } else if missed {
            let due = from + (f64::from(eaten) + 1.0 - was_owed) / rate;
            let went_without = WorldTime::from_days(due.clamp(from, now.days().max(from)));
            self.hungry = match (eaten, self.hungry) {
                (0, Some(already)) => Some(already),
                _ => Some(went_without),
            };
        } else if eaten > 0 {
            self.hungry = None;
        }
        eaten
    }

    /// Since when the household has gone without, if it has not eaten since.
    pub fn hungry_since(&self) -> Option<WorldTime> {
        self.hungry
    }

    /// Days it has gone without by `now`; none while fed.
    pub fn hungry_days(&self, now: WorldTime) -> f64 {
        self.hungry
            .map_or(0.0, |since| (now.days() - since.days()).max(0.0))
    }
}

/// Days of its trade's work a house is found with in hand the first time
/// anything looks in it: what it made and what it was making it from.
pub const SEEDED_DAYS: f64 = 2.0;

/// Share of a season's harvest a farm is found with in its stores.
pub const SEEDED_HARVEST: f64 = 0.5;

/// What `house` is found holding the first time anything looks in its
/// stores, as if the world had run before anyone came: a farm half its
/// fields' harvest, a trade [`SEEDED_DAYS`] of what it makes and uses, a
/// household [`KEEPS_DAYS`] of food. A house that does none of these holds
/// nothing. Goods come from somewhere even before the first look.
pub fn seeded(house: &crate::structures::House) -> Vec<(ItemKey, u16)> {
    let mut found: Vec<(ItemKey, u16)> = Vec::new();
    let mut add = |item: ItemKey, count: f64| {
        let count = count.round().clamp(0.0, f64::from(u16::MAX)) as u16;
        if count == 0 {
            return;
        }
        match found.iter_mut().find(|(had, _)| *had == item) {
            Some((_, had)) => *had = had.saturating_add(count),
            None => found.push((item, count)),
        }
    };
    let crops = crate::farming::crops_of(house);
    if !crops.is_empty() {
        let tiles: usize = crate::farming::fields_of(house)
            .iter()
            .map(|field| field.tiles().count())
            .sum();
        let each = tiles as f64 / crops.len() as f64;
        for crop in &crops {
            add(
                crop.yields,
                each * f64::from(crop.per_tile) * SEEDED_HARVEST,
            );
            add(crop.seed, each);
        }
    }
    if let Some((_, recipe)) = workshop(house) {
        let each = recipe.per_day * SEEDED_DAYS / recipe.makes.len() as f64;
        for (turn, item) in recipe.makes.iter().enumerate() {
            add(*item, each);
            for (input, count) in recipe.inputs.get(turn).into_iter().flatten() {
                add(*input, each * f64::from(*count));
            }
        }
    }
    let menu = foods();
    let meals = f64::from(eaters(house)) * MEALS_A_DAY * KEEPS_DAYS;
    if !menu.is_empty() {
        for meal in 0..meals.round() as usize {
            add(menu[meal % menu.len()], 1.0);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_DAY: (crate::villagers::Rota, u16) = (crate::villagers::Rota { on: 0, off: 0 }, 0);

    /// A rota's days off are not worked, each of a row off on a day of its
    /// own, and its days on are worked whole.
    #[test]
    fn a_rota_rests_its_days_off() {
        let rota = crate::villagers::Rota { on: 2, off: 1 };
        let at = |hours: f64| WorldTime::from_days(hours / 24.0);
        assert!(rota.works(0, 0) && rota.works(0, 1) && !rota.works(0, 2));
        assert!(!rota.works(1, 1), "two of a row off the same day");
        assert_eq!(rota.days_on_before(0, 6), 4);
        let every = days_worked(&BAKER, EVERY_DAY, at(0.0), at(72.0));
        let rested = days_worked(&BAKER, (rota, 0), at(0.0), at(72.0));
        assert!((every - 3.0).abs() < 1e-9, "{every}");
        assert!((rested - 2.0).abs() < 1e-9, "{rested}");
        assert_eq!(days_worked(&BAKER, (rota, 0), at(48.0), at(72.0)), 0.0);
    }

    const BAKER: [(f32, Doing); 4] = [
        (5.0, Doing::Work),
        (11.0, Doing::Square),
        (12.0, Doing::Work),
        (19.0, Doing::Home),
    ];

    fn key(name: &str) -> ItemKey {
        crate::items::key_of(name).unwrap_or_else(|| panic!("no {name} row"))
    }

    fn holding(key: ItemKey, count: u16) -> Pack<Stack> {
        let mut store = Pack::of(8);
        if count > 0 {
            store.take_in(Stack::new(Item::Thing(key), count));
        }
        store
    }

    fn of(store: &Pack<Stack>, key: ItemKey) -> u16 {
        store.count(|held| held.item.is(key))
    }

    #[test]
    fn a_day_is_worked_only_in_its_working_hours() {
        assert_eq!(hours_at_work(&BAKER), 13.0);
        let at = |hour: f64| WorldTime::from_days(3.0 + hour / 24.0);
        assert_eq!(days_worked(&BAKER, EVERY_DAY, at(0.0), at(5.0)), 0.0);
        assert_eq!(
            days_worked(&BAKER, EVERY_DAY, at(19.0), at(24.0 + 5.0)),
            0.0
        );
        let morning = days_worked(&BAKER, EVERY_DAY, at(5.0), at(11.0));
        assert!((morning - 6.0 / 13.0).abs() < 1e-9, "{morning}");
        let whole = days_worked(&BAKER, EVERY_DAY, at(0.0), at(48.0));
        assert!((whole - 2.0).abs() < 1e-9, "{whole}");
    }

    #[test]
    fn a_baker_turns_grain_into_bread_until_the_grain_runs_out() {
        let (grain, bread) = (key("grain"), key("bread"));
        let recipe = Recipe {
            makes: Box::leak(Box::new([bread])),
            per_day: 24.0,
            inputs: Box::leak(Box::new([vec![(grain, 1)]])),
            uses: Box::leak(Box::new([grain])),
        };
        let mut sack = holding(grain, 10);
        let mut crate_ = holding(bread, 0);
        let mut made = Made::since(WorldTime::from_days(3.0));
        let baked = made.settle(
            &recipe,
            1.0,
            WorldTime::from_days(4.0),
            &mut [&mut sack, &mut crate_],
            |_, _| false,
        );
        assert_eq!(baked, 10);
        assert_eq!(of(&sack, grain), 0);
        assert_eq!(of(&sack, bread) + of(&crate_, bread), 10);
        // Idle without grain, and the idle day is not owed when grain comes.
        let idle = made.settle(
            &recipe,
            1.0,
            WorldTime::from_days(5.0),
            &mut [&mut sack, &mut crate_],
            |_, _| false,
        );
        assert_eq!(idle, 0);
        sack.take_in(Stack::new(Item::Thing(grain), 3));
        let after = made.settle(
            &recipe,
            0.05,
            WorldTime::from_days(5.1),
            &mut [&mut sack, &mut crate_],
            |_, _| false,
        );
        assert_eq!(after, 1);
    }

    /// A tanner with too little leather to stitch boots tans more, and
    /// stitches once it has the two a pair takes.
    #[test]
    fn a_trade_short_for_one_thing_makes_the_next() {
        let (hide, leather, boots) = (key("hide"), key("leather"), key("leather-boots"));
        let recipe = Recipe {
            makes: Box::leak(Box::new([leather, boots])),
            per_day: 4.0,
            inputs: Box::leak(Box::new([vec![(hide, 1)], vec![(leather, 2)]])),
            uses: Box::leak(Box::new([hide, leather])),
        };
        let mut rack = holding(hide, 4);
        let mut chest = Pack::of(8);
        let made = Made::since(WorldTime::from_days(3.0)).settle(
            &recipe,
            1.0,
            WorldTime::from_days(4.0),
            &mut [&mut rack, &mut chest],
            |_, _| false,
        );
        assert_eq!(made, 4);
        let held = |key| of(&rack, key) + of(&chest, key);
        assert_eq!((held(hide), held(leather), held(boots)), (1, 1, 1));
    }

    /// A trade makes by the recipe a player at a station would.
    #[test]
    fn a_trade_at_a_station_makes_by_the_players_recipe() {
        let uses = |npc: &str| {
            let recipe = crate::villagers::recipe(crate::sheet::NpcId::of(npc))
                .unwrap_or_else(|| panic!("{npc} makes nothing"));
            recipe.inputs.to_vec()
        };
        assert_eq!(uses("baker"), vec![vec![(key("flour"), 1)]]);
        assert_eq!(uses("miller"), vec![vec![(key("grain"), 1)]]);
        assert_eq!(uses("tanner")[0], vec![(key("hide"), 1)]);
        assert!(uses("tanner").contains(&vec![(key("leather"), 2)]));
        let smith = uses("smith");
        assert_eq!(smith[0], vec![(key("iron-ore"), 1), (key("coal"), 1)]);
        assert_eq!(smith[1], vec![(key("copper-ore"), 1)]);
        assert!(smith.contains(&vec![(key("copper-bar"), 2), (key("log"), 1)]));
        assert_eq!(uses("collier"), vec![vec![(key("log"), 2)]]);
    }

    /// A town mills its grain into flour and bakes the flour into bread,
    /// and nobody makes greens out of nothing: they are grown, in a farm's
    /// fields.
    #[test]
    fn a_town_mills_grain_bakes_flour_and_grows_its_greens() {
        let (grain, flour, bread, greens) =
            (key("grain"), key("flour"), key("bread"), key("greens"));
        let shops: Vec<_> = crate::structures::houses()
            .filter_map(|house| Some((house, workshop(&house)?)))
            .collect();
        assert!(
            shops
                .iter()
                .any(|(_, (_, recipe))| recipe.makes.contains(&flour)
                    && recipe.uses.contains(&grain)),
            "no mill grinds grain"
        );
        assert!(
            shops
                .iter()
                .any(|(_, (_, recipe))| recipe.makes.contains(&bread)
                    && recipe.uses.contains(&flour)),
            "no bakery bakes from flour"
        );
        assert!(
            shops
                .iter()
                .all(|(_, (_, recipe))| !recipe.makes.contains(&greens)),
            "greens made from nothing"
        );
        assert!(crate::crop::of(greens).is_some_and(|crop| crop.yields == greens));
        assert!(crate::villagers::made_by_a_trade(greens));
    }

    /// A house is first found with what it does: a farm its harvest and
    /// seed, a bakery bread and flour, a household its food, and a house
    /// that does nothing, nothing.
    #[test]
    fn a_house_is_found_with_what_it_does() {
        let (grain, bread) = (key("grain"), key("bread"));
        let houses: Vec<_> = crate::structures::houses().collect();
        let farm = houses
            .iter()
            .find(|house| crate::farming::farms(house))
            .expect("a farm");
        let found = seeded(farm);
        assert!(
            found
                .iter()
                .any(|(item, count)| *item == grain && *count > 0)
        );
        let bakery = houses
            .iter()
            .find(|house| workshop(house).is_some_and(|(_, recipe)| recipe.makes.contains(&bread)))
            .expect("a bakery");
        let found = seeded(bakery);
        assert!(found.iter().any(|(item, _)| *item == bread));
        assert!(found.iter().any(|(item, _)| *item == key("flour")));
        let home = houses
            .iter()
            .find(|house| workshop(house).is_none() && eaters(house) > 0)
            .expect("a home");
        assert!(seeded(home).iter().all(|(item, _)| is_food(*item)));
        assert!(!seeded(home).is_empty(), "a household with nothing to eat");
        let idle = houses
            .iter()
            .find(|house| {
                workshop(house).is_none() && eaters(house) == 0 && !crate::farming::farms(house)
            })
            .expect("a house nobody lives or works in");
        assert!(seeded(idle).is_empty());
    }

    #[test]
    fn what_is_made_goes_in_the_store_kept_for_it_first() {
        let grain = key("grain");
        let recipe = Recipe {
            makes: Box::leak(Box::new([grain])),
            per_day: 5.0,
            inputs: &[],
            uses: &[],
        };
        let (mut chest, mut sack) = (Pack::of(4), Pack::of(4));
        Made::since(WorldTime::from_days(3.0)).settle(
            &recipe,
            1.0,
            WorldTime::from_days(4.0),
            &mut [&mut chest, &mut sack],
            |at, thing| at == 1 && thing == grain,
        );
        assert_eq!((of(&chest, grain), of(&sack, grain)), (0, 5));
    }

    #[test]
    fn a_household_eats_its_food_and_then_goes_without() {
        let bread = key("bread");
        let mut larder = holding(bread, 5);
        let mut eaten = Eaten::since(WorldTime::from_days(3.0));
        let ate = eaten.settle(2, WorldTime::from_days(4.0), &mut [&mut larder]);
        assert_eq!(ate, 4);
        assert_eq!(of(&larder, bread), 1);
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(6.0), &mut [&mut larder]),
            1
        );
        larder.take_in(Stack::new(Item::Thing(bread), 3));
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(6.1), &mut [&mut larder]),
            0,
            "the hungry days are not eaten back"
        );
        assert!(foods().contains(&bread));
        assert!(foods().contains(&key("salmon")), "nobody eats the catch");
    }

    /// Hunger is kept from the meal missed, by the clock however late the
    /// household is looked at, until it eats again.
    #[test]
    fn a_household_is_hungry_from_the_meal_it_missed_until_it_eats() {
        let bread = key("bread");
        let mut larder = holding(bread, 2);
        let mut eaten = Eaten::since(WorldTime::from_days(3.0));
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(3.4), &mut [&mut larder]),
            1
        );
        assert_eq!(eaten.hungry_since(), None, "hungry with bread left");
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(5.0), &mut [&mut larder]),
            1
        );
        let since = eaten.hungry_since().expect("fed with nothing to eat");
        assert!(
            (since.days() - 3.75).abs() < 1e-9,
            "hungry from {}, not the third meal",
            since.days()
        );
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(7.0), &mut [&mut larder]),
            0
        );
        assert!(
            (eaten.hungry_days(WorldTime::from_days(7.0)) - 3.25).abs() < 1e-9,
            "a second look started the hunger over"
        );
        larder.take_in(Stack::new(Item::Thing(bread), 4));
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(7.5), &mut [&mut larder]),
            2
        );
        assert_eq!(eaten.hungry_since(), None, "still hungry once fed");
        assert_eq!(eaten.hungry_days(WorldTime::from_days(8.0)), 0.0);
    }

    /// An empty house is never hungry.
    #[test]
    fn nobody_at_home_goes_without() {
        let mut larder = Pack::of(4);
        let mut eaten = Eaten::since(WorldTime::from_days(1.0));
        eaten.settle(0, WorldTime::from_days(9.0), &mut [&mut larder]);
        assert_eq!(eaten.hungry_since(), None);
    }

    /// What has turned is not food: a household with only rotten meat in
    /// its stores goes without, and is fed again by what is fresh.
    #[test]
    fn a_household_will_not_eat_what_has_turned() {
        use crate::wear::Where;
        assert!(!is_food(key("rotten-meat")) && !is_food(key("rotten-food")));
        assert!(!foods().contains(&key("rotten-food")));
        let start = WorldTime::from_days(2.0);
        let mut larder = Pack::of(4);
        larder.take_in(Stack::fresh(Item::Thing(key("meat")), 3, start));
        let later = WorldTime::from_days(3.5);
        assert!(larder.spoil(Where::Open, later));
        let mut eaten = Eaten::since(start);
        assert_eq!(eaten.settle(2, later, &mut [&mut larder]), 0);
        assert_eq!(of(&larder, key("rotten-meat")), 3);
        larder.take_in(Stack::fresh(Item::Thing(key("bread")), 2, later));
        assert_eq!(
            eaten.settle(2, WorldTime::from_days(4.0), &mut [&mut larder]),
            2
        );
        assert_eq!(of(&larder, key("rotten-meat")), 3);
    }

    #[test]
    fn a_field_grows_from_nothing_until_its_stores_are_full() {
        let grain = key("grain");
        let recipe = Recipe {
            makes: Box::leak(Box::new([grain])),
            per_day: 1000.0,
            inputs: &[],
            uses: &[],
        };
        let mut sack = Pack::of(2);
        let mut made = Made::since(WorldTime::from_days(3.0));
        made.settle(
            &recipe,
            1.0,
            WorldTime::from_days(4.0),
            &mut [&mut sack],
            |_, _| false,
        );
        assert_eq!(sack.used(), 2);
        assert!(!sack.fits(&Stack::new(Item::Thing(grain), 1)));
    }
}
