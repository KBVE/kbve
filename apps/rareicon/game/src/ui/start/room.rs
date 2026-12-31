//! The room a Steam world is gathered in before it opens: who is in it, who
//! can come, and the friends who could be asked. `net::lobby` keeps [`Room`]
//! from Steam and acts on [`RoomAsked`]; this end only draws and asks, so a
//! build without Steam has the page and nothing to fill it.

// What Steam reads and writes goes unused in a build without it.
#![cfg_attr(not(feature = "steam"), allow(dead_code))]

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::{Leaving, Lit, Menu, MenuRoot, Page, text, title};
use crate::i18n::keys::front;
use crate::ui::pointed::{Pointed, Pressable};
use crate::ui::theme;

/// Steam's own cap on a lobby is far past this; the server is sized for it.
pub const MOST_SEATS: u32 = 8;
pub const FEWEST_SEATS: u32 = 2;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    #[default]
    Friends,
    Invited,
    Anyone,
}

impl Who {
    pub fn next(self) -> Who {
        match self {
            Who::Friends => Who::Invited,
            Who::Invited => Who::Anyone,
            Who::Anyone => Who::Friends,
        }
    }

    /// How the lobby's data says it, so a member reads the host's choice.
    pub fn word(self) -> &'static str {
        match self {
            Who::Friends => "friends",
            Who::Invited => "invited",
            Who::Anyone => "anyone",
        }
    }

    pub fn from_word(word: &str) -> Who {
        match word {
            "invited" => Who::Invited,
            "anyone" => Who::Anyone,
            _ => Who::Friends,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Who::Friends => front::ROOM_WHO_FRIENDS,
            Who::Invited => front::ROOM_WHO_INVITED,
            Who::Anyone => front::ROOM_WHO_ANYONE,
        }
    }
}

/// One more seat, round from the most back to the fewest.
pub fn more_seats(seats: u32) -> u32 {
    match seats >= MOST_SEATS {
        true => FEWEST_SEATS,
        false => seats + 1,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: u64,
    pub name: String,
    pub host: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friend {
    pub id: u64,
    pub name: String,
    pub asked: bool,
}

/// The lobby as Steam last said it. Present from the moment one is asked
/// for; `open` once Steam has made or let this machine into it.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct Room {
    pub hosting: bool,
    pub open: bool,
    pub members: Vec<Member>,
    pub friends: Vec<Friend>,
    /// Who the host has banned, kept from room to room: shown to the host
    /// alone, so a ban can be lifted.
    pub banned: Vec<Member>,
    pub who: Who,
    pub seats: u32,
    /// The member whose report reasons are open.
    pub reporting: Option<u64>,
    /// Reported from this room, so each is reported once.
    pub reported: Vec<u64>,
}

impl Room {
    pub fn hosted() -> Room {
        Room {
            hosting: true,
            open: false,
            members: Vec::new(),
            friends: Vec::new(),
            banned: Vec::new(),
            who: Who::default(),
            seats: MOST_SEATS,
            reporting: None,
            reported: Vec::new(),
        }
    }

    pub fn joined() -> Room {
        Room {
            hosting: false,
            open: true,
            ..Room::hosted()
        }
    }
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomAsked {
    Open,
    Start,
    /// Steam's own overlay, for friends this list does not show.
    Invite,
    InviteFriend(u64),
    Who,
    Seats,
    Leave,
    /// The host turning a guest out, for now or for as long as the lobby is
    /// open.
    TurnOut(u64, Out),
    /// A ban lifted.
    LetBackIn(u64),
    /// The reasons opened, or closed again, under a member.
    Report(u64),
    /// A member reported to the door, which keeps the reports for review.
    ReportAs(u64, Reason),
    /// Steam asked again which rooms friends are in.
    LookForFriends,
    /// A friend's lobby, joined as an invite to it is.
    JoinFriend(u64),
}

/// The door's reasons (`rareicon_server::reports`), in its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Cheating,
    Harassment,
    Griefing,
    Name,
    Other,
}

impl Reason {
    pub const ALL: [Reason; 5] = [
        Reason::Cheating,
        Reason::Harassment,
        Reason::Griefing,
        Reason::Name,
        Reason::Other,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Reason::Cheating => "cheating",
            Reason::Harassment => "harassment",
            Reason::Griefing => "griefing",
            Reason::Name => "name",
            Reason::Other => "other",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Reason::Cheating => front::ROOM_REASON_CHEATING,
            Reason::Harassment => front::ROOM_REASON_HARASSMENT,
            Reason::Griefing => front::ROOM_REASON_GRIEFING,
            Reason::Name => front::ROOM_REASON_NAME,
            Reason::Other => front::ROOM_REASON_ELSE,
        }
    }
}

/// Whom this end may report: the host its guests, a guest the host.
pub fn reportable(room: &Room, member: &Member) -> bool {
    match room.hosting {
        true => room.open && !member.host,
        false => member.host,
    }
}

/// How a guest was turned out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Kicked,
    Barred,
}

impl Out {
    /// The lobby data the host lists them under.
    pub fn key(self) -> &'static str {
        match self {
            Out::Kicked => "kicked",
            Out::Barred => "barred",
        }
    }

    /// What the guest is told on the menu.
    pub fn told(self) -> &'static str {
        match self {
            Out::Kicked => front::ROOM_KICKED,
            Out::Barred => front::ROOM_BARRED,
        }
    }

    fn button(self) -> &'static str {
        match self {
            Out::Kicked => front::ROOM_KICK,
            Out::Barred => front::ROOM_BAR,
        }
    }
}

/// `said` with `id` added to it. A kick is listed with how many came before
/// it, so a guest who comes back after one is not sent off again by the same
/// word, and a second kick is new.
pub fn listed_out(said: &str, id: u64, out: Out) -> String {
    let word = match out {
        Out::Kicked => format!("{id}.{}", said.split_whitespace().count()),
        Out::Barred if said.split_whitespace().any(|old| old == id.to_string()) => {
            return said.to_string();
        }
        Out::Barred => id.to_string(),
    };
    match said.is_empty() {
        true => word,
        false => format!("{said} {word}"),
    }
}

/// `said` without `id`'s ban.
pub fn unlisted(said: &str, id: u64) -> String {
    let id = id.to_string();
    said.split_whitespace()
        .filter(|old| *old != id)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the lobby's lists turn `me` out: barred at all, or kicked since
/// `seen`, the kicks already listed when they came in.
pub fn turned_out(me: u64, kicked: &str, seen: &str, barred: &str) -> Option<Out> {
    let me = me.to_string();
    if barred.split_whitespace().any(|id| id == me) {
        return Some(Out::Barred);
    }
    let old: Vec<&str> = seen.split_whitespace().collect();
    kicked
        .split_whitespace()
        .filter(|word| !old.contains(word))
        .any(|word| word.split('.').next() == Some(me.as_str()))
        .then_some(Out::Kicked)
}

/// The value a setting's line shows under its name.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    Who,
    Seats,
}

#[derive(Component)]
pub(super) struct Card;

#[derive(Component)]
pub(super) struct Ask(u64);

#[derive(Component)]
pub(super) struct TurnOut(u64, Out);

#[derive(Component)]
pub(super) struct LetBackIn(u64);

#[derive(Component)]
pub(super) struct Reporting(u64);

#[derive(Component)]
pub(super) struct ReportAs(u64, Reason);

pub(super) fn on_a_room_page(menu: &Menu) -> bool {
    matches!(menu.page, Page::Room | Page::Seat)
}

/// The words under a setting's name, from the room as it stands.
pub(super) fn said(setting: Setting, room: Option<&Room>, i18n: &I18n) -> String {
    let room = room.cloned().unwrap_or_else(Room::hosted);
    match setting {
        Setting::Who => i18n.get(room.who.key()).to_string(),
        Setting::Seats => i18n.fmt(front::ROOM_SEATS_NOTE, &[("seats", &room.seats)]),
    }
}

pub(super) fn settings(
    room: Option<Res<Room>>,
    i18n: Res<I18n>,
    mut notes: Query<(&Setting, &mut Text)>,
) {
    for (setting, mut words) in &mut notes {
        let want = said(*setting, room.as_deref(), &i18n);
        if words.0 != want {
            words.0 = want;
        }
    }
}

/// Hung on the menu while a room page is up, and made again whenever Steam
/// says something new of the room.
pub(super) fn card(
    menu: Res<Menu>,
    room: Option<Res<Room>>,
    i18n: Res<I18n>,
    roots: Query<Entity, (With<MenuRoot>, Without<Leaving>)>,
    cards: Query<Entity, With<Card>>,
    mut shown: Local<Option<Room>>,
    mut commands: Commands,
) {
    let want = room.as_deref().filter(|_| on_a_room_page(&menu)).cloned();
    let Ok(root) = roots.single() else {
        *shown = None;
        return;
    };
    if *shown == want && (want.is_none() || !cards.is_empty()) {
        return;
    }
    for card in &cards {
        commands.entity(card).despawn();
    }
    *shown = want.clone();
    let Some(room) = want else {
        return;
    };
    let card = spawn_card(&mut commands, &i18n, &room);
    commands.entity(root).add_child(card);
}

/// The room's card in play.
#[derive(Component)]
pub(super) struct InPlay;

/// The host's room over the world while the options are up, so a guest can
/// still be turned out once the world is open: the room page is gone by then,
/// and a stranger let in by "anyone" does their worst in play.
#[allow(clippy::too_many_arguments)]
pub(super) fn card_in_play(
    showing: Res<crate::ui::options::Showing>,
    way: Res<State<crate::front::Way>>,
    room: Option<Res<Room>>,
    i18n: Res<I18n>,
    cameras: Query<Entity, With<super::MenuCamera>>,
    cards: Query<Entity, With<InPlay>>,
    mut shown: Local<Option<Room>>,
    mut commands: Commands,
) {
    let want = room
        .as_deref()
        .filter(|room| room.hosting && room.open)
        .filter(|_| showing.0 && *way.get() != crate::front::Way::Choosing)
        .cloned();
    if *shown == want && (want.is_none() || !cards.is_empty()) {
        return;
    }
    for card in &cards {
        commands.entity(card).despawn();
    }
    *shown = None;
    let (Some(room), Ok(camera)) = (want, cameras.single()) else {
        return;
    };
    let card = spawn_card(&mut commands, &i18n, &room);
    commands.entity(card).insert((
        InPlay,
        UiTargetCamera(camera),
        GlobalZIndex(theme::OPTIONS_LAYER + 1),
    ));
    *shown = Some(room);
}

fn spawn_card(commands: &mut Commands, i18n: &I18n, room: &Room) -> Entity {
    let card = commands
        .spawn((
            Card,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Percent(4.0),
                top: Val::Px(26.0),
                width: Val::Px(320.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme::INK_DEEP.with_alpha(0.88)),
            BorderColor::all(theme::BRASS_DIM),
        ))
        .id();
    let heading = format!(
        "{} · {}/{}",
        i18n.get(front::ROOM_MEMBERS),
        room.members.len(),
        room.seats
    );
    let mut rows = vec![commands.spawn(heading_text(heading)).id()];
    if !room.open {
        rows.push(
            commands
                .spawn(text(i18n.get(front::ROOM_OPENING), 12.0, theme::STEEL))
                .id(),
        );
    }
    let turns_out = room.hosting && room.open;
    for member in &room.members {
        rows.push(member_row(commands, i18n, room, member, turns_out));
        if room.reporting == Some(member.id) && !room.reported.contains(&member.id) {
            rows.push(reasons_row(commands, i18n, member.id));
        }
    }
    if !room.hosting {
        rows.push(
            commands
                .spawn(text(i18n.get(front::ROOM_WAITING), 12.0, theme::STEEL))
                .id(),
        );
    }
    if room.hosting && room.open {
        rows.push(
            commands
                .spawn((
                    heading_text(i18n.get(front::ROOM_FRIENDS).to_string()),
                    Node {
                        margin: UiRect::top(Val::Px(8.0)),
                        ..default()
                    },
                ))
                .id(),
        );
        if room.friends.is_empty() {
            rows.push(
                commands
                    .spawn(text(i18n.get(front::ROOM_NO_FRIENDS), 12.0, theme::STEEL))
                    .id(),
            );
        }
        for friend in &room.friends {
            rows.push(friend_row(commands, i18n, friend));
        }
    }
    if room.hosting && room.open && !room.banned.is_empty() {
        rows.push(
            commands
                .spawn((
                    heading_text(i18n.get(front::ROOM_BANNED).to_string()),
                    Node {
                        margin: UiRect::top(Val::Px(8.0)),
                        ..default()
                    },
                ))
                .id(),
        );
        for banned in &room.banned {
            let name = commands
                .spawn(title(banned.name.clone(), 14.0, theme::STEEL))
                .id();
            let lift = commands
                .spawn((
                    LetBackIn(banned.id),
                    small_button(i18n.get(front::ROOM_LIFT)),
                ))
                .id();
            rows.push(commands.spawn(row()).add_children(&[name, lift]).id());
        }
    }
    commands.entity(card).add_children(&rows);
    card
}

pub(super) fn heading_text(words: String) -> impl Bundle {
    (
        title(words, 15.0, theme::BRASS),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: theme::SHADOW,
        },
    )
}

pub(super) fn row() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(theme::PLATE_REST),
        BorderColor::all(theme::PLATE_EDGE),
    )
}

fn member_row(
    commands: &mut Commands,
    i18n: &I18n,
    room: &Room,
    member: &Member,
    turns_out: bool,
) -> Entity {
    let mut cells = vec![
        commands
            .spawn(title(member.name.clone(), 14.0, theme::PARCHMENT))
            .id(),
    ];
    let mut buttons = Vec::new();
    if member.host {
        buttons.push(
            commands
                .spawn(text(i18n.get(front::ROOM_HOST), 11.0, theme::BRASS))
                .id(),
        );
    } else if turns_out {
        buttons.extend([Out::Kicked, Out::Barred].map(|out| {
            commands
                .spawn((
                    TurnOut(member.id, out),
                    small_button(i18n.get(out.button())),
                ))
                .id()
        }));
    }
    if reportable(room, member) {
        buttons.push(match room.reported.contains(&member.id) {
            true => commands
                .spawn(text(i18n.get(front::ROOM_REPORTED), 11.0, theme::STEEL))
                .id(),
            false => commands
                .spawn((
                    Reporting(member.id),
                    small_button(i18n.get(front::ROOM_REPORT)),
                ))
                .id(),
        });
    }
    if !buttons.is_empty() {
        let pair = commands
            .spawn(Node {
                column_gap: Val::Px(4.0),
                ..default()
            })
            .add_children(&buttons)
            .id();
        cells.push(pair);
    }
    commands.spawn(row()).add_children(&cells).id()
}

fn reasons_row(commands: &mut Commands, i18n: &I18n, member: u64) -> Entity {
    let buttons = Reason::ALL.map(|reason| {
        commands
            .spawn((
                ReportAs(member, reason),
                small_button(i18n.get(reason.key())),
            ))
            .id()
    });
    commands
        .spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::FlexEnd,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(4.0),
            ..default()
        })
        .add_children(&buttons)
        .id()
}

pub(super) fn small_button(words: &str) -> impl Bundle {
    (
        Pressable,
        Lit,
        Node {
            padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(theme::PLATE_REST),
        BorderColor::all(theme::BRASS_DIM),
        children![text(words, 11.0, theme::BRASS)],
    )
}

fn friend_row(commands: &mut Commands, i18n: &I18n, friend: &Friend) -> Entity {
    let ask = match friend.asked {
        true => commands
            .spawn(text(i18n.get(front::ROOM_ASKED), 11.0, theme::STEEL))
            .id(),
        false => commands
            .spawn((Ask(friend.id), small_button(i18n.get(front::ROOM_ASK))))
            .id(),
    };
    let name = commands
        .spawn(title(friend.name.clone(), 14.0, theme::PARCHMENT))
        .id();
    commands.spawn(row()).add_children(&[name, ask]).id()
}

pub(super) fn ask(
    asks: Query<(&Pointed, &Ask), Changed<Pointed>>,
    turns: Query<(&Pointed, &TurnOut), Changed<Pointed>>,
    lifts: Query<(&Pointed, &LetBackIn), Changed<Pointed>>,
    reports: Query<(&Pointed, &Reporting), Changed<Pointed>>,
    reasons: Query<(&Pointed, &ReportAs), Changed<Pointed>>,
    mut asked: MessageWriter<RoomAsked>,
) {
    for (pointed, report) in &reports {
        if *pointed == Pointed::Pressed {
            asked.write(RoomAsked::Report(report.0));
        }
    }
    for (pointed, reason) in &reasons {
        if *pointed == Pointed::Pressed {
            asked.write(RoomAsked::ReportAs(reason.0, reason.1));
        }
    }
    for (pointed, lift) in &lifts {
        if *pointed == Pointed::Pressed {
            asked.write(RoomAsked::LetBackIn(lift.0));
        }
    }
    for (pointed, ask) in &asks {
        if *pointed == Pointed::Pressed {
            asked.write(RoomAsked::InviteFriend(ask.0));
        }
    }
    for (pointed, turn) in &turns {
        if *pointed == Pointed::Pressed {
            asked.write(RoomAsked::TurnOut(turn.0, turn.1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_reports_guests_and_a_guest_the_host() {
        let host = Member {
            id: 1,
            name: "alice".to_string(),
            host: true,
        };
        let guest = Member {
            id: 2,
            name: "bob".to_string(),
            host: false,
        };
        let hosting = Room {
            open: true,
            ..Room::hosted()
        };
        assert!(reportable(&hosting, &guest));
        assert!(!reportable(&hosting, &host));
        assert!(
            !reportable(&Room::hosted(), &guest),
            "not before the lobby opens"
        );

        let joined = Room::joined();
        assert!(reportable(&joined, &host));
        assert!(!reportable(&joined, &guest));
    }

    #[test]
    fn every_reason_is_a_word_the_door_takes() {
        let words: Vec<_> = Reason::ALL.iter().map(|reason| reason.word()).collect();
        assert_eq!(
            words,
            ["cheating", "harassment", "griefing", "name", "other"]
        );
    }

    #[test]
    fn who_goes_round_and_reads_back_from_its_word() {
        let mut who = Who::Friends;
        for _ in 0..3 {
            assert_eq!(Who::from_word(who.word()), who);
            who = who.next();
        }
        assert_eq!(who, Who::Friends);
        assert_eq!(Who::from_word("anything else"), Who::Friends);
    }

    #[test]
    fn a_kicked_guest_is_sent_off_once_and_a_barred_one_always() {
        const ME: u64 = 76_561_197_960_287_931;
        let kicked = listed_out("", ME, Out::Kicked);
        assert_eq!(turned_out(ME, &kicked, "", ""), Some(Out::Kicked));
        assert_eq!(
            turned_out(ME + 1, &kicked, "", ""),
            None,
            "only who was named"
        );
        assert_eq!(
            turned_out(ME, &kicked, &kicked, ""),
            None,
            "coming back after a kick is allowed"
        );
        let again = listed_out(&kicked, ME, Out::Kicked);
        assert_ne!(again, kicked);
        assert_eq!(turned_out(ME, &again, &kicked, ""), Some(Out::Kicked));
        let barred = listed_out("", ME, Out::Barred);
        assert_eq!(turned_out(ME, &again, &again, &barred), Some(Out::Barred));
        assert_eq!(listed_out(&barred, ME, Out::Barred), barred, "listed once");
        let lifted = unlisted(&listed_out(&barred, 7, Out::Barred), ME);
        assert_eq!(lifted, "7");
        assert_eq!(turned_out(ME, &again, &again, &lifted), None);
    }

    #[test]
    fn seats_go_round_between_the_fewest_and_the_most() {
        assert_eq!(more_seats(2), 3);
        assert_eq!(more_seats(MOST_SEATS - 1), MOST_SEATS);
        assert_eq!(more_seats(MOST_SEATS), FEWEST_SEATS);
    }
}
