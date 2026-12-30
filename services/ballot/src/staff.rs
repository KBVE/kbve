use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::http::{AppStateRef, act, bad_request, caller, failed, is_snowflake};
use crate::state::AppState;

/// Every function here checks is_moderator itself, so the only thing this
/// layer owes them is a staff id taken from the verified token. No address
/// limit: a moderator clearing a queue would run into the voters' one.
pub fn routes() -> Router<AppStateRef> {
    Router::new()
        .route("/api/v1/ballot/staff/queue", get(queue))
        .route(
            "/api/v1/ballot/staff/listings/{id}/status",
            post(set_status),
        )
        .route("/api/v1/ballot/staff/listings/{id}/dismiss", post(dismiss))
        .route("/api/v1/ballot/staff/listings/{id}/feature", post(feature))
        .route(
            "/api/v1/ballot/staff/reviews/{id}/status",
            post(set_review_status),
        )
}

async fn queue(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let (ballot, staff) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match ballot
        .rpc_rows::<Value>(
            "service_staff_queue",
            json!({ "p_staff_id": staff, "p_limit": 50 }),
        )
        .await
    {
        Ok(queue) => Json(json!({ "queue": queue })).into_response(),
        Err(e) => failed("service_staff_queue", &e),
    }
}

/// Validated before the token is checked, so a malformed call costs nothing
/// upstream; `args` gets the staff id last, and only from the token.
#[allow(clippy::result_large_err)]
async fn staff_act(
    state: &AppState,
    headers: &HeaderMap,
    function: &str,
    mut args: Value,
) -> Result<Response, Response> {
    let (ballot, staff) = caller(state, headers).await?;
    args["p_staff_id"] = json!(staff);
    Ok(act(ballot, function, args).await)
}

#[allow(clippy::result_large_err)]
fn listing(id: &str) -> Result<(), Response> {
    if is_snowflake(id) {
        Ok(())
    } else {
        Err(bad_request("listing id must be a Discord snowflake"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusRequest {
    status: i16,
    note: Option<String>,
}

async fn set_status(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<StatusRequest>, JsonRejection>,
) -> Response {
    let run = async {
        listing(&id)?;
        let Ok(Json(req)) = body else {
            return Err(bad_request("Expected {status, note?}"));
        };
        if !(1..=4).contains(&req.status) {
            return Err(bad_request("status must be 1 to 4"));
        }
        staff_act(
            &state,
            &headers,
            "service_staff_set_status",
            json!({ "p_listing_id": id, "p_status": req.status, "p_note": req.note }),
        )
        .await
    };
    match run.await {
        Ok(r) | Err(r) => r,
    }
}

async fn dismiss(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let run = async {
        listing(&id)?;
        staff_act(
            &state,
            &headers,
            "service_staff_dismiss_reports",
            json!({ "p_listing_id": id }),
        )
        .await
    };
    match run.await {
        Ok(r) | Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeatureRequest {
    until: Option<String>,
}

/// `YYYY-MM-DDTHH:MM`, then whatever RFC 3339 allows; Postgres reads the rest.
fn looks_like_rfc3339(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 20
        && b.len() <= 40
        && [4, 7].iter().all(|&i| b[i] == b'-')
        && matches!(b[10], b'T' | b't' | b' ')
        && b[13] == b':'
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15]
            .iter()
            .all(|&i| b[i].is_ascii_digit())
}

async fn feature(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<FeatureRequest>, JsonRejection>,
) -> Response {
    let run = async {
        listing(&id)?;
        let Ok(Json(req)) = body else {
            return Err(bad_request("Expected {until}"));
        };
        if req.until.as_deref().is_some_and(|u| !looks_like_rfc3339(u)) {
            return Err(bad_request("until must be an RFC 3339 time or null"));
        }
        staff_act(
            &state,
            &headers,
            "service_staff_feature",
            json!({ "p_listing_id": id, "p_until": req.until }),
        )
        .await
    };
    match run.await {
        Ok(r) | Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewStatusRequest {
    status: i16,
}

async fn set_review_status(
    State(state): State<AppStateRef>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReviewStatusRequest>, JsonRejection>,
) -> Response {
    let run = async {
        if !(1..=32).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(bad_request("Expected a review id"));
        }
        let Ok(Json(req)) = body else {
            return Err(bad_request("Expected {status}"));
        };
        if !matches!(req.status, 1 | 3) {
            return Err(bad_request("status must be 1 or 3"));
        }
        staff_act(
            &state,
            &headers,
            "service_staff_set_review_status",
            json!({ "p_review_id": id, "p_status": req.status }),
        )
        .await
    };
    match run.await {
        Ok(r) | Err(r) => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{LISTING, called, mock, ok, request, send};
    use axum::http::StatusCode;

    fn done(_: &str, _: &Value) -> (StatusCode, Value) {
        ok(json!([{"success": true, "message": "ok"}]))
    }

    #[tokio::test]
    async fn staff_act_as_the_verified_user_only() {
        let uri = format!("/api/v1/ballot/staff/listings/{LISTING}/status");
        let (state, calls) = mock(done).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                &uri,
                true,
                Some(json!({"status": 3, "p_staff_id": "someone-else"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls.lock().unwrap().is_empty());

        let (state, calls) = mock(done).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                &uri,
                true,
                Some(json!({"status": 3, "note": "spam"})),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            called(&calls, "service_staff_set_status"),
            vec![json!({
                "p_listing_id": LISTING, "p_status": 3, "p_note": "spam", "p_staff_id": "u1"
            })]
        );

        let (state, calls) = mock(done).await;
        let (status, _) = send(
            state,
            request("GET", "/api/v1/ballot/staff/queue", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_queue_is_read_for_the_caller() {
        let (state, calls) = mock(|_, _| ok(json!([]))).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/staff/queue", true, None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"queue": []}));
        assert_eq!(
            called(&calls, "service_staff_queue"),
            vec![json!({"p_staff_id": "u1", "p_limit": 50})]
        );
    }

    #[test]
    fn until_must_look_like_a_time() {
        assert!(looks_like_rfc3339("2026-11-01T00:00:00Z"));
        assert!(looks_like_rfc3339("2026-11-01T00:00:00.123+02:00"));
        assert!(!looks_like_rfc3339("tomorrow"));
        assert!(!looks_like_rfc3339("2026-11-01"));
    }
}
