//! Print-on-demand fulfilment (Printful/Printify-style). A submit posts the
//! order to the provider and records its id on `store.order.pod_ref`; the
//! shipment webhook moves the order to `shipped`. No order states of its own.

use std::sync::Arc;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use kbve::wallet::WalletError;
use kbve_proto::kbve::wallet::v1 as wire;
use serde_json::json;

use crate::auth::require_staff;
use crate::state::AppState;
use crate::wallet::{service_unavailable, wallet_error_response};

type AppStateRef = Arc<AppState>;

fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

pub async fn submit_pod(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(order_id): Path<i64>,
) -> Response {
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let pod = &state.pod;
    let Some(api_key) = pod.api_key.as_deref() else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "pod not configured"}),
        );
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let order = match client
        .store_order_for_pod(order_id, Some("axum-pod-submit".to_string()))
        .await
    {
        Ok(Some(o)) => o,
        Ok(None) | Err(WalletError::NotFound(_)) => {
            return reply(StatusCode::NOT_FOUND, json!({"error": "not_found"}));
        }
        Err(e) => {
            tracing::error!("pod order fetch failed: {:?}", e);
            return wallet_error_response(e);
        }
    };

    // The lease token acknowledges the submission. A worker whose lease
    // expired and was reclaimed holds a stale token, and its ack is refused,
    // so it cannot double-write the order.
    let Some(claim_token) = order
        .get("claim_token")
        .and_then(|v| v.as_str())
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
    else {
        tracing::error!("pod claim missing claim_token for order {order_id}");
        return service_unavailable();
    };

    let addr = order.get("shipping_address").cloned().unwrap_or(json!({}));
    let payload = json!({
        "external_id": order_id.to_string(),
        "recipient": {
            "name": addr.get("name"),
            "address1": addr.get("line1"),
            "address2": addr.get("line2"),
            "city": addr.get("city"),
            "state_code": addr.get("region"),
            "zip": addr.get("postal_code"),
            "country_code": addr.get("country"),
        },
        "items": [{
            "sku": order.get("sku"),
            "quantity": order.get("qty"),
        }],
    });

    // A submit the provider accepted but whose ack failed left no record
    // here; it is found again by our external id rather than ordered twice.
    let existing = match pod
        .http
        .get(format!("{}/orders/@{order_id}", pod.api_base))
        .bearer_auth(api_key)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.ok(),
        Ok(r) if r.status() == StatusCode::NOT_FOUND => None,
        Ok(r) => {
            tracing::error!("pod order lookup failed: {}", r.status());
            return reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "pod submit failed"}),
            );
        }
        Err(e) => {
            tracing::error!("pod order lookup request error: {}", e);
            return reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "pod request error"}),
            );
        }
    };

    let body = match existing {
        Some(body) => Some(body),
        None => match pod
            .http
            .post(format!("{}/orders", pod.api_base))
            .bearer_auth(api_key)
            .json(&payload)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.ok(),
            Ok(r) => {
                tracing::error!("pod submit failed: {}", r.status());
                return reply(
                    StatusCode::BAD_GATEWAY,
                    json!({"error": "pod submit failed"}),
                );
            }
            Err(e) => {
                tracing::error!("pod submit request error: {}", e);
                return reply(
                    StatusCode::BAD_GATEWAY,
                    json!({"error": "pod request error"}),
                );
            }
        },
    };

    let external_id = provider_order_id(body.as_ref(), order_id);

    let pod_ref = json!({
        "provider": "printful",
        "external_order_id": external_id,
        "submitted": true,
    });
    if let Err(e) = client
        .store_ack_pod_submission(order_id, claim_token, pod_ref)
        .await
    {
        tracing::error!("ack pod submission failed: {:?}", e);
        return service_unavailable();
    }
    // paid -> processing; the provider id is already recorded either way.
    let _ = client
        .store_advance_order(kbve::wallet::StoreAdvanceOrder {
            order_id,
            to_status: "processing".to_string(),
            tracking: json!({}),
            note: Some("submitted to POD".to_string()),
        })
        .await;

    Json(wire::StorePodSubmission {
        order_id,
        external_id,
    })
    .into_response()
}

/// `result.id` (Printful) or `id` (Printify).
fn provider_order_id(body: Option<&serde_json::Value>, order_id: i64) -> String {
    body.and_then(|b| {
        b.get("result")
            .and_then(|r| r.get("id"))
            .or_else(|| b.get("id"))
    })
    .and_then(id_text)
    .unwrap_or_else(|| format!("pod-{order_id}"))
}

/// The submit and the shipment webhook must spell an id the same way, or the
/// shipment never finds its order: Printful ids are numbers, Printify's
/// strings, and neither keeps JSON quotes.
fn id_text(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Constant-time over the provided header's bytes; an empty header never
/// matches.
pub fn secret_matches(provided: &str, secret: &str) -> bool {
    !provided.is_empty()
        && provided.len() == secret.len()
        && provided
            .bytes()
            .zip(secret.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

/// The provider's shipment events: shipped orders are found by the
/// provider's own order id, never a caller-chosen local id.
pub async fn webhook(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(secret) = state.pod.webhook_secret.as_deref() else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "pod webhook not configured"}),
        );
    };
    let provided = headers
        .get("x-pod-secret")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !secret_matches(provided, secret) {
        return reply(StatusCode::UNAUTHORIZED, json!({"error": "bad secret"}));
    }

    let Ok(event) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return reply(StatusCode::BAD_REQUEST, json!({"error": "bad payload"}));
    };

    let event_type = event
        .get("type")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_lowercase();
    if !event_type.contains("ship") {
        return StatusCode::OK.into_response();
    }

    let data = event.get("data").cloned().unwrap_or(json!({}));

    let Some(provider_external_id) = data
        .get("order")
        .and_then(|o| o.get("id"))
        .or_else(|| data.get("id"))
        .and_then(id_text)
    else {
        return StatusCode::OK.into_response();
    };

    let tracking = shipment_tracking(data.get("shipment"));

    let provider_event_id = event
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("pod-evt-{provider_external_id}"));

    // Identifiers, type and tracking only: never the recipient from the raw
    // body, which RLS does not keep out of backups and exports.
    let safe_payload = json!({
        "type": event_type,
        "event_id": provider_event_id.clone(),
        "external_order_id": provider_external_id.clone(),
        "tracking": tracking.clone(),
    });

    let Some(client) = &state.wallet else {
        return service_unavailable();
    };

    match client
        .store_apply_pod_shipment(
            "printful".to_string(),
            provider_event_id,
            provider_external_id,
            tracking,
            safe_payload,
        )
        .await
    {
        Ok(_) => StatusCode::OK.into_response(),
        // The shipment outran the submission's ack; a 503 has the provider
        // retry once the ack has recorded the order's identity.
        Err(WalletError::NotFound(_)) => {
            tracing::info!("pod shipment: order not yet resolvable, requesting retry");
            reply(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "order not yet resolvable"}),
            )
        }
        // Transient: the provider retries, and the apply is idempotent on its event id.
        Err(e @ (WalletError::Pool(_) | WalletError::Db(_))) => {
            tracing::error!("pod shipment apply, asking for a retry: {:?}", e);
            service_unavailable()
        }
        Err(e) => {
            tracing::warn!("pod shipment apply: {:?}", e);
            StatusCode::OK.into_response()
        }
    }
}

/// The shipment's tracking as kbve.wallet.v1.Tracking, ids as text.
fn shipment_tracking(shipment: Option<&serde_json::Value>) -> serde_json::Value {
    let field = |k: &str| shipment.and_then(|s| s.get(k)).and_then(id_text);
    serde_json::to_value(wire::Tracking {
        carrier: field("carrier"),
        number: field("tracking_number"),
        url: field("tracking_url"),
    })
    .unwrap_or_else(|_| json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipment_tracking_number_reads_as_text() {
        let t = shipment_tracking(Some(&json!({"carrier": "USPS", "tracking_number": 9400})));
        assert_eq!(t, json!({"carrier": "USPS", "number": "9400", "url": null}));
        assert_eq!(
            shipment_tracking(None),
            json!({"carrier": null, "number": null, "url": null})
        );
    }

    #[test]
    fn the_pod_secret_must_match_exactly() {
        assert!(secret_matches("s3cret", "s3cret"));
        assert!(!secret_matches("s3creT", "s3cret"));
        assert!(!secret_matches("s3cre", "s3cret"));
        assert!(!secret_matches("s3cret!", "s3cret"));
        assert!(!secret_matches("", "s3cret"));
        assert!(!secret_matches("", ""));
    }

    #[test]
    fn the_provider_order_id_is_read_from_either_shape() {
        assert_eq!(
            provider_order_id(Some(&json!({"result": {"id": 42}})), 7),
            "42"
        );
        assert_eq!(provider_order_id(Some(&json!({"id": "abc"})), 7), "abc");
        assert_eq!(provider_order_id(Some(&json!({"id": ""})), 7), "pod-7");
        assert_eq!(provider_order_id(Some(&json!({})), 7), "pod-7");
        assert_eq!(provider_order_id(None, 7), "pod-7");
    }
}
