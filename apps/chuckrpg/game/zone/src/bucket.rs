//! A cap on what a socket may send.

use std::time::Instant;

/// Messages a socket may send per second, and at once: an input a tick and a
/// change of clothes now and then.
const PER_SECOND: f32 = 60.0;
const BURST: f32 = 90.0;

#[derive(Clone, Copy, Debug)]
pub struct Bucket {
    tokens: f32,
    at: Instant,
}

impl Bucket {
    pub fn full(now: Instant) -> Self {
        Self {
            tokens: BURST,
            at: now,
        }
    }

    /// Takes one token if there is one.
    pub fn take(&mut self, now: Instant) -> bool {
        let refill = now.saturating_duration_since(self.at).as_secs_f32() * PER_SECOND;
        self.tokens = (self.tokens + refill).min(BURST);
        self.at = now;
        let one = self.tokens >= 1.0;
        self.tokens -= f32::from(u8::from(one));
        one
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_burst_runs_out_and_refills() {
        let t = Instant::now();
        let mut b = Bucket::full(t);
        assert!((0..BURST as usize).all(|_| b.take(t)));
        assert!(!b.take(t));
        assert!(b.take(t + Duration::from_millis(20)));
    }
}
