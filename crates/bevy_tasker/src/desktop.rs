//! Desktop async runtime — lightweight thread pool backed by crossbeam.
//!
//! Spawns one worker thread per CPU core. Tasks are distributed via a
//! crossbeam unbounded channel. `spawn_local()` uses `spawn_unchecked`
//! since the pool threads have no special thread-affinity requirements.
//!
//! A panicking task must not take its worker with it: unwinding out of the
//! receive loop retires that thread for good, and once every thread has gone
//! the pool accepts work forever without running any of it.
//!
//! Two lanes. Work something is waiting on goes to the quick one, which every
//! worker takes from first and a few take from alone: a FIFO shared with
//! seconds-long layouts held the server's near index behind them for twelve
//! seconds, and nothing fought until the world round the players was laid.

use std::sync::OnceLock;
use std::thread;

use async_task::{Runnable, Task};
use crossbeam_channel::{Receiver, Sender, select_biased, unbounded};

struct Lanes {
    quick: Sender<Runnable>,
    long: Sender<Runnable>,
}

static POOL: OnceLock<Lanes> = OnceLock::new();

/// Workers that take quick work alone, so it never waits behind a long job
/// however busy the rest are.
fn reserved(threads: usize) -> usize {
    match threads {
        0..=3 => 0,
        4..=11 => 1,
        _ => 2,
    }
}

fn run(runnable: Runnable) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runnable.run();
    }));
}

fn lanes() -> &'static Lanes {
    POOL.get_or_init(|| {
        let (quick, quick_rx) = unbounded::<Runnable>();
        let (long, long_rx) = unbounded::<Runnable>();
        let threads = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let reserved = reserved(threads);

        for i in 0..threads {
            let quick_rx: Receiver<Runnable> = quick_rx.clone();
            let long_rx: Receiver<Runnable> = long_rx.clone();
            let only_quick = i < reserved;
            thread::Builder::new()
                .name(format!("bevy_tasker-{i}"))
                .spawn(move || {
                    if only_quick {
                        while let Ok(runnable) = quick_rx.recv() {
                            run(runnable);
                        }
                        return;
                    }
                    let mut priority = crate::Priority::default();
                    loop {
                        if let Some(job) =
                            priority.next(|| quick_rx.try_recv().ok(), || long_rx.try_recv().ok())
                        {
                            run(job);
                            continue;
                        }
                        let next = select_biased! {
                            recv(quick_rx) -> runnable => { priority.quick_streak = 1; runnable },
                            recv(long_rx) -> runnable => { priority.quick_streak = 0; runnable },
                        };
                        match next {
                            Ok(runnable) => run(runnable),
                            Err(_) => return,
                        }
                    }
                })
                .expect("failed to spawn bevy_tasker worker thread");
        }

        Lanes { quick, long }
    })
}

fn spawn_on<F>(lane: &'static Sender<Runnable>, future: F) -> Task<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    let schedule = move |runnable| {
        let _ = lane.send(runnable);
    };
    let (runnable, task) = async_task::spawn(future, schedule);
    runnable.schedule();
    task
}

pub(crate) fn spawn<F>(future: F) -> Task<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    spawn_on(&lanes().long, future)
}

pub(crate) fn spawn_quick<F>(future: F) -> Task<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    spawn_on(&lanes().quick, future)
}

pub(crate) fn spawn_local<F>(future: F) -> Task<F::Output>
where
    F: std::future::Future + 'static,
    F::Output: 'static,
{
    let lane = &lanes().long;
    let schedule = move |runnable| {
        let _ = lane.send(runnable);
    };
    // SAFETY: The thread pool workers have no thread-local state that the
    // future could depend on. The future may run on any pool thread.
    let (runnable, task) = unsafe { async_task::spawn_unchecked(future, schedule) };
    runnable.schedule();
    task
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn continuously_ready_quick_work_leaves_room_for_ordinary_jobs() {
        let mut priority = crate::Priority::default();
        for _ in 0..3 {
            for _ in 0..crate::Priority::BURST {
                assert_eq!(
                    priority.next(|| Some("quick"), || Some("ordinary")),
                    Some("quick")
                );
            }
            assert_eq!(
                priority.next(|| Some("quick"), || Some("ordinary")),
                Some("ordinary")
            );
        }
        assert_eq!(
            priority.next(|| None, || Some("ordinary")),
            Some("ordinary")
        );
        assert_eq!(priority.next::<()>(|| None, || None), None);
    }

    #[test]
    fn quick_work_is_not_kept_behind_long_work() {
        let threads = thread::available_parallelism().map_or(4, |n| n.get());
        if reserved(threads) == 0 {
            return;
        }
        let shared = threads - reserved(threads);
        let (started, ready) = unbounded();
        // Dropping the only sender releases every worker even if an assertion fails.
        let (release, held) = unbounded::<()>();
        for _ in 0..shared {
            let started = started.clone();
            let held = held.clone();
            spawn(async move {
                let _ = started.send(());
                let _ = held.recv();
            })
            .detach();
        }
        for _ in 0..shared {
            ready
                .recv_timeout(Duration::from_secs(5))
                .expect("shared worker did not start");
        }
        let (sent, done) = unbounded();
        spawn_quick(async move {
            let _ = sent.send(7);
        })
        .detach();
        assert_eq!(done.recv_timeout(Duration::from_secs(5)), Ok(7));
        drop(release);
    }
}
