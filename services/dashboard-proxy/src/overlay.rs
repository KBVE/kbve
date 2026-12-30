//! Argo CD apps and firing alerts joined onto the cluster overview by namespace.

use std::collections::{BTreeMap, BTreeSet};

use kbve_proto::kbve::platform::v1 as wire;
use serde_json::Value;

use crate::cluster::Sample;
use crate::reads::Refused;

/// Prometheus' own firing alerts; `severity="none"` marks Watchdog and InfoInhibitor, which always fire.
pub const FIRING: &str = r#"ALERTS{alertstate="firing",severity!="none"}"#;

pub const APP_FIELDS: &str = "items.metadata.name,items.spec.destination,items.status.health,\
     items.status.sync.status,items.status.sync.revision,items.status.operationState.phase,\
     items.status.operationState.startedAt,items.status.operationState.finishedAt";

pub fn why(r: Refused) -> String {
    match r {
        Refused::Status(_, e) => e,
        Refused::Denied(_) => "refused".into(),
    }
}

/// Unix seconds of an RFC 3339 UTC time as Argo CD writes it (`2026-12-16T06:48:21Z`); 0 when unreadable.
pub fn unix(s: &str) -> i64 {
    let parse = || -> Option<i64> {
        let (date, time) = s.trim_end_matches('Z').split_once('T')?;
        let mut d = date.splitn(3, '-').map(str::parse::<i64>);
        let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
        let time = time.split(['.', '+']).next()?;
        let mut t = time.splitn(3, ':').map(str::parse::<i64>);
        let (h, min, sec) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
        if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
            return None;
        }
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        Some(days * 86_400 + h * 3600 + min * 60 + sec)
    };
    parse().unwrap_or(0)
}

fn text<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    path.iter()
        .try_fold(v, |v, k| v.get(*k))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Each Argo CD app as the overview carries it, keyed by its destination namespace.
pub fn apps_by_namespace(json: &Value) -> BTreeMap<String, Vec<wire::ClusterApp>> {
    let mut m: BTreeMap<String, Vec<wire::ClusterApp>> = BTreeMap::new();
    for a in json["items"].as_array().into_iter().flatten() {
        let ns = text(a, &["spec", "destination", "namespace"]);
        if ns.is_empty() {
            continue;
        }
        let sync = &a["status"]["sync"];
        let revision = match sync["revision"].as_str() {
            Some(r) if !r.is_empty() => r,
            _ => sync["revisions"]
                .as_array()
                .and_then(|r| r.first())
                .and_then(Value::as_str)
                .unwrap_or(""),
        };
        let op = &a["status"]["operationState"];
        let or = |s: &str, d: &str| {
            if s.is_empty() {
                d.to_string()
            } else {
                s.to_string()
            }
        };
        m.entry(ns.to_string()).or_default().push(wire::ClusterApp {
            name: or(text(a, &["metadata", "name"]), "?"),
            health: or(text(a, &["status", "health", "status"]), "Unknown"),
            sync: or(text(sync, &["status"]), "Unknown"),
            revision: revision.to_string(),
            synced_at: unix(text(op, &["finishedAt"])),
            operation: text(op, &["phase"]).to_string(),
            operation_started_at: unix(text(op, &["startedAt"])),
            reconciled_at: unix(text(a, &["status", "reconciledAt"])),
        });
    }
    for apps in m.values_mut() {
        apps.sort_by(|a, b| a.name.cmp(&b.name));
    }
    m
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "critical" => 0,
        "error" => 1,
        "warning" => 2,
        "info" => 3,
        _ => 4,
    }
}

const WORKLOAD_LABELS: [(&str, &str); 5] = [
    ("deployment", "Deployment"),
    ("statefulset", "StatefulSet"),
    ("daemonset", "DaemonSet"),
    ("cronjob", "CronJob"),
    ("job_name", "Job"),
];

/// Firing alerts from `FIRING`'s answer, one per distinct alert, worst first.
pub fn alerts(samples: &[Sample]) -> Vec<wire::ClusterAlert> {
    let label = |s: &Sample, k: &str| s.labels.get(k).cloned().unwrap_or_default();
    let mut out: Vec<wire::ClusterAlert> = samples
        .iter()
        .map(|s| {
            let (workload_kind, workload) = WORKLOAD_LABELS
                .iter()
                .find_map(|(l, kind)| {
                    s.labels
                        .get(*l)
                        .filter(|v| !v.is_empty())
                        .map(|v| (kind.to_string(), v.clone()))
                })
                .unwrap_or_default();
            wire::ClusterAlert {
                name: label(s, "alertname"),
                severity: label(s, "severity"),
                namespace: label(s, "namespace"),
                pod: label(s, "pod"),
                workload_kind,
                workload,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.namespace.cmp(&b.namespace))
            .then_with(|| a.workload.cmp(&b.workload))
            .then_with(|| a.pod.cmp(&b.pod))
    });
    out.dedup();
    out
}

/// Puts each app and alert on its namespace. A namespace with no running pods
/// that an app or alert names is added empty, so a missing app still shows.
/// A read that failed leaves its lists empty and says why.
pub fn join(
    o: &mut wire::ClusterOverview,
    apps: Result<Value, String>,
    firing: Result<Vec<Sample>, String>,
) {
    let mut apps = match apps {
        Ok(v) => apps_by_namespace(&v),
        Err(e) => {
            o.apps_error = Some(e);
            BTreeMap::new()
        }
    };
    let mut by_ns: BTreeMap<String, Vec<wire::ClusterAlert>> = BTreeMap::new();
    match firing {
        Ok(s) => {
            for a in alerts(&s) {
                if a.namespace.is_empty() {
                    o.alerts.push(a);
                } else {
                    by_ns.entry(a.namespace.clone()).or_default().push(a);
                }
            }
        }
        Err(e) => o.alerts_error = Some(e),
    }
    let known: BTreeSet<&String> = o.namespaces.iter().map(|n| &n.name).collect();
    let missing: BTreeSet<String> = apps
        .keys()
        .chain(by_ns.keys())
        .filter(|n| !known.contains(n))
        .cloned()
        .collect();
    o.namespaces
        .extend(missing.into_iter().map(|name| wire::ClusterNamespaceUsage {
            name,
            ..Default::default()
        }));
    o.namespaces.sort_by(|a, b| a.name.cmp(&b.name));
    for n in &mut o.namespaces {
        n.apps = apps.remove(&n.name).unwrap_or_default();
        n.alerts = by_ns.remove(&n.name).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn argo_times_read_as_unix_seconds() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), 0);
        assert_eq!(unix("2026-12-16T06:48:21Z"), 1_797_403_701);
        assert_eq!(unix("2000-02-29T12:00:00.5Z"), 951_825_600);
        assert_eq!(unix(""), 0);
        assert_eq!(unix("yesterday"), 0);
    }

    #[test]
    fn a_multi_source_app_takes_its_first_revision() {
        let m = apps_by_namespace(&json!({"items": [{
            "metadata": {"name": "multi"},
            "spec": {"destination": {"namespace": "kbve"}},
            "status": {"sync": {"status": "Synced", "revisions": ["abc", "def"]}}
        }]}));
        assert_eq!(m["kbve"][0].revision, "abc");
        assert_eq!(m["kbve"][0].health, "Unknown");
    }

    #[test]
    fn alerts_put_the_worst_first_and_name_their_workload() {
        let s = |labels: Value| Sample {
            labels: serde_json::from_value(labels).unwrap(),
            value: 1.0,
        };
        let a = alerts(&[
            s(
                json!({"alertname": "B", "severity": "warning", "namespace": "kbve", "deployment": "web"}),
            ),
            s(
                json!({"alertname": "A", "severity": "critical", "namespace": "kbve", "job_name": "j"}),
            ),
            s(
                json!({"alertname": "A", "severity": "critical", "namespace": "kbve", "job_name": "j", "instance": "x"}),
            ),
        ]);
        assert_eq!(a.len(), 2);
        assert_eq!(
            (a[0].name.as_str(), a[0].workload_kind.as_str()),
            ("A", "Job")
        );
        assert_eq!(
            (a[1].workload_kind.as_str(), a[1].workload.as_str()),
            ("Deployment", "web")
        );
    }
}
