//! Proposing a contract through the wallet service, as the signed-in poster.

use crate::state::AppState;
use serde::Deserialize;
use std::time::Duration;
use uuid::Uuid;

/// The peg is $1 = 1,000,000 credits, so a cent is 10,000.
const CREDITS_PER_CENT: i64 = 10_000;

/// Longer than the wallet's own 10 s request timeout, so a slow answer is still heard.
const TIMEOUT: Duration = Duration::from_secs(12);

pub struct Proposal {
    pub taker: Uuid,
    pub arbiter: Uuid,
    pub gig: Uuid,
    pub application: Uuid,
    pub title: String,
    pub credits: i64,
    pub deadline: Option<String>,
    /// The wallet answers a repeated key with the contract it already made.
    pub key: Uuid,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProposeError {
    /// The wallet did not make a contract.
    Refused {
        status: u16,
        code: String,
        message: String,
    },
    /// It may have: only a retry on the same key can tell.
    Unknown(String),
}

pub fn credits(cents: i64) -> Option<i64> {
    cents.checked_mul(CREDITS_PER_CENT)
}

#[derive(Deserialize)]
struct ContractId {
    id: Uuid,
}

fn body(p: &Proposal) -> serde_json::Value {
    let mut body = serde_json::json!({
        "as_role": "poster",
        "counterparty_id": p.taker,
        "arbiter_id": p.arbiter,
        "currency": "credits",
        "milestones": [{ "title": p.title, "amount": p.credits }],
        "arbiter_fee": 0,
        "gig_id": p.gig,
        "application_id": p.application,
        "idempotency_key": p.key,
    });
    if let Some(d) = &p.deadline {
        body["deadline"] = serde_json::json!(d);
    }
    body
}

fn is_refusal(status: u16) -> bool {
    (400..500).contains(&status) && status != 408
}

/// Whether the wallet found no contract on the key: `wallet.service_contract_propose`
/// raises these after that lookup. A 400 that names a field comes before it.
pub fn denies_the_key(status: u16, code: &str, message: &str) -> bool {
    matches!(
        (status, code, message),
        (400, "invalid_argument", "invalid argument")
            | (404, "account_missing", _)
            | (422, "overflow" | "null_argument", _)
    )
}

pub async fn propose(app: &AppState, bearer: &str, p: &Proposal) -> Result<Uuid, ProposeError> {
    let resp = app
        .http
        .post(format!("{}/api/v1/contracts", app.wallet_url))
        .bearer_auth(bearer)
        .timeout(TIMEOUT)
        .json(&body(p))
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() || e.is_builder() {
                ProposeError::Refused {
                    status: 503,
                    code: String::new(),
                    message: "the wallet is unreachable".into(),
                }
            } else {
                ProposeError::Unknown(e.to_string())
            }
        })?;
    let status = resp.status().as_u16();
    if is_refusal(status) {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        return Err(ProposeError::Refused {
            status,
            code: body["error"].as_str().unwrap_or_default().to_string(),
            message: body["message"]
                .as_str()
                .or(body["error"].as_str())
                .unwrap_or("no reason given")
                .to_string(),
        });
    }
    if !resp.status().is_success() {
        return Err(ProposeError::Unknown(format!("wallet answered {status}")));
    }
    resp.json::<ContractId>()
        .await
        .map(|c| c.id)
        .map_err(|e| ProposeError::Unknown(format!("wallet answer unreadable: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dollar_is_a_million_credits() {
        assert_eq!(credits(100), Some(1_000_000));
        assert_eq!(credits(i64::MAX), None);
    }

    #[test]
    fn only_an_answer_from_past_the_key_denies_it() {
        for (status, code, message) in [
            (400, "invalid_argument", "invalid argument"),
            (404, "account_missing", "wallet account missing for caller"),
            (422, "overflow", "balance overflow"),
            (422, "null_argument", "a required argument is missing"),
        ] {
            assert!(denies_the_key(status, code, message), "{status} {code}");
        }
        for (status, code, message) in [
            (400, "", "no reason given"),
            (400, "invalid_argument", "arbiter_id must be a UUID"),
            (401, "not_authenticated", "not authenticated"),
            (403, "not_authorized", "not authorized"),
            (404, "", "no reason given"),
            (404, "not_found", "not found"),
            (409, "conflict", "the resource changed"),
            (409, "replay_mismatch", "idempotency_key reused"),
            (422, "", "no reason given"),
            (503, "", "the wallet is unreachable"),
        ] {
            assert!(!denies_the_key(status, code, message), "{status} {code}");
        }
    }

    #[test]
    fn only_an_answer_that_made_nothing_is_a_refusal() {
        for s in [400, 401, 403, 404, 409, 422, 429] {
            assert!(is_refusal(s), "{s}");
        }
        for s in [200, 302, 408, 500, 502, 503, 504] {
            assert!(!is_refusal(s), "{s}");
        }
    }
}
