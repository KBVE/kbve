//! Every day's rent on held houses, and what the stalls set down in them took
//! ([`crate::takings`]), settled by the clock beside `wages` and kept for each
//! holder until they are in the world to be paid. A treasury short of a rent
//! pays what it holds and owes nothing, and one keeping all it will for a
//! holder pays no more until they come for it.

use std::collections::BTreeMap;

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use mmorpg_net::PlayerId;
use rareicon_world::deed::Deed;
use rareicon_world::money::Purse;
use rareicon_world::vessel::Laid;
use rareicon_world::{rent, treasury};

use crate::hours::Hours;
use crate::purse::{Purses, Till};
use crate::session::{Away, Claim};
use crate::stow::Beds;
use crate::wages::LOOKS_EVERY;

/// Rent and takings each holder has yet to be paid, and the next day to be
/// settled.
#[derive(Resource, Default, Debug)]
pub struct Rents {
    next: Option<u32>,
    owed: BTreeMap<u64, u64>,
    takings: BTreeMap<u64, u64>,
}

/// Every player known by a key. A keyless one's number is its connection's:
/// nobody comes back to its deeds, so they earn nothing.
#[derive(Resource, Default, Debug)]
pub(crate) struct Keyed(pub(crate) HashSet<u64>);

impl Rents {
    #[cfg(feature = "sqlite")]
    pub(crate) fn kept(&self) -> (Option<u32>, Vec<(u64, u64)>) {
        let owed = self.owed.iter().map(|(who, copper)| (*who, *copper));
        (self.next, owed.collect())
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn lay_back(&mut self, next: Option<u32>, owed: Vec<(u64, u64)>) {
        self.next = next;
        self.owed = owed.into_iter().collect();
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn kept_takings(&self) -> Vec<(u64, u64)> {
        self.takings
            .iter()
            .map(|(who, copper)| (*who, *copper))
            .collect()
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn lay_back_takings(&mut self, takings: Vec<(u64, u64)>) {
        self.takings = takings.into_iter().collect();
    }

    /// One day's rent on `deeds`, taken out of the tills that pay it. Whether
    /// any was paid.
    fn settle_day(&mut self, deeds: &[Deed], purses: &mut Purses) -> bool {
        let mut any = false;
        for deed in deeds {
            let Some((coffer, rent)) = rent::due(deed.holding) else {
                continue;
            };
            let till = Till::of_coffer(coffer);
            let waiting = self.owed.get(&deed.holder).copied().unwrap_or(0);
            let room = treasury::rent_keeps().saturating_sub(waiting);
            let paid = rent.min(room).min(purses.coins(till));
            if paid > 0 && purses.pay_out(till, paid) {
                *self.owed.entry(deed.holder).or_default() += paid;
                any = true;
            }
        }
        any
    }
}

pub struct RentsPlugin;

impl Plugin for RentsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rents>()
            .init_resource::<Keyed>()
            .init_resource::<Purses>()
            .add_systems(
                FixedFirst,
                (
                    seed.before(crate::hours::advance),
                    settle.after(crate::hours::advance),
                ),
            )
            .add_systems(Update, pay);
    }
}

/// A world with no day settled yet, new or saved before rent, starts from the
/// clock as it stood before the first tick moved it, so that tick's day is owed.
fn seed(hours: Res<Hours>, mut rents: ResMut<Rents>) {
    if rents.next.is_none() {
        rents.next = Some(hours.0.day());
    }
}

/// Every tick, just after the clock moves, so a day is settled on the tick it
/// closes, before that tick's buys and sales can move a deed.
#[allow(clippy::too_many_arguments)]
fn settle(
    hours: Res<Hours>,
    mut tick: Local<u32>,
    deeds: Query<&Deed>,
    laid: Query<&Laid>,
    mut beds: Option<ResMut<Beds>>,
    claimed: Query<&PlayerId, With<Claim>>,
    mut keyed: ResMut<Keyed>,
    mut rents: ResMut<Rents>,
    mut purses: ResMut<Purses>,
) {
    *tick = tick.wrapping_add(1);
    let today = hours.0.day();
    let Some(next) = rents.next else {
        return;
    };
    if next >= today {
        if (*tick).is_multiple_of(LOOKS_EVERY) {
            keyed.0.extend(claimed.iter().map(|player| player.0));
        }
        return;
    }
    keyed.0.extend(claimed.iter().map(|player| player.0));
    let mut held: Vec<Deed> = deeds
        .iter()
        .filter(|deed| keyed.0.contains(&deed.holder))
        .copied()
        .collect();
    held.sort_by_key(Deed::house);
    let pitches = crate::takings::pitches(laid.iter(), &held);
    let rents = &mut *rents;
    for day in next..today {
        let mut any = rents.settle_day(&held, &mut purses);
        if let Some(beds) = beds.as_deref_mut() {
            let waiting = &mut rents.takings;
            any |= crate::takings::sell_day(day, &pitches, beds, &mut purses, waiting, hours.0);
        }
        if !any {
            break;
        }
    }
    rents.next = Some(today);
}

/// A body still to be given its saved purse would not be saved with its rent
/// in it, so it waits.
#[cfg(feature = "sqlite")]
type Present = (
    With<Claim>,
    Without<Away>,
    Without<crate::saving::Unpacking>,
);
#[cfg(not(feature = "sqlite"))]
type Present = (With<Claim>, Without<Away>);

fn pay(mut rents: ResMut<Rents>, mut bodies: Query<(&PlayerId, &mut Purse), Present>) {
    if rents.owed.is_empty() && rents.takings.is_empty() {
        return;
    }
    for (player, mut purse) in &mut bodies {
        let who = &player.0;
        if rents.owed.contains_key(who) || rents.takings.contains_key(who) {
            let rent = rents.owed.remove(who).unwrap_or(0);
            purse.take(rent);
            let taken = rents.takings.remove(who).unwrap_or(0);
            purse.take(taken);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::{HeldHour, Now};
    use rareicon_world::WorldTime;
    use rareicon_world::deed::Holding;
    use rareicon_world::homes;
    use rareicon_world::treasury::{rent, rent_keeps};

    fn house() -> Holding {
        Holding::House(homes::for_sale().next().expect("a house for sale").id)
    }

    fn opened() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Hours(WorldTime::from_days(3.5)))
            .add_plugins(RentsPlugin);
        app.world_mut().resource_mut::<Keyed>().0.insert(7);
        app
    }

    fn treasury_of(holding: Holding) -> Till {
        Till::of_coffer(treasury::coffer_of(holding).expect("its treasury"))
    }

    fn coins(app: &mut App, till: Till) -> u64 {
        app.world_mut().resource_mut::<Purses>().coins(till)
    }

    fn owed(app: &App) -> Option<u64> {
        app.world().resource::<Rents>().owed.get(&7).copied()
    }

    fn looked(app: &mut App, days: f64) {
        app.insert_resource(Hours(WorldTime::from_days(days)));
        for _ in 0..LOOKS_EVERY {
            app.world_mut().run_schedule(FixedFirst);
        }
    }

    fn purse(app: &App, body: Entity) -> u64 {
        app.world().get::<Purse>(body).expect("a purse").0
    }

    /// A day gone while its holder is away waits for them, comes out of the
    /// town's treasury, and is paid once, to them alone.
    #[test]
    fn a_days_rent_waits_for_its_holder_and_is_paid_once() {
        let mut app = opened();
        app.world_mut().spawn(Deed {
            holding: house(),
            holder: 7,
        });
        let other = (PlayerId(8), Purse(5), Claim([8; 16]));
        let other = app.world_mut().spawn(other).id();
        looked(&mut app, 3.5);
        assert!(
            app.world().resource::<Rents>().owed.is_empty(),
            "no day yet"
        );
        looked(&mut app, 4.5);
        looked(&mut app, 4.6);
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<Rents>().owed.get(&7), Some(&rent()));
        let purses = world.resource::<Purses>();
        assert_eq!(purses.total() + rent(), purses.minted(), "none is struck");

        let holder = (PlayerId(7), Purse(50), Claim([7; 16]));
        let holder = app.world_mut().spawn(holder).id();
        app.update();
        app.update();
        assert_eq!(purse(&app, holder), 50 + rent());
        assert_eq!(purse(&app, other), 5);
        assert!(app.world().resource::<Rents>().owed.is_empty());

        looked(&mut app, 6.5);
        app.update();
        assert_eq!(purse(&app, holder), 50 + 3 * rent(), "two days playing");
    }

    #[test]
    fn a_body_left_standing_is_paid_once_its_player_is_back() {
        let mut app = opened();
        app.world_mut().resource_mut::<Rents>().owed.insert(7, 9);
        let away = Away(Timer::from_seconds(60.0, TimerMode::Once));
        let body = (PlayerId(7), Purse(1), Claim([7; 16]), away);
        let body = app.world_mut().spawn(body).id();
        app.update();
        assert_eq!(purse(&app, body), 1);
        app.world_mut().entity_mut(body).remove::<Away>();
        app.update();
        assert_eq!(purse(&app, body), 10);
    }

    #[test]
    fn a_house_sold_back_pays_no_more_rent() {
        let mut app = opened();
        let holding = house();
        let deed = app.world_mut().spawn(Deed { holding, holder: 7 }).id();
        looked(&mut app, 3.5);
        looked(&mut app, 4.5);
        app.world_mut().despawn(deed);
        looked(&mut app, 6.5);
        let rents = app.world().resource::<Rents>();
        assert_eq!(rents.owed.get(&7), Some(&rent()));
    }

    #[test]
    fn a_treasury_short_of_a_rent_pays_what_it_holds() {
        let holding = house();
        let deed = Deed { holding, holder: 7 };
        let mut purses = Purses::default();
        let mut rents = Rents::default();
        let till = treasury_of(holding);
        let spare = purses.coins(till) - 1;
        assert!(purses.pay_out(till, spare));
        rents.settle_day(&[deed], &mut purses);
        rents.settle_day(&[deed], &mut purses);
        assert_eq!(rents.owed.get(&7), Some(&1));
        assert_eq!(purses.coins(till), 0);
    }

    /// Rent waiting stops at what is kept, the rest staying the town's, and
    /// the holder who comes is paid all of it once and earns again.
    #[test]
    fn rent_past_what_is_kept_stays_in_the_treasury() {
        let mut app = opened();
        let holding = house();
        let till = treasury_of(holding);
        let keeps = rent_keeps();
        app.world_mut().spawn(Deed { holding, holder: 7 });
        app.world_mut()
            .resource_mut::<Purses>()
            .pay_in(till, 10 * keeps);
        app.world_mut()
            .resource_mut::<Rents>()
            .owed
            .insert(7, keeps - 1);
        let had = coins(&mut app, till);
        looked(&mut app, 3.5);
        for days in [4.5, 6.5] {
            looked(&mut app, days);
            assert_eq!(owed(&app), Some(keeps));
            assert_eq!(coins(&mut app, till), had - 1);
        }

        let holder = (PlayerId(7), Purse(50), Claim([7; 16]));
        let holder = app.world_mut().spawn(holder).id();
        app.update();
        app.update();
        assert_eq!((purse(&app, holder), owed(&app)), (50 + keeps, None));

        let day = rent().min(keeps);
        looked(&mut app, 7.5);
        app.update();
        app.update();
        assert_eq!(purse(&app, holder), 50 + keeps + day);
        assert_eq!(coins(&mut app, till), had - 1 - day);
    }

    /// Nor is what was kept under a higher limit added to or taken.
    #[test]
    fn no_run_of_days_keeps_more_than_the_most() {
        let holding = house();
        let deed = Deed { holding, holder: 7 };
        let till = treasury_of(holding);
        let keeps = rent_keeps();
        let mut purses = Purses::default();
        purses.pay_in(till, 10 * keeps);
        let had = purses.coins(till);
        let mut rents = Rents::default();
        for _ in 0..keeps / rent() + 3 {
            rents.settle_day(&[deed], &mut purses);
        }
        assert_eq!(rents.owed.get(&7), Some(&keeps));
        assert_eq!(purses.coins(till), had - keeps);

        rents.owed.insert(7, keeps + 1);
        rents.settle_day(&[deed], &mut purses);
        assert_eq!(rents.owed.get(&7), Some(&(keeps + 1)));
        assert_eq!(purses.coins(till), had - keeps);
    }

    #[test]
    fn a_keyless_holder_earns_no_rent() {
        let mut app = opened();
        let holding = house();
        let till = treasury_of(holding);
        app.world_mut().spawn(Deed { holding, holder: 9 });
        let body = app.world_mut().spawn((PlayerId(9), Purse(5))).id();
        let had = coins(&mut app, till);
        looked(&mut app, 3.5);
        looked(&mut app, 6.5);
        app.update();
        assert!(app.world().resource::<Rents>().owed.is_empty());
        assert_eq!((purse(&app, body), coins(&mut app, till)), (5, had));
    }

    #[test]
    fn a_holder_seen_with_a_key_earns_rent_once_gone() {
        let mut app = opened();
        app.world_mut().resource_mut::<Keyed>().0.clear();
        app.world_mut().spawn(Deed {
            holding: house(),
            holder: 7,
        });
        let body = app.world_mut().spawn((PlayerId(7), Claim([7; 16]))).id();
        looked(&mut app, 3.5);
        app.world_mut().despawn(body);
        looked(&mut app, 4.5);
        assert_eq!(owed(&app), Some(rent().min(rent_keeps())));
    }

    /// A backlog longer than `wages::SETTLES_AT_ONCE` is settled in one tick, so
    /// a deed bought meanwhile earns none of it.
    #[test]
    fn a_long_backlog_is_settled_on_one_look_of_the_deeds() {
        let mut app = opened();
        looked(&mut app, 3.5);
        looked(&mut app, 8.5);
        app.world_mut().spawn(Deed {
            holding: house(),
            holder: 7,
        });
        looked(&mut app, 8.6);
        assert_eq!(owed(&app), None);
        assert_eq!(app.world().resource::<Rents>().next, Some(8));
    }

    /// A deed bought or sold on the tick the day turns neither earns nor loses
    /// the day just closed.
    #[test]
    fn a_day_is_paid_to_whoever_held_the_deed_as_it_closed() {
        let tick = |app: &mut App, days: f64| {
            app.insert_resource(HeldHour(WorldTime::from_days(days)));
            app.world_mut().run_schedule(FixedFirst);
        };
        let mut app = opened();
        app.init_resource::<Now>()
            .add_systems(FixedFirst, crate::hours::advance);
        for _ in 0..LOOKS_EVERY {
            tick(&mut app, 3.99);
        }
        tick(&mut app, 4.01);
        let deed = app.world_mut().spawn(Deed {
            holding: house(),
            holder: 7,
        });
        let deed = deed.id();
        tick(&mut app, 4.02);
        assert_eq!(owed(&app), None, "bought after day 3 closed");

        tick(&mut app, 4.99);
        tick(&mut app, 5.01);
        app.world_mut().despawn(deed);
        tick(&mut app, 5.02);
        tick(&mut app, 6.5);
        assert_eq!(owed(&app), Some(rent().min(rent_keeps())), "day 4 alone");
    }

    /// A holder of a farm and a let house with a stall in it, away for a game
    /// day, comes back to both houses' rent and the stall's takings in their
    /// purse, and the farm's harvest in its barrels less the crop its hands
    /// were paid in.
    #[test]
    fn a_holder_away_a_day_comes_back_to_rent_takings_and_harvest() {
        let farm = homes::for_sale()
            .find(rareicon_world::farming::farms)
            .expect("a farm for sale");
        let house = homes::for_sale()
            .find(|house| !rareicon_world::farming::farms(house))
            .expect("a house that is no farm");
        let people = rareicon_world::villagers::villagers();
        let hands: Vec<_> = people
            .iter()
            .filter(|villager| villager.works_in == Some(farm.id))
            .collect();
        assert!(!hands.is_empty(), "a farm nobody works");

        let mut app = opened();
        app.init_resource::<crate::stow::Beds>()
            .add_plugins(crate::wages::WagesPlugin);
        let begun = WorldTime::from_days(3.5);
        let back = WorldTime::from_days(4.5);
        // The same stores with nobody paid: what a day spoils and eats alone.
        let mut unpaid = crate::stow::Beds::default();
        for beds in [
            &mut unpaid,
            &mut app.world_mut().resource_mut::<crate::stow::Beds>(),
        ] {
            beds.held(farm.id, 7);
            beds.held(house.id, 7);
            beds.ready(&farm, begun);
            for hand in &hands {
                let home = homes::house(hand.lives_in).expect("the hand's house");
                beds.ready(&home, begun);
            }
        }
        let crop = crate::wages::Harvest {
            beds: &mut unpaid,
            now: back,
        }
        .crops(&farm)[0];
        let reaped = unpaid.held_in(&farm, crop, back);
        let each = u64::from(rareicon_world::items::offer(crop).max(1));
        let mut paid = 0;
        let mut homed = BTreeMap::<u16, u16>::new();
        for hand in &hands {
            let wage = rareicon_world::villagers::wage(hand.npc);
            let day = u16::try_from(wage.div_ceil(each)).expect("a day's crop");
            paid += day;
            *homed.entry(hand.lives_in).or_default() += day;
        }
        for holding in [Holding::House(farm.id), Holding::House(house.id)] {
            app.world_mut().spawn(Deed { holding, holder: 7 });
        }
        let till = coins(&mut app, crate::wages::baked(farm.id));
        let bread = crate::takings::tests::bread();
        let stall = {
            let mut beds = app.world_mut().resource_mut::<crate::stow::Beds>();
            let stall = rareicon_world::items::item::MARKET_STALL;
            crate::takings::tests::stocked(&mut beds, (&house, 7), stall, (bread, 12), begun)
        };
        app.world_mut().spawn(stall);
        let away = |app: &mut App, days: f64| {
            app.insert_resource(Hours(WorldTime::from_days(days)));
            for _ in 0..LOOKS_EVERY {
                app.world_mut().run_schedule(FixedFirst);
                app.world_mut().run_schedule(FixedUpdate);
            }
        };
        away(&mut app, 3.5);
        away(&mut app, 4.5);

        let holder = (PlayerId(7), Purse(50), Claim([7; 16]));
        let holder = app.world_mut().spawn(holder).id();
        app.update();
        app.update();
        let beds = app.world().resource::<crate::stow::Beds>();
        let left = crate::takings::tests::left_in(beds, stall.vessel, bread);
        assert!(left < 12, "the stall sold nothing");
        let takings = u64::from(12 - left) * rareicon_world::takings::asks(bread);
        assert_eq!(
            purse(&app, holder),
            50 + (2 * rent()).min(rent_keeps()) + takings
        );
        let purses = app.world().resource::<Purses>();
        assert_eq!(
            purses.total() + purse(&app, holder) - 50,
            purses.minted(),
            "struck"
        );
        let mut beds = app.world_mut().resource_mut::<crate::stow::Beds>();
        assert_eq!(
            beds.held_in(&farm, crop, back),
            reaped - paid,
            "the harvest"
        );
        for (id, day) in homed {
            let home = homes::house(id).expect("a hand's house");
            let had = unpaid.held_in(&home, crop, back);
            assert_eq!(beds.held_in(&home, crop, back), had + day, "a hand's");
        }
        let payroll = app.world().resource::<crate::wages::Payroll>();
        for hand in hands {
            assert_eq!(payroll.owed(hand), Default::default(), "a hand unpaid");
        }
        assert_eq!(coins(&mut app, crate::wages::baked(farm.id)), till);
    }
}
