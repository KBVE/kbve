//! Every target's state on a host, read from its copies on disk, as Prometheus
//! text for the cluster's Pushgateway; the storage dashboard reads it there.

use crate::store;
use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{BackupDestination, BackupOutcome, BackupTarget};
use std::fmt::Write;
use std::path::Path;
use std::time::Duration;

/// The apiserver's service proxy to the Pushgateway; the group is the host,
/// so each push replaces that host's whole state.
pub fn push_path(host: &str) -> String {
    format!(
        "/api/v1/namespaces/monitoring/services/pushgateway:9091/proxy/metrics/job/backup/host/{host}"
    )
}

fn bytes_in(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

pub fn text(
    host: &str,
    pairs: &[(&BackupTarget, &BackupDestination)],
    now: Timestamp,
    expires: Option<i64>,
) -> String {
    let mut out = String::new();
    let mut gauge = |name: &str, help: &str, rows: Vec<(String, f64)>| {
        let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} gauge");
        for (labels, v) in rows {
            let _ = writeln!(out, "{name}{{{labels}}} {v}");
        }
    };
    let mut last_good = Vec::new();
    let mut last_run = Vec::new();
    let mut outcome = Vec::new();
    let mut copies = Vec::new();
    let mut bytes = Vec::new();
    let mut readable = Vec::new();
    for (t, d) in pairs {
        let l = format!(
            "target=\"{}\",runner=\"host\",destination=\"{host}\"",
            t.name
        );
        let dir = Path::new(d.host.as_ref().map_or("", |h| h.path.as_str())).join(&t.name);
        let (list, _) = match store::list(&dir) {
            Ok(x) => {
                readable.push((l.clone(), 1.0));
                x
            }
            Err(_) => {
                readable.push((l.clone(), 0.0));
                continue;
            }
        };
        let good: Vec<&store::Copy> = list
            .iter()
            .filter(|c| c.outcome() == BackupOutcome::Succeeded)
            .collect();
        if let Some(c) = good.first() {
            last_good.push((l.clone(), c.at.as_second() as f64));
        }
        if let Some(c) = list.first() {
            last_run.push((l.clone(), c.at.as_second() as f64));
            let name = c
                .outcome()
                .as_str_name()
                .trim_start_matches("BACKUP_OUTCOME_")
                .to_lowercase();
            outcome.push((format!("{l},outcome=\"{name}\""), 1.0));
        }
        let mut held = list.iter().map(|c| bytes_in(&c.dir)).sum::<u64>();
        let mut count = good.len();
        if super::objects::additive(d) {
            count = count.min(1);
            held += list
                .iter()
                .find(|c| c.made() && c.dir.join(super::objects::INDEX).is_file())
                .and_then(|c| c.record.as_ref())
                .map_or(0, |r| r.bytes);
        }
        copies.push((l.clone(), count as f64));
        bytes.push((l, held as f64));
    }
    gauge(
        "backup_last_success_timestamp_seconds",
        "Start of the newest copy that SUCCEEDED.",
        last_good,
    );
    gauge(
        "backup_last_run_timestamp_seconds",
        "Start of the newest copy, whatever its outcome.",
        last_run,
    );
    gauge(
        "backup_last_outcome",
        "1 for the newest copy's outcome.",
        outcome,
    );
    gauge("backup_copies", "SUCCEEDED copies kept.", copies);
    gauge(
        "backup_bytes",
        "Bytes of every copy kept on the host.",
        bytes,
    );
    gauge(
        "backup_target_readable",
        "0 when the target's directory could not be listed.",
        readable,
    );
    gauge(
        "backup_report_timestamp_seconds",
        "When this host last reported.",
        vec![(format!("destination=\"{host}\""), now.as_second() as f64)],
    );
    gauge(
        "backup_credential_expires_timestamp_seconds",
        "When the host's cluster credential expires; 0 when it never does.",
        vec![(
            format!("destination=\"{host}\""),
            expires.unwrap_or(0) as f64,
        )],
    );
    out
}

/// PUTs Prometheus text to `path` through kubectl's raw API access.
pub fn put(path: &str, body: &str) -> Result<()> {
    let file = std::env::temp_dir().join(format!("backup-report-{}.prom", std::process::id()));
    std::fs::write(&file, body)?;
    let mut cmd = super::kube::kubectl_command();
    cmd.args(["replace", "--raw", path, "-f"]).arg(&file);
    let out = super::kube::run(cmd, Duration::from_secs(30));
    let _ = std::fs::remove_file(&file);
    let out = out?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

pub fn report(host: &str, pairs: &[(&BackupTarget, &BackupDestination)]) -> Result<()> {
    let expires = super::kube::credential_expiry()?;
    put(
        &push_path(host),
        &text(host, pairs, Timestamp::now(), expires),
    )
    .context("push to the Pushgateway")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{BackupDestinationKind, BackupRecord, HostDestination};

    #[test]
    fn reports_the_copies_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let t = BackupTarget {
            name: "game-beta-world".into(),
            ..Default::default()
        };
        let d = BackupDestination {
            kind: BackupDestinationKind::Host as i32,
            host: Some(HostDestination {
                host: "host-a".into(),
                path: dir.path().to_string_lossy().into_owned(),
                ..Default::default()
            }),
            ..Default::default()
        };
        for (stamp, outcome) in [
            ("2026-11-25T094500Z", BackupOutcome::Succeeded),
            ("2026-11-26T094500Z", BackupOutcome::Failed),
        ] {
            let c = dir.path().join("game-beta-world").join(stamp);
            std::fs::create_dir_all(&c).unwrap();
            let mut r = BackupRecord {
                target: "game-beta-world".into(),
                ..Default::default()
            };
            r.set_outcome(outcome);
            std::fs::write(
                c.join(store::MANIFEST),
                kbve_proto::json::to_value(&r).unwrap().to_string(),
            )
            .unwrap();
            std::fs::write(c.join("archive.tar.zst"), vec![0u8; 100]).unwrap();
        }
        let now = "2026-11-26T10:00:00Z".parse().unwrap();
        let never = super::text("host-a", &[(&t, &d)], now, None);
        let text = super::text("host-a", &[(&t, &d)], now, Some(1_805_000_000));
        let expires = "backup_credential_expires_timestamp_seconds{destination=\"host-a\"}";
        assert!(never.contains(&format!("{expires} 0\n")));
        assert!(text.contains(&format!("{expires} 1805000000\n")));
        let l = r#"target="game-beta-world",runner="host",destination="host-a""#;
        assert!(
            text.contains(&format!(
                "backup_last_success_timestamp_seconds{{{l}}} 1795599900"
            )),
            "{text}"
        );
        assert!(text.contains(&format!("backup_last_outcome{{{l},outcome=\"failed\"}} 1")));
        assert!(text.contains(&format!("backup_copies{{{l}}} 1")));
        assert!(text.contains(&format!("backup_target_readable{{{l}}} 1")));
        assert!(
            text.contains("backup_report_timestamp_seconds{destination=\"host-a\"} 1795687200")
        );
        let bytes: u64 = text
            .lines()
            .find(|x| x.starts_with("backup_bytes"))
            .unwrap()
            .rsplit(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(bytes > 200, "{bytes}");
    }
}
