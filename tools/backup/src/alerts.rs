//! One overdue alert per copy each row promises, as a PrometheusRule, so no row is left unwatched.

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{BackupDestinationKind, BackupRunner, BackupTarget};
use std::fmt::Write;

/// How far back a report counts. The Pushgateway forgets everything when it restarts;
/// Prometheus keeps 10 days.
const LOOKBACK_DAYS: i64 = 9;
const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;

/// Half a period on top of the period, and never more than a day.
fn limit_seconds(cron: &str) -> Result<i64> {
    let from: Timestamp = "2026-01-01T00:00:00Z".parse()?;
    let period = kbve_cron::Cron::parse(cron)?
        .longest_gap_seconds(from)
        .with_context(|| format!("{cron:?} never fires"))?;
    let limit = period + (period / 2).clamp(HOUR, DAY);
    if limit >= LOOKBACK_DAYS * DAY {
        bail!(
            "{cron:?} may go {} days, past the {LOOKBACK_DAYS} days of reports an alert can read",
            limit / DAY
        );
    }
    Ok(limit)
}

/// A good copy's start time over the lookback, and the labels that say whose copy it is.
struct Watch {
    series: String,
    labels: Vec<(&'static str, String)>,
    place: String,
}

fn watches(t: &BackupTarget) -> Result<Vec<Watch>> {
    let name = &t.name;
    let range = format!("{LOOKBACK_DAYS}d");
    let mut out = Vec::new();
    match t.runner() {
        BackupRunner::CnpgBarman => {
            let p = t.postgres.as_ref().context("no postgres source")?;
            out.push(Watch {
                series: format!(
                    "barman_cloud_cloudnative_pg_io_last_available_backup_timestamp{{namespace=\"{}\",pod=~\"{}-[0-9]+\"}}[{range}]",
                    p.namespace, p.cluster
                ),
                labels: vec![("destination", "object-store".into())],
                place: "the object store".into(),
            });
        }
        BackupRunner::Host => {
            for h in t.destinations.iter().filter_map(|d| d.host.as_ref()) {
                out.push(Watch {
                    series: format!(
                        "backup_last_success_timestamp_seconds{{target=\"{name}\",destination=\"{}\"}}[{range}]",
                        h.host
                    ),
                    labels: vec![("destination", h.host.clone())],
                    place: h.host.clone(),
                });
            }
        }
        BackupRunner::Member => {
            let members = t.local_files.iter().flat_map(|l| &l.members);
            for m in members {
                for d in t
                    .destinations
                    .iter()
                    .filter(|d| d.kind() == BackupDestinationKind::Drive)
                    .filter_map(|d| d.drive.as_ref())
                {
                    let l = format!("target=\"{name}\",member=\"{m}\",drive=\"{}\"", d.drive);
                    out.push(Watch {
                        // The timestamp is the newest copy's whatever its outcome.
                        series: format!(
                            "(backup_drive_copy_timestamp_seconds{{{l}}} and on() backup_drive_copy_outcome{{{l},outcome=\"succeeded\"}})[{range}:15m]"
                        ),
                        labels: vec![("destination", d.drive.clone()), ("member", m.clone())],
                        place: format!("{} from {m}", d.drive),
                    });
                }
            }
        }
        other => bail!("no alert is known for {}", other.as_str_name()),
    }
    if out.is_empty() {
        bail!("no destination an alert can watch");
    }
    Ok(out)
}

pub fn yaml(targets: &[BackupTarget]) -> Result<String> {
    let mut out = String::from(
        "# Generated from the backup rows by `cargo run -p backup -- alerts`; do not edit.\n\
         apiVersion: monitoring.coreos.com/v1\nkind: PrometheusRule\nmetadata:\n    name: backup-targets\n    namespace: monitoring\n    labels:\n        release: monitoring\n        app.kubernetes.io/part-of: backup\n        kbve.com/managed-by: argocd\n\
         spec:\n    groups:\n        - name: backup-targets.overdue\n          interval: 5m\n          rules:\n",
    );
    for t in targets {
        let cron = t.schedule.as_ref().map_or("", |s| s.cron.as_str());
        let limit = limit_seconds(cron).with_context(|| t.name.clone())?;
        for w in watches(t).with_context(|| t.name.clone())? {
            let _ = write!(
                out,
                "              - alert: BackupTargetOverdue\n                annotations:\n                    summary: 'Backup {name} has no good copy on {place} within {hours}h'\n                    description: |\n                        {name} is due on the cron {cron} (UTC). Its newest good copy on\n                        {place} is older than {hours}h, or there has never been one.\n                    last_good_copy: '{{{{ with query `max(max_over_time({series}))` }}}}{{{{ . | first | value | humanizeTimestamp }}}}{{{{ else }}}}none reported in the last {LOOKBACK_DAYS} days{{{{ end }}}}'\n                expr: |\n                    time() - max(max_over_time({series})) > {limit}\n                    or\n                    max(absent_over_time({series}))\n                for: 1h\n                labels:\n                    severity: warning\n                    target: {name}\n",
                name = t.name,
                place = w.place,
                hours = limit / HOUR,
                series = w.series,
            );
            for (k, v) in &w.labels {
                let _ = writeln!(out, "                    {k}: {v}");
            }
        }
    }
    out.push_str(CREDENTIAL);
    Ok(out)
}

/// A credential that never expires reports 0, so it fires too: install-host replaces it.
const CREDENTIAL: &str = r#"        - name: backup-targets.credential
          interval: 5m
          rules:
              - alert: BackupCredentialExpiring
                annotations:
                    summary: 'The backup credential on {{ $labels.destination }} needs replacing'
                    description: |
                        The cluster credential the host backups use expires within 14 days, or
                        never expires. The owner runs moon run backup:install-host.
                    expires: '{{ with query (printf `max(last_over_time(backup_credential_expires_timestamp_seconds{destination="%s"}[9d]))` $labels.destination) }}{{ $at := . | first | value }}{{ if eq $at 0.0 }}never{{ else }}{{ humanizeTimestamp $at }}{{ end }}{{ end }}'
                expr: |
                    max by (destination) (last_over_time(backup_credential_expires_timestamp_seconds[9d])) - time() < 1209600
                for: 1h
                labels:
                    severity: warning
                    target: backup-credential
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_the_period_and_some_slack() {
        assert_eq!(limit_seconds("30 9 * * *").unwrap(), 36 * HOUR);
        assert_eq!(limit_seconds("0 12 * * 0").unwrap(), 8 * DAY);
        assert_eq!(limit_seconds("0 * * * *").unwrap(), 2 * HOUR);
    }

    #[test]
    fn a_period_past_the_lookback_is_refused() {
        let e = limit_seconds("0 4 1 * *").unwrap_err().to_string();
        assert!(e.contains("past the 9 days"), "{e}");
    }
}
