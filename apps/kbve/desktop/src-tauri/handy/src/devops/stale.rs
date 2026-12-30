//! Worktrees left behind: untouched for a day, held by no session and finished by the rule in
//! `cleanup`, or with their directory missing.

use super::cleanup::{self, Mrs, Verdict};
use super::forge;
use super::tmux;
use super::worktree::{self, WorktreeInfo};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use std::process::Command;

/// Untouched this long is worth a look, though never removed on that alone.
const UNTOUCHED_DAYS: i64 = 14;
/// A worktree touched more recently than this may be a live agent's fresh checkout.
const QUIET_HOURS: i64 = 24;
const SCAN_THREADS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct WorktreeHealth {
    pub path: String,
    pub branch: Option<String>,
    /// HEAD is already in the remote default branch.
    pub merged: bool,
    /// The branch's upstream was deleted, as a merged MR leaves it.
    pub upstream_gone: bool,
    /// The directory no longer exists.
    pub missing: bool,
    /// Uncommitted or untracked files; looked for only where the rest says finished.
    pub dirty: bool,
    /// The handy session working in it, if any.
    pub in_use: Option<String>,
    /// Days since its last commit.
    pub idle_days: Option<i64>,
    /// Hours since git last touched its index or HEAD.
    pub quiet_hours: Option<i64>,
    /// Safe to remove: unheld and finished.
    pub stale: bool,
    /// Why one that looked finished stays.
    #[serde(default)]
    pub kept_for: Option<String>,
}

fn git(dir: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()
}

fn git_text(dir: &str, args: &[&str]) -> Option<String> {
    let out = git(dir, args).filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn held_worktrees() -> Result<Vec<(String, String)>, String> {
    Ok(tmux::list_sessions()?
        .into_iter()
        .filter_map(|s| {
            let path = s.metadata?.worktree?;
            Some((path, s.name))
        })
        .collect())
}

fn gone_branches(repo_path: &str) -> Vec<String> {
    git_text(
        repo_path,
        &[
            "for-each-ref",
            "--format=%(refname:short) %(upstream:track)",
            "refs/heads",
        ],
    )
    .unwrap_or_default()
    .lines()
    .filter(|l| l.ends_with("[gone]"))
    .filter_map(|l| l.split_whitespace().next().map(str::to_string))
    .collect()
}

pub fn assess(repo_path: &str) -> Result<Vec<WorktreeHealth>, String> {
    let repo = origin(repo_path)?;
    assess_quiet(repo_path, QUIET_HOURS, &|b| forge::prs_for_branch(&repo, b))
}

fn origin(repo_path: &str) -> Result<String, String> {
    git_text(repo_path, &["remote", "get-url", "origin"])
        .ok_or_else(|| "the checkout has no origin".to_string())
}

fn assess_quiet(
    repo_path: &str,
    quiet_hours: i64,
    mrs: &Mrs,
) -> Result<Vec<WorktreeHealth>, String> {
    let base = format!("origin/{}", worktree::get_default_branch(repo_path)?);
    let held = held_worktrees()?;
    let gone = gone_branches(repo_path);
    let now = chrono::Utc::now().timestamp();
    let list: Vec<WorktreeInfo> = worktree::list_worktrees(repo_path)?
        .into_iter()
        .filter(|w| !w.is_main)
        .collect();
    let chunk = list.len().div_ceil(SCAN_THREADS).max(1);
    Ok(std::thread::scope(|scope| {
        let handles: Vec<_> = list
            .chunks(chunk)
            .map(|part| {
                let (base, held, gone) = (&base, &held, &gone);
                scope.spawn(move || {
                    part.iter()
                        .map(|w| health(repo_path, base, w, held, gone, now, quiet_hours, mrs))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    }))
}

/// Hours since git last wrote the worktree's index or HEAD log, read before any status.
fn quiet_hours_of(path: &str, now: i64) -> Option<i64> {
    let gitdir = git_text(path, &["rev-parse", "--absolute-git-dir"])?;
    let newest = ["index", "logs/HEAD", "HEAD"]
        .iter()
        .filter_map(|f| {
            std::fs::metadata(Path::new(&gitdir).join(f))
                .ok()?
                .modified()
                .ok()
        })
        .max()?;
    let secs = newest.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((now - secs) / 3600)
}

#[allow(clippy::too_many_arguments)]
fn health(
    repo_path: &str,
    base: &str,
    w: &WorktreeInfo,
    held: &[(String, String)],
    gone: &[String],
    now: i64,
    quiet_min: i64,
    mrs: &Mrs,
) -> WorktreeHealth {
    let missing = w.is_prunable || !Path::new(&w.path).is_dir();
    let quiet_hours = (!missing).then(|| quiet_hours_of(&w.path, now)).flatten();
    let merged = !missing
        && !w.head.is_empty()
        && git(repo_path, &["merge-base", "--is-ancestor", &w.head, base])
            .is_some_and(|o| o.status.success());
    let upstream_gone = w.branch.as_ref().is_some_and(|b| gone.contains(b));
    let idle_days = (!missing)
        .then(|| git_text(&w.path, &["log", "-1", "--format=%ct"]))
        .flatten()
        .and_then(|t| t.parse::<i64>().ok())
        .map(|t| (now - t) / 86_400);
    let in_use = held
        .iter()
        .find(|(p, _)| p == &w.path)
        .map(|(_, s)| s.clone());
    let quiet = quiet_hours.is_some_and(|h| h >= quiet_min);
    let candidate = !missing && in_use.is_none() && quiet && (merged || upstream_gone);
    let dirty = candidate && !matches!(cleanup::leftovers(&w.path), Ok(Some(_)));
    let verdict = (candidate && !dirty).then(|| {
        let noted = cleanup::load().get(&w.path).and_then(|o| o.started);
        cleanup::judge(&w.path, noted, mrs)
    });
    let finished = matches!(verdict, Some(Verdict::Remove { .. }));
    let stale = !w.is_locked && in_use.is_none() && (missing || finished);
    let kept_for = match verdict {
        Some(Verdict::Keep(why) | Verdict::Hold(why)) => Some(why),
        _ => None,
    };
    WorktreeHealth {
        path: w.path.clone(),
        branch: w.branch.clone(),
        merged,
        upstream_gone,
        missing,
        dirty,
        in_use,
        idle_days,
        quiet_hours,
        stale,
        kept_for,
    }
}

/// Whether a worktree is worth surfacing at all, stale or only long untouched.
pub fn worth_showing(h: &WorktreeHealth) -> bool {
    h.stale || h.idle_days.is_some_and(|d| d >= UNTOUCHED_DAYS)
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CleanResult {
    pub removed: Vec<String>,
    /// Paths left in place, with why.
    pub kept: Vec<(String, String)>,
}

/// Removes the given worktrees that are still stale now; anything else is kept.
pub fn clean(repo_path: &str, paths: &[String]) -> Result<CleanResult, String> {
    let repo = origin(repo_path)?;
    clean_quiet(repo_path, paths, QUIET_HOURS, &|b| {
        forge::prs_for_branch(&repo, b)
    })
}

fn clean_quiet(
    repo_path: &str,
    paths: &[String],
    quiet: i64,
    mrs: &Mrs,
) -> Result<CleanResult, String> {
    let current = assess_quiet(repo_path, quiet, mrs)?;
    let mut result = CleanResult {
        removed: vec![],
        kept: vec![],
    };
    for path in paths {
        let Some(h) = current.iter().find(|h| &h.path == path) else {
            result
                .kept
                .push((path.clone(), "no longer a worktree".to_string()));
            continue;
        };
        if !h.stale {
            let why = if h.dirty {
                "has uncommitted changes"
            } else if h.in_use.is_some() {
                "a session is working in it"
            } else if h.quiet_hours.is_some_and(|q| q < quiet) {
                "touched in the last day"
            } else if let Some(why) = &h.kept_for {
                why
            } else {
                "its work is not merged"
            };
            result.kept.push((path.clone(), why.to_string()));
            continue;
        }
        if h.missing {
            continue;
        }
        let delete_branch = h.merged || h.upstream_gone;
        match cleanup::remove_tree(path, delete_branch) {
            Ok(()) => result.removed.push(path.clone()),
            Err(e) => result.kept.push((path.clone(), e)),
        }
    }
    worktree::prune_worktrees(repo_path)?;
    let pruned = current
        .iter()
        .filter(|h| h.missing && paths.contains(&h.path));
    result.removed.extend(pruned.map(|h| h.path.clone()));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::cleanup::tests::mr;
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    fn run(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&ok.stderr)
        );
    }

    #[test]
    fn only_clean_merged_worktrees_are_stale_and_removed() {
        let root = std::env::temp_dir().join(format!("kbve-stale-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (remote, repo) = (root.join("remote.git"), root.join("repo"));
        std::fs::create_dir_all(&repo).unwrap();
        run(
            &root,
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                remote.to_str().unwrap(),
            ],
        );
        run(&repo, &["init", "-q", "-b", "main"]);
        run(
            &repo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "a",
            ],
        );
        run(
            &repo,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        run(&repo, &["push", "-q", "origin", "main"]);
        run(&repo, &["fetch", "-q", "origin"]);
        run(&repo, &["remote", "set-head", "origin", "main"]);
        let merged = root.join("repo-merged");
        let ahead = root.join("repo-ahead");
        let dirty = root.join("repo-dirty");
        run(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt/merged",
                merged.to_str().unwrap(),
            ],
        );
        run(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt/ahead",
                ahead.to_str().unwrap(),
            ],
        );
        run(
            &ahead,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "b",
            ],
        );
        run(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt/dirty",
                dirty.to_str().unwrap(),
            ],
        );
        std::fs::write(dirty.join("note"), "x").unwrap();

        let repo_s = repo.to_str().unwrap();
        let head = git_text(repo_s, &["rev-parse", "HEAD"]).unwrap();
        let soon = chrono::Utc::now().timestamp() + 3600;
        let ended = |_: &str| Ok(vec![mr(7, "MERGED", Some(soon), &head)]);
        assert!(
            assess(repo_s).unwrap().iter().all(|h| !h.stale),
            "fresh worktrees are never stale"
        );
        let none = assess_quiet(repo_s, 0, &|_| Ok(vec![])).unwrap();
        assert!(none.iter().all(|h| !h.stale), "no MR is no finished work");
        let found = assess_quiet(repo_s, 0, &ended).unwrap();
        let by = |p: &Path| {
            let canon = p.canonicalize().unwrap();
            found
                .iter()
                .find(|h| {
                    Path::new(&h.path).canonicalize().ok().as_deref() == Some(canon.as_path())
                })
                .unwrap()
                .clone()
        };
        assert!(by(&merged).stale);
        assert!(!by(&ahead).stale && !by(&ahead).merged);
        assert!(by(&dirty).dirty && !by(&dirty).stale);

        let all: Vec<String> = found.iter().map(|h| h.path.clone()).collect();
        let tmux = StandIn::new(NEVER);
        assert!(clean_quiet(repo_s, &all, 0, &ended).is_err());
        assert!(merged.exists(), "no answer is not an unheld worktree");
        drop(tmux);
        let old = |_: &str| Ok(vec![mr(7, "MERGED", Some(1), &head)]);
        let out = clean_quiet(repo_s, &all, 0, &old).unwrap();
        assert!(out.removed.is_empty() && merged.exists());
        let why = |(_, why): &(String, String)| why.contains("before its worker started");
        assert!(out.kept.iter().any(why), "{:?}", out);
        let out = clean_quiet(repo_s, &all, 0, &ended).unwrap();
        assert_eq!(out.removed.len(), 1, "{:?}", out);
        assert_eq!(out.kept.len(), 2, "{:?}", out);
        assert!(!merged.exists() && ahead.exists() && dirty.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
