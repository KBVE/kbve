//! `/referral/{handle}[/{slug}]` resolve `@handle`, hash the visitor's IP and
//! subnet with HMAC-SHA256, record the click and 302 to the target. The
//! `/api/v1/referral/me/*` routes manage the caller's own targets; the user id
//! comes from the token, never the body or path.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, KeyInit, Mac};
use jedi::client_ip::extract_client_ip;
use jedi::state::kv::KvCache;
use kbve::referral::{RecordClickInput, ReferralClient, ReferralError};
use serde::Deserialize;
use serde_json::json;
use sha2::Sha256;
use uuid::Uuid;

use crate::auth::{resolve_reader, resolve_user};
use crate::state::AppState;

type AppStateRef = Arc<AppState>;
type HmacSha256 = Hmac<Sha256>;

const SITE_DEFAULT_URL: &str = "https://store.steampowered.com/app/2238370/RareIcon/";

pub fn hmac_sha256(secret: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// IPv4 to /24, IPv6 to /48, in a canonical text form so the hash is stable
/// across writes.
pub fn subnet_prefix(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            format!("{}.{}.{}.0/24", octets[0], octets[1], octets[2])
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            format!("{:x}:{:x}:{:x}::/48", segs[0], segs[1], segs[2])
        }
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|h| h.to_str().ok())
}

const BOT_UA_TOKENS: &[&str] = &[
    "bot",
    "crawl",
    "spider",
    "scrape",
    "preview",
    "fetch",
    "facebookexternalhit",
    "meta-externalagent",
    "discordbot",
    "slackbot",
    "slack-imgproxy",
    "telegrambot",
    "whatsapp",
    "skypeuripreview",
    "vkshare",
    "pinterest",
    "linkedinbot",
    "twitterbot",
    "x-clientuseragent",
    "redditbot",
    "googlebot",
    "applebot",
    "bingbot",
    "duckduckbot",
    "baiduspider",
    "yandexbot",
    "embedly",
    "iframely",
    "go-http-client",
    "python-requests",
    "curl/",
    "wget/",
    "httpx",
    "node-fetch",
    "okhttp",
];

pub fn is_likely_bot(user_agent: Option<&str>) -> bool {
    match user_agent {
        None => true,
        Some(ua) => {
            let lower = ua.to_ascii_lowercase();
            BOT_UA_TOKENS.iter().any(|token| lower.contains(token))
        }
    }
}

/// Only a top-level navigation is a visitor following a link. An `<img>` or
/// `<iframe>` on a page someone else opens, or a `fetch` from it, would
/// otherwise click the link once for every reader. Browsers without
/// `Sec-Fetch-*` still get the redirect, they just go uncounted.
pub fn is_navigation(headers: &HeaderMap) -> bool {
    let mode = header_str(headers, "sec-fetch-mode");
    let dest = header_str(headers, "sec-fetch-dest");
    mode == Some("navigate") && matches!(dest, None | Some("document"))
}

pub const CLICK_WINDOW: Duration = Duration::from_secs(60);
const LOCAL_SLOTS: usize = 8192;

/// Where a click came from, as Valkey keys that hold no address: the address
/// (IPv6 by /64, the block one subscriber is usually handed) and its /24 or /48.
pub struct ClickSource {
    address: String,
    block: String,
}

impl ClickSource {
    pub fn new(secret: &[u8], ip: IpAddr) -> Self {
        let ip = ip.to_canonical();
        let address = match ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        };
        Self {
            address: slot_hash(secret, &address),
            block: slot_hash(secret, &subnet_prefix(ip)),
        }
    }
}

fn slot_hash(secret: &[u8], text: &str) -> String {
    hmac_sha256(secret, text.as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Clicks recorded per window: per address, per source block for each
/// referrer so one block cannot spend a referrer's whole budget, and per
/// referrer. The headers that make a click countable are the client's own to
/// set. Counted in Valkey when it answers, in this process otherwise.
pub struct ClickLimits {
    per_address: u64,
    per_block: u64,
    per_referrer: u64,
    local: Mutex<LocalCounts>,
}

impl Default for ClickLimits {
    fn default() -> Self {
        Self::new(5, 20, 1000)
    }
}

impl ClickLimits {
    pub fn new(per_address: u64, per_block: u64, per_referrer: u64) -> Self {
        Self {
            per_address,
            per_block,
            per_referrer,
            local: Mutex::new(LocalCounts::new(LOCAL_SLOTS)),
        }
    }

    /// `REFERRAL_CLICKS_PER_IP_MINUTE` (5), `REFERRAL_CLICKS_PER_BLOCK_MINUTE`
    /// (20) and `REFERRAL_CLICKS_PER_REFERRER_MINUTE` (1000).
    pub fn from_env() -> Self {
        let defaults = Self::default();
        let per_minute = |name: &str, default: u64| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|v| *v > 0)
                .unwrap_or(default)
        };
        Self::new(
            per_minute("REFERRAL_CLICKS_PER_IP_MINUTE", defaults.per_address),
            per_minute("REFERRAL_CLICKS_PER_BLOCK_MINUTE", defaults.per_block),
            per_minute("REFERRAL_CLICKS_PER_REFERRER_MINUTE", defaults.per_referrer),
        )
    }

    /// A click refused by one limit spends nothing from the next.
    pub async fn admit(&self, kv: Option<&KvCache>, source: &ClickSource, referrer: Uuid) -> bool {
        let now = Instant::now();
        self.count(
            kv,
            &format!("referral:click:ip:{}", source.address),
            self.per_address,
            now,
        )
        .await
            && self
                .count(
                    kv,
                    &format!("referral:click:block:{referrer}:{}", source.block),
                    self.per_block,
                    now,
                )
                .await
            && self
                .count(
                    kv,
                    &format!("referral:click:referrer:{referrer}"),
                    self.per_referrer,
                    now,
                )
                .await
    }

    async fn count(&self, kv: Option<&KvCache>, slot: &str, max: u64, now: Instant) -> bool {
        if let Some(kv) = kv
            && let Some(n) = kv.check_rate(slot, CLICK_WINDOW.as_secs()).await
        {
            if n > max {
                kv.rate_ttl(slot, CLICK_WINDOW.as_secs()).await;
            }
            return n <= max;
        }
        self.local
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .hit(slot, max, now)
    }
}

/// Fixed-window counters capped at `cap` slots, oldest window evicted first;
/// `order` holds each live slot's window start in the order they opened.
struct LocalCounts {
    cap: usize,
    hits: HashMap<String, (Instant, u64)>,
    order: VecDeque<(String, Instant)>,
}

impl LocalCounts {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            hits: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn hit(&mut self, slot: &str, max: u64, now: Instant) -> bool {
        while self
            .order
            .front()
            .is_some_and(|(_, start)| now.saturating_duration_since(*start) >= CLICK_WINDOW)
        {
            self.evict_front();
        }
        if let Some((start, n)) = self.hits.get_mut(slot) {
            if now.saturating_duration_since(*start) >= CLICK_WINDOW {
                *start = now;
                *n = 0;
                self.order.push_back((slot.to_owned(), now));
            }
            *n += 1;
            return *n <= max;
        }
        while self.hits.len() >= self.cap && !self.order.is_empty() {
            self.evict_front();
        }
        self.hits.insert(slot.to_owned(), (now, 1));
        self.order.push_back((slot.to_owned(), now));
        max >= 1
    }

    /// A front entry whose slot has since reopened is stale and only dropped.
    fn evict_front(&mut self) {
        if let Some((slot, opened)) = self.order.pop_front()
            && self
                .hits
                .get(&slot)
                .is_some_and(|(start, _)| *start == opened)
        {
            self.hits.remove(&slot);
        }
    }
}

pub async fn redirect_default(
    State(state): State<AppStateRef>,
    Path(handle): Path<String>,
    headers: HeaderMap,
) -> Response {
    handle_referral(&state, headers, handle, None).await
}

pub async fn redirect_slug(
    State(state): State<AppStateRef>,
    Path((handle, slug)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    handle_referral(&state, headers, handle, Some(slug)).await
}

async fn handle_referral(
    state: &AppState,
    headers: HeaderMap,
    handle: String,
    slug: Option<String>,
) -> Response {
    let Some(secret) = state.referral_secret.as_deref() else {
        return service_unavailable("REFERRAL_HASH_SECRET unset");
    };
    let Some(referral) = &state.referral else {
        return service_unavailable("referral client uninitialized");
    };
    let Some(profile) = &state.handles else {
        return service_unavailable("profile service uninitialized");
    };

    let normalized_handle = handle.trim_start_matches('@').trim().to_lowercase();
    if normalized_handle.is_empty() {
        return not_found("handle is required");
    }

    let user_id_str = match profile.get_id_by_username(&normalized_handle).await {
        Ok(Some(id)) => id,
        Ok(None) => return not_found("handle not found"),
        Err(e) => {
            tracing::warn!(handle = %normalized_handle, error = %e, "handle lookup failed");
            return server_error("handle lookup failed");
        }
    };

    let referrer_id = match Uuid::parse_str(&user_id_str) {
        Ok(id) => id,
        Err(_) => return server_error("handle resolved to invalid UUID"),
    };

    let target_slug_input = slug
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    let resolved = match referral
        .resolve_user_target(referrer_id, target_slug_input.as_deref())
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            tracing::info!(
                handle = %normalized_handle,
                "no user_target opt-in — redirecting to site default"
            );
            return redirect_to(SITE_DEFAULT_URL);
        }
        Err(e) => {
            tracing::warn!(error = %e, "resolve_user_target failed");
            return server_error("resolve_user_target failed");
        }
    };

    let user_agent = header_str(&headers, header::USER_AGENT.as_str());
    if is_likely_bot(user_agent) {
        tracing::info!(
            handle = %normalized_handle,
            target = %resolved.slug,
            ua = %user_agent.unwrap_or("<none>"),
            "bot UA detected — redirecting without recording click"
        );
        return redirect_to(&resolved.url);
    }

    if !is_navigation(&headers) {
        return redirect_to(&resolved.url);
    }

    let Some(client_ip) = extract_client_ip(&headers) else {
        tracing::warn!(
            handle = %normalized_handle,
            target = %resolved.slug,
            "no client IP header — redirecting without recording click"
        );
        return redirect_to(&resolved.url);
    };

    let source = ClickSource::new(secret, client_ip);
    if !state
        .click_limits
        .admit(state.kv.as_deref(), &source, referrer_id)
        .await
    {
        tracing::info!(
            handle = %normalized_handle,
            target = %resolved.slug,
            "click over its rate limit — redirecting without recording click"
        );
        return redirect_to(&resolved.url);
    }

    let input = RecordClickInput {
        referrer_id,
        target_slug: resolved.slug.clone(),
        ip_hash: hmac_sha256(secret, client_ip.to_string().as_bytes()),
        subnet_hash: hmac_sha256(secret, subnet_prefix(client_ip).as_bytes()),
        user_agent: user_agent.map(String::from),
        referer: header_str(&headers, header::REFERER.as_str()).map(String::from),
        accept_lang: header_str(&headers, header::ACCEPT_LANGUAGE.as_str()).map(String::from),
    };

    match referral.record_click(&input).await {
        Ok(outcome) => redirect_to(&outcome.target_url),
        Err(ReferralError::TargetNotFound) => not_found("target inactive"),
        Err(ReferralError::TargetNotEnabled) => not_found("target not enabled for handle"),
        Err(ReferralError::InvalidArgument(msg)) => {
            tracing::warn!(error = %msg, "record_click invalid arg");
            bad_request("invalid arguments")
        }
        Err(e) => {
            tracing::error!(error = %e, "record_click failed");
            // A transient DB failure must not blackhole the link; the click
            // just goes uncredited.
            redirect_to(&resolved.url)
        }
    }
}

pub fn redirect_to(url: &str) -> Response {
    let mut response = Response::new(axum::body::Body::empty());
    *response.status_mut() = StatusCode::FOUND;
    if let Ok(value) = header::HeaderValue::from_str(url) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

fn not_found(msg: &str) -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "error": msg }))).into_response()
}

fn bad_request(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
}

fn service_unavailable(msg: &str) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": msg })),
    )
        .into_response()
}

fn server_error(msg: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": msg })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct EnableBody {
    #[serde(default)]
    pub set_as_default: bool,
}

fn referral_error_response(e: ReferralError) -> Response {
    match e {
        ReferralError::TargetNotFound => not_found("target not found or inactive"),
        ReferralError::TargetNotEnabled => not_found("target not enabled for user"),
        ReferralError::PolicyMissing => server_error("reward policy missing"),
        ReferralError::WalletAccountProvisioning => {
            server_error("wallet account provisioning failed")
        }
        ReferralError::InvalidArgument(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid argument", "detail": msg })),
        )
            .into_response(),
        ReferralError::Pool(msg) => {
            tracing::error!(error = %msg, "referral pool error");
            service_unavailable("referral pool unavailable")
        }
        ReferralError::Db(err) => {
            tracing::error!(error = %err, "referral db error");
            server_error("internal error")
        }
    }
}

#[allow(clippy::result_large_err)]
fn require_referral_client(state: &AppState) -> Result<&ReferralClient, Response> {
    state
        .referral
        .as_ref()
        .ok_or_else(|| service_unavailable("referral client uninitialized"))
}

pub async fn me_list_targets(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let referral = match require_referral_client(&state) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match referral.list_user_targets(user_id).await {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => referral_error_response(e),
    }
}

pub async fn me_stats(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let referral = match require_referral_client(&state) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match referral.get_user_stats(user_id).await {
        Ok(stats) => Json(stats).into_response(),
        Err(e) => referral_error_response(e),
    }
}

pub async fn me_enable_target(
    State(state): State<AppStateRef>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Option<Json<EnableBody>>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let referral = match require_referral_client(&state) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let set_as_default = body.map(|b| b.0.set_as_default).unwrap_or(false);
    match referral.enable_target(user_id, &slug, set_as_default).await {
        Ok(row) => Json(row).into_response(),
        Err(e) => referral_error_response(e),
    }
}

/// The last active default cannot be disabled; that comes back as a 409 so
/// the UI can ask for another default first.
fn disable_db_error_response(msg: &str) -> Option<Response> {
    msg.contains("cannot disable last active default").then(|| {
        (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "no_other_default",
                "detail": "Pick another target as the default before disabling this one.",
            })),
        )
            .into_response()
    })
}

pub async fn me_disable_target(
    State(state): State<AppStateRef>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let referral = match require_referral_client(&state) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match referral.disable_target(user_id, &slug).await {
        Ok(row) => Json(row).into_response(),
        Err(ReferralError::Db(err)) => {
            if let Some(resp) = disable_db_error_response(&err.to_string()) {
                return resp;
            }
            tracing::error!(error = %err, "disable_target db error");
            server_error("internal error")
        }
        Err(e) => referral_error_response(e),
    }
}

pub async fn me_set_default(
    State(state): State<AppStateRef>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let referral = match require_referral_client(&state) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match referral.set_default_target(user_id, &slug).await {
        Ok(row) => Json(row).into_response(),
        Err(e) => referral_error_response(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn crawlers_and_scripts_are_bots_and_browsers_are_not() {
        assert!(is_likely_bot(None));
        for ua in [
            "Mozilla/5.0 (compatible; Googlebot/2.1)",
            "Discordbot/2.0",
            "facebookexternalhit/1.1",
            "curl/8.4.0",
            "python-requests/2.31",
            "Slack-ImgProxy",
            "WhatsApp/2.23",
            "okhttp/4.9",
            "TelegramBot (like TwitterBot)",
        ] {
            assert!(is_likely_bot(Some(ua)), "{ua}");
        }
        for ua in [
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/120 Safari/537.36",
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) Safari/604.1",
        ] {
            assert!(!is_likely_bot(Some(ua)), "{ua}");
        }
    }

    #[test]
    fn only_a_top_level_navigation_counts_as_a_click() {
        assert!(is_navigation(&headers(&[
            ("sec-fetch-mode", "navigate"),
            ("sec-fetch-dest", "document"),
        ])));
        assert!(is_navigation(&headers(&[("sec-fetch-mode", "navigate")])));
        for h in [
            headers(&[("sec-fetch-mode", "no-cors"), ("sec-fetch-dest", "image")]),
            headers(&[("sec-fetch-mode", "navigate"), ("sec-fetch-dest", "iframe")]),
            headers(&[("sec-fetch-mode", "cors"), ("sec-fetch-dest", "empty")]),
            HeaderMap::new(),
        ] {
            assert!(!is_navigation(&h), "{h:?}");
        }
    }

    #[test]
    fn subnets_are_slash_24_and_slash_48() {
        assert_eq!(
            subnet_prefix("203.0.113.77".parse().unwrap()),
            "203.0.113.0/24"
        );
        assert_eq!(
            subnet_prefix("2001:db8:abcd:12::1".parse().unwrap()),
            "2001:db8:abcd::/48"
        );
        assert_eq!(subnet_prefix("::1".parse().unwrap()), "0:0:0::/48");
    }

    #[test]
    fn neighbours_share_a_subnet_hash_but_not_an_ip_hash() {
        let secret = b"s3cret";
        let a: IpAddr = "203.0.113.7".parse().unwrap();
        let b: IpAddr = "203.0.113.8".parse().unwrap();
        assert_ne!(
            hmac_sha256(secret, a.to_string().as_bytes()),
            hmac_sha256(secret, b.to_string().as_bytes())
        );
        assert_eq!(
            hmac_sha256(secret, subnet_prefix(a).as_bytes()),
            hmac_sha256(secret, subnet_prefix(b).as_bytes())
        );
        assert_ne!(
            hmac_sha256(b"other", subnet_prefix(a).as_bytes()),
            hmac_sha256(secret, subnet_prefix(a).as_bytes())
        );
    }

    #[test]
    fn the_hmac_is_rfc_4231_sha256() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn a_redirect_is_a_302_that_is_never_cached() {
        let resp = redirect_to("https://example.com/x");
        assert_eq!(resp.status(), StatusCode::FOUND);
        assert_eq!(resp.headers()[header::LOCATION], "https://example.com/x");
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[test]
    fn disabling_the_last_default_is_a_409() {
        let resp =
            disable_db_error_response("ERROR: cannot disable last active default target").unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        assert!(disable_db_error_response("something else").is_none());
    }

    fn source(ip: &str) -> ClickSource {
        ClickSource::new(b"k", ip.parse().unwrap())
    }

    #[tokio::test]
    async fn one_address_records_only_its_share_of_clicks() {
        let limits = ClickLimits::new(1, 100, 100);
        let referrer = Uuid::new_v4();
        let mut recorded = 0;
        for _ in 0..20 {
            recorded += usize::from(limits.admit(None, &source("203.0.113.9"), referrer).await);
        }
        assert_eq!(recorded, 1);
        assert!(limits.admit(None, &source("203.0.113.10"), referrer).await);
    }

    #[tokio::test]
    async fn one_source_block_cannot_spend_a_referrers_budget() {
        let limits = ClickLimits::new(5, 3, 100);
        let referrer = Uuid::new_v4();
        let mut recorded = 0;
        for i in 0..30 {
            let ip = format!("2001:db8:1:{i:x}::1");
            recorded += usize::from(limits.admit(None, &source(&ip), referrer).await);
        }
        assert_eq!(recorded, 3, "thirty /64s of one /48");
        assert!(limits.admit(None, &source("2001:db8:2::1"), referrer).await);
        assert!(limits.admit(None, &source("198.51.100.7"), referrer).await);
        assert!(
            limits
                .admit(None, &source("2001:db8:1:99::1"), Uuid::new_v4())
                .await
        );
    }

    #[tokio::test]
    async fn a_referrer_records_only_its_share_across_blocks() {
        let limits = ClickLimits::new(100, 100, 3);
        let referrer = Uuid::new_v4();
        let mut recorded = 0;
        for i in 0..20u8 {
            let s = ClickSource::new(b"k", IpAddr::from([198, 51, i, 1]));
            recorded += usize::from(limits.admit(None, &s, referrer).await);
        }
        assert_eq!(recorded, 3);
        assert!(
            limits
                .admit(None, &source("198.51.200.1"), Uuid::new_v4())
                .await
        );
    }

    #[test]
    fn the_click_window_reopens() {
        let mut local = LocalCounts::new(16);
        let t0 = Instant::now();
        assert!(local.hit("s", 1, t0));
        assert!(!local.hit("s", 1, t0));
        assert!(local.hit("s", 1, t0 + CLICK_WINDOW));
        assert!(!local.hit("s", 1, t0 + CLICK_WINDOW));
    }

    #[test]
    fn the_in_process_counts_hold_a_bounded_number_of_slots() {
        let mut local = LocalCounts::new(4);
        let t0 = Instant::now();
        for i in 0..1000 {
            local.hit(&format!("s{i}"), 5, t0);
        }
        assert_eq!(local.hits.len(), 4);
        assert!(local.order.len() <= 4);
        assert!(
            !local.hit("s999", 1, t0),
            "the newest slot is still counted"
        );
    }

    #[test]
    fn an_ipv6_subscriber_is_one_click_address_and_none_is_kept_in_clear() {
        let a = source("2001:db8:1:2:aaaa::1");
        assert_eq!(a.address, source("2001:db8:1:2:bbbb::9").address);
        assert_ne!(a.address, source("2001:db8:1:3::1").address);
        assert_eq!(a.block, source("2001:db8:1:3::1").block);
        assert_ne!(a.block, source("2001:db8:2::1").block);
        assert_eq!(
            source("::ffff:203.0.113.9").address,
            source("203.0.113.9").address
        );
        assert_eq!(
            source("::ffff:203.0.113.9").block,
            source("203.0.113.200").block
        );
        for slot in [&a.address, &a.block] {
            assert!(slot.len() == 32 && slot.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }
}
