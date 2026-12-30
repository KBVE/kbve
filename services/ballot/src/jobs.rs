use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::discord::{Discord, Lookup, icon_url};
use crate::state::AppState;
use crate::vote::{Ballot, is_missing};

/// What a loop does while its functions are not in production yet.
const NOT_YET: Duration = Duration::from_secs(600);
/// Under the bot's global rate limit with room left for the routes.
const PACE: Duration = Duration::from_secs(1);

pub fn spawn(state: Arc<AppState>) {
    tokio::spawn(every(
        state.clone(),
        "refresh",
        Duration::from_secs(60),
        refresh_pass,
    ));
    tokio::spawn(every(
        state.clone(),
        "reminders",
        Duration::from_secs(300),
        remind_pass,
    ));
    tokio::spawn(every(
        state.clone(),
        "vanity-sweep",
        Duration::from_secs(3600),
        sweep_pass,
    ));
    tokio::spawn(every(
        state,
        "ad-sweep",
        Duration::from_secs(600),
        ad_sweep_pass,
    ));
}

type Passing<'a> = Pin<Box<dyn Future<Output = Result<usize, String>> + Send + 'a>>;
type Pass = for<'a> fn(&'a Ballot, &'a Discord) -> Passing<'a>;

fn refresh_pass<'a>(ballot: &'a Ballot, discord: &'a Discord) -> Passing<'a> {
    Box::pin(refresh_once(ballot, discord, PACE))
}

fn sweep_pass<'a>(ballot: &'a Ballot, _: &'a Discord) -> Passing<'a> {
    Box::pin(sweep_once(ballot))
}

fn ad_sweep_pass<'a>(ballot: &'a Ballot, _: &'a Discord) -> Passing<'a> {
    Box::pin(ad_sweep_once(ballot))
}

fn remind_pass<'a>(ballot: &'a Ballot, discord: &'a Discord) -> Passing<'a> {
    Box::pin(remind_once(ballot, discord, PACE))
}

async fn every(state: Arc<AppState>, name: &'static str, period: Duration, pass: Pass) {
    let (Some(ballot), Some(discord)) = (&state.ballot, &state.discord) else {
        return;
    };
    let mut told = false;
    loop {
        match pass(ballot, discord).await {
            Ok(n) => {
                told = false;
                if n > 0 {
                    tracing::debug!(job = name, n, "pass done");
                }
                tokio::time::sleep(period).await;
            }
            Err(e) if is_missing(&e) => {
                if !told {
                    tracing::info!(
                        job = name,
                        "not in the database yet, retrying in 10 min: {}",
                        e
                    );
                    told = true;
                }
                tokio::time::sleep(NOT_YET).await;
            }
            Err(e) => {
                tracing::warn!(job = name, "pass failed: {}", e);
                tokio::time::sleep(period).await;
            }
        }
    }
}

#[derive(Deserialize)]
struct Stale {
    server_id: String,
    invite_code: String,
}

/// Re-reads the invites read longest ago. A Discord error is skipped rather
/// than counted, so an outage or a 429 never marks a live invite dead.
pub async fn refresh_once(
    ballot: &Ballot,
    discord: &Discord,
    pace: Duration,
) -> Result<usize, String> {
    let stale: Vec<Stale> = ballot
        .rpc_rows("service_stale_servers", json!({ "p_limit": 10 }))
        .await?;
    let n = stale.len();
    for (i, s) in stale.into_iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(pace).await;
        }
        let args = match discord.invite(&s.invite_code).await {
            Ok(Lookup::Found(g)) if g.id == s.server_id => json!({
                "p_server_id": s.server_id,
                "p_alive": true,
                "p_icon_url": icon_url(&g),
                "p_member_count": g.member_count,
                "p_presence_count": g.presence_count,
            }),
            Ok(_) => json!({ "p_server_id": s.server_id, "p_alive": false }),
            Err(e) => {
                tracing::debug!(server = s.server_id, "invite refresh skipped: {}", e);
                continue;
            }
        };
        ballot.rpc_scalar("service_refresh_server", args).await?;
    }
    Ok(n)
}

#[derive(Deserialize)]
struct Swept {
    unlisted: i64,
    released: i64,
    skipped: i64,
    /// Absent until the free-names migration has run.
    #[serde(default)]
    settled: i64,
}

/// Settles free names, takes lapsed names off the market and releases those
/// past their hold.
pub async fn sweep_once(ballot: &Ballot) -> Result<usize, String> {
    let swept: Swept = ballot.rpc("service_vanity_sweep", json!({})).await?;
    if swept.unlisted + swept.released + swept.skipped + swept.settled > 0 {
        tracing::info!(
            unlisted = swept.unlisted,
            released = swept.released,
            skipped = swept.skipped,
            settled = swept.settled,
            "vanity sweep"
        );
    }
    Ok((swept.unlisted + swept.released + swept.settled) as usize)
}

#[derive(Deserialize)]
struct AdSwept {
    started: i64,
    ended: i64,
    refunded: i64,
}

/// Starts and ends ad periods and refunds bookings still unreviewed 24 hours
/// past their start.
pub async fn ad_sweep_once(ballot: &Ballot) -> Result<usize, String> {
    let swept: AdSwept = ballot.rpc("service_ad_sweep", json!({})).await?;
    let n = swept.started + swept.ended + swept.refunded;
    if n > 0 {
        tracing::info!(
            started = swept.started,
            ended = swept.ended,
            refunded = swept.refunded,
            "ad sweep"
        );
    }
    Ok(n as usize)
}

#[derive(Deserialize)]
struct Due {
    user_id: String,
    discord_id: Option<String>,
    listing_id: String,
    slug: Option<String>,
    name: String,
    vote_at: String,
}

/// Marked reminded whether or not the DM went through: Discord refuses a DM
/// to anyone who shares no guild with the bot, and a retry would only ask
/// again every five minutes.
pub async fn remind_once(
    ballot: &Ballot,
    discord: &Discord,
    pace: Duration,
) -> Result<usize, String> {
    let due: Vec<Due> = ballot
        .rpc_rows("service_due_reminders", json!({ "p_limit": 50 }))
        .await?;
    let n = due.len();
    for (i, d) in due.into_iter().enumerate() {
        if let Some(discord_id) = &d.discord_id {
            if i > 0 {
                tokio::time::sleep(pace).await;
            }
            let at = d.slug.as_deref().unwrap_or(&d.listing_id);
            let content = format!(
                "You can vote for **{}** on discord.sh again: https://discord.sh/s/{at}",
                d.name
            );
            if let Err(e) = discord.dm(discord_id, &content).await {
                tracing::debug!(user = d.user_id, "reminder not delivered: {}", e);
            }
        }
        ballot
            .rpc_scalar(
                "service_mark_reminded",
                json!({
                    "p_user_id": d.user_id,
                    "p_listing_id": d.listing_id,
                    "p_vote_at": d.vote_at,
                }),
            )
            .await?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{LISTING, called, missing, mock, ok};
    use axum::http::StatusCode;
    use serde_json::Value;

    fn stale(function: &str, _: &Value) -> (StatusCode, Value) {
        match function {
            "service_stale_servers" => ok(json!([
                {"server_id": LISTING, "invite_code": "ours"},
                {"server_id": "900000000000000010", "invite_code": "theirs"},
                {"server_id": "900000000000000011", "invite_code": "dead"},
                {"server_id": "900000000000000012", "invite_code": "flaky"},
            ])),
            _ => ok(Value::Null),
        }
    }

    #[tokio::test]
    async fn a_refresh_marks_live_dead_and_skips_unknown() {
        let (state, calls) = mock(stale).await;
        let (ballot, discord) = (state.ballot.unwrap(), state.discord.unwrap());
        assert_eq!(refresh_once(&ballot, &discord, Duration::ZERO).await, Ok(4));
        assert_eq!(
            called(&calls, "service_refresh_server"),
            vec![
                json!({
                    "p_server_id": LISTING, "p_alive": true,
                    "p_icon_url": format!("https://cdn.discordapp.com/icons/{LISTING}/abc.png"),
                    "p_member_count": 42, "p_presence_count": 7,
                }),
                json!({"p_server_id": "900000000000000010", "p_alive": false}),
                json!({"p_server_id": "900000000000000011", "p_alive": false}),
            ]
        );
    }

    #[tokio::test]
    async fn a_reminder_is_marked_whether_or_not_it_could_be_sent() {
        let (state, calls) = mock(|function, _| match function {
            "service_due_reminders" => ok(json!([
                {"user_id": "u1", "discord_id": "123", "listing_id": LISTING,
                 "slug": "ours", "name": "Our Guild", "vote_at": "2026-10-30T00:00:00Z"},
                {"user_id": "u2", "discord_id": null, "listing_id": LISTING,
                 "slug": null, "name": "Our Guild", "vote_at": "2026-10-30T01:00:00Z"},
            ])),
            _ => ok(Value::Null),
        })
        .await;
        let (ballot, discord) = (state.ballot.unwrap(), state.discord.unwrap());
        assert_eq!(remind_once(&ballot, &discord, Duration::ZERO).await, Ok(2));
        assert_eq!(
            called(&calls, "discord:channel"),
            vec![json!({"recipient_id": "123"})]
        );
        assert_eq!(called(&calls, "service_mark_reminded").len(), 2);
    }

    #[tokio::test]
    async fn a_pass_before_the_migration_reports_it_missing() {
        let (state, _) = mock(|_, _| missing()).await;
        let (ballot, discord) = (state.ballot.unwrap(), state.discord.unwrap());
        let err = refresh_once(&ballot, &discord, Duration::ZERO)
            .await
            .unwrap_err();
        assert!(is_missing(&err), "{err}");
    }

    #[tokio::test]
    async fn an_ad_sweep_counts_what_it_moved() {
        let (state, calls) = mock(|function, _| match function {
            "service_ad_sweep" => ok(json!([{"started": 2, "ended": 1, "refunded": 1}])),
            _ => ok(Value::Null),
        })
        .await;
        let ballot = state.ballot.unwrap();
        assert_eq!(ad_sweep_once(&ballot).await, Ok(4));
        assert_eq!(called(&calls, "service_ad_sweep"), vec![json!({})]);
    }

    #[tokio::test]
    async fn an_ad_sweep_before_the_migration_reports_it_missing() {
        let (state, _) = mock(|_, _| missing()).await;
        let err = ad_sweep_once(&state.ballot.unwrap()).await.unwrap_err();
        assert!(is_missing(&err), "{err}");
    }
}
