use crate::alert_watch::{self, Nudge, SignedIn};
use erust::supabase::{Session, SupabaseConfig, SupabaseError, SupabaseUser};
use erust::tauri as ebridge;
use erust::SupabaseClient;
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The Supabase client, which holds the session, and that session's identity.
/// Only [`Auth::install`], [`Auth::refreshed`] and [`Auth::ended`] may write the session, so both change under one lock.
#[derive(Clone)]
pub struct Auth(SupabaseClient, std::sync::Arc<std::sync::Mutex<Owner>>);

/// The answer to a caller that needs the access token.
#[derive(Debug, PartialEq)]
pub enum Access {
    /// A token that has not run out, with the tag of its session.
    Held {
        session: u64,
        token: String,
    },
    /// Signed in, but the token has run out and no refresh has been answered yet.
    Waiting,
    SignedOut,
}

impl Auth {
    /// The one way to the token for a request: never one that has run out.
    pub fn access(&self) -> Access {
        match self.signed_in() {
            None => Access::SignedOut,
            Some(held) if held.left(chrono::Utc::now().timestamp_millis()) <= 0 => Access::Waiting,
            Some(held) => Access::Held {
                session: held.session,
                token: held.token,
            },
        }
    }

    pub fn config(&self) -> &SupabaseConfig {
        &self.0.config
    }

    pub fn authorize_url(&self, provider: &str, redirect_to: &str) -> String {
        self.0.authorize_url(provider, redirect_to)
    }

    pub fn session(&self) -> Option<Session> {
        self.0.get_session()
    }

    #[cfg(test)]
    fn token(&self) -> Option<String> {
        self.0.access_token()
    }

    /// A sign-in or restore, or with None a sign-out. Returns the new session's tag.
    pub fn install(&self, session: Option<Session>) -> u64 {
        let mut owner = self.1.lock().unwrap();
        match session {
            Some(session) => self.0.set_session(session),
            None => self.0.clear_session(),
        }
        owner.renew()
    }

    /// The session held now, with the tag its refresh or lookup must carry.
    fn held(&self) -> Option<(u64, Session)> {
        let owner = self.1.lock().unwrap();
        Some((owner.session, self.0.get_session()?))
    }

    /// Keeps `fresh` only if the session it was refreshed from is still the one held.
    fn refreshed(&self, session: u64, fresh: Session) -> bool {
        let mut owner = self.1.lock().unwrap();
        if owner.session != session {
            return false;
        }
        self.0.set_session(fresh);
        owner.refreshes += 1;
        alert_watch::nudge(Nudge::Session);
        true
    }

    /// Drops the session whose `refresh_token` was refused, only if it is still the one held.
    fn ended(&self, session: u64, refresh_token: &str) -> bool {
        let mut owner = self.1.lock().unwrap();
        let held = self.0.get_session();
        if owner.session != session || held.is_none_or(|s| s.refresh_token != refresh_token) {
            return false;
        }
        self.0.clear_session();
        owner.renew();
        true
    }

    /// As `ended`, for a refused access token: one refreshed since proves the session lives.
    fn token_ended(&self, session: u64, token: &str) -> bool {
        let mut owner = self.1.lock().unwrap();
        let held = self.0.get_session();
        if owner.session != session || held.is_none_or(|s| s.access_token != token) {
            return false;
        }
        self.0.clear_session();
        owner.renew();
        true
    }

    pub fn is_for(&self, account: &str) -> bool {
        self.held().is_some_and(|(_, s)| s.user.id == account)
    }

    /// Asks Supabase for a fresh session. An error means it gave no usable answer, so the session stays.
    pub fn refresh(&self) -> Result<Refreshed, String> {
        let Some((session, held)) = self.held() else {
            return Ok(Refreshed::Superseded);
        };
        let kept = match ebridge::refresh_blocking(&self.0.config, &held.refresh_token) {
            Ok(fresh) => self
                .refreshed(session, fresh.clone())
                .then(|| Refreshed::Fresh {
                    session: Box::new(fresh.into()),
                }),
            Err(e) if ends_session(&e) => self
                .ended(session, &held.refresh_token)
                .then_some(Refreshed::Ended),
            Err(e) => return Err(e.to_string()),
        };
        Ok(kept.unwrap_or(Refreshed::Superseded))
    }

    /// The session held now, for the alert watch; None when signed out.
    pub fn signed_in(&self) -> Option<SignedIn> {
        let owner = self.1.lock().unwrap();
        let held = self.0.get_session()?;
        Some(SignedIn {
            session: owner.session,
            refreshes: owner.refreshes,
            began: owner.began,
            expires_at: held.expires_at,
            token: held.access_token,
        })
    }
}

/// The owner's Discord id, tagged with the native session it was learned for.
#[derive(Default)]
pub struct Owner {
    session: u64,
    /// When `session` began, in Unix milliseconds.
    began: i64,
    refreshes: u64,
    id: Option<String>,
}

impl Owner {
    /// A new native session: forgets the id and returns the tag its lookup must carry.
    fn renew(&mut self) -> u64 {
        self.session += 1;
        self.began = chrono::Utc::now().timestamp_millis();
        self.id = None;
        alert_watch::nudge(Nudge::Session);
        self.session
    }

    /// Keeps `id` only if no other session was installed since `session` began.
    fn learned(&mut self, session: u64, id: String) -> bool {
        let current = self.session == session;
        if current {
            self.id = Some(id);
        }
        current
    }
}

/// specta-friendly mirror of `erust::supabase::SupabaseUser`.
/// erust lives outside this crate and does not derive `specta::Type`, so we
/// mirror its shape at the IPC boundary. Field-for-field so serde output is identical.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct SupabaseUserDto {
    pub id: String,
    pub email: Option<String>,
    #[serde(default)]
    pub role: String,
    pub aud: Option<String>,
    #[serde(default)]
    pub user_metadata: serde_json::Value,
    #[serde(default)]
    pub app_metadata: serde_json::Value,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

/// specta-friendly mirror of `erust::supabase::Session`.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct SessionDto {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_in: u64,
    pub expires_at: Option<u64>,
    pub user: SupabaseUserDto,
}

impl From<SupabaseUser> for SupabaseUserDto {
    fn from(u: SupabaseUser) -> Self {
        Self {
            id: u.id,
            email: u.email,
            role: u.role,
            aud: u.aud,
            user_metadata: u.user_metadata,
            app_metadata: u.app_metadata,
            created_at: u.created_at,
            updated_at: u.updated_at,
        }
    }
}

impl From<Session> for SessionDto {
    fn from(s: Session) -> Self {
        Self {
            access_token: s.access_token,
            refresh_token: s.refresh_token,
            token_type: s.token_type,
            expires_in: s.expires_in,
            expires_at: s.expires_at,
            user: s.user.into(),
        }
    }
}

impl From<SupabaseUserDto> for SupabaseUser {
    fn from(u: SupabaseUserDto) -> Self {
        Self {
            id: u.id,
            email: u.email,
            role: u.role,
            aud: u.aud,
            user_metadata: u.user_metadata,
            app_metadata: u.app_metadata,
            created_at: u.created_at,
            updated_at: u.updated_at,
        }
    }
}

impl From<SessionDto> for Session {
    fn from(s: SessionDto) -> Self {
        Self {
            access_token: s.access_token,
            refresh_token: s.refresh_token,
            token_type: s.token_type,
            expires_in: s.expires_in,
            expires_at: s.expires_at,
            user: s.user.into(),
        }
    }
}

/// What came of asking for a fresh session.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Refreshed {
    Fresh {
        session: Box<SessionDto>,
    },
    /// Supabase said the session is no longer valid, and it is no longer held.
    Ended,
    /// Signed out or in again meanwhile: the answer belongs to nobody now.
    Superseded,
}

/// GoTrue's codes for a session that can never work again (its `internal/tokens/service.go`).
const ENDED: [&str; 5] = [
    "refresh_token_not_found",
    "refresh_token_already_used",
    "session_not_found",
    "session_expired",
    "user_banned",
];

/// Only a refusal naming one of those: a proxy or a rate limit answers 4xx too.
fn ends_session(error: &SupabaseError) -> bool {
    matches!(error, SupabaseError::HttpError { status, message } if names_ended(*status, message))
}

fn names_ended(status: u16, body: &str) -> bool {
    let body: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    // `code` holds the status, or the code itself in newer API versions.
    (400..500).contains(&status)
        && ["error_code", "code"]
            .iter()
            .filter_map(|key| body[key].as_str())
            .any(|code| ENDED.contains(&code))
}

const SUPABASE_URL: &str = "https://supabase.kbve.com";
const SUPABASE_ANON_KEY: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg";

/// The Discord user id linked to a Supabase user: its `discord` identity, else the
/// metadata of a user who signed in through Discord.
pub fn discord_id_of(user: &serde_json::Value) -> Option<String> {
    let text = |v: &serde_json::Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    let linked = user["identities"].as_array().and_then(|ids| {
        ids.iter()
            .find(|i| i["provider"] == "discord")
            .and_then(|i| {
                text(&i["identity_data"]["provider_id"])
                    .or_else(|| text(&i["identity_data"]["sub"]))
                    .or_else(|| text(&i["id"]))
            })
    });
    linked.or_else(|| {
        (user["app_metadata"]["provider"] == "discord")
            .then(|| text(&user["user_metadata"]["provider_id"]))
            .flatten()
    })
}

#[derive(Debug, PartialEq)]
pub enum NoOwner {
    /// The session is over, and was dropped if it was still the one held.
    Ended,
    Unread(String),
}

impl From<String> for NoOwner {
    fn from(e: String) -> Self {
        Self::Unread(e)
    }
}

pub async fn owner_discord_id(auth: &Auth) -> Result<Option<String>, NoOwner> {
    if let Some(id) = auth.1.lock().unwrap().id.clone() {
        return Ok(Some(id));
    }
    let (session, token) = match auth.access() {
        Access::Held { session, token } => (session, token),
        Access::Waiting => return Ok(None),
        Access::SignedOut => {
            return Err(NoOwner::Unread(
                "Sign in first: Discord voice answers only the signed-in owner".into(),
            ))
        }
    };
    let changed = || NoOwner::Unread("The session changed while reading the signed-in user".into());
    let id = match fetch_discord_id(&auth.0.config.url, &token).await {
        Err(NoOwner::Ended) if !auth.token_ended(session, &token) => return Err(changed()),
        read => read?,
    };
    if !auth.1.lock().unwrap().learned(session, id.clone()) {
        return Err(changed());
    }
    Ok(Some(id))
}

async fn fetch_discord_id(supabase: &str, token: &str) -> Result<String, NoOwner> {
    let unread = |e: reqwest::Error| format!("Could not read the signed-in user: {e}");
    let reply = reqwest::Client::new()
        .get(format!("{supabase}/auth/v1/user"))
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(token)
        .send()
        .await
        .map_err(unread)?;
    let status = reply.status();
    if status.is_client_error() {
        let body = reply.text().await.unwrap_or_default();
        return Err(if names_ended(status.as_u16(), &body) {
            NoOwner::Ended
        } else {
            NoOwner::Unread(format!("Could not read the signed-in user: {status}"))
        });
    }
    let user: serde_json::Value = reply
        .error_for_status()
        .map_err(unread)?
        .json()
        .await
        .map_err(unread)?;
    discord_id_of(&user).ok_or_else(|| {
        NoOwner::Unread("Link Discord to your account: voice answers only your Discord user".into())
    })
}

pub fn init() -> Auth {
    Auth(
        SupabaseClient::new(SUPABASE_URL, SUPABASE_ANON_KEY),
        Default::default(),
    )
}

const LOOPBACK_WAIT: Duration = Duration::from_secs(300);
/// Bumped by each new loopback and by cancel; a listener from an older one stops.
static LOOPBACK_GEN: AtomicU64 = AtomicU64::new(0);

/// The provider puts the tokens in the fragment, which never reaches a server,
/// so this page hands them back as a query.
const CALLBACK_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>KBVE Desktop</title>
<body style="font:16px system-ui;padding:3rem;background:#111;color:#eee">
<p id="m">Finishing sign-in…</p>
<script>
const p = location.hash.slice(1) || location.search.slice(1);
history.replaceState(null, "", "/auth/callback");
fetch("/auth/done?" + p).then(
  (r) => { document.getElementById("m").textContent = r.ok
    ? "Signed in. Close this tab and return to KBVE Desktop."
    : "Sign-in was refused. Return to KBVE Desktop to try again."; },
  () => { document.getElementById("m").textContent = "KBVE Desktop stopped waiting. Start sign-in again from the app."; });
</script>"#;

/// Waits on 127.0.0.1 for the provider's redirect and returns the URL to send it to; `answered` gets the callback.
pub fn listen(answered: impl FnOnce(String) + Send + 'static) -> Result<String, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let generation = LOOPBACK_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        if let Some(url) = await_callback(&listener, port, &LOOPBACK_GEN, generation) {
            answered(url);
        }
    });
    Ok(format!("http://127.0.0.1:{port}/auth/callback"))
}

pub fn stop_loopback() {
    LOOPBACK_GEN.fetch_add(1, Ordering::SeqCst);
}

fn await_callback(
    listener: &TcpListener,
    port: u16,
    live: &AtomicU64,
    generation: u64,
) -> Option<String> {
    let deadline = Instant::now() + LOOPBACK_WAIT;
    while Instant::now() < deadline && live.load(Ordering::SeqCst) == generation {
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(_) => return None,
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let Some(target) = request_target(&mut stream) else {
            continue;
        };
        if let Some(query) = target.strip_prefix("/auth/done?") {
            if refused(query) {
                respond(&mut stream, "400 Bad Request", "text/plain", "");
            } else {
                respond(&mut stream, "204 No Content", "text/plain", "");
            }
            return Some(format!("http://127.0.0.1:{port}/auth/done?{query}"));
        }
        if target == "/auth/callback" || target.starts_with("/auth/callback?") {
            respond(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                CALLBACK_PAGE,
            );
        } else {
            respond(&mut stream, "404 Not Found", "text/plain", "");
        }
    }
    None
}

fn refused(query: &str) -> bool {
    let pairs = || {
        query
            .split('&')
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
    };
    let has = |key: &str| pairs().any(|(k, _)| k == key);
    let filled = |key: &str| pairs().any(|(k, v)| k == key && !v.is_empty());
    has("error") || has("error_description") || !(filled("access_token") && filled("refresh_token"))
}

fn request_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = [0u8; 8192];
    let mut len = 0;
    while len < buf.len() {
        let n = stream.read(&mut buf[len..]).ok()?;
        if n == 0 {
            break;
        }
        len += n;
        if buf[..len].windows(2).any(|w| w == b"\r\n") {
            break;
        }
    }
    let line = std::str::from_utf8(&buf[..len]).ok()?.lines().next()?;
    let mut parts = line.split(' ');
    match (parts.next(), parts.next()) {
        (Some("GET"), Some(target)) => Some(target.to_string()),
        _ => None,
    }
}

fn respond(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for<F: std::future::Future>(work: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(work)
    }

    fn get(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn the_discord_id_comes_from_the_linked_identity() {
        let linked = serde_json::json!({
            "app_metadata": { "provider": "github" },
            "user_metadata": { "provider_id": "999" },
            "identities": [
                { "provider": "github", "identity_data": { "provider_id": "1" } },
                { "provider": "discord", "identity_data": { "provider_id": "184405311681986560", "sub": "x" } }
            ]
        });
        assert_eq!(
            discord_id_of(&linked).as_deref(),
            Some("184405311681986560")
        );

        let by_metadata = serde_json::json!({
            "app_metadata": { "provider": "discord" },
            "user_metadata": { "provider_id": "42" }
        });
        assert_eq!(discord_id_of(&by_metadata).as_deref(), Some("42"));

        let none = serde_json::json!({
            "app_metadata": { "provider": "github" },
            "user_metadata": { "provider_id": "999" },
            "identities": [{ "provider": "github", "identity_data": { "provider_id": "1" } }]
        });
        assert_eq!(discord_id_of(&none), None);
    }

    #[test]
    fn loopback_serves_the_page_then_returns_the_tokens() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let live = AtomicU64::new(1);
        let waiter = std::thread::spawn(move || await_callback(&listener, port, &live, 1));

        let page = get(port, "/auth/callback");
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("/auth/done?"));
        assert!(get(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(get(port, "/auth/done?access_token=a&refresh_token=b").starts_with("HTTP/1.1 204"));

        let url = waiter.join().unwrap().unwrap();
        assert_eq!(
            url,
            format!("http://127.0.0.1:{port}/auth/done?access_token=a&refresh_token=b")
        );
        let tokens = erust::supabase::oauth::parse_callback_fragment(&url).unwrap();
        assert_eq!(
            (tokens.access_token.as_str(), tokens.refresh_token.as_str()),
            ("a", "b")
        );
    }

    #[test]
    fn a_refusal_is_not_answered_as_success() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let live = AtomicU64::new(1);
        let waiter = std::thread::spawn(move || await_callback(&listener, port, &live, 1));

        let reply = get(
            port,
            "/auth/done?error=access_denied&error_description=User+denied",
        );
        assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
        assert!(CALLBACK_PAGE.contains("r.ok"));
        let url = waiter.join().unwrap().unwrap();
        assert!(url.ends_with("?error=access_denied&error_description=User+denied"));
    }

    #[test]
    fn a_callback_without_tokens_is_not_answered_as_success() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let live = AtomicU64::new(1);
        let waiter = std::thread::spawn(move || await_callback(&listener, port, &live, 1));

        let reply = get(port, "/auth/done?code=abc");
        assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
        waiter.join().unwrap().unwrap();
    }

    #[test]
    fn only_filled_tokens_read_as_success() {
        assert!(!refused("access_token=a&refresh_token=b&expires_in=3600"));
        assert!(refused("access_token=&refresh_token="));
        assert!(refused("access_token=a&refresh_token="));
        assert!(refused("access_token&refresh_token=b"));
        assert!(refused("code=abc"));
        assert!(refused("access_token=a&refresh_token=b&error=x"));
    }

    fn session(name: &str) -> Session {
        Session {
            access_token: name.into(),
            refresh_token: format!("{name}-refresh"),
            token_type: "bearer".into(),
            expires_in: 3600,
            expires_at: None,
            user: SupabaseUser::default(),
        }
    }

    /// `next` takes over at the moment a refresh of the first session is being kept.
    fn taken_over_during_a_refresh(next: Option<&str>) {
        let auth = init();
        auth.install(Some(session("first")));
        let mut owner = auth.1.lock().unwrap();
        let (other, new) = (auth.clone(), next.map(session));
        let change = std::thread::spawn(move || other.install(new));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            auth.token().as_deref(),
            Some("first"),
            "the session changed without its identity"
        );
        auth.0.set_session(session("first-refreshed"));
        owner.refreshes += 1;
        drop(owner);
        change.join().unwrap();
        assert_eq!(auth.token().as_deref(), next);
    }

    #[test]
    fn a_sign_out_at_the_end_of_a_refresh_stays_signed_out() {
        taken_over_during_a_refresh(None);
    }

    #[test]
    fn another_session_at_the_end_of_a_refresh_is_not_overwritten() {
        taken_over_during_a_refresh(Some("second"));
    }

    #[test]
    fn a_refresh_that_ends_after_its_session_did_is_dropped() {
        for next in [None, Some("second")] {
            let auth = init();
            auth.install(Some(session("first")));
            let (tag, held) = auth.held().unwrap();
            assert_eq!(held.refresh_token, "first-refresh");
            auth.install(next.map(session));
            assert!(!auth.refreshed(tag, session("first-refreshed")));
            assert_eq!(auth.token().as_deref(), next);
        }
        let auth = init();
        let tag = auth.install(Some(session("first")));
        assert!(auth.refreshed(tag, session("first-refreshed")));
        assert_eq!(auth.token().as_deref(), Some("first-refreshed"));
    }

    /// Holds "first" against a server that gives each connection `reply`, then closes it.
    fn held_against(reply: &str) -> Auth {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let reply = reply.to_string();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                while matches!(stream.read(&mut [0u8; 4096]), Ok(n) if n > 0) {}
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        let auth = Auth(SupabaseClient::new(url, "anon"), Default::default());
        auth.install(Some(session("first")));
        auth
    }

    fn refresh_answered(reply: &str) -> (Auth, Result<Refreshed, String>) {
        let auth = held_against(reply);
        let answer = auth.refresh();
        (auth, answer)
    }

    fn lookup_answered(reply: &str) -> (Auth, Result<Option<String>, NoOwner>) {
        let auth = held_against(reply);
        let answer = wait_for(owner_discord_id(&auth));
        (auth, answer)
    }

    #[test]
    fn a_user_lookup_that_names_an_ended_session_ends_it() {
        for code in ENDED {
            for body in [
                format!(r#"{{"code":403,"error_code":"{code}","msg":"x"}}"#),
                format!(r#"{{"code":"{code}","message":"x"}}"#),
            ] {
                let (auth, answer) = lookup_answered(&http("403 Forbidden", &body));
                assert_eq!(answer, Err(NoOwner::Ended), "{body}");
                assert_eq!(auth.access(), Access::SignedOut, "{body}");
            }
        }
    }

    #[test]
    fn a_user_lookup_refused_for_anything_else_keeps_the_session() {
        for reply in [
            http("403 Forbidden", "<html>Blocked by the proxy</html>"),
            http("403 Forbidden", ""),
            http("403 Forbidden", "session_not_found"),
            http("403 Forbidden", r#"{"code":403,"error_code":"bad_jwt"}"#),
            http(
                "403 Forbidden",
                r#"{"code":403,"msg":"session_not_found: no code"}"#,
            ),
            http(
                "429 Too Many Requests",
                r#"{"code":429,"error_code":"over_request_rate_limit"}"#,
            ),
            http(
                "500 Internal Server Error",
                r#"{"code":500,"error_code":"session_not_found"}"#,
            ),
            // The body is cut short.
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 90\r\n\r\n{\"error_code\":\"session_not_found\"".into(),
            String::new(),
        ] {
            let (auth, answer) = lookup_answered(&reply);
            assert!(matches!(answer, Err(NoOwner::Unread(_))), "{reply}");
            assert_eq!(auth.token().as_deref(), Some("first"), "{reply}");
        }
    }

    #[test]
    fn a_late_lookup_refusal_leaves_the_session_held_now() {
        let auth = init();
        let first = auth.install(Some(session("first")));
        assert!(auth.refreshed(first, session("newer")));
        assert!(!auth.token_ended(first, "first"));
        let second = auth.install(Some(session("second")));
        assert!(!auth.token_ended(first, "second"));
        assert_eq!(auth.token().as_deref(), Some("second"));
        assert!(auth.token_ended(second, "second"));
        assert_eq!(auth.access(), Access::SignedOut);
    }

    #[test]
    fn a_session_is_only_for_its_own_account() {
        let auth = init();
        assert!(!auth.is_for("a"));
        let mut held = session("first");
        held.user.id = "a".into();
        auth.install(Some(held));
        assert!(auth.is_for("a"));
        assert!(!auth.is_for("b"));
    }

    fn http(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_refresh_without_an_answer_about_the_session_keeps_it() {
        for reply in [
            String::new(),
            http(
                "500 Internal Server Error",
                r#"{"code":500,"error_code":"unexpected_failure"}"#,
            ),
            http(
                "503 Service Unavailable",
                "<html>no healthy upstream</html>",
            ),
            http(
                "429 Too Many Requests",
                r#"{"code":429,"error_code":"over_request_rate_limit"}"#,
            ),
            http("409 Conflict", r#"{"code":409,"error_code":"conflict"}"#),
            http(
                "401 Unauthorized",
                r#"{"message":"Invalid authentication credentials"}"#,
            ),
            http("200 OK", "<html>Log in to this Wi-Fi</html>"),
        ] {
            let (auth, answer) = refresh_answered(&reply);
            assert!(answer.is_err(), "{reply}");
            assert_eq!(auth.token().as_deref(), Some("first"), "{reply}");
        }
    }

    #[test]
    fn a_refresh_with_nothing_listening_keeps_the_session() {
        let port = {
            let gone = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            gone.local_addr().unwrap().port()
        };
        let url = format!("http://127.0.0.1:{port}");
        let auth = Auth(SupabaseClient::new(url, "anon"), Default::default());
        auth.install(Some(session("first")));
        assert!(auth.refresh().is_err());
        assert_eq!(auth.token().as_deref(), Some("first"));
    }

    #[test]
    fn a_refusal_of_the_session_ends_it() {
        for body in [
            r#"{"code":400,"error_code":"refresh_token_not_found","msg":"Invalid Refresh Token"}"#,
            r#"{"code":"session_expired","message":"Invalid Refresh Token: Session Expired"}"#,
        ] {
            let (auth, answer) = refresh_answered(&http("400 Bad Request", body));
            assert!(matches!(answer, Ok(Refreshed::Ended)), "{answer:?}");
            assert_eq!(auth.token(), None);
        }
    }

    #[test]
    fn a_refusal_that_comes_late_leaves_the_session_held_now() {
        let auth = init();
        let first = auth.install(Some(session("first")));
        auth.install(Some(session("second")));
        assert!(!auth.ended(first, "first-refresh"));
        assert_eq!(auth.token().as_deref(), Some("second"));

        let auth = init();
        let tag = auth.install(Some(session("first")));
        assert!(auth.refreshed(tag, session("newer")));
        assert!(!auth.ended(tag, "first-refresh"));
        assert_eq!(auth.token().as_deref(), Some("newer"));
        assert!(auth.ended(tag, "newer-refresh"));
        assert_eq!(auth.held().map(|(tag, _)| tag), None);
    }

    fn ending(name: &str, seconds_from_now: i64) -> Session {
        let end = chrono::Utc::now().timestamp() + seconds_from_now;
        Session {
            expires_at: Some(end as u64),
            ..session(name)
        }
    }

    #[test]
    fn a_token_is_handed_out_only_until_it_runs_out() {
        let auth = init();
        assert_eq!(auth.access(), Access::SignedOut);
        let tag = auth.install(Some(ending("old", -1)));
        assert_eq!(auth.access(), Access::Waiting);
        assert!(auth.refreshed(tag, ending("near its end", 30)));
        assert_eq!(
            auth.access(),
            Access::Held {
                session: tag,
                token: "near its end".into()
            }
        );
    }

    #[test]
    fn the_owner_is_looked_up_only_once_the_token_is_usable() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tx, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_lowercase());
                let user = r#"{"identities":[{"provider":"discord","identity_data":{"sub":"7"}}]}"#;
                let _ = stream.write_all(http("200 OK", user).as_bytes());
            }
        });
        let auth = Auth(SupabaseClient::new(url, "anon"), Default::default());
        let tag = auth.install(Some(ending("old", -1)));
        let id = || wait_for(owner_discord_id(&auth));
        assert_eq!(id(), Ok(None));
        assert!(asked.try_recv().is_err(), "asked with a token that ran out");

        assert!(auth.refreshed(tag, ending("new", 3600)));
        assert_eq!(id(), Ok(Some("7".into())));
        assert!(asked.recv().unwrap().contains("bearer new"));
        assert_eq!(id(), Ok(Some("7".into())));
        assert!(asked.try_recv().is_err(), "asked again for a known id");
    }

    /// A start of 0 would make every alert already firing look new.
    #[test]
    fn the_watch_never_sees_a_session_without_its_start() {
        for _ in 0..500 {
            let auth = init();
            let other = auth.clone();
            let restore = std::thread::spawn(move || other.install(Some(session("stored"))));
            let seen = loop {
                if let Some(seen) = auth.signed_in() {
                    break seen;
                }
            };
            restore.join().unwrap();
            assert_eq!(seen.session, 1);
            assert!(seen.began > 0);
        }
    }

    #[test]
    fn a_lookup_from_a_replaced_session_is_dropped() {
        let mut owner = Owner::default();
        let cancelled = owner.renew();
        owner.renew();
        assert!(!owner.learned(cancelled, "a".into()));
        assert_eq!(owner.id, None);

        let live = owner.renew();
        assert!(owner.learned(live, "b".into()));
        assert_eq!(owner.id.as_deref(), Some("b"));
        owner.renew();
        assert_eq!(owner.id, None);
    }

    #[test]
    fn empty_tokens_are_not_answered_as_success() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let live = AtomicU64::new(1);
        let waiter = std::thread::spawn(move || await_callback(&listener, port, &live, 1));

        let reply = get(port, "/auth/done?access_token=&refresh_token=");
        assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
        waiter.join().unwrap().unwrap();
    }

    #[test]
    fn a_superseded_listener_stops_without_a_callback() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let live = std::sync::Arc::new(AtomicU64::new(1));
        let watch = live.clone();
        let waiter = std::thread::spawn(move || await_callback(&listener, port, &watch, 1));

        live.fetch_add(1, Ordering::SeqCst);
        let started = Instant::now();
        assert_eq!(waiter.join().unwrap(), None);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
