use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use jedi::supabase::SupabaseClient;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Canceled,
}

impl RunStatus {
    pub fn finished(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Canceled)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Skipped,
    Blocked,
    Canceled,
}

impl StepStatus {
    pub fn finished(self) -> bool {
        !matches!(self, Self::Pending | Self::Running)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TriggerKind {
    Manual,
    Cron,
    Webhook,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Run {
    pub id: Uuid,
    pub slug: String,
    /// The definition as it stood when the run started, so a resumed run
    /// finishes the workflow it began even after a deploy changed it.
    pub definition: Value,
    pub input: Value,
    pub status: RunStatus,
    pub error: Option<String>,
    pub actor: Option<Uuid>,
    pub trigger: TriggerKind,
    pub created_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StepRun {
    pub step_id: String,
    pub status: StepStatus,
    pub attempt: u32,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub error: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// The job or VM a running step is waiting on, so a restart can cancel it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Value>,
}

impl StepRun {
    pub fn pending(id: &str) -> Self {
        Self {
            step_id: id.to_string(),
            status: StepStatus::Pending,
            attempt: 0,
            input: None,
            output: None,
            error: None,
            started_at: None,
            finished_at: None,
            remote: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RunDetail {
    #[serde(flatten)]
    pub run: Run,
    #[serde(default)]
    pub steps: Vec<StepRun>,
}

#[async_trait]
pub trait Store: Send + Sync {
    async fn create_run(&self, run: &Run) -> Result<(), String>;
    async fn set_run(&self, run: &Run) -> Result<(), String>;
    async fn put_step(&self, run: Uuid, step: &StepRun) -> Result<(), String>;
    async fn unfinished(&self) -> Result<Vec<RunDetail>, String>;
    async fn list(&self, slug: Option<&str>, limit: u32) -> Result<Vec<Run>, String>;
    async fn get(&self, id: Uuid) -> Result<Option<RunDetail>, String>;
    async fn prune(&self, keep_days: u32) -> Result<u64, String>;
}

/// For a pod with no service key, and for tests. Lost on restart.
#[derive(Default)]
pub struct MemoryStore {
    runs: Mutex<HashMap<Uuid, RunDetail>>,
}

#[async_trait]
impl Store for MemoryStore {
    async fn create_run(&self, run: &Run) -> Result<(), String> {
        self.runs.lock().unwrap().insert(
            run.id,
            RunDetail {
                run: run.clone(),
                steps: Vec::new(),
            },
        );
        Ok(())
    }

    async fn set_run(&self, run: &Run) -> Result<(), String> {
        let mut runs = self.runs.lock().unwrap();
        let d = runs.get_mut(&run.id).ok_or("no such run")?;
        d.run = run.clone();
        Ok(())
    }

    async fn put_step(&self, run: Uuid, step: &StepRun) -> Result<(), String> {
        let mut runs = self.runs.lock().unwrap();
        let d = runs.get_mut(&run).ok_or("no such run")?;
        match d.steps.iter_mut().find(|s| s.step_id == step.step_id) {
            Some(s) => *s = step.clone(),
            None => d.steps.push(step.clone()),
        }
        Ok(())
    }

    async fn unfinished(&self) -> Result<Vec<RunDetail>, String> {
        Ok(self
            .runs
            .lock()
            .unwrap()
            .values()
            .filter(|d| !d.run.status.finished())
            .cloned()
            .collect())
    }

    async fn list(&self, slug: Option<&str>, limit: u32) -> Result<Vec<Run>, String> {
        let mut out: Vec<Run> = self
            .runs
            .lock()
            .unwrap()
            .values()
            .filter(|d| slug.is_none_or(|s| d.run.slug == s))
            .map(|d| d.run.clone())
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        out.truncate(limit as usize);
        Ok(out)
    }

    async fn get(&self, id: Uuid) -> Result<Option<RunDetail>, String> {
        Ok(self.runs.lock().unwrap().get(&id).cloned())
    }

    async fn prune(&self, keep_days: u32) -> Result<u64, String> {
        let cutoff = Timestamp::now() - SignedDuration::from_hours(24 * i64::from(keep_days));
        let mut runs = self.runs.lock().unwrap();
        let before = runs.len();
        runs.retain(|_, d| !d.run.status.finished() || d.run.created_at >= cutoff);
        Ok((before - runs.len()) as u64)
    }
}

/// The `workflows` schema through PostgREST, as the service role.
pub struct SupabaseStore {
    client: SupabaseClient,
}

impl SupabaseStore {
    pub fn new(client: SupabaseClient) -> Self {
        Self { client }
    }

    async fn rpc<T: DeserializeOwned>(&self, function: &str, args: Value) -> Result<T, String> {
        let headers = self.client.rpc_headers("workflows")?;
        let resp = self
            .client
            .client()
            .post(self.client.config().rpc_url(function))
            .headers(headers)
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

fn run_args(run: &Run) -> Value {
    json!({
        "p_id": run.id,
        "p_status": run.status,
        "p_error": run.error,
        "p_started_at": run.started_at,
        "p_finished_at": run.finished_at,
    })
}

/// `p_remote` is sent only when set, so a step without one still saves
/// against a database that predates the column.
fn step_args(run: Uuid, step: &StepRun) -> Value {
    let mut args = json!({
        "p_run_id": run,
        "p_step_id": step.step_id,
        "p_status": step.status,
        "p_attempt": step.attempt,
        "p_input": step.input,
        "p_output": step.output,
        "p_error": step.error,
        "p_started_at": step.started_at,
        "p_finished_at": step.finished_at,
    });
    if let Some(r) = &step.remote {
        args["p_remote"] = r.clone();
    }
    args
}

#[async_trait]
impl Store for SupabaseStore {
    async fn create_run(&self, run: &Run) -> Result<(), String> {
        self.rpc::<Value>(
            "service_run_create",
            json!({
                "p_id": run.id,
                "p_slug": run.slug,
                "p_definition": run.definition,
                "p_input": run.input,
                "p_actor": run.actor,
                "p_trigger": run.trigger,
            }),
        )
        .await
        .map(drop)
    }

    async fn set_run(&self, run: &Run) -> Result<(), String> {
        self.rpc::<Value>("service_run_set", run_args(run))
            .await
            .map(drop)
    }

    async fn put_step(&self, run: Uuid, step: &StepRun) -> Result<(), String> {
        self.rpc::<Value>("service_step_put", step_args(run, step))
            .await
            .map(drop)
    }

    async fn unfinished(&self) -> Result<Vec<RunDetail>, String> {
        Ok(self
            .rpc::<Option<Vec<RunDetail>>>("service_runs_unfinished", json!({}))
            .await?
            .unwrap_or_default())
    }

    async fn list(&self, slug: Option<&str>, limit: u32) -> Result<Vec<Run>, String> {
        Ok(self
            .rpc::<Option<Vec<Run>>>(
                "service_runs_list",
                json!({ "p_slug": slug, "p_limit": limit }),
            )
            .await?
            .unwrap_or_default())
    }

    async fn get(&self, id: Uuid) -> Result<Option<RunDetail>, String> {
        self.rpc("service_run_get", json!({ "p_id": id })).await
    }

    async fn prune(&self, keep_days: u32) -> Result<u64, String> {
        Ok(self
            .rpc::<Option<u64>>("service_runs_prune", json!({ "p_keep_days": keep_days }))
            .await?
            .unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_times_read_postgres_offsets_and_write_z() {
        let step: StepRun = serde_json::from_value(json!({
            "step_id": "s", "status": "running", "attempt": 1,
            "started_at": "2026-11-24T05:00:00.25-05:00",
            "finished_at": null,
        }))
        .unwrap();
        let out = serde_json::to_value(&step).unwrap();
        assert_eq!(out["started_at"], "2026-11-24T10:00:00.25Z");
        assert_eq!(out["finished_at"], Value::Null);
    }

    #[test]
    fn remote_is_sent_only_when_a_step_has_one() {
        let mut s = StepRun::pending("s");
        assert!(step_args(Uuid::nil(), &s).get("p_remote").is_none());
        s.remote = Some(json!({ "vm": "fc-1" }));
        assert_eq!(
            step_args(Uuid::nil(), &s)["p_remote"],
            json!({ "vm": "fc-1" })
        );
        let back: StepRun = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(back.remote, s.remote);
    }

    #[tokio::test]
    async fn prune_keeps_what_is_newer_than_the_cutoff() {
        let store = MemoryStore::default();
        let run = |hours: i64| Run {
            id: Uuid::new_v4(),
            slug: "s".into(),
            definition: Value::Null,
            input: Value::Null,
            status: RunStatus::Succeeded,
            error: None,
            actor: None,
            trigger: TriggerKind::Manual,
            created_at: Timestamp::now() - SignedDuration::from_hours(hours),
            started_at: None,
            finished_at: None,
        };
        let (old, new) = (run(49), run(47));
        store.create_run(&old).await.unwrap();
        store.create_run(&new).await.unwrap();
        assert_eq!(store.prune(2).await.unwrap(), 1);
        assert!(store.get(old.id).await.unwrap().is_none());
        assert!(store.get(new.id).await.unwrap().is_some());
    }
}
