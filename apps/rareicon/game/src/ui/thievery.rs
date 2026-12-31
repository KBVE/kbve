//! The thievery games, played and drawn here and ruled by the authority: a
//! lock is a needle sweeping a keyway, pressed on as it crosses each pin's
//! spot, or a pick steered through its wards to the shear line; a purse is a
//! hand in it while a d20 tumbles, landing on the face the authority threw
//! once the hand comes out.
//!
//! What goes out is an [`Attempt`]: the presses or nudges, or only the mark.
//! Whether a pin set or the pick tangled is drawn by
//! `rareicon_world::thievery`'s own rule so the player sees it at once, but
//! the lock opens, the pick snaps or the purse comes away only when an
//! [`Answer`] says so.

use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::sheet::NpcId;
use rareicon_world::thievery::{
    self, HUMAN_MS, LIMIT_MS, Lifted, Lock, LockTier, MarkTier, Maze, Mechanism, Nudge, Outcome,
    PROFESSION, PickTier, Picked, Refusal, SPAN, Step, Threading, Worked,
};

use super::dice::{Die, Sides};
use super::inventory::Carried;
use super::theme;
use super::widget::label;
use crate::GameSet;
use crate::actor::memao::{Doing, Facing, Working};
use crate::actor::player::Player;
use crate::i18n::keys::thievery as words;
use crate::input::{Action, Bindings};
use crate::scenery::spoils::Experience;

const TRACK_WIDTH: f32 = 280.0;
const TRACK_HEIGHT: f32 = 14.0;
const NEEDLE_WIDTH: f32 = 2.0;

/// A maze cell's side, and the gap between cells, in pixels.
const WARD_CELL: f32 = 18.0;
const WARD_GAP: f32 = 2.0;

const STEERS: [(Action, Step); 4] = [
    (Action::Up, Step::Up),
    (Action::Down, Step::Down),
    (Action::Left, Step::Left),
    (Action::Right, Step::Right),
];

/// Seconds a ruling stays on screen.
const SAID_FOR: f32 = 3.0;

/// Seconds an attempt waits on its ruling. One lost with its connection is
/// never ruled on.
const ANSWER_WITHIN: f32 = 8.0;

pub struct ThieveryPlugin;

impl Plugin for ThieveryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Playing>()
            .add_message::<Open>()
            .add_message::<Attempt>()
            .add_message::<Answer>()
            .add_systems(Update, (open, play).chain().in_set(GameSet::Input))
            .add_systems(
                Update,
                (hear, give_up, settle, raise, draw, fade)
                    .chain()
                    .in_set(GameSet::Present),
            );
        dropped_between_worlds(app);
    }
}

/// On the way out of the menu as well: a game asked for on the frame play ends
/// is opened after it.
fn dropped_between_worlds(app: &mut App) {
    crate::front::on_leaving(app, drop_it);
    app.add_systems(OnExit(crate::front::Way::Choosing), drop_it);
}

/// A game sent to a server since gone would wait on an answer it cannot get,
/// and hold Escape from the options meanwhile.
fn drop_it(mut playing: ResMut<Playing>, mut die: ResMut<Die>, mut asked: ResMut<Messages<Open>>) {
    *playing = Playing::default();
    die.put_away();
    asked.clear();
}

/// A game asked for, at a lock or a mark.
#[cfg_attr(
    not(feature = "net"),
    allow(
        dead_code,
        reason = "opened from net::interact's menu, which only a server's bodies fill"
    )
)]
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum Open {
    Lock(Lock),
    Purse { at: Vec2, npc: NpcId },
}

/// What the player did, for the authority to rule on.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Attempt {
    Lock { lock: Lock, worked: Worked },
    Purse { at: Vec2 },
}

/// The authority's ruling on the last attempt.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Answer(pub Outcome);

#[derive(Debug, Clone, PartialEq)]
enum Game {
    Lock {
        lock: Lock,
        tier: LockTier,
        pick: PickTier,
        seed: u32,
        level: u32,
        opened: f32,
        work: Work,
    },
    Purse {
        tier: MarkTier,
        opened: f32,
        /// How long the hand is in, off the action's row.
        secs: f32,
    },
}

/// A lock's game so far, by its mechanism.
#[derive(Debug, Clone, PartialEq)]
enum Work {
    Tumbler {
        presses: Vec<u16>,
    },
    Maze {
        maze: Maze,
        nudges: Vec<Nudge>,
        limit: u16,
        /// A step pressed sooner than a hand may give it, given once it may:
        /// dropped, the pick would go somewhere the player never meant.
        queued: Option<Step>,
        trail: Vec<IVec2>,
        threading: Threading,
    },
}

impl Work {
    fn of(lock: Lock, tier: LockTier, seed: u32, pick: PickTier, level: u32) -> Work {
        match lock.mechanism() {
            Mechanism::Tumbler => Work::Tumbler {
                presses: Vec::new(),
            },
            Mechanism::Maze => {
                let maze = Maze::of(tier, seed);
                Work::Maze {
                    trail: vec![maze.start()],
                    maze,
                    nudges: Vec::new(),
                    limit: thievery::maze_ms(tier, pick, level),
                    queued: None,
                    threading: Threading::Going,
                }
            }
        }
    }
}

impl Game {
    fn opened(&self) -> f32 {
        match self {
            Game::Lock { opened, .. } | Game::Purse { opened, .. } => *opened,
        }
    }
}

/// The game being played, when its attempt went out, a ruling waiting on
/// the hand to come out, and the last thing said about one.
#[derive(Resource, Default, Debug)]
pub struct Playing {
    game: Option<Game>,
    sent: Option<f32>,
    landing: Option<(Outcome, f32)>,
    said: Option<(String, f32)>,
}

impl Playing {
    pub fn is_playing(&self) -> bool {
        self.game.is_some()
    }

    fn say(&mut self, line: impl Into<String>, now: f32) {
        self.said = Some((line.into(), now + SAID_FOR));
    }
}

fn since(opened: f32, now: f32) -> u16 {
    ((now - opened).max(0.0) * 1_000.0).min(f32::from(LIMIT_MS)) as u16
}

#[allow(clippy::too_many_arguments)]
fn open(
    mut commands: Commands,
    mut asked: MessageReader<Open>,
    mut playing: ResMut<Playing>,
    mut die: ResMut<Die>,
    mut attempts: MessageWriter<Attempt>,
    time: Res<Time>,
    experience: Res<Experience>,
    carried: Carried,
    i18n: Res<I18n>,
    player: Query<(Entity, &Transform, &Facing), With<Player>>,
) {
    let now = time.elapsed_secs();
    for ask in asked.read() {
        if playing.game.is_some() {
            continue;
        }
        let level = experience.level(PROFESSION);
        let game = match *ask {
            Open::Lock(lock) => {
                let pick = carried.get().and_then(|bag| {
                    PickTier::best(&bag.0, |held| {
                        rareicon_world::items::Stack::from(*held).item.key()
                    })
                });
                let Some(pick) = pick else {
                    playing.say(refused(Refusal::NoPick, &i18n), now);
                    continue;
                };
                let (tier, seed) = (lock.tier(), lock.seed());
                Game::Lock {
                    lock,
                    tier,
                    pick,
                    seed,
                    level,
                    opened: now,
                    work: Work::of(lock, tier, seed, pick, level),
                }
            }
            Open::Purse { at, npc } => {
                let tier = MarkTier::of(npc);
                let secs = thievery::terms(tier.action()).duration_ms as f32 / 1_000.0;
                attempts.write(Attempt::Purse { at });
                die.throw(Sides::Twenty, now);
                if let Ok((body, stands, facing)) = player.single() {
                    let toward = Facing::toward(at - stands.translation.truncate(), *facing);
                    commands
                        .entity(body)
                        .insert(Working::pickpocketing(toward, secs));
                }
                playing.game = Some(Game::Purse {
                    tier,
                    opened: now,
                    secs,
                });
                playing.sent = Some(now);
                continue;
            }
        };
        playing.game = Some(game);
        playing.sent = None;
    }
}

/// Space presses, or the walking keys steer, taken from the body meanwhile;
/// Escape stops, a hand already in coming out with it.
fn play(
    keys: Res<ButtonInput<KeyCode>>,
    mut bound: ResMut<Bindings>,
    time: Res<Time>,
    mut playing: ResMut<Playing>,
    mut attempts: MessageWriter<Attempt>,
) {
    let now = time.elapsed_secs();
    let pressed = keys.just_pressed(KeyCode::Space);
    let stopped = keys.just_pressed(KeyCode::Escape);
    let steering = matches!(
        playing.game,
        Some(Game::Lock {
            work: Work::Maze { .. },
            ..
        })
    );
    if bound.walking_taken() != steering {
        bound.take_walking(steering);
    }
    if playing.game.is_none() || playing.sent.is_some() {
        return;
    }
    let Playing {
        game: slot, sent, ..
    } = &mut *playing;
    let Some(game) = slot.as_mut() else {
        return;
    };
    if sent.is_some() {
        return;
    }
    let mut close = false;
    let at = since(game.opened(), now);
    let late = at >= LIMIT_MS;
    match game {
        Game::Lock {
            lock,
            tier,
            pick,
            seed,
            level,
            work: Work::Tumbler { presses },
            ..
        } => {
            if pressed {
                presses.push(at);
            }
            let (set, missed) = thievery::pins_set(*tier, *seed, *pick, *level, presses);
            if missed || set == tier.pins() || ((stopped || late) && !presses.is_empty()) {
                attempts.write(Attempt::Lock {
                    lock: *lock,
                    worked: Worked::Pressed(presses.clone()),
                });
                *sent = Some(now);
            } else if stopped || late {
                close = true;
            }
        }
        Game::Lock {
            lock,
            work:
                Work::Maze {
                    maze,
                    nudges,
                    limit,
                    queued,
                    trail,
                    threading,
                },
            ..
        } => {
            if let Some((_, step)) = STEERS
                .iter()
                .find(|(action, _)| bound.just_pressed(*action, &keys))
            {
                *queued = Some(*step);
            }
            let ready = nudges
                .last()
                .map_or(HUMAN_MS, |last| last.at.saturating_add(HUMAN_MS));
            if at >= ready
                && at < *limit
                && let Some(step) = queued.take()
            {
                nudges.push(Nudge { at, step });
                (*trail, *threading) =
                    thievery::thread(maze, nudges.iter().map(|nudge| nudge.step));
            }
            let over = at >= *limit || late;
            if nudges.is_empty() && (stopped || over) {
                close = true;
            } else if *threading != Threading::Going || stopped || over {
                attempts.write(Attempt::Lock {
                    lock: *lock,
                    worked: Worked::Threaded {
                        nudges: nudges.clone(),
                        ended: at,
                    },
                });
                *sent = Some(now);
            }
        }
        // Away the moment it opened.
        Game::Purse { .. } => {}
    }
    if close {
        *slot = None;
    }
}

/// A purse's ruling waits for the hand to come out; anything else is said at
/// once, and a refused lift puts the die away and the hand down.
fn hear(
    mut commands: Commands,
    mut answers: MessageReader<Answer>,
    time: Res<Time>,
    i18n: Res<I18n>,
    mut playing: ResMut<Playing>,
    mut die: ResMut<Die>,
    player: Query<(Entity, &Working), With<Player>>,
) {
    let now = time.elapsed_secs();
    for answer in answers.read() {
        if let (Outcome::Purse(..), Some(Game::Purse { opened, secs, .. })) =
            (answer.0, &playing.game)
        {
            let out = (opened + secs).max(now);
            playing.landing = Some((answer.0, out));
            continue;
        }
        if matches!(playing.game, Some(Game::Purse { .. })) {
            take_hand_out(&mut commands, &mut die, &player);
        }
        playing.game = None;
        playing.sent = None;
        playing.say(said(answer.0, &i18n), now);
    }
}

fn take_hand_out(
    commands: &mut Commands,
    die: &mut Die,
    player: &Query<(Entity, &Working), With<Player>>,
) {
    die.put_away();
    for (body, working) in player {
        if working.doing() == Doing::Pickpocket {
            commands.entity(body).remove::<Working>();
        }
    }
}

/// An attempt nobody ruled on is let go.
fn give_up(
    mut commands: Commands,
    time: Res<Time>,
    i18n: Res<I18n>,
    mut playing: ResMut<Playing>,
    mut die: ResMut<Die>,
    player: Query<(Entity, &Working), With<Player>>,
) {
    let now = time.elapsed_secs();
    let overdue = playing.sent.is_some_and(|sent| now - sent >= ANSWER_WITHIN);
    if !overdue || playing.landing.is_some() {
        return;
    }
    if matches!(playing.game, Some(Game::Purse { .. })) {
        take_hand_out(&mut commands, &mut die, &player);
    }
    playing.game = None;
    playing.sent = None;
    playing.say(i18n.get(words::UNANSWERED), now);
}

/// The die lands as the hand comes out.
fn settle(time: Res<Time>, i18n: Res<I18n>, mut playing: ResMut<Playing>, mut die: ResMut<Die>) {
    let now = time.elapsed_secs();
    let Some((outcome, out)) = playing.landing else {
        return;
    };
    if now < out {
        return;
    }
    if let Outcome::Purse(_, roll, _) = outcome {
        die.land(roll, now);
    }
    playing.landing = None;
    playing.game = None;
    playing.sent = None;
    playing.say(said(outcome, &i18n), now);
}

fn refused(why: Refusal, i18n: &I18n) -> String {
    use words::refused;
    let key = match why {
        Refusal::NoPick => refused::NO_PICK,
        Refusal::WeakPick(pick) => {
            return i18n.fmt(refused::WEAK_PICK, &[("pick", &pick.item())]);
        }
        Refusal::Unskilled(level) => {
            return i18n.fmt(
                refused::UNSKILLED,
                &[("profession", &PROFESSION), ("level", &level)],
            );
        }
        Refusal::OutOfReach => refused::OUT_OF_REACH,
        Refusal::Inhuman => refused::INHUMAN,
        Refusal::TooSoon => refused::TOO_SOON,
        Refusal::Wary => refused::WARY,
        Refusal::Unlocked => refused::UNLOCKED,
    };
    i18n.get(key).into()
}

fn said(outcome: Outcome, i18n: &I18n) -> String {
    use words::{lock, purse};
    let key = match outcome {
        Outcome::Lock(_, _, Picked::Opened) => lock::OPENED,
        Outcome::Lock(_, _, Picked::Slipped { broke: true, .. }) => lock::SNAPPED,
        Outcome::Lock(_, _, Picked::Slipped { .. }) => lock::SLIPPED,
        Outcome::Lock(_, _, Picked::Left { .. }) => lock::LEFT,
        Outcome::Purse(_, _, Lifted::Took) => purse::TOOK,
        Outcome::Purse(_, _, Lifted::Fumbled) => purse::FUMBLED,
        Outcome::Purse(_, _, Lifted::Noticed) => purse::NOTICED,
        Outcome::Refused(why) => return refused(why, i18n),
    };
    i18n.get(key).into()
}

fn titled(tier: LockTier, pick: PickTier, i18n: &I18n) -> String {
    i18n.fmt(
        words::board::TITLE,
        &[("tier", &format!("{tier:?}")), ("pick", &pick.item())],
    )
}

#[derive(Component)]
struct Board;

#[derive(Component)]
struct Title;

#[derive(Component)]
struct Sweet;

#[derive(Component)]
struct Needle;

#[derive(Component)]
struct Status;

/// A cell of a maze's board, the shear line among them.
#[derive(Component)]
struct Ward(IVec2);

#[derive(Component)]
struct SaidLine;

fn raise(
    mut commands: Commands,
    playing: Res<Playing>,
    i18n: Res<I18n>,
    boards: Query<Entity, With<Board>>,
    lines: Query<Entity, With<SaidLine>>,
) {
    if !playing.is_changed() {
        return;
    }
    let lock = match &playing.game {
        Some(Game::Lock { work, .. }) => Some(work),
        _ => None,
    };
    match (lock, boards.single()) {
        (Some(Work::Tumbler { .. }), Err(_)) => {
            commands.spawn(board(i18n.get(words::board::PRESS).into()));
        }
        (Some(Work::Maze { maze, .. }), Err(_)) => {
            ward_board(&mut commands, maze, i18n.get(words::board::STEER))
        }
        (None, Ok(board)) => commands.entity(board).despawn(),
        _ => {}
    }
    for line in &lines {
        commands.entity(line).despawn();
    }
    if let Some((line, _)) = &playing.said {
        commands.spawn((
            SaidLine,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(30.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            children![super::widget::plated(line.clone(), theme::TEXT, theme::INK)],
        ));
    }
}

fn board(hint: String) -> impl Bundle {
    (
        Board,
        super::widget::stage(),
        children![(
            super::widget::framed(Node {
                padding: UiRect::all(Val::Px(theme::PAD)),
                row_gap: Val::Px(theme::ROW_GAP),
                flex_direction: FlexDirection::Column,
                ..default()
            }),
            children![
                (Title, label("", theme::TITLE_TEXT, theme::ACCENT)),
                (
                    Node {
                        width: Val::Px(TRACK_WIDTH),
                        height: Val::Px(TRACK_HEIGHT),
                        ..default()
                    },
                    BackgroundColor(theme::CELL_EMPTY),
                    children![
                        (
                            Sweet,
                            Node {
                                position_type: PositionType::Absolute,
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            BackgroundColor(theme::ACCENT),
                        ),
                        (
                            Needle,
                            Node {
                                position_type: PositionType::Absolute,
                                width: Val::Px(NEEDLE_WIDTH),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            BackgroundColor(theme::INK),
                        ),
                    ],
                ),
                (Status, label("", theme::TEXT, theme::INK)),
                label(hint, theme::SMALL_TEXT, theme::FAINT),
            ],
        )],
    )
}

/// A maze's board: its wards in rows, with the shear line one past the last
/// column on its own row.
fn ward_board(commands: &mut Commands, maze: &Maze, hint: &str) {
    let cell = |at: IVec2, shown: bool| {
        (
            Ward(at),
            Node {
                width: Val::Px(WARD_CELL),
                height: Val::Px(WARD_CELL),
                ..default()
            },
            BackgroundColor(if shown {
                theme::CELL_EMPTY
            } else {
                Color::NONE
            }),
        )
    };
    commands
        .spawn((Board, super::widget::stage()))
        .with_children(|frame| {
            frame
                .spawn((super::widget::framed(Node {
                    padding: UiRect::all(Val::Px(theme::PAD)),
                    row_gap: Val::Px(theme::ROW_GAP),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                }),))
                .with_children(|panel| {
                    panel.spawn((Title, label("", theme::TITLE_TEXT, theme::ACCENT)));
                    panel
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(WARD_GAP),
                            ..default()
                        })
                        .with_children(|grid| {
                            for y in 0..maze.height {
                                grid.spawn(Node {
                                    column_gap: Val::Px(WARD_GAP),
                                    ..default()
                                })
                                .with_children(|row| {
                                    for x in 0..=maze.width {
                                        let at = IVec2::new(x, y);
                                        row.spawn(cell(at, x < maze.width || at == maze.out()));
                                    }
                                });
                            }
                        });
                    panel.spawn((Status, label("", theme::TEXT, theme::INK)));
                    panel.spawn(label(hint.to_string(), theme::SMALL_TEXT, theme::FAINT));
                });
        });
}

/// How a maze's cell is drawn with the pick lying along `trail`.
fn ward_color(maze: &Maze, trail: &[IVec2], at: IVec2) -> Color {
    if at == maze.out() {
        theme::PICKED
    } else if at.x >= maze.width {
        Color::NONE
    } else if trail.last() == Some(&at) {
        theme::INK
    } else if trail.contains(&at) {
        theme::ACCENT
    } else if maze.blocked(at) {
        theme::PANEL_EDGE
    } else {
        theme::CELL_EMPTY
    }
}

fn percent(of_span: u32) -> Val {
    Val::Percent(of_span.min(SPAN) as f32 / SPAN as f32 * 100.0)
}

/// What the lock's board shows `at` milliseconds in: a title, the sweet
/// stretch of the track, where the needle stands on it, and a line of
/// progress. A purse has no board; the die is its own.
fn shown(game: &Game, at: u16, i18n: &I18n) -> Option<(String, (u32, u32), u32, String)> {
    let at32 = u32::from(at);
    match game {
        Game::Lock {
            tier,
            pick,
            seed,
            level,
            work: Work::Tumbler { presses },
            ..
        } => {
            let (set, _) = thievery::pins_set(*tier, *seed, *pick, *level, presses);
            let pin = set.min(tier.pins() - 1);
            let give = thievery::give(*tier, *pick, *level);
            let spot = thievery::spot(*seed, pin);
            let pins: String = (0..tier.pins())
                .map(|n| if n < set { '#' } else { '-' })
                .collect();
            Some((
                titled(*tier, *pick, i18n),
                (spot.saturating_sub(give), (spot + give).min(SPAN)),
                thievery::needle(*tier, at32),
                i18n.fmt(words::board::PINS, &[("pins", &pins)]),
            ))
        }
        Game::Lock { .. } | Game::Purse { .. } => None,
    }
}

#[allow(clippy::type_complexity)]
fn draw(
    time: Res<Time>,
    playing: Res<Playing>,
    i18n: Res<I18n>,
    mut texts: ParamSet<(
        Query<&mut Text, With<Title>>,
        Query<&mut Text, With<Status>>,
    )>,
    mut sweet: Query<&mut Node, (With<Sweet>, Without<Needle>)>,
    mut needle: Query<&mut Node, (With<Needle>, Without<Sweet>)>,
    mut wards: Query<(&Ward, &mut BackgroundColor)>,
) {
    let Some(game) = &playing.game else {
        return;
    };
    let at = match playing.sent {
        Some(_) => return,
        None => since(game.opened(), time.elapsed_secs()),
    };
    if let Game::Lock {
        tier,
        pick,
        work: Work::Maze {
            maze, limit, trail, ..
        },
        ..
    } = game
    {
        let title = titled(*tier, *pick, &i18n);
        if let Ok(mut text) = texts.p0().single_mut()
            && text.0 != title
        {
            text.0 = title;
        }
        if let Ok(mut text) = texts.p1().single_mut() {
            let left = f32::from(limit.saturating_sub(at)) / 1_000.0;
            let said = i18n.fmt(words::board::TIME_LEFT, &[("secs", &format!("{left:.1}"))]);
            if text.0 != said {
                text.0 = said;
            }
        }
        for (ward, mut color) in &mut wards {
            let want = ward_color(maze, trail, ward.0);
            if color.0 != want {
                color.0 = want;
            }
        }
        return;
    }
    let Some((title, (low, high), standing, status)) = shown(game, at, &i18n) else {
        return;
    };
    if let Ok(mut text) = texts.p0().single_mut()
        && text.0 != title
    {
        text.0 = title;
    }
    if let Ok(mut text) = texts.p1().single_mut()
        && text.0 != status
    {
        text.0 = status;
    }
    if let Ok(mut node) = sweet.single_mut()
        && (node.left != percent(low) || node.width != percent(high - low))
    {
        node.left = percent(low);
        node.width = percent(high - low);
    }
    if let Ok(mut node) = needle.single_mut()
        && node.left != percent(standing)
    {
        node.left = percent(standing);
    }
}

fn fade(time: Res<Time>, mut playing: ResMut<Playing>) {
    if playing
        .said
        .as_ref()
        .is_some_and(|(_, until)| time.elapsed_secs() >= *until)
    {
        playing.said = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::great_doors::Hung;

    fn door() -> Lock {
        Lock::Door(rareicon_world::great_doors::DoorId::House(Hung {
            storey: 0,
            tile: IVec2::new(12, -4),
            along_x: true,
        }))
    }

    #[test]
    fn a_lock_board_shows_the_pin_being_worked() {
        let tier = door().tier();
        let seed = door().seed();
        let game = Game::Lock {
            lock: door(),
            tier,
            pick: PickTier::Steel,
            seed,
            level: 0,
            opened: 0.0,
            work: Work::Tumbler {
                presses: Vec::new(),
            },
        };
        let (_, (low, high), _, status) = shown(&game, 0, &crate::i18n::english()).unwrap();
        let spot = thievery::spot(seed, 0);
        assert!(low < spot && spot < high);
        assert!(status.starts_with("Pins [-"));
    }

    #[test]
    fn every_ruling_has_words() {
        for outcome in [
            Outcome::Lock(LockTier::Simple, PickTier::Crude, Picked::Opened),
            Outcome::Purse(
                MarkTier::Noble,
                thievery::Roll {
                    rolled: 1,
                    needed: 15,
                },
                Lifted::Noticed,
            ),
            Outcome::Refused(Refusal::WeakPick(PickTier::Steel)),
        ] {
            assert!(!said(outcome, &crate::i18n::english()).is_empty());
        }
    }

    #[test]
    fn the_words_read_as_they_did_before_the_catalog() {
        let en = crate::i18n::english();
        assert_eq!(
            refused(Refusal::WeakPick(PickTier::Iron), &en),
            "This lock wants a iron-lockpick or better."
        );
        assert_eq!(
            refused(Refusal::Unskilled(12), &en),
            "That wants thievery 12."
        );
        assert_eq!(
            titled(LockTier::Sturdy, PickTier::Crude, &en),
            "A Sturdy lock, with a crude-lockpick"
        );
    }

    /// `at` milliseconds into the game, by moving when it opened.
    fn wind_to(app: &mut App, at: u16) {
        if let Some(Game::Lock { opened, .. }) = &mut app.world_mut().resource_mut::<Playing>().game
        {
            *opened = -f32::from(at) / 1_000.0;
        }
    }

    fn keys(app: &mut App) -> Mut<'_, ButtonInput<KeyCode>> {
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>()
    }

    /// A walking key nudges the pick once a press however long it is held,
    /// the body standing meanwhile; a press too soon after the last is given
    /// once a hand could have, and stopping sends the nudges with when the
    /// hand came off.
    #[test]
    fn steering_a_maze_keeps_the_body_still_and_stopping_sends_the_nudges() {
        let mut app = App::new();
        app.init_resource::<Playing>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bindings>()
            .init_resource::<Time>()
            .add_message::<Attempt>()
            .add_systems(Update, play);
        let tier = LockTier::Simple;
        let seed = door().seed();
        let maze = Maze::of(tier, seed);
        app.world_mut().resource_mut::<Playing>().game = Some(Game::Lock {
            lock: door(),
            tier,
            pick: PickTier::Steel,
            seed,
            level: 0,
            opened: 0.0,
            work: Work::Maze {
                trail: vec![maze.start()],
                maze,
                nudges: Vec::new(),
                limit: 5_000,
                queued: None,
                threading: Threading::Going,
            },
        });
        wind_to(&mut app, 1_000);
        keys(&mut app).press(KeyCode::KeyD);
        app.update();
        let bound = app.world().resource::<Bindings>();
        let held = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!bound.walking(Action::Right, held), "the body stands");
        keys(&mut app).clear();
        wind_to(&mut app, 1_050);
        app.update();
        keys(&mut app).release(KeyCode::KeyD);
        keys(&mut app).press(KeyCode::KeyW);
        wind_to(&mut app, 1_080);
        app.update();
        keys(&mut app).clear();
        wind_to(&mut app, 1_200);
        app.update();
        keys(&mut app).press(KeyCode::Escape);
        app.update();
        let sent: Vec<Attempt> = app
            .world_mut()
            .resource_mut::<Messages<Attempt>>()
            .drain()
            .collect();
        assert_eq!(
            sent,
            vec![Attempt::Lock {
                lock: door(),
                worked: Worked::Threaded {
                    nudges: vec![
                        Nudge {
                            at: 1_000,
                            step: Step::Right,
                        },
                        Nudge {
                            at: 1_200,
                            step: Step::Up,
                        },
                    ],
                    ended: 1_200,
                },
            }]
        );
    }

    /// An attempt goes out once, with the presses made, and nothing more is
    /// sent while it waits on its answer.
    #[test]
    fn a_missed_pin_sends_the_presses_once() {
        let mut app = App::new();
        app.init_resource::<Playing>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bindings>()
            .init_resource::<Time>()
            .add_message::<Attempt>()
            .add_systems(Update, play);
        let tier = door().tier();
        let seed = door().seed();
        let far = match thievery::spot(seed, 0) > SPAN / 2 {
            true => 0,
            false => tier.sweep_ms() / 2,
        };
        app.world_mut().resource_mut::<Playing>().game = Some(Game::Lock {
            lock: door(),
            tier,
            pick: PickTier::Crude,
            seed,
            level: 0,
            opened: -(far as f32) / 1_000.0,
            work: Work::Tumbler {
                presses: Vec::new(),
            },
        });
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.update();
        app.update();
        let sent: Vec<Attempt> = app
            .world_mut()
            .resource_mut::<Messages<Attempt>>()
            .drain()
            .collect();
        assert_eq!(
            sent,
            vec![Attempt::Lock {
                lock: door(),
                worked: Worked::Pressed(vec![far as u16]),
            }]
        );
    }

    fn waiting(game: Game) -> App {
        let mut app = App::new();
        app.init_resource::<Playing>()
            .init_resource::<Die>()
            .init_resource::<Time>()
            .insert_resource(crate::i18n::english())
            .add_message::<Answer>()
            .add_systems(Update, (hear, give_up, settle).chain());
        begin(&mut app);
        app.world_mut().resource_mut::<Playing>().game = Some(game);
        app
    }

    fn lock_game() -> Game {
        Game::Lock {
            lock: door(),
            tier: door().tier(),
            pick: PickTier::Steel,
            seed: door().seed(),
            level: 0,
            opened: 0.0,
            work: Work::Tumbler { presses: vec![500] },
        }
    }

    fn purse_game(secs: f32) -> Game {
        Game::Purse {
            tier: MarkTier::Noble,
            opened: 0.0,
            secs,
        }
    }

    fn pass(app: &mut App, secs: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(secs));
        app.update();
    }

    #[test]
    fn an_attempt_nobody_rules_on_is_let_go() {
        for game in [lock_game(), purse_game(1.0)] {
            let mut app = waiting(game.clone());
            let body = app
                .world_mut()
                .spawn((Player, Working::pickpocketing(Facing::Front, 60.0)))
                .id();
            pass(&mut app, ANSWER_WITHIN - 0.5);
            assert!(
                app.world().resource::<Playing>().is_playing(),
                "{game:?} was let go early"
            );
            pass(&mut app, 1.0);
            let playing = app.world().resource::<Playing>();
            assert!(!playing.is_playing(), "{game:?} waits for good");
            assert!(playing.sent.is_none());
            assert!(playing.said.is_some(), "nothing was said of {game:?}");
            if matches!(game, Game::Purse { .. }) {
                assert_eq!(*app.world().resource::<Die>(), Die::default());
                assert!(app.world().get::<Working>(body).is_none());
            }
        }
    }

    #[test]
    fn a_ruling_waiting_on_the_hand_is_not_given_up_on() {
        let mut app = waiting(purse_game(ANSWER_WITHIN * 2.0));
        let roll = thievery::Roll {
            rolled: 20,
            needed: 15,
        };
        let took = Outcome::Purse(MarkTier::Noble, roll, Lifted::Took);
        app.world_mut().write_message(Answer(took));
        pass(&mut app, ANSWER_WITHIN + 1.0);
        assert!(app.world().resource::<Playing>().is_playing());
        pass(&mut app, ANSWER_WITHIN);
        let playing = app.world().resource::<Playing>();
        assert!(!playing.is_playing());
        let line = playing.said.as_ref().map(|(line, _)| line.clone());
        assert_eq!(line, Some(said(took, &crate::i18n::english())));
    }

    #[test]
    fn no_game_outlives_the_world_it_was_played_in() {
        use crate::front::Way;
        let purse = Open::Purse {
            at: Vec2::ZERO,
            npc: NpcId::of("villager"),
        };
        for way in [Way::Alone, Way::Realm, Way::Lobby, Way::Museum] {
            let mut app = between_worlds(way);
            begin(&mut app);
            app.world_mut().write_message(purse);
            go(&mut app, Way::Choosing);
            let playing = app.world().resource::<Playing>();
            assert!(!playing.is_playing(), "left {way:?}");
            assert!(playing.sent.is_none() && playing.landing.is_none());
            assert_eq!(*app.world().resource::<Die>(), Die::default());
            assert!(app.world().resource::<Messages<Open>>().is_empty());
        }
    }

    #[test]
    fn a_game_opened_as_play_ended_is_not_carried_into_the_next() {
        use crate::front::Way;
        for way in [Way::Alone, Way::Realm, Way::Lobby, Way::Museum] {
            let mut app = between_worlds(Way::Choosing);
            begin(&mut app);
            go(&mut app, way);
            assert!(!app.world().resource::<Playing>().is_playing(), "{way:?}");
        }
    }

    fn between_worlds(way: crate::front::Way) -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(way)
            .init_resource::<Playing>()
            .init_resource::<Die>()
            .add_message::<Open>();
        dropped_between_worlds(&mut app);
        app.update();
        app
    }

    /// A hand in a purse, its answer on the way.
    fn begin(app: &mut App) {
        let mut playing = app.world_mut().resource_mut::<Playing>();
        playing.game = Some(Game::Purse {
            tier: MarkTier::Noble,
            opened: 0.0,
            secs: 1.0,
        });
        playing.sent = Some(0.0);
        app.world_mut()
            .resource_mut::<Die>()
            .throw(Sides::Twenty, 0.0);
    }

    fn go(app: &mut App, way: crate::front::Way) {
        app.world_mut()
            .resource_mut::<NextState<crate::front::Way>>()
            .set(way);
        app.update();
    }
}
