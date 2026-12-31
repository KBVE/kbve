//! Friends on Steam in the world this machine hosts. The lobby says who may
//! come and carries the invite; Steam's relay carries the game.
//!
//! Hosting is playing alone with a door left open: the same in-process server,
//! which also listens on [`PORT`] once [`Hosted`] says it is up. Joining is
//! [`Way::Lobby`], which dials the lobby's owner. A Steam link skips netcode,
//! so nothing else checks that both ends speak one protocol: the lobby's data
//! does, before anybody dials.
//!
//! A room open to anyone is also announced to the door, which lists it on
//! rareicon.com for players who are not in the game yet to look.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use crossbeam_channel::{Receiver, Sender, unbounded};
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::client::{ConnectTarget, SteamClientIo};
use lightyear::prelude::server::{ListenTarget, SteamEndpoint};
use lightyear::prelude::*;
use rareicon_server::{HostKey, HostName, Roster};
use steamworks::{
    CallbackHandle, FriendFlags, FriendState, GameLobbyJoinRequested, LobbyDataUpdate, LobbyId,
    LobbyType, SteamId,
};

use super::admission::SteamTicket;
use super::connect::Opened;
use super::host::{Hosted, Listen};
use super::status::Status;
use crate::front::{Hosting, SteamUp, Way};
use crate::i18n::keys::front;
use crate::ui::start::room::{self, Friend, Member, Out, Reason, Who};
use crate::ui::start::{FriendsRoom, FriendsRooms, Menu, Page, Room, RoomAsked};

/// Steam's own port space, shared by both ends and nothing else.
const PORT: i32 = 7;

const STARTED: &str = "started";
const WHO: &str = "who";
const SEATS: &str = "seats";

/// How often the room is read back from Steam: its cache is local, so this is
/// only how soon a new face or the host's Start is seen.
const ROOM_EVERY: Duration = Duration::from_millis(250);

const FRIENDS_SHOWN: usize = 10;

const PROTOCOL: &str = "protocol";

/// What a room is, for the door's list and Steam's: War Sim's lobby is its
/// own and never says this; the door refuses any other mode besides.
const MODE: &str = "coop";
const MODE_KEY: &str = "mode";

/// The seed of the land the room's world stands on.
const SEED: &str = "seed";

/// What a room says of itself the moment it is made.
fn room_data(who: &str, seats: &str) -> [(&'static str, String); 5] {
    [
        (PROTOCOL, protocol()),
        (MODE_KEY, MODE.to_string()),
        (SEED, rareicon_world::realm::current().seed.to_string()),
        (WHO, who.to_string()),
        (SEATS, seats.to_string()),
    ]
}

const ROSTER_EVERY: Duration = Duration::from_secs(1);

/// Steam's launch argument for an invite accepted with the game shut.
const CONNECT_LOBBY: &str = "+connect_lobby";

fn protocol() -> String {
    mmorpg_net::dim2::PROTOCOL_ID.to_string()
}

fn same_protocol(said: Option<&str>) -> bool {
    said == Some(protocol().as_str())
}

/// Whether the room's land is this game's. A room that does not say is an
/// older build's, on the default land.
fn same_seed(said: Option<&str>) -> bool {
    let seed = said.map_or(Some(rareicon_world::realm::Realm::DEFAULT.seed), |said| {
        said.parse().ok()
    });
    seed == Some(rareicon_world::realm::current().seed)
}

/// War Sim's lobby is refused as another version's is.
fn same_mode(said: Option<&str>) -> bool {
    said == Some(MODE)
}

/// Each lobby a friend playing this app is in, once, with every friend in
/// it, and never the one this machine is in.
fn friends_lobbies(
    app: u32,
    mine: Option<u64>,
    played: impl IntoIterator<Item = (u32, u64, String)>,
) -> Vec<(u64, Vec<String>)> {
    let mut lobbies: Vec<(u64, Vec<String>)> = Vec::new();
    for (game, lobby, name) in played {
        if game != app || lobby == 0 || Some(lobby) == mine {
            continue;
        }
        match lobbies.iter_mut().find(|(at, _)| *at == lobby) {
            Some((_, names)) => names.push(name),
            None => lobbies.push((lobby, vec![name])),
        }
    }
    lobbies
}

/// A friend's lobby as the menu lists it, read by `data`; none for a room
/// this build would leave on entering.
fn friends_room(
    lobby: u64,
    friends: Vec<String>,
    data: impl Fn(&str) -> Option<String>,
) -> Option<FriendsRoom> {
    if !same_protocol(data(PROTOCOL).as_deref()) || !same_mode(data(MODE_KEY).as_deref()) {
        return None;
    }
    Some(FriendsRoom {
        lobby,
        friends,
        seats: data(SEATS)
            .and_then(|seats| seats.parse().ok())
            .unwrap_or(room::MOST_SEATS),
        started: data(STARTED).as_deref() == Some("1"),
        joinable: same_seed(data(SEED).as_deref()),
    })
}

fn invited(mut args: impl Iterator<Item = String>) -> Option<u64> {
    args.find(|arg| arg == CONNECT_LOBBY)?;
    args.next()?.parse().ok()
}

/// What Steam answered, from its callbacks into the frame.
enum Heard {
    Created(Result<LobbyId, String>),
    Invited(LobbyId),
    Entered(Result<LobbyId, String>),
    /// A lobby's own data came, or Steam could not get it.
    Data(LobbyId, bool),
}

#[derive(Resource)]
struct Lobbies {
    client: steamworks::Client,
    tx: Sender<Heard>,
    rx: Receiver<Heard>,
    _invites: CallbackHandle,
    _data: CallbackHandle,
}

/// The lobby this machine holds open.
#[derive(Resource)]
struct Open(LobbyId);

/// Asked of Steam and not yet answered.
#[derive(Resource)]
struct Making;

/// The lobby has been told the world is up, so its members dial in.
#[derive(Resource)]
struct Announced;

/// Friends' lobbies whose data was asked of Steam and has not come.
#[derive(Resource, Default)]
struct Looking(Vec<(u64, Vec<String>)>);

/// Friends asked from the room's own list, so each is asked once.
#[derive(Resource, Default)]
struct Asked(Vec<u64>);

/// Who this machine has banned from the rooms it hosts, kept beside its
/// settings: a ban that lasted only the room let the same stranger into the
/// next one.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Bans(Vec<Banned>);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Banned {
    id: u64,
    name: String,
}

const BANS_FILE: &str = "bans.json";

impl Bans {
    fn file() -> Option<std::path::PathBuf> {
        dirs::config_dir().map(|dir| dir.join("rareicon").join(BANS_FILE))
    }

    /// Unreadable is nobody banned, said in the diary: the game still starts.
    fn load() -> Bans {
        let Some(file) = Bans::file() else {
            return Bans::default();
        };
        match std::fs::read_to_string(&file) {
            Ok(said) => serde_json::from_str(&said).unwrap_or_else(|error| {
                diary(&format!("{} unreadable: {error}", file.display()));
                Bans::default()
            }),
            Err(_) => Bans::default(),
        }
    }

    fn save(&self) {
        let Some(file) = Bans::file() else {
            return;
        };
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&file, serde_json::to_string_pretty(self)?));
        if let Err(error) = written {
            diary(&format!("could not keep the bans: {error}"));
        }
    }

    /// Whether this is a new ban.
    fn add(&mut self, id: u64, name: String) -> bool {
        if self.0.iter().any(|banned| banned.id == id) {
            return false;
        }
        self.0.push(Banned { id, name });
        true
    }

    /// Whether there was a ban to lift.
    fn lift(&mut self, id: u64) -> bool {
        let before = self.0.len();
        self.0.retain(|banned| banned.id != id);
        self.0.len() != before
    }

    /// As the lobby's `barred` data lists them.
    fn listed(&self) -> String {
        self.0.iter().fold(String::new(), |said, banned| {
            room::listed_out(&said, banned.id, Out::Barred)
        })
    }
}

/// Somebody the host has blocked or ignored on Steam, who is refused without
/// being banned here: Steam's list is theirs to keep.
fn blocked(friend: &steamworks::Friend) -> bool {
    friend.has_friend(FriendFlags::BLOCKED | FriendFlags::IGNORED | FriendFlags::IGNORED_FRIEND)
}

/// Whose world [`Way::Lobby`] dials.
#[derive(Resource)]
pub(super) struct Joining {
    lobby: LobbyId,
    owner: SteamId,
    /// The kicks the lobby listed when this machine came in, which are
    /// somebody else's or already served.
    seen_kicks: String,
}

/// One line per step, kept in a file a friend can send back: their logs are
/// the only sight of the far end of a lobby.
fn diary(line: &str) {
    info!("lobby: {line}");
    let Some(dir) = dirs::config_dir().map(|dir| dir.join("rareicon")) else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("lobby.log"))
    else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let _ = writeln!(file, "{now} {line}");
}

pub(super) fn install(app: &mut App, client: &steamworks::Client) {
    client.networking_utils().init_relay_network_access();
    let (tx, rx) = unbounded();
    let invites = client.register_callback({
        let tx = tx.clone();
        move |asked: GameLobbyJoinRequested| {
            let _ = tx.send(Heard::Invited(asked.lobby_steam_id));
        }
    });
    let data = client.register_callback({
        let tx = tx.clone();
        move |told: LobbyDataUpdate| {
            if told.member.raw() == told.lobby.raw() {
                let _ = tx.send(Heard::Data(told.lobby, told.success));
            }
        }
    });
    if let Some(lobby) = invited(std::env::args()) {
        let _ = tx.send(Heard::Invited(LobbyId::from_raw(lobby)));
    }

    let roster = Roster::default();
    let sockets = SteamworksSockets::Client(client.clone());
    app.insert_resource(sockets.clone())
        .insert_resource(roster.clone())
        .insert_resource(SteamUp)
        .insert_resource(HostName(client.friends().name()))
        .insert_resource(HostKey::Steam(client.user().steam_id().raw()))
        .insert_resource(Lobbies {
            client: client.clone(),
            tx,
            rx,
            _invites: invites,
            _data: data,
        })
        .insert_resource(Listen(Arc::new(move |server: &mut App| {
            server
                .insert_resource(sockets.clone())
                .insert_resource(roster.clone())
                .add_systems(PostStartup, listen)
                .add_observer(friend_came)
                .add_observer(friend_went);
        })))
        .add_observer(reached)
        .add_observer(lost)
        .add_systems(
            Update,
            (
                asked,
                hear,
                // On through play for a host, whose card the options show.
                keep_room
                    .run_if(resource_exists::<Room>)
                    .run_if(in_state(Way::Choosing).or_else(resource_exists::<Open>))
                    .run_if(on_timer(ROOM_EVERY)),
                announce.run_if(
                    resource_exists::<Hosting>
                        .and_then(resource_exists::<Hosted>)
                        .and_then(resource_exists::<Open>)
                        .and_then(not(resource_exists::<Announced>)),
                ),
                keep_roster.run_if(resource_exists::<Open>.and_then(on_timer(ROSTER_EVERY))),
                host_gone
                    .run_if(in_state(Way::Lobby).and_then(resource_exists::<Joining>))
                    .run_if(on_timer(ROOM_EVERY)),
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                list_room.after(asked).run_if(on_timer(LIST_LOOK_EVERY)),
                file_reports.after(asked),
                look_on_front.after(asked),
            ),
        )
        .add_systems(Last, unlist_on_exit)
        .insert_resource(Bans::load())
        .init_resource::<Asked>()
        .init_resource::<Looking>()
        .init_resource::<Listed>()
        .init_resource::<Reports>();
    crate::front::on_leaving(app, close);
    diary(&format!(
        "steam up as {}, protocol {}, game {}",
        client.user().steam_id().raw(),
        protocol(),
        env!("CARGO_PKG_VERSION"),
    ));
}

/// On the server's own app: the entity is the netcode server the host's own
/// client arrives by, and Steam's links beside it skip netcode.
fn listen(servers: Query<Entity, With<NetcodeServer>>, mut commands: Commands) {
    for server in &servers {
        commands.entity(server).insert(SteamEndpoint {
            target: ListenTarget::Peer { virtual_port: PORT },
            config: SessionConfig::default(),
        });
        commands.trigger(LinkStart { entity: server });
        diary(&format!("listening on steam port {PORT}"));
    }
}

fn friend_came(trigger: On<Add<Connected>>, peers: Query<&RemoteId>) {
    if let Ok(RemoteId(PeerId::Steam(id))) = peers.get(trigger.entity) {
        diary(&format!("{id} connected"));
    }
}

fn friend_went(trigger: On<Remove<Connected>>, peers: Query<&RemoteId>) {
    if let Ok(RemoteId(PeerId::Steam(id))) = peers.get(trigger.entity) {
        diary(&format!("{id} disconnected"));
    }
}

fn reached(trigger: On<Add<Connected>>, links: Query<(), With<SteamClientIo>>) {
    if links.contains(trigger.entity) {
        diary("reached the host");
    }
}

fn lost(trigger: On<Add<Disconnected>>, links: Query<&Disconnected, With<SteamClientIo>>) {
    if let Ok(gone) = links.get(trigger.entity) {
        diary(&format!("lost the host: {:?}", gone.reason));
    }
}

/// Steam's matchmaking interface, for the three calls steamworks-rs 0.13 does
/// not wrap: who may join, how many, and an invite to one friend.
fn raw() -> *mut steamworks::sys::ISteamMatchmaking {
    // SAFETY: Steam is up while `Lobbies` exists, which every caller holds.
    unsafe { steamworks::sys::SteamAPI_SteamMatchmaking_v009() }
}

fn lobby_type(who: Who) -> LobbyType {
    match who {
        Who::Friends => LobbyType::FriendsOnly,
        Who::Invited => LobbyType::Private,
        Who::Anyone => LobbyType::Public,
    }
}

fn set_who(lobby: LobbyId, who: Who) {
    use steamworks::sys::ELobbyType;
    let ty = match who {
        Who::Friends => ELobbyType::k_ELobbyTypeFriendsOnly,
        Who::Invited => ELobbyType::k_ELobbyTypePrivate,
        Who::Anyone => ELobbyType::k_ELobbyTypePublic,
    };
    // SAFETY: a lobby id Steam gave this process, on its own interface.
    unsafe { steamworks::sys::SteamAPI_ISteamMatchmaking_SetLobbyType(raw(), lobby.raw(), ty) };
}

fn set_seats(lobby: LobbyId, seats: u32) {
    // SAFETY: as `set_who`.
    unsafe {
        steamworks::sys::SteamAPI_ISteamMatchmaking_SetLobbyMemberLimit(
            raw(),
            lobby.raw(),
            seats as i32,
        )
    };
}

fn invite(lobby: LobbyId, friend: u64) {
    // SAFETY: as `set_who`.
    unsafe {
        steamworks::sys::SteamAPI_ISteamMatchmaking_InviteUserToLobby(raw(), lobby.raw(), friend)
    };
}

/// The lobby this machine is in, whichever end of it.
fn current(open: Option<&Open>, joining: Option<&Joining>) -> Option<LobbyId> {
    open.map(|open| open.0)
        .or(joining.map(|joining| joining.lobby))
}

#[allow(clippy::too_many_arguments)]
fn asked(
    mut asks: MessageReader<RoomAsked>,
    lobbies: Res<Lobbies>,
    open: Option<Res<Open>>,
    joining: Option<Res<Joining>>,
    making: Option<Res<Making>>,
    room: Option<ResMut<Room>>,
    mut invited: ResMut<Asked>,
    mut menu: ResMut<Menu>,
    mut next: ResMut<NextState<Way>>,
    roster: Res<Roster>,
    mut bans: ResMut<Bans>,
    mut reports: ResMut<Reports>,
    mut looking: ResMut<Looking>,
    mut friends_rooms: ResMut<FriendsRooms>,
    mut commands: Commands,
) {
    let mut room = room;
    let matchmaking = lobbies.client.matchmaking();
    for ask in asks.read() {
        let lobby = current(open.as_deref(), joining.as_deref());
        match *ask {
            RoomAsked::Open if lobby.is_none() && making.is_none() => {
                let made = Room::hosted();
                let tx = lobbies.tx.clone();
                matchmaking.create_lobby(lobby_type(made.who), made.seats, move |made| {
                    let _ = tx.send(Heard::Created(made.map_err(|error| error.to_string())));
                });
                invited.0.clear();
                commands.insert_resource(made);
                commands.insert_resource(Making);
            }
            RoomAsked::Open => {}
            RoomAsked::Start => {
                if open.is_some() {
                    commands.insert_resource(Hosting);
                    next.set(Way::Alone);
                }
            }
            RoomAsked::Invite => {
                if let Some(open) = open.as_deref() {
                    lobbies.client.friends().activate_invite_dialog(open.0);
                }
            }
            RoomAsked::InviteFriend(friend) => {
                if let Some(open) = open.as_deref()
                    && !invited.0.contains(&friend)
                {
                    invite(open.0, friend);
                    invited.0.push(friend);
                    diary(&format!("invited {friend}"));
                }
            }
            RoomAsked::Who => {
                if let (Some(open), Some(room)) = (open.as_deref(), room.as_deref_mut()) {
                    room.who = room.who.next();
                    set_who(open.0, room.who);
                    matchmaking.set_lobby_data(open.0, WHO, room.who.word());
                }
            }
            RoomAsked::Seats => {
                if let (Some(open), Some(room)) = (open.as_deref(), room.as_deref_mut()) {
                    let seats = room::more_seats(room.seats).max(room.members.len() as u32);
                    room.seats = seats;
                    set_seats(open.0, seats);
                    matchmaking.set_lobby_data(open.0, SEATS, &seats.to_string());
                }
            }
            RoomAsked::TurnOut(guest, out) => {
                let Some(open) = open.as_deref() else {
                    continue;
                };
                // The world first, which a modified client cannot ignore;
                // then the lobby's word, which sends an honest one home.
                match out {
                    Out::Kicked => roster.kick(guest),
                    Out::Barred => {
                        roster.bar(guest);
                        let name = room
                            .as_deref()
                            .and_then(|room| room.members.iter().find(|member| member.id == guest))
                            .map(|member| member.name.clone())
                            .unwrap_or_default();
                        if bans.add(guest, name) {
                            bans.save();
                        }
                    }
                }
                let said = matchmaking
                    .lobby_data(open.0, out.key())
                    .unwrap_or_default();
                matchmaking.set_lobby_data(open.0, out.key(), &room::listed_out(&said, guest, out));
                diary(&format!("turned out {guest}: {out:?}"));
            }
            RoomAsked::Report(member) => {
                if let Some(room) = room.as_deref_mut() {
                    room.reporting = (room.reporting != Some(member)).then_some(member);
                }
            }
            RoomAsked::ReportAs(member, reason) => {
                let Some(room) = room.as_deref_mut() else {
                    continue;
                };
                room.reporting = None;
                if !room.reported.contains(&member) {
                    reports.queue(Complaint {
                        target: member,
                        lobby: lobby.map(|lobby| lobby.raw()),
                        reason,
                        fresh: false,
                    });
                }
            }
            RoomAsked::LetBackIn(guest) => {
                roster.unbar(guest);
                if bans.lift(guest) {
                    bans.save();
                }
                if let Some(open) = open.as_deref() {
                    let said = matchmaking
                        .lobby_data(open.0, Out::Barred.key())
                        .unwrap_or_default();
                    matchmaking.set_lobby_data(
                        open.0,
                        Out::Barred.key(),
                        &room::unlisted(&said, guest),
                    );
                }
                diary(&format!("let {guest} back in"));
            }
            RoomAsked::LookForFriends => {
                look(&lobbies, lobby, &mut looking, &mut friends_rooms);
            }
            RoomAsked::JoinFriend(friends) => {
                let _ = lobbies.tx.send(Heard::Invited(LobbyId::from_raw(friends)));
            }
            RoomAsked::Leave => {
                if let Some(lobby) = lobby {
                    matchmaking.leave_lobby(lobby);
                    diary(&format!("left lobby {} from the room", lobby.raw()));
                }
                if open.is_some() {
                    lobbies.client.friends().set_rich_presence("connect", None);
                }
                commands.remove_resource::<Open>();
                commands.remove_resource::<Joining>();
                commands.remove_resource::<Room>();
                menu.turn_to(Page::Front);
            }
        }
    }
}

/// Asks Steam for the data of each lobby a friend playing this game is in;
/// [`hear`] lists each as it comes.
fn look(lobbies: &Lobbies, mine: Option<LobbyId>, looking: &mut Looking, rooms: &mut FriendsRooms) {
    let played = lobbies
        .client
        .friends()
        .get_friends(FriendFlags::IMMEDIATE)
        .into_iter()
        .filter_map(|friend| {
            let game = friend.game_played()?;
            Some((game.game.app_id().0, game.lobby.raw(), friend.name()))
        });
    looking.0 = friends_lobbies(
        lobbies.client.utils().app_id().0,
        mine.map(|mine| mine.raw()),
        played,
    );
    rooms
        .0
        .retain(|room| looking.0.iter().any(|(lobby, _)| *lobby == room.lobby));
    for (lobby, _) in &looking.0 {
        // SAFETY: as `set_who`, for a lobby id Steam gave of a friend.
        unsafe { steamworks::sys::SteamAPI_ISteamMatchmaking_RequestLobbyData(raw(), *lobby) };
    }
}

/// Friends' rooms looked for each time the front page comes up.
#[allow(clippy::too_many_arguments)]
fn look_on_front(
    lobbies: Res<Lobbies>,
    way: Res<State<Way>>,
    menu: Res<Menu>,
    room: Option<Res<Room>>,
    open: Option<Res<Open>>,
    joining: Option<Res<Joining>>,
    mut looking: ResMut<Looking>,
    mut rooms: ResMut<FriendsRooms>,
    mut was: Local<bool>,
) {
    let front = *way.get() == Way::Choosing && menu.page == Page::Front && room.is_none();
    if front && !*was {
        let mine = current(open.as_deref(), joining.as_deref());
        look(&lobbies, mine, &mut looking, &mut rooms);
    }
    *was = front;
}

/// Steam's cache of the lobby, read into the room the menu draws. A member
/// follows the host in when they start, and leaves when they go.
#[allow(clippy::too_many_arguments)]
fn keep_room(
    lobbies: Res<Lobbies>,
    open: Option<Res<Open>>,
    joining: Option<Res<Joining>>,
    invited: Res<Asked>,
    bans: Res<Bans>,
    time: Res<Time<Real>>,
    mut room: ResMut<Room>,
    mut menu: ResMut<Menu>,
    mut next: ResMut<NextState<Way>>,
    mut commands: Commands,
) {
    let Some(lobby) = current(open.as_deref(), joining.as_deref()) else {
        return;
    };
    let matchmaking = lobbies.client.matchmaking();
    let friends = lobbies.client.friends();
    let owner = matchmaking.lobby_owner(lobby);
    if let Some(joining) = joining.as_deref() {
        let gone = match abandoned(owner, joining) {
            true => Some(front::ROOM_CLOSED),
            false => sent_off(&lobbies, joining).map(Out::told),
        };
        if let Some(said) = gone {
            diary(&format!("out of {}: {said}", lobby.raw()));
            matchmaking.leave_lobby(lobby);
            commands.remove_resource::<Joining>();
            commands.remove_resource::<Room>();
            menu.turn_to(Page::Front);
            menu.say(said, time.elapsed_secs());
            return;
        }
        if matchmaking.lobby_data(lobby, STARTED).as_deref() == Some("1") {
            diary(&format!("{} started; dialling", owner.raw()));
            next.set(Way::Lobby);
            return;
        }
    }

    let members = matchmaking.lobby_members(lobby);
    let mut kept = room.clone();
    kept.members = members
        .iter()
        .map(|id| Member {
            id: id.raw(),
            name: friends.get_friend(*id).name(),
            host: *id == owner,
        })
        .collect();
    kept.members.sort_by_key(|member| !member.host);
    if joining.is_some() {
        if let Some(who) = matchmaking.lobby_data(lobby, WHO) {
            kept.who = Who::from_word(&who);
        }
        if let Some(seats) = matchmaking
            .lobby_data(lobby, SEATS)
            .and_then(|seats| seats.parse().ok())
        {
            kept.seats = seats;
        }
    } else {
        let mut online: Vec<Friend> = friends
            .get_friends(FriendFlags::IMMEDIATE)
            .into_iter()
            .filter(|friend| {
                !matches!(
                    friend.state(),
                    FriendState::Offline | FriendState::Invisible
                )
            })
            .filter(|friend| !members.contains(&friend.id()))
            .map(|friend| Friend {
                id: friend.id().raw(),
                asked: invited.0.contains(&friend.id().raw()),
                name: friend.name(),
            })
            .collect();
        online.sort_by_key(|friend| friend.name.to_lowercase());
        // The rest are a click away in Steam's own invite dialog.
        online.truncate(FRIENDS_SHOWN);
        kept.friends = online;
        kept.banned = bans
            .0
            .iter()
            .map(|banned| Member {
                id: banned.id,
                name: banned.name.clone(),
                host: false,
            })
            .collect();
    }
    room.set_if_neq(kept);
}

/// Whether the world a member is in, or waiting on, has lost its host: Steam
/// hands a lobby to another member when its owner leaves it.
fn abandoned(owner: SteamId, joining: &Joining) -> bool {
    owner != joining.owner
}

/// Whether the host has turned this machine out of the lobby it joined.
fn sent_off(lobbies: &Lobbies, joining: &Joining) -> Option<Out> {
    let matchmaking = lobbies.client.matchmaking();
    let said = |out: Out| {
        matchmaking
            .lobby_data(joining.lobby, out.key())
            .unwrap_or_default()
    };
    room::turned_out(
        lobbies.client.user().steam_id().raw(),
        &said(Out::Kicked),
        &joining.seen_kicks,
        &said(Out::Barred),
    )
}

/// A friend's world that closed mid-play, or whose host turned this machine
/// out, is left for the menu, which says so. Without it the guest redialled a host who had gone, every fifteen seconds,
/// for as long as they waited, told only that the server was unreachable.
fn host_gone(
    lobbies: Res<Lobbies>,
    joining: Res<Joining>,
    time: Res<Time<Real>>,
    mut menu: ResMut<Menu>,
    mut next: ResMut<NextState<Way>>,
) {
    let owner = lobbies.client.matchmaking().lobby_owner(joining.lobby);
    let said = match abandoned(owner, &joining) {
        true => front::ROOM_CLOSED,
        false => match sent_off(&lobbies, &joining) {
            Some(out) => out.told(),
            None => return,
        },
    };
    diary(&format!("out of {} mid-play: {said}", joining.lobby.raw()));
    menu.turn_to(Page::Front);
    menu.say(said, time.elapsed_secs());
    next.set(Way::Choosing);
}

/// Only with the server up: a member who dialled sooner would find nobody.
fn announce(lobbies: Res<Lobbies>, open: Res<Open>, mut commands: Commands) {
    lobbies
        .client
        .matchmaking()
        .set_lobby_data(open.0, STARTED, "1");
    commands.insert_resource(Announced);
    diary(&format!("lobby {} told the world is up", open.0.raw()));
}

#[allow(clippy::too_many_arguments)]
fn hear(
    lobbies: Res<Lobbies>,
    time: Res<Time<Real>>,
    way: Res<State<Way>>,
    open: Option<Res<Open>>,
    joining: Option<Res<Joining>>,
    room: Option<ResMut<Room>>,
    mut next: ResMut<NextState<Way>>,
    mut menu: ResMut<Menu>,
    roster: Res<Roster>,
    bans: Res<Bans>,
    mut looking: ResMut<Looking>,
    mut friends_rooms: ResMut<FriendsRooms>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    let mut room = room;
    let matchmaking = lobbies.client.matchmaking();
    for heard in lobbies.rx.try_iter() {
        match heard {
            Heard::Created(Ok(lobby)) => {
                commands.remove_resource::<Making>();
                let Some(room) = room.as_deref_mut().filter(|room| room.hosting) else {
                    diary(&format!(
                        "lobby {} came after the room was left",
                        lobby.raw()
                    ));
                    matchmaking.leave_lobby(lobby);
                    continue;
                };
                for (key, value) in room_data(room.who.word(), &room.seats.to_string()) {
                    matchmaking.set_lobby_data(lobby, key, &value);
                }
                // Barred before anybody can dial, and said, so an honest
                // client that was banned last time leaves at once.
                for banned in &bans.0 {
                    roster.bar(banned.id);
                }
                matchmaking.set_lobby_data(lobby, Out::Barred.key(), &bans.listed());
                let connect = format!("{CONNECT_LOBBY} {}", lobby.raw());
                lobbies
                    .client
                    .friends()
                    .set_rich_presence("connect", Some(&connect));
                room.open = true;
                commands.insert_resource(Open(lobby));
                diary(&format!("opened lobby {}", lobby.raw()));
            }
            Heard::Created(Err(error)) => {
                diary(&format!("no lobby: {error}"));
                commands.remove_resource::<Making>();
                commands.remove_resource::<Room>();
                menu.turn_to(Page::Front);
                menu.say(front::LOBBY_GONE, now);
            }
            Heard::Invited(lobby) if *way.get() == Way::Choosing => {
                diary(&format!("invited to lobby {}", lobby.raw()));
                // One room at a time: the one this machine was in goes first.
                if let Some(mine) = current(open.as_deref(), joining.as_deref()) {
                    matchmaking.leave_lobby(mine);
                    lobbies.client.friends().set_rich_presence("connect", None);
                    commands.remove_resource::<Open>();
                    commands.remove_resource::<Joining>();
                    commands.remove_resource::<Room>();
                }
                let tx = lobbies.tx.clone();
                matchmaking.join_lobby(lobby, move |entered| {
                    let entered = entered.map_err(|()| "steam refused".to_string());
                    let _ = tx.send(Heard::Entered(entered));
                });
            }
            Heard::Invited(lobby) => {
                diary(&format!("invite to {} while playing: ignored", lobby.raw()));
            }
            Heard::Entered(Ok(lobby)) => {
                let said = matchmaking.lobby_data(lobby, PROTOCOL);
                if !same_protocol(said.as_deref()) {
                    diary(&format!("lobby speaks protocol {said:?}"));
                    matchmaking.leave_lobby(lobby);
                    menu.say(front::LOBBY_STALE, now);
                    continue;
                }
                let mode = matchmaking.lobby_data(lobby, MODE_KEY);
                if !same_mode(mode.as_deref()) {
                    diary(&format!("lobby is a {mode:?} room"));
                    matchmaking.leave_lobby(lobby);
                    menu.say(front::LOBBY_GONE, now);
                    continue;
                }
                let seed = matchmaking.lobby_data(lobby, SEED);
                if !same_seed(seed.as_deref()) {
                    diary(&format!("lobby stands on seed {seed:?}"));
                    matchmaking.leave_lobby(lobby);
                    menu.say(front::LOBBY_SEED, now);
                    continue;
                }
                let owner = matchmaking.lobby_owner(lobby);
                diary(&format!("joined lobby of {}", owner.raw()));
                let joining = Joining {
                    lobby,
                    owner,
                    seen_kicks: matchmaking
                        .lobby_data(lobby, Out::Kicked.key())
                        .unwrap_or_default(),
                };
                if let Some(out) = sent_off(&lobbies, &joining) {
                    diary(&format!("refused by lobby {}: {out:?}", lobby.raw()));
                    matchmaking.leave_lobby(lobby);
                    menu.say(out.told(), now);
                    continue;
                }
                commands.insert_resource(joining);
                // A world already open is walked into; one still gathering
                // is waited on in its room.
                if matchmaking.lobby_data(lobby, STARTED).as_deref() == Some("1") {
                    next.set(Way::Lobby);
                } else {
                    commands.insert_resource(Room::joined());
                    menu.turn_to(Page::Seat);
                }
            }
            Heard::Data(lobby, got) => {
                let Some(at) = looking.0.iter().position(|(at, _)| *at == lobby.raw()) else {
                    continue;
                };
                let (_, friends) = looking.0.remove(at);
                let listed = got
                    .then(|| {
                        friends_room(lobby.raw(), friends, |key| {
                            matchmaking.lobby_data(lobby, key)
                        })
                    })
                    .flatten();
                match listed {
                    Some(listed) => friends_rooms.told(listed),
                    None => friends_rooms.0.retain(|room| room.lobby != lobby.raw()),
                }
            }
            Heard::Entered(Err(error)) => {
                diary(&format!("could not join: {error}"));
                menu.say(front::LOBBY_GONE, now);
            }
        }
    }
}

/// Friends see the lobby gone with the world, and a join waits on a new one.
fn close(
    lobbies: Res<Lobbies>,
    open: Option<Res<Open>>,
    joining: Option<Res<Joining>>,
    roster: Res<Roster>,
    mut invited: ResMut<Asked>,
    mut commands: Commands,
) {
    let matchmaking = lobbies.client.matchmaking();
    if let Some(open) = open {
        matchmaking.leave_lobby(open.0);
        lobbies.client.friends().set_rich_presence("connect", None);
        diary(&format!("closed lobby {}", open.0.raw()));
    }
    if let Some(joining) = joining {
        matchmaking.leave_lobby(joining.lobby);
        diary(&format!("left lobby {}", joining.lobby.raw()));
    }
    roster.close();
    invited.0.clear();
    commands.remove_resource::<Open>();
    commands.remove_resource::<Joining>();
    commands.remove_resource::<Room>();
    commands.remove_resource::<Making>();
    commands.remove_resource::<Announced>();
}

fn keep_roster(lobbies: Res<Lobbies>, open: Res<Open>, roster: Res<Roster>) {
    let friends = lobbies.client.friends();
    let matchmaking = lobbies.client.matchmaking();
    let members = matchmaking.lobby_members(open.0);
    let mut barred = matchmaking
        .lobby_data(open.0, Out::Barred.key())
        .unwrap_or_default();
    let before = barred.clone();
    for member in &members {
        if blocked(&friends.get_friend(*member)) {
            roster.bar(member.raw());
            barred = room::listed_out(&barred, member.raw(), Out::Barred);
        }
    }
    if barred != before {
        diary("refused somebody blocked on steam");
        matchmaking.set_lobby_data(open.0, Out::Barred.key(), &barred);
    }
    roster.set(
        members
            .into_iter()
            .map(|id| (id.raw(), friends.get_friend(id).name())),
    );
}

pub(super) fn dial(
    joining: Option<Res<Joining>>,
    time: Res<Time<Real>>,
    mut status: ResMut<Status>,
    mut commands: Commands,
) {
    let Some(joining) = joining else {
        return;
    };
    let now = time.elapsed_secs_f64();
    if matches!(*status, Status::Waiting { until, .. } if now < until) {
        return;
    }
    let client = commands
        .spawn((
            Name::from("lobby host"),
            Client,
            ReplicationReceiver,
            SteamClientIo {
                target: ConnectTarget::Peer {
                    steam_id: joining.owner,
                    virtual_port: PORT,
                },
                config: SessionConfig::default(),
            },
        ))
        .id();
    commands.trigger(Connect { entity: client });
    commands.insert_resource(Opened::new(client, now));
    *status = Status::Dialing;
    diary(&format!("dialling {}", joining.owner.raw()));
}

/// The door forgets a room after ninety seconds without word of it.
const LIST_EVERY: Duration = Duration::from_secs(30);

/// How soon a change to the room reaches the list.
const LIST_LOOK_EVERY: Duration = Duration::from_secs(1);

/// After a failed word to the door, before trying again: a door that is down
/// is not asked every second by every host.
const LIST_RETRY: Duration = Duration::from_secs(15);

const LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// Short: it is the last thing a quitting game does, and the door forgets the
/// room in ninety seconds anyway.
const UNLIST_TIMEOUT: Duration = Duration::from_secs(2);

const TICKET_WAIT: Duration = Duration::from_secs(3);

/// A room as the door's list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Notice {
    lobby: u64,
    host_name: String,
    seats_taken: u32,
    seats_total: u32,
    started: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tell {
    Announce(Notice),
    Withdraw(u64),
    Nothing,
}

/// What the door was last told, and the ticket it was told with. One ticket
/// serves every refresh until the door stops accepting it.
#[derive(Resource, Default)]
struct Listed {
    told: Option<Notice>,
    told_at: f64,
    quiet_until: f64,
    ticket: Option<SteamTicket>,
    telling: Option<Receiver<Told>>,
}

#[derive(Debug)]
struct Told {
    ticket: Option<SteamTicket>,
    outcome: Result<(), Unheard>,
}

#[derive(Debug, PartialEq, Eq)]
enum Unheard {
    /// The door would not vouch for the ticket: a fresh one is asked next time.
    Ticket,
    Other(String),
}

/// Only a hosted room whose Who is Anyone. A friends' or invited room is
/// never offered to strangers.
fn notice(
    lobby: Option<u64>,
    room: Option<&Room>,
    started: bool,
    members: usize,
    host_name: &str,
) -> Option<Notice> {
    let room = room.filter(|room| room.hosting && room.who == Who::Anyone)?;
    let seats_total = room.seats;
    Some(Notice {
        lobby: lobby?,
        host_name: host_name.to_string(),
        seats_taken: u32::try_from(members)
            .unwrap_or(u32::MAX)
            .clamp(1, seats_total.max(1)),
        seats_total,
        started,
    })
}

/// A change is told at once and an unchanged room every [`LIST_EVERY`], so
/// the door's list neither lags the room nor forgets it.
fn due(wanted: Option<&Notice>, listed: &Listed, now: f64) -> Tell {
    if now < listed.quiet_until {
        return Tell::Nothing;
    }
    match (wanted, listed.told.as_ref()) {
        (Some(wanted), Some(told))
            if wanted == told && now - listed.told_at < LIST_EVERY.as_secs_f64() =>
        {
            Tell::Nothing
        }
        (Some(wanted), _) => Tell::Announce(wanted.clone()),
        (None, Some(told)) => Tell::Withdraw(told.lobby),
        (None, None) => Tell::Nothing,
    }
}

/// The door's own address, beside the `/token` the game already knocks on,
/// so a run pointed at a local server announces there and not to the live one.
fn lobbies_url(door: &str) -> Option<String> {
    door.strip_suffix("/token")
        .map(|base| format!("{base}/lobbies"))
}

/// The door's report desk, beside its list.
fn reports_url(door: &str) -> Option<String> {
    door.strip_suffix("/token")
        .map(|base| format!("{base}/reports"))
}

fn complaint(ticket: &SteamTicket, target: u64, lobby: Option<u64>, reason: Reason) -> String {
    serde_json::json!({
        "ticket": ticket.hex,
        "app_id": ticket.app,
        "target_steamid": target.to_string(),
        "lobby_id": lobby.map(|lobby| lobby.to_string()),
        "reason": reason.word(),
    })
    .to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Complaint {
    target: u64,
    lobby: Option<u64>,
    reason: Reason,
    /// The ticket last filed with was refused: ask Steam for a new one.
    fresh: bool,
}

/// Reports filed one at a time, since a second ask of Steam cancels the
/// first. A member counts as reported only once the door says so.
#[derive(Resource, Default)]
struct Reports {
    waiting: VecDeque<Complaint>,
    filing: Option<Filing>,
    ticket: Option<SteamTicket>,
}

struct Filing {
    complaint: Complaint,
    /// Waiting on Steam: the list must not ask over it.
    asked: bool,
    told: Receiver<Told>,
}

#[derive(Debug)]
enum Ticketed {
    Have(SteamTicket),
    Ask,
    Wait,
}

impl Reports {
    fn queue(&mut self, complaint: Complaint) {
        let target = complaint.target;
        let pending = self.waiting.iter().any(|waiting| waiting.target == target)
            || self
                .filing
                .as_ref()
                .is_some_and(|filing| filing.complaint.target == target);
        if !pending {
            self.waiting.push_back(complaint);
        }
    }

    fn asking(&self) -> bool {
        self.filing.as_ref().is_some_and(|filing| filing.asked)
    }

    /// The listing's ticket or the last report's; a new ask only while the
    /// list is not asking for one itself.
    fn ticket_for(&self, complaint: &Complaint, listed: &Listed) -> Ticketed {
        if self.filing.is_some() {
            return Ticketed::Wait;
        }
        if !complaint.fresh
            && let Some(ticket) = listed.ticket.as_ref().or(self.ticket.as_ref())
        {
            return Ticketed::Have(ticket.clone());
        }
        if listed.telling.is_some() && listed.ticket.is_none() {
            return Ticketed::Wait;
        }
        Ticketed::Ask
    }

    /// The door's answer: `true` when the target is now reported.
    fn settle(&mut self, complaint: Complaint, told: Told) -> bool {
        match told.outcome {
            Ok(()) => {
                self.ticket = told.ticket;
                true
            }
            Err(Unheard::Ticket) if !complaint.fresh => {
                self.ticket = None;
                self.waiting.push_front(Complaint {
                    fresh: true,
                    ..complaint
                });
                false
            }
            Err(unheard) => {
                if unheard == Unheard::Ticket {
                    self.ticket = None;
                }
                diary(&format!("the door did not take the report: {unheard:?}"));
                false
            }
        }
    }
}

fn file_reports(
    steam: Option<Res<super::steam::Steam>>,
    listed: Res<Listed>,
    room: Option<ResMut<Room>>,
    mut reports: ResMut<Reports>,
) {
    if let Some(filing) = &reports.filing {
        let told = match filing.told.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => return,
            Ok(told) => told,
            Err(crossbeam_channel::TryRecvError::Disconnected) => Told {
                ticket: None,
                outcome: Err(Unheard::Other("the filing thread died".to_string())),
            },
        };
        let complaint = filing.complaint;
        reports.filing = None;
        diary(&format!(
            "reported {} for {:?}: {:?}",
            complaint.target, complaint.reason, told.outcome
        ));
        if reports.settle(complaint, told)
            && let Some(mut room) = room
            && !room.reported.contains(&complaint.target)
        {
            room.reported.push(complaint.target);
        }
    }

    let Some(complaint) = reports.waiting.front().copied() else {
        return;
    };
    let url = super::admission::door().and_then(|door| reports_url(&door));
    let (Some(url), Some(steam)) = (url, steam.as_deref()) else {
        reports.waiting.pop_front();
        diary(&format!("no door to report {} to", complaint.target));
        return;
    };
    let (ticket, asked) = match reports.ticket_for(&complaint, &listed) {
        Ticketed::Wait => return,
        Ticketed::Have(ticket) => (Some(ticket), None),
        Ticketed::Ask => (None, Some(steam.ask())),
    };
    reports.waiting.pop_front();
    reports.filing = Some(Filing {
        complaint,
        asked: asked.is_some(),
        told: file_report(url, ticket, asked, complaint),
    });
}

/// Off the frame, as the list is told: a report costs the room nothing.
fn file_report(
    url: String,
    ticket: Option<SteamTicket>,
    asked: Option<Receiver<SteamTicket>>,
    complaint: Complaint,
) -> Receiver<Told> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let ticket = ticket.or_else(|| asked?.recv_timeout(TICKET_WAIT).ok());
        let outcome = match &ticket {
            None => Err(Unheard::Other("steam made no ticket".to_string())),
            Some(ticket) => send(
                "POST",
                &url,
                &self::complaint(ticket, complaint.target, complaint.lobby, complaint.reason),
                LIST_TIMEOUT,
            ),
        };
        let _ = tx.send(Told { ticket, outcome });
    });
    rx
}

fn announcement(notice: &Notice, ticket: &SteamTicket) -> String {
    serde_json::json!({
        "ticket": ticket.hex,
        "app_id": ticket.app,
        "lobby_id": notice.lobby,
        "host_name": notice.host_name,
        "seats_taken": notice.seats_taken,
        "seats_total": notice.seats_total,
        "started": notice.started,
        "protocol": protocol(),
        "mode": MODE,
    })
    .to_string()
}

fn withdrawal(ticket: &SteamTicket) -> String {
    serde_json::json!({ "ticket": ticket.hex, "app_id": ticket.app }).to_string()
}

fn send(method: &str, url: &str, body: &str, timeout: Duration) -> Result<(), Unheard> {
    ureq::request(method, url)
        .timeout(timeout)
        .set("Content-Type", "application/json")
        .send_string(body)
        .map(|_| ())
        .map_err(|error| match error {
            ureq::Error::Status(401, _) => Unheard::Ticket,
            error => Unheard::Other(error.to_string()),
        })
}

/// Off the frame, as the knock is: the door being slow or gone never holds
/// up the room, and only ever costs the listing.
fn tell(
    tell: Tell,
    url: String,
    ticket: Option<SteamTicket>,
    asked: Option<Receiver<SteamTicket>>,
) -> Receiver<Told> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let ticket = ticket.or_else(|| asked?.recv_timeout(TICKET_WAIT).ok());
        let outcome = match (&tell, &ticket) {
            (_, None) => Err(Unheard::Other("steam made no ticket".to_string())),
            (Tell::Announce(notice), Some(ticket)) => {
                send("POST", &url, &announcement(notice, ticket), LIST_TIMEOUT)
            }
            (Tell::Withdraw(lobby), Some(ticket)) => send(
                "DELETE",
                &format!("{url}/{lobby}"),
                &withdrawal(ticket),
                LIST_TIMEOUT,
            ),
            (Tell::Nothing, Some(_)) => Ok(()),
        };
        let _ = tx.send(Told { ticket, outcome });
    });
    rx
}

fn list_room(
    lobbies: Res<Lobbies>,
    steam: Option<Res<super::steam::Steam>>,
    open: Option<Res<Open>>,
    room: Option<Res<Room>>,
    announced: Option<Res<Announced>>,
    time: Res<Time<Real>>,
    reports: Res<Reports>,
    mut listed: ResMut<Listed>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(telling) = &listed.telling {
        let told = match telling.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => return,
            Ok(told) => told,
            Err(crossbeam_channel::TryRecvError::Disconnected) => Told {
                ticket: None,
                outcome: Err(Unheard::Other("the telling thread died".to_string())),
            },
        };
        listed.telling = None;
        listed.ticket = told.ticket;
        if let Err(unheard) = told.outcome {
            diary(&format!("the door's list did not hear: {unheard:?}"));
            if unheard == Unheard::Ticket {
                listed.ticket = None;
            }
            // Told again from scratch once the door can be reached.
            listed.told = None;
            listed.quiet_until = now + LIST_RETRY.as_secs_f64();
        }
    }

    let Some(url) = super::admission::door().and_then(|door| lobbies_url(&door)) else {
        return;
    };
    let Some(steam) = steam else {
        return;
    };
    // A report waiting on Steam: an ask now would cancel its ticket.
    if listed.ticket.is_none() && reports.asking() {
        return;
    }
    let matchmaking = lobbies.client.matchmaking();
    let lobby = open.as_deref().map(|open| open.0);
    let wanted = notice(
        lobby.map(|lobby| lobby.raw()),
        room.as_deref(),
        announced.is_some(),
        lobby.map_or(0, |lobby| matchmaking.lobby_member_count(lobby)),
        &lobbies.client.friends().name(),
    );

    let told = due(wanted.as_ref(), &listed, now);
    match &told {
        Tell::Nothing => return,
        Tell::Announce(notice) => {
            if listed.told.as_ref().map(|told| told.lobby) != Some(notice.lobby) {
                diary(&format!("listing lobby {} for anyone", notice.lobby));
            }
            listed.told = Some(notice.clone());
            listed.told_at = now;
        }
        Tell::Withdraw(lobby) => {
            diary(&format!("taking lobby {lobby} off the list"));
            listed.told = None;
            // Without a ticket nothing was ever listed, so nothing is withdrawn.
            if listed.ticket.is_none() {
                return;
            }
        }
    }
    let asked = listed.ticket.is_none().then(|| steam.ask());
    listed.telling = Some(tell(told, url, listed.ticket.clone(), asked));
}

/// The frame the game quits on, waited for: the thread a later frame would
/// collect never gets one.
fn unlist_on_exit(mut exits: MessageReader<AppExit>, listed: Res<Listed>) {
    if exits.read().next().is_none() {
        return;
    }
    let (Some(told), Some(ticket)) = (&listed.told, &listed.ticket) else {
        return;
    };
    let Some(url) = super::admission::door().and_then(|door| lobbies_url(&door)) else {
        return;
    };
    let _ = send(
        "DELETE",
        &format!("{url}/{}", told.lobby),
        &withdrawal(ticket),
        UNLIST_TIMEOUT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_room_says_its_protocol_and_that_it_is_coop() {
        let data = room_data("friends", "4");
        assert!(data.contains(&(PROTOCOL, protocol())));
        assert!(data.contains(&(MODE_KEY, "coop".to_string())));
        assert!(data.contains(&(SEED, "1592590337".to_string())));
    }

    #[test]
    fn only_a_room_on_this_game_s_land_is_joined() {
        assert!(same_seed(Some("1592590337")));
        assert!(
            same_seed(None),
            "an older host's room is on the default land"
        );
        assert!(!same_seed(Some("7")));
        assert!(!same_seed(Some("land")));
    }

    #[test]
    fn only_a_coop_room_is_joined() {
        assert!(same_mode(Some(MODE)));
        assert!(!same_mode(Some("war")));
        assert!(!same_mode(None));
    }

    #[test]
    fn friends_lobbies_are_this_app_s_each_once_and_never_my_own() {
        let played = [
            (480, 11, "amy".to_string()),
            (7, 12, "bea".to_string()),
            (480, 0, "cy".to_string()),
            (480, 11, "dee".to_string()),
            (480, 13, "eve".to_string()),
            (480, 14, "fay".to_string()),
        ];
        assert_eq!(
            friends_lobbies(480, Some(14), played),
            [
                (11, vec!["amy".to_string(), "dee".to_string()]),
                (13, vec!["eve".to_string()]),
            ]
        );
    }

    #[test]
    fn a_friend_s_room_is_listed_only_if_it_would_be_kept_on_entering() {
        let data = |protocol: String, mode: &'static str, seed: Option<&'static str>| {
            move |key: &str| match key {
                PROTOCOL => Some(protocol.clone()),
                MODE_KEY => Some(mode.to_string()),
                SEATS => Some("4".to_string()),
                STARTED => Some("1".to_string()),
                SEED => seed.map(str::to_string),
                _ => None,
            }
        };
        let amy = || vec!["amy".to_string()];
        let listed = friends_room(9, amy(), data(protocol(), MODE, None)).unwrap();
        assert_eq!(
            listed,
            FriendsRoom {
                lobby: 9,
                friends: amy(),
                seats: 4,
                started: true,
                joinable: true,
            }
        );
        assert_eq!(
            friends_room(9, amy(), data("1".to_string(), MODE, None)),
            None
        );
        assert_eq!(friends_room(9, amy(), data(protocol(), "war", None)), None);
        let elsewhere = friends_room(9, amy(), data(protocol(), MODE, Some("7"))).unwrap();
        assert!(!elsewhere.joinable, "listed, but greyed");
    }

    #[test]
    fn only_this_build_s_protocol_is_joined() {
        assert!(same_protocol(Some(&protocol())));
        assert!(!same_protocol(Some("1")));
        assert!(!same_protocol(None));
    }

    #[test]
    fn a_ban_is_kept_once_lifted_once_and_listed_for_the_lobby() {
        let mut bans = Bans::default();
        assert!(bans.add(7, "griefer".into()));
        assert!(!bans.add(7, "griefer again".into()), "banned once");
        assert!(bans.add(9, String::new()));
        assert_eq!(bans.listed(), "7 9");
        let kept: Bans = serde_json::from_str(&serde_json::to_string(&bans).unwrap()).unwrap();
        assert_eq!(kept, bans, "what is saved reads back");
        assert!(bans.lift(7));
        assert!(!bans.lift(7));
        assert_eq!(bans.listed(), "9");
    }

    #[test]
    fn a_lobby_handed_to_anybody_else_has_lost_its_host() {
        let host = SteamId::from_raw(76_561_197_960_287_930);
        let joining = Joining {
            lobby: LobbyId::from_raw(109_775_241),
            owner: host,
            seen_kicks: String::new(),
        };
        assert!(!abandoned(host, &joining));
        assert!(abandoned(
            SteamId::from_raw(76_561_197_960_287_931),
            &joining
        ));
    }

    #[test]
    fn an_invite_at_launch_names_its_lobby() {
        let args = |said: &[&str]| said.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let found = |said: &[&str]| invited(args(said).into_iter());
        assert_eq!(
            found(&["rareicon", "+connect_lobby", "109775241"]),
            Some(109_775_241)
        );
        assert_eq!(found(&["rareicon"]), None);
        assert_eq!(found(&["rareicon", "+connect_lobby"]), None);
        assert_eq!(found(&["rareicon", "+connect_lobby", "nope"]), None);
    }

    fn anyone(seats: u32) -> Room {
        Room {
            who: Who::Anyone,
            seats,
            ..Room::hosted()
        }
    }

    fn listed_as(told: Option<Notice>, told_at: f64) -> Listed {
        Listed {
            told,
            told_at,
            ..Listed::default()
        }
    }

    #[test]
    fn only_a_hosted_room_open_to_anyone_is_offered() {
        let room = anyone(4);
        let listed = notice(Some(9), Some(&room), false, 2, "alice").unwrap();
        assert_eq!(
            listed,
            Notice {
                lobby: 9,
                host_name: "alice".to_string(),
                seats_taken: 2,
                seats_total: 4,
                started: false,
            }
        );

        for who in [Who::Friends, Who::Invited] {
            let room = Room { who, ..anyone(4) };
            assert_eq!(notice(Some(9), Some(&room), false, 2, "alice"), None);
        }
        let joined = Room {
            who: Who::Anyone,
            ..Room::joined()
        };
        assert_eq!(notice(Some(9), Some(&joined), false, 2, "alice"), None);
        assert_eq!(notice(None, Some(&room), false, 2, "alice"), None);
        assert_eq!(notice(Some(9), None, false, 2, "alice"), None);
    }

    #[test]
    fn the_seats_said_stay_inside_the_room() {
        let room = anyone(3);
        let seats = |members| notice(Some(9), Some(&room), true, members, "a").unwrap();
        assert_eq!(seats(0).seats_taken, 1);
        assert_eq!(seats(7).seats_taken, 3);
        assert!(seats(1).started);
    }

    #[test]
    fn a_room_is_announced_on_opening_on_change_and_on_the_half_minute() {
        let room = notice(Some(9), Some(&anyone(4)), false, 1, "alice").unwrap();
        let every = LIST_EVERY.as_secs_f64();

        assert_eq!(
            due(Some(&room), &listed_as(None, 0.0), 5.0),
            Tell::Announce(room.clone())
        );
        let told = listed_as(Some(room.clone()), 5.0);
        assert_eq!(due(Some(&room), &told, 5.0 + every - 1.0), Tell::Nothing);
        assert_eq!(
            due(Some(&room), &told, 5.0 + every),
            Tell::Announce(room.clone())
        );

        for changed in [
            Notice {
                seats_taken: 2,
                ..room.clone()
            },
            Notice {
                started: true,
                ..room.clone()
            },
            Notice {
                lobby: 10,
                ..room.clone()
            },
        ] {
            assert_eq!(
                due(Some(&changed), &told, 6.0),
                Tell::Announce(changed.clone())
            );
        }
    }

    #[test]
    fn a_room_closed_or_no_longer_open_to_anyone_is_withdrawn_once() {
        let room = notice(Some(9), Some(&anyone(4)), false, 1, "alice").unwrap();
        let told = listed_as(Some(room.clone()), 5.0);
        assert_eq!(due(None, &told, 6.0), Tell::Withdraw(9));

        let friends = Room {
            who: Who::Friends,
            ..anyone(4)
        };
        let wanted = notice(Some(9), Some(&friends), false, 1, "alice");
        assert_eq!(due(wanted.as_ref(), &told, 6.0), Tell::Withdraw(9));

        assert_eq!(due(None, &listed_as(None, 5.0), 6.0), Tell::Nothing);
    }

    #[test]
    fn a_door_that_did_not_hear_is_left_alone_for_a_while() {
        let room = notice(Some(9), Some(&anyone(4)), false, 1, "alice").unwrap();
        let quiet = Listed {
            quiet_until: 20.0,
            ..Listed::default()
        };
        assert_eq!(due(Some(&room), &quiet, 19.0), Tell::Nothing);
        assert_eq!(due(Some(&room), &quiet, 20.0), Tell::Announce(room));
    }

    #[test]
    fn the_list_is_beside_the_door_the_game_already_knocks_on() {
        assert_eq!(
            lobbies_url("https://wss.rareicon.com/token").as_deref(),
            Some("https://wss.rareicon.com/lobbies")
        );
        assert_eq!(
            lobbies_url("http://127.0.0.1:7992/token").as_deref(),
            Some("http://127.0.0.1:7992/lobbies")
        );
        assert_eq!(lobbies_url("http://127.0.0.1:7992/elsewhere"), None);
    }

    #[test]
    fn a_report_goes_beside_the_list_and_names_whom_and_why() {
        assert_eq!(
            reports_url("https://wss.rareicon.com/token").as_deref(),
            Some("https://wss.rareicon.com/reports")
        );
        let ticket = SteamTicket {
            hex: "00ff".to_string(),
            app: crate::facts::STEAM_DEMO,
        };
        let body: serde_json::Value = serde_json::from_str(&complaint(
            &ticket,
            76_561_197_960_287_931,
            Some(109_775_241_000_000_001),
            Reason::Griefing,
        ))
        .unwrap();

        assert_eq!(body["ticket"], "00ff");
        assert_eq!(body["app_id"], crate::facts::STEAM_DEMO);
        assert_eq!(body["target_steamid"], "76561197960287931");
        assert_eq!(body["lobby_id"], "109775241000000001");
        assert_eq!(body["reason"], "griefing");

        let anywhere: serde_json::Value =
            serde_json::from_str(&complaint(&ticket, 1, None, Reason::Other)).unwrap();
        assert!(anywhere["lobby_id"].is_null());
    }

    fn grief(target: u64) -> Complaint {
        Complaint {
            target,
            lobby: None,
            reason: Reason::Griefing,
            fresh: false,
        }
    }

    fn ticket(hex: &str) -> SteamTicket {
        SteamTicket {
            hex: hex.to_string(),
            app: crate::facts::STEAM_DEMO,
        }
    }

    fn filing(complaint: Complaint, asked: bool) -> Filing {
        Filing {
            complaint,
            asked,
            told: crossbeam_channel::bounded(1).1,
        }
    }

    #[test]
    fn a_report_counts_only_once_the_door_takes_it() {
        let mut reports = Reports::default();
        let failed = Told {
            ticket: Some(ticket("aa")),
            outcome: Err(Unheard::Other("door unreachable".to_string())),
        };
        assert!(
            !reports.settle(grief(7), failed),
            "a failure is not a report"
        );
        assert!(reports.waiting.is_empty());

        reports.queue(grief(7));
        assert_eq!(
            reports.waiting.len(),
            1,
            "a failed report can be filed again"
        );

        let taken = Told {
            ticket: Some(ticket("aa")),
            outcome: Ok(()),
        };
        assert!(reports.settle(grief(7), taken));
        assert_eq!(reports.ticket, Some(ticket("aa")));
    }

    #[test]
    fn a_refused_ticket_is_asked_again_once() {
        let mut reports = Reports::default();
        let refused = || Told {
            ticket: Some(ticket("aa")),
            outcome: Err(Unheard::Ticket),
        };
        assert!(!reports.settle(grief(7), refused()));
        assert_eq!(
            reports.waiting.front(),
            Some(&Complaint {
                fresh: true,
                ..grief(7)
            })
        );

        let again = reports.waiting.pop_front().unwrap();
        assert!(!reports.settle(again, refused()));
        assert!(reports.waiting.is_empty());
    }

    #[test]
    fn reports_ask_steam_one_at_a_time() {
        let mut reports = Reports::default();
        let mut listed = Listed::default();
        reports.queue(grief(7));
        reports.queue(grief(8));
        reports.queue(grief(7));
        assert_eq!(reports.waiting.len(), 2, "one report per member in hand");

        assert!(matches!(
            reports.ticket_for(&grief(7), &listed),
            Ticketed::Ask
        ));
        reports.filing = Some(filing(grief(7), true));
        assert!(reports.asking());
        assert!(
            matches!(reports.ticket_for(&grief(8), &listed), Ticketed::Wait),
            "a second ask would cancel the first"
        );

        reports.filing = None;
        reports.ticket = Some(ticket("aa"));
        assert!(matches!(
            reports.ticket_for(&grief(8), &listed),
            Ticketed::Have(have) if have == ticket("aa")
        ));

        reports.ticket = None;
        listed.telling = Some(crossbeam_channel::bounded(1).1);
        assert!(
            matches!(reports.ticket_for(&grief(8), &listed), Ticketed::Wait),
            "the list may be asking"
        );
        listed.ticket = Some(ticket("bb"));
        assert!(matches!(
            reports.ticket_for(&grief(8), &listed),
            Ticketed::Have(have) if have == ticket("bb")
        ));
    }

    #[test]
    fn an_announcement_says_the_room_and_who_vouches_for_it() {
        let room = Notice {
            lobby: 109_775_241_000_000_001,
            host_name: "alice".to_string(),
            seats_taken: 2,
            seats_total: 4,
            started: true,
        };
        let ticket = SteamTicket {
            hex: "00ff".to_string(),
            app: crate::facts::STEAM_DEMO,
        };
        let body: serde_json::Value = serde_json::from_str(&announcement(&room, &ticket)).unwrap();

        assert_eq!(body["ticket"], "00ff");
        assert_eq!(body["app_id"], crate::facts::STEAM_DEMO);
        assert_eq!(body["lobby_id"].as_u64(), Some(109_775_241_000_000_001));
        assert_eq!(body["host_name"], "alice");
        assert_eq!(
            (body["seats_taken"].as_u64(), body["seats_total"].as_u64()),
            (Some(2), Some(4))
        );
        assert_eq!(body["started"], true);
        assert_eq!(body["protocol"], protocol());
        assert_eq!(body["mode"], "coop");
        assert!(
            body.get("host_steamid").is_none(),
            "the door takes the host from the ticket"
        );

        let gone: serde_json::Value = serde_json::from_str(&withdrawal(&ticket)).unwrap();
        assert_eq!(
            gone,
            serde_json::json!({ "ticket": "00ff", "app_id": crate::facts::STEAM_DEMO })
        );
    }
}
