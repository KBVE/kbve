//! Merchants travelling between the cities, put under bodies only while a
//! player is near where the timetable has them.
//!
//! Where a caravan is, is `rareicon_world::transport::caravan`'s, off the
//! clock. This raises its merchant and porters where that says once somebody
//! comes near, walks them along it by the rule a traveller walks by -- to the
//! tower, aboard, off again -- and lets them go once nobody is.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Driven, Position, Storey, Velocity, Wearing};
use mmorpg_net::{Health, NpcId, Outfit, PlayerName};
use rareicon_world::items::Wardrobe;
use rareicon_world::transport::caravan::{Caravan, MEMBERS, caravans};
use rareicon_world::villagers::Spot;

use crate::hours::Hours;
use crate::navigate::{Asking, NavSet, Navigating};
use crate::route::Headway;
use crate::sight::{Parish, Standing, cell_of};
use crate::vitals::whole;

/// Sight cells from a player's own within which a caravan is raised, as
/// `dormant` keeps bodies awake: past the cells a client is sent, so nobody
/// sees one appear.
const RAISED_WITHIN: i32 = 2;

/// And past which, from every player, it is let go again: a cell further,
/// so one at the edge is not raised and dropped on alternate ticks.
const DROPPED_BEYOND: i32 = RAISED_WITHIN + 1;

/// World units a member may fall behind where the timetable has it before it
/// is put back there, out of anybody's sight past the edge it was raised at.
const STRAYED: f32 = 48.0 * rareicon_world::TILE_SIZE as f32;

/// Who leads a caravan.
const MERCHANT: &str = "merchant";
/// Who carries for one.
const PORTER: &str = "villager";

/// One of a caravan's bodies: which caravan, and its place in the line.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[require(Navigating)]
pub struct Caravanner {
    pub caravan: u16,
    pub slot: u8,
}

/// The bodies standing for each caravan that has any.
#[derive(Resource, Default)]
struct Raised(HashMap<u16, Vec<Entity>>);

pub struct CaravanPlugin;

impl Plugin for CaravanPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Raised>()
            .add_observer(replicate)
            .add_systems(
                FixedUpdate,
                (muster, journey)
                    .chain()
                    .in_set(NavSet::Decide)
                    .run_if(|| rareicon_world::warm::ROUTES.done()),
            );
    }
}

/// How far, in sight cells, the nearest player's cell is from `cell`.
fn nearest(players: &[IVec2], cell: IVec2) -> Option<i32> {
    players
        .iter()
        .map(|player| (*player - cell).abs().max_element())
        .min()
}

/// Raises the caravans somebody has come near and drops those nobody is near.
fn muster(
    mut commands: Commands,
    hours: Res<Hours>,
    mut raised: ResMut<Raised>,
    players: Query<&Standing, With<Driven>>,
    bodies: Query<&Position, With<Caravanner>>,
) {
    let players: Vec<IVec2> = players.iter().map(|standing| standing.0).collect();
    for caravan in caravans() {
        let (_, stage) = caravan.stage(hours.0);
        let there = cell_of(stage.at());
        match raised.0.get(&caravan.id) {
            None => {
                if nearest(&players, there).is_some_and(|away| away <= RAISED_WITHIN) {
                    let members = (0..MEMBERS)
                        .map(|slot| {
                            raise(
                                &mut commands,
                                caravan,
                                slot,
                                Spot {
                                    at: stage.at(),
                                    storey: stage.storey(),
                                },
                            )
                        })
                        .collect();
                    raised.0.insert(caravan.id, members);
                }
            }
            Some(members) => {
                let seen = |cell: IVec2| {
                    nearest(&players, cell).is_some_and(|away| away <= DROPPED_BEYOND)
                };
                let anybody_near = seen(there)
                    || members
                        .iter()
                        .filter_map(|member| bodies.get(*member).ok())
                        .any(|at| seen(cell_of(at.0)));
                if !anybody_near {
                    for member in members {
                        commands.entity(*member).despawn();
                    }
                    raised.0.remove(&caravan.id);
                }
            }
        }
    }
}

/// Sent to everybody in sight of its cell, as anybody is.
fn replicate(
    raised: On<Add<Caravanner>>,
    mut commands: Commands,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
    standing: Query<&Standing>,
) {
    let Ok(standing) = standing.get(raised.entity) else {
        return;
    };
    let room = parish.room(standing.0, &mut allocator);
    commands.entity(raised.entity).insert((
        Replicate::to_clients(NetworkTarget::All),
        Rooms::single(room),
        InterpolationTarget::to_clients(NetworkTarget::All),
    ));
}

fn raise(commands: &mut Commands, caravan: &Caravan, slot: u8, spot: Spot) -> Entity {
    let (row, name) = match slot {
        0 => (MERCHANT, "Travelling merchant"),
        _ => (PORTER, "Porter"),
    };
    let npc = rareicon_world::sheet::NpcId::of(row);
    let cell = cell_of(spot.at);
    let look = rareicon_world::noise::hash(IVec2::new(i32::from(caravan.id), i32::from(slot)))
        % crate::squads::LOOKS;
    commands
        .spawn((
            Caravanner {
                caravan: caravan.id,
                slot,
            },
            NpcId(npc.0),
            PlayerName(name.to_string()),
            Outfit(look as u8),
            Wearing(Wardrobe::of(rareicon_world::items::worn_by(npc))),
            Health::full(whole(npc)),
            Position(spot.at),
            (Velocity(Vec2::ZERO), spot.storey),
            Headway::default(),
            crate::walk::Paced::default(),
            Standing(cell),
        ))
        .id()
}

type Member = (
    &'static Caravanner,
    &'static mut Position,
    &'static mut Storey,
    &'static mut Navigating,
);

/// Asks for every raised caravan to be walked where its timetable has it: the
/// merchant as a traveller walks, the porters in its line on the ground and
/// beside it on a deck or a ship. One left far behind is put back.
fn journey(asking: Asking, mut members: Query<Member>) {
    let (now, tick) = (asking.now(), asking.tick());
    let leaders: HashMap<u16, Vec2> = members
        .iter()
        .filter(|(member, ..)| member.slot == 0)
        .map(|(member, at, ..)| (member.caravan, at.0))
        .collect();
    for (member, mut at, mut storey, mut navigating) in &mut members {
        let Some(caravan) = caravans().get(usize::from(member.caravan)) else {
            continue;
        };
        let (leg, stage) = caravan.stage(now);
        if at.0.distance(stage.at()) > STRAYED {
            at.0 = stage.at();
            *storey = stage.storey();
        }
        let aboard = *storey == Storey::ABOARD;
        let trip = caravan.trip(leg);
        let mut goal = crate::trips::spot_for(stage, trip.to, Storey::GROUND, (at.0, aboard), now);
        if member.slot > 0
            && goal.storey == Storey::GROUND
            && let Some(leader) = leaders.get(&member.caravan)
        {
            goal.at = rareicon_world::line::station(*leader, usize::from(member.slot));
        }
        navigating.ask(goal, caravan.pace, tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::WorldTime;

    fn a_realm(now: WorldTime) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(now))
            .init_resource::<Raised>()
            .add_plugins(crate::navigate::NavPlugin)
            .add_systems(
                FixedUpdate,
                (muster, journey).chain().in_set(NavSet::Decide),
            );
        app
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.05));
        app.world_mut().run_schedule(FixedFirst);
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    fn members(app: &mut App) -> Vec<(Caravanner, Vec2)> {
        app.world_mut()
            .query::<(&Caravanner, &Position)>()
            .iter(app.world())
            .map(|(member, at)| (*member, at.0))
            .collect()
    }

    /// Waiting on a tower's deck when its ship ties up, the merchant and its
    /// porters go aboard and are carried off on it once it casts off.
    #[test]
    fn a_caravan_boards_its_ship() {
        let (caravan, leg, ride) = caravans()
            .iter()
            .flat_map(|caravan| (2..6).map(move |leg| (caravan, leg)))
            .find_map(|(caravan, leg)| {
                let ride = caravan.plan(leg).rides().next()?;
                (ride.boards.elapsed - ride.at_tower.elapsed > 10.0).then_some((caravan, leg, ride))
            })
            .expect("no caravan waits at a tower for its ship");
        let mut now = WorldTime {
            elapsed: ride.boards.elapsed - 5.0,
        };
        assert!(matches!(
            caravan.stage(now),
            (at, rareicon_world::transport::trip::Stage::Waiting { .. }) if at == leg
        ));
        let mut app = a_realm(now);
        let tower = caravan.stage(now).1.at();
        let player = app
            .world_mut()
            .spawn((Driven, Standing(cell_of(tower))))
            .id();
        let casts_off =
            rareicon_world::transport::airship::call(ride.ship, ride.board, ride.boards)
                .expect("the ship calls where it is boarded")
                .casts_off;
        let until = casts_off.elapsed + 20.0;
        while now.elapsed < until {
            now.elapsed += 0.05;
            app.insert_resource(Hours(now));
            // Aboard with them, so they are not let go for want of anybody near.
            let riding = rareicon_world::transport::airship::deck(ride.ship, now).middle;
            app.world_mut()
                .entity_mut(player)
                .insert(Standing(cell_of(riding)));
            tick(&mut app);
        }
        let aboard: Vec<bool> = app
            .world_mut()
            .query::<(&Caravanner, &Position, &Storey)>()
            .iter(app.world())
            .filter(|(member, ..)| member.caravan == caravan.id)
            .map(|(_, at, storey)| {
                *storey == Storey::ABOARD
                    && rareicon_world::transport::airship::nearest(at.0, now) == Some(ride.ship)
            })
            .collect();
        assert_eq!(aboard.len(), usize::from(MEMBERS));
        assert!(
            rareicon_world::transport::airship::course(ride.ship, now)
                .docked
                .is_none(),
            "the ship never left"
        );
        assert!(aboard.iter().all(|on| *on), "left behind: {aboard:?}");
    }

    /// Nobody near, nobody raised; a player where the timetable has a caravan
    /// raises its merchant and porters there, and gone again, they go.
    #[test]
    fn a_caravan_stands_only_where_somebody_can_see_it() {
        let now = WorldTime::from_days(3.4);
        let mut app = a_realm(now);
        tick(&mut app);
        assert!(members(&mut app).is_empty(), "raised with nobody near");

        let caravan = caravans()[0];
        let there = caravan.stage(now).1.at();
        let player = app
            .world_mut()
            .spawn((Driven, Standing(cell_of(there))))
            .id();
        tick(&mut app);
        let raised = members(&mut app);
        assert_eq!(raised.len(), usize::from(MEMBERS));
        assert!(
            raised
                .iter()
                .all(|(member, _)| member.caravan == caravan.id)
        );
        assert!(raised.iter().all(|(_, at)| at.distance(there) < STRAYED));

        app.world_mut()
            .entity_mut(player)
            .insert(Standing(cell_of(there) + IVec2::splat(50)));
        tick(&mut app);
        assert!(members(&mut app).is_empty(), "kept with nobody near");
    }
}
