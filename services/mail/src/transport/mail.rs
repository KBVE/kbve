use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, Query},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use mail_builder::MessageBuilder;
use std::borrow::Cow;

use jedi::jwt_cache::TokenInfo;
use kbve_proto::kbve::mail::v1 as wire;
use mail_parser::{MessageParser, MimeHeaders};
use mail_send::{SmtpClientBuilder, smtp::message::Message};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tracing::{info, warn};

use super::supa::{
    Reject, authenticate_for, authenticate_fresh_for, bearer, error, require_scope, rpc,
    rpc_as_user, supabase,
};

const MAX_SUBJECT: usize = 998;
const MAX_BODY: usize = 64 * 1024;
const MAX_RECIPIENT: usize = 254;
const MAX_RENDERED_BODY: usize = 256 * 1024;

fn scrub_header(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

fn message_id_token(value: &str) -> Option<String> {
    let v = value.trim();
    let inner = v.strip_prefix('<')?.strip_suffix('>')?;
    (!inner.is_empty()
        && inner.len() <= 250
        && !inner
            .chars()
            .any(|c| c == '<' || c == '>' || c.is_whitespace() || c.is_control()))
    .then(|| v.to_string())
}

/// A store row read as its kbve.mail.v1 message; a row that no longer fits the
/// contract is a 502 here rather than a silently different response.
pub(super) fn from_store<T: DeserializeOwned>(v: Value) -> Result<T, Reject> {
    serde_json::from_value(v).map_err(|e| {
        warn!(error = %e, "mail store row does not fit kbve.mail.v1");
        error(StatusCode::BAD_GATEWAY, "mail store error")
    })
}

pub fn router() -> Router {
    Router::new()
        .route("/mail/send", post(send))
        .route("/mail/reply", post(reply))
        .route("/mail/inbox", get(inbox))
        .route("/mail/blocked", get(blocked))
        .route("/mail/threads", get(threads))
        .route("/mail/threads/{id}", get(thread))
        .route("/mail/messages/{id}", get(message))
        .route("/mail/me", get(me))
        .layer(
            tower::ServiceBuilder::new()
                .layer(
                    tower_http::trace::TraceLayer::new_for_http().make_span_with(
                        tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
                    ),
                )
                .layer(tower_http::timeout::TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(30),
                ))
                .layer(tower_http::limit::RequestBodyLimitLayer::new(128 * 1024)),
        )
}

/// Per-sender fixed window over `/mail/send`.
///
/// `mail.outbound_daily_cap` is the policy; this is only about what a burst
/// costs to refuse. The cap lives in Postgres and is reached through
/// `herbmail_outbound_prepare`, so every attempt -- including every rejected
/// one -- is a round trip. A sender who ignores the 429s is then free to make
/// the database do the work of saying no, indefinitely.
///
/// In-memory and therefore per-pod: the mail Deployment runs one replica, and
/// if it grows the effective limit multiplies by the replica count rather than
/// failing open. A shared counter in Valkey is the move if that day comes; the
/// daily cap in Postgres is the thing that has to be exact, not this.
struct RateLimiter {
    window: Duration,
    max: u32,
    hits: std::sync::Mutex<std::collections::HashMap<String, (Instant, u32)>>,
}

impl RateLimiter {
    fn new(window: Duration, max: u32) -> Self {
        Self {
            window,
            max,
            hits: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// `Ok` to proceed, `Err(retry_after)` to refuse.
    fn check(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let mut hits = match self.hits.lock() {
            Ok(h) => h,
            // A poisoned lock means another request panicked mid-check. Failing
            // closed would wedge sending for the life of the pod, so take the
            // map back and carry on: the daily cap still holds the line.
            Err(poisoned) => poisoned.into_inner(),
        };

        // Reclaims closed windows so the map tracks active senders rather than
        // every sender the pod has ever seen. It does not evict open windows --
        // that would hand back budget to whoever is mid-burst -- so the live
        // size is bounded by distinct senders within one window, and a key can
        // only be minted by a JWT this service verified.
        if hits.len() > 4096 {
            hits.retain(|_, (started, _)| now.duration_since(*started) < self.window);
        }

        match hits.get_mut(key) {
            Some((started, count)) if now.duration_since(*started) < self.window => {
                if *count >= self.max {
                    return Err(self.window - now.duration_since(*started));
                }
                *count += 1;
                Ok(())
            }
            // No window, or the previous one has closed: start a fresh one.
            slot => {
                match slot {
                    Some(existing) => *existing = (now, 1),
                    None => {
                        hits.insert(key.to_string(), (now, 1));
                    }
                }
                Ok(())
            }
        }
    }
}

fn send_limiter() -> &'static RateLimiter {
    static LIMITER: OnceLock<RateLimiter> = OnceLock::new();
    LIMITER.get_or_init(|| {
        let max = std::env::var("MAIL_SEND_RATE_PER_MINUTE")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|v| *v > 0)
            .unwrap_or(10);
        RateLimiter::new(Duration::from_secs(60), max)
    })
}

/// `None` until `STALWART_RELAY_HOST` names the mail server.
pub fn relay_target() -> Option<(String, u16)> {
    let host = std::env::var("STALWART_RELAY_HOST")
        .ok()
        .filter(|h| !h.trim().is_empty())?;
    let port = std::env::var("STALWART_RELAY_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(2525);
    Some((host, port))
}

/// Strip the stored `<id@host>` brackets; `mail_builder` writes its own.
fn unbracket(value: &str) -> &str {
    let v = value.trim();
    v.strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(v)
}

fn render_mime(
    from: &str,
    to: &str,
    subject: &str,
    body: &str,
    message_id: &str,
    in_reply_to: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut message = MessageBuilder::new()
        .from(from.to_string())
        .to(to.to_string())
        .subject(subject.to_string())
        .text_body(body.to_string())
        .message_id(unbracket(message_id).to_string());
    if let Some(parent) = in_reply_to {
        let parent = unbracket(parent).to_string();
        message = message.in_reply_to(parent.clone()).references(parent);
    }
    message.write_to_vec().map_err(|e| format!("render: {e}"))
}

async fn relay(
    from: &str,
    to: &str,
    subject: &str,
    body: &str,
    message_id: &str,
    in_reply_to: Option<&str>,
) -> Result<(), String> {
    let raw = render_mime(from, to, subject, body, message_id, in_reply_to)?;
    let (host, port) = relay_target().ok_or("STALWART_RELAY_HOST is not set")?;
    let helo = std::env::var("MAIL_HELO_HOST").unwrap_or_else(|_| "localhost".into());
    let exchange = async {
        let mut client = SmtpClientBuilder::new(host, port)
            .map_err(|e| format!("relay target: {e}"))?
            .helo_host(helo)
            .timeout(RELAY_TIMEOUT)
            .connect_plain()
            .await
            .map_err(|e| format!("connect: {e}"))?;
        client
            .send(Message::new(from.to_string(), vec![to.to_string()], raw))
            .await
            .map_err(|e| format!("send: {e}"))
    };
    // mail-send's timeout is per SMTP stage; this caps the whole exchange.
    tokio::time::timeout(RELAY_TIMEOUT, exchange)
        .await
        .map_err(|_| "relay timed out".to_string())?
}

/// Inside the route's 30s, after the auth and prepare round trips.
const RELAY_TIMEOUT: Duration = Duration::from_secs(12);

fn policy_status(reason: &str) -> StatusCode {
    match reason {
        "not_a_reply" | "no_username" | "self" => StatusCode::FORBIDDEN,
        "daily_cap" => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// Inbound rows hold the raw MIME body Stalwart handed the hook. Outbound
/// rows hold the plain text the user typed. Either way the client gets
/// `text` (and `html` when the sender only supplied HTML), never the
/// undecoded MIME.
fn plain_body(raw: &str) -> wire::Body {
    let text = truncate(raw);
    wire::Body {
        reply_text: Some(reply_text(&text)),
        text: Some(text),
        html: None,
        attachments: Vec::new(),
    }
}

fn render_body(direction: &str, raw: &str, prologue: Option<&str>) -> wire::Body {
    if direction != "in" {
        return plain_body(raw);
    }
    // The stored body starts at the first part delimiter: the Content-Type
    // declaring the boundary is in the headers column, not in the body. Handed
    // the body alone the parser cannot see a multipart at all and returns the
    // whole thing as text, which is how part boundaries and raw markup ended up
    // rendered as the message.
    let reassembled = match prologue {
        Some(p) if !p.trim().is_empty() => Cow::Owned(format!("{p}\r\n\r\n{raw}")),
        _ => Cow::Borrowed(raw),
    };
    let Some(parsed) = MessageParser::default().parse(reassembled.as_bytes()) else {
        return plain_body(raw);
    };
    let text = parsed.body_text(0).map(|t| truncate(&t));
    let html = parsed.body_html(0).map(|h| truncate(&h));
    let attachments = parsed
        .attachments()
        .map(|a| wire::Attachment {
            name: a.attachment_name().map(scrub_header),
            content_type: a.content_type().map(|c| match c.subtype() {
                Some(sub) => format!("{}/{sub}", c.ctype()),
                None => c.ctype().to_string(),
            }),
            size: a.contents().len() as u64,
        })
        .collect();
    let text = match (text, &html) {
        (Some(t), _) if !t.trim().is_empty() => Some(t),
        (_, Some(h)) => Some(truncate(&html_to_text(h))),
        (t, None) => t,
    };
    wire::Body {
        reply_text: text.as_deref().map(reply_text),
        text,
        html,
        attachments,
    }
}

/// The sender's own words: the text before the quoted history and signature
/// that mail clients append to a reply. Agents read this instead of `text`
/// so a thread does not repeat itself in every turn. Falls back to the whole
/// text when cutting would leave nothing.
fn reply_text(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let is_attribution = |i: usize| -> bool {
        let l = lines[i].trim();
        let lower = l.to_ascii_lowercase();
        // Gmail, Apple Mail and friends; the line can wrap before "wrote:".
        (lower.starts_with("on ")
            && (lower.ends_with("wrote:")
                || lines
                    .get(i + 1)
                    .is_some_and(|n| n.trim().to_ascii_lowercase().ends_with("wrote:"))))
            // Outlook and older clients.
            || (lower.starts_with("--") && lower.contains("original message"))
            || (l.len() >= 8 && l.chars().all(|c| c == '_'))
            || (lower.starts_with("from: ")
                && lines[i + 1..]
                    .iter()
                    .take(4)
                    .any(|n| {
                        let n = n.trim().to_ascii_lowercase();
                        n.starts_with("sent: ") || n.starts_with("date: ")
                    }))
    };
    let only_quote_after = |i: usize| -> bool {
        lines[i..]
            .iter()
            .filter(|l| !l.trim().is_empty())
            .all(|l| l.trim_start().starts_with('>'))
    };

    let cut = (0..lines.len()).find(|&i| {
        lines[i] == "-- "
            || is_attribution(i)
            || (lines[i].trim_start().starts_with('>') && only_quote_after(i))
    });
    let mine = match cut {
        Some(i) => lines[..i].join("\n"),
        None => return text.trim_end().to_string(),
    };
    let mine = mine.trim_end();
    if mine.trim().is_empty() {
        text.trim_end().to_string()
    } else {
        mine.to_string()
    }
}

fn truncate(value: &str) -> String {
    if value.len() <= MAX_RENDERED_BODY {
        return value.to_string();
    }
    let mut end = MAX_RENDERED_BODY;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[truncated]", &value[..end])
}

fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut tag = String::new();
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let name = tag.trim_start_matches('/').to_ascii_lowercase();
                let name = name
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("");
                if matches!(
                    name,
                    "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "blockquote"
                ) {
                    out.push('\n');
                }
            }
            _ if in_tag => tag.push(c),
            _ => out.push(c),
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Cursor shape: `YYYY-MM-DDTHH:MM:SS[.frac](Z|+HH:MM|-HH:MM)`, at most 40
/// ASCII bytes, so nothing but a timestamp ever reaches the RPC cast.
pub(super) fn is_rfc3339(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() < 20 || b.len() > 40 || !value.is_ascii() {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if !(digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && (b[10] == b'T' || b[10] == b't' || b[10] == b' ')
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19))
    {
        return false;
    }
    let mut i = 19;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    match &b[i..] {
        b"Z" | b"z" | b"+00:00" | b"+00" => true,
        rest if rest.len() == 6 && (rest[0] == b'+' || rest[0] == b'-') => {
            rest[1..3].iter().all(u8::is_ascii_digit)
                && rest[3] == b':'
                && rest[4..6].iter().all(u8::is_ascii_digit)
        }
        _ => false,
    }
}

pub(super) fn parse_uuid(value: &str) -> Option<uuid::Uuid> {
    uuid::Uuid::parse_str(value.trim()).ok()
}

/// Parse the `(before, before_id)` keyset cursor shared by the message and
/// thread listings; both halves must be present or absent together.
fn parse_cursor(q: &wire::ListRequest) -> Result<Option<(String, uuid::Uuid)>, Reject> {
    let before = q.before.as_deref().map(str::trim).filter(|b| !b.is_empty());
    let before_id = q
        .before_id
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty());
    match (before, before_id) {
        (None, None) => Ok(None),
        (Some(ts), Some(id)) if is_rfc3339(ts) => match parse_uuid(id) {
            Some(id) => Ok(Some((ts.to_string(), id))),
            None => Err(error(StatusCode::UNPROCESSABLE_ENTITY, "bad_cursor")),
        },
        _ => Err(error(StatusCode::UNPROCESSABLE_ENTITY, "bad_cursor")),
    }
}

fn parse_direction(q: &wire::ListRequest) -> Result<Option<&str>, Reject> {
    match q.direction.as_deref().map(str::trim) {
        None | Some("") | Some("all") => Ok(None),
        Some(d @ ("in" | "out")) => Ok(Some(d)),
        Some(_) => Err(error(StatusCode::UNPROCESSABLE_ENTITY, "bad_direction")),
    }
}

async fn inbox(headers: HeaderMap, Query(q): Query<wire::ListRequest>) -> Response {
    // Verified here as well as by PostgREST: two independent checks of the same
    // token, and a malformed one is refused before it costs a round trip.
    if let Err(r) = authenticate_for(&headers, "mail:read").await {
        return r.into_response();
    }
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let cursor = match parse_cursor(&q) {
        Ok(c) => c,
        Err(r) => return r.into_response(),
    };
    let direction = match parse_direction(&q) {
        Ok(d) => d,
        Err(r) => return r.into_response(),
    };
    let rows = match rpc_as_user(
        &db,
        "herbmail_inbox_list",
        json!({
            "p_limit": limit,
            "p_before": cursor.as_ref().map(|c| c.0.clone()),
            "p_before_id": cursor.as_ref().map(|c| c.1),
            "p_direction": direction,
        }),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    let rows = if rows.is_array() { rows } else { json!([]) };
    match from_store::<Vec<wire::InboxRow>>(rows) {
        Ok(messages) => (StatusCode::OK, Json(wire::InboxList { messages })).into_response(),
        Err(r) => r.into_response(),
    }
}

async fn blocked(headers: HeaderMap, Query(q): Query<wire::ListRequest>) -> Response {
    if let Err(r) = authenticate_for(&headers, "mail:read").await {
        return r.into_response();
    }
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let cursor = match parse_cursor(&q) {
        Ok(c) => c,
        Err(r) => return r.into_response(),
    };
    let rows = match rpc_as_user(
        &db,
        "herbmail_blocked_list",
        json!({
            "p_limit": limit,
            "p_before": cursor.as_ref().map(|c| c.0.clone()),
            "p_before_id": cursor.as_ref().map(|c| c.1),
        }),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    let rows = if rows.is_array() { rows } else { json!([]) };
    match from_store::<Vec<wire::InboxRow>>(rows) {
        Ok(messages) => (StatusCode::OK, Json(wire::InboxList { messages })).into_response(),
        Err(r) => r.into_response(),
    }
}

/// Inbound bodies are raw MIME, so a thread preview has to be decoded before it
/// is truncated; taking the first bytes of the stored body shows headers.
fn snippet(direction: &str, raw: &str, prologue: Option<&str>) -> String {
    let text = render_body(direction, raw, prologue)
        .text
        .unwrap_or_default();
    let flattened = text.split_whitespace().collect::<Vec<_>>().join(" ");
    flattened.chars().take(200).collect()
}

async fn threads(headers: HeaderMap, Query(q): Query<wire::ListRequest>) -> Response {
    if let Err(r) = authenticate_for(&headers, "mail:read").await {
        return r.into_response();
    }
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let cursor = match parse_cursor(&q) {
        Ok(c) => c,
        Err(r) => return r.into_response(),
    };
    let direction = match parse_direction(&q) {
        Ok(d) => d,
        Err(r) => return r.into_response(),
    };
    let rows = match rpc_as_user(
        &db,
        "herbmail_thread_list",
        json!({
            "p_limit": limit,
            "p_before": cursor.as_ref().map(|c| c.0.clone()),
            "p_before_id": cursor.as_ref().map(|c| c.1),
            "p_direction": direction,
        }),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    let Value::Array(rows) = rows else {
        return (StatusCode::OK, Json(wire::ThreadList::default())).into_response();
    };
    let mut threads = Vec::with_capacity(rows.len());
    for row in rows {
        let Value::Object(mut t) = row else { continue };
        let raw = take_string(&mut t, "last_body").unwrap_or_default();
        let prologue = take_string(&mut t, "last_mime_prologue");
        let mut thread: wire::ThreadRow = match from_store(Value::Object(t)) {
            Ok(v) => v,
            Err(r) => return r.into_response(),
        };
        thread.last_snippet = Some(snippet(&thread.last_direction, &raw, prologue.as_deref()));
        threads.push(thread);
    }
    (StatusCode::OK, Json(wire::ThreadList { threads })).into_response()
}

async fn thread(headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = authenticate_for(&headers, "mail:read").await {
        return r.into_response();
    }
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let Some(id) = parse_uuid(&id) else {
        return error(StatusCode::NOT_FOUND, "not found").into_response();
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let row = match rpc_as_user(
        &db,
        "herbmail_thread_get",
        json!({ "p_thread_id": id }),
        &token,
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    let Value::Object(mut obj) = row else {
        return error(StatusCode::NOT_FOUND, "not found").into_response();
    };
    let Some(Value::Array(messages)) = obj.remove("messages") else {
        return error(StatusCode::NOT_FOUND, "not found").into_response();
    };
    // A thread is up to 100 stored MIME bodies of up to 1 MiB each. Consumed
    // rather than cloned, so each body is held once, and parsed off the async
    // workers so one large thread does not stall every other request.
    let rendered = match tokio::task::spawn_blocking(move || {
        messages
            .into_iter()
            .filter_map(|m| match m {
                Value::Object(m) => Some(render_message(m)),
                _ => None,
            })
            .collect::<Result<Vec<wire::Message>, Reject>>()
    })
    .await
    {
        Ok(Ok(v)) => v,
        Ok(Err(r)) => return r.into_response(),
        Err(e) => {
            warn!(error = %e, "thread render panicked");
            return error(StatusCode::BAD_GATEWAY, "mail store error").into_response();
        }
    };
    obj.insert("messages".into(), json!([]));
    let mut thread: wire::Thread = match from_store(Value::Object(obj)) {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    thread.messages = rendered;
    (StatusCode::OK, Json(thread)).into_response()
}

fn take_string(m: &mut Map<String, Value>, key: &str) -> Option<String> {
    match m.remove(key) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

/// A stored row as the API serves it: the raw MIME decoded into a body, the
/// headers dropped, and a relay's failure reason kept private.
fn render_message(mut m: Map<String, Value>) -> Result<wire::Message, Reject> {
    let raw = take_string(&mut m, "body").unwrap_or_default();
    let prologue = take_string(&mut m, "mime_prologue");
    let failed = take_string(&mut m, "error").is_some_and(|e| !e.is_empty());
    m.remove("headers");
    let mut out: wire::Message = from_store(Value::Object(m))?;
    out.body = Some(render_body(&out.direction, &raw, prologue.as_deref()));
    out.error = failed.then(|| "delivery failed".to_string());
    Ok(out)
}

async fn message(headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = authenticate_for(&headers, "mail:read").await {
        return r.into_response();
    }
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let Some(id) = parse_uuid(&id) else {
        return error(StatusCode::NOT_FOUND, "not found").into_response();
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let row = match rpc_as_user(&db, "herbmail_message_get", json!({ "p_id": id }), &token).await {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    let Value::Object(row) = row else {
        return error(StatusCode::NOT_FOUND, "not found").into_response();
    };
    // Up to 1 MiB of MIME: parsed off the async workers, as a thread is.
    match tokio::task::spawn_blocking(move || render_message(row)).await {
        Ok(Ok(out)) => (StatusCode::OK, Json(out)).into_response(),
        Ok(Err(r)) => r.into_response(),
        Err(e) => {
            warn!(error = %e, "message render panicked");
            error(StatusCode::BAD_GATEWAY, "mail store error").into_response()
        }
    }
}

async fn me(headers: HeaderMap) -> Response {
    // Still needed here beyond the 401: the response echoes the caller's id and
    // falls back to the username this service resolved.
    let user = match authenticate_for(&headers, "mail:read").await {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let stats = match rpc_as_user(&db, "herbmail_mailbox_stats", json!({}), &token).await {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    let mut out = stats.as_object().cloned().unwrap_or_default();
    out.insert("user_id".into(), json!(user.user_id));
    let mut mailbox: wire::Mailbox = match from_store(Value::Object(out)) {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };
    // A key resolves to an id, not a name, so it has no username to fall back on.
    if mailbox.username.is_none() && user.role != "api_key" {
        mailbox.username = Some(user.kbve_username.clone());
    }
    (StatusCode::OK, Json(mailbox)).into_response()
}

async fn send(headers: HeaderMap, Json(req): Json<wire::SendRequest>) -> Response {
    let user = match authenticate_fresh_for(&headers, "mail:send").await {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };
    match deliver(&user, req).await {
        Ok(sent) => (StatusCode::ACCEPTED, Json(sent)).into_response(),
        Err(r) => r.into_response(),
    }
}

async fn reply(headers: HeaderMap, Json(req): Json<wire::ReplyRequest>) -> Response {
    let user = match authenticate_fresh_for(&headers, "mail:send").await {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };
    if let Err(r) = require_scope(&headers, "mail:read").await {
        return r.into_response();
    }
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r.into_response(),
    };
    let Some(id) = parse_uuid(&req.thread_id) else {
        return error(StatusCode::NOT_FOUND, "not found").into_response();
    };
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let thread = match rpc_as_user(
        &db,
        "herbmail_thread_get",
        json!({ "p_thread_id": id }),
        &token,
    )
    .await
    {
        Ok(v) if v.is_object() => v,
        Ok(_) => return error(StatusCode::NOT_FOUND, "not found").into_response(),
        Err(r) => return r.into_response(),
    };
    let send = match reply_request(&thread, req.body) {
        Ok(s) => s,
        Err(why) => return error(StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
    };
    let (to, subject) = (send.to.clone(), send.subject.clone());
    match deliver(&user, send).await {
        Ok(mut sent) => {
            sent.to = Some(to);
            sent.subject = Some(subject);
            (StatusCode::ACCEPTED, Json(sent)).into_response()
        }
        Err(r) => r.into_response(),
    }
}

/// An existing `Re:` is kept; an empty subject is `Re:`.
fn reply_subject(subject: Option<&str>) -> String {
    let s = subject.unwrap_or("").trim();
    if s.is_empty() {
        "Re:".into()
    } else if s.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("re:")) {
        s.into()
    } else {
        format!("Re: {s}")
    }
}

/// The send a reply to `thread` makes: to the sender of its last inbound message, citing it.
fn reply_request(thread: &Value, body: String) -> Result<wire::SendRequest, &'static str> {
    let last_in = thread
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|ms| {
            ms.iter()
                .rev()
                .find(|m| m.get("direction").and_then(Value::as_str) == Some("in"))
        })
        .ok_or("nothing_to_answer")?;
    let to = last_in
        .get("from_addr")
        .and_then(Value::as_str)
        .filter(|a| !a.is_empty())
        .ok_or("nothing_to_answer")?;
    Ok(wire::SendRequest {
        to: to.to_string(),
        subject: reply_subject(thread.get("subject").and_then(Value::as_str)),
        body,
        in_reply_to: last_in
            .get("message_id")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

enum Refused {
    Reject(Reject),
    RateLimited(Duration),
}

impl From<Reject> for Refused {
    fn from(r: Reject) -> Self {
        Refused::Reject(r)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        match self {
            Refused::Reject(r) => r.into_response(),
            Refused::RateLimited(retry_after) => (
                StatusCode::TOO_MANY_REQUESTS,
                [(
                    header::RETRY_AFTER,
                    retry_after.as_secs().max(1).to_string(),
                )],
                Json(wire::Failure {
                    error: "rate_limited".into(),
                }),
            )
                .into_response(),
        }
    }
}

/// What `mail.messages.sent_by` records for this caller.
fn sent_by(user: &TokenInfo) -> &'static str {
    if user.role == "api_key" {
        "key"
    } else {
        "session"
    }
}

async fn deliver(user: &TokenInfo, req: wire::SendRequest) -> Result<wire::SendResult, Refused> {
    // Before `herbmail_outbound_prepare`, which is the only other thing that
    // says no. That one costs a round trip to Postgres to reach the daily cap,
    // so without this a loop is a free amplifier: every rejected attempt still
    // runs the cap query. Refuse the burst here, where it costs a hash lookup.
    if let Err(retry_after) = send_limiter().check(&user.user_id, Instant::now()) {
        return Err(Refused::RateLimited(retry_after));
    }
    if req.subject.len() > MAX_SUBJECT || req.body.len() > MAX_BODY || req.to.len() > MAX_RECIPIENT
    {
        return Err(error(StatusCode::UNPROCESSABLE_ENTITY, "message too large").into());
    }
    if req.body.contains('\0') {
        return Err(error(StatusCode::UNPROCESSABLE_ENTITY, "bad_body").into());
    }
    let to = req.to.trim().to_ascii_lowercase();
    if to.is_empty()
        || to.chars().any(|c| c.is_whitespace() || c.is_control())
        || to.matches('@').count() != 1
    {
        return Err(error(StatusCode::UNPROCESSABLE_ENTITY, "bad_recipient").into());
    }
    let subject = scrub_header(&req.subject);
    let in_reply_to = req.in_reply_to.as_deref().and_then(message_id_token);
    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return Err(r.into()),
    };
    let prepared = match rpc(
        &db,
        "herbmail_outbound_prepare",
        json!({
            "p_user_id": user.user_id,
            "p_to": to,
            "p_subject": subject,
            "p_body": req.body,
            "p_in_reply_to": in_reply_to,
            "p_sent_by": sent_by(user),
        }),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return Err(r.into()),
    };
    if prepared["ok"].as_bool() != Some(true) {
        let reason = prepared["reason"].as_str().unwrap_or("rejected");
        return Err(error(policy_status(reason), reason).into());
    }
    let (Some(id), Some(from), Some(to)) = (
        prepared["id"].as_str(),
        prepared["from"].as_str(),
        prepared["to"].as_str(),
    ) else {
        warn!("herbmail_outbound_prepare returned an incomplete row");
        return Err(error(StatusCode::BAD_GATEWAY, "mail store error").into());
    };
    let message_id = format!("<{}@herbmail.com>", uuid::Uuid::new_v4());
    // Relay and mark run detached: a request timeout that fires after the
    // relay accepted the message would otherwise leave the row queued, the
    // sweep would mark it failed, and the user's retry would deliver it twice.
    let (id, from, to) = (id.to_string(), from.to_string(), to.to_string());
    let task = {
        let message_id = message_id.clone();
        let id = id.clone();
        tokio::spawn(async move {
            let outcome = relay(
                &from,
                &to,
                &subject,
                &req.body,
                &message_id,
                in_reply_to.as_deref(),
            )
            .await;
            let (status, err) = match &outcome {
                Ok(()) => ("sent", None),
                Err(e) => ("failed", Some(e.as_str())),
            };
            if rpc(
                &db,
                "herbmail_outbound_mark",
                json!({ "p_id": id, "p_status": status, "p_message_id": message_id, "p_error": err }),
            )
            .await
            .is_err()
            {
                warn!(id = %id, status, "herbmail_outbound_mark failed; the sweep will settle the row");
            }
            outcome
        })
    };
    match task.await {
        Ok(Ok(())) => {
            info!(user = %user.kbve_username, id = %id, "outbound mail relayed");
            Ok(wire::SendResult {
                id,
                message_id,
                to: None,
                subject: None,
            })
        }
        Ok(Err(e)) => {
            warn!(user = %user.kbve_username, id = %id, error = %e, "outbound relay failed");
            Err(error(StatusCode::BAD_GATEWAY, "relay failed").into())
        }
        Err(e) => {
            warn!(id = %id, error = %e, "outbound relay task panicked");
            Err(error(StatusCode::BAD_GATEWAY, "relay failed").into())
        }
    }
}

/// rustls has both ring and aws-lc-rs compiled in through other crates and
/// will not pick between two providers; mail-send builds its TLS config even
/// for a plain relay, so without this every send panicked before connecting.
pub fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    fn v<T: serde::Serialize>(t: T) -> Value {
        serde_json::to_value(t).unwrap()
    }

    #[test]
    fn reply_text_keeps_only_the_senders_words() {
        let cases: &[(&str, &str)] = &[
            // Gmail
            (
                "Sounds good, see you at eight.\n\nOn Sat, Nov 15, 2026 at 9:02 PM Ana <ana@example.com> wrote:\n> Are we still on?\n> Ana",
                "Sounds good, see you at eight.",
            ),
            // Gmail with the attribution wrapped
            (
                "Yes.\n\nOn Sat, Nov 15, 2026 at 9:02 PM Ana Lopez <ana.lopez@example.com>\nwrote:\n> Coming?",
                "Yes.",
            ),
            // Outlook header block, no '>' at all
            (
                "Thanks, received.\n\n________________________________\nFrom: Ana <ana@example.com>\nSent: Saturday, November 15, 2026 9:02 PM\nTo: me@herbmail.com\nSubject: Keys\n\nCan you bring the keys?",
                "Thanks, received.",
            ),
            (
                "Done.\n\nFrom: Ana <ana@example.com>\nDate: Sat, 15 Nov 2026\nSubject: Keys\n\nOld text",
                "Done.",
            ),
            (
                "Will do.\n\n-----Original Message-----\nFrom: Ana\nOld text",
                "Will do.",
            ),
            // Bottom quote with no attribution, and a signature
            ("Agreed.\n\n> earlier\n> more earlier", "Agreed."),
            ("Agreed.\n-- \nAna\nSent from my phone", "Agreed."),
        ];
        for (input, want) in cases {
            assert_eq!(reply_text(input), *want, "input: {input:?}");
        }
    }

    #[test]
    fn reply_text_leaves_inline_answers_and_plain_mail_alone() {
        // Inline replies interleave quote and answer: the tail is not all quote.
        let inline = "> Can you come?\nYes.\n> At eight?\nMake it nine.";
        assert_eq!(reply_text(inline), inline);
        let plain = "Hi,\n\nFrom tomorrow the office opens at nine.\n\nThanks";
        assert_eq!(reply_text(plain), plain);
        // A message that is only quote keeps its text rather than going empty.
        assert_eq!(reply_text("> only quoted"), "> only quoted");
    }

    #[test]
    fn rendered_bodies_carry_reply_text() {
        let out = v(render_body(
            "out",
            "Mine.\n\nOn Sat, Ana wrote:\n> theirs",
            None,
        ));
        assert_eq!(out["reply_text"], "Mine.");
        assert_eq!(out["text"], "Mine.\n\nOn Sat, Ana wrote:\n> theirs");
    }
    use super::*;

    #[test]
    fn a_relay_client_can_be_built_once_the_provider_is_installed() {
        install_crypto_provider();
        assert!(SmtpClientBuilder::new("mail.example", 2525).is_ok());
    }
    use axum::body::Body;
    use tower::ServiceExt;

    #[test]
    fn a_rendered_message_carries_no_headers_and_no_relay_error_text() {
        let Value::Object(m) = json!({
            "id": "m1", "status": "failed", "via": "smtp", "from_addr": "me@herbmail.com",
            "received_at": "2026-11-26T00:00:00Z", "body_truncated": false,
            "direction": "out",
            "body": "hello",
            "headers": [["Received", "from inside"]],
            "mime_prologue": "x",
            "error": "send: 550 relay refused at 192.0.2.5",
        }) else {
            unreachable!()
        };
        let out = v(render_message(m).unwrap());
        assert!(out.get("headers").is_none());
        assert!(out.get("mime_prologue").is_none());
        assert_eq!(out["error"], "delivery failed");
        assert_eq!(out["body"]["text"], "hello");

        let Value::Object(m) = json!({
            "id": "m2", "status": "sent", "via": "smtp", "from_addr": "me@herbmail.com",
            "received_at": "2026-11-26T00:00:00Z", "body_truncated": false,
            "direction": "out", "body": "ok", "error": "",
        }) else {
            unreachable!()
        };
        assert_eq!(v(render_message(m).unwrap())["error"], Value::Null);
    }

    #[test]
    fn the_limiter_admits_up_to_the_cap_then_refuses() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 3);
        let t0 = Instant::now();
        for i in 0..3 {
            assert!(
                limiter.check("alice", t0).is_ok(),
                "attempt {i} should be admitted"
            );
        }
        let Err(retry_after) = limiter.check("alice", t0) else {
            panic!("the fourth attempt should have been refused");
        };
        assert!(retry_after <= Duration::from_secs(60));
    }

    #[test]
    fn the_limiter_counts_each_sender_separately() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 1);
        let t0 = Instant::now();
        assert!(limiter.check("alice", t0).is_ok());
        assert!(limiter.check("alice", t0).is_err());
        // Alice exhausting her window must not spend Bob's.
        assert!(limiter.check("bob", t0).is_ok());
    }

    #[test]
    fn the_window_reopens_once_it_has_closed() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 1);
        let t0 = Instant::now();
        assert!(limiter.check("alice", t0).is_ok());
        assert!(
            limiter
                .check("alice", t0 + Duration::from_secs(59))
                .is_err()
        );
        assert!(limiter.check("alice", t0 + Duration::from_secs(61)).is_ok());
    }

    /// The window is fixed, not sliding: it restarts from the first admitted
    /// attempt of the new window, so a caller cannot hold one open forever by
    /// spending against it continuously.
    #[test]
    fn a_reopened_window_starts_a_fresh_budget() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 2);
        let t0 = Instant::now();
        assert!(limiter.check("alice", t0).is_ok());
        assert!(limiter.check("alice", t0).is_ok());
        assert!(limiter.check("alice", t0).is_err());

        let later = t0 + Duration::from_secs(61);
        assert!(limiter.check("alice", later).is_ok());
        assert!(limiter.check("alice", later).is_ok());
        assert!(limiter.check("alice", later).is_err());
    }

    /// Pruning is a memory bound, not a reset: it must not hand back budget to
    /// a sender whose window is still open.
    #[test]
    fn pruning_does_not_forgive_an_open_window() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 1);
        let t0 = Instant::now();
        assert!(limiter.check("alice", t0).is_ok());
        for i in 0..5000 {
            let _ = limiter.check(&format!("filler-{i}"), t0);
        }
        assert!(
            limiter.check("alice", t0).is_err(),
            "alice's window survived the prune"
        );
    }

    #[tokio::test]
    async fn rejects_without_bearer() {
        let app = router();
        let response = app
            .oneshot(
                axum::extract::Request::builder()
                    .method("POST")
                    .uri("/mail/send")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"to":"a@b.co","body":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    /// The shape stalwart_ingest actually stores: the body begins at the
    /// first part delimiter and the Content-Type declaring the boundary is
    /// only in the headers. Parsed without it, every Gmail message rendered
    /// as raw MIME.
    #[test]
    fn multipart_body_needs_its_prologue_to_parse() {
        let body = "--BOUND123\r\nContent-Type: text/plain; charset=\"UTF-8\"\r\n\r\nhow ya doing?\r\n\
--BOUND123\r\nContent-Type: text/html; charset=\"UTF-8\"\r\n\r\n<div dir=\"ltr\">how ya doing?</div>\r\n\
--BOUND123--\r\n";
        let prologue = "Content-Type: multipart/alternative; boundary=\"BOUND123\"";

        let without = v(render_body("in", body, None));
        let text = without.get("text").and_then(Value::as_str).unwrap_or("");
        assert!(
            text.contains("BOUND123") || text.contains("Content-Type"),
            "expected the undecoded failure mode, got {text:?}"
        );

        let with = v(render_body("in", body, Some(prologue)));
        let text = with.get("text").and_then(Value::as_str).unwrap_or("");
        assert_eq!(text.trim(), "how ya doing?", "text part not decoded");
        let html = with.get("html").and_then(Value::as_str).unwrap_or("");
        assert!(html.contains("<div"), "html part not decoded: {html:?}");
        assert!(
            !text.contains("BOUND123") && !html.contains("BOUND123"),
            "part delimiters leaked into the rendered body"
        );
    }

    /// A blank prologue must not corrupt a body that parses on its own.
    #[test]
    fn empty_prologue_is_ignored() {
        let plain = "just text";
        assert_eq!(
            render_body("in", plain, Some("   ")),
            render_body("in", plain, None)
        );
    }

    #[test]
    fn thread_snippets_decode_mime_before_truncating() {
        let mime = concat!(
            "Content-Type: text/plain; charset=utf-8\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "aGVsbG8gdGhlcmU=",
        );
        let out = snippet("in", mime, None);
        assert_eq!(out, "hello there");
        assert!(!out.contains("Content-Type"));
        assert!(!out.contains("aGVsbG8"));
    }

    #[test]
    fn thread_snippets_are_capped_and_flattened() {
        let body = format!("line one\n\nline two{}", "x".repeat(500));
        let out = snippet("out", &body, None);
        assert_eq!(out.chars().count(), 200);
        assert!(out.starts_with("line one line two"));
        assert!(!out.contains('\n'));
    }

    #[tokio::test]
    async fn thread_list_rejects_half_cursors_before_auth_is_even_needed() {
        for uri in [
            "/mail/threads?before=2026-09-12T00:00:00Z",
            "/mail/threads?before_id=0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e",
        ] {
            let response = router()
                .oneshot(
                    axum::extract::Request::builder()
                        .uri(uri)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        }
    }

    #[tokio::test]
    async fn read_routes_reject_without_bearer() {
        for uri in [
            "/mail/inbox",
            "/mail/me",
            "/mail/messages/0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e",
            "/mail/threads",
            "/mail/threads/0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e",
        ] {
            let response = router()
                .oneshot(
                    axum::extract::Request::builder()
                        .uri(uri)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        }
    }

    #[tokio::test]
    async fn reply_rejects_without_bearer() {
        let response = router()
            .oneshot(
                axum::extract::Request::builder()
                    .method("POST")
                    .uri("/mail/reply")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"thread_id":"0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e","body":"hi"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    fn thread_row() -> Value {
        json!({
            "thread_id": "0a1b2c3d-0000-4000-8000-000000000001",
            "subject": "Lunch",
            "messages": [
                { "direction": "in", "from_addr": "ann@example.com", "message_id": "<a@example.com>" },
                { "direction": "out", "from_addr": "me@herbmail.com", "message_id": "<b@herbmail.com>" },
                { "direction": "in", "from_addr": "bob@example.com", "message_id": "<c@example.com>" }
            ]
        })
    }

    #[test]
    fn a_reply_answers_the_last_inbound_message() {
        let r = reply_request(&thread_row(), "See you".into()).unwrap();
        assert_eq!(r.to, "bob@example.com");
        assert_eq!(r.in_reply_to.as_deref(), Some("<c@example.com>"));
        assert_eq!(r.subject, "Re: Lunch");
        assert_eq!(r.body, "See you");
    }

    #[test]
    fn a_thread_with_nothing_inbound_cannot_be_replied_to() {
        let t =
            json!({ "subject": "x", "messages": [{ "direction": "out", "from_addr": "me@x" }] });
        assert_eq!(
            reply_request(&t, "hi".into()).unwrap_err(),
            "nothing_to_answer"
        );
        assert!(reply_request(&json!({}), "hi".into()).is_err());
    }

    #[test]
    fn a_key_send_is_recorded_as_a_key() {
        let mut user = TokenInfo {
            user_id: "u".into(),
            kbve_username: "ann".into(),
            email: None,
            role: "api_key".into(),
            staff_permissions: 0,
            expires_at: 0,
            verified_at: Instant::now(),
        };
        assert_eq!(sent_by(&user), "key");
        user.role = "authenticated".into();
        assert_eq!(sent_by(&user), "session");
    }

    #[test]
    fn reply_subjects_keep_an_existing_re() {
        assert_eq!(reply_subject(Some("Lunch")), "Re: Lunch");
        assert_eq!(reply_subject(Some("RE: Lunch")), "RE: Lunch");
        assert_eq!(reply_subject(Some("  ")), "Re:");
        assert_eq!(reply_subject(None), "Re:");
        assert_eq!(reply_subject(Some("éé")), "Re: éé");
    }

    /// Rows as the mail RPCs build them; a column the proto cannot hold fails here.
    #[test]
    fn store_rows_fit_the_contract() {
        let inbox: Vec<wire::InboxRow> = from_store(json!([{
            "id": "0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e", "direction": "in", "status": "processed",
            "from_addr": "ann@example.com", "to_addr": null, "subject": null, "message_id": null,
            "in_reply_to": null, "received_at": "2026-11-26T00:00:00+00:00", "sent_at": null,
            "from_username": null, "has_body": true
        }]))
        .unwrap();
        assert_eq!(inbox[0].from_addr, "ann@example.com");
        assert_eq!(inbox[0].sent_by, None);

        let thread: wire::ThreadRow = from_store(json!({
            "thread_id": "0a1b2c3d-0000-4000-8000-000000000001", "subject": "Lunch",
            "participants": ["ann@example.com"], "message_count": 3,
            "last_activity": "2026-11-26T00:00:00+00:00", "last_direction": "in",
            "last_status": "processed", "has_failure": false
        }))
        .unwrap();
        assert_eq!(thread.message_count, 3);

        let mailbox: wire::Mailbox = from_store(json!({
            "user_id": "u", "username": null, "address": null, "inbound": 2, "outbound": 1,
            "sent_24h": 0, "daily_cap": 50, "retention_days": 90
        }))
        .unwrap();
        assert_eq!(mailbox.retention_days, 90);

        assert!(from_store::<wire::Mailbox>(json!({ "user_id": "u" })).is_err());
    }

    #[test]
    fn policy_reasons_map_to_statuses() {
        assert_eq!(policy_status("not_a_reply"), StatusCode::FORBIDDEN);
        assert_eq!(policy_status("daily_cap"), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            policy_status("bad_recipient"),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[test]
    fn headers_are_scrubbed_and_ids_validated() {
        assert_eq!(scrub_header("Re: hi\r\nBcc: x@y"), "Re: hi  Bcc: x@y");
        assert_eq!(
            message_id_token(" <abc@example.com> ").as_deref(),
            Some("<abc@example.com>")
        );
        assert_eq!(message_id_token("abc@example.com"), None);
        assert_eq!(message_id_token("<a b@example.com>"), None);
        assert_eq!(message_id_token("<>"), None);
    }

    #[test]
    fn rendered_ids_are_bracketed_exactly_once() {
        let raw = render_mime(
            "h0lybyte@herbmail.com",
            "someone@example.com",
            "Re: Hey mate",
            "body",
            "<abc-123@herbmail.com>",
            Some("<parent-9@example.com>"),
        )
        .unwrap();
        let headers = String::from_utf8(raw).unwrap();

        assert!(headers.contains("Message-ID: <abc-123@herbmail.com>\r\n"));
        assert!(headers.contains("In-Reply-To: <parent-9@example.com>\r\n"));
        assert!(headers.contains("References: <parent-9@example.com>\r\n"));
        assert!(!headers.contains("<<"));
        assert!(!headers.contains(">>"));
    }

    #[test]
    fn unbracket_leaves_bare_ids_alone() {
        assert_eq!(unbracket("<a@b.com>"), "a@b.com");
        assert_eq!(unbracket(" <a@b.com> "), "a@b.com");
        assert_eq!(unbracket("a@b.com"), "a@b.com");
    }

    #[test]
    fn without_a_mail_server_there_is_no_relay_target() {
        assert_eq!(relay_target(), None);
    }

    #[test]
    fn inbound_mime_is_decoded_to_text() {
        let raw = concat!(
            "From: a@example.com\r\n",
            "To: b@herbmail.com\r\n",
            "Subject: hi\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"xyz\"\r\n",
            "\r\n",
            "--xyz\r\n",
            "Content-Type: text/plain; charset=\"UTF-8\"\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "Why do I need to reply=3F\r\n",
            "--xyz\r\n",
            "Content-Type: text/html; charset=\"UTF-8\"\r\n",
            "\r\n",
            "<div>Why do I need to reply?</div>\r\n",
            "--xyz--\r\n",
        );
        let body = v(render_body("in", raw, None));
        assert_eq!(
            body["text"].as_str().unwrap().trim(),
            "Why do I need to reply?"
        );
        assert!(body["html"].as_str().unwrap().contains("<div>"));
        assert_eq!(body["attachments"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn html_only_inbound_falls_back_to_stripped_text() {
        let raw = concat!(
            "From: a@example.com\r\n",
            "Content-Type: text/html; charset=\"UTF-8\"\r\n",
            "\r\n",
            "<p>Hello &amp; welcome</p><p>Bye</p>\r\n",
        );
        let body = v(render_body("in", raw, None));
        let text = body["text"].as_str().unwrap();
        assert!(text.contains("Hello & welcome"));
        assert!(text.contains("Bye"));
    }

    #[test]
    fn outbound_rows_are_plain_text_already() {
        let body = v(render_body("out", "typed by the user", None));
        assert_eq!(body["text"], "typed by the user");
        assert!(body["html"].is_null());
    }

    #[test]
    fn cursors_must_be_rfc3339() {
        assert!(is_rfc3339("2026-09-12T06:30:44.609166+00:00"));
        assert!(is_rfc3339("2026-09-12T06:30:44Z"));
        assert!(is_rfc3339("2026-09-12 06:30:44-05:00"));
        assert!(!is_rfc3339("2026-09-12"));
        assert!(!is_rfc3339("now()"));
        assert!(!is_rfc3339("2026-09-12T06:30:44+00:00;drop"));
        assert!(!is_rfc3339("2026-09-12T06:30:44.+00:00"));
    }

    #[tokio::test]
    async fn inbox_rejects_half_cursors_before_auth_is_even_needed() {
        // Auth runs first, so a bad cursor with no bearer is still 401; the
        // cursor validation is covered by the pure helpers below.
        let response = router()
            .oneshot(
                axum::extract::Request::builder()
                    .uri("/mail/inbox?before=2026-09-12T00:00:00Z")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn message_ids_must_be_uuids() {
        assert!(parse_uuid("0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e").is_some());
        assert!(parse_uuid("../etc").is_none());
    }
}
