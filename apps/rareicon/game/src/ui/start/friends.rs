//! Rooms friends are in, under the front menu's list. `net::lobby` fills
//! [`FriendsRooms`] from Steam and joins one as it would an invite; a build
//! without Steam has none, and shows nothing.

#![cfg_attr(not(feature = "steam"), allow(dead_code))]

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::room::{RoomAsked, heading_text, row, small_button};
use super::{Leaving, Menu, MenuRoot, Page, Panel, Room, text, title};
use crate::i18n::keys::front;
use crate::ui::pointed::Pointed;
use crate::ui::theme;

/// A friend's lobby, from its data alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendsRoom {
    pub lobby: u64,
    /// The friends in it, by name.
    pub friends: Vec<String>,
    pub seats: u32,
    pub started: bool,
    /// Its land is one this game can stand on.
    pub joinable: bool,
}

/// The rooms Steam has told of since the menu last looked.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct FriendsRooms(pub Vec<FriendsRoom>);

impl FriendsRooms {
    /// `room` in place of what was said of its lobby before; joinable rooms
    /// first, then by the first friend's name.
    pub fn told(&mut self, room: FriendsRoom) {
        self.0.retain(|kept| kept.lobby != room.lobby);
        self.0.push(room);
        self.0.sort_by_key(|room| {
            (
                !room.joinable,
                room.friends.first().map(|name| name.to_lowercase()),
            )
        });
    }
}

#[derive(Component)]
pub(super) struct Shelf;

#[derive(Component)]
pub(super) struct Join(u64);

#[derive(Component)]
pub(super) struct LookAgain;

/// Under the front page's list while any friend has a room, made again when
/// Steam says something new of one.
#[allow(clippy::too_many_arguments)]
pub(super) fn shelf(
    menu: Res<Menu>,
    rooms: Res<FriendsRooms>,
    room: Option<Res<Room>>,
    i18n: Res<I18n>,
    panels: Query<Entity, With<Panel>>,
    roots: Query<(), (With<MenuRoot>, Without<Leaving>)>,
    shelves: Query<Entity, With<Shelf>>,
    mut shown: Local<Option<FriendsRooms>>,
    mut commands: Commands,
) {
    let want =
        (menu.page == Page::Front && room.is_none() && !rooms.0.is_empty()).then(|| rooms.clone());
    let (Ok(panel), false) = (panels.single(), roots.is_empty()) else {
        *shown = None;
        return;
    };
    if *shown == want && (want.is_none() || !shelves.is_empty()) {
        return;
    }
    for shelf in &shelves {
        commands.entity(shelf).despawn();
    }
    *shown = want.clone();
    let Some(rooms) = want else {
        return;
    };
    let shelf = spawn_shelf(&mut commands, &i18n, &rooms);
    // Under the list, above the hint and the steering line.
    commands.entity(panel).insert_children(2, &[shelf]);
}

fn spawn_shelf(commands: &mut Commands, i18n: &I18n, rooms: &FriendsRooms) -> Entity {
    let again = commands
        .spawn((
            LookAgain,
            small_button(i18n.get(front::FRIENDS_ROOMS_AGAIN)),
        ))
        .id();
    let heading = commands
        .spawn(heading_text(i18n.get(front::FRIENDS_ROOMS).to_string()))
        .id();
    let mut rows = vec![
        commands
            .spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            })
            .add_children(&[heading, again])
            .id(),
    ];
    for room in &rooms.0 {
        rows.push(room_row(commands, i18n, room));
    }
    commands
        .spawn((
            Shelf,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                margin: UiRect::top(Val::Px(10.0)),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme::INK_DEEP.with_alpha(0.88)),
            BorderColor::all(theme::BRASS_DIM),
        ))
        .add_children(&rows)
        .id()
}

fn room_row(commands: &mut Commands, i18n: &I18n, room: &FriendsRoom) -> Entity {
    let ink = match room.joinable {
        true => theme::PARCHMENT,
        false => theme::STEEL,
    };
    let note = match (room.joinable, room.started) {
        (false, _) => i18n.get(front::FRIENDS_ROOMS_ELSEWHERE).to_string(),
        (true, true) => i18n.get(front::FRIENDS_ROOMS_PLAYING).to_string(),
        (true, false) => i18n.fmt(front::FRIENDS_ROOMS_GATHERING, &[("seats", &room.seats)]),
    };
    let words = commands
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|words| {
            words.spawn(title(room.friends.join(", "), 14.0, ink));
            words.spawn(text(note, 11.0, theme::STEEL));
        })
        .id();
    let mut cells = vec![words];
    if room.joinable {
        cells.push(
            commands
                .spawn((
                    Join(room.lobby),
                    small_button(i18n.get(front::FRIENDS_ROOMS_JOIN)),
                ))
                .id(),
        );
    }
    commands.spawn(row()).add_children(&cells).id()
}

pub(super) fn ask(
    joins: Query<(&Pointed, &Join), Changed<Pointed>>,
    again: Query<&Pointed, (With<LookAgain>, Changed<Pointed>)>,
    mut asked: MessageWriter<RoomAsked>,
) {
    for (pointed, join) in &joins {
        if *pointed == Pointed::Pressed {
            asked.write(RoomAsked::JoinFriend(join.0));
        }
    }
    if again.iter().any(|pointed| *pointed == Pointed::Pressed) {
        asked.write(RoomAsked::LookForFriends);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(lobby: u64, friend: &str, joinable: bool) -> FriendsRoom {
        FriendsRoom {
            lobby,
            friends: vec![friend.to_string()],
            seats: 8,
            started: false,
            joinable,
        }
    }

    #[test]
    fn a_lobby_told_again_is_listed_once_and_joinable_rooms_come_first() {
        let mut rooms = FriendsRooms::default();
        rooms.told(room(1, "zed", true));
        rooms.told(room(2, "amy", false));
        rooms.told(room(3, "Bea", true));
        rooms.told(FriendsRoom {
            started: true,
            ..room(1, "zed", true)
        });
        let lobbies: Vec<u64> = rooms.0.iter().map(|room| room.lobby).collect();
        assert_eq!(lobbies, [3, 1, 2]);
        assert!(rooms.0[1].started);
    }

    fn joins(app: &mut App) -> Vec<(Entity, u64)> {
        let world = app.world_mut();
        let mut joins = world.query::<(Entity, &Join)>();
        joins.iter(world).map(|(at, join)| (at, join.0)).collect()
    }

    fn asked(app: &mut App) -> Vec<RoomAsked> {
        let mut messages = app.world_mut().resource_mut::<Messages<RoomAsked>>();
        let read: Vec<RoomAsked> = messages.drain().collect();
        read
    }

    #[test]
    fn a_friend_s_room_hangs_under_the_front_page_and_is_joined_from_there() {
        let mut app = super::super::tests::menu();
        app.update();
        assert!(joins(&mut app).is_empty(), "nothing shown with no rooms");

        let mut rooms = app.world_mut().resource_mut::<FriendsRooms>();
        rooms.told(room(7, "amy", true));
        rooms.told(room(9, "bea", false));
        app.update();
        let shown = joins(&mut app);
        assert_eq!(
            shown.iter().map(|(_, lobby)| *lobby).collect::<Vec<_>>(),
            [7],
            "a room on other land has no join"
        );

        app.world_mut()
            .entity_mut(shown[0].0)
            .insert(Pointed::Pressed);
        app.update();
        assert_eq!(asked(&mut app), [RoomAsked::JoinFriend(7)]);

        app.world_mut().resource_mut::<Menu>().turn_to(Page::Modes);
        app.update();
        assert!(joins(&mut app).is_empty(), "only on the front page");
    }
}
