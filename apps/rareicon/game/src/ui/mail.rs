//! The letters window: threads, one read through, a letter being written, and
//! the friends a letter may be written to first. Beside it, the line that
//! says a letter is waiting.
//! It asks `mail` with an [`Ask`] and draws what it [`Heard`], whichever
//! mailbox is behind it.

use crate::ui::pointed::{Pointed, Pressable};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use kbve_i18n::I18n;

use super::widget::{self, label, row};
use super::{Body, Open, Panel, Typing, theme};
use crate::GameSet;
use crate::i18n::keys::mail;
use crate::mail::seen::{self, LetterWaits, Seen};
use crate::mail::wire::MAX_BODY;
use crate::mail::{
    Account, Act, Ask, Conversation, DOMAIN, Deal, Draft, Friend, Heard, Standing, Thread,
};

const WIDTH: f32 = 380.0;
const LISTED: usize = 8;
const READ_BACK: usize = 4;
const SHOWN_CHARS: usize = 700;
const MAX_SUBJECT: usize = 200;
const MAX_TO: usize = 254;
const MAX_NAME: usize = 64;
const NOTICE_SECS: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    To,
    Subject,
    Body,
    Name,
}

impl Field {
    fn next(self) -> Field {
        match self {
            Field::To => Field::Subject,
            Field::Subject => Field::Body,
            Field::Body => Field::To,
            Field::Name => Field::Name,
        }
    }

    fn view(self) -> View {
        match self {
            Field::Name => View::Friends,
            _ => View::Writing,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    List,
    Reading,
    Writing,
    Friends,
}

/// A resource, since the body is rebuilt on every change and a draft must
/// outlive that.
#[derive(Resource, Default, Debug)]
pub struct Desk {
    view: View,
    account: Option<Account>,
    threads: Vec<Thread>,
    reading: Option<Conversation>,
    draft: Draft,
    focus: Option<Field>,
    said: Option<(String, bool)>,
    waiting: bool,
    friends: Vec<Friend>,
    /// Herbmail lists nobody blocked, so the window remembers its own.
    blocked: Vec<String>,
    name: String,
    /// What had been seen when the window opened, so a letter stays marked
    /// new for as long as it is open.
    since: Option<String>,
}

impl Desk {
    fn field(&mut self, field: Field) -> (&mut String, usize) {
        match field {
            Field::To => (&mut self.draft.to, MAX_TO),
            Field::Subject => (&mut self.draft.subject, MAX_SUBJECT),
            Field::Body => (&mut self.draft.body, MAX_BODY),
            Field::Name => (&mut self.name, MAX_NAME),
        }
    }

    fn trouble(&mut self, words: String) {
        self.said = Some((words, true));
        self.waiting = false;
    }
}

#[derive(Component, Clone, Debug, PartialEq)]
enum Press {
    Open(String),
    Back,
    Write,
    Reply,
    Send,
    Cancel,
    Refresh,
    Field(Field),
    Friends,
    Letters,
    /// About whoever is named in the box.
    Named(Act),
    Deal(Deal),
    WriteTo(String),
}

pub struct MailPanelPlugin;

impl Plugin for MailPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Desk>()
            .add_systems(Startup, raise_notice)
            .add_systems(
                Update,
                (
                    notice.in_set(GameSet::Present),
                    (
                        open_asks,
                        focus.after(super::bag::Focusing),
                        type_into,
                        press,
                    )
                        .chain()
                        .in_set(GameSet::Input),
                    hear.after(crate::mail::Deliver).in_set(GameSet::Simulate),
                    fill.in_set(GameSet::Present),
                ),
            );
        if crate::dev::asked("mail").is_some() {
            app.add_systems(Update, stage.before(press).in_set(GameSet::Input));
        }
    }
}

/// `RAREICON_MAIL=read` or `write` puts the window there once the letters are
/// in, for a shot of it.
fn stage(mut done: Local<bool>, mut desk: ResMut<Desk>, mut asks: MessageWriter<Ask>) {
    if *done || desk.threads.is_empty() {
        return;
    }
    *done = true;
    match crate::dev::asked("mail").as_deref() {
        Some("read") => {
            desk.view = View::Reading;
            asks.write(Ask::Thread(desk.threads[0].id.clone()));
        }
        Some("write") => {
            desk.view = View::Writing;
            desk.draft = Draft {
                to: "friend@herbmail.com".into(),
                subject: "The ford".into(),
                body: "Meet me at the ford by the mill at dusk.".into(),
                in_reply_to: None,
            };
            desk.focus = Some(Field::Body);
        }
        Some("new") => {
            desk.since = Some("2026-10-16T09:00:00+00:00".into());
            desk.threads.insert(
                0,
                Thread {
                    id: "staged".into(),
                    subject: "The ford".into(),
                    with: vec!["h0lybyte@herbmail.com".into()],
                    count: 2,
                    snippet: "Meet me at the ford by the mill at dusk.".into(),
                    at: "2026-10-16T10:05:00+00:00".into(),
                    failed: false,
                    last_in: true,
                },
            );
        }
        Some("friends") => {
            desk.view = View::Friends;
            desk.name = "wren".into();
            desk.friends = [
                ("ann", Standing::AskedYou),
                ("bob", Standing::YouAsked),
                ("h0lybyte", Standing::Friends),
            ]
            .map(|(name, standing)| Friend {
                name: name.into(),
                standing,
            })
            .to_vec();
            desk.blocked = vec!["pest".into()];
        }
        _ => {}
    }
}

fn open_asks(
    open: Res<Open>,
    seen: Res<Seen>,
    mut was_open: Local<bool>,
    mut desk: ResMut<Desk>,
    mut asks: MessageWriter<Ask>,
) {
    let now = open.is_open(Panel::Mail);
    if now && !*was_open {
        desk.since = seen.at().map(str::to_string);
        asks.write_batch([Ask::Account, Ask::Threads]);
    }
    *was_open = now;
}

/// A click on a box takes the keyboard; any other click gives it back.
fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    open: Res<Open>,
    boxes: Query<(&Pointed, &Press)>,
    mut desk: ResMut<Desk>,
    mut typing: ResMut<Typing>,
) {
    if mouse.just_pressed(MouseButton::Left) {
        let hit = boxes.iter().find_map(|(interaction, press)| match press {
            Press::Field(field) if *interaction != Pointed::None => Some(*field),
            _ => None,
        });
        if desk.focus != hit {
            desk.focus = hit;
        }
    }
    if desk
        .focus
        .is_some_and(|field| !open.is_open(Panel::Mail) || desk.view != field.view())
    {
        desk.focus = None;
    }
    // After the bag's, which writes the gate every frame from its own box.
    if desk.focus.is_some() && !typing.0 {
        typing.0 = true;
    }
}

fn type_into(mut pressed: MessageReader<KeyboardInput>, mut desk: ResMut<Desk>) {
    let Some(mut field) = desk.focus else {
        pressed.clear();
        return;
    };
    for press in pressed.read() {
        if press.state != ButtonState::Pressed {
            continue;
        }
        match &press.logical_key {
            Key::Escape => {
                desk.focus = None;
                return;
            }
            Key::Tab => field = field.next(),
            Key::Enter if field != Field::Body => field = field.next(),
            key => {
                let (text, most) = desk.field(field);
                match key {
                    Key::Backspace => {
                        text.pop();
                    }
                    Key::Enter => text.push('\n'),
                    Key::Space => text.push(' '),
                    Key::Character(said) => {
                        text.extend(said.chars().filter(|glyph| !glyph.is_control()));
                    }
                    _ => {}
                }
                while text.len() > most {
                    text.pop();
                }
            }
        }
    }
    if desk.focus != Some(field) {
        desk.focus = Some(field);
    }
}

fn press(
    presses: Query<(&Pointed, &Press), Changed<Pointed>>,
    mut desk: ResMut<Desk>,
    mut asks: MessageWriter<Ask>,
    i18n: Res<I18n>,
) {
    for (interaction, press) in &presses {
        if *interaction != Pointed::Pressed {
            continue;
        }
        if !matches!(press, Press::Field(_) | Press::Send) {
            desk.said = None;
        }
        match press {
            Press::Open(id) => {
                desk.view = View::Reading;
                desk.reading = None;
                desk.waiting = true;
                asks.write(Ask::Thread(id.clone()));
            }
            Press::Back | Press::Cancel => {
                desk.view = View::List;
                desk.focus = None;
                desk.waiting = true;
                asks.write(Ask::Threads);
            }
            Press::Refresh if desk.view == View::Friends => {
                desk.waiting = true;
                asks.write(Ask::Friends);
            }
            Press::Refresh => {
                desk.waiting = true;
                asks.write_batch([Ask::Account, Ask::Threads]);
            }
            Press::Friends => {
                desk.view = View::Friends;
                desk.focus = None;
                desk.waiting = true;
                asks.write(Ask::Friends);
            }
            Press::Letters => {
                desk.view = View::List;
                desk.focus = None;
                desk.waiting = true;
                asks.write(Ask::Threads);
            }
            Press::Named(act) => match username(&desk.name) {
                Some(name) => {
                    asks.write(Ask::Deal(Deal { name, act: *act }));
                }
                None => {
                    desk.focus = Some(Field::Name);
                    desk.trouble(i18n.get(mail::status::NO_NAME).into());
                }
            },
            Press::Deal(deal) => {
                asks.write(Ask::Deal(deal.clone()));
            }
            Press::WriteTo(name) => {
                desk.view = View::Writing;
                desk.draft = Draft {
                    to: format!("{name}@{DOMAIN}"),
                    ..default()
                };
                desk.focus = Some(Field::Subject);
            }
            Press::Write => {
                desk.view = View::Writing;
                desk.draft = Draft::default();
                desk.focus = Some(Field::To);
            }
            Press::Reply => {
                let Some(reading) = desk.reading.as_ref() else {
                    continue;
                };
                desk.draft = reply_to(reading);
                desk.view = View::Writing;
                desk.focus = Some(Field::Body);
            }
            Press::Send if !desk.waiting => {
                desk.waiting = true;
                desk.said = Some((i18n.get(mail::status::SENDING).into(), false));
                asks.write(Ask::Send(desk.draft.clone()));
            }
            Press::Send | Press::Field(_) => {}
        }
    }
}

/// A username out of what was typed, which may be their address.
fn username(typed: &str) -> Option<String> {
    let name = typed.trim().trim_start_matches('@');
    let name = match name.rsplit_once('@') {
        Some((name, domain)) if domain.eq_ignore_ascii_case(DOMAIN) => name,
        _ => name,
    };
    let name = name.trim().to_ascii_lowercase();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

fn dealt_words(deal: &Deal, i18n: &I18n) -> String {
    let key = match deal.act {
        Act::Ask => mail::dealt::ASK,
        Act::Accept => mail::dealt::ACCEPT,
        Act::Decline => mail::dealt::DECLINE,
        Act::Remove => mail::dealt::REMOVE,
        Act::Block => mail::dealt::BLOCK,
        Act::Unblock => mail::dealt::UNBLOCK,
    };
    i18n.fmt(key, &[("name", &deal.name)])
}

/// Answers the last letter that came in, or the last one sent when none did.
fn reply_to(conversation: &Conversation) -> Draft {
    let came_in = conversation
        .letters
        .iter()
        .rev()
        .find(|letter| letter.incoming);
    let last = came_in.or(conversation.letters.last());
    let to = match came_in {
        Some(letter) => letter.from.clone(),
        None => last.map(|letter| letter.to.clone()).unwrap_or_default(),
    };
    let subject = conversation.subject.trim();
    let subject = match subject.get(..3) {
        Some(lead) if lead.eq_ignore_ascii_case("re:") => subject.to_string(),
        _ => format!("Re: {subject}"),
    };
    Draft {
        to,
        subject,
        body: String::new(),
        in_reply_to: last.and_then(|letter| letter.message_id.clone()),
    }
}

fn hear(
    mut heard: MessageReader<Heard>,
    open: Res<Open>,
    mut desk: ResMut<Desk>,
    mut seen: ResMut<Seen>,
    mut asks: MessageWriter<Ask>,
    i18n: Res<I18n>,
) {
    for heard in heard.read() {
        match heard.clone() {
            Heard::Switched => {
                desk.account = None;
                desk.threads.clear();
                desk.friends.clear();
                desk.blocked.clear();
                desk.since = seen.at().map(str::to_string);
                desk.reading = None;
                desk.said = None;
                desk.waiting = false;
                if desk.view == View::Reading {
                    desk.view = View::List;
                }
                if open.is_open(Panel::Mail) {
                    asks.write_batch([Ask::Account, Ask::Threads]);
                    if desk.view == View::Friends {
                        asks.write(Ask::Friends);
                    }
                }
            }
            Heard::Friends(Ok(friends)) => {
                desk.friends = friends;
                desk.waiting = false;
            }
            Heard::Dealt(deal, Ok(())) => {
                match deal.act {
                    Act::Block => {
                        if !desk.blocked.contains(&deal.name) {
                            desk.blocked.push(deal.name.clone());
                        }
                    }
                    Act::Unblock => desk.blocked.retain(|name| *name != deal.name),
                    _ => {}
                }
                if username(&desk.name).as_deref() == Some(deal.name.as_str()) {
                    desk.name.clear();
                }
                desk.said = Some((dealt_words(&deal, &i18n), false));
                desk.waiting = true;
                asks.write(Ask::Friends);
            }
            Heard::Friends(Err(why)) | Heard::Dealt(_, Err(why)) => {
                desk.trouble(why.words(&i18n));
            }
            Heard::Account(Ok(account)) => desk.account = Some(account),
            Heard::Threads(Ok(threads)) => {
                if open.is_open(Panel::Mail)
                    && desk.view == View::List
                    && let Some(newest) = seen.unseen(&threads)
                {
                    seen.keep(newest);
                }
                desk.threads = threads;
                desk.waiting = false;
            }
            Heard::Thread(Ok(conversation)) => {
                desk.waiting = false;
                if desk.view == View::Reading {
                    desk.reading = Some(conversation);
                }
            }
            Heard::Sent(Ok(())) => {
                desk.said = Some((i18n.get(mail::status::SENT).into(), false));
                desk.waiting = true;
                let thread = desk
                    .reading
                    .as_ref()
                    .filter(|_| desk.draft.in_reply_to.is_some())
                    .map(|reading| reading.id.clone());
                desk.draft = Draft::default();
                desk.focus = None;
                match thread {
                    Some(id) => {
                        desk.view = View::Reading;
                        asks.write(Ask::Thread(id));
                    }
                    None => desk.view = View::List,
                }
                asks.write_batch([Ask::Account, Ask::Threads]);
            }
            Heard::Account(Err(why)) | Heard::Threads(Err(why)) | Heard::Sent(Err(why)) => {
                desk.trouble(why.words(&i18n));
            }
            Heard::Thread(Err(why)) => {
                desk.trouble(why.words(&i18n));
                desk.view = View::List;
            }
        }
    }
}

/// `2026-10-16 10:05` out of an RFC 3339 stamp; nothing for the stub's.
fn when(at: &str) -> String {
    match (at.get(..10), at.get(11..16)) {
        (Some(day), Some(time)) => format!("{day} {time}"),
        _ => String::new(),
    }
}

fn shortened(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_string(),
    }
}

fn button(press: Press, words: &str) -> impl Bundle {
    (
        press,
        Pressable,
        widget::Fill::Holding,
        Node {
            padding: UiRect::axes(Val::Px(theme::PAD * 0.8), Val::Px(3.0)),
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            ..default()
        },
        BackgroundColor(theme::CELL),
        BorderColor::all(theme::CELL_EDGE),
        children![label(words, theme::SMALL_TEXT, theme::INK)],
    )
}

fn fill(
    mut commands: Commands,
    desk: Res<Desk>,
    open: Res<Open>,
    bodies: Query<(Entity, &Body, Option<&Children>)>,
    mut stale: Local<bool>,
    mut was_open: Local<bool>,
    i18n: Res<I18n>,
) {
    let opening = open.is_open(Panel::Mail) && !*was_open;
    *was_open = open.is_open(Panel::Mail);
    if desk.is_changed() || opening {
        *stale = true;
    }
    if !*stale || !open.is_open(Panel::Mail) {
        return;
    }
    *stale = false;

    for (entity, body, children) in &bodies {
        if body.0 != Panel::Mail {
            continue;
        }
        super::clear_body(&mut commands, children);
        let page = commands
            .spawn((Node {
                width: Val::Px(WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(theme::ROW_GAP),
                ..default()
            },))
            .id();
        let mut parts = header(&mut commands, &desk, &i18n);
        parts.extend(match desk.view {
            View::List => list(&mut commands, &desk, &i18n),
            View::Reading => reading(&mut commands, &desk, &i18n),
            View::Writing => writing(&mut commands, &desk, &i18n),
            View::Friends => befriending(&mut commands, &desk, &i18n),
        });
        commands.entity(page).add_children(&parts);
        commands.entity(entity).add_child(page);
    }
}

fn header(commands: &mut Commands, desk: &Desk, i18n: &I18n) -> Vec<Entity> {
    let mut parts = Vec::new();
    let (address, note) = match &desk.account {
        Some(account) => (
            account
                .address
                .clone()
                .unwrap_or_else(|| i18n.get(mail::account::NO_ADDRESS).into()),
            match account.session_only {
                true => i18n.get(mail::account::SESSION_ONLY).to_string(),
                false if account.daily_cap > 0 => i18n.fmt(
                    mail::account::SENT_TODAY,
                    &[("sent", &account.sent_today), ("cap", &account.daily_cap)],
                ),
                false => String::new(),
            },
        ),
        None => ("…".into(), String::new()),
    };
    parts.push(
        commands
            .spawn(label(address, theme::TEXT, theme::ACCENT))
            .id(),
    );
    if !note.is_empty() {
        parts.push(
            commands
                .spawn(label(note, theme::SMALL_TEXT, theme::FAINT))
                .id(),
        );
    }
    if let Some((words, trouble)) = &desk.said {
        let colour = match trouble {
            true => theme::DANGER,
            false => theme::INK,
        };
        parts.push(
            commands
                .spawn(label(words.clone(), theme::SMALL_TEXT, colour))
                .id(),
        );
    }
    parts
}

fn list(commands: &mut Commands, desk: &Desk, i18n: &I18n) -> Vec<Entity> {
    let mut parts = vec![
        commands
            .spawn((
                row(theme::GAP),
                children![
                    button(Press::Write, i18n.get(mail::button::WRITE)),
                    button(Press::Refresh, i18n.get(mail::button::REFRESH)),
                    button(Press::Friends, i18n.get(mail::button::FRIENDS)),
                ],
            ))
            .id(),
    ];
    if desk.threads.is_empty() {
        let words = match desk.waiting {
            true => i18n.get(mail::list::FETCHING),
            false => i18n.get(mail::list::EMPTY),
        };
        parts.push(
            commands
                .spawn(label(words, theme::SMALL_TEXT, theme::FAINT))
                .id(),
        );
    }
    for thread in desk.threads.iter().take(LISTED) {
        let subject = match thread.subject.trim() {
            "" => i18n.get(mail::NO_SUBJECT),
            subject => subject,
        };
        let mut heading = shortened(subject, 48);
        if thread.count > 1 {
            heading = i18n.fmt(
                mail::list::COUNTED,
                &[("subject", &heading), ("count", &thread.count)],
            );
        }
        let line = thread_line(thread, i18n);
        let ink = match thread.failed {
            true => theme::DANGER,
            false => theme::INK,
        };
        let marked = match seen::unread(thread, desk.since.as_deref()) {
            true => i18n.get(mail::list::NEW),
            false => "",
        };
        parts.push(
            commands
                .spawn((
                    Press::Open(thread.id.clone()),
                    Pressable,
                    widget::Fill::Holding,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        padding: UiRect::all(Val::Px(theme::GAP + 1.0)),
                        border: UiRect::all(Val::Px(theme::EDGE)),
                        border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                        ..default()
                    },
                    BackgroundColor(theme::CELL),
                    BorderColor::all(theme::CELL_EDGE),
                    children![
                        (
                            row(theme::GAP),
                            children![
                                label(heading, theme::TEXT, ink),
                                label(marked, theme::SMALL_TEXT, theme::ACCENT),
                            ],
                        ),
                        label(line, theme::SMALL_TEXT, theme::FAINT),
                    ],
                ))
                .id(),
        );
    }
    parts
}

fn thread_line(thread: &Thread, i18n: &I18n) -> String {
    let with = thread.with.join(", ");
    let said: [(&str, &dyn std::fmt::Display); 2] = [("with", &with), ("snippet", &thread.snippet)];
    let bare = i18n.fmt(mail::list::LINE, &said);
    let stamp = when(&thread.at);
    if stamp.is_empty() {
        return shortened(&bare, 90);
    }
    // The stamp is not counted against the 90 the line may run to.
    let full = i18n.fmt(
        mail::list::LINE_STAMPED,
        &[("stamp", &stamp), said[0], said[1]],
    );
    let stamp_share = full.chars().count().saturating_sub(bare.chars().count());
    shortened(&full, 90 + stamp_share)
}

fn reading(commands: &mut Commands, desk: &Desk, i18n: &I18n) -> Vec<Entity> {
    let mut parts = vec![
        commands
            .spawn((
                row(theme::GAP),
                children![
                    button(Press::Back, i18n.get(mail::button::BACK)),
                    button(Press::Reply, i18n.get(mail::button::REPLY)),
                ],
            ))
            .id(),
    ];
    let Some(conversation) = &desk.reading else {
        parts.push(
            commands
                .spawn(label(
                    i18n.get(mail::letter::FETCHING),
                    theme::SMALL_TEXT,
                    theme::FAINT,
                ))
                .id(),
        );
        return parts;
    };
    let subject = match conversation.subject.trim() {
        "" => i18n.get(mail::NO_SUBJECT),
        subject => subject,
    };
    parts.push(
        commands
            .spawn(label(subject, theme::TITLE_TEXT, theme::INK))
            .id(),
    );
    let earlier = conversation.letters.len().saturating_sub(READ_BACK);
    if earlier > 0 {
        parts.push(
            commands
                .spawn(label(
                    i18n.fmt(mail::letter::EARLIER, &[("earlier", &earlier)]),
                    theme::SMALL_TEXT,
                    theme::FAINT,
                ))
                .id(),
        );
    }
    for letter in conversation.letters.iter().skip(earlier) {
        let stamp = when(&letter.at);
        let between: [(&str, &dyn std::fmt::Display); 2] =
            [("from", &letter.from), ("to", &letter.to)];
        let from = match stamp.is_empty() {
            true => i18n.fmt(mail::letter::BETWEEN, &between),
            false => i18n.fmt(
                mail::letter::BETWEEN_STAMPED,
                &[between[0], between[1], ("stamp", &stamp)],
            ),
        };
        let mut lines = vec![label(from, theme::SMALL_TEXT, theme::FAINT)];
        if letter.failed {
            lines.push(label(
                i18n.get(mail::letter::NOT_DELIVERED).to_string(),
                theme::SMALL_TEXT,
                theme::DANGER,
            ));
        }
        let text = match letter.text.trim() {
            "" => i18n.get(mail::letter::NOTHING_WRITTEN).to_string(),
            text => shortened(text, SHOWN_CHARS),
        };
        let card = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::all(Val::Px(theme::GAP + 1.0)),
                    border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                    ..default()
                },
                BackgroundColor(match letter.incoming {
                    true => theme::CELL,
                    false => theme::CELL_EMPTY,
                }),
            ))
            .id();
        for line in lines {
            let line = commands.spawn(line).id();
            commands.entity(card).add_child(line);
        }
        let text = commands.spawn(label(text, theme::TEXT, theme::INK)).id();
        commands.entity(card).add_child(text);
        parts.push(card);
    }
    parts
}

fn writing(commands: &mut Commands, desk: &Desk, i18n: &I18n) -> Vec<Entity> {
    let mut parts = Vec::new();
    for (field, name, hint, tall) in [
        (
            Field::To,
            i18n.get(mail::write::TO),
            i18n.get(mail::write::TO_HINT),
            false,
        ),
        (Field::Subject, i18n.get(mail::write::SUBJECT), "", false),
        (Field::Body, i18n.get(mail::write::BODY), "", true),
    ] {
        let focused = desk.focus == Some(field);
        let value = match field {
            Field::To => &desk.draft.to,
            Field::Subject => &desk.draft.subject,
            _ => &desk.draft.body,
        };
        parts.push(
            commands
                .spawn(label(name, theme::SMALL_TEXT, theme::FAINT))
                .id(),
        );
        parts.push(
            commands
                .spawn(text_box(field, value, hint, focused, tall))
                .id(),
        );
    }
    parts.push(
        commands
            .spawn((
                row(theme::GAP),
                children![
                    button(Press::Send, i18n.get(mail::button::SEND)),
                    button(Press::Cancel, i18n.get(mail::button::CANCEL)),
                ],
            ))
            .id(),
    );
    parts.push(
        commands
            .spawn(label(
                i18n.get(mail::write::KEYS),
                theme::SMALL_TEXT,
                theme::FAINT,
            ))
            .id(),
    );
    parts
}

fn text_box(field: Field, value: &str, hint: &str, focused: bool, tall: bool) -> impl Bundle {
    let (shown, ink) = match (value.is_empty(), focused) {
        (true, false) => (hint.to_string(), theme::FAINT),
        (_, true) => (format!("{value}|"), theme::INK),
        (false, false) => (value.to_string(), theme::INK),
    };
    (
        Press::Field(field),
        Pressable,
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(if tall { 96.0 } else { 0.0 }),
            padding: UiRect::axes(Val::Px(theme::GAP + 2.0), Val::Px(3.0)),
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            ..default()
        },
        BackgroundColor(theme::CELL_EMPTY),
        BorderColor::all(match focused {
            true => theme::ACCENT,
            false => theme::CELL_EDGE,
        }),
        children![label(shown, theme::TEXT, ink)],
    )
}

fn befriending(commands: &mut Commands, desk: &Desk, i18n: &I18n) -> Vec<Entity> {
    let mut parts = vec![
        commands
            .spawn((
                row(theme::GAP),
                children![
                    button(Press::Letters, i18n.get(mail::button::LETTERS)),
                    button(Press::Refresh, i18n.get(mail::button::REFRESH)),
                ],
            ))
            .id(),
        commands
            .spawn(label(
                i18n.get(mail::friends::NOTE),
                theme::SMALL_TEXT,
                theme::FAINT,
            ))
            .id(),
        commands
            .spawn(text_box(
                Field::Name,
                &desk.name,
                i18n.get(mail::friends::NAME_HINT),
                desk.focus == Some(Field::Name),
                false,
            ))
            .id(),
        commands
            .spawn((
                row(theme::GAP),
                children![
                    button(Press::Named(Act::Ask), i18n.get(mail::button::ASK)),
                    button(Press::Named(Act::Block), i18n.get(mail::button::BLOCK)),
                    button(Press::Named(Act::Unblock), i18n.get(mail::button::UNBLOCK)),
                ],
            ))
            .id(),
    ];
    if desk.friends.is_empty() && desk.blocked.is_empty() {
        let words = match desk.waiting {
            true => i18n.get(mail::friends::FETCHING),
            false => i18n.get(mail::friends::EMPTY),
        };
        parts.push(
            commands
                .spawn(label(words, theme::SMALL_TEXT, theme::FAINT))
                .id(),
        );
    }
    let deal = |name: &str, act| {
        Press::Deal(Deal {
            name: name.to_string(),
            act,
        })
    };
    for friend in desk.friends.iter().take(LISTED) {
        let name = friend.name.as_str();
        let (standing, ink) = match friend.standing {
            Standing::Friends => (i18n.get(mail::friends::standing::FRIENDS), theme::INK),
            Standing::AskedYou => (i18n.get(mail::friends::standing::ASKED_YOU), theme::ACCENT),
            Standing::YouAsked => (i18n.get(mail::friends::standing::YOU_ASKED), theme::FAINT),
        };
        let pressed: Vec<(Press, &str)> = match friend.standing {
            Standing::Friends => vec![
                (
                    Press::WriteTo(name.to_string()),
                    i18n.get(mail::button::WRITE),
                ),
                (deal(name, Act::Remove), i18n.get(mail::button::REMOVE)),
                (deal(name, Act::Block), i18n.get(mail::button::BLOCK)),
            ],
            Standing::AskedYou => vec![
                (deal(name, Act::Accept), i18n.get(mail::button::ACCEPT)),
                (deal(name, Act::Decline), i18n.get(mail::button::DECLINE)),
                (deal(name, Act::Block), i18n.get(mail::button::BLOCK)),
            ],
            Standing::YouAsked => vec![(deal(name, Act::Remove), i18n.get(mail::button::WITHDRAW))],
        };
        parts.push(friend_card(commands, name, standing, ink, pressed));
    }
    for name in &desk.blocked {
        let pressed = vec![(deal(name, Act::Unblock), i18n.get(mail::button::UNBLOCK))];
        parts.push(friend_card(
            commands,
            name,
            i18n.get(mail::friends::standing::BLOCKED),
            theme::FAINT,
            pressed,
        ));
    }
    parts
}

fn friend_card(
    commands: &mut Commands,
    name: &str,
    standing: &str,
    ink: Color,
    pressed: Vec<(Press, &str)>,
) -> Entity {
    let line = commands
        .spawn((
            row(theme::GAP),
            children![
                label(name.to_string(), theme::TEXT, ink),
                label(standing.to_string(), theme::SMALL_TEXT, theme::FAINT),
            ],
        ))
        .id();
    let buttons = commands.spawn(row(theme::GAP)).id();
    for (press, words) in pressed {
        let one = commands.spawn(button(press, words)).id();
        commands.entity(buttons).add_child(one);
    }
    commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(theme::GAP + 1.0)),
                border: UiRect::all(Val::Px(theme::EDGE)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                ..default()
            },
            BackgroundColor(theme::CELL),
            BorderColor::all(theme::CELL_EDGE),
        ))
        .add_children(&[line, buttons])
        .id()
}

#[derive(Component)]
struct Notice;

/// Under the connection strip, which says where the world is; this says only
/// that the post holds something.
fn raise_notice(mut commands: Commands, i18n: Res<I18n>) {
    commands.spawn((
        Notice,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(theme::PAD * 4.0),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        GlobalZIndex(theme::TIP_LAYER),
        children![(
            label(i18n.get(mail::NOTICE), theme::TEXT, theme::ACCENT),
            super::widget::framed(Node {
                padding: UiRect::axes(Val::Px(theme::PAD), Val::Px(theme::GAP + 2.0)),
                ..default()
            }),
        )],
    ));
}

fn notice(
    time: Res<Time<Real>>,
    mut waits: MessageReader<LetterWaits>,
    open: Res<Open>,
    mut until: Local<f64>,
    mut strips: Query<&mut Node, With<Notice>>,
) {
    let now = time.elapsed_secs_f64();
    if waits.read().count() > 0 {
        *until = now + NOTICE_SECS;
    }
    let display = match now < *until && !open.is_open(Panel::Mail) {
        true => Display::Flex,
        false => Display::None,
    };
    for mut strip in &mut strips {
        if strip.display != display {
            strip.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::Letter;

    fn letter(incoming: bool, from: &str, to: &str, id: &str) -> Letter {
        Letter {
            id: id.into(),
            incoming,
            from: from.into(),
            to: to.into(),
            subject: "Hey".into(),
            text: "hi".into(),
            message_id: Some(format!("<{id}@x>")),
            at: String::new(),
            failed: false,
        }
    }

    #[test]
    fn a_reply_answers_whoever_last_wrote_in() {
        let conversation = Conversation {
            id: "t".into(),
            subject: "Hey".into(),
            letters: vec![
                letter(true, "a@example.com", "me@herbmail.com", "1"),
                letter(false, "me@herbmail.com", "a@example.com", "2"),
            ],
        };
        let draft = reply_to(&conversation);
        assert_eq!(draft.to, "a@example.com");
        assert_eq!(draft.subject, "Re: Hey");
        assert_eq!(draft.in_reply_to.as_deref(), Some("<1@x>"));

        let mine = Conversation {
            subject: "RE: Hey".into(),
            letters: vec![letter(false, "me@herbmail.com", "b@example.com", "3")],
            ..conversation
        };
        let draft = reply_to(&mine);
        assert_eq!(draft.to, "b@example.com");
        assert_eq!(
            draft.subject, "RE: Hey",
            "a reply's subject was prefixed again"
        );
    }

    fn typing_in(field: Field) -> App {
        let mut app = App::new();
        app.insert_resource(Desk {
            view: View::Writing,
            focus: Some(field),
            ..default()
        })
        .add_message::<KeyboardInput>()
        .add_systems(Update, type_into);
        app
    }

    fn press_key(app: &mut App, key: Key) {
        let window = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key: key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }

    #[test]
    fn keys_fill_the_focused_box_and_move_between_them() {
        let mut app = typing_in(Field::To);
        for glyph in ["a", "@", "b"] {
            press_key(&mut app, Key::Character(glyph.into()));
        }
        press_key(&mut app, Key::Enter);
        press_key(&mut app, Key::Character("x".into()));
        press_key(&mut app, Key::Tab);
        press_key(&mut app, Key::Character("o".into()));
        press_key(&mut app, Key::Enter);
        press_key(&mut app, Key::Character("k".into()));
        press_key(&mut app, Key::Backspace);

        let desk = app.world().resource::<Desk>();
        assert_eq!(desk.draft.to, "a@b");
        assert_eq!(desk.draft.subject, "x");
        assert_eq!(desk.draft.body, "o\n", "enter in the letter is a new line");
        assert_eq!(desk.focus, Some(Field::Body));
    }

    #[test]
    fn escape_gives_the_keyboard_back_and_keeps_the_draft() {
        let mut app = typing_in(Field::Body);
        press_key(&mut app, Key::Character("hi".into()));
        press_key(&mut app, Key::Escape);
        let desk = app.world().resource::<Desk>();
        assert_eq!(desk.focus, None);
        assert_eq!(desk.draft.body, "hi");
    }

    #[test]
    fn a_refusal_is_said_in_words_and_the_draft_stays() {
        let mut app = App::new();
        app.init_resource::<Open>()
            .insert_resource(Desk {
                view: View::Writing,
                waiting: true,
                draft: Draft {
                    to: "x@example.com".into(),
                    body: "hello".into(),
                    ..default()
                },
                ..default()
            })
            .init_resource::<Seen>()
            .insert_resource(crate::i18n::english())
            .add_message::<Heard>()
            .add_message::<Ask>()
            .add_systems(Update, hear);
        app.world_mut()
            .write_message(Heard::Sent(Err(crate::mail::Refusal::said(
                403,
                "not_a_reply",
            ))));
        app.update();
        let desk = app.world().resource::<Desk>();
        let (words, trouble) = desk.said.clone().expect("nothing said");
        assert!(trouble);
        assert_eq!(
            words,
            crate::i18n::english().get(crate::i18n::keys::mail::refusal::NOT_A_REPLY)
        );
        assert_eq!(desk.view, View::Writing);
        assert_eq!(desk.draft.body, "hello");
        assert!(!desk.waiting, "a refused letter left the window waiting");
    }

    #[test]
    fn stamps_read_as_a_day_and_a_time() {
        assert_eq!(when("2026-10-16T10:05:33.1+00:00"), "2026-10-16 10:05");
        assert_eq!(when(""), "");
        assert_eq!(shortened("abcdef", 3), "abc…");
        assert_eq!(shortened("abc", 3), "abc");
    }

    #[test]
    fn a_thread_line_runs_to_ninety_beside_its_stamp() {
        let i18n = crate::i18n::english();
        let mut thread = Thread {
            with: vec!["a@herbmail.com".into(), "b@herbmail.com".into()],
            snippet: "word ".repeat(30),
            ..stamped("")
        };
        let bare = format!("{}: {}", thread.with.join(", "), thread.snippet);
        assert_eq!(thread_line(&thread, &i18n), shortened(&bare, 90));
        thread.at = "2026-10-16T10:05:00+00:00".into();
        assert_eq!(
            thread_line(&thread, &i18n),
            format!("2026-10-16 10:05  {}", shortened(&bare, 90))
        );
    }

    #[test]
    fn a_username_is_read_out_of_an_address() {
        assert_eq!(username(" Ann ").as_deref(), Some("ann"));
        assert_eq!(username("@ann").as_deref(), Some("ann"));
        assert_eq!(username("ann@HerbMail.com").as_deref(), Some("ann"));
        assert_eq!(username("   "), None);
        assert_eq!(username("two words"), None);
    }

    fn friends_app() -> App {
        let mut app = App::new();
        app.init_resource::<Open>()
            .insert_resource(Desk {
                view: View::Friends,
                name: "ann".into(),
                ..default()
            })
            .init_resource::<Seen>()
            .insert_resource(crate::i18n::english())
            .add_message::<Heard>()
            .add_message::<Ask>()
            .add_systems(Update, hear);
        app
    }

    #[test]
    fn a_block_is_remembered_and_the_list_asked_again() {
        let mut app = friends_app();
        let blocked = Deal {
            name: "ann".into(),
            act: Act::Block,
        };
        app.world_mut()
            .write_message(Heard::Dealt(blocked.clone(), Ok(())));
        app.update();
        let desk = app.world().resource::<Desk>();
        assert_eq!(desk.blocked, vec!["ann".to_string()]);
        assert!(
            desk.name.is_empty(),
            "the box kept a name already dealt with"
        );
        let asked: Vec<Ask> = app
            .world_mut()
            .resource_mut::<Messages<Ask>>()
            .drain()
            .collect();
        assert_eq!(asked, vec![Ask::Friends]);

        app.world_mut().write_message(Heard::Dealt(
            Deal {
                act: Act::Unblock,
                ..blocked
            },
            Ok(()),
        ));
        app.update();
        assert!(app.world().resource::<Desk>().blocked.is_empty());
    }

    #[test]
    fn a_refused_deal_is_said_in_words() {
        let mut app = friends_app();
        app.world_mut().write_message(Heard::Dealt(
            Deal {
                name: "nobody".into(),
                act: Act::Ask,
            },
            Err(crate::mail::Refusal::said(404, "no_such_user")),
        ));
        app.update();
        let desk = app.world().resource::<Desk>();
        let (words, trouble) = desk.said.clone().expect("nothing said");
        assert!(trouble);
        assert_eq!(
            words,
            crate::i18n::english().get(crate::i18n::keys::mail::refusal::NO_SUCH_USER)
        );
        assert_eq!(desk.name, "ann", "a refused name was cleared");
    }

    fn stamped(at: &str) -> Thread {
        Thread {
            id: at.into(),
            subject: "Hey".into(),
            with: Vec::new(),
            count: 1,
            snippet: String::new(),
            at: at.into(),
            failed: false,
            last_in: true,
        }
    }

    #[test]
    fn the_inbox_shown_is_marked_seen_and_one_not_shown_is_not() {
        let mut app = App::new();
        app.init_resource::<Open>()
            .init_resource::<Seen>()
            .init_resource::<Desk>()
            .insert_resource(crate::i18n::english())
            .add_message::<Heard>()
            .add_message::<Ask>()
            .add_systems(Update, hear);
        let threads = vec![stamped("2026-10-16T10:00:00+00:00")];

        app.world_mut()
            .write_message(Heard::Threads(Ok(threads.clone())));
        app.update();
        assert_eq!(
            app.world().resource::<Seen>().at(),
            None,
            "a closed window marked a letter seen"
        );

        app.world_mut().resource_mut::<Open>().toggle(Panel::Mail);
        app.world_mut().write_message(Heard::Threads(Ok(threads)));
        app.update();
        assert_eq!(
            app.world().resource::<Seen>().at(),
            Some("2026-10-16T10:00:00+00:00")
        );
    }

    #[test]
    fn the_notice_shows_a_while_and_not_over_the_letters() {
        let mut app = App::new();
        app.init_resource::<Open>()
            .init_resource::<Time<Real>>()
            .insert_resource(crate::i18n::english())
            .add_message::<LetterWaits>()
            .add_systems(Startup, raise_notice)
            .add_systems(Update, notice);
        let start = std::time::Instant::now();
        let at = |app: &mut App, secs: f64| {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .update_with_instant(start + std::time::Duration::from_secs_f64(secs));
            app.update();
            let mut strips = app.world_mut().query_filtered::<&Node, With<Notice>>();
            strips.single(app.world()).unwrap().display
        };
        assert_eq!(at(&mut app, 0.0), Display::None);
        app.world_mut().write_message(LetterWaits);
        assert_eq!(at(&mut app, 1.0), Display::Flex);
        app.world_mut().resource_mut::<Open>().toggle(Panel::Mail);
        assert_eq!(at(&mut app, 2.0), Display::None);
        app.world_mut().resource_mut::<Open>().toggle(Panel::Mail);
        assert_eq!(at(&mut app, 3.0), Display::Flex);
        assert_eq!(at(&mut app, 1.0 + NOTICE_SECS + 0.1), Display::None);
    }
}
