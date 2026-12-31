//! Settles reel's fetch charges and refunds against the ledger, at 1 credit per
//! MiB. Off unless `REEL_BILLING_ENABLED=true`.
//!
//! Keys and request fingerprints match axum-kbve's sweep exactly, so while both
//! run, `wallet.service_debit` returns the existing ledger row to whichever
//! comes second instead of charging again.

use std::sync::Arc;
use std::time::Duration;

use kbve::wallet::{CreditRequest, CurrencyKind, DebitRequest, SourceKind};
use serde::Deserialize;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::state::{AppState, non_empty_env};

/// Fixed forever: changing it would bill every cached fetch again.
const NAMESPACE: Uuid = Uuid::from_u128(0x7265_656c_0000_4000_8000_6269_6c6c_696e);

#[derive(Debug, Clone, Deserialize)]
pub struct PendingCharge {
    pub id: String,
    pub account_id: String,
    pub added_at: u64,
    pub credits: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PendingRefund {
    pub id: String,
    pub account_id: String,
    pub added_at: u64,
    pub credits: u64,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BillingQueue {
    pub charges: Vec<PendingCharge>,
    pub refunds: Vec<PendingRefund>,
}

/// `added_at` is the fetch epoch: a re-fetch after a reap bills again. The
/// account is in the key because `wallet.ledger.idempotency_key` is global.
pub fn charge_key(account_id: &str, infohash: &str, added_at: u64) -> Uuid {
    Uuid::new_v5(
        &NAMESPACE,
        format!("reel_fetch:{account_id}:{infohash}:{added_at}").as_bytes(),
    )
}

pub fn refund_key(account_id: &str, infohash: &str, added_at: u64) -> Uuid {
    Uuid::new_v5(
        &NAMESPACE,
        format!("reel_refund:{account_id}:{infohash}:{added_at}").as_bytes(),
    )
}

pub fn charge_request(c: &PendingCharge) -> anyhow::Result<DebitRequest> {
    Ok(DebitRequest {
        account_id: Uuid::parse_str(&c.account_id)?,
        currency: CurrencyKind::Credits,
        amount: i64::try_from(c.credits)?,
        source_kind: SourceKind::Purchase,
        reason: Some(format!("reel fetch {}", c.id)),
        ref_type: Some("reel_fetch".into()),
        ref_id: None,
        idempotency_key: charge_key(&c.account_id, &c.id, c.added_at),
    })
}

pub fn refund_request(r: &PendingRefund) -> anyhow::Result<CreditRequest> {
    Ok(CreditRequest {
        account_id: Uuid::parse_str(&r.account_id)?,
        currency: CurrencyKind::Credits,
        amount: i64::try_from(r.credits)?,
        source_kind: SourceKind::Refund,
        reason: Some(format!("reel fetch failed: {}", r.reason)),
        ref_type: Some("reel_fetch_refund".into()),
        ref_id: None,
        idempotency_key: refund_key(&r.account_id, &r.id, r.added_at),
    })
}

pub fn is_insufficient_funds(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("insufficient") || m.contains("balance")
}

pub trait Ledger {
    async fn debit(&self, req: DebitRequest) -> anyhow::Result<i64>;
    async fn credit(&self, req: CreditRequest) -> anyhow::Result<i64>;
}

impl Ledger for AppState {
    async fn debit(&self, req: DebitRequest) -> anyhow::Result<i64> {
        let wallet = self
            .wallet
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("wallet unavailable"))?;
        let account = req.account_id;
        let id = wallet.debit(req).await?;
        crate::wallet::invalidate_account_cache(self, account).await;
        Ok(id)
    }

    async fn credit(&self, req: CreditRequest) -> anyhow::Result<i64> {
        let wallet = self
            .wallet
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("wallet unavailable"))?;
        let account = req.account_id;
        let id = wallet.credit(req).await?;
        crate::wallet::invalidate_account_cache(self, account).await;
        Ok(id)
    }
}

pub struct ReelBilling {
    http: reqwest::Client,
    upstream: String,
    token: String,
}

impl ReelBilling {
    pub fn new(upstream: &str, token: String) -> anyhow::Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .build()?,
            upstream: upstream.trim_end_matches('/').to_string(),
            token,
        })
    }

    pub fn from_env() -> anyhow::Result<Option<Self>> {
        if !enabled(non_empty_env("REEL_BILLING_ENABLED").as_deref()) {
            return Ok(None);
        }
        let Some(token) = non_empty_env("REEL_API_TOKEN") else {
            warn!("REEL_BILLING_ENABLED without REEL_API_TOKEN; reel billing off");
            return Ok(None);
        };
        let upstream = non_empty_env("REEL_UPSTREAM_URL")
            .unwrap_or_else(|| "http://reel.reel.svc.cluster.local:8080".into());
        Self::new(&upstream, token).map(Some)
    }

    async fn ok(&self, req: reqwest::RequestBuilder, what: &str) -> anyhow::Result<()> {
        let resp = req.bearer_auth(&self.token).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("reel {what} returned {}", resp.status());
        }
        Ok(())
    }

    async fn queue(&self) -> anyhow::Result<BillingQueue> {
        let resp = self
            .http
            .get(format!("{}/billing/queue", self.upstream))
            .bearer_auth(&self.token)
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("reel billing queue returned {}", resp.status());
        }
        Ok(resp.json().await?)
    }

    async fn settled(&self, id: &str, credits: u64, error: Option<String>) -> anyhow::Result<()> {
        let url = format!("{}/torrents/{id}/billing/settle", self.upstream);
        let body = serde_json::json!({ "credits": credits, "error": error });
        self.ok(self.http.post(url).json(&body), "settle").await
    }

    async fn refunded(&self, id: &str) -> anyhow::Result<()> {
        let url = format!("{}/torrents/{id}/billing/refunded", self.upstream);
        self.ok(self.http.post(url), "refund ack").await
    }

    async fn drop_torrent(&self, id: &str) -> anyhow::Result<()> {
        let url = format!("{}/torrents/{id}", self.upstream);
        self.http
            .delete(url)
            .bearer_auth(&self.token)
            .send()
            .await?;
        Ok(())
    }

    async fn charge(&self, ledger: &impl Ledger, c: &PendingCharge) -> anyhow::Result<()> {
        match ledger.debit(charge_request(c)?).await {
            Ok(ledger_id) => {
                info!(id = %c.id, credits = c.credits, ledger_id, "reel fetch billed");
                self.settled(&c.id, c.credits, None).await
            }
            Err(e) => {
                let msg = e.to_string();
                // Out of credits ends the fetch; anything else is retried.
                if is_insufficient_funds(&msg) {
                    warn!(id = %c.id, credits = c.credits, "reel fetch unpaid; dropping torrent");
                    let _ = self.settled(&c.id, 0, Some(msg)).await;
                    self.drop_torrent(&c.id).await
                } else {
                    warn!(id = %c.id, error = %msg, "reel fetch debit failed; will retry");
                    self.settled(&c.id, 0, Some(msg)).await
                }
            }
        }
    }

    async fn refund(&self, ledger: &impl Ledger, r: &PendingRefund) -> anyhow::Result<()> {
        let ledger_id = ledger.credit(refund_request(r)?).await?;
        info!(id = %r.id, credits = r.credits, ledger_id, "reel fetch refunded");
        self.refunded(&r.id).await
    }

    /// One pass over reel's queue. Every step is idempotent.
    pub async fn sweep(&self, ledger: &impl Ledger) -> anyhow::Result<()> {
        let queue = self.queue().await?;
        for c in &queue.charges {
            if let Err(e) = self.charge(ledger, c).await {
                warn!(id = %c.id, error = %e, "reel billing: charge failed");
            }
        }
        for r in &queue.refunds {
            if let Err(e) = self.refund(ledger, r).await {
                warn!(id = %r.id, error = %e, "reel billing: refund failed");
            }
        }
        Ok(())
    }

    pub async fn run(self, state: Arc<AppState>, every: Duration) {
        let mut ticker = tokio::time::interval(every.max(Duration::from_secs(5)));
        loop {
            ticker.tick().await;
            if state.wallet.is_none() {
                continue;
            }
            if let Err(e) = self.sweep(state.as_ref()).await {
                debug!(error = %e, "reel billing: queue unavailable");
            }
        }
    }
}

pub fn enabled(v: Option<&str>) -> bool {
    matches!(
        v.map(str::to_ascii_lowercase).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

pub fn interval() -> Duration {
    Duration::from_secs(
        non_empty_env("REEL_BILLING_INTERVAL_SECS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(20),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use axum::{
        Json, Router,
        extract::{Path, State},
        http::{HeaderMap, StatusCode},
        routing::{delete, get, post},
    };
    use serde_json::{Value, json};

    const RICH: &str = "6f1d3f3e-1d7a-4c55-9d0e-2b8f3f4a9c01";
    const BROKE: &str = "0b3c1a52-7e44-4f0e-8d3f-5a1c9e2b7d10";

    #[test]
    fn keys_are_the_ones_axum_kbve_wrote() {
        assert_eq!(
            charge_key("acct-1", "hash-1", 100).to_string(),
            "f4d92f0d-7617-5b22-ad54-548eddd757d9"
        );
        assert_eq!(
            refund_key("acct-1", "hash-1", 100).to_string(),
            "2807c0a0-da2c-505c-9395-14c3d6f85579"
        );
    }

    #[test]
    fn a_refetch_bills_again_and_accounts_never_share_a_key() {
        assert_ne!(charge_key("a", "h", 100), charge_key("a", "h", 900));
        assert_ne!(charge_key("a", "h", 100), charge_key("b", "h", 100));
        assert_ne!(charge_key("a", "h", 100), refund_key("a", "h", 100));
    }

    #[test]
    fn the_fingerprinted_fields_match_axum() {
        let c = PendingCharge {
            id: "h".into(),
            account_id: RICH.into(),
            added_at: 7,
            credits: 400,
        };
        let req = charge_request(&c).unwrap();
        assert_eq!(req.amount, 400);
        assert!(matches!(req.source_kind, SourceKind::Purchase));
        assert!(matches!(req.currency, CurrencyKind::Credits));
        assert_eq!(req.ref_type.as_deref(), Some("reel_fetch"));
        assert_eq!(req.ref_id, None);
        let r = refund_request(&PendingRefund {
            id: "h".into(),
            account_id: RICH.into(),
            added_at: 7,
            credits: 400,
            reason: "no seeders".into(),
        })
        .unwrap();
        assert!(matches!(r.source_kind, SourceKind::Refund));
        assert_eq!(r.ref_type.as_deref(), Some("reel_fetch_refund"));
    }

    #[test]
    fn off_unless_asked_for() {
        assert!(!enabled(None));
        assert!(!enabled(Some("false")));
        assert!(!enabled(Some("0")));
        assert!(enabled(Some("true")));
        assert!(enabled(Some("TRUE")));
        assert!(enabled(Some("1")));
    }

    #[test]
    fn insufficient_funds_is_detected() {
        assert!(is_insufficient_funds("insufficient funds"));
        assert!(is_insufficient_funds("Insufficient credits for debit"));
        assert!(!is_insufficient_funds("connection pool timed out"));
        assert!(!is_insufficient_funds(
            "idempotency_key reused with different payload"
        ));
    }

    /// `wallet.service_debit`'s contract: one row per key, the replay returns it.
    #[derive(Default)]
    struct FakeLedger {
        rows: Mutex<HashMap<Uuid, (i64, i64)>>,
        balances: Mutex<HashMap<Uuid, i64>>,
    }

    impl FakeLedger {
        fn post(&self, req: CreditRequest, sign: i64) -> anyhow::Result<i64> {
            let mut rows = self.rows.lock().unwrap();
            let delta = sign * req.amount;
            if let Some((id, d)) = rows.get(&req.idempotency_key) {
                anyhow::ensure!(*d == delta, "idempotency_key reused with different payload");
                return Ok(*id);
            }
            let mut balances = self.balances.lock().unwrap();
            let bal = balances.entry(req.account_id).or_default();
            anyhow::ensure!(*bal + delta >= 0, "insufficient funds");
            *bal += delta;
            let id = rows.len() as i64 + 1;
            rows.insert(req.idempotency_key, (id, delta));
            Ok(id)
        }
        fn balance(&self, account: &str) -> i64 {
            self.balances.lock().unwrap()[&Uuid::parse_str(account).unwrap()]
        }
    }

    impl Ledger for FakeLedger {
        async fn debit(&self, req: DebitRequest) -> anyhow::Result<i64> {
            self.post(req, -1)
        }
        async fn credit(&self, req: CreditRequest) -> anyhow::Result<i64> {
            self.post(req, 1)
        }
    }

    type Calls = Arc<Mutex<Vec<String>>>;

    fn authed(h: &HeaderMap) -> bool {
        h.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer reel-token")
    }

    async fn fake_reel(queue: Value) -> (String, Calls) {
        let calls: Calls = Arc::default();
        let app = Router::new()
            .route(
                "/billing/queue",
                get(move |h: HeaderMap| async move {
                    if !authed(&h) {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    Ok(Json(queue))
                }),
            )
            .route(
                "/torrents/{id}/billing/settle",
                post(
                    |State(c): State<Calls>,
                     Path(id): Path<String>,
                     h: HeaderMap,
                     Json(b): Json<Value>| async move {
                        assert!(authed(&h));
                        c.lock().unwrap().push(format!(
                            "settle {id} {} {}",
                            b["credits"],
                            b["error"].as_str().unwrap_or("-")
                        ));
                        StatusCode::NO_CONTENT
                    },
                ),
            )
            .route(
                "/torrents/{id}/billing/refunded",
                post(
                    |State(c): State<Calls>, Path(id): Path<String>, h: HeaderMap| async move {
                        assert!(authed(&h));
                        c.lock().unwrap().push(format!("refunded {id}"));
                        StatusCode::NO_CONTENT
                    },
                ),
            )
            .route(
                "/torrents/{id}",
                delete(
                    |State(c): State<Calls>, Path(id): Path<String>| async move {
                        c.lock().unwrap().push(format!("delete {id}"));
                        StatusCode::NO_CONTENT
                    },
                ),
            )
            .with_state(calls.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), calls)
    }

    fn queue() -> Value {
        json!({
            "charges": [
                {"id": "paid", "account_id": RICH, "added_at": 1, "bytes": 1, "credits": 400},
                {"id": "unpaid", "account_id": BROKE, "added_at": 1, "bytes": 1, "credits": 5},
            ],
            "refunds": [
                {"id": "failed", "account_id": RICH, "added_at": 2, "credits": 100, "reason": "no seeders"},
            ],
        })
    }

    #[tokio::test]
    async fn a_sweep_charges_drops_the_unpaid_and_refunds() {
        let (url, calls) = fake_reel(queue()).await;
        let ledger = FakeLedger::default();
        ledger
            .balances
            .lock()
            .unwrap()
            .insert(Uuid::parse_str(RICH).unwrap(), 1_000);
        ReelBilling::new(&url, "reel-token".into())
            .unwrap()
            .sweep(&ledger)
            .await
            .unwrap();
        assert_eq!(ledger.balance(RICH), 1_000 - 400 + 100);
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [
                "settle paid 400 -",
                "settle unpaid 0 insufficient funds",
                "delete unpaid",
                "refunded failed",
            ]
        );
    }

    /// Reel keeps offering a charge until a settle lands, so a second sweeper
    /// (axum-kbve's, during the cutover) sees the same queue.
    #[tokio::test]
    async fn two_sweepers_over_one_queue_charge_once() {
        let (url, _) = fake_reel(queue()).await;
        let ledger = FakeLedger::default();
        ledger
            .balances
            .lock()
            .unwrap()
            .insert(Uuid::parse_str(RICH).unwrap(), 1_000);
        let a = ReelBilling::new(&url, "reel-token".into()).unwrap();
        let b = ReelBilling::new(&url, "reel-token".into()).unwrap();
        let (ra, rb) = tokio::join!(a.sweep(&ledger), b.sweep(&ledger));
        ra.unwrap();
        rb.unwrap();
        assert_eq!(ledger.balance(RICH), 1_000 - 400 + 100);
        assert_eq!(ledger.rows.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_wrong_token_moves_nothing() {
        let (url, calls) = fake_reel(queue()).await;
        let ledger = FakeLedger::default();
        assert!(
            ReelBilling::new(&url, "stale".into())
                .unwrap()
                .sweep(&ledger)
                .await
                .is_err()
        );
        assert!(ledger.rows.lock().unwrap().is_empty());
        assert!(calls.lock().unwrap().is_empty());
    }
}
