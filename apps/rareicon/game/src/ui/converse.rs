//! What somebody is saying to the player, and what the player can say back:
//! a panel along the bottom of the screen, only this player's. `net::converse`
//! fills it from what the server tells this client alone, and carries out what
//! is [`Answered`].
//!
//! The server names a node and the slots open there; the words are looked up
//! here, in the same baked registry compiled the same way. A number key or a
//! click takes a row, the arrows and Enter take the marked one, and Escape
//! walks away. Under a thumb the panel spans the screen and its rows grow.

use std::sync::LazyLock;

use crate::ui::pointed::{Pointed, Pressable};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy_kbve_dialogue::{Book, Kind, NodeId};
use kbve_i18n::I18n;
use kbve_registry::translations::{choice_label, node_text};

use super::interact::ROWS;
use super::theme;
use super::widget::label;
use crate::GameSet;
use crate::input::{Action, Bindings, Touched};

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    Book::from_bytes(kbve_registry::DIALOGUEDB).expect("the baked conversations compile")
});

const WIDTH: f32 = 340.0;

/// Under a thumb: as wide as the screen allows, up to this.
const THUMB_WIDTH: f32 = 560.0;

const FROM_BOTTOM: f32 = 12.0;

/// What `{{player}}` reads as until the server has said whose name it is.
const PLAYER: &str = "traveller";

/// What the player says back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Take(u8),
    GoOn,
    Leave,
}

/// An answer taken, for `net::converse` to send.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answered(pub Answer);

#[derive(Resource, Default, Debug)]
pub struct Conversation {
    at: Option<NodeId>,
    offers: Vec<(u8, bool)>,
    who: String,
    marked: usize,
    /// Moves with every node arrived at, so a line said at random is rolled
    /// once per saying, not once per frame.
    said: u32,
    /// Our own name, as the server settled it, for `{{player}}`.
    player: Option<String>,
    /// What the speaker's other `{{blank}}`s read as, as they said it.
    words: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    answer: Answer,
    label: Said,
    open: bool,
}

/// A choice's words come from its row; the way on is the game's own.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    Row(String),
    Catalog(&'static str),
}

impl Said {
    fn read(&self, i18n: &I18n) -> String {
        match self {
            Said::Row(words) => words.clone(),
            Said::Catalog(key) => i18n.get(key).to_string(),
        }
    }
}

impl Conversation {
    /// Our own name, which a line's `{{player}}` reads as.
    pub fn name_player(&mut self, name: &str) {
        if self.player.as_deref() != Some(name) {
            self.player = Some(name.to_string());
        }
    }

    /// What this conversation's `{{blank}}`s read as, from its first word.
    pub fn fill(&mut self, words: Vec<(String, String)>) {
        self.words = words;
    }

    pub fn is_open(&self) -> bool {
        self.at.is_some()
    }

    /// Where the server says it stands; no node is over.
    pub fn hear(&mut self, node: Option<u32>, offers: Vec<(u8, bool)>, who: Option<String>) {
        let at = node.map(NodeId);
        if self.at != at {
            self.marked = 0;
            self.said = self.said.wrapping_add(1);
        }
        if let Some(who) = who {
            self.who = who;
        }
        self.at = at;
        self.offers = offers;
        self.marked = self.marked.min(self.rows().len().saturating_sub(1));
    }

    fn close(&mut self) {
        self.at = None;
        self.offers.clear();
        self.marked = 0;
    }

    fn line(&self, locale: &str) -> String {
        let Some(node) = self.at.and_then(|at| BOOK.node(at)) else {
            return String::new();
        };
        let pick = match node.kind {
            Kind::RandomLine => (self.said as usize) % node.texts.len().max(1),
            _ => 0,
        };
        let Some(english) = node.texts.get(pick) else {
            return String::new();
        };
        let graph = BOOK.graph(node.graph).map_or("", |graph| &graph.r#ref);
        let said =
            rareicon_world::translated::or(locale, &node_text(graph, &node.id, pick), english)
                .replace("{{player}}", self.player.as_deref().unwrap_or(PLAYER));
        self.words.iter().fold(said, |said, (blank, word)| {
            said.replace(&format!("{{{{{blank}}}}}"), word)
        })
    }

    fn rows(&self) -> Vec<Row> {
        self.rows_in("en")
    }

    /// Every row shown. A node offering nothing open still has one, to go on
    /// or to leave, so a conversation never strands the player.
    fn rows_in(&self, locale: &str) -> Vec<Row> {
        let Some(at) = self.at else {
            return Vec::new();
        };
        let mut rows: Vec<Row> = self
            .offers
            .iter()
            .filter_map(|&(slot, open)| {
                let choice = BOOK.choice(BOOK.slot(at, slot)?)?;
                let node = BOOK.node(choice.node)?;
                let graph = BOOK.graph(node.graph).map_or("", |graph| &graph.r#ref);
                let key = choice_label(graph, &node.id, &choice.id);
                Some(Row {
                    answer: Answer::Take(slot),
                    label: Said::Row(
                        rareicon_world::translated::or(locale, &key, &choice.label).to_string(),
                    ),
                    open,
                })
            })
            .collect();
        if !rows.iter().any(|row| row.open) {
            let over = BOOK.node(at).is_some_and(|node| node.kind == Kind::End);
            rows.push(Row {
                answer: Answer::GoOn,
                label: Said::Catalog(if over {
                    crate::i18n::keys::converse::LEAVE
                } else {
                    crate::i18n::keys::converse::GO_ON
                }),
                open: true,
            });
        }
        rows
    }

    fn take(&mut self, row: usize, answered: &mut MessageWriter<Answered>) {
        let Some(row) = self.rows().into_iter().nth(row).filter(|row| row.open) else {
            return;
        };
        answered.write(Answered(row.answer));
    }

    fn leave(&mut self, answered: &mut MessageWriter<Answered>) {
        self.close();
        answered.write(Answered(Answer::Leave));
    }
}

pub struct ConversePanelPlugin;

impl Plugin for ConversePanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Conversation>()
            .add_message::<Answered>()
            .add_systems(
                PreUpdate,
                keys.after(InputSystems).before(super::interact::keys),
            )
            .add_systems(Update, click.in_set(GameSet::Input))
            .add_systems(Update, raise.in_set(GameSet::Present))
            .add_observer(hush)
            .add_systems(
                Update,
                rehearse.run_if(|| crate::dev::asked("converse").is_some()),
            );
    }
}

/// `RAREICON_CONVERSE=marlow` opens that graph here, with no server, at the
/// first node that offers a choice: to see the panel without walking to
/// somebody.
fn rehearse(mut talk: ResMut<Conversation>, mut done: Local<bool>) {
    if std::mem::replace(&mut *done, true) {
        return;
    }
    let asked = crate::dev::asked("converse").unwrap_or_default();
    let Some(graph) = BOOK.graph_id(&asked) else {
        warn!("converse: no graph {asked}");
        return;
    };
    let mut memory = bevy_kbve_dialogue::Memory::default();
    let mut at = BOOK.open(graph, &mut memory, &(), &mut |_| {});
    while let Some(node) = at {
        if BOOK.offered(node, &memory, &()).next().is_some() {
            break;
        }
        at = match BOOK.go_on(node, &mut memory, &(), &mut |_| {}) {
            Ok(bevy_kbve_dialogue::Step::At(next)) => Some(next),
            _ => None,
        };
    }
    let offers = at.map_or_else(Vec::new, |node| {
        BOOK.offered(node, &memory, &())
            .map(|offer| (offer.slot, offer.open))
            .collect()
    });
    let who = BOOK.graph(graph).map(|graph| graph.name.to_string());
    talk.hear(at.map(|node| node.0), offers, who);
}

/// Ahead of the menu's and every other reader of keys, and what it answers is
/// cleared: while somebody is talking, a number is a reply and not a spell.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    mut talk: ResMut<Conversation>,
    mut answered: MessageWriter<Answered>,
) {
    if !talk.is_open() {
        return;
    }
    let rows = talk.rows().len().max(1);
    let confirm = bound.key(Action::Work);
    let answered_by = |keys: &mut ButtonInput<KeyCode>, key: KeyCode| {
        let pressed = keys.just_pressed(key);
        if pressed {
            keys.clear_just_pressed(key);
        }
        pressed
    };
    if answered_by(&mut keys, KeyCode::Escape) {
        talk.leave(&mut answered);
        return;
    }
    if answered_by(&mut keys, KeyCode::ArrowUp) {
        talk.marked = (talk.marked + rows - 1) % rows;
    }
    if answered_by(&mut keys, KeyCode::ArrowDown) {
        talk.marked = (talk.marked + 1) % rows;
    }
    for (row, key) in ROWS.into_iter().enumerate() {
        if answered_by(&mut keys, key) {
            talk.take(row, &mut answered);
            return;
        }
    }
    let taken = answered_by(&mut keys, KeyCode::Enter)
        | answered_by(&mut keys, KeyCode::NumpadEnter)
        | answered_by(&mut keys, KeyCode::Space)
        | confirm.is_some_and(|key| answered_by(&mut keys, key));
    if taken {
        let marked = talk.marked;
        talk.take(marked, &mut answered);
    }
}

#[derive(Component)]
struct Sheet;

#[derive(Component)]
struct Board;

#[derive(Component, Clone, Copy)]
struct Line(usize);

fn hush(
    shut: On<super::shut::Shut>,
    boards: Query<(), With<Board>>,
    mut talk: ResMut<Conversation>,
    mut answered: MessageWriter<Answered>,
) {
    if boards.contains(shut.entity) && talk.is_open() {
        talk.leave(&mut answered);
    }
}

fn click(
    rows: Query<(&Pointed, &Line), Changed<Pointed>>,
    mut talk: ResMut<Conversation>,
    mut answered: MessageWriter<Answered>,
) {
    if !talk.is_open() {
        return;
    }
    for (pointer, line) in &rows {
        match pointer {
            Pointed::Pressed => {
                talk.take(line.0, &mut answered);
                return;
            }
            Pointed::Hovered => talk.marked = line.0,
            Pointed::None => {}
        }
    }
}

type Drawn = (Option<NodeId>, Vec<(u8, bool)>, usize, bool, u32);

/// Built again only when what it says, offers or marks changes, or a thumb
/// first lands: a rebuilt row forgets the pointer over it.
fn raise(
    mut commands: Commands,
    talk: Res<Conversation>,
    touched: Res<Touched>,
    sheets: Query<Entity, With<Sheet>>,
    mut built: Local<Option<Drawn>>,
    i18n: Res<I18n>,
) {
    let now = talk.at.map(|at| {
        (
            Some(at),
            talk.offers.clone(),
            talk.marked,
            touched.0,
            talk.said,
        )
    });
    if *built == now && !i18n.is_changed() {
        return;
    }
    built.clone_from(&now);
    for sheet in &sheets {
        commands.entity(sheet).despawn();
    }
    if now.is_none() {
        return;
    }
    let thumb = touched.0;
    let text = if thumb {
        theme::TEXT * 1.25
    } else {
        theme::TEXT
    };
    let sheet = commands.spawn(sheet()).id();
    let board = commands.spawn(board(thumb)).id();
    commands.entity(sheet).add_child(board);
    let heading = commands.spawn(heading(&talk.who, thumb)).id();
    let said = commands
        .spawn((
            label(talk.line(i18n.locale()), text, theme::INK),
            Node {
                width: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();
    commands.entity(board).add_children(&[heading, said]);
    for (at, row) in talk.rows_in(i18n.locale()).into_iter().enumerate() {
        let drawn = commands
            .spawn(line(at, &row, &i18n, at == talk.marked, thumb, text))
            .id();
        commands.entity(board).add_child(drawn);
    }
}

fn sheet() -> impl Bundle {
    (
        Sheet,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            bottom: Val::Px(FROM_BOTTOM),
            justify_content: JustifyContent::Center,
            ..default()
        },
        GlobalZIndex(theme::PANEL_LAYER),
    )
}

fn board(thumb: bool) -> impl Bundle {
    (
        Board,
        super::widget::framed(Node {
            width: if thumb {
                Val::Percent(100.0)
            } else {
                Val::Px(WIDTH)
            },
            max_width: Val::Px(if thumb { THUMB_WIDTH } else { WIDTH }),
            margin: UiRect::horizontal(Val::Px(theme::PAD)),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(theme::PAD)),
            row_gap: Val::Px(theme::ROW_GAP),
            ..default()
        }),
        super::shut::Shuttable,
        super::Solid,
    )
}

fn heading(who: &str, thumb: bool) -> impl Bundle {
    let close = if thumb {
        theme::THUMB
    } else {
        theme::TITLE_HEIGHT
    };
    (
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(close),
            align_items: AlignItems::Center,
            ..default()
        },
        children![label(who.to_string(), theme::TITLE_TEXT, theme::ACCENT)],
    )
}

fn line(at: usize, row: &Row, i18n: &I18n, marked: bool, thumb: bool, text: f32) -> impl Bundle {
    let (fill, ink) = match (marked && row.open, row.open) {
        (true, _) => (theme::CELL_HOVER, theme::ACCENT),
        (false, true) => (Color::NONE, theme::INK),
        (false, false) => (Color::NONE, theme::FAINT),
    };
    (
        Line(at),
        Pressable,
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(if thumb { theme::THUMB } else { 0.0 }),
            align_items: AlignItems::Center,
            column_gap: Val::Px(theme::GAP * 1.5),
            padding: UiRect::axes(Val::Px(theme::GAP), Val::Px(theme::EDGE * 2.0)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            ..default()
        },
        BackgroundColor(fill),
        children![
            label((at + 1).to_string(), theme::SMALL_TEXT, theme::FAINT),
            label(row.label.read(i18n), text, ink),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn villager() -> Conversation {
        let graph = BOOK.graph_id("villager").unwrap();
        let mut memory = bevy_kbve_dialogue::Memory::default();
        let greet = BOOK.open(graph, &mut memory, &(), &mut |_| {}).unwrap();
        let mut talk = Conversation::default();
        talk.hear(Some(greet.0), Vec::new(), Some("Ada".into()));
        talk
    }

    #[test]
    fn a_line_with_nothing_to_choose_still_offers_a_way_on() {
        let talk = villager();
        assert!(!talk.line("en").is_empty());
        let rows = talk.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].answer, Answer::GoOn);
        assert_eq!(rows[0].label.read(&crate::i18n::english()), "(Go on.)");
    }

    #[test]
    fn a_line_reads_in_the_locale_and_english_beneath() {
        let graph = BOOK.graph_id("cleric").unwrap();
        let mut memory = bevy_kbve_dialogue::Memory::default();
        let greet = BOOK.open(graph, &mut memory, &(), &mut |_| {}).unwrap();
        let mut talk = Conversation::default();
        talk.hear(Some(greet.0), Vec::new(), None);
        assert!(talk.line("es").starts_with("Siéntate"));
        assert!(talk.line("pt").starts_with("Sit"));
    }

    /// A line with a blank in it reads as the speaker filled it, so a
    /// keeper can say when the next ship is due.
    #[test]
    fn a_line_reads_its_blanks_as_the_speaker_filled_them() {
        let blanked = (0..10_000u32).find_map(|node| {
            let mut talk = Conversation::default();
            talk.hear(Some(node), Vec::new(), None);
            talk.line("en").contains("{{due}}").then_some(talk)
        });
        let mut talk = blanked.expect("some line says when something is due");
        talk.fill(vec![("due".into(), "within the hour".into())]);
        let said = talk.line("en");
        assert!(
            said.contains("within the hour") && !said.contains("{{due}}"),
            "{said}"
        );
    }

    /// A line that names the player names them, once the server has said
    /// who they are, and calls them a traveller until then.
    #[test]
    fn a_line_names_the_player() {
        let named = (0..10_000u32).find_map(|node| {
            let mut talk = Conversation::default();
            talk.hear(Some(node), Vec::new(), None);
            talk.line("en").contains(PLAYER).then_some(talk)
        });
        let mut talk = named.expect("some line names the player");
        talk.name_player("guest-f52ba7");
        let said = talk.line("en");
        assert!(
            said.contains("guest-f52ba7") && !said.contains(PLAYER),
            "{said}"
        );
    }

    #[test]
    fn a_closed_choice_is_shown_but_not_taken() {
        let graph = BOOK.graph_id("marlow").unwrap();
        let mut memory = bevy_kbve_dialogue::Memory::default();
        let greet = BOOK.open(graph, &mut memory, &(), &mut |_| {}).unwrap();
        let Ok(bevy_kbve_dialogue::Step::At(menu)) =
            BOOK.go_on(greet, &mut memory, &(), &mut |_| {})
        else {
            panic!("the greeting goes on to the menu");
        };
        let mut talk = Conversation::default();
        talk.hear(Some(menu.0), vec![(0, false)], None);
        let mut app = App::new();
        app.add_message::<Answered>();
        app.world_mut()
            .run_system_once(move |mut answered: MessageWriter<Answered>| {
                talk.take(0, &mut answered);
            })
            .unwrap();
        assert!(
            app.world_mut()
                .resource_mut::<Messages<Answered>>()
                .drain()
                .next()
                .is_none()
        );
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Bindings>()
            .insert_resource(villager())
            .add_message::<Answered>()
            .add_systems(Update, keys);
        app
    }

    fn press(app: &mut App, key: KeyCode) -> Vec<Answer> {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
        keys.press(key);
        app.update();
        app.world_mut()
            .resource_mut::<Messages<Answered>>()
            .drain()
            .map(|answered| answered.0)
            .collect()
    }

    #[test]
    fn a_number_answers_and_is_not_seen_again() {
        let mut app = app();
        assert_eq!(press(&mut app, KeyCode::Digit1), [Answer::GoOn]);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Digit1),
            "the hotbar would cast from slot one as well"
        );
    }

    #[test]
    fn escape_walks_away_at_once() {
        let mut app = app();
        assert_eq!(press(&mut app, KeyCode::Escape), [Answer::Leave]);
        assert!(!app.world().resource::<Conversation>().is_open());
    }
}
