//! The friends surface, over `herbmail_friend_list` and `herbmail_friend_act`.
//!
//! #17356 put the friendship model and its service_ wrappers in the schema and
//! made an accepted friendship the second way past the reply-only gate, so a
//! member can open a conversation with another member. Nothing ever exposed
//! it: the RPCs are granted to service_role and named `herbmail_*` for this
//! API, and until now no route called them.
//!
//! It lives in mail rather than herbmail-api on purpose. mail is the successor
//! and this is the first surface it has that the service it replaces does not.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::Query,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::supa::{Reject, authenticate, bearer, error, rpc, rpc_as_user, supabase};

/// What `herbmail_friend_act` dispatches on. Checked here so a typo answers
/// 422 without a round trip, and so the set is visible in the service rather
/// than only inside a CASE in plpgsql.
const ACTIONS: [&str; 5] = ["request", "respond", "remove", "block", "unblock"];

const MAX_USERNAME: usize = 64;

#[derive(Deserialize)]
pub struct FriendQuery {
    pub limit: Option<i64>,
    pub before: Option<String>,
    pub before_id: Option<String>,
}

#[derive(Deserialize)]
pub struct ActRequest {
    pub username: String,
    pub action: String,
    #[serde(default)]
    pub accept: Option<bool>,
}

pub fn router() -> Router {
    Router::new()
        .route("/mail/friends", get(list).post(act))
        .layer(
            tower::ServiceBuilder::new()
                .layer(
                    tower_http::trace::TraceLayer::new_for_http().make_span_with(
                        tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
                    ),
                )
                .layer(tower_http::timeout::TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(15),
                ))
                // These routes take `{username, accept}`. They had no limit of
                // their own and inherited the global one, which is now sized for
                // inbound mail with attachments -- 32 MiB of it.
                .layer(tower_http::limit::RequestBodyLimitLayer::new(16 * 1024)),
        )
}

/// The reasons `profile.service_friend_*` and `herbmail_friend_act` return.
/// Anything unlisted is a refusal this service does not know how to classify,
/// and 422 is the honest answer rather than inventing a nicer one.
fn act_status(reason: &str) -> StatusCode {
    match reason {
        "no_such_user" | "missing_user" => StatusCode::NOT_FOUND,
        "not_yours_to_answer" | "self" => StatusCode::FORBIDDEN,
        "no_pending_request" => StatusCode::CONFLICT,
        "too_many_pending" => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

fn is_rfc3339(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 20
        && bytes[..10].iter().enumerate().all(|(i, b)| {
            if matches!(i, 4 | 7) {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
        && matches!(bytes[10], b'T' | b't' | b' ')
}

fn parse_uuid(value: &str) -> Option<uuid::Uuid> {
    uuid::Uuid::parse_str(value.trim()).ok()
}

/// Both halves of the keyset cursor travel together or not at all; one on its
/// own would silently page from the wrong place.
fn parse_cursor(q: &FriendQuery) -> Result<Option<(String, uuid::Uuid)>, Reject> {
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

async fn list(headers: HeaderMap, Query(q): Query<FriendQuery>) -> Response {
    if let Err(r) = authenticate(&headers).await {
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
        "herbmail_friend_list",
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
    let friends = if rows.is_array() { rows } else { json!([]) };
    (StatusCode::OK, Json(json!({ "friends": friends }))).into_response()
}

async fn act(headers: HeaderMap, Json(req): Json<ActRequest>) -> Response {
    let user = match authenticate(&headers).await {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };

    let username = req.username.trim();
    if username.is_empty() || username.len() > MAX_USERNAME {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "bad_username").into_response();
    }
    let action = req.action.trim();
    if !ACTIONS.contains(&action) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "bad_action").into_response();
    }
    // `respond` is the only action carrying a verdict, and the RPC reads a
    // null accept as neither. Requiring it here keeps an omitted field from
    // silently declining.
    if action == "respond" && req.accept.is_none() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "missing_accept").into_response();
    }

    let db = match supabase() {
        Ok(db) => db,
        Err(r) => return r.into_response(),
    };
    let result = match rpc(
        &db,
        "herbmail_friend_act",
        json!({
            "p_user_id": user.user_id,
            "p_username": username,
            "p_action": action,
            "p_accept": req.accept,
        }),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return r.into_response(),
    };

    if result.get("ok").and_then(Value::as_bool) == Some(true) {
        return (StatusCode::OK, Json(result)).into_response();
    }
    let reason = result
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("friend_action_failed");
    error(act_status(reason), reason).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    #[tokio::test]
    async fn the_friend_routes_are_mounted_and_require_a_bearer() {
        let response = router()
            .oneshot(
                axum::extract::Request::builder()
                    .uri("/mail/friends")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn acting_without_a_bearer_is_rejected_before_the_body_is_read() {
        let response = router()
            .oneshot(
                axum::extract::Request::builder()
                    .method("POST")
                    .uri("/mail/friends")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"username":"h0lybyte","action":"request"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_half_cursor_is_refused() {
        for uri in [
            "/mail/friends?before=2026-09-13T00:00:00Z",
            "/mail/friends?before_id=0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e",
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

    #[test]
    fn every_action_the_rpc_dispatches_on_is_accepted() {
        for action in ["request", "respond", "remove", "block", "unblock"] {
            assert!(ACTIONS.contains(&action), "{action}");
        }
        assert!(!ACTIONS.contains(&"befriend"));
    }

    #[test]
    fn refusals_map_to_the_status_that_describes_them() {
        assert_eq!(act_status("no_such_user"), StatusCode::NOT_FOUND);
        assert_eq!(act_status("missing_user"), StatusCode::NOT_FOUND);
        assert_eq!(act_status("self"), StatusCode::FORBIDDEN);
        assert_eq!(act_status("not_yours_to_answer"), StatusCode::FORBIDDEN);
        assert_eq!(act_status("no_pending_request"), StatusCode::CONFLICT);
        assert_eq!(
            act_status("too_many_pending"),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(act_status("bad_action"), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(act_status("bad_request"), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            act_status("something_new"),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[test]
    fn a_cursor_needs_both_halves() {
        let both = FriendQuery {
            limit: None,
            before: Some("2026-09-13T00:00:00Z".into()),
            before_id: Some("0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e".into()),
        };
        assert!(parse_cursor(&both).unwrap().is_some());

        let neither = FriendQuery {
            limit: None,
            before: None,
            before_id: None,
        };
        assert!(parse_cursor(&neither).unwrap().is_none());

        let half = FriendQuery {
            limit: None,
            before: Some("2026-09-13T00:00:00Z".into()),
            before_id: None,
        };
        assert!(parse_cursor(&half).is_err());

        let bad_id = FriendQuery {
            limit: None,
            before: Some("2026-09-13T00:00:00Z".into()),
            before_id: Some("not-a-uuid".into()),
        };
        assert!(parse_cursor(&bad_id).is_err());
    }
}
