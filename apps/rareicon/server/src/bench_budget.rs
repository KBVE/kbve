//! The most `rareicon-bench` lets its first client be sent.

/// The cap `BENCH_BYTES_KBPS` asks for, in kilobits a second, if any. One
/// nothing would be measured against is refused.
pub fn cap(asked: Option<&str>, clients: usize) -> Result<Option<f32>, String> {
    let Some(asked) = asked.map(str::trim).filter(|asked| !asked.is_empty()) else {
        return Ok(None);
    };
    match asked.parse::<f32>() {
        Ok(_) if clients == 0 => {
            Err("BENCH_BYTES_KBPS counts what a client is sent: set BENCH_CLIENTS".into())
        }
        Ok(cap) if cap.is_finite() && cap >= 0.0 => Ok(Some(cap)),
        _ => Err(format!("BENCH_BYTES_KBPS is not a rate: {asked}")),
    }
}

/// What a client has been sent.
#[derive(Default)]
pub struct Meter {
    bytes: usize,
    packets: usize,
    /// The largest packet there has been, taken or not.
    pub largest: usize,
}

impl Meter {
    pub fn count(&mut self, packet: usize) {
        self.bytes += packet;
        self.packets += 1;
        self.largest = self.largest.max(packet);
    }

    /// Bytes and packets since the last take.
    pub fn take(&mut self) -> (usize, usize) {
        let taken = (self.bytes, self.packets);
        (self.bytes, self.packets) = (0, 0);
        taken
    }
}

/// Throws away what the warm-up sent, which is no part of the run.
pub fn warmed<'a>(meters: impl IntoIterator<Item = &'a mut Meter>) {
    for meter in meters {
        meter.take();
    }
}

/// Whether `kbps` is past `cap`.
pub fn over(cap: Option<f32>, kbps: f32) -> bool {
    cap.is_some_and(|cap| kbps > cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_cap_passes_any_run() {
        for asked in [None, Some(""), Some(" ")] {
            assert_eq!(cap(asked, 0), Ok(None));
            assert_eq!(cap(asked, 1), Ok(None));
        }
        assert!(!over(None, 0.0));
        assert!(!over(None, f32::MAX));
    }

    #[test]
    fn a_run_fails_only_past_its_cap() {
        let cap = cap(Some(" 1500 "), 1).unwrap();
        assert_eq!(cap, Some(1500.0));
        assert!(!over(cap, 1499.5));
        assert!(!over(cap, 1500.0));
        assert!(over(cap, 1500.5));
    }

    #[test]
    fn a_run_is_not_charged_for_its_warm_up() {
        let mut meters = [Meter::default(), Meter::default()];
        for meter in &mut meters {
            meter.count(9000);
            meter.count(1200);
        }
        warmed(&mut meters);
        for meter in &mut meters {
            meter.count(100);
            assert_eq!(meter.take(), (100, 1));
            assert_eq!(meter.take(), (0, 0));
            assert_eq!(meter.largest, 9000);
        }
    }

    #[test]
    fn a_cap_that_would_measure_nothing_is_refused() {
        assert!(cap(Some("1500"), 0).is_err());
        for asked in ["1.5MB", "NaN", "inf", "-1"] {
            assert!(cap(Some(asked), 1).is_err(), "{asked} was taken");
        }
    }
}
