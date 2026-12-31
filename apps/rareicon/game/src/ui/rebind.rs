//! The keys, one line an action, over the options: a line taken waits for the
//! next key pressed, which is the action's alone from then on.

use bevy::input::ButtonState;
use bevy::input::InputSystems;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use kbve_i18n::I18n;

use super::options::{SheetPanel, Showing, raise as raise_options, text, title};
use super::pointed::{Pointed, Pressable};
use super::theme;
use crate::i18n::keys::rebind;
use crate::input::{ACTIONS, Action, Bindings, Refused, label_of};

/// Lines down each of the two columns.
const COLUMN: usize = ACTIONS.len().div_ceil(2);
const RESET: usize = ACTIONS.len();
const BACK: usize = RESET + 1;
const LINES: usize = BACK + 1;

/// The page, up over the options.
#[derive(Resource, Debug, Default)]
pub struct Page {
    pub up: bool,
    focus: usize,
    waiting: Option<Action>,
    refused: Option<(KeyCode, Refused)>,
}

impl Page {
    pub fn open() -> Self {
        Page {
            up: true,
            ..default()
        }
    }

    fn take(&mut self, line: usize, bound: &mut ResMut<Bindings>) {
        self.focus = line;
        self.refused = None;
        self.waiting = ACTIONS.get(line).copied();
        match line {
            RESET => bound.reset(),
            BACK => self.up = false,
            _ => {}
        }
    }

    fn pressed(&mut self, key: KeyCode, bound: &mut ResMut<Bindings>) {
        if let Some(action) = self.waiting {
            if key == KeyCode::Escape {
                self.waiting = None;
                self.refused = None;
                return;
            }
            self.refused = bound.refuses(action, key).map(|why| (key, why));
            if self.refused.is_none() {
                bound.rebind(action, vec![key]);
                self.waiting = None;
            }
            return;
        }
        match key {
            KeyCode::Escape => self.up = false,
            KeyCode::ArrowUp | KeyCode::KeyW => self.focus = (self.focus + LINES - 1) % LINES,
            KeyCode::ArrowDown | KeyCode::KeyS => self.focus = (self.focus + 1) % LINES,
            KeyCode::ArrowLeft | KeyCode::KeyA if (COLUMN..RESET).contains(&self.focus) => {
                self.focus -= COLUMN;
            }
            KeyCode::ArrowRight | KeyCode::KeyD if self.focus + COLUMN < RESET => {
                self.focus += COLUMN;
            }
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => self.take(self.focus, bound),
            _ => {}
        }
    }
}

#[derive(Component)]
struct PagePanel;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct Line(usize);

#[derive(Component)]
struct Bound(Action);

#[derive(Component)]
struct Said;

pub struct RebindPlugin;

impl Plugin for RebindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Page>()
            .add_message::<KeyboardInput>()
            .add_systems(Startup, raise.after(raise_options))
            .add_systems(
                PreUpdate,
                hear.after(InputSystems).before(super::options::escape),
            )
            .add_systems(Update, (press, show, paint).chain());
    }
}

fn named(action: Action, i18n: &I18n) -> String {
    let key = match action {
        Action::Up => rebind::UP,
        Action::Down => rebind::DOWN,
        Action::Left => rebind::LEFT,
        Action::Right => rebind::RIGHT,
        Action::Run => rebind::RUN,
        Action::Sit => rebind::SIT,
        Action::Work => rebind::WORK,
        Action::Slash => rebind::SLASH,
        Action::Rage => rebind::RAGE,
        Action::Ready => rebind::READY,
        Action::Stance => rebind::STANCE,
        Action::Sneak => rebind::SNEAK,
        Action::Open => rebind::OPEN,
        Action::Slot(slot) => {
            return i18n.fmt(rebind::SLOT, &[("slot", &(u16::from(slot) + 1))]);
        }
    };
    i18n.get(key).to_string()
}

/// Every key is the page's own while it is up. Read off the messages, which
/// alone tell a key held from one pressed: `hush` lets held keys go, so each
/// repeat reads as a fresh press, and a held Enter would bind itself.
fn hear(
    mut heard: MessageReader<KeyboardInput>,
    mut page: ResMut<Page>,
    mut bound: ResMut<Bindings>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    if !page.up {
        heard.clear();
        return;
    }
    for input in heard.read() {
        if page.up && input.state == ButtonState::Pressed && !input.repeat {
            page.pressed(input.key_code, &mut bound);
        }
    }
    keys.reset_all();
}

fn press(
    lines: Query<(&Pointed, &Line), Changed<Pointed>>,
    showing: Res<Showing>,
    mut page: ResMut<Page>,
    mut bound: ResMut<Bindings>,
) {
    if !page.up {
        return;
    }
    if !showing.0 {
        *page = Page::default();
        return;
    }
    for (pointed, line) in &lines {
        match pointed {
            Pointed::Pressed => page.take(line.0, &mut bound),
            Pointed::Hovered if page.waiting.is_none() => page.focus = line.0,
            _ => {}
        }
    }
}

/// One of the two sheets at a time.
fn show(
    page: Res<Page>,
    mut pages: Query<&mut Node, With<PagePanel>>,
    mut sheets: Query<&mut Node, (With<SheetPanel>, Without<PagePanel>)>,
) {
    if !page.is_changed() {
        return;
    }
    let set = |node: &mut Mut<Node>, up: bool| {
        let want = match up {
            true => Display::Flex,
            false => Display::None,
        };
        if node.display != want {
            node.display = want;
        }
    };
    for mut node in &mut pages {
        set(&mut node, page.up);
    }
    for mut node in &mut sheets {
        set(&mut node, !page.up);
    }
}

fn paint(
    page: Res<Page>,
    bound: Res<Bindings>,
    i18n: Res<I18n>,
    mut lines: Query<(&Line, &mut BackgroundColor, &mut BorderColor)>,
    mut keys: Query<(&Bound, &mut Text), Without<Said>>,
    mut said: Query<&mut Text, With<Said>>,
) {
    if !page.up || !(page.is_changed() || bound.is_changed() || i18n.is_changed()) {
        return;
    }
    for (line, mut fill, mut edge) in &mut lines {
        let (want_fill, want_edge) = match line.0 == page.focus {
            true => (theme::PLATE_FOCUS, theme::BRASS),
            false => (Color::NONE, Color::NONE),
        };
        fill.set_if_neq(BackgroundColor(want_fill));
        edge.set_if_neq(BorderColor::all(want_edge));
    }
    for (key, mut text) in &mut keys {
        let want = match page.waiting == Some(key.0) {
            true => i18n.get(rebind::WAITING),
            false => bound.label(key.0),
        };
        if text.0 != want {
            text.0 = want.to_string();
        }
    }
    let want = match page.refused {
        None => i18n.get(rebind::STEER).to_string(),
        Some((key, Refused::Taken(by))) => i18n.fmt(
            rebind::TAKEN,
            &[("key", &label_of(key)), ("action", &named(by, &i18n))],
        ),
        Some((key, Refused::Fixed)) => i18n.fmt(rebind::FIXED, &[("key", &label_of(key))]),
        Some((_, Refused::Unkept)) => i18n.get(rebind::UNKEPT).to_string(),
    };
    for mut text in &mut said {
        if text.0 != want {
            text.0.clone_from(&want);
        }
    }
}

fn line(at: usize, justify: JustifyContent) -> impl Bundle {
    (
        Line(at),
        Pressable,
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: justify,
            column_gap: Val::Px(10.0),
            min_height: Val::Px(26.0),
            padding: UiRect::axes(Val::Px(10.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
    )
}

fn raise(mut commands: Commands, i18n: Res<I18n>, sheets: Query<&ChildOf, With<SheetPanel>>) {
    let Ok(over) = sheets.single() else {
        return;
    };
    let columns = commands
        .spawn(Node {
            column_gap: Val::Px(12.0),
            ..default()
        })
        .id();
    for (column, actions) in ACTIONS.chunks(COLUMN).enumerate() {
        let side = commands
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                width: Val::Px(250.0),
                ..default()
            })
            .id();
        for (row, action) in actions.iter().enumerate() {
            let piece = commands
                .spawn((
                    line(column * COLUMN + row, JustifyContent::SpaceBetween),
                    children![
                        text(named(*action, &i18n), 14.0, theme::PARCHMENT),
                        (Bound(*action), text("", 14.0, theme::BRASS)),
                    ],
                ))
                .id();
            commands.entity(side).add_child(piece);
        }
        commands.entity(columns).add_child(side);
    }
    let said = commands
        .spawn((
            Said,
            text("", 12.0, theme::STEEL),
            Node {
                margin: UiRect::all(Val::Px(8.0)),
                ..default()
            },
        ))
        .id();
    let reset = commands
        .spawn((
            line(RESET, JustifyContent::Center),
            children![text(i18n.get(rebind::RESET), 15.0, theme::PARCHMENT)],
        ))
        .id();
    let back = commands
        .spawn((
            line(BACK, JustifyContent::Center),
            children![text(
                i18n.get(crate::i18n::keys::options::BACK),
                15.0,
                theme::PARCHMENT
            )],
        ))
        .id();
    let heading = commands
        .spawn(title(i18n.get(rebind::TITLE), 26.0, theme::BRASS))
        .id();
    commands
        .spawn((
            PagePanel,
            Node {
                flex_direction: FlexDirection::Column,
                display: Display::None,
                padding: UiRect::all(Val::Px(16.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme::INK_DEEP),
            BorderColor::all(theme::BRASS_DIM),
            ChildOf(over.parent()),
        ))
        .add_children(&[heading, columns, said, reset, back]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> App {
        let mut app = crate::ui::options::tests::game(crate::front::Way::Alone);
        app.world_mut().resource_mut::<Showing>().0 = true;
        *app.world_mut().resource_mut::<Page>() = Page::open();
        app.update();
        app
    }

    fn strike(app: &mut App, key: KeyCode, repeat: bool) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: ButtonState::Pressed,
            text: None,
            repeat,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    fn key(app: &mut App, key: KeyCode) {
        strike(app, key, false);
    }

    fn label(app: &App, action: Action) -> &'static str {
        app.world().resource::<Bindings>().label(action)
    }

    fn at(app: &App) -> &Page {
        app.world().resource::<Page>()
    }

    fn said(app: &mut App) -> String {
        let mut said = app.world_mut().query_filtered::<&Text, With<Said>>();
        said.single(app.world()).unwrap().0.clone()
    }

    fn click(app: &mut App, line: usize) {
        let world = app.world_mut();
        let piece = world
            .query::<(Entity, &Line)>()
            .iter(world)
            .find(|(_, listed)| listed.0 == line)
            .map(|(piece, _)| piece)
            .expect("the line is on the page");
        world.entity_mut(piece).insert(Pointed::Pressed);
        app.update();
        app.world_mut().entity_mut(piece).insert(Pointed::None);
        app.update();
    }

    fn line_of(action: Action) -> usize {
        ACTIONS.iter().position(|listed| *listed == action).unwrap()
    }

    #[test]
    fn a_taken_line_is_bound_to_the_next_key_and_kept() {
        let mut app = page();
        click(&mut app, line_of(Action::Work));
        assert_eq!(at(&app).waiting, Some(Action::Work));
        key(&mut app, KeyCode::KeyH);
        assert_eq!(label(&app, Action::Work), "H");
        assert_eq!(at(&app).waiting, None);
        assert_eq!(crate::settings::asked("bind.work").as_deref(), Some("KeyH"));
        let mut keys = app.world_mut().query::<(&Bound, &Text)>();
        assert!(
            keys.iter(app.world())
                .any(|(key, text)| key.0 == Action::Work && text.0 == "H"),
            "the page still draws the old key"
        );
    }

    #[test]
    fn a_clash_is_refused_and_another_key_is_waited_for() {
        let mut app = page();
        click(&mut app, line_of(Action::Work));
        key(&mut app, KeyCode::KeyQ);
        assert_eq!(label(&app, Action::Work), "F");
        assert_eq!(label(&app, Action::Slash), "Q");
        assert_eq!(said(&mut app), "Q is already: Swing");
        assert_eq!(crate::settings::asked("bind.work"), None);
        key(&mut app, KeyCode::KeyH);
        assert_eq!(label(&app, Action::Work), "H");
    }

    #[test]
    fn escape_lets_the_line_go_then_the_page_then_the_options() {
        let mut app = page();
        click(&mut app, 0);
        key(&mut app, KeyCode::Escape);
        assert!(at(&app).up && at(&app).waiting.is_none());
        key(&mut app, KeyCode::Escape);
        assert!(!at(&app).up);
        assert!(app.world().resource::<Showing>().0, "the options went too");
        key(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<Showing>().0);
        assert_eq!(label(&app, Action::Up), "W");
    }

    #[test]
    fn a_key_still_held_is_not_the_next_key() {
        let mut app = page();
        key(&mut app, KeyCode::Enter);
        assert_eq!(at(&app).waiting, Some(Action::Up));
        strike(&mut app, KeyCode::Enter, true);
        assert_eq!(at(&app).waiting, Some(Action::Up));
        assert_eq!(label(&app, Action::Up), "W");
    }

    #[test]
    fn the_keyboard_walks_every_line_and_back_leaves_for_the_options() {
        let mut app = page();
        for line in 0..LINES {
            assert_eq!(at(&app).focus, line);
            key(&mut app, KeyCode::ArrowDown);
        }
        assert_eq!(at(&app).focus, 0);
        key(&mut app, KeyCode::KeyD);
        assert_eq!(at(&app).focus, COLUMN);
        key(&mut app, KeyCode::ArrowLeft);
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(at(&app).focus, BACK);
        key(&mut app, KeyCode::Enter);
        app.update();
        assert!(!at(&app).up, "Enter on Back opened the page again");
        assert!(app.world().resource::<Showing>().0);
    }

    #[test]
    fn reset_puts_every_key_back() {
        let mut app = page();
        click(&mut app, line_of(Action::Slot(2)));
        key(&mut app, KeyCode::KeyH);
        assert_eq!(label(&app, Action::Slot(2)), "H");
        click(&mut app, RESET);
        assert_eq!(label(&app, Action::Slot(2)), "3");
        assert!(at(&app).up);
    }

    #[test]
    fn the_page_goes_with_the_options() {
        let mut app = page();
        app.world_mut().resource_mut::<Showing>().0 = false;
        app.update();
        assert!(!at(&app).up);
    }

    #[test]
    fn every_action_is_named() {
        let i18n = crate::i18n::english();
        let names: Vec<String> = ACTIONS.iter().map(|key| named(*key, &i18n)).collect();
        for (at, name) in names.iter().enumerate() {
            assert!(!name.contains("rebind."), "{name}");
            assert!(!names[..at].contains(name), "{name} twice");
        }
    }
}
