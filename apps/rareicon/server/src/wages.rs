//! Every day's wages, settled by the clock for every villager whether their
//! town is awake or not: a worker paid out of the till of the house they work
//! in, or of the shop it keeps; the priest, the physician and those with no
//! trade out of their town's treasury; and the treasury's levy taken back
//! from each household. A held farm's hands are paid out of its harvest
//! instead, in crop to their households. A till short of a wage owes it, and
//! a worker owed long enough walks out until it is paid
//! ([`rareicon_world::wages`]).

use std::collections::BTreeSet;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::estate::Town;
use rareicon_world::settlement::{RowId, standing};
use rareicon_world::structures::HouseKey;
use rareicon_world::villagers::{self, Villager};
use rareicon_world::wages::{self, Owed};
use rareicon_world::{WorldTime, farming, homes, items};

use crate::hours::Hours;
use crate::purse::{Purses, Till};
use crate::stow::Beds;

/// Ticks between asking whether a day has ended.
pub(crate) const LOOKS_EVERY: u32 = mmorpg_net::TICK_HZ as u32;

/// A worker, by their town's row and their number in it, and what they are
/// owed.
#[cfg(feature = "sqlite")]
pub(crate) type Debt = ((RowId, u16), Owed);

/// What every worker is owed, and the next day to be settled.
#[derive(Resource, Default, Debug)]
pub struct Payroll {
    next: Option<u32>,
    owed: HashMap<(RowId, u16), Owed>,
}

impl Payroll {
    /// The next day to settle and every worker owed, for the save.
    #[cfg(feature = "sqlite")]
    pub(crate) fn kept(&self) -> (Option<u32>, Vec<Debt>) {
        let mut owed: Vec<_> = self
            .owed
            .iter()
            .filter(|(_, owed)| **owed != Owed::default())
            .map(|(who, owed)| (*who, *owed))
            .collect();
        owed.sort_by_key(|((town, nth), _)| (town.0, *nth));
        (self.next, owed)
    }

    /// As a save left it: what was owed when the world closed, and the day it
    /// had settled to, so a restart neither forgives a debt nor pays a day
    /// twice.
    #[cfg(feature = "sqlite")]
    pub(crate) fn lay_back(&mut self, next: Option<u32>, owed: Vec<Debt>) {
        self.next = next;
        self.owed = owed.into_iter().collect();
    }

    /// What `villager` is owed.
    pub fn owed(&self, villager: &Villager) -> Owed {
        self.owed
            .get(&(villager.settlement, villager.nth))
            .copied()
            .unwrap_or_default()
    }

    /// Whether `villager` has laid down tools for want of pay.
    pub fn walked_out(&self, villager: &Villager) -> bool {
        self.owed(villager).out
    }
}

pub struct WagesPlugin;

impl Plugin for WagesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Payroll>()
            .init_resource::<Purses>()
            .add_systems(FixedUpdate, settle);
    }
}

/// Each whole day gone since the last settled, paid: none for the days
/// before the world was first looked at, which nobody worked under it.
pub(crate) fn settle(
    hours: Res<Hours>,
    mut tick: Local<u32>,
    mut payroll: ResMut<Payroll>,
    mut purses: ResMut<Purses>,
    mut beds: Option<ResMut<Beds>>,
) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(LOOKS_EVERY) {
        return;
    }
    let today = hours.0.day();
    let next = *payroll.next.get_or_insert(today);
    let days = wages::due(next, today);
    if days.is_empty() {
        return;
    }
    // A household that has left is paid nothing and levied nothing.
    let people: Vec<Villager> = villagers::villagers()
        .iter()
        .filter(|villager| !beds.as_ref().is_some_and(|beds| beds.has_left(villager)))
        .cloned()
        .collect();
    for _ in days.clone() {
        let harvest = beds
            .as_deref_mut()
            .map(|beds| Harvest { beds, now: hours.0 });
        pay_day(&people, &mut payroll, &mut purses, harvest);
    }
    payroll.next = Some(days.end);
    debug!(
        "settled to day {}: {} copper in tills, {} ever struck, {} burnt",
        days.end,
        purses.total(),
        purses.minted(),
        purses.burnt()
    );
}

/// The household of the baked house numbered `id`: every villager a mapdb
/// row peoples lives in one.
pub(crate) fn baked(id: u16) -> Till {
    Till::House(HouseKey { id, region: None })
}

/// The stores a held farm's hand is paid from, as of `now`.
pub(crate) struct Harvest<'a> {
    pub(crate) beds: &'a mut Beds,
    pub(crate) now: WorldTime,
}

impl Harvest<'_> {
    /// The farm numbered `house`, if a player holds it.
    fn held_farm(&self, house: u16) -> Option<rareicon_world::structures::House> {
        self.beds.holder_of(house)?;
        homes::house(house).filter(farming::farms)
    }

    /// `copper`'s worth of what `farm` reaps, at what a stall gives for it,
    /// out of its stores to the household in `home`. What that has no room
    /// for is still pay, and gone: a full larder is no debt of the farm's.
    fn pay(&mut self, farm: &rareicon_world::structures::House, home: u16, copper: u64) {
        let home = homes::house(home);
        if let Some(home) = &home {
            // Or the days before it was paid are eaten out of its pay.
            self.beds.ready(home, self.now);
        }
        let mut left = copper;
        for crop in self.crops(farm) {
            let each = u64::from(items::offer(crop).max(1));
            let want = u16::try_from(left.div_ceil(each)).unwrap_or(u16::MAX);
            let taken = self.beds.take_from(farm, crop, want, self.now);
            if let Some(home) = &home {
                self.beds.put_in_house(home, crop, taken, self.now);
            }
            left = left.saturating_sub(u64::from(taken) * each);
        }
    }

    /// What `farm` reaps, the most held first: paying from that leaves the
    /// scarcer its seed.
    pub(crate) fn crops(
        &mut self,
        farm: &rareicon_world::structures::House,
    ) -> Vec<items::ItemKey> {
        let mut crops = yields(farm);
        crops.sort_by_key(|crop| std::cmp::Reverse(self.beds.held_in(farm, *crop, self.now)));
        crops
    }

    /// What `farm`'s stores hold of its crops, at what a stall gives.
    fn worth(&mut self, farm: &rareicon_world::structures::House) -> u64 {
        yields(farm)
            .into_iter()
            .map(|crop| {
                let held = self.beds.held_in(farm, crop, self.now);
                u64::from(held) * u64::from(items::offer(crop).max(1))
            })
            .sum()
    }
}

/// What `farm`'s fields are reaped for, each once.
fn yields(farm: &rareicon_world::structures::House) -> Vec<items::ItemKey> {
    let mut crops: Vec<_> = farming::crops_of(farm)
        .iter()
        .map(|crop| crop.yields)
        .collect();
    crops.sort_unstable();
    crops.dedup();
    crops
}

/// One day's wages, labour and levy for `people`, in their order.
pub(crate) fn pay_day(
    people: &[Villager],
    payroll: &mut Payroll,
    purses: &mut Purses,
    mut harvest: Option<Harvest>,
) {
    let lots: HashMap<u16, (IVec2, Town)> = standing()
        .map(|standing| {
            (
                standing.house,
                (standing.lot.corner, Town::Row(standing.settlement.id)),
            )
        })
        .collect();
    let town_of = |house: u16| lots.get(&house).map(|(_, town)| *town);
    for villager in people {
        let wage = villagers::wage(villager.npc);
        if wage == 0 {
            continue;
        }
        let home = baked(villager.lives_in);
        let Some(works_in) = villager.works_in else {
            // A day's labour for the town, when it has the coin; nothing is
            // owed for a day nobody could pay for.
            if let Some(town) = town_of(villager.lives_in) {
                purses.pay(Till::Treasury(town), home, wage);
            }
            continue;
        };
        if !wages::works(villager) {
            continue;
        }
        let key = (villager.settlement, villager.nth);
        if let Some(harvest) = harvest.as_mut()
            && let Some(farm) = harvest.held_farm(works_in)
        {
            let owed = payroll.owed.get(&key).copied().unwrap_or_default();
            let (due, left) = wages::settle(owed, wage, harvest.worth(&farm));
            harvest.pay(&farm, villager.lives_in, due);
            match left == Owed::default() {
                true => payroll.owed.remove(&key),
                false => payroll.owed.insert(key, left),
            };
            continue;
        }
        let payer = match villagers::town_pays(villager.npc) {
            true => match town_of(works_in) {
                Some(town) => Till::Treasury(town),
                None => continue,
            },
            false => match lots.get(&works_in) {
                Some((corner, _)) if purses.has(Till::Shop(*corner)) => Till::Shop(*corner),
                _ => baked(works_in),
            },
        };
        // A household working its own house pays itself nothing.
        if payer == home {
            continue;
        }
        let owed = payroll.owed.get(&key).copied().unwrap_or_default();
        let (paid, left) = wages::settle(owed, wage, purses.coins(payer));
        purses.pay(payer, home, paid);
        match left == Owed::default() {
            true => payroll.owed.remove(&key),
            false => payroll.owed.insert(key, left),
        };
    }
    let levy = rareicon_world::treasury::levy();
    let households: BTreeSet<u16> = people.iter().map(|villager| villager.lives_in).collect();
    for house in households {
        if let Some(town) = town_of(house) {
            purses.pay(baked(house), Till::Treasury(town), levy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::money::Purse;
    use rareicon_world::treasury;

    fn baker() -> Villager {
        villagers::villagers()
            .iter()
            .find(|villager| {
                villager.npc == rareicon_world::sheet::NpcId::of("baker")
                    && villager.works_in != Some(villager.lives_in)
            })
            .expect("a baker who lives apart from the oven")
            .clone()
    }

    /// A baker is paid out of the bakery's till each day it can, owed what
    /// it cannot, walks out once owed long enough, and comes back when the
    /// bakery has been paid for its bread.
    #[test]
    fn a_worker_is_paid_from_its_till_and_walks_out_when_it_runs_dry() {
        let baker = baker();
        let people = [baker.clone()];
        let bakery = baked(baker.works_in.unwrap());
        let home = baked(baker.lives_in);
        let wage = villagers::wage(baker.npc);
        let mut purses = Purses::default();
        let mut payroll = Payroll::default();
        let (had, held) = (purses.coins(home), purses.coins(bakery));
        pay_day(&people, &mut payroll, &mut purses, None);
        let levy = treasury::levy();
        assert_eq!(purses.coins(bakery), held - wage);
        assert_eq!(purses.coins(home), had + wage - levy);

        let left = purses.coins(bakery);
        assert!(purses.pay_out(bakery, left));
        for _ in 0..wages::WALKS_OUT_AFTER {
            pay_day(&people, &mut payroll, &mut purses, None);
        }
        assert!(payroll.walked_out(&baker), "unpaid, and not minted");
        let owed = payroll.owed(&baker).copper;
        assert_eq!(owed, wage * u64::from(wages::WALKS_OUT_AFTER));
        pay_day(&people, &mut payroll, &mut purses, None);
        assert_eq!(payroll.owed(&baker).copper, owed, "earns nothing out");

        purses.pay_in(bakery, owed);
        pay_day(&people, &mut payroll, &mut purses, None);
        assert!(!payroll.walked_out(&baker), "back once paid");
        assert_eq!(purses.coins(bakery), 0);
    }

    #[test]
    fn a_household_that_left_is_paid_and_levied_nothing() {
        let baker = baker();
        let home = rareicon_world::structures::houses()
            .find(|house| house.id == baker.lives_in)
            .expect("the baker's house");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Hours(rareicon_world::WorldTime::from_days(3.5)))
            .init_resource::<crate::stow::Beds>()
            .add_plugins(WagesPlugin);
        app.world_mut()
            .resource_mut::<crate::stow::Beds>()
            .move_out(
                &home,
                rareicon_world::estate::Town::Region(IVec2::ZERO),
                rareicon_world::WorldTime::from_days(3.5),
            );
        let looked = |app: &mut App, days: f64| {
            app.insert_resource(Hours(rareicon_world::WorldTime::from_days(days)));
            for _ in 0..LOOKS_EVERY {
                app.world_mut().run_schedule(FixedUpdate);
            }
        };
        looked(&mut app, 3.5);
        let had = app
            .world_mut()
            .resource_mut::<Purses>()
            .coins(baked(baker.lives_in));
        looked(&mut app, 5.5);
        let has = app
            .world_mut()
            .resource_mut::<Purses>()
            .coins(baked(baker.lives_in));
        assert_eq!(has, had, "a household that left was paid or levied");
        assert!(
            app.world().resource::<Payroll>().next > Some(3),
            "no day was settled"
        );
    }

    /// Somebody with no trade is paid a day's labour by their town's
    /// treasury while it has the coin, and nothing once it has none.
    #[test]
    fn a_resident_without_a_trade_is_paid_by_the_town() {
        let idle = villagers::villagers()
            .iter()
            .find(|villager| villager.works_in.is_none())
            .expect("somebody with no trade")
            .clone();
        let people = std::slice::from_ref(&idle);
        let town = treasury::town_of(idle.lives_in).expect("their town");
        let home = baked(idle.lives_in);
        let wage = villagers::wage(idle.npc);
        let levy = treasury::levy();
        let mut purses = Purses::default();
        let mut payroll = Payroll::default();
        let had = purses.coins(home);
        pay_day(people, &mut payroll, &mut purses, None);
        assert_eq!(purses.coins(home), had + wage - levy);
        let left = purses.coins(Till::Treasury(town));
        assert!(purses.pay_out(Till::Treasury(town), left));
        pay_day(people, &mut payroll, &mut purses, None);
        assert_eq!(purses.coins(home), had + wage - 2 * levy);
        assert!(!payroll.walked_out(&idle));
    }

    /// Every copper in the world's tills, treasuries and purses, summed over
    /// a season of wages, labour, levies, hauls, houses bought and sold back
    /// and purses lifted: it changes only by what a treasury is seeded with,
    /// once, the first time its town is asked of.
    #[test]
    fn copper_is_only_struck_by_seeding_a_treasury() {
        let people = villagers::villagers();
        let mut purses = Purses::default();
        let mut payroll = Payroll::default();
        let mut player = Purse(50_000);
        let start = player.0;
        let houses: Vec<u16> = standing().map(|standing| standing.house).collect();
        let towns: BTreeSet<u64> = standing()
            .map(|standing| standing.settlement.id.0)
            .collect();
        let world = |purses: &Purses, player: &Purse| purses.total() + player.0;

        pay_day(&people, &mut payroll, &mut purses, None);
        let struck = purses.minted();
        let seeds: u64 = towns
            .iter()
            .map(|id| treasury::seed(Town::Row(RowId(*id))))
            .sum();
        assert!(struck > 0 && struck <= seeds, "{struck} of {seeds}");
        assert_eq!(world(&purses, &player), start + struck);

        let house = rareicon_world::homes::for_sale().next().expect("a house");
        let treasury = Till::Treasury(treasury::town_of(house.id).expect("its town"));
        for day in 0..120u64 {
            pay_day(&people, &mut payroll, &mut purses, None);
            // A haul between two households, paid as far as the buyer can.
            let (from, to) = (
                houses[day as usize % houses.len()],
                houses[(day as usize * 7 + 3) % houses.len()],
            );
            purses.pay(baked(to), baked(from), 9);
            // A house bought into its treasury and sold back out of it.
            if day % 30 == 0 && player.pay(400) {
                purses.pay_in(treasury, 400);
            }
            if day % 30 == 15 && purses.pay_out(treasury, 300) {
                player.take(300);
            }
            // A purse lifted out of a household into the thief's.
            let mark = baked(houses[(day as usize * 5) % houses.len()]);
            let mut items = vec![(rareicon_world::items::item::COIN, 3)];
            let copper = rareicon_world::thievery::coins_lifted(&mut items, purses.coins(mark));
            if purses.pay_out(mark, copper) {
                player.take(copper);
            }
            assert_eq!(
                world(&purses, &player),
                start + purses.minted(),
                "day {day}"
            );
        }
        assert!(purses.minted() <= seeds, "only treasuries are seeded");
    }

    /// A farm a player holds, and its hand.
    fn held_farm() -> (rareicon_world::structures::House, Villager) {
        let farm = homes::for_sale()
            .find(farming::farms)
            .expect("a farm for sale");
        let hand = villagers::villagers()
            .iter()
            .find(|villager| villager.works_in == Some(farm.id))
            .expect("its hand")
            .clone();
        (farm, hand)
    }

    /// A held farm's hand takes a day's wage in crop out of its stores to
    /// their household, its till paying nothing; with none left they are
    /// owed, walk out, and are paid back out of the next harvest.
    #[test]
    fn a_held_farms_hand_is_paid_from_its_harvest() {
        let (farm, hand) = held_farm();
        let home = homes::house(hand.lives_in).expect("the hand's house");
        let now = rareicon_world::WorldTime::from_days(3.5);
        let wage = villagers::wage(hand.npc);
        let mut beds = Beds::default();
        let crop = Harvest {
            beds: &mut beds,
            now,
        }
        .crops(&farm)[0];
        let each = u64::from(items::offer(crop).max(1));
        let day = u16::try_from(wage.div_ceil(each)).expect("a day's crop");
        let mut purses = Purses::default();
        let mut payroll = Payroll::default();
        beds.held(farm.id, 7);
        let reaped = beds.held_in(&farm, crop, now);
        let homed = beds.held_in(&home, crop, now);
        let till = purses.coins(baked(farm.id));
        let people = std::slice::from_ref(&hand);
        let paid = |beds: &mut Beds, payroll: &mut Payroll, purses: &mut Purses| {
            pay_day(people, payroll, purses, Some(Harvest { beds, now }));
        };

        paid(&mut beds, &mut payroll, &mut purses);
        assert_eq!(beds.held_in(&farm, crop, now), reaped - day);
        assert_eq!(beds.held_in(&home, crop, now), homed + day);
        assert_eq!(purses.coins(baked(farm.id)), till, "the till paid");
        assert_eq!(payroll.owed(&hand), Owed::default());

        for crop in yields(&farm) {
            beds.take_from(&farm, crop, u16::MAX, now);
        }
        for _ in 0..wages::WALKS_OUT_AFTER {
            paid(&mut beds, &mut payroll, &mut purses);
        }
        assert!(payroll.walked_out(&hand), "paid out of nothing");
        assert_eq!(purses.coins(baked(farm.id)), till);
        assert_eq!(beds.put_in_house(&farm, crop, 40, now), 0);
        paid(&mut beds, &mut payroll, &mut purses);
        assert!(!payroll.walked_out(&hand), "back once paid");
        let owed = wage * u64::from(wages::WALKS_OUT_AFTER);
        let taken = u16::try_from(owed.div_ceil(each)).expect("a crop");
        assert_eq!(beds.held_in(&farm, crop, now), 40 - taken);
    }

    /// A household with no room left for its pay is still paid: its hand is
    /// owed nothing, and the farm is a day's crop down.
    #[test]
    fn a_hand_whose_house_is_full_is_still_paid() {
        let (farm, hand) = held_farm();
        let home = homes::house(hand.lives_in).expect("the hand's house");
        let now = rareicon_world::WorldTime::from_days(3.5);
        let mut beds = Beds::default();
        let crop = Harvest {
            beds: &mut beds,
            now,
        }
        .crops(&farm)[0];
        let each = u64::from(items::offer(crop).max(1));
        let day = u16::try_from(villagers::wage(hand.npc).div_ceil(each)).expect("a day's crop");
        let mut payroll = Payroll::default();
        beds.held(farm.id, 7);
        let reaped = beds.held_in(&farm, crop, now);
        assert!(beds.put_in_house(&home, crop, u16::MAX, now) > 0);
        let full = beds.held_in(&home, crop, now);
        let harvest = Harvest {
            beds: &mut beds,
            now,
        };
        let people = std::slice::from_ref(&hand);
        pay_day(people, &mut payroll, &mut Purses::default(), Some(harvest));
        assert_eq!(payroll.owed(&hand), Owed::default());
        assert_eq!(beds.held_in(&farm, crop, now), reaped - day);
        assert_eq!(beds.held_in(&home, crop, now), full);
    }

    /// The worst year's harvest off a farm for sale, less its seed, is worth
    /// more than its hands' wages for that year.
    #[test]
    fn a_farm_for_sale_can_pay_its_hands() {
        for farm in homes::for_sale().filter(farming::farms) {
            let tiles: u64 = farming::fields_of(&farm)
                .iter()
                .map(|field| field.tiles().count() as u64)
                .sum();
            let harvest = farming::crops_of(&farm)
                .iter()
                .map(|crop| {
                    let reaped = u64::from(crop.per_tile) * u64::from(items::offer(crop.yields));
                    tiles * reaped.saturating_sub(u64::from(items::offer(crop.seed)))
                })
                .min()
                .expect("a crop");
            let wages: u64 = villagers::villagers()
                .iter()
                .filter(|villager| villager.works_in == Some(farm.id))
                .map(|villager| villagers::wage(villager.npc))
                .sum::<u64>()
                * u64::from(rareicon_world::clock::DAYS_IN_YEAR);
            assert!(harvest > wages, "{harvest} reaped, {wages} in wages");
        }
    }
}
