use super::*;
use std::cell::{Cell, RefCell};

const START: i64 = 1_798_063_200_000;
const HOUR: i64 = 3_600_000;

fn at(ms: i64) -> String {
    let t = chrono::DateTime::from_timestamp_millis(ms).unwrap();
    t.format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

struct Fake {
    now: Cell<i64>,
    session: Cell<Option<(u64, u64)>>,
    began: Cell<i64>,
    expires_ms: Cell<i64>,
    /// What is firing, by name and start; the feed adds Watchdog.
    firing: RefCell<Vec<(&'static str, i64)>>,
    broken: RefCell<Option<Result<(u16, String), String>>>,
    /// The session that takes over while a request is on its way.
    meanwhile: Cell<Option<Option<(u64, u64)>>>,
    requests: Cell<u32>,
    asked: RefCell<Vec<bool>>,
    titles: RefCell<Vec<String>>,
    watched: Cell<bool>,
}

impl Outside for Fake {
    fn now(&self) -> i64 {
        self.now.get()
    }
    fn signed_in(&self) -> Option<SignedIn> {
        self.session.get().map(|(session, refreshes)| SignedIn {
            session,
            refreshes,
            began: self.began.get(),
            expires_at: Some((self.expires_ms.get() / 1000) as u64),
            token: "t".into(),
        })
    }
    fn firing(&self, _: &str) -> Result<(u16, String), String> {
        self.requests.set(self.requests.get() + 1);
        if let Some(next) = self.meanwhile.take() {
            self.session.set(next);
        }
        if let Some(broken) = self.broken.borrow().clone() {
            return broken;
        }
        let mut rows = vec![row("Watchdog", self.now.get(), self.now.get())];
        rows.extend(
            self.firing
                .borrow()
                .iter()
                .map(|(n, s)| row(n, *s, self.now.get())),
        );
        Ok((200, answer(rows)))
    }
    fn ask_page(&self, force: bool) {
        self.asked.borrow_mut().push(force);
    }
    fn notify(&self, notice: Notice) {
        self.titles.borrow_mut().push(notice.title);
    }
    fn watched(&self, watched: bool) {
        self.watched.set(watched);
    }
}

fn row(name: &str, started: i64, sent: i64) -> serde_json::Value {
    serde_json::json!({
        "timestamp": at(sent), "status": "firing", "alertname": name, "severity": "critical",
        "namespace": "", "pod": "", "service": "", "summary": "",
        "starts_at": at(started), "fingerprint": name,
    })
}
fn answer(rows: Vec<serde_json::Value>) -> String {
    serde_json::json!({ "count": rows.len(), "rows": rows }).to_string()
}

struct Case {
    out: Fake,
    watcher: Watcher,
}

impl Case {
    /// Signed in, with the first answer taken.
    fn new(firing: &[(&'static str, i64)]) -> Self {
        let mut case = Self {
            out: Fake {
                now: Cell::new(START),
                session: Cell::new(Some((1, 0))),
                began: Cell::new(START),
                expires_ms: Cell::new(START + 24 * HOUR),
                firing: RefCell::new(firing.to_vec()),
                broken: RefCell::new(None),
                meanwhile: Cell::new(None),
                requests: Cell::new(0),
                asked: RefCell::default(),
                titles: RefCell::default(),
                watched: Cell::new(false),
            },
            watcher: Watcher::default(),
        };
        case.check();
        case
    }
    fn check(&mut self) {
        self.watcher.check(&self.out);
    }
    fn nudge(&mut self, nudge: Nudge) {
        if self.watcher.nudged(nudge) {
            self.check();
        }
    }
    fn poll(&mut self) {
        self.out.now.set(self.out.now.get() + 30_000);
        self.check();
    }
    fn polls(&mut self, n: u32) {
        (0..n).for_each(|_| self.poll());
    }
    fn fire(&self, firing: &[(&'static str, i64)]) {
        *self.out.firing.borrow_mut() = firing.to_vec();
    }
    fn answers(&self, status: Option<u16>) {
        *self.out.broken.borrow_mut() = status.map(|s| Ok((s, String::new())));
    }
    fn sign_in(&self, session: u64) {
        self.out.session.set(Some((session, 0)));
        self.out.began.set(self.now());
    }
    fn refresh(&mut self) {
        let (session, refreshes) = self.out.session.get().unwrap();
        self.out.session.set(Some((session, refreshes + 1)));
        self.out.expires_ms.set(self.now() + HOUR);
        self.nudge(Nudge::Session);
    }
    fn now(&self) -> i64 {
        self.out.now.get()
    }
    fn titles(&self) -> Vec<String> {
        self.out.titles.borrow().clone()
    }
    fn asked(&self) -> Vec<bool> {
        self.out.asked.borrow().clone()
    }
}

#[test]
fn a_new_alert_is_told_once_and_watchdog_or_an_old_one_never() {
    let old = START - HOUR;
    let mut c = Case::new(&[("Old", old)]);
    c.fire(&[
        ("Old", old),
        ("NodeDown", c.now()),
        ("InfoInhibitor", c.now() + 1),
    ]);
    c.polls(20);
    assert_eq!(c.titles(), ["NodeDown is firing"]);
    assert_eq!(c.out.requests.get(), 21);
    assert!(c.out.watched.get());
}

#[test]
fn many_alerts_at_once_make_one_notice() {
    let mut c = Case::new(&[]);
    let now = c.now();
    c.fire(&[("A", now), ("B", now), ("C", now)]);
    c.poll();
    assert_eq!(c.titles(), ["3 alerts started firing"]);
}

#[test]
fn a_feed_that_fails_ends_no_alert() {
    let stopped = answer(vec![row("Watchdog", START - 2 * HOUR, START - HOUR / 2)]);
    for broken in [
        Ok((503, String::new())),
        Err("offline".into()),
        Ok((200, stopped)),
        Ok((200, answer(vec![]))),
        Ok((200, "<html>".into())),
    ] {
        let mut c = Case::new(&[]);
        let kept = c.now();
        c.fire(&[("Kept", kept)]);
        c.poll();
        *c.out.broken.borrow_mut() = Some(broken.clone());
        c.polls(2);
        assert_eq!(c.titles(), ["Kept is firing"], "{broken:?}");
        c.answers(None);
        c.fire(&[("Kept", kept), ("Fresh", c.now())]);
        c.poll();
        assert_eq!(
            c.titles(),
            ["Kept is firing", "Fresh is firing"],
            "{broken:?}"
        );
    }
}

#[test]
fn after_a_sleep_only_what_started_meanwhile_is_told() {
    let mut c = Case::new(&[]);
    let kept = c.now();
    c.fire(&[("Kept", kept)]);
    c.poll();
    c.out.now.set(c.now() + 8 * HOUR);
    c.fire(&[("Kept", kept), ("Overnight", c.now() - HOUR)]);
    c.poll();
    assert_eq!(c.titles(), ["Kept is firing", "Overnight is firing"]);
}

#[test]
fn after_a_sleep_past_the_tokens_end_the_page_refreshes_and_the_watch_goes_on() {
    let mut c = Case::new(&[]);
    c.out.expires_ms.set(START + HOUR);
    c.out.now.set(START + 8 * HOUR);
    c.fire(&[("Overnight", START + 7 * HOUR)]);
    c.poll();
    assert_eq!(c.out.requests.get(), 1, "an expired token is not sent");
    assert_eq!(c.asked(), [false]);
    assert!(!c.out.watched.get());
    c.refresh();
    assert_eq!(c.titles(), ["Overnight is firing"]);
    assert!(c.out.watched.get());
}

#[test]
fn signing_out_ends_the_watch_and_signing_in_repeats_nothing() {
    let mut c = Case::new(&[]);
    let kept = c.now();
    c.fire(&[("Kept", kept)]);
    c.poll();
    c.out.session.set(None);
    c.polls(5);
    assert_eq!(c.out.requests.get(), 2);
    assert!(!c.out.watched.get());
    assert!(c.watcher.watch.is_none());
    c.sign_in(2);
    c.polls(2);
    assert_eq!(c.titles(), ["Kept is firing"]);
}

#[test]
fn an_answer_that_arrives_after_a_sign_out_says_nothing() {
    let mut c = Case::new(&[]);
    c.fire(&[("NodeDown", c.now())]);
    c.out.meanwhile.set(Some(None));
    c.poll();
    c.poll();
    assert!(c.titles().is_empty());
}

#[test]
fn another_account_starts_with_nothing_remembered() {
    let mut c = Case::new(&[]);
    let first = c.now();
    c.fire(&[("NodeDown", first)]);
    c.out.meanwhile.set(Some(Some((2, 0))));
    c.poll();
    assert!(
        c.titles().is_empty(),
        "the first account's answer is dropped"
    );
    c.sign_in(2);
    c.poll();
    assert!(c.titles().is_empty(), "it was firing before this sign-in");
    c.fire(&[("NodeDown", first), ("Fresh", c.now())]);
    c.poll();
    assert_eq!(c.titles(), ["Fresh is firing"]);
}

#[test]
fn a_403_ends_the_asking_until_the_next_sign_in() {
    let mut c = Case::new(&[]);
    c.answers(Some(403));
    c.polls(10);
    c.refresh();
    assert_eq!(c.out.requests.get(), 2);
    assert!(!c.out.watched.get());
    assert!(c.asked().is_empty());
    c.answers(None);
    c.sign_in(2);
    c.poll();
    c.fire(&[("NodeDown", c.now())]);
    c.poll();
    assert_eq!(c.titles(), ["NodeDown is firing"]);
    assert!(c.out.watched.get());
}

#[test]
fn a_fresh_token_never_wakes_the_page() {
    let mut c = Case::new(&[]);
    c.polls(100);
    assert!(c.asked().is_empty());
}

#[test]
fn a_token_near_its_end_is_still_used_while_the_page_refreshes_it() {
    let mut c = Case::new(&[]);
    c.out.expires_ms.set(c.now() + 200_000);
    c.poll();
    assert_eq!(c.asked(), [false]);
    assert_eq!(c.out.requests.get(), 2);
    assert!(c.out.watched.get());
    c.refresh();
    c.nudge(Nudge::PageDone);
    c.polls(20);
    assert_eq!(c.asked(), [false]);
}

#[test]
fn a_401_stops_the_requests_and_forces_a_refresh() {
    let mut c = Case::new(&[]);
    c.answers(Some(401));
    c.polls(2);
    assert_eq!(c.out.requests.get(), 2);
    assert_eq!(c.asked(), [true]);
    assert!(!c.out.watched.get());
    c.answers(None);
    c.fire(&[("NodeDown", c.now())]);
    c.refresh();
    assert_eq!(c.titles(), ["NodeDown is firing"]);
    assert!(c.out.watched.get());
}

#[test]
fn the_page_is_asked_once_a_minute_three_times_then_every_ten_or_once_shown() {
    let mut c = Case::new(&[]);
    c.answers(Some(401));
    c.poll();
    assert_eq!(c.asked().len(), 1);
    c.poll();
    assert_eq!(c.asked().len(), 1, "30 seconds later is too soon");
    c.poll();
    assert_eq!(c.asked().len(), 2);
    c.polls(2 + 19);
    assert_eq!(c.asked().len(), 3);
    c.poll();
    assert_eq!(c.asked().len(), 4, "ten minutes after the third");
    assert!(!c.out.watched.get());
    c.polls(2);
    c.nudge(Nudge::Shown);
    assert_eq!(c.asked().len(), 5);
    c.nudge(Nudge::Shown);
    assert_eq!(c.asked().len(), 5);
    assert!(c.titles().is_empty(), "no notice is made of it");
}

#[test]
fn a_page_that_answered_without_a_new_token_is_asked_no_more_often() {
    let mut c = Case::new(&[]);
    c.answers(Some(401));
    for _ in 0..60 {
        c.poll();
        c.nudge(Nudge::PageDone);
    }
    assert_eq!(
        c.asked().len(),
        3 + 2,
        "three in 3 minutes, two in the 27 after"
    );
}

#[test]
fn offline_for_an_hour_past_the_tokens_end_the_watch_comes_back_by_itself() {
    let mut c = Case::new(&[]);
    c.out.expires_ms.set(c.now());
    *c.out.broken.borrow_mut() = Some(Err("offline".into()));
    for _ in 0..120 {
        c.poll();
        c.nudge(Nudge::PageDone);
    }
    assert!(!c.out.watched.get());
    c.answers(None);
    c.fire(&[("NodeDown", c.now())]);
    let before = c.asked().len();
    c.polls(20);
    assert_eq!(c.asked().len(), before + 1, "asked within ten minutes");
    c.refresh();
    assert_eq!(c.titles(), ["NodeDown is firing"]);
    assert!(c.out.watched.get());
}

#[test]
fn a_page_suspended_before_it_saved_is_woken_again_without_a_second_refresh() {
    let mut c = Case::new(&[]);
    c.answers(Some(401));
    c.poll();
    c.answers(None);
    c.refresh();
    c.polls(2);
    assert_eq!(c.asked(), [true, false]);
    c.nudge(Nudge::PageDone);
    c.polls(20);
    assert_eq!(c.asked().len(), 2);
}

#[test]
fn a_new_sign_in_does_not_get_round_the_minute() {
    let mut c = Case::new(&[]);
    c.answers(Some(401));
    c.poll();
    c.sign_in(2);
    c.check();
    assert_eq!(c.asked().len(), 1);
}

#[test]
fn showing_the_window_checks_nothing_while_all_is_well() {
    let mut c = Case::new(&[]);
    c.nudge(Nudge::Shown);
    assert_eq!(c.out.requests.get(), 1);
}
