//! The game played from its start menu as a person would, off unless
//! `RAREICON_PLAYTHROUGH` is set: input written as the window writes it, each
//! step checked in the world, then the game quits 0 on a pass and 1 on a fail.
//! Each step's worst frame is logged with it; `RAREICON_PLAYTHROUGH=on` plays
//! on past a failed step. See `game/playthrough.sh`.

use std::collections::VecDeque;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::window::{CursorMoved, PrimaryWindow, WindowEvent};
use rareicon_world::quests::{FIRST, Journal, Underway};

use crate::actor::attire::Worn;
use crate::actor::player::Player;
use crate::front::{Adventure, WarSim, Way};
use crate::net::{Glimpse, war_glimpse};
use crate::ui::inventory::{Bag, Stack};
use crate::ui::options::{Sheet, Showing};
use crate::ui::start::{Choice, Menu, Page};
use crate::ui::{Open, Panel};

pub struct PlaythroughPlugin;

impl Plugin for PlaythroughPlugin {
    fn build(&self, app: &mut App) {
        if super::asked("playthrough").is_none() {
            return;
        }
        app.init_resource::<Run>()
            .add_systems(Startup, on_top)
            .add_systems(First, play.after(bevy::time::TimeSystems))
            .add_systems(Update, hear_deeds.after(crate::scenery::harvest::Asked));
    }
}

/// A window under another is drawn a frame every few seconds on macOS, and
/// a run started from a terminal opens under it.
fn on_top(mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    for mut window in &mut windows {
        window.window_level = bevy::window::WindowLevel::AlwaysOnTop;
    }
}

enum Input {
    Point(Vec2),
    Mouse(MouseButton, ButtonState),
    Key(KeyCode, ButtonState),
    Wait(u32),
}

enum Poll {
    Wait,
    Pass(String),
    Fail(String),
}

type Step = (&'static str, f32, fn(&mut World, &mut Run) -> Poll);

const STEPS: &[Step] = &[
    ("the start menu is up", 60.0, menu_up),
    (
        "options open over the menu, gore flips, escape shuts them",
        20.0,
        menu_options,
    ),
    ("war sim is begun from game mode", 20.0, war_begun),
    ("the war's loading screen lifts", 150.0, war_lifted),
    (
        "a drag over our soldiers chooses a squad",
        30.0,
        drag_a_squad,
    ),
    ("E chooses the whole army", 10.0, whole_army),
    ("a right click on the ground marches them", 10.0, march),
    (
        "the formation button on the command card turns the shape",
        10.0,
        formation,
    ),
    (
        "the ? button shows the orders and hides them again",
        10.0,
        help,
    ),
    ("Tab hides the minimap and shows it again", 10.0, minimap),
    (
        "escape opens the options over the war and shuts them",
        10.0,
        war_options,
    ),
    (
        "leave in the options goes back to the start menu",
        30.0,
        leave_the_war,
    ),
    (
        "adventure is begun from game mode and the world uncovers",
        120.0,
        adventure,
    ),
    ("a new player holds the first goal", 10.0, first_goal_given),
    ("WASD walks the body", 20.0, walk),
    ("I opens the bag and shuts it", 10.0, bag),
    ("1 on the hotbar casts the first spell", 15.0, hotbar),
    ("Q swings at the air", 10.0, swing),
    ("M opens the world map and escape shuts it", 15.0, world_map),
    (
        "C, K and / open their windows and escape shuts them all",
        15.0,
        windows,
    ),
    (
        "a villager is walked to, spoken to and left",
        150.0,
        talk_to_a_villager,
    ),
    (
        "a flower nearby is walked to and picked",
        150.0,
        pick_a_flower,
    ),
    ("the flower ticks the first goal", 10.0, first_goal_ticked),
    ("a tree nearby is walked to and chopped", 150.0, chop_a_tree),
    ("the logs tick the second goal", 10.0, second_goal_ticked),
    (
        "a coal heap is walked to and charcoal burned at it",
        180.0,
        make_something,
    ),
    ("the charcoal ticks the third goal", 10.0, third_goal_ticked),
    (
        "a stall that buys from the kit is walked to, waited at and sold to",
        300.0,
        sell_at_a_stall,
    ),
    ("the sale ticks the fourth goal", 10.0, fourth_goal_ticked),
    ("something on the stall is bought", 20.0, buy_at_the_stall),
    ("the purchase finishes first steps", 10.0, first_steps_done),
    ("a creature is walked to and struck", 150.0, strike_a_beast),
    ("a drink clicked in the bag is drunk", 20.0, drink),
    (
        "leave in the options goes back to the start menu from the world",
        30.0,
        leave_the_world,
    ),
    (
        "a solo world is begun in a slot of its own and uncovers",
        150.0,
        solo_begun,
    ),
    (
        "the solo body walks off from where it began",
        20.0,
        solo_walk,
    ),
    ("a new world gives the first goal", 10.0, first_goal_given),
    (
        "a flower nearby the solo body is walked to and picked",
        150.0,
        pick_a_flower,
    ),
    ("the solo flower ticks it", 10.0, first_goal_ticked),
    (
        "a garment clicked in the bag is put on, and clicked worn comes off",
        20.0,
        dress,
    ),
    (
        "leave keeps the solo world and goes back to the start menu",
        60.0,
        leave_kept,
    ),
    (
        "continue opens the kept world with the body where it was left",
        150.0,
        continued,
    ),
    ("no goal is lost or set back", 10.0, goals_kept),
    (
        "leave in the options goes back to the start menu again",
        60.0,
        leave_kept,
    ),
];

#[derive(Resource, Default)]
struct Run {
    step: usize,
    stage: u32,
    began: f32,
    now: f32,
    inputs: VecDeque<Input>,
    worst: f32,
    slow: u32,
    kept: Vec2,
    target: Option<Entity>,
    held: Option<Stack>,
    had: u16,
    /// Tries at pointing at what a step aims for.
    turned: u32,
    mark: f32,
    /// Where the body last moved from, and when.
    moved: (Vec2, f32),
    /// The nearest the body has come to what it walks to, and when.
    best: (f32, f32),
    /// What was walked to and never reached.
    skip: Vec<Entity>,
    /// Where a walk was given up on: what stands near is behind the same wall.
    lost: Vec<Vec2>,
    /// Where the body stood as its world was left, for the next to find it.
    left_at: Option<Vec2>,
    /// The journal as the world was left.
    goals: Option<Journal>,
    /// The stall traded at, in tiles, and the purse before the last deal.
    stall: Vec2,
    funds: u64,
    /// The leg of a long walk being routed.
    leg: Option<Vec2>,
    /// A town's gate walked through on the way to a stall behind its wall.
    via: Vec<Vec2>,
    gated: bool,
    /// Times the open key was pressed on a stall.
    presses: u32,
    report: Vec<String>,
    failed: bool,
    /// Every deed the work key asked for, as the game heard it.
    deeds: Vec<crate::scenery::harvest::Deed>,
}

impl Run {
    fn next(&mut self) {
        self.stage += 1;
    }

    fn since(&self) -> f32 {
        self.now - self.began
    }

    fn tap(&mut self, key: KeyCode) {
        self.inputs.extend([
            Input::Key(key, ButtonState::Pressed),
            Input::Key(key, ButtonState::Released),
            Input::Wait(2),
        ]);
    }

    fn hold(&mut self, key: KeyCode, frames: u32) {
        self.inputs.extend([
            Input::Key(key, ButtonState::Pressed),
            Input::Wait(frames),
            Input::Key(key, ButtonState::Released),
        ]);
    }

    fn click(&mut self, at: Vec2, button: MouseButton) {
        self.inputs.extend([
            Input::Point(at),
            Input::Wait(3),
            Input::Mouse(button, ButtonState::Pressed),
            Input::Wait(2),
            Input::Mouse(button, ButtonState::Released),
            Input::Wait(2),
        ]);
    }

    fn drag(&mut self, from: Vec2, to: Vec2) {
        self.inputs.extend([
            Input::Point(from),
            Input::Wait(3),
            Input::Mouse(MouseButton::Left, ButtonState::Pressed),
            Input::Wait(1),
            Input::Point(from.lerp(to, 0.5)),
            Input::Wait(1),
            Input::Point(to),
            Input::Wait(2),
            Input::Mouse(MouseButton::Left, ButtonState::Released),
            Input::Wait(2),
        ]);
    }
}

fn play(world: &mut World) {
    world.resource_scope::<Run, _>(|world, mut run| {
        let time = world.resource::<Time<Real>>();
        let (now, frame) = (time.elapsed_secs(), time.delta_secs());
        run.now = now;
        // The first frame's delta is the whole startup.
        if now > frame {
            run.worst = run.worst.max(frame);
            run.slow += u32::from(frame > crate::hitch::MISSED);
        }
        if let Some(input) = run.inputs.pop_front() {
            give(world, &mut run, input);
            return;
        }
        let Some(&(name, timeout, step)) = STEPS.get(run.step) else {
            return;
        };
        let poll = match step(world, &mut run) {
            Poll::Wait if run.since() > timeout => {
                Poll::Fail(format!("timed out at stage {}", run.stage))
            }
            poll => poll,
        };
        let (passed, said) = match poll {
            Poll::Wait => return,
            Poll::Pass(said) => (true, said),
            Poll::Fail(said) => (false, said),
        };
        let line = format!(
            "step {} {}: {name}{}{said} ({:.1}s, worst frame {:.1}ms, {} missed)",
            run.step + 1,
            if passed { "ok" } else { "FAIL" },
            if said.is_empty() { "" } else { " -- " },
            run.since(),
            run.worst * 1000.0,
            run.slow,
        );
        match passed {
            true => info!("playthrough: {line}"),
            false => error!("playthrough: {line}"),
        }
        run.report.push(line);
        run.step += 1;
        run.stage = 0;
        run.began = now;
        run.kept = Vec2::ZERO;
        run.target = None;
        run.held = None;
        run.had = 0;
        run.turned = 0;
        run.mark = -1.0;
        run.moved = (Vec2::ZERO, now);
        run.best = (f32::INFINITY, now);
        run.skip.clear();
        run.lost.clear();
        run.leg = None;
        run.via.clear();
        run.gated = false;
        run.presses = 0;
        run.deeds.clear();
        run.worst = 0.0;
        run.slow = 0;
        run.failed |= !passed;
        let go_on = super::asked("playthrough").as_deref() == Some("on");
        if (passed || go_on) && run.step < STEPS.len() {
            return;
        }
        let passed = !run.failed;
        info!("playthrough: {}", if passed { "PASS" } else { "FAIL" });
        for line in &run.report {
            info!("playthrough:   {line}");
        }
        world.write_message(match passed {
            true => AppExit::Success,
            false => AppExit::from_code(1),
        });
    });
}

/// As `bevy_winit` hands the window's events on: the typed message, and the
/// same as a `WindowEvent` for picking.
fn give(world: &mut World, run: &mut Run, input: Input) {
    let Ok((window, mut shown)) = world
        .query_filtered::<(Entity, &mut Window), With<PrimaryWindow>>()
        .single_mut(world)
    else {
        return;
    };
    match input {
        Input::Wait(frames) => {
            if frames > 1 {
                run.inputs.push_front(Input::Wait(frames - 1));
            }
        }
        Input::Point(position) => {
            // Moves the pointer on the screen too: what the war reads is the
            // window's own cursor.
            shown.set_cursor_position(Some(position));
            let moved = CursorMoved {
                window,
                position,
                delta: None,
            };
            world.write_message(WindowEvent::CursorMoved(moved.clone()));
            world.write_message(moved);
        }
        Input::Mouse(button, state) => {
            let press = MouseButtonInput {
                button,
                state,
                window,
            };
            world.write_message(WindowEvent::MouseButtonInput(press));
            world.write_message(press);
        }
        Input::Key(key_code, state) => {
            let key = KeyboardInput {
                key_code,
                logical_key: Key::Unidentified(NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window,
            };
            world.write_message(WindowEvent::KeyboardInput(key.clone()));
            world.write_message(key);
        }
    }
}

fn way(world: &World) -> Option<Way> {
    world.get_resource::<State<Way>>().map(|way| *way.get())
}

/// The middle of the menu's line for `choice`, once laid out.
fn slot(world: &mut World, choice: Choice) -> Option<Vec2> {
    let scale = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)
        .ok()?
        .scale_factor();
    world
        .query::<(&Choice, &ComputedNode, &UiGlobalTransform)>()
        .iter(world)
        .find(|(listed, node, _)| **listed == choice && node.size().x > 0.0)
        .map(|(_, _, at)| at.translation / scale)
}

fn page(world: &World) -> Page {
    world.resource::<Menu>().page
}

fn showing(world: &World) -> bool {
    world.resource::<Showing>().0
}

fn war(world: &mut World) -> Option<Glimpse> {
    world
        .contains_resource::<WarSim>()
        .then(|| war_glimpse(world))?
}

/// Walks the options' focus to `row` a key at a time.
fn focus_on(world: &World, run: &mut Run, row: &str, key: KeyCode) -> bool {
    let way = way(world).unwrap_or(Way::Choosing);
    if world.resource::<Sheet>().focused(way) == row {
        return true;
    }
    run.tap(key);
    false
}

fn menu_up(world: &mut World, run: &mut Run) -> Poll {
    if way(world) != Some(Way::Choosing) {
        return Poll::Fail(format!("started in {:?}", way(world)));
    }
    match slot(world, Choice::Options) {
        Some(_) if run.since() > 2.0 => Poll::Pass(String::new()),
        _ => Poll::Wait,
    }
}

fn gore(world: &World) -> bool {
    world.resource::<crate::actor::blood::Gore>().0
}

fn menu_options(world: &mut World, run: &mut Run) -> Poll {
    let stage = run.stage;
    match stage {
        0 => {
            let Some(at) = slot(world, Choice::Options) else {
                return Poll::Wait;
            };
            run.click(at, MouseButton::Left);
            run.next();
        }
        1 if showing(world) => run.next(),
        2 if focus_on(world, run, "Gore", KeyCode::ArrowDown) => {
            run.kept.x = f32::from(u8::from(gore(world)));
            run.tap(KeyCode::Enter);
            run.next();
        }
        3 if f32::from(u8::from(gore(world))) != run.kept.x => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        4 if !showing(world) => return Poll::Pass(format!("gore is now {}", gore(world))),
        _ => {}
    }
    Poll::Wait
}

fn war_begun(world: &mut World, run: &mut Run) -> Poll {
    let asked = match run.stage {
        0 => Some(Choice::Modes),
        1 if page(world) == Page::Modes => Some(Choice::War),
        2 if page(world) == Page::War => Some(Choice::WarBegin),
        3 if world.contains_resource::<WarSim>() && way(world) == Some(Way::Alone) => {
            return Poll::Pass(String::new());
        }
        _ => None,
    };
    if let Some(at) = asked.and_then(|choice| slot(world, choice)) {
        run.click(at, MouseButton::Left);
        run.next();
    }
    Poll::Wait
}

fn war_lifted(world: &mut World, run: &mut Run) -> Poll {
    match war(world) {
        Some(seen) if seen.lifted && run.since() > 85.0 => {
            Poll::Fail(format!("lifted only on its deadline, {:.0}s", run.since()))
        }
        Some(seen) if seen.lifted => Poll::Pass(format!("{} squads of ours", seen.ours)),
        Some(_) => Poll::Wait,
        None => Poll::Fail("the war is gone".into()),
    }
}

/// Clear of the panel along the foot and the minimap in a corner.
fn in_the_open(world: &mut World, at: Vec2) -> bool {
    let Ok(window) = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)
    else {
        return false;
    };
    let (wide, high) = (window.width(), window.height());
    at.x > 200.0 && at.x < wide - 200.0 && at.y > 60.0 && at.y < high - 200.0
}

fn drag_a_squad(world: &mut World, run: &mut Run) -> Poll {
    let Some(seen) = war(world) else {
        return Poll::Fail("the war is gone".into());
    };
    let stage = run.stage;
    match stage {
        0 => {
            let open = seen
                .soldiers
                .iter()
                .copied()
                .find(|at| in_the_open(world, *at));
            match open {
                Some(at) => {
                    run.drag(at - Vec2::splat(14.0), at + Vec2::splat(14.0));
                    run.next();
                }
                // None in view: Q looks at the next general.
                None if run.since() > 3.0 && run.kept.y == 0.0 => {
                    run.kept.y = 1.0;
                    run.tap(KeyCode::KeyQ);
                }
                None => {}
            }
        }
        _ if !seen.chosen.is_empty() => {
            return Poll::Pass(format!("chose {:?}", seen.chosen));
        }
        _ if run.since() > 6.0 => {
            run.stage = 0;
        }
        _ => {}
    }
    Poll::Wait
}

fn whole_army(world: &mut World, run: &mut Run) -> Poll {
    let Some(seen) = war(world) else {
        return Poll::Fail("the war is gone".into());
    };
    if run.stage == 0 {
        run.tap(KeyCode::KeyE);
        run.next();
        return Poll::Wait;
    }
    match seen.chosen.len() == seen.ours && seen.ours > 0 {
        true => Poll::Pass(format!("{} squads", seen.ours)),
        false => Poll::Wait,
    }
}

fn march(world: &mut World, run: &mut Run) -> Poll {
    let Some(seen) = war(world) else {
        return Poll::Fail("the war is gone".into());
    };
    if run.stage == 0 {
        let Ok(window) = world
            .query_filtered::<&Window, With<PrimaryWindow>>()
            .single(world)
        else {
            return Poll::Wait;
        };
        let at = Vec2::new(window.width() * 0.5, window.height() * 0.35);
        run.click(at, MouseButton::Right);
        run.mark = run.now;
        run.next();
        return Poll::Wait;
    }
    match seen.marching {
        true => Poll::Pass(String::new()),
        // A click lost on a loaded frame was the whole step's ten seconds.
        false if run.now - run.mark > 2.0 => {
            run.stage = 0;
            Poll::Wait
        }
        false => Poll::Wait,
    }
}

fn formation(world: &mut World, run: &mut Run) -> Poll {
    let Some(seen) = war(world) else {
        return Poll::Fail("the war is gone".into());
    };
    let stage = run.stage;
    match stage {
        0 => {
            let Some(at) = seen.formation else {
                return Poll::Wait;
            };
            run.kept.x = shape_number(seen.shape);
            run.click(at, MouseButton::Left);
            run.next();
            Poll::Wait
        }
        _ if shape_number(seen.shape) != run.kept.x => Poll::Pass(format!("now {:?}", seen.shape)),
        _ => Poll::Wait,
    }
}

fn shape_number(shape: mmorpg_net::dim2::Shape) -> f32 {
    use mmorpg_net::dim2::Shape;
    match shape {
        Shape::Line => 0.0,
        Shape::Column => 1.0,
        Shape::Wedge => 2.0,
    }
}

fn help(world: &mut World, run: &mut Run) -> Poll {
    let Some(seen) = war(world) else {
        return Poll::Fail("the war is gone".into());
    };
    let Some(at) = seen.asks else {
        return Poll::Wait;
    };
    let stage = run.stage;
    // Pointed at first: the button moves with the hint beside it, which
    // changes as the pointer leaves whatever it was on.
    match stage {
        0 => {
            run.kept = at;
            run.inputs.extend([Input::Point(at), Input::Wait(5)]);
            run.next();
        }
        1 => {
            run.click(at, MouseButton::Left);
            run.next();
        }
        2 if seen.help_shown => {
            run.click(at, MouseButton::Left);
            run.next();
        }
        3 if !seen.help_shown => {
            let moved = at.distance(run.kept);
            return Poll::Pass(match moved > 1.0 {
                true => format!("the button moved {moved:.0}pt as it was pointed at"),
                false => String::new(),
            });
        }
        _ => {}
    }
    Poll::Wait
}

fn minimap(world: &mut World, run: &mut Run) -> Poll {
    let Some(seen) = war(world) else {
        return Poll::Fail("the war is gone".into());
    };
    let stage = run.stage;
    match stage {
        0 => {
            run.kept.x = f32::from(u8::from(seen.minimap_hidden));
            run.tap(KeyCode::Tab);
            run.next();
        }
        1 if f32::from(u8::from(seen.minimap_hidden)) != run.kept.x => {
            run.tap(KeyCode::Tab);
            run.next();
        }
        2 if f32::from(u8::from(seen.minimap_hidden)) == run.kept.x => {
            return Poll::Pass(String::new());
        }
        _ => {}
    }
    Poll::Wait
}

fn war_options(world: &mut World, run: &mut Run) -> Poll {
    if war(world).is_none() {
        return Poll::Fail("the war is gone".into());
    }
    let stage = run.stage;
    match stage {
        0 => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        1 if showing(world) => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        2 if !showing(world) => return Poll::Pass(String::new()),
        _ => {}
    }
    Poll::Wait
}

fn leave_the_war(world: &mut World, run: &mut Run) -> Poll {
    let stage = run.stage;
    match stage {
        0 => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        1 if showing(world) => run.next(),
        2 if focus_on(world, run, "Leave", KeyCode::ArrowUp) => {
            run.tap(KeyCode::Enter);
            run.tap(KeyCode::Enter);
            run.next();
        }
        3 if way(world) == Some(Way::Choosing)
            && !world.contains_resource::<WarSim>()
            && slot(world, Choice::Options).is_some() =>
        {
            return Poll::Pass(String::new());
        }
        _ => {}
    }
    Poll::Wait
}

fn player_at(world: &mut World) -> Option<Vec2> {
    world
        .query_filtered::<&Transform, With<Player>>()
        .single(world)
        .ok()
        .map(|at| at.translation.truncate())
}

fn adventure(world: &mut World, run: &mut Run) -> Poll {
    let asked = match run.stage {
        0 => Some(Choice::Modes),
        1 if page(world) == Page::Modes => Some(Choice::Adventure),
        2 if world.contains_resource::<Adventure>()
            && way(world) == Some(Way::Alone)
            && world.contains_resource::<crate::world::ready::Uncovered>()
            && player_at(world).is_some() =>
        {
            run.kept.x = run.now;
            run.next();
            None
        }
        // A moment for the cover's fade and the camera's landing.
        3 if run.now - run.kept.x > 2.0 => return Poll::Pass(String::new()),
        _ => None,
    };
    if let Some(at) = asked.and_then(|choice| slot(world, choice)) {
        run.click(at, MouseButton::Left);
        run.next();
    }
    Poll::Wait
}

fn walk(world: &mut World, run: &mut Run) -> Poll {
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    let stage = run.stage;
    match stage {
        0 => {
            run.kept = at;
            run.hold(KeyCode::KeyW, 60);
            run.hold(KeyCode::KeyD, 60);
            run.inputs.push_back(Input::Wait(10));
            run.next();
            Poll::Wait
        }
        _ => match at.distance(run.kept) {
            went if went > 8.0 => Poll::Pass(format!("went {went:.0}")),
            went if run.since() > 6.0 => Poll::Fail(format!("went only {went:.1}")),
            _ => Poll::Wait,
        },
    }
}

fn bag(world: &mut World, run: &mut Run) -> Poll {
    let open = world.resource::<Open>().is_open(Panel::Bag);
    let stage = run.stage;
    match stage {
        0 if !open => {
            run.tap(KeyCode::KeyI);
            run.next();
        }
        1 if open => {
            run.tap(KeyCode::KeyI);
            run.next();
        }
        2 if !open => return Poll::Pass(String::new()),
        _ => {}
    }
    Poll::Wait
}

fn body(world: &mut World) -> Option<Entity> {
    world
        .query_filtered::<Entity, With<Player>>()
        .single(world)
        .ok()
}

fn carried(world: &mut World, of: impl Fn(&Stack) -> bool) -> u16 {
    world
        .query_filtered::<&Bag, With<Player>>()
        .single(world)
        .map_or(0, |bag| {
            bag.slots
                .iter()
                .flatten()
                .filter(|stack| of(stack))
                .map(Stack::count)
                .sum()
        })
}

/// The first bag square holding what `of` wants.
fn square_of(world: &mut World, of: impl Fn(&Stack) -> bool) -> Option<(usize, Stack)> {
    let bag = world
        .query_filtered::<&Bag, With<Player>>()
        .single(world)
        .ok()?;
    bag.slots
        .iter()
        .enumerate()
        .find_map(|(square, stack)| stack.filter(|stack| of(stack)).map(|stack| (square, stack)))
}

/// The middle of the shown node `is` picks out, in logical pixels.
fn laid_out<C: Component>(world: &mut World, is: impl Fn(&C) -> bool) -> Option<Vec2> {
    let scale = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)
        .ok()?
        .scale_factor();
    world
        .query::<(&C, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>()
        .iter(world)
        .find(|(it, node, _, shown)| is(it) && shown.get() && node.size().x > 0.0)
        .map(|(_, _, at, _)| at.translation / scale)
}

fn is_open(world: &World, panel: Panel) -> bool {
    world.resource::<Open>().is_open(panel)
}

fn same_garb(one: crate::actor::attire::Garb, two: crate::actor::attire::Garb) -> bool {
    (one.slot, one.pick, one.hue) == (two.slot, two.pick, two.hue)
}

fn worn(world: &mut World, slot: crate::actor::attire::Slot) -> Option<crate::actor::attire::Garb> {
    world
        .query_filtered::<&Worn, With<Player>>()
        .single(world)
        .ok()?
        .get(slot)
}

fn hotbar(world: &mut World, run: &mut Run) -> Poll {
    use crate::actor::spell::{Cooling, Gathering, SPELLS};
    let spell = SPELLS[0];
    let Some(who) = body(world) else {
        return Poll::Fail("no body".into());
    };
    let runes = carried(
        world,
        |stack| matches!(stack, Stack::Rune { spell: held, .. } if *held == spell),
    );
    let cast = world.get::<Gathering>(who).is_some()
        || world
            .get::<Cooling>(who)
            .is_some_and(|cooling| cooling.left(spell).is_some());
    match run.stage {
        0 if runes == 0 => return Poll::Fail(format!("no runes of {}", spell.name())),
        0 => {
            run.had = runes;
            run.tap(KeyCode::Digit1);
            run.next();
        }
        _ if cast => {
            return Poll::Pass(format!("{}, runes {} -> {runes}", spell.name(), run.had));
        }
        _ if run.since() > 6.0 => {
            let mana = world
                .get::<crate::actor::vitals::Mana>(who)
                .map(|mana| mana.now());
            return Poll::Fail(format!(
                "{} never gathered nor cooled: runes {runes}, mana {mana:?}",
                spell.name()
            ));
        }
        _ => {}
    }
    Poll::Wait
}

fn swing(world: &mut World, run: &mut Run) -> Poll {
    let Some(who) = body(world) else {
        return Poll::Fail("no body".into());
    };
    let energy = world
        .get::<crate::actor::vitals::Energy>(who)
        .map_or(0, |energy| energy.now());
    match run.stage {
        0 => {
            run.had = energy.min(u32::from(u16::MAX)) as u16;
            run.tap(KeyCode::KeyQ);
            run.next();
        }
        _ if world.get::<crate::actor::combat::Swinging>(who).is_some() => {
            return Poll::Pass(format!("energy {} -> {energy}", run.had));
        }
        _ if world
            .get::<crate::actor::spell::Cooling>(who)
            .is_some_and(|cooling| {
                cooling.left(crate::actor::spell::Spell::IceShard).is_some()
            }) =>
        {
            return Poll::Pass("the wand in hand loosed a shard".into());
        }
        _ if run.since() > 5.0 => {
            return Poll::Fail(format!("no swing began, energy {energy}"));
        }
        _ => {}
    }
    Poll::Wait
}

fn world_map(world: &mut World, run: &mut Run) -> Poll {
    let Some(map) = world.get_resource::<crate::ui::map::WorldMap>() else {
        return Poll::Fail("no world map".into());
    };
    let (open, through) = (map.open, map.through);
    match run.stage {
        0 => {
            run.tap(crate::ui::map::TOGGLE);
            run.next();
        }
        1 if open && through >= 1.0 => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        2 if !open && through <= 0.0 => {
            return match showing(world) {
                true => Poll::Fail("escape opened the options as well as shutting the map".into()),
                false => Poll::Pass(String::new()),
            };
        }
        _ if run.since() > 8.0 => {
            return Poll::Fail(format!("the map is open {open}, {through:.2} of the way"));
        }
        _ => {}
    }
    Poll::Wait
}

fn windows(world: &mut World, run: &mut Run) -> Poll {
    const ASKED: [Panel; 3] = [Panel::Character, Panel::Skills, Panel::Help];
    let open: Vec<Panel> = Panel::ALL
        .into_iter()
        .filter(|panel| is_open(world, *panel))
        .collect();
    match run.stage {
        0 if open.is_empty() => {
            for panel in ASKED {
                run.tap(panel.key().expect("a keyed panel"));
            }
            run.next();
        }
        0 => return Poll::Fail(format!("{open:?} were open already")),
        1 if ASKED.iter().all(|panel| open.contains(panel)) => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        2 if open.is_empty() => {
            return match showing(world) {
                true => Poll::Fail("escape opened the options as well as shutting them".into()),
                false => Poll::Pass(String::new()),
            };
        }
        _ if run.since() > 6.0 => return Poll::Fail(format!("open: {open:?}")),
        _ => {}
    }
    Poll::Wait
}

/// Opens the bag if it is shut; true once it has been up long enough to be laid out.
fn bag_up(world: &World, run: &mut Run) -> bool {
    let fresh = run.mark < run.began;
    if fresh {
        run.mark = run.now;
    }
    if is_open(world, Panel::Bag) {
        return fresh || run.now - run.mark > 0.5;
    }
    if fresh || run.now - run.mark > 2.0 {
        run.mark = run.now;
        run.tap(Panel::Bag.key().expect("the bag has a key"));
    }
    false
}

fn dress(world: &mut World, run: &mut Run) -> Poll {
    let garb = match run.held {
        Some(Stack::Garb(garb)) => Some(garb),
        _ => None,
    };
    let on = garb.and_then(|garb| worn(world, garb.slot).filter(|on| same_garb(*on, garb)));
    let stage = run.stage;
    match (stage, garb) {
        (0, _) if bag_up(world, run) => {
            let Some((square, stack)) = square_of(world, |stack| matches!(stack, Stack::Garb(_)))
            else {
                return Poll::Fail("nothing to wear in the bag".into());
            };
            let Some(at) = laid_out::<crate::ui::bag::BagCell>(world, |cell| cell.0 == square)
            else {
                return Poll::Wait;
            };
            run.held = Some(stack);
            run.had = square as u16;
            run.kept = at;
            run.click(at, MouseButton::Left);
            run.next();
        }
        (1, Some(_)) if on.is_some() => {
            if !is_open(world, Panel::Character) {
                run.tap(Panel::Character.key().expect("the character has a key"));
            }
            run.next();
        }
        (2, Some(garb)) if is_open(world, Panel::Character) => {
            if let Some(at) =
                laid_out::<crate::ui::character::WornCell>(world, |cell| cell.0 == garb.slot)
            {
                run.click(at, MouseButton::Left);
                run.next();
            }
        }
        (3, Some(garb)) if on.is_none() => {
            let back = carried(
                world,
                |stack| matches!(stack, Stack::Garb(held) if same_garb(*held, garb)),
            );
            if back == 0 {
                return Poll::Fail(format!(
                    "the {} came off and is not in the bag",
                    garb.name()
                ));
            }
            run.tap(KeyCode::Escape);
            run.next();
        }
        (4, Some(garb)) if !world.resource::<Open>().any() => {
            return Poll::Pass(format!("the {}", garb.name()));
        }
        _ if run.since() > 14.0 => {
            let said = garb.map_or_else(|| "nothing".into(), |garb| garb.name());
            let left = square_of(world, |stack| Some(*stack) == run.held).map(|(square, _)| square);
            let slot = garb.map(|garb| garb.slot);
            let wearing = slot.and_then(|slot| worn(world, slot)).map(|on| on.name());
            return Poll::Fail(format!(
                "{said} clicked at {:.0} in square {}, stage {stage}: still in square {left:?}, {slot:?} wears {wearing:?}",
                run.kept, run.had
            ));
        }
        _ => {}
    }
    Poll::Wait
}

fn drink(world: &mut World, run: &mut Run) -> Poll {
    let is_drink = |stack: &Stack| matches!(stack, Stack::Drink { .. });
    let drinks = carried(world, is_drink);
    let Some(who) = body(world) else {
        return Poll::Fail("no body".into());
    };
    let sipping = world.get::<crate::actor::drink::Sipping>(who).is_some();
    let stage = run.stage;
    match stage {
        0 if bag_up(world, run) => {
            let Some((square, _)) = square_of(world, is_drink) else {
                return Poll::Fail("no drink in the bag".into());
            };
            let Some(at) = laid_out::<crate::ui::bag::BagCell>(world, |cell| cell.0 == square)
            else {
                return Poll::Wait;
            };
            run.had = drinks;
            run.click(at, MouseButton::Left);
            run.next();
        }
        1 if drinks < run.had || sipping => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        2 if !world.resource::<Open>().any() => {
            return Poll::Pass(format!("drinks {} -> {drinks}", run.had));
        }
        _ if run.since() > 12.0 => {
            return Poll::Fail(format!(
                "drinks {} -> {drinks}, sipping {sipping}, stage {}",
                run.had, run.stage
            ));
        }
        _ => {}
    }
    Poll::Wait
}

enum Steer {
    There,
    Going,
    /// No nearer for a while: walled off, or on the far side of water.
    Lost,
}

/// Further off than this, the body runs.
const RUNS_FROM: f32 = 160.0;

/// How long the body may gain no ground on what it walks to.
const LOST_AFTER: f32 = 12.0;

/// Holds the walking keys toward `to` for a few frames.
fn steer(world: &mut World, run: &mut Run, to: Vec2, near: f32) -> Steer {
    let Some(at) = player_at(world) else {
        return Steer::Going;
    };
    let off = to - at;
    let left = off.length();
    if left <= near {
        run.best = (f32::INFINITY, run.now);
        return Steer::There;
    }
    if left < run.best.0 - 8.0 {
        run.best = (left, run.now);
    }
    // A far goal is past what the route finder searches: a leg toward it,
    // kept until reached, as a field is worked out for one goal at a time.
    let routed = match routed(world, at, to) {
        Some(way) => Some(way),
        None if left > HOP => {
            let leg = match run.leg {
                Some(leg) if leg.distance(at) > 40.0 && leg.distance(to) < left => Some(leg),
                // Ground that can be stood on, swung off the line as far as
                // it must: a leg ending in a wall or water routes nowhere.
                _ => [0.0f32, 0.5, -0.5, 1.0, -1.0, 1.4, -1.4]
                    .into_iter()
                    .map(|turn| at + Vec2::from_angle(turn).rotate(off / left) * HOP)
                    .find(|end| {
                        rareicon_world::height::walkable(rareicon_world::world_to_tile(*end))
                    }),
            };
            run.leg = leg;
            leg.and_then(|leg| routed(world, at, leg))
        }
        None => None,
    };
    if run.now - run.best.1 > LOST_AFTER {
        info!(
            "playthrough:   gave up {left:.0} short of {to:.0}, at {at:.0}, routed {}",
            routed.is_some()
        );
        run.best = (f32::INFINITY, run.now);
        return Steer::Lost;
    }
    if at.distance(run.moved.0) > 3.0 {
        run.moved = (at, run.now);
    }
    let mut way = crate::actor::camera::on_screen(routed.unwrap_or(off)).normalize_or_zero();
    let mut frames = if left < 60.0 { 4 } else { 12 };
    // Held against something: a while to one side of it.
    if run.now - run.moved.1 > 1.0 {
        let side = if (run.now as u32 / 3).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        way = way.perp() * side;
        frames = 40;
        run.moved.1 = run.now;
    }
    let mut keys = keys_toward(way);
    if left > RUNS_FROM {
        keys.push(KeyCode::ShiftLeft);
    }
    run.inputs.extend(
        keys.iter()
            .map(|key| Input::Key(*key, ButtonState::Pressed)),
    );
    run.inputs.push_back(Input::Wait(frames));
    run.inputs.extend(
        keys.iter()
            .map(|key| Input::Key(*key, ButtonState::Released)),
    );
    Steer::Going
}

/// The way on the ground the game's own route finder walks from `at` toward
/// `to`, once it has worked one out.
fn routed(world: &mut World, at: Vec2, to: Vec2) -> Option<Vec2> {
    use crate::world::levels::Levels;
    use crate::world::route::Trails;
    let levels = world.get_resource::<Levels>()?.clone();
    let budget = rareicon_world::route::budget(at, to, &levels);
    let goal = rareicon_world::world_to_tile(to);
    world
        .get_resource_mut::<Trails>()?
        .to(goal, budget, &levels)?
        .step(at)
}

fn keys_toward(way: Vec2) -> Vec<KeyCode> {
    let mut keys = Vec::new();
    match way.x {
        x if x > 0.38 => keys.push(KeyCode::KeyD),
        x if x < -0.38 => keys.push(KeyCode::KeyA),
        _ => {}
    }
    match way.y {
        y if y > 0.38 => keys.push(KeyCode::KeyW),
        y if y < -0.38 => keys.push(KeyCode::KeyS),
        _ => {}
    }
    keys
}

/// A step's worth along the screen's main axis toward `to`, so the body faces it.
fn face(world: &mut World, run: &mut Run, to: Vec2) {
    let Some(at) = player_at(world) else {
        return;
    };
    let way = crate::actor::camera::on_screen(to - at);
    let key = match way.x.abs() > way.y.abs() {
        true if way.x > 0.0 => KeyCode::KeyD,
        true => KeyCode::KeyA,
        false if way.y > 0.0 => KeyCode::KeyW,
        false => KeyCode::KeyS,
    };
    run.hold(key, 2);
}

fn point_at(run: &mut Run, foot: Vec2, up: f32) {
    if let Some(at) = crate::iso::to_window(foot, up) {
        run.inputs.extend([Input::Point(at), Input::Wait(3)]);
    }
}

/// The great door that lies most nearly on the way from `at` to `to`, as the
/// points walked through: before its arch, out where the wall is clear of it,
/// then its middle.
fn gate_between(at: Vec2, to: Vec2) -> Option<Vec<Vec2>> {
    use rareicon_world::great_doors::Kind;
    use rareicon_world::structures::Side;
    let tile = rareicon_world::TILE_SIZE as f32;
    let middle = |door: &rareicon_world::great_doors::GreatDoor| {
        (door.low.as_vec2() + door.size.as_vec2() / 2.0) * tile
    };
    let door = rareicon_world::great_doors::doors()
        .iter()
        .min_by(|one, two| {
            let (one, two) = (middle(one), middle(two));
            (one.distance(at) + one.distance(to)).total_cmp(&(two.distance(at) + two.distance(to)))
        })?;
    let out = match door.kind {
        Kind::Portcullis { hung, .. } => match hung.side {
            Side::North => Vec2::Y,
            Side::East => Vec2::X,
            Side::South => Vec2::NEG_Y,
            Side::West => Vec2::NEG_X,
        },
        Kind::Leaves => return Some(vec![middle(door)]),
    };
    Some(vec![middle(door) + out * GATE_OUT * tile, middle(door)])
}

/// Tiles out from a great door's line that its gatehouse and wall are clear.
const GATE_OUT: f32 = 20.0;

/// The furthest a stall is walked to to sell at, in world pixels.
const STALL_WALK: f32 = 4000.0;

/// How far one leg of a long walk is routed at a time.
const HOP: f32 = 320.0;

/// How far from the body the world is searched for something to walk to.
const SEARCHED: f32 = 1200.0;

/// How near a walk given up on something else is passed over too: a flaky
/// run gave up on six flowers in one field across a river, twelve seconds
/// each.
const LOST_NEAR: f32 = 160.0;

fn nearest(
    at: Vec2,
    found: impl Iterator<Item = (Entity, Vec2)>,
    run: &Run,
) -> Option<(Entity, Vec2)> {
    found
        .filter(|(it, there)| {
            there.distance(at) < SEARCHED
                && !run.skip.contains(it)
                && !run
                    .lost
                    .iter()
                    .any(|lost| lost.distance(*there) < LOST_NEAR)
        })
        .min_by(|one, two| one.1.distance(at).total_cmp(&two.1.distance(at)))
}

fn flower_at(world: &mut World, plant: Entity) -> Option<Vec2> {
    let at = world.get::<Transform>(plant)?;
    world.get::<crate::scenery::flora::Growing>(plant)?;
    Some(crate::scenery::flora::grows_at(at.translation))
}

/// Heights up the target the pointer tries, so what stands behind it is not
/// what is picked out.
const AIMS: [f32; 4] = [4.0, 12.0, 20.0, 28.0];

enum Aim {
    On,
    Trying,
    Missed,
}

fn named(what: crate::scenery::harvest::What) -> String {
    what.name(&crate::i18n::english()).to_string()
}

/// Points at `target` until the focus is on it, in reach.
fn aim(world: &mut World, run: &mut Run, target: Entity, foot: Vec2) -> Aim {
    let focus = world.resource::<crate::scenery::harvest::Focus>().0;
    if let Some(found) = focus.filter(|found| found.entity == target && found.in_reach) {
        if let Some(lacking) = found.lacking {
            info!("playthrough:   the {} wants {lacking:?}", named(found.what));
            return Aim::Missed;
        }
        return Aim::On;
    }
    if run.now - run.mark < 0.3 {
        return Aim::Trying;
    }
    if run.turned as usize >= AIMS.len() * 2 {
        let held = focus.map(|found| (named(found.what), found.in_reach));
        info!("playthrough:   never focused on {target}; the focus is {held:?}");
        return Aim::Missed;
    }
    point_at(run, foot, AIMS[run.turned as usize % AIMS.len()]);
    run.turned += 1;
    run.mark = run.now;
    Aim::Trying
}

/// [`give_up_on`] a walk to `target` at `there`, and on what stands near it.
fn lost_on_the_way(run: &mut Run, target: Entity, there: Vec2) {
    run.lost.push(there);
    give_up_on(run, target);
}

fn give_up_on(run: &mut Run, target: Entity) {
    run.skip.push(target);
    run.target = None;
    run.stage = 0;
}

/// Something gathered by walking to it, pointing at it and pressing F.
struct Gather {
    what: &'static str,
    /// Everything there is of it, and where each stands.
    found: fn(&mut World) -> Vec<(Entity, Vec2)>,
    /// Where one still stands; `None` once it is gone.
    at: fn(&mut World, Entity) -> Option<Vec2>,
    /// What it comes to in the bag.
    holds: fn(&Stack) -> bool,
    /// Worked blow by blow with F held, not taken with one press.
    held: bool,
}

const FLOWER: Gather = Gather {
    what: "flower",
    found: |world| {
        use crate::scenery::spoils::{Experience, lacks_for_flower};
        let learned = Experience(world.resource::<Experience>().0.clone());
        world
            .query::<(Entity, &Transform, &crate::scenery::flora::Growing)>()
            .iter(world)
            .filter(|(.., growing)| lacks_for_flower(growing.species, &learned).is_none())
            .map(|(plant, there, _)| (plant, crate::scenery::flora::grows_at(there.translation)))
            .collect()
    },
    at: flower_at,
    holds: |stack| matches!(stack, Stack::Flower { .. }),
    held: false,
};

const TREE: Gather = Gather {
    what: "tree",
    found: |world| {
        use rareicon_world::yields::{Bulk, bulk};
        // A young tree: an old one outlasts a full pool of energy, and a
        // sapling gives no logs.
        world
            .query::<(Entity, &GlobalTransform, &crate::scenery::tree::Rooted)>()
            .iter(world)
            .filter(|(.., rooted)| bulk(rooted.drawing) == Bulk::Young)
            .map(|(tree, there, _)| (tree, there.translation().truncate()))
            .collect()
    },
    at: |world, tree| {
        world.get::<crate::scenery::tree::Rooted>(tree)?;
        Some(world.get::<GlobalTransform>(tree)?.translation().truncate())
    },
    holds: |stack| {
        matches!(
            stack,
            Stack::Material {
                what: crate::scenery::spoils::Material::Log,
                ..
            }
        )
    },
    held: true,
};

fn pick_a_flower(world: &mut World, run: &mut Run) -> Poll {
    gather(world, run, &FLOWER)
}

fn chop_a_tree(world: &mut World, run: &mut Run) -> Poll {
    gather(world, run, &TREE)
}

fn gather(world: &mut World, run: &mut Run, it: &Gather) -> Poll {
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    let what = it.what;
    let held = carried(world, it.holds);
    if run.target.is_none() {
        let found = (it.found)(world);
        let Some((target, _)) = nearest(at, found.into_iter(), run) else {
            return Poll::Fail(format!(
                "no {what} this body may gather within {SEARCHED} of {at:.0}"
            ));
        };
        run.target = Some(target);
        run.had = held;
        if it.held {
            let kit: Vec<String> = world
                .query_filtered::<&Worn, With<Player>>()
                .single(world)
                .map(|worn| {
                    worn.iter()
                        .map(|garb| format!("{:?} {}", garb.slot, garb.name()))
                        .collect()
                })
                .unwrap_or_default();
            info!("playthrough:   at the {what}, wearing {kit:?}");
        }
    }
    let target = run.target.expect("chosen above");
    let there = (it.at)(world, target);
    let stage = run.stage;
    match (stage, there) {
        (0, Some(there)) => match steer(world, run, there, 20.0) {
            Steer::There => {
                run.turned = 0;
                run.mark = -1.0;
                run.next();
            }
            Steer::Going => {}
            Steer::Lost => lost_on_the_way(run, target, there),
        },
        (1, Some(there)) => match aim(world, run, target, there) {
            Aim::On if it.held => {
                run.inputs
                    .push_back(Input::Key(KeyCode::KeyF, ButtonState::Pressed));
                run.mark = run.now;
                run.next();
            }
            Aim::On => {
                run.tap(KeyCode::KeyF);
                run.mark = run.now;
                run.next();
            }
            Aim::Trying => {}
            Aim::Missed => give_up_on(run, target),
        },
        (2, _) if held > run.had => {
            if it.held {
                run.inputs
                    .push_back(Input::Key(KeyCode::KeyF, ButtonState::Released));
            }
            return Poll::Pass(format!("{what} gathered, {} -> {held}", run.had));
        }
        (2, _) if run.now - run.mark > if it.held { 30.0 } else { 8.0 } => {
            if it.held {
                run.inputs
                    .push_back(Input::Key(KeyCode::KeyF, ButtonState::Released));
            }
            let who = body(world);
            let energy = who
                .and_then(|who| world.get::<crate::actor::vitals::Energy>(who))
                .map(|energy| energy.now());
            let working =
                who.is_some_and(|who| world.get::<crate::actor::memao::Working>(who).is_some());
            let axe = worn(world, crate::actor::attire::Slot::Axe).map(|axe| axe.name());
            let cut = world
                .get::<crate::scenery::tree::Cut>(target)
                .map(|cut| cut.blows);
            let asked = run.deeds.len();
            return Poll::Fail(match there {
                Some(at_it) => format!(
                    "F on the {what} did nothing: {asked} asked, blows landed {cut:?}, working {working}, energy {energy:?}, axe {axe:?}, {:.0} away",
                    at_it.distance(at)
                ),
                None => {
                    format!("the {what} was gathered and none came to the bag; it holds {held}")
                }
            });
        }
        (0 | 1, None) => {
            run.target = None;
            run.stage = 0;
        }
        _ => {}
    }
    if run.since() > 140.0 {
        let left = there.map(|there| there.distance(at));
        return Poll::Fail(format!(
            "stage {stage}, the {what} {left:?} away, {} given up on",
            run.skip.len()
        ));
    }
    Poll::Wait
}

fn logs(world: &mut World) -> u16 {
    carried(world, TREE.holds)
}

/// The middle of each piece `keep` picks on a house's ground floor.
fn furnished(keep: impl Fn(&str) -> bool) -> Vec<Vec2> {
    let tile = rareicon_world::TILE_SIZE as f32;
    rareicon_world::structures::houses()
        .flat_map(|house| {
            let origin = house.origin();
            house
                .plan
                .furnish
                .iter()
                .filter(|furnish| furnish.storey == 0 && keep(furnish.piece))
                .map(|furnish| origin + (furnish.tile.as_vec2() + Vec2::splat(0.5)) * tile)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Walks to the nearest coal heap, opens its list with F and burns charcoal
/// from the logs just chopped.
fn make_something(world: &mut World, run: &mut Run) -> Poll {
    use rareicon_world::craft;
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    let charcoal = craft::recipes()
        .iter()
        .find(|recipe| recipe.action == "burn-charcoal")
        .expect("charcoal is burned");
    let logs = logs(world);
    let open = world.resource::<crate::ui::craft::Bench>().is_open();
    let heap = run.kept;
    match run.stage {
        0 => {
            let heap = furnished(|piece| charcoal.made_at(piece))
                .into_iter()
                .filter(|heap| !run.lost.iter().any(|lost| lost.distance(*heap) < 1.0))
                .min_by(|one, two| one.distance(at).total_cmp(&two.distance(at)));
            let Some(heap) = heap else {
                return Poll::Fail("no coal heap in any house".into());
            };
            info!(
                "playthrough:   a coal heap {:.0} away at {heap:.0}",
                heap.distance(at)
            );
            run.kept = heap;
            run.had = logs;
            run.next();
        }
        // There once the game itself has the heap in reach: a wall between
        // is near enough by distance and not by the rule.
        1 if craft::in_reach(charcoal, at, rareicon_world::structures::Storey::GROUND) => {
            run.mark = -1.0;
            run.turned = 0;
            run.next();
        }
        1 => match steer(world, run, heap, 4.0) {
            Steer::Going => {}
            Steer::There | Steer::Lost => {
                info!("playthrough:   the coal heap at {heap:.0} is out of reach from {at:.0}");
                run.lost.push(heap);
                run.stage = 0;
            }
        },
        2 if open => run.next(),
        2 if run.now - run.mark > 1.0 => {
            let focused = world.resource::<crate::scenery::harvest::Focus>();
            let free = crate::ui::craft::work_key_free(focused);
            let focus = focused.0.map(|found| named(found.what));
            if run.turned >= 4 || run.since() > 150.0 {
                let station = world.resource::<crate::ui::craft::Bench>().station.clone();
                let players = world
                    .query_filtered::<(), With<Player>>()
                    .iter(world)
                    .count();
                let storey = world
                    .query_filtered::<Option<&rareicon_world::structures::Storey>, With<Player>>()
                    .single(world)
                    .ok()
                    .flatten()
                    .copied();
                return Poll::Fail(format!(
                    "F by the coal heap opened no list; the focus is {focus:?}, the station {station:?}, the storey {storey:?}, {players} players, at {at:.0}"
                ));
            }
            // F works whatever it can in focus first, so it waits for that to go.
            if free {
                run.tap(KeyCode::KeyF);
                run.turned += 1;
            }
            run.mark = run.now;
        }
        3 => {
            let Some((piece, _)) =
                craft::any_station_near(at, rareicon_world::structures::Storey::GROUND)
            else {
                return Poll::Fail(format!("no station in reach of {at:.0}"));
            };
            let experience = world.resource::<crate::scenery::spoils::Experience>();
            let mut listed: Vec<&craft::Recipe> = craft::offered_by(&piece)
                .filter(|recipe| recipe.required_level <= experience.level(&recipe.profession) + 10)
                .collect();
            listed.sort_by_key(|recipe| recipe.required_level);
            let Some(row) = listed.iter().position(|recipe| recipe.key == charcoal.key) else {
                return Poll::Fail(format!("the {piece} in reach lists no charcoal"));
            };
            let Some(key) = DIGITS.get(row) else {
                return Poll::Fail(format!("charcoal is row {row}, past the number keys"));
            };
            run.tap(*key);
            run.mark = run.now;
            run.next();
        }
        4 if logs + 2 <= run.had => {
            return Poll::Pass(format!("charcoal burned, logs {} -> {logs}", run.had));
        }
        4 if run.now - run.mark > 15.0 => {
            return Poll::Fail(format!(
                "the charcoal never came; logs {} -> {logs}, list open {open}",
                run.had
            ));
        }
        _ => {}
    }
    Poll::Wait
}

const DIGITS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

fn funds(world: &World) -> u64 {
    world.resource::<crate::ui::bag::Funds>().0
}

fn shop_open(world: &World) -> bool {
    matches!(
        world.resource::<crate::ui::bed::Bed>().kept,
        Some(crate::ui::bed::Kept::Shop(_))
    )
}

/// The first square of the bag that holds nothing.
fn empty_square(world: &mut World) -> Option<usize> {
    let bag = world
        .query_filtered::<&Bag, With<Player>>()
        .single(world)
        .ok()?;
    bag.slots.iter().position(Option::is_none)
}

/// Walks to the nearest stall that buys something in the bag, waits for it to
/// open, opens it on the open key and drags that into it.
fn sell_at_a_stall(world: &mut World, run: &mut Run) -> Poll {
    use rareicon_world::items::{Item, Stack as Held};
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    let tile = rareicon_world::TILE_SIZE as f32;
    let front = run.kept;
    match run.stage {
        0 => {
            let held: Vec<(usize, Item, String)> = world
                .query_filtered::<&Bag, With<Player>>()
                .single(world)
                .map(|bag| {
                    bag.slots
                        .iter()
                        .enumerate()
                        .filter_map(|(square, stack)| {
                            let stack = (*stack)?;
                            Some((square, Held::from(stack).item, stack.name()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut stalls: Vec<(Vec2, Vec2, usize, &str, &str)> = Vec::new();
            for prop in rareicon_world::settlement::settlements()
                .iter()
                .flat_map(|settlement| settlement.props.iter())
            {
                let Some((wares, _)) = rareicon_world::villagers::wares(prop) else {
                    continue;
                };
                let Some((square, _, item)) = held
                    .iter()
                    .find(|(_, item, _)| wares.iter().any(|ware| item.is(*ware)))
                else {
                    continue;
                };
                let stand =
                    (prop.at + rareicon_world::villagers::front_of(&prop.piece) * 1.5) * tile;
                if stand.distance(at) < STALL_WALK
                    && !run.lost.iter().any(|lost| lost.distance(stand) < 1.0)
                {
                    stalls.push((prop.at, stand, *square, item.as_str(), prop.piece.as_str()));
                }
            }
            let Some(&(stall, stand, square, item, piece)) = stalls
                .iter()
                .min_by(|one, two| one.1.distance(at).total_cmp(&two.1.distance(at)))
            else {
                return Poll::Fail("no stall buys anything in the bag".into());
            };
            info!(
                "playthrough:   a stall {:.0} away at {stall:.0}, a {piece}, buys the {item} in square {square}",
                stand.distance(at)
            );
            run.stall = stall;
            run.kept = stand;
            run.had = square as u16;
            run.next();
        }
        1 if let Some(&via) = run.via.first() => match steer(world, run, via, 24.0) {
            Steer::Going => {}
            Steer::There | Steer::Lost => {
                run.via.remove(0);
                run.best = (f32::INFINITY, run.now);
                run.leg = None;
            }
        },
        1 => match steer(world, run, front, 12.0) {
            Steer::There => {
                run.mark = -1.0;
                run.turned = 0;
                run.next();
            }
            Steer::Going => {}
            // Stuck outside a town's wall, further from its gate than a
            // route is looked for: through the gate, once, then on.
            Steer::Lost => match gate_between(at, front).filter(|_| !run.gated) {
                Some(gate) => {
                    info!("playthrough:   through the gate by {gate:.0?}");
                    run.gated = true;
                    run.via = gate;
                    run.best = (f32::INFINITY, run.now);
                    run.leg = None;
                }
                _ => {
                    run.lost.push(front);
                    run.stage = 0;
                }
            },
        },
        2 if shop_open(world) => {
            run.mark = run.now;
            run.next();
        }
        // A moment for the shelf and the bag to lay out.
        3 if run.now - run.mark < 1.0 => {}
        // Its keeper keeps hours: a stall shut for the night or for lunch is
        // waited at.
        2 if !rareicon_world::furnished::open_stall_near(front, crate::iso::now())
            .is_some_and(|open| open.at == run.stall) =>
        {
            if run.now - run.mark > 10.0 {
                info!(
                    "playthrough:   the stall is shut at {:?}",
                    crate::iso::now()
                );
                run.mark = run.now;
            }
        }
        2 if run.now - run.mark > 0.4 => {
            let focus = world.resource::<crate::scenery::harvest::Focus>().0;
            let counter = (run.stall + Vec2::splat(0.5)) * tile;
            let on_the_stall = focus.is_some_and(|found| {
                found.in_reach
                    && matches!(found.what, crate::scenery::harvest::What::Piece(piece)
                        if piece.shop && piece.at.distance(counter) < 2.0 * tile)
            });
            if on_the_stall {
                // The open key, beside the work key; the shelf comes from the
                // server, so a second press waits long enough not to shut it.
                if run.now - run.mark < 2.0 {
                    return Poll::Wait;
                }
                if run.presses >= 6 {
                    info!(
                        "playthrough:   X on the {:?} at {:.0} never opened its shelf",
                        focus.map(|found| named(found.what)),
                        run.stall
                    );
                    run.lost.push(run.kept);
                    run.presses = 0;
                    run.stage = 0;
                    return Poll::Wait;
                }
                run.presses += 1;
                run.tap(KeyCode::KeyX);
            } else if run.turned as usize >= AIMS.len() * 3 {
                let held = focus.map(|found| (named(found.what), found.in_reach));
                return Poll::Fail(format!(
                    "the stall never came into focus; the focus is {held:?}"
                ));
            } else {
                let stall = (run.stall + Vec2::splat(0.5)) * tile;
                point_at(run, stall, AIMS[run.turned as usize % AIMS.len()]);
                run.turned += 1;
            }
            run.mark = run.now;
        }
        3 => {
            let square = usize::from(run.had);
            let Some(from) = laid_out::<crate::ui::bag::BagCell>(world, |cell| cell.0 == square)
            else {
                if run.now - run.mark > 2.0 {
                    run.mark = run.now;
                    run.tap(Panel::Bag.key().expect("the bag has a key"));
                }
                return Poll::Wait;
            };
            let free = world
                .resource::<crate::ui::bed::Bed>()
                .goods
                .as_ref()
                .and_then(|goods| goods.slots.iter().position(Option::is_none));
            let Some(onto) = free
                .and_then(|free| laid_out::<crate::ui::bed::BedCell>(world, |cell| cell.0 == free))
            else {
                return Poll::Wait;
            };
            run.funds = funds(world);
            run.drag(from, onto);
            run.mark = run.now;
            run.next();
        }
        // Sold on until the shelf has something the purse buys, for the
        // purchase that follows.
        4 if funds(world) > run.funds => {
            let had = funds(world);
            match bought_here(world, run.stall) {
                Some(square) if cheapest(world, had).is_none() => {
                    run.had = square as u16;
                    run.funds = had;
                    run.mark = run.now;
                    run.stage = 3;
                }
                _ => return Poll::Pass(format!("sold, purse {} -> {had}", run.funds)),
            }
        }
        // A shelf already holding all it keeps of that ware buys no more:
        // the next stall over is tried.
        4 if run.now - run.mark > 8.0 => {
            info!(
                "playthrough:   the stall at {:.0} would not buy it; the purse stayed {}",
                run.stall,
                funds(world)
            );
            run.lost.push(run.kept);
            run.tap(KeyCode::Escape);
            run.stage = 0;
        }
        _ => {}
    }
    Poll::Wait
}

/// Drags the cheapest thing on the open stall the purse covers into the bag.
/// The cheapest thing on the open shelf that `had` copper buys, by its square.
fn cheapest(world: &World, had: u64) -> Option<(usize, u64)> {
    use rareicon_world::items::{Item, Stack as Held};
    world
        .resource::<crate::ui::bed::Bed>()
        .goods
        .iter()
        .flat_map(|goods| goods.slots.iter().enumerate())
        .filter_map(|(square, stack)| {
            let Item::Thing(key) = Held::from((*stack)?).item else {
                return None;
            };
            let price = u64::from(rareicon_world::items::price(key));
            (price <= had).then_some((square, price))
        })
        .min_by_key(|(_, price)| *price)
}

/// A square of the bag holding something the stall at `stall`, in tiles, buys.
fn bought_here(world: &mut World, stall: Vec2) -> Option<usize> {
    use rareicon_world::items::Stack as Held;
    let prop = rareicon_world::furnished::stall_at(stall.floor().as_ivec2())?;
    let (wares, _) = rareicon_world::villagers::wares(&prop)?;
    let bag = world
        .query_filtered::<&Bag, With<Player>>()
        .single(world)
        .ok()?;
    bag.slots.iter().position(|stack| {
        stack.is_some_and(|stack| {
            let item = Held::from(stack).item;
            wares.iter().any(|ware| item.is(*ware))
        })
    })
}

fn buy_at_the_stall(world: &mut World, run: &mut Run) -> Poll {
    let had = funds(world);
    match run.stage {
        0 if !shop_open(world) => return Poll::Fail("no stall is open".into()),
        0 => {
            let Some((square, price)) = cheapest(world, had) else {
                return Poll::Fail(format!("nothing on the stall for {had} copper"));
            };
            let (Some(from), Some(onto)) = (
                laid_out::<crate::ui::bed::BedCell>(world, |cell| cell.0 == square),
                empty_square(world).and_then(|free| {
                    laid_out::<crate::ui::bag::BagCell>(world, |cell| cell.0 == free)
                }),
            ) else {
                return Poll::Wait;
            };
            info!("playthrough:   buying square {square} for about {price} of {had}");
            run.funds = had;
            run.drag(from, onto);
            run.mark = run.now;
            run.next();
        }
        1 if had < run.funds => {
            run.tap(KeyCode::Escape);
            return Poll::Pass(format!("bought, purse {} -> {had}", run.funds));
        }
        1 if run.now - run.mark > 8.0 => {
            return Poll::Fail(format!("dragged into the bag and the purse stayed {had}"));
        }
        _ => {}
    }
    Poll::Wait
}

fn fourth_goal_ticked(world: &mut World, run: &mut Run) -> Poll {
    first_goal_at(world, run, 4)
}

/// The chain done: first steps is in the journal as finished.
fn first_steps_done(world: &mut World, run: &mut Run) -> Poll {
    let held = journal(world);
    match held
        .as_ref()
        .is_some_and(|held| held.done.iter().any(|done| *done == FIRST))
    {
        true => Poll::Pass(format!("done {:?}", held.map(|held| held.done))),
        false if run.since() > 8.0 => Poll::Fail(format!("the journal is {held:?}")),
        false => Poll::Wait,
    }
}

fn journal(world: &mut World) -> Option<Journal> {
    let me = world.get_resource::<crate::net::Me>()?.0.player_id;
    world
        .query::<&Journal>()
        .iter(world)
        .find(|journal| journal.player == me)
        .cloned()
}

/// A companion's gathering moves the journal on too, so a step is asked for at least.
fn first_goal_at(world: &mut World, run: &Run, step: u16) -> Poll {
    let held = journal(world);
    let there = held.as_ref().is_some_and(|held| {
        held.done.iter().any(|done| *done == FIRST)
            || held
                .open
                .iter()
                .any(|open| open.quest == FIRST && open.step >= step)
    });
    match there {
        true => Poll::Pass(format!("{:?}", held.map(|held| held.open))),
        false if run.since() > 8.0 => Poll::Fail(format!("the journal is {held:?}")),
        false => Poll::Wait,
    }
}

fn first_goal_given(world: &mut World, run: &mut Run) -> Poll {
    first_goal_at(world, run, 0)
}

fn first_goal_ticked(world: &mut World, run: &mut Run) -> Poll {
    first_goal_at(world, run, 1)
}

fn second_goal_ticked(world: &mut World, run: &mut Run) -> Poll {
    first_goal_at(world, run, 2)
}

fn third_goal_ticked(world: &mut World, run: &mut Run) -> Poll {
    first_goal_at(world, run, 3)
}

/// Whether `held` has all of `left`, as far on or further.
fn as_far(held: &Journal, left: &Journal) -> bool {
    let further = |was: &Underway| {
        held.done.contains(&was.quest)
            || held.open.iter().any(|is| {
                is.quest == was.quest
                    && match is.step == was.step {
                        true => {
                            is.counts.len() == was.counts.len()
                                && is.counts.iter().zip(&was.counts).all(|(is, was)| is >= was)
                        }
                        false => is.step > was.step,
                    }
            })
    };
    left.done.iter().all(|done| held.done.contains(done)) && left.open.iter().all(further)
}

fn goals_kept(world: &mut World, run: &mut Run) -> Poll {
    let Some(left) = run.goals.clone() else {
        return Poll::Fail("no journal was noted as the world was left".into());
    };
    match journal(world) {
        Some(held) if as_far(&held, &left) => Poll::Pass(format!("{:?}", held.open)),
        held if run.since() > 8.0 => Poll::Fail(format!("left with {left:?}, back to {held:?}")),
        _ => Poll::Wait,
    }
}

const ROWS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// Somebody offered a word and not answering is asked once more, then
/// passed over for somebody else.
fn unanswered(run: &mut Run, who: Entity, name: &str) -> Option<Poll> {
    run.had += 1;
    if run.had >= 10 {
        return Some(Poll::Fail(format!(
            "{} words asked and none answered, the last of {name}",
            run.had
        )));
    }
    run.kept.y += 1.0;
    match run.kept.y >= 2.0 {
        true => give_up_on(run, who),
        false => run.stage = 0,
    }
    None
}

fn talk_to_a_villager(world: &mut World, run: &mut Run) -> Poll {
    use crate::scenery::harvest::Folk;
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    if run.target.is_none() {
        // Only who answers: a goblin scout is folk too, offers no word, and
        // ten of its silences failed the step.
        let folk: Vec<(Entity, Vec2)> = world
            .query_filtered::<(Entity, &GlobalTransform, &mmorpg_net::NpcId), With<Folk>>()
            .iter(world)
            .filter(|(.., npc)| {
                rareicon_world::villagers::talks(rareicon_world::sheet::NpcId(npc.0))
            })
            .map(|(who, there, _)| (who, there.translation().truncate()))
            .collect();
        let Some((who, there)) = nearest(at, folk.into_iter(), run) else {
            return match run.since() > 10.0 {
                true => Poll::Fail(format!("nobody within {SEARCHED} of {at:.0}")),
                false => Poll::Wait,
            };
        };
        run.target = Some(who);
        run.kept = Vec2::new(there.distance(at), 0.0);
    }
    let who = run.target.expect("chosen above");
    let Some(there) = world
        .get::<GlobalTransform>(who)
        .map(|there| there.translation().truncate())
    else {
        run.target = None;
        run.stage = 0;
        return Poll::Wait;
    };
    let name = world.get::<Folk>(who).map_or("?", |folk| folk.0);
    let talking = world
        .resource::<crate::ui::converse::Conversation>()
        .is_open();
    let offered = world
        .resource::<crate::ui::interact::Menu>()
        .offered()
        .map(|offered| offered.acts.clone());
    let stage = run.stage;
    match stage {
        0 => match steer(world, run, there, 20.0) {
            Steer::There => {
                run.turned = 0;
                run.mark = -1.0;
                run.next();
            }
            Steer::Going => {}
            Steer::Lost => lost_on_the_way(run, who, there),
        },
        1 => match aim(world, run, who, there) {
            Aim::On => {
                run.tap(KeyCode::KeyF);
                run.mark = run.now;
                run.next();
            }
            // Walked off out of reach, or never reached.
            Aim::Trying if there.distance(at) > 30.0 => run.stage = 0,
            Aim::Trying => {}
            Aim::Missed => give_up_on(run, who),
        },
        2 => {
            use rareicon_world::interact::Interaction;
            if let Some(acts) = offered {
                let Some(row) = acts.iter().position(|act| *act == Interaction::Talk) else {
                    return Poll::Fail(format!("{name} offers {acts:?}, not a word"));
                };
                run.tap(ROWS[row]);
                run.mark = run.now;
                run.next();
            } else if talking {
                run.mark = run.now;
                run.next();
            } else if run.now - run.mark > 2.0 {
                info!("playthrough:   no menu from {name} at {there:.0}");
                if let Some(failed) = unanswered(run, who, name) {
                    return failed;
                }
            }
        }
        3 if talking => {
            run.tap(KeyCode::Escape);
            run.mark = run.now;
            run.next();
        }
        3 if run.now - run.mark > 4.0 => {
            info!("playthrough:   no word from {name} at {there:.0}");
            if let Some(failed) = unanswered(run, who, name) {
                return failed;
            }
        }
        4 if !talking => {
            return match showing(world) {
                true => Poll::Fail("escape opened the options as well as leaving the talk".into()),
                false => Poll::Pass(format!("{name}, {:.0} away at the start", run.kept.x)),
            };
        }
        4 if run.now - run.mark > 6.0 => {
            return Poll::Fail(format!("escape did not leave the talk with {name}"));
        }
        _ => {}
    }
    if run.since() > 140.0 {
        return Poll::Fail(format!(
            "stage {stage}, {name} {:.0} away, {} given up on",
            there.distance(at),
            run.skip.len()
        ));
    }
    Poll::Wait
}

fn strike_a_beast(world: &mut World, run: &mut Run) -> Poll {
    use mmorpg_net::Health as Sent;
    use mmorpg_net::dim2::{Beast, Creature, Position};
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    if run.target.is_none() {
        let beasts: Vec<(Entity, Vec2)> = world
            .query::<(Entity, &Beast, &Position, &Sent)>()
            .iter(world)
            .filter(|(_, beast, _, health)| beast.kind() != Creature::Dragon && health.current > 0)
            .map(|(it, _, there, _)| (it, there.0))
            .collect();
        let Some((beast, _)) = nearest(at, beasts.into_iter(), run) else {
            return match run.since() > 10.0 {
                true => Poll::Fail(format!("no creature within {SEARCHED} of {at:.0}")),
                false => Poll::Wait,
            };
        };
        run.target = Some(beast);
        run.had = world.get::<Sent>(beast).map_or(0, |health| health.current);
    }
    let beast = run.target.expect("chosen above");
    let (Some(there), Some(health), Some(kind)) = (
        world.get::<Position>(beast).map(|there| there.0),
        world.get::<Sent>(beast).map(|health| health.current),
        world.get::<Beast>(beast).map(Beast::kind),
    ) else {
        return Poll::Fail("the creature went before it was struck".into());
    };
    if health < run.had {
        return Poll::Pass(format!("a {kind:?}, health {} -> {health}", run.had));
    }
    let stage = run.stage;
    match stage {
        0 => match steer(world, run, there, 22.0) {
            Steer::There => {
                face(world, run, there);
                run.tap(KeyCode::KeyQ);
                run.mark = run.now;
                run.next();
            }
            Steer::Going => {}
            Steer::Lost => {
                run.skip.push(beast);
                run.lost.push(there);
                run.target = None;
            }
        },
        _ if run.now - run.mark > 0.8 => run.stage = 0,
        _ => {}
    }
    if run.since() > 140.0 {
        return Poll::Fail(format!(
            "a {kind:?} {:.0} away, health {health} of {} before",
            there.distance(at),
            run.had
        ));
    }
    Poll::Wait
}

fn leave_the_world(world: &mut World, run: &mut Run) -> Poll {
    let stage = run.stage;
    match stage {
        0 => {
            run.tap(KeyCode::Escape);
            run.next();
        }
        1 if showing(world) => run.next(),
        2 if focus_on(world, run, "Leave", KeyCode::ArrowUp) => {
            run.tap(KeyCode::Enter);
            run.tap(KeyCode::Enter);
            run.next();
        }
        3 if way(world) == Some(Way::Choosing)
            && !world.contains_resource::<Adventure>()
            && player_at(world).is_none()
            && slot(world, Choice::Options).is_some() =>
        {
            return Poll::Pass(String::new());
        }
        _ => {}
    }
    Poll::Wait
}

fn in_a_world(world: &mut World, adventure: bool) -> bool {
    way(world) == Some(Way::Alone)
        && world.contains_resource::<Adventure>() == adventure
        && world.contains_resource::<crate::world::ready::Uncovered>()
        && player_at(world).is_some()
}

fn solo_begun(world: &mut World, run: &mut Run) -> Poll {
    let asked = match run.stage {
        0 => Some(Choice::Modes),
        1 if page(world) == Page::Modes => Some(Choice::Alone),
        2 if page(world) == Page::Worlds => {
            return Poll::Fail(
                "a world was kept already: playthrough.sh gives the game a home of its own".into(),
            );
        }
        2 if in_a_world(world, false) => {
            if !world.contains_resource::<crate::front::Keeping>() {
                return Poll::Fail("the world is not being kept".into());
            }
            run.kept.x = run.now;
            run.next();
            None
        }
        3 if run.now - run.kept.x > 2.0 => return Poll::Pass(String::new()),
        _ => None,
    };
    if let Some(at) = asked.and_then(|choice| slot(world, choice)) {
        run.click(at, MouseButton::Left);
        run.next();
    }
    Poll::Wait
}

fn solo_walk(world: &mut World, run: &mut Run) -> Poll {
    let Some(at) = player_at(world) else {
        return Poll::Fail("no body".into());
    };
    match run.stage {
        0 => {
            run.kept = at;
            run.hold(KeyCode::KeyS, 90);
            run.hold(KeyCode::KeyA, 60);
            run.inputs.push_back(Input::Wait(30));
            run.next();
            Poll::Wait
        }
        _ => match at.distance(run.kept) {
            went if went > 24.0 => {
                run.left_at = Some(at);
                Poll::Pass(format!("went {went:.0}, to {at:.0}"))
            }
            went if run.since() > 8.0 => Poll::Fail(format!("went only {went:.1}")),
            _ => Poll::Wait,
        },
    }
}

/// Leaves for the menu, and finds the world kept there.
fn leave_kept(world: &mut World, run: &mut Run) -> Poll {
    if run.stage == 0 {
        run.left_at = player_at(world).or(run.left_at);
        run.goals = journal(world).or(run.goals.take());
    }
    match leave_the_world(world, run) {
        Poll::Pass(_) => {}
        poll => return poll,
    }
    match crate::saves::Saves::here(None).map(|saves| saves.kept()) {
        Some(kept) if !kept.is_empty() => Poll::Pass(format!("kept in {}", kept[0].slot)),
        _ => Poll::Fail("no world was kept".into()),
    }
}

fn continued(world: &mut World, run: &mut Run) -> Poll {
    let asked = match run.stage {
        0 => Some(Choice::Modes),
        1 if page(world) == Page::Modes => Some(Choice::Alone),
        2 if page(world) == Page::Worlds => Some(Choice::Continue),
        3 if in_a_world(world, false) => {
            run.kept.x = run.now;
            run.next();
            None
        }
        4 if run.now - run.kept.x > 2.0 => {
            let (Some(at), Some(left)) = (player_at(world), run.left_at) else {
                return Poll::Fail("nowhere was noted as the world was left".into());
            };
            return match at.distance(left) {
                off if off < 32.0 => Poll::Pass(format!("{off:.0} from where it was left")),
                off => Poll::Fail(format!("the body is at {at:.0}, {off:.0} from {left:.0}")),
            };
        }
        _ => None,
    };
    if let Some(at) = asked.and_then(|choice| slot(world, choice)) {
        run.click(at, MouseButton::Left);
        run.next();
    }
    Poll::Wait
}

fn hear_deeds(
    mut run: ResMut<Run>,
    mut asked: MessageReader<crate::scenery::harvest::Requested>,
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<crate::scenery::harvest::Focus>,
) {
    run.deeds.extend(asked.read().map(|asked| asked.deed));
    if keys.just_pressed(KeyCode::KeyF) {
        let seen = focus.0.map(|found| {
            (
                found.entity,
                named(found.what),
                found.in_reach,
                found.pointed,
                found.lacking,
                found.what.deeds(),
            )
        });
        info!(
            "playthrough:   F with {seen:?}, deeds heard {:?}",
            run.deeds
        );
    }
}
