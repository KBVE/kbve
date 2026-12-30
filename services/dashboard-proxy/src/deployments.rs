//! Argo CD's applications summarised once as kbve.platform.v1.Deployments.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use kbve_proto::kbve::platform::v1 as wire;
use serde_json::Value;
use tracing::warn;

use crate::app::AppState;
use crate::forward::Cred;
use crate::policy::Svc;
use crate::reads::{Refused, refuse};

/// Argo CD answers only the names in its own `appFields` table and drops any other without a word.
const FIELDS: &str = "items.metadata.name,items.spec.destination,items.status.health,\
     items.status.sync.status";

fn health(s: &str) -> wire::AppHealth {
    match s {
        "Healthy" => wire::AppHealth::Healthy,
        "Progressing" => wire::AppHealth::Progressing,
        "Degraded" => wire::AppHealth::Degraded,
        "Missing" => wire::AppHealth::Missing,
        "Suspended" => wire::AppHealth::Suspended,
        _ => wire::AppHealth::Unknown,
    }
}

fn sync(s: &str) -> wire::AppSync {
    match s {
        "Synced" => wire::AppSync::Synced,
        "OutOfSync" => wire::AppSync::OutOfSync,
        _ => wire::AppSync::Unknown,
    }
}

/// Lower is worse: missing and degraded apps lead the attention list.
fn rank(h: wire::AppHealth) -> u8 {
    match h {
        wire::AppHealth::Missing => 0,
        wire::AppHealth::Degraded => 1,
        wire::AppHealth::Unknown | wire::AppHealth::Unspecified => 2,
        wire::AppHealth::Suspended => 3,
        wire::AppHealth::Progressing => 4,
        wire::AppHealth::Healthy => 5,
    }
}

/// The summary of an Argo CD `/api/v1/applications` answer.
pub fn summarize(json: &Value, generated_at: i64) -> wire::Deployments {
    let items = json["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let apps: Vec<(wire::DeploymentApp, wire::AppHealth, wire::AppSync)> = items
        .iter()
        .map(|a| {
            let h = health(a["status"]["health"]["status"].as_str().unwrap_or(""));
            let s = sync(a["status"]["sync"]["status"].as_str().unwrap_or(""));
            let app = wire::DeploymentApp {
                name: a["metadata"]["name"].as_str().unwrap_or("?").to_string(),
                namespace: a["spec"]["destination"]["namespace"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
                health: h as i32,
                sync: s as i32,
            };
            (app, h, s)
        })
        .collect();
    let count = |f: &dyn Fn(wire::AppHealth, wire::AppSync) -> bool| {
        apps.iter().filter(|(_, h, s)| f(*h, *s)).count() as u32
    };
    let degraded = count(&|h, _| matches!(h, wire::AppHealth::Degraded | wire::AppHealth::Missing));
    let judged = count(&|h, _| h != wire::AppHealth::Unknown);
    let mut attention: Vec<_> = apps
        .iter()
        .filter(|(_, h, s)| *h != wire::AppHealth::Healthy || *s != wire::AppSync::Synced)
        .collect();
    attention.sort_by(|a, b| {
        rank(a.1)
            .cmp(&rank(b.1))
            .then((a.2 == wire::AppSync::Synced).cmp(&(b.2 == wire::AppSync::Synced)))
            .then(a.0.name.cmp(&b.0.name))
    });
    wire::Deployments {
        total: apps.len() as u32,
        healthy: count(&|h, _| h == wire::AppHealth::Healthy),
        synced: count(&|_, s| s == wire::AppSync::Synced),
        out_of_sync: count(&|_, s| s == wire::AppSync::OutOfSync),
        degraded,
        progressing: count(&|h, _| h == wire::AppHealth::Progressing),
        attention: attention.into_iter().map(|(a, _, _)| a.clone()).collect(),
        status: if judged == 0 {
            wire::ServiceStatus::Unavailable
        } else if degraded > 0 || judged < apps.len() as u32 {
            wire::ServiceStatus::Degraded
        } else {
            wire::ServiceStatus::Ok
        } as i32,
        generated_at,
    }
}

pub async fn applications(state: &AppState, fields: &str) -> Result<Value, Refused> {
    let up = state.upstreams.get(&Svc::Argo).ok_or_else(|| {
        refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "Argo CD proxy not configured",
        )
    })?;
    let Cred::Bearer(token) = &up.cred else {
        return Err(refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "Argo CD proxy not configured",
        ));
    };
    let fail = |e: &dyn std::fmt::Display| {
        warn!(error = %e, "argo applications read failed");
        refuse(StatusCode::BAD_GATEWAY, "Argo CD read failed")
    };
    let resp = up
        .client
        .get(format!("{}/api/v1/applications", up.base))
        .query(&[("fields", fields)])
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| fail(&e))?;
    if !resp.status().is_success() {
        return Err(fail(&resp.status()));
    }
    resp.json().await.map_err(|e| fail(&e))
}

pub async fn deployments(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let run = async {
        state
            .gate
            .check_read(&headers, "argo")
            .await
            .map_err(Refused::Denied)?;
        let body: &[u8] = if body.is_empty() { b"{}" } else { &body };
        let _: wire::DeploymentsRequest = serde_json::from_slice(body)
            .map_err(|e| refuse(StatusCode::BAD_REQUEST, &format!("invalid JSON body: {e}")))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Ok::<_, Refused>(summarize(&applications(&state, FIELDS).await?, now))
    };
    match run.await {
        Ok(d) => Json(d).into_response(),
        Err(r) => r.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(name: &str, health: &str, sync: &str) -> Value {
        json!({
            "metadata": {"name": name},
            "spec": {"destination": {"namespace": name}},
            "status": {"health": {"status": health}, "sync": {"status": sync}}
        })
    }

    #[test]
    fn counts_and_puts_the_worst_first() {
        let d = summarize(
            &json!({"items": [
                app("ok", "Healthy", "Synced"),
                app("drift", "Healthy", "OutOfSync"),
                app("rolling", "Progressing", "Synced"),
                app("broken", "Degraded", "Synced"),
                app("gone", "Missing", "OutOfSync"),
            ]}),
            7,
        );
        assert_eq!(
            (
                d.total,
                d.healthy,
                d.synced,
                d.out_of_sync,
                d.degraded,
                d.progressing
            ),
            (5, 2, 3, 2, 2, 1)
        );
        let order: Vec<_> = d.attention.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(order, ["gone", "broken", "rolling", "drift"]);
        assert_eq!(d.status, wire::ServiceStatus::Degraded as i32);
        assert_eq!(d.attention[0].health, wire::AppHealth::Missing as i32);
        assert_eq!(d.generated_at, 7);
    }

    #[test]
    fn apps_nobody_could_judge_are_not_healthy_ones() {
        let status = |items: Value| summarize(&json!({ "items": items }), 0).status;
        let unavailable = wire::ServiceStatus::Unavailable as i32;
        assert_eq!(status(Value::Null), unavailable);
        assert_eq!(status(json!([app("a", "Unknown", "Synced")])), unavailable);
        assert_eq!(
            status(json!([
                app("a", "Healthy", "Synced"),
                app("b", "Unknown", "Synced")
            ])),
            wire::ServiceStatus::Degraded as i32
        );
        assert_eq!(
            status(json!([app("a", "Progressing", "OutOfSync")])),
            wire::ServiceStatus::Ok as i32
        );
    }

    #[test]
    fn the_json_carries_enums_as_numbers() {
        let d = summarize(&json!({"items": [app("a", "Degraded", "OutOfSync")]}), 0);
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["status"], 2);
        assert_eq!(v["attention"][0]["health"], 3);
        assert_eq!(v["attention"][0]["sync"], 2);
        assert_eq!(v["out_of_sync"], 1);
    }
}
