//! Frames into zone ticks.

use psx_sim::zone::TICK_HZ;

/// Ticks one frame may owe; the rest of a stall is dropped, as the zone drops it.
const MOST: u32 = 5;

#[derive(Default)]
pub struct Pace {
    /// Of a tick, how much has gone by.
    part: f64,
}

impl Pace {
    /// How many ticks are due once `dt` seconds have gone by.
    pub fn due(&mut self, dt: f64) -> u32 {
        self.part += dt.max(0.0) * f64::from(TICK_HZ);
        let whole = self.part.floor();
        self.part -= whole;
        (whole as u32).min(MOST)
    }

    /// How far between the last tick and the next, 0 to 1.
    pub fn part(&self) -> f32 {
        self.part as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_is_thirty_ticks_at_any_frame_rate() {
        for fps in [24, 60, 144] {
            let mut pace = Pace::default();
            let ticks: u32 = (0..fps * 10).map(|_| pace.due(1.0 / f64::from(fps))).sum();
            assert!(ticks.abs_diff(TICK_HZ * 10) <= 1, "{ticks} at {fps}");
        }
    }

    #[test]
    fn a_stall_is_not_made_up_for() {
        let mut pace = Pace::default();
        assert_eq!(pace.due(4.0), MOST);
        assert!(pace.due(0.0) == 0 && pace.part() < 1.0);
    }
}
