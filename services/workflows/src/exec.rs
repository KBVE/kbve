use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::def::{self, Action, Definition, Step};
use crate::expr;
use crate::store::{Run, RunDetail, RunStatus, StepRun, StepStatus, Store, TriggerKind};

#[async_trait]
pub trait Connector: Send + Sync {
    async fn call(&self, action: &Action, started: &Started) -> Result<Value, String>;

    /// Undoes remote work a step reported through [`Started`].
    async fn cancel(&self, _remote: &Value) {}

    /// Waits for cancels already sent to finish.
    async fn drain(&self, _within: Duration) {}
}

/// Where a connector reports the remote work an attempt started, so it is
/// saved with the step and a later process can undo it.
#[derive(Clone)]
pub struct Started {
    step: String,
    tx: mpsc::UnboundedSender<(String, Value)>,
}

impl Started {
    pub fn send(&self, remote: Value) {
        let _ = self.tx.send((self.step.clone(), remote));
    }

    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self {
            step: String::new(),
            tx: mpsc::unbounded_channel().0,
        }
    }
}

type Outcome = (String, u32, Result<Value, String>);

struct Flight {
    set: JoinSet<Outcome>,
    tasks: HashMap<tokio::task::Id, (String, Arc<AtomicU32>)>,
    started: mpsc::UnboundedSender<(String, Value)>,
}

pub struct Engine {
    connector: Arc<dyn Connector>,
    store: Arc<dyn Store>,
    cancels: Mutex<HashMap<Uuid, watch::Sender<bool>>>,
    stopping: watch::Sender<bool>,
    backoff: Duration,
}

const MAX_BACKOFF: Duration = Duration::from_secs(30);

impl Engine {
    pub fn new(connector: Arc<dyn Connector>, store: Arc<dyn Store>) -> Arc<Self> {
        Arc::new(Self {
            connector,
            store,
            cancels: Mutex::new(HashMap::new()),
            stopping: watch::channel(false).0,
            backoff: Duration::from_secs(1),
        })
    }

    #[cfg(test)]
    pub fn with_backoff(
        connector: Arc<dyn Connector>,
        store: Arc<dyn Store>,
        backoff: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            connector,
            store,
            cancels: Mutex::new(HashMap::new()),
            stopping: watch::channel(false).0,
            backoff,
        })
    }

    pub fn store(&self) -> &Arc<dyn Store> {
        &self.store
    }

    pub async fn start(
        self: &Arc<Self>,
        def: &Definition,
        input: &Value,
        actor: Option<Uuid>,
        trigger: TriggerKind,
    ) -> Result<Uuid, String> {
        let input = def::bind_input(def, input)?;
        let run = Run {
            id: Uuid::new_v4(),
            slug: def.slug.clone(),
            definition: serde_json::to_value(def).map_err(|e| e.to_string())?,
            input,
            status: RunStatus::Queued,
            error: None,
            actor,
            trigger,
            created_at: Timestamp::now(),
            started_at: None,
            finished_at: None,
        };
        self.store.create_run(&run).await?;
        let id = run.id;
        self.spawn(def.clone(), run, HashMap::new(), Vec::new());
        Ok(id)
    }

    /// Steps that were in flight when the pod stopped run again: a step is
    /// at-least-once, which is what its retries already assume.
    ///
    /// Only a definition this image ships is ever run. The copy stored with
    /// the run is a record, not an instruction: anything holding the service
    /// key can write a run row, and must not be able to choose what runs.
    pub async fn resume(self: &Arc<Self>, defs: &[Definition]) -> Result<usize, String> {
        let open = self.store.unfinished().await?;
        let n = open.len();
        for RunDetail { run, steps } in open {
            let shipped = defs.iter().find(|d| d.slug == run.slug);
            let def = match shipped {
                Some(d) if stored_definition(&run.definition).as_ref() == Some(d) => d.clone(),
                found => {
                    let mut run = run;
                    run.status = RunStatus::Failed;
                    run.error = Some(
                        if found.is_some() {
                            "its definition changed since it started"
                        } else {
                            "its definition is not one this release ships"
                        }
                        .into(),
                    );
                    run.finished_at = Some(Timestamp::now());
                    let _ = self.store.set_run(&run).await;
                    continue;
                }
            };
            let (done, open): (Vec<_>, Vec<_>) =
                steps.into_iter().partition(|s| s.status.finished());
            let stale = open.into_iter().filter_map(|s| s.remote).collect();
            let done = done.into_iter().map(|s| (s.step_id.clone(), s)).collect();
            self.spawn(def, run, done, stale);
        }
        Ok(n)
    }

    pub fn cancel(&self, id: Uuid) -> bool {
        match self.cancels.lock().unwrap().get(&id) {
            Some(tx) => tx.send(true).is_ok(),
            None => false,
        }
    }

    /// Stops every run where it stands, leaving it to resume, and waits up
    /// to `within` for the remote work they had started to be cancelled.
    pub async fn shutdown(&self, within: Duration) {
        let deadline = tokio::time::Instant::now() + within;
        self.stopping.send_replace(true);
        while !self.cancels.lock().unwrap().is_empty() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.connector
            .drain(deadline.saturating_duration_since(tokio::time::Instant::now()))
            .await;
    }

    fn spawn(
        self: &Arc<Self>,
        def: Definition,
        run: Run,
        done: HashMap<String, StepRun>,
        stale: Vec<Value>,
    ) {
        let (tx, rx) = watch::channel(false);
        self.cancels.lock().unwrap().insert(run.id, tx);
        let me = self.clone();
        tokio::spawn(async move {
            let id = run.id;
            for remote in &stale {
                me.connector.cancel(remote).await;
            }
            me.drive(def, run, done, rx).await;
            me.cancels.lock().unwrap().remove(&id);
        });
    }

    async fn save_step(&self, run: Uuid, s: &StepRun) {
        if let Err(e) = self.store.put_step(run, s).await {
            tracing::warn!(%run, step = %s.step_id, "could not save step: {e}");
        }
    }

    async fn save_run(&self, run: &Run) {
        if let Err(e) = self.store.set_run(run).await {
            tracing::warn!(run = %run.id, "could not save run: {e}");
        }
    }

    async fn drive(
        &self,
        def: Definition,
        mut run: Run,
        mut state: HashMap<String, StepRun>,
        mut cancel: watch::Receiver<bool>,
    ) {
        run.status = RunStatus::Running;
        run.started_at.get_or_insert_with(Timestamp::now);
        self.save_run(&run).await;

        let (started, mut remotes) = mpsc::unbounded_channel();
        let mut flight = Flight {
            set: JoinSet::new(),
            tasks: HashMap::new(),
            started,
        };
        let mut running: HashMap<String, StepRun> = HashMap::new();
        let mut canceled = false;
        let mut stopping = self.stopping.subscribe();

        loop {
            if *stopping.borrow_and_update() {
                flight.set.shutdown().await;
                return;
            }
            if !canceled {
                self.advance(&def, &run, &mut state, &mut running, &mut flight)
                    .await;
            }
            if flight.set.is_empty() {
                break;
            }
            tokio::select! {
                joined = flight.set.join_next_with_id() => {
                    let Some(joined) = joined else { continue };
                    let (id, attempt, result) = match joined {
                        Ok((task, outcome)) => {
                            flight.tasks.remove(&task);
                            outcome
                        }
                        Err(e) => {
                            let (id, tries) = flight.tasks.remove(&e.id()).unwrap_or_default();
                            (id, tries.load(Ordering::SeqCst), Err(format!("step panicked: {e}")))
                        }
                    };
                    let Some(mut s) = running.remove(&id) else { continue };
                    s.attempt = attempt;
                    s.remote = None;
                    s.finished_at = Some(Timestamp::now());
                    match result {
                        Ok(v) => { s.status = StepStatus::Succeeded; s.output = Some(v); }
                        Err(e) => { s.status = StepStatus::Failed; s.error = Some(e); }
                    }
                    self.save_step(run.id, &s).await;
                    state.insert(id, s);
                }
                Some((id, remote)) = remotes.recv() => {
                    if let Some(s) = running.get_mut(&id) {
                        s.remote = Some(remote);
                        let s = s.clone();
                        self.save_step(run.id, &s).await;
                    }
                }
                _ = stopping.changed() => {}
                changed = cancel.changed(), if !canceled => {
                    if changed.is_ok() && *cancel.borrow() {
                        canceled = true;
                        flight.set.abort_all();
                        for (id, mut s) in running.drain() {
                            s.remote = None;
                            s.status = StepStatus::Canceled;
                            s.finished_at = Some(Timestamp::now());
                            self.save_step(run.id, &s).await;
                            state.insert(id, s);
                        }
                    }
                }
            }
        }

        for step in &def.steps {
            if !state.contains_key(&step.id) {
                let mut s = StepRun::pending(&step.id);
                s.status = if canceled {
                    StepStatus::Canceled
                } else {
                    StepStatus::Blocked
                };
                s.finished_at = Some(Timestamp::now());
                self.save_step(run.id, &s).await;
                state.insert(step.id.clone(), s);
            }
        }
        let failed = def
            .steps
            .iter()
            .find_map(|st| state.get(&st.id).filter(|s| s.status == StepStatus::Failed));
        (run.status, run.error) = match (canceled, failed) {
            (true, _) => (RunStatus::Canceled, Some("canceled".into())),
            (false, Some(s)) => (
                RunStatus::Failed,
                Some(format!(
                    "{}: {}",
                    s.step_id,
                    s.error.as_deref().unwrap_or("failed")
                )),
            ),
            (false, None) => (RunStatus::Succeeded, None),
        };
        run.finished_at = Some(Timestamp::now());
        self.save_run(&run).await;
        tracing::info!(run = %run.id, slug = %run.slug, status = ?run.status, "run finished");
    }

    /// Starts every step whose dependencies are done, settling `when: false`
    /// and blocked steps on the spot, until nothing more can move.
    async fn advance(
        &self,
        def: &Definition,
        run: &Run,
        state: &mut HashMap<String, StepRun>,
        running: &mut HashMap<String, StepRun>,
        flight: &mut Flight,
    ) {
        loop {
            let mut moved = false;
            for step in &def.steps {
                if state.contains_key(&step.id) || running.contains_key(&step.id) {
                    continue;
                }
                let deps: Vec<StepStatus> = step
                    .after
                    .iter()
                    .map(|d| {
                        state
                            .get(d)
                            .map(|s| s.status)
                            .unwrap_or(StepStatus::Pending)
                    })
                    .collect();
                if deps.iter().any(|s| !s.finished()) {
                    continue;
                }
                moved = true;
                let mut s = StepRun::pending(&step.id);
                if deps
                    .iter()
                    .any(|s| !matches!(s, StepStatus::Succeeded | StepStatus::Skipped))
                {
                    s.status = StepStatus::Blocked;
                    s.finished_at = Some(Timestamp::now());
                    self.save_step(run.id, &s).await;
                    state.insert(step.id.clone(), s);
                    continue;
                }
                let ctx = context(&run.input, state);
                let prepared = step
                    .when
                    .as_ref()
                    .map(|w| {
                        expr::substitute(&Value::String(w.clone()), &ctx).map(|v| expr::truthy(&v))
                    })
                    .transpose()
                    .and_then(|go| {
                        let action =
                            serde_json::to_value(&step.action).map_err(|e| e.to_string())?;
                        let action = expr::substitute(&action, &ctx)?;
                        let parsed: Action = serde_json::from_value(action.clone())
                            .map_err(|e| format!("after substitution: {e}"))?;
                        Ok((go.unwrap_or(true), action, parsed))
                    });
                s.started_at = Some(Timestamp::now());
                match prepared {
                    Ok((false, _, _)) => {
                        s.status = StepStatus::Skipped;
                        s.finished_at = s.started_at;
                        self.save_step(run.id, &s).await;
                        state.insert(step.id.clone(), s);
                    }
                    Err(e) => {
                        s.status = StepStatus::Failed;
                        s.error = Some(e);
                        s.finished_at = s.started_at;
                        self.save_step(run.id, &s).await;
                        state.insert(step.id.clone(), s);
                    }
                    Ok((true, shown, action)) => {
                        s.status = StepStatus::Running;
                        s.attempt = 1;
                        s.input = Some(shown);
                        self.save_step(run.id, &s).await;
                        running.insert(step.id.clone(), s);
                        let tries = Arc::new(AtomicU32::new(0));
                        let started = Started {
                            step: step.id.clone(),
                            tx: flight.started.clone(),
                        };
                        let task = flight.set.spawn(attempt(
                            self.connector.clone(),
                            step.clone(),
                            action,
                            self.backoff,
                            started,
                            tries.clone(),
                        ));
                        flight.tasks.insert(task.id(), (step.id.clone(), tries));
                    }
                }
            }
            if !moved {
                return;
            }
        }
    }
}

fn stored_definition(v: &Value) -> Option<Definition> {
    serde_json::from_value(v.clone()).ok()
}

fn context(input: &Value, state: &HashMap<String, StepRun>) -> Value {
    let steps: serde_json::Map<String, Value> = state
        .iter()
        .map(|(id, s)| {
            (
                id.clone(),
                json!({ "output": s.output.clone().unwrap_or(Value::Null) }),
            )
        })
        .collect();
    json!({ "input": input, "steps": steps })
}

async fn attempt(
    connector: Arc<dyn Connector>,
    step: Step,
    action: Action,
    backoff: Duration,
    started: Started,
    tries: Arc<AtomicU32>,
) -> Outcome {
    let limit = Duration::from_millis(step.timeout_ms);
    let mut last = Err(String::new());
    for n in 0..=step.retries {
        if n > 0 {
            tokio::time::sleep((backoff * 2u32.pow(n - 1)).min(MAX_BACKOFF)).await;
        }
        tries.store(n + 1, Ordering::SeqCst);
        last = match tokio::time::timeout(limit, connector.call(&action, &started)).await {
            Ok(r) => r,
            Err(_) => Err(format!("timed out after {} ms", step.timeout_ms)),
        };
        if last.is_ok() {
            return (step.id, n + 1, last);
        }
    }
    (step.id, step.retries + 1, last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemoryStore;

    /// Echoes what each step asked for, after a delay named in the step, and
    /// fails edge functions named `boom` or, the first `flaky` times, `flaky`
    /// and `panic`, which then panics.
    struct Fake {
        calls: Mutex<Vec<String>>,
        flaky: AtomicU32,
    }

    #[async_trait]
    impl Connector for Fake {
        async fn call(&self, action: &Action, _: &Started) -> Result<Value, String> {
            self.calls.lock().unwrap().push(action.target());
            match action {
                Action::Edge(e) if e.function == "boom" => Err("boom".into()),
                Action::Edge(e) if e.function == "panic" => {
                    if self.flaky.fetch_sub(1, Ordering::SeqCst) > 0 {
                        Err("not yet".into())
                    } else {
                        panic!("kaboom")
                    }
                }
                Action::Edge(e) if e.function == "flaky" => {
                    if self.flaky.fetch_sub(1, Ordering::SeqCst) > 0 {
                        Err("flaky".into())
                    } else {
                        Ok(json!("steady"))
                    }
                }
                Action::Edge(e) if e.function == "slow" => {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    Ok(Value::Null)
                }
                Action::Edge(e) => Ok(json!({ "echo": e.body })),
                Action::Windmill(w) => Ok(json!({ "lines": ["a", "b"], "args": w.args })),
                Action::Firecracker(f) => Ok(json!({ "stdout": f.env.get("POEM").cloned() })),
            }
        }
    }

    fn engine(flaky: u32) -> (Arc<Engine>, Arc<Fake>, Arc<MemoryStore>) {
        let fake = Arc::new(Fake {
            calls: Mutex::new(Vec::new()),
            flaky: AtomicU32::new(flaky),
        });
        let store = Arc::new(MemoryStore::default());
        (
            Engine::with_backoff(fake.clone(), store.clone(), Duration::from_millis(1)),
            fake,
            store,
        )
    }

    fn def(yaml: &str) -> Definition {
        def::parse("t", &format!("---\ntitle: T\nworkflow:\n{yaml}---\n"))
            .unwrap()
            .unwrap()
    }

    async fn finish(store: &MemoryStore, id: Uuid) -> RunDetail {
        for _ in 0..500 {
            let d = store.get(id).await.unwrap().unwrap();
            if d.run.status.finished() {
                return d;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("run never finished");
    }

    fn step<'a>(d: &'a RunDetail, id: &str) -> &'a StepRun {
        d.steps.iter().find(|s| s.step_id == id).unwrap()
    }

    #[tokio::test]
    async fn outputs_flow_into_later_steps() {
        let (e, _, store) = engine(0);
        let d = def(
            "  input:\n    author: { default: Keats }\n  steps:\n    - id: poem\n      windmill: { path: f/web/poem, args: { author: '${input.author}' } }\n    - id: shout\n      firecracker: { rootfs: alpine-python, code: x, env: { POEM: '${steps.poem.output.lines}' } }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(r.run.status, RunStatus::Succeeded);
        assert_eq!(
            step(&r, "poem").output,
            Some(json!({ "lines": ["a", "b"], "args": { "author": "Keats" } }))
        );
        assert_eq!(
            step(&r, "shout").output,
            Some(json!({ "stdout": ["a", "b"] }))
        );
    }

    #[tokio::test]
    async fn independent_steps_run_side_by_side() {
        let (e, _, store) = engine(0);
        let d = def(
            "  steps:\n    - id: a\n      edge: { function: slow }\n      timeout_ms: 200\n    - id: b\n      after: []\n      edge: { function: fast }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(step(&r, "b").status, StepStatus::Succeeded);
        assert_eq!(step(&r, "a").status, StepStatus::Failed);
        assert!(
            step(&r, "a")
                .error
                .as_deref()
                .unwrap()
                .contains("timed out")
        );
        assert_eq!(r.run.status, RunStatus::Failed);
    }

    #[tokio::test]
    async fn a_failure_blocks_what_depends_on_it_only() {
        let (e, fake, store) = engine(0);
        let d = def(
            "  steps:\n    - id: a\n      edge: { function: boom }\n    - id: b\n      edge: { function: after_a }\n    - id: c\n      after: []\n      edge: { function: free }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(step(&r, "b").status, StepStatus::Blocked);
        assert_eq!(step(&r, "c").status, StepStatus::Succeeded);
        assert_eq!(r.run.error.as_deref(), Some("a: boom"));
        assert!(!fake.calls.lock().unwrap().contains(&"after_a".to_string()));
    }

    #[tokio::test]
    async fn a_panicked_step_fails_under_its_own_id() {
        let (e, _, store) = engine(0);
        let d = def(
            "  steps:\n    - id: a\n      edge: { function: panic }\n    - id: b\n      edge: { function: b }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(step(&r, "a").status, StepStatus::Failed);
        assert!(step(&r, "a").error.as_deref().unwrap().contains("panicked"));
        assert_eq!(step(&r, "b").status, StepStatus::Blocked);
        assert_eq!(r.run.status, RunStatus::Failed);
        assert!(r.run.error.as_deref().unwrap().starts_with("a: "));
    }

    #[tokio::test]
    async fn a_panicked_retry_keeps_its_attempt_number() {
        let (e, _, store) = engine(1);
        let d = def("  steps:\n    - id: a\n      edge: { function: panic }\n      retries: 1\n");
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(step(&r, "a").status, StepStatus::Failed);
        assert_eq!(step(&r, "a").attempt, 2);
    }

    #[tokio::test]
    async fn retries_until_it_holds() {
        let (e, _, store) = engine(2);
        let d = def("  steps:\n    - id: a\n      edge: { function: flaky }\n      retries: 2\n");
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(step(&r, "a").status, StepStatus::Succeeded);
        assert_eq!(step(&r, "a").attempt, 3);
    }

    #[tokio::test]
    async fn when_false_skips_and_dependants_still_run() {
        let (e, _, store) = engine(0);
        let d = def(
            "  input:\n    go: { type: boolean, default: false }\n  steps:\n    - id: a\n      when: '${input.go}'\n      edge: { function: a }\n    - id: b\n      edge: { function: b }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        let r = finish(&store, id).await;
        assert_eq!(step(&r, "a").status, StepStatus::Skipped);
        assert_eq!(step(&r, "b").status, StepStatus::Succeeded);
        assert_eq!(r.run.status, RunStatus::Succeeded);
    }

    #[tokio::test]
    async fn cancel_stops_in_flight_and_waiting_steps() {
        let (e, _, store) = engine(0);
        let d = def(
            "  steps:\n    - id: a\n      edge: { function: slow }\n    - id: b\n      edge: { function: b }\n",
        );
        let id = e
            .start(&d, &json!({}), None, TriggerKind::Manual)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(e.cancel(id));
        let r = finish(&store, id).await;
        assert_eq!(r.run.status, RunStatus::Canceled);
        assert_eq!(step(&r, "a").status, StepStatus::Canceled);
        assert_eq!(step(&r, "b").status, StepStatus::Canceled);
    }

    #[tokio::test]
    async fn a_resumed_run_never_runs_a_definition_the_image_does_not_ship() {
        let (e, fake, store) = engine(0);
        let shipped = def("  steps:\n    - id: a\n      edge: { function: health }\n");
        let forged =
            def("  steps:\n    - id: a\n      windmill: { path: f/admin/drop_everything }\n");
        for (slug, d) in [("t", &forged), ("gone", &shipped)] {
            let run = Run {
                id: Uuid::new_v4(),
                slug: slug.into(),
                definition: serde_json::to_value(d).unwrap(),
                input: json!({}),
                status: RunStatus::Queued,
                error: None,
                actor: None,
                trigger: TriggerKind::Manual,
                created_at: Timestamp::now(),
                started_at: None,
                finished_at: None,
            };
            store.create_run(&run).await.unwrap();
        }
        e.resume(std::slice::from_ref(&shipped)).await.unwrap();
        for r in store.list(None, 10).await.unwrap() {
            assert_eq!(r.status, RunStatus::Failed, "{}", r.slug);
        }
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_resumed_run_keeps_finished_steps_and_reruns_the_rest() {
        let (e, fake, store) = engine(0);
        let d = def(
            "  steps:\n    - id: a\n      edge: { function: a }\n    - id: b\n      edge: { function: b, body: { from: '${steps.a.output}' } }\n",
        );
        let run = Run {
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
        let mut a = StepRun::pending("a");
        a.status = StepStatus::Succeeded;
        a.output = Some(json!("kept"));
        store.put_step(run.id, &a).await.unwrap();
        let mut b = StepRun::pending("b");
        b.status = StepStatus::Running;
        store.put_step(run.id, &b).await.unwrap();

        assert_eq!(e.resume(std::slice::from_ref(&d)).await.unwrap(), 1);
        let r = finish(&store, run.id).await;
        assert_eq!(r.run.status, RunStatus::Succeeded);
        assert_eq!(
            step(&r, "b").output,
            Some(json!({ "echo": { "from": "kept" } }))
        );
        assert_eq!(*fake.calls.lock().unwrap(), vec!["b".to_string()]);
    }
}
