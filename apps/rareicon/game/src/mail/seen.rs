//! Whether a letter came in since the player last looked. Herbmail keeps no
//! read flag, so the newest stamp the window has shown is remembered here: in
//! the page's storage in a browser, and for this run only on a desktop, which
//! keeps nothing of its own on disk.

use bevy::prelude::*;

use super::{Ask, Heard, Post, Thread};

/// Gentle on the post: a letter is not a chat message.
const POLL_SECS: f64 = 150.0;

/// After signing in, the world being laid comes first.
const FIRST_POLL_SECS: f64 = 5.0;

/// Said once for each newest letter that came in and has not been shown.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LetterWaits;

#[derive(Resource, Default, Debug)]
pub struct Seen {
    owner: Option<String>,
    at: Option<String>,
    told: Option<String>,
}

impl Seen {
    pub fn at(&self) -> Option<&str> {
        self.at.as_deref()
    }

    /// The newest of `threads` that this has not seen yet, if any.
    pub fn unseen<'a>(&self, threads: &'a [Thread]) -> Option<&'a str> {
        newest(threads).filter(|newest| self.at().is_none_or(|seen| *newest > seen))
    }

    /// The window showed a letter stamped `at`.
    pub fn keep(&mut self, at: &str) {
        self.at = Some(at.to_string());
        if let Some(owner) = &self.owner {
            store(owner, at);
        }
    }

    fn load(&mut self, owner: Option<&str>) {
        self.at = owner.and_then(recall);
        self.owner = owner.map(str::to_string);
        self.told = None;
    }
}

/// RFC 3339 stamps from one database compare as text, a missing fraction
/// before any.
fn newest(threads: &[Thread]) -> Option<&str> {
    threads
        .iter()
        .filter(|thread| thread.last_in && !thread.at.is_empty())
        .map(|thread| thread.at.as_str())
        .max()
}

/// A thread whose last letter came in after `seen`.
pub fn unread(thread: &Thread, seen: Option<&str>) -> bool {
    thread.last_in && !thread.at.is_empty() && seen.is_none_or(|seen| thread.at.as_str() > seen)
}

fn key(owner: &str) -> String {
    format!("rareicon:mail-seen:{owner}")
}

#[cfg(target_arch = "wasm32")]
fn recall(owner: &str) -> Option<String> {
    crate::page::stored(&key(owner)).filter(|at| !at.is_empty())
}

#[cfg(target_arch = "wasm32")]
fn store(owner: &str, at: &str) {
    crate::page::store(&key(owner), at);
}

#[cfg(not(target_arch = "wasm32"))]
fn recall(owner: &str) -> Option<String> {
    let _ = key(owner);
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn store(_owner: &str, _at: &str) {}

/// Asks for the threads on signing in and every [`POLL_SECS`] after, only of
/// herbmail: the stub has nobody to hear from.
pub(super) fn poll(
    time: Res<Time<Real>>,
    post: Res<Post>,
    mut seen: ResMut<Seen>,
    mut next: Local<f64>,
    mut asks: MessageWriter<Ask>,
) {
    let now = time.elapsed_secs_f64();
    if seen.owner.as_deref() != post.owner() {
        seen.load(post.owner());
        *next = now + FIRST_POLL_SECS;
    }
    if post.owner().is_none() || now < *next {
        return;
    }
    *next = now + POLL_SECS;
    asks.write(Ask::Threads);
}

pub(super) fn heed(
    mut heard: MessageReader<Heard>,
    post: Res<Post>,
    mut seen: ResMut<Seen>,
    mut waits: MessageWriter<LetterWaits>,
) {
    if post.owner().is_none() {
        heard.clear();
        return;
    }
    for heard in heard.read() {
        let Heard::Threads(Ok(threads)) = heard else {
            continue;
        };
        let Some(newest) = seen.unseen(threads) else {
            continue;
        };
        if seen.told.as_deref() != Some(newest) {
            seen.told = Some(newest.to_string());
            waits.write(LetterWaits);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(at: &str, last_in: bool) -> Thread {
        Thread {
            id: at.into(),
            subject: String::new(),
            with: Vec::new(),
            count: 1,
            snippet: String::new(),
            at: at.into(),
            failed: false,
            last_in,
        }
    }

    #[test]
    fn only_a_letter_that_came_in_after_the_last_look_is_unread() {
        let seen = Some("2026-10-16T10:00:00+00:00");
        assert!(unread(&thread("2026-10-16T10:00:00.5+00:00", true), seen));
        assert!(!unread(&thread("2026-10-16T10:00:00+00:00", true), seen));
        assert!(!unread(&thread("2026-10-16T09:59:59.9+00:00", true), seen));
        assert!(
            !unread(&thread("2026-10-17T00:00:00+00:00", false), seen),
            "a letter sent was unread"
        );
        assert!(unread(&thread("2026-10-16T08:00:00+00:00", true), None));
        assert!(!unread(&thread("", true), None), "the stub's are unstamped");
    }

    #[test]
    fn the_newest_unseen_letter_is_the_last_that_came_in() {
        let mut seen = Seen::default();
        let threads = [
            thread("2026-10-16T11:00:00+00:00", false),
            thread("2026-10-16T10:00:00+00:00", true),
            thread("2026-10-16T09:00:00+00:00", true),
        ];
        assert_eq!(seen.unseen(&threads), Some("2026-10-16T10:00:00+00:00"));
        seen.keep("2026-10-16T10:00:00+00:00");
        assert_eq!(seen.unseen(&threads), None);
    }

    fn herb_app() -> App {
        struct Herb(Vec<Thread>);

        impl super::super::Mailbox for Herb {
            fn ask(&mut self, ask: Ask, back: super::super::Back) {
                if ask == Ask::Threads {
                    back.answer(Heard::Threads(Ok(self.0.clone())));
                }
            }

            fn owner(&self) -> Option<&str> {
                Some("h0lybyte")
            }
        }

        let mut app = App::new();
        app.add_plugins(super::super::MailPlugin)
            .init_resource::<Time<Real>>();
        app.world_mut()
            .resource_mut::<Post>()
            .switch(Box::new(Herb(vec![thread(
                "2026-10-16T10:00:00+00:00",
                true,
            )])));
        app
    }

    fn waits(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<LetterWaits>>()
            .drain()
            .count()
    }

    #[test]
    fn signing_in_asks_once_and_says_a_letter_waits_once() {
        let mut app = herb_app();
        let start = std::time::Instant::now();
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .update_with_instant(start);
        app.update();
        assert_eq!(waits(&mut app), 0, "asked before the world was laid");
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .update_with_instant(start + std::time::Duration::from_secs_f64(FIRST_POLL_SECS));
        app.update();
        app.update();
        assert_eq!(waits(&mut app), 1);
        app.world_mut().write_message(Ask::Threads);
        app.update();
        app.update();
        assert_eq!(waits(&mut app), 0, "the same letter was announced twice");

        app.world_mut()
            .resource_mut::<Seen>()
            .keep("2026-10-16T10:00:00+00:00");
        app.world_mut().write_message(Ask::Threads);
        app.update();
        app.update();
        assert_eq!(waits(&mut app), 0);
    }

    #[test]
    fn the_stub_is_never_polled() {
        let mut app = App::new();
        app.add_plugins(super::super::MailPlugin)
            .init_resource::<Time<Real>>();
        app.update();
        app.update();
        let asked = app
            .world_mut()
            .resource_mut::<Messages<Ask>>()
            .drain()
            .count();
        assert_eq!(asked, 0);
    }
}
