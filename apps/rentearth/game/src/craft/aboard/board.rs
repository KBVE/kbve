//! Work on the ship's parts. A fitted piece clicked within reach (shifted,
//! on a hob or a crate) opens its Refit window: mend it, take it out, or fit
//! one from the bag to its empty mount, where one dragged out of the bag
//! snaps too ([`super::snap`]). The core opens the ship's board,
//! every mount in one list, the drives and turrets out of reach among them;
//! the bench opens the Workbench, where engineering makes modules and their
//! Mk II. Mending and making are timed, paid from the bag and learnt as
//! engineering's rows say.

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_skills::{Practice, Standing, XpCurve};
use kbve_i18n::I18n;
use kbve_proto::kbve::profession::v1::CurveKind;

use super::{Fixture, MILLI, NEW, Ships, Sockets, label, module, mounts};
use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::actors::select::{Pointed, Press};
use crate::items::cooking::{Galley, Skills, count, take};
use crate::items::inventory::{Bag, stow};
use crate::items::kinds::{Item, ItemDefs};
use crate::items::storage::Store;
use crate::ui;
use crate::ui::language::keys::{board as words, galley};

const PROFESSION: &str = "engineering";
const FACILITY: &str = "workbench";
const BENCH: &str = "bench";
const CORE: &str = "core";
/// Metres off a part may be worked on, and its window stays up within.
pub(super) const REACH: f32 = 3.5;
/// Seconds a module takes to make: an item's recipe has no time of its own.
const MAKES: f32 = 6.0;
/// How much a bench wears with each thing made.
const BENCH_WEAR: f32 = 0.02;
const SAID_FOR: f32 = 3.0;
const STEPS: [KeyCode; 5] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::Space,
];

pub struct BoardPlugin;

impl Plugin for BoardPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Engineering::read())
            .init_resource::<Board>()
            .add_message::<Act>()
            .add_systems(
                PreUpdate,
                handle
                    .after(InputSystems)
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(
                Update,
                (open, asked, work, draw)
                    .chain()
                    .after(super::keep)
                    .in_set(crate::base::Phase::React),
            );
    }
}

/// An engineering action that mends parts of some kinds.
#[derive(Clone, Debug)]
pub struct Mend {
    pub name: String,
    pub kinds: Vec<i32>,
    pub inputs: Vec<(String, u32)>,
    pub xp: u32,
    pub secs: f32,
    pub practice: Practice,
}

/// A module an itemdb recipe makes at a workbench with engineering.
#[derive(Clone, Debug)]
pub struct Make {
    pub item: String,
    pub name: String,
    pub inputs: Vec<(String, u32)>,
    pub out: u32,
    pub xp: u32,
    pub practice: Practice,
}

/// Engineering's mends and makes, easiest first, and its curve.
#[derive(Resource, Clone, Debug)]
pub struct Engineering {
    pub mends: Vec<Mend>,
    pub makes: Vec<Make>,
    pub curve: XpCurve,
}

impl Engineering {
    fn read() -> Self {
        let row = crate::base::rows::professions()
            .professions
            .iter()
            .find(|p| p.r#ref == PROFESSION);
        let curve = row
            .and_then(|p| p.experience_curve.as_ref())
            .filter(|c| c.kind == CurveKind::Polynomial as i32)
            .map_or_else(XpCurve::default, |c| XpCurve::Polynomial {
                base_xp: u64::from(c.base_xp),
                growth_factor: f64::from(c.growth_factor.unwrap_or(1.5)),
                max_level: c.max_level,
            });
        let amounts = |list: &[kbve_proto::kbve::common::v1::ItemAmount]| {
            list.iter()
                .map(|a| (a.item_ref.clone(), a.quantity.max(1)))
                .collect()
        };
        let mends = row
            .into_iter()
            .flat_map(|p| &p.actions)
            .filter(|a| !a.mends.is_empty())
            .map(|a| Mend {
                name: a.name.clone(),
                kinds: a.mends.clone(),
                inputs: amounts(&a.inputs),
                xp: a.xp_reward,
                secs: a.duration_ms.unwrap_or(4000) as f32 / 1000.0,
                practice: Practice {
                    required: a.required_level,
                    outgrown: a.outgrown_level,
                    haste: a.haste_per_level.unwrap_or(0.0),
                    spare: 0.0,
                    care: 0.0,
                },
            })
            .collect();
        let mut makes: Vec<Make> = crate::base::rows::items()
            .items
            .iter()
            .flat_map(|item| item.recipes.iter().map(move |r| (item, r)))
            .filter(|(_, r)| {
                r.skill.as_deref() == Some(PROFESSION) && r.facility.as_deref() == Some(FACILITY)
            })
            .map(|(item, r)| Make {
                item: item.r#ref.clone(),
                name: item.name.clone(),
                inputs: amounts(&r.ingredients),
                out: r.output_quantity.unwrap_or(1).max(1) as u32,
                xp: r.xp_reward.unwrap_or(0.0).round() as u32,
                practice: Practice {
                    required: r.skill_level.unwrap_or(0).max(0) as u32,
                    outgrown: None,
                    haste: 0.01,
                    spare: 0.0,
                    care: 0.0,
                },
            })
            .collect();
        makes.sort_by(|a, b| (a.practice.required, &a.name).cmp(&(b.practice.required, &b.name)));
        Self {
            mends,
            makes,
            curve,
        }
    }

    fn level(&self, skills: &Skills) -> u32 {
        self.curve.level_for_xp(skills.xp(PROFESSION))
    }

    /// What mends a part of `kind`.
    pub fn mend_for(&self, kind: i32) -> Option<&Mend> {
        self.mends.iter().find(|m| m.kinds.contains(&kind))
    }
}

/// What a window shows.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    /// These mounts, every one for the ship's board.
    Refit(Vec<String>),
    Bench,
}

/// The window up, the piece it was opened at, and what was last said.
#[derive(Resource, Default)]
pub(crate) struct Board {
    open: Option<(Shown, Entity)>,
    said: Option<(String, f32, bool)>,
    stale: bool,
}

impl Board {
    pub(crate) fn up(&self) -> bool {
        self.open.is_some()
    }

    fn say(&mut self, galley: &mut Galley, words: impl Into<String>, warn: bool) {
        let words = words.into();
        info!("aboard: {words}");
        match self.open.is_some() {
            true => self.said = Some((words, SAID_FOR, warn)),
            false => galley.say(words, warn),
        }
        self.stale = true;
    }
}

/// What a button asks.
#[derive(Message, Clone, Debug, PartialEq)]
enum Act {
    Mend(String),
    Out(String),
    Fit(String, String),
    Make(usize),
}

/// On the player at work: what, how long it takes and has left, and where
/// they stand to it.
#[derive(Component, Clone, Debug)]
struct Working {
    act: Act,
    left: f32,
    secs: f32,
    stand: Vec3,
    facing: f32,
}

/// One line of a window: its words, whether they warn, and its buttons.
struct Row {
    title: String,
    sub: String,
    warn: bool,
    buttons: Vec<(&'static str, Option<Act>)>,
}

/// The first of the bag's items that fits `mount`, and its wear.
fn fits_in(ships: &Ships, bag: &Bag, mount: &str) -> Option<(String, f32)> {
    bag.0.iter().find_map(|(_, placed)| {
        module(&placed.item.key)?;
        let wear = placed.item.wear as f32 / MILLI;
        ships
            .would_fit(mount, &placed.item.key, wear)
            .ok()
            .map(|_| (placed.item.key.clone(), wear))
    })
}

pub(super) fn named(defs: &ItemDefs, key: &str) -> String {
    defs.get(key)
        .map_or_else(|| key.to_owned(), |def| def.name.clone())
}

fn rows(
    shown: &Shown,
    ships: &Ships,
    bag: &Bag,
    skills: &Skills,
    engineering: &Engineering,
    defs: &ItemDefs,
    menu: &I18n,
) -> Vec<Row> {
    let now = engineering.level(skills);
    let name = |key: &str| named(defs, key);
    let needs = |inputs: &[(String, u32)]| -> (String, bool) {
        let all = inputs.iter().all(|(key, n)| count(bag, key) >= *n);
        let said: Vec<String> = inputs
            .iter()
            .map(|(key, n)| format!("{} {}/{n}", name(key), count(bag, key)))
            .collect();
        (said.join(", "), all)
    };
    match shown {
        Shown::Refit(list) => list
            .iter()
            .map(|mount| match ships.at(mount) {
                Some((item, wear)) => {
                    let kind = module(item).map_or(0, |m| m.kind);
                    let mend = engineering.mend_for(kind);
                    let worn = wear > NEW;
                    let (inputs, stocked) =
                        mend.map_or((String::new(), false), |m| needs(&m.inputs));
                    let able = mend.is_some_and(|m| m.practice.standing(now) != Standing::Beyond);
                    let state = match wear {
                        w if w >= 1.0 => menu.get(words::BROKEN).to_owned(),
                        w if w > NEW => {
                            menu.fmt(words::WORN, &[("n", &format!("{:.0}", w * 100.0))])
                        }
                        _ => menu.get(words::SOUND).to_owned(),
                    };
                    let sub = match (worn, mend) {
                        (true, Some(m)) if !able => {
                            let wants =
                                menu.fmt(words::MEND_WANTS, &[("level", &m.practice.required)]);
                            format!("{} · {state} · {wants}", label(mount))
                        }
                        (true, Some(_)) => format!("{} · {state} · {inputs}", label(mount)),
                        _ => format!("{} · {state}", label(mount)),
                    };
                    Row {
                        title: name(item),
                        sub,
                        warn: wear >= 1.0 || (worn && !(able && stocked)),
                        buttons: vec![
                            (
                                words::MEND,
                                (worn && able && stocked).then(|| Act::Mend(mount.clone())),
                            ),
                            (words::OUT, Some(Act::Out(mount.clone()))),
                        ],
                    }
                }
                None => {
                    let fit = fits_in(ships, bag, mount);
                    Row {
                        title: menu.fmt(words::EMPTY, &[("mount", &label(mount))]),
                        sub: fit.as_ref().map_or_else(
                            || menu.get(words::NOTHING_FITS).to_owned(),
                            |(item, _)| menu.fmt(words::FIT_FROM, &[("part", &name(item))]),
                        ),
                        warn: fit.is_none(),
                        buttons: vec![(
                            words::FIT,
                            fit.map(|(item, _)| Act::Fit(mount.clone(), item)),
                        )],
                    }
                }
            })
            .collect(),
        Shown::Bench => engineering
            .makes
            .iter()
            .enumerate()
            .map(|(i, make)| {
                let able = make.practice.standing(now) != Standing::Beyond;
                let (inputs, stocked) = needs(&make.inputs);
                let gate = match able {
                    true => {
                        let secs = format!("{:.1}", make.practice.secs(MAKES, now));
                        menu.fmt(galley::SECS, &[("n", &secs)])
                    }
                    false => menu.fmt(galley::GATE, &[("n", &make.practice.required)]),
                };
                Row {
                    title: name(&make.item),
                    sub: format!("{inputs}   {gate}"),
                    warn: !(able && stocked),
                    buttons: vec![(words::MAKE, (able && stocked).then_some(Act::Make(i)))],
                }
            })
            .collect(),
    }
}

/// The window's parts, in the screen kit's pixels: rows down one column, or
/// two for a long list.
struct Layout {
    panel: Rect,
    level: Vec2,
    xp: Rect,
    rows: Vec<Rect>,
    progress: Rect,
    said: Vec2,
    wide: f32,
}

const COLUMN: f32 = 420.0;
const ROW: f32 = 40.0;
const BUTTON: Vec2 = Vec2::new(54.0, 24.0);

impl Layout {
    fn of(rows: usize) -> Self {
        let columns = if rows > 7 { 2 } else { 1 };
        let down = rows.div_ceil(columns).max(1);
        let wide = COLUMN * columns as f32 + ui::PAD * 2.0;
        let panel_at = Vec2::new(40.0, 150.0);
        let top = panel_at.y + ui::PAD + ui::TITLE;
        let level = Vec2::new(panel_at.x + ui::PAD, top - 4.0);
        let xp = Rect::new(
            panel_at.x + ui::PAD,
            top + 18.0,
            panel_at.x + wide - ui::PAD,
            top + 24.0,
        );
        let first = top + 36.0;
        let rows = (0..rows)
            .map(|i| {
                let x = panel_at.x + ui::PAD + (i / down) as f32 * COLUMN;
                let y = first + (i % down) as f32 * ROW;
                Rect::new(x, y, x + COLUMN - 12.0, y + ROW - 4.0)
            })
            .collect();
        let after = first + down as f32 * ROW + 6.0;
        let progress = Rect::new(
            panel_at.x + ui::PAD,
            after,
            panel_at.x + wide - ui::PAD,
            after + 8.0,
        );
        let said = Vec2::new(panel_at.x + ui::PAD, after + 16.0);
        let panel = Rect::new(panel_at.x, panel_at.y, panel_at.x + wide, after + 46.0);
        Self {
            panel,
            level,
            xp,
            rows,
            progress,
            said,
            wide,
        }
    }

    /// A row's buttons, right to left.
    fn buttons(row: Rect, n: usize) -> Vec<Rect> {
        let y = row.min.y + (row.height() - BUTTON.y) * 0.5;
        (0..n)
            .map(|k| {
                let right = row.max.x - (n - 1 - k) as f32 * (BUTTON.x + 6.0);
                Rect::from_corners(
                    Vec2::new(right - BUTTON.x, y),
                    Vec2::new(right, y + BUTTON.y),
                )
            })
            .collect()
    }
}

type Reading<'a> = (&'a Bag, &'a Skills);
type Asking<'a> = (Entity, &'a Transform, &'a mut Bag, &'a Skills, Has<Working>);
type Tending<'a> = (
    Entity,
    &'a mut Transform,
    &'a mut Figure,
    &'a mut Bag,
    &'a mut Skills,
    &'a mut Working,
);
type Seen<'a> = (
    &'a Transform,
    Ref<'a, Bag>,
    Ref<'a, Skills>,
    Option<&'a Working>,
);

/// The window's clicks, before the world sees them: its x and Esc shut it,
/// a row's buttons ask. A click anywhere on it is its own.
#[allow(clippy::too_many_arguments)]
fn handle(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut board: ResMut<Board>,
    ships: Res<Ships>,
    engineering: Res<Engineering>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    mut acts: MessageWriter<Act>,
    window: Query<&Window, With<PrimaryWindow>>,
    player: Query<Reading, With<Player>>,
) {
    let Some((shown, _)) = board.open.clone() else {
        return;
    };
    if keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        board.open = None;
        board.stale = true;
        return;
    }
    let Ok((bag, skills)) = player.single() else {
        return;
    };
    let rows = rows(&shown, &ships, bag, skills, &engineering, &defs, &menu);
    let layout = Layout::of(rows.len());
    let Some(at) = window
        .single()
        .ok()
        .and_then(|w| w.cursor_position())
        .map(ui::laid)
    else {
        return;
    };
    if !layout.panel.contains(at) {
        return;
    }
    if buttons.just_pressed(MouseButton::Left) {
        if ui::close(layout.panel).contains(at) {
            board.open = None;
            board.stale = true;
        }
        for (row, rect) in rows.iter().zip(&layout.rows) {
            let places = Layout::buttons(*rect, row.buttons.len());
            for ((_, act), place) in row.buttons.iter().zip(places) {
                if let (Some(act), true) = (act, place.contains(at)) {
                    acts.write(act.clone());
                }
            }
        }
    }
    if buttons.just_pressed(MouseButton::Left) || buttons.just_released(MouseButton::Left) {
        buttons.reset_all();
    }
}

/// A fixture clicked within reach opens its window: the bench its
/// Workbench, the core the ship's board, anything else its own Refit; a
/// shifted click opens any fixture's own, the hob's and a crate's among them.
#[allow(clippy::too_many_arguments)]
fn open(
    press: Res<Press>,
    pointed: Res<Pointed>,
    keys: Res<ButtonInput<KeyCode>>,
    mut board: ResMut<Board>,
    fixtures: Query<(&Fixture, &GlobalTransform, Has<Store>)>,
    player: Query<&GlobalTransform, With<Player>>,
) {
    let (Some(piece), Ok(at)) = (pointed.clicked(&press), player.single()) else {
        return;
    };
    let Ok((Fixture(mount), there, store)) = fixtures.get(piece) else {
        return;
    };
    if there.translation().distance(at.translation()) > REACH {
        return;
    }
    let shifted = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let hob = mount == crate::items::cooking::GALLEY;
    let shown = match mount.as_str() {
        _ if shifted => Shown::Refit(vec![mount.clone()]),
        _ if store || hob => return,
        BENCH => Shown::Bench,
        CORE => Shown::Refit(mounts().iter().map(|m| m.id.clone()).collect()),
        _ => Shown::Refit(vec![mount.clone()]),
    };
    board.open = Some((shown, piece));
    board.said = None;
    board.stale = true;
}

/// What the window asks, if the player can: taking out and fitting are done
/// at once, mending and making begun.
#[allow(clippy::too_many_arguments)]
fn asked(
    mut commands: Commands,
    mut acts: MessageReader<Act>,
    mut board: ResMut<Board>,
    mut galley: ResMut<Galley>,
    mut ships: ResMut<Ships>,
    sockets: Res<Sockets>,
    engineering: Res<Engineering>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    stores: Query<&Store>,
    pieces: Query<&GlobalTransform>,
    mut player: Query<Asking, With<Player>>,
) {
    for act in acts.read() {
        let Ok((who, at, mut bag, skills, busy)) = player.single_mut() else {
            continue;
        };
        if busy {
            board.say(&mut galley, menu.get(words::BUSY), true);
            continue;
        }
        let now = engineering.level(skills);
        match act {
            Act::Out(mount) => {
                let full = sockets.pieces.get(mount).is_some_and(|pieces| {
                    pieces
                        .iter()
                        .filter_map(|&p| stores.get(p).ok())
                        .any(|store| store.grid.iter().next().is_some())
                });
                if full {
                    board.say(&mut galley, menu.get(words::RACK_FULL), true);
                    continue;
                }
                let Some((item, wear)) = ships.take_out(mount) else {
                    continue;
                };
                let mut out = Item::new(&item);
                out.wear = (wear * MILLI).round() as u32;
                let name = named(&defs, &item);
                match stow(&mut bag, out, &defs) {
                    Ok(()) => board.say(
                        &mut galley,
                        menu.fmt(words::TOOK_OUT, &[("part", &name)]),
                        false,
                    ),
                    Err(_) => {
                        let _ = ships.fit_in(mount, &item, wear);
                        board.say(
                            &mut galley,
                            menu.fmt(words::NO_ROOM, &[("part", &name)]),
                            true,
                        );
                    }
                }
            }
            Act::Fit(mount, item) => {
                let Some(id) = bag
                    .0
                    .iter()
                    .find(|(_, placed)| &placed.item.key == item)
                    .map(|(id, _)| id)
                else {
                    continue;
                };
                let Some(held) = bag.0.take(id) else {
                    continue;
                };
                let name = named(&defs, item);
                match ships.fit_in(mount, item, held.0.wear as f32 / MILLI) {
                    Ok(()) => {
                        let (words, warn) = ships.fitted(&name, &menu);
                        board.say(&mut galley, words, warn);
                    }
                    Err(why) => {
                        let _ = stow(&mut bag, held.0, &defs);
                        board.say(
                            &mut galley,
                            menu.fmt(words::NO_FIT, &[("part", &name), ("why", &why)]),
                            true,
                        );
                    }
                }
            }
            Act::Mend(mount) => {
                let Some((item, _)) = ships.at(mount) else {
                    continue;
                };
                let kind = module(item).map_or(0, |m| m.kind);
                let Some(mend) = engineering.mend_for(kind) else {
                    board.say(&mut galley, menu.get(words::NO_MEND), true);
                    continue;
                };
                if mend.practice.standing(now) == Standing::Beyond {
                    board.say(
                        &mut galley,
                        menu.fmt(
                            words::BEYOND,
                            &[("what", &mend.name), ("level", &mend.practice.required)],
                        ),
                        true,
                    );
                    continue;
                }
                if !mend.inputs.iter().all(|(key, n)| count(&bag, key) >= *n) {
                    board.say(
                        &mut galley,
                        menu.fmt(words::SHORT_MEND, &[("what", &mend.name.to_lowercase())]),
                        true,
                    );
                    continue;
                }
                let secs = mend.practice.secs(mend.secs, now);
                let toward = sockets
                    .pieces
                    .get(mount)
                    .and_then(|p| p.first())
                    .and_then(|&p| pieces.get(p).ok())
                    .filter(|there| there.translation().distance(at.translation) <= REACH * 2.0)
                    .map(|there| there.translation() - at.translation);
                start(&mut commands, who, at, toward, act.clone(), secs);
                board.stale = true;
            }
            Act::Make(index) => {
                let Some(make) = engineering.makes.get(*index) else {
                    continue;
                };
                let name = named(&defs, &make.item);
                if let Err(why) = ships.serves(BENCH) {
                    board.say(&mut galley, why, true);
                    continue;
                }
                if make.practice.standing(now) == Standing::Beyond {
                    board.say(
                        &mut galley,
                        menu.fmt(
                            words::BEYOND,
                            &[("what", &name), ("level", &make.practice.required)],
                        ),
                        true,
                    );
                    continue;
                }
                if !make.inputs.iter().all(|(key, n)| count(&bag, key) >= *n) {
                    board.say(
                        &mut galley,
                        menu.fmt(words::SHORT_MAKE, &[("part", &name)]),
                        true,
                    );
                    continue;
                }
                let toward = board
                    .open
                    .as_ref()
                    .and_then(|(_, piece)| pieces.get(*piece).ok())
                    .map(|there| there.translation() - at.translation);
                start(
                    &mut commands,
                    who,
                    at,
                    toward,
                    act.clone(),
                    make.practice.secs(MAKES, now),
                );
                board.stale = true;
            }
        }
    }
}

fn start(
    commands: &mut Commands,
    who: Entity,
    at: &Transform,
    toward: Option<Vec3>,
    act: Act,
    secs: f32,
) {
    let facing = toward
        .map(|t| t.with_y(0.0))
        .and_then(Vec3::try_normalize)
        .map(|t| (-t.x).atan2(-t.z));
    commands.entity(who).insert(Working {
        act,
        left: secs,
        secs,
        stand: at.translation,
        facing: facing.unwrap_or(f32::NAN),
    });
}

/// The player held at the work, facing it, until done or a step is taken;
/// done, its inputs are taken and what it made or mended is paid.
#[allow(clippy::too_many_arguments)]
fn work(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    engineering: Res<Engineering>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    mut board: ResMut<Board>,
    mut galley: ResMut<Galley>,
    mut ships: ResMut<Ships>,
    mut fallen: MessageWriter<crate::items::loose::LetFall>,
    mut player: Query<Tending, With<Player>>,
) {
    let Ok((who, mut at, mut figure, mut bag, mut skills, mut working)) = player.single_mut()
    else {
        return;
    };
    if keys.any_just_pressed(STEPS) {
        commands.entity(who).remove::<Working>();
        board.say(&mut galley, menu.get(words::STOPPED), false);
        return;
    }
    at.translation.x = working.stand.x;
    at.translation.z = working.stand.z;
    figure.speed = 0.0;
    if working.facing.is_finite() {
        figure.yaw = working.facing;
    }
    working.left -= time.delta_secs();
    if working.left > 0.0 {
        return;
    }
    commands.entity(who).remove::<Working>();
    let before = engineering.level(&skills);
    let (inputs, xp, done) = match &working.act {
        Act::Mend(mount) => {
            let Some((item, _)) = ships.at(mount) else {
                return;
            };
            let Some(mend) = module(item).and_then(|m| engineering.mend_for(m.kind)) else {
                return;
            };
            let name = named(&defs, item);
            let inputs = mend.inputs.clone();
            let xp = mend.practice.xp(mend.xp, before);
            ships.mend(mount);
            (inputs, xp, menu.fmt(words::MENDED, &[("part", &name)]))
        }
        Act::Make(index) => {
            let Some(make) = engineering.makes.get(*index) else {
                return;
            };
            let made = Item::many(&make.item, make.out);
            let name = named(&defs, &make.item);
            let done = match stow(&mut bag, made, &defs) {
                Ok(()) => menu.fmt(words::MADE, &[("part", &name)]),
                Err(item) => {
                    fallen.write(crate::items::loose::LetFall(item));
                    menu.fmt(words::MADE_DOWN, &[("part", &name)])
                }
            };
            ships.wear(BENCH, BENCH_WEAR);
            (make.inputs.clone(), make.practice.xp(make.xp, before), done)
        }
        _ => return,
    };
    for (key, n) in &inputs {
        take(&mut bag, key, *n);
    }
    *skills.0.entry(PROFESSION.to_string()).or_default() += u64::from(xp);
    let after = engineering.level(&skills);
    let said = match after > before {
        true => menu.fmt(
            words::ROSE,
            &[("done", &done), ("xp", &xp), ("level", &after)],
        ),
        false => menu.fmt(words::LEARNT, &[("done", &done), ("xp", &xp)]),
    };
    board.say(&mut galley, said, false);
}

/// On the window's root.
#[derive(Component)]
struct BoardWindow;

/// The window drawn afresh whenever what it shows changed; shut when the
/// piece it was opened at is out of reach.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut board: ResMut<Board>,
    ships: Res<Ships>,
    engineering: Res<Engineering>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    screens: Query<Entity, With<BoardWindow>>,
    eye: Query<Entity, With<Eye>>,
    pieces: Query<&GlobalTransform>,
    player: Query<Seen, With<Player>>,
) {
    let Ok((at, bag, skills, working)) = player.single() else {
        return;
    };
    if let Some((_, piece)) = &board.open {
        let near = pieces
            .get(*piece)
            .is_ok_and(|p| p.translation().distance(at.translation) <= REACH + 1.0);
        if !near {
            board.open = None;
            board.stale = true;
        }
    }
    if let Some((_, left, _)) = board.said.as_mut() {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            board.said = None;
            board.stale = true;
        }
    }
    let busy = working.is_some();
    let changed =
        bag.is_changed() || skills.is_changed() || ships.is_changed() || menu.is_changed();
    if !board.stale && !changed && !busy {
        return;
    }
    board.stale = false;
    for screen in &screens {
        commands.entity(screen).despawn();
    }
    let (Some((shown, _)), Ok(eye)) = (board.open.clone(), eye.single()) else {
        return;
    };
    let rows = rows(&shown, &ships, &bag, &skills, &engineering, &defs, &menu);
    let layout = Layout::of(rows.len());
    let root = commands
        .spawn((
            BoardWindow,
            UiTargetCamera(eye),
            GlobalZIndex(85),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let title = match &shown {
        Shown::Bench => words::BENCH,
        Shown::Refit(list) if list.len() > 1 => words::BOARD,
        Shown::Refit(_) => words::REFIT,
    };
    ui::panel(&mut commands, root, layout.panel, menu.get(title));
    let xp = skills.xp(PROFESSION);
    let now = engineering.curve.level_for_xp(xp);
    let next = engineering.curve.xp_for_level(now + 1);
    let power = match &ships.grounded {
        Some(why) => format!("   {}", menu.fmt(words::GROUNDED, &[("why", why)])),
        None => String::new(),
    };
    let level = menu.fmt(words::LEVEL, &[("n", &now), ("xp", &xp), ("next", &next)]);
    ui::line(
        &mut commands,
        root,
        layout.level,
        layout.wide,
        (&format!("{level}{power}"), 14.0, ui::FAINT),
    );
    bar(
        &mut commands,
        root,
        layout.xp,
        engineering.curve.progress(xp),
        ui::EDGE,
    );
    for (row, rect) in rows.iter().zip(&layout.rows) {
        let text_wide = rect.width() - (BUTTON.x + 6.0) * row.buttons.len() as f32;
        let ink = if row.warn { ui::FAINT } else { ui::INK };
        ui::line(
            &mut commands,
            root,
            rect.min,
            text_wide,
            (&row.title, 15.0, ink),
        );
        let sub = if row.warn { ui::WARN } else { ui::FAINT };
        ui::line(
            &mut commands,
            root,
            rect.min + Vec2::Y * 18.0,
            text_wide,
            (&row.sub, 11.0, sub),
        );
        let places = Layout::buttons(*rect, row.buttons.len());
        for ((words, act), place) in row.buttons.iter().zip(places) {
            let colour = if act.is_some() && !busy {
                ui::INK
            } else {
                ui::FAINT
            };
            ui::button(&mut commands, root, place, menu.get(words), colour);
        }
    }
    let filled = working.map_or(0.0, |w| 1.0 - w.left / w.secs.max(1e-3));
    bar(&mut commands, root, layout.progress, filled, ui::INK);
    let doing = working.map(|w| match &w.act {
        Act::Mend(mount) => menu.fmt(words::MENDING, &[("part", &label(mount).to_lowercase())]),
        Act::Make(i) => (engineering.makes.get(*i)).map_or_else(String::new, |make| {
            menu.fmt(words::MAKING, &[("part", &named(&defs, &make.item))])
        }),
        _ => String::new(),
    });
    let (words, colour) = match (&board.said, doing) {
        (Some((said, _, warn)), _) => (said.clone(), if *warn { ui::WARN } else { ui::INK }),
        (None, Some(doing)) => (doing, ui::FAINT),
        (None, None) => (
            menu.get(match shown {
                Shown::Bench => words::PICK,
                Shown::Refit(_) => words::ASK,
            })
            .to_owned(),
            ui::FAINT,
        ),
    };
    ui::line(
        &mut commands,
        root,
        layout.said,
        layout.wide - ui::PAD * 2.0,
        (&words, 13.0, colour),
    );
}

fn bar(commands: &mut Commands, root: Entity, rect: Rect, filled: f32, colour: Color) {
    let mut track = ui::block(rect.min.x, rect.min.y, rect.width(), rect.height());
    track.border_radius = BorderRadius::all(ui::px(2.0));
    ui::put(commands, root, (track, BackgroundColor(ui::CELL_BG)), None);
    let mut fill = ui::block(
        rect.min.x,
        rect.min.y,
        rect.width() * filled.clamp(0.0, 1.0),
        rect.height(),
    );
    fill.border_radius = BorderRadius::all(ui::px(2.0));
    ui::put(commands, root, (fill, BackgroundColor(colour)), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engineering_mends_every_kind_aboard_and_makes_at_a_bench() {
        let engineering = Engineering::read();
        for mount in mounts() {
            for &kind in &mount.takes {
                assert!(
                    engineering.mend_for(kind).is_some(),
                    "nothing mends what {} takes",
                    mount.id
                );
            }
        }
        let made: Vec<&str> = engineering.makes.iter().map(|m| m.item.as_str()).collect();
        assert!(made.contains(&"hauler-drive-mk2"), "{made:?}");
        assert!(made.contains(&"ion-thruster"), "{made:?}");
        assert!(engineering.makes[0].practice.required <= 1, "easiest first");
    }

    #[test]
    fn the_board_lists_each_mount_with_what_it_can_do() {
        let ships = Ships::of(Default::default());
        let defs = ItemDefs::read();
        let engineering = Engineering::read();
        let mut bag = Bag::default();
        stow(&mut bag, Item::many("scrap-metal", 4), &defs).unwrap();
        let all = Shown::Refit(mounts().iter().map(|m| m.id.clone()).collect());
        let menu = crate::ui::language::words("en");
        let rows = |shown: &Shown, ships: &Ships, bag: &Bag| {
            rows(
                shown,
                ships,
                bag,
                &Skills::default(),
                &engineering,
                &defs,
                &menu,
            )
        };
        let board = rows(&all, &ships, &bag);
        assert_eq!(board.len(), mounts().len());
        assert!(
            board
                .iter()
                .all(|r| r.buttons.iter().any(|(w, _)| *w == words::OUT))
        );
        let mut worn = Ships::of(Default::default());
        worn.wear("berth-fore", 0.5);
        let one = Shown::Refit(vec!["berth-fore".into()]);
        let berth = rows(&one, &worn, &bag);
        assert!(
            berth[0].buttons[0].1.is_some(),
            "a worn berth can be mended"
        );
        worn.take_out("berth-fore");
        stow(&mut bag, Item::new("ship-berth"), &defs).unwrap();
        let empty = rows(&one, &worn, &bag);
        assert_eq!(
            empty[0].buttons[0].1,
            Some(Act::Fit("berth-fore".into(), "ship-berth".into()))
        );
    }
}
