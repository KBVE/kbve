//! Notifies the owner of each alert that starts firing, whether or not the page is awake.
//! The page alone refreshes the session: this only asks it to.
mod rules;
mod watch;

pub use rules::Notice;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
pub use watch::{Nudge, Outside, SignedIn};

static NUDGES: OnceLock<Sender<Nudge>> = OnceLock::new();

pub fn spawn(outside: impl Outside + Send + 'static) {
    let (tx, rx) = channel();
    if NUDGES.set(tx).is_ok() {
        std::thread::spawn(move || watch::run(outside, rx));
    }
}

pub fn nudge(nudge: Nudge) {
    if let Some(tx) = NUDGES.get() {
        let _ = tx.send(nudge);
    }
}
