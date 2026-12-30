//! Runs a step that handles spoken words so that a panic in it costs that step alone.
//! A panic's message can quote what was said, so only its place in the code is told.

use std::cell::{Cell, RefCell};
use std::future::{poll_fn, Future};
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};
use std::pin::pin;
use std::sync::Once;
use std::task::Poll;

thread_local! {
    static GUARDED: Cell<bool> = const { Cell::new(false) };
    static PLACE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Reports every panic, and keeps the default hook from printing a guarded step's message.
pub(crate) fn watch() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let usual = take_hook();
        set_hook(Box::new(move |info| {
            crate::report::panicked(info.location(), GUARDED.get());
            if !GUARDED.get() {
                return usual(info);
            }
            let place = info
                .location()
                .map(|l| format!("{}:{}", l.file(), l.line()));
            PLACE.set(place);
        }));
    });
}

pub fn run<T>(step: &str, work: impl FnOnce() -> T) -> Result<T, String> {
    watch();
    let outer = GUARDED.replace(true);
    let done = catch_unwind(AssertUnwindSafe(work));
    GUARDED.set(outer);
    done.map_err(|_| {
        let place = PLACE.take().unwrap_or_default();
        format!("{step} panicked at {place}")
    })
}

pub async fn future<F: Future>(step: &str, work: F) -> Result<F::Output, String> {
    let mut work = pin!(work);
    poll_fn(|cx| match run(step, || work.as_mut().poll(cx)) {
        Ok(Poll::Pending) => Poll::Pending,
        Ok(Poll::Ready(out)) => Poll::Ready(Ok(out)),
        Err(e) => Poll::Ready(Err(e)),
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "my doctor called about the r\u{e9}sults";

    fn cut_inside_a_letter() -> usize {
        let at = SAID.find('\u{e9}').unwrap() + 1;
        SAID[..at].len()
    }

    fn tells_the_place_only(e: &str) {
        assert!(e.starts_with("A line panicked at "), "{e}");
        assert!(e.contains("caught.rs:"), "{e}");
        assert!(!e.contains("doctor"), "{e}");
    }

    #[test]
    fn a_panic_costs_one_line_and_quotes_nothing() {
        let lines = [false, true, false].map(|bad| {
            run("A line", || match bad {
                true => cut_inside_a_letter(),
                false => 1,
            })
        });
        assert_eq!((&lines[0], &lines[2]), (&Ok(1), &Ok(1)));
        tells_the_place_only(lines[1].as_ref().unwrap_err());
        assert!(!GUARDED.get());
    }

    #[test]
    fn a_step_inside_a_step_stays_quiet_after_it() {
        let outer = run("Outer", || {
            assert!(run("A line", cut_inside_a_letter).is_err());
            GUARDED.get()
        });
        assert_eq!(outer, Ok(true));
    }

    #[tokio::test]
    async fn a_panic_after_an_await_is_caught_too() {
        let e = future("A line", async {
            tokio::task::yield_now().await;
            cut_inside_a_letter()
        })
        .await
        .unwrap_err();
        tells_the_place_only(&e);
        assert_eq!(future("A line", async { 7 }).await, Ok(7));
    }
}
