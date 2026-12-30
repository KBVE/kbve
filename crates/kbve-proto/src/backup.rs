//! Rules a `kbve.platform.v1` backup row must hold beyond its types.
//! proto-zod's `backupTargetProblems` applies the same rules in the same order
//! with the same words; `tests/fixtures/backup_cases.json` holds both to that.

use crate::kbve::platform::v1::{
    BackupDestination, BackupDestinationKind, BackupDurability, BackupEncryptionMode,
    BackupRetentionKind, BackupRunner, BackupSourceKind, BackupTarget, CredentialKind,
    CredentialRef, ObjectStoreProvider, PgDumpFormat, PostgresBackupMethod,
};

const REFUSED_VERBS: &[&str] = &["escalate", "bind", "impersonate"];

fn kinds(out: &mut Vec<String>, at: &str, kind: &str, want: Option<&str>, set: &[(&str, bool)]) {
    if want.is_none() {
        out.push(format!("{at}: kind is unspecified"));
    }
    for (field, present) in set {
        if *present && Some(*field) != want {
            out.push(format!("{at}: {field} is set but the kind is {kind}"));
        }
        if !*present && Some(*field) == want {
            out.push(format!("{at}: kind {kind} has no {field}"));
        }
    }
}

fn name_ok(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=63).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn cron_ok(cron: &str) -> bool {
    let parts: Vec<&str> = cron.split(' ').collect();
    parts.len() == 5
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|c| (b'!'..=b'~').contains(&c)))
}

fn climbs(path: &str) -> bool {
    path.split('/').any(|s| s == "..")
}

fn paths(out: &mut Vec<String>, at: &str, list: &[String], absolute: bool) {
    for (i, p) in list.iter().enumerate() {
        if absolute && !p.starts_with('/') {
            out.push(format!("{at}[{i}] is not absolute"));
        }
        if climbs(p) {
            out.push(format!("{at}[{i}] climbs with .."));
        }
    }
}

fn relative(out: &mut Vec<String>, at: &str, list: &[String]) {
    for (i, p) in list.iter().enumerate() {
        if p.is_empty() || p.starts_with('/') {
            out.push(format!("{at}[{i}] is not relative"));
        }
        if p.contains('\\') {
            out.push(format!("{at}[{i}] uses \\ rather than /"));
        }
        if climbs(p) {
            out.push(format!("{at}[{i}] climbs with .."));
        }
    }
}

fn destination(out: &mut Vec<String>, at: &str, d: &BackupDestination) {
    let kind = d.kind();
    kinds(
        out,
        at,
        kind.as_str_name(),
        match kind {
            BackupDestinationKind::Host => Some("host"),
            BackupDestinationKind::ObjectStore => Some("object_store"),
            BackupDestinationKind::Drive => Some("drive"),
            BackupDestinationKind::Unspecified => None,
        },
        &[
            ("host", d.host.is_some()),
            ("object_store", d.object_store.is_some()),
            ("drive", d.drive.is_some()),
        ],
    );
    if let Some(v) = &d.drive {
        if !name_ok(&v.drive) {
            out.push(format!("{at}.drive.drive is not a drive name"));
        }
        relative(
            out,
            &format!("{at}.drive.path"),
            std::slice::from_ref(&v.path),
        );
    }
    if let Some(h) = &d.host {
        if !h.path.starts_with('/') {
            out.push(format!("{at}.host.path is not absolute"));
        }
        if climbs(&h.path) {
            out.push(format!("{at}.host.path climbs with .."));
        }
    }
    if let Some(s) = &d.object_store {
        if s.provider() == ObjectStoreProvider::Unspecified {
            out.push(format!("{at}.object_store.provider is unspecified"));
        }
        if s.bucket.is_empty() {
            out.push(format!("{at}.object_store.bucket is empty"));
        }
        if s.provider() == ObjectStoreProvider::S3Compatible && s.endpoint_url.is_none() {
            out.push(format!(
                "{at}.object_store: S3_COMPATIBLE needs endpoint_url"
            ));
        }
    }
    match &d.retention {
        None => out.push(format!("{at}: no retention")),
        Some(r) => {
            let counts = [r.daily, r.weekly, r.monthly];
            match r.kind() {
                BackupRetentionKind::Gfs => {
                    if counts.iter().flatten().all(|&c| c == 0) {
                        out.push(format!("{at}.retention: GFS keeps nothing"));
                    }
                    if r.recovery_window_days.is_some() {
                        out.push(format!("{at}.retention: GFS has recovery_window_days"));
                    }
                }
                BackupRetentionKind::RecoveryWindow => {
                    if r.recovery_window_days.unwrap_or(0) == 0 {
                        out.push(format!("{at}.retention: no recovery_window_days"));
                    }
                    if counts.iter().any(Option::is_some) {
                        out.push(format!("{at}.retention: RECOVERY_WINDOW has GFS counts"));
                    }
                }
                BackupRetentionKind::Additive => {
                    if counts.iter().any(Option::is_some) || r.recovery_window_days.is_some() {
                        out.push(format!(
                            "{at}.retention: ADDITIVE removes nothing, so takes no counts or window"
                        ));
                    }
                }
                BackupRetentionKind::Unspecified => {
                    out.push(format!("{at}.retention: kind is unspecified"))
                }
            }
        }
    }
    if let Some(c) = &d.compression
        && c.algorithm() == crate::kbve::platform::v1::BackupCompressionAlgorithm::Unspecified
    {
        out.push(format!("{at}.compression.algorithm is unspecified"));
    }
    if let Some(e) = &d.encryption {
        match e.mode() {
            BackupEncryptionMode::Unspecified => {
                out.push(format!("{at}.encryption.mode is unspecified"))
            }
            BackupEncryptionMode::Age => {
                if e.key_id.is_none() {
                    out.push(format!("{at}.encryption: AGE needs key_id"));
                }
                if e.decrypt_identity.is_none() {
                    out.push(format!("{at}.encryption: AGE needs decrypt_identity"));
                }
            }
            BackupEncryptionMode::SseKms | BackupEncryptionMode::SseStore => {
                if e.mode() == BackupEncryptionMode::SseKms && e.key_id.is_none() {
                    out.push(format!("{at}.encryption: SSE_KMS needs key_id"));
                }
                if kind != BackupDestinationKind::ObjectStore {
                    out.push(format!("{at}.encryption: SSE is for object stores"));
                }
            }
            BackupEncryptionMode::SevenzipAes => {
                if e.key_id.is_some() || e.decrypt_identity.is_some() {
                    out.push(format!(
                        "{at}.encryption: SEVENZIP_AES takes a typed passphrase, no key_id or decrypt_identity"
                    ));
                }
                if kind == BackupDestinationKind::ObjectStore {
                    out.push(format!(
                        "{at}.encryption: SEVENZIP_AES is not for object stores"
                    ));
                }
            }
            BackupEncryptionMode::None => {}
        }
    }
}

fn credential(out: &mut Vec<String>, at: &str, c: &CredentialRef) {
    let kind = c.kind();
    kinds(
        out,
        at,
        kind.as_str_name(),
        match kind {
            CredentialKind::Secret => Some("secret"),
            CredentialKind::CiVariable => Some("ci_variable"),
            CredentialKind::Unspecified => None,
        },
        &[
            ("secret", c.secret.is_some()),
            ("ci_variable", c.ci_variable.is_some()),
        ],
    );
    if let Some(s) = &c.secret
        && (s.namespace.is_empty() || s.name.is_empty() || s.key.is_empty())
    {
        out.push(format!("{at}.secret has an empty namespace, name or key"));
    }
    if let Some(v) = &c.ci_variable {
        if v.name.is_empty() {
            out.push(format!("{at}.ci_variable.name is empty"));
        }
        if !v.protected {
            out.push(format!("{at}.ci_variable is not protected"));
        }
    }
}

/// Everything wrong with `target`; empty when it holds.
pub fn problems(target: &BackupTarget) -> Vec<String> {
    let mut out = Vec::new();
    let out = &mut out;

    if target.name.is_empty() {
        out.push("name is empty".into());
    } else if !name_ok(&target.name) {
        out.push("name is not 1-63 of [a-z0-9-] starting with [a-z0-9]".into());
    }
    if target.durability() == BackupDurability::Unspecified {
        out.push("durability is unspecified".into());
    }
    let runner = target.runner();
    if runner == BackupRunner::Unspecified {
        out.push("runner is unspecified".into());
    }
    match &target.schedule {
        None => out.push("no schedule".into()),
        Some(s) => {
            if !cron_ok(&s.cron) {
                out.push("schedule.cron is not five ASCII fields".into());
            }
            if s.max_lag_seconds.is_some() && !s.continuous {
                out.push("schedule.max_lag_seconds needs continuous".into());
            }
        }
    }

    let source_kind = target.source_kind();
    kinds(
        out,
        "source",
        source_kind.as_str_name(),
        match source_kind {
            BackupSourceKind::PodExec => Some("pod_exec"),
            BackupSourceKind::LonghornClone => Some("longhorn_clone"),
            BackupSourceKind::Postgres => Some("postgres"),
            BackupSourceKind::LocalFiles => Some("local_files"),
            BackupSourceKind::Unspecified => None,
        },
        &[
            ("pod_exec", target.pod_exec.is_some()),
            ("longhorn_clone", target.longhorn_clone.is_some()),
            ("postgres", target.postgres.is_some()),
            ("local_files", target.local_files.is_some()),
        ],
    );
    if let Some(l) = &target.local_files {
        if l.paths.is_empty() && l.optional_paths.is_empty() {
            out.push("local_files has no paths".into());
        }
        relative(out, "local_files.paths", &l.paths);
        relative(out, "local_files.optional_paths", &l.optional_paths);
        relative(out, "local_files.exclude", &l.exclude);
        relative(out, "local_files.member_only", &l.member_only);
        for (i, m) in l.member_only.iter().enumerate() {
            let m = m.trim_end_matches('/');
            let under = l.paths.iter().chain(&l.optional_paths).any(|p| {
                let p = p.trim_end_matches('/');
                m == p || m.strip_prefix(p).is_some_and(|r| r.starts_with('/'))
            });
            if !under {
                out.push(format!(
                    "local_files.member_only[{i}] is not under paths or optional_paths"
                ));
            }
        }
        if l.members.is_empty() {
            out.push("local_files.members is empty".into());
        }
        for (i, m) in l.members.iter().enumerate() {
            if !name_ok(m) {
                out.push(format!("local_files.members[{i}] is not an inventory name"));
            }
        }
    }
    if let Some(p) = &target.pod_exec {
        if p.selector.is_empty() {
            out.push("pod_exec.selector is empty".into());
        }
        if p.container.is_empty() {
            out.push("pod_exec.container is empty".into());
        }
        if p.paths.is_empty() {
            out.push("pod_exec.paths is empty".into());
        }
        paths(out, "pod_exec.paths", &p.paths, true);
        paths(out, "pod_exec.exclude", &p.exclude, false);
        for (side, hooks) in [("pre", &p.pre), ("post", &p.post)] {
            for (i, h) in hooks.iter().enumerate() {
                if h.argv.is_empty() {
                    out.push(format!("pod_exec.{side}[{i}].argv is empty"));
                }
            }
        }
    }
    if let Some(l) = &target.longhorn_clone {
        if l.pvc.is_empty() {
            out.push("longhorn_clone.pvc is empty".into());
        }
        paths(out, "longhorn_clone.paths", &l.paths, false);
        paths(out, "longhorn_clone.exclude", &l.exclude, false);
    }
    if let Some(p) = &target.postgres {
        if p.cluster.is_empty() {
            out.push("postgres.cluster is empty".into());
        }
        let dump_fields = p.dump_format() != PgDumpFormat::Unspecified
            || !p.databases.is_empty()
            || p.globals
            || p.login.is_some();
        match p.method() {
            PostgresBackupMethod::Unspecified => out.push("postgres.method is unspecified".into()),
            PostgresBackupMethod::BarmanCloud => {
                if dump_fields {
                    out.push(
                        "postgres: dump_format, databases, globals and login are for PG_DUMP"
                            .into(),
                    );
                }
            }
            PostgresBackupMethod::PgDump => {
                if p.server_name.is_some() || p.wal_compression.is_some() {
                    out.push(
                        "postgres: server_name and wal_compression are for BARMAN_CLOUD".into(),
                    );
                }
                if p.dump_format() == PgDumpFormat::Unspecified {
                    out.push("postgres.dump_format is unspecified".into());
                }
            }
        }
    }

    if let Some(a) = &target.access {
        for r in &a.rules {
            let ns = &r.namespace;
            if ns.is_empty() {
                out.push("access rule: namespace is empty".into());
            }
            let all = r
                .api_groups
                .iter()
                .chain(&r.resources)
                .chain(&r.verbs)
                .chain(&r.resource_names);
            if all.into_iter().any(|v| v == "*") {
                out.push(format!("access rule in {ns}: * is refused"));
            }
            for v in &r.verbs {
                if REFUSED_VERBS.contains(&v.as_str()) {
                    out.push(format!("access rule in {ns}: verb {v} is refused"));
                }
            }
            if r.resources.iter().any(|x| x == "secrets") {
                out.push(format!("access rule in {ns}: secrets are refused"));
            }
        }
    }

    if target.destinations.is_empty() {
        out.push("no destinations".into());
    }
    for (i, d) in target.destinations.iter().enumerate() {
        destination(out, &format!("destinations[{i}]"), d);
    }

    let barman = target
        .postgres
        .as_ref()
        .is_some_and(|p| p.method() == PostgresBackupMethod::BarmanCloud);
    match runner {
        BackupRunner::CnpgBarman => {
            if source_kind != BackupSourceKind::Postgres || !barman {
                out.push("CNPG_BARMAN needs a BARMAN_CLOUD postgres source".into());
            }
            let one_store = target.destinations.len() == 1
                && target.destinations[0].kind() == BackupDestinationKind::ObjectStore;
            if !one_store {
                out.push("CNPG_BARMAN needs exactly one OBJECT_STORE destination".into());
            }
            if target.destinations.iter().any(|d| {
                d.retention
                    .is_some_and(|r| r.kind() != BackupRetentionKind::RecoveryWindow)
            }) {
                out.push("CNPG_BARMAN keeps a RECOVERY_WINDOW".into());
            }
        }
        BackupRunner::Host => {
            if target.destinations.iter().any(|d| {
                !matches!(
                    d.kind(),
                    BackupDestinationKind::Host | BackupDestinationKind::Drive
                )
            }) {
                out.push("HOST writes only to HOST and DRIVE destinations".into());
            }
            if barman {
                out.push("HOST does not run BARMAN_CLOUD".into());
            }
        }
        BackupRunner::Member => {
            if source_kind != BackupSourceKind::LocalFiles {
                out.push("MEMBER copies only a LOCAL_FILES source".into());
            }
            if target.destinations.iter().any(|d| {
                !matches!(
                    d.kind(),
                    BackupDestinationKind::Drive | BackupDestinationKind::Host
                )
            }) {
                out.push("MEMBER writes only to DRIVE and HOST destinations".into());
            }
        }
        BackupRunner::Longhorn | BackupRunner::Unspecified => {}
    }
    if source_kind == BackupSourceKind::LocalFiles && runner != BackupRunner::Member {
        out.push("LOCAL_FILES needs the MEMBER runner".into());
    }

    let mut creds: Vec<(String, &CredentialRef)> = Vec::new();
    if let Some(c) = target.postgres.as_ref().and_then(|p| p.login.as_ref()) {
        creds.push(("postgres.login".into(), c));
    }
    if let Some(c) = target.access.as_ref().and_then(|a| a.token.as_ref()) {
        creds.push(("access.token".into(), c));
    }
    for (i, d) in target.destinations.iter().enumerate() {
        if let Some(s) = &d.object_store {
            if let Some(c) = &s.access_key_id {
                creds.push((format!("destinations[{i}].object_store.access_key_id"), c));
            }
            if let Some(c) = &s.secret_access_key {
                creds.push((
                    format!("destinations[{i}].object_store.secret_access_key"),
                    c,
                ));
            }
        }
        if let Some(c) = d
            .encryption
            .as_ref()
            .and_then(|e| e.decrypt_identity.as_ref())
        {
            creds.push((format!("destinations[{i}].encryption.decrypt_identity"), c));
        }
    }
    for (at, c) in creds {
        credential(out, &at, c);
    }

    std::mem::take(out)
}

/// Read one row and apply every rule: `Ok` only when both hold. A row the
/// reader refuses gives one problem starting `schema:`.
#[cfg(feature = "json")]
pub fn check(row: serde_json::Value) -> Result<BackupTarget, Vec<String>> {
    let target: BackupTarget =
        crate::json::from_value(row).map_err(|e| vec![format!("schema: {e}")])?;
    let found = problems(&target);
    if found.is_empty() {
        Ok(target)
    } else {
        Err(found)
    }
}
