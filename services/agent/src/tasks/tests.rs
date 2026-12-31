use std::sync::Arc;

use super::*;
use crate::store::Store;

const T0: i64 = 1_800_000_000;

struct Env {
    tasks: Arc<Tasks>,
    desk: i64,
    air: i64,
    _dir: tempfile::TempDir,
}

async fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Tasks::new(Store::open(&dir.path().join("agent.db")).await.unwrap());
    let desk = id(&tasks, "desk", &["windows", "rust"]).await;
    let air = id(&tasks, "laptop", &["macos", "rust"]).await;
    Env {
        tasks: Arc::new(tasks),
        desk,
        air,
        _dir: dir,
    }
}

async fn id(tasks: &Tasks, name: &str, tags: &[&str]) -> i64 {
    let key = tasks.add_machine(name, tags, T0).await.unwrap().unwrap();
    tasks.machine(&key).await.unwrap().unwrap().id
}

impl Env {
    async fn add(&self, slug: &str, needs: &[&str], heavy: bool) -> i64 {
        let new = NewTask {
            slug,
            spec: "{}",
            needs,
            heavy,
        };
        self.tasks.add(&new, T0).await.unwrap().unwrap()
    }

    async fn take(&self, machine: i64, now: i64) -> Option<Lease> {
        self.tasks
            .take(machine, now)
            .await
            .unwrap()
            .map(|t| t.lease)
    }

    async fn state(&self, task: i64, now: i64) -> String {
        let rows = self.tasks.list(100, now).await.unwrap();
        rows.into_iter().find(|t| t.id == task).unwrap().state
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_takers_cannot_both_win() {
    let e = env().await;
    for i in 0..4 {
        e.add(&format!("t{i}"), &["rust"], false).await;
    }
    let takers: Vec<_> = (0..16)
        .map(|i| {
            let (tasks, machine) = (e.tasks.clone(), if i % 2 == 0 { e.desk } else { e.air });
            tokio::spawn(async move { tasks.take(machine, T0).await.unwrap() })
        })
        .collect();
    let mut won = Vec::new();
    for t in takers {
        won.extend(t.await.unwrap().map(|t| t.lease.task));
    }
    won.sort();
    assert_eq!(won.len(), 4);
    won.dedup();
    assert_eq!(won.len(), 4);
}

#[tokio::test]
async fn a_machine_gets_only_what_it_can_do_oldest_first() {
    let e = env().await;
    let windows = e.add("win", &["windows", "rust"], false).await;
    let any = e.add("any", &[], false).await;
    assert_eq!(e.take(e.air, T0).await.unwrap().task, any);
    assert_eq!(e.take(e.air, T0).await, None);
    assert_eq!(e.take(e.desk, T0).await.unwrap().task, windows);
}

#[tokio::test]
async fn a_silent_holder_loses_the_task_and_it_waits_to_be_queued() {
    let e = env().await;
    let task = e.add("t", &[], false).await;
    let old = e.take(e.desk, T0).await.unwrap();
    let kept = e
        .tasks
        .check_in(old, 0, None, T0 + 500)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.until, T0 + 500 + LEASE_SECS);
    assert_eq!(e.state(task, kept.until - 1).await, "held");

    let late = kept.until;
    assert_eq!(e.state(task, late).await, "lost");
    assert_eq!(e.take(e.air, late).await, None);
    assert!(e.tasks.requeue(task, late).await.unwrap());
    let new = e.take(e.air, late).await.unwrap();
    assert_eq!((new.task, new.attempt), (task, old.attempt + 1));

    assert_eq!(e.tasks.check_in(old, 0, None, late).await.unwrap(), None);
    assert!(
        !e.tasks
            .finish(old, Outcome::Done, "late", late)
            .await
            .unwrap()
    );
    assert!(!e.tasks.ask(old, "?", late).await.unwrap());
    assert_eq!(
        e.tasks.lock(old, "proto", late).await.unwrap(),
        Locked::Over
    );
    assert!(
        e.tasks
            .finish(new, Outcome::Done, "ok", late)
            .await
            .unwrap()
    );
    let row = &e.tasks.list(1, late).await.unwrap()[0];
    assert_eq!(row.summary.as_deref(), Some("ok"));
    assert!(!e.tasks.requeue(task, late).await.unwrap());
}

#[tokio::test]
async fn a_result_after_the_lease_ran_out_is_refused_though_nobody_took_it() {
    let e = env().await;
    let task = e.add("t", &[], false).await;
    let lease = e.take(e.desk, T0).await.unwrap();
    let late = T0 + LEASE_SECS;
    assert!(
        !e.tasks
            .finish(lease, Outcome::Done, "late", late)
            .await
            .unwrap()
    );
    assert_eq!(e.state(task, late).await, "lost");
}

#[tokio::test]
async fn another_machine_cannot_use_a_lease() {
    let e = env().await;
    e.add("t", &[], false).await;
    let lease = e.take(e.desk, T0).await.unwrap();
    let forged = Lease {
        machine: e.air,
        ..lease
    };
    assert_eq!(e.tasks.check_in(forged, 0, None, T0).await.unwrap(), None);
    assert!(!e.tasks.finish(forged, Outcome::Done, "", T0).await.unwrap());
}

#[tokio::test]
async fn a_lock_has_one_holder_and_goes_with_the_lease() {
    let e = env().await;
    e.add("a", &[], false).await;
    e.add("b", &[], false).await;
    let a = e.take(e.desk, T0).await.unwrap();
    let b = e.take(e.air, T0 + 300).await.unwrap();
    let lock = async |l, now| e.tasks.lock(l, "proto", now).await.unwrap();
    assert_eq!(lock(a, T0 + 300).await, Locked::Yes);
    assert_eq!(lock(a, T0 + 300).await, Locked::Yes);
    assert_eq!(lock(b, T0 + 300).await, Locked::By(a.task));
    assert!(!e.tasks.unlock(b, "proto", T0 + 300).await.unwrap());

    assert_eq!(lock(b, T0 + LEASE_SECS).await, Locked::Yes);
    let now = T0 + LEASE_SECS;
    assert!(e.tasks.requeue(a.task, now).await.unwrap());
    let a = e.take(e.desk, now).await.unwrap();
    assert!(e.tasks.finish(b, Outcome::Failed, "", now).await.unwrap());
    assert_eq!(lock(a, now).await, Locked::Yes);
    assert!(e.tasks.unlock(a, "proto", now).await.unwrap());
}

#[tokio::test]
async fn one_heavy_task_a_machine() {
    let e = env().await;
    let first = e.add("heavy1", &[], true).await;
    let second = e.add("heavy2", &[], true).await;
    let light = e.add("light", &[], false).await;
    let held = e.take(e.desk, T0).await.unwrap();
    assert_eq!(held.task, first);
    assert_eq!(e.take(e.desk, T0).await.unwrap().task, light);
    assert_eq!(e.take(e.air, T0).await.unwrap().task, second);
    let third = e.add("heavy3", &[], true).await;
    assert_eq!(e.take(e.desk, T0).await, None);
    assert!(e.tasks.finish(held, Outcome::Done, "", T0).await.unwrap());
    assert_eq!(e.take(e.desk, T0).await.unwrap().task, third);
}

#[tokio::test]
async fn a_message_arrives_at_the_check_in_and_answers_the_question() {
    let e = env().await;
    let task = e.add("t", &[], false).await;
    let lease = e.take(e.desk, T0).await.unwrap();
    assert!(e.tasks.ask(lease, "which one?", T0).await.unwrap());
    let question = async || e.tasks.list(1, T0).await.unwrap()[0].question.clone();
    assert_eq!(question().await.as_deref(), Some("which one?"));

    assert!(e.tasks.say(task, "owner", "the first", T0).await.unwrap());
    assert_eq!(question().await, None);
    let read = async |seen| {
        let got = e
            .tasks
            .check_in(lease, seen, None, T0)
            .await
            .unwrap()
            .unwrap();
        got.messages
    };
    let got = read(0).await;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].body, "the first");
    assert_eq!(read(0).await, got);
    assert_eq!(read(got[0].id).await, []);

    assert!(e.tasks.finish(lease, Outcome::Done, "", T0).await.unwrap());
    assert!(!e.tasks.say(task, "owner", "too late", T0).await.unwrap());
}

#[tokio::test]
async fn a_cancelled_task_stops_its_runner() {
    let e = env().await;
    let task = e.add("t", &[], false).await;
    let lease = e.take(e.desk, T0).await.unwrap();
    assert!(e.tasks.cancel(task, "not needed", T0).await.unwrap());
    assert_eq!(e.tasks.check_in(lease, 0, None, T0).await.unwrap(), None);
    assert_eq!(e.state(task, T0).await, "failed");
    assert!(!e.tasks.cancel(task, "again", T0).await.unwrap());
}

#[tokio::test]
async fn a_slug_is_open_once() {
    let e = env().await;
    let new = NewTask {
        slug: "t",
        spec: "{}",
        needs: &[],
        heavy: false,
    };
    let first = e.tasks.add(&new, T0).await.unwrap().unwrap();
    assert_eq!(e.tasks.add(&new, T0).await.unwrap(), None);
    assert!(e.tasks.cancel(first, "", T0).await.unwrap());
    assert!(e.tasks.add(&new, T0).await.unwrap().is_some());
    assert!(!e.tasks.requeue(first, T0).await.unwrap());
}

#[tokio::test]
async fn a_revoked_machine_is_out_at_once() {
    let e = env().await;
    let key = e.tasks.add_machine("win", &[], T0).await.unwrap().unwrap();
    assert_eq!(e.tasks.add_machine("win", &[], T0).await.unwrap(), None);
    let machine = e.tasks.machine(&key).await.unwrap().unwrap();
    assert_eq!(e.tasks.machine("kbvem_nope").await.unwrap(), None);

    let task = e.add("t", &[], false).await;
    e.add("next", &[], false).await;
    let lease = e.take(machine.id, T0).await.unwrap();
    assert!(e.tasks.revoke_machine("win", T0).await.unwrap());
    assert_eq!(e.tasks.machine(&key).await.unwrap(), None);
    assert_eq!(e.state(task, T0).await, "lost");
    assert!(!e.tasks.finish(lease, Outcome::Done, "", T0).await.unwrap());
    assert_eq!(e.take(machine.id, T0).await, None);
}

#[tokio::test]
async fn a_taker_is_given_the_task_as_it_was_added() {
    let e = env().await;
    let new = NewTask {
        slug: "issue-1",
        spec: r#"{"prompt":"fix it"}"#,
        needs: &["rust"],
        heavy: false,
    };
    e.tasks.add(&new, T0).await.unwrap().unwrap();
    let taken = e.tasks.take(e.air, T0).await.unwrap().unwrap();
    assert_eq!(
        (taken.slug.as_str(), taken.spec.as_str()),
        (new.slug, new.spec)
    );
    assert_eq!(taken.until, T0 + LEASE_SECS);
}

#[tokio::test]
async fn the_board_sees_each_machine_and_its_last_word() {
    let e = env().await;
    e.tasks
        .report(e.air, "busy: gitlab-runner is running a job", T0 + 5)
        .await
        .unwrap();
    assert!(e.tasks.revoke_machine("desk", T0 + 6).await.unwrap());
    let rows = e.tasks.machines().await.unwrap();
    let air = rows.iter().find(|m| m.name == "laptop").unwrap();
    assert_eq!(
        air.status.as_deref(),
        Some("busy: gitlab-runner is running a job")
    );
    assert_eq!(air.seen_at, Some(T0 + 5));
    assert_eq!(air.tags, ["macos", "rust"]);
    assert!(!air.revoked);
    let desk = rows.iter().find(|m| m.name == "desk").unwrap();
    assert!(desk.revoked);
    assert_eq!(desk.seen_at, None);
}
