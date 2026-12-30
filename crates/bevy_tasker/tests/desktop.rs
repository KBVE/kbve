//! Desktop pool behaviour; wasm paths need a browser and are not covered here.
#![cfg(not(target_arch = "wasm32"))]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::mpsc;
use std::task::{Context, Poll};
use std::time::Duration;

use bevy_tasker::{spawn, spawn_local};

const WAIT: Duration = Duration::from_secs(5);

/// Suspends once, so a future holding a shared value keeps it across a yield.
struct YieldOnce(bool);

impl Future for YieldOnce {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        context.waker().wake_by_ref();
        Poll::Pending
    }
}

#[test]
fn a_spawned_future_runs_to_completion() {
    let (sender, receiver) = mpsc::channel();
    spawn(async move {
        sender.send(7u32).unwrap();
    })
    .detach();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), 7);
}

#[test]
fn spawn_local_carries_a_shared_value_across_a_yield() {
    let (sender, receiver) = mpsc::channel();
    spawn_local(async move {
        let local = Arc::new(5u32);
        YieldOnce(false).await;
        sender.send(*local).unwrap();
    })
    .detach();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), 5);
}

#[test]
fn every_spawned_task_runs() {
    let (sender, receiver) = mpsc::channel();
    for index in 0..64u32 {
        let sender = sender.clone();
        spawn(async move {
            sender.send(index).unwrap();
        })
        .detach();
    }
    drop(sender);

    let mut seen = Vec::new();
    for _ in 0..64 {
        seen.push(receiver.recv_timeout(WAIT).unwrap());
    }
    seen.sort_unstable();
    assert_eq!(seen, (0..64).collect::<Vec<_>>());
}

#[test]
fn a_task_resolves_to_its_output_when_awaited() {
    let (sender, receiver) = mpsc::channel();
    spawn(async move {
        let inner = spawn(async { 21u32 });
        sender.send(inner.await * 2).unwrap();
    })
    .detach();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), 42);
}

#[test]
fn the_pool_survives_more_panics_than_it_has_threads() {
    let threads = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4);
    for _ in 0..threads * 2 {
        spawn(async {
            panic!("task under test");
        })
        .detach();
    }
    let (sender, receiver) = mpsc::channel();
    spawn(async move {
        sender.send(1u32).unwrap();
    })
    .detach();
    assert_eq!(
        receiver.recv_timeout(WAIT).ok(),
        Some(1),
        "pool stopped running work after {} panicking tasks",
        threads * 2
    );
}

// Verify that independently spawned quick jobs return their outputs to ordinary
// tasks even when there is only one shared worker.
#[test]
fn an_ordinary_job_can_await_a_quick_job() {
    let (sender, receiver) = mpsc::channel();
    spawn(async move {
        let job = bevy_tasker::spawn_quick(async { 21u32 });
        sender.send(job.await * 2).unwrap();
    })
    .detach();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), 42);
}

#[test]
fn a_quick_job_can_suspend_and_resume() {
    let (sender, receiver) = mpsc::channel();
    bevy_tasker::spawn_quick(async move {
        YieldOnce(false).await;
        sender.send(19u32).unwrap();
    })
    .detach();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), 19);
}

#[test]
fn a_panicking_quick_job_does_not_retire_its_worker() {
    let n = std::thread::available_parallelism().map_or(4, |v| v.get());
    for _ in 0..2 * n {
        bevy_tasker::spawn_quick(async { panic!("quick task under test") }).detach();
    }
    let (sender, receiver) = mpsc::channel();
    bevy_tasker::spawn_quick(async move {
        sender.send(11u32).unwrap();
    })
    .detach();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), 11);
}
