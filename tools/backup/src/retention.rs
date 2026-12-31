//! Which good copies a destination keeps.

use jiff::{Timestamp, ToSpan, tz::TimeZone};
use kbve_proto::kbve::platform::v1::{BackupRetention, BackupRetentionKind};
use std::collections::BTreeSet;

/// A calendar slot: (year, day, week or month within it).
type Bucket = fn(Timestamp) -> (i16, i16);

const ADDITIVE_RECORDS: usize = 7;

/// Indexes into `copies` (newest first) to keep. The newest copy is always kept.
pub fn keep(retention: &BackupRetention, copies: &[Timestamp], now: Timestamp) -> BTreeSet<usize> {
    let mut kept = BTreeSet::new();
    if copies.is_empty() {
        return kept;
    }
    kept.insert(0);
    match retention.kind() {
        BackupRetentionKind::Gfs => {
            let buckets: [(u32, Bucket); 3] = [
                (retention.daily(), |t| {
                    let d = t.to_zoned_datetime(TimeZone::UTC).date();
                    (d.year(), d.day_of_year())
                }),
                (retention.weekly(), |t| {
                    let w = t.to_zoned_datetime(TimeZone::UTC).date().iso_week_date();
                    (w.year(), w.week() as i16)
                }),
                (retention.monthly(), |t| {
                    let d = t.to_zoned_datetime(TimeZone::UTC).date();
                    (d.year(), d.month() as i16)
                }),
            ];
            for (count, bucket) in buckets {
                let mut seen = Vec::new();
                for (i, t) in copies.iter().enumerate() {
                    let b = bucket(*t);
                    if !seen.contains(&b) {
                        if seen.len() == count as usize {
                            break;
                        }
                        seen.push(b);
                        kept.insert(i);
                    }
                }
            }
        }
        // The objects stay; these are only the records of the runs that checked them.
        BackupRetentionKind::Additive => kept.extend(0..copies.len().min(ADDITIVE_RECORDS)),
        BackupRetentionKind::RecoveryWindow => {
            let days = i64::from(retention.recovery_window_days());
            let edge = now
                .checked_sub((days * 24).hours())
                .unwrap_or(Timestamp::MIN);
            // Every copy inside the window, and the newest one older than it, so
            // the window's start can still be restored.
            for (i, t) in copies.iter().enumerate() {
                kept.insert(i);
                if *t < edge {
                    break;
                }
            }
        }
        BackupRetentionKind::Unspecified => {
            kept.extend(0..copies.len());
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn gfs(d: u32, w: u32, m: u32) -> BackupRetention {
        BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(d),
            weekly: Some(w),
            monthly: Some(m),
            recovery_window_days: None,
        }
    }

    fn nightly(from: &str, n: i64) -> Vec<Timestamp> {
        let first = at(from);
        (0..n)
            .map(|i| first.checked_sub((i * 24).hours()).unwrap())
            .collect()
    }

    #[test]
    fn gfs_3_4_3_reaches_back_three_months_in_eight_copies() {
        let copies = nightly("2026-11-26T09:30:00Z", 120);
        let kept = keep(&gfs(3, 4, 3), &copies, at("2026-11-26T10:00:00Z"));
        let days: Vec<_> = kept
            .iter()
            .map(|&i| copies[i].to_string()[..10].to_owned())
            .collect();
        // Three nights, the Sundays closing three earlier weeks, the last
        // nights of October and September.
        assert_eq!(
            days,
            [
                "2026-11-26",
                "2026-11-25",
                "2026-11-24",
                "2026-11-22",
                "2026-11-15",
                "2026-11-08",
                "2026-10-31",
                "2026-09-30"
            ]
        );
    }

    #[test]
    fn gfs_reaches_back_past_the_dailies() {
        let copies = nightly("2026-12-02T09:30:00Z", 60);
        let kept = keep(&gfs(2, 2, 2), &copies, at("2026-12-02T10:00:00Z"));
        let days: Vec<_> = kept.iter().map(|&i| copies[i].to_string()).collect();
        // W49's newest is 12-02, W48's is Sun 11-29; November's newest is 11-30.
        assert_eq!(
            days,
            [
                "2026-12-02T09:30:00Z",
                "2026-12-01T09:30:00Z",
                "2026-11-30T09:30:00Z",
                "2026-11-29T09:30:00Z"
            ]
        );
    }

    #[test]
    fn two_copies_one_day_count_once() {
        let copies = vec![
            at("2026-11-26T20:00:00Z"),
            at("2026-11-26T09:00:00Z"),
            at("2026-11-25T09:00:00Z"),
        ];
        let kept = keep(&gfs(2, 0, 0), &copies, at("2026-11-26T21:00:00Z"));
        assert_eq!(kept.into_iter().collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn recovery_window_keeps_one_copy_past_its_edge() {
        let copies = nightly("2026-11-26T02:00:00Z", 20);
        let rw = BackupRetention {
            kind: BackupRetentionKind::RecoveryWindow as i32,
            recovery_window_days: Some(7),
            ..Default::default()
        };
        let kept = keep(&rw, &copies, at("2026-11-26T03:00:00Z"));
        assert_eq!(kept.len(), 8);
        assert_eq!(
            copies[*kept.last().unwrap()].to_string(),
            "2026-11-19T02:00:00Z"
        );
    }

    #[test]
    fn nothing_kept_from_nothing() {
        assert!(keep(&gfs(3, 1, 1), &[], Timestamp::now()).is_empty());
    }
}
