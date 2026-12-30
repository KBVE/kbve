//! What a world's first tick asks of the world before anything else does,
//! worked out once, on a worker, and kept for the whole process: the
//! airships' and caravans' routes, which both ends fly, the holdings on
//! offer and the gates' hailing spots, which a client shows, and the
//! watch's squads and the airborne ones, which the server raises. A hosting
//! client and its server start the same job and it runs once; what asks for
//! them waits on it, or reads it as found, rather than work them out on its
//! frame or its tick.

use std::sync::atomic::{AtomicBool, Ordering};

/// One job: started once, and whether it has finished.
pub struct Job {
    name: &'static str,
    /// What stays away for the life of the process if it panics.
    lacks: &'static str,
    wanted: AtomicBool,
    started: AtomicBool,
    done: AtomicBool,
    failed: AtomicBool,
}

impl Job {
    const fn new(name: &'static str, lacks: &'static str) -> Self {
        Job {
            name,
            lacks,
            wanted: AtomicBool::new(false),
            started: AtomicBool::new(false),
            done: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        }
    }

    /// A panic is caught here rather than by the worker, so the next job of the
    /// same task still runs, and what is lost is named. Never retried: it works
    /// from fixed data and would panic again.
    fn run(&self, work: impl FnOnce()) {
        self.wanted.store(true, Ordering::Release);
        if self.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let ran = crate::settle::network::building(|| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::drainage::realm_waiting();
                work();
            }))
        });
        if ran.is_err() {
            self.failed.store(true, Ordering::Release);
            log::error!(
                "the {} warm job panicked: {} stay away until a restart",
                self.name,
                self.lacks
            );
            return;
        }
        self.done.store(true, Ordering::Release);
    }

    /// Whether it panicked, so what waits on it will wait for good.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    /// Whether it has finished.
    pub fn done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Asked for before its worker is under way, so what waits on it waits
    /// from now rather than from whenever the worker begins.
    pub fn want(&self) {
        self.wanted.store(true, Ordering::Release);
    }

    /// Done, or never asked for in this process.
    pub fn settled(&self) -> bool {
        !self.wanted.load(Ordering::Acquire) || self.done()
    }
}

/// [`routes`].
pub static ROUTES: Job = Job::new(
    "ROUTES",
    "airships, caravans, the holdings on offer and ships' crews",
);
/// [`watch`].
pub static WATCH: Job = Job::new(
    "WATCH",
    "town squads, a war's muster, warships and their troopers",
);
/// [`hails`].
pub static HAILS: Job = Job::new("HAILS", "the gates' hails");

/// The airships' plans, the caravans and what is on offer: for a worker,
/// at either end.
pub fn routes() {
    ROUTES.run(|| {
        let _ = crate::transport::airship::ships().count();
        let _ = crate::transport::caravan::caravans();
        let _ = crate::deed::offers();
    });
}

/// Where every gate is hailed from: for a worker, at a client. Nothing
/// waits on it -- a hail is offered once it is found -- as it works out the
/// roads round every gate in the realm, seconds of it, which held the cover.
pub fn hails() {
    HAILS.run(|| {
        let _ = crate::great_doors::hails();
    });
}

/// The watch's squads, routed over the estate, and the airborne ones, whose
/// warships' berths wait on every route flown: for a worker, at the server.
pub fn watch() {
    WATCH.run(|| {
        let _ = crate::squad::squads();
        let _ = crate::airdrop::airborne();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_that_panics_is_never_done_and_the_next_still_runs() {
        let broken = Job::new("BROKEN", "nothing");
        let after = Job::new("AFTER", "nothing");
        let mut ran = false;
        broken.run(|| panic!("a job that fails"));
        after.run(|| ran = true);

        assert!(broken.failed());
        assert!(!broken.done() && !broken.settled());
        assert!(ran, "the job after a panic did not run");
        assert!(after.done() && !after.failed());
    }
}
