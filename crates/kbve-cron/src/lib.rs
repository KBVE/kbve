//! Cron as GitLab's own reader, the fugit gem, takes it. UTC unless a zone is given.

mod zone;

use anyhow::{Context, Result, bail};
use jiff::civil::{Date, DateTime, Time, date};
use jiff::{Timestamp, ToSpan, tz::TimeZone};

pub use zone::zone;

/// Which weeks a weekday field entry holds in.
#[derive(Clone, Copy)]
enum Weeks {
    Every,
    /// `#2`, or `#-1` for the last one in the month.
    Nth(i32),
    /// `%2+1`: week number modulo the first, equal to the second.
    Modulo(i32, i32),
}

pub struct Cron {
    minute: u64,
    hour: u64,
    dom: u64,
    /// Bit 1 is the last day of the month, bit 2 the one before it.
    dom_from_end: u64,
    month: u64,
    dow: Vec<(u32, Weeks)>,
    dom_any: bool,
    /// `&` asks for both day fields to match, not either.
    both_days: bool,
}

struct Field {
    lo: i32,
    hi: i32,
    /// The largest number that may be written, when it is above `hi`.
    top: i32,
    names: &'static [&'static str],
}

const MINUTE: Field = Field {
    lo: 0,
    hi: 59,
    top: 59,
    names: &[],
};
const HOUR: Field = Field {
    lo: 0,
    hi: 23,
    top: 24,
    names: &[],
};
const DOM: Field = Field {
    lo: 1,
    hi: 31,
    top: 31,
    names: &[],
};
const MONTH: Field = Field {
    lo: 1,
    hi: 12,
    top: 12,
    names: &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ],
};
const DOW: Field = Field {
    lo: 0,
    hi: 6,
    top: 7,
    names: &["sun", "mon", "tue", "wed", "thu", "fri", "sat"],
};

/// One comma-separated entry: `from-to/step`, each part optional.
struct Entry<'a> {
    from: Option<i32>,
    to: Option<i32>,
    step: Option<i32>,
    rest: &'a str,
}

fn digits(text: &str) -> (&str, &str) {
    text.split_at(text.bytes().take_while(u8::is_ascii_digit).count())
}

impl Field {
    /// A value at the start of `text`, and what follows it.
    fn value<'a>(&self, text: &'a str) -> Result<(i32, &'a str)> {
        if let Some(i) = self.names.iter().position(|n| text.starts_with(n)) {
            return Ok((i as i32 + self.lo, &text[3..]));
        }
        let from_end = self.hi == DOM.hi;
        if from_end && let Some(rest) = text.strip_prefix("last").or(text.strip_prefix('l')) {
            return Ok((-1, rest));
        }
        let (negative, number) = match text.strip_prefix('-') {
            Some(n) if from_end => (true, n),
            _ => (false, text),
        };
        let (number, rest) = digits(number);
        let v: i32 = number.parse().with_context(|| format!("{text:?}"))?;
        if v < self.lo || v > self.top {
            bail!("{text:?} is outside {}-{}", self.lo, self.top);
        }
        Ok((if negative { -v } else { v }, rest))
    }

    fn entry<'a>(&self, text: &'a str) -> Result<Entry<'a>> {
        let mut e = Entry {
            from: None,
            to: None,
            step: None,
            rest: text,
        };
        if text.contains('~') {
            bail!("{text:?} is a random time");
        }
        if let Some(rest) = text.strip_prefix('*') {
            e.rest = rest;
        } else if !text.starts_with('/') {
            let (from, rest) = self.value(text)?;
            (e.from, e.rest) = (Some(from), rest);
            if let Some(rest) = rest.strip_prefix('-') {
                let (to, rest) = self.value(rest)?;
                (e.to, e.rest) = (Some(to), rest);
            }
        }
        if let Some(rest) = e.rest.strip_prefix('/') {
            let (step, rest) = digits(rest);
            (e.step, e.rest) = (Some(step.parse().context("step")?), rest);
        }
        Ok(e)
    }

    /// Every value the field names, or `None` when it does not restrict anything.
    fn values(&self, text: &str) -> Result<Option<Vec<i32>>> {
        let mut out = Vec::new();
        let mut any = false;
        for part in entries(text)? {
            let e = self.entry(part)?;
            if !e.rest.is_empty() {
                bail!("{part:?} is not understood");
            }
            match self.expand(&e).with_context(|| format!("{part:?}"))? {
                Some(values) => out.extend(values),
                None => any = true,
            }
        }
        Ok((!any).then_some(out))
    }

    fn expand(&self, e: &Entry) -> Result<Option<Vec<i32>>> {
        let step = match e.step {
            Some(0) => bail!("step 0"),
            Some(s) => s as usize,
            None => 1,
        };
        let from = match (e.from, e.to, e.step) {
            (Some(v), None, None) => return Ok(Some(vec![v])),
            (from, ..) => from.unwrap_or(self.lo),
        };
        let mut to = e.to.unwrap_or(self.hi);
        if to < 0 && from > 0 {
            to = self.hi;
        }
        if from == self.lo && to == self.hi && step == 1 {
            return Ok(None);
        }
        if from < 0 && to > 0 {
            bail!("a range from the month's end cannot run into its start");
        }
        let (lo, hi) = if from < 0 {
            (-self.hi, -1)
        } else {
            (self.lo, self.hi)
        };
        let mut all = vec![from];
        let mut at = from;
        while at != to {
            at += 1;
            if at > hi {
                at = lo;
                if to > hi {
                    to -= hi + 1;
                }
            }
            all.push(at);
            if all.len() > 100 {
                bail!("not a range");
            }
        }
        Ok(Some(all.into_iter().step_by(step).collect()))
    }
}

fn entries(text: &str) -> Result<Vec<&str>> {
    let parts: Vec<&str> = text.split(',').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        bail!("{text:?} names nothing");
    }
    Ok(parts)
}

fn bits(values: Option<Vec<i32>>) -> u64 {
    values.map_or(u64::MAX, |v| v.iter().fold(0, |b, v| b | 1 << v))
}

/// Empty when no weekday is asked for.
fn weekdays(text: &str) -> Result<Vec<(u32, Weeks)>> {
    let mut out = Vec::new();
    for part in entries(text)? {
        let e = DOW.entry(part)?;
        let single = e.from.filter(|_| e.to.is_none() && e.step.is_none());
        let weeks = if let Some(nth) = e.rest.strip_prefix('#') {
            Weeks::Nth(match nth {
                "l" | "last" => -1,
                n => n
                    .parse()
                    .ok()
                    .filter(|n: &i32| (1..=5).contains(&n.abs()))
                    .with_context(|| format!("{part:?}"))?,
            })
        } else if let Some(modulo) = e.rest.strip_prefix('%') {
            let (every, offset) = modulo.split_once('+').unwrap_or((modulo, "0"));
            let every: i32 = every.parse().with_context(|| format!("{part:?}"))?;
            if every == 0 {
                bail!("{part:?} holds in no week");
            }
            Weeks::Modulo(every, offset.parse().with_context(|| format!("{part:?}"))?)
        } else if e.rest.is_empty() {
            Weeks::Every
        } else {
            bail!("{part:?} is not understood");
        };
        if !matches!(weeks, Weeks::Every) {
            let day = single.with_context(|| format!("{part:?} needs one weekday"))?;
            out.push((day as u32 % 7, weeks));
            continue;
        }
        if e.from.is_none() && e.step.is_none() {
            continue;
        }
        let from = e.from.unwrap_or(0);
        // Unlike the other fields, `1/2` is Monday alone.
        let mut to = e.to.or(e.from).unwrap_or(6);
        if from > to {
            to += 7;
        }
        let step = e.step.unwrap_or(1).max(1) as usize;
        out.extend(
            (from..=to)
                .step_by(step)
                .map(|d| (d as u32 % 7, Weeks::Every)),
        );
    }
    Ok(out)
}

fn nickname(text: &str) -> &str {
    match text {
        "@yearly" | "@annually" => "0 0 1 1 *",
        "@monthly" => "0 0 1 * *",
        "@weekly" => "0 0 * * 0",
        "@daily" | "@midnight" => "0 0 * * *",
        "@noon" => "0 12 * * *",
        "@hourly" => "0 * * * *",
        text => text,
    }
}

impl Cron {
    pub fn parse(text: &str) -> Result<Self> {
        let line = text.trim().to_ascii_lowercase();
        let f: Vec<&str> = nickname(&line).split_whitespace().collect();
        let (mi, h, dom, mo, dow) = match f[..] {
            [mi, h, dom, mo, dow] => (mi, h, dom, mo, dow),
            // Seconds are checked and dropped: a fire is read to the minute.
            [sec, mi, h, dom, mo, dow] => {
                MINUTE.values(sec)?;
                (mi, h, dom, mo, dow)
            }
            _ => bail!("cron {text:?} does not have five fields"),
        };
        let both_days = dom.ends_with('&') || dow.ends_with('&');
        let days = DOM.values(dom.strip_suffix('&').unwrap_or(dom))?;
        let hours = HOUR
            .values(h)?
            .map(|v| v.into_iter().map(|h| h % 24).collect());
        let (from_start, from_end): (Vec<i32>, Vec<i32>) =
            days.iter().flatten().partition(|d| **d > 0);
        let dom_from_end = bits(Some(from_end.iter().map(|d| -d).collect()));
        let dom = bits(Some(from_start));
        let months = MONTH.values(mo)?;
        let month_any = months.is_none();
        let mut month = bits(months);
        if days.is_some() && !month_any && dom_from_end == 0 {
            // As fugit: a named month without any of the days is out, for the weekdays too.
            for (m, length) in (1..).zip([31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]) {
                if dom & ((1 << (length + 1)) - 1) == 0 {
                    month &= !(1 << m);
                }
            }
            if month & 0x1ffe == 0 {
                bail!("cron {text:?} never fires");
            }
        }
        Ok(Self {
            minute: bits(MINUTE.values(mi)?),
            hour: bits(hours),
            dom_any: days.is_none(),
            dom,
            dom_from_end,
            month,
            dow: weekdays(dow.strip_suffix('&').unwrap_or(dow))?,
            both_days,
        })
    }

    fn weekday(&self, d: Date) -> bool {
        let today = d.weekday().to_sunday_zero_offset() as u32;
        let (day, last) = (i32::from(d.day()), i32::from(d.days_in_month()));
        self.dow
            .iter()
            .filter(|(w, _)| *w == today)
            .any(|(_, weeks)| match *weeks {
                Weeks::Every => true,
                Weeks::Nth(n) if n > 0 => (day - 1) / 7 + 1 == n,
                Weeks::Nth(n) => (last - day) / 7 + 1 == -n,
                Weeks::Modulo(every, offset) => {
                    // fugit counts weeks from this Monday.
                    let days = date(2018, 12, 31)
                        .until(d)
                        .map_or(0, |span| span.get_days())
                        .div_euclid(7);
                    days.rem_euclid(every) == offset % every
                }
            })
    }

    fn day(&self, d: Date) -> bool {
        if self.month & (1 << d.month()) == 0 {
            return false;
        }
        let from_end = d.days_in_month() - d.day() + 1;
        let dom = self.dom & (1 << d.day()) != 0 || self.dom_from_end & (1 << from_end) != 0;
        // Vixie cron: with both day fields restricted, either may match.
        match (self.dom_any, self.dow.is_empty()) {
            (true, true) => true,
            (true, false) => self.weekday(d),
            (false, true) => dom,
            (false, false) if self.both_days => dom && self.weekday(d),
            (false, false) => dom || self.weekday(d),
        }
    }

    /// The latest fire time at or before `now`, looking back up to eight years.
    pub fn last_fire(&self, now: Timestamp) -> Option<Timestamp> {
        self.last_fire_in(now, &TimeZone::UTC)
    }

    /// `last_fire`, with the line read in `tz`.
    pub fn last_fire_in(&self, now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
        let start = now.to_zoned_datetime(tz.clone()).datetime();
        let mut date = start.date();
        for back in 0..=(366 * 8) {
            if self.day(date) {
                let top = if back == 0 { start.hour() } else { 23 };
                for h in (0..=top).rev() {
                    if self.hour & (1 << h) == 0 {
                        continue;
                    }
                    let top = if back == 0 && h == start.hour() {
                        start.minute()
                    } else {
                        59
                    };
                    if let Some(m) = (0..=top).rev().find(|m| self.minute & (1 << m) != 0) {
                        let at = DateTime::from_parts(date, Time::constant(h, m, 0, 0));
                        return at.to_zoned_datetime(tz.clone()).ok().map(|z| z.timestamp());
                    }
                }
            }
            date = date.checked_sub(1.day()).ok()?;
        }
        None
    }

    /// The first fire time after `t`, looking ahead up to eight years.
    pub fn next_fire(&self, t: Timestamp) -> Option<Timestamp> {
        let start = t.to_zoned_datetime(TimeZone::UTC).datetime();
        let mut date = start.date();
        for ahead in 0..=(366 * 8) {
            if self.day(date) {
                let first = if ahead == 0 { start.hour() } else { 0 };
                for h in first..=23 {
                    if self.hour & (1 << h) == 0 {
                        continue;
                    }
                    // A fire is at second 0, so the start's own minute has passed.
                    let from = if ahead == 0 && h == start.hour() {
                        start.minute() + 1
                    } else {
                        0
                    };
                    if let Some(m) = (from..=59).find(|m| self.minute & (1 << m) != 0) {
                        let at = DateTime::from_parts(date, Time::constant(h, m, 0, 0));
                        return at
                            .to_zoned_datetime(TimeZone::UTC)
                            .ok()
                            .map(|z| z.timestamp());
                    }
                }
            }
            date = date.checked_add(1.day()).ok()?;
        }
        None
    }

    /// The longest wait between two fires, read over the year after `from`.
    pub fn longest_gap_seconds(&self, from: Timestamp) -> Option<i64> {
        let end = from.as_second() + 366 * 86_400;
        let mut at = self.next_fire(from)?;
        let mut longest = 0;
        // A year of every-minute fires is half a million; the first weeks already show the gap.
        for _ in 0..20_000 {
            let next = self.next_fire(at)?;
            longest = longest.max(next.as_second() - at.as_second());
            at = next;
            if at.as_second() > end {
                break;
            }
        }
        Some(longest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn daily_fires_today_once_past_and_yesterday_before() {
        let c = Cron::parse("30 9 * * *").unwrap();
        assert_eq!(
            c.last_fire(at("2026-11-26T09:30:00Z")),
            Some(at("2026-11-26T09:30:00Z"))
        );
        assert_eq!(
            c.last_fire(at("2026-11-26T12:00:00Z")),
            Some(at("2026-11-26T09:30:00Z"))
        );
        assert_eq!(
            c.last_fire(at("2026-11-26T09:29:59Z")),
            Some(at("2026-11-25T09:30:00Z"))
        );
    }

    #[test]
    fn steps_lists_and_ranges() {
        let c = Cron::parse("*/15 8-10,22 * * *").unwrap();
        assert_eq!(
            c.last_fire(at("2026-11-26T10:59:00Z")),
            Some(at("2026-11-26T10:45:00Z"))
        );
        assert_eq!(
            c.last_fire(at("2026-11-26T21:00:00Z")),
            Some(at("2026-11-26T10:45:00Z"))
        );
        assert_eq!(
            c.last_fire(at("2026-11-27T07:00:00Z")),
            Some(at("2026-11-26T22:45:00Z"))
        );
    }

    #[test]
    fn weekday_and_day_of_month() {
        // 2026-11-26 is a Thursday.
        let sun = Cron::parse("0 3 * * 7").unwrap();
        assert_eq!(
            sun.last_fire(at("2026-11-26T00:00:00Z")),
            Some(at("2026-11-22T03:00:00Z"))
        );
        let either = Cron::parse("0 0 1 * 4").unwrap();
        assert_eq!(
            either.last_fire(at("2026-11-26T01:00:00Z")),
            Some(at("2026-11-26T00:00:00Z"))
        );
        assert_eq!(
            either.last_fire(at("2026-11-25T01:00:00Z")),
            Some(at("2026-11-19T00:00:00Z"))
        );
        let monthly = Cron::parse("0 4 1 * *").unwrap();
        assert_eq!(
            monthly.last_fire(at("2026-11-26T00:00:00Z")),
            Some(at("2026-11-01T04:00:00Z"))
        );
    }

    #[test]
    fn next_fire_is_strictly_after() {
        // 2026-12-06 is a Sunday.
        let c = Cron::parse("0 12 * * 0").unwrap();
        assert_eq!(
            c.next_fire(at("2026-12-06T12:00:00Z")),
            Some(at("2026-12-13T12:00:00Z"))
        );
        assert_eq!(
            c.next_fire(at("2026-12-06T11:59:59Z")),
            Some(at("2026-12-06T12:00:00Z"))
        );
        assert_eq!(
            c.next_fire(at("2026-12-09T03:02:10Z")),
            Some(at("2026-12-13T12:00:00Z"))
        );
        let every = Cron::parse("*/15 * * * *").unwrap();
        assert_eq!(
            every.next_fire(at("2026-11-26T23:59:30Z")),
            Some(at("2026-11-27T00:00:00Z"))
        );
    }

    #[test]
    fn a_zone_moves_the_fire() {
        let c = Cron::parse("30 6 * * *").unwrap();
        let ny = TimeZone::get("America/New_York").unwrap();
        assert_eq!(
            c.last_fire_in(at("2026-12-23T12:00:00Z"), &ny),
            Some(at("2026-12-23T11:30:00Z"))
        );
        assert_eq!(
            c.last_fire_in(at("2026-12-23T11:00:00Z"), &ny),
            Some(at("2026-12-22T11:30:00Z"))
        );
    }

    #[test]
    fn the_longest_gap_is_the_period() {
        let gap = |c: &str| {
            Cron::parse(c)
                .unwrap()
                .longest_gap_seconds(at("2026-01-01T00:00:00Z"))
        };
        assert_eq!(gap("30 9 * * *"), Some(86_400));
        assert_eq!(gap("0 12 * * 0"), Some(7 * 86_400));
        assert_eq!(gap("0 9 * * 1-5"), Some(3 * 86_400), "over a weekend");
        assert_eq!(gap("0 * * * *"), Some(3_600));
    }

    #[test]
    fn leap_day_is_found() {
        let c = Cron::parse("0 0 29 2 *").unwrap();
        assert_eq!(
            c.last_fire(at("2027-06-01T00:00:00Z")),
            Some(at("2024-02-29T00:00:00Z"))
        );
    }

    #[test]
    fn reads_what_gitlab_reads() {
        // Each expected time is fugit 1.14's `previous_time` from the same instant.
        for (cron, want) in [
            ("0 0 * * mon", "2026-12-21T00:00:00Z"),
            ("0 0 * * Mon-Fri", "2026-12-23T00:00:00Z"),
            ("0 0 * * fri-mon", "2026-12-21T00:00:00Z"),
            ("0  0 *\t* *", "2026-12-23T00:00:00Z"),
            (" @daily ", "2026-12-23T00:00:00Z"),
            ("@noon", "2026-12-23T12:00:00Z"),
            ("0 0 1 jan-mar *", "2026-03-01T00:00:00Z"),
            ("0 22-2 * * *", "2026-12-23T02:00:00Z"),
            ("0 24 * * *", "2026-12-23T00:00:00Z"),
            ("0 0 L * *", "2026-11-30T00:00:00Z"),
            ("0 0 -3--2 * *", "2026-11-29T00:00:00Z"),
            ("0 0 * * tue#2", "2026-12-08T00:00:00Z"),
            ("0 0 * * fri#last", "2026-11-27T00:00:00Z"),
            ("0 0 * * sun%2", "2026-12-13T00:00:00Z"),
            ("0 0 * * sun%2+1", "2026-12-20T00:00:00Z"),
            ("0 0 1-7& * mon", "2026-12-07T00:00:00Z"),
            ("30 15 10 * * *", "2026-12-23T10:15:00Z"),
            ("0 0 31 aug,nov mon", "2026-08-31T00:00:00Z"),
        ] {
            let got = Cron::parse(cron).map(|c| c.last_fire(at("2026-12-23T12:30:00Z")));
            assert_eq!(got.unwrap(), Some(at(want)), "{cron}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        for bad in [
            "* * * *",
            "60 * * * *",
            "*/0 * * * *",
            "0 25 * * *",
            "0 0 0 * *",
            "0 0 * * someday",
            "0 0 * * mon-",
            "0 0 * * mon#6",
            "0 0 * * mon%0",
            "0~30 * * * *",
            ", * * * *",
            "@reboot",
            "0 0 30 2 *",
            "",
        ] {
            assert!(Cron::parse(bad).is_err(), "{bad}");
        }
    }
}
