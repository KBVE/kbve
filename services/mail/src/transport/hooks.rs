use std::{
    net::{IpAddr, Ipv6Addr},
    sync::OnceLock,
    time::Duration,
};

use mail_auth::{
    AuthenticatedMessage, DkimResult, MessageAuthenticator, SpfResult, spf::verify::SpfParameters,
};

use axum::{
    Json, Router,
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::Response,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::{info, warn};

#[derive(Deserialize)]
pub struct HookRequest {
    pub context: Context,
    #[serde(default)]
    pub envelope: Option<Envelope>,
    #[serde(default)]
    pub message: Option<Message>,
}

#[derive(Deserialize)]
pub struct Context {
    pub stage: String,
    #[serde(default)]
    pub client: Option<Client>,
}

#[derive(Deserialize)]
pub struct Client {
    pub ip: String,
    #[serde(default)]
    pub helo: Option<String>,
}

#[derive(Deserialize)]
pub struct Envelope {
    pub from: Address,
    pub to: Vec<Address>,
}

#[derive(Deserialize)]
pub struct Address {
    pub address: String,
}

#[derive(Deserialize)]
pub struct Message {
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    pub contents: String,
}

pub fn router() -> Router {
    Router::new()
        .route("/hooks/stalwart", post(stalwart_hook))
        .layer(
            tower::ServiceBuilder::new()
                .layer(
                    tower_http::trace::TraceLayer::new_for_http().make_span_with(
                        tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
                    ),
                )
                .layer(axum::middleware::from_fn(hook_auth))
                .layer(tower_http::timeout::TimeoutLayer::with_status_code(
                    axum::http::StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(30),
                ))
                // `Json` enforces axum's own 2 MiB `DefaultBodyLimit` before the
                // layer below is ever consulted, so the 32 MiB this route asks
                // for only takes effect once that is out of the way. Disabling
                // it does not uncap anything: `RequestBodyLimitLayer` is then
                // the single limit, and it is the explicit one.
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(tower_http::limit::RequestBodyLimitLayer::new(
                    32 * 1024 * 1024,
                )),
        )
}

async fn hook_auth(request: Request, next: Next) -> Result<Response, StatusCode> {
    match bearer_authorized(request.headers()) {
        None => {
            warn!("STALWART_HOOK_SECRET not configured — refusing hook call");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
        Some(false) => Err(StatusCode::UNAUTHORIZED),
        Some(true) => Ok(next.run(request).await),
    }
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client")
    })
}

const SPF_TIMEOUT: Duration = Duration::from_secs(5);

/// Bytes of From: values the hook will parse. The parser is quadratic on some of them, and
/// Stalwart's own cap is on the whole header section, 512 KiB unless configured.
const MAX_FROM: usize = 64 * 1024;

/// Bytes of synthetic authors a From: header may add for the block rules.
const MAX_SYNTHETIC: usize = 64 * 1024;

fn authenticator() -> Option<&'static MessageAuthenticator> {
    static AUTH: OnceLock<Option<MessageAuthenticator>> = OnceLock::new();
    AUTH.get_or_init(|| match MessageAuthenticator::new_system_conf() {
        Ok(a) => Some(a),
        Err(e) => {
            warn!(error = %e, "no DNS resolver; inbound senders stay unverified");
            None
        }
    })
    .as_ref()
}

/// Stalwart's own SPF result never reaches the hook, so the envelope sender is
/// checked here; only `pass` counts.
async fn sender_verified(client: Option<&Client>, sender: &str) -> bool {
    let (Some(client), Some(auth)) = (client, authenticator()) else {
        return false;
    };
    let Ok(ip) = client.ip.parse::<IpAddr>() else {
        return false;
    };
    if !sender.contains('@') {
        return false;
    }
    let helo = client.helo.as_deref().unwrap_or("");
    let check = auth.verify_spf(SpfParameters::mail_from(ip, helo, "herbmail.com", sender));
    match tokio::time::timeout(SPF_TIMEOUT, check).await {
        Ok(out) => out.result() == SpfResult::Pass,
        Err(_) => {
            warn!("spf check timed out");
            false
        }
    }
}

/// Counts every header mail-auth reads as From:, which ignores whitespace anywhere in the name.
fn from_too_large(message: &Message) -> bool {
    let is_from = |name: &str| {
        name.bytes()
            .filter(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            .map(|b| b.to_ascii_lowercase())
            .eq(*b"from")
    };
    let size: usize = message
        .headers
        .iter()
        .filter(|(name, _)| is_from(name))
        .map(|(_, value)| value.len())
        .sum();
    size > MAX_FROM
}

/// The hook hands over headers and body apart; DKIM needs them as one message.
fn reassemble(message: &Message) -> String {
    let mut raw = String::with_capacity(message.contents.len() + 1024);
    for (name, value) in &message.headers {
        raw.push_str(name);
        raw.push(':');
        raw.push_str(value.trim_end_matches(['\r', '\n']));
        raw.push_str("\r\n");
    }
    raw.push_str("\r\n");
    raw.push_str(&message.contents);
    raw
}

/// Relaxed alignment: the From: domain is the signing domain or under it.
fn aligned(signing: &str, from: &str) -> bool {
    let Some((_, domain)) = from.rsplit_once('@') else {
        return false;
    };
    let (signing, domain) = (signing.to_ascii_lowercase(), domain.to_ascii_lowercase());
    !signing.is_empty()
        && (domain == signing
            || domain
                .strip_suffix(signing.as_str())
                .is_some_and(|rest| rest.ends_with('.')))
}

/// One From: header holding one well-formed address, which is the one the parser read. DKIM
/// signs only the bottom-most From:, so with more than one, that need not be the one signed.
fn sole_author(message: &Message, parsed: &AuthenticatedMessage<'_>) -> bool {
    let mut headers = message
        .headers
        .iter()
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("from"));
    let (Some((_, value)), None) = (headers.next(), headers.next()) else {
        return false;
    };
    let [from] = parsed.from_addresses() else {
        return false;
    };
    received_author(value).is_some_and(|a| well_formed(&a) && a.to_lowercase() == *from)
}

/// The address of a From: value holding one mailbox, as written. The parser drops comments,
/// escapes and folds from inside an address, so its own reading cannot show it was well formed.
fn received_author(value: &str) -> Option<String> {
    let value = value
        .trim_end_matches(['\r', '\n'])
        .replace("\r\n", "\n")
        .replace("\n ", " ")
        .replace("\n\t", "\t");
    if value.contains(['\r', '\n', '\0']) {
        return None;
    }
    let mut outside = String::new();
    let mut angle = None;
    let mut rest = value.as_str();
    while let Some(c) = rest.chars().next() {
        let word_start = outside.is_empty() || outside.ends_with([' ', '\t']);
        let len = match c {
            '"' => quoted_len(rest)?,
            '(' => {
                rest = &rest[comment_len(rest)?..];
                outside.push(' ');
                continue;
            }
            '<' if angle.is_none() => {
                let inner = &rest[1..];
                let start = inner.len() - inner.trim_start_matches([' ', '\t']).len();
                let quoted = match inner[start..].starts_with('"') {
                    true => start + quoted_len(&inner[start..])?,
                    false => 0,
                };
                let end = quoted + inner[quoted..].find('>')?;
                angle = Some(&inner[..end]);
                outside.clear();
                rest = &inner[end + 1..];
                continue;
            }
            '<' | '>' | ',' | ';' | ':' | '\\' => return None,
            '=' if word_start => encoded_word_len(rest).unwrap_or(1),
            _ => c.len_utf8(),
        };
        outside.push_str(&rest[..len]);
        rest = &rest[len..];
    }
    let outside = outside.trim_matches([' ', '\t']);
    match angle {
        Some(addr) if outside.is_empty() => Some(bare_addr(addr).to_string()),
        Some(_) => None,
        None => Some(outside.to_string()),
    }
}

/// The inside of `<...>` without the spaces and comments around the address. Anything between
/// the two ends is left as it is, for `well_formed` to refuse.
fn bare_addr(inner: &str) -> &str {
    let skip = |mut s: &str| -> Option<usize> {
        let total = s.len();
        loop {
            s = s.trim_start_matches([' ', '\t']);
            if !s.starts_with('(') {
                return Some(total - s.len());
            }
            s = &s[comment_len(s)?..];
        }
    };
    let Some(start) = skip(inner) else {
        return inner;
    };
    let body = &inner[start..];
    let len = match body.starts_with('"') {
        true => quoted_len(body).unwrap_or(0),
        false => 0,
    };
    let end = len
        + body[len..]
            .find([' ', '\t', '('])
            .unwrap_or(body.len() - len);
    match skip(&body[end..]) {
        Some(n) if end + n == body.len() => &body[..end],
        _ => inner.trim_matches([' ', '\t']),
    }
}

/// Length of the quoted string `s` starts with, quotes included.
fn quoted_len(s: &str) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// Length of the comment `s` starts with, nested ones included.
fn comment_len(s: &str) -> Option<usize> {
    let (mut depth, mut escaped) = (0, false);
    for (i, c) in s.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '(' => depth += 1,
            ')' if depth == 1 => return Some(i + 1),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Length of the `=?charset?encoding?text?=` `s` starts with. Senders leave commas in the text.
/// A word is 75 characters at most, which also bounds the scan.
fn encoded_word_len(s: &str) -> Option<usize> {
    let end = s
        .char_indices()
        .enumerate()
        .find(|(n, (_, c))| *n == 75 || matches!(c, ' ' | '\t'))
        .map_or(s.len(), |(_, (i, _))| i);
    let mut parts = s[..end].strip_prefix("=?")?.splitn(3, '?');
    let (charset, encoding, text) = (parts.next()?, parts.next()?, parts.next()?);
    let end = text.find("?=")?;
    Some(2 + charset.len() + 1 + encoding.len() + 1 + end + 2)
}

/// One @ outside quotes, a local part, and a plain domain. The Kelvin sign and its like, which
/// lowercase into ASCII, are refused: they could pass for the address a rule names. So is a
/// quoted @, since the allow rules may read the domain after the first one.
fn well_formed(addr: &str) -> bool {
    let letter = |c: char| {
        c.is_ascii_alphanumeric()
            || (!c.is_ascii() && c.is_alphanumeric() && !c.to_lowercase().any(|l| l.is_ascii()))
    };
    let (local_ok, domain) = match quoted_local(addr) {
        Some((local, tail)) => (
            local.len() > 2 && !local.contains(|c: char| c == '@' || c.is_control()),
            &tail[1..],
        ),
        None => match addr.split_once('@') {
            Some((local, domain)) => (
                !local.is_empty()
                    && local
                        .chars()
                        .all(|c| letter(c) || ".!#$%&'*+-/=?^_`{|}~".contains(c)),
                domain,
            ),
            None => return false,
        },
    };
    local_ok
        && domain
            .split('.')
            .all(|label| !label.is_empty() && label.chars().all(|c| letter(c) || "-_".contains(c)))
}

/// Splits `"..."@domain` after the closing quote, if it has no other unescaped quote.
fn quoted_local(addr: &str) -> Option<(&str, &str)> {
    let rest = addr.strip_prefix('"')?;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => {
                let (local, tail) = addr.split_at(i + 2);
                return (tail.starts_with('@') && !tail.contains('"')).then_some((local, tail));
            }
            _ => {}
        }
    }
    None
}

/// An `[IPv6:...]` domain, lowercased. One with a dotted tail is left out: a rule can name that.
fn ipv6_literal(domain: &str) -> bool {
    domain
        .strip_prefix("[ipv6:")
        .and_then(|d| d.strip_suffix(']'))
        .is_some_and(|ip| !ip.contains('.') && ip.parse::<Ipv6Addr>().is_ok())
}

/// An author as the block rules should see it: mail.receive_blocked splits on commas and skips
/// one with no local part, a stray quote could pass the next authors off as quoted text, and a
/// stray `>` or root dot hides a domain. A domain with anything else odd in it is kept, and each
/// clean run of it is listed as one more author. No address rule can hold a `'`. None once the
/// listed runs outgrow `budget`.
fn rule_form(addr: &str, budget: &mut usize) -> Option<String> {
    let (local, rest) = quoted_local(addr).unwrap_or(("", addr));
    let rest = rest.replace('"', "'");
    let mut out = local.to_string();
    let mut runs = String::new();
    for (i, part) in rest.split(',').map(|p| p.trim_matches(' ')).enumerate() {
        if i > 0 {
            out.push(',');
        }
        if part.starts_with('@') && (i > 0 || local.is_empty()) {
            out.push('\'');
        }
        let mut before = "";
        for (j, piece) in part.split('@').enumerate() {
            if j == 0 {
                out.push_str(piece);
                before = piece;
                continue;
            }
            let domain = piece.trim_end_matches(['>', '.', ' ']);
            out.push('@');
            out.push_str(domain);
            let odd = |c: char| !(c.is_alphanumeric() || "-_.".contains(c));
            if domain.contains(odd) && !ipv6_literal(domain) {
                // A rule's local part is 64 long at most; a longer one would be repeated per run.
                let name = if (1..=64).contains(&before.len()) {
                    before
                } else {
                    "'"
                };
                for run in domain.split(odd).map(|r| r.trim_matches('.')) {
                    if !run.is_empty() {
                        *budget = budget.checked_sub(name.len() + run.len() + 2)?;
                        runs.push(',');
                        runs.push_str(name);
                        runs.push('@');
                        runs.push_str(run);
                    }
                }
            }
            before = domain;
        }
    }
    out.push_str(&runs);
    Some(out)
}

/// Every From: author, comma-joined so a block rule can match any of them, and
/// whether a passing DKIM signature aligns with a sole author. Any failure reads
/// as unaligned, so an allow rule never trusts it. None when the header is too odd to list.
async fn header_from(message: &Message) -> Option<(Option<String>, bool)> {
    let raw = reassemble(message);
    let Some(parsed) = AuthenticatedMessage::parse(raw.as_bytes()) else {
        return Some((None, false));
    };
    let mut budget = MAX_SYNTHETIC;
    let mut authors = Vec::new();
    for a in parsed.from_addresses() {
        let a = a.to_ascii_lowercase();
        if !a.is_empty() {
            authors.push(rule_form(&a, &mut budget)?);
        }
    }
    authors.dedup();
    if authors.is_empty() {
        return Some((None, false));
    }
    let joined = authors.join(",");
    if !sole_author(message, &parsed) {
        return Some((Some(joined), false));
    }
    let from = joined;
    let Some(auth) = authenticator() else {
        return Some((Some(from), false));
    };
    let dkim = match tokio::time::timeout(SPF_TIMEOUT, auth.verify_dkim(&parsed)).await {
        Ok(out) => out.iter().any(|o| {
            o.result() == &DkimResult::Pass && o.signature().is_some_and(|s| aligned(&s.d, &from))
        }),
        Err(_) => {
            warn!("dkim check timed out");
            false
        }
    };
    Some((Some(from), dkim))
}

/// `header_from` on a blocking thread: parsing and body hashing never yield.
async fn header_from_blocking(
    message: Message,
) -> Result<(Message, Option<(Option<String>, bool)>), tokio::task::JoinError> {
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let from = handle.block_on(header_from(&message));
        (message, from)
    })
    .await
}

fn accept() -> Json<Value> {
    Json(json!({ "action": "accept" }))
}

fn discard() -> Json<Value> {
    Json(json!({ "action": "discard" }))
}

fn reject(status: u16, message: &str) -> Json<Value> {
    Json(json!({
        "action": "reject",
        "response": { "status": status, "message": message }
    }))
}

/// The 550 this service hands back names the domain the message was actually
/// addressed to. herbmail-api hard-coded `herbmail.com`; mail is shared across
/// domains, so a wrong name in the bounce would mislead the sending MTA.
fn no_such_user(recipients: &[&str]) -> String {
    match recipients
        .iter()
        .find_map(|r| r.rsplit_once('@'))
        .map(|(_, domain)| domain.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
    {
        Some(domain) => format!("no such user at {domain}"),
        None => "no such user".to_string(),
    }
}

/// Constant-time comparison so the hook secret cannot be probed by timing.
/// `==` on `&str` short-circuits at the first differing byte, which leaks the
/// length of the matching prefix one request at a time.
pub(super) fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn bearer_authorized(headers: &HeaderMap) -> Option<bool> {
    let secret = std::env::var("STALWART_HOOK_SECRET").ok()?;
    if secret.is_empty() {
        return None;
    }
    let expected = format!("Bearer {secret}");
    Some(
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map(|v| ct_eq(v, &expected))
            .unwrap_or(false),
    )
}

fn subject_of(message: &Message) -> Option<String> {
    message
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("subject"))
        .map(|(_, value)| value.trim().to_string())
}

async fn stalwart_hook(Json(req): Json<HookRequest>) -> Result<Json<Value>, StatusCode> {
    if req.context.stage != "data" {
        return Ok(accept());
    }

    let (Some(envelope), Some(message)) = (req.envelope, req.message) else {
        warn!("data-stage hook without envelope/message");
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    };
    if from_too_large(&message) {
        warn!("refused a message with an oversized From header");
        return Ok(reject(552, "From header too large"));
    }

    let supabase_url = std::env::var("SUPABASE_URL").map_err(|_| {
        warn!("SUPABASE_URL not configured");
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let service_key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").map_err(|_| {
        warn!("SUPABASE_SERVICE_ROLE_KEY not configured");
        StatusCode::SERVICE_UNAVAILABLE
    })?;

    let recipients: Vec<&str> = envelope.to.iter().map(|a| a.address.as_str()).collect();
    let verified = sender_verified(req.context.client.as_ref(), &envelope.from.address).await;
    let (message, from) = header_from_blocking(message).await.map_err(|e| {
        warn!(error = %e, "reading the From header failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let Some((from_header, dkim_aligned)) = from else {
        return Ok(reject(550, "malformed From header"));
    };
    let payload = json!({
        "p_from": envelope.from.address,
        "p_recipients": recipients,
        "p_subject": subject_of(&message),
        "p_body": message.contents,
        "p_headers": message.headers,
        "p_sender_verified": verified,
        "p_header_from": from_header,
        "p_dkim_aligned": dkim_aligned,
    });

    let result = http_client()
        .post(format!("{supabase_url}/rest/v1/rpc/stalwart_ingest"))
        .header("apikey", &service_key)
        .bearer_auth(&service_key)
        .json(&payload)
        .send()
        .await
        .and_then(|r| r.error_for_status());

    let response = match result {
        Ok(r) => r,
        Err(e) => {
            warn!(error = %e, "stalwart_ingest rpc failed");
            return Err(StatusCode::BAD_GATEWAY);
        }
    };

    let verdict: Value = response.json().await.map_err(|e| {
        warn!(error = %e, "stalwart_ingest rpc returned invalid json");
        StatusCode::BAD_GATEWAY
    })?;

    let accepted = verdict
        .get("accepted")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let rejected = verdict
        .get("rejected")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);

    info!(accepted, rejected, "stalwart hook ingested message");

    if accepted > 0 {
        Ok(discard())
    } else {
        Ok(reject(550, &no_such_user(&recipients)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn data_stage_body() -> String {
        serde_json::json!({
            "context": { "stage": "data" },
            "envelope": {
                "from": { "address": "someone@example.com" },
                "to": [{ "address": "h0lybyte@herbmail.com" }]
            },
            "message": {
                "headers": [["Subject", "hello"]],
                "contents": "Subject: hello\r\n\r\nhi",
                "size": 24
            }
        })
        .to_string()
    }

    #[tokio::test]
    async fn a_sender_without_a_checkable_session_stays_unverified() {
        let client = |ip: &str| Client {
            ip: ip.into(),
            helo: Some("mx.example.org".into()),
        };
        assert!(!sender_verified(None, "a@example.org").await);
        assert!(!sender_verified(Some(&client("not-an-ip")), "a@example.org").await);
        assert!(!sender_verified(Some(&client("192.0.2.1")), "").await);
    }

    #[test]
    fn the_hook_request_carries_the_client_ip_and_helo() {
        let req: HookRequest = serde_json::from_str(
            r#"{"context":{"stage":"data","client":{"ip":"192.0.2.1","port":25,"ptr":null,"helo":"mx.example.org","activeConnections":1}}}"#,
        )
        .unwrap();
        let client = req.context.client.unwrap();
        assert_eq!(
            (client.ip.as_str(), client.helo.as_deref()),
            ("192.0.2.1", Some("mx.example.org"))
        );
    }

    #[test]
    fn dkim_aligns_only_on_the_signing_domain_or_below() {
        assert!(aligned("example.org", "a@example.org"));
        assert!(aligned("Example.org", "a@mail.example.org"));
        assert!(!aligned("example.org", "a@badexample.org"));
        assert!(!aligned("mail.example.org", "a@example.org"));
        assert!(!aligned("", "a@example.org"));
        assert!(!aligned("example.org", "example.org"));
    }

    #[tokio::test]
    async fn the_from_header_is_read_from_the_reassembled_message() {
        let message = Message {
            headers: vec![
                ("From".into(), " Someone <Someone@Example.org>\r\n".into()),
                ("Subject".into(), " hi".into()),
            ],
            contents: "body\r\n".into(),
        };
        let raw = reassemble(&message);
        assert!(raw.starts_with("From: Someone <Someone@Example.org>\r\nSubject: hi\r\n\r\nbody"));
        let (from, aligned) = header_from(&message).await.unwrap();
        assert_eq!(from.as_deref(), Some("someone@example.org"));
        assert!(!aligned);
    }

    #[test]
    fn a_second_from_header_is_never_the_signed_author() {
        let message = |froms: &[&str]| Message {
            headers: froms
                .iter()
                .map(|f| ("From".to_string(), format!(" {f}")))
                .chain([("Subject".to_string(), " hi".to_string())])
                .collect(),
            contents: "body\r\n".into(),
        };
        let author = |m: &Message| {
            let raw = reassemble(m);
            let parsed = AuthenticatedMessage::parse(raw.as_bytes()).unwrap();
            sole_author(m, &parsed)
        };
        assert!(author(&message(&["friend@gmail.com"])));
        assert!(!author(&message(&[
            "friend@gmail.com",
            "attacker@gmail.com"
        ])));
        assert!(!author(&message(&["friend@gmail.com, attacker@gmail.com"])));
        assert!(!author(&message(&["friend@gmail.com", "not an address"])));
    }

    fn may_align(from: &str) -> bool {
        let message = Message {
            headers: vec![("From".into(), format!(" {from}\r\n"))],
            contents: "body\r\n".into(),
        };
        let raw = reassemble(&message);
        let parsed = AuthenticatedMessage::parse(raw.as_bytes()).unwrap();
        sole_author(&message, &parsed)
    }

    #[test]
    fn an_ordinary_author_may_align() {
        for from in [
            "bob@friend.example",
            "<bob@friend.example>",
            "Bob <bob@friend.example>",
            "Bob<Bob@Friend.Example>",
            "Bob  < bob@friend.example >",
            "\r\n\tBob Long Name\r\n\t<bob@friend.example>",
            "\r\n bob@friend.example",
            r#""Doe, Bob (Sales) <x>: \"B\"" <bob@friend.example>"#,
            r#""bob@friend.example" <bob@friend.example>"#,
            "bob@friend.example <bob@friend.example>",
            "Bob O'Neil [Ops] via Acme Inc. <bob@friend.example>",
            "bob@friend.example (Bob, Sales)",
            "Bob <bob@friend.example (Sales)>",
            "Bob <(a) bob@friend.example (b) (c (d))>",
            r#"<"bob smith"@friend.example (Sales)>"#,
            "Bob <bob@friend.example> (Sales (EU))",
            "=?utf-8?Q?Doe,_Bob:?= =?UTF-8?B?QsO2Yg==?= <bob@friend.example>",
            "Jos\u{e9} \u{1f600}\u{a0}B <bob@friend.example>",
            "<bounce+a=b.example/x_1@mail.friend-1.example>",
            "<b..ob.@friend.example>",
            r#"<"bob smith, jr"@friend.example>"#,
            "<bob@xn--bcher-kva.example>",
            "<bob@xn--fiqs8s>",
            "<bob@B\u{fc}cher.example>",
            "<\u{7528}\u{6237}@\u{4f8b}\u{5b50}.example>",
        ] {
            assert!(may_align(from), "{from:?}");
        }
    }

    #[test]
    fn a_malformed_author_never_aligns() {
        for from in [
            "",
            "Bob",
            "a,@friend.example",
            "<a,@friend.example>",
            "<a@evil.example,b@friend.example>",
            "<a@evil.example@friend.example>",
            "<@friend.example>",
            "<@evil.example:bob@friend.example>",
            r#"<""@friend.example>"#,
            r#"<"a@friend.example@b"@evil.example>"#,
            "<\u{a0}bob@friend.example>",
            "\u{a0}bob@friend.example",
            "<bob@friend.example\u{a0}>",
            "<bob\u{200b}@friend.example>",
            "<bob\u{1}@friend.example>",
            "<bo b@friend.example>",
            "<bo\tb@friend.example>",
            "<bo\r\n b@friend.example>",
            "<bo(x)b@friend.example>",
            "bo(x)b@friend.example",
            r"<bo\b@friend.example>",
            r#"<"bob@friend.example>"#,
            r#"<bo"b"@friend.example>"#,
            "<bob@friend.example>>",
            "<<bob@friend.example>",
            "<bob@friend.example.>",
            "<bob@friend..example>",
            "<bob@[192.0.2.1]>",
            "<bob@friend.example> <a@evil.example>",
            "<bob@friend.example> a@evil.example",
            "a@evil.example, <bob@friend.example>",
            "<bob@friend.example>,",
            "Team: <bob@friend.example>;",
            "<\u{212a}ate@friend.example>",
            "<kate@\u{212a}friend.example>",
        ] {
            assert!(!may_align(from), "{from:?}");
        }
    }

    #[test]
    fn failed_encoded_word_probes_stay_linear() {
        let name = "=()".repeat(100_000);
        let start = std::time::Instant::now();
        let _ = received_author(&format!("{name} <bob@friend.example>"));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    fn from_message(froms: &[(&str, String)]) -> Message {
        Message {
            headers: froms
                .iter()
                .map(|(name, value)| (name.to_string(), value.clone()))
                .collect(),
            contents: "body\r\n".into(),
        }
    }

    #[tokio::test]
    async fn hostile_from_headers_at_the_limit_are_read_quickly() {
        for shape in ["=?a?b?() ", "=()", "a@b,", "<a@b>,", "(", "\"", "=?"] {
            let value = shape.repeat(MAX_FROM / shape.len());
            let message = from_message(&[("From", value)]);
            assert!(!from_too_large(&message), "{shape:?}");
            let start = std::time::Instant::now();
            let _ = header_from_blocking(message).await.unwrap();
            let took = start.elapsed();
            assert!(took < Duration::from_secs(2), "{shape:?} took {took:?}");
        }
    }

    #[test]
    fn the_from_limit_counts_every_header_the_parser_reads_as_from() {
        let half = "a".repeat(MAX_FROM / 2);
        assert!(!from_too_large(&from_message(&[
            ("From", half.clone()),
            ("FROM ", half.clone()),
            ("To", half.clone()),
        ])));
        for name in ["From", "from", "From ", "F\n rom"] {
            let message = from_message(&[
                ("From", half.clone()),
                (name, half.clone()),
                ("From", "a".into()),
            ]);
            assert!(from_too_large(&message), "{name:?}");
        }
        // The premise: mail-auth takes a folded name for From: too.
        let folded = from_message(&[("F\n rom", " a@spam.example".into())]);
        let raw = reassemble(&folded);
        let parsed = AuthenticatedMessage::parse(raw.as_bytes()).unwrap();
        assert_eq!(parsed.from_addresses(), ["a@spam.example"]);
    }

    #[tokio::test]
    async fn many_ipv6_literal_authors_are_accepted() {
        let authors: Vec<String> = (0..700)
            .map(|i| format!("user{i}@[ipv6:2001:db8:1111:2222:3333:4444:5555:{i:04x}]"))
            .collect();
        let header: Vec<String> = authors.iter().map(|a| format!("<{a}>")).collect();
        let message = from_message(&[("From", format!(" {}", header.join(", ")))]);
        assert!(!from_too_large(&message));
        let (from, aligned) = header_from(&message).await.unwrap();
        assert_eq!(from, Some(authors.join(",")));
        assert!(!aligned);
    }

    #[test]
    fn only_a_real_ipv6_literal_is_kept_whole() {
        for (author, joined) in [
            ("a@[ipv6:2001:db8::1]", "a@[ipv6:2001:db8::1]"),
            (
                "a@[ipv6:spam.example]",
                "a@[ipv6:spam.example],a@ipv6,a@spam.example",
            ),
            (
                "a@[ipv6:::ffff:192.0.2.10]",
                "a@[ipv6:::ffff:192.0.2.10],a@ipv6,a@ffff,a@192.0.2.10",
            ),
            ("a@[192.0.2.10]", "a@[192.0.2.10],a@192.0.2.10"),
        ] {
            let mut budget = MAX_SYNTHETIC;
            assert_eq!(rule_form(author, &mut budget).as_deref(), Some(joined));
        }
    }

    #[tokio::test]
    async fn synthetic_authors_cannot_amplify_a_header() {
        let header = format!(" <{}@{}>", "a".repeat(64), "x!".repeat(100_000));
        let message = Message {
            headers: vec![("From".into(), header)],
            contents: "body\r\n".into(),
        };
        assert!(header_from(&message).await.is_none());
    }

    #[tokio::test]
    async fn a_stray_bracket_or_root_dot_cannot_hide_a_blocked_domain() {
        for (header, joined) in [
            ("<a@spam.example>>", "a@spam.example"),
            ("a@spam.example>", "a@spam.example"),
            ("<a@spam.example.>", "a@spam.example"),
            ("a@spam.example.", "a@spam.example"),
            ("<a@spam.example.@x.example>", "a@spam.example@x.example"),
            ("<a@spam.example x>", "a@spam.example x,a@spam.example,a@x"),
            (
                "<a@spam.example\u{a0}>",
                "a@spam.example\u{a0},a@spam.example",
            ),
            ("<a@<spam.example>", "a@<spam.example,a@spam.example"),
            (
                r#"<"a,b"@spam.example x>"#,
                r#""a,b"@spam.example x,'@spam.example,'@x"#,
            ),
            (
                "<a@spam.example.,b@x.example>",
                "a@spam.example,b@x.example",
            ),
            (
                r#""@spam.example, <"@spam.example>"#,
                r#""@spam.example, <"@spam.example"#,
            ),
        ] {
            let message = Message {
                headers: vec![("From".into(), format!(" {header}"))],
                contents: "body\r\n".into(),
            };
            let (from, aligned) = header_from(&message).await.unwrap();
            assert_eq!(from.as_deref(), Some(joined), "{header}");
            assert!(!aligned);
        }
    }

    #[tokio::test]
    async fn every_from_author_reaches_the_block_rules() {
        let message = Message {
            headers: vec![
                ("From".into(), " Friend@Gmail.com, boss@spam.example".into()),
                ("From".into(), " other@spam2.example".into()),
                ("Subject".into(), " hi".into()),
            ],
            contents: "body\r\n".into(),
        };
        let (from, aligned) = header_from(&message).await.unwrap();
        assert_eq!(
            from.as_deref(),
            Some("friend@gmail.com,boss@spam.example,other@spam2.example")
        );
        assert!(!aligned);
    }

    #[tokio::test]
    async fn a_quoted_local_part_keeps_its_quotes() {
        let message = Message {
            headers: vec![(
                "From".into(),
                r#" T <"Bob@spam.example,team"@clean.example>, "sales@east"@spam.example"#.into(),
            )],
            contents: "body\r\n".into(),
        };
        let (from, _) = header_from(&message).await.unwrap();
        assert_eq!(
            from.as_deref(),
            Some(r#""bob@spam.example,team"@clean.example,"sales@east"@spam.example"#)
        );
    }

    #[tokio::test]
    async fn a_stray_quote_cannot_hide_the_next_author() {
        for (header, joined) in [
            (
                r#"<"@x.example>, b@spam.example, <"@d.example>"#,
                "'@x.example,b@spam.example,'@d.example",
            ),
            (
                r#"<"a@x.example>, b@spam.example, <c"@d.example>"#,
                "'a@x.example,b@spam.example,c'@d.example",
            ),
        ] {
            let message = Message {
                headers: vec![("From".into(), format!(" {header}"))],
                contents: "body\r\n".into(),
            };
            assert_eq!(
                header_from(&message).await.unwrap().0.as_deref(),
                Some(joined)
            );
        }
    }

    #[tokio::test]
    async fn a_comma_cannot_leave_an_author_without_a_local_part() {
        for (header, joined) in [
            ("a,@spam.example", "'@spam.example"),
            ("<a,@spam.example>", "a,'@spam.example"),
            ("<a, @spam.example>", "a,'@spam.example"),
            ("<,@spam.example>", ",'@spam.example"),
            ("a(,)@spam.example", "'@spam.example"),
            (
                r#"<"a"@x.example,@spam.example>"#,
                r#""a"@x.example,'@spam.example"#,
            ),
            ("<a@x.example,b@spam.example>", "a@x.example,b@spam.example"),
            (r#"<"a,"@spam.example>"#, r#""a,"@spam.example"#),
        ] {
            let message = Message {
                headers: vec![("From".into(), format!(" {header}"))],
                contents: "body\r\n".into(),
            };
            assert_eq!(
                header_from(&message).await.unwrap().0.as_deref(),
                Some(joined),
                "{header}"
            );
        }
    }

    #[test]
    fn only_a_whole_quoted_local_part_is_split_off() {
        for ok in [
            r#""a,b"@x.example"#,
            r#""a\",b"@x.example"#,
            r#""a\\"@x.example"#,
        ] {
            assert!(quoted_local(ok).is_some(), "{ok}");
        }
        for bad in [
            r#""@x.example"#,
            r#""a\"@x.example"#,
            r#"a"b"@x.example"#,
            r#""a"b@x.example"#,
            r#""a"@x".example"#,
            "a@x.example",
        ] {
            assert!(quoted_local(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn ct_eq_matches_and_rejects() {
        assert!(ct_eq("Bearer hunter2", "Bearer hunter2"));
        assert!(!ct_eq("Bearer hunter2", "Bearer hunter3"));
        // A shared prefix must not read as a match; that is the whole point.
        assert!(!ct_eq("Bearer hunter", "Bearer hunter2"));
        assert!(!ct_eq("", "Bearer hunter2"));
        assert!(ct_eq("", ""));
    }

    #[test]
    #[serial_test::serial]
    fn bearer_authorized_distinguishes_unset_from_wrong() {
        unsafe { std::env::remove_var("STALWART_HOOK_SECRET") };
        let mut headers = HeaderMap::new();
        // Unset -> None, which the middleware turns into 503 rather than 401:
        // a misconfigured service must not read as a failed credential.
        assert_eq!(bearer_authorized(&headers), None);

        unsafe { std::env::set_var("STALWART_HOOK_SECRET", "hunter2") };
        assert_eq!(bearer_authorized(&headers), Some(false));

        headers.insert(header::AUTHORIZATION, "Bearer wrong".parse().unwrap());
        assert_eq!(bearer_authorized(&headers), Some(false));

        headers.insert(header::AUTHORIZATION, "Bearer hunter2".parse().unwrap());
        assert_eq!(bearer_authorized(&headers), Some(true));

        unsafe { std::env::remove_var("STALWART_HOOK_SECRET") };
    }

    #[test]
    fn the_bounce_names_the_domain_the_message_was_addressed_to() {
        assert_eq!(
            no_such_user(&["h0lybyte@HerbMail.com"]),
            "no such user at herbmail.com"
        );
        assert_eq!(
            no_such_user(&["someone@kbve.com", "other@herbmail.com"]),
            "no such user at kbve.com"
        );
    }

    #[test]
    fn an_address_without_a_domain_falls_back_to_the_bare_bounce() {
        assert_eq!(no_such_user(&[]), "no such user");
        assert_eq!(no_such_user(&["postmaster"]), "no such user");
        assert_eq!(no_such_user(&["postmaster@"]), "no such user");
    }

    fn request(auth: Option<&str>, body: String) -> axum::http::Request<Body> {
        let mut builder = axum::http::Request::builder()
            .method("POST")
            .uri("/hooks/stalwart")
            .header("content-type", "application/json");
        if let Some(auth) = auth {
            builder = builder.header("authorization", auth);
        }
        builder.body(Body::from(body)).unwrap()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn rejects_without_secret_configured() {
        std::env::remove_var("STALWART_HOOK_SECRET");
        let response = router()
            .oneshot(request(None, data_stage_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn rejects_bad_bearer() {
        std::env::set_var("STALWART_HOOK_SECRET", "right-secret");
        let response = router()
            .oneshot(request(Some("Bearer wrong-secret"), data_stage_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        std::env::remove_var("STALWART_HOOK_SECRET");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn a_padded_from_header_is_refused() {
        std::env::set_var("STALWART_HOOK_SECRET", "s3cret");
        let mut body: Value = serde_json::from_str(&data_stage_body()).unwrap();
        body["message"]["headers"] = json!([
            ["From", " boss@spam.example"],
            ["From", format!(" ({}) a@x.example", "x".repeat(MAX_FROM))],
        ]);
        let response = router()
            .oneshot(request(Some("Bearer s3cret"), body.to_string()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["action"], "reject");
        assert_eq!(value["response"]["status"], 552);
        std::env::remove_var("STALWART_HOOK_SECRET");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn accepts_non_data_stage() {
        std::env::set_var("STALWART_HOOK_SECRET", "s3cret");
        let body = serde_json::json!({ "context": { "stage": "rcpt" } }).to_string();
        let response = router()
            .oneshot(request(Some("Bearer s3cret"), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["action"], "accept");
        std::env::remove_var("STALWART_HOOK_SECRET");
    }
}
