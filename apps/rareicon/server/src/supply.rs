//! An inn's food, a figure of its place and the clock, and the runner it
//! sends to the city for more when it runs low: one of its own household,
//! there and back by the trip's rule, home with what the city's houses had
//! to sell it. A city's own inn is brought its food by its place's porters.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::dim2::{Position, Storey};
use rareicon_world::settlement::{Building, Services};
use rareicon_world::stock::{self, LARDER_HOLDS, Larder};
use rareicon_world::transport::{airship, trip};

use crate::hours::Hours;
use crate::session::Fallen;
use crate::trips::{Afield, BEYOND, Errand, Journeys, Stocked, Travelling, Wayfarer, Who};
use crate::villagers::Lives;

/// Ticks between an inn looking in its larder.
const LOOKS_EVERY: u32 = mmorpg_net::TICK_HZ as u32 * 5;

/// Every inn's food, by its building's corner: kept here rather than on the
/// building, which goes when its place streams out.
#[derive(Resource, Default)]
pub struct Larders(HashMap<IVec2, Larder>);

#[cfg(feature = "sqlite")]
impl Larders {
    pub(crate) fn all(&self) -> impl Iterator<Item = (IVec2, &Larder)> {
        self.0.iter().map(|(corner, larder)| (*corner, larder))
    }

    pub(crate) fn lay_back(&mut self, corner: IVec2, larder: Larder) {
        self.0.insert(corner, larder);
    }
}

impl Larders {
    pub(crate) fn of(
        &mut self,
        corner: IVec2,
        most: u16,
        now: rareicon_world::WorldTime,
    ) -> &mut Larder {
        self.0
            .entry(corner)
            .or_insert_with(|| Larder::found(most, now))
    }
}

pub struct SupplyPlugin;

impl Plugin for SupplyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Larders>()
            .init_resource::<crate::stow::Beds>()
            .init_resource::<crate::purse::Purses>()
            .add_systems(FixedUpdate, (send_for_food, restock));
    }
}

/// A body of an inn's household that could go: home, up, and going nowhere.
type Idle = (Without<Travelling>, Without<Fallen>);

#[allow(clippy::too_many_arguments)]
fn send_for_food(
    mut commands: Commands,
    mut tick: Local<u32>,
    hours: Res<Hours>,
    mut larders: ResMut<Larders>,
    mut journeys: ResMut<Journeys>,
    hauls: Option<Res<crate::haul::Hauls>>,
    inns: Query<(&Building, &Services)>,
    household: Query<(Entity, &Lives, &Position, Has<crate::villagers::LivesIn>), Idle>,
    bodies: Query<&Lives>,
) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(LOOKS_EVERY) {
        return;
    }
    let now = hours.0;
    for (building, services) in &inns {
        let Some(most) = stock::larder(&services.0) else {
            continue;
        };
        let larder = larders
            .0
            .entry(building.corner)
            .or_insert_with(|| Larder::found(most, now));
        // Bread from the place's own bakery comes before a run to the city.
        let fed_here = hauls.as_ref().is_some_and(|hauls| {
            hauls
                .0
                .iter()
                .any(|haul| haul.to == crate::haul::Bound::Larder(building.corner))
        });
        if !larder.low(most, now) || journeys.fetching(building.corner) || fed_here {
            continue;
        }
        let Some(home) = building_middle(building) else {
            continue;
        };
        // A city's inn is brought its food by the city's own porters.
        if in_a_city(home) {
            continue;
        }
        let Some(city) = trip::muster(home, BEYOND) else {
            continue;
        };
        let runner = household.iter().find(|(_, lives, ..)| {
            lives.0.works_in == Some(building.house)
                && lives
                    .0
                    .station
                    .is_some_and(|spot| within(building, spot.at))
        });
        // One with no body, its inn never peopled for want of a player,
        // runs by the clock all the same.
        let runner = match runner {
            Some((body, lives, at, placed)) => Some((Some((body, placed)), lives.0.clone(), at.0)),
            None => rareicon_world::structures::house_at(home)
                .and_then(|house| rareicon_world::make::porter_of(&house))
                .filter(|hand| {
                    hand.station.is_some_and(|spot| within(building, spot.at))
                        && !bodies.iter().any(|lives| {
                            (lives.0.settlement, lives.0.nth) == (hand.settlement, hand.nth)
                        })
                })
                .map(|hand| (None, hand, home)),
        };
        let Some((body, runner, from)) = runner else {
            continue;
        };
        let Some(station) = runner.station else {
            continue;
        };
        let travelling = Travelling::new(
            trip::Trip {
                from,
                to: city,
                set_out: now,
                pace: runner.speed,
            },
            Storey::GROUND,
            Errand::Fetch {
                inn: building.corner,
                home: station,
                back: false,
            },
        );
        let who = Who::Dweller(runner.settlement, runner.nth);
        journeys.set_afield(
            who,
            travelling.clone(),
            Wayfarer::Dweller(runner, building.lot.town),
        );
        if let Some((body, placed)) = body {
            let mut sent = commands.entity(body);
            sent.insert(travelling);
            if placed {
                sent.remove::<crate::villagers::LivesIn>()
                    .insert(Afield(who));
            }
        }
    }
}

/// A runner home from the city: its inn's larder filled with what the
/// city's houses held of its meals, as much as it was short, paid for out of
/// the inn's till.
fn restock(
    mut stocked: MessageReader<Stocked>,
    hours: Res<Hours>,
    mut larders: ResMut<Larders>,
    mut beds: ResMut<crate::stow::Beds>,
    mut purses: ResMut<crate::purse::Purses>,
    inns: Query<(&Building, &Services)>,
) {
    let now = hours.0;
    for home in stocked.read() {
        let inn = inns
            .iter()
            .find(|(building, _)| building.corner == home.inn);
        let most = inn
            .and_then(|(_, services)| stock::larder(&services.0))
            .unwrap_or(LARDER_HOLDS);
        let Some(city) = inn
            .and_then(|(building, _)| building_middle(building))
            .and_then(|at| trip::muster(at, BEYOND))
        else {
            continue;
        };
        let markets: Vec<_> = rareicon_world::structures::houses()
            .filter(|house| house.origin().distance(city) <= BEYOND)
            .collect();
        let larder = larders
            .0
            .entry(home.inn)
            .or_insert_with(|| Larder::found(most, now));
        for meal in stock::meals() {
            for house in &markets {
                let short = (most as f64 - larder.now(now)).max(0.0) as u16;
                if short == 0 {
                    break;
                }
                let bought = beds.take_stacks(house, *meal, short, now);
                if bought.is_empty() {
                    continue;
                }
                let kept = larder.deliver_stacks(&bought, most, now);
                let mut kept_back = kept;
                for stack in bought {
                    let part = stack.count.min(kept_back);
                    kept_back -= part;
                    if part < stack.count {
                        beds.put_stack(
                            house,
                            rareicon_world::items::Stack {
                                count: stack.count - part,
                                ..stack
                            },
                        );
                    }
                }
                purses.pay(
                    crate::purse::Till::Shop(home.inn),
                    crate::purse::Till::House(house.key()),
                    u64::from(rareicon_world::items::offer(*meal)) * u64::from(kept),
                );
            }
        }
    }
}

fn building_middle(building: &Building) -> Option<Vec2> {
    let tile = rareicon_world::TILE_SIZE as f32;
    Some((building.corner.as_vec2() + building.size.as_vec2() / 2.0) * tile)
}

fn within(building: &Building, at: Vec2) -> bool {
    let tile = rareicon_world::TILE_SIZE as f32;
    let low = building.corner.as_vec2() * tile;
    let high = (building.corner + building.size).as_vec2() * tile;
    at.cmpge(low).all() && at.cmplt(high).all()
}

fn in_a_city(at: Vec2) -> bool {
    rareicon_world::structures::all()
        .enumerate()
        .any(|(dock, tower)| tower.stands.distance(at) <= BEYOND && airship::is_city(dock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::Velocity;
    use rareicon_world::WorldTime;
    use rareicon_world::estate::{LotRef, Style, Town};
    use rareicon_world::settlement::{RowId, buildings};
    use rareicon_world::structures::{House, Side};
    use rareicon_world::villagers::{Spot, villagers};

    use crate::route::Headway;

    const TILE: f32 = rareicon_world::TILE_SIZE as f32;

    /// A town's tower with no city within reach of it.
    fn a_town_far_from_any_city() -> Vec2 {
        let towers: Vec<(usize, Vec2)> = rareicon_world::structures::all()
            .enumerate()
            .map(|(dock, tower)| (dock, tower.stands))
            .collect();
        towers
            .iter()
            .find(|(dock, at)| {
                !airship::is_city(*dock)
                    && towers.iter().all(|(other, there)| {
                        !airship::is_city(*other) || there.distance(*at) > 2.0 * BEYOND
                    })
            })
            .map(|(_, at)| *at)
            .expect("a town far from the cities")
    }

    fn building_middle_of(corner: IVec2) -> Option<Vec2> {
        Some((corner.as_vec2() + Vec2::splat(3.0)) * TILE)
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.05));
        app.world_mut().run_schedule(FixedUpdate);
    }

    /// An inn eaten low sends one of its household to the city; home again,
    /// its larder holds what a house of the city had to sell it, taken out
    /// of that house, and nobody is fetching.
    #[test]
    fn an_inn_low_on_food_sends_to_the_city_and_is_filled_from_its_houses() {
        let row = buildings()
            .iter()
            .find(|row| stock::larder(&row.services).is_some())
            .expect("an inn row");
        let most = stock::larder(&row.services).unwrap();
        let town = a_town_far_from_any_city() + Vec2::splat(20.0 * TILE);
        let corner = rareicon_world::chunk::world_to_tile(town);
        let now = WorldTime::from_days(3.5);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(now))
            .add_plugins((
                crate::trips::TripPlugin,
                SupplyPlugin,
                crate::navigate::NavPlugin,
            ));
        app.world_mut().spawn((
            Building {
                id: row.id,
                house: 7,
                lot: LotRef {
                    town: Town::Row(RowId::of("long-field-village")),
                    lot: 0,
                },
                corner,
                size: IVec2::new(6, 6),
                storeys: 1,
                facing: Side::South,
                style: Style::ROW,
            },
            Services(row.services.clone()),
        ));
        let station = Spot {
            at: (corner.as_vec2() + Vec2::splat(3.0)) * TILE,
            storey: Storey::GROUND,
        };
        let mut keeper = villagers()[0].clone();
        keeper.works_in = Some(7);
        keeper.station = Some(station);
        let body = app
            .world_mut()
            .spawn((
                Lives(keeper),
                Position(station.at),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ))
            .id();
        app.world_mut()
            .resource_mut::<Larders>()
            .0
            .insert(corner, Larder::full(most, WorldTime::from_days(2.0)));
        for _ in 0..LOOKS_EVERY {
            tick(&mut app);
        }
        let out = app
            .world()
            .get::<Travelling>(body)
            .expect("sent to the city")
            .clone();
        assert!(app.world().resource::<Journeys>().fetching(corner));

        let there = out.stage(WorldTime { elapsed: 1e12 }).at();
        app.world_mut().get_mut::<Position>(body).unwrap().0 = there;
        app.insert_resource(Hours(WorldTime {
            elapsed: out.arrives().elapsed + 1.0,
        }));
        tick(&mut app);
        let back = app
            .world()
            .get::<Travelling>(body)
            .expect("on its way home")
            .clone();
        assert!(matches!(back.errand, Errand::Fetch { back: true, .. }));

        let markets: Vec<House> = building_middle_of(corner)
            .and_then(|at| trip::muster(at, BEYOND))
            .map(|city| {
                rareicon_world::structures::houses()
                    .filter(|house| house.origin().distance(city) <= BEYOND)
                    .collect()
            })
            .unwrap_or_default();
        let in_the_city = |app: &mut App, at: WorldTime| -> u32 {
            let mut beds = app.world_mut().resource_mut::<crate::stow::Beds>();
            markets
                .iter()
                .flat_map(|house| stock::meals().iter().map(move |meal| (house, *meal)))
                .map(|(house, meal)| u32::from(beds.held_in(house, meal, at)))
                .sum()
        };
        app.world_mut().get_mut::<Position>(body).unwrap().0 = station.at;
        let home = WorldTime {
            elapsed: back.arrives().elapsed + 1.0,
        };
        app.insert_resource(Hours(home));
        let before = in_the_city(&mut app, home);
        assert!(before > 0, "nothing to eat in the city");
        tick(&mut app);
        tick(&mut app);
        assert!(app.world().get::<Travelling>(body).is_none());
        assert!(!app.world().resource::<Journeys>().fetching(corner));
        let mut larder = app.world().resource::<Larders>().0[&corner].clone();
        let brought = larder.now(home) as u32;
        assert!(brought > 0, "came home with nothing");
        assert_eq!(
            before - in_the_city(&mut app, home),
            brought,
            "came home with more than the city sold"
        );
    }

    /// An inn no player has come to, nobody of it raised, still sends to
    /// the city when it runs low and is filled when its runner would be
    /// home, by the clock.
    #[test]
    fn an_inn_never_peopled_is_stocked_by_the_clock() {
        let (building, services) = rareicon_world::settlement::standing()
            .filter_map(|at| {
                let services = Services(at.building.services.clone());
                stock::larder(&services.0)?;
                let building = Building {
                    id: at.building.id,
                    house: at.house,
                    lot: at.at,
                    corner: at.lot.corner,
                    size: at.plan.size(),
                    storeys: 1,
                    facing: Side::South,
                    style: Style::ROW,
                };
                let home = building_middle(&building)?;
                let house = rareicon_world::structures::house_at(home)?;
                let hand = rareicon_world::make::porter_of(&house)?;
                (hand.station.is_some_and(|spot| within(&building, spot.at))
                    && !in_a_city(home)
                    && trip::muster(home, BEYOND).is_some())
                .then_some((building, services))
            })
            .next()
            .expect("an inn out of the cities with a keeper");
        let most = stock::larder(&services.0).unwrap();
        let corner = building.corner;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(WorldTime::from_days(3.5)))
            .add_plugins((
                crate::trips::TripPlugin,
                SupplyPlugin,
                crate::navigate::NavPlugin,
            ));
        app.world_mut().spawn((building, services));
        app.world_mut()
            .resource_mut::<Larders>()
            .0
            .insert(corner, Larder::full(most, WorldTime::from_days(2.0)));
        for _ in 0..LOOKS_EVERY {
            tick(&mut app);
        }
        assert!(
            app.world().resource::<Journeys>().fetching(corner),
            "never sent"
        );

        let home = WorldTime::from_days(5.0);
        app.insert_resource(Hours(home));
        for _ in 0..=mmorpg_net::TICK_HZ {
            tick(&mut app);
        }
        assert!(
            !app.world().resource::<Journeys>().fetching(corner),
            "never home"
        );
        let mut larder = app.world().resource::<Larders>().0[&corner].clone();
        assert!(larder.now(home) > 0.0, "came home with nothing");
    }
}
