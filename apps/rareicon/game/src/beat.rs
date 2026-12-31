//! The display's beat, as the time a frame advances the game by.
//!
//! A frame is shown on the display's next refresh, but bevy's clock reads the
//! wall clock when the frame starts, and that wanders by a millisecond or two
//! either side. At 120 Hz that is a tenth of a frame: a walker covering three
//! texels a frame is moved two, three or four, and its steps come out uneven
//! however its place is snapped. `requestAnimationFrame` hands the worker the
//! refresh's own timestamp; rounded to whole refreshes, every frame advances
//! the game by exactly the time it is on screen for, on any display.

use std::time::Duration;

/// Refreshes this far off a whole number are a frame that really was late, not
/// a timestamp that wobbled: a stamp can land a millisecond either side, a
/// quarter of a 120 Hz frame between two of them.
const SLACK: f64 = 0.35;

/// The rates displays refresh at. A learned interval this close to one is
/// taken as exactly it, so the game keeps the display's time rather than the
/// average of its wobbles.
const RATES: [f64; 8] = [60.0, 75.0, 90.0, 100.0, 120.0, 144.0, 165.0, 240.0];
const NEAR_A_RATE: f64 = 0.02;

fn settled(interval: f64) -> f64 {
    RATES
        .iter()
        .map(|hz| 1000.0 / hz)
        .find(|exact| (interval / exact - 1.0).abs() <= NEAR_A_RATE)
        .unwrap_or(interval)
}

#[derive(Default)]
pub struct Beat {
    last: Option<f64>,
    /// The refresh interval in milliseconds, learned from the timestamps.
    interval: Option<f64>,
}

impl Beat {
    /// How far the game moves for a frame stamped `now`, in milliseconds
    /// since the page opened; `None` for the first, which has nothing to be
    /// measured from.
    pub fn advance(&mut self, now: f64) -> Option<Duration> {
        let since = now - self.last.replace(now)?;
        if since <= 0.0 {
            return Some(Duration::ZERO);
        }
        let interval = *self.interval.get_or_insert(since);
        let refreshes = since / interval;
        let whole = refreshes.round();
        let held = if whole >= 1.0 && (refreshes - whole).abs() <= SLACK {
            // Learned slowly, so one wobbly stamp does not move it.
            let learned = interval + (since / whole - interval) * 0.1;
            self.interval = Some(learned);
            whole * settled(learned)
        } else {
            // A display that changed rate, or a pause: taken as it came.
            if since < interval {
                self.interval = Some(since);
            }
            since
        };
        Some(Duration::from_secs_f64(held / 1000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(stamps: impl IntoIterator<Item = f64>) -> Vec<f64> {
        let mut beat = Beat::default();
        stamps
            .into_iter()
            .filter_map(|at| beat.advance(at))
            .map(|step| step.as_secs_f64() * 1000.0)
            .collect()
    }

    #[test]
    fn a_wobbling_120hz_stamp_advances_by_whole_refreshes() {
        let period = 1000.0 / 120.0;
        let wobble = [0.0, 0.9, -0.7, 1.1, -1.0, 0.4, -0.3, 0.8];
        let stamps = (0..200).map(|i| i as f64 * period + wobble[i % wobble.len()]);
        let steps = run(stamps);
        for step in &steps[20..] {
            assert!((step - period).abs() < 0.05, "{step} ms against {period}");
        }
    }

    #[test]
    fn a_dropped_frame_is_two_refreshes() {
        let period = 1000.0 / 60.0;
        let mut stamps: Vec<f64> = (0..60).map(|i| i as f64 * period).collect();
        stamps.push(61.0 * period + 0.6);
        let last = *run(stamps).last().unwrap();
        assert!((last - 2.0 * period).abs() < 0.05, "{last}");
    }

    #[test]
    fn a_display_that_speeds_up_is_followed() {
        let slow = 1000.0 / 60.0;
        let fast = 1000.0 / 120.0;
        let mut stamps: Vec<f64> = (0..60).map(|i| i as f64 * slow).collect();
        let from = *stamps.last().unwrap();
        stamps.extend((1..120).map(|i| from + i as f64 * fast));
        let steps = run(stamps);
        for step in &steps[steps.len() - 50..] {
            assert!((step - fast).abs() < 0.05, "{step} ms against {fast}");
        }
    }

    #[test]
    fn a_long_pause_is_taken_as_it_came() {
        let period = 1000.0 / 60.0;
        let mut stamps: Vec<f64> = (0..30).map(|i| i as f64 * period).collect();
        stamps.push(29.0 * period + 3000.0);
        let last = *run(stamps).last().unwrap();
        assert!((last - 3000.0).abs() < 0.5, "{last}");
    }
}
