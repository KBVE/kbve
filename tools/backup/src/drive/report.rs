//! A plugged-in drive's copies, from its manifests only, as Prometheus text for the Pushgateway.

use crate::store;
use anyhow::{Context, Result};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    BackupDestinationKind, BackupDrive, BackupDriveCopy, BackupDriveReport, BackupOutcome,
    BackupRunner, BackupTarget,
};
use std::fmt::Write;
use std::path::Path;

/// One Pushgateway group per drive, so a push replaces that drive's state only.
pub fn push_path(drive: &str) -> String {
    format!(
        "/api/v1/namespaces/monitoring/services/pushgateway:9091/proxy/metrics/job/backup/drive/{drive}"
    )
}

/// A host mirror waits for the drive to be plugged in, so it is due a week after its newest copy, not at the row's cron.
const MIRROR_DUE_DAYS: i64 = 7;

/// Each member's newest copy per MEMBER row, and each host's per mirrored HOST row, on
/// `drive`; members or hosts the row names with none included.
pub fn read(
    drive: &BackupDrive,
    root: &Path,
    member: &str,
    targets: &[BackupTarget],
    now: Timestamp,
) -> Result<BackupDriveReport> {
    let (free_bytes, total_bytes) = super::space(root)?;
    let mut copies = Vec::new();
    for t in targets
        .iter()
        .filter(|t| matches!(t.runner(), BackupRunner::Member | BackupRunner::Host))
    {
        let mirror = t.runner() == BackupRunner::Host;
        let cron = t
            .schedule
            .as_ref()
            .and_then(|s| kbve_cron::Cron::parse(&s.cron).ok());
        for d in t.destinations.iter().filter(|d| {
            d.kind() == BackupDestinationKind::Drive
                && d.drive.as_ref().is_some_and(|v| v.drive == drive.name)
        }) {
            let base = root
                .join(d.drive.as_ref().map_or("", |v| v.path.as_str()))
                .join(&t.name);
            let mut members: Vec<String> = t
                .local_files
                .iter()
                .flat_map(|l| l.members.iter().cloned())
                .chain(
                    t.destinations
                        .iter()
                        .filter(|_| t.runner() == BackupRunner::Host)
                        .filter_map(|d| d.host.as_ref().map(|h| h.host.clone())),
                )
                .collect();
            for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
                if e.file_type().is_ok_and(|f| f.is_dir()) {
                    members.push(e.file_name().to_string_lossy().into_owned());
                }
            }
            members.sort();
            members.dedup();
            for m in members {
                let dir = base.join(&m);
                let (list, _) =
                    store::list(&dir).with_context(|| format!("list {}", dir.display()))?;
                let good: Vec<&store::Copy> = list
                    .iter()
                    .filter(|c| c.outcome() == BackupOutcome::Succeeded)
                    .collect();
                let mut c = BackupDriveCopy {
                    target: t.name.clone(),
                    member: m,
                    kept: if crate::host::objects::additive(d) {
                        u32::from(!good.is_empty())
                    } else {
                        u32::try_from(good.len()).unwrap_or(u32::MAX)
                    },
                    due_at: good
                        .first()
                        .and_then(|g| {
                            if mirror {
                                g.at.checked_add(jiff::ToSpan::hours(MIRROR_DUE_DAYS * 24))
                                    .ok()
                            } else {
                                cron.as_ref()?.next_fire(g.at)
                            }
                        })
                        .map(|due| due.to_string()),
                    ..Default::default()
                };
                if let Some(newest) = list.first() {
                    c.at = newest.at.to_string();
                    c.set_outcome(newest.outcome());
                    if let Some(r) = &newest.record {
                        c.bytes = r.bytes;
                        c.sha256.clone_from(&r.sha256);
                    }
                }
                copies.push(c);
            }
        }
    }
    Ok(BackupDriveReport {
        drive: drive.name.clone(),
        id: drive.id.clone(),
        member: member.to_owned(),
        reported_at: now.to_string(),
        free_bytes,
        total_bytes,
        copies,
    })
}

fn seconds(rfc3339: &str) -> Option<f64> {
    rfc3339
        .parse::<Timestamp>()
        .ok()
        .map(|t| t.as_second() as f64)
}

/// Past the first cron fire after the newest good copy, or with no good copy at all.
pub fn overdue(c: &BackupDriveCopy, now: Timestamp) -> bool {
    c.due_at
        .as_deref()
        .and_then(|d| d.parse::<Timestamp>().ok())
        .is_none_or(|due| now > due)
}

/// Prometheus text with no `drive` label: the push's group adds it.
pub fn text(r: &BackupDriveReport) -> String {
    let mut out = String::new();
    let mut gauge = |name: &str, help: &str, rows: Vec<(String, f64)>| {
        let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} gauge");
        for (labels, v) in rows {
            if labels.is_empty() {
                let _ = writeln!(out, "{name} {v}");
            } else {
                let _ = writeln!(out, "{name}{{{labels}}} {v}");
            }
        }
    };
    let mut at = Vec::new();
    let mut outcome = Vec::new();
    let mut bytes = Vec::new();
    let mut kept = Vec::new();
    let mut due = Vec::new();
    let mut info = Vec::new();
    for c in &r.copies {
        let l = format!("target=\"{}\",member=\"{}\"", c.target, c.member);
        kept.push((l.clone(), f64::from(c.kept)));
        if let Some(s) = c.due_at.as_deref().and_then(seconds) {
            due.push((l.clone(), s));
        }
        let Some(s) = seconds(&c.at) else {
            continue;
        };
        at.push((l.clone(), s));
        let name = c
            .outcome()
            .as_str_name()
            .trim_start_matches("BACKUP_OUTCOME_")
            .to_lowercase();
        outcome.push((format!("{l},outcome=\"{name}\""), 1.0));
        bytes.push((l.clone(), c.bytes as f64));
        if !c.sha256.is_empty() {
            info.push((format!("{l},sha256=\"{}\"", c.sha256), 1.0));
        }
    }
    gauge(
        "backup_drive_copy_timestamp_seconds",
        "Start of the newest copy of a target from a member on the drive.",
        at,
    );
    gauge(
        "backup_drive_copy_outcome",
        "1 for the newest copy's outcome.",
        outcome,
    );
    gauge(
        "backup_drive_copy_bytes",
        "The newest copy's archive, as stored.",
        bytes,
    );
    gauge(
        "backup_drive_copies_kept",
        "SUCCEEDED copies of a target from a member on the drive; 0 when the member has none.",
        kept,
    );
    gauge(
        "backup_drive_copy_due_timestamp_seconds",
        "The target's first cron fire after the newest SUCCEEDED copy; past it, overdue.",
        due,
    );
    gauge(
        "backup_drive_copy_info",
        "The newest copy's archive sha256.",
        info,
    );
    gauge(
        "backup_drive_free_bytes",
        "Free on the drive, to the member that reported it.",
        vec![(String::new(), r.free_bytes as f64)],
    );
    gauge(
        "backup_drive_total_bytes",
        "The drive's size.",
        vec![(String::new(), r.total_bytes as f64)],
    );
    gauge(
        "backup_drive_report_timestamp_seconds",
        "When the drive was last reported, and by which member: where it was last seen.",
        vec![(
            format!("member=\"{}\"", r.member),
            seconds(&r.reported_at).unwrap_or(0.0),
        )],
    );
    out
}

pub fn push(r: &BackupDriveReport) -> Result<()> {
    crate::host::report::put(&push_path(&r.drive), &text(r)).context("push to the Pushgateway")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{
        BackupDestination, BackupRecord, BackupSchedule, BackupSourceKind, DriveDestination,
        LocalFilesSource,
    };

    fn row() -> BackupTarget {
        let mut t = BackupTarget {
            name: "member-secrets".into(),
            schedule: Some(BackupSchedule {
                cron: "0 12 * * 0".into(),
                ..Default::default()
            }),
            destinations: vec![BackupDestination {
                kind: BackupDestinationKind::Drive as i32,
                drive: Some(DriveDestination {
                    drive: "usb-drive-1".into(),
                    path: "backup".into(),
                }),
                ..Default::default()
            }],
            local_files: Some(LocalFilesSource {
                members: vec!["host-b".into(), "host-d".into()],
                ..Default::default()
            }),
            ..Default::default()
        };
        t.set_runner(BackupRunner::Member);
        t.set_source_kind(BackupSourceKind::LocalFiles);
        t
    }

    fn put(root: &Path, member: &str, stamp: &str, outcome: BackupOutcome) {
        let dir = root.join("backup/member-secrets").join(member).join(stamp);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = BackupRecord {
            manifest_version: 1,
            target: "member-secrets".into(),
            bytes: 13831,
            sha256: "ab".repeat(32),
            ..Default::default()
        };
        r.set_outcome(outcome);
        std::fs::write(
            dir.join(store::MANIFEST),
            kbve_proto::json::to_value(&r).unwrap().to_string(),
        )
        .unwrap();
    }

    #[test]
    fn reports_each_members_newest_copy_and_when_it_falls_due() {
        let root = tempfile::tempdir().unwrap();
        put(
            root.path(),
            "host-b",
            "2026-12-06T120500Z",
            BackupOutcome::Succeeded,
        );
        put(
            root.path(),
            "host-b",
            "2026-12-09T030210Z",
            BackupOutcome::Succeeded,
        );
        put(
            root.path(),
            "host-c",
            "2026-12-01T090000Z",
            BackupOutcome::Failed,
        );
        let drive = BackupDrive {
            name: "usb-drive-1".into(),
            id: "0".repeat(32),
            ..Default::default()
        };
        let now: Timestamp = "2026-12-09T08:00:00Z".parse().unwrap();
        let r = read(&drive, root.path(), "host-d", &[row()], now).unwrap();
        assert!(r.total_bytes > 0 && r.free_bytes <= r.total_bytes);
        let by = |m: &str| r.copies.iter().find(|c| c.member == m).unwrap();
        assert_eq!(
            r.copies.len(),
            3,
            "host-d and host-b from the row, host-c from the drive"
        );

        let host_b = by("host-b");
        assert_eq!(host_b.at, "2026-12-09T03:02:10Z");
        assert_eq!(host_b.kept, 2);
        assert_eq!(host_b.bytes, 13831);
        assert_eq!(host_b.due_at.as_deref(), Some("2026-12-13T12:00:00Z"));
        assert!(!overdue(host_b, now));
        assert!(overdue(host_b, "2026-12-13T12:00:01Z".parse().unwrap()));

        let host_d = by("host-d");
        assert!(host_d.at.is_empty() && host_d.kept == 0 && host_d.due_at.is_none());
        assert!(overdue(host_d, now), "never sealed");

        let host_c = by("host-c");
        assert_eq!(host_c.outcome(), BackupOutcome::Failed);
        assert!(
            host_c.due_at.is_none() && overdue(host_c, now),
            "no good copy"
        );

        let text = text(&r);
        let l = r#"target="member-secrets",member="host-b""#;
        assert!(
            text.contains(&format!(
                "backup_drive_copy_timestamp_seconds{{{l}}} 1796785330"
            )),
            "{text}"
        );
        assert!(text.contains(&format!("backup_drive_copies_kept{{{l}}} 2")));
        assert!(text.contains(&format!(
            "backup_drive_copy_due_timestamp_seconds{{{l}}} 1797163200"
        )));
        assert!(text.contains(&format!(
            "backup_drive_copy_outcome{{{l},outcome=\"succeeded\"}} 1"
        )));
        assert!(
            text.contains(r#"backup_drive_copies_kept{target="member-secrets",member="host-d"} 0"#)
        );
        assert!(!text.contains(
            r#"backup_drive_copy_timestamp_seconds{target="member-secrets",member="host-d"}"#
        ));
        assert!(
            text.contains(r#"backup_drive_report_timestamp_seconds{member="host-d"} 1796803200"#)
        );
        assert!(
            !text.contains("drive="),
            "the push's group carries the drive"
        );
    }

    #[test]
    fn other_drives_and_host_rows_are_left_out() {
        let root = tempfile::tempdir().unwrap();
        let drive = BackupDrive {
            name: "usb-drive-2".into(),
            ..Default::default()
        };
        let mut host = row();
        host.set_runner(BackupRunner::Host);
        let r = read(
            &drive,
            root.path(),
            "host-d",
            &[row(), host],
            Timestamp::now(),
        )
        .unwrap();
        assert!(r.copies.is_empty());
    }
}
