//! The deliverer for KBVE webhooks (docs/plans/kbve-webhooks).
//!
//! Producers write events.outbox and its deliveries in Postgres; this loop
//! claims due deliveries (a five-minute lease, so a crash retries rather than
//! loses them), signs and POSTs each through jedi::webhook, and reports the
//! outcome. Backoff, the give-up point and switching a failing endpoint off
//! all live in service_webhook_result, so every replica agrees.

use std::sync::Arc;
use std::time::Duration;

use jedi::supabase::SupabaseClient;
use jedi::webhook::Delivery;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tracing::warn;

const BATCH: usize = 20;
const CONCURRENCY: usize = 8;
const IDLE: Duration = Duration::from_secs(5);
const AFTER_ERROR: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
pub struct Claim {
    delivery_id: String,
    url: String,
    secret: String,
    event: Value,
}

/// PostgREST calls and the signed POST, behind a seam so tests can stand in.
pub trait Rpc: Send + Sync + 'static {
    fn call(
        &self,
        function: &str,
        args: Value,
    ) -> impl Future<Output = Result<Value, String>> + Send;

    fn post(
        &self,
        delivery: &Delivery<'_>,
        now: i64,
    ) -> impl Future<Output = Result<u16, String>> + Send {
        jedi::webhook::post(delivery, now)
    }
}

impl Rpc for SupabaseClient {
    async fn call(&self, function: &str, args: Value) -> Result<Value, String> {
        let resp = self
            .client()
            .post(self.config().rpc_url(function))
            .headers(self.rpc_headers("public")?)
            .json(&args)
            .send()
            .await
            .map_err(|e| format!("{function}: {e}"))?;
        let status = resp.status();
        let body = resp.text().await.map_err(|e| format!("{function}: {e}"))?;
        if !status.is_success() {
            return Err(format!(
                "{function}: {status} {}",
                body.chars().take(300).collect::<String>()
            ));
        }
        serde_json::from_str(if body.trim().is_empty() {
            "null"
        } else {
            &body
        })
        .map_err(|e| format!("{function}: {e}"))
    }
}

pub async fn run<R: Rpc>(rpc: Arc<R>) {
    loop {
        match tick(rpc.clone()).await {
            Ok(n) if n == BATCH => continue,
            Ok(_) => tokio::time::sleep(IDLE).await,
            Err(e) => {
                warn!("webhook delivery: {e}");
                tokio::time::sleep(AFTER_ERROR).await;
            }
        }
    }
}

/// One claim-and-send round; returns how many deliveries it handled.
pub async fn tick<R: Rpc>(rpc: Arc<R>) -> Result<usize, String> {
    let claims: Vec<Claim> = serde_json::from_value(
        rpc.call("service_webhook_claim", json!({ "p_limit": BATCH }))
            .await?,
    )
    .map_err(|e| format!("service_webhook_claim: {e}"))?;
    let n = claims.len();
    let gate = Arc::new(Semaphore::new(CONCURRENCY));
    let mut tasks = tokio::task::JoinSet::new();
    for claim in claims {
        let permit = gate
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| e.to_string())?;
        let rpc = rpc.clone();
        tasks.spawn(async move {
            let _permit = permit;
            deliver(rpc.as_ref(), &claim).await;
        });
    }
    while tasks.join_next().await.is_some() {}
    Ok(n)
}

async fn deliver<R: Rpc>(rpc: &R, claim: &Claim) {
    let event_type = claim
        .event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let body = serde_json::to_vec(&claim.event).unwrap_or_default();
    let outcome = rpc
        .post(
            &Delivery {
                url: &claim.url,
                secret: claim.secret.as_bytes(),
                event_type,
                delivery_id: &claim.delivery_id,
                body: &body,
            },
            Timestamp::now().as_second(),
        )
        .await;
    let (ok, status, error) = match outcome {
        Ok(s) => ((200..300).contains(&s), Some(s), None),
        Err(e) => (false, None, Some(e)),
    };
    let result = rpc
        .call(
            "service_webhook_result",
            json!({ "p_delivery_id": claim.delivery_id, "p_ok": ok, "p_status": status, "p_error": error }),
        )
        .await;
    if let Err(e) = result {
        // The lease expires and the delivery is claimed again.
        warn!(delivery = %claim.delivery_id, "recording webhook result: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        claims: Value,
        results: Mutex<Vec<Value>>,
    }

    impl Rpc for Fake {
        async fn call(&self, function: &str, args: Value) -> Result<Value, String> {
            match function {
                "service_webhook_claim" => Ok(self.claims.clone()),
                "service_webhook_result" => {
                    self.results.lock().unwrap().push(args);
                    Ok(Value::Null)
                }
                other => Err(format!("unexpected {other}")),
            }
        }
    }

    fn claim(id: &str, url: &str) -> Value {
        json!({
            "delivery_id": id, "attempt": 1, "url": url, "secret": "whsec_t",
            "event": { "id": "ev", "type": "mail.message.received", "created_at": "2026-11-19T00:00:00Z", "data": {} }
        })
    }

    #[tokio::test]
    async fn every_claim_gets_a_result_and_unsafe_targets_fail_without_a_request() {
        let fake = Arc::new(Fake {
            claims: json!([
                claim("d1", "https://127.0.0.1:9/hook"),
                claim("d2", "http://example.com/hook")
            ]),
            ..Default::default()
        });
        assert_eq!(tick(fake.clone()).await.unwrap(), 2);
        let mut results = fake.results.lock().unwrap().clone();
        results.sort_by_key(|r| r["p_delivery_id"].as_str().unwrap().to_string());
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["p_delivery_id"], "d1");
        assert_eq!(results[0]["p_ok"], false);
        assert!(
            results[0]["p_error"]
                .as_str()
                .unwrap()
                .contains("not a public address")
        );
        assert_eq!(results[1]["p_ok"], false);
        assert!(results[1]["p_status"].is_null());
    }

    #[tokio::test]
    async fn an_empty_claim_does_nothing() {
        let fake = Arc::new(Fake {
            claims: json!([]),
            ..Default::default()
        });
        assert_eq!(tick(fake.clone()).await.unwrap(), 0);
        assert!(fake.results.lock().unwrap().is_empty());
    }

    struct Sent {
        url: String,
        event_type: String,
        delivery_id: String,
        timestamp: i64,
        signature: String,
        body: Vec<u8>,
    }

    #[derive(Default)]
    struct Recorder {
        fake: Fake,
        sent: Mutex<Vec<Sent>>,
    }

    impl Rpc for Recorder {
        async fn call(&self, function: &str, args: Value) -> Result<Value, String> {
            self.fake.call(function, args).await
        }

        async fn post(&self, d: &Delivery<'_>, now: i64) -> Result<u16, String> {
            self.sent.lock().unwrap().push(Sent {
                url: d.url.into(),
                event_type: d.event_type.into(),
                delivery_id: d.delivery_id.into(),
                timestamp: now,
                signature: jedi::webhook::sign(d.secret, now, d.body),
                body: d.body.to_vec(),
            });
            Ok(204)
        }
    }

    /// The claim is the one 20261216110711_mail_receive_rules.test.sql asserts.
    #[tokio::test]
    async fn a_sent_message_event_is_posted_once_signed_with_its_endpoint_secret() {
        let event = json!({
            "id": "ev", "type": "mail.message.sent", "created_at": "2026-12-23T00:00:00Z",
            "data": {
                "message_id": "m1", "thread_id": "t1",
                "from": "sentowner@herbmail.com", "to": "pen@example.com",
                "subject": "re: raid",
                "received_at": "2026-12-23T00:00:00Z", "sent_at": "2026-12-23T00:00:01Z"
            }
        });
        let recorder = Arc::new(Recorder {
            fake: Fake {
                claims: json!([{
                    "delivery_id": "d1", "attempt": 1, "url": "https://hooks.example.com/sent",
                    "secret": "whsec_owner", "event": event
                }]),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(tick(recorder.clone()).await.unwrap(), 1);

        let sent = recorder.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let s = &sent[0];
        assert_eq!(s.url, "https://hooks.example.com/sent");
        assert_eq!(s.event_type, "mail.message.sent");
        assert_eq!(s.delivery_id, "d1");
        assert_eq!(serde_json::from_slice::<Value>(&s.body).unwrap(), event);
        let verify = |secret: &[u8]| {
            jedi::webhook::verify(secret, s.timestamp, &s.body, &s.signature, s.timestamp)
        };
        assert!(verify(b"whsec_owner"));
        assert!(!verify(b"whsec_other"));

        let results = recorder.fake.results.lock().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["p_ok"], true);
        assert_eq!(results[0]["p_status"], 204);
    }
}
