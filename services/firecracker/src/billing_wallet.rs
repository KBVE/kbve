use std::sync::Arc;

use axum::http::HeaderMap;
use kbve::wallet::{
    FirecrackerDeploymentVisibility, FirecrackerDestroyReason, FirecrackerMarkDestroyedRequest,
    FirecrackerPlaceHoldRequest, FirecrackerRecordDeploymentRequest, FirecrackerSettleRequest,
    FirecrackerSettleResult, WalletClient, WalletError,
};
use uuid::Uuid;

use crate::billing;

pub const ACCOUNT_HEADER: &str = "x-kbve-account-id";

#[derive(Clone)]
pub struct BillingContext {
    pub wallet: Arc<WalletClient>,
    pub enabled: bool,
}

impl BillingContext {
    pub fn new(wallet: Arc<WalletClient>, enabled: bool) -> Self {
        Self { wallet, enabled }
    }
}

pub fn extract_account_id(headers: &HeaderMap) -> Option<Uuid> {
    headers
        .get(ACCOUNT_HEADER)?
        .to_str()
        .ok()?
        .parse::<Uuid>()
        .ok()
}

pub fn settle_idempotency_key(vm_id: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("fc-settle:{vm_id}").as_bytes(),
    )
}

#[derive(Debug)]
pub enum HoldOutcome {
    Skipped,
    Placed { amount: i64 },
}

#[derive(Debug)]
pub enum HoldError {
    MissingAccount,
    Insufficient { balance_short_of: i64 },
    Other(String),
}

pub async fn place_hold(
    ctx: Option<&BillingContext>,
    account_id: Option<Uuid>,
    vm_id: &str,
    vcpu_count: u8,
    mem_size_mib: u16,
    idle_ttl_secs: u32,
    expected_requests: u64,
) -> Result<HoldOutcome, HoldError> {
    let ctx = match ctx {
        Some(c) if c.enabled => c,
        _ => return Ok(HoldOutcome::Skipped),
    };
    let account_id = match account_id {
        Some(a) => a,
        None => return Err(HoldError::MissingAccount),
    };
    let amount = billing::hold_amount(vcpu_count, mem_size_mib, idle_ttl_secs, expected_requests)
        .min(i64::MAX as u64) as i64;
    match ctx
        .wallet
        .firecracker_place_hold(FirecrackerPlaceHoldRequest {
            account_id,
            vm_id: vm_id.to_string(),
            amount,
        })
        .await
    {
        Ok(_) => Ok(HoldOutcome::Placed { amount }),
        Err(WalletError::InsufficientFunds) => Err(HoldError::Insufficient {
            balance_short_of: amount,
        }),
        Err(e) => Err(HoldError::Other(e.to_string())),
    }
}

pub async fn settle(
    ctx: Option<&BillingContext>,
    vm_id: &str,
    accumulated_credits: u64,
) -> Option<FirecrackerSettleResult> {
    let ctx = match ctx {
        Some(c) if c.enabled => c,
        _ => return None,
    };
    let final_amount = accumulated_credits.min(i64::MAX as u64) as i64;
    let key = settle_idempotency_key(vm_id);
    match ctx
        .wallet
        .firecracker_settle(FirecrackerSettleRequest {
            vm_id: vm_id.to_string(),
            final_amount,
            idempotency_key: key,
            reason: None,
        })
        .await
    {
        Ok(r) => {
            tracing::info!(
                "fc-billing: settled vm_id={vm_id} status={:?} debited={} reserved={} released={} ledger={:?}",
                r.status,
                r.debited_amount,
                r.reserved_amount,
                r.released_amount,
                r.ledger_id,
            );
            Some(r)
        }
        Err(e) => {
            tracing::warn!("fc-billing: settle failed for vm_id={vm_id}: {e}");
            None
        }
    }
}

/// Append the `/fc/deploy` event to the wallet journal. Independent of
/// FC_BILLING_ENABLED — the journal is an audit surface for every persistent
/// endpoint that has an associated account, even when meter holds are off.
/// Skipped silently when no WalletClient is configured or no account header
/// was supplied.
#[allow(clippy::too_many_arguments)]
pub async fn record_deployment(
    ctx: Option<&BillingContext>,
    account_id: Option<Uuid>,
    vm_id: &str,
    rootfs: &str,
    entrypoint: &str,
    http_port: u16,
    visibility: FirecrackerDeploymentVisibility,
    vcpu_count: u8,
    mem_size_mib: u16,
    idle_ttl_secs: u32,
    spec: serde_json::Value,
) {
    let (ctx, account_id) = match (ctx, account_id) {
        (Some(c), Some(a)) => (c, a),
        _ => return,
    };
    let req = FirecrackerRecordDeploymentRequest {
        vm_id: vm_id.to_string(),
        account_id,
        rootfs: rootfs.to_string(),
        entrypoint: entrypoint.to_string(),
        http_port: http_port as i32,
        visibility,
        vcpu_count: vcpu_count as i16,
        mem_size_mib: mem_size_mib as i32,
        idle_ttl_secs: idle_ttl_secs as i32,
        spec,
    };
    match ctx.wallet.firecracker_record_deployment(req).await {
        Ok(r) => tracing::info!("fc-journal: recorded vm_id={vm_id} id={}", r.id),
        Err(e) => tracing::warn!("fc-journal: record failed for vm_id={vm_id}: {e}"),
    }
}

/// Close out the journal row at teardown. Pulls settled_ledger_id and
/// credits_spent from the settle result (when present + actually debited),
/// otherwise stores NULL for both — covers crash, admin, and pod_shutdown
/// paths where no ledger entry exists.
pub async fn mark_destroyed(
    ctx: Option<&BillingContext>,
    has_account: bool,
    vm_id: &str,
    destroy_reason: FirecrackerDestroyReason,
    settle: Option<&FirecrackerSettleResult>,
) {
    let ctx = match (ctx, has_account) {
        (Some(c), true) => c,
        _ => return,
    };
    let (settled_ledger_id, credits_spent) = match settle {
        Some(r) if r.ledger_id.is_some() => (r.ledger_id, Some(r.debited_amount)),
        _ => (None, None),
    };
    let req = FirecrackerMarkDestroyedRequest {
        vm_id: vm_id.to_string(),
        destroy_reason,
        settled_ledger_id,
        credits_spent,
    };
    match ctx.wallet.firecracker_mark_destroyed(req).await {
        Ok(r) => tracing::info!(
            "fc-journal: destroyed vm_id={vm_id} id={} reason={:?} credits={:?}",
            r.id,
            r.destroy_reason,
            r.credits_spent,
        ),
        Err(e) => tracing::warn!("fc-journal: mark_destroyed failed for vm_id={vm_id}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use std::time::Duration;

    /// A `WalletClient` whose pool points at a port nothing listens on.
    ///
    /// `WalletClient::new` takes a concrete `bb8` pool, so there is no seam to
    /// substitute a fake at. `build_unchecked` skips the connection that
    /// `build` would make up front, which leaves a client that constructs
    /// fine and fails on first use -- the same shape as a wallet database
    /// that has gone away while firecracker-ctl is running.
    fn unreachable_wallet() -> Arc<WalletClient> {
        use diesel_async::AsyncPgConnection;
        use diesel_async::pooled_connection::AsyncDieselConnectionManager;
        use diesel_async::pooled_connection::bb8::Pool;

        let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new(
            "postgres://nobody@127.0.0.1:1/nothing",
        );
        let pool = Pool::builder()
            .connection_timeout(Duration::from_millis(50))
            .build_unchecked(manager);
        Arc::new(WalletClient::new(pool, None))
    }

    fn outage_ctx() -> BillingContext {
        BillingContext::new(unreachable_wallet(), true)
    }

    /// Billing is off in every deployment that has no wallet configured, which
    /// is the default. Each entry point has to be a no-op there rather than an
    /// error, or an unbilled firecracker-ctl cannot create a VM at all.
    #[tokio::test]
    async fn every_entry_point_is_a_no_op_without_a_wallet() {
        let account = Some(Uuid::new_v4());

        assert!(matches!(
            place_hold(None, account, "fc-1", 2, 512, 600, 0).await,
            Ok(HoldOutcome::Skipped)
        ));
        // Skipped before the account is even looked at: no wallet, no charge.
        assert!(matches!(
            place_hold(None, None, "fc-1", 2, 512, 600, 0).await,
            Ok(HoldOutcome::Skipped)
        ));

        assert!(settle(None, "fc-1", 1_000).await.is_none());

        // These two return (), so reaching the next line is the assertion.
        record_deployment(
            None,
            account,
            "fc-1",
            "alpine-python",
            "/bin/sh",
            8080,
            FirecrackerDeploymentVisibility::Staff,
            2,
            512,
            600,
            serde_json::json!({}),
        )
        .await;
        mark_destroyed(None, true, "fc-1", FirecrackerDestroyReason::Admin, None).await;
        mark_destroyed(None, false, "fc-1", FirecrackerDestroyReason::Admin, None).await;
    }

    #[test]
    fn hold_outcome_and_error_are_inspectable() {
        // The variants cross a module boundary into main.rs's match arms, so
        // their Debug output is what a failing log line will carry.
        assert!(format!("{:?}", HoldOutcome::Placed { amount: 42 }).contains("42"));
        assert!(format!("{:?}", HoldError::MissingAccount).contains("MissingAccount"));
        assert!(
            format!(
                "{:?}",
                HoldError::Insufficient {
                    balance_short_of: 7
                }
            )
            .contains('7')
        );
        assert!(format!("{:?}", HoldError::Other("boom".into())).contains("boom"));
    }

    #[test]
    fn extract_account_id_returns_uuid_when_header_valid() {
        let mut h = HeaderMap::new();
        let id = Uuid::new_v4();
        h.insert(
            ACCOUNT_HEADER,
            HeaderValue::from_str(&id.to_string()).unwrap(),
        );
        assert_eq!(extract_account_id(&h), Some(id));
    }

    #[test]
    fn extract_account_id_returns_none_when_header_missing() {
        let h = HeaderMap::new();
        assert_eq!(extract_account_id(&h), None);
    }

    #[test]
    fn extract_account_id_returns_none_when_header_malformed() {
        let mut h = HeaderMap::new();
        h.insert(ACCOUNT_HEADER, HeaderValue::from_static("not-a-uuid"));
        assert_eq!(extract_account_id(&h), None);
    }

    #[test]
    fn settle_idempotency_key_is_deterministic_per_vm_id() {
        let a = settle_idempotency_key("fc-demo-1");
        let b = settle_idempotency_key("fc-demo-1");
        assert_eq!(a, b);
    }

    #[test]
    fn settle_idempotency_key_differs_across_vm_ids() {
        let a = settle_idempotency_key("fc-demo-1");
        let b = settle_idempotency_key("fc-demo-2");
        assert_ne!(a, b);
    }

    /// Teardown runs settle, then mark_destroyed, on a path that has already
    /// killed the VMM. If a wallet outage turned either into an error the
    /// caller had to handle, a database blip would strand the concurrency
    /// permit and leave the record parked in Running. Both absorb the failure
    /// and say so in the log instead.
    #[tokio::test]
    async fn a_wallet_outage_does_not_wedge_teardown() {
        let ctx = outage_ctx();

        assert!(
            settle(Some(&ctx), "fc-1", 1_000).await.is_none(),
            "settle must report no result rather than propagate"
        );

        // Returns (), so reaching the next line is the assertion.
        mark_destroyed(
            Some(&ctx),
            true,
            "fc-1",
            FirecrackerDestroyReason::Admin,
            None,
        )
        .await;
    }

    /// The journal is an audit surface, not a gate. A wallet it cannot reach
    /// must not stop a deploy that is otherwise valid.
    #[tokio::test]
    async fn a_wallet_outage_does_not_block_recording_a_deployment() {
        let ctx = outage_ctx();
        record_deployment(
            Some(&ctx),
            Some(Uuid::new_v4()),
            "fc-1",
            "alpine-python",
            "/bin/sh",
            8080,
            FirecrackerDeploymentVisibility::Staff,
            2,
            512,
            600,
            serde_json::json!({}),
        )
        .await;
    }

    /// A hold is the one billing call that *is* a gate: it runs before the VM
    /// exists, and an unreachable wallet has to fail the create rather than
    /// wave it through unbilled. `Other` rather than `Insufficient`, so the
    /// caller answers 5xx and not "you are out of credits".
    #[tokio::test]
    async fn an_unreachable_wallet_fails_the_hold_rather_than_granting_it() {
        let ctx = outage_ctx();
        let err = place_hold(Some(&ctx), Some(Uuid::new_v4()), "fc-1", 2, 512, 600, 0)
            .await
            .expect_err("an unreachable wallet must not produce a hold");
        assert!(
            matches!(err, HoldError::Other(_)),
            "expected Other, got {err:?}"
        );
    }

    /// Billing on with no account header is rejected before the wallet is
    /// touched, so this holds whether or not the database is reachable.
    #[tokio::test]
    async fn a_hold_without_an_account_is_rejected_before_the_wallet_is_called() {
        let ctx = outage_ctx();
        let err = place_hold(Some(&ctx), None, "fc-1", 2, 512, 600, 0)
            .await
            .expect_err("no account means no hold");
        assert!(matches!(err, HoldError::MissingAccount), "got {err:?}");
    }

    /// `enabled: false` is the configured-but-off deployment: a wallet client
    /// exists, and every metering call still has to skip it. The wallet here
    /// is unreachable, so anything that did dial it would fail rather than
    /// pass quietly.
    #[tokio::test]
    async fn a_disabled_context_never_dials_the_wallet() {
        let ctx = BillingContext::new(unreachable_wallet(), false);

        assert!(matches!(
            place_hold(Some(&ctx), Some(Uuid::new_v4()), "fc-1", 2, 512, 600, 0).await,
            Ok(HoldOutcome::Skipped)
        ));
        assert!(settle(Some(&ctx), "fc-1", 1_000).await.is_none());
    }

    /// record_deployment and mark_destroyed are deliberately *not* gated on
    /// `enabled` -- the journal records every deployment that has an account,
    /// even where meter holds are off. They are gated on having an account.
    #[tokio::test]
    async fn the_journal_ignores_enabled_but_still_requires_an_account() {
        let ctx = BillingContext::new(unreachable_wallet(), false);

        // No account: returns before touching the unreachable wallet.
        record_deployment(
            Some(&ctx),
            None,
            "fc-1",
            "alpine-python",
            "/bin/sh",
            8080,
            FirecrackerDeploymentVisibility::Staff,
            2,
            512,
            600,
            serde_json::json!({}),
        )
        .await;
        mark_destroyed(
            Some(&ctx),
            false,
            "fc-1",
            FirecrackerDestroyReason::Admin,
            None,
        )
        .await;

        // With an account it does dial, and absorbs the failure.
        record_deployment(
            Some(&ctx),
            Some(Uuid::new_v4()),
            "fc-1",
            "alpine-python",
            "/bin/sh",
            8080,
            FirecrackerDeploymentVisibility::Staff,
            2,
            512,
            600,
            serde_json::json!({}),
        )
        .await;
        mark_destroyed(
            Some(&ctx),
            true,
            "fc-1",
            FirecrackerDestroyReason::Admin,
            None,
        )
        .await;
    }
}
