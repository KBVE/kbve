//! The one rule for removing a worktree: its MR ended after its worker started, that MR or
//! main has its commit, nothing in it is uncommitted, and no session on it is mid-turn.
//! Whatever cannot be found out keeps it. The app applies it to finished workers here.

use super::forge::{self, ForgePullRequest};
use super::master::{in_a_turn, MASTER_SESSION, REVIEWER_SESSION};
use super::{relay, sandbox, tmux, worktree};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const QUEUE_FILE: &str = "worktrees-owned.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Owned {
    pub repo: String,
    #[serde(default)]
    pub held: bool,
    /// Unix time its latest worker started, kept for when the session is gone.
    #[serde(default)]
    pub started: Option<i64>,
}

pub type Queue = BTreeMap<String, Owned>;

pub fn load() -> Queue {
    relay::state_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(QUEUE_FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(queue: &Queue) {
    if let (Ok(dir), Ok(body)) = (relay::state_dir(), serde_json::to_string_pretty(queue)) {
        let _ = std::fs::write(dir.join(QUEUE_FILE), body);
    }
}

fn is_worker(session: &str) -> bool {
    session != MASTER_SESSION && !session.starts_with(REVIEWER_SESSION)
}

/// Queues the worktree of every running worker session.
pub fn note_sessions(queue: &mut Queue) {
    let Ok(sessions) = tmux::list_sessions() else {
        return;
    };
    let mut changed = false;
    for s in sessions.into_iter().filter(|s| is_worker(&s.name)) {
        let Some(meta) = s.metadata else { continue };
        let started = unix_time(&meta.started_at);
        let (Some(path), Some(repo)) = (meta.worktree, meta.repo) else {
            continue;
        };
        if let Some(owned) = queue.get_mut(&path) {
            if started > owned.started {
                (owned.started, owned.held) = (started, false);
                changed = true;
            }
            continue;
        }
        if is_main_checkout(&path) {
            continue;
        }
        let held = false;
        queue.insert(
            path,
            Owned {
                repo,
                held,
                started,
            },
        );
        changed = true;
    }
    if changed {
        save(queue);
    }
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// Not finished, or not known to be.
    Keep(String),
    /// Finished, with work in it that is nowhere else.
    Hold(String),
    Remove {
        delete_branch: bool,
    },
}

/// Every merge request from a branch, in any state.
pub type Mrs<'a> = dyn Fn(&str) -> Result<Vec<ForgePullRequest>, String> + Sync + 'a;

/// Whether the worktree may go. `noted` is when a worker is remembered to have started in it.
pub fn judge(path: &str, noted: Option<i64>, mrs: &Mrs) -> Verdict {
    inspect(path, noted, mrs).unwrap_or_else(Verdict::Keep)
}

fn inspect(path: &str, noted: Option<i64>, mrs: &Mrs) -> Result<Verdict, String> {
    let keep = |why: String| Ok(Verdict::Keep(why));
    let git_dir = PathBuf::from(git(path, &["rev-parse", "--absolute-git-dir"])?);
    if git_dir.join("locked").exists() {
        return keep("it is locked".to_string());
    }
    let branch = git(path, &["symbolic-ref", "--short", "HEAD"])?;
    let sessions = sessions_on(path)?;
    let started = worker_start(&git_dir, noted, &sessions)?;

    let mrs = mrs(&branch)?;
    let Some(mr) = mrs.iter().max_by_key(|m| m.number) else {
        return keep(format!("{branch} has no merge request"));
    };
    if let Some(open) = mrs.iter().find(|m| !m.has_ended()) {
        return keep(format!("!{} is open", open.number));
    }
    let ended = mr.ended_at.as_deref().and_then(unix_time);
    let ended = ended.ok_or_else(|| format!("when !{} ended is not known", mr.number))?;
    if ended <= started {
        return keep(format!("!{} ended before its worker started", mr.number));
    }
    for (session, _) in &sessions {
        if in_a_turn(session)? {
            return keep(format!("{session} is mid-turn"));
        }
    }
    let state = mr.state.to_ascii_lowercase();
    let hold = |what: &str| {
        let why = format!("!{} is {state}, but it has {what}", mr.number);
        Ok(Verdict::Hold(why))
    };
    if leftovers(path)?.is_none() {
        return hold("uncommitted changes");
    }
    if !landed(path, mr)? {
        return hold("commits that are neither in that merge request nor in main");
    }
    Ok(Verdict::Remove {
        delete_branch: state == "merged",
    })
}

/// The worker sessions on a worktree, each with when it started.
fn sessions_on(path: &str) -> Result<Vec<(String, String)>, String> {
    let real = std::fs::canonicalize(path).ok();
    let same = |p: &str| p == path || real.is_some() && std::fs::canonicalize(p).ok() == real;
    let on_it = |s: tmux::TmuxSession| {
        let meta = s
            .metadata
            .filter(|m| m.worktree.as_deref().is_some_and(same))?;
        is_worker(&s.name).then_some((s.name, meta.started_at))
    };
    Ok(tmux::list_sessions()?
        .into_iter()
        .filter_map(on_it)
        .collect())
}

/// When the latest worker started. With none remembered it is when the worktree was made: a
/// later worker is only ever put in it for an MR that is still open.
fn worker_start(
    git_dir: &Path,
    noted: Option<i64>,
    sessions: &[(String, String)],
) -> Result<i64, String> {
    let mut latest = noted.max(made_at(git_dir));
    for (session, started) in sessions {
        let at =
            unix_time(started).ok_or_else(|| format!("when {session} started is not known"))?;
        latest = latest.max(Some(at));
    }
    latest.ok_or_else(|| "when its worker started is not known".to_string())
}

/// The time of the first entry in the worktree's own HEAD log.
fn made_at(git_dir: &Path) -> Option<i64> {
    let log = std::fs::read_to_string(git_dir.join("logs/HEAD")).ok()?;
    let who_and_when = log.lines().next()?.split('\t').next()?;
    who_and_when.split_whitespace().rev().nth(1)?.parse().ok()
}

fn unix_time(at: &str) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    Some(at.timestamp())
}

/// `None` when the worktree has uncommitted work, else the untracked `node_modules` links in
/// it: `.gitignore` names the folder only, and git removes no worktree with one in it.
pub(super) fn leftovers(path: &str) -> Result<Option<Vec<PathBuf>>, String> {
    let status = git_raw(
        path,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )?;
    let mut links = Vec::new();
    for entry in status.split('\0').filter(|e| !e.is_empty()) {
        let link = entry
            .strip_prefix("?? ")
            .map(|name| Path::new(path).join(name))
            .filter(|p| p.ends_with("node_modules") && p.is_symlink());
        match link {
            Some(link) => links.push(link),
            None => return Ok(None),
        }
    }
    Ok(Some(links))
}

/// Whether the worktree's commit is in the MR or in main, asking the remote if need be.
fn landed(path: &str, mr: &ForgePullRequest) -> Result<bool, String> {
    let head = git(path, &["rev-parse", "HEAD"])?;
    if mr.head_sha.as_deref() == Some(head.as_str()) {
        return Ok(true);
    }
    let main = worktree::get_default_branch(path)?;
    let upstream = format!("refs/remotes/origin/{main}");
    let tips = [Some(upstream.as_str()), mr.head_sha.as_deref()];
    let in_any = || {
        tips.iter()
            .flatten()
            .any(|t| contains(path, &head, t) == Ok(true))
    };
    if in_any() {
        return Ok(true);
    }
    let main_ref = format!("+refs/heads/{main}:{upstream}");
    let mr_ref = forge::head_ref(&mr.repo, mr.number);
    git(
        path,
        &["fetch", "-q", "--no-tags", "origin", &main_ref, &mr_ref],
    )?;
    if in_any() {
        return Ok(true);
    }
    let sha = mr.head_sha.as_deref();
    let sha = sha.ok_or_else(|| format!("the head of !{} is not known", mr.number))?;
    Ok(contains(path, &head, &upstream)? || contains(path, &head, sha)?)
}

fn contains(path: &str, commit: &str, tip: &str) -> Result<bool, String> {
    let out = run_git(path, &["merge-base", "--is-ancestor", commit, tip])?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

pub fn sweep(queue: &mut Queue) {
    sweep_with(queue, &forge::prs_for_branch);
}

type Lookup<'a> = dyn Fn(&str, &str) -> Result<Vec<ForgePullRequest>, String> + Sync + 'a;

fn sweep_with(queue: &mut Queue, lookup: &Lookup) {
    let before = queue.clone();
    let paths: Vec<String> = queue.keys().cloned().collect();
    for path in paths {
        if !Path::new(&path).exists() {
            queue.remove(&path);
            continue;
        }
        let owned = queue[&path].clone();
        let line = match judge(&path, owned.started, &|b| lookup(&owned.repo, b)) {
            Verdict::Keep(why) => {
                log::debug!("{path} stays: {why}");
                continue;
            }
            Verdict::Hold(why) => {
                if !owned.held {
                    super::notify::owner("Worktree kept", &format!("{path}: {why}"));
                }
                format!(
                    "[handy] {path} is kept: {why}. The owner decides whether to keep or drop them."
                )
            }
            Verdict::Remove { delete_branch } => {
                match remove(&path, delete_branch, "its merge request ended") {
                    Ok(()) => {
                        log::info!("cleaned up {path}");
                        queue.remove(&path);
                        continue;
                    }
                    Err(e) if tmux::answering().is_err() => {
                        log::debug!("cleanup of {path} waits: {e}");
                        break;
                    }
                    Err(e) if sandbox::noted(&path).map_or(true, |s| !s.is_empty()) => {
                        log::debug!("cleanup of {path} waits: {e}");
                        continue;
                    }
                    Err(e) => {
                        log::warn!("cleanup of {path} failed: {e}");
                        format!("[handy] cleanup of {path} failed: {e}")
                    }
                }
            }
        };
        if !owned.held {
            let _ = relay::notify_master(&line);
            if let Some(o) = queue.get_mut(&path) {
                o.held = true;
            }
        }
    }
    if *queue != before {
        save(queue);
    }
}

/// Ends the sessions on a worktree that was judged finished, then removes it.
pub(super) fn remove(path: &str, delete_branch: bool, why: &str) -> Result<(), String> {
    for (session, _) in sessions_on(path)? {
        end_session(&session, why)?;
    }
    remove_tree(path, delete_branch)
}

/// Removes a worktree that no session is on and no sandbox may write to; uncommitted work in it
/// is an error.
pub(super) fn remove_tree(path: &str, delete_branch: bool) -> Result<(), String> {
    let common = common_dir(path)?;
    let root = Path::new(&common).parent().ok_or("no main checkout")?;
    removable(&root.to_string_lossy(), path, false)?;
    let links = leftovers(path)?.ok_or("it has uncommitted changes")?;
    sandbox::clear(path)?;
    for link in links {
        std::fs::remove_file(&link).map_err(|e| format!("{}: {e}", link.display()))?;
    }
    worktree::remove_worktree(&root.to_string_lossy(), path, false, delete_branch)
}

/// `Err` when a session is on the worktree or git would refuse to remove it, uncommitted work
/// aside. Asked before its sandbox is touched, since a refusal has to leave that running.
pub(super) fn removable(repo: &str, path: &str, force: bool) -> Result<(), String> {
    if let Some((session, _)) = sessions_on(path)?.first() {
        return Err(format!("{session} is working in it"));
    }
    if is_main_checkout(path) || common_dir(path)? != common_dir(repo)? {
        return Err(format!("it is not a worktree of {repo}"));
    }
    let git_dir = git(path, &["rev-parse", "--absolute-git-dir"])?;
    if Path::new(&git_dir).join("locked").exists() {
        return Err("it is locked".to_string());
    }
    let submodule = |l: &str| l.starts_with("160000 ");
    if !force && git(path, &["ls-files", "--stage"])?.lines().any(submodule) {
        return Err("it has submodules".to_string());
    }
    Ok(())
}

fn common_dir(path: &str) -> Result<String, String> {
    git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
}

/// Ends a session for the app, and tells the master unless it was between turns.
pub fn end_session(session: &str, why: &str) -> Result<(), String> {
    let mid_turn = in_a_turn(session);
    let on = tmux::session_metadata(session)?
        .and_then(|m| m.issue_ref)
        .map_or_else(String::new, |r| format!(" ({r})"));
    tmux::kill_session(session)?;
    let state = match mid_turn {
        Ok(false) => return Ok(()),
        Ok(true) => "mid-turn",
        Err(_) => "without knowing whether it was mid-turn",
    };
    if session != MASTER_SESSION {
        let line = format!("[handy] the app ended {session}{on} {state}: {why}.");
        if let Err(e) = relay::notify_master(&line) {
            log::warn!("not reported to the master: {line} {e}");
        }
    }
    Ok(())
}

fn is_main_checkout(path: &str) -> bool {
    let top = git(path, &["rev-parse", "--path-format=absolute", "--git-dir"]);
    let common = common_dir(path);
    top.is_err() || top == common
}

fn run_git(dir: &str, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("git did not run: {e}"))
}

fn git_raw(dir: &str, args: &[&str]) -> Result<String, String> {
    let out = run_git(dir, args)?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(format!("git {}: {}", args[0], said.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git(dir: &str, args: &[&str]) -> Result<String, String> {
    git_raw(dir, args).map(|s| s.trim().to_string())
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::docker_client::stand_in::Docker;
    use super::super::sandbox::{tests::meta, Sandbox};
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    const HOUR: i64 = 3600;
    const NO_SESSIONS: &str = "echo 'no sessions' >&2; exit 1";

    fn now() -> i64 {
        chrono::Utc::now().timestamp()
    }

    fn rfc(at: i64) -> String {
        let at = chrono::DateTime::from_timestamp(at, 0).unwrap();
        at.to_rfc3339()
    }

    /// A repository with a bare origin and one worktree on `wt/issue-1`, in a temporary folder.
    pub(crate) struct Repo {
        dir: tempfile::TempDir,
        pub(crate) tree: String,
    }

    impl Repo {
        pub(crate) fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let at = |name: &str| root.join(name).to_str().unwrap().to_string();
            let (bare, repo, tree) = (at("origin.git"), at("repo"), at("tree"));
            for args in [
                vec!["init", "-q", "--bare", "-b", "main", &bare],
                vec!["init", "-q", "-b", "main", &repo],
            ] {
                git(root.to_str().unwrap(), &args).unwrap();
            }
            commit(&repo, "a");
            git(&repo, &["remote", "add", "origin", &bare]).unwrap();
            git(&repo, &["push", "-q", "origin", "main"]).unwrap();
            git(&repo, &["remote", "set-head", "origin", "main"]).unwrap();
            let add = ["worktree", "add", "-q", "-b", "wt/issue-1", &tree];
            git(&repo, &add).unwrap();
            Repo { dir, tree }
        }

        fn origin(&self) -> String {
            let bare = self.dir.path().join("origin.git");
            bare.to_str().unwrap().to_string()
        }

        fn head(&self) -> String {
            git(&self.tree, &["rev-parse", "HEAD"]).unwrap()
        }

        /// Commits in the worktree and pushes it as the head of `!number`.
        fn push_mr(&self, number: u64) -> String {
            commit(&self.tree, "work");
            let to = format!("HEAD:{}", forge::head_ref("kbve/workspace", number));
            git(&self.tree, &["push", "-q", "origin", &to]).unwrap();
            self.head()
        }

        /// A tmux with one worker on the worktree, its screen showing `screen`.
        fn worker(&self, started: i64, screen: &str) -> StandIn {
            let row = "handy-issue-1-1|||0|||1|||5|||6|||t|||claude";
            StandIn::patient(&format!(
                "case \"$*\" in *list-sessions*) [ -e '{0}.ended' ] || echo '{row}';; \
*kill-session*) touch '{0}.ended';; *capture-pane*) echo '{screen}';; \
*) echo 'HANDY_WORKTREE={0}'; echo 'HANDY_STARTED_AT={1}'; echo 'HANDY_REPO=kbve/workspace'; \
echo 'HANDY_ISSUE_REF=kbve/workspace#1';; esac",
                self.tree,
                rfc(started)
            ))
        }
    }

    fn commit(at: &str, message: &str) {
        let args = "-c user.name=t -c user.email=t@t commit -q --allow-empty -m";
        let args: Vec<&str> = args.split(' ').chain([message]).collect();
        git(at, &args).unwrap();
    }

    pub(crate) fn mr(number: u64, state: &str, ended: Option<i64>, sha: &str) -> ForgePullRequest {
        ForgePullRequest {
            number,
            state: state.to_string(),
            head_branch: "wt/issue-1".to_string(),
            head_sha: Some(sha.to_string()),
            ended_at: ended.map(rfc),
            repo: "kbve/workspace".to_string(),
            ..ForgePullRequest::default()
        }
    }

    fn judged(repo: &Repo, noted: Option<i64>, mrs: &[ForgePullRequest]) -> Verdict {
        judge(&repo.tree, noted, &|branch| {
            assert_eq!(branch, "wt/issue-1");
            Ok(mrs.to_vec())
        })
    }

    fn kept(verdict: Verdict, why: &str) {
        let Verdict::Keep(said) = verdict else {
            panic!("not kept: {verdict:?}");
        };
        assert!(said.contains(why), "{said}");
    }

    fn held(verdict: Verdict, why: &str) {
        let Verdict::Hold(said) = verdict else {
            panic!("not held: {verdict:?}");
        };
        assert!(said.contains(why), "{said}");
    }

    const MERGED: Verdict = Verdict::Remove {
        delete_branch: true,
    };

    #[test]
    fn an_mr_that_ended_before_the_worker_started_removes_nothing() {
        let repo = Repo::new();
        let old = mr(7, "MERGED", Some(now() - HOUR), &repo.head());
        {
            let _none = StandIn::patient(NO_SESSIONS);
            kept(judged(&repo, None, std::slice::from_ref(&old)), "before");
        }
        let later = mr(7, "MERGED", Some(now() + HOUR), &repo.head());
        let ended_between = std::slice::from_ref(&later);
        {
            let _tmux = repo.worker(now() + 2 * HOUR, "idle");
            kept(judged(&repo, None, ended_between), "before");
        }
        let _none = StandIn::patient(NO_SESSIONS);
        kept(
            judged(&repo, Some(now() + 2 * HOUR), ended_between),
            "before",
        );
        assert_eq!(judged(&repo, Some(now()), ended_between), MERGED);
    }

    #[test]
    fn the_sweep_leaves_a_second_worker_on_a_reused_branch_alone() {
        let repo = Repo::new();
        let tmux = repo.worker(now(), "idle");
        let mut queue = Queue::new();
        note_sessions(&mut queue);
        assert!(queue[&repo.tree].started.is_some());
        let first = mr(1451, "MERGED", Some(now() - HOUR), &repo.head());
        sweep_with(&mut queue, &|_, _| Ok(vec![first.clone()]));
        assert!(!tmux.ran("kill-session") && Path::new(&repo.tree).exists());
        assert!(!queue[&repo.tree].held);

        let own = mr(1460, "MERGED", Some(now() + HOUR), &repo.head());
        sweep_with(&mut queue, &|_, _| Ok(vec![first.clone(), own.clone()]));
        assert!(tmux.ran("kill-session") && !Path::new(&repo.tree).exists());
        assert!(queue.is_empty());
    }

    #[test]
    fn only_a_known_end_of_the_last_mr_counts() {
        let repo = Repo::new();
        let _none = StandIn::patient(NO_SESSIONS);
        let (soon, head) = (Some(now() + HOUR), repo.head());
        kept(judged(&repo, None, &[]), "no merge request");
        let open = mr(8, "OPEN", None, &head);
        kept(
            judged(&repo, None, &[mr(7, "MERGED", soon, &head), open.clone()]),
            "!8 is open",
        );
        kept(
            judged(&repo, None, &[open, mr(9, "MERGED", soon, &head)]),
            "!8 is open",
        );
        kept(
            judged(&repo, None, &[mr(7, "CLOSED", None, &head)]),
            "not known",
        );
        kept(
            judge(&repo.tree, None, &|_| Err("offline".into())),
            "offline",
        );
        git(&repo.tree, &["switch", "-q", "--detach"]).unwrap();
        kept(judged(&repo, None, &[mr(7, "MERGED", soon, &head)]), "git");
    }

    #[test]
    fn work_that_is_nowhere_else_holds_the_worktree() {
        let repo = Repo::new();
        let _none = StandIn::patient(NO_SESSIONS);
        let soon = Some(now() + HOUR);
        let pushed = repo.push_mr(7);
        for state in ["MERGED", "CLOSED"] {
            let ended = [mr(7, state, soon, &pushed)];
            let delete_branch = state == "MERGED";
            assert_eq!(
                judged(&repo, None, &ended),
                Verdict::Remove { delete_branch }
            );
            let note = Path::new(&repo.tree).join("note");
            std::fs::write(&note, "x").unwrap();
            held(judged(&repo, None, &ended), "uncommitted");
            assert!(remove_tree(&repo.tree, true).is_err());
            std::fs::remove_file(note).unwrap();
        }
        commit(&repo.tree, "after the merge");
        for state in ["MERGED", "CLOSED"] {
            held(
                judged(&repo, None, &[mr(7, state, soon, &pushed)]),
                "neither in that merge request nor in main",
            );
        }
        assert!(Path::new(&repo.tree).exists());
    }

    #[test]
    fn an_mr_that_grew_elsewhere_is_fetched_and_no_answer_keeps() {
        let repo = Repo::new();
        let _none = StandIn::patient(NO_SESSIONS);
        let soon = Some(now() + HOUR);
        repo.push_mr(7);
        let other = repo.dir.path().join("other");
        let other = other.to_str().unwrap();
        let head_ref = forge::head_ref("kbve/workspace", 7);
        git(&repo.tree, &["clone", "-q", &repo.origin(), other]).unwrap();
        git(other, &["fetch", "-q", "origin", &head_ref]).unwrap();
        git(other, &["switch", "-q", "--detach", "FETCH_HEAD"]).unwrap();
        commit(other, "main merged in");
        let grown = git(other, &["rev-parse", "HEAD"]).unwrap();
        let ended = [mr(7, "MERGED", soon, &grown)];
        kept(judged(&repo, None, &ended), "");
        git(
            other,
            &["push", "-q", "origin", &format!("HEAD:{head_ref}")],
        )
        .unwrap();
        assert_eq!(judged(&repo, None, &ended), MERGED);

        commit(&repo.tree, "unpushed");
        std::fs::rename(repo.origin(), format!("{}.away", repo.origin())).unwrap();
        kept(judged(&repo, None, &ended), "git fetch");
    }

    #[test]
    fn a_node_modules_link_alone_keeps_nothing() {
        let repo = Repo::new();
        let _none = StandIn::patient(NO_SESSIONS);
        let target = repo.dir.path().join("packages");
        std::fs::create_dir_all(target.join("react")).unwrap();
        let nested = Path::new(&repo.tree).join("apps/web");
        std::fs::create_dir_all(&nested).unwrap();
        std::os::unix::fs::symlink(&target, Path::new(&repo.tree).join("node_modules")).unwrap();
        std::os::unix::fs::symlink(&target, nested.join("node_modules")).unwrap();
        let ended = [mr(7, "MERGED", Some(now() + HOUR), &repo.head())];
        assert_eq!(judged(&repo, None, &ended), MERGED);

        let real = Path::new(&repo.tree).join("lib/node_modules");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("x.js"), "x").unwrap();
        held(judged(&repo, None, &ended), "uncommitted");
        std::fs::remove_file(real.join("x.js")).unwrap();

        assert_eq!(remove_tree(&repo.tree, true), Ok(()));
        assert!(!Path::new(&repo.tree).exists());
        assert!(target.join("react").exists(), "only the links go");
    }

    #[test]
    fn a_session_mid_turn_keeps_its_worktree_and_ending_one_is_reported() {
        let repo = Repo::new();
        let ended = [mr(7, "MERGED", Some(now() + HOUR), &repo.head())];
        let tmux = repo.worker(now(), "esc to interrupt");
        kept(judged(&repo, None, &ended), "handy-issue-1-1 is mid-turn");
        assert!(!tmux.ran("kill-session"));
        assert!(remove_tree(&repo.tree, true).is_err(), "a session is on it");

        assert_eq!(end_session("handy-issue-1-1", "a test asked"), Ok(()));
        let said = relay::queued_lines(&relay::state_dir().unwrap()).join("\n");
        assert!(
            said.contains("ended handy-issue-1-1 (kbve/workspace#1) mid-turn: a test asked."),
            "{said}"
        );
        drop(tmux);
        std::fs::remove_file(format!("{}.ended", repo.tree)).unwrap();
        let _tmux = repo.worker(now(), "idle");
        assert_eq!(end_session("handy-issue-1-1", "a quiet end"), Ok(()));
        let said = relay::queued_lines(&relay::state_dir().unwrap()).join("\n");
        assert!(!said.contains("a quiet end"), "{said}");
    }

    #[test]
    fn a_worktree_stays_while_its_sandbox_may_run_and_goes_once_docker_answers() {
        let repo = Repo::new();
        let started = now();
        let tmux = repo.worker(started, "idle");
        let meta = meta(&repo.tree, "handy-issue-1-1", &rfc(started));
        let sandbox = Sandbox::of("handy-sandbox-1", &meta);
        sandbox.note(&repo.tree).unwrap();
        let mut queue = Queue::new();
        note_sessions(&mut queue);
        let ended = mr(7, "MERGED", Some(now() + HOUR), &repo.head());
        let sweep = |queue: &mut Queue| sweep_with(queue, &|_, _| Ok(vec![ended.clone()]));
        let tree = Path::new(&repo.tree);

        let docker = Docker::new(NEVER);
        for _ in 0..2 {
            sweep(&mut queue);
            assert!(tmux.ran("kill-session") && tree.exists());
            assert!(!queue[&repo.tree].held);
        }
        let root = repo.dir.path().join("repo");
        let root = root.to_str().unwrap();
        assert!(worktree::remove_worktree(root, &repo.tree, true, true).is_err());
        assert!(tree.exists());
        drop(docker);

        let docker = Docker::new("[ \"$1\" != ps ] || echo 'c1|handy-sandbox-1|running|'");
        sweep(&mut queue);
        assert!(docker.calls().last().unwrap().ends_with("rm -f c1"));
        assert!(!tree.exists() && queue.is_empty());
    }

    #[test]
    fn a_refused_removal_leaves_the_sandbox_running() {
        let repo = Repo::new();
        let started = now();
        let meta = meta(&repo.tree, "handy-issue-1-1", &rfc(started));
        let sandbox = Sandbox::of("handy-sandbox-1", &meta);
        sandbox.note(&repo.tree).unwrap();
        let docker = Docker::new("[ \"$1\" != ps ] || echo 'c1|handy-sandbox-1|running|'");
        let root = repo.dir.path().join("repo");
        let root = root.to_str().unwrap();
        let refused = |path: &str, force: bool, why: &str| {
            let said = worktree::remove_worktree(root, path, force, true).unwrap_err();
            assert!(said.contains(why), "{said}");
            assert!(docker.calls().is_empty() && Path::new(&repo.tree).exists());
            assert_eq!(sandbox::noted(&repo.tree).unwrap().len(), 1);
        };
        let link = repo.dir.path().join("link");
        std::os::unix::fs::symlink(&repo.tree, &link).unwrap();
        let suffix = Path::new(&repo.tree).file_name().unwrap();
        {
            let _tmux = repo.worker(started, "idle");
            refused(suffix.to_str().unwrap(), true, "not an absolute path");
            for path in [repo.tree.as_str(), link.to_str().unwrap()] {
                refused(path, false, "handy-issue-1-1 is working in it");
                refused(path, true, "handy-issue-1-1 is working in it");
            }
        }
        {
            let _silent = StandIn::new(NEVER);
            refused(&repo.tree, true, "not answering");
        }
        let _none = StandIn::patient(NO_SESSIONS);
        let elsewhere = repo.origin();
        assert!(worktree::remove_worktree(&elsewhere, &repo.tree, true, true).is_err());
        git(&repo.tree, &["worktree", "lock", &repo.tree]).unwrap();
        refused(&repo.tree, true, "locked");
        assert!(remove_tree(&repo.tree, true).is_err());
        git(&repo.tree, &["worktree", "unlock", &repo.tree]).unwrap();
        let module = format!("160000,{},module", repo.head());
        git(
            &repo.tree,
            &["update-index", "--add", "--cacheinfo", &module],
        )
        .unwrap();
        refused(&repo.tree, false, "submodules");
        git(&repo.tree, &["update-index", "--force-remove", "module"]).unwrap();

        std::fs::write(Path::new(&repo.tree).join("note"), "x").unwrap();
        assert!(remove_tree(&repo.tree, true).is_err());
        refused(&repo.tree, false, "uncommitted");
        assert_eq!(
            worktree::remove_worktree(root, &repo.tree, true, true),
            Ok(())
        );
        assert!(docker.calls().last().unwrap().ends_with("rm -f c1"));
        assert!(!Path::new(&repo.tree).exists());
    }

    #[test]
    fn no_worktree_is_removed_while_the_server_is_silent() {
        let repo = Repo::new();
        let path = repo.tree.as_str();
        let tree = Path::new(path);
        let ended = [mr(7, "MERGED", Some(now() + HOUR), &repo.head())];
        let tmux = StandIn::new(NEVER);
        kept(judged(&repo, None, &ended), "not answering");
        assert!(remove(path, true, "").is_err());
        assert!(tree.exists());
        drop(tmux);

        let row = "handy-issue-1-1|||0|||1|||5|||6|||t|||claude";
        let tmux = StandIn::new(&format!(
            "case \"$*\" in *list-sessions*) echo '{row}';; *kill-session*) {NEVER};; \
*) echo 'HANDY_WORKTREE={path}';; esac"
        ));
        assert!(remove(path, true, "").is_err());
        assert!(tmux.ran("kill-session") && tree.exists());
        drop(tmux);

        let unread = StandIn::new(&format!(
            "case \"$*\" in *list-sessions*) echo '{row}';; *) kill -9 $$;; esac"
        ));
        kept(judged(&repo, None, &ended), "");
        assert!(remove(path, true, "").is_err());
        assert!(!unread.ran("kill-session") && tree.exists());
        drop(unread);

        let _none = StandIn::patient(NO_SESSIONS);
        assert_eq!(remove(path, true, ""), Ok(()));
        assert!(!tree.exists());
    }
}
