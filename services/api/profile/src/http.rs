use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{OriginalUri, Path, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::appearance::Appearance;
use crate::auth::{JwtCacheError, extract_request_token};
use crate::page::{card_spec, fetch_forum_profile_block, is_thin, profile_template};
use crate::profile::{SetAppearanceError, UserProfile, validate_username};
use crate::state::AppState;
use crate::templates::{ProfileNotFoundTemplate, TemplateResponse};
use jedi::key_auth;
use kbve_proto::kbve::profile::v1 as wire;

type AppStateRef = Arc<AppState>;

const X_ROBOTS_TAG: HeaderName = HeaderName::from_static("x-robots-tag");

pub fn router(state: AppStateRef) -> Router {
    let max_inflight = std::thread::available_parallelism().map_or(1, |n| n.get()) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(tower_http::cors::CorsLayer::permissive())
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
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    Router::new()
        .route("/health", get(health))
        .route("/sitemap-profiles.xml", get(profile_sitemap))
        .route("/@{username}", get(profile_page))
        .route("/@{username}/", get(trailing_slash))
        .route("/@{username}/card.jpg", get(profile_card))
        .route("/%40{username}", get(encoded_at))
        .route("/%40{username}/", get(encoded_at))
        .route("/api/v1/profile/me", get(profile_me))
        .route(
            "/api/v1/profile/me/appearance",
            get(get_appearance).put(put_appearance),
        )
        .route("/api/v1/profile/username", post(set_username))
        .route("/api/v1/profile/{username}", get(profile_api))
        .route(
            "/api/v1/profile/discord/{discord_id}/staff",
            get(staff_by_discord),
        )
        .route(
            "/api/v1/discord/session",
            post(crate::discord_session::session),
        )
        .route("/api/v1/me", get(api_me))
        .route(
            "/api/v1/me/",
            get(|| async { Redirect::permanent("/api/v1/me") }),
        )
        .route("/api/v1/me/staff", get(api_me_staff))
        .route(
            "/api/v1/me/staff/",
            get(|| async { Redirect::permanent("/api/v1/me/staff") }),
        )
        .with_state(state)
        .layer(middleware)
}

async fn profile_sitemap(State(state): State<AppStateRef>) -> Response {
    let unavailable = || {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "300")],
        )
            .into_response()
    };
    let Some(profiles) = state.profiles.as_ref() else {
        return unavailable();
    };
    match state
        .sitemap
        .get_or_build(|| profiles.sitemap_usernames())
        .await
    {
        Some(xml) => (
            [
                (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
                (header::CACHE_CONTROL, "public, max-age=3600"),
                (X_ROBOTS_TAG, "noindex"),
            ],
            xml.to_string(),
        )
            .into_response(),
        None => unavailable(),
    }
}

async fn health() -> Json<serde_json::Value> {
    let kv = jedi::key_limits::get_key_limits().and_then(|l| l.kv());
    Json(json!({
        "status": "ok",
        "kv_l2": jedi::state::kv::health_detail(kv),
    }))
}

/// Redirects to the path as the client sent it, still percent-encoded, so
/// whatever the username holds cannot make an invalid `Location`.
async fn trailing_slash(OriginalUri(uri): OriginalUri) -> Redirect {
    let path = uri.path().trim_end_matches('/');
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    Redirect::permanent(&format!("{path}{query}"))
}

fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

async fn profile_page(State(state): State<AppStateRef>, Path(username): Path<String>) -> Response {
    let validated_username = match validate_username(&username) {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!("Invalid username format '{}': {}", username, e);
            return (
                StatusCode::BAD_REQUEST,
                [
                    (header::CACHE_CONTROL, "public, max-age=60"),
                    (X_ROBOTS_TAG, "noindex"),
                ],
                TemplateResponse(ProfileNotFoundTemplate { username }),
            )
                .into_response();
        }
    };

    // One URL per member: a name typed in another case is sent to the canonical one.
    if username != validated_username && username.trim() == username {
        return Redirect::permanent(&format!("/@{validated_username}")).into_response();
    }

    let Some(profile) = state.profile(&validated_username).await else {
        tracing::debug!("Profile not found for username: {}", validated_username);
        return (
            StatusCode::NOT_FOUND,
            [
                (header::CACHE_CONTROL, "public, max-age=60"),
                (X_ROBOTS_TAG, "noindex"),
            ],
            TemplateResponse(ProfileNotFoundTemplate {
                username: validated_username,
            }),
        )
            .into_response();
    };

    let forum_block = match &state.forum {
        Some(svc) => fetch_forum_profile_block(svc, &profile.user_id).await,
        None => None,
    };
    let page = profile_template(&validated_username, &profile, forum_block.as_ref());
    let robots = if is_thin(&page) || page.forum_banned {
        "noindex, follow"
    } else {
        "index, follow"
    };
    (
        [
            (
                header::CACHE_CONTROL,
                "public, max-age=300, stale-while-revalidate=60",
            ),
            (header::VARY, "Accept-Encoding"),
            (X_ROBOTS_TAG, robots),
        ],
        TemplateResponse(page),
    )
        .into_response()
}

async fn profile_card(
    State(state): State<AppStateRef>,
    Path(username): Path<String>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let not_found = || {
        (
            StatusCode::NOT_FOUND,
            [(header::CACHE_CONTROL, "public, max-age=60")],
        )
            .into_response()
    };
    let Ok(validated) = validate_username(&username) else {
        return not_found();
    };
    if username != validated {
        return Redirect::permanent(&format!("/@{validated}/card.jpg")).into_response();
    }
    let Some(profile) = state.profile(&validated).await else {
        return not_found();
    };
    let threads = match &state.forum {
        Some(svc) => svc
            .get_public_profile(&profile.user_id)
            .await
            .ok()
            .flatten()
            .map_or(0, |f| f.post_count),
        None => 0,
    };
    let spec = card_spec(&validated, &profile, threads);
    let Some(jpeg) = state.cards.jpeg(&spec).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "60")],
        )
            .into_response();
    };
    let asked = uri
        .query()
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("v=")));
    // A versioned URL names one picture for good; any other is the card as it is now.
    let cache = if asked == Some(spec.version().as_str()) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=600"
    };
    (
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, cache),
        ],
        jpeg.as_ref().clone(),
    )
        .into_response()
}

/// `/%40name` is `/@name` with its `@` escaped, as some clients send a shared link.
async fn encoded_at(OriginalUri(uri): OriginalUri) -> Redirect {
    let rest = uri.path().trim_start_matches("/%40").trim_end_matches('/');
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    Redirect::permanent(&format!("/@{rest}{query}"))
}

fn connected_providers(profile: &UserProfile) -> Vec<String> {
    [
        ("discord", profile.discord.is_some()),
        ("github", profile.github.is_some()),
        ("twitch", profile.twitch.is_some()),
        ("google", profile.google),
        ("rentearth", profile.rentearth.is_some()),
    ]
    .into_iter()
    .filter(|&(_, linked)| linked)
    .map(|(name, _)| name.to_owned())
    .collect()
}

fn rentearth_presence(profile: &UserProfile) -> Option<wire::RentEarthPresence> {
    profile.rentearth.as_ref().map(|r| wire::RentEarthPresence {
        active_character: r.active().map(|c| wire::RentEarthCharacter {
            summary: Some(wire::RentEarthCharacterSummary {
                display_name: c.display_name.clone(),
                level: c.level,
            }),
        }),
    })
}

/// What anyone may read about a member: names, avatars and public badges.
fn public_profile(profile: &UserProfile) -> wire::PublicProfile {
    let connected_providers = connected_providers(profile);
    wire::PublicProfile {
        username: profile.username.clone(),
        discord: profile.discord.as_ref().map(|d| wire::PublicDiscord {
            username: d.username.clone(),
            avatar_url: d.avatar_url.clone(),
            is_guild_member: d.is_guild_member,
            role_names: d.role_names.clone(),
        }),
        github: profile.github.as_ref().map(|g| wire::PublicGithub {
            username: g.username.clone(),
            avatar_url: g.avatar_url.clone(),
        }),
        twitch: profile.twitch.as_ref().map(|t| wire::PublicTwitch {
            username: t.username.clone(),
            avatar_url: t.avatar_url.clone(),
            is_live: t.is_live,
        }),
        rentearth: rentearth_presence(profile),
        provider_count: connected_providers.len() as i32,
        connected_providers,
    }
}

/// The public profile plus the account ids, for the member it belongs to.
fn owner_profile(profile: &UserProfile, caller: &jedi::jwt_cache::TokenInfo) -> wire::OwnerProfile {
    let connected_providers = connected_providers(profile);
    wire::OwnerProfile {
        user_id: profile.user_id.clone(),
        email: caller.email.clone(),
        role: caller.role.clone(),
        profile_exists: true,
        message: None,
        username: Some(profile.username.clone()),
        discord: profile.discord.as_ref().map(|d| wire::OwnerDiscord {
            username: d.username.clone(),
            avatar_url: d.avatar_url.clone(),
            is_guild_member: d.is_guild_member,
            role_names: d.role_names.clone(),
            id: d.id.clone(),
            guild_nickname: d.guild_nickname.clone(),
            joined_at: d.joined_at.clone(),
            role_ids: d.role_ids.clone(),
            is_boosting: d.is_boosting,
        }),
        github: profile.github.as_ref().map(|g| wire::OwnerGithub {
            username: g.username.clone(),
            avatar_url: g.avatar_url.clone(),
            id: g.id.clone(),
        }),
        twitch: profile.twitch.as_ref().map(|t| wire::OwnerTwitch {
            username: t.username.clone(),
            avatar_url: t.avatar_url.clone(),
            is_live: t.is_live,
            id: t.id.clone(),
        }),
        rentearth: rentearth_presence(profile),
        provider_count: connected_providers.len() as i32,
        connected_providers,
    }
}

async fn profile_api(State(state): State<AppStateRef>, Path(username): Path<String>) -> Response {
    let validated_username = match validate_username(&username) {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!("Invalid username '{}': {}", username, e);
            return reply(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "Invalid username format",
                    "message": e.to_string()
                }),
            );
        }
    };

    match state.profile(&validated_username).await {
        Some(profile) => (
            StatusCode::OK,
            [
                (
                    header::CACHE_CONTROL,
                    "public, max-age=60, stale-while-revalidate=30",
                ),
                (header::CONTENT_TYPE, "application/json"),
            ],
            Json(public_profile(&profile)),
        )
            .into_response(),
        None => {
            tracing::debug!("Profile not found for API request: {}", validated_username);
            (
                StatusCode::NOT_FOUND,
                [(header::CACHE_CONTROL, "public, max-age=30")],
                Json(json!({
                    "error": "Profile not found",
                    "username": validated_username
                })),
            )
                .into_response()
        }
    }
}

/// The verified caller, for the profile routes. They answer a bad token in more
/// detail than `/api/v1/me`, whose wording `caller_id` keeps.
// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn verified_caller(
    state: &AppState,
    headers: &HeaderMap,
    key_scope: Option<&str>,
) -> Result<Arc<jedi::jwt_cache::TokenInfo>, Response> {
    let token = extract_request_token(headers).ok_or_else(|| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({
                "error": "Missing authentication",
                "hint": "Include 'Authorization: Bearer <token>' header or 'sb-access-token' cookie"
            }),
        )
    })?;
    if jedi::api_key::is_api_key(&token) {
        return by_key(headers, &token, key_scope).await;
    }

    let jwt = state.jwt.as_ref().ok_or_else(|| {
        tracing::error!("JWT cache not initialized");
        reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "Authentication service unavailable" }),
        )
    })?;

    jwt.verify_and_cache(&token).await.map_err(|e| {
        tracing::warn!(error = %e, "JWT verification failed");
        let (status, message) = match e {
            JwtCacheError::TokenExpired => (
                StatusCode::UNAUTHORIZED,
                "Token expired - please re-authenticate",
            ),
            JwtCacheError::SessionNotFound => (
                StatusCode::UNAUTHORIZED,
                "Session not found - please re-authenticate",
            ),
            JwtCacheError::InvalidToken(_) => (StatusCode::UNAUTHORIZED, "Invalid token"),
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "Authentication error"),
        };
        reply(status, json!({ "error": message }))
    })
}

fn profile_service_unavailable() -> Response {
    reply(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "error": "Profile service unavailable" }),
    )
}

async fn profile_me(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let token_info = match verified_caller(&state, &headers, Some("profile:read")).await {
        Ok(info) => info,
        Err(resp) => return resp,
    };
    let Some(profiles) = &state.profiles else {
        return profile_service_unavailable();
    };

    let profile = match profiles.get_profile_by_user_id(&token_info.user_id).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return (
                StatusCode::OK,
                Json(wire::OwnerProfile {
                    user_id: token_info.user_id.clone(),
                    email: token_info.email.clone(),
                    role: token_info.role.clone(),
                    profile_exists: false,
                    message: Some("No profile found - please complete profile setup".into()),
                    ..Default::default()
                }),
            )
                .into_response();
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %token_info.user_id, "Failed to fetch profile");
            return reply(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "Failed to fetch profile" }),
            );
        }
    };

    let response = owner_profile(&profile, &token_info);

    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "private, max-age=30"),
            (header::CONTENT_TYPE, "application/json"),
        ],
        Json(response),
    )
        .into_response()
}

fn private_json(status: StatusCode, body: serde_json::Value) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(body),
    )
        .into_response()
}

async fn get_appearance(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let token_info = match verified_caller(&state, &headers, Some("profile:read")).await {
        Ok(info) => info,
        Err(resp) => return resp,
    };
    let Some(profiles) = &state.profiles else {
        return profile_service_unavailable();
    };
    match profiles.get_appearance(&token_info.user_id).await {
        Ok(a) => private_json(StatusCode::OK, json!(a.unwrap_or_default())),
        Err(e) => {
            tracing::error!(error = %e, "Failed to fetch appearance");
            reply(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "Failed to fetch appearance" }),
            )
        }
    }
}

/// Replaces the caller's appearance. Identity is the token's; a `user_id` or
/// `updated_at` in the body is ignored.
async fn put_appearance(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let token_info = match verified_caller(&state, &headers, None).await {
        Ok(info) => info,
        Err(resp) => return resp,
    };
    let invalid = |field: &str, message: &str| {
        reply(
            StatusCode::BAD_REQUEST,
            json!({ "error": "Invalid appearance", "field": field, "message": message }),
        )
    };
    let appearance: Appearance = match serde_json::from_slice(&body) {
        Ok(a) => a,
        Err(_) => return invalid("appearance", "not a ProfileAppearance"),
    };
    if let Err(e) = appearance.validate() {
        return invalid(e.field, e.message);
    }
    let Some(profiles) = &state.profiles else {
        return profile_service_unavailable();
    };
    match profiles
        .set_appearance(&token_info.user_id, &appearance)
        .await
    {
        Ok(saved) => {
            match profiles.get_username_by_id(&token_info.user_id).await {
                Ok(Some(name)) => state.cache.invalidate(&name),
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "appearance saved; cache not invalidated"),
            }
            private_json(StatusCode::OK, json!(saved))
        }
        Err(SetAppearanceError::Refused(field)) => invalid(field, "refused by the database"),
        Err(SetAppearanceError::Upstream(e)) => {
            tracing::error!(error = %e, "Failed to save appearance");
            reply(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "Failed to save appearance" }),
            )
        }
    }
}

async fn set_username(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::SetUsernameRequest>,
) -> Response {
    let token_info = match verified_caller(&state, &headers, None).await {
        Ok(info) => info,
        Err(resp) => return resp,
    };

    let validated_username = match validate_username(&body.username) {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!(
                user_id = %token_info.user_id,
                username = %body.username,
                error = %e,
                "Username validation failed"
            );
            return reply(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "Invalid username",
                    "message": e.to_string()
                }),
            );
        }
    };

    let Some(profiles) = &state.profiles else {
        return profile_service_unavailable();
    };

    match profiles
        .set_username(&token_info.user_id, &validated_username)
        .await
    {
        Ok(canonical_username) => {
            // Includes the tombstone a pre-claim `/@name` probe left, which
            // would otherwise hide the new name for its TTL.
            state.cache.invalidate(&canonical_username);
            tracing::info!(
                user_id = %token_info.user_id,
                username = %canonical_username,
                "Username successfully set"
            );
            (
                StatusCode::OK,
                Json(wire::SetUsernameResponse {
                    success: true,
                    username: canonical_username,
                    message: "Username set successfully".into(),
                }),
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!(
                user_id = %token_info.user_id,
                username = %validated_username,
                error = ?e,
                "Failed to set username"
            );
            let status =
                StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            reply(status, json!({ "error": e.message() }))
        }
    }
}

/// A KBVE API key's owner when the route reads with `key_scope`; a route
/// with none, or a write, refuses keys.
#[allow(clippy::result_large_err)]
async fn by_key(
    headers: &HeaderMap,
    token: &str,
    key_scope: Option<&str>,
) -> Result<Arc<jedi::jwt_cache::TokenInfo>, Response> {
    let Some(scope) = key_scope else {
        return Err(reply(
            StatusCode::FORBIDDEN,
            json!({"error": "this route takes a signed-in session, not an api key"}),
        ));
    };
    key_auth::authenticate_key(headers, token, scope, key_auth::Check::Cached)
        .await
        .map_err(|r| {
            let status = StatusCode::from_u16(r.status).unwrap_or(StatusCode::UNAUTHORIZED);
            let mut res = reply(status, json!({"error": r.reason}));
            if let Some(wait) = r.retry_after {
                res.headers_mut().insert(
                    axum::http::header::RETRY_AFTER,
                    wait.as_secs().max(1).into(),
                );
            }
            res
        })
}

#[allow(clippy::result_large_err)]
async fn caller_id(
    state: &AppState,
    headers: &HeaderMap,
    key_scope: Option<&str>,
) -> Result<Arc<jedi::jwt_cache::TokenInfo>, Response> {
    let token = extract_request_token(headers).ok_or_else(|| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "Missing authentication"}),
        )
    })?;
    if jedi::api_key::is_api_key(&token) {
        return by_key(headers, &token, key_scope).await;
    }

    let jwt = state.jwt.as_ref().ok_or_else(|| {
        reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "Auth service unavailable"}),
        )
    })?;

    jwt.verify_and_cache(&token).await.map_err(|e| {
        tracing::warn!(error = %e, "JWT verify failed");
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "Invalid or expired token"}),
        )
    })
}

/// `{user_id, username, is_staff}`, for client surfaces that gate on the
/// signed-in state. A failed lookup degrades to null / false, never an error.
async fn api_me(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let caller = match caller_id(&state, &headers, Some("profile:read")).await {
        Ok(info) => info,
        Err(resp) => return resp,
    };
    let user_id = caller.user_id.clone();
    // A key never carries staff power, so it never reports any.
    let by_key = key_auth::is_key(&caller);
    let (username, is_staff) = tokio::join!(
        async {
            match &state.profiles {
                Some(svc) => svc.get_username_by_id(&user_id).await.unwrap_or_else(|e| {
                    tracing::warn!("api_me username lookup failed: {}", e);
                    None
                }),
                None => None,
            }
        },
        async {
            match &state.forum {
                Some(svc) if !by_key => svc.is_staff(&user_id).await.unwrap_or(false),
                _ => false,
            }
        },
    );
    (
        StatusCode::OK,
        Json(wire::Caller {
            user_id,
            username,
            is_staff,
        }),
    )
        .into_response()
}

async fn api_me_staff(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let user_id = match caller_id(&state, &headers, None).await {
        Ok(info) => info.user_id.clone(),
        Err(resp) => return resp,
    };
    let Some(svc) = &state.forum else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "Forum service unavailable"}),
        );
    };
    match svc.is_staff(&user_id).await {
        Ok(is_staff) => {
            (StatusCode::OK, Json(wire::StaffCheck { is_staff, user_id })).into_response()
        }
        Err(e) => {
            tracing::warn!("forum.is_staff probe failed: {}", e);
            reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "staff check upstream error"}),
            )
        }
    }
}

/// The staff member linked to a Discord id, for staff callers only. Everyone who is not staff,
/// linked or not, is the same 404.
async fn staff_by_discord(
    State(state): State<AppStateRef>,
    Path(discord_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let caller = match caller_id(&state, &headers, None).await {
        Ok(info) => info.user_id.clone(),
        Err(resp) => return resp,
    };
    let (Some(profiles), Some(forum)) = (&state.profiles, &state.forum) else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "Staff lookup unavailable"}),
        );
    };
    let upstream = |e: String| {
        tracing::warn!("staff by discord id failed: {}", e);
        reply(
            StatusCode::BAD_GATEWAY,
            json!({"error": "staff check upstream error"}),
        )
    };
    match forum.is_staff(&caller).await {
        Ok(true) => {}
        Ok(false) => return reply(StatusCode::FORBIDDEN, json!({"error": "Staff only"})),
        Err(e) => return upstream(e),
    }
    if !(17..=20).contains(&discord_id.len()) || !discord_id.bytes().all(|b| b.is_ascii_digit()) {
        return reply(
            StatusCode::BAD_REQUEST,
            json!({"error": "Not a Discord user id"}),
        );
    }
    let not_staff = || reply(StatusCode::NOT_FOUND, json!({"error": "Not staff"}));
    let (user_id, username) = match profiles.claim_identity_by_discord_id(&discord_id).await {
        Ok(Some(linked)) => linked,
        Ok(None) => return not_staff(),
        Err(e) => return upstream(e.to_string()),
    };
    match forum.is_staff(&user_id).await {
        Ok(true) => (
            StatusCode::OK,
            Json(wire::Caller {
                user_id,
                username,
                is_staff: true,
            }),
        )
            .into_response(),
        Ok(false) => not_staff(),
        Err(e) => upstream(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::JwtCache;
    use crate::rentearth::{RentEarthCharacterSummary, RentEarthProfile};
    use axum::body::Body;
    use axum::http::Request;
    use base64::Engine;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn send(state: AppState, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
        let res = router(Arc::new(state)).oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    async fn fetch(state: AppState, uri: &str) -> (StatusCode, HeaderMap, String) {
        send(state, Request::get(uri).body(Body::empty()).unwrap()).await
    }

    fn json_of(body: &str) -> serde_json::Value {
        serde_json::from_str(body).unwrap()
    }

    /// A GoTrue on loopback that accepts any token as user `u1`, so the routes
    /// past verification can be reached without Supabase.
    async fn fake_gotrue() -> JwtCache {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async {
                Json(json!({"id": "u1", "email": "u1@kbve.com", "role": "authenticated"}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        JwtCache::new(format!("http://{addr}"), "anon".into())
    }

    fn token() -> String {
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(json!({"sub": "u1", "exp": 4_102_444_800_i64}).to_string());
        format!("e30.{claims}.sig")
    }

    fn keyed(method: &str, uri: &str, body: &str) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(
                header::AUTHORIZATION,
                "Bearer kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            )
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn a_key_reads_the_profile_and_changes_nothing() {
        for uri in ["/api/v1/profile/me", "/api/v1/me"] {
            let (status, _, body) = send(AppState::default(), keyed("GET", uri, "")).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}: {body}");
            assert_eq!(
                json_of(&body),
                json!({"error": "authentication unavailable"}),
                "{uri} goes to the key resolver"
            );
        }
        for (method, uri, body) in [
            (
                "POST",
                "/api/v1/profile/username",
                r#"{"username":"taken"}"#,
            ),
            ("GET", "/api/v1/me/staff", ""),
            (
                "GET",
                "/api/v1/profile/discord/184405311681986560/staff",
                "",
            ),
        ] {
            let (status, _, resp) = send(AppState::default(), keyed(method, uri, body)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {resp}");
        }
    }

    fn authed(method: &str, uri: &str, body: &str) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {}", token()))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn the_profile_sitemap_is_unavailable_without_a_database() {
        let (status, headers, _) = fetch(AppState::default(), "/sitemap-profiles.xml").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(headers[header::RETRY_AFTER], "300");
    }

    #[tokio::test]
    async fn health_is_ok() {
        let (status, _, body) = fetch(AppState::default(), "/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json_of(&body), json!({"status": "ok", "kv_l2": null}));
    }

    #[tokio::test]
    async fn test_profile_not_found() {
        let (status, headers, html) = fetch(AppState::default(), "/@testuser").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=60");
        assert_eq!(headers["x-robots-tag"], "noindex");
        assert!(html.contains("testuser"));
        assert!(html.contains("Profile Not Found") || html.contains("not found"));
    }

    #[tokio::test]
    async fn an_invalid_username_gets_the_not_found_page_as_a_400() {
        let (status, headers, html) = fetch(AppState::default(), "/@bad%20name!").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(headers["x-robots-tag"], "noindex");
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=60");
        assert!(
            headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        assert!(html.contains("Profile Not Found") || html.contains("not found"));
    }

    #[tokio::test]
    async fn a_name_in_another_case_goes_to_the_lowercase_page() {
        let (status, headers, _) = fetch(AppState::default(), "/@H0lyByte").await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
        assert_eq!(headers[header::LOCATION], "/@h0lybyte");
    }

    #[tokio::test]
    async fn a_trailing_slash_is_a_permanent_redirect() {
        for (from, to) in [
            ("/@user/", "/@user"),
            ("/@user/?tab=forum", "/@user?tab=forum"),
            ("/@bad%20name/", "/@bad%20name"),
            ("/api/v1/me/", "/api/v1/me"),
            ("/api/v1/me/staff/", "/api/v1/me/staff"),
        ] {
            let (status, headers, _) = fetch(AppState::default(), from).await;
            assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{from}");
            assert_eq!(headers[header::LOCATION], to, "{from}");
        }
    }

    #[tokio::test]
    async fn an_escaped_at_sign_goes_to_the_profile() {
        for (from, to) in [
            ("/%40user", "/@user"),
            ("/%40user/", "/@user"),
            ("/%40user?tab=forum", "/@user?tab=forum"),
        ] {
            let (status, headers, _) = fetch(AppState::default(), from).await;
            assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{from}");
            assert_eq!(headers[header::LOCATION], to, "{from}");
        }
    }

    #[tokio::test]
    async fn a_card_is_found_only_for_a_member() {
        let (status, headers, _) = fetch(AppState::default(), "/@User/card.jpg").await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
        assert_eq!(headers[header::LOCATION], "/@user/card.jpg");
        for uri in ["/@user/card.jpg", "/@bad%20name!/card.jpg"] {
            let (status, headers, _) = fetch(AppState::default(), uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
            assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=60");
        }
    }

    #[tokio::test]
    async fn the_profile_api_answers_in_json() {
        let (status, _, body) = fetch(AppState::default(), "/api/v1/profile/ab").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json_of(&body)["error"], "Invalid username format");

        let (status, headers, body) = fetch(AppState::default(), "/api/v1/profile/Holy").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=30");
        assert_eq!(
            json_of(&body),
            json!({"error": "Profile not found", "username": "holy"})
        );
    }

    #[tokio::test]
    async fn no_token_is_401() {
        let (status, _, body) = fetch(AppState::default(), "/api/v1/profile/me").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(&body)["error"], "Missing authentication");
        assert!(json_of(&body)["hint"].is_string());

        for uri in ["/api/v1/me", "/api/v1/me/staff"] {
            let (status, _, body) = fetch(AppState::default(), uri).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(json_of(&body), json!({"error": "Missing authentication"}));
        }

        let (status, _, _) = send(
            AppState::default(),
            Request::post("/api/v1/profile/username")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"username":"holy"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn an_unconfigured_verifier_is_503() {
        let (status, _, body) =
            send(AppState::default(), authed("GET", "/api/v1/profile/me", "")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "Authentication service unavailable"})
        );

        let (status, _, body) = send(AppState::default(), authed("GET", "/api/v1/me", "")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json_of(&body), json!({"error": "Auth service unavailable"}));
    }

    #[tokio::test]
    async fn an_unconfigured_profile_service_is_503() {
        let state = || async {
            AppState {
                jwt: Some(fake_gotrue().await),
                ..AppState::default()
            }
        };

        let (status, _, body) = send(state().await, authed("GET", "/api/v1/profile/me", "")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "Profile service unavailable"})
        );

        let (status, _, body) = send(
            state().await,
            authed("POST", "/api/v1/profile/username", r#"{"username":"holy"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "Profile service unavailable"})
        );

        let (status, _, body) = send(
            state().await,
            authed("POST", "/api/v1/profile/username", r#"{"username":"no"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json_of(&body)["error"], "Invalid username");

        let (status, _, body) = send(state().await, authed("GET", "/api/v1/me/staff", "")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "Forum service unavailable"})
        );
    }

    #[tokio::test]
    async fn an_appearance_write_is_checked_before_it_is_stored() {
        let (status, _, _) = send(
            AppState::default(),
            Request::put("/api/v1/profile/me/appearance")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let state = || async {
            AppState {
                jwt: Some(fake_gotrue().await),
                ..AppState::default()
            }
        };
        for (body, field) in [
            (
                r#"{"links":[{"kind":"github","handle":"kbve","url":"https://evil"}]}"#,
                "appearance",
            ),
            (
                r#"{"links":[{"kind":"github","handle":"https://evil"}]}"#,
                "links",
            ),
            (r##"{"colors":{"accent":"#FFF"}}"##, "colors.accent"),
            (r#"{"bio":"a\u0000b"}"#, "bio"),
            (r#"{"banner_photo_id":"../x"}"#, "banner_photo_id"),
            ("not json", "appearance"),
        ] {
            let (status, _, resp) = send(
                state().await,
                authed("PUT", "/api/v1/profile/me/appearance", body),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(json_of(&resp)["field"], field, "{body}");
        }

        let (status, _, resp) = send(
            state().await,
            authed(
                "PUT",
                "/api/v1/profile/me/appearance",
                r#"{"bio":"Hi","links":[{"kind":"github","handle":"kbve"}]}"#,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&resp),
            json!({"error": "Profile service unavailable"})
        );

        let (status, _, _) = send(
            state().await,
            authed("GET", "/api/v1/profile/me/appearance", ""),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn me_degrades_without_its_lookups() {
        let state = AppState {
            jwt: Some(fake_gotrue().await),
            ..AppState::default()
        };
        let (status, _, body) = send(state, authed("GET", "/api/v1/me", "")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            json_of(&body),
            json!({"user_id": "u1", "username": null, "is_staff": false})
        );
    }

    /// `u1` calls; Discord ids ending 01 and 02 link to `u2` and `u3`; `staff` lists who is staff.
    async fn staff_lookup(staff: &'static [&'static str], id: &str) -> (StatusCode, String) {
        let app = Router::new()
            .route(
                "/rest/v1/rpc/find_claim_identity_by_discord_id",
                post(|Json(b): Json<serde_json::Value>| async move {
                    let id = b["p_discord_id"].as_str().unwrap();
                    Json(match &id[id.len() - 2..] {
                        "01" => json!([{"user_id": "u2", "kbve_username": "ranger"}]),
                        "02" => json!([{"user_id": "u3", "kbve_username": "guest"}]),
                        _ => json!([]),
                    })
                }),
            )
            .route(
                "/rest/v1/rpc/is_staff",
                post(move |Json(b): Json<serde_json::Value>| async move {
                    Json(json!(staff.contains(&b["p_user_id"].as_str().unwrap())))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = || jedi::supabase::SupabaseConfig {
            url: format!("http://{addr}"),
            service_role_key: Some("service".into()),
        };
        let state = AppState {
            jwt: Some(fake_gotrue().await),
            profiles: Some(crate::profile::ProfileService::new(config()).unwrap()),
            forum: Some(crate::forum::ForumService::from_config(&config()).unwrap()),
            ..AppState::default()
        };
        let uri = format!("/api/v1/profile/discord/{id}/staff");
        let (status, _, body) = send(state, authed("GET", &uri, "")).await;
        (status, body)
    }

    #[tokio::test]
    async fn staff_look_up_staff_by_discord_id_and_nobody_else() {
        const STAFF: &[&str] = &["u1", "u2"];
        let (status, body) = staff_lookup(STAFF, "184405311681986501").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            json_of(&body),
            json!({"user_id": "u2", "username": "ranger", "is_staff": true})
        );

        let linked = staff_lookup(STAFF, "184405311681986502").await;
        let unknown = staff_lookup(STAFF, "184405311681986599").await;
        assert_eq!(linked.0, StatusCode::NOT_FOUND);
        assert_eq!(linked, unknown);

        let (status, _) = staff_lookup(STAFF, "not-an-id").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, body) = staff_lookup(&["u2"], "184405311681986501").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(!body.contains("ranger"));

        let uri = "/api/v1/profile/discord/184405311681986501/staff";
        let (status, _, _) = fetch(AppState::default(), uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn responses_carry_the_security_headers() {
        let (_, headers, _) = fetch(AppState::default(), "/health").await;
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(
            headers["referrer-policy"],
            "strict-origin-when-cross-origin"
        );
    }

    #[test]
    fn profile_json_lists_providers_in_a_fixed_order() {
        let profile = UserProfile {
            user_id: "u1".into(),
            username: "holy".into(),
            discord: None,
            github: Some(crate::profile::GithubInfo {
                id: "g1".into(),
                username: Some("hb".into()),
                avatar_url: None,
            }),
            twitch: Some(crate::profile::TwitchInfo {
                id: "t1".into(),
                username: Some("ht".into()),
                avatar_url: None,
                is_live: Some(true),
            }),
            google: true,
            rentearth: None,
            appearance: None,
            degraded: false,
        };
        assert_eq!(
            serde_json::to_value(public_profile(&profile)).unwrap(),
            json!({
                "username": "holy",
                "discord": null,
                "rentearth": null,
                "github": {"username": "hb", "avatar_url": null},
                "twitch": {"username": "ht", "avatar_url": null, "is_live": true},
                "connected_providers": ["github", "twitch", "google"],
                "provider_count": 3,
            })
        );
    }

    fn character(first_name: &str, level: i32, seen: &str) -> RentEarthCharacterSummary {
        RentEarthCharacterSummary {
            first_name: first_name.into(),
            display_name: format!("{first_name} of Haus holy"),
            level,
            last_login_at: Some(seen.into()),
        }
    }

    fn full_profile() -> UserProfile {
        UserProfile {
            user_id: "u1".into(),
            username: "holy".into(),
            discord: Some(crate::profile::DiscordInfo {
                id: "d1".into(),
                username: Some("hd".into()),
                avatar_url: None,
                is_guild_member: Some(true),
                guild_nickname: Some("nick".into()),
                joined_at: Some("2024-01-01".into()),
                role_ids: vec!["r1".into()],
                role_names: vec!["Mod".into()],
                is_boosting: Some(true),
            }),
            github: Some(crate::profile::GithubInfo {
                id: "g1".into(),
                username: Some("hb".into()),
                avatar_url: None,
            }),
            twitch: Some(crate::profile::TwitchInfo {
                id: "t1".into(),
                username: Some("ht".into()),
                avatar_url: None,
                is_live: None,
            }),
            google: false,
            rentearth: Some(RentEarthProfile {
                characters: vec![
                    character("Ann", 3, "2026-01-01"),
                    character("Bo", 9, "2026-02-01"),
                ],
            }),
            appearance: None,
            degraded: false,
        }
    }

    #[test]
    fn the_public_profile_shows_names_and_level_not_ids_or_game_state() {
        let public = serde_json::to_value(public_profile(&full_profile())).unwrap();
        assert_eq!(
            public["discord"],
            json!({"username": "hd", "avatar_url": null, "is_guild_member": true, "role_names": ["Mod"]})
        );
        assert_eq!(
            public["rentearth"],
            json!({"active_character": {"summary": {"display_name": "Bo of Haus holy", "level": 9}}})
        );

        let text = public.to_string();
        for hidden in [
            "user_id",
            "\"id\"",
            "role_ids",
            "guild_nickname",
            "joined_at",
            "is_boosting",
            "position",
            "core_stats",
            "derived_stats",
            "appearance\"",
            "gold",
            "last_login_at",
            "playtime",
            "harbor",
        ] {
            assert!(!text.contains(hidden), "{hidden} in {text}");
        }
    }

    #[test]
    fn the_owner_also_gets_the_account_ids() {
        let caller = jedi::jwt_cache::TokenInfo {
            user_id: "u1".into(),
            kbve_username: "holy".into(),
            email: Some("a@b.c".into()),
            role: "authenticated".into(),
            staff_permissions: 0,
            expires_at: 0,
            verified_at: std::time::Instant::now(),
        };
        let own = serde_json::to_value(owner_profile(&full_profile(), &caller)).unwrap();
        assert_eq!(own["profile_exists"], true);
        assert_eq!(own["email"], "a@b.c");
        assert_eq!(own["user_id"], "u1");
        assert_eq!(own["discord"]["id"], "d1");
        assert_eq!(own["discord"]["role_ids"], json!(["r1"]));
        assert_eq!(own["github"]["id"], "g1");
        assert_eq!(own["twitch"]["id"], "t1");
        assert_eq!(own["discord"]["username"], "hd");
    }
}
