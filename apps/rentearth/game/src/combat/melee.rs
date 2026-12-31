//! Paired melee: takedowns, shoves and tackles, two sequences from one origin
//! (`bake/anim_packs/paired.txt`) played on two figures lined up by what
//! carried each in the sample, the one it is done to going down into a getting up.

use bevy::prelude::*;

use crate::actors::figure::Figure;
use crate::actors::model::{Cast, FACING, LANDS_IN, Models, OwnClock, Weapon, default_cast};
use crate::actors::people::{Player, borne};
use crate::actors::vitals::Vitals;
use crate::combat::hostile::Foe;
use crate::places::solid::{STEP, Solids};
use crate::world::anchor::{Carried, CarryApp, Rebased};

pub struct MeleePlugin;

impl Plugin for MeleePlugin {
    fn build(&self, app: &mut App) {
        app.carry::<Pair>()
            .configure_sets(
                Update,
                Grappling
                    .after(crate::actors::people::walk)
                    .before(crate::actors::model::Posing),
            )
            .add_systems(Update, (take_down, drive).chain().in_set(Grappling));
    }
}

/// Where the pairs are moved, after the figures' own going and before they
/// are posed.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Grappling;

/// How fast the one who does it is going: a move is made from a stand, a
/// walk, a run or a sprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Stand,
    Walk,
    Run,
    Sprint,
}

impl Pace {
    pub fn of(speed: f32) -> Self {
        match speed {
            s if s < 0.6 => Self::Stand,
            s if s < 3.5 => Self::Walk,
            s if s < 6.2 => Self::Run,
            _ => Self::Sprint,
        }
    }
}

/// A move: its name, the sequence of the one who does it and of the one it
/// is done to, and the pace it is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub name: &'static str,
    pub by: &'static str,
    pub on: &'static str,
    pub pace: Pace,
}

const fn of(name: &'static str, by: &'static str, on: &'static str, pace: Pace) -> Move {
    Move { name, by, on, pace }
}

/// Every move, each from the front, the back, the left and the right of the
/// one it is done to.
pub const MOVES: [Move; 20] = [
    of(
        "takedown_stand_f",
        "takedown_stand_f_a",
        "takedown_stand_f_v",
        Pace::Stand,
    ),
    of(
        "takedown_stand_b",
        "takedown_stand_b_a",
        "takedown_stand_b_v",
        Pace::Stand,
    ),
    of(
        "takedown_stand_l",
        "takedown_stand_l_a",
        "takedown_stand_l_v",
        Pace::Stand,
    ),
    of(
        "takedown_stand_r",
        "takedown_stand_r_a",
        "takedown_stand_r_v",
        Pace::Stand,
    ),
    of("shove_f", "shove_f_a", "shove_f_v", Pace::Stand),
    of("shove_b", "shove_b_a", "shove_b_v", Pace::Stand),
    of("shove_l", "shove_l_a", "shove_l_v", Pace::Stand),
    of("shove_r", "shove_r_a", "shove_r_v", Pace::Stand),
    of(
        "takedown_walk_f",
        "takedown_walk_f_a",
        "takedown_walk_f_v",
        Pace::Walk,
    ),
    of(
        "takedown_walk_b",
        "takedown_walk_b_a",
        "takedown_walk_b_v",
        Pace::Walk,
    ),
    of(
        "takedown_walk_l",
        "takedown_walk_l_a",
        "takedown_walk_l_v",
        Pace::Walk,
    ),
    of(
        "takedown_walk_r",
        "takedown_walk_r_a",
        "takedown_walk_r_v",
        Pace::Walk,
    ),
    of(
        "takedown_run_f",
        "takedown_run_f_a",
        "takedown_run_f_v",
        Pace::Run,
    ),
    of(
        "takedown_run_b",
        "takedown_run_b_a",
        "takedown_run_b_v",
        Pace::Run,
    ),
    of(
        "takedown_run_l",
        "takedown_run_l_a",
        "takedown_run_l_v",
        Pace::Run,
    ),
    of(
        "takedown_run_r",
        "takedown_run_r_a",
        "takedown_run_r_v",
        Pace::Run,
    ),
    of("tackle_f", "tackle_f_a", "tackle_f_v", Pace::Sprint),
    of("tackle_b", "tackle_b_a", "tackle_b_v", Pace::Sprint),
    of("tackle_l", "tackle_l_a", "tackle_l_v", Pace::Sprint),
    of("tackle_r", "tackle_r_a", "tackle_r_v", Pace::Sprint),
];

pub fn named(name: &str) -> Option<Move> {
    MOVES.into_iter().find(|m| m.name == name)
}

/// Seconds the one it is done to is brought onto its mark over, from where
/// it stood; metres and radians off it within which a move is made.
const WARP: f32 = 0.3;
const REACH: f32 = 1.2;
const ASKEW: f32 = 1.4;
/// Metres away within which the player looks for one to take down.
const NEAR: f32 = 8.0;
/// What being taken down takes off one, and metres over its feet that nothing
/// may stand between the two.
const TAKES: f32 = 35.0;
const CHEST: f32 = 1.1;

/// On each of two figures a move is played between.
#[derive(Component, Clone, Debug)]
pub struct Pair {
    pub with: Entity,
    pub by: bool,
    pub clip: &'static str,
    pub into: f32,
    cast: String,
    origin: Vec3,
    yaw: f32,
    warp: (Vec2, f32),
    started: bool,
    /// The move took all the health it had left.
    killed: bool,
}

impl Carried for Pair {
    fn carry(&mut self, by: &Rebased) {
        self.origin.carry(by);
        self.yaw += by.yaw();
    }
}

/// Where a move's origin is, turned how, for one doing it standing at `at`
/// facing `yaw`; and where the one it is done to is to be, facing how.
pub fn lined_up(
    models: &Models,
    cast: &str,
    mv: Move,
    at: Vec3,
    yaw: f32,
) -> Option<(Vec3, f32, Vec3, f32)> {
    let by = models.carried(cast, mv.by, 0.0)?;
    let on = models.carried(cast, mv.on, 0.0)?;
    let origin_yaw = yaw - by.turn;
    let turn = Quat::from_rotation_y(origin_yaw + FACING);
    let origin = at - turn * Vec3::new(by.at.x, 0.0, by.at.y);
    let victim = origin + turn * Vec3::new(on.at.x, 0.0, on.at.y);
    Some((origin, origin_yaw, victim, origin_yaw + on.turn))
}

fn off_turn(a: f32, b: f32) -> f32 {
    let off = a - b;
    off.sin().atan2(off.cos())
}

/// Of the moves made from `pace`, the one that brings the one done to least
/// far off where it stands: the move, and metres and radians it is off.
pub fn choose(
    models: &Models,
    cast: &str,
    pace: Pace,
    by: (Vec3, f32),
    on: (Vec3, f32),
) -> Option<(Move, f32, f32)> {
    MOVES
        .into_iter()
        .filter(|mv| mv.pace == pace)
        .filter_map(|mv| {
            let (_, _, at, yaw) = lined_up(models, cast, mv, by.0, by.1)?;
            Some((mv, at.xz().distance(on.0.xz()), off_turn(on.1, yaw).abs()))
        })
        .min_by(|a, b| (a.1 + 0.5 * a.2).total_cmp(&(b.1 + 0.5 * b.2)))
}

/// Whether a character has both sides of any move.
pub fn knows(models: &Models, cast: &str) -> bool {
    let has = |clip| models.gripping(cast, clip).is_some();
    MOVES.iter().any(|mv| has(mv.by) && has(mv.on))
}

/// Whether a figure is free to take part in a move.
pub fn free(figure: &Figure) -> bool {
    !figure.helpless()
        && figure.aloft.is_none()
        && figure.climb.is_none()
        && figure.rolling.is_none()
        && !figure.swimming
        && !figure.seated
}

/// Whether there is room for a move: nothing between the two, both on the
/// one floor, and the one it is done to clear of the props on its mark.
pub fn room(
    solids: &Solids,
    models: &Models,
    cast: &str,
    mv: Move,
    by: (Vec3, f32),
    on: Vec3,
) -> bool {
    let Some((_, _, mark, _)) = lined_up(models, cast, mv, by.0, by.1) else {
        return false;
    };
    let mark = mark.with_y(on.y);
    let chest = Vec3::Y * CHEST;
    (by.0.y - on.y).abs() <= STEP
        && !solids.between(by.0 + chest, on + chest)
        && !solids.between(by.0 + chest, mark + chest)
        && solids.room(mark)
}

/// A move begun between two figures: the one it is done to is brought onto
/// its mark from where it stands.
pub fn grapple(
    commands: &mut Commands,
    models: &Models,
    mv: Move,
    by: (Entity, Vec3, f32, &str),
    on: (Entity, Vec3, f32, &str),
) -> bool {
    let Some((origin, yaw, at, faces)) = lined_up(models, by.3, mv, by.1, by.2) else {
        return false;
    };
    if models.gripping(on.3, mv.on).is_none() {
        return false;
    }
    let pair = |with, by: bool, clip, cast: &str, warp| Pair {
        with,
        by,
        clip,
        into: 0.0,
        cast: cast.to_owned(),
        origin,
        yaw,
        warp,
        started: false,
        killed: false,
    };
    info!("melee: {} by {} on {}", mv.name, by.0, on.0);
    let doing = pair(on.0, true, mv.by, by.3, (Vec2::ZERO, 0.0));
    let done = pair(
        by.0,
        false,
        mv.on,
        on.3,
        (on.1.xz() - at.xz(), off_turn(on.2, faces)),
    );
    commands.queue(move |world: &mut World| join(world, doing, done));
    true
}

/// Two figures made a pair, if neither is one of another by now.
fn join(world: &mut World, doing: Pair, done: Pair) {
    let (by, on) = (done.with, doing.with);
    let free = |who: Entity| (world.get_entity(who)).is_ok_and(|who| !who.contains::<Pair>());
    if by != on && free(by) && free(on) {
        world.entity_mut(by).insert(doing);
        world.entity_mut(on).insert(done);
    }
}

/// Let go of by its pair: on its feet it is its own again, and down it lies
/// and gets up as one floored does, or stays there if it is `dead`.
fn release(figure: &mut Figure, dead: bool) {
    figure.gripped = None;
    figure.thrown = None;
    figure.floored = figure.fallen.is_some() && !dead;
}

/// Of one of a pair, whether it is done with before its sequence is.
#[derive(Clone, Copy, Debug, Default)]
struct Parting {
    /// Its sequence is not there, or the other is not.
    lost: bool,
    /// It goes down by the move, and by anything already.
    falls: bool,
    down: bool,
    dead: bool,
    /// The other is dead, and does the move to it.
    thrower_dead: bool,
}

impl Parting {
    fn now(self) -> bool {
        self.lost || self.thrower_dead || (!self.falls && (self.down || self.dead))
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

type Grappled = (
    Entity,
    &'static mut Pair,
    &'static mut Figure,
    &'static mut Transform,
    Option<&'static mut Vitals>,
    Has<OwnClock>,
);

/// Each of a pair moved and turned as its sequence carried it from the
/// pair's origin, and set going down, or on its feet, by it; let go of once it
/// is down, or has done, or the pair is parted.
fn drive(
    mut commands: Commands,
    time: Res<Time>,
    real: Res<Time<Real>>,
    models: Res<Models>,
    solids: Solids,
    figures: Query<(), With<Figure>>,
    mut pairs: Query<Grappled>,
) {
    let empty = |vitals: &Vitals| vitals.health.now <= 0.0;
    let dead: Vec<Entity> = (pairs.iter())
        .filter(|(_, pair, _, _, vitals, ..)| pair.killed || vitals.is_some_and(empty))
        .map(|(entity, ..)| entity)
        .collect();
    for (entity, mut pair, mut figure, mut place, mut vitals, own_clock) in &mut pairs {
        let dt = match own_clock {
            true => real.delta_secs(),
            false => time.delta_secs(),
        };
        let grip = models.gripping(&pair.cast, pair.clip);
        // The one it is done to goes down, if not by its sequence then
        // from where that leaves it.
        let falls = !pair.by || grip.is_some_and(|grip| grip.falls);
        let parting = Parting {
            lost: grip.is_none() || !figures.contains(pair.with),
            falls,
            down: figure.fallen.is_some(),
            dead: dead.contains(&entity),
            thrower_dead: !pair.by && dead.contains(&pair.with),
        };
        let Some(grip) = grip.filter(|_| !parting.now()) else {
            release(&mut figure, parting.dead);
            commands.entity(entity).remove::<Pair>();
            continue;
        };
        if !pair.started {
            pair.started = true;
            if falls {
                figure.thrown = Some(pair.clip);
            }
            if !pair.by
                && let Some(vitals) = vitals.as_mut()
            {
                vitals.health.spend(TAKES);
                pair.killed = vitals.health.now <= 0.0;
            }
        } else {
            pair.into += dt;
        }
        let into = pair.into;
        let held = match falls {
            true => into.min(grip.lands),
            false => into.min(grip.length),
        };
        let carried = |at: f32| models.carried(&pair.cast, pair.clip, at);
        let Some(now) = carried(held) else {
            continue;
        };
        let turn = Quat::from_rotation_y(pair.yaw + FACING);
        let mut at = pair.origin + turn * Vec3::new(now.at.x, 0.0, now.at.y);
        // Past where it comes down, it goes on as it went, slowing to a stop.
        if falls
            && into > grip.lands
            && let Some(before) = carried(grip.lands - 0.05)
        {
            let went = turn * Vec3::new(now.at.x - before.at.x, 0.0, now.at.y - before.at.y) / 0.05;
            let over = (into - grip.lands).min(LANDS_IN);
            at += went * (over - over * over / (2.0 * LANDS_IN));
        }
        let settling = 1.0 - ease(into / WARP);
        let to = at.xz() + pair.warp.0 * settling;
        // The museum's stage is over the ground, and no prop.
        match own_clock {
            true => place.translation = Vec3::new(to.x, place.translation.y, to.y),
            false => {
                (place.translation, figure.on) = borne(&solids, place.translation, to, dt);
            }
        }
        figure.yaw = pair.yaw + now.turn + pair.warp.1 * settling;
        figure.speed = 0.0;
        let over = match falls {
            true => {
                figure.gripped = None;
                figure.fallen = Some(into);
                into >= grip.lands + LANDS_IN
            }
            false => {
                figure.gripped = Some((pair.clip, into));
                into >= grip.length
            }
        };
        if over {
            release(&mut figure, pair.killed || parting.dead);
            commands.entity(entity).remove::<Pair>();
        }
    }
}

/// V with empty hands takes down the foe the player is placed best for, by
/// the pace the player is going at.
#[allow(clippy::type_complexity)]
fn take_down(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    models: Res<Models>,
    solids: Solids,
    player: Query<
        (Entity, &Transform, &Figure, Option<&Weapon>, Option<&Cast>),
        (
            With<Player>,
            Without<Pair>,
            Without<crate::craft::seat::Sitting>,
            Without<crate::craft::ship::Aboard>,
        ),
    >,
    foes: Query<
        (Entity, &Transform, &Figure, Option<&Cast>),
        (With<Foe>, Without<Pair>, Without<Player>),
    >,
) {
    if !keys.just_pressed(KeyCode::KeyV) {
        return;
    }
    let Ok((me, at, figure, weapon, cast)) = player.single() else {
        return;
    };
    if weapon.is_some_and(|w| w.in_hand()) || !free(figure) {
        return;
    }
    let mine = cast.map_or(default_cast(), |c| c.0.as_str());
    let pace = Pace::of(figure.speed);
    let best = foes
        .iter()
        .filter(|(_, there, foe, _)| free(foe) && there.translation.distance(at.translation) < NEAR)
        .filter_map(|(foe, there, theirs, cast)| {
            let (mv, off, askew) = choose(
                &models,
                mine,
                pace,
                (at.translation, figure.yaw),
                (there.translation, theirs.yaw),
            )?;
            Some((foe, there.translation, theirs.yaw, cast, mv, off, askew))
        })
        .filter(|(.., off, askew)| *off < REACH && *askew < ASKEW)
        .filter(|(_, there, .., mv, _, _)| {
            let by = (at.translation, figure.yaw);
            room(&solids, &models, mine, *mv, by, *there)
        })
        .min_by(|a, b| a.5.total_cmp(&b.5));
    let Some((foe, there, faces, cast, mv, ..)) = best else {
        return;
    };
    let theirs = cast.map_or(default_cast(), |c| c.0.as_str());
    grapple(
        &mut commands,
        &models,
        mv,
        (me, at.translation, figure.yaw, mine),
        (foe, there, faces, theirs),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_move_is_named_once_and_by_its_sequences() {
        for mv in MOVES {
            assert_eq!(MOVES.iter().filter(|m| m.name == mv.name).count(), 1);
            assert_eq!(mv.by, format!("{}_a", mv.name));
            assert_eq!(mv.on, format!("{}_v", mv.name));
        }
        for pace in [Pace::Stand, Pace::Walk, Pace::Run, Pace::Sprint] {
            assert!(MOVES.iter().filter(|m| m.pace == pace).count() >= 4);
        }
    }

    #[test]
    fn the_pace_of_a_move_is_how_fast_it_is_made() {
        assert_eq!(Pace::of(0.0), Pace::Stand);
        assert_eq!(Pace::of(2.04), Pace::Walk);
        assert_eq!(Pace::of(5.08), Pace::Run);
        assert_eq!(Pace::of(7.0), Pace::Sprint);
    }

    #[test]
    fn only_a_figure_on_its_feet_and_about_nothing_else_is_free() {
        assert!(free(&Figure::default()));
        let down = Figure {
            fallen: Some(0.0),
            ..default()
        };
        assert!(!free(&down));
        let held = Figure {
            gripped: Some(("shove_f_a", 0.2)),
            ..default()
        };
        assert!(!free(&held));
        let mut reeling = Figure::default();
        reeling.stun(2.0);
        assert!(!free(&reeling));
    }

    fn pair(with: Entity, by: bool) -> Pair {
        Pair {
            with,
            by,
            clip: "shove_f_a",
            into: 0.0,
            cast: String::new(),
            origin: Vec3::ZERO,
            yaw: 0.0,
            warp: (Vec2::ZERO, 0.0),
            started: false,
            killed: false,
        }
    }

    #[test]
    fn one_is_taken_hold_of_by_one_at_a_time() {
        let mut world = World::new();
        let [one, two, prey] = [(); 3].map(|()| world.spawn_empty().id());
        for by in [one, two] {
            join(&mut world, pair(prey, true), pair(by, false));
        }
        assert_eq!(world.get::<Pair>(prey).unwrap().with, one);
        assert!(world.get::<Pair>(two).is_none());
        world.despawn(prey);
        join(&mut world, pair(prey, true), pair(two, false));
        assert!(world.get::<Pair>(two).is_none(), "gone by then");
    }

    #[test]
    fn one_let_go_of_lies_to_get_up_or_lies_dead_and_is_gripped_no_more() {
        let mut standing = Figure {
            gripped: Some(("shove_f_a", 0.2)),
            thrown: Some("shove_f_v"),
            ..default()
        };
        release(&mut standing, false);
        assert!(free(&standing) && standing.thrown.is_none());
        for dead in [false, true] {
            let mut down = Figure {
                fallen: Some(2.0),
                ..default()
            };
            release(&mut down, dead);
            assert_eq!(down.floored, !dead);
            assert!(down.fallen.is_some());
        }
    }

    #[test]
    fn a_pair_is_parted_by_what_ends_it_and_by_no_takedown_that_kills() {
        assert!(!Parting::default().now());
        let dies_of_it = Parting {
            falls: true,
            down: true,
            dead: true,
            ..default()
        };
        assert!(!dies_of_it.now(), "it goes down by its sequence");
        for parting in [
            Parting {
                lost: true,
                ..dies_of_it
            },
            Parting {
                thrower_dead: true,
                ..dies_of_it
            },
            Parting {
                dead: true,
                ..default()
            },
            Parting {
                down: true,
                ..default()
            },
        ] {
            assert!(parting.now(), "{parting:?}");
        }
    }
}
