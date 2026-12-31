//! The kbve.platform.v1 backup rows: each host's cluster copies, each member's
//! sealed copy to a drive, and the drives themselves.
//!
//! The rows, drives and inventory are read from `BACKUP_DATA_DIR` (default
//! tools/backup, a sample); README.md lists what else the environment sets.
//!
//!   backup check [--targets FILE]
//!   backup rbac  [--targets FILE]   > the RBAC the rows' access blocks ask for
//!   backup alerts [--targets FILE] > the PrometheusRule that watches every row
//!   backup due   --host host-a [--targets FILE] [--now RFC3339]
//!   backup run   --host host-a [--targets FILE] [--target NAME]... [--report FILE]
//!   backup post  --host host-a [--targets FILE]   (post hooks only, after a cancelled run)
//!   backup report --host host-a [--targets FILE]  (push every target's state to the Pushgateway)
//!   backup local [--member M] [--mount PATH] [--target NAME]... [--dry-run]  (this member's own files, uploaded to their hosts, and its host copies)
//!   backup restore [--from M] [--dry-run] [--overwrite]  (the newest copy back under home)
//!   backup eject [--name D]
//!   backup enroll --mount PATH --name usb-drive [--home M] [--notes TEXT]
//!   backup drives  (every enrolled drive and where it is plugged in now)
//!   backup drive-report [--name D] [--dry-run]  (each plugged-in drive's copies, metadata only, to the Pushgateway)
//!   backup whoami  (this machine's member, and its home)

mod alerts;
mod data;
mod drive;
mod host;
mod member;
mod retention;
mod store;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    BackupCompressionAlgorithm, BackupDestination, BackupDestinationKind, BackupEncryptionMode,
    BackupRunner, BackupSourceKind, BackupTarget,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const RENEW: &str = "the owner runs moon run backup:install-host";

struct Args {
    command: String,
    targets: PathBuf,
    host: Option<String>,
    names: Vec<String>,
    now: Option<Timestamp>,
    report: Option<String>,
    member: Option<String>,
    mount: Option<String>,
    name: Option<String>,
    notes: String,
    dry_run: bool,
    from: Option<String>,
    overwrite: bool,
}

fn args() -> Result<Args> {
    let mut it = std::env::args().skip(1);
    let command = it.next().context(
        "usage: backup check|rbac|alerts|due|run|post|report|local [--dry-run]|restore [--from M] [--dry-run] [--overwrite]|enroll|drives|drive-report [--name D] [--dry-run]|eject [--name D]|whoami [--host H] [--targets F] [--target N]...",
    )?;
    let mut a = Args {
        command,
        targets: data::targets(),
        host: None,
        names: vec![],
        now: None,
        report: None,
        member: None,
        mount: None,
        name: None,
        notes: String::new(),
        dry_run: false,
        from: None,
        overwrite: false,
    };
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--targets" => a.targets = value()?.into(),
            "--host" => a.host = Some(value()?),
            "--target" => a.names.push(value()?),
            "--now" => a.now = Some(value()?.parse()?),
            "--report" => a.report = Some(value()?),
            "--member" => a.member = Some(value()?),
            "--mount" => a.mount = Some(value()?),
            "--name" => a.name = Some(value()?),
            "--home" => a.member = Some(value()?),
            "--notes" => a.notes = value()?,
            "--dry-run" => a.dry_run = true,
            "--from" => a.from = Some(value()?),
            "--overwrite" => a.overwrite = true,
            _ => bail!("unknown argument {flag}"),
        }
    }
    Ok(a)
}

/// Every row, held to the same rules the TypeScript reader applies.
pub fn load(path: &Path) -> Result<Vec<BackupTarget>, Vec<String>> {
    let text =
        std::fs::read_to_string(path).map_err(|e| vec![format!("{}: {e}", path.display())])?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| vec![format!("{}: {e}", path.display())])?;
    let rows = match doc.as_object().map(|o| (o.len(), o.get("targets"))) {
        Some((1, Some(serde_json::Value::Array(rows)))) => rows.clone(),
        _ => {
            return Err(vec![format!(
                "{}: expected {{\"targets\": [...]}}",
                path.display()
            )]);
        }
    };
    let mut targets = Vec::new();
    let mut problems = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        let label = row["name"]
            .as_str()
            .map_or(format!("targets[{i}]"), str::to_owned);
        match kbve_proto::backup::check(row) {
            Ok(t) => targets.push(t),
            Err(p) => problems.extend(p.into_iter().map(|p| format!("{label}: {p}"))),
        }
    }
    for (i, t) in targets.iter().enumerate() {
        if targets[..i].iter().any(|o| o.name == t.name) {
            problems.push(format!("{}: name is used twice", t.name));
        }
        let p = match t.runner() {
            BackupRunner::Host => runnable(t),
            BackupRunner::Member => member_runnable(t),
            _ => Vec::new(),
        };
        problems.extend(p.into_iter().map(|p| format!("{}: {p}", t.name)));
    }
    if problems.is_empty() {
        Ok(targets)
    } else {
        Err(problems)
    }
}

/// What this engine cannot do yet, refused at check time rather than at 3am.
fn runnable(t: &BackupTarget) -> Vec<String> {
    let mut p = Vec::new();
    if let Err(e) = kbve_cron::Cron::parse(t.schedule.as_ref().map_or("", |s| s.cron.as_str())) {
        p.push(format!("schedule: {e}"));
    }
    match &t.pod_exec {
        Some(src) if t.source_kind() == BackupSourceKind::PodExec => {
            for (i, h) in src.pre.iter().chain(&src.post).enumerate() {
                if h.timeout_seconds == 0 {
                    p.push(format!("hook {i}: timeout_seconds is 0"));
                }
            }
            if host::run::exec_pods(t).len() != 1 {
                p.push(format!(
                    "access: pods/exec in {} names one pod, the source's",
                    src.namespace
                ));
            }
            for r in t.access.iter().flat_map(|a| &a.rules) {
                if r.resource_names.is_empty() {
                    p.push(format!(
                        "access: {} in {} reaches every object, so name them",
                        r.resources.join(", "),
                        r.namespace
                    ));
                }
            }
        }
        _ => p.push(format!(
            "this engine does not copy {}",
            t.source_kind().as_str_name()
        )),
    }
    let additive = |d: &&BackupDestination| host::objects::additive(d);
    let kept_once = t.destinations.iter().filter(additive).count();
    if kept_once > 0 {
        if kept_once != t.destinations.len() {
            p.push("destinations: ADDITIVE is for all of them or none".into());
        }
        if t.destinations.iter().any(|d| {
            d.compression.unwrap_or_default().algorithm() != BackupCompressionAlgorithm::None
        }) {
            p.push(
                "destinations: ADDITIVE stores each file as it is, so compression is NONE".into(),
            );
        }
        if t.pod_exec.as_ref().is_some_and(|s| {
            s.paths.len() != 1 || !s.exclude.is_empty() || !s.pre.is_empty() || !s.post.is_empty()
        }) {
            p.push("pod_exec: an ADDITIVE source is one path, with no exclude or hooks".into());
        }
    } else if t.verification.as_ref().is_some_and(|v| v.lfs_pointers) {
        p.push("verification: lfs_pointers is for ADDITIVE destinations".into());
    }
    let host_compression = t
        .destinations
        .iter()
        .find(|d| d.kind() == BackupDestinationKind::Host)
        .map(|d| d.compression.unwrap_or_default());
    for (i, d) in t.destinations.iter().enumerate() {
        if d.kind() == BackupDestinationKind::Drive {
            match host_compression {
                None => p.push(format!(
                    "destinations[{i}]: a DRIVE mirrors a HOST destination and there is none"
                )),
                Some(c) if c != d.compression.unwrap_or_default() => p.push(format!(
                    "destinations[{i}]: a DRIVE mirror keeps its HOST copy's compression"
                )),
                Some(_) => {}
            }
        }
        if let Err(e) = host::archive::file_name(&d.compression.unwrap_or_default()) {
            p.push(format!("destinations[{i}]: {e}"));
        }
        let mode = d
            .encryption
            .as_ref()
            .map_or(BackupEncryptionMode::None, |e| e.mode());
        if mode != BackupEncryptionMode::None {
            p.push(format!(
                "destinations[{i}]: this engine does not encrypt ({})",
                mode.as_str_name()
            ));
        }
    }
    p
}

/// A MEMBER copy is sealed once, on a drive; a HOST destination takes that same file.
fn member_runnable(t: &BackupTarget) -> Vec<String> {
    let mut p = Vec::new();
    let drive = t
        .destinations
        .iter()
        .find(|d| d.kind() == BackupDestinationKind::Drive);
    for (i, d) in t.destinations.iter().enumerate() {
        let mode = d
            .encryption
            .as_ref()
            .map_or(BackupEncryptionMode::None, |e| e.mode());
        if mode != BackupEncryptionMode::SevenzipAes {
            p.push(format!(
                "destinations[{i}]: a MEMBER copy is only ever SEVENZIP_AES, not {}",
                mode.as_str_name()
            ));
        }
        if d.kind() != BackupDestinationKind::Host {
            continue;
        }
        match drive {
            None => p.push(format!(
                "destinations[{i}]: a HOST copy is the DRIVE copy uploaded, and there is no DRIVE"
            )),
            Some(dr) if dr.compression != d.compression => p.push(format!(
                "destinations[{i}]: a HOST copy keeps its DRIVE copy's compression"
            )),
            Some(_) => {}
        }
    }
    p
}

/// (target, destination) pairs this engine writes on `host`.
fn on_host<'a>(
    targets: &'a [BackupTarget],
    host: &str,
) -> Vec<(&'a BackupTarget, &'a BackupDestination)> {
    targets
        .iter()
        .filter(|t| t.runner() == BackupRunner::Host)
        .flat_map(|t| t.destinations.iter().map(move |d| (t, d)))
        .filter(|(_, d)| {
            d.kind() == BackupDestinationKind::Host
                && d.host.as_ref().is_some_and(|h| h.host == host)
        })
        .collect()
}

/// Due once a cron fire has passed with no copy made since.
fn due(t: &BackupTarget, d: &BackupDestination, now: Timestamp) -> Result<Option<Timestamp>> {
    let cron = kbve_cron::Cron::parse(t.schedule.as_ref().map_or("", |s| s.cron.as_str()))?;
    let Some(fire) = cron.last_fire(now) else {
        return Ok(None);
    };
    let dir = Path::new(&d.host.as_ref().map_or("", |h| h.path.as_str())).join(&t.name);
    let (copies, _) = store::list(&dir)?;
    let ahead = now.checked_add(jiff::ToSpan::hour(1))?;
    if let Some(c) = copies.iter().find(|c| c.at > ahead) {
        bail!(
            "{} is stamped ahead of the clock; fix the clock or move it",
            c.dir.display()
        );
    }
    let done = copies.iter().any(|c| c.made() && c.at >= fire);
    Ok((!done).then_some(fire))
}

fn main() -> ExitCode {
    match real_main() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("backup: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn real_main() -> Result<ExitCode> {
    let a = args()?;
    let targets = match load(&a.targets) {
        Ok(t) => t,
        Err(problems) => {
            for p in problems {
                eprintln!("{p}");
            }
            return Ok(ExitCode::FAILURE);
        }
    };
    match a.command.as_str() {
        "check" => {
            let drives = drive::load(&data::drives())?;
            let inv = member::inventory(&data::inventory())?;
            let jobs = match data::host_jobs() {
                Some(path) => Some(
                    std::fs::read_to_string(&path)
                        .with_context(|| format!("read {}", path.display()))?,
                ),
                None => {
                    println!(
                        "BACKUP_HOST_JOBS is not set: the host jobs and their runner tags are not checked"
                    );
                    None
                }
            };
            let problems = cross_check(&targets, &drives, &inv, jobs.as_deref());
            for p in &problems {
                eprintln!("{p}");
            }
            if !problems.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
            println!("{} targets and {} drives hold", targets.len(), drives.len());
            return Ok(ExitCode::SUCCESS);
        }
        "enroll" => {
            let root = a
                .mount
                .as_deref()
                .context("--mount PATH names the drive's root")?;
            let name = a.name.as_deref().context("--name, e.g. usb-drive")?;
            let home = match &a.member {
                Some(m) => m.clone(),
                None => member::whoami(
                    &member::inventory(&data::inventory())?,
                    &member::keys_dir()?,
                )?,
            };
            let file = data::drives();
            let d = drive::enroll(Path::new(root), name, &home, &a.notes, &file)?;
            println!(
                "enrolled {} ({}) at {root}, home {home}; commit {}",
                d.name,
                d.id,
                file.display()
            );
            return Ok(ExitCode::SUCCESS);
        }
        "whoami" => {
            let inv = member::inventory(&data::inventory())?;
            let name = match &a.member {
                Some(m) => m.clone(),
                None => member::whoami(&inv, &member::keys_dir()?)?,
            };
            println!("member {name}, home {}", member::home()?.display());
            return Ok(ExitCode::SUCCESS);
        }
        "drives" => {
            let roots = drive::roots();
            for d in drive::load(&data::drives())? {
                match drive::find(&d, &roots) {
                    Ok(at) => println!(
                        "{}  home {}  plugged in at {}",
                        d.name,
                        d.home,
                        at.display()
                    ),
                    Err(e) => println!("{}  home {}  {e:#}", d.name, d.home),
                }
            }
            return Ok(ExitCode::SUCCESS);
        }
        "eject" => {
            let roots = drive::roots();
            let here: Vec<_> = drive::load(&data::drives())?
                .into_iter()
                .filter(|d| a.name.as_ref().is_none_or(|n| *n == d.name))
                .filter_map(|d| drive::find(&d, &roots).ok().map(|at| (d.name, at)))
                .collect();
            let (name, at) = match here.as_slice() {
                [one] => one,
                [] => bail!("no enrolled drive is plugged in"),
                many => bail!(
                    "{} are plugged in: pass --name",
                    many.iter()
                        .map(|(n, _)| n.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            drive::eject(at)?;
            println!("{name} ejected from {}; safe to unplug", at.display());
            return Ok(ExitCode::SUCCESS);
        }
        "rbac" => {
            print!("{}", host::rbac::yaml(&targets));
            return Ok(ExitCode::SUCCESS);
        }
        "alerts" => {
            print!("{}", alerts::yaml(&targets)?);
            return Ok(ExitCode::SUCCESS);
        }
        "drive-report" => return run_drive_report(&targets, &a),
        "local" => return run_local(&targets, &a),
        "restore" => return run_restore(&targets, &a),
        _ => {}
    }
    let host = a.host.as_deref().context("--host is required")?;
    let pairs = on_host(&targets, host);
    if matches!(a.command.as_str(), "run" | "post" | "report") {
        // The scoped kubeconfig, never whatever ~/.kube/config the runner has.
        std::env::var_os("KUBECONFIG").context("KUBECONFIG must name the backup kubeconfig")?;
    }
    let _lock = if a.command == "run" {
        Some(lock(&pairs)?)
    } else {
        None
    };
    if a.command == "report" {
        host::report::report(host, &pairs)?;
        println!("reported {} targets", pairs.len());
        return Ok(ExitCode::SUCCESS);
    }
    if a.command == "post" {
        let mut ok = true;
        for t in pairs.iter().map(|(t, _)| *t) {
            if let Err(e) = host::run::post_only(t) {
                println!("{} post hooks failed: {e:#}", t.name);
                ok = false;
            }
        }
        return Ok(if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    for n in &a.names {
        if !pairs.iter().any(|(t, _)| &t.name == n) {
            bail!("no target {n} lands on {host}");
        }
    }
    let now = a.now.unwrap_or_else(Timestamp::now);
    let mut chosen = Vec::new();
    let mut ok = true;
    for &(t, d) in &pairs {
        if a.names.is_empty() {
            match due(t, d, now) {
                Ok(Some(fire)) => {
                    println!("{} is due: fired {fire}, no copy since", t.name);
                    chosen.push((t, d));
                }
                Ok(None) => {}
                Err(e) => {
                    println!("{} FAILED: {e:#}", t.name);
                    ok = false;
                }
            }
        } else if a.names.contains(&t.name) {
            chosen.push((t, d));
        }
    }
    let code = match a.command.as_str() {
        "due" => ExitCode::SUCCESS,
        "run" => {
            let expires = host::kube::credential_expiry()?;
            if expires.is_some_and(|at| at <= now.as_second()) {
                bail!("the backup credential has expired: {RENEW}");
            }
            if expires.is_none() {
                println!("warning: the backup credential never expires: {RENEW}");
            }
            let code = run_all(&chosen, a.report.as_deref())?;
            // The dashboard shows the report's age, so a failed push is seen
            // there rather than failing a good backup.
            if let Err(e) = host::report::report(host, &pairs) {
                println!("warning: {e:#}");
            }
            code
        }
        other => bail!("unknown command {other}"),
    };
    Ok(if ok { code } else { ExitCode::FAILURE })
}

/// The body of `backup-host-<host>` in the host jobs file, up to the next top-level key.
fn host_job<'a>(jobs: &'a str, host: &str) -> Option<&'a str> {
    let head = format!("backup-host-{host}:\n");
    let start = jobs
        .match_indices(&head)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || jobs.as_bytes()[i - 1] == b'\n')?;
    let body = &jobs[start + head.len()..];
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        if line.starts_with(|c: char| !c.is_whitespace() && c != '#') {
            break;
        }
        at += line.len();
    }
    Some(&body[..at])
}

/// What one file cannot see alone: drives a row names, and members a row or drive names;
/// and, given the host jobs file, a job and its runner tags for every host a row copies to.
fn cross_check(
    targets: &[BackupTarget],
    drives: &[kbve_proto::kbve::platform::v1::BackupDrive],
    inv: &member::Inventory,
    jobs: Option<&str>,
) -> Vec<String> {
    let known = |m: &str| inv.members.iter().any(|x| x.name == m);
    let mut p = Vec::new();
    for t in targets {
        for h in t.destinations.iter().filter_map(|d| d.host.as_ref()) {
            if !known(&h.host) {
                p.push(format!(
                    "{}: host {} is not in the inventory",
                    t.name, h.host
                ));
            }
            if t.runner() != BackupRunner::Host {
                continue;
            }
            let Some(jobs) = jobs else { continue };
            let Some(job) = host_job(jobs, &h.host) else {
                p.push(format!(
                    "{}: the host jobs have no job backup-host-{}",
                    t.name, h.host
                ));
                continue;
            };
            if !job.contains(&format!("BACKUP_HOST_NAME: '{}'", h.host)) {
                p.push(format!(
                    "backup-host-{}: BACKUP_HOST_NAME is not '{}'",
                    h.host, h.host
                ));
            }
            for tag in &h.runner_tags {
                if !job.contains(&format!("- {tag}\n")) {
                    p.push(format!("backup-host-{}: no runner tag {tag}", h.host));
                }
            }
        }
        for d in t.destinations.iter().filter_map(|d| d.drive.as_ref()) {
            if !drives.iter().any(|r| r.name == d.drive) {
                p.push(format!(
                    "{}: drive {} is not in drives.json",
                    t.name, d.drive
                ));
            }
        }
        for m in t.local_files.iter().flat_map(|l| &l.members) {
            if !known(m) {
                p.push(format!("{}: member {m} is not in the inventory", t.name));
            }
        }
    }
    for d in drives {
        if !known(&d.home) {
            p.push(format!(
                "{}: home {} is not in the inventory",
                d.name, d.home
            ));
        }
    }
    p
}

fn this_member(a: &Args) -> Result<String> {
    match &a.member {
        Some(m) => Ok(m.clone()),
        None => member::whoami(
            &member::inventory(&data::inventory())?,
            &member::keys_dir()?,
        ),
    }
}

/// The newest copy `--from` a member (this one by default) put back under this
/// member's home; `--dry-run` opens it and says what would change.
fn run_restore(targets: &[BackupTarget], a: &Args) -> Result<ExitCode> {
    let here = this_member(a)?;
    let from = a.from.clone().unwrap_or_else(|| here.clone());
    let home = member::home()?;
    let registry = drive::load(&data::drives())?;
    let roots = match &a.mount {
        Some(p) => vec![Path::new(p).to_path_buf()],
        None => drive::roots(),
    };
    let mut any = false;
    for t in targets
        .iter()
        .filter(|t| t.runner() == BackupRunner::Member)
        .filter(|t| a.names.is_empty() || a.names.contains(&t.name))
    {
        let Some(src) = t.local_files.as_ref().filter(|l| l.members.contains(&from)) else {
            continue;
        };
        for d in t
            .destinations
            .iter()
            .filter(|d| d.kind() == BackupDestinationKind::Drive)
        {
            let want = d.drive.as_ref().map_or("", |v| v.drive.as_str());
            let Some(drive) = registry.iter().find(|r| r.name == want) else {
                continue;
            };
            let Ok(root) = drive::find(drive, &roots) else {
                continue;
            };
            any = true;
            let dir = member::seal::target_dir(&root, d, t, &from);
            let (archive, record) = member::seal::newest(&dir, t)?;
            println!(
                "{} sealed on {from} at {} -> {here}'s {}",
                archive.display(),
                record.finished_at,
                home.display()
            );
            let pass = rpassword::prompt_password("passphrase: ")?;
            let r = member::seal::restore(
                &archive,
                &pass,
                src,
                &from,
                &here,
                &home,
                !a.dry_run,
                a.overwrite,
            )?;
            let verb = if a.dry_run { "would write" } else { "wrote" };
            for n in &r.written {
                println!("  {verb} {n}");
            }
            for n in &r.differs {
                println!("  kept, differs here: {n} (--overwrite replaces it)");
            }
            for n in &r.held {
                println!("  held back, {from}'s own: {n}");
            }
            println!(
                "{}: {} {verb}, {} already the same, {} kept, {} held back",
                t.name,
                r.written.len(),
                r.same.len(),
                r.differs.len(),
                r.held.len()
            );
        }
    }
    if !any {
        bail!("no plugged-in drive holds a MEMBER row's copy from {from}");
    }
    Ok(ExitCode::SUCCESS)
}

/// Pushes each plugged-in drive's report with this member's kubeconfig; `--dry-run` prints it.
fn run_drive_report(targets: &[BackupTarget], a: &Args) -> Result<ExitCode> {
    let here = this_member(a)?;
    let roots = match &a.mount {
        Some(p) => vec![Path::new(p).to_path_buf()],
        None => drive::roots(),
    };
    let now = a.now.unwrap_or_else(Timestamp::now);
    let (mut any, mut ok) = (false, true);
    for d in drive::load(&data::drives())?
        .iter()
        .filter(|d| a.name.as_ref().is_none_or(|n| *n == d.name))
    {
        let Ok(root) = drive::find(d, &roots) else {
            continue;
        };
        any = true;
        let r = drive::report::read(d, &root, &here, targets, now)?;
        println!(
            "{} at {} on {here}: {} of {} bytes free",
            r.drive,
            root.display(),
            r.free_bytes,
            r.total_bytes
        );
        for c in &r.copies {
            let state = if c.at.is_empty() {
                "no copy".to_owned()
            } else {
                format!("{}, {} bytes", c.at, c.bytes)
            };
            let due = c
                .due_at
                .as_deref()
                .map_or(String::new(), |d| format!(", due {d}"));
            let late = if drive::report::overdue(c, now) {
                "  OVERDUE"
            } else {
                ""
            };
            println!("  {}  {}  {state}{due}{late}", c.target, c.member);
        }
        if a.dry_run {
            print!("{}", drive::report::text(&r));
        } else if let Err(e) = drive::report::push(&r) {
            println!("{} not pushed: {e:#}", r.drive);
            ok = false;
        } else {
            println!("pushed {}", r.drive);
        }
    }
    if !any {
        bail!("no enrolled drive is plugged in");
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// What a real run would seal, by requested path, without asking for a passphrase or writing.
fn dry_run(t: &BackupTarget, home: &Path) -> Result<()> {
    let src = t.local_files.as_ref().context("no local_files")?;
    let (files, missing) = member::seal::collect(home, src)?;
    let mut total = 0;
    for path in src.paths.iter().chain(&src.optional_paths) {
        let p = path.trim_end_matches('/');
        let (mut n, mut bytes) = (0, 0);
        for (rel, abs) in &files {
            if rel == p || rel.strip_prefix(p).is_some_and(|r| r.starts_with('/')) {
                n += 1;
                bytes += std::fs::metadata(abs)?.len();
            }
        }
        total += bytes;
        if !missing.contains(path) {
            println!("  {path}: {n} files, {bytes} bytes");
        }
    }
    for m in &missing {
        println!("  not on this member: {m}");
    }
    println!(
        "dry run: {} files, {total} bytes; nothing written",
        files.len()
    );
    Ok(())
}

/// HOST rows' DRIVE destinations whose copies land on `member`: (row, its HOST destination, the drive).
fn mirrors<'a>(
    targets: &'a [BackupTarget],
    member: &str,
    names: &[String],
) -> Vec<(
    &'a BackupTarget,
    &'a BackupDestination,
    &'a BackupDestination,
)> {
    targets
        .iter()
        .filter(|t| t.runner() == BackupRunner::Host)
        .filter(|t| names.is_empty() || names.contains(&t.name))
        .flat_map(|t| {
            let host = t.destinations.iter().find(|d| {
                d.kind() == BackupDestinationKind::Host
                    && d.host.as_ref().is_some_and(|h| h.host == member)
            });
            t.destinations
                .iter()
                .filter(|d| d.kind() == BackupDestinationKind::Drive)
                .filter_map(move |d| host.map(|h| (t, h, d)))
        })
        .collect()
}

/// MEMBER rows' HOST destinations for `member`: (row, the HOST destination, the DRIVE copy it uploads).
fn uploads<'a>(
    targets: &'a [BackupTarget],
    member: &str,
    names: &[String],
) -> Vec<(
    &'a BackupTarget,
    &'a BackupDestination,
    &'a BackupDestination,
)> {
    targets
        .iter()
        .filter(|t| t.runner() == BackupRunner::Member)
        .filter(|t| names.is_empty() || names.contains(&t.name))
        .filter(|t| {
            t.local_files
                .as_ref()
                .is_some_and(|l| l.members.iter().any(|m| m == member))
        })
        .flat_map(|t| {
            let drive = t
                .destinations
                .iter()
                .find(|d| d.kind() == BackupDestinationKind::Drive);
            t.destinations
                .iter()
                .filter(|d| d.kind() == BackupDestinationKind::Host)
                .filter_map(move |h| drive.map(|d| (t, h, d)))
        })
        .collect()
}

fn run_local(targets: &[BackupTarget], a: &Args) -> Result<ExitCode> {
    let member = match &a.member {
        Some(m) => m.clone(),
        None => member::whoami(
            &member::inventory(&data::inventory())?,
            &member::keys_dir()?,
        )?,
    };
    let rows: Vec<(&BackupTarget, &BackupDestination)> = targets
        .iter()
        .filter(|t| t.runner() == BackupRunner::Member)
        .filter(|t| a.names.is_empty() || a.names.contains(&t.name))
        .filter(|t| {
            t.local_files
                .as_ref()
                .is_some_and(|l| l.members.contains(&member))
        })
        .flat_map(|t| t.destinations.iter().map(move |d| (t, d)))
        .filter(|(_, d)| d.kind() == BackupDestinationKind::Drive)
        .collect();
    let mirrors = mirrors(targets, &member, &a.names);
    if rows.is_empty() && mirrors.is_empty() {
        bail!("no row writes {member}'s files or host copies to a drive");
    }
    let home = member::home()?;
    let registry = drive::load(&data::drives())?;
    let mut ok = true;
    for (t, h, d) in mirrors {
        let want = d.drive.as_ref().map_or("", |v| v.drive.as_str());
        let drive = registry
            .iter()
            .find(|r| r.name == want)
            .with_context(|| format!("{want} is not in drives.json"))?;
        let roots = match &a.mount {
            Some(p) => vec![Path::new(p).to_path_buf()],
            None => drive::roots(),
        };
        let root = drive::find(drive, &roots)?;
        let src = Path::new(&h.host.as_ref().map_or("", |v| v.path.as_str())).join(&t.name);
        let dst = member::seal::target_dir(&root, d, t, &member);
        let archive = if host::objects::additive(h) {
            let (from, to) = (src.join(host::objects::DIR), dst.join(host::objects::DIR));
            let o = host::objects::mirror(&from, &to, !a.dry_run)?;
            println!(
                "{}: {} objects {}, {} already there",
                t.name,
                o.copied,
                if a.dry_run { "to copy" } else { "copied" },
                o.present
            );
            let lost: Vec<&String> = o.lost.iter().collect();
            if let Some(what) =
                host::objects::name_some("damaged on the drive and not on this host", &lost)
            {
                println!("  {what}");
                ok = false;
            }
            host::objects::INDEX
        } else {
            host::archive::file_name(&h.compression.unwrap_or_default())?
        };
        let m = host::mirror::run(&src, &dst, archive, d.retention.as_ref(), !a.dry_run)?;
        if !a.dry_run {
            store::drop_apple_double_up(&dst, &root)?;
        }
        let verb = if a.dry_run { "would copy" } else { "copied" };
        println!(
            "{} from {} -> {}: {} {verb}, {} already there",
            t.name,
            src.display(),
            dst.display(),
            m.copied.len(),
            m.present
        );
        for c in &m.copied {
            println!("  {verb} {c}");
        }
        match &m.pruned {
            Ok(gone) => gone
                .iter()
                .for_each(|g| println!("  pruned {}", g.display())),
            Err(e) => {
                println!("  prune failed: {e:#}");
                ok = false;
            }
        }
    }
    for (t, d) in rows {
        let want = d.drive.as_ref().map_or("", |v| v.drive.as_str());
        let drive = registry
            .iter()
            .find(|r| r.name == want)
            .with_context(|| format!("{want} is not in drives.json"))?;
        let roots = match &a.mount {
            Some(p) => vec![Path::new(p).to_path_buf()],
            None => drive::roots(),
        };
        let root = drive::find(drive, &roots)?;
        let dir = member::seal::target_dir(&root, d, t, &member);
        println!("{} for {member} -> {}", t.name, dir.display());
        if a.dry_run {
            dry_run(t, &home)?;
            continue;
        }
        let pass = rpassword::prompt_password("passphrase: ")?;
        match member::seal::opens_last(&dir, t, &pass)? {
            Some(true) => {}
            Some(false) => bail!(
                "that passphrase does not open the last copy in {}",
                dir.display()
            ),
            None => {
                if pass.chars().count() < member::seal::MIN_PASSPHRASE {
                    bail!(
                        "a first passphrase needs {} characters or more",
                        member::seal::MIN_PASSPHRASE
                    );
                }
                if rpassword::prompt_password("again: ")? != pass {
                    bail!("the two passphrases differ");
                }
            }
        }
        let made = member::seal::run(t, d, &home, &dir, &member, &pass)?;
        store::drop_apple_double_up(&dir, &root)?;
        let r = &made.record;
        println!(
            "{} {} {} files {} bytes sha256:{} {}",
            r.target,
            r.outcome().as_str_name(),
            made.files,
            r.bytes,
            r.sha256,
            r.location
        );
        for m in &made.missing {
            println!("  not on this member: {m}");
        }
        if let Some(e) = &r.error {
            println!("  {e}");
        }
        match &made.pruned {
            Ok(gone) => gone
                .iter()
                .for_each(|g| println!("  pruned {}", g.display())),
            Err(e) => {
                println!("  prune failed: {e:#}");
                ok = false;
            }
        }
        ok &= r.outcome() == kbve_proto::kbve::platform::v1::BackupOutcome::Succeeded;
    }
    let uploads = uploads(targets, &member, &a.names);
    let inv = if uploads.is_empty() {
        None
    } else {
        Some(member::inventory(&data::inventory())?)
    };
    for (t, h, d) in uploads {
        let host = h.host.as_ref().context("a HOST destination with no host")?;
        let want = d.drive.as_ref().map_or("", |v| v.drive.as_str());
        let drive = registry
            .iter()
            .find(|r| r.name == want)
            .with_context(|| format!("{want} is not in drives.json"))?;
        let roots = match &a.mount {
            Some(p) => vec![Path::new(p).to_path_buf()],
            None => drive::roots(),
        };
        let src = member::seal::target_dir(&drive::find(drive, &roots)?, d, t, &member);
        let dir = format!("{}/{}/{member}", host.path.trim_end_matches('/'), t.name);
        let far: Box<dyn member::upload::Far> = if host.host == member {
            Box::new(member::upload::Dir)
        } else {
            let at = inv
                .iter()
                .flat_map(|i| &i.members)
                .find(|m| m.name == host.host)
                .with_context(|| format!("host {} is not in the inventory", host.host))?;
            let to = at.address.to_string();
            if !member::upload::listens(&to)? {
                println!(
                    "{} -> {}: NOT UPLOADED, {} does not answer ssh (off, asleep, or Remote Login is off). \
                     The next `backup local` with the drive uploads what it lacks.",
                    t.name, host.host, host.host
                );
                continue;
            }
            Box::new(member::upload::Sftp { to })
        };
        let verb = if a.dry_run {
            "would upload"
        } else {
            "uploaded"
        };
        match member::upload::push(
            &src,
            far.as_ref(),
            &dir,
            &format!("{}.7z", t.name),
            h.retention.as_ref(),
            !a.dry_run,
        ) {
            Ok(p) => {
                println!(
                    "{} from {} -> {}:{dir}: {} {verb}, {} already there",
                    t.name,
                    src.display(),
                    host.host,
                    p.copied.len(),
                    p.present
                );
                for c in &p.copied {
                    println!("  {verb} {c}");
                }
                match &p.pruned {
                    Ok(gone) => gone.iter().for_each(|g| println!("  pruned {g}")),
                    Err(e) => {
                        println!("  prune failed: {e:#}");
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("{} -> {}:{dir} FAILED: {e:#}", t.name, host.host);
                ok = false;
            }
        }
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// One run per host at a time: a second would save-on under the first's tar.
fn lock(pairs: &[(&BackupTarget, &BackupDestination)]) -> Result<std::fs::File> {
    let root = pairs
        .first()
        .and_then(|(_, d)| d.host.as_ref())
        .map_or_else(
            || Path::new(".").to_path_buf(),
            |h| Path::new(&h.path).to_path_buf(),
        );
    std::fs::create_dir_all(&root)?;
    let path = root.join(".backup.lock");
    let file =
        std::fs::File::create(&path).with_context(|| format!("create {}", path.display()))?;
    file.try_lock()
        .map_err(|e| anyhow::anyhow!("{} is held by another run: {e}", path.display()))?;
    Ok(file)
}

fn run_all(
    chosen: &[(&BackupTarget, &BackupDestination)],
    report: Option<&str>,
) -> Result<ExitCode> {
    if chosen.is_empty() {
        println!("nothing to do");
        return Ok(ExitCode::SUCCESS);
    }
    let mut tools = vec![concat!("backup ", env!("CARGO_PKG_VERSION")).to_owned()];
    tools.extend(host::kube::client_version().ok());
    let env = host::run::Env {
        // The pipeline job that made the copy; GitLab CI sets it, and any scheduler may.
        run_url: std::env::var("CI_JOB_URL").ok(),
        tools,
    };
    let mut all_good = true;
    let mut records = Vec::new();
    for (t, d) in chosen {
        match host::run::run(t, d, &env) {
            Ok(ran) => {
                let r = &ran.record;
                println!(
                    "{} {} {} bytes sha256:{} {}",
                    r.target,
                    r.outcome().as_str_name(),
                    r.bytes,
                    r.sha256,
                    r.location
                );
                if let Some(e) = &r.error {
                    println!("  {e}");
                }
                match &ran.pruned {
                    Ok(gone) => gone
                        .iter()
                        .for_each(|g| println!("  pruned {}", g.display())),
                    Err(e) => {
                        println!("  prune failed: {e:#}");
                        all_good = false;
                    }
                }
                all_good &= r.outcome() == kbve_proto::kbve::platform::v1::BackupOutcome::Succeeded;
                records.push(kbve_proto::json::to_value(r)?);
            }
            Err(e) => {
                println!("{} FAILED before a copy was started: {e:#}", t.name);
                all_good = false;
            }
        }
    }
    if let Some(path) = report {
        std::fs::write(path, serde_json::to_string_pretty(&records)? + "\n")?;
    }
    Ok(if all_good {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read from beside this crate, whatever the environment names: these are the sample's tests.
    fn sample(file: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
    }

    fn sample_targets() -> Vec<BackupTarget> {
        load(&sample("targets.json")).unwrap_or_else(|p| panic!("{}", p.join("\n")))
    }

    /// The shape of a host job file: one job per member, its name and runner tags in the body.
    const JOBS: &str = "\
.backup-host:
    stage: check

backup-host-host-a:
    extends: .backup-host
    tags:
        - macos
        - arm64
    resource_group: host-a
    variables:
        BACKUP_HOST_NAME: 'host-a'

backup-other:
    stage: check
";

    #[test]
    fn the_sample_targets_hold() {
        let targets = sample_targets();
        let host_a = on_host(&targets, "host-a");
        assert!(host_a.iter().any(|(t, _)| t.name == "game-alpha-world"));
        assert!(host_a.iter().any(|(t, _)| t.name == "game-beta-world"));
        for (t, d) in host_a {
            kbve_cron::Cron::parse(&t.schedule.as_ref().unwrap().cron).unwrap();
            host::archive::file_name(d.compression.as_ref().unwrap()).unwrap();
            assert!(t.pod_exec.is_some(), "{}", t.name);
        }
    }

    #[test]
    fn a_member_host_copy_is_its_sealed_drive_copy() {
        let dest = |kind: &str, at: serde_json::Value, algo: &str, mode: &str| {
            let mut d = serde_json::json!({
                "kind": kind,
                "retention": {"kind": "BACKUP_RETENTION_KIND_GFS", "daily": 2},
                "compression": {"algorithm": algo},
                "encryption": {"mode": mode}
            });
            d[if kind.ends_with("HOST") {
                "host"
            } else {
                "drive"
            }] = at;
            d
        };
        let drive = serde_json::json!({"drive": "usb-drive-1", "path": "backup"});
        let host = serde_json::json!({"host": "host-a", "path": "/Users/example/backups"});
        let (lzma, zstd) = (
            "BACKUP_COMPRESSION_ALGORITHM_LZMA2",
            "BACKUP_COMPRESSION_ALGORITHM_ZSTD",
        );
        let (aes, none) = (
            "BACKUP_ENCRYPTION_MODE_SEVENZIP_AES",
            "BACKUP_ENCRYPTION_MODE_NONE",
        );
        let row = |dests: Vec<serde_json::Value>| {
            let t = kbve_proto::backup::check(serde_json::json!({
                "name": "member-secrets", "durability": "BACKUP_DURABILITY_IRREPLACEABLE",
                "runner": "BACKUP_RUNNER_MEMBER", "schedule": {"cron": "0 12 * * 0"},
                "destinations": dests,
                "source_kind": "BACKUP_SOURCE_KIND_LOCAL_FILES",
                "local_files": {"paths": [".ssh"], "members": ["host-b"]}
            }))
            .unwrap_or_else(|p| panic!("{p:?}"));
            member_runnable(&t)
        };
        let d = |a, m| dest("BACKUP_DESTINATION_KIND_DRIVE", drive.clone(), a, m);
        let h = |a, m| dest("BACKUP_DESTINATION_KIND_HOST", host.clone(), a, m);

        assert!(row(vec![d(lzma, aes), h(lzma, aes)]).is_empty());
        assert_eq!(
            row(vec![h(lzma, aes)]),
            ["destinations[0]: a HOST copy is the DRIVE copy uploaded, and there is no DRIVE"]
        );
        assert_eq!(
            row(vec![d(lzma, aes), h(zstd, aes)]),
            ["destinations[1]: a HOST copy keeps its DRIVE copy's compression"]
        );
        assert_eq!(
            row(vec![d(lzma, aes), h(lzma, none)]),
            [
                "destinations[1]: a MEMBER copy is only ever SEVENZIP_AES, not BACKUP_ENCRYPTION_MODE_NONE"
            ]
        );
    }

    #[test]
    fn the_sample_rows_drives_and_inventory_agree() {
        let targets = sample_targets();
        let drives = drive::load(&sample("drives.json")).unwrap();
        assert!(!drives.is_empty());
        let inv = member::inventory(&sample("inventory.toml")).unwrap();
        for jobs in [Some(JOBS), None] {
            let problems = cross_check(&targets, &drives, &inv, jobs);
            assert!(problems.is_empty(), "{}", problems.join("\n"));
        }
    }

    #[test]
    fn a_host_row_needs_its_member_and_its_job() {
        let targets = sample_targets();
        let inv = member::inventory(&sample("inventory.toml")).unwrap();
        let drives = drive::load(&sample("drives.json")).unwrap();
        let without = JOBS.replace("backup-host-host-a:", "backup-host-elsewhere:");
        assert!(
            cross_check(&targets, &drives, &inv, Some(&without))
                .iter()
                .any(|p| p.contains("no job backup-host-host-a"))
        );
        let retagged = JOBS.replace(
            "        - arm64\n    resource_group: host-a",
            "        - amd64\n    resource_group: host-a",
        );
        assert_ne!(retagged, JOBS);
        assert!(
            cross_check(&targets, &drives, &inv, Some(&retagged))
                .iter()
                .any(|p| p.contains("no runner tag arm64"))
        );
        let renamed = JOBS.replace("BACKUP_HOST_NAME: 'host-a'", "BACKUP_HOST_NAME: 'host-b'");
        assert!(
            cross_check(&targets, &drives, &inv, Some(&renamed))
                .iter()
                .any(|p| p.contains("BACKUP_HOST_NAME is not 'host-a'"))
        );
    }

    #[test]
    fn the_committed_rbac_is_what_the_rows_ask_for() {
        let committed =
            std::fs::read_to_string(sample("fixtures/backup-host-rbac.yaml")).unwrap_or_default();
        assert!(
            committed == host::rbac::yaml(&sample_targets()),
            "fixtures/backup-host-rbac.yaml is stale: cargo run -p backup -- rbac > tools/backup/fixtures/backup-host-rbac.yaml"
        );
    }

    #[test]
    fn the_committed_alerts_cover_every_row() {
        let targets = sample_targets();
        let committed = std::fs::read_to_string(sample("fixtures/backup-target-alerts.yaml"))
            .unwrap_or_default();
        assert!(
            committed == alerts::yaml(&targets).unwrap(),
            "fixtures/backup-target-alerts.yaml is stale: cargo run -p backup -- alerts > tools/backup/fixtures/backup-target-alerts.yaml"
        );
        for t in &targets {
            assert!(
                committed.contains(&format!("target: {}\n", t.name)),
                "{} has no alert",
                t.name
            );
        }
    }

    #[test]
    fn due_until_a_copy_lands_after_the_fire() {
        let dir = tempfile::tempdir().unwrap();
        let row = serde_json::json!({
            "name": "t", "durability": "BACKUP_DURABILITY_IRREPLACEABLE", "runner": "BACKUP_RUNNER_HOST",
            "schedule": {"cron": "30 9 * * *"}
        });
        let mut t: BackupTarget = kbve_proto::json::from_value(row).unwrap();
        t.destinations.push(BackupDestination {
            kind: BackupDestinationKind::Host as i32,
            host: Some(kbve_proto::kbve::platform::v1::HostDestination {
                host: "host-a".into(),
                path: dir.path().to_string_lossy().into_owned(),
                ..Default::default()
            }),
            ..Default::default()
        });
        let d = &t.destinations[0];
        let now: Timestamp = "2026-11-26T10:00:00Z".parse().unwrap();
        assert!(due(&t, d, now).unwrap().is_some());

        let copy = dir.path().join("t/2026-11-26T093100Z");
        std::fs::create_dir_all(&copy).unwrap();
        let mut r = kbve_proto::kbve::platform::v1::BackupRecord {
            target: "t".into(),
            ..Default::default()
        };
        r.set_outcome(kbve_proto::kbve::platform::v1::BackupOutcome::Failed);
        std::fs::write(
            copy.join(store::MANIFEST),
            kbve_proto::json::to_value(&r).unwrap().to_string(),
        )
        .unwrap();
        assert!(
            due(&t, d, now).unwrap().is_some(),
            "a failed run leaves it due"
        );

        r.set_outcome(kbve_proto::kbve::platform::v1::BackupOutcome::Succeeded);
        std::fs::write(
            copy.join(store::MANIFEST),
            kbve_proto::json::to_value(&r).unwrap().to_string(),
        )
        .unwrap();
        assert!(due(&t, d, now).unwrap().is_none());
        assert!(
            due(&t, d, "2026-11-27T09:30:00Z".parse().unwrap())
                .unwrap()
                .is_some()
        );
    }
}
