//! The title, pause and settings screens; off play the world's clock stops and input reaches only them.
//! `RENTEARTH_MENU=0|1` skips or forces the title (shots and demos skip it); `RENTEARTH_MUSEUM=1` opens the museum.

use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kbve_i18n::I18n;

use crate::actors::camera::Eye;
use crate::base::Screen;
use crate::ui::language::Language;
use crate::ui::language::keys::menu::{self as words, screen as said};
use crate::ui::settings::{Choice, Kept, Settings};
use crate::ui::{self, Ease, Held, Leaving};

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Came>()
            .init_resource::<SettingsOpen>()
            .init_resource::<Picked>()
            .configure_sets(
                PreUpdate,
                (Heard, Hushed)
                    .chain()
                    .after(InputSystems)
                    .after(bevy::ui::UiSystems::Focus),
            )
            .add_systems(PreUpdate, (keys.in_set(Heard), hush.in_set(Hushed)))
            .add_systems(OnEnter(Screen::Title), show)
            .add_systems(OnEnter(Screen::Paused), show)
            .add_systems(OnExit(Screen::Title), hide)
            .add_systems(OnExit(Screen::Paused), hide)
            .add_systems(Update, (clock, reshow, (pick, values).after(reshow)))
            .add_systems(
                Update,
                stow.run_if(|screen: Res<State<Screen>>| {
                    matches!(screen.get(), Screen::Museum | Screen::Title)
                }),
            )
            .add_systems(OnExit(Screen::Museum), unstow)
            .add_systems(OnExit(Screen::Title), unstow)
            .add_systems(PostUpdate, pause.run_if(in_state(Screen::Playing)))
            .add_observer(clicked);
    }
}

/// The screen the museum was entered from, to go back to.
#[derive(Resource, Default)]
pub struct Came(pub Screen);

#[derive(Resource, Default)]
pub(crate) struct SettingsOpen(bool);

/// Heard by the screens off play, before what is pressed is let go of.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Heard;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct Hushed;

/// What a button does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Play,
    Resume,
    Museum,
    Settings,
    Back,
    Title,
    Quit,
    Set(Choice),
}

impl Act {
    fn key(self) -> &'static str {
        match self {
            Act::Play => said::PLAY,
            Act::Resume => said::RESUME,
            Act::Museum => said::MUSEUM,
            Act::Settings => words::tabs::SETTINGS,
            Act::Back => said::BACK,
            Act::Title => said::TITLE,
            Act::Quit => said::QUIT,
            Act::Set(choice) => choice.key(),
        }
    }
}

/// The nth button down the screen, and the one picked out, by the keys or
/// the pointer.
#[derive(Component, Clone, Copy)]
struct Nth(usize);

#[derive(Resource, Default)]
pub(crate) struct Picked(pub(crate) Option<usize>);

/// The arrow on a setting's button that turns it back.
#[derive(Component)]
struct Backward;

/// What a thing is set to, as its button says it.
#[derive(Component)]
struct Value(Choice);

#[derive(Component)]
struct MenuRoot;

/// A screen of the menu's or the museum's, which stays up off play while the
/// game's own are put away.
#[derive(Component)]
pub struct Overlay;

/// One of the game's screens put away off play, to be put back.
#[derive(Component)]
pub struct Stowed;

const DARK: Color = Color::srgb(0.008, 0.014, 0.024);
/// Seconds between one button coming in and the next.
const STAGGER: f32 = 0.05;

/// Whether the city's loading screen still covers the view.
fn covered(loading: &Query<(), With<crate::places::city::Loading>>, time: &Time<Real>) -> bool {
    !loading.is_empty() || time.elapsed_secs() < 1.0
}

/// The world's clock runs in play, and at the title until the city is in.
fn clock(
    screen: Res<State<Screen>>,
    loading: Query<(), With<crate::places::city::Loading>>,
    real: Res<Time<Real>>,
    mut time: ResMut<Time<Virtual>>,
) {
    let still = match screen.get() {
        Screen::Playing => false,
        Screen::Title => !covered(&loading, &real),
        Screen::Paused | Screen::Museum => true,
    };
    match (still, time.is_paused()) {
        (true, false) => time.pause(),
        (false, true) => time.unpause(),
        _ => {}
    }
}

/// Esc in play, if nothing open took it, pauses.
fn pause(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<Screen>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.set(Screen::Paused);
    }
}

/// Esc paused goes back to play, or out of the settings; the arrows go down
/// the buttons, Enter presses one, and left and right turn a setting.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Query<(&Nth, &Act), Without<Held>>,
    mut picked: ResMut<Picked>,
    mut pressed: Pressed,
) {
    use KeyCode::*;
    let screen = *pressed.screen.get();
    if !matches!(screen, Screen::Title | Screen::Paused) {
        return;
    }
    if keys.just_pressed(Escape) {
        match (screen, pressed.settings.0) {
            (_, true) => pressed.settings.0 = false,
            (Screen::Paused, false) => pressed.next.set(Screen::Playing),
            _ => {}
        }
        return;
    }
    let step = |back: [KeyCode; 2], on: [KeyCode; 2]| {
        keys.any_just_pressed(on) as isize - keys.any_just_pressed(back) as isize
    };
    let down = step([ArrowUp, KeyW], [ArrowDown, KeyS]);
    if down != 0 {
        picked.0 = stepped(picked.0, buttons.iter().count(), down);
    }
    // With none picked out, Enter plays.
    let at = picked.0.or((!pressed.settings.0).then_some(0));
    let Some((_, act)) = (buttons.iter()).find(|(nth, _)| at == Some(nth.0)) else {
        return;
    };
    let along = step([ArrowLeft, KeyA], [ArrowRight, KeyD]);
    if along != 0 && matches!(act, Act::Set(_)) {
        pressed.press(*act, along);
    } else if keys.any_just_pressed([Enter, NumpadEnter]) {
        pressed.press(*act, 1);
    }
}

/// The button `by` on from `at` of `of`, round again past either end; the
/// first or the last when none was picked out.
fn stepped(at: Option<usize>, of: usize, by: isize) -> Option<usize> {
    let from = match (at, by < 0) {
        (Some(at), _) => at as isize,
        (None, true) => 0,
        (None, false) => -1,
    };
    (of > 0).then(|| (from + by).rem_euclid(of as isize) as usize)
}

/// Off play, nothing pressed reaches the game.
fn hush(
    screen: Res<State<Screen>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
) {
    if *screen.get() == Screen::Playing {
        return;
    }
    keys.reset_all();
    buttons.reset_all();
    motion.delta = Vec2::ZERO;
    scroll.delta = Vec2::ZERO;
}

/// The screen goes out, its buttons no longer pressed.
fn hide(
    mut commands: Commands,
    shown: Query<Entity, (With<MenuRoot>, Without<Leaving>)>,
    acts: Query<Entity, With<Act>>,
) {
    for entity in &shown {
        commands.entity(entity).insert(Leaving);
    }
    for act in &acts {
        commands.entity(act).insert(Held);
    }
}

#[allow(clippy::too_many_arguments)]
fn reshow(
    commands: Commands,
    settings: Res<SettingsOpen>,
    screen: Res<State<Screen>>,
    shown: Query<Entity, (With<MenuRoot>, Without<Leaving>)>,
    eye: Query<Entity, With<Eye>>,
    loading: Query<(), With<crate::places::city::Loading>>,
    real: Res<Time<Real>>,
    mut was_covered: Local<bool>,
    window: Query<&Window, With<PrimaryWindow>>,
    words: Res<I18n>,
    mut picked: ResMut<Picked>,
    mut laid_at: Local<f32>,
) {
    let now_covered = covered(&loading, &real);
    let missing = shown.is_empty() && !eye.is_empty();
    let resized = std::mem::replace(&mut *laid_at, ui::scale()) != ui::scale();
    let changed = settings.is_changed()
        || missing
        || resized
        || std::mem::replace(&mut *was_covered, now_covered) != now_covered;
    if !changed || !matches!(screen.get(), Screen::Title | Screen::Paused) {
        return;
    }
    let mut commands = commands;
    if settings.is_changed() {
        picked.0 = None;
    }
    for entity in &shown {
        commands.entity(entity).despawn();
    }
    lay(
        &mut commands,
        *screen.get(),
        &settings,
        &eye,
        now_covered,
        &window,
        &words,
        (missing || settings.is_changed(), !missing),
    );
}

#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    settings: Res<SettingsOpen>,
    screen: Res<State<Screen>>,
    eye: Query<Entity, With<Eye>>,
    loading: Query<(), With<crate::places::city::Loading>>,
    real: Res<Time<Real>>,
    window: Query<&Window, With<PrimaryWindow>>,
    words: Res<I18n>,
    mut picked: ResMut<Picked>,
) {
    picked.0 = None;
    lay(
        &mut commands,
        *screen.get(),
        &settings,
        &eye,
        covered(&loading, &real),
        &window,
        &words,
        (true, false),
    );
}

/// A screen's title and a column of buttons at its left, over the world
/// dimmed; coming in one after another when `fresh`, or there at once, and
/// the world already dimmed where it comes `over` another.
#[allow(clippy::too_many_arguments)]
fn lay(
    commands: &mut Commands,
    screen: Screen,
    settings: &SettingsOpen,
    eye: &Query<Entity, With<Eye>>,
    covered: bool,
    window: &Query<&Window, With<PrimaryWindow>>,
    words: &I18n,
    (fresh, over): (bool, bool),
) {
    if let Ok(window) = window.single() {
        ui::fit(window);
    }
    let root = ground(commands, eye, covered, fresh && !over, settings.0);
    let buttons = match (screen, settings.0) {
        (_, true) => {
            title(
                commands,
                root,
                words.get(words::tabs::SETTINGS),
                52.0,
                fresh,
            );
            let mut nth = 0;
            let side = |commands: &mut Commands, under, direction, gap| {
                let node = Node {
                    flex_direction: direction,
                    column_gap: ui::px(gap),
                    row_gap: ui::px(gap),
                    ..default()
                };
                commands
                    .spawn((node, Pickable::IGNORE, ChildOf(under)))
                    .id()
            };
            let across = side(commands, root, FlexDirection::Row, 36.0);
            for lists in [
                &[
                    (words::settings::STORY, &Choice::STORY[..]),
                    (words::settings::DISPLAY, &Choice::DISPLAY[..]),
                ][..],
                &[(words::settings::SOUND, &Choice::SOUND[..])][..],
            ] {
                let column = side(commands, across, FlexDirection::Column, 4.0);
                for (heading, choices) in lists.iter().copied() {
                    section(commands, column, heading);
                    for choice in choices {
                        setting(commands, column, *choice, nth);
                        nth += 1;
                    }
                }
            }
            commands.spawn((
                Node {
                    height: ui::px(14.0),
                    ..default()
                },
                ChildOf(root),
            ));
            let ease = Ease::after(0.1);
            button(commands, root, Act::Back, nth, words, ease, fresh);
            hints(
                commands,
                root,
                &[("\u{2190} \u{2192}", said::CHANGE), ("Esc", said::BACK)],
            );
            return;
        }
        (Screen::Paused, false) => {
            title(commands, root, words.get(said::PAUSED), 64.0, fresh);
            hints(
                commands,
                root,
                &[("Enter", said::CHOOSE), ("Esc", said::RESUME)],
            );
            vec![
                Act::Resume,
                Act::Settings,
                Act::Museum,
                Act::Title,
                Act::Quit,
            ]
        }
        _ => {
            title(commands, root, "RentEarth", 108.0, fresh);
            hints(
                commands,
                root,
                &[("\u{2191} \u{2193}", said::CHOOSE), ("Enter", said::PLAY)],
            );
            vec![Act::Play, Act::Museum, Act::Settings, Act::Quit]
        }
    };
    if covered && screen == Screen::Title {
        commands.spawn((
            ui::heading("", 18.0, ui::LIVE),
            ui::Said::key(said::LOADING),
            Node {
                margin: UiRect::bottom(ui::px(10.0)),
                ..default()
            },
            ChildOf(root),
        ));
    }
    let can = |act: &Act| !(cfg!(target_arch = "wasm32") && *act == Act::Quit);
    for (nth, act) in buttons.into_iter().filter(can).enumerate() {
        let ease = match fresh {
            true => Ease::after(0.1 + nth as f32 * STAGGER),
            false => Ease::shown(),
        };
        button(commands, root, act, nth, words, ease, fresh);
    }
}

/// The screen itself: the world dimmed, darkest at the left where the words
/// are, or well across it for `wide` ones.
fn ground(
    commands: &mut Commands,
    eye: &Query<Entity, With<Eye>>,
    covered: bool,
    fresh: bool,
    wide: bool,
) -> Entity {
    let ease = match fresh {
        true => Ease::after(0.0),
        false => Ease::shown(),
    };
    let mut root = commands.spawn((
        MenuRoot,
        Overlay,
        GlobalZIndex(110),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            justify_content: JustifyContent::Center,
            padding: UiRect::new(Val::Percent(8.0), Val::ZERO, Val::ZERO, ui::px(40.0)),
            row_gap: ui::px(4.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
        ease,
        ui::Looks::still(ui::Look {
            fill: DARK.with_alpha(if covered { 1.0 } else { 0.22 }),
            ..default()
        }),
    ));
    if let Ok(eye) = eye.single() {
        root.insert(UiTargetCamera(eye));
    }
    let root = root.id();
    if covered {
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::ZERO,
                top: Val::ZERO,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            ZIndex(-2),
            limb(),
            Pickable::IGNORE,
            ChildOf(root),
        ));
    }
    let dark = DARK.with_alpha(0.94);
    let (reach, from) = if wide { (100.0, 0.7) } else { (64.0, 0.0) };
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::ZERO,
            top: Val::ZERO,
            width: Val::Percent(reach),
            height: Val::Percent(100.0),
            ..default()
        },
        ZIndex(-1),
        ui::scrim(dark, LinearGradient::TO_RIGHT, from),
        ui::Tint {
            by: root,
            rest: dark,
            lit: dark,
        },
        Pickable::IGNORE,
        ChildOf(root),
    ));
    root
}

/// A planet's lit edge from its night side, to look at while the world loads.
fn limb() -> BackgroundGradient {
    let at = |red: f32, green: f32, blue: f32, alpha: f32, of: f32| {
        ColorStop::new(Color::srgba(red, green, blue, alpha), Val::Vh(130.0 * of))
    };
    BackgroundGradient::from(RadialGradient::new(
        UiPosition::new(Vec2::new(0.3, 0.5), Val::ZERO, Val::Vh(78.0)),
        RadialGradientShape::Circle(Val::Vh(182.0)),
        vec![
            at(0.004, 0.01, 0.02, 1.0, 0.0),
            at(0.006, 0.016, 0.034, 1.0, 0.9),
            at(0.02, 0.07, 0.15, 1.0, 0.97),
            at(0.1, 0.3, 0.55, 1.0, 0.994),
            at(0.7, 0.9, 1.0, 1.0, 1.0),
            at(0.18, 0.45, 0.8, 0.6, 1.006),
            at(0.05, 0.15, 0.32, 0.3, 1.04),
            at(0.02, 0.05, 0.12, 0.0, 1.4),
        ],
    ))
}

fn title(commands: &mut Commands, root: Entity, words: &str, size: f32, fresh: bool) {
    let ease = match fresh {
        true => Ease::after(0.0),
        false => Ease::shown(),
    };
    // Letters of a script that runs together are never spread apart.
    let spread = match words.is_ascii() {
        true => size * 0.1 * ui::scale(),
        false => 0.0,
    };
    let heading = words.to_uppercase();
    let look = |look: ui::Look| ui::Looks::new(look, look);
    let mut words = commands.spawn((
        ui::heading("", size, ui::INK),
        bevy::text::LetterSpacing::Px(spread),
        Node {
            margin: UiRect::left(ui::px(-size * 0.05)),
            ..default()
        },
        ease.clone(),
        look(ui::Look {
            ink: ui::INK,
            ..default()
        }),
        ChildOf(root),
    ));
    match fresh {
        true => words.insert(ui::Reveal::new(heading, ui::How::Decrypted, 0.7)),
        false => words.insert(Text::new(heading)),
    };
    commands.spawn((
        Node {
            width: ui::px(size * 1.2),
            height: ui::px(3.0),
            margin: UiRect::bottom(ui::px((size * 0.36).min(30.0))),
            ..default()
        },
        BackgroundColor(Color::NONE),
        ease,
        look(ui::Look {
            fill: ui::ACCENT,
            ..default()
        }),
        ChildOf(root),
    ));
}

/// What the keys do, along the foot of the screen.
fn hints(commands: &mut Commands, root: Entity, keys: &[(&'static str, &'static str)]) {
    let foot = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(8.0),
                bottom: ui::px(26.0),
                column_gap: ui::px(22.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    for (cap, does) in keys {
        let pair = (ui::Said::plain(cap), ui::Said::key(does));
        ui::key(commands, foot, pair, ui::scale());
    }
}

fn section(commands: &mut Commands, root: Entity, key: &'static str) {
    commands.spawn((
        ui::heading("", 15.0, ui::ACCENT),
        ui::Said::key(key),
        Node {
            margin: UiRect::new(ui::px(16.0), Val::ZERO, ui::px(8.0), ui::px(2.0)),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(root),
    ));
}

/// The face of a button: a bar that comes up at its left, and a light off
/// it, as it is picked out.
fn face(
    commands: &mut Commands,
    root: Entity,
    (act, nth): (Act, usize),
    (wide, high): (f32, f32),
    ease: Ease,
) -> Entity {
    let face = commands
        .spawn((
            act,
            Nth(nth),
            Node {
                width: ui::px(wide),
                height: ui::px(high),
                padding: UiRect::horizontal(ui::px(16.0)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            ease,
            ui::Looks::new(
                ui::Look::default(),
                ui::Look {
                    shift: Vec2::new(8.0, 0.0),
                    ..default()
                },
            ),
            Hovered::default(),
            ChildOf(root),
        ))
        .id();
    let part = |width: Val| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: Val::ZERO,
                top: Val::ZERO,
                width,
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(face),
        )
    };
    let tint = |lit: Color| ui::Tint {
        by: face,
        rest: Color::NONE,
        lit,
    };
    commands.spawn((
        part(Val::Percent(100.0)),
        ui::scrim(Color::NONE, LinearGradient::TO_RIGHT, 0.0),
        tint(ui::GLOW),
    ));
    commands.spawn((
        part(ui::px(3.0)),
        ImageNode::solid_color(Color::NONE),
        tint(ui::ACCENT),
    ));
    face
}

fn button(
    commands: &mut Commands,
    root: Entity,
    act: Act,
    nth: usize,
    words: &I18n,
    ease: Ease,
    fresh: bool,
) {
    let wait = ease.waiting();
    let face = face(commands, root, (act, nth), (380.0, 44.0), ease);
    let mut label = commands.spawn((
        ui::heading("", 25.0, Color::NONE),
        ui::Said::key(act.key()),
        ui::Tint {
            by: face,
            rest: ui::INK,
            lit: ui::ACCENT,
        },
        Pickable::IGNORE,
        ChildOf(face),
    ));
    if fresh {
        let upper = words.get(act.key()).to_uppercase();
        label.insert(ui::Reveal::new(upper, ui::How::Decrypted, 0.4).after(wait));
    }
}

/// A thing to set, and what it is set to, turned by a click.
fn setting(commands: &mut Commands, root: Entity, choice: Choice, nth: usize) {
    let ease = Ease::after(nth as f32 * STAGGER * 0.4);
    let face = face(commands, root, (Act::Set(choice), nth), (530.0, 34.0), ease);
    let offered = choice.offered();
    let tint = |rest: Color, lit: Color| {
        let greyed = ui::FAINT.with_alpha(0.5);
        let (rest, lit) = match offered {
            true => (rest, lit),
            false => (greyed, greyed),
        };
        ui::Tint {
            by: face,
            rest,
            lit,
        }
    };
    commands.spawn((
        ui::heading("", 19.0, Color::NONE),
        ui::Said::key(choice.key()),
        tint(ui::INK, ui::ACCENT),
        Pickable::IGNORE,
        ChildOf(face),
    ));
    let end = commands
        .spawn((
            Node {
                width: ui::px(230.0),
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(face),
        ))
        .id();
    let mark = |commands: &mut Commands, cap: &str| {
        commands
            .spawn((
                ui::heading(cap, 19.0, Color::NONE),
                tint(ui::FAINT.with_alpha(0.5), ui::ACCENT),
                ChildOf(end),
            ))
            .id()
    };
    let back = mark(commands, "<");
    commands.entity(back).insert((
        Act::Set(choice),
        Backward,
        Node {
            margin: UiRect::left(ui::px(-16.0)),
            padding: UiRect::horizontal(ui::px(16.0)),
            ..default()
        },
    ));
    commands.spawn((
        ui::heading("", 19.0, Color::NONE),
        Value(choice),
        tint(ui::LIVE, ui::INK),
        Pickable::IGNORE,
        ChildOf(end),
    ));
    let on = mark(commands, ">");
    commands.entity(on).insert(Pickable::IGNORE);
}

/// Each button's setting said as it is.
fn values(
    set: Res<Settings>,
    spoken: Res<Language>,
    words: Res<I18n>,
    mut values: Query<(Ref<Value>, &mut Text)>,
) {
    let changed = set.is_changed() || spoken.is_changed() || words.is_changed();
    for (value, mut text) in &mut values {
        if !changed && !value.is_added() {
            continue;
        }
        let now = value.0.value(&set, &spoken.0, &words).to_uppercase();
        if text.0 != now {
            text.0 = now;
        }
    }
}

/// The button under the pointer is the one picked out, and only that one is
/// lit, or the one the keys came to.
fn pick(
    hovered: Query<(&Hovered, &Nth), Changed<Hovered>>,
    mut picked: ResMut<Picked>,
    mut buttons: Query<(Ref<Nth>, &mut Ease, Has<Held>)>,
) {
    for (hovered, nth) in &hovered {
        match hovered.get() {
            true => picked.0 = Some(nth.0),
            false if picked.0 == Some(nth.0) => picked.0 = None,
            false => {}
        }
    }
    let fresh = buttons.iter().any(|(nth, ..)| nth.is_added());
    if !picked.is_changed() && !fresh {
        return;
    }
    for (nth, mut ease, held) in &mut buttons {
        let lit = picked.0 == Some(nth.0) && !held;
        if ease.lights() != lit {
            ease.light(lit);
        }
    }
}

/// A screen of the game's own, up.
type Unstowed = (With<Node>, Without<Overlay>, Without<Stowed>);

/// The game's own screens put away while the museum is up: each node at
/// the top of its screen, under nothing or under what is not laid out.
fn stow(
    mut commands: Commands,
    roots: Query<(Entity, Option<&ChildOf>), Unstowed>,
    laid_out: Query<(), With<Node>>,
) {
    for (root, under) in &roots {
        if under.is_some_and(|under| laid_out.contains(under.parent())) {
            continue;
        }
        commands.entity(root).insert((Stowed, Visibility::Hidden));
    }
}

fn unstow(mut commands: Commands, stowed: Query<Entity, With<Stowed>>) {
    for root in &stowed {
        commands
            .entity(root)
            .remove::<Stowed>()
            .insert(Visibility::Inherited);
    }
}

/// What pressing a button changes.
#[derive(SystemParam)]
struct Pressed<'w> {
    screen: Res<'w, State<Screen>>,
    next: ResMut<'w, NextState<Screen>>,
    came: ResMut<'w, Came>,
    settings: ResMut<'w, SettingsOpen>,
    set: ResMut<'w, Settings>,
    spoken: ResMut<'w, Language>,
    kept: Res<'w, Kept>,
    exit: MessageWriter<'w, AppExit>,
}

impl Pressed<'_> {
    /// A button pressed, a setting turned `by`.
    fn press(&mut self, act: Act, by: isize) {
        match act {
            Act::Play | Act::Resume => self.next.set(Screen::Playing),
            Act::Museum => {
                self.came.0 = *self.screen.get();
                self.settings.0 = false;
                self.next.set(Screen::Museum);
            }
            Act::Settings => self.settings.0 = true,
            Act::Back => self.settings.0 = false,
            Act::Title => self.next.set(Screen::Title),
            Act::Quit => {
                self.exit.write(AppExit::Success);
            }
            Act::Set(choice) => {
                choice.turn(&mut self.set, &self.spoken.0, by);
                if choice == Choice::Language
                    && let Some(code) = &self.set.language
                {
                    self.spoken.0.clone_from(code);
                }
                self.kept.keep(&self.set);
            }
        }
    }
}

fn clicked(
    mut click: On<PointerClick>,
    acts: Query<(&Act, Has<Held>, Has<Backward>)>,
    mut pressed: Pressed,
) {
    let Ok((act, held, backward)) = acts.get(click.event_target()) else {
        return;
    };
    let (act, button) = (*act, click.button);
    click.propagate(false);
    match (act, button) {
        _ if held => {}
        (Act::Set(_), PointerButton::Primary) if backward => pressed.press(act, -1),
        (Act::Set(_), PointerButton::Secondary) => pressed.press(act, -1),
        (_, PointerButton::Primary) => pressed.press(act, 1),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_go_round_the_buttons_from_either_end() {
        assert_eq!(stepped(None, 4, 1), Some(0));
        assert_eq!(stepped(None, 4, -1), Some(3));
        assert_eq!(stepped(Some(3), 4, 1), Some(0));
        assert_eq!(stepped(Some(0), 4, -1), Some(3));
        assert_eq!(stepped(None, 0, 1), None);
    }
}
