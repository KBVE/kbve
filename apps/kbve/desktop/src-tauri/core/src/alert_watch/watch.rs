//! The watch itself: one check every 30 seconds while signed in, on a thread macOS does not suspend.
use super::rules::{current, notice_of, FiringAlert, NewAlerts, Notice};
use serde::Deserialize;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(30);
/// The page refreshes a session this close to its end (`freshAccess` in stores/auth.ts).
const NEAR_END_MS: i64 = 300_000;
const ASK_EVERY_MS: i64 = 60_000;
const ASKS: u32 = 3;
/// After those, so that a Mac that was offline is watched again.
const ASK_LATER_MS: i64 = 600_000;

/// The session as held in memory; the token is dropped with it after each check.
pub struct SignedIn {
    /// Changes with every sign-in, never with a refresh.
    pub session: u64,
    /// Changes with every refresh.
    pub refreshes: u64,
    pub began: i64,
    pub expires_at: Option<u64>,
    pub token: String,
}

impl SignedIn {
    /// Milliseconds until the token runs out.
    pub fn left(&self, now: i64) -> i64 {
        self.expires_at
            .map_or(i64::MAX, |end| end as i64 * 1000 - now)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Nudge {
    /// Signed in, signed out or refreshed.
    Session,
    /// The page has finished what it was asked, saving included.
    PageDone,
    /// The main window came to the front, so its page runs again.
    Shown,
}

pub trait Outside {
    fn now(&self) -> i64;
    fn signed_in(&self) -> Option<SignedIn>;
    /// The status and body of `alerts/firing`.
    fn firing(&self, token: &str) -> Result<(u16, String), String>;
    /// Asks the page to refresh the session; `force` when the server refused the token.
    fn ask_page(&self, force: bool);
    fn notify(&self, notice: Notice);
    fn watched(&self, watched: bool);
}

struct Watch {
    session: u64,
    refreshes: u64,
    alerts: NewAlerts,
    denied: bool,
    refused: bool,
    failing: bool,
    /// The page was asked and has not said it is done.
    asked: bool,
    asks: u32,
}

#[derive(Default)]
pub struct Watcher {
    watch: Option<Watch>,
    last_ask: Option<i64>,
}

impl Watcher {
    fn nudged(&mut self, nudge: Nudge) -> bool {
        match (nudge, &mut self.watch) {
            (Nudge::Session, _) => true,
            (Nudge::PageDone, Some(w)) => {
                w.asked = false;
                false
            }
            (Nudge::Shown, Some(w)) if w.asks >= ASKS => {
                w.asks = 0;
                true
            }
            _ => false,
        }
    }

    fn check(&mut self, out: &impl Outside) {
        let Some(signed) = out.signed_in() else {
            self.watch = None;
            return out.watched(false);
        };
        if self
            .watch
            .as_ref()
            .is_none_or(|w| w.session != signed.session)
        {
            self.watch = Some(Watch {
                session: signed.session,
                refreshes: signed.refreshes,
                alerts: NewAlerts::since(signed.began),
                denied: false,
                refused: false,
                failing: false,
                asked: false,
                asks: 0,
            });
        }
        let Some(w) = &mut self.watch else { return };
        if w.denied {
            return;
        }
        if w.refreshes != signed.refreshes {
            w.refreshes = signed.refreshes;
            w.refused = false;
            w.asks = 0;
        }
        let left = signed.left(out.now());
        let mut usable = !w.refused && left > 0;
        if usable {
            let answer = out.firing(&signed.token);
            let still = out
                .signed_in()
                .is_some_and(|s| (s.session, s.refreshes) == (w.session, w.refreshes));
            if !still {
                // The change has nudged the loop, which checks again with what holds now.
                return;
            }
            match answer {
                Ok((401, _)) => {
                    w.refused = true;
                    usable = false;
                }
                Ok((403, _)) => {
                    log::info!("alert watch: this account may not read alerts");
                    w.denied = true;
                    return out.watched(false);
                }
                answer => w.take(read(answer, out.now()), out),
            }
        }
        out.watched(usable);
        // Asked again while unanswered: the event is also what lets a suspended page finish saving.
        if w.refused || left <= NEAR_END_MS || w.asked {
            let pause = if w.asks < ASKS {
                ASK_EVERY_MS
            } else {
                ASK_LATER_MS
            };
            if self
                .last_ask
                .is_none_or(|at| (out.now() - at).abs() >= pause)
            {
                w.asks += 1;
                w.asked = true;
                self.last_ask = Some(out.now());
                out.ask_page(w.refused);
            }
        }
    }
}

impl Watch {
    fn take(&mut self, firing: Result<Vec<FiringAlert>, String>, out: &impl Outside) {
        match firing {
            Ok(firing) => {
                self.failing = false;
                if let Some(notice) = notice_of(&self.alerts.next(firing)) {
                    out.notify(notice);
                }
            }
            Err(e) => {
                if !self.failing {
                    log::warn!("alert watch: {e}");
                }
                self.failing = true;
            }
        }
    }
}

/// An error for no answer and for a stopped feed: neither says an alert ended.
fn read(answer: Result<(u16, String), String>, now: i64) -> Result<Vec<FiringAlert>, String> {
    #[derive(Deserialize)]
    struct Answer {
        rows: Vec<FiringAlert>,
    }
    let (status, body) = answer?;
    if !(200..300).contains(&status) {
        return Err(format!("kbve.com answered {status}"));
    }
    let answer: Answer = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    current(answer.rows, now).ok_or_else(|| "the alert feed has stopped".into())
}

/// Checks every 30 seconds and when nudged, until every sender is gone.
pub fn run(out: impl Outside, nudges: Receiver<Nudge>) {
    let mut watcher = Watcher::default();
    let mut next = Instant::now();
    loop {
        match nudges.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(nudge) if !watcher.nudged(nudge) => continue,
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        watcher.check(&out);
        next = Instant::now() + EVERY;
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
