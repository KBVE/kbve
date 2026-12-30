//! Five-field cron, evaluated in UTC.

use jiff::{Timestamp, tz::TimeZone};

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    minute: u64,
    hour: u64,
    dom: u64,
    month: u64,
    dow: u64,
    dom_any: bool,
    dow_any: bool,
}

fn field(spec: &str, lo: u32, hi: u32) -> Result<u64, String> {
    let mut bits = 0u64;
    for item in spec.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((r, s)) => (
                r,
                s.parse::<u32>()
                    .ok()
                    .filter(|s| *s > 0)
                    .ok_or_else(|| format!("bad step in {item:?}"))?,
            ),
            None => (item, 1),
        };
        let (a, b) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (num(a)?, num(b)?)
        } else {
            let a = num(range)?;
            (a, if item.contains('/') { hi } else { a })
        };
        if a < lo || b > hi || a > b {
            return Err(format!("{item:?} is outside {lo}-{hi}"));
        }
        let mut v = a;
        while v <= b {
            bits |= 1 << v;
            v += step;
        }
    }
    Ok(bits)
}

fn num(s: &str) -> Result<u32, String> {
    s.parse().map_err(|_| format!("{s:?} is not a number"))
}

impl Schedule {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let parts: Vec<&str> = spec.split_whitespace().collect();
        let [mi, h, dom, mo, dow] = parts.as_slice() else {
            return Err("cron needs five fields: minute hour day month weekday".into());
        };
        let mut dow_bits = field(dow, 0, 7)?;
        if dow_bits & (1 << 7) != 0 {
            dow_bits |= 1;
        }
        Ok(Self {
            minute: field(mi, 0, 59)?,
            hour: field(h, 0, 23)?,
            dom: field(dom, 1, 31)?,
            month: field(mo, 1, 12)?,
            dow: dow_bits,
            dom_any: *dom == "*",
            dow_any: *dow == "*",
        })
    }

    /// Day of month and weekday combine with OR when both are restricted, as
    /// in every other cron.
    pub fn matches(&self, t: Timestamp) -> bool {
        let t = TimeZone::UTC.to_datetime(t);
        let has = |bits: u64, v: i8| bits & (1 << v) != 0;
        let dom = has(self.dom, t.day());
        let dow = has(self.dow, t.weekday().to_sunday_zero_offset());
        let day = match (self.dom_any, self.dow_any) {
            (true, true) => true,
            (true, false) => dow,
            (false, true) => dom,
            (false, false) => dom || dow,
        };
        has(self.minute, t.minute())
            && has(self.hour, t.hour())
            && has(self.month, t.month())
            && day
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> Timestamp {
        jiff::civil::date(y, mo, d)
            .at(h, mi, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn daily_at_nine() {
        let s = Schedule::parse("0 9 * * *").unwrap();
        assert!(s.matches(at(2026, 11, 18, 9, 0)));
        assert!(!s.matches(at(2026, 11, 18, 9, 1)));
    }

    #[test]
    fn steps_lists_and_ranges() {
        let s = Schedule::parse("*/15 8-10,20 * * 1-5").unwrap();
        assert!(s.matches(at(2026, 11, 18, 10, 45)));
        assert!(s.matches(at(2026, 11, 18, 20, 0)));
        assert!(!s.matches(at(2026, 11, 18, 11, 0)));
        assert!(!s.matches(at(2026, 11, 22, 9, 0)), "a Sunday");
    }

    #[test]
    fn sunday_is_zero_or_seven_and_day_fields_or() {
        let s = Schedule::parse("0 0 1 * 7").unwrap();
        assert!(s.matches(at(2026, 11, 22, 0, 0)), "a Sunday");
        assert!(s.matches(at(2026, 12, 1, 0, 0)), "the 1st, a Tuesday");
        assert!(!s.matches(at(2026, 12, 2, 0, 0)));
    }

    #[test]
    fn rejects_nonsense() {
        for bad in [
            "* * * *",
            "60 * * * *",
            "*/0 * * * *",
            "5-1 * * * *",
            "a * * * *",
        ] {
            assert!(Schedule::parse(bad).is_err(), "{bad}");
        }
    }
}
