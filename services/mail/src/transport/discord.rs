use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Query, Request},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use jedi::state::pg::PgCluster;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::OnceCell;
use tracing::warn;

use super::supa::error;

const DEFAULT_LIMIT: u32 = 10;
// Discord's cap on options in one select menu, which is what the bot renders
// these into.
const MAX_LIMIT: u32 = 25;

#[derive(Deserialize)]
pub struct ThreadsQuery {
    pub discord_id: String,
    #[serde(default)]
    pub limit: Option<u32>,
}

pub fn router() -> Router {
    Router::new()
        .route("/internal/discord/threads", get(threads))
        .layer(
            tower::ServiceBuilder::new()
                .layer(axum::middleware::from_fn(discord_auth))
                .layer(tower_http::timeout::TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(10),
                )),
        )
}

async fn discord_auth(request: Request, next: Next) -> Result<Response, StatusCode> {
    match bearer_authorized(request.headers()) {
        None => {
            warn!("MAIL_DISCORD_SECRET not configured — refusing discord inbox call");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
        Some(false) => Err(StatusCode::UNAUTHORIZED),
        Some(true) => Ok(next.run(request).await),
    }
}

fn bearer_authorized(headers: &HeaderMap) -> Option<bool> {
    let secret = std::env::var("MAIL_DISCORD_SECRET").ok()?;
    if secret.is_empty() {
        return None;
    }
    let expected = format!("Bearer {secret}");
    Some(
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map(|v| super::hooks::ct_eq(v, &expected))
            .unwrap_or(false),
    )
}

fn is_snowflake(id: &str) -> bool {
    (15..=25).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

// The pool authenticates as mail_discord, which can execute one function and
// nothing else, so it is built on first use rather than at boot: a deployment
// without the credential still serves every other route.
async fn cluster() -> Option<Arc<PgCluster>> {
    static CLUSTER: OnceCell<Arc<PgCluster>> = OnceCell::const_new();
    std::env::var("KBVE_PG_RW_URL").ok()?;
    CLUSTER
        .get_or_try_init(PgCluster::from_env)
        .await
        .inspect_err(|e| warn!(error = %e, "mail_discord pool failed to build"))
        .ok()
        .cloned()
}

async fn threads(Query(q): Query<ThreadsQuery>) -> Response {
    if !is_snowflake(&q.discord_id) {
        return error(StatusCode::BAD_REQUEST, "discord_id must be a snowflake").into_response();
    }
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as i32;

    let Some(cluster) = cluster().await else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "discord inbox not configured",
        )
        .into_response();
    };
    // The function records the read, so it runs on the primary.
    let conn = match cluster.write().await {
        Ok(conn) => conn,
        Err(e) => {
            warn!(error = %e, "mail_discord connection unavailable");
            return error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
                .into_response();
        }
    };
    // ::text so the jsonb crosses as a string, without a serde feature on
    // tokio-postgres.
    let row = match conn
        .query_one(
            "SELECT mail_discord.thread_list($1, $2)::text",
            &[&q.discord_id, &limit],
        )
        .await
    {
        Ok(row) => row,
        Err(e) => {
            warn!(error = %e, "mail_discord.thread_list failed");
            return error(StatusCode::BAD_GATEWAY, "mail store error").into_response();
        }
    };
    match serde_json::from_str::<Value>(row.get::<_, &str>(0)) {
        Ok(v) => Json(v).into_response(),
        Err(_) => error(
            StatusCode::BAD_GATEWAY,
            "mail store returned malformed json",
        )
        .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use serial_test::serial;
    use tower::ServiceExt;

    async fn status_of(auth: Option<&str>, query: &str) -> StatusCode {
        let mut req = Request::builder().uri(format!("/internal/discord/threads?{query}"));
        if let Some(auth) = auth {
            req = req.header(header::AUTHORIZATION, auth);
        }
        router()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    #[test]
    fn snowflakes_are_digits_of_discord_length() {
        assert!(is_snowflake("123456789012345678"));
        assert!(!is_snowflake("12345678901234"));
        assert!(!is_snowflake("12345678901234567890123456"));
        assert!(!is_snowflake("12345678901234567a"));
        assert!(!is_snowflake(""));
    }

    #[tokio::test]
    #[serial]
    async fn refuses_every_call_while_the_secret_is_unset() {
        unsafe { std::env::remove_var("MAIL_DISCORD_SECRET") };
        let s = status_of(Some("Bearer anything"), "discord_id=123456789012345678").await;
        assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    #[serial]
    async fn rejects_a_wrong_or_missing_bearer() {
        unsafe { std::env::set_var("MAIL_DISCORD_SECRET", "s3cret") };
        assert_eq!(
            status_of(Some("Bearer nope"), "discord_id=123456789012345678").await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            status_of(None, "discord_id=123456789012345678").await,
            StatusCode::UNAUTHORIZED
        );
        unsafe { std::env::remove_var("MAIL_DISCORD_SECRET") };
    }

    #[tokio::test]
    #[serial]
    async fn an_authorized_call_without_a_pool_is_unavailable_not_an_error() {
        unsafe {
            std::env::set_var("MAIL_DISCORD_SECRET", "s3cret");
            std::env::remove_var("KBVE_PG_RW_URL");
        }
        assert_eq!(
            status_of(Some("Bearer s3cret"), "discord_id=123456789012345678").await,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            status_of(Some("Bearer s3cret"), "discord_id=nope").await,
            StatusCode::BAD_REQUEST
        );
        unsafe { std::env::remove_var("MAIL_DISCORD_SECRET") };
    }
}
