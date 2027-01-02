use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{get, put};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use jedi::auth::client_ip::extract_client_ip;
use kbve_proto::kbve::chuckrpg::v1::{
    ZoneAsk, ZoneBlow, ZoneClientMessage, ZoneDeed, ZoneDeedKind, ZoneGate, ZoneInput, ZoneJoin,
    ZoneLead, ZoneLook, ZoneMark, ZoneRefusalKind, ZoneSearch, ZoneSourceKind, ZoneStrike,
    ZoneTrade, ZoneTradeDoes, ZoneVitals, zone_client_message,
};
use prost::Message as _;
use psx_sim::zone::TICK_HZ;
use psx_sim::{PlayerId, ground};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout, timeout_at};

use crate::account::{Accounts, Holder, cleaned};
use crate::bucket::Bucket;
use crate::characters::{self, ANYONE, Desk};
use crate::guard::Guard;
use crate::hub::{Hub, KNOWS, SEATS, refusal};
use crate::live::{Goes, Held, KINDS, Live, OWNS, PLACES, Plays, Tally, locked, placed};
use crate::saves::{MAX_SAVE, SLOTS, Saves, now_ms};
use crate::sight::Frames;
use crate::sources::{self, REASONS, Shared as Sources};
use crate::trades::Trades;

/// Largest frame a client sends: a join carrying its access token.
const MAX_MESSAGE: usize = 16 << 10;
/// How long a socket may stay open before it says who it is, and go
/// without an input after: a client sends one a tick.
const JOIN_WITHIN: Duration = Duration::from_secs(5);
pub(crate) const SILENT: Duration = Duration::from_secs(15);
/// How long one frame may take to go out, past which the socket is dead.
const SEND_WITHIN: Duration = Duration::from_secs(5);
const SNAPSHOTS: usize = 8;
const INBOX: usize = 16;
/// Changes to the houses one socket may be behind by, past which it is closed
/// and joins anew: it cannot go without one.
const NEWS: usize = 512;
/// What one player may ask of the houses at once, and is answered each tick.
const ASKS: usize = 8;
const ASKED: usize = 1;
/// The same of the dungeon: a lever and all it works, or a room laid waste.
const MARKS: usize = 64;
const MARKED: usize = 8;
/// Blows a client may have waiting, and how many are taken a tick.
const STRIKES: usize = 32;
const STRUCK: usize = 4;
/// Deeds a client may have waiting, how large they may be together, and how many
/// are weighed a tick. None is dropped: past this the socket is closed, and the
/// page sends again what had no answer.
const DEEDS: usize = 512;
const DEED_BYTES: usize = 64 << 10;
const WEIGHED: usize = 8;
/// How many lines all but the first of those may bring them to. What the first has beyond it is taken off the next ticks.
const LINES: usize = 128;
/// How many deeds and lines of those who leave may be weighed before the next one waits for the next tick.
const LEFT: usize = 1024;
/// What a client may have waiting of a trade, and how much of it is heard a tick.
const TRADES: usize = 8;
const TRADED: usize = 2;
/// How long the characters have to be written once the zone is told to stop, and
/// the sockets to close after.
const LAST: Duration = Duration::from_secs(20);
const CLOSES: Duration = Duration::from_secs(1);
/// Sockets that may be open at once, seated or not.
const SOCKETS: usize = SEATS * 2;
/// And from one address, which a household or an office may share.
const PER_ADDRESS: usize = 12;
/// Ticks between changes of clothes others are told of: each has every page
/// about make a body anew.
const CHANGES: u64 = TICK_HZ as u64;

type Seat = Option<(PlayerId, Bytes)>;

enum Event {
    Join(
        Holder,
        Box<ZoneJoin>,
        Arc<Mutex<Inbox>>,
        Option<Held>,
        mpsc::Sender<Bytes>,
        oneshot::Sender<Seat>,
    ),
    Leave(PlayerId),
    /// Weighs all there is and ends, with those who are seated.
    Stop,
}

/// What one socket has asked since the last tick, apart from every other's so
/// none can crowd the rest out.
#[derive(Default)]
struct Inbox {
    inputs: VecDeque<ZoneInput>,
    look: Option<ZoneLook>,
    asks: VecDeque<ZoneAsk>,
    /// The last of each door.
    gates: BTreeMap<u32, ZoneGate>,
    marks: VecDeque<ZoneMark>,
    strikes: VecDeque<ZoneStrike>,
    /// The last it said of the foes it moves.
    lead: Option<ZoneLead>,
    blows: VecDeque<ZoneBlow>,
    searches: VecDeque<ZoneSearch>,
    /// With how long each was on the wire, and all of them.
    deeds: VecDeque<(usize, ZoneDeed)>,
    deed_bytes: usize,
    /// Lines weighed that the next ticks have yet to make up for.
    over: usize,
    vitals: Option<ZoneVitals>,
    trades: VecDeque<ZoneTrade>,
    /// Whether its account has a newer socket.
    replaced: bool,
}

/// How much there is to weigh of a deed.
fn lines(deed: &ZoneDeed) -> usize {
    let piled: usize = deed.piles.iter().map(|p| 1 + p.items.len()).sum();
    let heaped = deed.heap.as_ref().map_or(0, |h| h.items.len());
    deed.changes.len() + deed.learnt.len() + piled + heaped
}

impl Inbox {
    /// What is weighed in this tick.
    fn deeds(&mut self, most: usize, most_lines: usize) -> Vec<ZoneDeed> {
        let mut taken = Vec::new();
        if self.over > 0 {
            self.over = self.over.saturating_sub(most_lines);
            return taken;
        }
        let mut all = 0usize;
        while taken.len() < most
            && let Some((_, next)) = self.deeds.front()
        {
            let more = all.saturating_add(lines(next));
            if more > most_lines && !taken.is_empty() {
                break;
            }
            all = more;
            let (long, deed) = self.deeds.pop_front().expect("there is one");
            self.deed_bytes -= long;
            taken.push(deed);
        }
        self.over = all.saturating_sub(most_lines);
        taken
    }

    /// All there are, of one who leaves.
    fn rest(&mut self) -> Vec<ZoneDeed> {
        self.deed_bytes = 0;
        self.deeds.drain(..).map(|(_, deed)| deed).collect()
    }

    /// Only the last of several offers counts, and nothing said before leaving does.
    fn trade(&mut self, said: ZoneTrade) {
        let offers = |t: &ZoneTrade| t.does() == ZoneTradeDoes::Offer;
        if said.does() == ZoneTradeDoes::Leave {
            self.trades.clear();
        }
        if offers(&said) && self.trades.back().is_some_and(offers) {
            self.trades.pop_back();
        }
        if self.trades.len() < TRADES {
            self.trades.push_back(said);
        }
    }

    /// What is to be heard of a trade now: a deed that came before it is weighed before it.
    fn traded(&mut self, waits: bool) -> Vec<ZoneTrade> {
        let leaves = |t: &ZoneTrade| t.does() == ZoneTradeDoes::Leave;
        let held = waits || !self.deeds.is_empty();
        if held && !self.trades.front().is_some_and(leaves) {
            return Vec::new();
        }
        let few = self.trades.len().min(TRADED);
        self.trades.drain(..few).collect()
    }
}

struct Seated {
    inbox: Arc<Mutex<Inbox>>,
    account: String,
    changed: u64,
    plays: Option<Plays>,
    /// To this player alone; without it their socket closes.
    tells: Option<mpsc::Sender<Bytes>>,
    /// Whether the zone keeps its player's character.
    keeps: bool,
}

impl Seated {
    /// Does what is left of its player's to their character, before it is let go.
    /// Returns how much there was of it.
    fn ends(&mut self, hub: &Hub, id: PlayerId, tally: &mut Tally) -> usize {
        let Some(plays) = &mut self.plays else {
            return 0;
        };
        let mut inbox = self.inbox.lock().unwrap();
        let afoot = hub.afoot(id);
        let deeds = inbox.rest();
        let much = deeds.iter().map(|d| 1 + lines(d)).sum();
        plays.weigh(deeds, &afoot, tally);
        plays.is(inbox.vitals.take(), afoot.place);
        much
    }

    /// Whether its socket has closed, and what it has still said is weighed as it leaves.
    fn gone(&self) -> bool {
        let closed = self.tells.as_ref().is_some_and(mpsc::Sender::is_closed);
        closed && self.plays.is_some()
    }

    fn deafens(&mut self) {
        if !self.gone() {
            // With its end of the channel gone, the socket closes.
            (self.plays, self.tells) = (None, None);
        }
    }
}

#[derive(Default)]
struct Told {
    players: AtomicUsize,
    sockets: AtomicUsize,
    addresses: Mutex<HashMap<IpAddr, usize>>,
    tick: AtomicU64,
    /// Whether the zone is told to stop.
    stops: AtomicBool,
    /// The dearest tick since the last scrape, and all of them, in microseconds.
    worst_us: AtomicU64,
    spent_us: AtomicU64,
    /// When the saves were last copied, in seconds, 0 for never.
    copied: Arc<AtomicU64>,
    /// As `Tally` has them.
    deeds: [AtomicU64; KINDS],
    refused: [AtomicU64; KINDS],
    unmoved: [[AtomicU64; REASONS.len()]; PLACES],
    /// As `Guard` has them: the worth found, how many again, and the worth of those.
    found: [AtomicU64; 3],
}

fn tells<const N: usize>(told: &[AtomicU64; N], now: &[u64; N]) {
    told.iter().zip(now).for_each(|(t, n)| t.store(*n, Relaxed));
}

#[derive(Clone)]
struct Shared {
    events: mpsc::Sender<Event>,
    snapshots: broadcast::Sender<Arc<Frames>>,
    news: broadcast::Sender<Bytes>,
    told: Arc<Told>,
    accounts: Option<Accounts>,
    live: Option<Arc<Live>>,
    closing: watch::Receiver<bool>,
}

/// Serves the valley on `listener`, the page in `pages` and the characters in
/// `saves`, with a copy each day in `copies`, until `shutdown` resolves and all
/// of them are written.
pub async fn serve(
    listener: TcpListener,
    accounts: Option<Accounts>,
    pages: Option<PathBuf>,
    saves: Option<Saves>,
    copies: Option<PathBuf>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let (events, rx) = mpsc::channel(SOCKETS * 2);
    let (snapshots, _) = broadcast::channel(SNAPSHOTS);
    let (news, _) = broadcast::channel(NEWS);
    let told = Arc::new(Told::default());
    let live = saves.clone().map(Live::new);
    let shared = live.as_ref().map(|l| l.shared.clone());
    let things = live.as_ref().map(|l| l.things.clone());
    let heaps = live.as_ref().map(|l| l.heaps.clone());
    let mut ticker = tokio::spawn(run_ticks(
        rx,
        snapshots.clone(),
        news.clone(),
        told.clone(),
        shared.unwrap_or_default(),
        Hub::of(things.unwrap_or_default(), heaps.unwrap_or_default()),
    ));
    let app = Router::new()
        .route("/ws", get(upgrade))
        .route("/play/ws", get(upgrade))
        .route("/health", get(|| async { "ok" }))
        .route("/metrics", get(metrics));
    if let Some((saves, into)) = saves.zip(copies) {
        tokio::spawn(saves.copies(into, told.copied.clone()));
    }
    let writes = live.clone().map(|l| tokio::spawn(l.writes()));
    let (close, closing) = watch::channel(false);
    let puts = Arc::new(Semaphore::new(characters::PUTS));
    let desk = || {
        Router::new()
            .route("/saves", get(characters::all))
            .route(
                "/saves/{slot}",
                put(characters::write).delete(characters::empty),
            )
            .layer(DefaultBodyLimit::max(MAX_SAVE))
            .with_state(Desk {
                live: live.clone(),
                accounts: accounts.clone(),
                puts: puts.clone(),
            })
    };
    let app = app.merge(desk()).nest("/play", desk());
    let app = match pages {
        Some(root) => crate::page::pages(app, root),
        None => app,
    }
    .with_state(Shared {
        events: events.clone(),
        snapshots,
        news,
        told: told.clone(),
        accounts,
        live: live.clone(),
        closing,
    });
    let ended = tokio::select! {
        served = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()) => served.map_err(Into::into),
        () = shutdown => Ok(()),
        ended = &mut ticker => Err(anyhow::anyhow!("the tick task ended: {:?}", ended.err())),
    };
    if let Some(live) = live {
        stops(&live, &told, &events, &mut ticker).await;
    }
    if let Some(writes) = writes {
        writes.abort();
    }
    let _ = close.send(true);
    let _ = timeout(CLOSES, async {
        while told.sockets.load(Relaxed) > 0 {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    ended
}

/// Has all that was said weighed and written.
async fn stops(
    live: &Arc<Live>,
    told: &Told,
    events: &mpsc::Sender<Event>,
    ticker: &mut JoinHandle<Vec<Seated>>,
) {
    live.stop();
    if ticker.is_finished() {
        return live.last(LAST).await;
    }
    told.stops.store(true, Relaxed);
    // A socket closes as its seat is let go of, which is not to be before all is written.
    let seats = timeout(CLOSES, async {
        let _ = events.send(Event::Stop).await;
        ticker.await
    })
    .await;
    live.last(LAST).await;
    drop(seats);
}

/// When the valley's first day began, in seconds since 1970: 2026-12-01.
const DAWN: u64 = 1_796_083_200;

/// The tick at a moment, the same for every zone: a player is paid for a day
/// once, so no two days may have one number.
fn ticks_by(now: SystemTime) -> u64 {
    let since = now.duration_since(UNIX_EPOCH + Duration::from_secs(DAWN));
    (since.unwrap_or_default().as_secs_f64() * f64::from(TICK_HZ)) as u64
}

async fn run_ticks(
    mut events: mpsc::Receiver<Event>,
    snapshots: broadcast::Sender<Arc<Frames>>,
    news: broadcast::Sender<Bytes>,
    told: Arc<Told>,
    sources: Arc<Mutex<Sources>>,
    mut hub: Hub,
) -> Vec<Seated> {
    // To try what comes by night without a wait for it.
    match std::env::var("ZONE_HOUR").ok().and_then(|h| h.parse().ok()) {
        Some(hour) => hub.wait(hour),
        None => hub.skip(ticks_by(SystemTime::now())),
    }
    let first = hub.tick_number();
    let mut clock = interval(Duration::from_secs(1) / TICK_HZ);
    clock.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut seated: BTreeMap<PlayerId, Seated> = BTreeMap::new();
    let mut tally = Tally::default();
    tally.guard = Guard::from_env();
    let mut trades = Trades::default();
    loop {
        clock.tick().await;
        let began = Instant::now();
        let mut left = 0;
        // Who comes or leaves when there is no more time for it is first in the next tick, but a stop waits for nobody.
        while !hub.busy()
            && (left < LEFT || told.stops.load(Relaxed))
            && let Ok(event) = events.try_recv()
        {
            match event {
                Event::Join(Holder { account, name }, join, inbox, held, tells, reply) => {
                    let had = seated
                        .iter()
                        .find(|(_, s)| !account.is_empty() && s.account == account);
                    if let Some(id) = had.map(|(&id, _)| id) {
                        let mut old = seated.remove(&id).unwrap();
                        old.inbox.lock().unwrap().replaced = true;
                        left += old.ends(&hub, id, &mut tally);
                        hub.leave(id);
                    }
                    let whose = held.as_ref().map(|h| h.whose().clone());
                    let seat = hub.join(&account, whose, &name, join.foot, join.below, join.look);
                    let id = seat.as_ref().map(|s| s.0);
                    let heard = reply.send(seat).is_ok();
                    if let Some(id) = id {
                        if heard {
                            let changed = hub.tick_number();
                            let keeps = held.is_some();
                            let own = tells.clone();
                            seated.insert(
                                id,
                                Seated {
                                    inbox,
                                    account,
                                    changed,
                                    plays: held.map(|held| Plays::new(held, join.page, own)),
                                    tells: Some(tells),
                                    keeps,
                                },
                            );
                        } else {
                            hub.leave(id);
                        }
                    }
                }
                Event::Leave(id) => {
                    if let Some(mut seat) = seated.remove(&id) {
                        left += seat.ends(&hub, id, &mut tally);
                    }
                    hub.leave(id);
                }
                Event::Stop => {
                    for (&id, seat) in &mut seated {
                        seat.ends(&hub, id, &mut tally);
                    }
                    return seated.into_values().collect();
                }
            }
        }
        let tick = hub.tick_number();
        let mut said = Vec::new();
        for (&id, seat) in &mut seated {
            if seat.gone() {
                continue;
            }
            let mut inbox = seat.inbox.lock().unwrap();
            for input in inbox.inputs.drain(..) {
                hub.input(id, &input);
            }
            let few = inbox.asks.len().min(ASKED);
            for ask in inbox.asks.drain(..few) {
                if !(seat.keeps && hub.denies(id, &ask)) {
                    hub.ask(id, &ask);
                }
            }
            for gate in std::mem::take(&mut inbox.gates).into_values() {
                hub.gate(id, &gate);
            }
            let few = inbox.strikes.len().min(STRUCK);
            for strike in inbox.strikes.drain(..few) {
                hub.strike(id, &strike);
            }
            if let Some(lead) = inbox.lead.take() {
                hub.lead(id, lead);
            }
            let few = inbox.blows.len().min(STRUCK);
            for blow in inbox.blows.drain(..few) {
                hub.blow(id, blow);
            }
            let few = inbox.searches.len().min(STRUCK);
            for search in inbox.searches.drain(..few) {
                // What the zone knows of is taken by a deed.
                if seat.keeps && sources::held(ZoneSourceKind::Foe, &search.foe).is_some() {
                    continue;
                }
                if let (true, Some(t)) = (hub.search(id, &search), &search.takes) {
                    let mut sources = locked(&sources);
                    sources.aside(&search.foe, &t.r#ref, t.count, now_ms());
                }
            }
            let few = inbox.marks.len().min(MARKED);
            for mark in inbox.marks.drain(..few) {
                hub.mark(id, mark);
            }
            if tick >= seat.changed + CHANGES
                && let Some(look) = inbox.look.take()
            {
                seat.changed = tick;
                hub.look(id, look);
            }
            let Some(plays) = &mut seat.plays else {
                if let Some(tells) = &seat.tells
                    && let Some(frame) = hub.lies(id, &BTreeSet::new(), tells.capacity() > OWNS / 2)
                {
                    let _ = tells.try_send(frame);
                }
                continue;
            };
            let afoot = hub.afoot(id);
            let few = if plays.waits() { 0 } else { WEIGHED };
            plays.weigh(inbox.deeds(few, LINES), &afoot, &mut tally);
            plays.is(inbox.vitals.take(), afoot.place);
            let traded = inbox.traded(plays.waits());
            said.extend(traded.into_iter().map(|t| (id, t)));
            match plays.answers(|named, room| hub.lies(id, named, room)) {
                Goes::On => {}
                Goes::Lost => {
                    inbox.replaced = true;
                    (seat.plays, seat.tells) = (None, None);
                }
                Goes::Deaf => {
                    drop(inbox);
                    seat.deafens();
                }
            }
        }
        if !(said.is_empty() && trades.idle()) {
            let (beside, now) = (|a, b| hub.beside(a, b), now_ms());
            let mut players = (seated.iter_mut())
                .filter(|(_, seat)| !seat.gone())
                .filter_map(|(&id, seat)| Some((id, seat.plays.as_mut()?)))
                .collect();
            for (id, said) in said {
                trades.hears(id, &said, &mut players, beside, now);
            }
            trades.tends(&mut players, beside, now);
        }
        tally.guard.tends(now_ms());
        let guard = &tally.guard;
        tells(&told.found, &[guard.worth, guard.again, guard.again_worth]);
        tells(&told.deeds, &tally.deeds);
        tells(&told.refused, &tally.refused);
        for (told, now) in told.unmoved.iter().zip(&tally.unmoved) {
            tells(told, now);
        }
        if let Some(frames) = hub.tick() {
            let _ = snapshots.send(Arc::new(frames));
        }
        if let Some(frame) = hub.news() {
            let _ = news.send(frame);
        }
        hub.tends(&mut locked(&sources), now_ms());
        let spent = began.elapsed().as_micros() as u64;
        told.worst_us.fetch_max(spent, Relaxed);
        told.spent_us.fetch_add(spent, Relaxed);
        told.players.store(hub.players(), Relaxed);
        told.tick.store(hub.tick_number() - first, Relaxed);
    }
}

/// A counter with a line for each kind there is; the first is what is of none.
fn counted<const N: usize>(
    name: &str,
    label: &str,
    all: &[AtomicU64; N],
    of: impl Fn(i32) -> Option<&'static str>,
) -> String {
    let mut lines = format!("# TYPE {name} counter\n");
    for (kind, n) in (0..).zip(all) {
        let kind = short(of(kind));
        lines += &format!("{name}{{{label}=\"{kind}\"}} {}\n", n.load(Relaxed));
    }
    lines
}

/// What a kind is called after its enum's own name.
fn short(kind: Option<&str>) -> String {
    let kind = kind.and_then(|k| k.rsplit_once("_KIND_"));
    kind.map_or_else(String::new, |k| k.1.to_ascii_lowercase())
}

async fn metrics(State(Shared { told, live, .. }): State<Shared>) -> impl IntoResponse {
    let (characters, unwritten) = live.as_ref().map_or((0, 0.0), |l| l.count());
    let deed = |k| ZoneDeedKind::try_from(k).ok().map(|k| k.as_str_name());
    let found = ["found_worth", "found_again", "found_again_worth"];
    let mut deeds = counted("psx_zone_deeds_total", "kind", &told.deeds, deed)
        + &counted("psx_zone_deeds_refused_total", "kind", &told.refused, deed)
        + "# TYPE psx_zone_moves_refused_total counter\n";
    for (kind, all) in (0..).zip(&told.unmoved) {
        let source = ZoneSourceKind::try_from(kind).ok();
        let source = short(source.map(|k| k.as_str_name()));
        let source = placed(kind as usize).unwrap_or(&source);
        for (reason, n) in REASONS.iter().zip(all) {
            deeds += &format!(
                "psx_zone_moves_refused_total{{source=\"{source}\",reason=\"{reason}\"}} {}\n",
                n.load(Relaxed)
            );
        }
    }
    for (name, n) in found.iter().zip(&told.found) {
        let (name, n) = (format!("psx_zone_{name}_total"), n.load(Relaxed));
        deeds += &format!("# TYPE {name} counter\n{name} {n}\n");
    }
    format!(
        "# TYPE psx_zone_players gauge\npsx_zone_players {}\n\
         # TYPE psx_zone_sockets gauge\npsx_zone_sockets {}\n\
         # TYPE psx_zone_ticks_total counter\npsx_zone_ticks_total {}\n\
         # TYPE psx_zone_tick_seconds_total counter\npsx_zone_tick_seconds_total {}\n\
         # TYPE psx_zone_tick_worst_seconds gauge\npsx_zone_tick_worst_seconds {}\n\
         # TYPE psx_zone_saves_copied_timestamp_seconds gauge\npsx_zone_saves_copied_timestamp_seconds {}\n\
         # TYPE psx_zone_characters gauge\npsx_zone_characters {characters}\n\
         # TYPE psx_zone_sheets_written_total counter\npsx_zone_sheets_written_total {}\n\
         # TYPE psx_zone_sheet_unwritten_seconds gauge\npsx_zone_sheet_unwritten_seconds {unwritten}\n\
         # TYPE psx_zone_deeds_fell_total counter\npsx_zone_deeds_fell_total {}\n{deeds}",
        told.players.load(Relaxed),
        told.sockets.load(Relaxed),
        told.tick.load(Relaxed),
        told.spent_us.load(Relaxed) as f64 / 1e6,
        told.worst_us.swap(0, Relaxed) as f64 / 1e6,
        told.copied.load(Relaxed),
        live.as_ref().map_or(0, |l| l.written.load(Relaxed)),
        live.as_ref().map_or(0, |l| l.fell.load(Relaxed)),
    )
}

/// Counts a socket for as long as it is held.
struct Open(Arc<Told>, IpAddr);

impl Open {
    fn one(told: &Arc<Told>, from: IpAddr) -> Option<Self> {
        let open = Self(told.clone(), from);
        let all = told.sockets.fetch_add(1, Relaxed);
        let mut addresses = told.addresses.lock().unwrap();
        let own = addresses.entry(from).or_default();
        *own += 1;
        // Its drop takes the lock.
        let fits = all < SOCKETS && (from.is_loopback() || *own <= PER_ADDRESS);
        drop(addresses);
        fits.then_some(open)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.sockets.fetch_sub(1, Relaxed);
        let mut addresses = self.0.addresses.lock().unwrap();
        if let Some(own) = addresses.get_mut(&self.1) {
            *own -= 1;
            if *own == 0 {
                addresses.remove(&self.1);
            }
        }
    }
}

async fn upgrade(
    ws: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(shared): State<Shared>,
) -> impl IntoResponse {
    let from = extract_client_ip(&headers).unwrap_or(peer.ip().to_canonical());
    let Some(open) = Open::one(&shared.told, from) else {
        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| async move {
            connection(socket, shared).await;
            drop(open);
        })
}

fn decode(frame: &[u8]) -> Option<zone_client_message::Message> {
    ZoneClientMessage::decode(frame).ok()?.message
}

/// The join a client opens with, if it sends one in time.
async fn introduced(socket: &mut WebSocket) -> Option<ZoneJoin> {
    let first = timeout(JOIN_WITHIN, socket.recv()).await.ok()??.ok()?;
    match first {
        Message::Binary(frame) => match decode(&frame)? {
            zone_client_message::Message::Join(join) => Some(join),
            _ => None,
        },
        _ => None,
    }
}

/// Who a join is, or why it may not be.
async fn admitted(
    join: &ZoneJoin,
    accounts: Option<&Accounts>,
    keeps: bool,
) -> Result<Holder, ZoneRefusalKind> {
    if join.ground != ground::hash() {
        return Err(ZoneRefusalKind::Ground);
    }
    // A page from before the zone held characters would play one by its own word.
    if (accounts.is_some() && join.page == 0) || (keeps && join.knows < KNOWS) {
        return Err(ZoneRefusalKind::Ground);
    }
    match accounts {
        None => Ok(Holder {
            account: String::new(),
            name: cleaned(&join.character_name),
        }),
        Some(a) => a
            .holder(&join.access_token)
            .await
            .ok_or(ZoneRefusalKind::SignIn),
    }
}

async fn connection(mut socket: WebSocket, shared: Shared) {
    let Some(join) = introduced(&mut socket).await else {
        return;
    };
    let slot = join.slot.and_then(|s| u8::try_from(s).ok());
    let kept = shared.live.as_ref().zip(slot.filter(|s| *s < SLOTS));
    let mut holder = match admitted(&join, shared.accounts.as_ref(), kept.is_some()).await {
        Ok(holder) => holder,
        Err(kind) => return turn_away(socket, kind).await,
    };
    let (tells, own) = mpsc::channel(OWNS);
    let held = match kept {
        Some((live, slot)) => {
            if shared.accounts.is_none() {
                holder.account = ANYONE.into();
            }
            match live.take(&holder.account, slot, join.page).await {
                Ok(held) if Live::outlived(&held, join.page) => {
                    drop(held);
                    return turn_away(socket, ZoneRefusalKind::Elsewhere).await;
                }
                Ok(held) => Some(held),
                Err(e) => {
                    tracing::error!("a character could not be loaded: {e:#}");
                    return;
                }
            }
        }
        None => None,
    };
    // Before the join: what comes twice is the same twice, and nothing is missed.
    let mut news = shared.news.subscribe();
    let mut snapshots = shared.snapshots.subscribe();
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let (reply, seat) = oneshot::channel();
    let keeps = held.is_some();
    let asked = Event::Join(holder, Box::new(join), inbox.clone(), held, tells, reply);
    if shared.events.send(asked).await.is_err() {
        return;
    }
    let seat = match seat.await {
        Ok(Some(seat)) => seat,
        Ok(None) => return turn_away(socket, ZoneRefusalKind::Full).await,
        Err(_) => return,
    };
    let id = seat.0;
    let mut closing = shared.closing.clone();
    tokio::select! {
        () = seated(seat, socket, &mut snapshots, &mut news, own, keeps, &inbox) => {}
        _ = closing.wait_for(|c| *c) => {}
    }
    let _ = shared.events.send(Event::Leave(id)).await;
}

async fn turn_away(mut socket: WebSocket, kind: ZoneRefusalKind) {
    let _ = timeout(SEND_WITHIN, async {
        let _ = socket.send(Message::Binary(refusal(kind))).await;
        let _ = socket.close().await;
    })
    .await;
}

/// Carries frames both ways until either side is done.
async fn seated(
    (id, welcome): (PlayerId, Bytes),
    socket: WebSocket,
    snapshots: &mut broadcast::Receiver<Arc<Frames>>,
    news: &mut broadcast::Receiver<Bytes>,
    mut own: mpsc::Receiver<Bytes>,
    keeps: bool,
    inbox: &Mutex<Inbox>,
) {
    let (mut tx, mut rx) = socket.split();
    let down = async {
        let mut frame = welcome;
        loop {
            let replaced = inbox.lock().unwrap().replaced;
            if replaced {
                frame = refusal(ZoneRefusalKind::Elsewhere);
            }
            let sent = timeout(SEND_WITHIN, tx.send(Message::Binary(frame))).await;
            if replaced || !matches!(sent, Ok(Ok(()))) {
                return;
            }
            frame = loop {
                tokio::select! {
                    next = snapshots.recv() => match next {
                        Ok(all) => match all.get(&id) {
                            Some(own) => break own.clone(),
                            None => continue,
                        },
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return,
                    },
                    next = news.recv() => match next {
                        Ok(next) => break next,
                        Err(_) => return,
                    },
                    next = own.recv() => match next {
                        Some(next) => break next,
                        // It may have been let go of for the reason `replaced` has.
                        None if inbox.lock().unwrap().replaced => break Bytes::new(),
                        None => return,
                    },
                }
            };
        }
    };
    let up = async {
        let mut budget = Bucket::full(Instant::now());
        let mut until = tokio::time::Instant::now() + SILENT;
        while let Ok(Some(Ok(message))) = timeout_at(until, rx.next()).await {
            let frame = match message {
                Message::Binary(frame) => frame,
                Message::Close(_) => return,
                _ => continue,
            };
            let message = decode(&frame);
            if let Some(zone_client_message::Message::Deed(deed)) = message {
                let mut inbox = inbox.lock().unwrap();
                if !keeps {
                    continue;
                }
                inbox.deed_bytes += frame.len();
                if inbox.deeds.len() == DEEDS || inbox.deed_bytes > DEED_BYTES {
                    inbox.deed_bytes -= frame.len();
                    return;
                }
                inbox.deeds.push_back((frame.len(), deed));
                continue;
            }
            // One that is not heard would leave a yes standing, and it is but the last thing in there.
            if let Some(zone_client_message::Message::Trade(said)) = &message
                && said.does() == ZoneTradeDoes::Leave
            {
                if keeps {
                    inbox.lock().unwrap().trade(said.clone());
                }
                continue;
            }
            if !budget.take(Instant::now()) {
                continue;
            }
            let mut inbox = inbox.lock().unwrap();
            match message {
                Some(zone_client_message::Message::Vitals(vitals)) => inbox.vitals = Some(vitals),
                Some(zone_client_message::Message::Input(input)) => {
                    until = tokio::time::Instant::now() + SILENT;
                    if inbox.inputs.len() == INBOX {
                        inbox.inputs.pop_front();
                    }
                    inbox.inputs.push_back(input);
                }
                Some(zone_client_message::Message::Look(look)) => inbox.look = Some(look),
                Some(zone_client_message::Message::Ask(ask)) if inbox.asks.len() < ASKS => {
                    inbox.asks.push_back(ask);
                }
                Some(zone_client_message::Message::Gate(gate)) if inbox.gates.len() < ASKS => {
                    inbox.gates.insert(gate.gate, gate);
                }
                Some(zone_client_message::Message::Strike(strike))
                    if inbox.strikes.len() < STRIKES =>
                {
                    inbox.strikes.push_back(strike);
                }
                Some(zone_client_message::Message::Lead(lead)) => inbox.lead = Some(lead),
                Some(zone_client_message::Message::Blow(blow)) if inbox.blows.len() < STRIKES => {
                    inbox.blows.push_back(blow);
                }
                Some(zone_client_message::Message::Search(search))
                    if inbox.searches.len() < STRIKES =>
                {
                    inbox.searches.push_back(search);
                }
                Some(zone_client_message::Message::Trade(said)) if keeps => inbox.trade(said),
                Some(zone_client_message::Message::Mark(mark)) if inbox.marks.len() < MARKS => {
                    inbox.marks.push_back(mark);
                }
                _ => {}
            }
        }
    };
    tokio::select! {
        () = down => {}
        () = up => {}
    }
}

#[cfg(test)]
mod tests {
    use kbve_proto::kbve::chuckrpg::v1::{
        ZoneChange, ZoneLoose, ZoneServerMessage, ZoneTable, ZoneTableStands, zone_server_message,
    };
    use kbve_proto::kbve::item::v1::HeldItem;
    use psx_sim::zone::{ROOM, SEEKS};

    use super::*;
    use crate::hub::tests::SHUT_IN;
    use crate::live::tests::{held, live};
    use crate::saves::Does;

    async fn join(events: &mpsc::Sender<Event>, account: &str) -> (Arc<Mutex<Inbox>>, PlayerId) {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let (reply, seat) = oneshot::channel();
        let holder = Holder {
            account: account.into(),
            name: account.into(),
        };
        let tells = mpsc::channel(OWNS).0;
        let join = Event::Join(holder, Box::default(), inbox.clone(), None, tells, reply);
        events.send(join).await.ok().unwrap();
        (inbox, seat.await.unwrap().unwrap().0)
    }

    #[tokio::test]
    async fn who_goes_in_the_middle_of_a_tick_has_their_last_deed_weighed_as_they_leave() {
        for (name, closes) in [("closed", true), ("slow", false)] {
            let (path, _, live) = live(name);
            let taken = live.take("a", 0, 1).await.unwrap();
            let character = held(&live.find(&("a".into(), 0)).unwrap());
            let (tells, own) = mpsc::channel(1);
            let mut seat = Seated {
                inbox: Arc::default(),
                account: "a".into(),
                changed: 0,
                plays: Some(Plays::new(taken, 1, tells.clone())),
                tells: Some(tells),
                keeps: true,
            };
            assert!(!seat.gone());
            if closes {
                drop(own);
            } else {
                let full = seat.tells.as_ref().unwrap().try_send(Bytes::new());
                assert!(full.is_ok());
            }
            assert_eq!(seat.plays.as_mut().unwrap().answer(), Goes::Deaf);
            seat.deafens();
            assert_eq!((seat.gone(), seat.plays.is_some()), (closes, closes));
            let change = ZoneChange {
                r#ref: "log".into(),
                by: 2,
            };
            let deed = ZoneDeed {
                seq: 1,
                kind: ZoneDeedKind::Found.into(),
                changes: vec![change],
                ..ZoneDeed::default()
            };
            seat.inbox.lock().unwrap().deeds.push_back((0, deed));
            let much = seat.ends(&Hub::default(), 1, &mut Tally::default());
            let logs = Plays::new(character, 2, mpsc::channel(1).0).count("log");
            assert_eq!((much, logs), if closes { (2, 2) } else { (0, 0) });
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn a_zone_that_starts_anew_goes_on_with_the_days() {
        let at = |s| UNIX_EPOCH + Duration::from_secs(DAWN + s);
        assert_eq!(ticks_by(UNIX_EPOCH), 0);
        assert_eq!(ticks_by(at(60)), 60 * u64::from(TICK_HZ));
        let mut hub = Hub::default();
        hub.skip(ticks_by(at(90 * 86_400)));
        let first = hub.tick_number();
        for _ in 0..TICK_HZ {
            hub.tick();
        }
        let mut next = Hub::default();
        next.skip(ticks_by(at(90 * 86_400 + 1)));
        assert_eq!(
            (next.tick_number(), hub.tick_number()),
            (first + 30, first + 30)
        );
    }

    #[tokio::test]
    async fn an_account_has_one_seat_and_changes_clothes_in_its_time() {
        let (events, rx) = mpsc::channel(8);
        let told = Arc::new(Told::default());
        tokio::spawn(run_ticks(
            rx,
            broadcast::channel(8).0,
            broadcast::channel(8).0,
            told.clone(),
            Arc::default(),
            Hub::default(),
        ));
        let (first, old) = join(&events, "ann").await;
        let (second, new) = join(&events, "ann").await;
        let (other, _) = join(&events, "bob").await;
        assert_ne!(old, new);
        let replaced = |i: &Mutex<Inbox>| i.lock().unwrap().replaced;
        assert!(replaced(&first) && !replaced(&second) && !replaced(&other));
        events.send(Event::Leave(old)).await.ok().unwrap();
        second.lock().unwrap().look = Some(ZoneLook::default());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(told.players.load(Relaxed), 2);
        assert!(second.lock().unwrap().look.is_some(), "too soon");
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(second.lock().unwrap().look.is_none());
    }

    #[test]
    fn those_who_come_in_shut_in_at_once_do_so_a_few_in_a_tick() {
        let mut hub = Hub::default();
        let mut most = 0;
        for _ in 0..40 {
            hub.join("", None, "", Some(SHUT_IN), false, None).unwrap();
            if hub.busy() {
                most = most.max(hub.sought());
                hub.tick();
                assert!(!hub.busy());
            }
        }
        assert!((SEEKS..3 * SEEKS + ROOM).contains(&most), "{most} steps");
    }

    /// In which tick each of these accounts came in, who all ask to be where one is shut in.
    async fn ticks_of(accounts: impl Iterator<Item = String>) -> Vec<u64> {
        let (events, rx) = mpsc::channel(SOCKETS * 2);
        let mut seats = Vec::new();
        for account in accounts {
            let (reply, seat) = oneshot::channel();
            let holder = Holder {
                account,
                name: String::new(),
            };
            let join = ZoneJoin {
                foot: Some(SHUT_IN),
                ..ZoneJoin::default()
            };
            let tells = mpsc::channel(OWNS).0;
            let join = Event::Join(holder, Box::new(join), Arc::default(), None, tells, reply);
            events.send(join).await.ok().unwrap();
            seats.push(seat);
        }
        tokio::spawn(run_ticks(
            rx,
            broadcast::channel(8).0,
            broadcast::channel(8).0,
            Arc::default(),
            Arc::default(),
            Hub::default(),
        ));
        let mut ticks = Vec::new();
        for seat in seats {
            let (_, welcome) = seat.await.unwrap().unwrap();
            let Some(zone_server_message::Message::Welcome(welcome)) =
                ZoneServerMessage::decode(welcome).unwrap().message
            else {
                panic!("no welcome");
            };
            ticks.push(welcome.tick);
        }
        ticks
    }

    #[tokio::test]
    async fn those_who_come_in_at_once_all_do_in_the_order_they_came() {
        let ticks = ticks_of((0..30).map(|i| i.to_string())).await;
        assert!(ticks.is_sorted(), "{ticks:?}");
        let at_once = ticks.chunk_by(|a, b| a == b).map(<[_]>::len).max();
        assert!(at_once < Some(10), "{ticks:?}");
    }

    #[tokio::test]
    async fn an_account_that_joins_again_and_again_keeps_nobody_waiting() {
        let again = (0..40).map(|_| "ann".to_owned());
        let ticks = ticks_of(again.chain(["bob".to_owned()])).await;
        assert!(ticks[40] <= ticks[0] + 1, "{ticks:?}");
    }

    #[tokio::test]
    async fn a_signed_in_page_from_before_this_is_to_load_again() {
        let mut join = ZoneJoin {
            ground: ground::hash(),
            ..ZoneJoin::default()
        };
        let accounts = Accounts::at("http://127.0.0.1:9");
        let signed = admitted(&join, Some(&accounts), false).await;
        assert_eq!(signed.err(), Some(ZoneRefusalKind::Ground));
        assert!(admitted(&join, None, false).await.is_ok());
        join.page = 1;
        for (knows, accounts) in [(0, Some(&accounts)), (0, None), (KNOWS - 1, None)] {
            join.knows = knows;
            let old = admitted(&join, accounts, true).await;
            assert_eq!(old.err(), Some(ZoneRefusalKind::Ground));
            assert!(admitted(&join, None, false).await.is_ok());
        }
        join.knows = KNOWS;
        assert!(admitted(&join, None, true).await.is_ok());
        let signed = admitted(&join, Some(&accounts), false).await;
        assert_eq!(signed.err(), Some(ZoneRefusalKind::SignIn));
    }

    #[test]
    fn an_address_holds_only_so_many_sockets() {
        let told = Arc::new(Told::default());
        let (a, b) = ([9, 9, 9, 1].into(), [9, 9, 9, 2].into());
        let mut held: Vec<_> = (0..PER_ADDRESS).map(|_| Open::one(&told, a)).collect();
        assert!(held.iter().all(Option::is_some));
        assert!(Open::one(&told, a).is_none());
        assert!(Open::one(&told, b).is_some());
        held.pop();
        assert!(Open::one(&told, a).is_some());
        held.clear();
        assert!(told.addresses.lock().unwrap().is_empty());
        assert_eq!(told.sockets.load(Relaxed), 0);
    }

    #[test]
    fn a_tick_takes_few_deeds_and_of_long_ones_fewer_but_never_none() {
        let mut inbox = Inbox::default();
        let long = |lines: usize| ZoneDeed {
            changes: vec![Default::default(); lines],
            ..ZoneDeed::default()
        };
        for lines in [vec![2; 10], vec![LINES, 1, LINES - 1, 1, LINES * 2, 1]].concat() {
            inbox.deeds.push_back((lines, long(lines)));
            inbox.deed_bytes += lines;
        }
        let mut ticks = Vec::new();
        while !inbox.deeds.is_empty() {
            ticks.push(inbox.deeds(WEIGHED, LINES).len());
        }
        assert_eq!(ticks, [8, 2, 1, 2, 1, 1, 0, 1]);
        assert_eq!(inbox.deed_bytes, 0);

        for (lines, ticks) in [(257, 3), (256, 2), (128, 1), (2, 0)] {
            for seq in [1, 2] {
                let lines = if seq == 1 { lines } else { 2 };
                inbox
                    .deeds
                    .push_back((lines, ZoneDeed { seq, ..long(lines) }));
                inbox.deed_bytes += lines;
            }
            let first = inbox.deeds(WEIGHED, LINES);
            let mut waits = 0;
            while !inbox.deeds.is_empty() {
                let left = inbox.deeds(WEIGHED, LINES);
                assert!(left.iter().all(|d| d.seq == 2));
                waits += 1;
            }
            assert_eq!((first[0].seq, waits), (1, ticks), "{lines}");
        }

        for lines in [LINES * 9, 1, 2] {
            inbox.deeds.push_back((lines, long(lines)));
            inbox.deed_bytes += lines;
        }
        assert_eq!(inbox.deeds(WEIGHED, LINES).len(), 1);
        assert!(inbox.deeds(WEIGHED, LINES).is_empty());
        assert_eq!((inbox.rest().len(), inbox.deed_bytes), (2, 0));
    }

    /// A zone with players whose characters it keeps, each with a full inbox.
    struct Full {
        told: Arc<Told>,
        path: std::path::PathBuf,
        live: Arc<Live>,
        events: mpsc::Sender<Event>,
        ends: tokio::task::JoinHandle<Vec<Seated>>,
        seats: Vec<Seat>,
    }

    struct Seat {
        inbox: Arc<Mutex<Inbox>>,
        id: PlayerId,
        own: mpsc::Receiver<Bytes>,
    }

    /// An odd number of them, so that one coin is laid down after all.
    const SAID: u32 = 511;
    const WITHIN: Duration = Duration::from_secs(20);
    /// So many that the last of them waits for longer than an answer does.
    const MANY: usize = 24;

    impl Full {
        async fn new(name: &str, players: usize) -> Self {
            let (path, saves, live) = crate::live::tests::live(name);
            let (events, rx) = mpsc::channel(64);
            let (snapshots, news) = (broadcast::channel(8).0, broadcast::channel(8).0);
            let told = Arc::new(Told::default());
            let run = run_ticks(
                rx,
                snapshots,
                news,
                told.clone(),
                Arc::default(),
                Hub::default(),
            );
            let ends = tokio::spawn(run);
            tokio::spawn(live.clone().writes());
            let seats = Vec::new();
            let mut all = Self {
                told,
                path,
                live,
                events,
                ends,
                seats,
            };
            for n in 0..players {
                saves.put(&format!("p{n}"), 0, 0, Does::Save("{}")).unwrap();
                let seat = all.joins(n, 1).await.await.unwrap();
                all.seats.push(seat);
            }
            all
        }

        /// Says the join, and returns what waits for the seat.
        async fn joins(&self, n: usize, page: u32) -> tokio::task::JoinHandle<Seat> {
            let account = format!("p{n}");
            let held = self.live.take(&account, 0, page).await.unwrap();
            let inbox = Arc::new(Mutex::new(Inbox::default()));
            let (reply, seat) = oneshot::channel();
            let holder = Holder {
                name: account.clone(),
                account,
            };
            let (tells, own) = mpsc::channel(OWNS);
            let join = Box::new(ZoneJoin {
                page,
                ..ZoneJoin::default()
            });
            let join = Event::Join(holder, join, inbox.clone(), Some(held), tells, reply);
            self.events.send(join).await.ok().unwrap();
            tokio::spawn(async move {
                let id = seat.await.unwrap().unwrap().0;
                Seat { inbox, id, own }
            })
        }

        fn says_much(&self, n: usize) {
            let mut inbox = self.seats[n].inbox.lock().unwrap();
            for seq in 1..=SAID {
                let (kind, by) = match seq % 2 {
                    1 => (ZoneDeedKind::Laid, -1),
                    _ => (ZoneDeedKind::Found, 1),
                };
                // Two that cancel each other, so that one who leaves fills a tick.
                let change = |by| ZoneChange {
                    r#ref: "coin".into(),
                    by,
                };
                let deed = ZoneDeed {
                    seq,
                    kind: kind.into(),
                    changes: [by, 1, -1].map(change).into(),
                    ..ZoneDeed::default()
                };
                inbox.deeds.push_back((0, deed));
            }
        }

        /// As a socket does that closes.
        async fn leaves(&mut self, n: usize) {
            self.seats[n].own.close();
            self.events
                .send(Event::Leave(self.seats[n].id))
                .await
                .ok()
                .unwrap();
        }

        /// The coins of one on the disk, and the last deed of its first page.
        fn kept(&self, n: usize) -> (u32, u32) {
            let all = self.live.saves.all(&format!("p{n}")).unwrap();
            let sheet = all[0].sheet.as_ref().unwrap();
            (sheet.have["coin"], sheet.ack(1))
        }

        async fn stops(self, had: u32) {
            let players = self.seats.len();
            let Self {
                told,
                path,
                live,
                events,
                mut ends,
                seats,
            } = self;
            super::stops(&live, &told, &events, &mut ends).await;
            for n in 0..players {
                let all = live.saves.all(&format!("p{n}")).unwrap();
                let sheet = all[0].sheet.as_ref().unwrap();
                assert_eq!((sheet.have["coin"], sheet.ack(1)), (had - 1, SAID), "p{n}");
            }
            drop(seats);
            std::fs::remove_file(path).unwrap();
        }
    }

    async fn full(name: &str, players: usize) -> (Full, u32) {
        let all = Full::new(name, players).await;
        all.live.write().await.unwrap();
        let had = all.kept(0).0;
        (all, had)
    }

    async fn goes(name: &str, anew: bool) {
        let (mut all, had) = full(name, MANY).await;
        if !anew {
            all.seats.iter_mut().for_each(|s| s.own.close());
        }
        (0..MANY).for_each(|n| all.says_much(n));
        let mut again = Vec::new();
        for n in 0..MANY {
            if anew {
                again.push(all.joins(n, 9).await);
            } else {
                all.leaves(n).await;
            }
        }
        let heard = |s: &Seat| s.inbox.lock().unwrap().deeds.is_empty();
        let (mut was, began) = (0, Instant::now());
        while was < MANY {
            assert!(began.elapsed() < WITHIN, "{was} are through");
            tokio::time::sleep(Duration::from_millis(1)).await;
            let now = all.seats.iter().filter(|s| heard(s)).count();
            let some = |s: &&Seat| !heard(s) && s.inbox.lock().unwrap().deeds.len() < SAID as usize;
            assert!(
                anew || all.seats.iter().find(some).is_none(),
                "each in its turn"
            );
            assert!(now <= was + 1, "{was} {now}");
            if now != was {
                // What is on the disk meanwhile is as it was after some deed, and not the end of it.
                all.live.write().await.unwrap();
                let (coins, ack) = all.kept(MANY - 1);
                assert_eq!(coins, had - ack % 2);
            }
            was = now;
        }
        for seat in again {
            seat.await.unwrap();
        }
        all.stops(had).await;
    }

    #[tokio::test]
    async fn who_leaves_with_much_unsaid_goes_one_after_the_other_and_all_of_it_counts() {
        goes("left-much", false).await;
    }

    #[tokio::test]
    async fn who_joins_anew_with_much_unsaid_goes_one_after_the_other_as_well() {
        goes("left-anew", true).await;
    }

    #[tokio::test]
    async fn a_zone_that_stops_while_they_leave_weighs_all_of_it_first() {
        // At one a tick they would take longer than a stop waits.
        const MOST: usize = 40;
        let (mut all, had) = full("left-stops", MOST).await;
        (0..MOST).for_each(|n| all.says_much(n));
        for n in 0..MOST - 2 {
            all.leaves(n).await;
        }
        all.stops(had).await;
    }

    #[tokio::test]
    async fn who_joins_again_has_a_sheet_with_all_that_was_said_before() {
        for (name, page, leaves) in [("same", 1, true), ("next", 9, true), ("tab", 9, false)] {
            let (mut all, had) = full(&format!("left-{name}"), 6).await;
            (0..6).for_each(|n| all.says_much(n));
            for n in 0..5 {
                all.leaves(n).await;
            }
            if leaves {
                all.leaves(5).await;
            }
            let mut again = all.joins(5, page).await.await.unwrap();
            let sheet = loop {
                let told = timeout(WITHIN, again.own.recv()).await.unwrap();
                let told = ZoneServerMessage::decode(told.unwrap());
                if let Some(zone_server_message::Message::Own(own)) = told.unwrap().message
                    && let Some(sheet) = own.sheet
                {
                    break sheet;
                }
            };
            let coins = sheet.have.iter().find(|h| h.r#ref == "coin").unwrap();
            assert_eq!(coins.count, had - 1, "{name}");
            all.stops(had).await;
        }
    }

    #[tokio::test]
    async fn a_yes_to_who_is_about_to_leave_strikes_nothing() {
        use ZoneTradeDoes::{Accept, Agree, Ask, Offer};
        let (mut all, had) = full("left-trade", 6).await;
        let says = |seat: &Seat, does: ZoneTradeDoes, player: PlayerId, table: u32, coins: u32| {
            let item = HeldItem {
                item_ref: "coin".into(),
                count: coins,
                ..HeldItem::default()
            };
            let items = (coins > 0).then(|| ZoneLoose {
                number: 1,
                item: Some(item),
                ..ZoneLoose::default()
            });
            let items = items.into_iter().collect();
            let said = ZoneTrade {
                does: does.into(),
                player,
                items,
                table,
            };
            seat.inbox.lock().unwrap().trade(said);
        };
        async fn table(seat: &mut Seat, is: impl Fn(&ZoneTable) -> bool) -> ZoneTable {
            loop {
                let told = timeout(WITHIN, seat.own.recv()).await.unwrap();
                let told = ZoneServerMessage::decode(told.unwrap());
                if let Some(zone_server_message::Message::Table(t)) = told.unwrap().message
                    && is(&t)
                {
                    return t;
                }
            }
        }
        let [ann, bob] = [5, 4];
        let ids = [all.seats[ann].id, all.seats[bob].id];
        says(&all.seats[ann], Ask, ids[1], 0, 0);
        table(&mut all.seats[bob], |t| {
            t.stands() == ZoneTableStands::Asked
        })
        .await;
        says(&all.seats[bob], Accept, ids[0], 0, 0);
        table(&mut all.seats[ann], |t| t.stands() == ZoneTableStands::Open).await;
        says(&all.seats[ann], Offer, 0, 0, 5);
        says(&all.seats[bob], Offer, 0, 0, 3);
        let both = |t: &ZoneTable| !t.mine.is_empty() && !t.theirs.is_empty();
        let at = table(&mut all.seats[bob], both).await.table;
        says(&all.seats[ann], Agree, 0, at, 0);
        table(&mut all.seats[bob], |t| t.they_agreed).await;
        for n in [0, 1, 2, 3, ann] {
            all.says_much(n);
            all.leaves(n).await;
        }
        says(&all.seats[bob], Agree, 0, at, 0);
        let end = table(&mut all.seats[bob], |t| t.stands() != ZoneTableStands::Open).await;
        assert_eq!(end.stands(), ZoneTableStands::Ended);
        all.says_much(bob);
        all.stops(had).await;
    }

    #[test]
    fn what_is_said_of_a_trade_waits_for_deeds_and_not_without_end() {
        let said = |does: ZoneTradeDoes, table| ZoneTrade {
            does: does.into(),
            table,
            ..Default::default()
        };
        let mut inbox = Inbox::default();
        for table in 0..100 {
            inbox.trade(said(ZoneTradeDoes::Offer, table));
        }
        assert_eq!(inbox.trades, [said(ZoneTradeDoes::Offer, 99)]);
        for table in 0..100 {
            inbox.trade(said(ZoneTradeDoes::Agree, table));
        }
        assert_eq!(inbox.trades.len(), TRADES);
        inbox.deeds.push_back((0, ZoneDeed::default()));
        assert!(inbox.traded(false).is_empty());
        inbox.deeds.clear();
        assert!(inbox.traded(true).is_empty());
        assert_eq!(inbox.traded(false).len(), TRADED);
        inbox.trade(said(ZoneTradeDoes::Leave, 0));
        assert_eq!(inbox.traded(true), [said(ZoneTradeDoes::Leave, 0)]);
    }
}
