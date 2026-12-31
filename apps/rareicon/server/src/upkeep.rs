//! A body that serves a place goes back to it for what it has spent: drinks
//! from a store, mending at a chapel or a barracks, a blade from the stores of
//! a trade that makes them. Never in the middle of anything -- a fight, a
//! band-mate on the ground -- but once its goal is its own again, so a scout
//! comes in off its beat after a fight, is seen to, and goes back out.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::dim2::{Position, Wearing};
use mmorpg_net::{Health, NpcId};
use rareicon_world::items::{Garb, Item, ItemKey, STARTING_DRINKS, Slot, Stack, garb_of, worn_by};
use rareicon_world::settlement::{Building, Offer, Services};
use rareicon_world::stock::{self, Stock};
use rareicon_world::structures::{House, house_at};
use rareicon_world::villagers::Spot;

use crate::conduct::{Conduct, Goal};
use crate::hours::Hours;
use crate::pack::Carrying;
use crate::session::{Fallen, Home};
use crate::stow::Beds;
use crate::vitals::Tended;
use rareicon_world::heal::Heals;

/// A body that goes back to its place for drinks and mending.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Keeps;

/// The building a body is going to, and what for.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    /// Where it is walked to: a building's door, or a bed in its infirmary.
    pub spot: Spot,
    /// The building's corner, which keys its store.
    corner: IVec2,
    /// What it is going for.
    offer: Offer,
    /// Whether it is put to bed there, rather than seen to at the door.
    abed: bool,
}

impl Bound {
    /// Whether it stays until it is mended, rather than leaving once seen to.
    pub(crate) fn stays(&self) -> bool {
        self.offer == Offer::Healing
    }

    #[cfg(test)]
    pub(crate) fn at_door(at: Vec2, offer: Offer) -> Self {
        Self {
            spot: Spot {
                at,
                storey: mmorpg_net::dim2::Storey::GROUND,
            },
            corner: IVec2::ZERO,
            offer,
            abed: false,
        }
    }
}

/// Every store's drinks, by its building's corner: kept here rather than on
/// the building, which goes when its place streams out and comes back full.
#[derive(Resource, Default)]
pub struct Stocks(HashMap<IVec2, Stock>);

#[cfg(feature = "sqlite")]
impl Stocks {
    pub(crate) fn all(&self) -> impl Iterator<Item = (IVec2, &Stock)> {
        self.0.iter().map(|(corner, stock)| (*corner, stock))
    }

    pub(crate) fn lay_back(&mut self, corner: IVec2, stock: Stock) {
        self.0.insert(corner, stock);
    }
}

impl Stocks {
    pub(crate) fn of(
        &mut self,
        corner: IVec2,
        now: rareicon_world::WorldTime,
        most: u16,
    ) -> &mut Stock {
        self.0
            .entry(corner)
            .or_insert_with(|| Stock::found(most, now))
    }
}

/// How near its door a body has to be to be seen to, in world pixels.
const SEEN_TO_WITHIN: f32 = rareicon_world::chunk::TILE_SIZE as f32 * 1.5;

/// Ticks between a body asking itself what it needs: a second, spread over
/// the bodies so they do not all ask on the same tick.
const ASKS_EVERY: u32 = mmorpg_net::TICK_HZ as u32;

pub struct UpkeepPlugin;

impl Plugin for UpkeepPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stocks>()
            .init_resource::<Beds>()
            .add_observer(give_heals)
            .add_systems(
                FixedUpdate,
                (
                    needs.before(crate::conduct::decide),
                    served.after(crate::conduct::act::act),
                ),
            );
    }
}

/// Every body heals others by what its row says it does, whoever it is: a
/// priest, a scout, a paladin, by the one tag.
fn give_heals(
    added: On<Add<mmorpg_net::NpcId>>,
    mut commands: Commands,
    ids: Query<&mmorpg_net::NpcId>,
) {
    let Ok(id) = ids.get(added.entity) else {
        return;
    };
    let heals = rareicon_world::sheet::NpcId(id.0).heals();
    if !heals.is_empty() {
        commands.entity(added.entity).insert(heals);
    }
}

/// Whether somebody who heals by hand stands in `building`.
fn staffed(building: &Building, healers: &Query<(&Position, &Heals)>) -> bool {
    let tile = rareicon_world::chunk::TILE_SIZE as f32;
    let low = building.corner.as_vec2() * tile;
    let high = (building.corner + building.size).as_vec2() * tile;
    healers.iter().any(|(at, heals)| {
        heals.contains(Heals::BY_HAND) && at.0.cmpge(low).all() && at.0.cmplt(high).all()
    })
}

/// Drinks in a bag.
fn drinks_in(bag: Option<&Carrying>) -> u16 {
    bag.map_or(0, |bag| {
        bag.0
            .slots
            .iter()
            .flatten()
            .filter(|stack| rareicon_world::items::mends(stack))
            .map(|stack| stack.count)
            .sum()
    })
}

/// What `npc`'s row has in the sword hand, where `wearing` has nothing there.
fn hand_short(npc: Option<&NpcId>, wearing: Option<&Wearing>) -> Option<Garb> {
    wearing.filter(|wearing| wearing.0.get(Slot::Sword).is_none())?;
    worn_by(rareicon_world::sheet::NpcId(npc?.0))
        .into_iter()
        .find(|garb| garb.slot == Slot::Sword)
}

/// What the trade of `house` makes that fills the hand `want` filled: a sword
/// for a sword, a wand for a wand.
fn makes_for(house: &House, want: Garb) -> Option<ItemKey> {
    let (_, recipe) = rareicon_world::make::workshop(house)?;
    recipe.makes.iter().copied().find(|made| {
        garb_of(*made).is_some_and(|garb| garb.slot == Slot::Sword && garb.casts() == want.casts())
    })
}

/// The nearest building to `from` whose stores hold what fills the hand `want`
/// filled, and its way in.
fn forge_for(
    buildings: &Query<(&Building, &Services)>,
    beds: &mut Beds,
    want: Garb,
    from: Vec2,
    now: rareicon_world::WorldTime,
) -> Option<(IVec2, Vec2)> {
    buildings
        .iter()
        .filter_map(|(building, _)| {
            let door = stock::way_in(
                building.id,
                building.corner,
                building.facing,
                building.style,
            )?;
            let away = door.distance(from);
            let house = house_at(door).filter(|_| away <= stock::GOES_WITHIN)?;
            let blade = makes_for(&house, want)?;
            (beds.held_in(&house, blade, now) > 0).then_some((building.corner, door, away))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(corner, door, _)| (corner, door))
}

/// A body short of something, about nothing else.
type Needy = (
    Entity,
    &'static Conduct,
    &'static Position,
    &'static Health,
    Option<&'static Carrying>,
    Option<&'static Home>,
    Option<&'static NpcId>,
    Option<&'static Wearing>,
);

/// A body that keeps, up, awake and bound for nowhere yet.
type Unbound = (
    With<Keeps>,
    Without<Bound>,
    Without<Fallen>,
    Without<mmorpg_net::dim2::Downed>,
    Without<crate::dormant::Dormant>,
);

/// Each body that keeps, idle and short of health, a blade or drinks, bound
/// for the nearest building of its place that has what it is short of.
#[allow(clippy::too_many_arguments)]
fn needs(
    mut commands: Commands,
    mut tick: Local<u32>,
    hours: Res<Hours>,
    mut stocks: ResMut<Stocks>,
    mut beds: ResMut<Beds>,
    bodies: Query<Needy, Unbound>,
    bound: Query<&Bound>,
    buildings: Query<(&Building, &Services)>,
) {
    *tick = tick.wrapping_add(1);
    // A bed is one wounded's: those already going to one, and those sent to
    // one this tick.
    let mut taken: Vec<Spot> = bound
        .iter()
        .filter(|bound| bound.abed)
        .map(|bound| bound.spot)
        .collect();
    for (body, conduct, at, health, bag, home, npc, wearing) in &bodies {
        if body.index_u32() % ASKS_EVERY != *tick % ASKS_EVERY || conduct.engaged() {
            continue;
        }
        let from = home.map_or(at.0, |home| home.0);
        let hurt = stock::wants_mending(u32::from(health.current), u32::from(health.max));
        if !hurt
            && let Some(want) = hand_short(npc, wearing)
            && let Some((corner, door)) = forge_for(&buildings, &mut beds, want, from, hours.0)
        {
            commands.entity(body).insert(Bound {
                spot: Spot {
                    at: door,
                    storey: mmorpg_net::dim2::Storey::GROUND,
                },
                corner,
                offer: Offer::Merchant,
                abed: false,
            });
            continue;
        }
        let offer = if hurt {
            Offer::Healing
        } else if drinks_in(bag) < STARTING_DRINKS && bag.is_some() {
            Offer::Storage
        } else {
            continue;
        };
        let nearest = buildings
            .iter()
            .filter(|(_, services)| stock::offers(&services.0, offer))
            .filter_map(|(building, services)| {
                let door = stock::way_in(
                    building.id,
                    building.corner,
                    building.facing,
                    building.style,
                )?;
                let away = door.distance(from);
                // Mended in a bed nobody else is going to, and at the door
                // where every bed is taken or there is none.
                let bed = match offer {
                    Offer::Healing => stock::sickbeds(
                        building.id,
                        building.corner,
                        building.facing,
                        building.style,
                    )
                    .into_iter()
                    .find(|bed| !taken.contains(bed)),
                    _ => None,
                };
                let spot = bed.unwrap_or(Spot {
                    at: door,
                    storey: mmorpg_net::dim2::Storey::GROUND,
                });
                (away <= stock::GOES_WITHIN).then_some((
                    building.corner,
                    spot,
                    away,
                    services,
                    bed.is_some(),
                ))
            })
            .filter(|(corner, _, _, services, _)| match offer {
                Offer::Storage => stock::holds(&services.0)
                    .is_some_and(|most| stocks.of(*corner, hours.0, most).now(most, hours.0) > 0),
                _ => true,
            })
            // A bed anywhere in reach before a door, then the nearest.
            .min_by(|a, b| b.4.cmp(&a.4).then(a.2.total_cmp(&b.2)));
        if let Some((corner, spot, _, _, abed)) = nearest {
            if abed {
                taken.push(spot);
            }
            commands.entity(body).insert(Bound {
                spot,
                corner,
                offer,
                abed,
            });
        }
    }
}

/// A body bound somewhere, as being seen to there changes it.
type Seen = (
    Entity,
    &'static Bound,
    &'static Conduct,
    &'static Position,
    Option<&'static mmorpg_net::dim2::Storey>,
    &'static Health,
    Option<&'static mut Carrying>,
    Option<&'static Tended>,
    Option<&'static NpcId>,
    Option<&'static mut Wearing>,
);

/// A body seen to where it was bound for: its hand filled out of a trade's
/// stores, its bag filled from the store as far as the store has, or
/// [`Tended`] there until whole -- mended by `vitals::mend`, the one rule
/// health comes back over time by -- and let go of the moment it leaves.
fn served(
    mut commands: Commands,
    hours: Res<Hours>,
    mut stocks: ResMut<Stocks>,
    mut beds: ResMut<Beds>,
    mut bodies: Query<Seen>,
    buildings: Query<(&Building, &Services)>,
    healers: Query<(&Position, &Heals)>,
) {
    for (body, bound, conduct, at, storey, health, bag, tended, npc, wearing) in &mut bodies {
        let there = conduct.goal == Goal::Visit(bound.spot.at)
            && at.0.distance(bound.spot.at) <= SEEN_TO_WITHIN
            && storey.is_none_or(|storey| *storey == bound.spot.storey);
        if !there {
            if tended.is_some() {
                commands.entity(body).remove::<Tended>();
            }
            continue;
        }
        match bound.offer {
            Offer::Healing => {
                if health.current < health.max {
                    // Faster where a priest is in.
                    let kept = buildings
                        .iter()
                        .find(|(building, _)| building.corner == bound.corner)
                        .is_some_and(|(building, _)| staffed(building, &healers));
                    let rate = Tended(
                        match bound.abed {
                            true => stock::MENDS_PER_SECOND,
                            false => stock::MENDS_PER_SECOND * stock::AT_THE_DOOR,
                        } * match kept {
                            true => rareicon_world::heal::STAFFED,
                            false => 1.0,
                        },
                    );
                    if tended != Some(&rate) {
                        commands.entity(body).insert(rate);
                    }
                    continue;
                }
                commands.entity(body).remove::<Tended>();
            }
            Offer::Merchant => {
                if let Some(mut wearing) = wearing
                    && let Some(want) = hand_short(npc, Some(&wearing))
                    && let Some(house) = house_at(bound.spot.at)
                    && let Some(Item::Garb(blade)) = makes_for(&house, want)
                        .and_then(|blade| beds.take_one(&house, blade, hours.0))
                {
                    wearing.0.put_on(blade, hours.0);
                }
            }
            _ => {
                let most = buildings
                    .iter()
                    .find(|(building, _)| building.corner == bound.corner)
                    .and_then(|(_, services)| stock::holds(&services.0));
                if let (Some(most), Some(mut bag)) = (most, bag) {
                    let short = STARTING_DRINKS.saturating_sub(drinks_in(Some(&bag)));
                    let given = stocks
                        .of(bound.corner, hours.0, most)
                        .take(short, most, hours.0);
                    for _ in 0..given {
                        bag.0
                            .take_in(Stack::new(Item::Thing(rareicon_world::items::DRINKS[0]), 1));
                    }
                }
            }
        }
        commands.entity(body).remove::<Bound>();
    }
}

#[cfg(test)]
mod tests {
    use mmorpg_net::dim2::{Storey, Velocity};
    use rareicon_world::estate::{LotRef, Style, Town};
    use rareicon_world::settlement::{BuildingRow, RowId, buildings};
    use rareicon_world::structures::Side;

    use super::*;
    use crate::conduct::{Acts, Style as Fights};
    use crate::route::Headway;

    /// A building of the first row offering `offer`, with its way in at `door`.
    fn raise(app: &mut App, offer: Offer, door: Vec2) {
        let row: &BuildingRow = buildings()
            .iter()
            .find(|row| {
                stock::offers(&row.services, offer)
                    && stock::way_in(row.id, IVec2::ZERO, Side::South, Style::ROW).is_some()
                    // Seen to at its door: a bed upstairs is in a house only
                    // the world raises.
                    && stock::sickbeds(row.id, IVec2::ZERO, Side::South, Style::ROW).is_empty()
            })
            .expect("a building offers it");
        let at = stock::way_in(row.id, IVec2::ZERO, Side::South, Style::ROW).unwrap();
        let tile = rareicon_world::chunk::world_to_tile;
        app.world_mut().spawn((
            Building {
                id: row.id,
                house: 0,
                lot: LotRef {
                    town: Town::Row(RowId::of("long-field-village")),
                    lot: 0,
                },
                corner: tile(door) - tile(at),
                size: IVec2::ONE,
                storeys: 1,
                facing: Side::South,
                style: Style::ROW,
            },
            Services(row.services.clone()),
        ));
    }

    /// A scout whose sword broke is bound for the nearest forge, and comes
    /// away with one out of its stores, which are the poorer. With a sword in
    /// hand, or at a forge with none left, it goes nowhere.
    #[test]
    fn a_scout_whose_sword_broke_goes_to_a_forge_and_comes_back_armed() {
        let mut beds = Beds::default();
        let at = rareicon_world::WorldTime::from_days(3.5);
        let (standing, house, blade) = rareicon_world::settlement::standing()
            .find_map(|standing| {
                let building = Building::of(&standing, Style::ROW);
                let door = stock::way_in(
                    building.id,
                    building.corner,
                    building.facing,
                    building.style,
                )?;
                let house = house_at(door)?;
                let sword = garb_of(rareicon_world::items::item::IRON_SWORD)?;
                let blade = makes_for(&house, sword)?;
                if beds.held_in(&house, blade, at) == 0 {
                    return None;
                }
                Some((standing, house, blade))
            })
            .expect("no forge in the world holds a sword");
        let building = Building::of(&standing, Style::ROW);
        let door = stock::way_in(
            building.id,
            building.corner,
            building.facing,
            building.style,
        )
        .unwrap();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Stocks>()
            .init_resource::<Beds>()
            .insert_resource(Hours(rareicon_world::WorldTime::from_days(3.5)))
            .add_systems(Update, (needs, served).chain());
        app.world_mut()
            .spawn((building, Services(standing.building.services.clone())));
        let row = rareicon_world::sheet::NpcId::of("goblin-scout");
        let body = app
            .world_mut()
            .spawn((
                Conduct::fighter(Fights::Close, 0.0, door, 0.0),
                Keeps,
                Position(door),
                Storey::GROUND,
                Health::full(1000),
                NpcId(row.0),
                Wearing(rareicon_world::items::Wardrobe::default()),
            ))
            .id();
        let now = app.world().resource::<Hours>().0;
        let had = app
            .world_mut()
            .resource_mut::<Beds>()
            .held_in(&house, blade, now);
        assert!(had > 0, "a forge is found with what it makes");
        for _ in 0..=ASKS_EVERY {
            app.update();
            if app.world().get::<Bound>(body).is_some() {
                break;
            }
        }
        let bound = *app.world().get::<Bound>(body).expect("it stayed put");
        assert_eq!(bound.spot.at, door);
        app.world_mut().get_mut::<Conduct>(body).unwrap().goal = Goal::Visit(door);
        app.update();
        assert!(app.world().get::<Bound>(body).is_none(), "never seen to");
        let worn = &app.world().get::<Wearing>(body).unwrap().0;
        assert!(worn.get(Slot::Sword).is_some(), "it came away bare");
        assert_eq!(
            app.world_mut()
                .resource_mut::<Beds>()
                .held_in(&house, blade, now),
            had - 1
        );
        for _ in 0..=ASKS_EVERY {
            app.update();
        }
        assert!(app.world().get::<Bound>(body).is_none(), "armed, and went");
    }

    /// A building is staffed while somebody who heals by hand stands in it,
    /// and not by one who heals some other way, nor one outside.
    #[test]
    fn a_building_is_staffed_by_a_healer_by_hand_inside_it() {
        let row = buildings()
            .iter()
            .find(|row| stock::offers(&row.services, Offer::Healing))
            .expect("a building heals");
        let building = Building {
            id: row.id,
            house: 0,
            lot: LotRef {
                town: Town::Row(RowId::of("long-field-village")),
                lot: 0,
            },
            corner: IVec2::new(10, 10),
            size: IVec2::new(4, 4),
            storeys: 1,
            facing: Side::South,
            style: Style::ROW,
        };
        let inside = Vec2::splat(12.0 * rareicon_world::chunk::TILE_SIZE as f32);
        let outside = Vec2::splat(20.0 * rareicon_world::chunk::TILE_SIZE as f32);
        for (at, heals, kept) in [
            (inside, Heals::BY_HAND, true),
            (inside, Heals::BY_ITEM, false),
            (outside, Heals::BY_HAND, false),
        ] {
            let mut world = World::new();
            world.spawn((Position(at), heals));
            let mut asked =
                bevy::ecs::system::SystemState::<Query<(&Position, &Heals)>>::new(&mut world);
            let healers = asked.get(&world).unwrap();
            assert_eq!(staffed(&building, &healers), kept, "{heals:?} at {at}");
        }
    }

    /// Hurt and with an empty bag, a body that keeps goes in to be mended,
    /// and then to the store for its drinks, and the store is the poorer.
    #[test]
    fn a_hurt_scout_is_mended_and_restocked() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<crate::near::Near>()
            .init_resource::<crate::conduct::Menaces>()
            .init_resource::<Stocks>()
            .init_resource::<Beds>()
            .add_message::<crate::combat::Landed>()
            .add_message::<crate::tools::Struck>()
            .insert_resource(Hours(rareicon_world::WorldTime::from_days(3.5)))
            .add_systems(
                FixedUpdate,
                (
                    needs,
                    crate::near::answer,
                    crate::near::gather,
                    crate::conduct::menaces,
                    crate::conduct::decide,
                    crate::conduct::act::act,
                    served,
                    crate::vitals::mend,
                )
                    .chain()
                    .in_set(crate::navigate::NavSet::Decide),
            )
            .add_plugins(crate::navigate::NavPlugin);
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        // Open ground, so the walks are the router's and not a cliff's.
        let here = (0..64)
            .map(|row| Vec2::new(200.0, 200.0 + row as f32 * 16.0))
            .find(|here| {
                [Vec2::new(64.0, 0.0), Vec2::new(-64.0, 0.0)]
                    .iter()
                    .all(|by| {
                        !rareicon_world::route::blocked(
                            *here,
                            *here + *by,
                            &rareicon_world::route::Unknown,
                        ) && rareicon_world::journey::waypoint(*here, *here + *by).is_none()
                    })
            })
            .expect("no open ground");
        raise(&mut app, Offer::Healing, here + Vec2::new(64.0, 0.0));
        raise(&mut app, Offer::Storage, here - Vec2::new(64.0, 0.0));
        let mut hurt = Health::full(1000);
        hurt.current = 300;
        let body = app
            .world_mut()
            .spawn((
                Conduct::fighter(Fights::Close, 0.0, here, 0.0),
                Acts,
                Keeps,
                Position(here),
                (Velocity(Vec2::ZERO), Storey::GROUND, Headway::default()),
                hurt,
                Carrying::default(),
            ))
            .id();

        let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
        for _ in 0..(40.0 / step) as usize {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.world_mut().run_schedule(FixedUpdate);
        }
        let world = app.world();
        let health = world.get::<Health>(body).unwrap();
        assert_eq!(health.current, health.max, "it was never mended");
        assert_eq!(
            drinks_in(world.get::<Carrying>(body)),
            STARTING_DRINKS,
            "it never restocked"
        );
        let now = world.resource::<Hours>().0;
        let mut stocks = world.resource::<Stocks>().0.clone();
        assert!(
            stocks
                .values_mut()
                .any(|stock| stock.now(stock::STORE_HOLDS, now) < stock::STORE_HOLDS),
            "the store gave its drinks for nothing"
        );
    }
}

#[cfg(test)]
mod in_the_world {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use lightyear::prelude::RoomPlugin;
    use lightyear::prelude::server::ServerPlugins;
    use mmorpg_net::dim2::{Driven, PlayerInput, Storey, Velocity};
    use mmorpg_net::{Outfit, PlayerId, PlayerName, TICK_HZ, dim2};
    use rareicon_world::settlement::RowId;

    use super::*;
    use crate::conduct::{Acts, Style as Fights};
    use crate::route::Headway;

    /// Hurt by Rareford's barracks, a body that keeps walks in at its door
    /// and up its stair to a bed in its infirmary, and is mended there.
    #[test]
    #[ignore = "raises the whole server, half a minute: cargo test -- --ignored"]
    fn a_hurt_scout_is_put_to_bed_in_the_barracks_infirmary() {
        let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(ServerPlugins {
                tick_duration: tick,
            })
            .add_plugins(RoomPlugin)
            .add_plugins(dim2::ProtocolPlugin)
            .add_plugins(crate::RareiconServer);
        app.finish();
        app.cleanup();
        app.update();

        let (door, beds) = app
            .world_mut()
            .query::<&Building>()
            .iter(app.world())
            .filter(|building| building.id == RowId::of("barracks"))
            .find_map(|building| {
                let door = stock::way_in(
                    building.id,
                    building.corner,
                    building.facing,
                    building.style,
                )?;
                let beds = stock::sickbeds(
                    building.id,
                    building.corner,
                    building.facing,
                    building.style,
                );
                (beds.len() >= 2).then_some((door, beds))
            })
            .expect("a barracks with an infirmary stands");
        let outside = door - Vec2::Y * rareicon_world::chunk::TILE_SIZE as f32 * 3.0;
        app.world_mut().spawn((
            PlayerId(9_001),
            PlayerName("watcher".into()),
            Outfit(0),
            Health::full(1000),
            Position(outside),
            (Velocity(Vec2::ZERO), Storey::GROUND),
            lightyear::input::native::prelude::ActionState::<PlayerInput>::default(),
            Driven,
        ));
        let mut hurt = Health::full(1000);
        hurt.current = 300;
        let mut wounded = || {
            app.world_mut()
                .spawn((
                    Conduct::fighter(Fights::Close, 0.0, outside, 0.0),
                    Acts,
                    Keeps,
                    Position(outside),
                    (Velocity(Vec2::ZERO), Storey::GROUND, Headway::default()),
                    hurt,
                    Home(outside),
                ))
                .id()
        };
        let (body, other) = (wounded(), wounded());

        let mut upstairs = false;
        let mut seen = Vec::new();
        for n in 0..(60 * u32::from(TICK_HZ)) {
            app.update();
            let world = app.world();
            let storey = *world.get::<Storey>(body).unwrap();
            let at = world.get::<Position>(body).unwrap().0;
            if let Some(bound) = world.get::<Bound>(body) {
                assert!(beds.contains(&bound.spot), "bound for {bound:?}, not a bed");
                upstairs |= storey == bound.spot.storey
                    && storey.0 > 0
                    && at.distance(bound.spot.at) <= SEEN_TO_WITHIN;
            }
            if let (Some(one), Some(two)) = (world.get::<Bound>(body), world.get::<Bound>(other)) {
                assert!(
                    one.abed && two.abed && one.spot != two.spot,
                    "two wounded share a bed, or one went without: {one:?} {two:?}"
                );
            }
            if n % 60 == 0 {
                seen.push((n, at, storey, world.get::<Bound>(body).copied()));
            }
            let health = world.get::<Health>(body).unwrap();
            if health.current == health.max {
                break;
            }
        }
        let health = app.world().get::<Health>(body).unwrap();
        assert!(
            upstairs,
            "never reached an infirmary bed {beds:?}: {seen:#?}"
        );
        assert_eq!(health.current, health.max, "never mended: {seen:#?}");
    }
}
