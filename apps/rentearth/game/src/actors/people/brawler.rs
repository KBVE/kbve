//! Brawlers: npcdb's `bandit`, drawn as people, who run the player down and
//! take them off their feet with a move of `combat::melee`, and can be taken
//! down the same way. `RENTEARTH_BRAWLERS=<n>` is how many, `0` none.

use bevy::prelude::*;

use super::{Npc, Player, RUN, SPRINT, WALK, advance, eased, turned};
use crate::actors::figure::{Figure, Force, GETS_UP, Selected, yaw_of};
use crate::actors::model::{Cast, Models, default_cast};
use crate::actors::select::Targetable;
use crate::actors::sight::Sight;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Foe, Shootable, Struck};
use crate::combat::melee::{self, Pace, Pair};
use crate::craft::seat::Sitting;
use crate::craft::ship::Aboard;
use crate::places::city::Arrival;
use crate::places::solid::{Body, Solids, embody};

const ROW: &str = "bandit";
const OUTFIT: &str = "soldier_v1,head=0";
const COUNT: usize = 2;
/// Where they stand from the start, metres off the player.
const POSTS: [Vec2; 2] = [Vec2::new(8.0, -11.0), Vec2::new(-10.0, -11.0)];
/// Metres within which one goes for the player, past which it runs, and
/// within which it walks in close.
const AGGRO: f32 = 16.0;
const RUNS_FROM: f32 = 6.0;
const CLOSE: f32 = 1.0;
/// Metres and radians off its mark within which it makes a move, seconds
/// between moves, and seconds a dead one lies before it goes.
const REACH: f32 = 0.6;
const ASKEW: f32 = 0.9;
const BETWEEN: f32 = 6.0;
const LIES: f32 = 20.0;
/// Seconds the player, on their feet again, is let be.
const SPARES: f32 = 5.0;
/// Metres over and under the player's feet a floor is looked for to stand
/// one on.
const FLOOR_WITHIN: f32 = 2.0;

pub struct BrawlersPlugin;

impl Plugin for BrawlersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (post, fell, brawl)
                .chain()
                .after(super::walk)
                .before(melee::Grappling),
        );
    }
}

#[derive(Component, Default)]
pub struct Brawler {
    wait: f32,
    moves: u32,
}

/// Whether the player is where the city set them down, if there is one to.
fn set_down(arrival: Option<&Arrival>) -> bool {
    arrival.is_none_or(Arrival::here)
}

type Afoot = (With<Player>, Without<Sitting>, Without<Aboard>);

/// Put down about the player once they are set down, if there is any move
/// to make.
fn post(
    mut commands: Commands,
    mut done: Local<bool>,
    models: Res<Models>,
    arrival: Option<Res<Arrival>>,
    solids: Solids,
    player: Query<&Transform, Afoot>,
) {
    if *done || !set_down(arrival.as_deref()) || !melee::knows(&models, default_cast()) {
        return;
    }
    let Ok(stand) = player.single() else {
        return;
    };
    *done = true;
    let count = crate::base::dev::get("RENTEARTH_BRAWLERS")
        .and_then(|v| v.parse().ok())
        .unwrap_or(COUNT);
    let Some((name, vitals)) = Vitals::creature(ROW) else {
        warn!("brawlers: npcdb has no {ROW} row with stats");
        return;
    };
    let city = arrival.is_some();
    let feet = stand.translation.y;
    for post in POSTS.iter().cycle().take(count) {
        // Nearer, where the floor the player is on does not reach so far.
        let (at, floor) = [1.0, 0.6, 0.3]
            .into_iter()
            .find_map(|share| {
                let at = stand.translation.xz() + *post * share;
                let floor = match city {
                    true => (solids.top(at, feet + FLOOR_WITHIN))
                        .filter(|top| feet - top < FLOOR_WITHIN)?,
                    false => crate::world::terrain::height(at.x, at.y),
                };
                Some((at, floor))
            })
            .unwrap_or((stand.translation.xz() + *post * 0.1, feet));
        let brawler = commands
            .spawn((
                Name::new(name.clone()),
                Npc(ROW.into()),
                Brawler::default(),
                Foe,
                Targetable,
                Shootable {
                    centre: 1.1,
                    radius: 0.45,
                },
                vitals,
                Figure {
                    yaw: yaw_of(-*post),
                    on: city.then_some(floor),
                    ..default()
                },
                crate::items::gear::Wears::parse(OUTFIT),
                Transform::from_xyz(at.x, floor, at.y),
            ))
            .id();
        embody(&mut commands, brawler);
    }
}

/// One emptied of health is nobody's to fight from then on, in a move or not.
#[allow(clippy::type_complexity)]
fn fell(mut commands: Commands, brawlers: Query<(Entity, &Vitals), (With<Brawler>, With<Foe>)>) {
    for (entity, vitals) in &brawlers {
        if vitals.health.now <= 0.0 {
            commands
                .entity(entity)
                .remove::<(Foe, Targetable, Shootable, Selected)>();
        }
    }
}

type Brawling = (
    Entity,
    &'static mut Brawler,
    &'static mut Figure,
    &'static mut Transform,
    Option<&'static Body>,
    &'static Vitals,
    &'static Struck,
    Option<&'static Cast>,
);

/// Seconds yet to let the player be, having had `left` to: all of them
/// while they are `held` in a move, or down by one.
fn spared(left: f32, held: bool, dt: f32) -> f32 {
    if held { SPARES } else { (left - dt).max(0.0) }
}

/// Each goes for the player near enough and on their feet, and makes a
/// move once it is placed for one; emptied of health it falls and, after a
/// while, goes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn brawl(
    mut commands: Commands,
    time: Res<Time>,
    models: Res<Models>,
    solids: Solids,
    sight: Sight,
    player: Query<(Entity, &Transform, &Figure, Option<&Cast>), (Afoot, Without<Pair>)>,
    mut brawlers: Query<Brawling, (Without<Player>, Without<Pair>)>,
    mut spares: Local<f32>,
) {
    let dt = time.delta_secs();
    let mut target = player.single().ok();
    let held = target.is_none_or(|(.., them, _)| them.helpless());
    *spares = spared(*spares, held, dt);
    for (entity, mut brawler, mut figure, mut place, body, vitals, struck, cast) in &mut brawlers {
        figure.struck += dt;
        figure.fallen = figure.fallen.map(|since| since + dt);
        if vitals.health.now <= 0.0 {
            figure.floored = false;
            if figure.fallen.is_none() && figure.getting_up.is_none() {
                figure.strike(place.translation, struck.from, Force::Hard);
                figure.fallen = Some(0.0);
            }
            figure.getting_up = None;
            if figure.fallen.is_some_and(|since| since > LIES) && !sight.sees(place.translation) {
                commands.entity(entity).despawn();
            }
            continue;
        }
        if let Some(into) = figure.getting_up {
            figure.getting_up = (into + dt < GETS_UP + 1.0).then_some(into + dt);
            continue;
        }
        if figure.fallen.is_some() {
            continue;
        }
        brawler.wait -= dt;
        let quarry = target.filter(|(_, at, them, _)| {
            melee::free(them) && at.translation.distance(place.translation) < AGGRO
        });
        let Some((them, at, theirs, their_cast)) = quarry else {
            figure.speed = eased(figure.speed, 0.0, dt);
            advance(&mut place, &mut figure, body, dt, None, &solids, false);
            continue;
        };
        let to = (at.translation - place.translation).xz();
        let off = to.length();
        let wanted = match off {
            off if off > RUNS_FROM && brawler.moves % 3 == 2 => SPRINT,
            off if off > RUNS_FROM => RUN,
            off if off > CLOSE => WALK,
            _ => 0.0,
        };
        figure.yaw = turned(figure.yaw, yaw_of(to / off.max(1e-3)), dt);
        figure.speed = eased(figure.speed, wanted, dt);
        advance(&mut place, &mut figure, body, dt, None, &solids, false);
        if brawler.wait > 0.0 || *spares > 0.0 {
            continue;
        }
        let mine = cast.map_or(default_cast(), |c| c.0.as_str());
        let theirs_cast = their_cast.map_or(default_cast(), |c| c.0.as_str());
        let Some((mv, off, askew)) = melee::choose(
            &models,
            mine,
            Pace::of(figure.speed),
            (place.translation, figure.yaw),
            (at.translation, theirs.yaw),
        ) else {
            continue;
        };
        let stand = (place.translation, figure.yaw);
        if off < REACH
            && askew < ASKEW
            && melee::free(&figure)
            && melee::room(&solids, &models, mine, mv, stand, at.translation)
            && melee::grapple(
                &mut commands,
                &models,
                mv,
                (entity, place.translation, figure.yaw, mine),
                (them, at.translation, theirs.yaw, theirs_cast),
            )
        {
            brawler.wait = BETWEEN;
            brawler.moves += 1;
            target = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_wait_for_the_player_to_be_set_down_and_for_a_move_to_make() {
        assert!(!set_down(Some(&Arrival::Holding)));
        assert!(!set_down(Some(&Arrival::Settling(2))));
        assert!(set_down(Some(&Arrival::Arrived)));
        assert!(set_down(None), "no city");
        assert!(!melee::knows(&Models::default(), default_cast()));
    }

    #[test]
    fn one_let_up_is_let_be_a_while_from_when_they_stand() {
        let mut left = spared(0.0, true, 0.1);
        left = spared(left, true, 60.0);
        left = spared(left, false, SPARES - 0.5);
        assert!(left > 0.0);
        assert_eq!(spared(left, false, 1.0), 0.0);
    }

    #[test]
    fn one_taken_down_dead_is_no_foe_though_still_in_the_move() {
        let mut app = App::new();
        app.add_systems(Update, fell);
        let shot = Shootable {
            centre: 1.1,
            radius: 0.45,
        };
        let brawler = |vitals| (Brawler::default(), Foe, Targetable, shot, vitals);
        let well = Vitals::adventurer();
        let mut dead = well;
        dead.health.now = 0.0;
        let [well, dead] = [well, dead].map(|v| app.world_mut().spawn(brawler(v)).id());
        let down = Figure {
            fallen: Some(1.0),
            ..default()
        };
        app.world_mut().entity_mut(dead).insert(down);
        app.update();
        let world = app.world();
        assert!(world.get::<Foe>(well).is_some());
        let dead = world.entity(dead);
        assert!(!dead.contains::<Foe>());
        assert!(!dead.contains::<Targetable>() && !dead.contains::<Shootable>());
    }
}
