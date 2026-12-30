use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{post, put},
};
use serde::Deserialize;
use serde_json::json;

use crate::discord::{Lookup, User, avatar_url};
use crate::http::{
    AppStateRef, act, bad_request, failed, is_language, is_snowflake, passed, reply, token,
    unavailable, upstream_error, user_id, within_limit,
};
use crate::state::AppState;

pub fn routes() -> Router<AppStateRef> {
    Router::new()
        .route("/api/v1/ballot/bots", post(submit_bot))
        .route("/api/v1/ballot/bots/{id}", put(update_bot))
        .route("/api/v1/ballot/bots/{id}/stats", post(post_stats))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BotRequest {
    bot_id: Option<String>,
    name: Option<String>,
    summary: String,
    description: Option<String>,
    banner_url: Option<String>,
    #[serde(default)]
    categories: Vec<i16>,
    #[serde(default)]
    tags: Vec<String>,
    slug: Option<String>,
    language: Option<String>,
    invite_permissions: Option<i64>,
    prefix: Option<String>,
    support_invite: Option<String>,
    website_url: Option<String>,
    source_url: Option<String>,
    captcha_token: Option<String>,
}

async fn submit_bot(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Result<Json<BotRequest>, JsonRejection>,
) -> Response {
    match put_bot(&state, None, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

async fn update_bot(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<BotRequest>, JsonRejection>,
) -> Response {
    match put_bot(&state, Some(&id), &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

/// A new bot takes a captcha and an edit does not, as with servers. Who
/// owns an application Discord tells no one else, so a new bot waits on
/// staff; what Discord does vouch for is that the id is a bot.
#[allow(clippy::result_large_err)]
async fn put_bot(
    state: &AppState,
    path_id: Option<&str>,
    headers: &HeaderMap,
    body: Result<Json<BotRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request(
            "Expected {bot_id, summary, captcha_token, ...}",
        ));
    };
    let bot_id = match (path_id, req.bot_id.as_deref()) {
        (Some(p), Some(b)) if p != b => {
            return Err(bad_request("bot_id does not match the path"));
        }
        (Some(p), _) => p.to_string(),
        (None, Some(b)) => b.to_string(),
        (None, None) => return Err(bad_request("bot_id is required")),
    };
    if !is_snowflake(&bot_id) {
        return Err(bad_request("bot_id must be a Discord snowflake"));
    }
    let language = req.language.as_deref().map(str::to_ascii_lowercase);
    if !is_language(language.as_deref()) {
        return Err(bad_request("language must be a two-letter code"));
    }
    let captcha_token = req.captcha_token.as_deref().map(str::trim).unwrap_or("");
    let fresh = path_id.is_none();
    if fresh && captcha_token.is_empty() {
        return Err(bad_request("captcha_token is required"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(ballot), Some(discord)) = (&state.jwt, &state.ballot, &state.discord)
    else {
        return Err(unavailable());
    };
    let owner_id = user_id(jwt, token).await?;
    if fresh {
        let Some(captcha) = &state.captcha else {
            return Err(unavailable());
        };
        passed(captcha, captcha_token).await?;
    }
    let bot: User = match discord.user(&bot_id).await {
        Ok(Lookup::Found(u)) if u.bot => u,
        Ok(_) => return Err(bad_request("That ID is not a Discord bot.")),
        Err(e) => {
            tracing::warn!("bot lookup failed: {}", e);
            return Err(upstream_error());
        }
    };
    let name = req
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| bot.username.clone());
    Ok(act(
        ballot,
        "service_put_bot",
        json!({
            "p_owner_id": owner_id,
            "p_bot_id": bot_id,
            "p_name": name,
            "p_summary": req.summary,
            "p_description": req.description,
            "p_icon_url": avatar_url(&bot),
            "p_banner_url": req.banner_url,
            "p_categories": req.categories,
            "p_tags": req.tags,
            "p_slug": req.slug,
            "p_language": language,
            "p_invite_permissions": req.invite_permissions.unwrap_or(0),
            "p_prefix": req.prefix,
            "p_support_invite": req.support_invite,
            "p_website_url": req.website_url,
            "p_source_url": req.source_url,
        }),
    )
    .await)
}

/// Lenient on purpose: bot libraries post their own extra fields here.
#[derive(Deserialize)]
struct StatsRequest {
    server_count: i64,
    shard_count: Option<i32>,
}

async fn post_stats(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<StatsRequest>, JsonRejection>,
) -> Response {
    match stats_inner(&state, &id, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

/// The listing's hook secret is the bot's key, sent raw as bot lists take
/// it, never as a Bearer: no user is signed in here.
#[allow(clippy::result_large_err)]
async fn stats_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: Result<Json<StatsRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    if !is_snowflake(id) {
        return Err(bad_request("bot id must be a Discord snowflake"));
    }
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {server_count, shard_count?}"));
    };
    if req.server_count < 0 || req.shard_count.is_some_and(|s| s < 0) {
        return Err(bad_request("counts cannot be negative"));
    }
    let secret = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(secret) = secret else {
        return Err(refused());
    };
    let Some(ballot) = &state.ballot else {
        return Err(unavailable());
    };
    match ballot
        .rpc_scalar(
            "service_post_bot_stats",
            json!({
                "p_bot_id": id,
                "p_secret": secret,
                "p_server_count": req.server_count,
                "p_shard_count": req.shard_count.unwrap_or(0),
            }),
        )
        .await
    {
        Ok(v) if v.as_bool() == Some(true) => Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(_) => Err(refused()),
        Err(e) => Err(failed("service_post_bot_stats", &e)),
    }
}

fn refused() -> Response {
    reply(
        StatusCode::UNAUTHORIZED,
        json!({"error": "Unknown bot or wrong key"}),
    )
}

#[cfg(test)]
mod tests {
    use crate::testkit::{BOT, HUMAN, called, missing, mock, ok, request, send};
    use axum::http::{StatusCode, header};
    use serde_json::{Value, json};

    fn put_bot(function: &str, _: &Value) -> (StatusCode, Value) {
        match function {
            "service_put_bot" => {
                ok(json!([{"success": true, "bot_id": BOT, "message": "Pending."}]))
            }
            _ => missing(),
        }
    }

    fn bot(id: &str) -> Value {
        json!({"bot_id": id, "summary": "A bot", "captcha_token": "pass"})
    }

    #[tokio::test]
    async fn a_bot_is_submitted_under_its_discord_name() {
        let (state, calls) = mock(put_bot).await;
        let (status, _) = send(
            state,
            request("POST", "/api/v1/ballot/bots", true, Some(bot(BOT))),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let args = &called(&calls, "service_put_bot")[0];
        assert_eq!(args["p_owner_id"], "u1");
        assert_eq!(args["p_name"], "Botty");
        assert_eq!(
            args["p_icon_url"],
            format!("https://cdn.discordapp.com/avatars/{BOT}/av.png")
        );
    }

    #[tokio::test]
    async fn a_person_or_nobody_is_not_a_bot() {
        for id in [HUMAN, "900000000000000999"] {
            let (state, calls) = mock(put_bot).await;
            let (status, body) = send(
                state,
                request("POST", "/api/v1/ballot/bots", true, Some(bot(id))),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{id}");
            assert_eq!(body["error"], "That ID is not a Discord bot.");
            assert!(called(&calls, "service_put_bot").is_empty());
        }
    }

    #[tokio::test]
    async fn a_new_bot_needs_a_captcha_and_an_edit_does_not() {
        let (state, calls) = mock(put_bot).await;
        let mut body = bot(BOT);
        body["captcha_token"] = json!("fail");
        let (status, _) = send(
            state,
            request("POST", "/api/v1/ballot/bots", true, Some(body)),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(calls.lock().unwrap().is_empty());

        let (state, calls) = mock(put_bot).await;
        let (status, _) = send(
            state,
            request(
                "PUT",
                &format!("/api/v1/ballot/bots/{BOT}"),
                true,
                Some(json!({"summary": "Still a bot", "name": "Renamed"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(called(&calls, "service_put_bot")[0]["p_name"], "Renamed");
    }

    fn stats_answer(_: &str, args: &Value) -> (StatusCode, Value) {
        ok(json!(args["p_secret"] == "right"))
    }

    fn stats(key: Option<&str>) -> axum::http::Request<axum::body::Body> {
        let mut req = request(
            "POST",
            &format!("/api/v1/ballot/bots/{BOT}/stats"),
            false,
            Some(json!({"server_count": 120, "shard_id": 0})),
        );
        if let Some(k) = key {
            req.headers_mut()
                .insert(header::AUTHORIZATION, k.parse().unwrap());
        }
        req
    }

    #[tokio::test]
    async fn bot_stats_are_keyed_by_the_listing_secret() {
        let (state, calls) = mock(stats_answer).await;
        let (status, _) = send(state, stats(Some("right"))).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            called(&calls, "service_post_bot_stats"),
            vec![
                json!({"p_bot_id": BOT, "p_secret": "right", "p_server_count": 120, "p_shard_count": 0})
            ]
        );

        let (state, _) = mock(stats_answer).await;
        let (status, _) = send(state, stats(Some("wrong"))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (state, calls) = mock(stats_answer).await;
        let (status, _) = send(state, stats(None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(calls.lock().unwrap().is_empty());
    }
}
