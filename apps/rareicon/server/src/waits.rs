//! Waiting in a test for what a worker answers, however busy the machine is.

use std::time::{Duration, Instant};

/// Only against hanging for ever: a loaded machine took a minute to count the
/// commuters' belt from cold.
const HUNG_AFTER: Duration = Duration::from_secs(600);

/// What `look` finds, looked for until it is there. Panics naming `what` when
/// no worker ever answers.
#[track_caller]
pub(crate) fn answered<T>(what: &str, look: impl FnMut() -> Option<T>) -> T {
    answered_within(HUNG_AFTER, what, look)
}

#[track_caller]
fn answered_within<T>(most: Duration, what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(began.elapsed() < most, "no worker answered: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_answer_is_waited_for() {
    let mut looks = 0;
    let found = answered("the third look", || {
        looks += 1;
        (looks == 3).then_some(looks)
    });
    assert_eq!(found, 3);
}

#[test]
#[should_panic(expected = "no worker answered: a task nobody runs")]
fn a_worker_that_never_answers_fails_the_test() {
    answered_within(
        Duration::from_millis(50),
        "a task nobody runs",
        || None::<()>,
    );
}
