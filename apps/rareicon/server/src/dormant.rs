//! Towns nobody is near stop walking. Scouts, troopers and villagers keep a
//! place worked out from the clock alone, so far from every player they sleep
//! and, woken, are put where their walk would have brought them. A body its
//! conduct has busy is never put to sleep, nor a town a raid is bound for.

use bevy::ecs::query::QueryItem;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use mmorpg_net::dim2::{Driven, Position, Soldier, Storey, Velocity};
use rareicon_world::villagers::Spot;

use crate::airdrop::Trooper;
use crate::conduct::Conduct;
use crate::hours::Hours;
use crate::sight::Standing;
use crate::squads::Posted;
use crate::view::Looking;
use crate::villagers::Dweller;

/// Asleep: no beat, no errand and no deciding until a player comes near.
#[derive(Component, Debug)]
pub struct Dormant;

/// Sight cells from a player's own out to which bodies are kept awake: the
/// nine a client is sent and a ring past them, so nobody is seen waking.
const REACH: i32 = 2;

/// Sleepers woken a tick, nearest a player first, so a town coming into reach
/// wakes over several ticks rather than in one.
const WAKES_PER_TICK: usize = 32;

pub struct DormantPlugin;

impl Plugin for DormantPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Awake>()
            .add_systems(FixedUpdate, doze.before(crate::near::NearSet));
    }
}

/// Every cell some player keeps awake, the cells they stand in or look at, and
/// the sleepers in reach still to be woken.
#[derive(Resource, Default)]
struct Awake {
    cells: HashSet<IVec2>,
    eyes: Vec<IVec2>,
    queue: HashSet<Entity>,
    laid: bool,
    /// Where the raid is bound that the cells were last laid for.
    raided: Option<Vec2>,
}

/// Only what keeps a place by the clock: a scout, a trooper and a villager. A
/// soldier is a scout on a march, which no clock has: woken, it would be put
/// at the end of the walk.
type Sleeps = (
    Or<(With<Posted>, With<Trooper>, With<Dweller>)>,
    Without<Soldier>,
);

/// Where a body waking is put, and its conduct told.
type Waking = (
    Option<&'static crate::trips::Travelling>,
    Option<&'static Posted>,
    Option<&'static Trooper>,
    Option<&'static crate::villagers::Lives>,
    &'static mut Position,
    Option<&'static mut Velocity>,
    Option<&'static mut Storey>,
    Option<&'static mut Conduct>,
);

/// A sleeper's cell, whether it is asleep, and what waking it takes.
type Sleeper = (Entity, Ref<'static, Standing>, Has<Dormant>, Waking);

/// A player that came into a new cell, or newly became one.
type MovedPlayer = (With<Driven>, Or<(Changed<Standing>, Added<Driven>)>);

/// Where the players are and what they look at, and whether any of it moved
/// cell or stopped being one.
#[derive(SystemParam)]
struct Players<'w, 's> {
    standing: Query<'w, 's, &'static Standing, With<Driven>>,
    moved: Query<'w, 's, (), MovedPlayer>,
    gone: RemovedComponents<'w, 's, Driven>,
    views: Query<'w, 's, &'static Looking>,
    looked: Query<'w, 's, (), Changed<Looking>>,
}

/// Asked of every sleeper only when a player has changed cell, and otherwise
/// only of one that has.
fn doze(
    mut commands: Commands,
    hours: Res<Hours>,
    mut awake: ResMut<Awake>,
    mut players: Players,
    raid: Option<Res<crate::raid::Raid>>,
    mut sleepers: Query<Sleeper, Sleeps>,
) {
    let raided = raid.map(|raid| raid.spot);
    let again = !awake.laid
        || awake.raided != raided
        || !players.moved.is_empty()
        || !players.looked.is_empty()
        || players.gone.read().count() > 0;
    let Awake {
        cells,
        eyes,
        queue,
        laid,
        raided: laid_for,
    } = &mut *awake;
    if again {
        cells.clear();
        eyes.clear();
        let seen = players.views.iter().map(|looking| looking.cell);
        eyes.extend(
            players
                .standing
                .iter()
                .map(|standing| standing.0)
                .chain(seen)
                .chain(raided.map(crate::sight::cell_of)),
        );
        for &cell in eyes.iter() {
            for y in -REACH..=REACH {
                for x in -REACH..=REACH {
                    cells.insert(cell + IVec2::new(x, y));
                }
            }
        }
        *laid = true;
        *laid_for = raided;
    }
    for (body, standing, dormant, waking) in &sleepers {
        if !again && !standing.is_changed() {
            continue;
        }
        let near = cells.contains(&standing.0);
        let busy = waking.7.as_ref().is_some_and(|conduct| conduct.engaged());
        match (dormant, near) {
            (false, false) if !busy => {
                commands.entity(body).insert(Dormant);
            }
            (true, true) => {
                queue.insert(body);
            }
            _ => {}
        }
    }
    let mut due = Vec::new();
    queue.retain(|&body| {
        let Ok((_, standing, true, _)) = sleepers.get(body) else {
            return false;
        };
        let nearest = eyes
            .iter()
            .map(|eye| eye.distance_squared(standing.0))
            .min();
        match nearest {
            Some(nearest) if cells.contains(&standing.0) => {
                due.push((nearest, body));
                true
            }
            _ => false,
        }
    });
    due.sort_unstable();
    for (_, body) in due.into_iter().take(WAKES_PER_TICK) {
        queue.remove(&body);
        if let Ok((.., waking)) = sleepers.get_mut(body) {
            commands.entity(body).remove::<Dormant>();
            wake(waking, hours.0);
        }
    }
}

/// Put where the clock has it: a traveller where its journey has got to, a
/// scout on its beat, a trooper at its post, a villager wherever the hour
/// sends them.
fn wake(
    (travelling, posted, trooper, dweller, mut at, velocity, storey, conduct): QueryItem<
        '_,
        '_,
        Waking,
    >,
    now: rareicon_world::WorldTime,
) {
    let spot: Option<Spot> = match (travelling, posted, trooper, dweller) {
        (Some(travelling), ..) => Some(travelling.spot(now)),
        (_, Some(posted), ..) => Some(posted.0.goal(now)),
        (_, _, Some(trooper), _) => Some(trooper.0.post),
        (_, _, _, Some(lives)) => Some(lives.0.goal(now)),
        _ => None,
    };
    let Some(spot) = spot else {
        return;
    };
    at.0 = spot.at;
    if let Some(mut storey) = storey {
        storey.set_if_neq(spot.storey);
    }
    if let Some(mut velocity) = velocity {
        velocity.set_if_neq(Velocity(Vec2::ZERO));
    }
    if let Some(mut conduct) = conduct {
        conduct.post = spot.at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Hours>()
            .init_resource::<Awake>()
            .add_systems(Update, doze);
        app
    }

    fn scout() -> rareicon_world::squad::Scout {
        rareicon_world::squad::squads()
            .into_iter()
            .next()
            .expect("some town has a squad")
    }

    /// Woken, a marching soldier would be put at the end of its walk.
    #[test]
    fn a_soldier_far_from_everybody_stays_up() {
        let mut app = field();
        app.world_mut()
            .spawn((Driven, Standing(IVec2::new(1_000, 1_000))));
        let scout = scout();
        let post = scout.post.at;
        let body = app
            .world_mut()
            .spawn((
                Posted(scout),
                Soldier { side: 0, squad: 0 },
                Position(post),
                Standing(crate::sight::cell_of(post)),
            ))
            .id();
        app.update();
        app.world_mut().flush();
        assert!(app.world().get::<Dormant>(body).is_none());
    }

    /// An outrider is sent furthest from everybody, and asleep its side would
    /// see nothing by it.
    #[test]
    fn an_outrider_far_from_everybody_stays_up() {
        let mut app = field();
        app.world_mut()
            .spawn((Driven, Standing(IVec2::new(1_000, 1_000))));
        let scout = scout();
        let post = scout.post.at;
        let squad = rareicon_world::array::squads() - 1;
        assert!(rareicon_world::array::rides_out(squad));
        let body = app
            .world_mut()
            .spawn((
                Posted(scout),
                Soldier { side: 0, squad },
                crate::war::Outrider,
                Position(post),
                Standing(crate::sight::cell_of(post)),
            ))
            .id();
        app.update();
        app.world_mut().flush();
        assert!(app.world().get::<Dormant>(body).is_none());
    }

    /// What a commander looks at is up and about, though no body is near it.
    #[test]
    fn a_view_keeps_awake_what_it_looks_at() {
        let mut app = field();
        app.world_mut()
            .spawn((Driven, Standing(IVec2::new(1_000, 1_000))));
        let scout = scout();
        let post = scout.post.at;
        let cell = crate::sight::cell_of(post);
        let body = app
            .world_mut()
            .spawn((Posted(scout), Position(post), Standing(cell)))
            .id();
        app.update();
        app.world_mut().flush();
        assert!(app.world().get::<Dormant>(body).is_some());

        let own = lightyear::prelude::RoomAllocator::default().allocate();
        app.world_mut().spawn(Looking {
            at: post,
            cell,
            own,
        });
        app.update();
        app.world_mut().flush();
        assert!(app.world().get::<Dormant>(body).is_none());
    }

    /// A town a raid is bound for is up to meet it, though no player is near,
    /// and sleeps again once the raid is over.
    #[test]
    fn a_raid_keeps_awake_the_town_it_is_bound_for() {
        let mut app = field();
        app.world_mut()
            .spawn((Driven, Standing(IVec2::new(1_000, 1_000))));
        let scout = scout();
        let post = scout.post.at;
        let town = scout.town;
        let body = app
            .world_mut()
            .spawn((
                Posted(scout),
                Position(post),
                Standing(crate::sight::cell_of(post)),
            ))
            .id();
        let asleep = |app: &mut App| {
            app.update();
            app.world_mut().flush();
            app.world().get::<Dormant>(body).is_some()
        };
        assert!(asleep(&mut app));
        app.insert_resource(crate::raid::Raid::bound_for(town, post));
        assert!(!asleep(&mut app), "it slept through a raid");
        app.world_mut().remove_resource::<crate::raid::Raid>();
        assert!(asleep(&mut app), "left up once the raid was over");
    }

    #[test]
    fn a_town_of_sleepers_wakes_over_several_ticks_nearest_first() {
        let mut app = field();
        let player = app
            .world_mut()
            .spawn((Driven, Standing(IVec2::new(1_000, 1_000))))
            .id();
        let scout = scout();
        let mut town = |cell: IVec2| -> Vec<Entity> {
            (0..WAKES_PER_TICK)
                .map(|_| {
                    app.world_mut()
                        .spawn((Posted(scout.clone()), Position(Vec2::ZERO), Standing(cell)))
                        .id()
                })
                .collect()
        };
        let far = town(IVec2::new(REACH, REACH));
        let near = town(IVec2::ZERO);
        let asleep = |app: &App, bodies: &[Entity]| {
            bodies
                .iter()
                .filter(|&&body| app.world().get::<Dormant>(body).is_some())
                .count()
        };
        app.update();
        app.world_mut().flush();
        assert_eq!(asleep(&app, &far) + asleep(&app, &near), 2 * WAKES_PER_TICK);

        app.world_mut().get_mut::<Standing>(player).unwrap().0 = IVec2::ZERO;
        app.update();
        app.world_mut().flush();
        assert_eq!(asleep(&app, &near), 0, "the nearest left asleep");
        assert_eq!(asleep(&app, &far), WAKES_PER_TICK, "all woken at once");

        app.update();
        app.world_mut().flush();
        assert_eq!(asleep(&app, &far), 0, "the farther never woken");
    }

    #[test]
    fn a_scout_far_from_everybody_sleeps_and_wakes_where_its_beat_has_it() {
        let mut app = field();
        let player = app
            .world_mut()
            .spawn((Driven, Standing(IVec2::new(1_000, 1_000))))
            .id();
        let scout = scout();
        let post = scout.post.at;
        let body = app
            .world_mut()
            .spawn((
                Posted(scout),
                Position(post + Vec2::splat(500.0)),
                Standing(crate::sight::cell_of(post)),
            ))
            .id();
        app.update();
        app.world_mut().flush();
        assert!(
            app.world().get::<Dormant>(body).is_some(),
            "kept awake far off"
        );

        let near = crate::sight::cell_of(post);
        app.world_mut().get_mut::<Standing>(player).unwrap().0 = near;
        app.update();
        app.world_mut().flush();
        assert!(app.world().get::<Dormant>(body).is_none(), "left asleep");
        let now = app.world().resource::<Hours>().0;
        let goal = app.world().get::<Posted>(body).unwrap().0.goal(now).at;
        assert_eq!(app.world().get::<Position>(body).unwrap().0, goal);
    }
}
