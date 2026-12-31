//! Each place's figures as of the last time it was looked over, kept while
//! it is streamed and as stale as it is once nobody is near.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;
use rareicon_world::WorldTime;
use rareicon_world::estate::{Stamp, Town};
use rareicon_world::figures::{Figures, Household, Thriving, Waning};
use rareicon_world::settle_gen::Tier;
use rareicon_world::structures::{House, HouseKey};
use rareicon_world::transport::trip::Trip;
use rareicon_world::villagers::{Spot, hearthside};

use crate::hours::Hours;
use crate::stow::Beds;

/// A household left `house`, or came to it: its bodies set out for `bound`,
/// or go if it left the realm, or are put up.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub house: HouseKey,
    pub back: bool,
    pub bound: Option<Spot>,
}

/// A household on its way from the house it left to an empty one in a
/// place that draws it.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    pub from: HouseKey,
    pub to: House,
    pub arrives: WorldTime,
}

/// Every household on its way, arriving by the clock whether or not anybody
/// is near either end.
#[derive(Resource, Default, Debug)]
pub struct Movers(pub Vec<Move>);

impl Movers {
    /// Whether a household is on its way to `house`.
    pub fn claims(&self, house: HouseKey) -> bool {
        self.0.iter().any(|on| on.to.key() == house)
    }

    /// Where the household leaving `from` goes: the nearest empty house
    /// nobody is bound for in a place that takes a household in, and when
    /// it gets there. None, and it leaves the realm, while no place does.
    pub(crate) fn bound_for(
        &mut self,
        from: &House,
        beds: &Beds,
        places: &Places,
        now: WorldTime,
    ) -> Option<Spot> {
        let home = hearthside(from);
        let to = beds
            .empty_houses()
            .filter(|(key, left)| {
                **key != from.key()
                    && !self.claims(**key)
                    && places.of(left.town).is_some_and(Figures::takes_in)
            })
            .map(|(_, left)| left.house)
            .min_by(|a, b| {
                let away = |house: &House| hearthside(house).at.distance_squared(home.at);
                away(a).total_cmp(&away(b))
            })?;
        let there = hearthside(&to);
        let trip = Trip {
            from: home.at,
            to: there.at,
            set_out: now,
            pace: rareicon_world::sheet::WALK_SPEED,
        };
        self.0.push(Move {
            from: from.key(),
            to,
            arrives: trip.plan().arrives(),
        });
        Some(there)
    }
}

/// Each place grown or shrunk since the last look told to every end, which
/// follows it in its own estate. One entity a place, its tier changed in
/// place: an end that joins late is told the tier it stands at now, never
/// the steps that got it there in an order of its own.
pub(crate) fn announce(mut commands: Commands, mut places: ResMut<Places>) {
    let growth = &mut places.1;
    for (region, tier) in std::mem::take(&mut growth.fresh) {
        let grew = rareicon_world::generated::Grew { region, tier };
        match growth.told.get(&region) {
            Some(told) => {
                commands.entity(*told).insert(grew);
            }
            None => {
                growth.told.insert(region, commands.spawn(grew).id());
            }
        }
    }
}

/// Each look's figures, the people there now reckoned once they are read.
pub(crate) fn count_present(
    mut read: Local<Option<WorldTime>>,
    hours: Res<Hours>,
    mut places: ResMut<Places>,
    journeys: Res<crate::trips::Journeys>,
    commuters: Query<(&crate::commuters::Commuter, &crate::villagers::Lives)>,
) {
    let latest =
        places
            .0
            .values()
            .map(|figures| figures.at)
            .reduce(|a, b| match a.elapsed >= b.elapsed {
                true => a,
                false => b,
            });
    if latest.is_none() || latest.map(|at| at.elapsed) == read.map(|at| at.elapsed) {
        return;
    }
    *read = latest;
    let commuters: Vec<(Town, &rareicon_world::villagers::Villager)> = commuters
        .iter()
        .map(|(commuter, lives)| (Town::Region(commuter.0), &lives.0))
        .collect();
    places
        .bypass_change_detection()
        .reckon_present(&commuters, journeys.away_from(), hours.0);
}

/// Each household whose journey is over moves into the house it went to.
pub(crate) fn arrive(
    hours: Res<Hours>,
    mut movers: ResMut<Movers>,
    mut beds: ResMut<Beds>,
    mut moved: MessageWriter<Moved>,
) {
    let now = hours.0;
    movers.0.retain(|on| {
        if on.arrives.elapsed > now.elapsed {
            return true;
        }
        beds.move_in(&on.to, now);
        moved.write(Moved {
            house: on.to.key(),
            back: true,
            bound: None,
        });
        false
    });
}

#[derive(Resource, Default, Debug)]
pub struct Places(pub HashMap<Town, Figures>, Growth);

/// How long each generated place has thrived, or a grown one waned, and the
/// tier each that grew stands at: what players' doings changed of the
/// world's places, kept as a delta over the tier its region was laid out at.
#[derive(Default, Debug)]
pub struct Growth {
    thriving: HashMap<bevy::math::IVec2, Thriving>,
    waning: HashMap<bevy::math::IVec2, Waning>,
    grown: HashMap<bevy::math::IVec2, Tier>,
    fresh: Vec<(bevy::math::IVec2, Tier)>,
    /// The site each that has thrived long enough would grow onto, looked
    /// for on a worker under the estate as it stood and read at a later look.
    looking: HashMap<bevy::math::IVec2, (Stamp, SpawnedTask<Option<Tier>>)>,
    told: HashMap<bevy::math::IVec2, Entity>,
}

#[cfg(feature = "sqlite")]
impl Places {
    /// What is kept of each region: only what differs from a place nothing
    /// has happened to.
    pub(crate) fn growth(
        &self,
    ) -> impl Iterator<Item = (bevy::math::IVec2, Option<Tier>, Thriving, Waning)> + '_ {
        let growth = &self.1;
        let regions: std::collections::BTreeSet<(i32, i32)> = growth
            .grown
            .keys()
            .chain(growth.thriving.keys())
            .chain(growth.waning.keys())
            .map(|region| (region.x, region.y))
            .collect();
        regions.into_iter().filter_map(|(x, y)| {
            let region = bevy::math::IVec2::new(x, y);
            let tier = growth.grown.get(&region).copied();
            let thriving = growth.thriving.get(&region).copied().unwrap_or_default();
            let waning = growth.waning.get(&region).copied().unwrap_or_default();
            let any =
                tier.is_some() || thriving != Thriving::default() || waning != Waning::default();
            any.then_some((region, tier, thriving, waning))
        })
    }

    /// Told as fresh, so every end hears of it: the estate must have it
    /// already, or following it works the site out on a tick.
    pub(crate) fn lay_back_growth(
        &mut self,
        region: bevy::math::IVec2,
        tier: Option<Tier>,
        thriving: Thriving,
        waning: Waning,
    ) {
        let growth = &mut self.1;
        if let Some(tier) = tier {
            growth.grown.insert(region, tier);
            growth.fresh.push((region, tier));
        }
        growth.thriving.insert(region, thriving);
        growth.waning.insert(region, waning);
    }
}

impl Places {
    /// Each town's figures read again off `households`.
    pub fn read(
        &mut self,
        households: impl IntoIterator<Item = (Town, impl IntoIterator<Item = Household>)>,
        now: WorldTime,
    ) {
        for (town, houses) in households {
            let figures = Figures::of(houses, now);
            self.0.insert(town, figures);
            if let Town::Region(region) = town {
                self.1.look(region, &figures);
            }
        }
    }

    /// The tier `region`'s place has grown to, if it has grown.
    pub fn grown(&self, region: bevy::math::IVec2) -> Option<Tier> {
        self.1.grown.get(&region).copied()
    }

    /// Each read town's watch: the posts its squads keep, less those whose
    /// keeper is still on their way to them.
    pub(crate) fn keep_watch(&mut self, journeys: &crate::trips::Journeys) {
        // The squads are routed on a worker at start, half a second of it:
        // a look before then counts the watch on the next.
        if !rareicon_world::warm::WATCH.settled() {
            return;
        }
        let mut posts: HashMap<rareicon_world::settlement::RowId, u16> = HashMap::new();
        for scout in rareicon_world::squad::squads() {
            *posts.entry(scout.town).or_default() += 1;
        }
        for (town, figures) in &mut self.0 {
            let Town::Row(id) = town else {
                continue;
            };
            figures.posts = posts.get(id).copied().unwrap_or(0);
            figures.watch = figures.posts.saturating_sub(journeys.on_the_way(*id));
        }
    }

    /// Each read town's people there now: commuters out of their own place
    /// and at work in the capital, and villagers away on a journey, by the
    /// clock.
    pub(crate) fn reckon_present(
        &mut self,
        commuters: &[(Town, &rareicon_world::villagers::Villager)],
        away_from: impl Iterator<Item = Town>,
        now: WorldTime,
    ) {
        let capital = rareicon_world::commute::capital().map(|capital| Town::Row(capital.id));
        let mut afield: HashMap<Town, u32> = HashMap::new();
        for town in away_from {
            *afield.entry(town).or_default() += 1;
        }
        for (town, figures) in &mut self.0 {
            let residents = commuters
                .iter()
                .filter(|(home, _)| home == town)
                .map(|(_, villager)| *villager);
            let visitors = commuters
                .iter()
                .filter(|_| Some(*town) == capital)
                .map(|(_, villager)| *villager);
            figures.present = rareicon_world::commute::present(
                figures.people,
                residents,
                visitors,
                afield.get(town).copied().unwrap_or(0),
                now,
            );
        }
    }

    pub fn of(&self, town: Town) -> Option<&Figures> {
        self.0.get(&town)
    }
}

impl Growth {
    /// A look at `region`'s figures: grown a tier once it has thrived long
    /// enough and has room to, and thriving over again from there; shrunk
    /// back a tier once it has waned long enough, never below the tier the
    /// world made it at.
    fn look(&mut self, region: bevy::math::IVec2, figures: &Figures) {
        if let Some(tier) = self.grown.get(&region).copied()
            && self.waning.entry(region).or_default().look(figures)
        {
            self.shrink(region, tier);
            return;
        }
        if !self.thriving.entry(region).or_default().look(figures) {
            self.looking.remove(&region);
            return;
        }
        let was = self.grown.get(&region).copied();
        let stamp = rareicon_world::estate::stamp();
        // A neighbour grown meanwhile may have taken the room.
        self.looking
            .retain(|at, (asked, _)| *at != region || *asked == stamp);
        let (_, looking) = self.looking.entry(region).or_insert_with(|| {
            let task = bevy_tasker::spawn(async move {
                let tier = match was {
                    Some(tier) => tier,
                    None => rareicon_world::generated::site_as_made(region)?.tier,
                };
                Some(rareicon_world::generated::room_to_grow(region, tier)?.tier)
            });
            (stamp, task)
        });
        let Some(room) = block_on(poll_once(looking)) else {
            return;
        };
        self.looking.remove(&region);
        self.thriving.remove(&region);
        if let Some(tier) = room {
            info!("the place at {region} grew to {tier:?}");
            self.grown.insert(region, tier);
            self.fresh.push((region, tier));
        }
    }

    fn shrink(&mut self, region: bevy::math::IVec2, tier: Tier) {
        self.waning.remove(&region);
        self.thriving.remove(&region);
        self.looking.remove(&region);
        let made = rareicon_world::generated::site_as_made(region).map(|site| site.tier);
        let Some(back) = tier.shrinks_into().max(made) else {
            return;
        };
        info!("the place at {region} shrank from {tier:?} to {back:?}");
        if Some(back) == made {
            self.grown.remove(&region);
        } else {
            self.grown.insert(region, back);
        }
        self.fresh.push((region, back));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::settlement::standing;

    fn houses_of(town: rareicon_world::settlement::RowId) -> Vec<House> {
        standing()
            .filter(|standing| standing.settlement.id == town)
            .filter_map(|standing| {
                rareicon_world::structures::houses().find(|house| house.id == standing.house)
            })
            .filter(|house| rareicon_world::make::eaters(house) > 0)
            .collect()
    }

    fn fed(at: WorldTime) -> Figures {
        Figures::of(
            [Household {
                eaters: 2,
                food: 100,
                hungry_days: 0.0,
                coins: 100,
            }],
            at,
        )
    }

    /// At noon on a day they work, a commuter is counted in the capital and
    /// not in their own place, and a villager away on a journey in neither.
    #[test]
    fn a_place_counts_who_is_there_now() {
        let (region, commuter) = rareicon_world::commute::belt()
            .into_iter()
            .find_map(|region| {
                rareicon_world::commute::of_region(region)
                    .into_iter()
                    .next()
                    .map(|villager| (region, villager))
            })
            .expect("somebody in the belt commutes");
        let day = (0..12)
            .map(f64::from)
            .find(|day| commuter.rota().works(commuter.nth, *day as i64))
            .expect("a day worked");
        let noon = WorldTime {
            elapsed: (day + 0.5) * rareicon_world::clock::DAY_SECONDS,
        };
        let capital = Town::Row(rareicon_world::commute::capital().expect("a capital").id);
        let home = Town::Region(region);
        let mut places = Places::default();
        places.0.insert(home, fed(noon));
        places.0.insert(capital, fed(noon));
        places.reckon_present(&[(home, &commuter)], [home].into_iter(), noon);
        assert_eq!(places.of(home).unwrap().people, 2);
        assert_eq!(
            places.of(home).unwrap().present,
            0,
            "one at work, one afield"
        );
        assert_eq!(places.of(capital).unwrap().present, 3);
    }

    /// A generated place full and fed for the charter's days grows a tier,
    /// on ground it has room on; one with a house to spare never does.
    #[test]
    fn a_place_that_thrives_long_enough_grows_a_tier() {
        let (region, tier) = (0..6)
            .flat_map(|y| (0..6).map(move |x| bevy::math::IVec2::new(x, y)))
            .find_map(|region| {
                let tier = rareicon_world::generated::kept_site(region)?.tier;
                rareicon_world::generated::room_to_grow(region, tier)?;
                Some((region, tier))
            })
            .expect("a place with room to grow");
        let after = rareicon_world::figures::grows_after_days();
        let each = rareicon_world::figures::takes_in_coins_each();
        let home = |eaters| Household {
            eaters,
            food: 100,
            hungry_days: 0.0,
            coins: each,
        };
        let town = Town::Region(region);
        let mut full = Places::default();
        let mut spare = Places::default();
        for day in [1.0, 1.0 + after / 2.0, 1.0 + after] {
            let now = WorldTime::from_days(day);
            assert_eq!(full.grown(region), None, "grew before its days were up");
            full.read([(town, vec![home(2), home(3)])], now);
            spare.read([(town, vec![home(2), home(0)])], now);
        }
        let last = WorldTime::from_days(1.0 + after);
        crate::waits::answered("room to grow", || {
            full.read([(town, vec![home(2), home(3)])], last);
            full.grown(region)
        });
        spare.read([(town, vec![home(2), home(0)])], last);
        assert_eq!(full.grown(region), tier.grows_into());
        assert_eq!(
            spare.grown(region),
            None,
            "grew with a house standing empty"
        );

        let mut app = App::new();
        app.insert_resource(full).add_systems(Update, announce);
        app.update();
        let told: Vec<rareicon_world::generated::Grew> = app
            .world_mut()
            .query::<&rareicon_world::generated::Grew>()
            .iter(app.world())
            .copied()
            .collect();
        let grew = rareicon_world::generated::Grew {
            region,
            tier: tier.grows_into().unwrap(),
        };
        assert_eq!(told, vec![grew]);
        app.update();
        let again = app
            .world_mut()
            .query::<&rareicon_world::generated::Grew>()
            .iter(app.world())
            .count();
        assert_eq!(again, 1, "told twice");

        // Emptied for the charter's days, it shrinks back to the tier the
        // world made it at, told on the same entity.
        let back = rareicon_world::figures::shrinks_after_days();
        let start = 2.0 + after;
        for day in [start, start + back / 2.0, start + back] {
            let mut places = app.world_mut().resource_mut::<Places>();
            assert_eq!(places.grown(region), tier.grows_into(), "shrank early");
            places.read(
                [(town, vec![home(2), home(0), home(0)])],
                WorldTime::from_days(day),
            );
        }
        assert_eq!(app.world().resource::<Places>().grown(region), None);
        app.update();
        let told: Vec<rareicon_world::generated::Grew> = app
            .world_mut()
            .query::<&rareicon_world::generated::Grew>()
            .iter(app.world())
            .copied()
            .collect();
        assert_eq!(told, vec![rareicon_world::generated::Grew { region, tier }]);
    }

    #[test]
    fn a_household_that_leaves_goes_to_a_place_that_draws_it_and_moves_in() {
        let mut towns = standing()
            .map(|standing| standing.settlement.id)
            .collect::<Vec<_>>();
        towns.dedup();
        let (from, to) = towns
            .iter()
            .flat_map(|a| towns.iter().map(move |b| (*a, *b)))
            .find(|(a, b)| a != b && !houses_of(*a).is_empty() && !houses_of(*b).is_empty())
            .expect("two peopled towns");
        let (leaving, empty) = (houses_of(from)[0], houses_of(to)[0]);
        let now = WorldTime::from_days(3.0);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Hours(now))
            .init_resource::<Beds>()
            .init_resource::<Movers>()
            .add_message::<Moved>()
            .add_systems(Update, arrive);
        let mut places = Places::default();
        places.0.insert(Town::Row(to), fed(now));
        app.world_mut()
            .resource_mut::<Beds>()
            .move_out(&empty, Town::Row(to), now);

        let mut movers = Movers::default();
        let bound = movers.bound_for(&leaving, app.world().resource::<Beds>(), &places, now);
        assert_eq!(bound, Some(hearthside(&empty)), "it went nowhere");
        assert!(movers.claims(empty.key()));
        let mut again = Movers::default();
        places.0.insert(Town::Row(to), Figures::of([], now));
        assert_eq!(
            again.bound_for(&leaving, app.world().resource::<Beds>(), &places, now),
            None,
            "bound for a place that draws nobody"
        );

        let arrives = movers.0[0].arrives;
        assert!(arrives.elapsed > now.elapsed, "there before it set out");
        app.insert_resource(movers);
        app.update();
        assert!(
            app.world()
                .resource::<Beds>()
                .left_since(empty.key())
                .is_some(),
            "moved in before it got there"
        );
        app.insert_resource(Hours(arrives));
        app.update();
        assert!(
            app.world()
                .resource::<Beds>()
                .left_since(empty.key())
                .is_none(),
            "never moved in"
        );
        assert!(app.world().resource::<Movers>().0.is_empty());
        let told = app
            .world_mut()
            .resource_mut::<bevy::ecs::message::Messages<Moved>>()
            .drain()
            .any(|moved| moved.house == empty.key() && moved.back);
        assert!(told, "its household was never put up");
    }
}
