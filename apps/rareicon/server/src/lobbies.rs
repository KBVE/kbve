//! `POST /lobbies`, `DELETE /lobbies/{lobby_id}` and `GET /lobbies`: the rooms
//! hosts have opened to anyone, announced here so rareicon.com can list them.
//! Steam can list public lobbies too, but only to a running game; the site is
//! where a stranger who does not have it open yet looks.
//!
//! The host is whoever Steam says the ticket belongs to, never what the body
//! claims, so nobody can take down somebody else's room. The name shown is
//! the host's own words; the vouched steamid beside it is who they are.
//!
//! Held in this process's memory, which is enough for one door behind
//! wss.rareicon.com. A deployment with more than one replica answering there
//! would need a shared store, or each page would see only the rooms announced
//! to whichever replica it reached. A restart loses the list; hosts announce
//! again within a refresh.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{delete, get};
use axum::{Json, Router};
use bevy::log::{info, warn};
use serde::{Deserialize, Serialize};
use steam_webapi::TICKET_HEX;

use crate::identity::{NAME_CHARS, cleaned};
use crate::steam::Steam;

/// The demo and the store app, from `web/astro/src/data/facts.json`. A
/// Playtest's lobby is not for strangers, so it is not listed even when the
/// door would admit its player.
const APPS: [u32; 2] = [3_791_950, 2_238_370];

/// The co-op room. War Sim keeps its own lobby for a match whose sides are
/// picked, and a stranger walking into it would be a third side.
const MODE: &str = "coop";

/// Three missed refreshes: a host whose game died stops being offered to
/// strangers within a minute and a half.
const LIFETIME: Duration = Duration::from_secs(90);

/// How long Steam's word on a ticket is reused, so a host refreshing every
/// thirty seconds asks Steam once in ten refreshes rather than every time.
const VOUCHED_FOR: Duration = Duration::from_secs(300);

/// Bounds memory against a flood of hosts. A host already listed can always
/// refresh; only a new one is turned away.
const MOST_LISTED: usize = 500;

/// Each entry holds a ticket of up to 5 KB.
const MOST_VOUCHED: usize = 2_000;

/// A ticket is at most 5120 hex characters and the rest is small; anything
/// larger is not an announcement.
const BODY_BYTES: usize = 16 * 1024;

/// New rooms a host may list in [`NEW_ROOMS_WITHIN`]. Refreshing one is not a
/// new room; closing it and opening another to sit at the top of the list,
/// or to shed the reports against it, is.
const NEW_ROOMS: usize = 6;
const NEW_ROOMS_WITHIN: Duration = Duration::from_secs(600);

/// The game tells a change at once and an unchanged room every thirty
/// seconds, so a room told twice inside this is not the game.
const REFRESH_FLOOR: Duration = Duration::from_secs(1);

/// Tickets Steam would not vouch for, per address, in [`UNVOUCHED_WITHIN`].
/// Each one cost a Steam Web API call, and the key's quota is shared with
/// admission.
const UNVOUCHED: usize = 10;
const UNVOUCHED_WITHIN: Duration = Duration::from_secs(60);

/// Bounds the address book against a spray of addresses.
const MOST_ADDRESSES: usize = 10_000;

/// How often the denylist is read again: a ConfigMap edit reaches the pod's
/// file within a minute or so, and is honoured within this after.
const DENY_EVERY: Duration = Duration::from_secs(60);

const WORLD_CHARS: usize = 48;
const SEATS: RangeInclusive<u32> = 2..=8;

/// A u64 in decimal, as the lobby's own `protocol` data says it.
const PROTOCOL_CHARS: RangeInclusive<usize> = 1..=20;

/// Who Steam says a ticket belongs to, boxed so the tests can stand in for
/// Steam without a network.
pub type Verdict = Pin<Box<dyn Future<Output = Option<u64>> + Send>>;
pub type Verify = Arc<dyn Fn(String, u32) -> Verdict + Send + Sync>;

/// `None` without Steam configured: nobody can be vouched for, so nothing is
/// listed rather than everything on the body's word.
pub fn verifier(steam: Option<Steam>) -> Option<Verify> {
    let steam = steam?;
    Some(Arc::new(move |ticket: String, app: u32| -> Verdict {
        let steam = steam.clone();
        Box::pin(async move { steam.steamid(&ticket, app).await })
    }))
}

pub struct Board {
    verify: Option<Verify>,
    /// Read by [`denylist`]: never listed, and refused a token.
    deny_file: Option<PathBuf>,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// By host: one room each, so a new lobby replaces the one before it.
    listed: HashMap<u64, Listing>,
    vouched: HashMap<(String, u32), (u64, Instant)>,
    /// When each host last listed a new room, within [`NEW_ROOMS_WITHIN`].
    opened: HashMap<u64, VecDeque<Instant>>,
    /// When each address last sent a ticket Steam would not vouch for.
    unvouched: HashMap<IpAddr, VecDeque<Instant>>,
    denied: Denylist,
    denied_read: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq)]
struct Listing {
    app_id: u32,
    lobby_id: u64,
    host_name: String,
    seats_taken: u32,
    seats_total: u32,
    started: bool,
    protocol: String,
    world: Option<String>,
    seed: Option<u64>,
    opened: Instant,
    refreshed: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Malformed,
    Unvouched,
    NoSteam,
    Full,
    /// Another host already lists this lobby id.
    Taken,
    /// Too many new rooms, refreshes or unvouched tickets.
    TooOften,
    /// A host on the denylist.
    Denied,
}

impl Refused {
    pub(crate) fn status(self) -> StatusCode {
        match self {
            Refused::Malformed => StatusCode::BAD_REQUEST,
            Refused::Unvouched => StatusCode::UNAUTHORIZED,
            Refused::NoSteam | Refused::Full => StatusCode::SERVICE_UNAVAILABLE,
            Refused::Taken => StatusCode::CONFLICT,
            Refused::TooOften => StatusCode::TOO_MANY_REQUESTS,
            Refused::Denied => StatusCode::FORBIDDEN,
        }
    }
}

/// Lobby and seed as numbers: the game sends them from Rust, where a u64
/// survives JSON. They go back out as strings for the page's sake.
#[derive(Deserialize)]
struct Announce {
    ticket: String,
    app_id: u32,
    lobby_id: u64,
    host_name: String,
    seats_taken: u32,
    seats_total: u32,
    started: bool,
    protocol: String,
    mode: String,
    #[serde(default)]
    world: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    closed: bool,
}

#[derive(Deserialize)]
struct Withdraw {
    ticket: String,
    app_id: u32,
}

/// Ids as strings: a Steam id is past what a JavaScript number holds exactly.
#[derive(Debug, Serialize)]
pub struct Shown {
    app_id: u32,
    lobby_id: String,
    host_steamid: String,
    host_name: String,
    seats_taken: u32,
    seats_total: u32,
    started: bool,
    protocol: String,
    mode: &'static str,
    world: Option<String>,
    seed: Option<String>,
    age_seconds: u64,
    join_url: String,
}

#[derive(Serialize)]
struct List {
    lobbies: Vec<Shown>,
}

impl Board {
    pub fn new(verify: Option<Verify>) -> Self {
        Self {
            verify,
            deny_file: None,
            held: Mutex::default(),
        }
    }

    /// Players in `file` are never listed, are taken off when it names them,
    /// and are refused at `/token`. The file is read again every
    /// [`DENY_EVERY`], so an edit needs no restart.
    pub fn denying(mut self, file: Option<PathBuf>) -> Self {
        self.deny_file = file;
        self
    }

    /// The denylist as of `now`, read off the lock: a slow disk never holds
    /// up the list.
    fn deny(&self, now: Instant) {
        let Some(file) = &self.deny_file else {
            return;
        };
        let due = self
            .held()
            .denied_read
            .is_none_or(|read| now.saturating_duration_since(read) >= DENY_EVERY);
        if !due {
            return;
        }
        // Unreadable keeps what was read last: a missing mount must not
        // quietly lift every ban.
        let read = std::fs::read_to_string(file)
            .ok()
            .map(|said| denylist(&said, today()));
        let mut held = self.held();
        held.denied_read = Some(now);
        if let Some(denied) = read {
            held.listed
                .retain(|host, _| !denied.bans.contains_key(host));
            denied.tell(&held.denied);
            held.denied = denied;
        }
    }

    pub(crate) fn denies(&self, steamid: u64, now: Instant) -> bool {
        self.deny(now);
        self.held().denied.bans.contains_key(&steamid)
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn announce(
        &self,
        body: &[u8],
        from: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), Refused> {
        let said: Announce = serde_json::from_slice(body).map_err(|_| Refused::Malformed)?;
        if said.mode != MODE {
            return Err(Refused::Malformed);
        }
        let (ticket, app, lobby_id) = (said.ticket.clone(), said.app_id, said.lobby_id);
        // Checked before Steam is asked, so a malformed body costs no call.
        let listing = match said.closed {
            true => None,
            false => Some(listing(said, now)?),
        };
        let host = self.vouch(ticket, app, from, now).await?;
        let Some(listing) = listing else {
            self.remove(host, lobby_id);
            return Ok(());
        };

        self.deny(now);
        let mut held = self.held();
        if held.denied.bans.contains_key(&host) {
            held.listed.remove(&host);
            return Err(Refused::Denied);
        }
        expire(&mut held, now);
        if held
            .listed
            .iter()
            .any(|(other, listed)| *other != host && listed.lobby_id == listing.lobby_id)
        {
            return Err(Refused::Taken);
        }
        let full = held.listed.len() >= MOST_LISTED;
        let same = held
            .listed
            .get(&host)
            .filter(|listed| listed.lobby_id == listing.lobby_id);
        match same {
            Some(listed) if now.saturating_duration_since(listed.refreshed) < REFRESH_FLOOR => {
                return Err(Refused::TooOften);
            }
            Some(_) => {}
            None if full && !held.listed.contains_key(&host) => return Err(Refused::Full),
            None => {
                let opened = held.opened.entry(host).or_default();
                if !within(opened, NEW_ROOMS, NEW_ROOMS_WITHIN, now) {
                    return Err(Refused::TooOften);
                }
                opened.push_back(now);
            }
        }
        held.opened.retain(|_, times| {
            times
                .back()
                .is_some_and(|at| now.saturating_duration_since(*at) < NEW_ROOMS_WITHIN)
        });
        match held.listed.get_mut(&host) {
            Some(listed) if listed.lobby_id == listing.lobby_id => {
                *listed = Listing {
                    opened: listed.opened,
                    ..listing
                };
            }
            Some(listed) => *listed = listing,
            None if full => return Err(Refused::Full),
            None => {
                held.listed.insert(host, listing);
            }
        }
        Ok(())
    }

    pub async fn withdraw(
        &self,
        lobby_id: u64,
        body: &[u8],
        from: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), Refused> {
        let said: Withdraw = serde_json::from_slice(body).map_err(|_| Refused::Malformed)?;
        let host = self.vouch(said.ticket, said.app_id, from, now).await?;
        self.remove(host, lobby_id);
        Ok(())
    }

    /// Only the host's own listing, and only if it is still that lobby: a
    /// withdrawal that arrives after a newer room was opened leaves it be.
    fn remove(&self, host: u64, lobby_id: u64) {
        let mut held = self.held();
        if held
            .listed
            .get(&host)
            .is_some_and(|listed| listed.lobby_id == lobby_id)
        {
            held.listed.remove(&host);
        }
    }

    /// Newest room first.
    pub fn shown(&self, now: Instant) -> Vec<Shown> {
        self.deny(now);
        let mut held = self.held();
        expire(&mut held, now);
        let mut listed: Vec<(&u64, &Listing)> = held.listed.iter().collect();
        listed.sort_by(|a, b| b.1.opened.cmp(&a.1.opened).then(a.0.cmp(b.0)));
        listed
            .into_iter()
            .map(|(host, listing)| Shown {
                app_id: listing.app_id,
                lobby_id: listing.lobby_id.to_string(),
                host_steamid: host.to_string(),
                host_name: listing.host_name.clone(),
                seats_taken: listing.seats_taken,
                seats_total: listing.seats_total,
                started: listing.started,
                protocol: listing.protocol.clone(),
                mode: MODE,
                world: listing.world.clone(),
                seed: listing.seed.map(|seed| seed.to_string()),
                age_seconds: now.saturating_duration_since(listing.opened).as_secs(),
                join_url: format!(
                    "steam://joinlobby/{}/{}/{host}",
                    listing.app_id, listing.lobby_id
                ),
            })
            .collect()
    }

    /// The lock is never held across the call to Steam. An address that has
    /// sent too many tickets Steam would not vouch for is not asked about
    /// again until its window passes.
    /// Whether `from` may have another ticket put to Steam: the key's quota is
    /// shared by lobbies and `/token`, so both count against one limit.
    pub(crate) fn may_ask(&self, from: Option<IpAddr>, now: Instant) -> bool {
        let Some(from) = from else {
            return true;
        };
        self.held()
            .unvouched
            .get_mut(&from)
            .is_none_or(|failed| within(failed, UNVOUCHED, UNVOUCHED_WITHIN, now))
    }

    pub(crate) fn unvouched(&self, from: Option<IpAddr>, now: Instant) {
        let Some(from) = from else {
            return;
        };
        let mut held = self.held();
        held.unvouched.retain(|_, times| {
            times
                .back()
                .is_some_and(|at| now.saturating_duration_since(*at) < UNVOUCHED_WITHIN)
        });
        if held.unvouched.len() < MOST_ADDRESSES || held.unvouched.contains_key(&from) {
            held.unvouched.entry(from).or_default().push_back(now);
        }
    }

    pub(crate) async fn vouch(
        &self,
        ticket: String,
        app: u32,
        from: Option<IpAddr>,
        now: Instant,
    ) -> Result<u64, Refused> {
        if !APPS.contains(&app) || !TICKET_HEX.contains(&ticket.len()) {
            return Err(Refused::Malformed);
        }
        let verify = self.verify.clone().ok_or(Refused::NoSteam)?;
        let key = (ticket, app);
        if let Some(&(host, at)) = self.held().vouched.get(&key)
            && now.saturating_duration_since(at) < VOUCHED_FOR
        {
            return Ok(host);
        }
        if !self.may_ask(from, now) {
            return Err(Refused::TooOften);
        }

        let Some(host) = verify(key.0.clone(), app).await else {
            self.unvouched(from, now);
            return Err(Refused::Unvouched);
        };

        let mut held = self.held();
        held.vouched
            .retain(|_, (_, at)| now.saturating_duration_since(*at) < VOUCHED_FOR);
        // Full of live tickets: this one is asked about again next time rather
        // than pushing out one that was vouched for sooner.
        if held.vouched.len() < MOST_VOUCHED {
            held.vouched.insert(key, (host, now));
        }
        Ok(host)
    }
}

/// Whether `times` leaves room for one more in `window` as of `now`, keeping
/// only those still inside it.
fn within(times: &mut VecDeque<Instant>, most: usize, window: Duration, now: Instant) -> bool {
    while times
        .front()
        .is_some_and(|at| now.saturating_duration_since(*at) >= window)
    {
        times.pop_front();
    }
    times.len() < most
}

/// How long every player's SteamID64 is.
const STEAMID_DIGITS: usize = 17;

/// The bans in force, and the lines that could not be read as written, each
/// with the SteamID it denies all the same.
#[derive(Debug, Default, PartialEq)]
struct Denylist {
    bans: HashMap<u64, Ban>,
    malformed: Vec<(String, Option<u64>)>,
}

#[derive(Debug, Default, PartialEq)]
struct Ban {
    /// The last day it holds, as `YYYY-MM-DD` in UTC. `None` holds until the
    /// line is taken out.
    until: Option<String>,
    reason: Option<String>,
}

impl Denylist {
    /// Logs what `before` did not hold, so a reading every minute is quiet.
    fn tell(&self, before: &Self) {
        for (steamid, ban) in &self.bans {
            if before.bans.get(steamid) != Some(ban) {
                let until = ban.until.as_deref().unwrap_or("reviewed");
                let reason = ban.reason.as_deref().unwrap_or("no reason given");
                info!("{steamid} is denied until {until}: {reason}");
            }
        }
        for entry in &self.malformed {
            if before.malformed.contains(entry) {
                continue;
            }
            match entry {
                (line, Some(steamid)) => {
                    warn!("malformed denylist line {line:?}: {steamid} is denied with no end");
                }
                (line, None) => warn!("malformed denylist line {line:?}: nobody is denied by it"),
            }
        }
    }
}

/// `<SteamID> [YYYY-MM-DD] [# reason]` a line, less those whose day is before
/// `today`. A line that starts with a SteamID and then goes wrong denies it
/// with no end: a typo must not lift a ban.
fn denylist(said: &str, today: u64) -> Denylist {
    let mut list = Denylist::default();
    for line in said.lines().map(str::trim) {
        let (entry, reason) = line.split_once('#').unwrap_or((line, ""));
        let mut words = entry.split_whitespace();
        let Some(first) = words.next() else {
            continue;
        };
        let alone = first.parse::<u64>().ok();
        let Some(steamid) = alone.or_else(|| leading_steamid(first)) else {
            list.malformed.push((line.to_owned(), None));
            continue;
        };
        let until = match (alone, words.next(), words.next()) {
            (Some(_), None, _) => None,
            (Some(_), Some(date), None) if day(date).is_some_and(|last| last < today) => continue,
            (Some(_), Some(date), None) if day(date).is_some() => Some(date.to_owned()),
            _ => {
                list.malformed.push((line.to_owned(), Some(steamid)));
                None
            }
        };
        let reason = Some(reason.trim().to_owned()).filter(|reason| !reason.is_empty());
        list.bans.insert(steamid, Ban { until, reason });
    }
    list
}

/// The SteamID a word runs on from, as in `76561197960287930,2027-01-31`. Only
/// a full-length one: the year of a line begun with its date is nobody.
fn leading_steamid(word: &str) -> Option<u64> {
    let end = word.find(|letter: char| !letter.is_ascii_digit())?;
    if end != STEAMID_DIGITS {
        return None;
    }
    word[..end].parse().ok()
}

/// Days since 1970 in UTC. A clock before then ends no ban.
fn today() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / 86_400)
}

/// A `YYYY-MM-DD` as days since 1970.
fn day(date: &str) -> Option<u64> {
    let dashed = date.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    if date.len() != 10 || !dashed {
        return None;
    }
    let (year, month, day) = (
        date[..4].parse::<u64>().ok()?,
        date[5..7].parse::<usize>().ok()?,
        date[8..].parse::<u64>().ok()?,
    );
    let leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let february = 28 + u64::from(leap(year));
    let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let before = month.checked_sub(1)?;
    if year < 1970 || !(1..=*months.get(before)?).contains(&day) {
        return None;
    }
    let years: u64 = (1970..year).map(|year| 365 + u64::from(leap(year))).sum();
    Some(years + months[..before].iter().sum::<u64>() + day - 1)
}

/// Who sent a request. Behind the gateway every request arrives from it, so
/// the address is the last one it appended to `X-Forwarded-For`: anything
/// before that the client wrote itself. Straight off the socket otherwise.
fn sender(headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<IpAddr> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .next_back()
        .and_then(|hop| hop.trim().parse().ok())
        .or(peer.map(|peer| peer.ip()))
}

fn expire(held: &mut Held, now: Instant) {
    held.listed
        .retain(|_, listed| now.saturating_duration_since(listed.refreshed) < LIFETIME);
}

fn listing(said: Announce, now: Instant) -> Result<Listing, Refused> {
    let protocol_ok = PROTOCOL_CHARS.contains(&said.protocol.len())
        && said.protocol.bytes().all(|byte| byte.is_ascii_digit())
        && said.protocol.parse::<u64>().is_ok();
    let seats_ok =
        SEATS.contains(&said.seats_total) && (1..=said.seats_total).contains(&said.seats_taken);
    if !APPS.contains(&said.app_id) || !protocol_ok || !seats_ok || said.lobby_id == 0 {
        return Err(Refused::Malformed);
    }
    let host_name = cleaned(&said.host_name, NAME_CHARS).ok_or(Refused::Malformed)?;
    let world = said
        .world
        .as_deref()
        .and_then(|world| cleaned(world, WORLD_CHARS));
    Ok(Listing {
        app_id: said.app_id,
        lobby_id: said.lobby_id,
        host_name,
        seats_taken: said.seats_taken,
        seats_total: said.seats_total,
        started: said.started,
        protocol: said.protocol,
        world,
        seed: said.seed,
        opened: now,
        refreshed: now,
    })
}

/// Its own state, merged beside the door's routes, so the board does not
/// need the signing key to be built in a test.
pub fn routes(board: Arc<Board>) -> Router {
    Router::new()
        .route("/lobbies", get(list).post(announce))
        .route("/lobbies/{lobby_id}", delete(withdraw))
        .layer(DefaultBodyLimit::max(BODY_BYTES))
        .with_state(board)
}

/// The body is read as bytes, as `/token`'s is, so a page could send it as
/// `text/plain` without a CORS preflight. Taken whole rather than as
/// extractors, so the socket's address is read where there is one and a
/// test's request without it is still answered.
pub(crate) async fn read(
    request: Request,
    most: usize,
) -> Result<(Option<IpAddr>, axum::body::Bytes), StatusCode> {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0);
    let from = sender(request.headers(), peer);
    let body = axum::body::to_bytes(request.into_body(), most)
        .await
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    Ok((from, body))
}

async fn announce(State(board): State<Arc<Board>>, request: Request) -> StatusCode {
    let (from, body) = match read(request, BODY_BYTES).await {
        Ok(read) => read,
        Err(status) => return status,
    };
    match board.announce(&body, from, Instant::now()).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(refused) => refused.status(),
    }
}

async fn withdraw(
    State(board): State<Arc<Board>>,
    Path(lobby_id): Path<u64>,
    request: Request,
) -> StatusCode {
    let (from, body) = match read(request, BODY_BYTES).await {
        Ok(read) => read,
        Err(status) => return status,
    };
    match board.withdraw(lobby_id, &body, from, Instant::now()).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(refused) => refused.status(),
    }
}

/// A short cache: the page asks every fifteen seconds and a room is refreshed
/// every thirty, so a few seconds stale costs nothing and spares the door.
async fn list(State(board): State<Arc<Board>>) -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "public, max-age=5")],
        Json(List {
            lobbies: board.shown(Instant::now()),
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    use super::*;

    const ALICE: u64 = 76_561_197_960_287_930;
    const BOB: u64 = 76_561_197_960_287_931;
    const ALICE_TICKET: &str = "00112233445566778899aabbccddeeff";
    const BOB_TICKET: &str = "ffeeddccbbaa99887766554433221100";
    const LOBBY: u64 = 109_775_241_000_000_001;

    /// Two tickets Steam would vouch for, and a count of how often it is asked.
    fn fake() -> (Verify, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let verify: Verify = Arc::new(move |ticket: String, _app: u32| -> Verdict {
            counted.fetch_add(1, Ordering::Relaxed);
            Box::pin(async move {
                match ticket.as_str() {
                    ALICE_TICKET => Some(ALICE),
                    BOB_TICKET => Some(BOB),
                    _ => None,
                }
            })
        });
        (verify, asked)
    }

    fn board() -> Board {
        Board::new(Some(fake().0))
    }

    fn body(ticket: &str, lobby_id: u64, edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut body = serde_json::json!({
            "ticket": ticket,
            "app_id": 3_791_950,
            "lobby_id": lobby_id,
            "host_name": "alice",
            "seats_taken": 1,
            "seats_total": 4,
            "started": false,
            "protocol": "1234567890",
            "mode": "coop",
        });
        edit(&mut body);
        body.to_string().into_bytes()
    }

    fn plain(ticket: &str, lobby_id: u64) -> Vec<u8> {
        body(ticket, lobby_id, |_| {})
    }

    #[tokio::test]
    async fn an_announced_room_is_listed_with_a_way_in() {
        let board = board();
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();

        let shown = board.shown(now + Duration::from_secs(7));
        assert_eq!(shown.len(), 1);
        let room = &shown[0];
        assert_eq!(room.host_steamid, ALICE.to_string());
        assert_eq!(room.lobby_id, LOBBY.to_string());
        assert_eq!((room.seats_taken, room.seats_total), (1, 4));
        assert_eq!(room.age_seconds, 7);
        assert_eq!(
            room.join_url,
            format!("steam://joinlobby/3791950/{LOBBY}/{ALICE}")
        );
    }

    #[tokio::test]
    async fn a_refresh_keeps_a_room_past_its_first_lifetime_and_its_age() {
        let board = board();
        let start = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, start)
            .await
            .unwrap();
        let later = start + Duration::from_secs(60);
        let fuller = body(ALICE_TICKET, LOBBY, |b| b["seats_taken"] = 3.into());
        board.announce(&fuller, None, later).await.unwrap();

        let shown = board.shown(start + Duration::from_secs(120));
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].seats_taken, 3);
        assert_eq!(shown[0].age_seconds, 120);
    }

    #[tokio::test]
    async fn a_room_not_refreshed_drops_out() {
        let board = board();
        let start = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, start)
            .await
            .unwrap();

        assert_eq!(board.shown(start + Duration::from_secs(89)).len(), 1);
        assert!(board.shown(start + LIFETIME).is_empty());
    }

    #[tokio::test]
    async fn a_host_s_new_room_replaces_the_old() {
        let board = board();
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();
        board
            .announce(&plain(ALICE_TICKET, LOBBY + 1), None, now)
            .await
            .unwrap();

        let shown = board.shown(now);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].lobby_id, (LOBBY + 1).to_string());
    }

    #[tokio::test]
    async fn the_host_is_whoever_the_ticket_names_not_the_body() {
        let board = board();
        let now = Instant::now();
        let claimed = body(BOB_TICKET, LOBBY, |b| {
            b["host_steamid"] = ALICE.to_string().into();
            b["host"] = ALICE.into();
        });
        board.announce(&claimed, None, now).await.unwrap();

        assert_eq!(board.shown(now)[0].host_steamid, BOB.to_string());
    }

    #[tokio::test]
    async fn a_ticket_steam_does_not_vouch_for_lists_nothing() {
        let board = board();
        let now = Instant::now();
        let stranger = plain("abababababababababababababababab", LOBBY);

        assert_eq!(
            board.announce(&stranger, None, now).await,
            Err(Refused::Unvouched)
        );
        assert_eq!(
            Board::new(None)
                .announce(&plain(ALICE_TICKET, LOBBY), None, now)
                .await,
            Err(Refused::NoSteam)
        );
        assert!(board.shown(now).is_empty());
    }

    #[tokio::test]
    async fn steam_is_asked_once_for_a_ticket_refreshed_often() {
        let (verify, asked) = fake();
        let board = Board::new(Some(verify));
        let start = Instant::now();
        for refresh in 0..5 {
            let at = start + Duration::from_secs(30 * refresh);
            board
                .announce(&plain(ALICE_TICKET, LOBBY), None, at)
                .await
                .unwrap();
        }
        assert_eq!(asked.load(Ordering::Relaxed), 1);

        let stale = start + VOUCHED_FOR + Duration::from_secs(1);
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, stale)
            .await
            .unwrap();
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn what_is_out_of_bounds_is_refused() {
        let board = board();
        let now = Instant::now();
        let out = [
            ("app_id", serde_json::json!(480)),
            ("seats_total", serde_json::json!(9)),
            ("seats_total", serde_json::json!(1)),
            ("seats_taken", serde_json::json!(5)),
            ("seats_taken", serde_json::json!(0)),
            ("protocol", serde_json::json!("12ab")),
            ("protocol", serde_json::json!("")),
            ("protocol", serde_json::json!("99999999999999999999")),
            ("host_name", serde_json::json!(" \u{202E}\n ")),
            ("mode", serde_json::json!("war")),
            ("ticket", serde_json::json!("00")),
            ("lobby_id", serde_json::json!(-1)),
        ];
        for (field, value) in out {
            let said = body(ALICE_TICKET, LOBBY, |b| b[field] = value);
            assert_eq!(
                board.announce(&said, None, now).await,
                Err(Refused::Malformed),
                "{}",
                String::from_utf8_lossy(&said)
            );
        }
        assert_eq!(
            board.announce(b"not json", None, now).await,
            Err(Refused::Malformed)
        );
        assert!(board.shown(now).is_empty());
    }

    #[tokio::test]
    async fn a_name_is_cut_and_cleaned_before_anyone_reads_it() {
        let board = board();
        let now = Instant::now();
        let said = body(ALICE_TICKET, LOBBY, |b| {
            b["host_name"] = format!(" al\u{202E}ice\u{0}{} ", "x".repeat(80)).into();
            b["world"] = "  ".into();
        });
        board.announce(&said, None, now).await.unwrap();

        let shown = &board.shown(now)[0];
        assert!(shown.host_name.starts_with("alicex"));
        assert_eq!(shown.host_name.chars().count(), NAME_CHARS);
        assert_eq!(shown.world, None);
    }

    #[tokio::test]
    async fn war_sim_is_never_listed() {
        let board = board();
        let now = Instant::now();
        let war = body(ALICE_TICKET, LOBBY, |b| b["mode"] = "war".into());

        assert_eq!(
            board.announce(&war, None, now).await,
            Err(Refused::Malformed)
        );
        let unsaid = body(ALICE_TICKET, LOBBY, |b| {
            b.as_object_mut().unwrap().remove("mode");
        });
        assert_eq!(
            board.announce(&unsaid, None, now).await,
            Err(Refused::Malformed)
        );
        assert!(board.shown(now).is_empty());
    }

    #[tokio::test]
    async fn a_lobby_another_host_lists_is_not_taken_over() {
        let board = board();
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();

        assert_eq!(
            board.announce(&plain(BOB_TICKET, LOBBY), None, now).await,
            Err(Refused::Taken)
        );
        assert_eq!(board.shown(now)[0].host_steamid, ALICE.to_string());
    }

    #[tokio::test]
    async fn only_the_host_takes_their_room_down() {
        let board = board();
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();
        let bob = serde_json::json!({ "ticket": BOB_TICKET, "app_id": 3_791_950 }).to_string();
        let alice = serde_json::json!({ "ticket": ALICE_TICKET, "app_id": 3_791_950 }).to_string();

        board
            .withdraw(LOBBY, bob.as_bytes(), None, now)
            .await
            .unwrap();
        assert_eq!(board.shown(now).len(), 1);
        board
            .withdraw(LOBBY + 1, alice.as_bytes(), None, now)
            .await
            .unwrap();
        assert_eq!(
            board.shown(now).len(),
            1,
            "a stale withdrawal took the room"
        );
        board
            .withdraw(LOBBY, alice.as_bytes(), None, now)
            .await
            .unwrap();
        assert!(board.shown(now).is_empty());
    }

    #[tokio::test]
    async fn an_announcement_that_says_closed_withdraws() {
        let board = board();
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();
        let closed = body(ALICE_TICKET, LOBBY, |b| b["closed"] = true.into());
        board.announce(&closed, None, now).await.unwrap();

        assert!(board.shown(now).is_empty());
    }

    #[tokio::test]
    async fn a_full_board_turns_away_only_new_hosts() {
        let board = board();
        let now = Instant::now();
        {
            let mut held = board.held();
            for host in 0..MOST_LISTED as u64 {
                let listing = listing(
                    serde_json::from_slice(&plain(ALICE_TICKET, 1_000 + host)).unwrap(),
                    now,
                )
                .unwrap();
                held.listed.insert(host, listing);
            }
        }
        assert_eq!(
            board.announce(&plain(ALICE_TICKET, LOBBY), None, now).await,
            Err(Refused::Full)
        );
    }

    #[tokio::test]
    async fn the_newest_room_comes_first() {
        let board = board();
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();
        board
            .announce(
                &plain(BOB_TICKET, LOBBY + 1),
                None,
                now + Duration::from_secs(5),
            )
            .await
            .unwrap();

        let shown = board.shown(now + Duration::from_secs(6));
        assert_eq!(shown[0].host_steamid, BOB.to_string());
        assert_eq!(shown[1].host_steamid, ALICE.to_string());
    }

    async fn call(router: Router, request: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, body.to_vec())
    }

    #[tokio::test]
    async fn the_routes_announce_list_and_withdraw() {
        let board = Arc::new(board());
        let post = Request::builder()
            .method("POST")
            .uri("/lobbies")
            .body(Body::from(plain(ALICE_TICKET, LOBBY)))
            .unwrap();
        let (status, _) = call(routes(Arc::clone(&board)), post).await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let get = Request::builder()
            .uri("/lobbies")
            .body(Body::empty())
            .unwrap();
        let (status, body) = call(routes(Arc::clone(&board)), get).await;
        assert_eq!(status, StatusCode::OK);
        let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(answer["lobbies"][0]["lobby_id"], LOBBY.to_string());
        assert_eq!(answer["lobbies"][0]["host_name"], "alice");
        assert_eq!(answer["lobbies"][0]["mode"], "coop");

        let gone = serde_json::json!({ "ticket": ALICE_TICKET, "app_id": 3_791_950 }).to_string();
        let delete = Request::builder()
            .method("DELETE")
            .uri(format!("/lobbies/{LOBBY}"))
            .body(Body::from(gone))
            .unwrap();
        let (status, _) = call(routes(Arc::clone(&board)), delete).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(board.shown(Instant::now()).is_empty());
    }

    #[tokio::test]
    async fn a_body_past_its_bound_is_not_read() {
        let huge = plain(&"a".repeat(BODY_BYTES), LOBBY);
        let post = Request::builder()
            .method("POST")
            .uri("/lobbies")
            .body(Body::from(huge))
            .unwrap();

        let (status, _) = call(routes(Arc::new(board())), post).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn refusals_say_what_kind() {
        let post = |body: Vec<u8>| {
            Request::builder()
                .method("POST")
                .uri("/lobbies")
                .body(Body::from(body))
                .unwrap()
        };
        let unvouched = plain("abababababababababababababababab", LOBBY);
        let (status, _) = call(routes(Arc::new(board())), post(unvouched)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (status, _) = call(routes(Arc::new(board())), post(b"{}".to_vec())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let unconfigured = Arc::new(Board::new(None));
        let (status, _) = call(routes(unconfigured), post(plain(ALICE_TICKET, LOBBY))).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_host_opening_room_after_room_is_slowed_but_refreshing_one_is_not() {
        let board = board();
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        for nth in 0..NEW_ROOMS as u64 {
            board
                .announce(&plain(ALICE_TICKET, LOBBY + nth), None, at(nth * 2))
                .await
                .unwrap();
        }
        let refused = board
            .announce(&plain(ALICE_TICKET, LOBBY + 99), None, at(20))
            .await;
        assert_eq!(refused, Err(Refused::TooOften));
        let last = LOBBY + NEW_ROOMS as u64 - 1;
        for refresh in 1..=4 {
            board
                .announce(&plain(ALICE_TICKET, last), None, at(20 + refresh * 30))
                .await
                .expect("the room already listed is refreshed");
        }
        board
            .announce(&plain(BOB_TICKET, LOBBY + 50), None, at(20))
            .await
            .expect("another host is not slowed by this one");
        let later = at(NEW_ROOMS_WITHIN.as_secs() + 1);
        board
            .announce(&plain(ALICE_TICKET, LOBBY + 99), None, later)
            .await
            .expect("the window passes");
    }

    #[tokio::test]
    async fn a_room_told_twice_in_a_breath_is_refused_the_second_time() {
        let board = board();
        let now = Instant::now();
        let room = plain(ALICE_TICKET, LOBBY);
        board.announce(&room, None, now).await.unwrap();
        assert_eq!(
            board.announce(&room, None, now + REFRESH_FLOOR / 2).await,
            Err(Refused::TooOften)
        );
        board
            .announce(&room, None, now + REFRESH_FLOOR)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn an_address_sending_bad_tickets_stops_costing_steam() {
        let (verify, asked) = fake();
        let board = Board::new(Some(verify));
        let now = Instant::now();
        let from = Some(IpAddr::from([203, 0, 113, 7]));
        let bad = |nth: usize| plain(&format!("{nth:032x}"), LOBBY);
        for nth in 0..UNVOUCHED {
            assert_eq!(
                board.announce(&bad(nth), from, now).await,
                Err(Refused::Unvouched)
            );
        }
        assert_eq!(
            board.announce(&bad(99), from, now).await,
            Err(Refused::TooOften)
        );
        assert_eq!(
            asked.load(Ordering::Relaxed),
            UNVOUCHED,
            "steam was asked again"
        );
        board
            .announce(
                &plain(ALICE_TICKET, LOBBY),
                Some(IpAddr::from([198, 51, 100, 1])),
                now,
            )
            .await
            .expect("another address is still heard");
        let later = now + UNVOUCHED_WITHIN;
        assert_eq!(
            board.announce(&bad(100), from, later).await,
            Err(Refused::Unvouched),
            "asked again once the window passes"
        );
    }

    #[tokio::test]
    async fn a_denied_host_is_taken_off_and_kept_off() {
        let dir = std::env::temp_dir().join(format!("rareicon-deny-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("steamids");
        std::fs::write(&file, "# nobody yet\n").unwrap();
        let board = board().denying(Some(file.clone()));
        let now = Instant::now();
        board
            .announce(&plain(ALICE_TICKET, LOBBY), None, now)
            .await
            .unwrap();
        board
            .announce(&plain(BOB_TICKET, LOBBY + 1), None, now)
            .await
            .unwrap();
        assert_eq!(board.shown(now).len(), 2);

        std::fs::write(&file, format!("{ALICE} # griefing\n")).unwrap();
        assert_eq!(board.shown(now).len(), 2, "read again only every so often");
        let later = now + DENY_EVERY;
        let shown = board.shown(later);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].host_steamid, BOB.to_string());
        assert_eq!(
            board
                .announce(
                    &plain(ALICE_TICKET, LOBBY),
                    None,
                    later + Duration::from_secs(1)
                )
                .await,
            Err(Refused::Denied)
        );

        std::fs::remove_file(&file).unwrap();
        let gone = later + DENY_EVERY;
        assert_eq!(
            board
                .announce(&plain(ALICE_TICKET, LOBBY), None, gone)
                .await,
            Err(Refused::Denied),
            "a missing file keeps the last list"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 2026-12-10.
    const TODAY: u64 = 20_797;

    fn ban(until: Option<&str>, reason: Option<&str>) -> Ban {
        Ban {
            until: until.map(str::to_owned),
            reason: reason.map(str::to_owned),
        }
    }

    #[test]
    fn a_line_of_only_a_steamid_denies_without_end() {
        let said =
            format!("# nobody yet\n\n  {ALICE}  # griefing, 2020-01-01\r\n{BOB}#\n#{LOBBY}\n");

        let list = denylist(&said, TODAY);

        assert_eq!(
            list.bans,
            HashMap::from([
                (ALICE, ban(None, Some("griefing, 2020-01-01"))),
                (BOB, ban(None, None)),
            ])
        );
        assert!(list.malformed.is_empty());
    }

    #[test]
    fn a_dated_ban_holds_through_its_last_day_and_no_longer() {
        let said = format!("{ALICE} 2026-12-10 # griefing\n{BOB}\t2027-01-31\n");
        let alice = ban(Some("2026-12-10"), Some("griefing"));
        let bob = ban(Some("2027-01-31"), None);

        let list = denylist(&said, TODAY);
        assert_eq!(list.bans[&ALICE], alice);
        assert_eq!(list.bans[&BOB], bob);

        let tomorrow = denylist(&said, TODAY + 1);
        assert_eq!(tomorrow.bans, HashMap::from([(BOB, bob)]));
        assert!(tomorrow.malformed.is_empty());
    }

    #[test]
    fn an_expired_line_does_not_lift_another_for_the_same_player() {
        for said in [
            format!("{ALICE}\n{ALICE} 2020-01-01\n"),
            format!("{ALICE} 2020-01-01\n{ALICE}\n"),
        ] {
            assert_eq!(
                denylist(&said, TODAY).bans,
                HashMap::from([(ALICE, ban(None, None))])
            );
        }
    }

    #[test]
    fn a_malformed_line_denies_the_steamid_it_starts_with() {
        for rest in [
            "2020-13-01",
            "2020-02-30",
            "2020-1-1",
            "01-01-2020",
            "2020/01/01",
            "20200101",
            "1969-12-31",
            "202\u{e9}-01-0",
            "2020-01-01 griefing",
            "2020-01-01 2020-01-02",
            "griefing",
        ] {
            let line = format!("{ALICE} {rest} # why");
            let list = denylist(&line, TODAY);
            assert_eq!(
                list.bans,
                HashMap::from([(ALICE, ban(None, Some("why")))]),
                "{line}"
            );
            assert_eq!(list.malformed, [(line, Some(ALICE))]);
        }
    }

    #[test]
    fn a_steamid_run_into_the_next_word_is_still_denied() {
        for rest in [
            ",2020-01-01",
            ":2020-01-01",
            "-2020-01-01",
            "\u{2014}2020-01-01",
            ", 2020-01-01",
            ", 2027-01-31",
            ",",
            "x",
        ] {
            let line = format!("{ALICE}{rest} # why");
            let list = denylist(&line, TODAY);
            assert_eq!(
                list.bans,
                HashMap::from([(ALICE, ban(None, Some("why")))]),
                "{line}"
            );
            assert_eq!(list.malformed, [(line, Some(ALICE))]);
        }
    }

    #[test]
    fn a_line_with_no_steamid_denies_nobody_and_spares_the_rest() {
        let strays = [
            "gabe 2027-01-31".to_owned(),
            format!("2027-01-31 {ALICE}"),
            format!("- {ALICE}"),
            format!("{ALICE}2027-01-31"),
        ];
        let list = denylist(&format!("{}\n{BOB}\n", strays.join("\n")), TODAY);

        assert_eq!(list.bans, HashMap::from([(BOB, ban(None, None))]));
        assert_eq!(list.malformed, strays.map(|line| (line, None)));
    }

    #[test]
    fn a_date_is_counted_in_days_since_1970() {
        assert_eq!(day("1970-01-01"), Some(0));
        assert_eq!(day("2000-03-01"), Some(11_017));
        assert_eq!(day("2024-02-29"), Some(19_782));
        assert_eq!(day("2026-12-10"), Some(TODAY));
        assert_eq!(day("2100-02-29"), None);
        assert_eq!(day("2026-00-01"), None);
        assert_eq!(day("2026-01-00"), None);
    }

    #[test]
    fn the_board_denies_by_the_clock() {
        let dir = std::env::temp_dir().join(format!("rareicon-deny-dated-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("steamids");
        std::fs::write(&file, format!("{ALICE} 2020-01-01\n{BOB} 9999-12-31\n")).unwrap();
        let board = board().denying(Some(file));
        let now = Instant::now();

        assert!(!board.denies(ALICE, now));
        assert!(board.denies(BOB, now));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_address_whose_tickets_steam_refuses_is_stopped_asking() {
        let board = Board::new(None);
        let from = Some(IpAddr::from([203, 0, 113, 7]));
        let now = Instant::now();
        for _ in 0..UNVOUCHED {
            assert!(board.may_ask(from, now));
            board.unvouched(from, now);
        }
        assert!(!board.may_ask(from, now));
        assert!(board.may_ask(Some(IpAddr::from([203, 0, 113, 8])), now));
        assert!(board.may_ask(from, now + UNVOUCHED_WITHIN));
    }

    #[test]
    fn the_sender_is_the_last_hop_the_gateway_wrote() {
        let peer = Some(SocketAddr::from(([10, 0, 0, 9], 4000)));
        let mut headers = HeaderMap::new();
        assert_eq!(sender(&headers, peer), Some(IpAddr::from([10, 0, 0, 9])));
        headers.insert("x-forwarded-for", "1.2.3.4, 203.0.113.7".parse().unwrap());
        assert_eq!(sender(&headers, peer), Some(IpAddr::from([203, 0, 113, 7])));
        headers.insert("x-forwarded-for", "nonsense".parse().unwrap());
        assert_eq!(sender(&headers, peer), Some(IpAddr::from([10, 0, 0, 9])));
    }
}
