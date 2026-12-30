use std::collections::HashMap;
use std::time::Instant;

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;

use crate::discord::{Discord, Guild, INVITE_PERMISSIONS, Lookup, owned};
use crate::http::{
    AppStateRef, bad_request, is_snowflake, reply, token, unavailable, upstream_error, user_id,
};
use crate::limit::client_ip;
use crate::state::AppState;
use crate::vote::Ballot;

pub fn routes() -> Router<AppStateRef> {
    Router::new()
        .route("/api/v1/ballot/me/guilds", post(my_guilds))
        .route("/api/v1/ballot/me/guilds/{id}/bot", get(bot_present))
}

/// The provider token rides in a body rather than a query, so it stays out
/// of access logs; deny_unknown_fields as everywhere else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuildsRequest {
    provider_token: String,
}

/// Its own budget: a picker left open polls, and the address budget in
/// `within_limit` guards votes and submissions. Counted per address as well as
/// per account, or a stack of throwaway accounts spends the bot's Discord
/// standing, which a guild the bot is not in costs a 403 of.
#[allow(clippy::result_large_err)]
fn within_reads(state: &AppState, headers: &HeaderMap, user_id: &str) -> Result<(), Response> {
    let address = format!("addr:{}", client_ip(headers));
    let now = Instant::now();
    state
        .reads
        .check(user_id, now)
        .and_then(|()| state.reads.check(&address, now))
        .map_err(|retry| {
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, retry.to_string())],
                Json(json!({"error": "Too many requests. Try again shortly."})),
            )
                .into_response()
        })
}

/// A refused Discord token is not a refused session: the visitor is still
/// signed in, and the page asks them to reconnect Discord rather than sign in.
fn reconnect(error: &str) -> Response {
    reply(
        StatusCode::CONFLICT,
        json!({ "error": error, "reconnect": true }),
    )
}

async fn my_guilds(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Result<Json<GuildsRequest>, JsonRejection>,
) -> Response {
    match my_guilds_inner(&state, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn my_guilds_inner(
    state: &AppState,
    headers: &HeaderMap,
    body: Result<Json<GuildsRequest>, JsonRejection>,
) -> Result<Response, Response> {
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {provider_token}"));
    };
    let provider_token = req.provider_token.trim();
    if provider_token.is_empty() || provider_token.len() > 256 {
        return Err(bad_request("provider_token is required"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(ballot), Some(discord)) = (&state.jwt, &state.ballot, &state.discord)
    else {
        return Err(unavailable());
    };
    let user_id = user_id(jwt, token).await?;
    within_reads(state, headers, &user_id)?;

    let (discord_user, guilds) = match discord.user_guilds(provider_token).await {
        Ok(Lookup::Found(found)) => found,
        Ok(Lookup::Missing) => return Err(reconnect("Your Discord sign-in has expired.")),
        Err(e) => {
            tracing::warn!("user guilds failed: {}", e);
            return Err(upstream_error());
        }
    };
    // Someone else's token would list someone else's guilds under this
    // account; the linked identity is what the token must belong to.
    match ballot.discord_id_of(&user_id).await {
        Ok(Some(linked)) if linked == discord_user => {}
        Ok(_) => {
            return Err(reconnect(
                "That Discord account is not the one linked to you.",
            ));
        }
        Err(e) => {
            tracing::warn!("discord id lookup failed: {}", e);
            return Err(upstream_error());
        }
    }

    let mine = owned(guilds);
    let ids: Vec<&str> = mine.iter().map(|g| g.id.as_str()).collect();
    // Either flag missing costs a badge, not the list.
    let (listed, bot) = tokio::join!(ballot.listed_among(&ids), discord.bot_guild_ids());
    let listed: HashMap<String, String> = listed
        .inspect_err(|e| tracing::warn!("listed lookup failed: {}", e))
        .unwrap_or_default()
        .into_iter()
        .map(|l| (l.listing_id, l.owner_id))
        .collect();
    let bot = bot
        .inspect_err(|e| tracing::warn!("bot guild list failed: {}", e))
        .unwrap_or_default();

    let mut out = Vec::with_capacity(mine.len());
    for g in &mine {
        let present = bot.contains(&g.id);
        let invite = if present {
            None
        } else {
            discord
                .bot_invite_url(&g.id, INVITE_PERMISSIONS)
                .await
                .inspect_err(|e| tracing::warn!("bot invite url: {}", e))
                .ok()
        };
        out.push(json!({
            "id": g.id,
            "name": g.name,
            "icon_url": g.icon.as_ref().map(|h| format!("https://cdn.discordapp.com/icons/{}/{h}.png", g.id)),
            "member_count": g.approximate_member_count,
            "presence_count": g.approximate_presence_count,
            "listed": listed.contains_key(&g.id),
            "mine": listed.get(&g.id) == Some(&user_id),
            "bot": present,
            "bot_invite_url": invite,
        }));
    }
    Ok(Json(json!({ "guilds": out })).into_response())
}

async fn bot_present(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    match bot_present_inner(&state, &id, &headers).await {
        Ok(r) | Err(r) => r,
    }
}

// Asked directly rather than from the cached list: this is the poll that
// watches for the bot arriving, and a minute-old list would miss it.
#[allow(clippy::result_large_err)]
async fn bot_present_inner(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
) -> Result<Response, Response> {
    if !is_snowflake(id) {
        return Err(bad_request("server id must be a Discord snowflake"));
    }
    let token = token(headers)?;
    let (Some(jwt), Some(discord)) = (&state.jwt, &state.discord) else {
        return Err(unavailable());
    };
    let user_id = user_id(jwt, token).await?;
    within_reads(state, headers, &user_id)?;
    match discord.guild(id).await {
        Ok(found) => {
            Ok(Json(json!({ "present": matches!(found, Lookup::Found(_)) })).into_response())
        }
        Err(e) => {
            tracing::warn!("bot presence failed: {}", e);
            Err(upstream_error())
        }
    }
}

/// A listing picked rather than pasted: the bot is in the guild, Discord
/// names its owner, and only that owner has the bot make the invite. Checked
/// before the invite is made, so nobody else's pick leaves one behind.
#[allow(clippy::result_large_err)]
pub(crate) async fn invite_by_bot(
    ballot: &Ballot,
    discord: &Discord,
    user_id: &str,
    guild_id: &str,
) -> Result<(Guild, String), Response> {
    // `bot_present` tells the page not to watch for an arrival that already
    // happened: re-adding only changes what the bot may do.
    let add_bot = |error: &str, url: Option<String>, present: bool| {
        reply(
            StatusCode::CONFLICT,
            json!({ "success": false, "error": error, "bot_invite_url": url, "bot_present": present }),
        )
    };
    let invite_url = || async {
        discord
            .bot_invite_url(guild_id, INVITE_PERMISSIONS)
            .await
            .inspect_err(|e| tracing::warn!("bot invite url: {}", e))
            .ok()
    };

    let guild = match discord.guild(guild_id).await {
        Ok(Lookup::Found(g)) => g,
        Ok(Lookup::Missing) => {
            return Err(add_bot(
                "Add the discord.sh bot to your server, or paste an invite.",
                invite_url().await,
                false,
            ));
        }
        Err(e) => {
            tracing::warn!("guild lookup failed: {}", e);
            return Err(upstream_error());
        }
    };
    let Some(owner) = guild.owner_id.as_deref() else {
        tracing::warn!(guild = guild_id, "guild came back without an owner");
        return Err(upstream_error());
    };
    match ballot.discord_id_of(user_id).await {
        Ok(Some(linked)) if linked == owner => {}
        Ok(Some(_)) => {
            return Err(reply(
                StatusCode::FORBIDDEN,
                json!({ "success": false, "error": "Only the owner of this Discord server can list it without an invite." }),
            ));
        }
        Ok(None) => {
            return Err(reply(
                StatusCode::FORBIDDEN,
                json!({ "success": false, "error": "Sign in with Discord to list a server you own." }),
            ));
        }
        Err(e) => {
            tracing::warn!("discord id lookup failed: {}", e);
            return Err(upstream_error());
        }
    }
    match discord.create_invite(&guild).await {
        Ok(Some(code)) => Ok((guild, code)),
        Ok(None) => Err(add_bot(
            "The bot cannot make an invite in any channel. Paste an invite instead, or re-add the bot with the Create Invite permission.",
            invite_url().await,
            true,
        )),
        Err(e) => {
            tracing::warn!("invite creation failed: {}", e);
            Err(upstream_error())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limit::IpLimit;
    use std::time::Duration;

    fn from(ip: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", ip.parse().unwrap());
        headers
    }

    #[test]
    fn throwaway_accounts_share_their_address_budget() {
        let state = AppState {
            reads: IpLimit::new(1, Duration::from_secs(600)),
            ..AppState::default()
        };
        assert!(within_reads(&state, &from("9.9.9.9"), "a").is_ok());
        let refused = within_reads(&state, &from("9.9.9.9"), "b").unwrap_err();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(within_reads(&state, &from("8.8.8.8"), "c").is_ok());
    }
}
