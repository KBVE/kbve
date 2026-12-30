//! Which firing alerts are news to the owner, and the notice they make.
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

/// kbve.clickhouse.v1.FiringAlert, less the fields no rule reads.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FiringAlert {
    pub timestamp: String,
    pub alertname: String,
    pub severity: String,
    pub namespace: String,
    pub pod: String,
    pub service: String,
    pub summary: String,
    pub starts_at: String,
    pub fingerprint: String,
}

/// The AlertFeedStopped rule in kube/vector allows the same silence; Watchdog is sent every 5 minutes.
const FEED_SILENCE_MS: i64 = 15 * 60_000;
/// How long Alertmanager and Vector may take to deliver an alert that just started.
const DELIVERY_MS: i64 = 2 * 60_000;
/// kube-prometheus's own signals, routed to nobody.
const PLUMBING: [&str; 2] = ["Watchdog", "InfoInhibitor"];

/// ClickHouse times are UTC without saying so.
fn millis(t: &str) -> Option<i64> {
    let iso = t.replace(' ', "T");
    chrono::DateTime::parse_from_rfc3339(&iso)
        .or_else(|_| chrono::DateTime::parse_from_rfc3339(&format!("{iso}Z")))
        .ok()
        .map(|d| d.timestamp_millis())
}

/// The alerts firing in `rows`, or None when the feed has gone silent and they prove nothing.
pub fn current(rows: Vec<FiringAlert>, now: i64) -> Option<Vec<FiringAlert>> {
    rows.iter()
        .any(|a| millis(&a.timestamp).is_some_and(|t| t >= now - FEED_SILENCE_MS))
        .then(|| {
            drop_polled_copies(rows)
                .into_iter()
                .filter(|a| !PLUMBING.contains(&a.alertname.as_str()))
                .collect()
        })
}

/// As `packages/dash/src/polledAlerts.ts`; delete both after 2026-12-31 (#467).
fn drop_polled_copies(rows: Vec<FiringAlert>) -> Vec<FiringAlert> {
    let polled = |a: &FiringAlert| a.fingerprint.len() == 64;
    let same = |a: &FiringAlert, b: &FiringAlert| {
        a.alertname == b.alertname
            && a.severity == b.severity
            && a.namespace == b.namespace
            && a.pod == b.pod
            && a.service == b.service
            && a.summary == b.summary
    };
    let last = rows
        .iter()
        .filter(|a| polled(a))
        .map(|a| &a.timestamp)
        .max();
    let mut gone: HashSet<usize> = (0..rows.len())
        .filter(|&i| polled(&rows[i]) && Some(&rows[i].timestamp) < last)
        .collect();
    let mut sent: Vec<&FiringAlert> = rows.iter().filter(|a| !polled(a)).collect();
    sent.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
    for w in sent {
        // A poll dates an alert from pending, so its twin starts no later.
        let twin = (0..rows.len())
            .filter(|i| !gone.contains(i) && polled(&rows[*i]) && same(&rows[*i], w))
            .filter(|&i| rows[i].starts_at <= w.starts_at)
            .max_by(|&a, &b| rows[a].starts_at.cmp(&rows[b].starts_at));
        gone.extend(twin);
    }
    rows.into_iter()
        .enumerate()
        .filter(|(i, _)| !gone.contains(i))
        .map(|(_, a)| a)
        .collect()
}

/// Picks the alerts that started since the last answer. Alertmanager repeats a firing alert with
/// the same fingerprint and `starts_at`; one that ended and fired again has a later `starts_at`.
/// Being absent from an answer proves nothing, so nothing is forgotten.
pub struct NewAlerts {
    began: i64,
    first: bool,
    started: HashMap<String, i64>,
}

impl NewAlerts {
    pub fn since(began: i64) -> Self {
        Self {
            began,
            first: true,
            started: HashMap::new(),
        }
    }

    pub fn next(&mut self, firing: Vec<FiringAlert>) -> Vec<FiringAlert> {
        let floor = if self.first {
            self.began
        } else {
            self.began - DELIVERY_MS
        };
        self.first = false;
        firing
            .into_iter()
            .filter(|a| {
                let Some(at) = millis(&a.starts_at) else {
                    return false;
                };
                let known = self.started.get(&a.fingerprint).copied();
                if known.is_none_or(|k| at > k) {
                    self.started.insert(a.fingerprint.clone(), at);
                }
                at > known.unwrap_or(floor)
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

const NAMES_SHOWN: usize = 4;

fn join(parts: &[&str], by: &str) -> String {
    let said: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    said.join(by)
}

/// One notice however many alerts started; None for none.
pub fn notice_of(started: &[FiringAlert]) -> Option<Notice> {
    if let [a] = started {
        let whom = if a.pod.is_empty() { &a.service } else { &a.pod };
        let place = join(&[&a.namespace, whom], "/");
        return Some(Notice {
            title: format!("{} is firing", a.alertname),
            body: join(&[&a.severity, &place, &a.summary], " · "),
        });
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for a in started {
        match counts.iter_mut().find(|(name, _)| *name == a.alertname) {
            Some((_, n)) => *n += 1,
            None => counts.push((&a.alertname, 1)),
        }
    }
    let names: Vec<String> = counts
        .iter()
        .take(NAMES_SHOWN)
        .map(|(name, n)| match n {
            1 => name.to_string(),
            n => format!("{name} ×{n}"),
        })
        .collect();
    let more = counts.len().saturating_sub(NAMES_SHOWN);
    let rest = match more {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    (!started.is_empty()).then(|| Notice {
        title: format!("{} alerts started firing", started.len()),
        body: names.join(", ") + &rest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEGAN: &str = "2026-12-23 22:00:00.000";

    fn alert(fingerprint: &str, started: &str) -> FiringAlert {
        FiringAlert {
            timestamp: "2026-12-23 22:30:00.000".into(),
            alertname: fingerprint.into(),
            severity: "warning".into(),
            namespace: "kbve".into(),
            pod: String::new(),
            service: String::new(),
            summary: String::new(),
            starts_at: format!("2026-12-23 {started}"),
            fingerprint: fingerprint.into(),
        }
    }
    fn watch() -> NewAlerts {
        NewAlerts::since(millis(BEGAN).unwrap())
    }
    fn prints(alerts: Vec<FiringAlert>) -> Vec<String> {
        alerts.into_iter().map(|a| a.fingerprint).collect()
    }

    #[test]
    fn a_clickhouse_time_is_utc_with_or_without_saying_so() {
        let t = millis("2026-12-23 22:00:00.000");
        assert!(t.is_some());
        assert_eq!(t, millis("2026-12-23T22:00:00Z"));
        assert_eq!(t, millis("2026-12-23T23:00:00+01:00"));
        assert_eq!(millis("soon"), None);
    }

    #[test]
    fn what_was_firing_when_the_watch_began_is_left_out() {
        let mut w = watch();
        for _ in 0..2 {
            let rows = vec![alert("old", "21:00:00.000"), alert("late", "21:59:50.000")];
            assert!(w.next(rows).is_empty());
        }
    }

    #[test]
    fn an_alert_is_named_once_however_often_it_is_repeated() {
        let mut w = watch();
        w.next(vec![]);
        assert_eq!(prints(w.next(vec![alert("a", "22:05:00.000")])), ["a"]);
        let mut again = alert("a", "22:05:00.000");
        again.timestamp = "2026-12-23 22:35:00.000".into();
        assert!(w.next(vec![again]).is_empty());
    }

    #[test]
    fn an_alert_that_fired_again_is_named_even_with_no_answer_in_between() {
        let mut w = watch();
        w.next(vec![alert("a", "21:00:00.000")]);
        assert_eq!(prints(w.next(vec![alert("a", "22:05:00.000")])), ["a"]);
        w.next(vec![]);
        assert_eq!(prints(w.next(vec![alert("a", "22:06:00.000")])), ["a"]);
    }

    #[test]
    fn an_absence_is_not_an_end() {
        let mut w = watch();
        w.next(vec![alert("old", "21:00:00.000")]);
        w.next(vec![alert("a", "22:05:00.000")]);
        w.next(vec![]);
        let rows = vec![alert("old", "21:00:00.000"), alert("a", "22:05:00.000")];
        assert!(w.next(rows).is_empty());
    }

    #[test]
    fn one_from_before_the_watch_is_named_only_when_still_on_its_way() {
        let mut w = watch();
        w.next(vec![]);
        let rows = vec![
            alert("late", "21:59:50.000"),
            alert("unsilenced", "20:00:00.000"),
        ];
        assert_eq!(prints(w.next(rows)), ["late"]);
    }

    #[test]
    fn one_that_started_before_a_late_first_answer_is_named() {
        let rows = vec![alert("old", "21:00:00.000"), alert("a", "22:05:00.000")];
        assert_eq!(prints(watch().next(rows)), ["a"]);
    }

    #[test]
    fn no_alert_makes_no_notice() {
        assert_eq!(notice_of(&[]), None);
    }

    #[test]
    fn one_alert_says_what_it_is_and_where() {
        let mut a = alert("NodeDown", "22:05:00.000");
        a.pod = "web-0".into();
        a.summary = "No answer.".into();
        let n = notice_of(&[a]).unwrap();
        assert_eq!(n.title, "NodeDown is firing");
        assert_eq!(n.body, "warning · kbve/web-0 · No answer.");
    }

    #[test]
    fn many_are_summed_up_as_one() {
        let many: Vec<_> = ["A", "A", "B", "C", "D", "E", "F"]
            .map(|name| alert(name, "22:05:00.000"))
            .into();
        let n = notice_of(&many).unwrap();
        assert_eq!(n.title, "7 alerts started firing");
        assert_eq!(n.body, "A ×2, B, C, D and 2 more");
    }

    const FED: &str = "2026-12-22 22:15:04.972";
    fn row(fingerprint: &str, starts_at: &str) -> FiringAlert {
        FiringAlert {
            timestamp: FED.into(),
            alertname: "KubeJobFailed".into(),
            pod: "ksm".into(),
            starts_at: starts_at.into(),
            ..alert(fingerprint, "")
        }
    }
    fn poll(n: u8, starts_at: &str) -> FiringAlert {
        row(&format!("{}{n}", "a".repeat(63)), starts_at)
    }
    fn kept(rows: Vec<FiringAlert>) -> Vec<String> {
        prints(current(rows, millis(FED).unwrap()).unwrap())
    }

    #[test]
    fn an_alert_both_polled_and_sent_counts_once() {
        let rows = vec![
            poll(1, "2026-12-22 06:14:18.312"),
            row("webhook-late", "2026-12-22 06:29:18.312"),
            poll(2, "2026-11-25 03:01:18.312"),
            row("webhook-early", "2026-11-25 03:16:18.312"),
        ];
        assert_eq!(kept(rows), ["webhook-late", "webhook-early"]);
    }

    #[test]
    fn a_polled_alert_not_sent_is_kept_beside_a_like_one_that_was() {
        let one = poll(1, "2026-12-22 06:14:18.312");
        let mut other = poll(3, "2026-12-22 06:14:18.312");
        other.namespace = "other".into();
        let rows = vec![
            one.clone(),
            poll(2, "2026-11-25 03:01:18.312"),
            row("webhook-early", "2026-11-25 03:16:18.312"),
            other.clone(),
        ];
        assert_eq!(
            kept(rows),
            [&one.fingerprint, "webhook-early", &other.fingerprint]
        );
    }

    #[test]
    fn a_polled_alert_the_latest_poll_missed_is_dropped() {
        let latest = poll(0, "2026-12-22 06:14:18.312");
        let mut missed = poll(1, "2026-12-22 06:14:18.312");
        missed.timestamp = "2026-12-22 22:05:04.943".into();
        assert_eq!(kept(vec![latest.clone(), missed]), [latest.fingerprint]);
    }
}
