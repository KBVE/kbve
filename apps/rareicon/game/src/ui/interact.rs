//! The menu of what can be done to somebody or something reached for, beside
//! it: a number key or a click takes a row, the arrows and the work key or
//! Enter take the marked one, and Escape or a click elsewhere puts it away.
//! What it lists is `rareicon_world::interact`'s rule, filled in by
//! `net::interact`, which also carries out what is [`Chosen`].

use crate::ui::pointed::{Pointed, Pressable};
use bevy::input::InputSystems;
use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::interact::{Interaction as Act, Target};

use super::theme;
use super::widget::label;
use crate::GameSet;
use crate::actor::camera::MainCamera;
use crate::input::{Action, Bindings};

/// Number keys take a row, so a menu lists no more than they reach.
pub(super) const ROWS: [KeyCode; 9] = [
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

/// Clear of the body to its right, so the name plate over its head stays read.
const BESIDE: f32 = 14.0;

/// How far up the target the menu's top sits, of its height.
const UP_THE_TARGET: f32 = 0.9;

const ROW_WIDTH: f32 = 96.0;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Menu>()
            .add_message::<Chosen>()
            .add_systems(PreUpdate, keys.after(InputSystems))
            .add_systems(Update, click.in_set(GameSet::Input))
            .add_systems(Update, (raise, place).chain().in_set(GameSet::Present));
    }
}

/// What a menu is open on, and what it offers there.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub target: Target,
    /// The body it follows, for a target that walks.
    pub body: Option<Entity>,
    /// Where it meets the ground, and how tall it stands, in world pixels.
    pub foot: Vec2,
    pub top: f32,
    /// Never empty: a target offering nothing has no menu.
    pub acts: Vec<Act>,
}

#[derive(Resource, Default, Debug)]
pub struct Menu {
    open: Option<Offered>,
    marked: usize,
}

impl Menu {
    pub fn offered(&self) -> Option<&Offered> {
        self.open.as_ref()
    }

    /// Open on `offered`, or shut if it offers nothing. The mark stays on its
    /// row while the same target's rows change under it.
    pub fn offer(&mut self, offered: Offered) {
        if offered.acts.is_empty() {
            self.shut();
            return;
        }
        let same = self.open.as_ref().is_some_and(|open| {
            open.target == offered.target || (open.body.is_some() && open.body == offered.body)
        });
        if !same {
            self.marked = 0;
        }
        self.marked = self.marked.min(offered.acts.len() - 1);
        self.open = Some(offered);
    }

    pub fn shut(&mut self) {
        self.open = None;
        self.marked = 0;
    }

    fn take(&mut self, row: usize, chosen: &mut MessageWriter<Chosen>) {
        let Some(open) = self.open.take() else {
            return;
        };
        if let Some(act) = open.acts.get(row) {
            chosen.write(Chosen {
                act: *act,
                target: open.target,
            });
        }
        self.marked = 0;
    }
}

/// A row taken from the menu, for `net::interact` to carry out.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Chosen {
    pub act: Act,
    pub target: Target,
}

/// Ahead of every reader of keys this frame, and what it answers is cleared:
/// a number key is the menu's and not the hotbar's, the work key takes a row
/// rather than reaching again, and Escape shuts this before any window.
pub(super) fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut menu: ResMut<Menu>,
    mut chosen: MessageWriter<Chosen>,
) {
    let Some(rows) = menu.open.as_ref().map(|open| open.acts.len()) else {
        return;
    };
    let confirm = bound.key(Action::Work);
    let answered = |keys: &mut ButtonInput<KeyCode>, key: KeyCode| {
        let pressed = keys.just_pressed(key);
        if pressed {
            keys.clear_just_pressed(key);
        }
        pressed
    };
    if answered(&mut keys, KeyCode::Escape) {
        menu.shut();
        return;
    }
    if answered(&mut keys, KeyCode::ArrowUp) {
        menu.marked = (menu.marked + rows - 1) % rows;
    }
    if answered(&mut keys, KeyCode::ArrowDown) {
        menu.marked = (menu.marked + 1) % rows;
    }
    for (row, key) in ROWS.into_iter().enumerate() {
        if answered(&mut keys, key) && row < rows {
            menu.take(row, &mut chosen);
            return;
        }
    }
    let taken = answered(&mut keys, KeyCode::Enter)
        | answered(&mut keys, KeyCode::NumpadEnter)
        | confirm.is_some_and(|key| answered(&mut keys, key));
    if taken {
        let marked = menu.marked;
        menu.take(marked, &mut chosen);
    }
}

#[derive(Component)]
struct Board;

/// The row a pointer marks and a click takes.
#[derive(Component, Clone, Copy)]
struct Row(usize);

/// A pointer over a row marks it and a click takes it; a click anywhere
/// off the menu puts it away, and reaches for what it was on as ever.
fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    over_ui: Res<super::PointerOverUi>,
    rows: Query<(&Pointed, &Row), Changed<Pointed>>,
    mut menu: ResMut<Menu>,
    mut chosen: MessageWriter<Chosen>,
) {
    if menu.open.is_none() {
        return;
    }
    for (pointer, row) in &rows {
        match pointer {
            Pointed::Pressed => {
                menu.take(row.0, &mut chosen);
                return;
            }
            Pointed::Hovered => menu.marked = row.0,
            Pointed::None => {}
        }
    }
    if mouse.just_pressed(MouseButton::Left) && !over_ui.0 {
        menu.shut();
    }
}

/// Built again only when what it lists or marks changes: a target walking
/// moves it every frame, and a rebuilt row forgets the pointer over it.
fn raise(
    mut commands: Commands,
    menu: Res<Menu>,
    boards: Query<Entity, With<Board>>,
    mut built: Local<Option<(Vec<Act>, usize)>>,
    i18n: Res<I18n>,
) {
    let same = match (built.as_ref(), menu.open.as_ref()) {
        (None, None) => true,
        (Some((acts, marked)), Some(open)) => *acts == open.acts && *marked == menu.marked,
        _ => false,
    };
    if same && !i18n.is_changed() {
        return;
    }
    let lists = menu
        .open
        .as_ref()
        .map(|open| (open.acts.clone(), menu.marked));
    built.clone_from(&lists);
    for board in &boards {
        commands.entity(board).despawn();
    }
    let Some((acts, marked)) = lists else {
        return;
    };
    let board = commands.spawn(board()).id();
    for (at, act) in acts.into_iter().enumerate() {
        let row = commands
            .spawn(row(at, i18n.get(word(act)).to_owned(), at == marked))
            .id();
        commands.entity(board).add_child(row);
    }
}

fn board() -> impl Bundle {
    (
        Board,
        super::widget::framed(Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(theme::GAP)),
            row_gap: Val::Px(theme::EDGE),
            ..default()
        }),
        GlobalZIndex(theme::PANEL_LAYER),
        Visibility::Hidden,
    )
}

/// Its word's catalog key.
fn word(act: Act) -> &'static str {
    use crate::i18n::keys::interact;
    match act {
        Act::Talk => interact::TALK,
        Act::Trade => interact::TRADE,
        Act::Pickpocket => interact::PICKPOCKET,
        Act::Lockpick => interact::LOCKPICK,
    }
}

fn row(at: usize, verb: String, marked: bool) -> impl Bundle {
    let (fill, ink) = match marked {
        true => (theme::CELL_HOVER, theme::ACCENT),
        false => (Color::NONE, theme::INK),
    };
    (
        Row(at),
        Pressable,
        Node {
            width: Val::Px(ROW_WIDTH),
            align_items: AlignItems::Center,
            column_gap: Val::Px(theme::GAP * 1.5),
            padding: UiRect::axes(Val::Px(theme::GAP), Val::Px(theme::EDGE * 2.0)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            ..default()
        },
        BackgroundColor(fill),
        children![
            label((at + 1).to_string(), theme::SMALL_TEXT, theme::FAINT),
            label(verb, theme::TEXT, ink),
        ],
    )
}

/// Beside the target as it moves, in whole pixels so the text stays crisp;
/// hidden the frame it is behind the camera.
fn place(
    menu: Res<Menu>,
    scale: Res<UiScale>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut boards: Query<(&mut Node, &mut Visibility), With<Board>>,
) {
    let Ok((mut node, mut seen)) = boards.single_mut() else {
        return;
    };
    let on_screen = menu.open.as_ref().and_then(|open| {
        let (camera, camera_at) = camera.single().ok()?;
        crate::actor::camera::to_window(camera, camera_at, open.foot, open.top * UP_THE_TARGET)
    });
    let Some(on_screen) = on_screen else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    let at = (on_screen / scale.0 + Vec2::new(BESIDE, 0.0)).round();
    let (left, top) = (Val::Px(at.x), Val::Px(at.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
    seen.set_if_neq(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::sheet::NpcId;

    fn villager() -> Offered {
        Offered {
            target: Target::Body {
                npc: NpcId::of("villager"),
                at: Vec2::ZERO,
                wary: false,
            },
            body: None,
            foot: Vec2::ZERO,
            top: 24.0,
            acts: vec![Act::Talk, Act::Pickpocket],
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bindings>()
            .init_resource::<Menu>()
            .add_message::<Chosen>()
            .add_systems(Update, keys);
        app.world_mut().resource_mut::<Menu>().offer(villager());
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
        keys.press(key);
        app.update();
    }

    fn chosen(app: &mut App) -> Vec<Act> {
        app.world_mut()
            .resource_mut::<Messages<Chosen>>()
            .drain()
            .map(|chosen| chosen.act)
            .collect()
    }

    #[test]
    fn a_number_takes_its_row_and_the_key_is_not_seen_again() {
        let mut app = app();
        press(&mut app, KeyCode::Digit2);
        assert_eq!(chosen(&mut app), [Act::Pickpocket]);
        assert!(app.world().resource::<Menu>().offered().is_none());
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            !keys.just_pressed(KeyCode::Digit2),
            "the hotbar would cast from slot two as well"
        );
    }

    #[test]
    fn the_arrows_mark_and_the_work_key_takes() {
        let mut app = app();
        press(&mut app, KeyCode::ArrowDown);
        assert!(chosen(&mut app).is_empty());
        press(&mut app, KeyCode::KeyF);
        assert_eq!(chosen(&mut app), [Act::Pickpocket]);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::KeyF), "it would reach again");
    }

    #[test]
    fn the_work_key_on_a_fresh_menu_talks() {
        let mut app = app();
        press(&mut app, KeyCode::KeyF);
        assert_eq!(chosen(&mut app), [Act::Talk]);
    }

    #[test]
    fn escape_puts_it_away_with_nothing_chosen() {
        let mut app = app();
        press(&mut app, KeyCode::Escape);
        assert!(chosen(&mut app).is_empty());
        assert!(app.world().resource::<Menu>().offered().is_none());
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            !keys.just_pressed(KeyCode::Escape),
            "every window would shut too"
        );
    }

    #[test]
    fn a_number_past_the_last_row_does_nothing() {
        let mut app = app();
        press(&mut app, KeyCode::Digit5);
        assert!(chosen(&mut app).is_empty());
        assert!(app.world().resource::<Menu>().offered().is_some());
    }

    #[test]
    fn with_nothing_open_every_key_passes() {
        let mut app = app();
        app.world_mut().resource_mut::<Menu>().shut();
        press(&mut app, KeyCode::Digit1);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.just_pressed(KeyCode::Digit1));
    }

    #[test]
    fn a_menu_reads_as_it_did_before_the_catalog() {
        let en = crate::i18n::english();
        let acts = [Act::Talk, Act::Trade, Act::Pickpocket, Act::Lockpick];
        assert_eq!(
            acts.map(|act| en.get(word(act))),
            ["Talk", "Trade", "Pickpocket", "Lockpick"]
        );
    }

    #[test]
    fn offering_nothing_shuts_it() {
        let mut menu = Menu::default();
        menu.offer(villager());
        menu.offer(Offered {
            acts: Vec::new(),
            ..villager()
        });
        assert!(menu.offered().is_none());
    }

    #[test]
    fn the_mark_stays_on_its_row_while_the_rows_change() {
        let mut menu = Menu::default();
        menu.offer(villager());
        menu.marked = 1;
        menu.offer(Offered {
            acts: vec![Act::Talk],
            ..villager()
        });
        assert_eq!(menu.marked, 0, "the mark is past the last row");
        menu.offer(villager());
        menu.marked = 1;
        menu.offer(villager());
        assert_eq!(menu.marked, 1);
    }
}
