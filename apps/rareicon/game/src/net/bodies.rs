//! Dresses replicated bodies and keeps them where the server says. Online, our
//! own character is also one of these (`spawn_player` does not run), so this is
//! the only place a [`Player`] is made.

use std::collections::VecDeque;

use crate::iso::Sprite;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use lightyear::core::time::TickDelta;
use lightyear::prelude::{
    FrameInterpolate, FrameInterpolationHistory, InterpolationSystems, InterpolationTimeline,
    LocalTimeline, Replicated, RollbackSystems, VisualCorrection,
};
use mmorpg_net::dim2::{Companion, Gait, Position, SNAP_DISTANCE, Velocity as Sent};
use mmorpg_net::{Health as SentHealth, NpcId, Outfit, PlayerId, PlayerName};

use crate::GameSet;
use crate::actor::attire::Worn;
use crate::actor::duty::{Duty, Marching};
use crate::actor::memao::Look;
use crate::actor::player::{Player, Velocity, body};
use crate::actor::vitals::{Dead, Health, Mirrored, Pool};
use crate::scenery::flora::sort_z_at;

/// World pixels above the body's feet, which is where its origin is, clear of
/// [`OVER_HEAD`].
const PLATE_HEIGHT: f32 = BAR_HEIGHT + 7.0;

/// World units; about fifteen screen pixels at `camera::PIXEL_ZOOM`.
const PLATE_SIZE: f32 = 5.0;

const PLATE_COLOUR: Color = Color::srgb(0.86, 0.9, 0.96);

/// World pixels.
const BAR_WIDE: f32 = 24.0;

const BAR_TALL: f32 = 2.0;

/// The bar sits on the head and the name sits above the bar, so a body's own
/// two labels stack in one order rather than reading as one block.
const BAR_HEIGHT: f32 = crate::actor::ailment::OVER_HEAD;

const BAR_FULL: Color = Color::srgb(0.51, 0.78, 0.42);
const BAR_TROUGH: Color = Color::srgba(0.05, 0.05, 0.07, 0.72);

pub struct BodiesPlugin;

impl Plugin for BodiesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            // After movement so the server's answer overwrites offline
            // `apply_velocity`; after interpolation or remote bodies are a frame
            // stale; before the camera or it chases where we were.
            ((walk_gaits, dress, follow_server, hold_crew).chain(), plate)
                .after(GameSet::Movement)
                .after(InterpolationSystems::All)
                .before(GameSet::Camera),
        )
        // Lightyear's blended, corrected value only exists here, after it has
        // written it and before anything draws.
        .add_systems(
            PostUpdate,
            draw_predicted
                .after(RollbackSystems::VisualCorrection)
                .before(TransformSystems::Propagate),
        )
        // After `Simulate`, whose offline `mend` would otherwise be what the
        // HUD draws, and before `Present` so it draws the server's number
        // the frame it arrives.
        .add_systems(
            Update,
            (follow_health, follow_death, show_bars, fill_bars)
                .chain()
                .after(GameSet::Simulate)
                .after(InterpolationSystems::All)
                .before(GameSet::Present),
        )
        .init_resource::<GaitsDrawnAt>();
    }
}

#[derive(Component)]
pub struct Dressed;

/// Also set on bodies judged not to need a plate.
#[derive(Component)]
struct Plated;

/// Carries whatever holds the health it reads, so resizing bars needs no walk
/// back up `ChildOf`: the body itself, or a creature's art.
#[derive(Component)]
pub(crate) struct Bar(Entity);

impl Bar {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub(crate) fn of(&self) -> Entity {
        self.0
    }
}

/// Where a body's bar goes, and whose health it reads. The bar itself exists
/// only in a fight: hidden, its sprites and their cards were still paid for
/// on every body in a war.
#[derive(Component)]
pub(crate) struct BarSpot {
    pub(crate) of: Entity,
    pub(crate) over: f32,
}

/// The trough and the fill over a body in a fight.
#[derive(Component)]
pub(crate) struct BarUp([Entity; 2]);

/// What a plate needs: whose body it is, what it is called, and whether the
/// server keeps health for it.
type Named = (
    Entity,
    Option<&'static PlayerId>,
    &'static PlayerName,
    Option<&'static SentHealth>,
);

/// What dressing a replicated body needs: whose it is, whether it is somebody's
/// companion or one of the server's own people, where it stands and what it
/// wears.
type Arriving = (
    Entity,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    Option<&'static NpcId>,
    &'static Position,
    Option<&'static Outfit>,
    Option<&'static PlayerName>,
);

/// Waits for [`Me`](super::connect::Me): until then our own body cannot be
/// told from anyone else's, and ours alone takes the keys and the camera.
fn dress(
    me: Option<Res<super::connect::Me>>,
    adventure: Option<Res<crate::front::Adventure>>,
    eight_way: Option<Res<crate::actor::adventurer::Body>>,
    // A person, somebody's companion, or a villager. Anything else replicated
    // is drawn by whatever owns it, and dressing it here would put a rig on a
    // creature.
    bodies: Query<
        Arriving,
        (
            Without<Dressed>,
            Or<(With<PlayerId>, With<Companion>, With<NpcId>)>,
        ),
    >,
    mut commands: Commands,
) {
    let Some(me) = me else {
        return;
    };

    for (entity, id, _, npc, position, outfit, called) in bodies.iter() {
        let ours = id.is_some_and(|id| id.0 == me.0.player_id);
        // With no `Look` there is nothing for `memao::dress` to hang.
        let adventurer = match (ours && adventure.is_some(), eight_way.as_deref()) {
            (false, _) => None,
            (true, Some(drawn)) => Some(drawn),
            (true, None) => continue,
        };
        // The server's outfit for our body too, or we see a different person
        // in the mirror than everyone else does.
        let who = outfit.map_or(0, |outfit| outfit.0 as usize);

        let mut body_commands = commands.entity(entity);
        body_commands.insert((
            Dressed,
            // Its health is the server's -- see `follow_health` -- so the
            // offline rules that spend and refill a pool keep their hands off.
            Mirrored,
            body(),
        ));
        match adventurer {
            // Drawn by the adventurer's sheets, but what it wears is still
            // what the rules read: the axe a tree asks, the pick a vein does.
            Some(drawn) => {
                body_commands.insert((
                    crate::actor::adventurer::player_body(drawn, position.0),
                    Worn::nth(who),
                ));
            }
            None => {
                body_commands.insert((
                    born_as(Look::nth(who), npc),
                    Worn::nth(who),
                    Transform::from_translation(position.0.extend(sort_z_at(position.0.y))),
                ));
            }
        }

        if ours {
            body_commands.insert((Player, Duty::default(), Marching::default()));
        }
        // A villager by the name the server sent, each their own; anybody
        // else by their row's.
        if let Some(npc) = npc {
            let row = rareicon_world::sheet::NpcId(npc.0);
            let name = called
                .filter(|_| rareicon_world::villagers::carries_purse(row))
                .map(|called| rareicon_world::names::intern(&called.0))
                .or_else(|| {
                    rareicon_world::squad::raised_from()
                        .into_iter()
                        .chain(rareicon_world::squad::magi_raised_from())
                        .find(|(row, _)| row.0 == npc.0)
                        .map(|(_, name)| name)
                })
                .or_else(|| {
                    rareicon_world::crew::raised_from()
                        .filter(|(row, _)| row.0 == npc.0)
                        .map(|(_, name)| name)
                })
                .unwrap_or("Villager");
            body_commands.insert((
                crate::scenery::harvest::Folk(name),
                crate::actor::blood::Veins(rareicon_world::sheet::NpcId(npc.0).blood()),
            ));
            if !rareicon_world::villagers::answers(rareicon_world::sheet::NpcId(npc.0)) {
                body_commands.insert(crate::scenery::harvest::Unanswering);
            }
        }
        // No `Duty` for a companion, deliberately: `duty::march` walks
        // anything carrying one, and the server is already walking these.
    }
}

/// `look` born as its row's kin, where the row names one the pack draws.
fn born_as(look: Look, npc: Option<&NpcId>) -> Look {
    match npc
        .and_then(|npc| rareicon_world::sheet::NpcId(npc.0).kin())
        .and_then(crate::actor::memao::kin_called)
    {
        Some(kin) => look.born(kin),
        None => look,
    }
}

/// Marks a body dead, or alive again, by the server's copy of its health:
/// `vitals::strike` does not run against a body the server owns.
fn follow_death(
    mut commands: Commands,
    bodies: Query<(Entity, &SentHealth, Has<Dead>), With<Dressed>>,
) {
    for (entity, sent, down) in bodies.iter() {
        match (sent.current == 0, down) {
            (true, false) => {
                commands.entity(entity).insert(Dead);
            }
            // `session::rise` is what refills it, so this is a respawn rather
            // than a heal: the server does not give a corpse a point back.
            (false, true) => {
                commands.entity(entity).remove::<Dead>();
            }
            _ => {}
        }
    }
}

/// The wire and a local pool both count tenths (`stats::SCALE`), so this is
/// a copy and nothing more.
pub(crate) fn from_wire(current: u16, max: u16) -> Pool {
    let most = u32::from(max);
    let mut pool = Pool::new(most);
    pool.take(most - u32::from(current.min(max)));
    pool
}

/// A child so the plate despawns with the body. Waits for [`Dressed`]: a name
/// can land before the `Transform`, and parenting to an entity without one is
/// bevy's B0004 with the plate drawn at the origin.
fn plate(
    named: Query<Named, (With<Dressed>, Without<Plated>)>,
    me: Option<Res<super::connect::Me>>,
    mut commands: Commands,
) {
    let Some(me) = me else {
        return;
    };

    for (entity, id, name, health) in named.iter() {
        commands.entity(entity).insert(Plated);
        if id.is_some_and(|id| id.0 == me.0.player_id) {
            continue;
        }

        commands.entity(entity).with_children(|body| {
            body.spawn((
                Text2d::new(name.0.clone()),
                TextFont {
                    font_size: FontSize::Px(PLATE_SIZE),
                    ..default()
                },
                TextColor(PLATE_COLOUR),
                Transform::from_xyz(0.0, PLATE_HEIGHT, 1.0),
            ));
        });

        // A bar only for a body the server keeps health for. A companion has
        // none yet, and an empty trough that never moves reads as one that is
        // broken.
        if health.is_some() {
            commands.entity(entity).insert(BarSpot {
                of: entity,
                over: BAR_HEIGHT,
            });
        }
    }
}

fn raise_bar(commands: &mut Commands, body: Entity, spot: &BarSpot) {
    let trough = commands
        .spawn((
            ChildOf(body),
            Sprite::from_color(BAR_TROUGH, Vec2::new(BAR_WIDE, BAR_TALL)),
            Transform::from_xyz(0.0, spot.over, 1.0),
        ))
        .id();

    // Left-anchored so shrinking empties from the right.
    let fill = commands
        .spawn((
            ChildOf(body),
            Bar(spot.of),
            Sprite::from_color(BAR_FULL, Vec2::new(BAR_WIDE, BAR_TALL)),
            bevy::sprite::Anchor::CENTER_LEFT,
            Transform::from_xyz(-BAR_WIDE / 2.0, spot.over, 2.0),
        ))
        .id();
    commands.entity(body).insert(BarUp([trough, fill]));
}

/// [`SentHealth`] is the server's fact; `vitals::Health` is what the UI reads.
/// Every frame rather than on change, since local `vitals::recover` would
/// otherwise drift from the server between updates. Death is not decided here.
fn follow_health(mut bodies: Query<(&SentHealth, &mut Health), With<Dressed>>) {
    for (sent, mut health) in bodies.iter_mut() {
        health.set_if_neq(Health(from_wire(sent.current, sent.max)));
    }
}

/// Off the local health each bar names, which is the server's copy by the
/// time this runs: a body's from [`follow_health`], a creature's from
/// `net::beasts`. Only a bar whose health moved is resized.
pub(crate) fn fill_bars(healths: Query<Ref<Health>>, mut bars: Query<(Ref<Bar>, &mut Sprite)>) {
    for (bar, mut drawn) in bars.iter_mut() {
        let Ok(health) = healths.get(bar.0) else {
            continue;
        };
        if !health.is_changed() && !bar.is_added() {
            continue;
        }
        let left = health.now() as f32 / health.most().max(1) as f32;
        let size = Some(Vec2::new(BAR_WIDE * left, BAR_TALL));
        if drawn.custom_size != size {
            drawn.custom_size = size;
        }
    }
}

/// A body's health is read over its head only in a fight; out of one its
/// name is enough.
pub(crate) fn show_bars(
    mut commands: Commands,
    time: Res<Time>,
    fray: Option<Res<crate::ui::hud::Fray>>,
    bodies: Query<(Entity, &BarSpot, Option<&BarUp>)>,
) {
    let now = time.elapsed_secs();
    for (body, spot, up) in &bodies {
        let fighting = fray
            .as_ref()
            .is_some_and(|fray| fray.fighting(spot.of, now));
        match (fighting, up) {
            (true, None) => raise_bar(&mut commands, body, spot),
            (false, Some(up)) => {
                for part in up.0 {
                    commands.entity(part).try_despawn();
                }
                commands.entity(body).remove::<BarUp>();
            }
            _ => {}
        }
    }
}

/// Where the server's [`Position`] and velocity become local. Our own body is
/// drawn between its last two ticks, less this frame's share of any
/// correction.
///
/// Aboard, on the deck at the hour the ship is drawn at, and before the
/// camera follows it, or the ship shakes in the view.
fn follow_server(
    fixed: Res<Time<Fixed>>,
    ticked: Option<Res<crate::net::intent::Ticked>>,
    gaits_at: Res<GaitsDrawnAt>,
    mut bodies: Query<
        (
            &Position,
            &Sent,
            &mut Transform,
            &mut Velocity,
            Option<&FrameInterpolationHistory<Position>>,
            Option<&VisualCorrection<Position>>,
            Option<&mmorpg_net::dim2::Storey>,
            Has<Heard>,
        ),
        With<Dressed>,
    >,
) {
    let overstep = fixed.overstep_fraction().clamp(0.0, 1.0);
    let aboard = mmorpg_net::dim2::Storey::ABOARD;
    for (position, sent, mut transform, mut velocity, history, correction, storey, gaited) in
        bodies.iter_mut()
    {
        let between = history.and_then(|history| between_ticks(history, overstep));
        let at = between.unwrap_or(position.0)
            + correction.map_or(Vec2::ZERO, |correction| correction.error.0);
        let at = match (storey, ticked.as_deref()) {
            (Some(on), Some(ticked)) if *on == aboard => {
                let then = match (gaited, between) {
                    (true, _) => gaits_at.0,
                    (false, Some(_)) => rareicon_world::WorldTime {
                        elapsed: ticked.was.elapsed
                            + (ticked.now.elapsed - ticked.was.elapsed) * f64::from(overstep),
                    },
                    (false, None) => ticked.now,
                };
                rareicon_world::structures::ride(at, aboard, then, crate::iso::now())
            }
            _ => at,
        };
        // Depth is a function of where a body is standing, so it has to be
        // rewritten every time it moves. Set once at dress, it freezes at the
        // spawn row and the body sorts against the scenery it was born beside
        // rather than the scenery it is walking through.
        let translation = at.extend(sort_z_at(at.y));
        if transform.translation != translation {
            transform.translation = translation;
        }
        if velocity.0 != sent.0 {
            velocity.0 = sent.0;
        }
    }
}

/// A body the server sends as a [`Gait`], placed where its gait has it, only
/// when sent from a server. At the hour every other body is drawn at: on this
/// frame's clock it would run on a round trip past each stop.
///
/// Walked on at its gait's pace and eased onto it: a fresh gait starts up to
/// `KEEPS_PACE` off where the last one had the body.
fn walk_gaits(
    mut commands: Commands,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    interpolation: Option<Res<InterpolationTimeline>>,
    mut drawn_at: ResMut<GaitsDrawnAt>,
    mut walkers: Query<
        (Entity, Ref<Gait>, Option<&mut Heard>, Option<&mut Position>),
        With<Replicated>,
    >,
) {
    let behind = timeline
        .zip(interpolation)
        .map_or(0.0, |(ours, drawn)| trails(&ours, &drawn, &fixed));
    let then = rareicon_world::WorldTime {
        elapsed: crate::iso::now().elapsed - behind,
    };
    if drawn_at.0 != then {
        drawn_at.0 = then;
    }
    let step = time.delta_secs();
    for (body, sent, heard, at) in &mut walkers {
        let gait = match heard {
            Some(mut heard) => {
                if sent.is_changed() {
                    heard.hear(*sent);
                }
                heard.at(then).unwrap_or(*sent)
            }
            None => {
                commands.entity(body).insert(Heard(VecDeque::from([*sent])));
                *sent
            }
        };
        let to = gait.at(then);
        let Some(mut at) = at else {
            commands.entity(body).insert(Position(to));
            continue;
        };
        let gap = at.0.distance(to);
        if gap > SNAP_DISTANCE {
            debug!("{body} snapped {gap:.0}px onto its gait");
        }
        at.set_if_neq(Position(drawn_toward(at.0, to, gait.velocity, step)));
    }
}

/// Where a walker drawn at `at` is drawn after `step` seconds, its gait
/// having it at `to` and walking at `velocity`: walked on, then eased onto
/// the gait no faster than [`CATCHES_UP`], so a late gait is closed at a run
/// rather than in a jump.
fn drawn_toward(at: Vec2, to: Vec2, velocity: Vec2, step: f32) -> Vec2 {
    if at.distance(to) > SNAP_DISTANCE {
        return to;
    }
    let walked = at + velocity * step;
    let eased = 1.0 - (-step / GAIT_EASE).exp();
    walked + ((to - walked) * eased).clamp_length_max(CATCHES_UP * step)
}

/// Pixels a second a walker may close on its gait over its own pace: about a
/// run, since a stalled tick leaves it a run's worth behind.
const CATCHES_UP: f32 = 120.0;

/// Seconds the interpolation timeline trails our own, which the clock is
/// kept to.
fn trails(ours: &LocalTimeline, drawn: &InterpolationTimeline, fixed: &Time<Fixed>) -> f64 {
    if !drawn.is_synced() {
        return 0.0;
    }
    let behind = TickDelta::from(ours.instant(fixed)) - TickDelta::from(drawn.now);
    match behind.is_positive() {
        true => behind.to_duration(fixed.timestep()).as_secs_f64(),
        false => 0.0,
    }
}

/// The hour [`walk_gaits`] drew this frame's walkers at.
#[derive(Resource, Default)]
struct GaitsDrawnAt(rareicon_world::WorldTime);

/// The gaits a walker was sent that it may not have walked past yet, oldest
/// first.
#[derive(Component, Default)]
struct Heard(VecDeque<Gait>);

/// More than the interpolation delay's worth of ticks, each of which can
/// bring a gait.
const HEARD_AT_MOST: usize = 32;

impl Heard {
    fn hear(&mut self, gait: Gait) {
        if self.0.back() == Some(&gait) {
            return;
        }
        self.0.push_back(gait);
        if self.0.len() > HEARD_AT_MOST {
            self.0.pop_front();
        }
    }

    /// The gait in force at `then`; the earliest heard while every one is
    /// for later.
    fn at(&mut self, then: rareicon_world::WorldTime) -> Option<Gait> {
        while self.0.len() > 1 && self.0[1].since <= then.elapsed {
            self.0.pop_front();
        }
        self.0.front().copied()
    }
}

/// Seconds a walker's drawn place takes to come most of the way onto where
/// its gait has it.
const GAIT_EASE: f32 = 0.08;

/// Which hand of `rareicon_world::crew` a crew body is, worked out once from
/// where the server first put it.
#[derive(Component)]
struct Manning(rareicon_world::crew::Hand);

/// A crew body drawn where its hand stands on this frame's clock, not between
/// the server's ticks: drawn a tick behind, it shook against a deck that is
/// drawn on the clock and moves at a ship's speed.
fn hold_crew(
    mut commands: Commands,
    mut crew: Query<(Entity, &NpcId, &Position, Option<&Manning>, &mut Transform), With<Dressed>>,
) {
    let Some((row, _)) = rareicon_world::crew::raised_from() else {
        return;
    };
    let now = crate::iso::now();
    let mut hands: Option<Vec<rareicon_world::crew::Hand>> = None;
    for (body, npc, sent, manning, mut transform) in &mut crew {
        if npc.0 != row.0 {
            continue;
        }
        let hand = match manning {
            Some(Manning(hand)) => hand.clone(),
            None => {
                let nearest = hands
                    .get_or_insert_with(rareicon_world::crew::hands)
                    .iter()
                    .min_by(|one, other| {
                        let off = |hand: &rareicon_world::crew::Hand| {
                            hand.goal(now).at.distance_squared(sent.0)
                        };
                        off(one).total_cmp(&off(other))
                    })
                    .cloned();
                let Some(hand) = nearest else {
                    continue;
                };
                commands.entity(body).insert(Manning(hand.clone()));
                hand
            }
        };
        let at = hand.goal(now).at;
        transform.translation.x = at.x;
        transform.translation.y = at.y;
        transform.translation.z = sort_z_at(at.y);
    }
}

fn between_ticks(history: &FrameInterpolationHistory<Position>, overstep: f32) -> Option<Vec2> {
    let (Some(was), Some(now)) = (history.previous_value, history.current_value) else {
        return None;
    };
    Some(if was.0.distance(now.0) > SNAP_DISTANCE {
        now.0
    } else {
        was.0.lerp(now.0, overstep)
    })
}

/// A teleport is drawn at its end, not as a streak across the map for a tick.
///
/// Not aboard: [`follow_server`] stood that body on the deck before the camera
/// followed it, and drawn anywhere else here, the view and the body disagreed.
fn draw_predicted(
    mut bodies: Query<
        (
            &Position,
            &FrameInterpolationHistory<Position>,
            &mut Transform,
            Option<&mmorpg_net::dim2::Storey>,
        ),
        (With<Dressed>, With<FrameInterpolate>),
    >,
) {
    for (position, history, mut transform, storey) in bodies.iter_mut() {
        if storey == Some(&mmorpg_net::dim2::Storey::ABOARD) {
            continue;
        }
        let at = match (history.previous_value, history.current_value) {
            (Some(was), Some(now)) if was.0.distance(now.0) > SNAP_DISTANCE => now.0,
            _ => position.0,
        };
        transform.translation.x = at.x;
        transform.translation.y = at.y;
        // Not the depth: `player::sort_by_depth` settled it in `Update`, lift
        // over a trunk and gap between figures included.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `player::sort_by_depth` settles the depth, and nothing here writes a
    /// plain `sort_z_at` back over it.
    #[test]
    fn drawing_a_predicted_body_leaves_the_depth_to_the_sorter() {
        let mut app = App::new();
        app.add_systems(Update, draw_predicted);

        // Whatever the sorter decided, however unlike `sort_z_at` it is.
        let sorted = 12.5;
        let who = app
            .world_mut()
            .spawn((
                Dressed,
                FrameInterpolate,
                Position(Vec2::new(4.0, 40.0)),
                history(Vec2::new(4.0, 32.0), Vec2::new(4.0, 40.0)),
                Transform::from_xyz(0.0, 0.0, sorted),
            ))
            .id();

        app.update();

        let at = app.world().get::<Transform>(who).expect("a body");
        assert_eq!(at.translation.y, 40.0, "it was not drawn where it is");
        assert_eq!(
            at.translation.z, sorted,
            "the depth the sorter settled was overwritten"
        );
    }

    fn history(was: Vec2, now: Vec2) -> FrameInterpolationHistory<Position> {
        FrameInterpolationHistory {
            previous_value: Some(Position(was)),
            current_value: Some(Position(now)),
        }
    }

    #[test]
    fn a_walk_is_drawn_between_its_ticks() {
        let walked = history(Vec2::ZERO, Vec2::new(4.0, 0.0));
        assert_eq!(between_ticks(&walked, 0.25), Some(Vec2::new(1.0, 0.0)));
        assert_eq!(
            between_ticks(&FrameInterpolationHistory::default(), 0.5),
            None
        );
    }

    /// A scout running at a slime and stopping at it, both gaits heard before
    /// the hour it is drawn at reaches the stop: drawn running up to the stop
    /// and standing there, never past it.
    #[test]
    fn a_walker_drawn_late_stops_where_it_stopped() {
        let hour = |elapsed| rareicon_world::WorldTime { elapsed };
        let running = Gait {
            from: Vec2::ZERO,
            velocity: Vec2::new(90.0, 0.0),
            since: 10.0,
        };
        let stopped = Gait::still(Vec2::new(9.0, 0.0), hour(10.1));
        let mut heard = Heard(VecDeque::from([running]));
        heard.hear(stopped);
        let at = |heard: &mut Heard, then: f64| heard.at(hour(then)).unwrap().at(hour(then));
        assert_eq!(at(&mut heard, 10.05), Vec2::new(4.5, 0.0));
        for then in [10.1, 10.2, 10.5] {
            assert_eq!(at(&mut heard, then), Vec2::new(9.0, 0.0), "at {then}");
        }
        assert_eq!(heard.0.len(), 1, "a gait walked past was kept");
    }

    #[test]
    fn a_walker_left_behind_catches_up_at_a_run_not_in_a_jump() {
        let step = 1.0 / 60.0;
        let to = Vec2::new(40.0, 0.0);
        let mut at = Vec2::ZERO;
        let first = drawn_toward(at, to, Vec2::ZERO, step);
        assert!(first.x <= CATCHES_UP * step + 1e-3, "jumped {}", first.x);
        for _ in 0..120 {
            at = drawn_toward(at, to, Vec2::ZERO, step);
        }
        assert!(at.distance(to) < 0.5, "never caught up: {at}");
        let far = drawn_toward(
            Vec2::ZERO,
            Vec2::new(SNAP_DISTANCE + 1.0, 0.0),
            Vec2::ZERO,
            step,
        );
        assert_eq!(far, Vec2::new(SNAP_DISTANCE + 1.0, 0.0), "a teleport slid");
        let walking = drawn_toward(Vec2::ZERO, Vec2::ZERO, Vec2::new(90.0, 0.0), step);
        assert!(walking.x > 0.0, "a walker on its gait stood still");
    }

    #[test]
    fn a_teleport_is_drawn_where_it_landed() {
        let respawned = history(Vec2::new(900.0, 0.0), Vec2::ZERO);
        assert_eq!(between_ticks(&respawned, 0.5), Some(Vec2::ZERO));
    }
    fn arena() -> App {
        let mut app = App::new();
        app.add_systems(Update, follow_death);
        app
    }

    /// The server took it to nothing, so the client shows a corpse -- which it
    /// cannot learn any other way, because `vitals::strike` does not run
    /// against a body the server owns.
    #[test]
    fn a_body_the_server_killed_is_shown_dead() {
        let mut app = arena();
        let who = app.world_mut().spawn((Dressed, SentHealth::full(100))).id();
        app.update();
        assert!(
            app.world().get::<Dead>(who).is_none(),
            "dead at full health"
        );

        app.world_mut().get_mut::<SentHealth>(who).unwrap().current = 0;
        app.update();
        assert!(
            app.world().get::<Dead>(who).is_some(),
            "still standing at nothing"
        );
    }

    #[test]
    fn a_hundred_health_on_the_wire_reads_as_a_hundred() {
        use crate::actor::stats::SCALE;

        let mut sent = SentHealth::full((100 * SCALE) as u16);
        sent.current = (37 * SCALE) as u16;
        let health = Health(from_wire(sent.current, sent.max));
        assert_eq!(health.most(), 100 * SCALE);
        assert_eq!(health.now(), 37 * SCALE);
    }

    /// And `session::rise` is a respawn, not a heal, so the corpse comes off
    /// again rather than being left for a body that is walking about.
    #[test]
    fn a_body_the_server_raised_stops_being_a_corpse() {
        let mut app = arena();
        let who = app.world_mut().spawn((Dressed, SentHealth::full(100))).id();
        app.world_mut().get_mut::<SentHealth>(who).unwrap().current = 0;
        app.update();
        assert!(app.world().get::<Dead>(who).is_some());

        app.world_mut().get_mut::<SentHealth>(who).unwrap().current = 100;
        app.update();
        assert!(
            app.world().get::<Dead>(who).is_none(),
            "raised and still a corpse"
        );
    }
}
