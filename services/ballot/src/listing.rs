use std::time::Instant;

use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::http::{
    AppStateRef, act, bad_request, bearer, caller, failed, is_language, is_snowflake, outcome,
    passed, reply, token, unavailable, user_id, within_limit,
};
use crate::limit::client_ip;
use crate::state::AppState;
use crate::vote::{DirectoryQuery, is_missing};

pub fn routes() -> Router<AppStateRef> {
    Router::new()
        .route("/api/v1/ballot/listings", get(list_listings))
        .route("/api/v1/ballot/listings/{id}", get(get_listing))
        .route("/api/v1/ballot/listings/{id}/reviews", get(list_reviews))
        .route("/api/v1/ballot/listings/{id}/events", post(record_event))
        .route("/api/v1/ballot/listings/{id}/bump", post(bump))
        .route("/api/v1/ballot/listings/{id}/favorite", put(favorite))
        .route("/api/v1/ballot/listings/{id}/reminder", put(reminder))
        .route(
            "/api/v1/ballot/listings/{id}/review",
            put(put_review).delete(delete_review),
        )
        .route("/api/v1/ballot/listings/{id}/report", post(report))
        .route("/api/v1/ballot/listings/{id}/stats", get(stats))
        .route(
            "/api/v1/ballot/listings/{id}/hook",
            get(get_hook).put(set_hook),
        )
        .route("/api/v1/ballot/listings/{id}/language", put(set_language))
        .route("/api/v1/ballot/reviews/{id}/reply", put(reply_review))
        .route("/api/v1/ballot/favorites", get(favorites))
        .route("/api/v1/ballot/tags", get(popular_tags))
}

/// Kept out of the router's no-store layer: a badge is embedded on other
/// sites and would otherwise cost a read on every page view of theirs.
pub fn cached_routes() -> Router<AppStateRef> {
    Router::new().route("/api/v1/ballot/listings/{id}/badge.svg", get(badge))
}

fn is_slug(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn listing_key(raw: &str) -> Option<String> {
    let key = raw.to_ascii_lowercase();
    (is_snowflake(&key) || is_slug(&key)).then_some(key)
}

fn is_ulid(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[allow(clippy::result_large_err)]
fn listing_id(id: &str) -> Result<(), Response> {
    if is_snowflake(id) {
        Ok(())
    } else {
        Err(bad_request("listing id must be a Discord snowflake"))
    }
}

/// `total_count` repeats on every row; it is answered once.
fn paged(rows: Vec<Value>) -> (Vec<Value>, i64) {
    let total = rows
        .first()
        .and_then(|r| r["total_count"].as_i64())
        .unwrap_or(0);
    let rows = rows
        .into_iter()
        .map(|mut r| {
            if let Some(o) = r.as_object_mut() {
                o.remove("total_count");
            }
            r
        })
        .collect();
    (rows, total)
}

fn truthy(v: &str) -> bool {
    matches!(v, "true" | "1")
}

#[derive(Deserialize)]
struct ListingParams {
    kind: Option<String>,
    limit: Option<i32>,
    page: Option<i32>,
    sort: Option<String>,
    category: Option<i16>,
    q: Option<String>,
    tag: Option<String>,
    language: Option<String>,
    nsfw: Option<String>,
    featured: Option<String>,
    month: Option<String>,
}

impl ListingParams {
    /// Only what was asked is sent, so PostgREST resolves the function by
    /// name and its own defaults apply to the rest.
    #[allow(clippy::result_large_err)]
    fn args(&self) -> Result<Value, Response> {
        let mut args = Map::new();
        if let Some(kind) = &self.kind {
            if kind != "server" && kind != "bot" {
                return Err(bad_request("kind must be server or bot"));
            }
            args.insert("p_kind".into(), json!(kind));
        }
        if let Some(v) = self.limit {
            args.insert("p_limit".into(), json!(v));
        }
        if let Some(v) = self.page {
            args.insert("p_page".into(), json!(v));
        }
        if let Some(v) = &self.sort {
            args.insert("p_sort".into(), json!(v));
        }
        if let Some(v) = self.category {
            args.insert("p_category".into(), json!(v));
        }
        if let Some(q) = self.query() {
            args.insert("p_query".into(), json!(q));
        }
        if let Some(tag) = self.tag.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            args.insert("p_tag".into(), json!(tag.to_lowercase()));
        }
        if let Some(language) = &self.language {
            let language = language.to_ascii_lowercase();
            if !is_language(Some(&language)) {
                return Err(bad_request("language must be a two-letter code"));
            }
            args.insert("p_language".into(), json!(language));
        }
        if let Some(v) = &self.nsfw {
            args.insert("p_nsfw".into(), json!(truthy(v)));
        }
        if let Some(v) = &self.featured {
            args.insert("p_featured".into(), json!(truthy(v)));
        }
        if let Some(month) = &self.month {
            let b = month.as_bytes();
            let shaped = b.len() == 7
                && b[4] == b'-'
                && b.iter()
                    .enumerate()
                    .all(|(i, c)| i == 4 || c.is_ascii_digit())
                && (1..=12).contains(&month[5..].parse::<u8>().unwrap_or(0));
            if !shaped {
                return Err(bad_request("month must be YYYY-MM"));
            }
            args.insert("p_month".into(), json!(format!("{month}-01")));
        }
        Ok(Value::Object(args))
    }

    fn query(&self) -> Option<&str> {
        self.q.as_deref().map(str::trim).filter(|q| !q.is_empty())
    }

    /// What `service_list_servers` can answer on its own.
    fn plain(&self) -> bool {
        self.kind.as_deref().is_none_or(|k| k == "server")
            && self.query().is_none()
            && self.tag.is_none()
            && self.language.is_none()
            && self.nsfw.is_none()
            && self.featured.is_none()
            && self.month.is_none()
    }
}

async fn list_listings(
    State(state): State<AppStateRef>,
    params: Result<Query<ListingParams>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return bad_request("Expected limit, page and category as numbers");
    };
    let args = match p.args() {
        Ok(a) => a,
        Err(r) => return r,
    };
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    match ballot
        .rpc_rows::<Value>("service_list_listings", args)
        .await
    {
        Ok(rows) => {
            let (listings, total) = paged(rows);
            Json(json!({ "listings": listings, "total": total })).into_response()
        }
        Err(e) if is_missing(&e) && p.plain() => list_before_migration(&state, &p).await,
        Err(e) => failed("service_list_listings", &e),
    }
}

/// The servers directory as it reads before the directory migration, in
/// the shape of the listings that replace it.
async fn list_before_migration(state: &AppState, p: &ListingParams) -> Response {
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    let query = DirectoryQuery {
        p_limit: p.limit.unwrap_or(24),
        p_page: p.page.unwrap_or(1),
        p_sort: p.sort.clone().unwrap_or_else(|| "votes".into()),
        p_category: p.category,
    };
    match ballot.directory(&query).await {
        Ok(servers) => {
            let total = servers.first().map_or(0, |s| s.total_count);
            let listings: Vec<Value> = servers
                .into_iter()
                .map(|s| {
                    json!({
                        "listing_id": s.server_id,
                        "kind": "server",
                        "slug": s.slug,
                        "name": s.name,
                        "summary": s.summary,
                        "icon_url": s.icon_url,
                        "banner_url": s.banner_url,
                        "categories": s.categories,
                        "tags": s.tags,
                        "language": null,
                        "vote_count": s.vote_count,
                        "month_votes": s.month_votes.unwrap_or(0),
                        "featured": false,
                        "verified": false,
                        "created_at": null,
                        "bumped_at": null,
                        "invite_code": s.invite_code,
                        "member_count": s.member_count,
                        "presence_count": null,
                        "server_count": null,
                    })
                })
                .collect();
            Json(json!({ "listings": listings, "total": total })).into_response()
        }
        Err(e) => failed("service_list_servers", &e),
    }
}

/// PostgREST sends NUMERIC as a number, but a string is what it is allowed
/// to send, and the page wants a number.
fn numeric(row: &mut Value, field: &str) {
    if let Some(n) = row[field].as_str().and_then(|s| s.parse::<f64>().ok()) {
        row[field] = json!(n);
    }
}

async fn read_listing(
    state: &AppState,
    key: &str,
    viewer: Option<&str>,
) -> Result<Option<Value>, String> {
    let Some(ballot) = &state.ballot else {
        return Err("no ballot".into());
    };
    let mut rows = ballot
        .rpc_rows::<Value>(
            "service_get_listing",
            json!({ "p_key": key, "p_viewer": viewer }),
        )
        .await?;
    Ok(rows.drain(..).next().map(|mut row| {
        numeric(&mut row, "rating_avg");
        row
    }))
}

async fn get_listing(
    State(state): State<AppStateRef>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(key) = listing_key(&key) else {
        return bad_request("Expected a listing id or slug");
    };
    if state.ballot.is_none() {
        return unavailable();
    }
    // A stale token on a public page reads it as anyone would.
    let viewer = match (bearer(&headers), &state.jwt) {
        (Some(t), Some(jwt)) => user_id(jwt, t).await.ok(),
        _ => None,
    };
    match read_listing(&state, &key, viewer.as_deref()).await {
        Ok(Some(row)) => Json(row).into_response(),
        Ok(None) => reply(StatusCode::NOT_FOUND, json!({"error": "Listing not found"})),
        Err(e) => failed("service_get_listing", &e),
    }
}

#[derive(Deserialize)]
struct PageParams {
    limit: Option<i32>,
    page: Option<i32>,
}

async fn list_reviews(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    params: Result<Query<PageParams>, QueryRejection>,
) -> Response {
    if let Err(r) = listing_id(&id) {
        return r;
    }
    let Ok(Query(p)) = params else {
        return bad_request("Expected limit and page as numbers");
    };
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    let args = json!({
        "p_listing_id": id,
        "p_limit": p.limit.unwrap_or(20),
        "p_page": p.page.unwrap_or(1),
    });
    match ballot.rpc_rows::<Value>("service_list_reviews", args).await {
        Ok(rows) => {
            let (reviews, total) = paged(rows);
            Json(json!({ "reviews": reviews, "total": total })).into_response()
        }
        Err(e) => failed("service_list_reviews", &e),
    }
}

#[derive(Deserialize)]
struct TagParams {
    kind: Option<String>,
    limit: Option<i32>,
}

async fn popular_tags(
    State(state): State<AppStateRef>,
    params: Result<Query<TagParams>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return bad_request("Expected limit as a number");
    };
    let kind = p.kind.unwrap_or_else(|| "server".into());
    if kind != "server" && kind != "bot" {
        return bad_request("kind must be server or bot");
    }
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    let args = json!({ "p_kind": kind, "p_limit": p.limit.unwrap_or(40) });
    match ballot.rpc_rows::<Value>("service_popular_tags", args).await {
        Ok(tags) => Json(json!({ "tags": tags })).into_response(),
        Err(e) => failed("service_popular_tags", &e),
    }
}

#[derive(Deserialize)]
struct EventRequest {
    event: String,
}

/// Telemetry: whatever happens, the page is told nothing went wrong, so it
/// never waits on or retries a view.
async fn record_event(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<EventRequest>, JsonRejection>,
) -> StatusCode {
    let Ok(Json(req)) = body else {
        return StatusCode::NO_CONTENT;
    };
    if !is_snowflake(&id) || !matches!(req.event.as_str(), "view" | "join") {
        return StatusCode::NO_CONTENT;
    }
    let Some(ballot) = &state.ballot else {
        return StatusCode::NO_CONTENT;
    };
    let ip = client_ip(&headers);
    if !state
        .events
        .first(format!("{ip}|{id}|{}", req.event), Instant::now())
    {
        return StatusCode::NO_CONTENT;
    }
    if let Err(e) = ballot
        .rpc_scalar(
            "service_record_event",
            json!({ "p_listing_id": id, "p_event": req.event }),
        )
        .await
        && !is_missing(&e)
    {
        tracing::warn!("service_record_event failed: {}", e);
    }
    StatusCode::NO_CONTENT
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Verdana 11px averages near 7px a glyph; shields.io sizes the same way.
fn text_width(text: &str) -> usize {
    text.chars().count() * 7 + 10
}

fn badge_svg(right: &str, color: &str) -> String {
    let left = "discord.sh";
    let (lw, rw) = (text_width(left), text_width(right));
    let w = lw + rw;
    let (lx, rx) = (lw / 2, lw + rw / 2);
    let right = escape(right);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="20" role="img" aria-label="{left}: {right}"><title>{left}: {right}</title><rect width="{lw}" height="20" fill="#555"/><rect x="{lw}" width="{rw}" height="20" fill="{color}"/><g fill="#fff" text-anchor="middle" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11"><text x="{lx}" y="14">{left}</text><text x="{rx}" y="14">{right}</text></g></svg>"##
    )
}

async fn badge(State(state): State<AppStateRef>, Path(id): Path<String>) -> Response {
    let read = match listing_key(&id) {
        Some(key) => read_listing(&state, &key, None).await,
        None => Ok(None),
    };
    let (svg, cache) = match read {
        Ok(Some(row)) => {
            let text = match row["month_votes"].as_i64() {
                Some(n) => format!("{n} votes this month"),
                None => format!("{} votes", row["vote_count"].as_i64().unwrap_or(0)),
            };
            (badge_svg(&text, "#5865f2"), "public, max-age=300")
        }
        Ok(None) => (badge_svg("not listed", "#9f9f9f"), "public, max-age=300"),
        // A failed read is not cached as an answer.
        Err(e) => {
            if !is_missing(&e) {
                tracing::warn!("badge read failed: {}", e);
            }
            (badge_svg("not listed", "#9f9f9f"), "no-store")
        }
    };
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("image/svg+xml"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
            ),
        ],
        svg,
    )
        .into_response()
}

// Unknown fields are refused on every write, so a user id in a body reads
// as the attempt it is.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptchaRequest {
    captcha_token: String,
}

async fn bump(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<CaptchaRequest>, JsonRejection>,
) -> Response {
    match bump_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn bump_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<CaptchaRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {captcha_token}"));
    };
    if req.captcha_token.trim().is_empty() {
        return Err(bad_request("captcha_token is required"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(captcha), Some(ballot)) = (&state.jwt, &state.captcha, &state.ballot)
    else {
        return Err(unavailable());
    };
    let user = user_id(jwt, token).await?;
    passed(captcha, &req.captcha_token).await?;
    Ok(act(
        ballot,
        "service_bump_listing",
        json!({ "p_listing_id": id, "p_user_id": user }),
    )
    .await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle {
    on: bool,
}

#[allow(clippy::result_large_err)]
async fn toggle(
    state: &AppState,
    function: &str,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<Toggle>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {on}"));
    };
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        function,
        json!({ "p_user_id": user, "p_listing_id": id, "p_on": req.on }),
    )
    .await)
}

async fn favorite(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<Toggle>, JsonRejection>,
) -> Response {
    match toggle(&state, "service_set_favorite", &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

async fn reminder(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<Toggle>, JsonRejection>,
) -> Response {
    match toggle(&state, "service_set_reminder", &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRequest {
    rating: i16,
    body: Option<String>,
}

async fn put_review(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReviewRequest>, JsonRejection>,
) -> Response {
    match put_review_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn put_review_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<ReviewRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {rating, body?}"));
    };
    if !(1..=5).contains(&req.rating) {
        return Err(bad_request("rating must be 1 to 5"));
    }
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_put_review",
        json!({
            "p_user_id": user,
            "p_listing_id": id,
            "p_rating": req.rating,
            "p_body": req.body,
        }),
    )
    .await)
}

async fn delete_review(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    match delete_review_inner(&state, &id, &headers).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn delete_review_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let (ballot, user) = caller(state, headers).await?;
    match ballot
        .rpc_scalar(
            "service_delete_review",
            json!({ "p_user_id": user, "p_listing_id": id }),
        )
        .await
    {
        Ok(v) => {
            let success = v.as_bool().unwrap_or(false);
            Ok(outcome(success, json!({ "success": success })))
        }
        Err(e) => Err(failed("service_delete_review", &e)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyRequest {
    reply: Option<String>,
}

async fn reply_review(
    State(state): State<AppStateRef>,
    Path(review_id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReplyRequest>, JsonRejection>,
) -> Response {
    match reply_inner(&state, &review_id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn reply_inner(
    state: &AppState,
    review_id: &str,
    headers: &HeaderMap,
    body: Result<Json<ReplyRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    if !is_ulid(review_id) {
        return Err(bad_request("Expected a review id"));
    }
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {reply}"));
    };
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_reply_review",
        json!({ "p_owner_id": user, "p_review_id": review_id, "p_reply": req.reply }),
    )
    .await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportRequest {
    reason: i16,
    detail: Option<String>,
    captcha_token: String,
}

async fn report(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReportRequest>, JsonRejection>,
) -> Response {
    match report_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn report_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<ReportRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {reason, detail?, captcha_token}"));
    };
    if !(1..=6).contains(&req.reason) {
        return Err(bad_request("reason must be 1 to 6"));
    }
    if req.captcha_token.trim().is_empty() {
        return Err(bad_request("captcha_token is required"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(captcha), Some(ballot)) = (&state.jwt, &state.captcha, &state.ballot)
    else {
        return Err(unavailable());
    };
    let user = user_id(jwt, token).await?;
    passed(captcha, &req.captcha_token).await?;
    Ok(act(
        ballot,
        "service_report_listing",
        json!({
            "p_user_id": user,
            "p_listing_id": id,
            "p_reason": req.reason,
            "p_detail": req.detail,
        }),
    )
    .await)
}

async fn favorites(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let (ballot, user) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let filter = format!("eq.{user}");
    match ballot
        .select::<Value>(
            "favorites",
            &[
                (
                    "select",
                    "listing_id,created_at,listings(listing_id,kind,slug,name,summary,icon_url,status)",
                ),
                ("user_id", &filter),
                ("order", "created_at.desc"),
                ("limit", "100"),
            ],
        )
        .await
    {
        Ok(rows) => Json(json!({ "favorites": rows })).into_response(),
        Err(e) => failed("favorites read", &e),
    }
}

#[derive(Deserialize)]
struct DaysParams {
    days: Option<i32>,
}

async fn stats(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    params: Result<Query<DaysParams>, QueryRejection>,
) -> Response {
    if let Err(r) = listing_id(&id) {
        return r;
    }
    let Ok(Query(p)) = params else {
        return bad_request("Expected days as a number");
    };
    let (ballot, user) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let args = json!({ "p_user_id": user, "p_listing_id": id, "p_days": p.days.unwrap_or(30) });
    match ballot
        .rpc_rows::<Value>("service_listing_stats", args)
        .await
    {
        Ok(days) => Json(json!({ "days": days })).into_response(),
        Err(e) => failed("service_listing_stats", &e),
    }
}

async fn get_hook(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = listing_id(&id) {
        return r;
    }
    let (ballot, user) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let args = json!({ "p_owner_id": user, "p_listing_id": id });
    match ballot.rpc_rows::<Value>("service_get_hook", args).await {
        Ok(rows) => match rows.into_iter().next() {
            Some(row) => Json(row).into_response(),
            None => reply(StatusCode::NOT_FOUND, json!({"error": "No webhook"})),
        },
        Err(e) => failed("service_get_hook", &e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HookRequest {
    webhook_url: Option<String>,
    #[serde(default)]
    rotate: bool,
}

async fn set_hook(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<HookRequest>, JsonRejection>,
) -> Response {
    match set_hook_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn set_hook_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<HookRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {webhook_url, rotate?}"));
    };
    let url = req
        .webhook_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());
    if url
        .as_deref()
        .is_some_and(|u| crate::hook::target(u).is_err())
    {
        return Err(bad_request("webhook_url must be an https URL"));
    }
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_set_hook",
        json!({
            "p_owner_id": user,
            "p_listing_id": id,
            "p_webhook_url": url,
            "p_rotate": req.rotate,
        }),
    )
    .await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageRequest {
    language: Option<String>,
}

async fn set_language(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<LanguageRequest>, JsonRejection>,
) -> Response {
    match set_language_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn set_language_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<LanguageRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    listing_id(id)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {language}"));
    };
    let language = req.language.map(|l| l.to_ascii_lowercase());
    if !is_language(language.as_deref()) {
        return Err(bad_request("language must be a two-letter code"));
    }
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_set_language",
        json!({ "p_owner_id": user, "p_listing_id": id, "p_language": language }),
    )
    .await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{LISTING, called, missing, mock, ok, request, send, send_raw};

    #[test]
    fn a_key_is_a_snowflake_or_a_slug() {
        assert_eq!(listing_key("Anime-Lounge").as_deref(), Some("anime-lounge"));
        assert!(listing_key("900000000000000001").is_some());
        assert!(listing_key("no spaces").is_none());
        assert!(listing_key(&"a".repeat(33)).is_none());
    }

    #[test]
    fn a_badge_escapes_its_text() {
        let svg = badge_svg("<b>&", "#000");
        assert!(svg.contains("&lt;b&gt;&amp;"));
        assert!(!svg.contains("<b>"));
    }

    fn listings_answer(function: &str, _: &Value) -> (StatusCode, Value) {
        match function {
            "service_list_listings" => ok(json!([
                {"listing_id": LISTING, "kind": "bot", "name": "B", "total_count": 9}
            ])),
            _ => missing(),
        }
    }

    #[tokio::test]
    async fn a_list_sends_only_what_was_asked() {
        let (state, calls) = mock(listings_answer).await;
        let (status, body) = send(
            state,
            request(
                "GET",
                "/api/v1/ballot/listings?kind=bot&q=%20anime%20&language=EN&month=2026-10&nsfw=1",
                false,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["total"], 9);
        assert!(body["listings"][0].get("total_count").is_none());
        assert_eq!(
            called(&calls, "service_list_listings"),
            vec![json!({
                "p_kind": "bot",
                "p_query": "anime",
                "p_language": "en",
                "p_month": "2026-10-01",
                "p_nsfw": true,
            })]
        );

        let (state, calls) = mock(listings_answer).await;
        send(
            state,
            request("GET", "/api/v1/ballot/listings", false, None),
        )
        .await;
        assert_eq!(called(&calls, "service_list_listings"), vec![json!({})]);
    }

    #[tokio::test]
    async fn a_malformed_list_query_never_reads() {
        for q in ["kind=guild", "month=2026-13", "language=eng"] {
            let (state, calls) = mock(listings_answer).await;
            let (status, _) = send(
                state,
                request("GET", &format!("/api/v1/ballot/listings?{q}"), false, None),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{q}");
            assert!(calls.lock().unwrap().is_empty(), "{q}");
        }
    }

    fn before_migration(function: &str, _: &Value) -> (StatusCode, Value) {
        match function {
            "service_list_servers" => ok(json!([{
                "server_id": LISTING, "name": "Our Guild", "summary": "hi",
                "icon_url": null, "banner_url": null, "invite_code": "ours",
                "categories": [1], "tags": [], "vote_count": 7,
                "member_count": 42, "is_online": true, "total_count": 3
            }])),
            _ => missing(),
        }
    }

    #[tokio::test]
    async fn a_plain_list_falls_back_to_the_servers_directory() {
        let (state, calls) = mock(before_migration).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/listings?sort=members", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["total"], 3);
        assert_eq!(body["listings"][0]["listing_id"], LISTING);
        assert_eq!(body["listings"][0]["kind"], "server");
        assert_eq!(body["listings"][0]["invite_code"], "ours");
        assert_eq!(
            called(&calls, "service_list_servers")[0]["p_sort"],
            "members"
        );
    }

    #[tokio::test]
    async fn a_filtered_list_before_the_migration_is_not_available_yet() {
        let (state, calls) = mock(before_migration).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/listings?q=anime", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, json!({"error": "Not available yet"}));
        assert!(called(&calls, "service_list_servers").is_empty());
    }

    #[tokio::test]
    async fn a_missing_function_is_not_available_yet() {
        let (state, _) = mock(|_, _| missing()).await;
        let (status, body) = send(state, request("GET", "/api/v1/ballot/tags", false, None)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, json!({"error": "Not available yet"}));
    }

    fn one_listing(function: &str, args: &Value) -> (StatusCode, Value) {
        match (function, args["p_key"].as_str()) {
            ("service_get_listing", Some("anime-lounge" | LISTING)) => ok(json!([{
                "listing_id": LISTING, "slug": "anime-lounge", "name": "Anime <Lounge>",
                "vote_count": 12, "month_votes": 3, "rating_avg": "4.50"
            }])),
            ("service_get_listing", _) => ok(json!([])),
            _ => missing(),
        }
    }

    #[tokio::test]
    async fn a_listing_is_read_by_slug_as_its_viewer() {
        let (state, calls) = mock(one_listing).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/listings/Anime-Lounge", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["rating_avg"], 4.5);
        assert_eq!(
            called(&calls, "service_get_listing"),
            vec![json!({"p_key": "anime-lounge", "p_viewer": null})]
        );

        let (state, calls) = mock(one_listing).await;
        send(
            state,
            request("GET", "/api/v1/ballot/listings/anime-lounge", true, None),
        )
        .await;
        assert_eq!(called(&calls, "service_get_listing")[0]["p_viewer"], "u1");

        let (state, _) = mock(one_listing).await;
        let (status, _) = send(
            state,
            request("GET", "/api/v1/ballot/listings/nobody", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_badge_is_cached_where_the_api_is_not() {
        let (state, _) = mock(one_listing).await;
        let uri = format!("/api/v1/ballot/listings/{LISTING}/badge.svg");
        let (status, headers, body) = send_raw(state, request("GET", &uri, false, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=300");
        assert_eq!(headers[header::CONTENT_TYPE], "image/svg+xml");
        assert_eq!(
            headers[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; style-src 'unsafe-inline'"
        );
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let svg = String::from_utf8(body.to_vec()).unwrap();
        assert!(svg.contains("3 votes this month"), "{svg}");

        let (state, _) = mock(one_listing).await;
        let uri = "/api/v1/ballot/listings/nobody/badge.svg";
        let (status, _, body) = send_raw(state, request("GET", uri, false, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&body).contains("not listed"));

        let (state, _) = mock(one_listing).await;
        let (_, headers, _) = send_raw(
            state,
            request("GET", "/api/v1/ballot/listings/anime-lounge", false, None),
        )
        .await;
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    }

    #[tokio::test]
    async fn an_event_counts_once_an_hour_per_address() {
        let (state, calls) = mock(|_, _| ok(json!(true))).await;
        let app = crate::http::router(std::sync::Arc::new(state));
        let uri = format!("/api/v1/ballot/listings/{LISTING}/events");
        let from = |ip: &str, event: &str| {
            let mut req = request("POST", &uri, false, Some(json!({ "event": event })));
            req.headers_mut()
                .insert("x-forwarded-for", ip.parse().unwrap());
            req
        };
        use tower::ServiceExt;
        for (ip, event) in [
            ("9.9.9.9", "view"),
            ("9.9.9.9", "view"),
            ("9.9.9.9", "join"),
            ("8.8.8.8", "view"),
            ("8.8.8.8", "click"),
        ] {
            let res = app.clone().oneshot(from(ip, event)).await.unwrap();
            assert_eq!(res.status(), StatusCode::NO_CONTENT);
        }
        assert_eq!(called(&calls, "service_record_event").len(), 3);
    }

    #[tokio::test]
    async fn a_missing_event_function_is_still_204() {
        let (state, _) = mock(|_, _| missing()).await;
        let uri = format!("/api/v1/ballot/listings/{LISTING}/events");
        let (status, _) = send(
            state,
            request("POST", &uri, false, Some(json!({"event": "view"}))),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    fn bumped(_: &str, _: &Value) -> (StatusCode, Value) {
        ok(json!([{"success": true, "bumped_at": "2026-10-30T12:00:00Z", "message": "Bumped."}]))
    }

    #[tokio::test]
    async fn a_bump_needs_a_passing_captcha() {
        let uri = format!("/api/v1/ballot/listings/{LISTING}/bump");
        for (body, want) in [
            (json!({}), StatusCode::BAD_REQUEST),
            (json!({"captcha_token": " "}), StatusCode::BAD_REQUEST),
            (json!({"captcha_token": "fail"}), StatusCode::FORBIDDEN),
            (
                json!({"captcha_token": "pass", "user_id": "u2"}),
                StatusCode::BAD_REQUEST,
            ),
        ] {
            let (state, calls) = mock(bumped).await;
            let (status, _) = send(state, request("POST", &uri, true, Some(body.clone()))).await;
            assert_eq!(status, want, "{body}");
            assert!(calls.lock().unwrap().is_empty(), "{body}");
        }

        let (state, calls) = mock(bumped).await;
        let (status, body) = send(
            state,
            request("POST", &uri, true, Some(json!({"captcha_token": "pass"}))),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["success"], true);
        assert_eq!(
            called(&calls, "service_bump_listing"),
            vec![json!({"p_listing_id": LISTING, "p_user_id": "u1"})]
        );
    }

    #[tokio::test]
    async fn a_refusal_is_400_with_the_functions_row() {
        let (state, _) =
            mock(|_, _| ok(json!([{"success": false, "message": "Vote first."}]))).await;
        let uri = format!("/api/v1/ballot/listings/{LISTING}/review");
        let (status, body) = send(
            state,
            request(
                "PUT",
                &uri,
                true,
                Some(json!({"rating": 5, "body": "great"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["message"], "Vote first.");
    }

    #[tokio::test]
    async fn a_review_is_deleted_by_a_bare_boolean() {
        let (state, calls) = mock(|_, _| ok(json!(true))).await;
        let uri = format!("/api/v1/ballot/listings/{LISTING}/review");
        let (status, body) = send(state, request("DELETE", &uri, true, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"success": true}));
        assert_eq!(
            called(&calls, "service_delete_review"),
            vec![json!({"p_user_id": "u1", "p_listing_id": LISTING})]
        );
    }

    #[tokio::test]
    async fn favorites_are_the_verified_callers_own() {
        let (state, calls) = mock(|_, _| ok(json!([]))).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/favorites", true, None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"favorites": []}));
        let query = called(&calls, "favorites")[0].as_str().unwrap().to_string();
        assert!(query.contains("user_id=eq.u1"), "{query}");

        let (state, calls) = mock(|_, _| ok(json!([]))).await;
        let (status, _) = send(
            state,
            request("GET", "/api/v1/ballot/favorites", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_hook_must_be_https() {
        let (state, calls) = mock(|_, _| ok(json!([{"success": true, "message": "ok"}]))).await;
        let uri = format!("/api/v1/ballot/listings/{LISTING}/hook");
        let (status, _) = send(
            state,
            request(
                "PUT",
                &uri,
                true,
                Some(json!({"webhook_url": "http://example.com/x"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls.lock().unwrap().is_empty());
    }

    fn me_answer(name: &str, _: &Value) -> (StatusCode, Value) {
        match name {
            "is_moderator" => ok(json!(true)),
            _ => ok(json!([])),
        }
    }

    #[tokio::test]
    async fn me_says_whether_the_caller_is_staff() {
        let (state, calls) = mock(me_answer).await;
        let (status, body) = send(state, request("GET", "/api/v1/ballot/me", true, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["staff"], true);
        assert_eq!(
            called(&calls, "is_moderator"),
            vec![json!({"p_user_id": "u1"})]
        );
        let query = called(&calls, "listings")[0].as_str().unwrap().to_string();
        assert!(query.contains("invite_failures"), "{query}");

        let (state, _) = mock(|n, a| {
            if n == "is_moderator" {
                missing()
            } else {
                me_answer(n, a)
            }
        })
        .await;
        let (status, body) = send(state, request("GET", "/api/v1/ballot/me", true, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["staff"], false);
    }

    fn submitted(function: &str, _: &Value) -> (StatusCode, Value) {
        match function {
            "service_submit_server" | "service_update_server" => {
                ok(json!([{"success": true, "server_id": LISTING, "message": "ok"}]))
            }
            _ => missing(),
        }
    }

    #[tokio::test]
    async fn a_submission_sets_its_language_after_it_passes() {
        let (state, calls) = mock(submitted).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/servers",
                true,
                Some(json!({
                    "name": "Our Guild", "summary": "A guild", "invite_code": "ours",
                    "captcha_token": "pass", "language": "EN"
                })),
            ),
        )
        .await;
        // A missing set_language is ignored: the submission stands.
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            called(&calls, "service_set_language"),
            vec![json!({"p_owner_id": "u1", "p_listing_id": LISTING, "p_language": "en"})]
        );

        let (state, calls) = mock(submitted).await;
        let (status, _) = send(
            state,
            request(
                "PUT",
                &format!("/api/v1/ballot/servers/{LISTING}"),
                true,
                Some(json!({"name": "Our Guild", "summary": "A guild", "invite_code": "ours"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(called(&calls, "service_set_language").is_empty());

        let (state, calls) = mock(submitted).await;
        send(
            state,
            request(
                "PUT",
                &format!("/api/v1/ballot/servers/{LISTING}"),
                true,
                Some(json!({
                    "name": "Our Guild", "summary": "A guild", "invite_code": "ours",
                    "language": null
                })),
            ),
        )
        .await;
        assert_eq!(
            called(&calls, "service_set_language")[0]["p_language"],
            Value::Null
        );
    }
}
