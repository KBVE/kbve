//! Tells the master when a merge request waiting on it finishes its pipeline or falls
//! behind main, hands it issues dispatched from Discord, unblocks issues, and cleans up
//! finished worktrees.

use super::forge::{self, HeadPipeline};
use super::master::MASTER_SESSION;
use super::{cleanup, dispatch, relay, tmux, unblock};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(60);
const WATCHED: [&str; 2] = ["status::needs-review", "status::approved"];
const SEEN_FILE: &str = "pipelines-seen.json";
const TROUBLE_FILE: &str = "merges-seen.json";
const UNBLOCK_EVERY: Duration = Duration::from_secs(300);
const ROTATE_EVERY: Duration = Duration::from_secs(600);

/// Says a voice_lines.txt event with its fields.
pub type Announce = fn(&str, &[(&str, String)]);

pub fn spawn(announce: Announce) {
    std::thread::spawn(move || {
        let mut seen = load_seen(SEEN_FILE);
        let mut trouble = load_seen(TROUBLE_FILE);
        let mut queue = cleanup::load();
        let mut swept: Option<Instant> = None;
        let mut since: Option<String> = None;
        let mut rotated = Instant::now();
        loop {
            cleanup::note_sessions(&mut queue);
            if let Err(e) = tick(
                announce,
                &mut seen,
                &mut trouble,
                &mut queue,
                &mut swept,
                &mut since,
            ) {
                log::debug!("pipeline watch: {}", e);
            }
            if rotated.elapsed() >= ROTATE_EVERY {
                rotated = Instant::now();
                rotate();
            }
            std::thread::sleep(EVERY);
        }
    });
}

fn rotate() {
    let Ok(master) = tmux::get_session_metadata(MASTER_SESSION) else {
        return;
    };
    let (Some(repo), Some(path)) = (master.repo, master.worktree) else {
        return;
    };
    if master.agent_type.eq_ignore_ascii_case("claude") {
        match super::reviewers::scale(&repo, &path) {
            Ok(lines) => {
                for line in lines {
                    log::info!("reviewers: {line}");
                }
            }
            Err(e) => log::debug!("reviewer scaling: {}", e),
        }
    }
    if let Err(e) = super::capacity::heartbeat(&repo, &path) {
        log::debug!("rotation: {}", e);
    }
}

fn tick(
    announce: Announce,
    seen: &mut HashMap<u64, String>,
    trouble: &mut HashMap<u64, String>,
    queue: &mut cleanup::Queue,
    swept: &mut Option<Instant>,
    since: &mut Option<String>,
) -> Result<(), String> {
    let Ok(master) = tmux::get_session_metadata(MASTER_SESSION) else {
        return Ok(());
    };
    let Some(repo) = master.repo else {
        return Ok(());
    };
    if let Err(e) = relay::flush() {
        log::debug!("master inbox: {}", e);
    }
    match dispatch::sweep(&repo) {
        Ok(handed) if !handed.is_empty() => log::info!("dispatched from Discord: {handed:?}"),
        Ok(_) => {}
        Err(e) => log::debug!("dispatch sweep: {}", e),
    }
    if swept.is_none_or(|t| t.elapsed() >= UNBLOCK_EVERY) {
        *swept = Some(Instant::now());
        if let Err(e) = unblock::sweep(&repo) {
            log::debug!("unblock sweep: {}", e);
        }
        cleanup::sweep(queue);
    }
    let prs = forge::list_prs(&repo, Some("open"), None, Some(100))?;
    // Pipelines are looked up only for MRs whose pipeline changed since the last tick, from one
    // call, not one per MR; the first tick, and any MR not yet seen, is looked up regardless.
    let started = chrono::Utc::now() - chrono::Duration::seconds(30);
    let changed = match since.as_deref() {
        Some(t) => Some(forge::changed_pipeline_refs(&repo, t)?),
        None => None,
    };
    *since = Some(started.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    let before = seen.clone();
    let trouble_before = trouble.clone();
    for pr in &prs {
        if !pr.labels.iter().any(|l| WATCHED.contains(&l.as_str())) {
            continue;
        }
        if let Some(why) = forge::merge_trouble_of(pr) {
            if trouble.get(&pr.number) != Some(&why) {
                relay::notify_master(&behind(pr.number, &why))?;
                announce("mr-conflict", &[("mr", pr.number.to_string())]);
                trouble.insert(pr.number, why);
            }
        } else {
            trouble.remove(&pr.number);
        }
        let moved = changed
            .as_ref()
            .is_none_or(|refs| touches(refs, pr) || !seen.contains_key(&pr.number));
        if !moved {
            continue;
        }
        let Ok(Some(pipeline)) = forge::head_pipeline(&repo, pr.number) else {
            continue;
        };
        let Some(line) = report(pr.number, &pipeline) else {
            continue;
        };
        let key = format!("{}:{}", pipeline.sha, pipeline.status);
        if seen.get(&pr.number) == Some(&key) {
            continue;
        }
        if let Err(e) = tell(
            pr.number,
            &pipeline,
            &line,
            &repo,
            master.worktree.as_deref(),
        ) {
            // The next tick looks every MR up again, so this one is not missed.
            *since = None;
            save_seen(SEEN_FILE, seen);
            save_seen(TROUBLE_FILE, trouble);
            return Err(e);
        }
        if pipeline.status == "failed" {
            announce("mr-pipeline-failed", &[("mr", pr.number.to_string())]);
        }
        seen.insert(pr.number, key);
    }
    for gone in before
        .keys()
        .filter(|n| !prs.iter().any(|p| p.number == **n))
    {
        if forge::get_pr(&repo, *gone).is_ok_and(|p| p.state.eq_ignore_ascii_case("merged")) {
            announce("mr-merged", &[("mr", gone.to_string())]);
        }
    }
    seen.retain(|n, _| prs.iter().any(|p| p.number == *n));
    trouble.retain(|n, _| prs.iter().any(|p| p.number == *n));
    if *seen != before {
        save_seen(SEEN_FILE, seen);
    }
    if *trouble != trouble_before {
        save_seen(TROUBLE_FILE, trouble);
    }
    Ok(())
}

/// A passed pipeline goes to the MR's reviewer, who merges; anything else to the master, who
/// sends a worker.
fn tell(
    number: u64,
    p: &HeadPipeline,
    line: &str,
    repo: &str,
    path: Option<&str>,
) -> Result<(), String> {
    if let Some(path) = path.filter(|_| p.status == "success") {
        if super::reviewers::any_running()? {
            match super::reviewers::hand(number, line, repo, path) {
                Ok(_) => return Ok(()),
                Err(e) => {
                    tmux::answering()?;
                    log::warn!("!{number} not handed to its reviewer: {e}");
                }
            }
        }
    }
    relay::notify_master(line)
}

/// A changed pipeline ran on this MR's branch or on its merge-request ref.
fn touches(refs: &[String], pr: &forge::ForgePullRequest) -> bool {
    let mr_ref = format!("refs/merge-requests/{}/", pr.number);
    refs.iter()
        .any(|r| r == &pr.head_branch || r.starts_with(&mr_ref))
}

fn behind(number: u64, why: &str) -> String {
    let what = if why == "conflict" {
        "has conflicts with its target branch"
    } else {
        "needs a rebase onto its target branch"
    };
    format!("[handy] !{number} {what}: send a worker back with `handy mr {number}` to rebase it.")
}

fn report(number: u64, p: &HeadPipeline) -> Option<String> {
    let sha: String = p.sha.chars().take(9).collect();
    match p.status.as_str() {
        "success" => Some(format!(
            "[handy] !{number} pipeline passed on {sha}: merge it if a clean review is on {sha}."
        )),
        "failed" => {
            let jobs = if p.failed.is_empty() {
                "see the pipeline".to_string()
            } else {
                p.failed.join(", ")
            };
            Some(format!(
                "[handy] !{number} pipeline failed on {sha} ({jobs}): send a worker back with `handy mr {number}`."
            ))
        }
        "canceled" => Some(format!(
            "[handy] !{number} pipeline was canceled on {sha}: rerun it or send a worker back."
        )),
        _ => None,
    }
}

fn load_seen(file: &str) -> HashMap<u64, String> {
    relay::state_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(file)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_seen(file: &str, seen: &HashMap<u64, String>) {
    if let (Ok(dir), Ok(body)) = (relay::state_dir(), serde_json::to_string(seen)) {
        let _ = std::fs::write(dir.join(file), body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipeline(status: &str, failed: &[&str]) -> HeadPipeline {
        HeadPipeline {
            sha: "2f4b414d8aaaaaaa".to_string(),
            status: status.to_string(),
            failed: failed.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn mr(number: u64, branch: &str, merge_status: Option<&str>) -> forge::ForgePullRequest {
        forge::ForgePullRequest {
            number,
            head_branch: branch.into(),
            merge_status: merge_status.map(str::to_string),
            ..forge::ForgePullRequest::default()
        }
    }

    #[test]
    fn a_pipeline_is_looked_up_only_when_it_moved() {
        let pr = mr(1174, "wt/issue-350", None);
        assert!(touches(&["wt/issue-350".into()], &pr));
        assert!(touches(&["refs/merge-requests/1174/head".into()], &pr));
        assert!(!touches(&["refs/merge-requests/11740/head".into()], &pr));
        assert!(!touches(&["main".into(), "wt/issue-35".into()], &pr));
    }

    #[test]
    fn merge_trouble_comes_from_the_listed_mr() {
        assert_eq!(
            forge::merge_trouble_of(&mr(1, "a", Some("need_rebase"))).as_deref(),
            Some("need_rebase")
        );
        assert_eq!(
            forge::merge_trouble_of(&mr(1, "a", Some("mergeable"))),
            None
        );
        assert_eq!(forge::merge_trouble_of(&mr(1, "a", None)), None);
    }

    #[test]
    fn only_a_finished_pipeline_is_reported() {
        assert!(report(7, &pipeline("running", &[])).is_none());
        assert!(report(7, &pipeline("pending", &[])).is_none());
        let passed = report(7, &pipeline("success", &[])).unwrap();
        assert!(passed.starts_with("[handy] !7 pipeline passed on 2f4b414d8"));
        let failed = report(7, &pipeline("failed", &["rust-lint", "web-test"])).unwrap();
        assert!(failed.contains("(rust-lint, web-test)"));
        assert!(failed.contains("handy mr 7"));
        assert!(behind(7, "conflict").contains("has conflicts"));
        assert!(behind(7, "need_rebase").contains("needs a rebase"));
    }
}
