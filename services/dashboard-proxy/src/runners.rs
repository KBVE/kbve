//! The project's GitLab runners and the jobs on and waiting for them, as kbve.ci.v1.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use kbve_proto::kbve::ci::v1 as wire;
use serde_json::Value;

use crate::app::AppState;
use crate::auth::OPS_SCOPE;
use crate::policy::Need;
use crate::reads::Refused;
use crate::schedules::{Schedules, configured, request};

/// Every open page shares one read of GitLab, which answers 429 to a crowd.
const FRESH: Duration = Duration::from_secs(10);
const PAGE: usize = 100;

/// The last answer; held while the next is read, so a crowd waits for one.
#[derive(Default)]
pub struct Cache(tokio::sync::Mutex<Option<(Instant, wire::ListRunnersResponse)>>);

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(text).collect())
        .unwrap_or_default()
}

/// None for one of gitlab.com's own shared runners.
fn runner(v: &Value) -> Option<wire::CiRunner> {
    if v["is_shared"].as_bool() == Some(true) {
        return None;
    }
    Some(wire::CiRunner {
        id: v["id"].as_i64()?,
        name: text(&v["description"]),
        status: text(&v["status"]),
        paused: v["paused"].as_bool().unwrap_or(false),
        detail: None,
    })
}

fn detail(v: &Value) -> wire::CiRunnerDetail {
    wire::CiRunnerDetail {
        tags: texts(&v["tag_list"]),
        contacted_at: text(&v["contacted_at"]),
    }
}

fn job(v: &Value) -> Option<wire::CiRunnerJob> {
    let since = [&v["started_at"], &v["created_at"]]
        .into_iter()
        .find(|t| t.is_string())
        .map(text);
    Some(wire::CiRunnerJob {
        id: v["id"].as_i64()?,
        name: text(&v["name"]),
        r#ref: text(&v["ref"]),
        web_url: text(&v["web_url"]),
        tags: texts(&v["tag_list"]),
        since: since.unwrap_or_default(),
        runner_id: v["runner"]["id"].as_i64(),
    })
}

/// GitLab's page of jobs, oldest first, and whether the page was full.
fn jobs(v: &Value) -> (Vec<wire::CiRunnerJob>, bool) {
    let rows = v.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut jobs: Vec<_> = rows.iter().filter_map(job).collect();
    jobs.sort_by(|a, b| a.since.cmp(&b.since));
    (jobs, rows.len() >= PAGE)
}

async fn read(s: &Schedules) -> Result<wire::ListRunnersResponse, Refused> {
    let runners = s.project_path(&format!("runners?per_page={PAGE}"));
    let running = s.project_path(&format!("jobs?scope[]=running&per_page={PAGE}"));
    let waiting = s.project_path(&format!("jobs?scope[]=pending&per_page={PAGE}"));
    let (runners, running, waiting) =
        tokio::try_join!(s.read(&runners), s.read(&running), s.read(&waiting))?;

    let listed = runners.as_array().map(Vec::as_slice).unwrap_or_default();
    let runners =
        futures_util::future::join_all(listed.iter().filter_map(runner).map(|mut r| async move {
            let v = s.read(&s.api_path(&format!("runners/{}", r.id))).await;
            r.detail = v.ok().map(|v| detail(&v));
            r
        }))
        .await;
    let (running, more_running) = jobs(&running);
    let (waiting, more_waiting) = jobs(&waiting);
    Ok(wire::ListRunnersResponse {
        runners,
        running,
        waiting,
        truncated: more_running || more_waiting,
    })
}

pub async fn list(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    let run = async {
        state
            .gate
            .check_or_key(&headers, Need::View, OPS_SCOPE, "gitlab")
            .await
            .map_err(Refused::Denied)?;
        let _: wire::ListRunnersRequest = request(&body)?;
        let s = configured(&state)?;
        let mut last = s.runners.0.lock().await;
        if let Some((at, answer)) = last.as_ref()
            && at.elapsed() < FRESH
        {
            return Ok(answer.clone());
        }
        let answer = read(s).await?;
        *last = Some((Instant::now(), answer.clone()));
        Ok::<_, Refused>(answer)
    };
    match run.await {
        Ok(r) => Json(r).into_response(),
        Err(r) => r.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shared_runner_is_left_out() {
        let r = json!({"id": 1, "description": "gmktec", "status": "online", "paused": false});
        assert_eq!(runner(&r).unwrap().name, "gmktec");
        assert!(runner(&json!({"id": 2, "is_shared": true})).is_none());
    }

    #[test]
    fn jobs_come_oldest_first_and_a_waiting_one_has_no_runner() {
        let (got, full) = jobs(&json!([
            {"id": 2, "created_at": "2026-12-25T01:05:00Z", "started_at": null, "runner": null},
            {"id": 1, "created_at": "2026-12-25T01:00:00Z", "started_at": "2026-12-25T01:02:00Z",
             "runner": {"id": 9}, "tag_list": ["gmktec"]},
        ]));
        assert_eq!(got.iter().map(|j| j.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(got[0].since, "2026-12-25T01:02:00Z");
        assert_eq!((got[0].runner_id, got[1].runner_id), (Some(9), None));
        assert!(!full);
        let v = serde_json::to_value(&got[1]).unwrap();
        assert!(v.get("runner_id").is_none());
    }

    #[test]
    fn a_full_page_says_there_may_be_more() {
        let page: Vec<_> = (0..PAGE).map(|id| json!({"id": id})).collect();
        assert!(jobs(&json!(page)).1);
    }
}
