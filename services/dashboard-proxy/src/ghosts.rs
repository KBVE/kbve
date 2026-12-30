//! Ends a Vibeshine stream whose viewer left before making an offer: the host
//! drops a session only when its peer fails, and one without an offer has none.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep, sleep_until};
use tracing::{info, warn};

use crate::sessions::{MAX_PER_USER, is_id};

/// The page offers as soon as it hears the stream is open, so this is far past
/// any viewer still on the way.
pub const WINDOW: Duration = Duration::from_secs(120);
/// Past this, a DELETE that got no answer is taken not to have landed.
const SETTLE: Duration = Duration::from_secs(30);
/// Retries back off to this and keep going until `LIFETIME`.
const BACKOFF_MAX: Duration = Duration::from_secs(600);
/// A ghost holds the host's capture settings until it is ended, so it is
/// chased through any outage shorter than this.
const LIFETIME: Duration = Duration::from_secs(24 * 3600);
pub const MAX_WATCHED: usize = 1024;
const MAX_OPENING: usize = 32;
const MAX_OPENING_PER_USER: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The host has the session and no offer for it.
    Waiting,
    Offered,
    Gone,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Ended,
    /// The host answered, and did not end it.
    Refused,
    /// No answer, so it may yet be ended.
    Unclear,
}

pub trait Host: Send + Sync + 'static {
    fn look(&self, id: &str) -> impl Future<Output = Look> + Send;
    fn end(&self, id: &str) -> impl Future<Output = End> + Send;
    /// The host has no such session, so its owner need not be kept.
    fn gone(&self, id: &str);
}

pub struct Ghosts {
    window: Duration,
    watched: Mutex<Watched>,
    opening: Mutex<HashMap<String, usize>>,
}

/// Which limit was hit: the caller's own, or everyone's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    User,
    All,
}

pub struct Opening {
    ghosts: Arc<Ghosts>,
    user: String,
}

impl Drop for Opening {
    fn drop(&mut self) {
        let mut opening = self.ghosts.openings();
        if let Some(n) = opening.get_mut(&self.user) {
            *n -= 1;
            if *n == 0 {
                opening.remove(&self.user);
            }
        }
    }
}

#[derive(Default)]
struct Watched {
    by_id: HashMap<String, Watch>,
    stopped: bool,
}

struct Watch {
    user: String,
    due: Instant,
    /// `LIFETIME` after it was opened; `due` never passes it.
    until: Instant,
    offers: usize,
    ending: bool,
    /// `due` moved, so the task must not sleep out the old one.
    moved: Arc<Notify>,
    task: AbortHandle,
}

#[derive(Debug)]
pub struct Ending;

/// An offer on its way to the host. The window starts again when it is over,
/// and the host then says whether it took.
pub struct Offer<'a> {
    ghosts: &'a Ghosts,
    id: String,
}

impl Drop for Offer<'_> {
    fn drop(&mut self) {
        let due = Instant::now() + self.ghosts.window;
        if let Some(w) = self.ghosts.lock().by_id.get_mut(&self.id) {
            w.offers = w.offers.saturating_sub(1);
            w.due = due.min(w.until);
            w.moved.notify_one();
        }
    }
}

impl Ghosts {
    pub fn new(window: Duration) -> Arc<Self> {
        Arc::new(Self {
            window,
            watched: Mutex::default(),
            opening: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Watched> {
        self.watched.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn openings(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.opening.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// An open outlives the caller who asked for it, so it needs a limit of its own.
    pub fn opening(self: &Arc<Self>, user: &str) -> Result<Opening, Busy> {
        let mut opening = self.openings();
        if opening.values().sum::<usize>() >= MAX_OPENING {
            return Err(Busy::All);
        }
        let n = opening.entry(user.to_string()).or_default();
        if *n >= MAX_OPENING_PER_USER {
            return Err(Busy::User);
        }
        *n += 1;
        Ok(Opening {
            ghosts: self.clone(),
            user: user.to_string(),
        })
    }

    pub fn opening_for(&self, user: &str) -> usize {
        self.openings().get(user).copied().unwrap_or(0)
    }

    /// Called before the opener is told the id, so no offer can come first. A
    /// stream it cannot watch is refused, so none is left unreaped.
    pub fn watch<H: Host>(self: &Arc<Self>, host: H, id: &str, user: &str) -> Result<(), Busy> {
        // The id becomes part of a DELETE's path.
        if !is_id(id) {
            warn!(user_id = user, "vibeshine stream id unusable; not watched");
            return Err(Busy::All);
        }
        let mut watched = self.lock();
        if watched.stopped {
            return Ok(());
        }
        if watched.by_id.len() >= MAX_WATCHED {
            warn!(session = id, "too many vibeshine streams; not watched");
            return Err(Busy::All);
        }
        if watched.by_id.values().filter(|w| w.user == user).count() >= MAX_PER_USER {
            warn!(
                session = id,
                user_id = user,
                "too many of one user's vibeshine streams; not watched"
            );
            return Err(Busy::User);
        }
        if let Entry::Vacant(slot) = watched.by_id.entry(id.to_string()) {
            let task = tokio::spawn(self.clone().run(host, id.to_string(), user.to_string()));
            let now = Instant::now();
            slot.insert(Watch {
                user: user.to_string(),
                due: now + self.window,
                until: now + LIFETIME,
                offers: 0,
                ending: false,
                moved: Arc::default(),
                task: task.abort_handle(),
            });
        }
        Ok(())
    }

    pub fn offering(&self, id: &str) -> Result<Option<Offer<'_>>, Ending> {
        let mut watched = self.lock();
        let Some(w) = watched.by_id.get_mut(id) else {
            return Ok(None);
        };
        if w.ending {
            return Err(Ending);
        }
        w.offers += 1;
        Ok(Some(Offer {
            ghosts: self,
            id: id.to_string(),
        }))
    }

    #[cfg(test)]
    pub fn watches(&self, id: &str) -> bool {
        self.lock().by_id.contains_key(id)
    }

    /// Ended by someone else.
    pub fn forget(&self, id: &str) {
        if let Some(w) = self.lock().by_id.remove(id) {
            w.task.abort();
        }
    }

    /// On shutdown: another pod is taking the offers this one cannot see.
    pub fn stop(&self) {
        self.lock().stopped = true;
    }

    fn done(&self, id: &str) {
        self.lock().by_id.remove(id);
    }

    /// When to look at it, or None once there is nothing left to do.
    fn next(&self, id: &str) -> Option<(Instant, Instant, Arc<Notify>)> {
        let mut watched = self.lock();
        if watched.stopped {
            watched.by_id.remove(id);
            return None;
        }
        let w = watched.by_id.get_mut(id)?;
        if w.offers > 0 {
            w.due = (Instant::now() + self.window).min(w.until);
        }
        Some((w.due, w.until, w.moved.clone()))
    }

    /// Refuses offers until `later`, unless one came while the host was asked.
    fn claim(&self, id: &str) -> bool {
        let mut watched = self.lock();
        if watched.stopped {
            return false;
        }
        let Some(w) = watched.by_id.get_mut(id) else {
            return false;
        };
        w.ending = w.offers == 0 && w.due <= Instant::now();
        w.ending
    }

    /// An offer that finished since `started` has set the deadline, which the
    /// backoff must not replace.
    fn later(&self, id: &str, failed: u32, started: Instant) {
        let wait = self
            .window
            .saturating_mul(1 << failed.saturating_sub(1).min(16))
            .min(BACKOFF_MAX.max(self.window));
        let due = Instant::now() + wait;
        if let Some(w) = self.lock().by_id.get_mut(id) {
            w.ending = false;
            if w.due <= started {
                w.due = due.min(w.until);
            }
        }
    }

    async fn run<H: Host>(self: Arc<Self>, host: H, id: String, user: String) {
        let mut failed = 0;
        while let Some((due, until, moved)) = self.next(&id) {
            if Instant::now() >= until {
                warn!(session = id, user_id = user, "vibeshine stream not reaped");
                break;
            }
            if due > Instant::now() {
                tokio::select! {
                    () = sleep_until(due) => {}
                    () = moved.notified() => {}
                }
                continue;
            }
            let started = Instant::now();
            match host.look(&id).await {
                Look::Offered => break,
                Look::Gone => {
                    host.gone(&id);
                    break;
                }
                Look::Waiting => {
                    if !self.claim(&id) {
                        continue;
                    }
                    match host.end(&id).await {
                        End::Ended => {
                            info!(
                                session = id,
                                user_id = user,
                                window_secs = self.window.as_secs(),
                                "vibeshine stream reaped: it never got an offer"
                            );
                            break;
                        }
                        End::Refused => {}
                        // An offer taken now could be ended by it.
                        End::Unclear => sleep(SETTLE).await,
                    }
                }
                Look::Unknown => {}
            }
            failed += 1;
            self.later(&id, failed, started);
        }
        self.done(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::advance;

    const ID: &str = "0A1B2C3D-4E5F-6789-ABCD-EF0123456789";
    const OTHER: &str = "C3C3C3C3-0000-0000-0000-000000000000";
    const SLOW: Duration = Duration::from_secs(4);
    const JUST: Duration = Duration::from_secs(1);

    struct Fake {
        look: Mutex<Look>,
        look_takes: Duration,
        end_takes: Duration,
        end_answers: Mutex<VecDeque<End>>,
        looks: AtomicUsize,
        ends: Mutex<Vec<String>>,
        gone: Mutex<Vec<String>>,
    }

    impl Fake {
        fn new(look: Look) -> Self {
            Self {
                look: Mutex::new(look),
                look_takes: Duration::ZERO,
                end_takes: Duration::ZERO,
                end_answers: Mutex::default(),
                looks: AtomicUsize::new(0),
                ends: Mutex::default(),
                gone: Mutex::default(),
            }
        }

        fn ends(&self) -> usize {
            self.ends.lock().unwrap().len()
        }

        fn looks(&self) -> usize {
            self.looks.load(Ordering::SeqCst)
        }
    }

    impl Host for Arc<Fake> {
        async fn look(&self, _: &str) -> Look {
            self.looks.fetch_add(1, Ordering::SeqCst);
            let seen = *self.look.lock().unwrap();
            sleep(self.look_takes).await;
            seen
        }

        async fn end(&self, id: &str) -> End {
            self.ends.lock().unwrap().push(id.to_string());
            sleep(self.end_takes).await;
            self.end_answers
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(End::Ended)
        }

        fn gone(&self, id: &str) {
            self.gone.lock().unwrap().push(id.to_string());
        }
    }

    fn watched(fake: Fake) -> (Arc<Ghosts>, Arc<Fake>) {
        let ghosts = Ghosts::new(WINDOW);
        let host = Arc::new(fake);
        ghosts.watch(host.clone(), ID, "u").unwrap();
        (ghosts, host)
    }

    fn count(g: &Ghosts) -> usize {
        g.lock().by_id.len()
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_no_one_offers_on_is_ended_once_after_the_window() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        sleep(WINDOW - JUST).await;
        assert_eq!((host.looks(), host.ends()), (0, 0));
        sleep(2 * JUST).await;
        assert_eq!(*host.ends.lock().unwrap(), [ID]);
        sleep(WINDOW * 10).await;
        assert_eq!((host.looks(), host.ends(), count(&g)), (1, 1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn one_the_host_has_an_offer_for_is_left_alone() {
        for look in [Look::Offered, Look::Gone] {
            let (g, host) = watched(Fake::new(look));
            sleep(WINDOW * 10).await;
            assert_eq!((host.looks(), host.ends(), count(&g)), (1, 0, 0));
            let gone = host.gone.lock().unwrap().len();
            assert_eq!(gone, usize::from(look == Look::Gone), "{look:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_offer_still_on_its_way_is_waited_for() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        sleep(WINDOW - JUST).await;
        let offer = g.offering(ID).unwrap().unwrap();
        sleep(WINDOW * 5).await;
        assert_eq!((host.looks(), host.ends()), (0, 0));
        *host.look.lock().unwrap() = Look::Offered;
        drop(offer);
        sleep(WINDOW * 5).await;
        assert_eq!((host.looks(), host.ends(), count(&g)), (1, 0, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_that_never_reached_the_host_starts_the_window_again() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        sleep(WINDOW - JUST).await;
        drop(g.offering(ID).unwrap());
        sleep(WINDOW - JUST).await;
        assert_eq!(host.ends(), 0);
        sleep(2 * JUST).await;
        assert_eq!(host.ends(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_made_while_the_host_is_asked_keeps_the_stream() {
        for finishes in [false, true] {
            let mut fake = Fake::new(Look::Waiting);
            fake.look_takes = SLOW;
            let (g, host) = watched(fake);
            sleep(WINDOW + JUST).await;
            assert_eq!(host.looks(), 1);
            let mut offer = g.offering(ID).unwrap();
            *host.look.lock().unwrap() = Look::Offered;
            if finishes {
                offer = None;
            }
            sleep(SLOW).await;
            assert_eq!(host.ends(), 0);
            drop(offer);
            sleep(WINDOW * 5).await;
            assert_eq!((host.ends(), count(&g)), (0, 0));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_made_while_it_is_being_ended_is_refused() {
        let mut fake = Fake::new(Look::Waiting);
        fake.end_takes = SLOW;
        let (g, host) = watched(fake);
        sleep(WINDOW + JUST).await;
        assert_eq!(host.ends(), 1);
        assert!(g.offering(ID).is_err());
        sleep(SLOW).await;
        assert!(g.offering(ID).unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn one_ended_by_its_viewer_is_not_looked_at() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        sleep(JUST).await;
        g.forget(ID);
        assert_eq!(count(&g), 0);
        sleep(WINDOW * 5).await;
        assert_eq!(host.looks(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_pod_shutting_down_ends_nothing() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        sleep(JUST).await;
        g.stop();
        assert_eq!(g.watch(host.clone(), OTHER, "u"), Ok(()));
        sleep(WINDOW * 5).await;
        assert_eq!((host.looks(), host.ends(), count(&g)), (0, 0, 0));

        let mut fake = Fake::new(Look::Waiting);
        fake.look_takes = SLOW;
        let (g, host) = watched(fake);
        sleep(WINDOW + JUST).await;
        g.stop();
        sleep(WINDOW * 5).await;
        assert_eq!((host.looks(), host.ends(), count(&g)), (1, 0, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_that_cannot_be_asked_is_given_up_on_only_at_the_lifetime() {
        let (g, host) = watched(Fake::new(Look::Unknown));
        sleep(LIFETIME - BACKOFF_MAX * 2).await;
        assert_eq!((host.ends(), count(&g)), (0, 1));
        let looks = host.looks();
        sleep(BACKOFF_MAX * 4).await;
        assert_eq!((host.ends(), count(&g)), (0, 0));
        assert!(host.looks() > looks);
        assert!(host.looks() < (LIFETIME.as_secs() / 60) as usize);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_is_still_reaped_after_a_long_outage() {
        let (g, host) = watched(Fake::new(Look::Unknown));
        sleep(WINDOW + Duration::from_secs(15 * 60)).await;
        assert_eq!(count(&g), 1);
        *host.look.lock().unwrap() = Look::Waiting;
        sleep(BACKOFF_MAX + JUST).await;
        assert_eq!((host.ends(), count(&g)), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_after_a_long_backoff_gets_its_window_and_no_more() {
        let (g, host) = watched(Fake::new(Look::Unknown));
        // Looks at 1, 2, 4 and 8 windows fail; the next waits out BACKOFF_MAX.
        sleep(WINDOW * 8 + JUST).await;
        assert_eq!(host.looks(), 4);
        drop(g.offering(ID).unwrap());
        *host.look.lock().unwrap() = Look::Waiting;
        sleep(WINDOW - JUST).await;
        assert_eq!(host.ends(), 0);
        sleep(2 * JUST).await;
        assert_eq!((host.ends(), count(&g)), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_finished_during_a_failed_look_keeps_its_window() {
        let mut fake = Fake::new(Look::Unknown);
        fake.look_takes = SLOW;
        let (g, host) = watched(fake);
        // The fourth look runs from 8 windows + 12s, with 8 windows of backoff to follow.
        sleep(WINDOW * 8 + SLOW * 3 + JUST).await;
        assert_eq!(host.looks(), 4);
        drop(g.offering(ID).unwrap());
        *host.look.lock().unwrap() = Look::Waiting;
        sleep(WINDOW + SLOW + 2 * JUST).await;
        assert_eq!(host.ends(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_retry_due_past_the_lifetime_ends_nothing() {
        let (g, host) = watched(Fake::new(Look::Unknown));
        sleep(LIFETIME - JUST).await;
        *host.look.lock().unwrap() = Look::Waiting;
        sleep(BACKOFF_MAX * 2).await;
        assert_eq!((host.ends(), count(&g)), (0, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn offers_every_little_while_do_not_outlast_the_lifetime() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        let offering = async {
            loop {
                sleep(WINDOW * 3 / 4).await;
                drop(g.offering(ID));
            }
        };
        tokio::select! {
            () = offering => {}
            () = sleep(LIFETIME + JUST) => {}
        }
        assert_eq!((host.looks(), host.ends(), count(&g)), (0, 0, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_end_is_tried_again_only_after_asking_again() {
        let fake = Fake::new(Look::Waiting);
        fake.end_answers.lock().unwrap().push_back(End::Refused);
        let (_g, host) = watched(fake);
        sleep(WINDOW * 5).await;
        assert_eq!((host.looks(), host.ends()), (2, 2));

        let fake = Fake::new(Look::Waiting);
        fake.end_answers.lock().unwrap().push_back(End::Refused);
        let (g, host) = watched(fake);
        sleep(WINDOW + JUST).await;
        // As when it reached the host by another pod.
        *host.look.lock().unwrap() = Look::Offered;
        sleep(WINDOW * 5).await;
        assert_eq!((host.looks(), host.ends(), count(&g)), (2, 1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_the_host_would_not_end_takes_offers_at_once() {
        let fake = Fake::new(Look::Waiting);
        fake.end_answers.lock().unwrap().push_back(End::Refused);
        let (g, host) = watched(fake);
        sleep(WINDOW + JUST).await;
        assert_eq!(host.ends(), 1);
        let offer = g.offering(ID).unwrap().unwrap();
        *host.look.lock().unwrap() = Look::Offered;
        sleep(WINDOW * 3).await;
        drop(offer);
        sleep(WINDOW * 3).await;
        assert_eq!((host.ends(), count(&g)), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn offers_wait_out_an_unanswered_end_and_no_longer() {
        let fake = Fake::new(Look::Waiting);
        fake.end_answers.lock().unwrap().push_back(End::Unclear);
        let (g, host) = watched(fake);
        sleep(WINDOW + JUST).await;
        assert_eq!(host.ends(), 1);
        assert!(g.offering(ID).is_err());
        sleep(SETTLE).await;
        drop(g.offering(ID).unwrap().unwrap());
        sleep(WINDOW - JUST).await;
        assert_eq!(host.ends(), 1, "the offer gets a window of its own");
        *host.look.lock().unwrap() = Look::Offered;
        sleep(WINDOW * 3).await;
        assert_eq!((host.ends(), count(&g)), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unanswered_end_that_landed_is_not_sent_again() {
        let fake = Fake::new(Look::Waiting);
        fake.end_answers.lock().unwrap().push_back(End::Unclear);
        let (g, host) = watched(fake);
        sleep(WINDOW + JUST).await;
        *host.look.lock().unwrap() = Look::Gone;
        sleep(WINDOW * 3).await;
        assert_eq!((host.looks(), host.ends(), count(&g)), (2, 1, 0));
        assert_eq!(*host.gone.lock().unwrap(), [ID], "its owner is let go");
    }

    #[tokio::test(start_paused = true)]
    async fn ends_that_are_never_answered_are_given_up_on() {
        let fake = Fake::new(Look::Waiting);
        *fake.end_answers.lock().unwrap() = vec![End::Unclear; 1000].into();
        let (g, host) = watched(fake);
        sleep(LIFETIME + BACKOFF_MAX * 2).await;
        assert_eq!(count(&g), 0);
        assert!(host.ends() > 5);
        assert!(g.offering(ID).unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn one_users_streams_leave_room_for_anothers() {
        let (g, host) = watched(Fake::new(Look::Waiting));
        let refused = (0..MAX_PER_USER * 2)
            .filter(|i| {
                let id = format!("{i:08X}-0000-0000-0000-000000000000");
                g.watch(host.clone(), &id, "u") == Err(Busy::User)
            })
            .count();
        assert_eq!((count(&g), refused), (MAX_PER_USER, MAX_PER_USER + 1));
        g.watch(host.clone(), OTHER, "other").unwrap();
        sleep(WINDOW + JUST).await;
        assert!(host.ends.lock().unwrap().iter().any(|id| id == OTHER));
    }

    #[tokio::test(start_paused = true)]
    async fn what_it_holds_is_bounded() {
        let (g, host) = watched(Fake::new(Look::Offered));
        let refused = (0..MAX_WATCHED * 2)
            .filter(|i| {
                let id = format!("{i:08X}-0000-0000-0000-000000000000");
                g.watch(host.clone(), &id, &format!("u{}", i % 100)) == Err(Busy::All)
            })
            .count();
        assert_eq!((count(&g), refused), (MAX_WATCHED, MAX_WATCHED + 1));
        sleep(JUST).await;
        advance(WINDOW).await;
        sleep(JUST).await;
        assert_eq!(count(&g), 0);
        for id in [
            "",
            "../x",
            "a/b",
            "a?b",
            "xyz",
            "0a1b2c3d-4e5f-6789-abcd-ef0123456789",
        ] {
            assert_eq!(g.watch(host.clone(), id, "u"), Err(Busy::All));
        }
        assert_eq!(count(&g), 0);
        let mine: Vec<_> = (0..MAX_OPENING_PER_USER)
            .map(|_| g.opening("u").unwrap())
            .collect();
        assert_eq!(g.opening_for("u"), MAX_OPENING_PER_USER);
        assert!(matches!(g.opening("u"), Err(Busy::User)));
        let others: Vec<_> = (MAX_OPENING_PER_USER..MAX_OPENING)
            .map(|i| g.opening(&format!("u{i}")).unwrap())
            .collect();
        assert!(matches!(g.opening("v"), Err(Busy::All)));
        drop((mine, others));
        assert_eq!(g.opening_for("u"), 0);
        assert!(g.opening("u").is_ok());
    }
}
