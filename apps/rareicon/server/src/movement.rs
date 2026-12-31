//! The walk rule lives in [`mmorpg_net::dim2::walk`] so server and client
//! prediction cannot drift apart; collision and terrain belong there too.
//!
//! What the walk rule will not do is spend anything: a fall moves a body, and
//! what the drop costs it is health, which is this end's to rule on.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_tasker::SpawnedTask;
use mmorpg_net::Health;
use mmorpg_net::dim2::{FALL_SPEED, Position, SCALE, fall_hurt};
use rareicon_world::chunk::ChunkCoord;
use rareicon_world::levels_worked;

pub struct MovementPlugin;

impl Plugin for MovementPlugin {
    fn build(&self, app: &mut App) {
        // Only the body a player is steering. Every body of a party carries
        // an `ActionState` so it can be taken over without re-pointing
        // replication -- see `companions` -- and walking all of them would
        // have a player's whole line answer one set of keys, while `heel`
        // tried to walk the followers somewhere else.
        app.add_systems(
            FixedUpdate,
            (
                // A general answers to orders and not to keys, though it is
                // the body its commander's link came in on.
                mmorpg_net::dim2::walk::<
                    (
                        With<mmorpg_net::dim2::Driven>,
                        Without<mmorpg_net::dim2::Soldier>,
                    ),
                    crate::ground::Footing<'static, 'static>,
                >,
                come_down_walls,
                pay_for_the_drop,
            )
                .chain(),
        );
    }
}

/// The walk rule brings a steered body down a wall it is standing in. Everything else -- a
/// companion walked by `companions`, a beast walked by `beasts` -- is brought down here, by the
/// same rule and at the same speed, so a body is never left standing inside rock whatever moved it
/// there.
///
/// Asked only of a body that moved, and of that only once it has left the tile
/// it was last found on ground on: see [`Footed`].
pub(crate) fn come_down_walls(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut working: Local<HashMap<IVec2, SpawnedTask<()>>>,
    mut bodies: Query<Settling, Unsteered>,
) {
    let step = FALL_SPEED * time.delta_secs();
    working.retain(|_, task| !task.is_finished());
    for (who, mut at, footed, storey) in bodies.iter_mut() {
        // The rock is under the hull, not under its deck: dragged toward it,
        // a follower standing aboard was pulled across the planks.
        if storey == Some(&rareicon_world::structures::Storey::ABOARD) {
            continue;
        }
        let tile = rareicon_world::chunk::world_to_tile(at.0);
        if footed.as_ref().is_some_and(|footed| footed.0 == tile) {
            continue;
        }
        if footed.is_none() && !ground_worked(at.0, &mut working) {
            continue;
        }
        match rareicon_world::height::fall(at.0) {
            Some(drop) => {
                at.0 = at.0.move_towards(drop.to, step);
                if footed.is_some() {
                    commands.entity(who).remove::<Footed>();
                }
            }
            None => footed_on(&mut commands, who, footed, tile),
        }
    }
}

/// Whether the ground round `at` is worked out, setting what is not to be on a
/// worker. A body never yet found on ground waits for it: on the first tick
/// that was every body in the realm, each asking the ground of chunks nobody
/// had, and 0.2s of the tick.
fn ground_worked(at: Vec2, working: &mut HashMap<IVec2, SpawnedTask<()>>) -> bool {
    let mut worked = true;
    for chunk in chunks_round(at) {
        if levels_worked(chunk) {
            continue;
        }
        worked = false;
        working.entry(chunk.0).or_insert_with(|| {
            bevy_tasker::spawn(async move { rareicon_world::work_out_levels(chunk) })
        });
    }
    worked
}

pub(crate) fn chunks_round(at: Vec2) -> impl Iterator<Item = ChunkCoord> {
    let here = ChunkCoord::from_world(at).0;
    (-1..=1).flat_map(move |y| (-1..=1).map(move |x| ChunkCoord(here + IVec2::new(x, y))))
}

type Settling = (
    Entity,
    &'static mut Position,
    Option<&'static mut Footed>,
    Option<&'static rareicon_world::structures::Storey>,
);

/// The tile a body was last found standing on ground on. Whether a tile is a
/// wall is the terrain's to say and never changes, and asking is the terrain's
/// noise sampled round it, so a body is asked again only once it has left the
/// tile: asked of every body every tick, it was the dearest thing the server
/// did.
#[derive(Component)]
pub(crate) struct Footed(IVec2);

fn footed_on(commands: &mut Commands, who: Entity, footed: Option<Mut<Footed>>, tile: IVec2) {
    match footed {
        Some(mut footed) => footed.0 = tile,
        None => {
            commands.entity(who).insert(Footed(tile));
        }
    }
}

/// Steered by nobody, on the ground, and either moved by something else or not
/// yet found on a tile of ground -- new, or part way down a wall, which this
/// moves and so would not see as changed: a system is never told of its own
/// writes. The walk rule brings a steered body down itself.
type Unsteered = (
    Or<(
        Without<mmorpg_net::dim2::Driven>,
        With<mmorpg_net::dim2::Soldier>,
    )>,
    Afoot,
    Or<(Changed<Position>, Without<Footed>)>,
);

/// Walking the ground: not in a warship's hold or coming down out of one, and
/// not asleep, put by the clock on a straight line through whatever rock is on it.
type Afoot = (
    Without<rareicon_world::airdrop::Embarked>,
    Without<rareicon_world::airdrop::Descent>,
    Without<crate::dormant::Dormant>,
);

/// How far a body has left to come down, remembered so the drop is paid for once.
///
/// Not replicated: the client sees the body moving and the health arriving, which is the whole of
/// what a fall looks like. A component rather than the walk rule's business, because the rule is
/// run on both ends and only this one may spend a pool.
#[derive(Component)]
pub(crate) struct Falling {
    tiles: i32,
}

type DroppingBody = (
    Entity,
    &'static Position,
    Option<&'static mut Health>,
    Option<&'static Falling>,
    Option<&'static mmorpg_net::dim2::Storey>,
    Option<&'static mut Footed>,
);

/// A body that moved, or one part way down a wall.
type Dropping = (Afoot, Or<(Changed<Position>, With<Falling>)>);

/// Charges a body for the wall it came down, on the tick it reaches the bottom.
pub(crate) fn pay_for_the_drop(mut commands: Commands, mut bodies: Query<DroppingBody, Dropping>) {
    for (who, at, health, falling, storey, footed) in bodies.iter_mut() {
        if storey == Some(&rareicon_world::structures::Storey::ABOARD) {
            continue;
        }
        let tile = rareicon_world::chunk::world_to_tile(at.0);
        if falling.is_none() && footed.as_ref().is_some_and(|footed| footed.0 == tile) {
            continue;
        }
        // `come_down_walls` has it worked out, and moving the body then brings it back here.
        if footed.is_none() && falling.is_none() && !chunks_round(at.0).all(levels_worked) {
            continue;
        }
        let drop = rareicon_world::height::fall(at.0);
        if drop.is_none() {
            footed_on(&mut commands, who, footed, tile);
        }
        match (drop, falling) {
            // Still in the wall: the deepest it has been is what it pays for, so a body that spawns
            // half way down a wall is not charged for the whole of it.
            (Some(drop), None) => {
                commands.entity(who).insert(Falling { tiles: drop.tiles });
            }
            (Some(_), Some(_)) | (None, None) => {}
            (None, Some(falling)) => {
                commands.entity(who).remove::<Falling>();
                let Some(mut health) = health else { continue };
                health.current = health
                    .current
                    .saturating_sub(fall_hurt(falling.tiles) * SCALE as u16);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mmorpg_net::dim2::FALL_HURT_PER_TILE;

    use super::*;

    /// A tile of the world that is rock, with the ground under it.
    fn a_wall() -> Vec2 {
        for y in -400..400 {
            for x in -400..400 {
                let tile = IVec2::new(x, y);
                let at = (tile.as_vec2() + Vec2::splat(0.5)) * 16.0;
                if let Some(drop) = rareicon_world::height::fall(at)
                    && drop.tiles >= 2
                {
                    return at;
                }
            }
        }
        panic!("the world has no wall two tiles tall to fall down");
    }

    fn work_out_round(at: Vec2) {
        for chunk in chunks_round(at) {
            rareicon_world::work_out_levels(chunk);
        }
    }

    #[test]
    fn a_body_on_ground_not_worked_out_yet_is_asked_about_once_it_is() {
        let far = Vec2::new(-183_456.0, 97_321.0);
        let mut app = App::new();
        app.add_systems(Update, pay_for_the_drop);
        let who = app
            .world_mut()
            .spawn((Position(far), Health::full(1000)))
            .id();
        app.update();
        assert!(!chunks_round(far).any(levels_worked));

        work_out_round(far);
        app.world_mut()
            .get_mut::<Position>(who)
            .expect("a body")
            .set_changed();
        app.update();
        assert!(
            app.world().get::<Footed>(who).is_some() || app.world().get::<Falling>(who).is_some()
        );
    }

    #[test]
    fn a_body_that_comes_down_a_wall_pays_for_it_once() {
        let standing = a_wall();
        work_out_round(standing);
        let drop = rareicon_world::height::fall(standing).expect("a wall to fall down");

        let mut app = App::new();
        app.add_systems(Update, pay_for_the_drop);
        let who = app
            .world_mut()
            .spawn((Position(standing), Health::full(1000)))
            .id();

        app.update();
        assert_eq!(
            app.world().get::<Health>(who).map(|pool| pool.current),
            Some(1000),
            "a body still in the wall was charged before it landed"
        );

        app.world_mut().get_mut::<Position>(who).expect("a body").0 = drop.to;
        app.update();
        let owed = 1000 - drop.tiles as u16 * FALL_HURT_PER_TILE * SCALE as u16;
        assert_eq!(
            app.world().get::<Health>(who).map(|pool| pool.current),
            Some(owed),
            "a {} tile drop cost the wrong amount",
            drop.tiles
        );

        // And not again, standing on the ground it landed on.
        app.update();
        assert_eq!(
            app.world().get::<Health>(who).map(|pool| pool.current),
            Some(owed),
            "the drop was paid for twice"
        );
    }

    #[test]
    fn a_body_no_one_is_steering_still_comes_down_the_wall() {
        let standing = a_wall();
        let drop = rareicon_world::height::fall(standing).expect("a wall to fall down");

        // The ground round it worked out first: a body never footed waits for
        // that on a worker, and two hundred ticks run back to back can all
        // pass before one finishes.
        let here = ChunkCoord::from_world(standing).0;
        for y in -1..=1 {
            for x in -1..=1 {
                rareicon_world::work_out_levels(ChunkCoord(here + IVec2::new(x, y)));
            }
        }

        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .add_systems(Update, come_down_walls);
        let who = app.world_mut().spawn(Position(standing)).id();

        // A tick of the fixed step, which is what the schedule would hand it.
        let step = std::time::Duration::from_secs_f32(1.0 / 64.0);
        for _ in 0..200 {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(step);
            app.update();
        }

        let at = app.world().get::<Position>(who).expect("a body").0;
        assert!(
            rareicon_world::height::fall(at).is_none(),
            "left standing in the wall at {at}"
        );
        // Not the landing to the pixel: the drag stops the tick the body is out of the rock, which
        // is anywhere in the tile it lands on.
        assert!(
            at.distance(drop.to) < 16.0,
            "came down to {at}, nowhere near {}",
            drop.to
        );
    }

    /// The storey is the server's to rule on as the position is: a steered
    /// body that walks off the car at the top is on the deck's, and stays up
    /// there when the car goes down without it.
    #[test]
    fn a_body_stepping_off_the_car_at_the_top_is_on_the_deck() {
        use lightyear::input::native::prelude::ActionState;
        use mmorpg_net::dim2::{Driven, MoveIntent, Now, PlayerInput, Storey, Velocity};
        use rareicon_world::structures::{self, CAR_RIDES, CAR_WAITS, Car};

        let tower = structures::all().next().expect("a tower");
        let mut now = rareicon_world::WorldTime {
            elapsed: CAR_WAITS + CAR_RIDES + 1.0,
        };
        assert_eq!(structures::car(now), Car::Up);

        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .insert_resource(Now(now))
            .add_systems(Update, mmorpg_net::dim2::walk::<With<Driven>, ()>);
        let west = ActionState(PlayerInput::Move(MoveIntent {
            left: true,
            ..default()
        }));
        let who = app
            .world_mut()
            .spawn((
                Driven,
                west,
                Position(tower.car()),
                Velocity::default(),
                Storey::GROUND,
            ))
            .id();

        let step = std::time::Duration::from_secs_f32(1.0 / 64.0);
        let mut tick = || {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(step);
            app.update();
            let at = app.world().get::<Position>(who).expect("a body").0;
            let storey = *app.world().get::<Storey>(who).expect("a storey");
            (at, storey)
        };
        let (mut at, mut storey) = (tower.car(), Storey::GROUND);
        for _ in 0..60 {
            (at, storey) = tick();
        }
        assert_eq!(storey, Storey::DECK, "still on the ground's storey at {at}");
        assert_eq!(
            structures::elevation(at, storey, now),
            structures::deck_height()
        );

        // The car gone down, the body is left on the deck rather than taken
        // with it: its storey, not the car, holds it up.
        now.elapsed += CAR_WAITS + CAR_RIDES;
        app.insert_resource(Now(now));
        assert_eq!(structures::car(now), Car::Down);
        let mut tick = || {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(step);
            app.update();
            *app.world().get::<Storey>(who).expect("a storey")
        };
        for _ in 0..60 {
            storey = tick();
        }
        assert_eq!(storey, Storey::DECK);
    }

    /// A rider waiting at the top who leans on the car's rail stands still,
    /// at rest and not running on the spot, and one who steps west walks off.
    #[test]
    fn a_rider_leaning_on_the_rail_stands_rather_than_runs() {
        use lightyear::input::native::prelude::ActionState;
        use mmorpg_net::dim2::{Driven, MoveIntent, Now, PlayerInput, Storey, Velocity};
        use rareicon_world::structures::{self, CAR_RIDES, CAR_WAITS, Car};

        let tower = structures::all().next().expect("a tower");
        let now = rareicon_world::WorldTime {
            elapsed: CAR_WAITS + CAR_RIDES + 1.0,
        };
        assert_eq!(structures::car(now), Car::Up);
        let leaning = |intent: MoveIntent| {
            let mut app = App::new();
            app.init_resource::<Time<Fixed>>()
                .insert_resource(Now(now))
                .add_systems(Update, mmorpg_net::dim2::walk::<With<Driven>, ()>);
            let who = app
                .world_mut()
                .spawn((
                    Driven,
                    ActionState(PlayerInput::Move(intent)),
                    Position(tower.car()),
                    Velocity::default(),
                    Storey::GROUND,
                ))
                .id();
            let step = std::time::Duration::from_secs_f32(1.0 / 64.0);
            let mut seen = Vec::new();
            for _ in 0..90 {
                app.world_mut()
                    .resource_mut::<Time<Fixed>>()
                    .advance_by(step);
                app.update();
                seen.push((
                    app.world().get::<Position>(who).unwrap().0,
                    app.world().get::<Velocity>(who).unwrap().0,
                ));
            }
            seen
        };
        for intent in [
            MoveIntent {
                right: true,
                run: true,
                ..default()
            },
            MoveIntent {
                up: true,
                run: true,
                ..default()
            },
            MoveIntent {
                down: true,
                run: true,
                ..default()
            },
        ] {
            let seen = leaning(intent);
            let (at, velocity) = *seen.last().unwrap();
            assert_eq!(velocity, Vec2::ZERO, "{intent:?} ran on the spot at {at}");
            assert!(
                seen[seen.len() - 30..]
                    .iter()
                    .all(|(there, _)| *there == at),
                "{intent:?} shook at the rail"
            );
        }
        let off = leaning(MoveIntent {
            left: true,
            ..default()
        });
        assert!(
            off.iter().any(|(_, velocity)| velocity.x < 0.0),
            "stepping west went nowhere"
        );
    }

    #[test]
    fn standing_on_open_ground_costs_nothing() {
        let mut app = App::new();
        app.add_systems(Update, pay_for_the_drop);
        let open = Vec2::new(8.0, 8.0);
        assert_eq!(
            rareicon_world::height::fall(open),
            None,
            "the spawn is rock"
        );
        let who = app
            .world_mut()
            .spawn((Position(open), Health::full(1000)))
            .id();

        app.update();
        app.update();
        assert_eq!(
            app.world().get::<Health>(who).map(|pool| pool.current),
            Some(1000)
        );
    }
}
