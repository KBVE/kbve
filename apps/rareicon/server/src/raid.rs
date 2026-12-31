//! A raid: a band of the realm's enemies that gathers in the country outside
//! one town, goes in at its watch, and is beaten there or goes back out.

use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use bevy_tasker::SpawnedTask;
use lightyear::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Beast, Downed, Planted, Position, Velocity};
use rareicon_world::chunk::world_to_tile;
use rareicon_world::fauna::CREATURE_FEET;
use rareicon_world::route::{Field, ROUTE_CAP, STEP, Unknown, Walker};
use rareicon_world::settlement::{RowId, settlements};
use rareicon_world::sheet::{NpcId, WALK_SPEED};
use rareicon_world::{TILE_SIZE, WorldTime, figures};

use crate::beasts::{Slain, Splitting, generated, put_down, size_of};
use crate::conduct::{Conduct, Goal};
use crate::hours::Hours;
use crate::navigate::Navigating;
use crate::session::Fallen;
use crate::sight::Parish;
use crate::squads::{Posted, Raised};

/// The row a raid is made up of: a creature every client already draws.
const RAIDER_ROW: &str = "demonic-slime";

/// Tiles past a town's bounds a raid gathers, at the least.
const GATHERS_PAST: i32 = 4;

/// World pixels from any player a raid gathers: not out of a wide screen's
/// sight, or none would set out while anybody stood in the town.
const GATHERS_FROM_PLAYERS: f32 = 20.0 * TILE_SIZE as f32;

/// World pixels from where it is bound at which a raid has arrived.
const ARRIVES: f32 = 4.0 * TILE_SIZE as f32;

/// World pixels from where a raider is bound at which it stops.
const THERE: f32 = 8.0;

/// Seconds a raid has to reach its town, to fight there, and to be gone.
const COMES_WITHIN: f64 = 120.0;
const FIGHTS_FOR: f64 = 120.0;
const GOES_WITHIN: f64 = 60.0;

/// One of the raid, and where it gathered, which it goes back to.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Raider {
    from: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Coming,
    Fighting,
    Leaving,
}

/// The raid under way, there only while one is: one at a time in the realm.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Raid {
    town: RowId,
    /// Where in the town it is bound.
    pub(crate) spot: Vec2,
    stage: Stage,
    /// When its stage is over, whatever it has done.
    until: WorldTime,
}

#[cfg(test)]
impl Raid {
    pub(crate) fn bound_for(town: RowId, spot: Vec2) -> Raid {
        Raid {
            town,
            spot,
            stage: Stage::Coming,
            until: WorldTime::from_days(f64::MAX),
        }
    }
}

/// A way into a town: where a raid is bound, and the tiles it gathers on.
#[derive(Clone, Debug, PartialEq)]
struct Way {
    spot: Vec2,
    starts: Vec<IVec2>,
}

/// A way in being found, or the province it went without while another worker
/// laid it out.
type Finding = SpawnedTask<Result<Option<Way>, IVec2>>;

/// The raid to come: its day, and its way in as a worker finds it.
#[derive(Resource, Default)]
struct Mustering {
    /// The last noon looked at.
    noon: Option<u64>,
    finding: Option<(RowId, Finding)>,
    found: Option<(RowId, Way)>,
}

pub struct RaidPlugin;

impl Plugin for RaidPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mustering>().add_systems(
            FixedUpdate,
            (
                // After it, so `choose` may read a place's `Figures::present`.
                set_out.after(crate::places::count_present),
                press
                    .run_if(resource_exists::<Raid>)
                    .in_set(crate::navigate::NavSet::Decide)
                    .after(crate::beasts::brawl)
                    .before(crate::combat::land),
            ),
        );
    }
}

/// The town the `nth` raid goes for, of those that keep a watch: each in turn.
/// A rule for what draws a raid belongs here and nowhere else.
fn choose(towns: &[RowId], nth: u64) -> Option<RowId> {
    let at = nth.checked_rem(towns.len() as u64)?;
    towns.get(at as usize).copied()
}

fn middle(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
}

/// How many noons `now` is past.
fn noons(now: WorldTime) -> u64 {
    (now.days() + 0.5).max(0.0) as u64
}

/// A way into `town` for `many`: from tiles outside it a creature walks in
/// from, to a spot on its watch's round. For a worker: it spreads routes.
fn way_into(town: RowId, many: usize) -> Option<Way> {
    let row = settlements().iter().find(|row| row.id == town)?;
    let scout = rareicon_world::squad::squads()
        .into_iter()
        .find(|scout| scout.town == town)?;
    let low = row.origin - GATHERS_PAST;
    let high = row.origin + row.extent + GATHERS_PAST;
    let outside = |tile: IVec2| tile.cmplt(low).any() || tile.cmpge(high).any();
    let reach = (ROUTE_CAP / STEP) as i32;
    std::iter::once(scout.post.at)
        .chain(scout.beat.iter().copied())
        .find_map(|spot| {
            let to = world_to_tile(spot);
            let field = Field::spread_for(to, ROUTE_CAP, &Unknown, Walker::Beast);
            let mut open: Vec<(u32, IVec2)> = (-reach..=reach)
                .flat_map(|y| (-reach..=reach).map(move |x| to + IVec2::new(x, y)))
                .filter(|tile| outside(*tile))
                .filter_map(|tile| Some((field.reach(middle(tile))?, tile)))
                .filter(|(_, tile)| {
                    let at = middle(*tile);
                    rareicon_world::fauna::wild(at)
                        && !rareicon_world::fauna::out_of_its_depth(at)
                        // A creature is named by its tile: never one the
                        // world has put another on.
                        && generated(*tile).is_none()
                })
                .collect();
            let (_, furthest) = *open.iter().max_by_key(|(cost, _)| *cost)?;
            open.sort_by_key(|(_, tile)| tile.distance_squared(furthest));
            let starts: Vec<IVec2> = open.into_iter().map(|(_, tile)| tile).take(many).collect();
            (starts.len() == many).then_some(Way { spot, starts })
        })
}

/// [`way_into`] on a worker, over ground with its roads and places laid.
fn find_way(town: RowId) -> Finding {
    let many = figures::raiders();
    bevy_tasker::spawn(async move {
        rareicon_world::settle::network::building_whole(|| way_into(town, many))
    })
}

/// Every so many noons a raid sets out for the town it chooses, once a worker
/// has found its way in and nobody stands where it gathers. A noon that comes
/// with nobody in the realm is let go by.
#[allow(clippy::too_many_arguments)]
fn set_out(
    mut commands: Commands,
    hours: Res<Hours>,
    raid: Option<Res<Raid>>,
    raised: Option<Res<Raised>>,
    mut mustering: ResMut<Mustering>,
    players: Query<&Position, With<PlayerId>>,
    mut parish: ResMut<Parish>,
    mut allocator: ResMut<RoomAllocator>,
) {
    let mustering = &mut *mustering;
    let noon = noons(hours.0);
    let fresh = mustering
        .noon
        .replace(noon)
        .is_some_and(|last| last != noon);
    if raid.is_some() || raised.is_none() || players.is_empty() {
        return;
    }
    if fresh
        && let every = figures::raided_every_days()
        && noon.checked_rem(every) == Some(0)
    {
        let towns: Vec<RowId> = settlements()
            .iter()
            .filter(|row| rareicon_world::squad::squads_in(row) > 0)
            .map(|row| row.id)
            .collect();
        mustering.found = None;
        mustering.finding = choose(&towns, noon / every).map(|town| (town, find_way(town)));
    }
    if let Some((town, task)) = &mut mustering.finding
        && let Some(way) = block_on(poll_once(task))
    {
        let town = *town;
        mustering.finding = None;
        match way {
            Ok(Some(way)) => mustering.found = Some((town, way)),
            Ok(None) => info!("no raid finds a way into {}", name_of(town)),
            Err(_) => mustering.finding = Some((town, find_way(town))),
        }
    }
    let seen = |way: &Way| {
        way.starts.iter().any(|tile| {
            players
                .iter()
                .any(|at| at.0.distance(middle(*tile)) < GATHERS_FROM_PLAYERS)
        })
    };
    let Some((town, way)) = mustering.found.take_if(|(_, way)| !seen(way)) else {
        return;
    };
    if way.starts.is_empty() {
        return;
    }
    info!("a raid sets out for {}", name_of(town));
    for tile in &way.starts {
        let beast = Beast {
            npc: NpcId::of(RAIDER_ROW),
            born: *tile,
            brood: 0,
        };
        let from = middle(*tile);
        let body = put_down(
            &mut commands,
            &mut parish,
            &mut allocator,
            beast,
            from,
            from,
        );
        commands.entity(body).insert(Raider { from });
    }
    commands.insert_resource(Raid {
        town,
        spot: way.spot,
        stage: Stage::Coming,
        until: after(hours.0, COMES_WITHIN),
    });
}

/// What walking a raider needs of it.
type Raiding = (
    Entity,
    &'static Raider,
    &'static Beast,
    &'static Position,
    &'static mut Conduct,
    &'static mut Navigating,
    &'static mut Velocity,
    (Has<Slain>, Has<Splitting>, Has<Planted>),
);

/// One of a town's watch, up and about.
type Watching = (Without<Fallen>, Without<Downed>, Without<Raider>);

/// Carries the raid through its stages, and walks each raider `beasts` has in
/// no fight: to its town, then at the nearest of the watch, then back where
/// it gathered. Over once none of it is left standing or coming apart.
fn press(
    mut commands: Commands,
    asking: crate::navigate::Asking,
    hours: Res<Hours>,
    mut raid: ResMut<Raid>,
    mut raiders: Query<Raiding>,
    watch: Query<(&Posted, &Position), Watching>,
) {
    let now = hours.0;
    let left = raiders
        .iter()
        .filter(|(.., (slain, splitting, _))| !slain || *splitting)
        .count();
    if left == 0 {
        let how = match raid.stage {
            Stage::Leaving => "is over",
            _ => "is beaten",
        };
        info!("the raid on {} {how}", name_of(raid.town));
        commands.remove_resource::<Raid>();
        return;
    }
    let late = now.elapsed >= raid.until.elapsed;
    let arrived = || {
        raiders
            .iter()
            .any(|(_, _, _, at, .., (slain, ..))| !slain && at.0.distance(raid.spot) <= ARRIVES)
    };
    let next = match raid.stage {
        Stage::Coming if arrived() => Some((Stage::Fighting, FIGHTS_FOR)),
        Stage::Coming | Stage::Fighting if late => Some((Stage::Leaving, GOES_WITHIN)),
        _ => None,
    };
    if let Some((stage, lasts)) = next {
        raid.stage = stage;
        raid.until = after(now, lasts);
    }
    let leaving = raid.stage == Stage::Leaving;
    let tick = asking.tick();
    for (who, raider, beast, at, mut conduct, mut navigating, mut velocity, how) in &mut raiders {
        let (slain, _, planted) = how;
        if slain {
            continue;
        }
        let home = at.0.distance(raider.from) <= THERE;
        if leaving && (home || (late && next.is_none())) {
            commands.entity(who).despawn();
            continue;
        }
        if planted || (conduct.engaged() && !leaving) {
            continue;
        }
        if leaving && conduct.engaged() {
            conduct.goal = Goal::Idle;
        }
        // It takes up a fight by how far it is from its post.
        if conduct.post != at.0 {
            conduct.post = at.0;
        }
        let to = match raid.stage {
            Stage::Leaving => raider.from,
            Stage::Coming => raid.spot,
            // Straight back to the spot where the last way was too far round.
            Stage::Fighting if navigating.stalled() => raid.spot,
            Stage::Fighting => watch
                .iter()
                .filter(|(posted, _)| posted.0.town == raid.town)
                .map(|(_, there)| there.0)
                .min_by(|a, b| {
                    a.distance_squared(at.0)
                        .total_cmp(&b.distance_squared(at.0))
                })
                .unwrap_or(raid.spot),
        };
        if at.0.distance(to) <= THERE {
            crate::walk::head(&mut velocity, Vec2::ZERO);
            continue;
        }
        let pace = beast
            .npc
            .fighter()
            .and_then(|fighter| fighter.chase)
            .unwrap_or(WALK_SPEED);
        let feet = CREATURE_FEET * size_of(beast);
        // A chase, not a roam: a roaming creature stops at built ground.
        navigating.chase(to, pace, 0.0, feet, ROUTE_CAP, tick);
    }
}

fn after(now: WorldTime, seconds: f64) -> WorldTime {
    let mut then = now;
    then.advance(seconds);
    then
}

fn name_of(town: RowId) -> &'static str {
    settlements()
        .iter()
        .find(|row| row.id == town)
        .map_or("nowhere", |row| row.name.as_str())
}

#[cfg(test)]
mod tests {
    use mmorpg_net::Health;
    use rareicon_world::squad::{Scout, squads};

    use super::*;
    use crate::conduct::Acts;

    const LONG_FIELD: &str = "long-field-village";
    const STEP_SECS: f32 = 1.0 / mmorpg_net::TICK_HZ as f32;

    /// The server's fighting and walking with the raid's rule in it, the day
    /// before one is due, and a player in the realm far from any town.
    fn a_realm() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin)
            // Letting go of a replicated body needs lightyear's own end of it.
            .add_plugins(lightyear::prelude::server::ServerPlugins {
                tick_duration: std::time::Duration::from_secs_f32(STEP_SECS),
            })
            .add_plugins(RoomPlugin)
            .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Parish>()
            .init_resource::<crate::places::Places>()
            .add_message::<crate::ground::Worked>()
            .insert_resource(Hours(WorldTime::from_days(0.0)))
            .insert_resource(Raised)
            .add_observer(mmorpg_net::dim2::mark_beast)
            .add_plugins((
                crate::route::RoutePlugin,
                crate::navigate::NavPlugin,
                crate::near::NearPlugin,
                crate::conduct::ConductPlugin,
                crate::combat::CombatPlugin,
                crate::beasts::BeastPlugin,
                RaidPlugin,
            ));
        app.finish();
        app.cleanup();
        app.world_mut().resource_mut::<crate::near::Near>().waits = true;
        // Country nobody has asked of takes the pool's workers half a minute
        // to stock and to level a body in, and every other test waits on them.
        let far = Vec2::splat(-1.0e5);
        crate::beasts::stocked_with_nothing(app.world_mut(), far);
        app.world_mut().spawn((PlayerId(1), Position(far)));
        app
    }

    fn watch_of(town: RowId) -> Vec<Scout> {
        squads()
            .into_iter()
            .filter(|scout| scout.town == town)
            .collect()
    }

    /// `scout` at its post with `health`.
    fn posted(app: &mut App, scout: &Scout, health: u16) -> Entity {
        app.world_mut()
            .spawn((
                crate::squads::watch_of(scout),
                Acts,
                Posted(scout.clone()),
                Position(scout.post.at),
                Velocity(Vec2::ZERO),
                scout.post.storey,
                Health::full(health),
            ))
            .id()
    }

    /// One tick, the clock's hour left to the test.
    fn tick(app: &mut App) {
        let world = app.world_mut();
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(STEP_SECS));
        world.run_schedule(FixedFirst);
        world.run_schedule(FixedPreUpdate);
        world.run_schedule(FixedUpdate);
        world.flush();
    }

    /// Ticks the realm until `done`, for `seconds` at most.
    fn until(app: &mut App, seconds: f32, done: impl Fn(&mut App) -> bool) -> bool {
        for _ in 0..(seconds / STEP_SECS) as usize {
            app.world_mut()
                .resource_mut::<Hours>()
                .0
                .advance(f64::from(STEP_SECS));
            tick(app);
            if done(app) {
                return true;
            }
        }
        false
    }

    fn raiders(app: &mut App) -> Vec<Vec2> {
        app.world_mut()
            .query_filtered::<&Position, (With<Raider>, Without<Slain>)>()
            .iter(app.world())
            .map(|at| at.0)
            .collect()
    }

    fn stage(app: &App) -> Option<Stage> {
        app.world().get_resource::<Raid>().map(|raid| raid.stage)
    }

    /// A raid on Long Field set out by its own way in.
    fn set_out_for_long_field(app: &mut App) -> Way {
        let town = RowId::of(LONG_FIELD);
        let way = way_into(town, figures::raiders()).expect("a way into Long Field");
        app.world_mut().resource_mut::<Mustering>().found = Some((town, way.clone()));
        tick(app);
        assert_eq!(stage(app), Some(Stage::Coming), "it never set out");
        assert_eq!(raiders(app).len(), figures::raiders());
        way
    }

    #[test]
    fn each_raid_goes_for_the_next_town_and_none_where_there_is_none() {
        let towns = [RowId::of("one"), RowId::of("two")];
        assert_eq!(choose(&towns, 0), Some(towns[0]));
        assert_eq!(choose(&towns, 3), Some(towns[1]));
        assert_eq!(choose(&[], 3), None);
    }

    /// Every town that keeps a watch can be raided, from outside its bounds.
    #[test]
    fn there_is_a_way_into_every_town_that_keeps_a_watch() {
        let many = figures::raiders();
        assert!(many > 0 && figures::raided_every_days() > 0);
        for row in settlements()
            .iter()
            .filter(|row| rareicon_world::squad::squads_in(row) > 0)
        {
            let way = way_into(row.id, many).unwrap_or_else(|| panic!("no way into {}", row.name));
            assert_eq!(way.starts.len(), many);
            for tile in &way.starts {
                assert!(
                    tile.cmplt(row.origin).any() || tile.cmpge(row.origin + row.extent).any(),
                    "{} is raided from {tile}, inside it",
                    row.name
                );
            }
        }
    }

    /// Set out at the noon it is due and not before, far from the player.
    #[test]
    fn a_raid_sets_out_at_the_noon_it_is_due() {
        let mut app = a_realm();
        let every = figures::raided_every_days() as f64;
        app.insert_resource(Hours(WorldTime::from_days(every - 0.6)));
        tick(&mut app);
        tick(&mut app);
        assert!(stage(&app).is_none() && app.world().resource::<Mustering>().finding.is_none());
        app.insert_resource(Hours(WorldTime::from_days(every - 0.5)));
        crate::waits::answered("the raid's way in", || {
            tick(&mut app);
            let mustering = app.world().resource::<Mustering>();
            mustering.finding.is_none().then_some(())
        });
        assert_eq!(stage(&app), Some(Stage::Coming), "it never set out");
        assert_eq!(raiders(&mut app).len(), figures::raiders());
    }

    /// The watch puts down every one of the raid, and what each comes apart
    /// into: in the town or on the way in, wherever it meets them.
    #[test]
    fn a_raid_is_beaten_by_the_watch() {
        let mut app = a_realm();
        let watch: Vec<Entity> = watch_of(RowId::of(LONG_FIELD))
            .iter()
            .map(|scout| posted(&mut app, scout, 60_000))
            .collect();
        assert!(!watch.is_empty(), "Long Field keeps no watch");
        set_out_for_long_field(&mut app);
        until(&mut app, (COMES_WITHIN + FIGHTS_FOR) as f32, |app| {
            matches!(stage(app), None | Some(Stage::Leaving))
        });
        let left = raiders(&mut app);
        assert_eq!(stage(&app), None, "it was never beaten: {left:?}");
        assert!(raiders(&mut app).is_empty());
        let hurt = watch.iter().any(|scout| {
            let health = app.world().get::<Health>(*scout).unwrap();
            health.current < health.max
        });
        assert!(hurt, "the raid never landed a blow");
    }

    /// Nobody to fight, it has the town to itself its while, and goes back
    /// out to where it gathered.
    #[test]
    fn a_raid_nobody_beats_leaves() {
        let mut app = a_realm();
        let way = set_out_for_long_field(&mut app);
        assert!(until(&mut app, COMES_WITHIN as f32, |app| {
            stage(app) == Some(Stage::Fighting)
        }));
        assert!(until(&mut app, FIGHTS_FOR as f32 + 1.0, |app| {
            stage(app) == Some(Stage::Leaving)
        }));
        assert_eq!(raiders(&mut app).len(), figures::raiders(), "one was lost");
        let gone = until(&mut app, GOES_WITHIN as f32 / 2.0, |app| {
            stage(app).is_none()
        });
        assert!(
            gone,
            "still {:?} on the way back to {:?}",
            raiders(&mut app),
            way.starts
        );
    }

    /// The whole server: a raid on a town no player is near is met by its
    /// watch, woken for it, and is over in its time either way.
    #[test]
    #[ignore = "raises the realm, a minute: cargo test -- --ignored"]
    fn the_watch_meets_a_raid_nobody_is_there_to_see() {
        let step = std::time::Duration::from_secs_f32(STEP_SECS);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(step))
            .add_plugins(bevy::state::app::StatesPlugin)
            .add_plugins(lightyear::prelude::server::ServerPlugins {
                tick_duration: step,
            })
            .add_plugins(RoomPlugin)
            .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
            .add_plugins(crate::RareiconServer);
        app.finish();
        app.cleanup();
        app.world_mut().spawn((
            PlayerId(9_000),
            mmorpg_net::PlayerName("far off".into()),
            mmorpg_net::Outfit(0),
            Health::full(1000),
            Position(Vec2::new(8.0, 8.0) + Vec2::X * 2.0e4),
            (Velocity(Vec2::ZERO), mmorpg_net::dim2::Storey::GROUND),
            lightyear::input::native::prelude::ActionState::<mmorpg_net::dim2::PlayerInput>::default(),
            mmorpg_net::dim2::Driven,
        ));
        crate::waits::answered("the realm raised", || {
            app.update();
            app.world().contains_resource::<Raised>().then_some(())
        });
        let town = RowId::of(LONG_FIELD);
        let way = way_into(town, figures::raiders()).expect("a way into Long Field");
        app.world_mut().resource_mut::<Mustering>().found = Some((town, way));
        app.update();
        app.update();
        assert!(stage(&app).is_some(), "it never set out");
        let mut fought = false;
        let most = (COMES_WITHIN + FIGHTS_FOR + GOES_WITHIN) as f32 + 1.0;
        for _ in 0..(most / STEP_SECS) as usize {
            app.update();
            fought |= app
                .world_mut()
                .query_filtered::<&Conduct, With<Posted>>()
                .iter(app.world())
                .any(|conduct| matches!(conduct.goal, Goal::Fight(_)));
            if stage(&app).is_none() {
                break;
            }
        }
        assert!(fought, "the watch never met it");
        assert_eq!(
            stage(&app),
            None,
            "it was never over: {:?}",
            raiders(&mut app)
        );
        assert!(raiders(&mut app).is_empty());
    }
}
