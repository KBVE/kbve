//! Who of a place at the capital's door works in the capital, and where they
//! are on the way: a schedule on the clock, the [`crate::transport::trip`]
//! there set out on at their `work` stop and the one back at the stop after.
//! Nothing is stored: who commutes is rolled off their place and number, and
//! where they are off the hour, so a commuter is where they should be the
//! moment anybody looks.

use bevy_math::IVec2;
use once_cell::race::OnceBox;

use crate::clock::{DAY_SECONDS, WorldTime};
use crate::estate::{self, Estate};
use crate::noise::{hash, unit};
use crate::settle_gen::Tier;
use crate::settlement::{RowId, SettlementRow};
use crate::structures::House;
use crate::transport::trip::{Stage, Trip};
use crate::villagers::{Doing, Spot, Villager, hearthside};

const PICK_SALT: IVec2 = IVec2::new(7129, 3307);
const WORK_SALT: IVec2 = IVec2::new(4021, 8663);

/// Where a commuter is at an hour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whereabouts {
    /// In their own place, going about their day there.
    Home,
    /// On the way, there or back.
    Away(Stage),
    /// In the capital, at the door they work at.
    AtWork(Spot),
}

/// The realm's capital.
pub fn capital() -> Option<&'static SettlementRow> {
    let id = crate::faction::faction(RowId::of(crate::sheet::REALM))?.capital?;
    crate::settlement::settlements()
        .iter()
        .find(|row| row.id == id)
}

/// The share of the households of a place of `tier` whose middle is `centre`
/// who work in the capital: its row's, thinning with distance to none at its
/// reach.
pub fn share(centre: IVec2, tier: Tier) -> f32 {
    let (share, reach) = tier.commute();
    if share <= 0.0 || reach <= 0 {
        return 0.0;
    }
    let Some(capital) = capital() else {
        return 0.0;
    };
    let away = (centre - (capital.origin + capital.extent / 2))
        .as_vec2()
        .length();
    share * (1.0 - away / reach as f32).max(0.0)
}

/// Whether the one numbered `nth` of the place laid for `region` is one of
/// the `share` who commute.
pub(crate) fn commutes(region: IVec2, nth: u16, share: f32) -> bool {
    share > 0.0
        && unit(hash(
            region * 31 + IVec2::new(i32::from(nth), 0) + PICK_SALT,
        )) < share
}

/// The door in the capital the one numbered `nth` of `region` works at.
pub(crate) fn workplace(region: IVec2, nth: u16) -> Option<Spot> {
    let all = workplaces();
    let roll = hash(region * 17 + IVec2::new(i32::from(nth), 0) + WORK_SALT);
    (!all.is_empty()).then(|| all[roll as usize % all.len()])
}

/// The doors of the capital's houses that offer something, as its row lays
/// them: where a commuter works. The rows', so a door bought and changed by
/// a player does not move everybody who works there.
pub fn workplaces() -> &'static [Spot] {
    static ALL: OnceBox<Vec<Spot>> = OnceBox::new();
    ALL.get_or_init(|| {
        let Some(capital) = capital() else {
            return Box::default();
        };
        Box::new(estate::scoped(Estate::rows(), || {
            crate::settlement::standing()
                .filter(|house| std::ptr::eq(house.settlement, capital))
                .filter(|house| !house.building.services.is_empty())
                .map(|house| {
                    hearthside(&House {
                        id: house.house,
                        corner: house.lot.corner,
                        plan: house.plan,
                    })
                })
                .collect()
        }))
    })
}

/// The way `villager` is on at `now`, there or back, and where it ends: the
/// day's journey to the capital from their `work` stop until the stop after
/// it, and the one home from then. `None` before they set out, on a day off,
/// or for somebody who does not commute.
pub fn leg(villager: &Villager, now: WorldTime) -> Option<(Trip, Spot)> {
    let work = villager.commute?;
    let day = villager.routine();
    let out = day.iter().position(|(_, doing)| *doing == Doing::Work)?;
    let today = now.days().floor();
    if !villager.rota().works(villager.nth, today as i64) {
        return None;
    }
    let lag = f64::from(crate::villagers::stagger(villager.nth));
    let at = |hour: f32| WorldTime {
        elapsed: (today + (f64::from(hour) + lag) / 24.0) * DAY_SECONDS,
    };
    let sets_out = at(day[out].0);
    let comes_back = at(day.get(out + 1).map_or(24.0, |(hour, _)| *hour));
    let way = |from: Spot, to: Spot, set_out: WorldTime| {
        let trip = Trip {
            from: from.at,
            to: to.at,
            set_out,
            pace: villager.speed,
        };
        (trip, to)
    };
    if now.elapsed < sets_out.elapsed {
        return None;
    }
    Some(match now.elapsed < comes_back.elapsed {
        true => way(villager.home, work, sets_out),
        false => way(work, villager.home, comes_back),
    })
}

/// Where `villager` is at `now`: at home unless it is a day they work in the
/// capital and they have set out, there or back, and not yet got home.
pub fn whereabouts(villager: &Villager, now: WorldTime) -> Whereabouts {
    let Some((trip, to)) = leg(villager, now) else {
        return Whereabouts::Home;
    };
    match trip.stage(&trip.plan(), now) {
        Stage::Arrived { .. } if Some(to) == villager.commute => Whereabouts::AtWork(to),
        Stage::Arrived { .. } => Whereabouts::Home,
        stage => Whereabouts::Away(stage),
    }
}

/// The regions whose generated place sends some of its people to work in the
/// capital.
pub fn belt() -> Vec<IVec2> {
    let Some(capital) = capital() else {
        return Vec::new();
    };
    let middle = capital.origin + capital.extent / 2;
    let most = Tier::ALL
        .iter()
        .map(|tier| tier.commute().1)
        .max()
        .unwrap_or(0);
    let regions = most / crate::settle::REGION + 1;
    let home = crate::settle::region_of(middle);
    (-regions..=regions)
        .flat_map(|x| (-regions..=regions).map(move |y| home + IVec2::new(x, y)))
        .filter(|region| {
            crate::generated::kept_site(*region)
                .is_some_and(|site| share(site.centre, site.tier) > 0.0)
        })
        .collect()
}

/// Those of the place laid for `region` who work in the capital: laid
/// whole, so a worker's job and not a frame's.
pub fn of_region(region: IVec2) -> Vec<Villager> {
    let Some(place) = crate::generated::place(region) else {
        return Vec::new();
    };
    place
        .people()
        .iter()
        .filter(|villager| villager.commute.is_some())
        .cloned()
        .collect()
}

/// Who is in a place at `now`, as against the `lives_there` who live in it:
/// less those of its `residents` the clock has away from home, the `afield`
/// gone on a journey, and with those of `visitors` it has at work there.
pub fn present<'a>(
    lives_there: u32,
    residents: impl IntoIterator<Item = &'a Villager>,
    visitors: impl IntoIterator<Item = &'a Villager>,
    afield: u32,
    now: WorldTime,
) -> u32 {
    let away = residents
        .into_iter()
        .filter(|villager| whereabouts(villager, now) != Whereabouts::Home)
        .count() as u32;
    let come = visitors
        .into_iter()
        .filter(|villager| matches!(whereabouts(villager, now), Whereabouts::AtWork(_)))
        .count() as u32;
    lives_there.saturating_sub(away + afield) + come
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generated places in the belt, nearest first.
    fn belt() -> Vec<crate::generated::Place> {
        let capital = capital().expect("the realm has a capital");
        let middle = capital.origin + capital.extent / 2;
        let home = crate::settle::region_of(middle);
        let mut near: Vec<(f32, IVec2)> = (-5..=5)
            .flat_map(|x| (-5..=5).map(move |y| home + IVec2::new(x, y)))
            .filter_map(|region| {
                let site = crate::settle_gen::site_of(region)?;
                (share(site.centre, site.tier) > 0.0)
                    .then(|| ((site.centre - middle).as_vec2().length(), region))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter()
            .filter_map(|(_, region)| crate::settle_gen::site_of(region))
            .map(|site| crate::generated::Place::lay(&site))
            .collect()
    }

    #[test]
    fn the_capital_has_doors_to_work_at() {
        assert!(!workplaces().is_empty());
    }

    #[test]
    fn a_place_further_out_sends_fewer_and_none_past_its_reach() {
        let capital = capital().expect("the realm has a capital");
        let middle = capital.origin + capital.extent / 2;
        let (_, reach) = Tier::Village.commute();
        let near = share(middle + IVec2::new(100, 0), Tier::Village);
        let far = share(middle + IVec2::new(300, 0), Tier::Village);
        assert!(near > far && far > 0.0, "{near} then {far}");
        assert_eq!(share(middle + IVec2::new(reach + 1, 0), Tier::Village), 0.0);
        assert_eq!(share(middle + IVec2::new(100, 0), Tier::Town), 0.0);
    }

    #[test]
    fn the_belt_round_the_capital_sends_some_of_its_people_in() {
        let commuters: Vec<Villager> = belt()
            .iter()
            .flat_map(|place| place.people().iter().cloned().collect::<Vec<_>>())
            .filter(|villager| villager.commute.is_some())
            .collect();
        assert!(!commuters.is_empty(), "nobody in the belt commutes");
        assert!(
            commuters.iter().all(
                |villager| villager.npc == crate::sheet::NpcId::of("commuter")
                    && villager.station.is_none()
            ),
            "a commuter that is not of the commuter row"
        );
    }

    /// Over a working day a commuter sets out, is on the way, works in the
    /// capital, comes back and is home, in that order and never otherwise.
    #[test]
    fn a_commuter_goes_in_and_comes_home_by_the_clock() {
        let villager = belt()
            .iter()
            .flat_map(|place| place.people().iter().cloned().collect::<Vec<_>>())
            .find(|villager| villager.commute.is_some())
            .expect("a commuter");
        let day = (0..12)
            .map(f64::from)
            .find(|day| villager.rota().works(villager.nth, *day as i64))
            .expect("a day worked");
        let mut seen = Vec::new();
        let mut minute = 0.0;
        while minute < 24.0 * 60.0 {
            let now = WorldTime {
                elapsed: day * DAY_SECONDS + minute * DAY_SECONDS / (24.0 * 60.0),
            };
            let kind = match whereabouts(&villager, now) {
                Whereabouts::Home => 0,
                Whereabouts::Away(_) => 1,
                Whereabouts::AtWork(spot) => {
                    assert_eq!(Some(spot), villager.commute);
                    assert_eq!(villager.goal(now), spot);
                    2
                }
            };
            if seen.last() != Some(&kind) {
                seen.push(kind);
            }
            minute += 1.0;
        }
        assert_eq!(seen, [0, 1, 2, 1, 0], "home, away, at work, away, home");
    }

    #[test]
    fn on_a_day_off_a_commuter_stays_home() {
        let villager = belt()
            .iter()
            .flat_map(|place| place.people().iter().cloned().collect::<Vec<_>>())
            .find(|villager| villager.commute.is_some())
            .expect("a commuter");
        let off = (0..12)
            .map(f64::from)
            .find(|day| !villager.rota().works(villager.nth, *day as i64))
            .expect("a day off");
        for hour in 0..24 {
            let now = WorldTime {
                elapsed: (off + f64::from(hour) / 24.0) * DAY_SECONDS,
            };
            assert_eq!(whereabouts(&villager, now), Whereabouts::Home);
        }
    }
    /// A belt commuter is where the clock has them whether their plan is kept
    /// or worked out afresh, every quarter hour of a day worked and a day off.
    #[test]
    fn a_kept_plan_puts_a_commuter_where_a_fresh_one_does() {
        let towers = crate::structures::all().count();
        let commuters: Vec<Villager> = belt()
            .iter()
            .flat_map(|place| place.people().iter().cloned().collect::<Vec<_>>())
            .filter(|villager| villager.commute.is_some())
            .take(24)
            .collect();
        assert!(!commuters.is_empty(), "nobody in the belt commutes");
        let mut away = 0;
        for villager in &commuters {
            let worked = (0..12)
                .find(|day| villager.rota().works(villager.nth, *day))
                .expect("a day worked");
            let off = (0..12)
                .find(|day| !villager.rota().works(villager.nth, *day))
                .expect("a day off");
            for day in [worked, off] {
                for quarter in 0..96 {
                    let now = WorldTime {
                        elapsed: (day as f64 + f64::from(quarter) / 96.0) * DAY_SECONDS,
                    };
                    let kept = whereabouts(villager, now);
                    let fresh = crate::transport::trip::READ_THROUGH.with(|through| {
                        let was = through.replace(true);
                        let fresh = whereabouts(villager, now);
                        through.set(was);
                        fresh
                    });
                    assert_eq!(kept, fresh, "{} at {now:?}", villager.nth);
                    assert_eq!(kept, whereabouts(villager, now), "asked again");
                    away += usize::from(matches!(kept, Whereabouts::Away(_)));
                }
            }
        }
        assert!(away > 0, "nobody was ever on the way");
        assert_eq!(
            crate::structures::all().count(),
            towers,
            "a tower was added"
        );
    }

    /// At noon on a day they work a commuter counts in the capital and not
    /// at home; at midnight the other way about.
    #[test]
    fn a_commuter_is_counted_where_the_clock_has_them() {
        let villager = belt()
            .iter()
            .flat_map(|place| place.people().iter().cloned().collect::<Vec<_>>())
            .find(|villager| villager.commute.is_some())
            .expect("a commuter");
        let day = (0..12)
            .map(f64::from)
            .find(|day| villager.rota().works(villager.nth, *day as i64))
            .expect("a day worked");
        let at = |hour: f64| WorldTime {
            elapsed: (day + hour / 24.0) * DAY_SECONDS,
        };
        let noon = at(12.0);
        assert!(matches!(
            whereabouts(&villager, noon),
            Whereabouts::AtWork(_)
        ));
        let both = std::slice::from_ref(&villager);
        assert_eq!(present(5, both, [], 0, noon), 4, "counted at home");
        assert_eq!(present(40, [], both, 0, noon), 41, "not counted at work");
        let night = at(1.0);
        assert_eq!(present(5, both, [], 0, night), 5);
        assert_eq!(present(40, [], both, 0, night), 40);
        assert_eq!(present(5, both, [], 2, night), 3, "the afield counted");
        assert_eq!(present(1, both, [], 3, noon), 0);
    }
}
