use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinSet;

use crate::def::{Action, EdgeStep, FirecrackerStep, WindmillStep};
use crate::exec::{Connector, Started};

pub struct Windmill {
    pub base: String,
    pub workspace: String,
    pub token: String,
}

pub struct Edge {
    /// The Supabase gateway; functions are served under `/functions/v1`.
    pub base: String,
    pub service_key: String,
}

/// What each runtime is reachable at. A missing one fails its steps with a
/// message that says so, rather than keeping the service from starting.
pub struct Runtimes {
    pub http: Client,
    /// For firecracker-ctl: a VM lives on one of its pods, so every request
    /// takes a new connection and the Service may pick the other pod.
    pub fresh: Client,
    pub windmill: Option<Windmill>,
    pub edge: Option<Edge>,
    pub firecracker: Option<String>,
    pub poll: Duration,
    undo: Arc<Mutex<JoinSet<()>>>,
}

impl Runtimes {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let windmill = match (var("WINDMILL_URL"), var("WINDMILL_TOKEN")) {
            (Some(base), Some(token)) => Some(Windmill {
                base: base.trim_end_matches('/').to_string(),
                workspace: var("WINDMILL_WORKSPACE").unwrap_or_else(|| "kbve".into()),
                token,
            }),
            _ => None,
        };
        let edge = match (var("SUPABASE_URL"), var("SUPABASE_SERVICE_ROLE_KEY")) {
            (Some(base), Some(service_key)) => Some(Edge {
                base: base.trim_end_matches('/').to_string(),
                service_key,
            }),
            _ => None,
        };
        let client = || {
            Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(60))
        };
        Self::new(
            client().build().expect("http client"),
            client()
                .pool_max_idle_per_host(0)
                .build()
                .expect("http client"),
            windmill,
            edge,
            var("FIRECRACKER_URL").map(|u| u.trim_end_matches('/').to_string()),
            Duration::from_millis(1500),
        )
    }

    pub fn new(
        http: Client,
        fresh: Client,
        windmill: Option<Windmill>,
        edge: Option<Edge>,
        firecracker: Option<String>,
        poll: Duration,
    ) -> Self {
        Self {
            http,
            fresh,
            windmill,
            edge,
            firecracker,
            poll,
            undo: Arc::default(),
        }
    }

    pub fn summary(&self) -> Value {
        json!({
            "windmill": self.windmill.is_some(),
            "edge": self.edge.is_some(),
            "firecracker": self.firecracker.is_some(),
        })
    }
}

fn name_ok(s: &str, extra: &[char]) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || extra.contains(&c))
}

async fn body_of(resp: Response, what: &str) -> Result<Value, String> {
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("{what}: {e}"))?;
    if !status.is_success() {
        let snippet: String = text.chars().take(400).collect();
        return Err(format!("{what} answered {status}: {snippet}"));
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

fn object_or_empty(v: &Value) -> Value {
    if v.is_null() { json!({}) } else { v.clone() }
}

fn transient(status: StatusCode) -> bool {
    status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS
}

enum Undo {
    Windmill {
        http: Client,
        api: String,
        token: String,
        job: String,
    },
    Vm {
        http: Client,
        base: String,
        vm: String,
        backoff: Duration,
    },
}

impl Undo {
    fn id(&self) -> &str {
        match self {
            Undo::Windmill { job, .. } => job,
            Undo::Vm { vm, .. } => vm,
        }
    }

    fn remote(&self) -> Value {
        match self {
            Undo::Windmill { job, .. } => json!({ "windmill": job }),
            Undo::Vm { vm, .. } => json!({ "vm": vm }),
        }
    }

    async fn send(self) {
        match self {
            Undo::Windmill {
                http,
                api,
                token,
                job,
            } => {
                let sent = http
                    .post(format!("{api}/jobs_u/queue/cancel/{job}"))
                    .bearer_auth(token)
                    .json(&json!({ "reason": "kbve-workflows gave up on this step" }))
                    .send()
                    .await;
                if let Err(e) = sent.and_then(Response::error_for_status) {
                    tracing::warn!(%job, "could not cancel windmill job: {e}");
                }
            }
            Undo::Vm {
                http,
                base,
                vm,
                backoff,
            } => {
                for n in 1..=6 {
                    match http.delete(format!("{base}/vm/{vm}")).send().await {
                        Ok(r) if r.status().is_success() => return,
                        Ok(r) if r.status() != StatusCode::NOT_FOUND => {
                            tracing::warn!(%vm, "could not destroy vm: {}", r.status())
                        }
                        Ok(_) => {}
                        Err(e) => tracing::warn!(%vm, "could not destroy vm: {e}"),
                    }
                    tokio::time::sleep(backoff * n).await;
                }
            }
        }
    }
}

fn track(set: &Mutex<JoinSet<()>>, work: impl Future<Output = ()> + Send + 'static) {
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let mut set = set.lock().unwrap();
    while set.try_join_next().is_some() {}
    set.spawn(work);
}

/// Undoes remote work when the step stops waiting on it for any reason
/// other than seeing it finish: a timeout, an abort, or a failed poll.
struct Leash {
    undo: Option<Undo>,
    set: Arc<Mutex<JoinSet<()>>>,
}

impl Leash {
    fn release(mut self) {
        self.undo = None;
    }
}

impl Drop for Leash {
    fn drop(&mut self) {
        if let Some(undo) = self.undo.take() {
            track(&self.set, undo.send());
        }
    }
}

impl Runtimes {
    /// Runs `start` to the end even if the step gives up meanwhile, so the
    /// work it starts is always known and can be undone.
    async fn begin(
        &self,
        start: impl Future<Output = Result<String, String>> + Send + 'static,
        undo: impl FnOnce(String) -> Undo + Send + 'static,
        started: &Started,
    ) -> Result<(String, Leash), String> {
        let (tx, rx) = oneshot::channel();
        track(&self.undo, async move {
            if let Err(Ok(orphan)) = tx.send(start.await.map(undo)) {
                orphan.send().await;
            }
        });
        let undo = rx.await.map_err(|_| "the start request was dropped")??;
        started.send(undo.remote());
        let id = undo.id().to_string();
        Ok((
            id,
            Leash {
                undo: Some(undo),
                set: self.undo.clone(),
            },
        ))
    }

    fn undo_for(&self, remote: &Value) -> Option<Undo> {
        if let Some(job) = remote.get("windmill").and_then(Value::as_str) {
            let wm = self.windmill.as_ref()?;
            return Some(Undo::Windmill {
                http: self.http.clone(),
                api: format!("{}/api/w/{}", wm.base, wm.workspace),
                token: wm.token.clone(),
                job: job.to_string(),
            });
        }
        let vm = remote.get("vm").and_then(Value::as_str)?;
        Some(Undo::Vm {
            http: self.fresh.clone(),
            base: self.firecracker.clone()?,
            vm: vm.to_string(),
            backoff: self.poll.min(Duration::from_millis(250)),
        })
    }
}

impl Runtimes {
    async fn windmill(&self, w: &WindmillStep, started: &Started) -> Result<Value, String> {
        let wm = self
            .windmill
            .as_ref()
            .ok_or("windmill is not configured here")?;
        if !name_ok(&w.path, &['/']) {
            return Err(format!("{:?} is not a script path", w.path));
        }
        let api = format!("{}/api/w/{}", wm.base, wm.workspace);
        let request = self
            .http
            .post(format!("{api}/jobs/run/p/{}", w.path))
            .bearer_auth(&wm.token)
            .json(&object_or_empty(&w.args));
        let undo = {
            let (http, api, token) = (self.http.clone(), api.clone(), wm.token.clone());
            move |job| Undo::Windmill {
                http,
                api,
                token,
                job,
            }
        };
        let (job, leash) = self
            .begin(
                async move {
                    let resp = request.send().await.map_err(|e| format!("windmill: {e}"))?;
                    let started = body_of(resp, "windmill").await?;
                    Ok(started
                        .as_str()
                        .ok_or("windmill returned no job id")?
                        .trim_matches('"')
                        .to_string())
                },
                undo,
                started,
            )
            .await?;
        loop {
            tokio::time::sleep(self.poll).await;
            let sent = self
                .http
                .get(format!("{api}/jobs_u/completed/get_result_maybe/{job}"))
                .bearer_auth(&wm.token)
                .send()
                .await;
            let resp = match sent {
                Ok(r) if !transient(r.status()) => r,
                Ok(r) => {
                    tracing::debug!(%job, "windmill poll answered {}", r.status());
                    continue;
                }
                Err(e) => {
                    tracing::debug!(%job, "windmill poll: {e}");
                    continue;
                }
            };
            let r = body_of(resp, "windmill").await?;
            if r.get("completed").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            leash.release();
            let result = r.get("result").cloned().unwrap_or(Value::Null);
            return if r.get("success").and_then(Value::as_bool) == Some(true) {
                Ok(result)
            } else {
                Err(result
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("job {job} failed: {result}")))
            };
        }
    }

    async fn edge(&self, e: &EdgeStep) -> Result<Value, String> {
        let edge = self
            .edge
            .as_ref()
            .ok_or("edge functions are not configured here")?;
        if !name_ok(&e.function, &[]) {
            return Err(format!("{:?} is not a function name", e.function));
        }
        body_of(
            self.http
                .post(format!("{}/functions/v1/{}", edge.base, e.function))
                .header("apikey", &edge.service_key)
                .bearer_auth(&edge.service_key)
                .json(&object_or_empty(&e.body))
                .send()
                .await
                .map_err(|err| format!("edge: {err}"))?,
            "edge",
        )
        .await
    }

    async fn firecracker(&self, f: &FirecrackerStep, started: &Started) -> Result<Value, String> {
        let base = self
            .firecracker
            .as_ref()
            .ok_or("firecracker is not configured here")?;
        let entrypoint = f.entrypoint.clone().unwrap_or_else(|| {
            if f.rootfs.contains("python") {
                "/usr/bin/python3".into()
            } else if f.rootfs.contains("node") {
                "/usr/bin/node".into()
            } else {
                "/bin/sh".into()
            }
        });
        let env: Vec<(String, String)> = f
            .env
            .iter()
            .map(|(k, v)| {
                let s = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (k.clone(), s)
            })
            .collect();
        let code = format!("{}{}", prelude(&entrypoint, &env)?, f.code);
        let timeout_ms = f.timeout_ms.unwrap_or(30_000);
        let request = self.fresh.post(format!("{base}/vm/create")).json(&json!({
            "rootfs": f.rootfs,
            "entrypoint": entrypoint,
            "env": { "CODE": code },
            "packages": f.packages,
            "timeout_ms": timeout_ms,
            "vcpu_count": f.vcpu_count.unwrap_or(1),
            "mem_size_mib": f.mem_size_mib.unwrap_or(128),
        }));
        let undo = {
            let (http, base, backoff) = (
                self.fresh.clone(),
                base.clone(),
                self.poll.min(Duration::from_millis(250)),
            );
            move |vm| Undo::Vm {
                http,
                base,
                vm,
                backoff,
            }
        };
        let (vm, leash) = self
            .begin(
                async move {
                    let resp = request
                        .send()
                        .await
                        .map_err(|e| format!("firecracker: {e}"))?;
                    let created = body_of(resp, "firecracker").await?;
                    Ok(created
                        .get("vm_id")
                        .and_then(Value::as_str)
                        .ok_or("firecracker returned no vm_id")?
                        .to_string())
                },
                undo,
                started,
            )
            .await?;
        loop {
            tokio::time::sleep(self.poll.min(Duration::from_millis(1000))).await;
            let Ok(resp) = self
                .fresh
                .get(format!("{base}/vm/{vm}/result"))
                .send()
                .await
            else {
                continue;
            };
            // VMs live in the memory of the pod that made them, and the
            // Service has two pods and no affinity: a 404 is often the other
            // one. The step's timeout bounds a VM that really is gone.
            let s = resp.status();
            if matches!(s, StatusCode::ACCEPTED | StatusCode::NOT_FOUND) || transient(s) {
                continue;
            }
            let r = body_of(resp, "firecracker").await?;
            leash.release();
            let exit = r.get("exit_code").and_then(Value::as_i64).unwrap_or(-1);
            let status = r.get("status").and_then(Value::as_str).unwrap_or("");
            let stdout = r
                .get("stdout")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let stderr = r
                .get("stderr")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if status != "completed" || exit != 0 {
                let tail: String = stderr
                    .chars()
                    .rev()
                    .take(400)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                return Err(format!("vm {vm} {status} with exit {exit}: {tail}"));
            }
            let parsed = serde_json::from_str::<Value>(stdout.trim()).ok();
            return Ok(json!({
                "stdout": stdout,
                "stderr": stderr,
                "exit_code": exit,
                "duration_ms": r.get("duration_ms"),
                "json": parsed,
            }));
        }
    }
}

/// firecracker-ctl hands the VM only `CODE`, so a step's `env` reaches the
/// program as a first line in its own language.
fn prelude(entrypoint: &str, env: &[(String, String)]) -> Result<String, String> {
    if env.is_empty() {
        return Ok(String::new());
    }
    for (k, _) in env {
        let ok = k.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
            && k.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if !ok {
            return Err(format!("env name {k:?} must be UPPER_SNAKE"));
        }
    }
    let map: serde_json::Map<String, Value> = env
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    let literal = Value::String(Value::Object(map).to_string()).to_string();
    Ok(
        if entrypoint.ends_with("python3") || entrypoint.ends_with("python") {
            format!("import os as _o, json as _j; _o.environ.update(_j.loads({literal}))\n")
        } else if entrypoint.ends_with("node") {
            format!("Object.assign(process.env, JSON.parse({literal}));\n")
        } else {
            env.iter()
                .map(|(k, v)| format!("export {k}='{}'\n", v.replace('\'', "'\\''")))
                .collect()
        },
    )
}

#[async_trait]
impl Connector for Runtimes {
    async fn call(&self, action: &Action, started: &Started) -> Result<Value, String> {
        match action {
            Action::Windmill(w) => self.windmill(w, started).await,
            Action::Edge(e) => self.edge(e).await,
            Action::Firecracker(f) => self.firecracker(f, started).await,
        }
    }

    async fn cancel(&self, remote: &Value) {
        match self.undo_for(remote) {
            Some(undo) => undo.send().await,
            None => tracing::warn!(%remote, "no runtime here can cancel this"),
        }
    }

    async fn drain(&self, within: Duration) {
        let mut set = std::mem::take(&mut *self.undo.lock().unwrap());
        let all = async { while set.join_next().await.is_some() {} };
        if tokio::time::timeout(within, all).await.is_err() {
            tracing::warn!("gave up waiting on remote cancels");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::def::Definition;
    use crate::exec::Engine;
    use crate::store::{MemoryStore, RunStatus, Store, TriggerKind};
    use axum::{
        Json, Router,
        extract::{ConnectInfo, Path},
        http::StatusCode,
        routing::{delete, get, post},
    };
    use jiff::Timestamp;
    use std::collections::HashSet;
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicU32, Ordering};
    use uuid::Uuid;

    async fn serve(app: Router) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
                .await
                .unwrap()
        });
        format!("http://{addr}")
    }

    fn runtimes(base: &str) -> Runtimes {
        Runtimes::new(
            Client::new(),
            Client::builder().pool_max_idle_per_host(0).build().unwrap(),
            Some(Windmill {
                base: base.into(),
                workspace: "kbve".into(),
                token: "t".into(),
            }),
            Some(Edge {
                base: base.into(),
                service_key: "k".into(),
            }),
            Some(base.into()),
            Duration::from_millis(5),
        )
    }

    type Peers = Arc<Mutex<Vec<SocketAddr>>>;

    fn distinct(peers: &Peers) -> usize {
        peers.lock().unwrap().iter().collect::<HashSet<_>>().len()
    }

    #[tokio::test]
    async fn windmill_runs_then_polls_for_the_result() {
        let polls = Arc::new(AtomicU32::new(0));
        let p = polls.clone();
        let app = Router::new()
            .route("/api/w/kbve/jobs/run/p/f/web/poem", post(|Json(b): Json<Value>| async move {
                assert_eq!(b, json!({ "author": "Keats" }));
                "\"job-1\""
            }))
            .route("/api/w/kbve/jobs_u/completed/get_result_maybe/{id}", get(move |Path(id): Path<String>| {
                let p = p.clone();
                async move {
                    assert_eq!(id, "job-1");
                    if p.fetch_add(1, Ordering::SeqCst) < 2 {
                        Json(json!({ "completed": false }))
                    } else {
                        Json(json!({ "completed": true, "success": true, "result": { "lines": ["x"] } }))
                    }
                }
            }));
        let r = runtimes(&serve(app).await);
        let out = r
            .call(
                &Action::Windmill(WindmillStep {
                    path: "f/web/poem".into(),
                    args: json!({ "author": "Keats" }),
                }),
                &Started::nowhere(),
            )
            .await
            .unwrap();
        assert_eq!(out, json!({ "lines": ["x"] }));
        assert_eq!(polls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn windmill_failure_carries_its_message() {
        let app = Router::new()
            .route("/api/w/kbve/jobs/run/p/f/web/joke", post(|| async { "j" }))
            .route("/api/w/kbve/jobs_u/completed/get_result_maybe/{id}", get(|| async {
                Json(json!({ "completed": true, "success": false, "result": { "error": { "message": "nope" } } }))
            }));
        let r = runtimes(&serve(app).await);
        let err = r
            .call(
                &Action::Windmill(WindmillStep {
                    path: "f/web/joke".into(),
                    args: Value::Null,
                }),
                &Started::nowhere(),
            )
            .await
            .unwrap_err();
        assert_eq!(err, "nope");
    }

    #[tokio::test]
    async fn edge_sends_the_service_key_and_reports_errors() {
        let app = Router::new()
            .route(
                "/functions/v1/health",
                post(|h: axum::http::HeaderMap| async move {
                    assert_eq!(h["apikey"], "k");
                    Json(json!({ "ok": true }))
                }),
            )
            .route(
                "/functions/v1/down",
                post(|| async { (StatusCode::BAD_GATEWAY, "upstream") }),
            );
        let r = runtimes(&serve(app).await);
        let ok = r
            .call(
                &Action::Edge(EdgeStep {
                    function: "health".into(),
                    body: Value::Null,
                }),
                &Started::nowhere(),
            )
            .await;
        assert_eq!(ok.unwrap(), json!({ "ok": true }));
        let err = r
            .call(
                &Action::Edge(EdgeStep {
                    function: "down".into(),
                    body: Value::Null,
                }),
                &Started::nowhere(),
            )
            .await;
        assert!(err.unwrap_err().contains("502"));
        let bad = r
            .call(
                &Action::Edge(EdgeStep {
                    function: "../x".into(),
                    body: Value::Null,
                }),
                &Started::nowhere(),
            )
            .await;
        assert!(bad.unwrap_err().contains("not a function name"));
    }

    #[tokio::test]
    async fn firecracker_passes_code_and_stringified_env_then_waits() {
        let polls = Arc::new(AtomicU32::new(0));
        let p = polls.clone();
        let peers: Peers = Arc::default();
        let seen = peers.clone();
        let app = Router::new()
            .route("/vm/create", post(|Json(b): Json<Value>| async move {
                assert_eq!(b["entrypoint"], "/usr/bin/python3");
                assert_eq!(
                    b["env"]["CODE"],
                    "import os as _o, json as _j; _o.environ.update(_j.loads(\"{\\\"POEM\\\":\\\"[\\\\\\\"a\\\\\\\"]\\\"}\"))\nprint(1)"
                );
                Json(json!({ "vm_id": "fc-1", "status": "creating" }))
            }))
            .route("/vm/{id}/result", get(move |ConnectInfo(peer): ConnectInfo<SocketAddr>| {
                let p = p.clone();
                seen.lock().unwrap().push(peer);
                async move {
                    match p.fetch_add(1, Ordering::SeqCst) {
                        0 => (StatusCode::ACCEPTED, Json(json!({ "status": "running" }))),
                        1 => (StatusCode::NOT_FOUND, Json(json!({ "error": "VM not found" }))),
                        _ =>
(StatusCode::OK, Json(json!({
                            "vm_id": "fc-1", "status": "completed", "exit_code": 0,
                            "stdout": "{\"n\": 1}\n", "stderr": "", "duration_ms": 9
                        }))),
                    }
                }
            }));
        let r = runtimes(&serve(app).await);
        let out = r
            .call(
                &Action::Firecracker(FirecrackerStep {
                    rootfs: "alpine-python".into(),
                    code: "print(1)".into(),
                    entrypoint: None,
                    env: [("POEM".to_string(), json!(["a"]))].into(),
                    packages: vec![],
                    timeout_ms: None,
                    vcpu_count: None,
                    mem_size_mib: None,
                }),
                &Started::nowhere(),
            )
            .await
            .unwrap();
        assert_eq!(out["json"], json!({ "n": 1 }));
        assert_eq!(polls.load(Ordering::SeqCst), 3);
        assert_eq!(distinct(&peers), 3);
    }

    async fn until(what: &str, done: impl Fn() -> bool) {
        for _ in 0..400 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("never saw {what}");
    }

    type Log = Arc<Mutex<Vec<String>>>;

    fn cancels(log: &Log) -> Vec<String> {
        let mut c: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .filter_map(|l| l.strip_prefix("cancel ").map(str::to_string))
            .collect();
        c.sort();
        c
    }

    /// Windmill whose `job-N` never finishes; it logs `run job-N` and
    /// `cancel <id>`, and answers each after `delay`.
    fn stuck_windmill(log: Log, delay: Duration) -> Router {
        let runs = Arc::new(AtomicU32::new(0));
        let l = log.clone();
        Router::new()
            .route(
                "/api/w/kbve/jobs/run/p/f/web/slow",
                post(move || {
                    let n = runs.fetch_add(1, Ordering::SeqCst) + 1;
                    let l = l.clone();
                    async move {
                        tokio::time::sleep(delay).await;
                        l.lock().unwrap().push(format!("run job-{n}"));
                        format!("\"job-{n}\"")
                    }
                }),
            )
            .route(
                "/api/w/kbve/jobs_u/completed/get_result_maybe/{id}",
                get(|| async { Json(json!({ "completed": false })) }),
            )
            .route(
                "/api/w/kbve/jobs_u/queue/cancel/{id}",
                post(move |Path(id): Path<String>, Json(b): Json<Value>| {
                    assert!(b["reason"].is_string());
                    let log = log.clone();
                    async move {
                        tokio::time::sleep(delay).await;
                        log.lock().unwrap().push(format!("cancel {id}"));
                        "canceled"
                    }
                }),
            )
    }

    fn engine(base: &str) -> (Arc<Engine>, Arc<MemoryStore>) {
        let store = Arc::new(MemoryStore::default());
        let e = Engine::with_backoff(
            Arc::new(runtimes(base)),
            store.clone(),
            Duration::from_millis(1),
        );
        (e, store)
    }

    fn def(yaml: &str) -> Definition {
        crate::def::parse("t", &format!("---\ntitle: T\nworkflow:\n{yaml}---\n"))
            .unwrap()
            .unwrap()
    }

    const SLOW: &str = "  steps:\n    - id: a\n      windmill: { path: f/web/slow }\n";

    #[tokio::test]
    async fn a_timed_out_or_retried_attempt_cancels_its_windmill_job() {
        let log: Log = Arc::default();
        let base = serve(stuck_windmill(log.clone(), Duration::ZERO)).await;
        let (e, store) = engine(&base);
        let d = def(&format!("{SLOW}      timeout_ms: 60\n      retries: 1\n"));
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        until("two cancels", || cancels(&log).len() >= 2).await;
        assert_eq!(cancels(&log), ["job-1", "job-2"]);
        let r = store.get(id).await.unwrap().unwrap();
        assert_eq!(r.run.status, RunStatus::Failed);
    }

    #[tokio::test]
    async fn a_start_that_outlives_the_timeout_is_cancelled_once_it_answers() {
        let log: Log = Arc::default();
        let base = serve(stuck_windmill(log.clone(), Duration::from_millis(150))).await;
        let (e, _) = engine(&base);
        let d = def(&format!("{SLOW}      timeout_ms: 30\n"));
        e.start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        until("the late job cancelled", || cancels(&log) == ["job-1"]).await;
    }

    #[tokio::test]
    async fn a_running_step_saves_the_job_it_started() {
        let log: Log = Arc::default();
        let base = serve(stuck_windmill(log.clone(), Duration::ZERO)).await;
        let (e, store) = engine(&base);
        let id = e
            .start(&def(SLOW), &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let saved = || {
            let store = store.clone();
            async move {
                let d = store.get(id).await.unwrap().unwrap();
                d.steps.first().and_then(|s| s.remote.clone())
            }
        };
        for _ in 0..400 {
            if saved().await.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(saved().await, Some(json!({ "windmill": "job-1" })));
    }

    #[tokio::test]
    async fn a_resumed_step_cancels_the_job_it_left_before_running_again() {
        let log: Log = Arc::default();
        let base = serve(stuck_windmill(log.clone(), Duration::ZERO)).await;
        let (e, store) = engine(&base);
        let d = def(SLOW);
        let run = crate::store::Run {
            id: Uuid::new_v4(),
            slug: "t".into(),
            definition: serde_json::to_value(&d).unwrap(),
            input: json!({}),
            status: RunStatus::Running,
            error: None,
            actor: None,
            trigger: TriggerKind::Manual,
            created_at: Timestamp::now(),
            started_at: Some(Timestamp::now()),
            finished_at: None,
        };
        store.create_run(&run).await.unwrap();
        let mut a = crate::store::StepRun::pending("a");
        a.status = crate::store::StepStatus::Running;
        a.remote = Some(json!({ "windmill": "job-old" }));
        store.put_step(run.id, &a).await.unwrap();

        e.resume(std::slice::from_ref(&d)).await.unwrap();
        until("the rerun", || log.lock().unwrap().len() >= 2).await;
        assert_eq!(log.lock().unwrap()[..2], ["cancel job-old", "run job-1"]);
    }

    #[tokio::test]
    async fn shutdown_cancels_in_flight_jobs_and_leaves_the_run_to_resume() {
        let log: Log = Arc::default();
        let base = serve(stuck_windmill(log.clone(), Duration::from_millis(100))).await;
        let (e, store) = engine(&base);
        let id = e
            .start(&def(SLOW), &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        until("the job", || !log.lock().unwrap().is_empty()).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        e.shutdown(Duration::from_secs(5)).await;
        assert_eq!(cancels(&log), ["job-1"]);
        let r = store.get(id).await.unwrap().unwrap();
        assert_eq!(r.run.status, RunStatus::Running);
        assert_eq!(r.steps[0].remote, Some(json!({ "windmill": "job-1" })));
    }

    #[tokio::test]
    async fn a_502_while_polling_polls_again_rather_than_starting_a_second_job() {
        let runs = Arc::new(AtomicU32::new(0));
        let polls = Arc::new(AtomicU32::new(0));
        let cancels = Arc::new(AtomicU32::new(0));
        let (r2, p2, c2) = (runs.clone(), polls.clone(), cancels.clone());
        let app = Router::new()
            .route(
                "/api/w/kbve/jobs/run/p/f/web/poem",
                post(move || {
                    r2.fetch_add(1, Ordering::SeqCst);
                    async { "\"job-1\"" }
                }),
            )
            .route(
                "/api/w/kbve/jobs_u/completed/get_result_maybe/{id}",
                get(move || {
                    let first = p2.fetch_add(1, Ordering::SeqCst) == 0;
                    async move {
                        if first {
                            (StatusCode::BAD_GATEWAY, Json(json!("upstream")))
                        } else {
                            (
                                StatusCode::OK,
                                Json(json!({ "completed": true, "success": true, "result": 7 })),
                            )
                        }
                    }
                }),
            )
            .route(
                "/api/w/kbve/jobs_u/queue/cancel/{id}",
                post(move || {
                    c2.fetch_add(1, Ordering::SeqCst);
                    async { "canceled" }
                }),
            );
        let base = serve(app).await;
        let (e, store) = engine(&base);
        let d =
            def("  steps:\n    - id: a\n      windmill: { path: f/web/poem }\n      retries: 2\n");
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        for _ in 0..400 {
            if store.get(id).await.unwrap().unwrap().run.status.finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let r = store.get(id).await.unwrap().unwrap();
        assert_eq!(r.run.status, RunStatus::Succeeded);
        assert_eq!(r.steps[0].output, Some(json!(7)));
        assert_eq!(r.steps[0].remote, None);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(polls.load(Ordering::SeqCst), 2);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(cancels.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_canceled_run_destroys_its_vm_and_cancels_its_job() {
        let log: Log = Arc::default();
        let deletes = Arc::new(AtomicU32::new(0));
        let peers: Peers = Arc::default();
        let (d2, seen) = (deletes.clone(), peers.clone());
        let app = stuck_windmill(log.clone(), Duration::ZERO)
            .route(
                "/vm/create",
                post(|| async { Json(json!({ "vm_id": "fc-1", "status": "creating" })) }),
            )
            .route(
                "/vm/{id}/result",
                get(|| async { (StatusCode::ACCEPTED, Json(json!({ "status": "running" }))) }),
            )
            .route(
                "/vm/{id}",
                delete(
                    move |Path(id): Path<String>, ConnectInfo(peer): ConnectInfo<SocketAddr>| {
                        assert_eq!(id, "fc-1");
                        seen.lock().unwrap().push(peer);
                        let n = d2.fetch_add(1, Ordering::SeqCst);
                        async move {
                            if n < 2 {
                                (
                                    StatusCode::NOT_FOUND,
                                    Json(json!({ "error": "VM not found" })),
                                )
                            } else {
                                (StatusCode::OK, Json(json!({ "status": "destroyed" })))
                            }
                        }
                    },
                ),
            );
        let base = serve(app).await;
        let (e, store) = engine(&base);
        let d = def(
            "  steps:\n    - id: vm\n      firecracker: { rootfs: alpine-python, code: x }\n    - id: job\n      after: []\n      windmill: { path: f/web/slow }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        until("the job", || !log.lock().unwrap().is_empty()).await;
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(e.cancel(id));
        until("three deletes", || deletes.load(Ordering::SeqCst) >= 3).await;
        until("the cancel", || !cancels(&log).is_empty()).await;
        assert_eq!(cancels(&log), ["job-1"]);
        assert_eq!(distinct(&peers), 3);
        let r = store.get(id).await.unwrap().unwrap();
        assert_eq!(r.run.status, RunStatus::Canceled);
    }

    #[test]
    fn shell_env_is_quoted() {
        let p = prelude("/bin/sh", &[("A".into(), "it's".into())]).unwrap();
        assert_eq!(p, "export A='it'\\''s'\n");
        assert!(prelude("/bin/sh", &[("a b".into(), "x".into())]).is_err());
    }

    #[tokio::test]
    async fn a_missing_runtime_says_so() {
        let r = Runtimes {
            windmill: None,
            edge: None,
            firecracker: None,
            ..runtimes("http://x")
        };
        let err = r
            .call(
                &Action::Edge(EdgeStep {
                    function: "a".into(),
                    body: Value::Null,
                }),
                &Started::nowhere(),
            )
            .await;
        assert!(err.unwrap_err().contains("not configured"));
    }
}
