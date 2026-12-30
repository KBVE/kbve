use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::captcha::Captcha;
use crate::discord::{Discord, Guild, Lookup, icon_url};
use crate::limit::client_ip;
use crate::state::AppState;
use crate::vote::{Ballot, DirectoryQuery, Submission, is_missing};
use jedi::jwt_cache::JwtCache;

pub(crate) type AppStateRef = Arc<AppState>;

pub fn router(state: AppStateRef) -> Router {
    let max_inflight = std::thread::available_parallelism().map_or(1, |n| n.get()) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(axum::error_handling::HandleErrorLayer::new(
            |err: tower::BoxError| async move {
                if err.is::<tower::timeout::error::Elapsed>() {
                    (StatusCode::REQUEST_TIMEOUT, "request timed out")
                } else if err.is::<tower::load_shed::error::Overloaded>() {
                    (StatusCode::SERVICE_UNAVAILABLE, "service overloaded")
                } else {
                    tracing::warn!(error = %err, "middleware error");
                    (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
                }
            },
        ))
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        .timeout(Duration::from_secs(10))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(4 * 1024));

    // Layered before the badge joins, so no-store covers every answer but
    // the one meant to be cached.
    let api = Router::new()
        .route("/health", get(health))
        .route("/api/v1/ballot/me", get(mine))
        .route("/api/v1/ballot/vote", post(cast_vote))
        .route(
            "/api/v1/ballot/servers",
            get(list_servers).post(submit_server),
        )
        .route(
            "/api/v1/ballot/servers/{id}",
            axum::routing::put(update_server),
        )
        .route("/api/v1/ballot/servers/{id}/verify", post(verify_server))
        .route("/api/v1/ballot/invites/{code}", get(preview_invite))
        .merge(crate::listing::routes())
        .merge(crate::guilds::routes())
        .merge(crate::bots::routes())
        .merge(crate::staff::routes())
        .merge(crate::vanity::routes())
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));

    api.merge(crate::listing::cached_routes())
        .layer(middleware)
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

pub(crate) fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

pub(crate) fn bad_request(error: &str) -> Response {
    reply(StatusCode::BAD_REQUEST, json!({ "error": error }))
}

pub(crate) fn unavailable() -> Response {
    reply(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error": "Voting unavailable"}),
    )
}

pub(crate) fn upstream_error() -> Response {
    reply(StatusCode::BAD_GATEWAY, json!({"error": "Upstream error"}))
}

/// The routes past what is in production answer this until the migration
/// that adds their functions runs.
pub(crate) fn not_yet() -> Response {
    reply(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error": "Not available yet"}),
    )
}

pub(crate) fn failed(context: &str, error: &str) -> Response {
    if is_missing(error) {
        tracing::debug!("{context}: {error}");
        return not_yet();
    }
    tracing::warn!("{context} failed: {error}");
    upstream_error()
}

/// A function's own refusal is a row with `success` false.
pub(crate) fn row_outcome(row: serde_json::Value) -> Response {
    let success = row["success"].as_bool().unwrap_or(false);
    outcome(success, row)
}

/// The one-row answer of a `service_*` function, as the caller's to read.
pub(crate) async fn act(ballot: &Ballot, function: &str, args: serde_json::Value) -> Response {
    match ballot.rpc::<serde_json::Value>(function, args).await {
        Ok(row) => row_outcome(row),
        Err(e) => failed(function, &e),
    }
}

/// A signed-in caller's id, only ever from the verified token.
#[allow(clippy::result_large_err)]
pub(crate) async fn caller<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
) -> Result<(&'a Ballot, String), Response> {
    let token = token(headers)?;
    let (Some(jwt), Some(ballot)) = (&state.jwt, &state.ballot) else {
        return Err(unavailable());
    };
    Ok((ballot, user_id(jwt, token).await?))
}

pub(crate) fn is_language(language: Option<&str>) -> bool {
    language.is_none_or(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase()))
}

/// Tells a field given as `null` apart from one left out.
pub(crate) fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

/// A refusal from the database is the caller's to read; it carries no
/// constraint names, only the message the function chose.
pub(crate) fn outcome<T: serde::Serialize>(success: bool, body: T) -> Response {
    let status = if success {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(body)).into_response()
}

// Unknown fields are refused so a voter id in the body reads as the attempt
// it is, rather than being silently ignored.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VoteRequest {
    listing_id: String,
    captcha_token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitRequest {
    /// The invite already names its guild; a server_id given must agree.
    /// Without an invite, the server_id is the pick and the bot makes one.
    server_id: Option<String>,
    name: String,
    summary: String,
    #[serde(default)]
    invite_code: Option<String>,
    captcha_token: String,
    description: Option<String>,
    icon_url: Option<String>,
    banner_url: Option<String>,
    #[serde(default)]
    categories: Vec<i16>,
    #[serde(default)]
    tags: Vec<String>,
    slug: Option<String>,
    #[serde(default, deserialize_with = "present")]
    language: Option<Option<String>>,
}

pub(crate) fn is_snowflake(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

fn is_invite_code(code: &str) -> bool {
    (2..=32).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Bearer only: a session cookie would let another site's form cast a vote
/// in the visitor's name.
pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

#[allow(clippy::result_large_err)]
pub(crate) fn within_limit(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    let ip = client_ip(headers);
    state.limit.check(&ip, Instant::now()).map_err(|retry| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry.to_string())],
            Json(json!({"error": "Too many requests from this address. Try again later."})),
        )
            .into_response()
    })
}

#[allow(clippy::result_large_err)]
pub(crate) fn token(headers: &HeaderMap) -> Result<&str, Response> {
    bearer(headers).ok_or_else(|| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "Missing authentication"}),
        )
    })
}

#[allow(clippy::result_large_err)]
pub(crate) async fn user_id(jwt: &JwtCache, token: &str) -> Result<String, Response> {
    jwt.verify_and_cache(token)
        .await
        .map(|info| info.user_id.clone())
        .map_err(|e| {
            tracing::warn!(error = %e, "JWT verify failed");
            reply(
                StatusCode::UNAUTHORIZED,
                json!({"error": "Invalid or expired token"}),
            )
        })
}

#[allow(clippy::result_large_err)]
pub(crate) async fn passed(captcha: &Captcha, token: &str) -> Result<(), Response> {
    match captcha.verify(token).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(reply(
            StatusCode::FORBIDDEN,
            json!({"error": "Captcha verification failed"}),
        )),
        Err(e) => {
            tracing::warn!("captcha upstream failed: {}", e);
            Err(upstream_error())
        }
    }
}

/// The caller's own listings and latest votes. No captcha and no address
/// limit: it reads only what the token's owner already holds.
async fn mine(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    match mine_inner(&state, &headers).await {
        Ok(r) | Err(r) => r,
    }
}

// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn mine_inner(state: &AppState, headers: &HeaderMap) -> Result<Response, Response> {
    let token = token(headers)?;
    let (Some(jwt), Some(ballot)) = (&state.jwt, &state.ballot) else {
        return Err(unavailable());
    };
    let user_id = user_id(jwt, token).await?;

    let (read, staff) = tokio::join!(
        async { tokio::try_join!(ballot.listings_of(&user_id), ballot.votes_of(&user_id)) },
        ballot.is_staff(&user_id),
    );
    match read {
        Ok((listings, votes)) => Ok(Json(
            json!({ "listings": listings, "votes": votes, "staff": staff }),
        )
        .into_response()),
        Err(e) => {
            tracing::warn!("ballot me read failed: {}", e);
            Err(upstream_error())
        }
    }
}

#[derive(Deserialize)]
struct ListParams {
    limit: Option<i32>,
    page: Option<i32>,
    sort: Option<String>,
    category: Option<i16>,
}

async fn list_servers(
    State(state): State<AppStateRef>,
    params: Result<Query<ListParams>, QueryRejection>,
) -> Response {
    let Ok(Query(p)) = params else {
        return bad_request("Expected limit, page, sort and category as numbers");
    };
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    let query = DirectoryQuery {
        p_limit: p.limit.unwrap_or(24),
        p_page: p.page.unwrap_or(1),
        p_sort: p.sort.unwrap_or_else(|| "votes".into()),
        p_category: p.category,
    };
    match ballot.directory(&query).await {
        Ok(servers) => {
            let total = servers.first().map_or(0, |s| s.total_count);
            Json(json!({ "servers": servers, "total": total })).into_response()
        }
        Err(e) => {
            tracing::warn!("directory read failed: {}", e);
            upstream_error()
        }
    }
}

async fn cast_vote(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Result<Json<VoteRequest>, JsonRejection>,
) -> Response {
    match vote_inner(&state, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn vote_inner(
    state: &AppStateRef,
    headers: &HeaderMap,
    body: Result<Json<VoteRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {listing_id, captcha_token}"));
    };
    if !is_snowflake(&req.listing_id) {
        return Err(bad_request("listing_id must be a Discord snowflake"));
    }
    if req.captcha_token.trim().is_empty() {
        return Err(bad_request("captcha_token is required"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(captcha), Some(ballot)) = (&state.jwt, &state.captcha, &state.ballot)
    else {
        return Err(unavailable());
    };
    let user_id = user_id(jwt, token).await?;
    passed(captcha, &req.captcha_token).await?;

    match ballot.cast(&req.listing_id, &user_id).await {
        Ok(o) => {
            if o.success {
                tokio::spawn(crate::hook::after_vote(
                    state.clone(),
                    req.listing_id.clone(),
                    user_id,
                ));
            }
            Ok(outcome(o.success, o))
        }
        Err(e) => {
            tracing::warn!("vote cast failed: {}", e);
            Err(upstream_error())
        }
    }
}

async fn submit_server(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Result<Json<SubmitRequest>, JsonRejection>,
) -> Response {
    match submit_inner(&state, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn submit_inner(
    state: &AppState,
    headers: &HeaderMap,
    body: Result<Json<SubmitRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request(
            "Expected {invite_code, name, summary, captcha_token, ...}",
        ));
    };
    if req.server_id.as_deref().is_some_and(|id| !is_snowflake(id)) {
        return Err(bad_request("server_id must be a Discord snowflake"));
    }
    let invite_code = req
        .invite_code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    if invite_code.is_some_and(|c| !is_invite_code(c)) {
        return Err(bad_request(
            "invite_code must be the code of a discord.gg invite",
        ));
    }
    if invite_code.is_none() && req.server_id.is_none() {
        return Err(bad_request(
            "Expected an invite_code, or the server_id of a server the bot is in",
        ));
    }
    if req.captcha_token.trim().is_empty() {
        return Err(bad_request("captcha_token is required"));
    }
    let language = req
        .language
        .clone()
        .flatten()
        .map(|l| l.to_ascii_lowercase());
    if !is_language(language.as_deref()) {
        return Err(bad_request("language must be a two-letter code"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(captcha), Some(ballot), Some(discord)) =
        (&state.jwt, &state.captcha, &state.ballot, &state.discord)
    else {
        return Err(unavailable());
    };
    let owner_id = user_id(jwt, token).await?;
    passed(captcha, &req.captcha_token).await?;
    let (guild, invite_code, by_bot) = match (invite_code, req.server_id.as_deref()) {
        (Some(code), server_id) => (
            guild_behind(discord, code, server_id).await?,
            code.to_string(),
            false,
        ),
        (None, Some(id)) => {
            let (guild, code) =
                crate::guilds::invite_by_bot(ballot, discord, &owner_id, id).await?;
            (guild, code, true)
        }
        (None, None) => unreachable!("refused above"),
    };

    let submission = Submission {
        p_server_id: guild.id.clone(),
        p_name: req.name,
        p_summary: req.summary,
        p_invite_code: invite_code,
        p_description: req.description,
        p_icon_url: req.icon_url.or_else(|| icon_url(&guild)),
        p_banner_url: req.banner_url,
        p_categories: req.categories,
        p_tags: req.tags,
        p_slug: req.slug,
    };
    match ballot.submit(&owner_id, &submission).await {
        Ok(mut o) => {
            if o.success && language.is_some() {
                ballot
                    .set_language(&owner_id, &guild.id, language.as_deref())
                    .await;
            }
            // A pick through the bot has already proven the owner, so the
            // badge comes with it rather than as a second step.
            if o.success
                && by_bot
                && let Some(owner) = guild.owner_id.as_deref()
            {
                match ballot
                    .verify(&guild.id, &owner_id, owner, guild.member_count)
                    .await
                {
                    Ok(v) if v.success => o.message = "Listed and verified.".into(),
                    Ok(v) => {
                        tracing::warn!(guild = %guild.id, "verify after pick refused: {}", v.message)
                    }
                    Err(e) => tracing::warn!(guild = %guild.id, "verify after pick failed: {}", e),
                }
            }
            Ok(outcome(o.success, o))
        }
        Err(e) => {
            tracing::warn!("submit failed: {}", e);
            Err(upstream_error())
        }
    }
}

/// An invite is the one thing a lister supplies that Discord can vouch for:
/// it must lead to the guild being listed, or anyone could list a guild under
/// someone else's invite.
#[allow(clippy::result_large_err)]
async fn guild_behind(
    discord: &Discord,
    invite_code: &str,
    server_id: Option<&str>,
) -> Result<Guild, Response> {
    let guild = match discord.invite(invite_code).await {
        Ok(Lookup::Found(g)) => g,
        Ok(Lookup::Missing) => {
            return Err(bad_request("That invite has expired or does not exist."));
        }
        Err(e) => {
            tracing::warn!("invite lookup failed: {}", e);
            return Err(upstream_error());
        }
    };
    if server_id.is_some_and(|id| id != guild.id) {
        return Err(bad_request("That invite is for a different server."));
    }
    Ok(guild)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRequest {
    name: String,
    summary: String,
    invite_code: String,
    description: Option<String>,
    icon_url: Option<String>,
    banner_url: Option<String>,
    #[serde(default)]
    categories: Vec<i16>,
    #[serde(default)]
    tags: Vec<String>,
    slug: Option<String>,
    #[serde(default, deserialize_with = "present")]
    language: Option<Option<String>>,
}

async fn update_server(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<UpdateRequest>, JsonRejection>,
) -> Response {
    match update_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

// No captcha: only the verified owner gets past the database, and an edit
// moves no votes.
#[allow(clippy::result_large_err)]
async fn update_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<UpdateRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    if !is_snowflake(id) {
        return Err(bad_request("server id must be a Discord snowflake"));
    }
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {name, summary, invite_code, ...}"));
    };
    let invite_code = req.invite_code.trim();
    if !is_invite_code(invite_code) {
        return Err(bad_request(
            "invite_code must be the code of a discord.gg invite",
        ));
    }
    let language = req
        .language
        .clone()
        .map(|l| l.map(|l| l.to_ascii_lowercase()));
    if !is_language(language.clone().flatten().as_deref()) {
        return Err(bad_request("language must be a two-letter code"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(ballot), Some(discord)) = (&state.jwt, &state.ballot, &state.discord)
    else {
        return Err(unavailable());
    };
    let owner_id = user_id(jwt, token).await?;
    let guild = guild_behind(discord, invite_code, Some(id)).await?;

    let edit = Submission {
        p_server_id: guild.id.clone(),
        p_name: req.name,
        p_summary: req.summary,
        p_invite_code: invite_code.to_string(),
        p_description: req.description,
        p_icon_url: req.icon_url.or_else(|| icon_url(&guild)),
        p_banner_url: req.banner_url,
        p_categories: req.categories,
        p_tags: req.tags,
        p_slug: req.slug,
    };
    match ballot.update(&owner_id, &edit).await {
        Ok(o) => {
            if let (true, Some(language)) = (o.success, &language) {
                ballot
                    .set_language(&owner_id, id, language.as_deref())
                    .await;
            }
            Ok(outcome(o.success, o))
        }
        Err(e) => {
            tracing::warn!("update failed: {}", e);
            Err(upstream_error())
        }
    }
}

async fn preview_invite(
    State(state): State<AppStateRef>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> Response {
    match preview_inner(&state, &code, &headers).await {
        Ok(r) | Err(r) => r,
    }
}

// Signed-in only, so the bot's Discord rate limit is not a public resource.
#[allow(clippy::result_large_err)]
async fn preview_inner(
    state: &AppState,
    code: &str,
    headers: &HeaderMap,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    if !is_invite_code(code) {
        return Err(bad_request(
            "invite_code must be the code of a discord.gg invite",
        ));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(discord)) = (&state.jwt, &state.discord) else {
        return Err(unavailable());
    };
    user_id(jwt, token).await?;
    let guild = guild_behind(discord, code, None).await?;
    Ok(Json(json!({
        "server_id": guild.id,
        "name": guild.name,
        "icon_url": icon_url(&guild),
        "member_count": guild.member_count,
    }))
    .into_response())
}

async fn verify_server(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    match verify_inner(&state, &id, &headers).await {
        Ok(r) | Err(r) => r,
    }
}

// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn verify_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    if !is_snowflake(id) {
        return Err(bad_request("server id must be a Discord snowflake"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(ballot), Some(discord)) = (&state.jwt, &state.ballot, &state.discord)
    else {
        return Err(unavailable());
    };
    let user_id = user_id(jwt, token).await?;

    let guild = match discord.guild(id).await {
        Ok(Lookup::Found(g)) => g,
        Ok(Lookup::Missing) => {
            let invite = discord
                .bot_invite_url(id, 0)
                .await
                .inspect_err(|e| tracing::warn!("bot invite url: {}", e))
                .ok();
            return Err(reply(
                StatusCode::CONFLICT,
                json!({
                    "success": false,
                    "error": "Add the discord.sh bot to your server, then verify again.",
                    "bot_invite_url": invite,
                }),
            ));
        }
        Err(e) => {
            tracing::warn!("guild lookup failed: {}", e);
            return Err(upstream_error());
        }
    };
    let Some(owner) = guild.owner_id.as_deref() else {
        tracing::warn!(guild = id, "guild came back without an owner");
        return Err(upstream_error());
    };

    match ballot.verify(id, &user_id, owner, guild.member_count).await {
        Ok(o) => Ok(outcome(o.success, o)),
        Err(e) => {
            tracing::warn!("verify failed: {}", e);
            Err(upstream_error())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Discord;
    use crate::vote::Ballot;
    use axum::body::Body;
    use axum::http::Request;
    use base64::Engine;
    use http_body_util::BodyExt;
    use jedi::supabase::SupabaseConfig;
    use std::sync::Mutex;
    use tower::ServiceExt;

    const LISTING: &str = "900000000000000001";

    type Calls = Arc<Mutex<Vec<(HeaderMap, serde_json::Value)>>>;

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    /// GoTrue that accepts any token as user `u1`, hCaptcha that passes only
    /// the token "pass", and PostgREST that records what it was asked to cast.
    async fn upstream(outcome: serde_json::Value) -> (AppState, Calls) {
        let calls: Calls = Arc::default();
        let recorded = calls.clone();
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|| async { Json(json!({"id": "u1", "role": "authenticated"})) }),
            )
            .route(
                "/siteverify",
                post(|body: String| async move {
                    Json(json!({"success": body.contains("response=pass")}))
                }),
            )
            .route(
                "/rest/v1/rpc/service_cast_vote",
                post(
                    move |headers: HeaderMap, Json(args): Json<serde_json::Value>| {
                        let outcome = outcome.clone();
                        async move {
                            recorded.lock().unwrap().push((headers, args));
                            Json(json!([outcome]))
                        }
                    },
                ),
            );
        let url = serve(app).await;
        let config = SupabaseConfig {
            url: url.clone(),
            service_role_key: Some("service-key".into()),
        };
        let state = AppState {
            jwt: Some(JwtCache::new(url.clone(), "anon".into())),
            captcha: Captcha::new("secret".into(), format!("{url}/siteverify")),
            ballot: Ballot::from_config(&config),
            ..AppState::default()
        };
        (state, calls)
    }

    const OWNER_DISCORD: &str = "910000000000000901";

    type FnCalls = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

    /// The vote upstream plus Discord as our bot sees it: invite `ours` leads
    /// to LISTING, `theirs` to another guild, anything else is dead; the bot
    /// is in LISTING's guild and nowhere else.
    async fn listing_upstream() -> (AppState, FnCalls) {
        listing_upstream_linked(OWNER_DISCORD).await
    }

    /// As `listing_upstream`, with the signed-in user linked to the Discord
    /// account `linked`. A user token `good` is that account and owns LISTING
    /// and OTHER_GUILD; `expired` is refused. LISTING already has a listing,
    /// and its only text channel takes invites as `botmade`.
    async fn listing_upstream_linked(linked: &'static str) -> (AppState, FnCalls) {
        let calls: FnCalls = Arc::default();
        let recorded = calls.clone();
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|| async { Json(json!({"id": "u1", "role": "authenticated"})) }),
            )
            .route(
                "/siteverify",
                post(|body: String| async move {
                    Json(json!({"success": body.contains("response=pass")}))
                }),
            )
            .route(
                "/discord/invites/{code}",
                get(|Path(code): Path<String>| async move {
                    match code.as_str() {
                        "ours" => Json(json!({
                            "guild": {"id": LISTING, "name": "Our Guild", "icon": "abc"},
                            "approximate_member_count": 42
                        }))
                        .into_response(),
                        "theirs" => {
                            Json(json!({"guild": {"id": "900000000000000777"}})).into_response()
                        }
                        _ => StatusCode::NOT_FOUND.into_response(),
                    }
                }),
            )
            .route(
                "/discord/guilds/{id}",
                get(|Path(id): Path<String>| async move {
                    if id == LISTING || id == SEALED_GUILD {
                        Json(json!({
                            "id": id,
                            "owner_id": OWNER_DISCORD,
                            "approximate_member_count": 50
                        }))
                        .into_response()
                    } else {
                        StatusCode::FORBIDDEN.into_response()
                    }
                }),
            )
            .route(
                "/discord/users/@me",
                get(|headers: HeaderMap| async move {
                    match user_token(&headers) {
                        None => Json(json!({"id": "1234567"})).into_response(),
                        Some("good") => Json(json!({"id": OWNER_DISCORD})).into_response(),
                        Some(_) => StatusCode::UNAUTHORIZED.into_response(),
                    }
                }),
            )
            .route(
                "/discord/users/@me/guilds",
                get(|headers: HeaderMap| async move {
                    match user_token(&headers) {
                        None => Json(json!([{"id": LISTING}])).into_response(),
                        Some("good") => Json(json!([
                            {"id": LISTING, "name": "Our Guild", "icon": "abc", "owner": true,
                             "approximate_member_count": 50},
                            {"id": OTHER_GUILD, "name": "Second", "owner": true},
                            {"id": CLAIMED_GUILD, "name": "Claimed", "owner": true},
                            {"id": "900000000000000999", "name": "Not mine", "owner": false},
                        ]))
                        .into_response(),
                        Some(_) => StatusCode::UNAUTHORIZED.into_response(),
                    }
                }),
            )
            .route(
                "/discord/guilds/{id}/channels",
                get(|Path(id): Path<String>| async move {
                    if id == SEALED_GUILD {
                        return Json(json!([]));
                    }
                    Json(json!([
                        {"id": "800000000000000002", "type": 2, "position": 0},
                        {"id": "800000000000000001", "type": 0, "position": 1},
                    ]))
                }),
            )
            .route(
                "/discord/channels/{id}/invites",
                post(|| async { Json(json!({"code": "botmade"})) }),
            )
            .route(
                "/rest/v1/listings",
                get(|| async {
                    Json(json!([
                        {"listing_id": LISTING, "owner_id": "u1"},
                        {"listing_id": CLAIMED_GUILD, "owner_id": "someone-else"},
                    ]))
                }),
            )
            .route(
                "/rest/v1/rpc/{function}",
                post(
                    move |Path(function): Path<String>, Json(args): Json<serde_json::Value>| {
                        async move {
                            if function == "proxy_service_get_discord_provider_id" {
                                return Json(json!(linked));
                            }
                            // JwtCache asks for staff_permissions on the same host.
                            if function.starts_with("service_") {
                                recorded.lock().unwrap().push((function, args));
                            }
                            Json(json!([{
                                "success": true,
                                "server_id": LISTING,
                                "message": "ok"
                            }]))
                        }
                    },
                ),
            );
        let url = serve(app).await;
        let state = AppState {
            jwt: Some(JwtCache::new(url.clone(), "anon".into())),
            captcha: Captcha::new("secret".into(), format!("{url}/siteverify")),
            ballot: Ballot::from_config(&SupabaseConfig {
                url: url.clone(),
                service_role_key: Some("service-key".into()),
            }),
            discord: Some(Discord::with_token("bot", format!("{url}/discord"))),
            ..AppState::default()
        };
        (state, calls)
    }

    const OTHER_GUILD: &str = "900000000000000888";
    /// Owned by the caller, listed by someone else.
    const CLAIMED_GUILD: &str = "900000000000000666";
    /// The bot is in it, with no channel it can make an invite in.
    const SEALED_GUILD: &str = "900000000000000555";

    /// The user's own Discord token, as opposed to the bot's.
    fn user_token(headers: &HeaderMap) -> Option<&str> {
        headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")
    }

    fn picked(server_id: &str) -> serde_json::Value {
        let mut body = submission("unused");
        body.as_object_mut().unwrap().remove("invite_code");
        body["server_id"] = json!(server_id);
        body
    }

    #[tokio::test]
    async fn a_picked_server_gets_its_invite_from_the_bot_and_is_verified() {
        let (state, calls) = listing_upstream().await;
        let (status, body) = send(state, post_as("/api/v1/ballot/servers", picked(LISTING))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["message"], "Listed and verified.");
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].0, "service_submit_server");
        assert_eq!(calls[0].1["p_invite_code"], "botmade");
        assert_eq!(calls[1].0, "service_verify_server");
        assert_eq!(calls[1].1["p_guild_owner_id"], OWNER_DISCORD);
    }

    #[tokio::test]
    async fn a_pick_by_anyone_but_the_owner_never_writes() {
        let (state, calls) = listing_upstream_linked("910000000000000555").await;
        let (status, _) = send(state, post_as("/api/v1/ballot/servers", picked(LISTING))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_pick_the_bot_is_not_in_answers_with_the_link_that_adds_it() {
        let (state, calls) = listing_upstream().await;
        let (status, body) = send(
            state,
            post_as("/api/v1/ballot/servers", picked(OTHER_GUILD)),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        let url = body["bot_invite_url"].as_str().unwrap();
        assert!(url.contains("permissions=1"), "{url}");
        assert!(url.contains(OTHER_GUILD), "{url}");
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_submission_with_neither_invite_nor_server_is_refused() {
        let (state, calls) = listing_upstream().await;
        let mut body = submission("unused");
        body.as_object_mut().unwrap().remove("invite_code");
        body.as_object_mut().unwrap().remove("server_id");
        let (status, _) = send(state, post_as("/api/v1/ballot/servers", body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_picker_lists_only_owned_guilds_with_their_flags() {
        let (state, _) = listing_upstream().await;
        let (status, body) = send(
            state,
            post_as(
                "/api/v1/ballot/me/guilds",
                json!({"provider_token": "good"}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let guilds = body["guilds"].as_array().unwrap();
        assert_eq!(guilds.len(), 3);
        assert_eq!(guilds[0]["id"], LISTING);
        assert_eq!(guilds[0]["listed"], true);
        assert_eq!(guilds[0]["mine"], true);
        assert_eq!(guilds[0]["bot"], true);
        assert!(guilds[0]["bot_invite_url"].is_null());
        assert_eq!(
            guilds[0]["icon_url"],
            format!("https://cdn.discordapp.com/icons/{LISTING}/abc.png")
        );
        assert_eq!(guilds[1]["id"], OTHER_GUILD);
        assert_eq!(guilds[1]["listed"], false);
        assert_eq!(guilds[1]["mine"], false);
        assert_eq!(guilds[2]["id"], CLAIMED_GUILD);
        assert_eq!(guilds[2]["listed"], true);
        assert_eq!(guilds[2]["mine"], false);
        assert_eq!(guilds[1]["bot"], false);
        assert!(
            guilds[1]["bot_invite_url"]
                .as_str()
                .unwrap()
                .contains("permissions=1")
        );
    }

    #[tokio::test]
    async fn an_expired_or_foreign_discord_token_asks_for_a_reconnect() {
        let (state, _) = listing_upstream().await;
        let (status, body) = send(
            state,
            post_as(
                "/api/v1/ballot/me/guilds",
                json!({"provider_token": "expired"}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["reconnect"], true);

        let (state, _) = listing_upstream_linked("910000000000000555").await;
        let (status, body) = send(
            state,
            post_as(
                "/api/v1/ballot/me/guilds",
                json!({"provider_token": "good"}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["reconnect"], true);
    }

    #[tokio::test]
    async fn a_bot_that_cannot_make_an_invite_is_not_reported_as_missing() {
        let (state, calls) = listing_upstream().await;
        let (status, body) = send(
            state,
            post_as("/api/v1/ballot/servers", picked(SEALED_GUILD)),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["bot_present"], true);
        assert!(body["bot_invite_url"].is_string());
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_bot_poll_says_whether_the_bot_has_arrived() {
        for (id, present) in [(LISTING, true), (OTHER_GUILD, false)] {
            let (state, _) = listing_upstream().await;
            let uri = format!("/api/v1/ballot/me/guilds/{id}/bot");
            let (status, body) = send(state, get_as(&uri, true)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["present"], present, "{id}");
        }
    }

    fn submission(invite: &str) -> serde_json::Value {
        json!({
            "server_id": LISTING,
            "name": "Our Guild",
            "summary": "A guild",
            "invite_code": invite,
            "captcha_token": "pass",
            "categories": [1],
        })
    }

    fn post_as(uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {}", token()))
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn a_server_is_submitted_under_its_own_invite() {
        let (state, calls) = listing_upstream().await;
        let (status, _) = send(state, post_as("/api/v1/ballot/servers", submission("ours"))).await;
        assert_eq!(status, StatusCode::OK);
        let calls = calls.lock().unwrap();
        let (function, args) = &calls[0];
        assert_eq!(function, "service_submit_server");
        assert_eq!(args["p_owner_id"], "u1");
        assert_eq!(args["p_server_id"], LISTING);
        assert_eq!(args["p_invite_code"], "ours");
        assert_eq!(
            args["p_icon_url"],
            format!("https://cdn.discordapp.com/icons/{LISTING}/abc.png")
        );
    }

    #[tokio::test]
    async fn an_invite_for_another_guild_or_none_is_refused() {
        for invite in ["theirs", "deadinvite"] {
            let (state, calls) = listing_upstream().await;
            let (status, body) =
                send(state, post_as("/api/v1/ballot/servers", submission(invite))).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{invite}: {body}");
            assert!(calls.lock().unwrap().is_empty(), "{invite}");
        }
    }

    #[tokio::test]
    async fn a_submission_naming_its_owner_is_refused() {
        let (state, calls) = listing_upstream().await;
        let mut body = submission("ours");
        body["owner_id"] = json!("someone-else");
        let (status, _) = send(state, post_as("/api/v1/ballot/servers", body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_submission_takes_its_server_from_the_invite() {
        let (state, calls) = listing_upstream().await;
        let mut body = submission("ours");
        body.as_object_mut().unwrap().remove("server_id");
        let (status, _) = send(state, post_as("/api/v1/ballot/servers", body)).await;
        assert_eq!(status, StatusCode::OK);
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].1["p_server_id"], LISTING);
        // The submit function before the listings migration has no slug.
        assert!(calls[0].1.get("p_slug").is_none());
    }

    fn put_as(uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::put(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {}", token()))
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    fn edit(invite: &str) -> serde_json::Value {
        json!({
            "name": "Our Guild",
            "summary": "Still a guild",
            "invite_code": invite,
            "banner_url": "https://example.com/b.png",
            "categories": [1, 4],
        })
    }

    #[tokio::test]
    async fn an_edit_is_made_as_the_verified_owner() {
        let (state, calls) = listing_upstream().await;
        let uri = format!("/api/v1/ballot/servers/{LISTING}");
        let (status, _) = send(state, put_as(&uri, edit("ours"))).await;
        assert_eq!(status, StatusCode::OK);
        let calls = calls.lock().unwrap();
        let (function, args) = &calls[0];
        assert_eq!(function, "service_update_server");
        assert_eq!(args["p_owner_id"], "u1");
        assert_eq!(args["p_server_id"], LISTING);
        assert_eq!(args["p_summary"], "Still a guild");
        assert_eq!(args["p_banner_url"], "https://example.com/b.png");
        assert_eq!(
            args["p_icon_url"],
            format!("https://cdn.discordapp.com/icons/{LISTING}/abc.png")
        );
    }

    #[tokio::test]
    async fn an_edit_cannot_move_a_listing_to_another_guilds_invite() {
        for invite in ["theirs", "deadinvite"] {
            let (state, calls) = listing_upstream().await;
            let uri = format!("/api/v1/ballot/servers/{LISTING}");
            let (status, _) = send(state, put_as(&uri, edit(invite))).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{invite}");
            assert!(calls.lock().unwrap().is_empty(), "{invite}");
        }
    }

    #[tokio::test]
    async fn an_edit_naming_its_owner_or_without_a_token_never_writes() {
        let (state, calls) = listing_upstream().await;
        let uri = format!("/api/v1/ballot/servers/{LISTING}");
        let mut body = edit("ours");
        body["owner_id"] = json!("someone-else");
        let (status, _) = send(state, put_as(&uri, body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (state, _) = listing_upstream().await;
        let anon = Request::put(&uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(edit("ours").to_string()))
            .unwrap();
        let (status, _) = send(state, anon).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(calls.lock().unwrap().is_empty());
    }

    fn get_as(uri: &str, auth: bool) -> Request<Body> {
        let mut req = Request::get(uri);
        if auth {
            req = req.header(header::AUTHORIZATION, format!("Bearer {}", token()));
        }
        req.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn an_invite_previews_its_guild_for_a_signed_in_lister() {
        let (state, _) = listing_upstream().await;
        let (status, body) = send(state, get_as("/api/v1/ballot/invites/ours", true)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({
                "server_id": LISTING,
                "name": "Our Guild",
                "icon_url": format!("https://cdn.discordapp.com/icons/{LISTING}/abc.png"),
                "member_count": 42,
            })
        );

        let (state, _) = listing_upstream().await;
        let (status, _) = send(state, get_as("/api/v1/ballot/invites/deadinvite", true)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (state, _) = listing_upstream().await;
        let (status, _) = send(state, get_as("/api/v1/ballot/invites/ours", false)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn verify_passes_on_who_discord_says_owns_the_guild() {
        let (state, calls) = listing_upstream().await;
        let uri = format!("/api/v1/ballot/servers/{LISTING}/verify");
        let (status, _) = send(state, post_as(&uri, json!({}))).await;
        assert_eq!(status, StatusCode::OK);
        let calls = calls.lock().unwrap();
        assert_eq!(
            calls[0],
            (
                "service_verify_server".to_string(),
                json!({
                    "p_server_id": LISTING,
                    "p_user_id": "u1",
                    "p_guild_owner_id": OWNER_DISCORD,
                    "p_member_count": 50,
                })
            )
        );
    }

    #[tokio::test]
    async fn verify_without_the_bot_in_the_guild_offers_its_invite() {
        let (state, calls) = listing_upstream().await;
        let other = "900000000000000777";
        let uri = format!("/api/v1/ballot/servers/{other}/verify");
        let (status, body) = send(state, post_as(&uri, json!({}))).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let url = body["bot_invite_url"].as_str().unwrap();
        assert!(url.contains("client_id=1234567"), "{url}");
        assert!(url.contains(&format!("guild_id={other}")), "{url}");
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn listing_routes_without_discord_are_503() {
        let (mut state, _) = listing_upstream().await;
        state.discord = None;
        let (status, _) = send(state, post_as("/api/v1/ballot/servers", submission("ours"))).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    fn accepted() -> serde_json::Value {
        json!({"success": true, "vote_id": "01J", "message": "Vote recorded."})
    }

    fn token() -> String {
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(json!({"sub": "u1", "exp": 4_102_444_800_i64}).to_string());
        format!("e30.{claims}.sig")
    }

    fn vote(body: serde_json::Value, auth: Option<String>) -> Request<Body> {
        let mut req =
            Request::post("/api/v1/ballot/vote").header(header::CONTENT_TYPE, "application/json");
        if let Some(a) = auth {
            req = req.header(header::AUTHORIZATION, a);
        }
        req.body(Body::from(body.to_string())).unwrap()
    }

    fn ballot_for(listing: &str, captcha: &str) -> serde_json::Value {
        json!({"listing_id": listing, "captcha_token": captcha})
    }

    async fn send(state: AppState, req: Request<Body>) -> (StatusCode, serde_json::Value) {
        let res = router(Arc::new(state)).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn a_vote_is_cast_as_the_verified_user() {
        let (state, calls) = upstream(accepted()).await;
        let (status, body) = send(
            state,
            vote(
                ballot_for(LISTING, "pass"),
                Some(format!("Bearer {}", token())),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, accepted());

        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let (headers, args) = &calls[0];
        assert_eq!(args, &json!({"p_listing_id": LISTING, "p_user_id": "u1"}));
        assert_eq!(headers["content-profile"], "discordsh");
        assert_eq!(headers[header::AUTHORIZATION], "Bearer service-key");
    }

    #[tokio::test]
    async fn a_refused_vote_carries_the_reason() {
        let refused =
            json!({"success": false, "vote_id": null, "message": "Vote cooldown active."});
        let (state, _) = upstream(refused.clone()).await;
        let (status, body) = send(
            state,
            vote(
                ballot_for(LISTING, "pass"),
                Some(format!("Bearer {}", token())),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body, refused);
    }

    #[tokio::test]
    async fn a_failed_captcha_never_reaches_the_database() {
        let (state, calls) = upstream(accepted()).await;
        let (status, _) = send(
            state,
            vote(
                ballot_for(LISTING, "fail"),
                Some(format!("Bearer {}", token())),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_voter_named_in_the_body_is_refused() {
        let (state, calls) = upstream(accepted()).await;
        let mut body = ballot_for(LISTING, "pass");
        body["user_id"] = json!("someone-else");
        let (status, _) = send(state, vote(body, Some(format!("Bearer {}", token())))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_malformed_vote_is_refused_before_auth() {
        for body in [
            ballot_for("not-a-snowflake", "pass"),
            ballot_for("1234", "pass"),
            ballot_for(LISTING, " "),
            json!({"listing_id": LISTING}),
        ] {
            let (status, _) = send(AppState::default(), vote(body.clone(), None)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        }
    }

    #[tokio::test]
    async fn only_a_bearer_header_authenticates() {
        let (state, calls) = upstream(accepted()).await;
        let req = Request::post("/api/v1/ballot/vote")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, format!("sb-access-token={}", token()))
            .body(Body::from(ballot_for(LISTING, "pass").to_string()))
            .unwrap();
        let (status, _) = send(state, req).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_missing_upstream_is_503_not_an_unchecked_vote() {
        for drop in 0..3 {
            let (mut state, calls) = upstream(accepted()).await;
            match drop {
                0 => state.captcha = None,
                1 => state.jwt = None,
                _ => state.ballot = None,
            }
            let (status, _) = send(
                state,
                vote(
                    ballot_for(LISTING, "pass"),
                    Some(format!("Bearer {}", token())),
                ),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "upstream {drop}");
            assert!(calls.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn a_down_database_is_502() {
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|| async { Json(json!({"id": "u1", "role": "authenticated"})) }),
            )
            .route(
                "/siteverify",
                post(|| async { Json(json!({"success": true})) }),
            )
            .route(
                "/rest/v1/rpc/service_cast_vote",
                post(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "boom") }),
            );
        let url = serve(app).await;
        let state = AppState {
            jwt: Some(JwtCache::new(url.clone(), "anon".into())),
            captcha: Captcha::new("secret".into(), format!("{url}/siteverify")),
            ballot: Ballot::from_config(&SupabaseConfig {
                url,
                service_role_key: Some("service-key".into()),
            }),
            ..AppState::default()
        };
        let (status, body) = send(
            state,
            vote(
                ballot_for(LISTING, "pass"),
                Some(format!("Bearer {}", token())),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body, json!({"error": "Upstream error"}));
    }

    #[tokio::test]
    async fn an_address_over_its_limit_is_429_before_auth() {
        let (mut state, calls) = upstream(accepted()).await;
        state.limit = crate::limit::IpLimit::new(1, Duration::from_secs(600));
        let app = router(Arc::new(state));
        let from = |ip: &str| {
            let mut req = vote(
                ballot_for(LISTING, "pass"),
                Some(format!("Bearer {}", token())),
            );
            req.headers_mut()
                .insert("x-forwarded-for", ip.parse().unwrap());
            req
        };
        let first = app.clone().oneshot(from("9.9.9.9")).await.unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        let second = app.clone().oneshot(from("9.9.9.9")).await.unwrap();
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(second.headers().contains_key(header::RETRY_AFTER));
        let other = app.oneshot(from("8.8.8.8")).await.unwrap();
        assert_eq!(other.status(), StatusCode::OK);
        assert_eq!(calls.lock().unwrap().len(), 2);
    }

    type Reads = Arc<Mutex<Vec<(String, HeaderMap, String)>>>;

    /// GoTrue as in `upstream`, and PostgREST holding one listing and one
    /// vote for `u1` -- or, with `migrated` false, the schema cache from
    /// before discordsh.listings existed.
    async fn me_upstream(migrated: bool) -> (AppState, Reads) {
        let reads: Reads = Arc::default();
        let recorded = reads.clone();
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|| async { Json(json!({"id": "u1", "role": "authenticated"})) }),
            )
            .route(
                "/rest/v1/{table}",
                get(
                    move |Path(table): Path<String>,
                          headers: HeaderMap,
                          axum::extract::RawQuery(query): axum::extract::RawQuery| {
                        recorded
                            .lock()
                            .unwrap()
                            .push((table.clone(), headers, query.unwrap_or_default()));
                        async move {
                            if !migrated {
                                return (
                                    StatusCode::NOT_FOUND,
                                    Json(json!({"code": "PGRST205"})),
                                )
                                    .into_response();
                            }
                            match table.as_str() {
                                "listings" => Json(json!([{
                                    "listing_id": LISTING,
                                    "kind": "server",
                                    "slug": "ours",
                                    "name": "Our Guild",
                                    "summary": "A guild",
                                    "icon_url": null,
                                    "categories": [1, 4],
                                    "servers": {"invite_code": "ours"},
                                    "vote_count": 7,
                                    "status": 1,
                                    "verified_at": "2026-10-30T10:00:00+00:00",
                                    "created_at": "2026-10-29T10:00:00+00:00",
                                    "listing_vote_months": [{"month": "2026-10-01", "votes": 5}]
                                }]))
                                .into_response(),
                                _ => Json(json!([{
                                    "listing_id": LISTING,
                                    "created_at": "2026-10-30T11:00:00+00:00",
                                    "listings": {"kind": "server", "slug": "ours", "name": "Our Guild", "icon_url": null}
                                }]))
                                .into_response(),
                            }
                        }
                    },
                ),
            );
        let url = serve(app).await;
        let state = AppState {
            jwt: Some(JwtCache::new(url.clone(), "anon".into())),
            ballot: Ballot::from_config(&SupabaseConfig {
                url,
                service_role_key: Some("service-key".into()),
            }),
            ..AppState::default()
        };
        (state, reads)
    }

    fn me(auth: Option<String>) -> Request<Body> {
        let mut req = Request::get("/api/v1/ballot/me");
        if let Some(a) = auth {
            req = req.header(header::AUTHORIZATION, a);
        }
        req.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn me_reads_only_the_verified_callers_rows() {
        let (state, reads) = me_upstream(true).await;
        let (status, body) = send(state, me(Some(format!("Bearer {}", token())))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["listings"][0]["listing_id"], LISTING);
        assert_eq!(body["listings"][0]["latest_month"][0]["votes"], 5);
        assert_eq!(body["listings"][0]["invite_code"], "ours");
        assert_eq!(body["listings"][0]["categories"], json!([1, 4]));
        assert_eq!(body["votes"][0]["listing"]["name"], "Our Guild");

        let reads = reads.lock().unwrap();
        assert_eq!(reads.len(), 2);
        for (table, headers, query) in reads.iter() {
            assert_eq!(headers["accept-profile"], "discordsh");
            assert_eq!(headers["authorization"], "Bearer service-key");
            let filter = if table == "listings" {
                "owner_id=eq.u1"
            } else {
                "user_id=eq.u1"
            };
            assert!(query.contains(filter), "{table}: {query}");
            let select = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("select="))
                .unwrap_or_default();
            assert!(!select.contains("owner_id"), "{table} selects {select}");
        }
    }

    #[tokio::test]
    async fn me_without_a_token_never_reads() {
        let (state, reads) = me_upstream(true).await;
        let (status, _) = send(state, me(None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(reads.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn me_before_the_listings_migration_is_502() {
        let (state, _) = me_upstream(false).await;
        let (status, _) = send(state, me(Some(format!("Bearer {}", token())))).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
    }

    #[tokio::test]
    async fn me_without_a_database_is_503() {
        let (status, _) = send(AppState::default(), me(Some(format!("Bearer {}", token())))).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    /// PostgREST answering `service_list_servers` with `rows`, recording the
    /// arguments it was called with.
    async fn directory_upstream(rows: serde_json::Value) -> (AppState, FnCalls) {
        let calls: FnCalls = Arc::default();
        let recorded = calls.clone();
        let app = Router::new().route(
            "/rest/v1/rpc/{function}",
            post(
                move |Path(function): Path<String>, Json(args): Json<serde_json::Value>| {
                    let rows = rows.clone();
                    async move {
                        recorded.lock().unwrap().push((function, args));
                        Json(rows)
                    }
                },
            ),
        );
        let url = serve(app).await;
        let config = SupabaseConfig {
            url,
            service_role_key: Some("service-key".into()),
        };
        let state = AppState {
            ballot: Ballot::from_config(&config),
            ..AppState::default()
        };
        (state, calls)
    }

    fn directory(query: &str) -> Request<Body> {
        Request::get(format!("/api/v1/ballot/servers{query}"))
            .body(Body::empty())
            .unwrap()
    }

    fn row_before_migration() -> serde_json::Value {
        json!({
            "server_id": LISTING, "name": "Our Guild", "summary": "hi",
            "icon_url": null, "banner_url": null, "invite_code": "ours",
            "categories": [1, 4], "tags": [], "vote_count": 7,
            "member_count": 42, "is_online": true, "total_count": 3
        })
    }

    #[tokio::test]
    async fn the_directory_reads_before_the_listings_migration() {
        let (state, calls) = directory_upstream(json!([row_before_migration()])).await;
        let (status, body) =
            send(state, directory("?limit=6&page=2&sort=members&category=4")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["total"], 3);
        assert_eq!(body["servers"][0]["server_id"], LISTING);
        assert_eq!(body["servers"][0]["categories"], json!([1, 4]));
        assert_eq!(body["servers"][0]["month_votes"], serde_json::Value::Null);
        assert!(body["servers"][0].get("total_count").is_none());

        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].0, "service_list_servers");
        assert_eq!(
            calls[0].1,
            json!({"p_limit": 6, "p_page": 2, "p_sort": "members", "p_category": 4})
        );
    }

    #[tokio::test]
    async fn the_directory_carries_this_months_votes_after_it() {
        let mut row = row_before_migration();
        row["slug"] = json!("our-guild");
        row["month_votes"] = json!(5);
        let (state, calls) = directory_upstream(json!([row])).await;
        let (status, body) = send(state, directory("")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["servers"][0]["slug"], "our-guild");
        assert_eq!(body["servers"][0]["month_votes"], 5);
        assert_eq!(
            calls.lock().unwrap()[0].1,
            json!({"p_limit": 24, "p_page": 1, "p_sort": "votes", "p_category": null})
        );
    }

    #[tokio::test]
    async fn an_empty_directory_has_no_total() {
        let (state, _) = directory_upstream(json!([])).await;
        let (status, body) = send(state, directory("")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"servers": [], "total": 0}));
    }

    #[tokio::test]
    async fn a_malformed_directory_query_never_reads() {
        let (state, calls) = directory_upstream(json!([])).await;
        let (status, _) = send(state, directory("?category=gaming")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_directory_without_a_database_is_503() {
        let (status, _) = send(AppState::default(), directory("")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn snowflakes_are_17_to_20_digits() {
        assert!(is_snowflake("12345678901234567"));
        assert!(is_snowflake("12345678901234567890"));
        assert!(!is_snowflake("1234567890123456"));
        assert!(!is_snowflake("123456789012345678901"));
        assert!(!is_snowflake("1234567890123456a"));
    }
}
