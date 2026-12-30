//! Allowlisted GitLab pipeline schedules, listed and played as kbve.ci.v1.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use kbve_proto::kbve::ci::v1 as wire;
use serde_json::Value;
use tracing::{info, warn};

use crate::app::AppState;
use crate::auth::{OPS_SCOPE, RUN_SCOPE};
use crate::policy::Need;
use crate::reads::{Refused, refuse};

/// Name → GitLab schedule id. A caller only ever names one of these.
pub const ALLOWED: &[(&str, u64)] = &[("dashboard-feeds", 4563682), ("windmill-watch", 4580467)];

/// A pipeline in one of these is still to finish, so the schedule is not played again.
const BUSY: &[&str] = &[
    "created",
    "waiting_for_resource",
    "preparing",
    "pending",
    "running",
];

/// How long a play whose pipeline has not shown up still blocks the next one.
const PLAY_GRACE: Duration = Duration::from_secs(120);

/// A play GitLab took, and the schedule's last pipeline before it.
struct Played {
    before: Option<i64>,
    at: Instant,
}

impl Played {
    /// GitLab still shows the old pipeline, so its status says nothing about this play.
    fn unseen(&self, last: Option<i64>, now: Instant) -> bool {
        last == self.before && now.duration_since(self.at) < PLAY_GRACE
    }
}

struct Allowed {
    name: String,
    id: u64,
    /// Held from the busy check to the play; what it holds outlives a caller who hangs up.
    played: tokio::sync::Mutex<Option<Played>>,
}

fn allowed(names: &[(&str, u64)]) -> Vec<Allowed> {
    names
        .iter()
        .map(|(name, id)| Allowed {
            name: name.to_string(),
            id: *id,
            played: tokio::sync::Mutex::new(None),
        })
        .collect()
}

pub struct Schedules {
    /// `<api>`, for what GitLab keeps outside the project.
    api: String,
    /// `<api>/projects/<id>`.
    project: String,
    /// The project's page, for the pipelines link.
    web: String,
    token: String,
    client: reqwest::Client,
    allowed: Vec<Allowed>,
    /// Play answers before GitLab has made the pipeline; it is looked for this often, this many times.
    settle: (Duration, u32),
    pub(crate) runners: crate::runners::Cache,
}

impl Schedules {
    pub fn new(
        api: &str,
        project: &str,
        web: &str,
        token: String,
        client: reqwest::Client,
    ) -> Self {
        Self {
            api: api.trim_end_matches('/').to_string(),
            project: format!("{}/projects/{project}", api.trim_end_matches('/')),
            web: web.trim_end_matches('/').to_string(),
            token,
            client,
            allowed: allowed(ALLOWED),
            settle: (Duration::from_millis(500), 10),
            runners: crate::runners::Cache::default(),
        }
    }

    #[cfg(test)]
    pub fn with_allowed(mut self, names: &[(&str, u64)], settle: (Duration, u32)) -> Self {
        self.allowed = allowed(names);
        self.settle = settle;
        self
    }

    fn named(&self, name: &str) -> Option<&Allowed> {
        self.allowed.iter().find(|a| a.name == name)
    }

    fn pipelines_url(&self) -> String {
        format!("{}/-/pipelines?source=schedule", self.web)
    }

    pub(crate) fn api_path(&self, path: &str) -> String {
        format!("{}/{path}", self.api)
    }

    pub(crate) fn project_path(&self, path: &str) -> String {
        format!("{}/{path}", self.project)
    }

    pub(crate) async fn read(&self, url: &str) -> Result<Value, Refused> {
        let failed = |e: &dyn std::fmt::Display| {
            warn!(url, error = %e, "gitlab read failed");
            refuse(StatusCode::BAD_GATEWAY, "GitLab read failed")
        };
        let resp = self
            .client
            .get(url)
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await
            .map_err(|e| failed(&e))?;
        if !resp.status().is_success() {
            return Err(failed(&resp.status()));
        }
        resp.json().await.map_err(|e| failed(&e))
    }

    async fn get(&self, id: u64) -> Result<Value, Refused> {
        let resp = self
            .client
            .get(format!("{}/pipeline_schedules/{id}", self.project))
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await
            .map_err(|e| failed(id, &e))?;
        if !resp.status().is_success() {
            return Err(failed(id, &resp.status()));
        }
        resp.json().await.map_err(|e| failed(id, &e))
    }

    /// `played` stays set when GitLab's answer is lost, since the play may have gone through.
    async fn play(
        &self,
        id: u64,
        before: Option<i64>,
        played: &mut Option<Played>,
    ) -> Result<(), Refused> {
        *played = Some(Played {
            before,
            at: Instant::now(),
        });
        let resp = self
            .client
            .post(format!("{}/pipeline_schedules/{id}/play", self.project))
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await
            .map_err(|e| failed(id, &e))?;
        if resp.status().is_success() {
            return Ok(());
        }
        *played = None;
        match resp.status() {
            StatusCode::TOO_MANY_REQUESTS => Err(refuse(
                StatusCode::TOO_MANY_REQUESTS,
                "GitLab refused the play as too soon after the last; try again shortly",
            )),
            s => Err(failed(id, &s)),
        }
    }
}

fn failed(id: u64, e: &dyn std::fmt::Display) -> Refused {
    warn!(schedule = id, error = %e, "gitlab schedule call failed");
    refuse(StatusCode::BAD_GATEWAY, "GitLab schedule call failed")
}

fn pipeline(v: &Value) -> Option<wire::SchedulePipeline> {
    Some(wire::SchedulePipeline {
        id: v.get("id")?.as_i64()?,
        status: v["status"].as_str().unwrap_or_default().to_string(),
        web_url: v["web_url"].as_str().unwrap_or_default().to_string(),
    })
}

/// GitLab's `GET /pipeline_schedules/:id` answer, under its allowlist name.
pub fn schedule(name: &str, v: &Value) -> wire::Schedule {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    wire::Schedule {
        name: name.to_string(),
        description: text("description"),
        cron: text("cron"),
        cron_timezone: text("cron_timezone"),
        active: v["active"].as_bool().unwrap_or(false),
        next_run_at: text("next_run_at"),
        last_pipeline: pipeline(&v["last_pipeline"]),
    }
}

fn busy(p: Option<&wire::SchedulePipeline>) -> bool {
    p.is_some_and(|p| BUSY.contains(&p.status.as_str()))
}

pub(crate) fn configured(state: &AppState) -> Result<&Schedules, Refused> {
    state.schedules.as_ref().ok_or_else(|| {
        refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "pipeline schedules not configured",
        )
    })
}

pub(crate) fn request<T: serde::de::DeserializeOwned>(body: &Bytes) -> Result<T, Refused> {
    let body: &[u8] = if body.is_empty() { b"{}" } else { body };
    serde_json::from_slice(body)
        .map_err(|e| refuse(StatusCode::BAD_REQUEST, &format!("invalid JSON body: {e}")))
}

pub async fn list(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    let run = async {
        state
            .gate
            .check_or_key(&headers, Need::View, OPS_SCOPE, "gitlab")
            .await
            .map_err(Refused::Denied)?;
        let _: wire::ListSchedulesRequest = request(&body)?;
        let s = configured(&state)?;
        let got = futures_util::future::join_all(
            s.allowed
                .iter()
                .map(|a| async move { s.get(a.id).await.map(|v| schedule(&a.name, &v)) }),
        )
        .await;
        Ok::<_, Refused>(wire::ListSchedulesResponse {
            schedules: got.into_iter().collect::<Result<_, _>>()?,
        })
    };
    match run.await {
        Ok(r) => Json(r).into_response(),
        Err(r) => r.into_response(),
    }
}

pub async fn run(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    let run = async {
        let caller = state
            .gate
            .check_or_key(&headers, Need::Manage, RUN_SCOPE, "gitlab")
            .await
            .map_err(Refused::Denied)?;
        let req: wire::RunScheduleRequest = request(&body)?;
        let s = configured(&state)?;
        let Some(named) = s.named(&req.name) else {
            return Err(refuse(StatusCode::NOT_FOUND, "Unknown schedule"));
        };

        let id = named.id;

        let mut played = named.played.lock().await;
        let last = pipeline(&s.get(id).await?["last_pipeline"]);
        let before = last.as_ref().map(|p| p.id);
        if busy(last.as_ref())
            || played
                .as_ref()
                .is_some_and(|p| p.unseen(before, Instant::now()))
        {
            return Err(refuse(
                StatusCode::CONFLICT,
                "This schedule's last pipeline has not finished",
            ));
        }
        s.play(id, before, &mut played).await?;
        drop(played);
        info!(user_id = %caller.user_id, name = req.name, schedule = id, "schedule played");

        let mut started = None;
        for _ in 0..s.settle.1 {
            tokio::time::sleep(s.settle.0).await;
            let Ok(now) = s.get(id).await else { continue };
            started = pipeline(&now["last_pipeline"]).filter(|p| Some(p.id) != before);
            if started.is_some() {
                break;
            }
        }
        match &started {
            Some(p) => info!(
                name = req.name,
                pipeline = p.id,
                "schedule pipeline started"
            ),
            None => warn!(
                name = req.name,
                "schedule played but its pipeline was not seen"
            ),
        }
        Ok::<_, Refused>(wire::RunScheduleResponse {
            name: req.name,
            pipeline: started,
            pipelines_url: s.pipelines_url(),
        })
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
    fn a_schedule_reads_gitlabs_answer() {
        let s = schedule(
            "dashboard-feeds",
            &json!({
                "id": 4563682, "description": "dashboard feeds", "cron": "0 6 * * 1",
                "cron_timezone": "UTC", "active": true, "next_run_at": "2026-12-21T06:00:00.000Z",
                "last_pipeline": {"id": 7, "status": "success", "web_url": "https://x/7"}
            }),
        );
        assert_eq!(s.name, "dashboard-feeds");
        assert_eq!(s.cron, "0 6 * * 1");
        assert!(s.active);
        assert_eq!(s.last_pipeline.as_ref().map(|p| p.id), Some(7));
        assert!(!busy(s.last_pipeline.as_ref()));
    }

    #[test]
    fn a_schedule_that_never_ran_has_no_pipeline_and_none_in_its_json() {
        let s = schedule("windmill-watch", &json!({"last_pipeline": null}));
        assert!(s.last_pipeline.is_none());
        assert!(!busy(None));
        let v = serde_json::to_value(&s).unwrap();
        assert!(v.get("last_pipeline").is_none());
    }

    #[test]
    fn a_play_is_unseen_until_a_new_pipeline_or_the_grace_ends() {
        let at = Instant::now();
        for before in [None, Some(7)] {
            let p = Played { before, at };
            assert!(p.unseen(before, at));
            assert!(!p.unseen(Some(8), at));
            assert!(!p.unseen(before, at + PLAY_GRACE));
        }
    }

    #[test]
    fn unfinished_pipelines_are_busy() {
        for status in BUSY {
            let p = wire::SchedulePipeline {
                id: 1,
                status: status.to_string(),
                web_url: String::new(),
            };
            assert!(busy(Some(&p)), "{status}");
        }
    }
}
