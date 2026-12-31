//! The Stripe credit on-ramp, and the only code that talks to Stripe: reqwest
//! and a hand-checked webhook signature rather than an SDK. Both routes 503
//! without their keys, so builds and e2e need no live Stripe.

use std::sync::Arc;

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, KeyInit, Mac};
use kbve::wallet::WalletError;
use kbve_proto::kbve::wallet::v1 as wire;
use serde_json::json;
use sha2::Sha256;

use crate::auth::resolve_user;
use crate::state::AppState;
use crate::wallet::{invalidate_caller_cache, service_unavailable};

type AppStateRef = Arc<AppState>;
type HmacSha256 = Hmac<Sha256>;

/// `(pack_id, credits, unit_amount_cents)`. The database holds the
/// authoritative copy and derives the grant from it; this one decides only
/// what a checkout may be created for and which webhooks are worth applying.
const PACKS: &[(&str, i64, i64)] = &[
    ("small", 100, 100),
    ("medium", 550, 500),
    ("large", 1200, 1000),
];

/// Stripe's own libraries default to five minutes.
pub const SIGNATURE_TOLERANCE_SECS: i64 = 300;

pub fn pack(pack_id: &str) -> Option<(i64, i64)> {
    PACKS
        .iter()
        .find(|(id, _, _)| *id == pack_id)
        .map(|(_, credits, cents)| (*credits, *cents))
}

fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

pub async fn checkout(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::TopupCheckoutRequest>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let stripe = &state.stripe;
    let Some(secret) = stripe.secret_key.clone() else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "stripe not configured"}),
        );
    };
    let Some((credits, cents)) = pack(&body.pack_id) else {
        return reply(StatusCode::BAD_REQUEST, json!({"error": "unknown pack"}));
    };

    let form: Vec<(&str, String)> = vec![
        ("mode", "payment".to_string()),
        ("success_url", stripe.success_url.clone()),
        ("cancel_url", stripe.cancel_url.clone()),
        ("line_items[0][quantity]", "1".to_string()),
        ("line_items[0][price_data][currency]", "usd".to_string()),
        ("line_items[0][price_data][unit_amount]", cents.to_string()),
        (
            "line_items[0][price_data][product_data][name]",
            format!("{credits} KBVE credits"),
        ),
        ("metadata[user_id]", user_id.to_string()),
        ("metadata[pack_id]", body.pack_id.clone()),
        ("metadata[credits]", credits.to_string()),
    ];

    let resp = stripe
        .http
        .post(format!("{}/v1/checkout/sessions", stripe.api_base))
        .basic_auth(secret, Option::<String>::None)
        .form(&form)
        .send()
        .await;
    match resp {
        Ok(r) if r.status().is_success() => {
            let Ok(v) = r.json::<serde_json::Value>().await else {
                return reply(
                    StatusCode::BAD_GATEWAY,
                    json!({"error": "stripe response parse failed"}),
                );
            };
            match v.get("url").and_then(|u| u.as_str()) {
                Some(url) => Json(wire::TopupCheckoutResponse {
                    checkout_url: url.to_string(),
                })
                .into_response(),
                None => reply(
                    StatusCode::BAD_GATEWAY,
                    json!({"error": "stripe session missing url"}),
                ),
            }
        }
        Ok(r) => {
            tracing::error!("stripe checkout create failed: {}", r.status());
            reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "stripe checkout failed"}),
            )
        }
        Err(e) => {
            tracing::error!("stripe checkout request error: {}", e);
            reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "stripe request error"}),
            )
        }
    }
}

/// A `Stripe-Signature` header against the raw payload: an HMAC over
/// `"{t}.{body}"` that any one `v1=` may match, and a `t` within the
/// tolerance of `now` so a captured delivery cannot be replayed later.
pub fn verify_signature(secret: &str, sig_header: &str, payload: &[u8], now: i64) -> bool {
    let mut timestamp: Option<&str> = None;
    let mut v1s: Vec<&str> = Vec::new();
    for part in sig_header.split(',') {
        let mut kv = part.splitn(2, '=');
        match (kv.next(), kv.next()) {
            (Some("t"), Some(t)) => timestamp = Some(t),
            (Some("v1"), Some(v)) => v1s.push(v),
            _ => {}
        }
    }
    let Some(t) = timestamp else { return false };
    let Ok(signed_at) = t.parse::<i64>() else {
        return false;
    };
    if now.abs_diff(signed_at) > SIGNATURE_TOLERANCE_SECS as u64 {
        return false;
    }
    let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(t.as_bytes());
    mac.update(b".");
    mac.update(payload);
    let expected = mac.finalize().into_bytes();
    let expected_hex: String = expected.iter().map(|b| format!("{b:02x}")).collect();
    v1s.iter().any(|v| {
        v.len() == expected_hex.len()
            && v.bytes()
                .zip(expected_hex.bytes())
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0
    })
}

/// Errors that can never succeed on a retry. Acked, so Stripe does not retry
/// for days and then disable the endpoint.
fn is_permanent(e: &WalletError) -> bool {
    matches!(
        e,
        WalletError::InvalidArgument(_)
            | WalletError::NullArgument(_)
            | WalletError::ReplayMismatch
    )
}

/// A completed session can still be `unpaid` while a delayed method (bank
/// debit, voucher) clears; that one is credited by its later
/// `async_payment_succeeded`, and an `async_payment_failed` never is.
fn is_paid_checkout(event_type: &str, session: &serde_json::Value) -> bool {
    matches!(
        event_type,
        "checkout.session.completed" | "checkout.session.async_payment_succeeded"
    ) && session.get("payment_status").and_then(|p| p.as_str()) == Some("paid")
}

/// No bearer: Stripe proves itself by signature. A paid checkout session
/// credits the wallet, idempotently on the event id and the session id.
pub async fn webhook(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(secret) = state.stripe.webhook_secret.as_deref() else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "stripe webhook not configured"}),
        );
    };
    let sig = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_signature(secret, sig, &body, (state.stripe.clock)()) {
        return reply(StatusCode::BAD_REQUEST, json!({"error": "bad signature"}));
    }
    let Ok(event) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return reply(StatusCode::BAD_REQUEST, json!({"error": "bad payload"}));
    };

    let event_type = event.get("type").and_then(|t| t.as_str()).unwrap_or("");
    let event_id = event.get("id").and_then(|i| i.as_str()).unwrap_or("");
    let session = event
        .get("data")
        .and_then(|d| d.get("object"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    if !is_paid_checkout(event_type, &session) {
        return StatusCode::OK.into_response();
    }
    let session_id = session.get("id").and_then(|s| s.as_str());
    let metadata = session.get("metadata").cloned().unwrap_or(json!({}));
    let user_id_str = metadata.get("user_id").and_then(|u| u.as_str());
    // Only the pack id is forwarded; the grant comes from the database's pack
    // table, so a bug here cannot mint arbitrary credits. An unknown pack is
    // acked as a no-op rather than retried forever.
    let pack_id = metadata.get("pack_id").and_then(|p| p.as_str());
    let pack_valid = pack_id.is_some_and(|p| pack(p).is_some());
    let amount_cents = session
        .get("amount_total")
        .and_then(|a| a.as_i64())
        .unwrap_or(0);
    let currency = session
        .get("currency")
        .and_then(|c| c.as_str())
        .unwrap_or("usd")
        .to_string();

    let (Some(uid_str), Some(pack_id), true) =
        (user_id_str, pack_id, pack_valid && !event_id.is_empty())
    else {
        return StatusCode::OK.into_response();
    };
    let Ok(user_id) = uuid::Uuid::parse_str(uid_str) else {
        return StatusCode::OK.into_response();
    };

    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client
        .store_apply_topup(
            user_id,
            event_id.to_string(),
            session_id.map(|s| s.to_string()),
            pack_id.to_string(),
            amount_cents,
            currency,
        )
        .await
    {
        Ok(_) => {
            invalidate_caller_cache(&state, user_id).await;
            StatusCode::OK.into_response()
        }
        Err(e) if is_permanent(&e) => {
            tracing::warn!("topup apply rejected (permanent): {:?}", e);
            StatusCode::OK.into_response()
        }
        Err(e) => {
            tracing::error!("topup apply failed (transient): {:?}", e);
            // Stripe retries a 500; the apply is idempotent on the event id.
            reply(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"error": "topup apply failed"}),
            )
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sign(secret: &str, t: i64, payload: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(format!("{t}.").as_bytes());
        mac.update(payload);
        mac.finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    const NOW: i64 = 1_760_000_000;
    const BODY: &[u8] = br#"{"id":"evt_1","type":"checkout.session.completed"}"#;

    #[test]
    fn a_valid_signature_verifies() {
        let v1 = sign("whsec", NOW, BODY);
        assert!(verify_signature(
            "whsec",
            &format!("t={NOW},v1={v1}"),
            BODY,
            NOW
        ));
    }

    #[test]
    fn the_wrong_secret_or_body_fails() {
        let v1 = sign("whsec", NOW, BODY);
        let header = format!("t={NOW},v1={v1}");
        assert!(!verify_signature("other", &header, BODY, NOW));
        assert!(!verify_signature("whsec", &header, b"{}", NOW));
        assert!(!verify_signature("whsec", &format!("v1={v1}"), BODY, NOW));
        assert!(!verify_signature("whsec", "", BODY, NOW));
        assert!(!verify_signature(
            "whsec",
            &format!("t={NOW},v1={}", &v1[..63]),
            BODY,
            NOW
        ));
    }

    #[test]
    fn any_one_v1_may_match() {
        let good = sign("whsec", NOW, BODY);
        let stale = sign("rolled", NOW, BODY);
        let header = format!("t={NOW},v1={stale},v0=ignored,v1={good}");
        assert!(verify_signature("whsec", &header, BODY, NOW));
        let header = format!("t={NOW},v1={stale},v1=00");
        assert!(!verify_signature("whsec", &header, BODY, NOW));
    }

    #[test]
    fn a_timestamp_outside_five_minutes_fails() {
        for t in [NOW - 300, NOW + 300, NOW - 1] {
            let v1 = sign("whsec", t, BODY);
            assert!(
                verify_signature("whsec", &format!("t={t},v1={v1}"), BODY, NOW),
                "{t}"
            );
        }
        for t in [NOW - 301, NOW + 301, 0] {
            let v1 = sign("whsec", t, BODY);
            assert!(
                !verify_signature("whsec", &format!("t={t},v1={v1}"), BODY, NOW),
                "{t}"
            );
        }
        let v1 = sign("whsec", NOW, BODY);
        let mut mac = HmacSha256::new_from_slice(b"whsec").unwrap();
        mac.update(b"soon.");
        mac.update(BODY);
        let soon: String = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(!verify_signature(
            "whsec",
            &format!("t=soon,v1={soon}"),
            BODY,
            NOW
        ));
        assert!(verify_signature(
            "whsec",
            &format!("t={NOW},v1={v1}"),
            BODY,
            NOW
        ));
    }

    #[test]
    fn only_the_three_packs_exist() {
        assert_eq!(pack("small"), Some((100, 100)));
        assert_eq!(pack("medium"), Some((550, 500)));
        assert_eq!(pack("large"), Some((1200, 1000)));
        assert_eq!(pack("Small"), None);
        assert_eq!(pack("huge"), None);
        assert_eq!(pack(""), None);
    }

    #[test]
    fn a_completed_session_credits_only_once_paid() {
        let paid = json!({"payment_status": "paid"});
        let unpaid = json!({"payment_status": "unpaid"});
        let free = json!({"payment_status": "no_payment_required"});
        assert!(is_paid_checkout("checkout.session.completed", &paid));
        assert!(!is_paid_checkout("checkout.session.completed", &unpaid));
        assert!(!is_paid_checkout("checkout.session.completed", &free));
        assert!(!is_paid_checkout("checkout.session.completed", &json!({})));
    }

    #[test]
    fn a_delayed_payment_credits_when_it_clears_and_never_when_it_fails() {
        let paid = json!({"payment_status": "paid"});
        let unpaid = json!({"payment_status": "unpaid"});
        assert!(is_paid_checkout(
            "checkout.session.async_payment_succeeded",
            &paid
        ));
        assert!(!is_paid_checkout(
            "checkout.session.async_payment_failed",
            &paid
        ));
        assert!(!is_paid_checkout(
            "checkout.session.async_payment_failed",
            &unpaid
        ));
        assert!(!is_paid_checkout("checkout.session.expired", &paid));
        assert!(!is_paid_checkout("payment_intent.succeeded", &paid));
    }

    #[test]
    fn only_validation_failures_are_acked() {
        assert!(is_permanent(&WalletError::InvalidArgument("x".into())));
        assert!(is_permanent(&WalletError::NullArgument("x".into())));
        assert!(is_permanent(&WalletError::ReplayMismatch));
        assert!(!is_permanent(&WalletError::AccountMissing));
        assert!(!is_permanent(&WalletError::Pool("x".into())));
        assert!(!is_permanent(&WalletError::NotFound("x".into())));
    }
}
