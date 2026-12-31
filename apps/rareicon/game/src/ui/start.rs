//! The start menu: how to play, over the place play opens on. Raised only when
//! nothing decided already -- see `front` -- and drawn, with the options, by a
//! camera of its own while play's interface is put away (`flyover`).

use bevy::camera::visibility::RenderLayers;
use bevy::input::InputSystems;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::picking_backend::UiPickingCamera;
use kbve_i18n::I18n;

use super::options::Showing;
use super::pointed::{Pointed, Pressable};
use super::theme;
use crate::front::{Adventure, Offer, SteamUp, WarSetup, WarSim, Way};
use crate::i18n::keys::front;
use crate::world::ready::{Preparing, Uncovered};

mod friends;
mod news;
pub mod room;
mod war;
mod worlds;

#[cfg_attr(not(feature = "steam"), allow(unused_imports))]
pub use friends::{FriendsRoom, FriendsRooms};
#[cfg_attr(not(feature = "steam"), allow(unused_imports))]
pub use room::{Room, RoomAsked};

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Modes,
    Options,
    Credits,
    Quit,
    Alone,
    Realm,
    Lobby,
    War,
    /// War Sim's page: the war, set up as it stands.
    WarBegin,
    WarSky,
    WarHour,
    Museum,
    /// Solo as the eight-way adventurer, with no party: the artist's view.
    Adventure,
    Back,
    /// The world played last, on a build that keeps them.
    Continue,
    NewWorld,
    /// A slot to start a new world in.
    World(usize),
    Start,
    Invite,
    Who,
    Seats,
    LeaveRoom,
}

/// Which list the menu is showing.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    #[default]
    Front,
    Modes,
    /// Who made the game, read and left: only the way back is a line.
    Credits,
    /// Solo, where a world is kept: the last one, or a new one.
    Worlds,
    /// Where a new world goes.
    Slots,
    /// A Steam lobby this machine hosts, before its world opens.
    Room,
    /// Someone else's, waiting on them.
    #[cfg_attr(not(feature = "steam"), allow(dead_code))]
    Seat,
    /// What the war is fought under, before it is hosted.
    War,
}

impl Choice {
    fn words(self) -> (&'static str, Option<&'static str>) {
        match self {
            Choice::Modes => (front::MODES, Some(front::MODES_NOTE)),
            Choice::Options => (front::OPTIONS, None),
            Choice::Credits => (front::CREDITS, Some(front::CREDITS_NOTE)),
            Choice::Quit => (front::QUIT, None),
            Choice::Alone => (front::ALONE, Some(front::ALONE_NOTE)),
            Choice::Realm => (front::REALM, Some(front::REALM_NOTE)),
            Choice::Lobby => (front::LOBBY, Some(front::LOBBY_NOTE)),
            Choice::War => (front::WAR, Some(front::WAR_NOTE)),
            Choice::WarBegin => (front::WAR_BEGIN, Some(front::WAR_BEGIN_NOTE)),
            Choice::WarSky => (front::WAR_SKY, Some(front::WAR_SKY_FORECAST)),
            Choice::WarHour => (front::WAR_HOUR, Some(front::WAR_HOUR_ANY)),
            Choice::Museum => (front::MUSEUM, Some(front::MUSEUM_NOTE)),
            Choice::Adventure => (front::ADVENTURE, Some(front::ADVENTURE_NOTE)),
            Choice::Back => (front::BACK, None),
            Choice::Continue => (front::CONTINUE, Some(front::CONTINUE_NOTE)),
            Choice::NewWorld => (front::NEW_WORLD, Some(front::NEW_WORLD_NOTE)),
            Choice::World(_) => (front::WORLD, Some(front::SLOT_EMPTY)),
            Choice::Start => (front::ROOM_START, Some(front::ROOM_START_NOTE)),
            Choice::Invite => (front::ROOM_INVITE, Some(front::ROOM_INVITE_NOTE)),
            Choice::Who => (front::ROOM_WHO, Some(front::ROOM_WHO_FRIENDS)),
            Choice::Seats => (front::ROOM_SEATS, Some(front::ROOM_SEATS_NOTE)),
            Choice::LeaveRoom => (front::ROOM_LEAVE, None),
        }
    }
}

/// In order, each with whether it can be pressed. War Sim needs a world hosted
/// here; it is listed where there is none so a player knows of it.
pub fn listed(offer: Offer, page: Page) -> Vec<(Choice, bool)> {
    let mut listed = Vec::new();
    match page {
        Page::Front => {
            listed.push((Choice::Modes, true));
            listed.push((Choice::Options, true));
            listed.push((Choice::Credits, true));
            if cfg!(not(target_arch = "wasm32")) {
                listed.push((Choice::Quit, true));
            }
        }
        Page::Modes => {
            if offer.alone {
                listed.push((Choice::Alone, true));
            }
            if offer.realm {
                listed.push((Choice::Realm, true));
            }
            if offer.lobby {
                listed.push((Choice::Lobby, true));
            }
            listed.push((Choice::War, offer.alone));
            listed.push((Choice::Museum, true));
            listed.push((Choice::Adventure, offer.alone));
            listed.push((Choice::Back, true));
        }
        Page::Room => {
            for choice in [
                Choice::Start,
                Choice::Invite,
                Choice::Who,
                Choice::Seats,
                Choice::LeaveRoom,
            ] {
                listed.push((choice, true));
            }
        }
        Page::Credits => listed.push((Choice::Back, true)),
        Page::Worlds => {
            listed.push((Choice::Continue, true));
            listed.push((Choice::NewWorld, true));
            listed.push((Choice::Back, true));
        }
        Page::Slots => {
            for at in 0..worlds::SLOTS {
                listed.push((Choice::World(at), true));
            }
            listed.push((Choice::Back, true));
        }
        Page::Seat => listed.push((Choice::LeaveRoom, true)),
        Page::War => {
            for choice in [
                Choice::WarBegin,
                Choice::WarSky,
                Choice::WarHour,
                Choice::Back,
            ] {
                listed.push((choice, true));
            }
        }
    }
    listed
}

fn first_open(listed: &[(Choice, bool)]) -> usize {
    listed.iter().position(|(_, open)| *open).unwrap_or(0)
}

/// What this build lists. `RAREICON_MENU_LOBBY=1` lists Steam's lobby in a
/// build without Steam, for a picture of it: a Steam build run outside Steam
/// relaunches through it.
fn offered() -> Offer {
    let mut offer = Offer::BUILT;
    if cfg!(not(target_arch = "wasm32")) && crate::dev::asked("menu_lobby").is_some() {
        offer.lobby = true;
    }
    offer
}

/// The camera the menu and the options are drawn by: over the world, on a
/// layer nothing else is on, and on only while one of them is up.
#[derive(Component)]
pub struct MenuCamera;

const MENU_ONLY: usize = 30;

/// A pressable piece that lights while the pointer is on it.
#[derive(Component, Debug, Default)]
pub struct Lit;

/// What has the keyboard, what was asked for this frame, and a word to say
/// under the list for a moment.
#[derive(Resource, Debug, Default)]
pub struct Menu {
    pub focus: usize,
    pub page: Page,
    asked: Option<Choice>,
    hint: Option<(&'static str, f32)>,
    /// A slot holding a world, pressed once: the next press empties it.
    overwrite: Option<usize>,
}

impl Menu {
    /// The line the keyboard is on.
    pub fn focused(&self) -> Option<Choice> {
        listed(offered(), self.page)
            .get(self.focus)
            .map(|(choice, _)| *choice)
    }

    pub fn turn_to(&mut self, page: Page) {
        self.page = page;
        self.focus = first_open(&listed(offered(), page));
        self.hint = None;
        self.overwrite = None;
    }

    /// Said under the list for a moment, from anywhere.
    pub fn say(&mut self, key: &'static str, now: f32) {
        self.hint = Some((key, now + HINT_FOR));
    }

    /// The way `choice` is taken as Enter takes it, for `dev::menu`'s runs.
    pub fn ask(&mut self, choice: Choice) {
        for page in [Page::Front, Page::Modes, Page::War] {
            if let Some(at) = listed(offered(), page)
                .iter()
                .position(|(listed, _)| *listed == choice)
            {
                self.page = page;
                self.focus = at;
                self.asked = Some(choice);
                return;
            }
        }
    }
}

/// Seconds a hint stays.
const HINT_FOR: f32 = 4.0;

/// Seconds the menu takes to slide away once a way is chosen.
const LEAVE: f32 = 0.45;

#[derive(Component)]
struct MenuRoot;

#[derive(Component)]
struct Panel;

/// Holds the slots, and the page they were made for.
#[derive(Component)]
struct Listing(Page);

#[derive(Component)]
struct Slot {
    at: usize,
    open: bool,
    primary: bool,
}

#[derive(Component)]
struct FocusBar(usize);

#[derive(Component)]
struct Called(usize);

#[derive(Component)]
struct Hint;

/// The line at the foot that says how the page is worked.
#[derive(Component)]
struct Steering;

/// The credits, scrolled by the keys and the wheel since its only line is the
/// way out.
#[derive(Component)]
struct Roll;

/// Logical pixels a wheel line moves the roll; a key moves it two, and
/// repeats as the system repeats it, since `options::hush` releases every
/// key under the menu each frame and none is ever seen held.
const ROLL_LINE: f32 = 32.0;

#[derive(Component)]
struct Leaving(f32);

/// The thin line at the foot, under the menu, that says how the world under it is coming.
#[derive(Component)]
struct Loading;

#[derive(Component)]
struct LoadingWords;

#[derive(Component)]
struct LoadingFill;

pub struct StartPlugin;

impl Plugin for StartPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Menu>()
            .init_resource::<WarSetup>()
            .init_resource::<worlds::Kept>()
            .init_resource::<news::News>()
            .init_resource::<FriendsRooms>()
            .add_message::<RoomAsked>()
            .add_message::<MouseWheel>()
            .add_systems(Startup, spawn_camera)
            // Once its camera is up, whichever of the two is made first.
            // A page chooses on its own menu, raised again by `page::tell`.
            .add_systems(
                Update,
                raise.run_if(in_state(Way::Choosing).and_then(|| Offer::BUILT.menu)),
            )
            .add_systems(
                PreUpdate,
                (steer, roll)
                    .after(InputSystems)
                    .after(super::options::escape)
                    .before(super::options::hush)
                    .run_if(in_state(Way::Choosing)),
            )
            .add_systems(
                Update,
                (
                    // Turned first, so a choice asked of the other page finds
                    // its slot.
                    (turn, choose, paint)
                        .chain()
                        .run_if(in_state(Way::Choosing)),
                    super::fit_ui_to_window.run_if(in_state(Way::Choosing)),
                    dismiss,
                    leave,
                    load,
                    (news::list, news::fold, news::follow, news::hide),
                    (room::card, room::card_in_play, room::settings, room::ask),
                    (friends::shelf, friends::ask),
                    war::settings,
                    worlds::notes,
                    wake_the_camera,
                    light,
                ),
            );
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        MenuCamera,
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            is_active: false,
            ..default()
        },
        RenderLayers::layer(MENU_ONLY),
        UiPickingCamera,
        // As every other camera here: a multisampled one keeps a target of
        // its own, and what it drew over the world came out near black.
        Msaa::Off,
    ));
}

/// On while anything it draws is up, so a game with the options shut pays
/// for no second pass.
fn wake_the_camera(
    showing: Res<Showing>,
    roots: Query<(), Or<(With<MenuRoot>, With<Loading>)>>,
    mut cameras: Query<&mut Camera, With<MenuCamera>>,
) {
    let wanted = showing.0 || !roots.is_empty();
    for mut camera in &mut cameras {
        if camera.is_active != wanted {
            camera.is_active = wanted;
        }
    }
}

fn text(words: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        Text::new(words.into()),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(colour),
    )
}

fn title(words: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        Text::new(words.into()),
        theme::display(size),
        TextColor(colour),
    )
}

fn raise(
    mut commands: Commands,
    i18n: Res<I18n>,
    cameras: Query<Entity, With<MenuCamera>>,
    news: Res<news::News>,
    roots: Query<(), With<MenuRoot>>,
    lines: Query<(), With<Loading>>,
    mut menu: ResMut<Menu>,
    mut asked: Local<bool>,
) {
    // Raised again whenever play is left for it.
    if !roots.is_empty() {
        return;
    }
    let Ok(camera) = cameras.single() else {
        return;
    };
    if !std::mem::replace(&mut *asked, true) {
        news::ask(&news);
    }
    // The hint is kept: play left for a reason -- a friend's world that closed
    // -- says so as it goes, before there is a menu to say it on.
    *menu = Menu {
        focus: first_open(&listed(offered(), Page::Front)),
        hint: menu.hint,
        ..default()
    };

    let root = commands
        .spawn((
            MenuRoot,
            UiTargetCamera(camera),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(theme::MENU_LAYER),
            Pickable::default(),
        ))
        .id();

    let shading = shade(&mut commands);
    commands.entity(root).add_child(shading);

    let panel = commands
        .spawn((
            Panel,
            Node {
                width: Val::Px(360.0),
                margin: UiRect::left(Val::Percent(7.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    commands.entity(root).add_child(panel);

    let mark = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                margin: UiRect::bottom(Val::Px(14.0)),
                ..default()
            },
            children![
                (
                    (
                        Text::new(i18n.get(front::TITLE).to_uppercase()),
                        TextFont {
                            weight: FontWeight::BOLD,
                            ..theme::display(56.0)
                        },
                        TextColor(theme::BRASS),
                    ),
                    TextShadow {
                        offset: Vec2::splat(3.0),
                        color: theme::SHADOW,
                    },
                ),
                (
                    text(i18n.get(front::TAGLINE), 13.0, theme::STEEL),
                    TextShadow {
                        offset: Vec2::splat(1.0),
                        color: theme::SHADOW,
                    },
                ),
                (
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(2.0),
                        margin: UiRect::top(Val::Px(10.0)),
                        ..default()
                    },
                    BackgroundGradient::from(LinearGradient::to_right(vec![
                        ColorStop::percent(theme::BRASS, 0.0),
                        ColorStop::percent(theme::BRASS_DIM, 60.0),
                        ColorStop::percent(Color::NONE, 100.0),
                    ])),
                ),
            ],
        ))
        .id();
    commands.entity(panel).add_child(mark);

    let listing = commands
        .spawn((
            Listing(Page::Front),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    commands.entity(panel).add_child(listing);
    fill(&mut commands, &i18n, listing, Page::Front);

    let hint = commands
        .spawn((
            Hint,
            text("", 12.0, theme::PARCHMENT),
            Node {
                min_height: Val::Px(18.0),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
            TextShadow {
                offset: Vec2::splat(1.0),
                color: theme::SHADOW,
            },
        ))
        .id();
    let steer = commands
        .spawn((
            Steering,
            text(i18n.get(front::STEER), 11.0, theme::STEEL),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: theme::SHADOW,
            },
        ))
        .id();
    commands.entity(panel).add_children(&[hint, steer]);

    if !lines.is_empty() {
        return;
    }
    commands.spawn((
        Loading,
        UiTargetCamera(camera),
        Node {
            position_type: PositionType::Absolute,
            // Under the menu, not the right corner: the almanac lives there.
            left: Val::Percent(7.0),
            bottom: Val::Px(26.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            row_gap: Val::Px(6.0),
            ..default()
        },
        GlobalZIndex(theme::MENU_LAYER),
        children![
            (
                LoadingWords,
                text(i18n.get(front::PREPARING), 12.0, theme::PARCHMENT),
                TextShadow {
                    offset: Vec2::splat(1.0),
                    color: theme::SHADOW,
                },
            ),
            (
                Node {
                    width: Val::Px(220.0),
                    height: Val::Px(2.0),
                    ..default()
                },
                BackgroundColor(theme::PLATE_EDGE),
                children![(
                    LoadingFill,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(theme::BRASS),
                )],
            ),
        ],
    ));
}

/// One strip of the shade behind the words, with its alpha when fully shown.
#[derive(Component)]
struct Strip(f32);

/// Strips across the shade: fine enough that no step between two shows.
const STRIPS: usize = 128;

/// Dark behind the words and gone well before the middle of the screen,
/// easing out rather than ramping, which reads as a band where it stops.
/// Drawn as strips: bevy's gradient stepped its alpha at the last stop.
fn shade(commands: &mut Commands) -> Entity {
    let shade = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(72.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            ..default()
        })
        .id();
    for n in 0..STRIPS {
        let across = n as f32 / (STRIPS - 1) as f32;
        // Partial alpha over the world reads far lighter than asked, so the
        // fall-off is held up late and lets go steeply.
        let alpha = (1.0 - crate::flyover::ease((across - 0.4) / 0.5)).powf(0.4);
        let strip = commands
            .spawn((
                Strip(alpha),
                Node {
                    flex_grow: 1.0,
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.03, 0.025, 0.045, alpha)),
            ))
            .id();
        commands.entity(shade).add_child(strip);
    }
    shade
}

fn fill(commands: &mut Commands, i18n: &I18n, listing: Entity, page: Page) {
    if page == Page::Credits {
        let roll = spawn_roll(commands, i18n);
        commands.entity(listing).add_child(roll);
    }
    let listed = listed(offered(), page);
    let primary = first_open(&listed);
    for (at, (choice, open)) in listed.into_iter().enumerate() {
        let slot = spawn_choice(commands, i18n, choice, at, open, at == primary);
        commands.entity(listing).add_child(slot);
    }
}

fn spawn_roll(commands: &mut Commands, i18n: &I18n) -> Entity {
    let roll = commands
        .spawn((
            Roll,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(16.0),
                max_height: Val::Vh(52.0),
                padding: UiRect::new(Val::Px(2.0), Val::Px(10.0), Val::Px(4.0), Val::Px(4.0)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::DEFAULT,
        ))
        .id();
    let shadow = TextShadow {
        offset: Vec2::splat(1.0),
        color: theme::SHADOW,
    };
    for (kind, credits) in crate::credits::shown() {
        let group = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(10.0),
                    ..default()
                },
                children![(
                    title(i18n.get(kind.heading()).to_uppercase(), 13.0, theme::BRASS),
                    shadow,
                )],
            ))
            .id();
        for credit in credits {
            let mut lines = commands.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            });
            lines.with_children(|lines| {
                lines.spawn((title(credit.work, 16.0, theme::PARCHMENT), shadow));
                let said = [
                    (credit.author, theme::PARCHMENT),
                    (Some(credit.licence), theme::STEEL),
                    (credit.note, theme::STEEL),
                    (credit.url, theme::BRASS_DIM),
                ];
                for (words, colour) in said {
                    if let Some(words) = words {
                        lines.spawn((text(words, 11.0, colour), shadow));
                    }
                }
            });
            let lines = lines.id();
            commands.entity(group).add_child(lines);
        }
        commands.entity(roll).add_child(group);
    }
    roll
}

/// The wheel anywhere, or W S and the arrows, move the credits. Clamped here
/// as well as by layout so a long scroll past the end does not have to be
/// scrolled back before the roll moves again.
fn roll(
    keys: Res<ButtonInput<KeyCode>>,
    showing: Res<Showing>,
    mut wheel: MessageReader<MouseWheel>,
    mut rolls: Query<(&mut ScrollPosition, &ComputedNode), With<Roll>>,
) {
    let mut by: f32 = wheel
        .read()
        .map(|turned| match turned.unit {
            MouseScrollUnit::Line => -turned.y * ROLL_LINE,
            MouseScrollUnit::Pixel => -turned.y,
        })
        .sum();
    if showing.0 {
        return;
    }
    let up = keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::KeyW]);
    let down = keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::KeyS]);
    if up != down {
        by += if up { -2.0 } else { 2.0 } * ROLL_LINE;
    }
    if keys.just_pressed(KeyCode::PageUp) {
        by -= ROLL_LINE * 8.0;
    }
    if keys.just_pressed(KeyCode::PageDown) {
        by += ROLL_LINE * 8.0;
    }
    if by == 0.0 {
        return;
    }
    for (mut at, node) in &mut rolls {
        let most = ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0);
        let to = (at.0.y + by).clamp(0.0, most);
        if at.0.y != to {
            at.0.y = to;
        }
    }
}

fn turn(
    menu: Res<Menu>,
    i18n: Res<I18n>,
    mut listings: Query<(Entity, &mut Listing)>,
    mut commands: Commands,
) {
    for (entity, mut listing) in &mut listings {
        if listing.0 != menu.page {
            listing.0 = menu.page;
            commands.entity(entity).despawn_related::<Children>();
            fill(&mut commands, &i18n, entity, menu.page);
        }
    }
}

fn spawn_choice(
    commands: &mut Commands,
    i18n: &I18n,
    choice: Choice,
    at: usize,
    open: bool,
    primary: bool,
) -> Entity {
    let (name, note) = choice.words();
    let tall = note.is_some();
    let mut words = commands.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(3.0),
        flex_grow: 1.0,
        ..default()
    });
    let name = match choice {
        Choice::World(at) => worlds::name(i18n, at),
        _ => i18n.get(name).to_string(),
    };
    words.with_child((Called(at), title(name, 19.0, theme::PARCHMENT)));
    if let Some(note) = note {
        let setting = match choice {
            Choice::Who => Some(room::Setting::Who),
            Choice::Seats => Some(room::Setting::Seats),
            _ => None,
        };
        let war_setting = match choice {
            Choice::WarSky => Some(war::Setting::Sky),
            Choice::WarHour => Some(war::Setting::Hour),
            _ => None,
        };
        let noted = match choice {
            Choice::Continue => Some(worlds::Noted::Last),
            Choice::World(at) => Some(worlds::Noted::Slot(at)),
            _ => None,
        };
        words.with_children(|words| {
            let mut note = words.spawn(text(i18n.get(note), 12.0, theme::STEEL));
            if let Some(setting) = setting {
                note.insert(setting);
            }
            if let Some(setting) = war_setting {
                note.insert(setting);
            }
            if let Some(noted) = noted {
                note.insert(noted);
            }
        });
    }
    let words = words.id();

    let bar = commands
        .spawn((
            FocusBar(at),
            Node {
                width: Val::Px(3.0),
                align_self: AlignSelf::Stretch,
                margin: UiRect::right(Val::Px(12.0)),
                border_radius: BorderRadius::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .id();

    let mut slot = commands.spawn((
        choice,
        Slot { at, open, primary },
        Pressable,
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(if tall { 58.0 } else { 40.0 }),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            padding: UiRect::new(Val::Px(10.0), Val::Px(14.0), Val::Px(8.0), Val::Px(8.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(theme::PLATE_REST),
        BorderColor::all(theme::PLATE_EDGE),
    ));
    slot.add_children(&[bar, words]);
    if !open {
        slot.with_child((
            Node {
                flex_shrink: 0.0,
                margin: UiRect::left(Val::Px(10.0)),
                padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(2.0)),
                ..default()
            },
            BorderColor::all(theme::BRASS_DIM),
            children![(
                text(i18n.get(front::SOON), 10.0, theme::BRASS),
                TextLayout::no_wrap(),
            )],
        ));
    }
    slot.id()
}

/// Up and down move the focus, wrapping; Enter or Space takes it; Escape goes
/// back a page. Read before the keys are released from the world under the menu.
fn steer(
    keys: Res<ButtonInput<KeyCode>>,
    showing: Res<Showing>,
    leaving: Query<(), With<Leaving>>,
    slots: Query<&Slot>,
    mut menu: ResMut<Menu>,
    mut room: MessageWriter<RoomAsked>,
) {
    if showing.0 || !leaving.is_empty() {
        return;
    }
    if slots.is_empty() {
        return;
    }
    if room::on_a_room_page(&menu) && keys.just_pressed(KeyCode::Escape) {
        room.write(RoomAsked::Leave);
        return;
    }
    if menu.page != Page::Front && keys.just_pressed(KeyCode::Escape) {
        menu.turn_to(Page::Front);
        return;
    }
    let up = keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::KeyW]);
    let down = keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::KeyS]);
    if up != down {
        let count = listed(offered(), menu.page).len();
        menu.focus = match up {
            true => (menu.focus + count - 1) % count,
            false => (menu.focus + 1) % count,
        };
    }
    if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) {
        menu.asked = menu.focused();
    }
}

fn choose(
    time: Res<Time<Real>>,
    slots: Query<(&Pointed, &Slot, &Choice)>,
    pointed: Query<(), (With<Slot>, Changed<Pointed>)>,
    roots: Query<Entity, (With<MenuRoot>, Without<Leaving>)>,
    mut menu: ResMut<Menu>,
    mut showing: ResMut<Showing>,
    mut next: ResMut<NextState<Way>>,
    mut quit: MessageWriter<AppExit>,
    mut room: MessageWriter<RoomAsked>,
    steam: Option<Res<SteamUp>>,
    mut setup: ResMut<WarSetup>,
    mut worlds: worlds::Worlds,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    if menu.hint.is_some_and(|(_, until)| now >= until) {
        menu.hint = None;
    }
    if showing.0 || roots.is_empty() {
        menu.asked = None;
        return;
    }
    let mut asked = menu.asked.take();
    if !pointed.is_empty() {
        for (pointed, slot, choice) in &slots {
            match pointed {
                Pointed::Hovered if menu.focus != slot.at => menu.focus = slot.at,
                Pointed::Pressed => {
                    menu.focus = slot.at;
                    asked = Some(*choice);
                }
                _ => {}
            }
        }
    }
    let Some(asked) = asked else {
        return;
    };
    // Not up yet when asked of the page that is about to turn.
    let Some((_, slot, choice)) = slots.iter().find(|(_, _, choice)| **choice == asked) else {
        menu.asked = Some(asked);
        return;
    };
    if !slot.open {
        menu.say(front::WAR_HINT, now);
        return;
    }
    // Where a world played alone is started, and whether emptied first.
    let mut begin = None;
    match choice {
        Choice::Alone if offered().saves => {
            worlds.look();
            // With nothing to continue, a first world needs no choosing.
            match worlds.kept.any() {
                true => menu.turn_to(Page::Worlds),
                false => begin = Some((worlds.first_free(), false)),
            }
        }
        Choice::Alone => next.set(Way::Alone),
        Choice::Continue => begin = Some((worlds.kept.last().unwrap_or(0), false)),
        Choice::NewWorld => menu.turn_to(Page::Slots),
        Choice::World(at) if worlds.kept.0[*at].is_some() && menu.overwrite != Some(*at) => {
            menu.overwrite = Some(*at);
            menu.say(front::SLOT_OVERWRITE, now);
        }
        Choice::World(at) => begin = Some((*at, worlds.kept.0[*at].is_some())),
        Choice::Back if menu.page == Page::Worlds => menu.turn_to(Page::Modes),
        Choice::Back if menu.page == Page::Slots => menu.turn_to(Page::Worlds),
        Choice::Back if menu.page == Page::War => menu.turn_to(Page::Modes),
        Choice::Realm => next.set(Way::Realm),
        Choice::Lobby if steam.is_none() => menu.say(front::LOBBY_HINT, now),
        Choice::Lobby => {
            room.write(RoomAsked::Open);
            menu.turn_to(Page::Room);
        }
        Choice::Start => {
            room.write(RoomAsked::Start);
        }
        Choice::Invite => {
            room.write(RoomAsked::Invite);
        }
        Choice::Who => {
            room.write(RoomAsked::Who);
        }
        Choice::Seats => {
            room.write(RoomAsked::Seats);
        }
        Choice::LeaveRoom => {
            room.write(RoomAsked::Leave);
        }
        Choice::War => menu.turn_to(Page::War),
        Choice::WarBegin => {
            commands.insert_resource(WarSim);
            next.set(Way::Alone);
        }
        Choice::WarSky => setup.sky = WarSetup::next_sky(setup.sky),
        Choice::WarHour => setup.hour = setup.hour.next(),
        Choice::Museum => next.set(Way::Museum),
        Choice::Adventure => {
            commands.insert_resource(Adventure);
            next.set(Way::Alone);
        }
        Choice::Modes => menu.turn_to(Page::Modes),
        Choice::Back => menu.turn_to(Page::Front),
        Choice::Credits => menu.turn_to(Page::Credits),
        Choice::Options => showing.0 = true,
        Choice::Quit => {
            quit.write(AppExit::Success);
        }
    }
    if let Some((at, anew)) = begin {
        match worlds.open(at, anew, &mut commands) {
            Ok(()) => next.set(Way::Alone),
            Err(why) => menu.say(why, now),
        }
    }
}

/// However the way was taken: an invite takes one with no line pressed.
fn dismiss(
    way: Option<Res<State<Way>>>,
    roots: Query<Entity, (With<MenuRoot>, Without<Leaving>)>,
    mut commands: Commands,
) {
    if way.is_some_and(|way| *way.get() != Way::Choosing) {
        for root in &roots {
            commands.entity(root).insert(Leaving(0.0));
        }
    }
}

/// Every slot drawn from the focus and the pointer, compared first.
fn paint(
    menu: Res<Menu>,
    i18n: Res<I18n>,
    mut slots: Query<(&Slot, &Pointed, &mut BackgroundColor, &mut BorderColor)>,
    mut bars: Query<(&FocusBar, &mut BackgroundColor), Without<Slot>>,
    mut names: Query<(&Called, &mut TextColor)>,
    mut hints: Query<&mut Text, With<Hint>>,
    mut steering: Query<&mut Text, (With<Steering>, Without<Hint>)>,
) {
    for (slot, pointed, mut fill, mut edge) in &mut slots {
        let focused = slot.at == menu.focus;
        let (want_fill, want_edge) = match (slot.open, focused, *pointed == Pointed::Pressed) {
            (true, _, true) => (theme::PLATE_PRESSED, theme::BRASS),
            (true, true, false) => (theme::PLATE_FOCUS, theme::BRASS),
            (true, false, false) => (theme::PLATE_REST, theme::PLATE_EDGE),
            (false, true, _) => (theme::PLATE_SHUT, theme::BRASS_DIM),
            (false, false, _) => (theme::PLATE_SHUT, theme::PLATE_EDGE),
        };
        fill.set_if_neq(BackgroundColor(want_fill));
        let want_edge = BorderColor::all(want_edge);
        if *edge != want_edge {
            *edge = want_edge;
        }
        for (bar, mut colour) in &mut bars {
            if bar.0 == slot.at {
                let want = match (focused, slot.open) {
                    (true, true) => theme::BRASS,
                    (true, false) => theme::BRASS_DIM,
                    _ => Color::NONE,
                };
                colour.set_if_neq(BackgroundColor(want));
            }
        }
        for (name, mut colour) in &mut names {
            if name.0 == slot.at {
                let want = match (slot.open, slot.primary || focused) {
                    (false, _) => theme::STEEL,
                    (true, true) => theme::BRASS,
                    (true, false) => theme::PARCHMENT,
                };
                colour.set_if_neq(TextColor(want));
            }
        }
    }
    let said = menu.hint.map_or("", |(key, _)| i18n.get(key));
    for mut hint in &mut hints {
        if hint.0 != said {
            hint.0 = said.to_string();
        }
    }
    let how = i18n.get(match menu.page {
        Page::Credits => front::CREDITS_STEER,
        _ => front::STEER,
    });
    for mut steer in &mut steering {
        if steer.0 != how {
            steer.0 = how.to_string();
        }
    }
}

/// Slid off to the left and faded as the view starts down to the player.
fn leave(
    time: Res<Time<Real>>,
    mut roots: Query<(Entity, &mut Leaving), With<MenuRoot>>,
    mut panels: Query<&mut Node, With<Panel>>,
    mut strips: Query<(&Strip, &mut BackgroundColor)>,
    mut commands: Commands,
) {
    for (root, mut leaving) in &mut roots {
        leaving.0 += time.delta_secs() / LEAVE;
        let gone = crate::flyover::ease(leaving.0);
        for mut panel in &mut panels {
            panel.left = Val::Px(-480.0 * gone);
        }
        for (strip, mut fill) in &mut strips {
            fill.0.set_alpha(strip.0 * (1.0 - gone).powf(0.4));
        }
        if leaving.0 >= 1.0 {
            commands.entity(root).despawn();
        }
    }
}

/// What the cover waits on, said at the foot while it comes; gone once the
/// view has landed on the player.
fn load(
    preparing: Res<Preparing>,
    way: Option<Res<State<Way>>>,
    uncovered: Option<Res<Uncovered>>,
    flyover: Option<Res<crate::flyover::Flyover>>,
    i18n: Res<I18n>,
    lines: Query<Entity, With<Loading>>,
    mut words: Query<&mut Text, With<LoadingWords>>,
    mut fills: Query<&mut Node, With<LoadingFill>>,
    mut commands: Commands,
) {
    let Ok(line) = lines.single() else {
        return;
    };
    if flyover.is_none() || flyover.is_some_and(|flyover| flyover.gliding()) {
        commands.entity(line).despawn();
        return;
    }
    let chosen = way.is_some_and(|way| *way.get() != Way::Choosing);
    let key = match (chosen, preparing.ready()) {
        (true, _) => front::ENTERING,
        (false, true) => front::READY,
        (false, false) => front::PREPARING,
    };
    let said = i18n.get(key);
    for mut text in &mut words {
        if text.0 != said {
            text.0 = said.to_string();
        }
    }
    let through = match uncovered {
        Some(_) => 1.0,
        None => preparing.held as f32 / preparing.of.max(1) as f32,
    };
    let width = Val::Percent(100.0 * through);
    for mut fill in &mut fills {
        if fill.width != width {
            fill.width = width;
        }
    }
}

pub(super) fn light(
    mut lit: Query<(&Pointed, &mut BackgroundColor), (With<Lit>, Changed<Pointed>)>,
) {
    for (pointed, mut fill) in &mut lit {
        let wanted = match pointed {
            Pointed::None => theme::PLATE_REST,
            Pointed::Hovered => theme::PLATE_FOCUS,
            Pointed::Pressed => theme::PLATE_PRESSED,
        };
        fill.set_if_neq(BackgroundColor(wanted));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Offer = Offer {
        alone: true,
        lobby: true,
        realm: true,
        menu: true,
        saves: true,
    };

    #[test]
    fn steam_s_lobby_is_listed_where_steam_is() {
        let all = listed(DESKTOP, Page::Modes);
        assert!(all.contains(&(Choice::Lobby, true)));
        assert!(all.contains(&(Choice::War, true)));
        assert!(all.contains(&(Choice::Museum, true)));
        assert!(all.contains(&(Choice::Adventure, true)));
        assert!(all.contains(&(Choice::Alone, true)));
        assert!(all.contains(&(Choice::Realm, true)));
        assert!(all.contains(&(Choice::Back, true)));

        let elsewhere = listed(
            Offer {
                lobby: false,
                ..DESKTOP
            },
            Page::Modes,
        );
        assert!(!elsewhere.iter().any(|(choice, _)| *choice == Choice::Lobby));
    }

    #[test]
    fn every_choice_is_worded() {
        let i18n = crate::i18n::english();
        for page in [
            Page::Front,
            Page::Modes,
            Page::Credits,
            Page::Worlds,
            Page::Slots,
        ] {
            for (choice, _) in listed(DESKTOP, page) {
                let (name, note) = choice.words();
                assert_ne!(i18n.get(name), name);
                if let Some(note) = note {
                    assert_ne!(i18n.get(note), note);
                }
            }
        }
        for key in [
            front::TAGLINE,
            front::SOON,
            front::LOBBY_HINT,
            front::LOBBY_STALE,
            front::LOBBY_SEED,
            front::LOBBY_GONE,
            front::FRIENDS_ROOMS,
            front::FRIENDS_ROOMS_AGAIN,
            front::FRIENDS_ROOMS_JOIN,
            front::FRIENDS_ROOMS_GATHERING,
            front::FRIENDS_ROOMS_PLAYING,
            front::FRIENDS_ROOMS_ELSEWHERE,
            front::WAR_HINT,
            front::STEER,
            front::CREDITS_STEER,
            front::PREPARING,
            front::READY,
            front::ENTERING,
            front::NEWS,
            front::SLOT_OVERWRITE,
            front::SAVE_HELD,
            front::SAVE_NEWER,
            front::SAVE_ELSEWHERE,
            front::SLOT_REGENERATED,
            front::SAVE_BROKEN,
            front::SAVE_FAILED,
        ] {
            assert_ne!(i18n.get(key), key);
        }
    }

    pub(super) fn menu() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_resource(crate::i18n::english())
            .init_resource::<Showing>()
            .init_resource::<Preparing>()
            .init_resource::<UiScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_state(Way::Choosing)
            .add_plugins(StartPlugin);
        app.update();
        app
    }

    fn slot_of(app: &mut App, choice: Choice) -> Option<(usize, Entity)> {
        let world = app.world_mut();
        let mut slots = world.query::<(Entity, &Slot, &Choice)>();
        slots
            .iter(world)
            .find(|(_, _, listed)| **listed == choice)
            .map(|(entity, slot, _)| (slot.at, entity))
    }

    /// Through Game Mode first when `choice` is on that page.
    pub(super) fn press(app: &mut App, choice: Choice) {
        if choice != Choice::Modes && slot_of(app, choice).is_none() {
            press(app, Choice::Modes);
        }
        let (_, piece) = slot_of(app, choice).unwrap_or_else(|| panic!("{choice:?} is not listed"));
        app.world_mut().entity_mut(piece).insert(Pointed::Pressed);
        app.update();
        app.update();
    }

    fn key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        app.update();
    }

    fn way(app: &App) -> Way {
        *app.world().resource::<State<Way>>().get()
    }

    fn focus(app: &App) -> usize {
        app.world().resource::<Menu>().focus
    }

    fn page(app: &App) -> Page {
        app.world().resource::<Menu>().page
    }

    #[test]
    fn the_first_open_way_has_the_focus_and_the_arrows_move_it_round() {
        let mut app = menu();
        let count = listed(offered(), Page::Front).len();
        assert_eq!(focus(&app), 0);
        key(&mut app, KeyCode::ArrowDown);
        assert_eq!(focus(&app), 1);
        key(&mut app, KeyCode::KeyS);
        assert_eq!(focus(&app), 2 % count);
        key(&mut app, KeyCode::KeyW);
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(focus(&app), 0);
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(focus(&app), count - 1, "the focus did not wrap");
    }

    #[test]
    fn enter_takes_the_focused_way() {
        let mut app = menu();
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), Page::Modes);
        let (at, _) = slot_of(&mut app, Choice::Realm).unwrap();
        while focus(&app) != at {
            key(&mut app, KeyCode::ArrowDown);
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(way(&app), Way::Realm);
    }

    #[test]
    fn a_pointer_over_a_way_takes_the_focus() {
        let mut app = menu();
        let (at, piece) = slot_of(&mut app, Choice::Options).unwrap();
        app.world_mut().entity_mut(piece).insert(Pointed::Hovered);
        app.update();
        assert_eq!(focus(&app), at);
        assert_eq!(way(&app), Way::Choosing);
    }

    fn kept_one(app: &mut App) {
        let mut kept = worlds::Kept::default();
        kept.0[1] = Some(std::time::SystemTime::now());
        app.insert_resource(kept);
    }

    #[test]
    fn continue_is_offered_only_where_a_world_is_kept() {
        let mut app = menu();
        press(&mut app, Choice::Alone);
        assert_eq!(way(&app), Way::Alone, "nothing kept needs no choosing");

        let mut app = menu();
        kept_one(&mut app);
        press(&mut app, Choice::Alone);
        assert_eq!(page(&app), Page::Worlds);
        assert!(slot_of(&mut app, Choice::Continue).is_some());
        press(&mut app, Choice::Continue);
        assert_eq!(way(&app), Way::Alone);
    }

    #[test]
    fn a_new_world_over_a_kept_one_asks_twice() {
        let mut app = menu();
        kept_one(&mut app);
        press(&mut app, Choice::Alone);
        press(&mut app, Choice::NewWorld);
        assert_eq!(page(&app), Page::Slots);
        press(&mut app, Choice::World(1));
        assert_eq!(way(&app), Way::Choosing);
        let hint = app.world().resource::<Menu>().hint.map(|(key, _)| key);
        assert_eq!(hint, Some(front::SLOT_OVERWRITE));
        let (_, piece) = slot_of(&mut app, Choice::World(1)).unwrap();
        app.world_mut().entity_mut(piece).insert(Pointed::None);
        app.update();
        press(&mut app, Choice::World(1));
        assert_eq!(way(&app), Way::Alone);
    }

    #[test]
    fn the_browser_offers_no_kept_worlds() {
        let browser = Offer::of(crate::front::Build {
            host: true,
            net: true,
            steam: false,
            wasm: true,
            saves: false,
        });
        assert!(!browser.saves);
        for page in [Page::Front, Page::Modes] {
            let offered = listed(browser, page);
            assert!(
                !offered
                    .iter()
                    .any(|(choice, _)| matches!(choice, Choice::Continue | Choice::NewWorld)),
                "{page:?}"
            );
        }
    }

    #[test]
    fn single_player_plays_alone_and_the_menu_slides_away() {
        let mut app = menu();
        press(&mut app, Choice::Alone);
        assert_eq!(way(&app), Way::Alone);
        let mut roots = app.world_mut().query_filtered::<(), With<Leaving>>();
        assert_eq!(roots.iter(app.world()).count(), 1);
    }

    #[test]
    fn the_ways_to_play_wait_behind_game_mode() {
        let mut app = menu();
        assert!(slot_of(&mut app, Choice::War).is_none());
        press(&mut app, Choice::Modes);
        assert_eq!(page(&app), Page::Modes);
        assert!(slot_of(&mut app, Choice::War).is_some());
        assert!(slot_of(&mut app, Choice::Options).is_none());
        assert_eq!(way(&app), Way::Choosing);
    }

    #[test]
    fn back_and_escape_both_return_to_the_front() {
        let mut app = menu();
        press(&mut app, Choice::Back);
        assert_eq!(page(&app), Page::Front);
        app.update();
        assert!(slot_of(&mut app, Choice::Options).is_some());

        press(&mut app, Choice::Modes);
        key(&mut app, KeyCode::Escape);
        assert_eq!(page(&app), Page::Front);
        assert!(slot_of(&mut app, Choice::Options).is_some());
        assert_eq!(focus(&app), 0);
    }

    /// Every build owes its art's credit, whichever ways to play it has.
    #[test]
    fn every_build_lists_the_credits() {
        for bits in 0..32u8 {
            let build = crate::front::Build {
                host: bits & 1 != 0,
                net: bits & 2 != 0,
                steam: bits & 4 != 0,
                wasm: bits & 8 != 0,
                saves: bits & 16 != 0,
            };
            assert!(
                listed(Offer::of(build), Page::Front).contains(&(Choice::Credits, true)),
                "{build:?} lists no credits"
            );
        }
    }

    fn rolls(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<Roll>>().iter(world).count()
    }

    #[test]
    fn the_credits_open_from_the_front_and_back_and_escape_leave_them() {
        let mut app = menu();
        assert_eq!(rolls(&mut app), 0);
        press(&mut app, Choice::Credits);
        assert_eq!(page(&app), Page::Credits);
        assert_eq!(rolls(&mut app), 1);
        assert_eq!(listed(offered(), Page::Credits), [(Choice::Back, true)]);
        key(&mut app, KeyCode::ArrowDown);
        assert_eq!(page(&app), Page::Credits, "scrolling is not leaving");

        key(&mut app, KeyCode::Escape);
        assert_eq!(page(&app), Page::Front);
        assert_eq!(rolls(&mut app), 0);

        press(&mut app, Choice::Credits);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), Page::Front);
        assert!(slot_of(&mut app, Choice::Credits).is_some());
        assert_eq!(way(&app), Way::Choosing);
    }

    /// A kind with nothing in it draws no heading.
    #[test]
    fn the_roll_heads_only_the_kinds_it_has() {
        let mut app = menu();
        press(&mut app, Choice::Credits);
        let i18n = crate::i18n::english();
        let world = app.world_mut();
        let said: Vec<String> = world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect();
        for kind in crate::credits::Kind::ALL {
            let heading = i18n.get(kind.heading()).to_uppercase();
            assert_eq!(
                said.contains(&heading),
                !kind.credits().is_empty(),
                "{kind:?}"
            );
        }
        for (_, credits) in crate::credits::shown() {
            for credit in credits {
                assert!(
                    said.iter().any(|line| line == credit.work),
                    "{}",
                    credit.work
                );
            }
        }
    }

    #[test]
    fn war_sim_hosts_a_war() {
        let mut app = menu();
        press(&mut app, Choice::War);
        assert_eq!(page(&app), Page::War);
        assert!(!app.world().contains_resource::<WarSim>());
        press(&mut app, Choice::WarBegin);
        assert_eq!(way(&app), Way::Alone);
        assert!(app.world().contains_resource::<WarSim>());
    }

    #[test]
    fn adventure_plays_alone_as_the_adventurer() {
        let mut app = menu();
        press(&mut app, Choice::Adventure);
        assert_eq!(way(&app), Way::Alone);
        assert!(app.world().contains_resource::<Adventure>());
        assert!(!app.world().contains_resource::<WarSim>());
    }

    fn note_of(app: &mut App, setting: war::Setting) -> String {
        let world = app.world_mut();
        world
            .query::<(&war::Setting, &Text)>()
            .iter(world)
            .find(|(of, _)| **of == setting)
            .map(|(_, words)| words.0.clone())
            .unwrap_or_else(|| panic!("no line shows {setting:?}"))
    }

    /// Let go after, or the line is still pressed as the next one is.
    fn press_again(app: &mut App, choice: Choice) {
        press(app, choice);
        let (_, piece) = slot_of(app, choice).unwrap();
        app.world_mut().entity_mut(piece).insert(Pointed::None);
        app.update();
    }

    /// Each line says what it now holds, and only the first starts the war.
    #[test]
    fn a_war_is_set_up_in_a_fog_at_midnight_on_its_own_page() {
        use crate::front::WarHour;
        use rareicon_world::weather::{Sky, Weather};
        let mut app = menu();
        press(&mut app, Choice::War);
        let english = crate::i18n::english();
        assert_eq!(
            note_of(&mut app, war::Setting::Sky),
            english.get(front::WAR_SKY_FORECAST)
        );
        while app.world().resource::<WarSetup>().sky != Sky::Held(Weather::Fog) {
            press_again(&mut app, Choice::WarSky);
        }
        while app.world().resource::<WarSetup>().hour != WarHour::Midnight {
            press_again(&mut app, Choice::WarHour);
        }
        app.update();
        assert_eq!(
            note_of(&mut app, war::Setting::Sky),
            english.get(front::WAR_SKY_FOG)
        );
        assert_eq!(
            note_of(&mut app, war::Setting::Hour),
            english.get(front::WAR_HOUR_MIDNIGHT)
        );
        assert_eq!(way(&app), Way::Choosing, "a setting started the war");
        press(&mut app, Choice::WarBegin);
        assert_eq!(way(&app), Way::Alone);
        assert_eq!(
            *app.world().resource::<WarSetup>(),
            WarSetup {
                sky: Sky::Held(Weather::Fog),
                hour: WarHour::Midnight,
            }
        );
    }

    #[test]
    fn the_museum_hosts_nothing() {
        let mut app = menu();
        press(&mut app, Choice::Museum);
        assert_eq!(way(&app), Way::Museum);
        assert!(!app.world().contains_resource::<WarSim>());
    }

    /// A choice is not the line at its number on the page still up: Quit
    /// stands where Lobby will.
    #[test]
    fn a_way_asked_before_its_page_is_up_waits_for_it() {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = menu();
        app.world_mut().resource_mut::<Menu>().ask(Choice::Alone);
        app.world_mut().run_system_once(choose).unwrap();
        assert_eq!(page(&app), Page::Modes);
        assert!(slot_of(&mut app, Choice::Options).is_some());
        assert_eq!(app.world().resource::<Menu>().asked, Some(Choice::Alone));
        app.update();
        app.update();
        assert_eq!(way(&app), Way::Alone);
    }

    #[test]
    fn why_play_was_left_is_said_on_the_menu_raised_after_it() {
        let mut app = menu();
        let world = app.world_mut();
        let roots: Vec<Entity> = world
            .query_filtered::<Entity, With<MenuRoot>>()
            .iter(world)
            .collect();
        assert!(!roots.is_empty(), "no menu was raised to begin with");
        for root in roots {
            world.entity_mut(root).despawn();
        }
        let now = world.resource::<Time<Real>>().elapsed_secs();
        world.resource_mut::<Menu>().say(front::ROOM_CLOSED, now);

        app.update();

        let world = app.world_mut();
        assert!(
            world
                .query_filtered::<(), With<MenuRoot>>()
                .iter(world)
                .next()
                .is_some(),
            "the menu was not raised again"
        );
        let hint = world.resource::<Menu>().hint.map(|(key, _)| key);
        assert_eq!(hint, Some(front::ROOM_CLOSED));
    }

    #[test]
    fn a_way_asked_from_the_front_is_taken_on_its_own_page() {
        let mut app = menu();
        app.world_mut().resource_mut::<Menu>().ask(Choice::Alone);
        app.update();
        app.update();
        assert_eq!(way(&app), Way::Alone);
    }

    #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
    #[test]
    fn a_lobby_with_no_steam_says_why_and_goes_nowhere() {
        let mut app = menu();
        press(&mut app, Choice::Lobby);
        assert_eq!(way(&app), Way::Choosing);
        assert!(!app.world().contains_resource::<crate::front::Hosting>());
        let hint = app.world().resource::<Menu>().hint.map(|(key, _)| key);
        assert_eq!(hint, Some(front::LOBBY_HINT));
    }

    #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
    #[test]
    fn a_lobby_with_steam_opens_a_room_before_any_world() {
        let mut app = menu();
        app.insert_resource(SteamUp);
        press(&mut app, Choice::Lobby);
        assert_eq!(way(&app), Way::Choosing);
        assert_eq!(page(&app), Page::Room);
        assert!(!app.world().contains_resource::<crate::front::Hosting>());
        assert_eq!(asked(&mut app), [RoomAsked::Open]);
    }

    #[test]
    fn the_room_asks_its_lines_of_steam_and_escape_leaves_it() {
        let mut app = menu();
        app.world_mut().resource_mut::<Menu>().turn_to(Page::Room);
        app.update();
        for (choice, ask) in [
            (Choice::Who, RoomAsked::Who),
            (Choice::Seats, RoomAsked::Seats),
            (Choice::Invite, RoomAsked::Invite),
            (Choice::Start, RoomAsked::Start),
        ] {
            press(&mut app, choice);
            assert_eq!(asked(&mut app), [ask], "{choice:?}");
            let (_, piece) = slot_of(&mut app, choice).unwrap();
            app.world_mut().entity_mut(piece).insert(Pointed::None);
        }
        key(&mut app, KeyCode::Escape);
        assert_eq!(asked(&mut app), [RoomAsked::Leave]);
    }

    #[test]
    fn a_member_waits_with_only_the_way_out() {
        assert_eq!(listed(offered(), Page::Seat), [(Choice::LeaveRoom, true)]);
    }

    fn asked(app: &mut App) -> Vec<RoomAsked> {
        let mut messages = app.world_mut().resource_mut::<Messages<RoomAsked>>();
        let read: Vec<RoomAsked> = messages.drain().collect();
        read
    }

    #[test]
    fn an_invite_takes_the_menu_away_with_no_line_pressed() {
        let mut app = menu();
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Lobby);
        app.update();
        app.update();
        let mut roots = app.world_mut().query_filtered::<(), With<Leaving>>();
        assert_eq!(roots.iter(app.world()).count(), 1);
    }

    /// Whatever the build lists: a slot that is not open goes nowhere.
    #[test]
    fn a_shut_slot_goes_nowhere() {
        let mut app = menu();
        let piece = app
            .world_mut()
            .spawn((
                Choice::Lobby,
                Slot {
                    at: 99,
                    open: false,
                    primary: false,
                },
                Pressable,
                Pointed::Pressed,
            ))
            .id();
        app.update();
        app.update();
        assert_eq!(way(&app), Way::Choosing);
        app.world_mut().entity_mut(piece).despawn();
    }

    #[test]
    fn play_left_for_the_menu_raises_it_again_on_its_front_page() {
        let mut app = menu();
        press(&mut app, Choice::Alone);
        assert_eq!(way(&app), Way::Alone);
        let world = app.world_mut();
        let roots: Vec<Entity> = world
            .query_filtered::<Entity, With<MenuRoot>>()
            .iter(world)
            .collect();
        for root in roots {
            world.entity_mut(root).despawn();
        }

        app.insert_resource(crate::flyover::Flyover::over(Vec2::ZERO));
        app.world_mut()
            .resource_mut::<NextState<Way>>()
            .set(Way::Choosing);
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let mut raised = world.query_filtered::<(), (With<MenuRoot>, Without<Leaving>)>();
        assert_eq!(raised.iter(world).count(), 1);
        let mut lines = world.query_filtered::<(), With<Loading>>();
        assert_eq!(lines.iter(world).count(), 1);
        assert_eq!(page(&app), Page::Front);
        press(&mut app, Choice::Realm);
        assert_eq!(way(&app), Way::Realm);
    }

    #[test]
    fn options_open_over_the_menu_and_hold_it() {
        let mut app = menu();
        press(&mut app, Choice::Options);
        assert!(app.world().resource::<Showing>().0);
        assert_eq!(way(&app), Way::Choosing);

        // Keys and presses under the open options are not choices.
        key(&mut app, KeyCode::Enter);
        let (_, modes) = slot_of(&mut app, Choice::Modes).unwrap();
        app.world_mut().entity_mut(modes).insert(Pointed::Pressed);
        app.update();
        app.update();
        assert_eq!(page(&app), Page::Front);
        assert_eq!(way(&app), Way::Choosing);
    }
}
