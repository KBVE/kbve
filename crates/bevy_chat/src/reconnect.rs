//! Reconnect scheduling rules shared by the transports.
//!
//! The WASM client drives reconnection from `web_sys` timers, which cannot run
//! under `cargo test` on the host. Keeping the decisions here — rather than
//! inline in the timer plumbing — means the generation rule and the delay
//! conversion are covered by the normal test suite on every target.

/// Whether a closed socket should be reopened.
///
/// A reconnect is wanted only when the feature is enabled *and* the socket that
/// closed is the one the client still considers current. Both `connect` and
/// `disconnect` bump the client's generation counter, so a timer left over from
/// a superseded socket shows up here as `current != generation`.
pub(crate) fn should_reconnect(delay_secs: u64, current: u64, generation: u64) -> bool {
    delay_secs != 0 && current == generation
}

/// Convert `reconnect_delay_secs` to the milliseconds `setTimeout` takes.
///
/// Saturating and clamped: a large config value must not overflow the `i32`
/// parameter and wrap into a negative timeout, which fires immediately and
/// turns the retry into a hot loop.
pub(crate) fn reconnect_delay_ms(delay_secs: u64) -> i32 {
    delay_secs.saturating_mul(1000).min(i32::MAX as u64) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_delay_disables_reconnect() {
        assert!(!should_reconnect(0, 7, 7));
        assert!(should_reconnect(1, 7, 7));
    }

    /// A timer scheduled for a socket the client has already replaced or closed
    /// must expire quietly — otherwise `disconnect` is defeated by the
    /// `onclose` it triggers, and a second `connect` leaves two reconnect
    /// chains racing on one client.
    #[test]
    fn stale_generation_does_not_reconnect() {
        assert!(should_reconnect(5, 3, 3));
        assert!(!should_reconnect(5, 4, 3), "superseded socket");
        assert!(!should_reconnect(5, 3, 4), "timer from a future generation");
    }

    #[test]
    fn delay_converts_to_millis_without_overflowing() {
        assert_eq!(reconnect_delay_ms(0), 0);
        assert_eq!(reconnect_delay_ms(5), 5_000);
        assert_eq!(reconnect_delay_ms(u64::MAX), i32::MAX);
        assert!(
            reconnect_delay_ms(u64::MAX) > 0,
            "a wrapped negative timeout would fire immediately and hot-loop"
        );
    }
}
