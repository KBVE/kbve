//! One upstream VNC socket per desktop, shared by every viewer of it; only the
//! controller's input reaches the desktop. Where that is plain RFB the hub is the
//! socket's client and each viewer's server, so one can join at any time.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message as AxumMsg, WebSocket, WebSocketUpgrade, close_code};
use futures_util::{SinkExt, Stream, StreamExt};
use jedi::machine_access::cap;
use tokio::sync::broadcast;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{
    Error as TungError, Message as TungMsg,
    client::IntoClientRequest,
    http::{HeaderName, HeaderValue},
};
use tracing::{debug, info, warn};

use crate::rfb::{self, Follow, Held, Reader};

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// A viewer's MachineCap bits as they stand now; None while that cannot be told.
pub type Recheck = Box<dyn Fn() -> Option<u32> + Send + Sync>;

const WITHDRAWN: &str = "Access to this screen was withdrawn";

/// A late viewer of a desktop the hub cannot follow replays this much of it.
const MAX_CACHE_BYTES: usize = 4 * 1024 * 1024;
const BROADCAST_CAPACITY: usize = 512;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
pub const CONTROL_GRACE: Duration = Duration::from_secs(5);
/// How long the pacer may ask for no frame before others' requests count.
const STAND_IN: Duration = Duration::from_millis(250);
const MAX_NAME: usize = 4096;
const FAREWELL_LIMIT: Duration = Duration::from_secs(5);
/// A close frame's payload is 125 bytes, two of them the code.
const MAX_REASON: usize = 123;

/// How often a browser is pinged, and how long one may say nothing.
#[derive(Clone, Copy)]
pub struct Beat {
    pub every: Duration,
    pub dead: Duration,
}

impl Default for Beat {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(20),
            dead: Duration::from_secs(60),
        }
    }
}

fn farewell(code: u16, reason: &str) -> AxumMsg {
    let mut end = reason.len().min(MAX_REASON);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    AxumMsg::Close(Some(CloseFrame {
        code,
        reason: reason[..end].into(),
    }))
}

fn why(e: &BoxError) -> String {
    let (told, logged) = refusal(e);
    if let Some(line) = logged {
        warn!("{line}");
    }
    told
}

/// What a browser is told when the desktop would not open, fixed words per
/// status, and what is logged, the upstream's own words scrubbed.
fn refusal(e: &BoxError) -> (String, Option<String>) {
    let r = match e.downcast_ref::<TungError>() {
        Some(TungError::Http(r)) => r,
        // UrlError::UnableToConnect carries the whole URL.
        Some(e) => {
            let line = format!("screen unreachable: {}", scrub(&e.to_string()));
            return ("The screen could not be reached".into(), Some(line));
        }
        None if e.is::<tokio::time::error::Elapsed>() => {
            return ("The screen did not answer in time".into(), None);
        }
        None => {
            let line = format!("screen would not open: {}", scrub(&e.to_string()));
            return ("The screen could not be opened".into(), Some(line));
        }
    };
    let body = r.body().as_deref().unwrap_or_default();
    let said: String = String::from_utf8_lossy(body).chars().take(300).collect();
    let code = r.status().as_u16();
    let line = format!("screen refused {code}: {}", scrub(said.trim()));
    let told = match code {
        401 | 403 => "The screen refused the proxy".into(),
        404 => "There is no such screen".into(),
        409 => "The screen is not running".into(),
        500.. => format!("The screen failed to open ({code})"),
        _ => format!("The screen refused to open ({code})"),
    };
    (told, Some(line))
}

const SECRET_WORDS: [&str; 7] = [
    "token", "password", "passwd", "secret", "key", "auth", "bearer",
];

/// Text fit for the log: no URL query or userinfo, and nothing after a word
/// that names a credential.
pub fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut hide_next = false;
    for word in text.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        let gap = &word[bare.len()..];
        let lower = bare.to_ascii_lowercase();
        let names_secret = SECRET_WORDS.iter().any(|s| lower.contains(s));
        if hide_next && !bare.is_empty() {
            out.push_str("[hidden]");
        } else if names_secret && (bare.contains('=') || bare.contains(':')) {
            let cut = bare.find(['=', ':']).unwrap_or(bare.len());
            out.push_str(&bare[..cut]);
            out.push_str("=[hidden]");
        } else {
            out.push_str(&without_query_or_userinfo(bare));
        }
        out.push_str(gap);
        if !bare.is_empty() {
            hide_next = names_secret && !bare.contains('=') && !bare.contains(':');
        }
    }
    out
}

fn without_query_or_userinfo(word: &str) -> String {
    let mut w = word.to_string();
    if let Some(at) = w.find("://") {
        let host = at + 3;
        let end = w[host..]
            .find(['/', '?', '#'])
            .map_or(w.len(), |i| host + i);
        if let Some(user) = w[host..end].rfind('@') {
            w.replace_range(host..=host + user, "");
        }
    }
    if let Some(q) = w.find('?') {
        w.truncate(q + 1);
        w.push_str("[hidden]");
    }
    w
}

type UpstreamWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type UpstreamStream = futures_util::stream::SplitStream<UpstreamWs>;
type UpstreamSink = futures_util::stream::SplitSink<UpstreamWs, TungMsg>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Upstream {
    pub url: String,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub tls: Option<tokio_tungstenite::Connector>,
    pub speaks: Speaks,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Speaks {
    Rfb,
    /// KasmVNC's own extension of it, passed along unread.
    Kasm,
}

pub use kbve_proto::kbve::vm::v1::{
    VncPending as PendingInfo, VncSession as SessionInfo, VncViewer as ViewerInfo,
};

struct Pending {
    requester: usize,
    viewer_id: String,
    deadline: Instant,
    generation: u64,
}

#[derive(Debug, PartialEq)]
pub enum Asked {
    Granted,
    Pending(u64),
    Refused,
}

/// Who is watching and who is driving. `controller` 0 is nobody.
#[derive(Default)]
pub struct Control {
    viewers: BTreeMap<usize, String>,
    /// Each viewer's MachineCap bits on the desktop, fixed when it joins.
    caps: HashMap<usize, u32>,
    /// Those past the handshake.
    seated: BTreeSet<usize>,
    users: HashMap<usize, String>,
    controller: usize,
    /// Counts changes of controller, so a term that ended is told from a
    /// later one of the same viewer.
    term: u64,
    pending: Option<Pending>,
    generation: u64,
    closed: bool,
}

impl Control {
    /// False once the session has closed; the caller opens a new one.
    pub fn enter(&mut self, id: usize, viewer_id: &str, user: &str, caps: u32) -> bool {
        if self.closed {
            return false;
        }
        // Else a driver who joins watchers would never be handed control.
        if caps & cap::CONTROL != 0 && !self.viewers.keys().any(|v| self.can_drive(*v)) {
            self.hand(id);
        }
        self.viewers.insert(id, viewer_id.to_string());
        self.users.insert(id, user.to_string());
        self.caps.insert(id, caps);
        true
    }

    /// Holds a viewer to no more than `caps`; true when control moved.
    pub fn narrow(&mut self, id: usize, caps: u32) -> bool {
        let Some(had) = self.caps.get_mut(&id) else {
            return false;
        };
        *had &= caps;
        if self.can_drive(id) {
            return false;
        }
        if self.pending.as_ref().is_some_and(|p| p.requester == id) {
            self.pending = None;
        }
        if self.controller != id {
            return false;
        }
        let next = self.viewers.keys().copied().find(|v| self.can_drive(*v));
        self.hand(next.unwrap_or(0));
        true
    }

    /// True when that was the last viewer, which closes the session.
    pub fn leave(&mut self, id: usize) -> bool {
        self.viewers.remove(&id);
        self.seated.remove(&id);
        self.users.remove(&id);
        self.caps.remove(&id);
        if self.controller == id {
            let next = self.viewers.keys().copied().find(|v| self.can_drive(*v));
            self.hand(next.unwrap_or(0));
        }
        if self.viewers.is_empty() {
            self.closed = true;
        }
        self.closed
    }

    /// Browsers choose their ids and everyone can read them, so one names a
    /// viewer only together with the user who brought it.
    fn is(&self, id: usize, viewer_id: &str, user: &str) -> bool {
        self.viewers.get(&id).is_some_and(|v| v == viewer_id)
            && self.users.get(&id).is_some_and(|u| u == user)
    }

    fn id_of(&self, viewer_id: &str, user: &str) -> Option<usize> {
        self.viewers
            .keys()
            .copied()
            .find(|id| self.is(*id, viewer_id, user))
    }

    fn is_controller(&self, viewer_id: &str, user: &str) -> bool {
        self.is(self.controller, viewer_id, user)
    }

    pub fn drives(&self, id: usize) -> bool {
        self.controller == id
    }

    pub fn may(&self, id: usize, bit: u32) -> bool {
        self.caps.get(&id).is_some_and(|c| c & bit != 0)
    }

    fn can_drive(&self, id: usize) -> bool {
        self.may(id, cap::CONTROL)
    }

    fn hand(&mut self, id: usize) {
        if self.controller != id {
            self.controller = id;
            self.term += 1;
        }
    }

    fn seat(&mut self, id: usize) {
        self.seated.insert(id);
    }

    /// Whose frame requests pace the screen: the controller's, or failing that
    /// the longest-standing viewer's.
    fn pacer(&self) -> usize {
        match self.seated.contains(&self.controller) {
            true => self.controller,
            false => self.seated.first().copied().unwrap_or(0),
        }
    }

    pub fn request(&mut self, viewer_id: &str, user: &str, now: Instant) -> Asked {
        let Some(id) = self.id_of(viewer_id, user).filter(|id| self.can_drive(*id)) else {
            return Asked::Refused;
        };
        if self.controller == 0 || self.controller == id {
            self.hand(id);
            self.pending = None;
            return Asked::Granted;
        }
        self.generation += 1;
        self.pending = Some(Pending {
            requester: id,
            viewer_id: viewer_id.to_string(),
            deadline: now + CONTROL_GRACE,
            generation: self.generation,
        });
        Asked::Pending(self.generation)
    }

    /// The controller did not deny in time, so the requester takes over.
    pub fn grace_elapsed(&mut self, generation: u64) -> bool {
        let Some(p) = self.pending.as_ref() else {
            return false;
        };
        if p.generation != generation || !self.viewers.contains_key(&p.requester) {
            return false;
        }
        self.hand(p.requester);
        self.pending = None;
        true
    }

    pub fn deny(&mut self, viewer_id: &str, user: &str) -> bool {
        if !self.is_controller(viewer_id, user) {
            return false;
        }
        self.generation += 1;
        self.pending = None;
        true
    }

    pub fn release(&mut self, viewer_id: &str, user: &str) -> bool {
        if !self.is_controller(viewer_id, user) {
            return false;
        }
        self.hand(0);
        true
    }

    pub fn info(&self, key: &str, now: Instant) -> SessionInfo {
        SessionInfo {
            vm_key: key.to_string(),
            viewers: i64::try_from(self.viewers.len()).unwrap_or(i64::MAX),
            controller_viewer_id: self.viewers.get(&self.controller).cloned(),
            has_primary: self.controller != 0,
            viewers_list: self
                .viewers
                .iter()
                .map(|(id, v)| ViewerInfo {
                    viewer_id: v.clone(),
                    is_controller: *id == self.controller,
                })
                .collect(),
            pending: self.pending.as_ref().map(|p| PendingInfo {
                requester_viewer_id: p.viewer_id.clone(),
                seconds_remaining: i64::try_from(
                    p.deadline.saturating_duration_since(now).as_secs(),
                )
                .unwrap_or(i64::MAX),
            }),
        }
    }
}

/// A piece of the stream and, if it starts a message, the primer for a viewer
/// who starts there.
type Piece = (Option<Bytes>, Bytes);

/// One lock over both, so what a joining viewer is told of the screen matches
/// the piece it starts from.
struct Feed {
    follow: Follow,
    /// All of a Kasm stream so far, or None once it is too long to replay: one
    /// with a hole in it is garbage to the client.
    cache: Option<Vec<u8>>,
    tx: Option<broadcast::Sender<Piece>>,
}

struct Line {
    sink: UpstreamSink,
    /// The controller's term in which what is held was pressed.
    term: u64,
    held: Held,
}

impl Line {
    async fn say(&mut self, msg: Vec<u8>) -> Result<(), TungError> {
        self.sink.send(TungMsg::Binary(msg.into())).await
    }

    async fn pass(&mut self, msg: Vec<u8>, text: bool) -> Result<(), TungError> {
        match String::from_utf8(msg) {
            Ok(t) if text => self.sink.send(TungMsg::Text(t.into())).await,
            Ok(t) => self.say(t.into_bytes()).await,
            Err(e) => self.say(e.into_bytes()).await,
        }
    }

    async fn let_go(&mut self) -> Result<(), TungError> {
        while let Some(up) = self.held.next() {
            self.say(up).await?;
            self.held.sent();
        }
        Ok(())
    }
}

struct Session {
    key: String,
    speaks: Speaks,
    name: Vec<u8>,
    feed: Mutex<Feed>,
    line: tokio::sync::Mutex<Option<Line>>,
    ctl: Mutex<Control>,
    /// Viewers whose request for a frame has not been passed on, and whether
    /// one of theirs was for all of it.
    asked: Mutex<HashMap<usize, bool>>,
    /// When a frame was last asked for.
    paced: Mutex<Instant>,
    /// The last viewer has gone.
    over: tokio::sync::Notify,
}

impl Session {
    fn hand_out(&self, bytes: &Bytes) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let mut feed = lock(&self.feed);
        let pieces = match self.speaks {
            Speaks::Rfb => feed.follow.feed(bytes)?,
            Speaks::Kasm => {
                feed.cache = feed.cache.take().and_then(|mut c| {
                    c.extend_from_slice(bytes);
                    (c.len() <= MAX_CACHE_BYTES).then_some(c)
                });
                vec![(None, bytes.clone())]
            }
        };
        if let Some(tx) = feed.tx.as_ref() {
            for piece in pieces {
                let _ = tx.send(piece);
            }
        }
        Ok(())
    }

    async fn ask_frame(&self, incremental: bool) -> Result<(), TungError> {
        *lock(&self.paced) = Instant::now();
        let size = lock(&self.feed).follow.size;
        match self.line.lock().await.as_mut() {
            Some(line) => line.say(rfb::ask_frame(incremental, size)).await,
            None => Ok(()),
        }
    }

    async fn pace(&self) -> Result<(), TungError> {
        let pacer = lock(&self.ctl).pacer();
        let full = {
            let mut asked = lock(&self.asked);
            let Some(own) = asked.remove(&pacer) else {
                return Ok(());
            };
            let others = asked.values().any(|full| *full);
            asked.values_mut().for_each(|full| *full = false);
            own || others
        };
        self.ask_frame(!full).await
    }

    /// So a pacer that has gone quiet stops nobody else's picture. One request
    /// brings everyone a frame, after which they all ask again.
    async fn stand_in(&self) -> Result<(), TungError> {
        if lock(&self.paced).elapsed() < STAND_IN {
            return Ok(());
        }
        let asked = std::mem::take(&mut *lock(&self.asked));
        if asked.is_empty() {
            return Ok(());
        }
        self.ask_frame(!asked.values().any(|full| *full)).await
    }

    /// One whole message from a viewer. The screen's setup is the hub's alone,
    /// so a viewer's own, which `fits` it, is dropped.
    async fn hear(&self, id: usize, msg: &[u8]) -> Result<(), TungError> {
        match msg[0] {
            rfb::ASK_FRAME => {
                *lock(&self.asked).entry(id).or_default() |= msg[1] == 0;
                self.pace().await
            }
            rfb::KEY | rfb::POINTER | rfb::CUT_TEXT | rfb::QEMU => self.input(id, msg, false).await,
            _ => Ok(()),
        }
    }

    /// `text` keeps a Kasm viewer's text message text.
    async fn input(&self, id: usize, msg: &[u8], text: bool) -> Result<(), TungError> {
        let mut line = self.line.lock().await;
        // The upstream has gone; the output side says goodbye.
        let Some(line) = line.as_mut() else {
            return Ok(());
        };
        // Under the line's lock, so nothing follows what `settle` let go.
        let term = {
            let ctl = lock(&self.ctl);
            if !ctl.drives(id) || !allowed(&ctl, id, self.speaks, msg) {
                return Ok(());
            }
            ctl.term
        };
        if line.term != term {
            line.let_go().await?;
            line.term = term;
        }
        if self.speaks == Speaks::Rfb && !line.held.note(msg) {
            return Ok(());
        }
        line.pass(msg.to_vec(), text).await
    }

    /// Call when control may have passed: lets go of what the last controller
    /// held, and keeps the picture moving.
    async fn settle(&self) {
        let settling = async {
            if let Some(line) = self.line.lock().await.as_mut() {
                let term = lock(&self.ctl).term;
                if line.term != term {
                    line.let_go().await?;
                    line.term = term;
                }
            }
            self.pace().await
        };
        if !matches!(timeout(FAREWELL_LIMIT, settling).await, Ok(Ok(()))) {
            debug!(key = %self.key, "control settled on a dead line");
        }
    }

    async fn hang_up(&self) {
        let closing = async {
            if let Some(mut line) = self.line.lock().await.take() {
                let _ = line.sink.close().await;
            }
        };
        let _ = timeout(FAREWELL_LIMIT, closing).await;
    }
}

/// What a driver's message needs beyond control. Kasm's own stream is passed
/// unread, so a Kasm viewer drives only with the clipboard too (see `held`).
fn allowed(ctl: &Control, id: usize, speaks: Speaks, msg: &[u8]) -> bool {
    if speaks == Speaks::Kasm {
        return true;
    }
    msg[0] != rfb::CUT_TEXT || ctl.may(id, cap::CLIPBOARD)
}

/// A Kasm viewer drives only with the clipboard too (see `allowed`).
fn held(speaks: Speaks, caps: u32) -> u32 {
    match speaks {
        Speaks::Kasm if caps & cap::CLIPBOARD == 0 => caps & !cap::CONTROL,
        _ => caps,
    }
}

/// No viewer message is larger than the biggest paste the desktop takes.
pub fn limited(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.max_message_size(rfb::MAX_FRAME)
        .max_frame_size(rfb::MAX_FRAME)
}

#[derive(Default)]
pub struct Hub {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// One per desktop being opened, so an unreachable one holds up no other.
    opening: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    next: AtomicUsize,
    beat: Beat,
}

impl Hub {
    #[cfg(test)]
    pub fn beating(beat: Beat) -> Self {
        Self {
            beat,
            ..Self::default()
        }
    }

    fn get(&self, key: &str) -> Option<Arc<Session>> {
        lock(&self.sessions).get(key).cloned()
    }

    fn forget(&self, session: &Arc<Session>) {
        let mut map = lock(&self.sessions);
        if map
            .get(&session.key)
            .is_some_and(|s| Arc::ptr_eq(s, session))
        {
            map.remove(&session.key);
        }
    }

    pub fn info(&self, key: &str) -> SessionInfo {
        let now = Instant::now();
        match self.get(key) {
            Some(s) => lock(&s.ctl).info(key, now),
            None => Control::default().info(key, now),
        }
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        let now = Instant::now();
        let sessions: Vec<Arc<Session>> = lock(&self.sessions).values().cloned().collect();
        sessions
            .iter()
            .map(|s| lock(&s.ctl).info(&s.key, now))
            .collect()
    }

    pub fn request_control(&self, key: &str, viewer_id: &str, user: &str) -> bool {
        let Some(session) = self.get(key) else {
            return false;
        };
        let asked = lock(&session.ctl).request(viewer_id, user, Instant::now());
        match asked {
            Asked::Granted => {
                info!(key, viewer_id, user, "control granted");
                tokio::spawn(async move { session.settle().await });
                true
            }
            Asked::Pending(generation) => {
                info!(key, viewer_id, user, "control requested");
                tokio::spawn(async move {
                    tokio::time::sleep(CONTROL_GRACE).await;
                    if lock(&session.ctl).grace_elapsed(generation) {
                        info!(key = %session.key, "control passed on after grace");
                        session.settle().await;
                    }
                });
                true
            }
            Asked::Refused => false,
        }
    }

    pub fn deny_control(&self, key: &str, viewer_id: &str, user: &str) -> bool {
        self.get(key)
            .is_some_and(|s| lock(&s.ctl).deny(viewer_id, user))
    }

    pub fn release_control(&self, key: &str, viewer_id: &str, user: &str) -> bool {
        let Some(session) = self.get(key) else {
            return false;
        };
        let released = lock(&session.ctl).release(viewer_id, user);
        if released {
            tokio::spawn(async move { session.settle().await });
        }
        released
    }

    /// Runs until the browser leaves, or `recheck` finds its access gone; the
    /// last one out closes the upstream.
    #[allow(clippy::too_many_arguments)]
    pub async fn join(
        self: &Arc<Self>,
        key: String,
        upstream: Upstream,
        viewer_id: Option<String>,
        user: &str,
        caps: u32,
        recheck: Recheck,
        mut browser: WebSocket,
    ) -> Result<(), BoxError> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let viewer_id = viewer_id.unwrap_or_else(|| format!("c{id}"));
        let caps = held(upstream.speaks, caps);
        let session = match self.admit(key, upstream, id, &viewer_id, user, caps).await {
            Ok(s) => s,
            Err(e) => {
                let bye = farewell(close_code::ERROR, &why(&e));
                let _ = timeout(FAREWELL_LIMIT, browser.send(bye)).await;
                return Err(e);
            }
        };
        info!(key = %session.key, viewer_id, user, caps, "viewer joined");

        run_client(&session, id, browser, self.beat, recheck).await;
        info!(key = %session.key, viewer_id, user, "viewer left");

        let last = lock(&session.ctl).leave(id);
        lock(&session.asked).remove(&id);
        if last {
            info!(key = %session.key, "last viewer left");
            self.forget(&session);
        }
        session.settle().await;
        if last {
            session.hang_up().await;
            session.over.notify_one();
        }
        Ok(())
    }

    async fn admit(
        self: &Arc<Self>,
        key: String,
        upstream: Upstream,
        id: usize,
        viewer_id: &str,
        user: &str,
        caps: u32,
    ) -> Result<Arc<Session>, BoxError> {
        let gate = lock(&self.opening).entry(key.clone()).or_default().clone();
        let admitted = {
            let _opening = gate.lock().await;
            self.enter_or_open(&key, upstream, id, viewer_id, user, caps)
                .await
        };
        let mut opening = lock(&self.opening);
        // The map's and this one: nobody else is waiting on it.
        if Arc::strong_count(&gate) == 2 {
            opening.remove(&key);
        }
        admitted
    }

    async fn enter_or_open(
        self: &Arc<Self>,
        key: &str,
        upstream: Upstream,
        id: usize,
        viewer_id: &str,
        user: &str,
        caps: u32,
    ) -> Result<Arc<Session>, BoxError> {
        if let Some(s) = self
            .get(key)
            .filter(|s| lock(&s.ctl).enter(id, viewer_id, user, caps))
        {
            return Ok(s);
        }
        let s = self.open(key.to_string(), upstream).await?;
        lock(&s.ctl).enter(id, viewer_id, user, caps);
        lock(&self.sessions).insert(key.to_string(), s.clone());
        Ok(s)
    }

    async fn open(self: &Arc<Self>, key: String, up: Upstream) -> Result<Arc<Session>, BoxError> {
        let speaks = up.speaks;
        let Dialed {
            sink,
            mut stream,
            size,
            name,
        } = timeout(CONNECT_TIMEOUT, dial(up))
            .await
            .map_err(Box::new)??;

        let (tx, _) = broadcast::channel::<Piece>(BROADCAST_CAPACITY);
        let session = Arc::new(Session {
            key,
            speaks,
            name,
            feed: Mutex::new(Feed {
                follow: Follow::new(size),
                cache: Some(Vec::new()),
                tx: Some(tx),
            }),
            line: tokio::sync::Mutex::new(Some(Line {
                sink,
                term: 0,
                held: Held::default(),
            })),
            ctl: Mutex::new(Control::default()),
            asked: Mutex::default(),
            paced: Mutex::new(Instant::now()),
            over: tokio::sync::Notify::new(),
        });
        if speaks == Speaks::Rfb {
            tokio::spawn(keep_pace(session.clone()));
        }

        let hub = self.clone();
        let reader = session.clone();
        tokio::spawn(async move {
            let mut next = Some(Bytes::from(std::mem::take(&mut stream.buf)));
            while let Some(bytes) = next {
                if let Err(e) = reader.hand_out(&bytes) {
                    warn!(key = %reader.key, error = %e, "upstream not understood");
                    break;
                }
                next = tokio::select! {
                    frame = stream.frame() => frame,
                    _ = reader.over.notified() => None,
                };
            }
            debug!(key = %reader.key, "upstream closed");
            lock(&reader.ctl).closed = true;
            hub.forget(&reader);
            lock(&reader.feed).tx = None;
            reader.hang_up().await;
        });

        Ok(session)
    }
}

async fn keep_pace(session: Arc<Session>) {
    let mut tick = tokio::time::interval(STAND_IN);
    loop {
        tick.tick().await;
        if lock(&session.ctl).closed {
            return;
        }
        let _ = timeout(FAREWELL_LIMIT, session.stand_in()).await;
    }
}

type Frames = Pin<Box<dyn Stream<Item = Option<Bytes>> + Send>>;

struct Dialed {
    sink: UpstreamSink,
    stream: Reader<Frames>,
    size: (u16, u16),
    name: Vec<u8>,
}

fn upstream_frames(stream: UpstreamStream) -> Frames {
    Box::pin(stream.map(|msg| match msg {
        Ok(TungMsg::Binary(b)) => Some(b),
        Ok(TungMsg::Text(t)) => Some(Bytes::copy_from_slice(t.as_bytes())),
        Ok(TungMsg::Close(_)) => None,
        Ok(_) => Some(Bytes::new()),
        Err(e) => {
            warn!(error = %e, "upstream read failed");
            None
        }
    }))
}

const HUNG_UP: &str = "The screen hung up";
const CLOSED: &str = "The screen was closed";

async fn dial(up: Upstream) -> Result<Dialed, BoxError> {
    let mut request = up.url.as_str().into_client_request()?;
    for (k, v) in up.headers {
        request.headers_mut().insert(k, v);
    }
    let (ws, _) =
        tokio_tungstenite::connect_async_tls_with_config(request, None, false, up.tls).await?;
    let (mut sink, stream) = ws.split();
    let mut stream = Reader::new(upstream_frames(stream));
    if up.speaks == Speaks::Kasm {
        return Ok(Dialed {
            sink,
            stream,
            size: (0, 0),
            name: Vec::new(),
        });
    }
    let says = |b: &[u8]| TungMsg::Binary(Bytes::copy_from_slice(b));

    if stream.take(12).await.ok_or(HUNG_UP)? != rfb::VERSION {
        return Err("The screen speaks another protocol".into());
    }
    sink.send(says(rfb::VERSION)).await?;
    let kinds = stream.take(1).await.ok_or(HUNG_UP)?[0];
    let kinds = stream.take(kinds.into()).await.ok_or(HUNG_UP)?;
    if kinds.is_empty() {
        return Err("The screen refused".into());
    }
    if !kinds.contains(&rfb::NO_PASSWORD) {
        return Err("The screen asks for a password".into());
    }
    sink.send(says(&[rfb::NO_PASSWORD])).await?;
    if stream.take(4).await.ok_or(HUNG_UP)? != [0; 4] {
        return Err("The screen refused".into());
    }
    let shared = 1;
    sink.send(says(&[shared])).await?;
    let init = stream.take(24).await.ok_or(HUNG_UP)?;
    let len = rfb::u32_at(&init, 20) as usize;
    if len > MAX_NAME {
        return Err("The screen speaks another protocol".into());
    }
    let name = stream.take(len).await.ok_or(HUNG_UP)?;
    sink.send(says(&rfb::set_up())).await?;
    Ok(Dialed {
        sink,
        stream,
        size: (rfb::u16_at(&init, 0), rfb::u16_at(&init, 2)),
        name,
    })
}

type BrowserSink = futures_util::stream::SplitSink<WebSocket, AxumMsg>;
type Said = Pin<Box<dyn Stream<Item = Option<AxumMsg>> + Send>>;

/// A browser as RFB reads it, or as Kasm's is passed on: message by message,
/// text kept text.
enum Heard {
    Rfb(Reader<Frames>),
    Kasm(Said),
}

fn bytes_of(said: Said) -> Frames {
    Box::pin(said.map(|msg| {
        msg.map(|msg| match msg {
            AxumMsg::Binary(b) => b,
            AxumMsg::Text(t) => Bytes::copy_from_slice(t.as_str().as_bytes()),
            _ => Bytes::new(),
        })
    }))
}

/// The server's side of the RFB handshake. Ends with the viewer subscribed and
/// a full frame on its way.
async fn greet(
    session: &Session,
    id: usize,
    rx: &mut Reader<Frames>,
    tx: &mut BrowserSink,
) -> Option<broadcast::Receiver<Piece>> {
    let says = |b: &[u8]| AxumMsg::Binary(Bytes::copy_from_slice(b));
    tx.send(says(rfb::VERSION)).await.ok()?;
    if rx.take(12).await? != rfb::VERSION {
        return None;
    }
    tx.send(says(&[1, rfb::NO_PASSWORD])).await.ok()?;
    if rx.take(1).await? != [rfb::NO_PASSWORD] {
        return None;
    }
    tx.send(says(&[0; 4])).await.ok()?;
    rx.take(1).await?;
    let init = lock(&session.feed).follow.server_init(&session.name);
    tx.send(says(&init)).await.ok()?;
    loop {
        let msg = loop {
            match rfb::client_len(&rx.buf) {
                Ok(Some(n)) if n <= rx.buf.len() => break rx.take(n).await?,
                Ok(_) => {
                    let more = rx.frame().await?;
                    rx.buf.extend_from_slice(&more);
                }
                Err(e) => return refuse(tx, e).await,
            }
        };
        if let Err(e) = rfb::fits(&msg) {
            return refuse(tx, e).await;
        }
        match msg[0] {
            rfb::SET_ENCODINGS => break,
            rfb::SET_PIXEL_FORMAT => {}
            _ => return refuse(tx, rfb::UNANNOUNCED).await,
        }
    }
    // Its first message brings the size, should it have changed since `init`.
    let Some(live) = lock(&session.feed)
        .tx
        .as_ref()
        .map(broadcast::Sender::subscribe)
    else {
        let bye = farewell(close_code::AWAY, CLOSED);
        let _ = tx.send(bye).await;
        return None;
    };
    session.ask_frame(false).await.ok()?;
    lock(&session.ctl).seat(id);
    Some(live)
}

async fn refuse<T>(tx: &mut BrowserSink, why: &str) -> Option<T> {
    warn!(why, "viewer refused");
    let bye = farewell(close_code::UNSUPPORTED, why);
    let _ = timeout(FAREWELL_LIMIT, tx.send(bye)).await;
    None
}

async fn replay(session: &Session, tx: &mut BrowserSink) -> Option<broadcast::Receiver<Piece>> {
    let (past, live) = {
        let feed = lock(&session.feed);
        (feed.cache.clone(), feed.tx.as_ref()?.subscribe())
    };
    let Some(past) = past else {
        let bye = farewell(
            close_code::AGAIN,
            "This screen is already open and can't be joined partway; it opens again once everyone on it has left",
        );
        let _ = tx.send(bye).await;
        return None;
    };
    if !past.is_empty() {
        tx.send(AxumMsg::Binary(past.into())).await.ok()?;
    }
    Some(live)
}

async fn run_client(
    session: &Arc<Session>,
    id: usize,
    browser: WebSocket,
    beat: Beat,
    recheck: Recheck,
) {
    let (mut browser_tx, browser_rx) = browser.split();
    let heard = Arc::new(Mutex::new(Instant::now()));
    let last_heard = heard.clone();
    let said: Said = Box::pin(browser_rx.map(move |msg| {
        *lock(&heard) = Instant::now();
        match msg {
            Ok(AxumMsg::Close(_)) | Err(_) => None,
            Ok(msg) => Some(msg),
        }
    }));
    let speaks = session.speaks;
    let (greeting, heard) = match speaks {
        Speaks::Rfb => {
            let mut rx = Reader::new(bytes_of(said));
            let live = timeout(beat.dead, greet(session, id, &mut rx, &mut browser_tx)).await;
            (live, Heard::Rfb(rx))
        }
        Speaks::Kasm => {
            let live = timeout(beat.dead, replay(session, &mut browser_tx)).await;
            (live, Heard::Kasm(said))
        }
    };
    let Ok(Some(mut live)) = greeting else {
        return;
    };

    let (ending, mut ended) = tokio::sync::mpsc::channel::<(u16, &'static str)>(1);
    // A goodbye waits for the browser's own close, reading and dropping what
    // comes before it: dropped at once, the socket can reach it as a reset first.
    let parting = Arc::new(AtomicBool::new(false));
    let input_parting = parting.clone();
    let input_session = session.clone();
    let mut input = tokio::spawn(async move {
        let parting = input_parting;
        let end = |code, why| {
            parting.store(true, Ordering::Relaxed);
            let _ = ending.try_send((code, why));
        };
        let mut browser_rx = match heard {
            Heard::Rfb(rx) => rx,
            Heard::Kasm(mut said) => {
                while let Some(msg) = said.next().await.flatten() {
                    let (msg, text) = match msg {
                        AxumMsg::Binary(b) => (b.to_vec(), false),
                        AxumMsg::Text(t) => (t.as_str().as_bytes().to_vec(), true),
                        _ => continue,
                    };
                    if msg.is_empty() || parting.load(Ordering::Relaxed) {
                        continue;
                    }
                    if input_session.input(id, &msg, text).await.is_err() {
                        end(close_code::AWAY, CLOSED);
                    }
                }
                return;
            }
        };
        loop {
            let mut at = 0;
            while !parting.load(Ordering::Relaxed) {
                let rest = &browser_rx.buf[at..];
                let msg = match rfb::client_len(rest).and_then(|len| match len {
                    Some(len) if len <= rest.len() => rfb::fits(&rest[..len]).map(|()| Some(len)),
                    _ => Ok(None),
                }) {
                    Ok(Some(len)) => &rest[..len],
                    Ok(None) => break,
                    Err(e) => {
                        end(close_code::UNSUPPORTED, e);
                        break;
                    }
                };
                if input_session.hear(id, msg).await.is_err() {
                    end(close_code::AWAY, CLOSED);
                    break;
                }
                at += msg.len();
                // Most of a watcher's messages wait on nothing.
                tokio::task::consume_budget().await;
            }
            if parting.load(Ordering::Relaxed) {
                browser_rx.buf.clear();
            } else {
                browser_rx.buf.drain(..at);
            }
            let Some(more) = browser_rx.frame().await else {
                return;
            };
            browser_rx.buf.extend_from_slice(&more);
        }
    });

    let output_session = session.clone();
    let mut output = tokio::spawn(async move {
        let session = output_session;
        let mut tick = tokio::time::interval(beat.every);
        let mut joined = speaks == Speaks::Kasm;
        let bye = loop {
            let msg = tokio::select! {
                got = live.recv() => match got {
                    Ok((_, bytes)) if joined => AxumMsg::Binary(bytes),
                    Ok((Some(primer), bytes)) => {
                        joined = true;
                        AxumMsg::Binary([&primer[..], &bytes[..]].concat().into())
                    }
                    Ok(_) => continue,
                    // A VNC client cannot skip bytes of its stream.
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!(id, skipped, "viewer lagged");
                        break farewell(close_code::AGAIN, "This connection fell behind the screen");
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        break farewell(close_code::AWAY, CLOSED);
                    }
                },
                Some((code, why)) = ended.recv() => {
                    if code == close_code::UNSUPPORTED {
                        warn!(id, why, "viewer refused");
                    }
                    break farewell(code, why);
                }
                _ = tick.tick() => {
                    if lock(&last_heard).elapsed() > beat.dead {
                        warn!(id, "viewer stopped answering");
                        return false;
                    }
                    if let Some(caps) = recheck() {
                        if caps & cap::VIEW == 0 {
                            warn!(key = %session.key, id, "viewer's access withdrawn");
                            break farewell(close_code::POLICY, WITHDRAWN);
                        }
                        if lock(&session.ctl).narrow(id, held(speaks, caps)) {
                            let session = session.clone();
                            tokio::spawn(async move { session.settle().await });
                        }
                    }
                    AxumMsg::Ping(Bytes::new())
                }
            };
            if !matches!(timeout(beat.dead, browser_tx.send(msg)).await, Ok(Ok(()))) {
                return false;
            }
        };
        parting.store(true, Ordering::Relaxed);
        matches!(
            timeout(FAREWELL_LIMIT, browser_tx.send(bye)).await,
            Ok(Ok(()))
        )
    });

    tokio::select! {
        _ = &mut input => {}
        said = &mut output => if matches!(said, Ok(true)) {
            let _ = timeout(FAREWELL_LIMIT, &mut input).await;
        },
    }
    input.abort();
    output.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_told_in_fixed_words_never_the_upstream_s() {
        let refused = |code: u16| -> BoxError {
            let body = br#"{"message":"bad token kbve_secret_123"}"#.to_vec();
            let mut r = tokio_tungstenite::tungstenite::http::Response::new(Some(body));
            *r.status_mut() = code.try_into().unwrap();
            Box::new(TungError::Http(Box::new(r)))
        };
        for (code, want) in [
            (401, "The screen refused the proxy"),
            (403, "The screen refused the proxy"),
            (404, "There is no such screen"),
            (409, "The screen is not running"),
            (502, "The screen failed to open (502)"),
            (418, "The screen refused to open (418)"),
        ] {
            assert_eq!(why(&refused(code)), want);
        }
        let other: BoxError = "wss://host/?token=kbve_secret_123 failed".into();
        assert_eq!(why(&other), "The screen could not be opened");
    }

    #[test]
    fn no_credential_the_upstream_names_reaches_the_log() {
        let http = |body: &str| -> BoxError {
            let mut r =
                tokio_tungstenite::tungstenite::http::Response::new(Some(body.as_bytes().to_vec()));
            *r.status_mut() = 401u16.try_into().unwrap();
            Box::new(TungError::Http(Box::new(r)))
        };
        let url: BoxError = Box::new(TungError::Url(
            tokio_tungstenite::tungstenite::error::UrlError::UnableToConnect(
                "wss://kasm:hunter2@kasm.example/ws?token=kbve_secret_123".into(),
            ),
        ));
        for e in [
            url,
            "wss://host/vnc?access_token=kbve_secret_123 failed".into(),
            http(r#"{"message":"bad token kbve_secret_123"}"#),
            http("Authorization: Bearer kbve_secret_123"),
            http("rejected https://u:kbve_secret_123@host/x?sig=kbve_secret_123"),
            http("password=kbve_secret_123 token:kbve_secret_123"),
        ] {
            let (_, line) = refusal(&e);
            let line = line.unwrap();
            assert!(!line.contains("kbve_secret_123"), "{line}");
            assert!(!line.contains("hunter2"), "{line}");
        }
        let (_, line) = refusal(&http("VMI is not running"));
        assert_eq!(line.unwrap(), "screen refused 401: VMI is not running");
        assert_eq!(
            scrub("Unable to connect to wss://u:p@h:1/a/b?x=1#f now"),
            "Unable to connect to wss://h:1/a/b?[hidden] now"
        );
        for said in [
            "error sending request for url (http://h/x?access_token=jwt123)",
            "error sending request for url (http://h/x?a=1&access_token=jwt123)",
            "GET /dashboard/vm/vnc/x?ticket=jwt123 failed",
        ] {
            assert!(!scrub(said).contains("jwt123"), "{said}");
        }
    }

    fn session(viewers: &[(usize, &str)]) -> Control {
        let mut c = Control::default();
        for (id, v) in viewers {
            assert!(c.enter(*id, v, "u", cap::ALL));
        }
        c
    }

    #[test]
    fn only_a_viewer_with_control_is_ever_handed_it() {
        let mut c = Control::default();
        assert!(c.enter(1, "w", "u", cap::VIEW));
        assert!(!c.drives(1), "a watcher is never handed control");
        assert!(c.enter(2, "d", "u", cap::VIEW | cap::CONTROL));
        assert!(c.drives(2), "a driver joining watchers is handed it");
        assert_eq!(c.request("w", "u", Instant::now()), Asked::Refused);
        assert!(c.enter(3, "e", "u", cap::VIEW | cap::CONTROL));
        assert!(!c.leave(2));
        assert!(c.drives(3), "control passes over the watcher");
        assert!(!c.leave(3));
        assert!(!c.drives(1));
    }

    #[test]
    fn the_first_viewer_drives_and_the_next_takes_over_when_it_leaves() {
        let mut c = session(&[(1, "a"), (2, "b"), (3, "c")]);
        assert!(c.drives(1));
        assert!(!c.drives(2));
        assert!(!c.leave(1));
        assert!(c.drives(2));
        assert!(!c.leave(3));
        assert!(c.leave(2));
        assert!(
            !c.enter(4, "d", "u", cap::ALL),
            "a closed session takes no one"
        );
    }

    #[test]
    fn a_request_waits_out_the_grace_unless_denied() {
        let now = Instant::now();
        let mut c = session(&[(1, "a"), (2, "b")]);
        let Asked::Pending(generation) = c.request("b", "u", now) else {
            panic!("b should wait");
        };
        let info = c.info("angelscript/x", now);
        assert_eq!(
            info.pending,
            Some(PendingInfo {
                requester_viewer_id: "b".into(),
                seconds_remaining: CONTROL_GRACE.as_secs() as i64,
            })
        );
        assert!(!c.deny("b", "u"), "only the controller denies");
        assert!(c.deny("a", "u"));
        assert!(!c.grace_elapsed(generation));
        assert!(c.drives(1));

        let Asked::Pending(generation) = c.request("b", "u", now) else {
            panic!("b should wait");
        };
        assert!(c.grace_elapsed(generation));
        assert!(c.drives(2));
        assert_eq!(c.info("k", now).pending, None);
    }

    #[test]
    fn only_a_viewer_past_the_handshake_paces() {
        let mut c = session(&[(1, "a"), (2, "b"), (3, "c")]);
        assert_eq!(c.pacer(), 0);
        c.seat(3);
        assert_eq!(c.pacer(), 3);
        c.seat(2);
        assert_eq!(c.pacer(), 2);
        c.seat(1);
        assert_eq!(c.pacer(), 1, "the controller");
        c.release("a", "u");
        c.leave(1);
        assert_eq!(c.pacer(), 2);
        c.request("c", "u", Instant::now());
        assert_eq!(c.pacer(), 3);
    }

    #[test]
    fn taking_back_control_starts_a_new_term() {
        let now = Instant::now();
        let mut c = session(&[(1, "a"), (2, "b")]);
        let first = c.term;
        assert_eq!(c.request("a", "u", now), Asked::Granted);
        assert_eq!(c.term, first, "already driving");
        assert!(c.release("a", "u"));
        assert_eq!(c.request("a", "u", now), Asked::Granted);
        assert!(c.drives(1));
        assert_ne!(c.term, first, "the same viewer, a later term");
    }

    #[test]
    fn a_stale_grace_or_a_departed_requester_changes_nothing() {
        let now = Instant::now();
        let mut c = session(&[(1, "a"), (2, "b"), (3, "c")]);
        let Asked::Pending(first) = c.request("b", "u", now) else {
            panic!();
        };
        let Asked::Pending(second) = c.request("c", "u", now) else {
            panic!();
        };
        assert!(!c.grace_elapsed(first));
        c.leave(3);
        assert!(!c.grace_elapsed(second));
        assert!(c.drives(1));
    }

    #[test]
    fn release_frees_control_for_the_next_asker() {
        let now = Instant::now();
        let mut c = session(&[(1, "a"), (2, "b")]);
        assert!(!c.release("b", "u"));
        assert!(c.release("a", "u"));
        let info = c.info("k", now);
        assert!(!info.has_primary);
        assert_eq!(info.controller_viewer_id, None);
        assert_eq!(c.request("b", "u", now), Asked::Granted);
        assert_eq!(c.request("nobody", "u", now), Asked::Refused);
        let info = c.info("k", now);
        assert_eq!(info.controller_viewer_id.as_deref(), Some("b"));
        assert_eq!(
            info.viewers_list,
            vec![
                ViewerInfo {
                    viewer_id: "a".into(),
                    is_controller: false
                },
                ViewerInfo {
                    viewer_id: "b".into(),
                    is_controller: true
                },
            ]
        );
    }

    #[test]
    fn a_viewer_id_speaks_only_for_the_user_who_brought_it() {
        let now = Instant::now();
        let mut c = session(&[]);
        assert!(
            c.enter(1, "a", "thief", cap::ALL),
            "the id is claimed first"
        );
        assert!(c.enter(2, "a", "u", cap::ALL));
        assert!(!c.release("a", "u"), "the thief drives, not u");
        assert!(!c.release("a", "someone"));
        assert!(c.release("a", "thief"));
        assert_eq!(c.request("a", "u", now), Asked::Granted);
        assert!(c.drives(2));
        assert!(!c.deny("a", "thief"));
        assert!(c.deny("a", "u"));
    }

    #[test]
    fn a_close_reason_fits_its_frame() {
        let long = "é".repeat(100);
        let AxumMsg::Close(Some(frame)) = farewell(close_code::ERROR, &long) else {
            panic!("not a close");
        };
        assert_eq!(frame.reason.len(), 122);
    }

    #[test]
    fn an_unknown_desktop_reads_as_empty() {
        let hub = Hub::default();
        let info = hub.info("angelscript/none");
        assert_eq!(info.viewers, 0);
        assert!(!info.has_primary);
        assert!(info.viewers_list.is_empty());
        assert!(hub.list().is_empty());
        assert!(!hub.request_control("angelscript/none", "a", "u"));
    }
}
