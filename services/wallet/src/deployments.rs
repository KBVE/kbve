//! The caller's Firecracker deployments as kbve.vm.v1. The account comes from
//! `auth.uid()`, so no query can name another one.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use jedi::state::pg::{PgCallerReadFut, tokio_postgres::Row};
use kbve_proto::kbve::vm::v1 as wire;
use serde_json::json;

use crate::auth::resolve_reader;
use crate::state::AppState;
use crate::time::PgTs;

const DEFAULT_LIMIT: u32 = 25;
const MAX_LIMIT: u32 = 200;

const DEPLOYMENTS_SQL: &str = "
    SELECT d.id, d.vm_id, d.rootfs, d.entrypoint, d.http_port, d.visibility,
           d.vcpu_count::int4 AS vcpu_count, d.mem_size_mib, d.idle_ttl_secs,
           d.created_at, d.destroyed_at, d.destroy_reason, d.credits_spent
      FROM wallet.account a,
           LATERAL wallet.firecracker_my_deployments(a.id, $1, $2, $3) d
     WHERE a.user_id = auth.uid() AND a.kind = 'user'";

const STATS_SQL: &str = "
    SELECT s.total_deployments, s.live_deployments, s.total_credits_spent,
           s.earliest_deployment_at, s.latest_deployment_at
      FROM wallet.account a,
           LATERAL wallet.firecracker_deployment_stats(a.id) s
     WHERE a.user_id = auth.uid() AND a.kind = 'user'";

fn rfc3339(t: PgTs) -> String {
    format!("{:.3}", t.0)
}

fn deployment(r: &Row) -> Result<wire::Deployment, JediError> {
    Ok(wire::Deployment {
        id: r.try_get("id")?,
        vm_id: r.try_get("vm_id")?,
        rootfs: r.try_get("rootfs")?,
        entrypoint: r.try_get("entrypoint")?,
        http_port: r.try_get("http_port")?,
        visibility: r.try_get("visibility")?,
        vcpu_count: r.try_get("vcpu_count")?,
        mem_size_mib: r.try_get("mem_size_mib")?,
        idle_ttl_secs: r.try_get("idle_ttl_secs")?,
        created_at: rfc3339(r.try_get("created_at")?),
        destroyed_at: r.try_get::<_, Option<PgTs>>("destroyed_at")?.map(rfc3339),
        destroy_reason: r.try_get("destroy_reason")?,
        credits_spent: r.try_get("credits_spent")?,
    })
}

fn stats(r: Option<&Row>) -> Result<wire::DeploymentStats, JediError> {
    let Some(r) = r else {
        return Ok(wire::DeploymentStats::default());
    };
    let at = |c: &str| -> Result<Option<String>, JediError> {
        Ok(r.try_get::<_, Option<PgTs>>(c)?.map(rfc3339))
    };
    Ok(wire::DeploymentStats {
        total_deployments: r.try_get("total_deployments")?,
        live_deployments: r.try_get("live_deployments")?,
        total_credits_spent: r.try_get("total_credits_spent")?,
        earliest_deployment_at: at("earliest_deployment_at")?,
        latest_deployment_at: at("latest_deployment_at")?,
    })
}

pub async fn me_deployments(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<wire::DeploymentsRequest>,
) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(cluster) = &state.pg else {
        return unavailable();
    };
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as i32;
    let offset = q.offset.unwrap_or(0).min(i32::MAX as u32) as i32;
    let live_only = q.live_only.unwrap_or(false);
    let result = cluster
        .with_caller_read(
            user_id,
            None,
            move |tx| -> PgCallerReadFut<'_, wire::DeploymentsResponse> {
                Box::pin(async move {
                    let rows = tx
                        .query(DEPLOYMENTS_SQL, &[&limit, &offset, &live_only])
                        .await?;
                    Ok(wire::DeploymentsResponse {
                        deployments: rows.iter().map(deployment).collect::<Result<_, _>>()?,
                    })
                })
            },
        )
        .await;
    respond(result)
}

pub async fn me_deployment_stats(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(cluster) = &state.pg else {
        return unavailable();
    };
    let result = cluster
        .with_caller_read(
            user_id,
            None,
            move |tx| -> PgCallerReadFut<'_, wire::DeploymentStatsResponse> {
                Box::pin(async move {
                    let rows = tx.query(STATS_SQL, &[]).await?;
                    Ok(wire::DeploymentStatsResponse {
                        stats: Some(stats(rows.first())?),
                    })
                })
            },
        )
        .await;
    respond(result)
}

/// axum-kbve's `/dashboard/firecracker` history: staff with DASHBOARD_MANAGE,
/// the account ensured by the wallet, and the raw rows.
pub mod staff {
    use std::collections::HashMap;

    use jedi::jwt_cache::{JwtCacheError, staff_perm};
    use uuid::Uuid;

    use super::*;
    use crate::auth::extract_request_token;

    fn refuse(status: StatusCode, body: serde_json::Value) -> Response {
        (status, Json(body)).into_response()
    }

    #[allow(clippy::result_large_err)]
    async fn manager(state: &AppState, headers: &HeaderMap) -> Result<Uuid, Response> {
        let token = extract_request_token(headers).ok_or_else(|| {
            refuse(
                StatusCode::UNAUTHORIZED,
                json!({"error": "Missing Authorization header"}),
            )
        })?;
        let jwt = state.jwt.as_ref().ok_or_else(|| {
            refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "JWT validation not configured"}),
            )
        })?;
        let info = jwt.verify_staff(&token).await.map_err(|e| match e {
            JwtCacheError::StaffUnavailable => refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "Your permissions could not be checked. Try again in a moment."}),
            ),
            _ => refuse(
                StatusCode::UNAUTHORIZED,
                json!({"error": "Invalid or expired token"}),
            ),
        })?;
        if !info.has_permission(staff_perm::DASHBOARD_MANAGE) {
            return Err(refuse(
                StatusCode::FORBIDDEN,
                json!({
                    "error": "Access restricted",
                    "message": "This feature requires DASHBOARD_MANAGE permission"
                }),
            ));
        }
        let user_id = info.user_id.parse::<Uuid>().map_err(|_| no_account())?;
        let wallet = state.wallet.as_ref().ok_or_else(|| {
            refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "wallet not configured"}),
            )
        })?;
        wallet.service_account_for_user(user_id).await.map_err(|e| {
            tracing::warn!(%user_id, error = %e, "fc-journal: account resolution failed");
            no_account()
        })
    }

    fn no_account() -> Response {
        refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": "could not resolve wallet account for user"}),
        )
    }

    pub struct Page {
        pub limit: i32,
        pub offset: i32,
        pub live_only: bool,
    }

    pub fn page(q: &HashMap<String, String>) -> Page {
        let int = |k: &str| q.get(k).and_then(|v| v.parse::<i32>().ok());
        Page {
            limit: int("limit").unwrap_or(50).clamp(1, 200),
            offset: int("offset").unwrap_or(0).max(0),
            live_only: q
                .get("live_only")
                .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes")),
        }
    }

    pub async fn deployments(
        State(state): State<Arc<AppState>>,
        headers: HeaderMap,
        Query(q): Query<HashMap<String, String>>,
    ) -> Response {
        let account_id = match manager(&state, &headers).await {
            Ok(a) => a,
            Err(r) => return r,
        };
        let Some(wallet) = &state.wallet else {
            return unavailable();
        };
        let p = page(&q);
        match wallet
            .firecracker_my_deployments(account_id, p.limit, p.offset, p.live_only)
            .await
        {
            Ok(rows) => Json(json!({
                "account_id": account_id,
                "limit": p.limit,
                "offset": p.offset,
                "live_only": p.live_only,
                "deployments": rows,
            }))
            .into_response(),
            Err(e) => {
                tracing::warn!(%account_id, error = %e, "fc-journal: my_deployments query failed");
                refuse(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({"error": "deployment history query failed"}),
                )
            }
        }
    }

    pub async fn stats(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
        let account_id = match manager(&state, &headers).await {
            Ok(a) => a,
            Err(r) => return r,
        };
        let Some(wallet) = &state.wallet else {
            return unavailable();
        };
        match wallet.firecracker_deployment_stats(account_id).await {
            Ok(stats) => Json(json!({"account_id": account_id, "stats": stats})).into_response(),
            Err(e) => {
                tracing::warn!(%account_id, error = %e, "fc-journal: deployment_stats query failed");
                refuse(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({"error": "deployment stats query failed"}),
                )
            }
        }
    }
}

fn respond<T: serde::Serialize>(result: Result<T, JediError>) -> Response {
    match result {
        Ok(body) => Json(body).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "deployments query failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal", "message": crate::wallet::INTERNAL_MESSAGE })),
            )
                .into_response()
        }
    }
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": "PgCluster unavailable" })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_string_is_the_request_message() {
        let read = |uri: &str| {
            Query::<wire::DeploymentsRequest>::try_from_uri(&uri.parse().unwrap())
                .unwrap()
                .0
        };
        let q = read("/d?limit=10&offset=20&live_only=true");
        assert_eq!(
            (q.limit, q.offset, q.live_only),
            (Some(10), Some(20), Some(true))
        );
        let none = read("/d");
        assert_eq!(none.limit, None);
    }

    #[test]
    fn the_staff_page_reads_like_axum_kbve() {
        let q = |pairs: &[(&str, &str)]| {
            staff::page(
                &pairs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            )
        };
        let p = q(&[]);
        assert_eq!((p.limit, p.offset, p.live_only), (50, 0, false));
        let p = q(&[("limit", "999"), ("offset", "-4"), ("live_only", "yes")]);
        assert_eq!((p.limit, p.offset, p.live_only), (200, 0, true));
        let p = q(&[("limit", "0"), ("offset", "x"), ("live_only", "on")]);
        assert_eq!((p.limit, p.offset, p.live_only), (1, 0, false));
    }

    #[test]
    fn no_account_reads_as_no_deployments() {
        let s = stats(None).unwrap();
        assert_eq!((s.total_deployments, s.earliest_deployment_at), (0, None));
    }

    #[test]
    fn both_reads_scope_to_the_caller() {
        for sql in [DEPLOYMENTS_SQL, STATS_SQL] {
            assert!(sql.contains("a.user_id = auth.uid() AND a.kind = 'user'"));
        }
        assert_eq!(
            rfc3339(PgTs("2026-05-19T12:12:54.5Z".parse().unwrap())),
            "2026-05-19T12:12:54.500Z"
        );
    }
}
