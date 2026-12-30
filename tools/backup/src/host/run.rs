//! One target to one host destination: hooks, copy, checks, manifest, prune.

use super::{archive, kube, objects};
use crate::store;
use anyhow::{Context, Result, anyhow, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    BackupDestination, BackupHook, BackupOutcome, BackupRecord, BackupTarget, PodExecSource,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Env {
    pub run_url: Option<String>,
    pub tools: Vec<String>,
}

/// What a copy left behind beyond its record.
pub struct Ran {
    pub record: BackupRecord,
    pub pruned: Result<Vec<std::path::PathBuf>>,
}

/// tar's own argv for a pod_exec source: members relative to `/`, excludes
/// anchored under each member. BusyBox tar has no `--anchored`, so it is passed
/// only when there is something to exclude.
pub fn tar_argv(src: &PodExecSource) -> Vec<String> {
    let mut argv: Vec<String> = ["tar", "-cf", "-", "--numeric-owner"]
        .map(String::from)
        .into();
    if !src.exclude.is_empty() {
        argv.push("--anchored".into());
    }
    let members: Vec<&str> = src
        .paths
        .iter()
        .map(|p| p.trim_start_matches('/').trim_end_matches('/'))
        .collect();
    for m in &members {
        for e in &src.exclude {
            argv.push(format!("--exclude={m}/{}", e.trim_end_matches('/')));
        }
    }
    argv.extend(["-C".into(), "/".into()]);
    argv.extend(members.iter().map(|m| m.to_string()));
    argv
}

/// The pods the row may exec into where its source is.
pub fn exec_pods(t: &BackupTarget) -> Vec<&str> {
    let ns = t.pod_exec.as_ref().map_or("", |s| s.namespace.as_str());
    t.access
        .iter()
        .flat_map(|a| &a.rules)
        .filter(|r| r.namespace == ns && r.resources.iter().any(|x| x == "pods/exec"))
        .flat_map(|r| r.resource_names.iter().map(String::as_str))
        .collect()
}

fn source_pod(t: &BackupTarget, src: &PodExecSource) -> Result<kube::Pod> {
    let [name] = exec_pods(t)[..] else {
        bail!("the row's access names no single pod to exec into");
    };
    kube::get_pod(&src.namespace, name, &src.selector, &src.container)
}

fn hook(ns: &str, pod: &str, container: &str, h: &BackupHook) -> Result<()> {
    kube::exec_wait(
        ns,
        pod,
        container,
        &h.argv,
        Duration::from_secs(u64::from(h.timeout_seconds.max(1))),
    )
    .map(drop)
    .map_err(|e| anyhow!("{}: {e}", h.argv.join(" ")))
}

/// A copy that sends nothing this long is killed, so the post hooks still run.
const STALL: Duration = Duration::from_secs(300);

/// A hold ends by itself after HOLD_SECONDS (the reader's gate script, in the readers
/// manifest), so the copy it covers is cut off before that.
const HOLD_LIMIT: Duration = Duration::from_secs(40 * 60);

/// Problems that leave a usable copy behind.
type Warnings = Vec<String>;

fn copy_pod_exec(
    t: &BackupTarget,
    src: &PodExecSource,
    d: &BackupDestination,
    dir: &Path,
    rec: &mut BackupRecord,
) -> Result<Warnings> {
    let compression = d.compression.unwrap_or_default();
    let archive_path = dir.join(archive::file_name(&compression)?);
    let pod = source_pod(t, src)?;
    rec.source = format!("pod/{}/{}", src.namespace, pod.name);
    rec.image = pod.image.clone();
    let (ns, c) = (src.namespace.as_str(), src.container.as_str());
    if let Ok(v) = kube::exec_wait(
        ns,
        &pod.name,
        c,
        &["tar".into(), "--version".into()],
        Duration::from_secs(20),
    ) {
        rec.tools.extend(v.lines().next().map(str::to_owned));
    }

    let mut warnings = Vec::new();
    let asked = Instant::now();
    let pre = src.pre.iter().try_for_each(|h| hook(ns, &pod.name, c, h));
    let copied = pre.and_then(|()| {
        let mut child = kube::exec_stream(ns, &pod.name, c, &tar_argv(src))?;
        let stderr = kube::drain(child.stderr.take());
        let stdout = child.stdout.take().context("kubectl exec has no stdout")?;
        let limit = (!src.post.is_empty()).then(|| HOLD_LIMIT.saturating_sub(asked.elapsed()));
        let watch = kube::Watchdog::start(child.id(), STALL, limit);
        let written = archive::write(watch.reader(stdout), &archive_path, &compression);
        let end = kube::finish(&mut child, stderr, written.is_err(), watch.ended())?;
        if let Some(why) = watch.stop() {
            bail!("tar in {} {why} and was killed", pod.name);
        }
        let written = written.with_context(|| format!("tar in {}: {end}", pod.name))?;
        match end.status.code() {
            Some(0) => {}
            // GNU tar: some files changed while being read; the archive is whole.
            Some(1) => warnings.push(format!("tar: {}", end.stderr)),
            _ => bail!("tar in {}: {end}", pod.name),
        }
        Ok(written)
    });
    // A post hook that fails cannot vouch for the hold the copy needed. FAILED also keeps
    // the row due, so the next hourly run holds and releases again.
    let mut problems = Vec::new();
    for h in &src.post {
        if let Err(e) = hook(ns, &pod.name, c, h) {
            problems.push(format!("post hook {e}"));
        }
    }
    let written = match copied {
        Ok(w) if problems.is_empty() => w,
        copied => {
            let _ = fs::remove_file(&archive_path);
            if let Err(e) = copied {
                problems.insert(0, format!("{e:#}"));
            }
            bail!(problems.join("; "));
        }
    };

    rec.bytes = written.bytes;
    rec.sha256 = written.sha256;
    let expect = t
        .verification
        .as_ref()
        .map(|v| v.expect.as_slice())
        .unwrap_or_default();
    for want in expect {
        let want = want.trim_end_matches('/');
        if !written.entries.iter().any(|e| e == want) {
            warnings.push(format!("the archive has no {want}"));
        }
    }
    Ok(warnings)
}

/// Paths asked for in one exec: they travel in its URL.
const BATCH: usize = 100;
/// How often one batch is asked for before the run fails.
const TRIES: u32 = 4;

/// Adds what the source holds and `root` lacks, and checks every object there.
fn copy_objects(
    t: &BackupTarget,
    src: &PodExecSource,
    root: &Path,
    dir: &Path,
    rec: &mut BackupRecord,
) -> Result<Warnings> {
    let [from] = src.paths.as_slice() else {
        bail!("an ADDITIVE source is one path");
    };
    let from = from.trim_end_matches('/');
    let pod = source_pod(t, src)?;
    rec.source = format!("pod/{}/{}", src.namespace, pod.name);
    rec.image = pod.image.clone();
    let (ns, c) = (src.namespace.as_str(), src.container.as_str());
    let find = ["find", from, "-type", "f"].map(String::from);
    let listed = kube::exec_wait(ns, &pod.name, c, &find, STALL)?;
    let source: BTreeMap<String, &str> = listed
        .lines()
        .filter_map(|p| objects::oid_of(from, p).map(|o| (o, p)))
        .collect();
    if source.is_empty() {
        bail!("{from} in {} holds no objects", pod.name);
    }

    let mut held = objects::held(root)?;
    let lacking: Vec<(&str, &String)> = source
        .iter()
        .filter(|(o, _)| !held.good.contains_key(*o))
        .map(|(o, p)| (p.trim_start_matches('/'), o))
        .collect();
    let mut refused = Vec::new();
    for batch in lacking.chunks(BATCH) {
        let mut tries = 1;
        refused.extend(loop {
            let want = batch
                .iter()
                .filter(|(_, o)| !held.good.contains_key(*o))
                .copied()
                .collect();
            match fetch_batch(ns, &pod.name, c, root, want, &mut held) {
                Ok(refused) => break refused,
                Err(e) if tries < TRIES => {
                    println!("{}: asking again for what is missing: {e:#}", t.name);
                    std::thread::sleep(Duration::from_secs(1 << (tries - 1)));
                    tries += 1;
                }
                Err(e) => return Err(e),
            }
        });
    }
    println!(
        "{}: {} objects held, {} added",
        t.name,
        held.good.len(),
        lacking.len() - refused.len()
    );
    (rec.sha256, rec.bytes) = objects::write_index(dir, &held.good)?;

    let mut warnings = Vec::new();
    let mut note =
        |what: &str, oids: Vec<&String>| warnings.extend(objects::name_some(what, &oids));
    note("damaged in the source", refused.iter().collect());
    note(
        "damaged here, with no good copy in the source",
        held.damaged
            .iter()
            .filter(|o| !held.good.contains_key(*o))
            .collect(),
    );
    if t.verification.as_ref().is_some_and(|v| v.lfs_pointers) {
        let needed = objects::needed(Path::new("."))?;
        note(
            "needed by main and not held",
            needed
                .iter()
                .filter(|o| !held.good.contains_key(*o))
                .collect(),
        );
        note(
            "needed by main and gone from the source",
            needed.iter().filter(|o| !source.contains_key(*o)).collect(),
        );
    }
    for want in t.verification.iter().flat_map(|v| &v.expect) {
        let want = want.trim_matches('/');
        if !listed.lines().any(|p| p.trim_start_matches('/') == want) {
            warnings.push(format!("the source has no {want}"));
        }
    }
    Ok(warnings)
}

/// Stores every object in `want`, or fails with those that arrived whole kept.
/// Returns the ones whose bytes in the source are not that object.
fn fetch_batch(
    ns: &str,
    pod: &str,
    container: &str,
    root: &Path,
    mut want: BTreeMap<&str, &String>,
    held: &mut objects::Held,
) -> Result<Vec<String>> {
    let mut refused = Vec::new();
    if want.is_empty() {
        return Ok(refused);
    }
    let mut argv: Vec<String> = ["tar", "-cf", "-", "-C", "/"].map(String::from).into();
    argv.extend(want.keys().map(|p| (*p).to_owned()));
    let mut child = kube::exec_stream(ns, pod, container, &argv)?;
    let stderr = kube::drain(child.stderr.take());
    let stdout = child.stdout.take().context("kubectl exec has no stdout")?;
    let watch = kube::Watchdog::start(child.id(), STALL, None);
    let stored = store_batch(watch.reader(stdout), root, &mut want, &mut refused, held);
    let end = kube::finish(&mut child, stderr, stored.is_err(), watch.ended())?;
    if let Some(why) = watch.stop() {
        bail!("tar in {pod} {why} and was killed");
    }
    stored.with_context(|| format!("tar in {pod}: {end}"))?;
    if !end.status.success() || !want.is_empty() {
        bail!(
            "tar in {pod}: {}, {} objects did not arrive: {}",
            end.status,
            want.len(),
            end.stderr
        );
    }
    Ok(refused)
}

/// Stores each wanted entry of a tar stream, taking it off `want`.
fn store_batch(
    stream: impl std::io::Read,
    root: &Path,
    want: &mut BTreeMap<&str, &String>,
    refused: &mut Vec<String>,
    held: &mut objects::Held,
) -> Result<()> {
    let mut archive = tar::Archive::new(stream);
    for entry in archive.entries().context("read the tar stream")? {
        let mut entry = entry.context("read the tar stream")?;
        let path = entry.path()?.to_string_lossy().into_owned();
        let Some(oid) = want.remove(path.as_str()) else {
            continue;
        };
        let size = entry.size();
        if objects::put(root, oid, &mut entry)? {
            held.good.insert(oid.clone(), size);
        } else {
            refused.push(oid.clone());
        }
    }
    std::io::copy(&mut archive.into_inner(), &mut std::io::sink())?;
    Ok(())
}

/// The post hooks alone, for a job cancelled or timed out mid-copy.
pub fn post_only(t: &BackupTarget) -> Result<()> {
    let Some(src) = &t.pod_exec else {
        return Ok(());
    };
    let pod = source_pod(t, src)?;
    src.post
        .iter()
        .try_for_each(|h| hook(&src.namespace, &pod.name, &src.container, h))
}

pub fn run(t: &BackupTarget, d: &BackupDestination, env: &Env) -> Result<Ran> {
    let host = d.host.as_ref().context("destination has no host")?;
    let target_dir = Path::new(&host.path).join(&t.name);
    fs::create_dir_all(&target_dir).with_context(|| format!("create {}", target_dir.display()))?;
    let started = Timestamp::now();
    let stamp = store::stamp(started);
    let partial = target_dir.join(format!("{stamp}{}", store::PARTIAL));
    fs::create_dir(&partial).with_context(|| format!("create {}", partial.display()))?;

    let mut rec = BackupRecord {
        manifest_version: 1,
        target: t.name.clone(),
        started_at: started.to_string(),
        location: format!("{}:{}/", host.host, target_dir.join(&stamp).display()),
        compression: d.compression,
        encryption: d.encryption.clone(),
        run_url: env.run_url.clone(),
        tools: env.tools.clone(),
        ..Default::default()
    };
    let result = match (t.source_kind(), &t.pod_exec) {
        (kbve_proto::kbve::platform::v1::BackupSourceKind::PodExec, Some(src)) => {
            if objects::additive(d) {
                copy_objects(t, src, &target_dir.join(objects::DIR), &partial, &mut rec)
            } else {
                copy_pod_exec(t, src, d, &partial, &mut rec)
            }
        }
        (kind, _) => Err(anyhow!("this engine does not copy {}", kind.as_str_name())),
    };
    let outcome = match result {
        Ok(w) if w.is_empty() => BackupOutcome::Succeeded,
        Ok(w) => {
            rec.error = Some(w.join("; "));
            BackupOutcome::Degraded
        }
        Err(e) => {
            rec.error = Some(format!("{e:#}"));
            BackupOutcome::Failed
        }
    };
    rec.set_outcome(outcome);
    rec.finished_at = Timestamp::now().to_string();

    let manifest = serde_json::to_string_pretty(&kbve_proto::json::to_value(&rec)?)? + "\n";
    fs::write(partial.join(store::MANIFEST), manifest)?;
    fs::rename(&partial, target_dir.join(&stamp))?;

    let pruned = match (outcome, &d.retention) {
        (BackupOutcome::Succeeded, Some(r)) => store::prune(&target_dir, r, Timestamp::now()),
        _ => Ok(Vec::new()),
    };
    Ok(Ran {
        record: rec,
        pruned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_holds_a_little_longer_than_the_longest_copy() {
        // The readers manifest is each deployment's own and is not committed here.
        let Some(gate) = std::env::var_os("BACKUP_READERS_FILE") else {
            eprintln!("BACKUP_READERS_FILE is not set: the gate's hold time is not checked");
            return;
        };
        let text = fs::read_to_string(gate).unwrap();
        let held: u64 = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("HOLD_SECONDS = "))
            .unwrap()
            .parse()
            .unwrap();
        let spare = held.checked_sub(HOLD_LIMIT.as_secs()).unwrap();
        assert!((120..=600).contains(&spare), "{spare}s");
    }

    #[test]
    fn tar_excludes_sit_under_each_member() {
        let src = PodExecSource {
            paths: vec!["/data/".into()],
            exclude: vec!["backups".into(), "logs/".into()],
            ..Default::default()
        };
        assert_eq!(
            tar_argv(&src).join(" "),
            "tar -cf - --numeric-owner --anchored --exclude=data/backups --exclude=data/logs -C / data"
        );
    }

    #[test]
    fn a_source_without_excludes_asks_nothing_busybox_tar_lacks() {
        let src = PodExecSource {
            paths: vec!["/data/lfs".into()],
            ..Default::default()
        };
        assert_eq!(
            tar_argv(&src).join(" "),
            "tar -cf - --numeric-owner -C / data/lfs"
        );
    }
}
