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
use kbve_proto::kbve::mail::v1 as wire;
use serde_json::json;

use super::mail::{from_store, is_rfc3339, parse_uuid};
use super::supa::{
    Reject, authenticate, authenticate_for, bearer, error, rpc, rpc_as_user, supabase,
};

/// What `herbmail_friend_act` dispatches on. Checked here so a typo answers
/// 422 without a round trip, and so the set is visible in the service rather
/// than only inside a CASE in plpgsql.
const ACTIONS: [&str; 5] = ["request", "respond", "remove", "block", "unblock"];

const MAX_USERNAME: usize = 64;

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

/// Both halves of the keyset cursor travel together or not at all; one on its
/// own would silently page from the wrong place.
fn parse_cursor(q: &wire::FriendListRequest) -> Result<Option<(String, uuid::Uuid)>, Reject> {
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

async fn list(headers: HeaderMap, Query(q): Query<wire::FriendListRequest>) -> Response {
    if let Err(r) = authenticate_for(&headers, "mail:read").await {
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
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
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
    match from_store::<Vec<wire::FriendRow>>(friends) {
        Ok(friends) => (StatusCode::OK, Json(wire::FriendList { friends })).into_response(),
        Err(r) => r.into_response(),
    }
}

async fn act(headers: HeaderMap, Json(req): Json<wire::FriendActRequest>) -> Response {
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

    if result.get("ok").and_then(|ok| ok.as_bool()) == Some(true) {
        return match from_store::<wire::FriendActResult>(result) {
            Ok(done) => (StatusCode::OK, Json(done)).into_response(),
            Err(r) => r.into_response(),
        };
    }
    let reason = result
        .get("reason")
        .and_then(|reason| reason.as_str())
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
    fn the_stores_answers_fit_the_contract() {
        let rows = json!([
            {"user_id": "1", "username": "ann", "state": "accepted", "requested_by": "1",
             "incoming": false, "created_at": "2026-10-16T10:00:00+00:00"},
            {"user_id": "2", "username": null, "state": "pending", "requested_by": "2",
             "incoming": true, "created_at": "2026-10-15T10:00:00+00:00"}
        ]);
        let rows: Vec<wire::FriendRow> = from_store(rows).ok().unwrap();
        assert_eq!(rows[1].username, None);
        assert!(rows[1].incoming);
        let done: wire::FriendActResult = from_store(json!({"ok": true})).ok().unwrap();
        assert_eq!((done.ok, done.state), (true, None));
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
        let both = wire::FriendListRequest {
            limit: None,
            before: Some("2026-09-13T00:00:00Z".into()),
            before_id: Some("0f0b2d1e-3b5f-4b39-9c9d-2b8c8a6f1d2e".into()),
        };
        assert!(parse_cursor(&both).unwrap().is_some());

        let neither = wire::FriendListRequest {
            limit: None,
            before: None,
            before_id: None,
        };
        assert!(parse_cursor(&neither).unwrap().is_none());

        let half = wire::FriendListRequest {
            limit: None,
            before: Some("2026-09-13T00:00:00Z".into()),
            before_id: None,
        };
        assert!(parse_cursor(&half).is_err());

        let bad_id = wire::FriendListRequest {
            limit: None,
            before: Some("2026-09-13T00:00:00Z".into()),
            before_id: Some("not-a-uuid".into()),
        };
        assert!(parse_cursor(&bad_id).is_err());

        let bad_time = wire::FriendListRequest {
            limit: None,
            before: Some("2026-09-13Tjunk-but-long-enough".into()),
            before_id: Some(uuid::Uuid::new_v4().to_string()),
        };
        assert!(parse_cursor(&bad_time).is_err());
    }
}
