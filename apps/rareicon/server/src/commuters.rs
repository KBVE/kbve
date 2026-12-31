//! The people of the places at the capital's door who work in it
//! (`rareicon_world::commute`). Raised by the realm rather than by their
//! place, since a commuter is wherever the clock has them -- at home, on the
//! way or at a door in the capital -- and is seen in the capital whether or
//! not anybody is near their village. Their place, streamed, leaves them out.

use bevy::prelude::*;
use bevy_tasker::SpawnedTask;
use lightyear::prelude::RoomAllocator;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Position, Storey};
use rareicon_world::commute;
use rareicon_world::generated;
use rareicon_world::transport::trip::Stage;
use rareicon_world::villagers::Villager;

use crate::dormant::Dormant;
use crate::hours::Hours;
use crate::session::Fallen;
use crate::sight::Parish;
use crate::stow::Beds;
use crate::trips::{Errand, Travelling};
use crate::villagers::Lives;

/// A commuter's body, by the region of the place they live in.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commuter(pub IVec2);

/// Who commutes, counted on a worker: each place of the belt laid whole.
type Count = SpawnedTask<Vec<(IVec2, Vec<Villager>)>>;

/// The belt's commuters, counted once players come and again for a place
/// laid out anew at the tier it grew to.
#[derive(Resource, Default)]
struct Census {
    asked: bool,
    counting: Vec<Count>,
}

pub struct CommuterPlugin;

impl Plugin for CommuterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Census>()
            .add_message::<generated::Regrown>()
            .add_systems(Update, (count, recount, raise).chain())
            .add_systems(
                FixedUpdate,
                (set_out.in_set(crate::navigate::NavSet::Decide), keep_time),
            );
    }
}

fn count(mut census: ResMut<Census>, players: Query<(), With<PlayerId>>) {
    if census.asked || players.is_empty() {
        return;
    }
    census.asked = true;
    census.counting.push(bevy_tasker::spawn(async {
        commute::belt()
            .into_iter()
            .map(|region| (region, commute::of_region(region)))
            .collect()
    }));
}

/// A place of the belt laid out anew: its commuters go, and are counted
/// again from its new laying.
fn recount(
    mut commands: Commands,
    mut regrown: MessageReader<generated::Regrown>,
    mut census: ResMut<Census>,
    bodies: Query<(Entity, &Commuter)>,
) {
    let regions: Vec<IVec2> = regrown.read().map(|regrown| regrown.region).collect();
    if regions.is_empty() || !census.asked {
        return;
    }
    for (body, commuter) in &bodies {
        if regions.contains(&commuter.0) {
            commands.entity(body).despawn();
        }
    }
    census.counting.push(bevy_tasker::spawn(async move {
        regions
            .into_iter()
            .map(|region| (region, commute::of_region(region)))
            .collect()
    }));
}

fn raise(
    mut commands: Commands,
    mut census: ResMut<Census>,
    hours: Res<Hours>,
    beds: Option<Res<Beds>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    let mut counted = Vec::new();
    census.counting.retain_mut(|working| {
        match bevy::tasks::block_on(bevy::tasks::poll_once(working)) {
            Some(done) => {
                counted.extend(done);
                false
            }
            None => true,
        }
    });
    for (region, folk) in counted {
        for villager in &folk {
            if beds.as_ref().is_some_and(|beds| beds.has_left(villager)) {
                continue;
            }
            let body = crate::villagers::put_up_at(
                &mut commands,
                villager,
                villager.goal(hours.0),
                &mut parish,
                &mut allocator,
            );
            commands.entity(body).insert(Commuter(region));
        }
    }
}

/// Up, near somebody, and not yet on the way.
type Idle = (
    With<Commuter>,
    Without<Travelling>,
    Without<Dormant>,
    Without<Fallen>,
);

/// A commuter the clock has on the way is walked there as any traveller is,
/// ships and all, by the same journey the clock reads.
fn set_out(mut commands: Commands, hours: Res<Hours>, bodies: Query<(Entity, &Lives), Idle>) {
    for (body, lives) in &bodies {
        let Some((trip, to)) = commute::leg(&lives.0, hours.0) else {
            continue;
        };
        let travelling = Travelling::new(trip, to.storey, Errand::Commute);
        if !matches!(travelling.stage(hours.0), Stage::Arrived { .. }) {
            commands.entity(body).insert(travelling);
        }
    }
}

/// Asleep and not on a journey, which carries itself.
type Asleep = (With<Commuter>, With<Dormant>, Without<Travelling>);

/// Asleep, a commuter is kept where the clock has them, so the one on a ship
/// or at a door in the capital is woken by a player there.
fn keep_time(
    mut tick: Local<u32>,
    hours: Res<Hours>,
    mut bodies: Query<(&Lives, &mut Position, &mut Storey), Asleep>,
) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(mmorpg_net::TICK_HZ as u32) {
        return;
    }
    for (lives, mut at, mut storey) in &mut bodies {
        let spot = lives.0.goal(hours.0);
        if at.0.distance(spot.at) > 1.0 {
            at.0 = spot.at;
        }
        storey.set_if_neq(spot.storey);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::WorldTime;
    use rareicon_world::commute::Whereabouts;

    fn a_commuter() -> Villager {
        commute::belt()
            .into_iter()
            .flat_map(commute::of_region)
            .next()
            .expect("somebody in the belt commutes")
    }

    /// The first minute of a day they work that the clock has them as `want`.
    fn when(villager: &Villager, want: fn(&Whereabouts) -> bool) -> WorldTime {
        (0..12 * 24 * 60)
            .map(|minute| WorldTime::from_days(f64::from(minute) / (24.0 * 60.0)))
            .find(|now| want(&commute::whereabouts(villager, *now)))
            .expect("never so in twelve days")
    }

    fn app(now: WorldTime) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Hours(now))
            .add_systems(Update, (set_out, keep_time));
        app
    }

    fn body(app: &mut App, villager: &Villager, dormant: bool) -> Entity {
        let home = villager.home;
        let mut body = app.world_mut().spawn((
            Commuter(IVec2::ZERO),
            Lives(villager.clone()),
            Position(home.at),
            home.storey,
        ));
        if dormant {
            body.insert(Dormant);
        }
        body.id()
    }

    #[test]
    fn a_commuter_the_clock_has_on_the_way_is_a_traveller() {
        let villager = a_commuter();
        let now = when(&villager, |at| matches!(at, Whereabouts::Away(_)));
        let mut app = app(now);
        let body = body(&mut app, &villager, false);
        app.update();
        let travelling = app
            .world()
            .get::<Travelling>(body)
            .expect("set out on the clock's journey");
        assert_eq!(travelling.errand, Errand::Commute);
    }

    #[test]
    fn a_commuter_asleep_at_work_is_kept_at_their_door_in_the_capital() {
        let villager = a_commuter();
        let now = when(&villager, |at| matches!(at, Whereabouts::AtWork(_)));
        let mut app = app(now);
        let body = body(&mut app, &villager, true);
        for _ in 0..=mmorpg_net::TICK_HZ {
            app.update();
        }
        let door = villager.commute.expect("works somewhere");
        assert_eq!(app.world().get::<Position>(body).unwrap().0, door.at);
        assert!(app.world().get::<Travelling>(body).is_none());
    }

    #[test]
    fn the_belt_is_counted_and_raised_once_a_player_comes() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Hours(WorldTime::from_days(3.0)))
            .init_resource::<Parish>()
            .init_resource::<RoomAllocator>()
            .init_resource::<Census>()
            .add_message::<generated::Regrown>()
            .add_systems(Update, (count, recount, raise).chain());
        app.update();
        assert!(
            !app.world().resource::<Census>().asked,
            "counted for nobody"
        );
        app.world_mut().spawn(PlayerId(1));
        let raised = |app: &mut App| {
            app.world_mut()
                .query::<&Commuter>()
                .iter(app.world())
                .count()
        };
        crate::waits::answered("the belt's commuters", || {
            app.update();
            let census = app.world().resource::<Census>();
            (census.asked && census.counting.is_empty()).then_some(())
        });
        let expected: usize = commute::belt()
            .into_iter()
            .map(|region| commute::of_region(region).len())
            .sum();
        assert!(expected > 0);
        assert_eq!(raised(&mut app), expected);
    }

    #[test]
    fn a_commuter_at_home_is_not_sent_anywhere() {
        let villager = a_commuter();
        let now = when(&villager, |at| *at == Whereabouts::Home);
        let mut app = app(now);
        let body = body(&mut app, &villager, false);
        app.update();
        assert!(app.world().get::<Travelling>(body).is_none());
    }
}
