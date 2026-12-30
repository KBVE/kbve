//! discord.sh/<name>: long names free, short ones rented and tradeable, as
//! inventory items.
//!
//! Every rule lives in the `service_vanity_*` functions; this layer checks
//! shapes, takes the caller from the verified token, and passes the
//! database's own answer back.

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::http::{
    AppStateRef, act, bad_request, caller, failed, is_snowflake, reply, unavailable, within_limit,
};
use crate::state::AppState;

pub fn routes() -> Router<AppStateRef> {
    Router::new()
        .route("/api/v1/ballot/vanities", post(claim))
        .route("/api/v1/ballot/vanities/{name}", get(check))
        .route("/api/v1/ballot/vanities/{name}/resolve", get(resolve))
        .route("/api/v1/ballot/vanities/{name}/renew", post(renew))
        .route("/api/v1/ballot/vanities/{name}/listing", put(attach))
        .route("/api/v1/ballot/me/vanities", get(mine))
        .route(
            "/api/v1/ballot/staff/vanities/{name}/reclaim",
            post(reclaim),
        )
        .route("/api/v1/ballot/staff/vanities/{name}/grant", post(grant))
}

/// The database's rule, loosely: enough to refuse junk before a round trip.
fn name_of(raw: &str) -> Option<String> {
    let name = raw.trim().to_ascii_lowercase();
    ((2..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
    .then_some(name)
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

#[allow(clippy::result_large_err)]
fn named(raw: &str) -> Result<String, Response> {
    name_of(raw)
        .ok_or_else(|| bad_request("A name is 2 to 32 lowercase letters, digits and hyphens."))
}

#[allow(clippy::result_large_err)]
fn listing(id: Option<&str>) -> Result<(), Response> {
    match id {
        Some(id) if !is_snowflake(id) => Err(bad_request("listing_id must be a listing id")),
        _ => Ok(()),
    }
}

async fn check(State(state): State<AppStateRef>, Path(name): Path<String>) -> Response {
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    let Some(name) = name_of(&name) else {
        return Json(json!({
            "name": name,
            "available": false,
            "rent": null,
            "message": "A name is 2 to 32 lowercase letters, digits and hyphens.",
        }))
        .into_response();
    };
    match ballot
        .rpc::<Value>("service_vanity_check", json!({ "p_name": name }))
        .await
    {
        Ok(row) => Json(row).into_response(),
        Err(e) => failed("service_vanity_check", &e),
    }
}

/// Where a name sends a visitor; discordsh-web asks this for discord.sh/<name>.
async fn resolve(State(state): State<AppStateRef>, Path(name): Path<String>) -> Response {
    let Some(ballot) = &state.ballot else {
        return unavailable();
    };
    let not_here = || {
        reply(
            StatusCode::NOT_FOUND,
            json!({"error": "No listing at that name"}),
        )
    };
    let Some(name) = name_of(&name) else {
        return not_here();
    };
    match ballot
        .rpc_rows::<Value>("service_vanity_resolve", json!({ "p_name": name }))
        .await
    {
        Ok(rows) => match rows.into_iter().next() {
            Some(row) => Json(row).into_response(),
            None => not_here(),
        },
        Err(e) => failed("service_vanity_resolve", &e),
    }
}

async fn mine(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let (ballot, user) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match ballot
        .rpc_rows::<Value>("service_vanity_mine", json!({ "p_user_id": user }))
        .await
    {
        Ok(vanities) => Json(json!({ "vanities": vanities })).into_response(),
        Err(e) => failed("service_vanity_mine", &e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimRequest {
    name: String,
    listing_id: Option<String>,
}

async fn claim(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Result<Json<ClaimRequest>, JsonRejection>,
) -> Response {
    match claim_inner(&state, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn claim_inner(
    state: &AppState,
    headers: &HeaderMap,
    body: Result<Json<ClaimRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {name, listing_id?}"));
    };
    let name = named(&req.name)?;
    listing(req.listing_id.as_deref())?;
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_vanity_claim",
        json!({ "p_user_id": user, "p_name": name, "p_listing_id": req.listing_id }),
    )
    .await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewRequest {
    months: i32,
    /// One per order: a repeat with the same key is paid once.
    idempotency_key: String,
    /// What the holder was shown for all the months; the database refuses any
    /// other price, and a renewal that carries none.
    expected_total: Option<i64>,
    expected_currency: Option<String>,
}

async fn renew(
    State(state): State<AppStateRef>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Result<Json<RenewRequest>, JsonRejection>,
) -> Response {
    match renew_inner(&state, &name, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn renew_inner(
    state: &AppState,
    name: &str,
    headers: &HeaderMap,
    body: Result<Json<RenewRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    let name = named(name)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request(
            "Expected {months, idempotency_key, expected_total, expected_currency}",
        ));
    };
    if !(1..=12).contains(&req.months) {
        return Err(bad_request("Renew for 1 to 12 months."));
    }
    if !is_uuid(&req.idempotency_key) {
        return Err(bad_request("idempotency_key must be a uuid"));
    }
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_vanity_renew",
        json!({
            "p_user_id": user,
            "p_name": name,
            "p_months": req.months,
            "p_idempotency_key": req.idempotency_key,
            "p_expected_total": req.expected_total,
            "p_expected_currency": req.expected_currency,
        }),
    )
    .await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachRequest {
    listing_id: Option<String>,
}

async fn attach(
    State(state): State<AppStateRef>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Result<Json<AttachRequest>, JsonRejection>,
) -> Response {
    match attach_inner(&state, &name, &headers, body).await {
        Ok(r) | Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn attach_inner(
    state: &AppState,
    name: &str,
    headers: &HeaderMap,
    body: Result<Json<AttachRequest>, JsonRejection>,
) -> Result<Response, Response> {
    within_limit(state, headers)?;
    let name = named(name)?;
    let Ok(Json(req)) = body else {
        return Err(bad_request("Expected {listing_id}"));
    };
    listing(req.listing_id.as_deref())?;
    let (ballot, user) = caller(state, headers).await?;
    Ok(act(
        ballot,
        "service_vanity_attach",
        json!({ "p_user_id": user, "p_name": name, "p_listing_id": req.listing_id }),
    )
    .await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReclaimRequest {
    reason: String,
    reserve: Option<bool>,
}

async fn reclaim(
    State(state): State<AppStateRef>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Result<Json<ReclaimRequest>, JsonRejection>,
) -> Response {
    let Some(name) = name_of(&name) else {
        return bad_request("Not a name");
    };
    let Ok(Json(req)) = body else {
        return bad_request("Expected {reason, reserve?}");
    };
    let (ballot, staff) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    act(
        ballot,
        "service_staff_vanity_reclaim",
        json!({
            "p_staff_id": staff,
            "p_name": name,
            "p_reason": req.reason,
            "p_reserve": req.reserve.unwrap_or(true),
        }),
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantRequest {
    user_id: Option<String>,
    months: i32,
    listing_id: Option<String>,
}

async fn grant(
    State(state): State<AppStateRef>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Result<Json<GrantRequest>, JsonRejection>,
) -> Response {
    let Some(name) = name_of(&name) else {
        return bad_request("Not a name");
    };
    let Ok(Json(req)) = body else {
        return bad_request("Expected {user_id?, months, listing_id?}");
    };
    if req.user_id.as_deref().is_some_and(|u| !is_uuid(u)) {
        return bad_request("user_id must be a uuid");
    }
    if let Err(r) = listing(req.listing_id.as_deref()) {
        return r;
    }
    let (ballot, staff) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    act(
        ballot,
        "service_staff_vanity_grant",
        json!({
            "p_staff_id": staff,
            "p_name": name,
            "p_user_id": req.user_id.unwrap_or_else(|| staff.clone()),
            "p_months": req.months,
            "p_listing_id": req.listing_id,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{LISTING, called, missing, mock, ok, request, send};

    #[test]
    fn a_name_is_lowercase_letters_digits_and_hyphens() {
        assert_eq!(name_of(" MC ").as_deref(), Some("mc"));
        assert!(name_of("a").is_none());
        assert!(name_of("has space").is_none());
        assert!(name_of("dot.name").is_none());
        assert!(name_of(&"a".repeat(33)).is_none());
    }

    #[test]
    fn a_user_id_is_a_uuid() {
        assert!(is_uuid("d9000000-0000-4000-8000-000000000001"));
        assert!(!is_uuid("d9000000000040008000000000000001"));
        assert!(!is_uuid("zz000000-0000-4000-8000-000000000001"));
    }

    fn answer(function: &str, _: &Value) -> (StatusCode, Value) {
        match function {
            "service_vanity_claim" => ok(json!([{
                "success": true, "name": "mc", "paid_until": "2026-12-01T00:00:00Z",
                "message": "discord.sh/mc is yours, paid until 1 Dec 2026."
            }])),
            "service_vanity_resolve" => ok(json!([{
                "listing_id": LISTING, "kind": "server", "slug": "kbve", "invite_code": "z6"
            }])),
            "service_vanity_mine" => ok(json!([{ "name": "mc", "state": "active" }])),
            "service_vanity_check" => ok(json!([{
                "name": "longname", "available": true, "rent": 0,
                "message": "discord.sh/longname is available at no cost while it points at a live listing."
            }])),
            _ => missing(),
        }
    }

    #[tokio::test]
    async fn a_check_passes_the_databases_rent_on() {
        let (state, _) = mock(answer).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/vanities/longname", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["rent"], 0);
        assert_eq!(body["available"], true);
    }

    #[tokio::test]
    async fn a_claim_is_signed_by_the_token_not_the_body() {
        let (state, calls) = mock(answer).await;
        let (status, body) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities",
                true,
                Some(json!({ "name": "MC", "listing_id": LISTING })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["name"], "mc");
        assert_eq!(
            called(&calls, "service_vanity_claim"),
            vec![json!({ "p_user_id": "u1", "p_name": "mc", "p_listing_id": LISTING })]
        );

        let (state, calls) = mock(answer).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities",
                true,
                Some(json!({ "name": "mc", "user_id": "someone-else" })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(called(&calls, "service_vanity_claim").is_empty());
    }

    #[tokio::test]
    async fn signed_out_nothing_is_claimed() {
        let (state, calls) = mock(answer).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities",
                false,
                Some(json!({ "name": "mc" })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(called(&calls, "service_vanity_claim").is_empty());
    }

    #[tokio::test]
    async fn a_name_resolves_or_is_not_found() {
        let (state, _) = mock(answer).await;
        let (status, body) = send(
            state,
            request("GET", "/api/v1/ballot/vanities/MC/resolve", false, None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["slug"], "kbve");

        let (state, calls) = mock(answer).await;
        let (status, _) = send(
            state,
            request(
                "GET",
                "/api/v1/ballot/vanities/no.dots/resolve",
                false,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(called(&calls, "service_vanity_resolve").is_empty());
    }

    #[tokio::test]
    async fn renewing_is_one_to_twelve_months() {
        let (state, calls) = mock(answer).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities/mc/renew",
                true,
                Some(json!({
                    "months": 13, "idempotency_key": "d9000000-0000-4000-8000-000000000001"
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(called(&calls, "service_vanity_renew").is_empty());
    }

    #[tokio::test]
    async fn a_renewal_carries_its_key() {
        fn renewed(function: &str, _: &Value) -> (StatusCode, Value) {
            match function {
                "service_vanity_renew" => ok(json!([{ "success": true, "name": "mc" }])),
                _ => missing(),
            }
        }
        let key = "d9000000-0000-4000-8000-000000000001";
        let (state, calls) = mock(renewed).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities/mc/renew",
                true,
                Some(json!({
                    "months": 3, "idempotency_key": key,
                    "expected_total": 3000, "expected_currency": "credits",
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            called(&calls, "service_vanity_renew"),
            vec![json!({
                "p_user_id": "u1", "p_name": "mc", "p_months": 3, "p_idempotency_key": key,
                "p_expected_total": 3000, "p_expected_currency": "credits",
            })]
        );

        let (state, calls) = mock(renewed).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities/mc/renew",
                true,
                Some(json!({ "months": 1, "idempotency_key": "not-a-uuid" })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(called(&calls, "service_vanity_renew").is_empty());
    }

    #[tokio::test]
    async fn a_renewal_without_a_price_is_the_databases_to_refuse() {
        fn refused(function: &str, _: &Value) -> (StatusCode, Value) {
            match function {
                "service_vanity_renew" => ok(json!([{
                    "success": false, "name": "mc", "message": "not the price you were shown",
                    "price_changed": { "rent": 700, "total": 2100, "currency": "credits" },
                }])),
                _ => missing(),
            }
        }
        let (state, calls) = mock(refused).await;
        let (status, body) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities/mc/renew",
                true,
                Some(json!({
                    "months": 3, "idempotency_key": "d9000000-0000-4000-8000-000000000001"
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["price_changed"]["total"], 2100);
        let [sent] = &called(&calls, "service_vanity_renew")[..] else {
            panic!("asked once");
        };
        assert_eq!(sent["p_expected_total"], Value::Null);
        assert_eq!(sent["p_expected_currency"], Value::Null);
    }

    #[tokio::test]
    async fn a_renewal_without_a_key_is_refused() {
        let (state, calls) = mock(|_, _| ok(json!([{ "success": true }]))).await;
        let (status, _) = send(
            state,
            request(
                "POST",
                "/api/v1/ballot/vanities/mc/renew",
                true,
                Some(json!({ "months": 1 })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(called(&calls, "service_vanity_renew").is_empty());
    }

    #[tokio::test]
    async fn before_the_migration_it_says_not_yet() {
        let (state, _) = mock(|_, _| missing()).await;
        let (status, _) = send(
            state,
            request("GET", "/api/v1/ballot/me/vanities", true, None),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }
}
