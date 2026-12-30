//! Unionize: every worker records its progress on its issue or merge request and ends
//! its own session; the master, which does no work, is closed once they are gone.

use super::agent_refs::{parse_ref, RefKind};
use super::forge::{Forge, RepoRef};
use super::master::{handy_bin_dir, MASTER_SESSION};
use super::tmux;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(15);
/// How long the master waits for its workers before it is closed anyway.
const MASTER_WAIT: Duration = Duration::from_secs(45 * 60);

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct UnionizeResult {
    /// Workers told to wrap up.
    pub notified: Vec<String>,
    /// Sessions that did not get the order, left as they are.
    pub skipped: Vec<String>,
    /// Workers that may or may not have got the order.
    pub unknown: Vec<String>,
    /// Whether a running master was told and will be closed after its workers.
    pub master: bool,
}

/// The comment command for a ref, so the note lands on the right item and forge.
fn comment_command(issue_ref: &str) -> Option<String> {
    let (repo, kind, number) = parse_ref(issue_ref)?;
    let r = RepoRef::parse(&repo);
    Some(match (r.forge, kind) {
        (Forge::GitLab, RefKind::Issue) => {
            format!("glab issue note {number} -R {} -m <text>", r.path)
        }
        (Forge::GitLab, RefKind::Mr) => format!("glab mr note {number} -R {} -m <text>", r.path),
        (Forge::GitHub, RefKind::Issue) => {
            format!("gh issue comment {number} -R {} --body <text>", r.path)
        }
        (Forge::GitHub, RefKind::Mr) => {
            format!("gh pr comment {number} -R {} --body <text>", r.path)
        }
    })
}

pub fn worker_order(session: &str, issue_ref: Option<&str>, handy: &str) -> String {
    let record = match issue_ref.and_then(|r| comment_command(r).map(|c| (r, c))) {
        Some((r, cmd)) => format!(
            "2) Post one comment on {r} with `{cmd}`: what is done, what is left, the branch, and how to resume."
        ),
        None => "2) Record what is done and what is left where this work is tracked.".to_string(),
    };
    format!(
        "Unionize: the owner is wrapping up every session. Start nothing new. \
1) Commit what you have and push it to your own branch, never main; a WIP commit is fine. \
{record} \
3) Then end this session with `{handy} stop {session}`."
    )
}

const MASTER_ORDER: &str = "Unionize: every worker is recording its progress on its issue or \
merge request and ending its own session. Do no work and spawn nothing. Reply with one line \
naming anything only the owner can decide; the app closes this session once the workers are gone.";

/// Sends the orders and returns at once; the master is closed from a background thread.
pub fn unionize() -> Result<UnionizeResult, String> {
    let handy = handy_bin_dir()
        .map_err(|e| format!("handy shim: {}", e))?
        .join("handy");
    let handy = super::forge::shell_quote(&handy.to_string_lossy());
    let mut result = UnionizeResult {
        notified: vec![],
        skipped: vec![],
        unknown: vec![],
        master: false,
    };
    let sessions = tmux::list_sessions()?;
    let master = sessions.iter().any(|s| s.name == MASTER_SESSION);
    for s in sessions {
        if s.name == MASTER_SESSION
            || s.name.starts_with(super::master::REVIEWER_SESSION)
            || s.name.starts_with(super::research::RESEARCH_SESSION)
            || !s.name.starts_with(tmux::HANDY_PREFIX)
        {
            continue;
        }
        if !tmux::pane_runs_agent(&s.name)? {
            result.skipped.push(s.name);
            continue;
        }
        let issue_ref = s.metadata.as_ref().and_then(|m| m.issue_ref.as_deref());
        match tmux::type_line(&s.name, &worker_order(&s.name, issue_ref, &handy)) {
            Ok(()) => result.notified.push(s.name),
            Err(e) => {
                log::warn!("unionize: {}: {e}", s.name);
                match e {
                    tmux::Unsent::Unknown(_) => result.unknown.push(s.name),
                    _ => result.skipped.push(s.name),
                }
            }
        }
    }
    if master && tmux::pane_runs_agent(MASTER_SESSION)? {
        tmux::type_line(MASTER_SESSION, MASTER_ORDER)?;
        result.master = true;
        let workers = [&result.notified[..], &result.unknown].concat();
        std::thread::spawn(move || close_master_after(&workers));
    }
    Ok(result)
}

fn close_master_after(workers: &[String]) {
    let deadline = Instant::now() + MASTER_WAIT;
    while Instant::now() < deadline {
        if all_gone(workers) {
            break;
        }
        std::thread::sleep(POLL);
    }
    if let Err(e) = tmux::kill_session(MASTER_SESSION) {
        log::warn!("unionize: closing the master: {}", e);
    }
    for session in super::master::live_reviewers().unwrap_or_default() {
        let _ = tmux::kill_session(&session);
    }
}

/// Whether tmux says none of the workers is left; false when it does not answer.
fn all_gone(workers: &[String]) -> bool {
    tmux::list_sessions().is_ok_and(|live| !live.iter().any(|s| workers.contains(&s.name)))
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn workers_are_not_gone_because_the_server_is_silent() {
        let tmux = StandIn::new(NEVER);
        assert!(!all_gone(&["handy-issue-1-1".to_string()]));
        drop(tmux);
        let _none = StandIn::patient("echo 'no sessions' >&2; exit 1");
        assert!(all_gone(&["handy-issue-1-1".to_string()]));
    }

    #[test]
    fn a_worker_is_told_where_to_record_and_how_to_leave() {
        let order = worker_order("handy-mr-7-1", Some("kbve/workspace!7"), "'/b/handy'");
        assert!(order.contains("never main"), "{order}");
        assert!(
            order.contains("glab mr note 7 -R kbve/workspace"),
            "{order}"
        );
        assert!(order.contains("'/b/handy' stop handy-mr-7-1"), "{order}");
        let gh = worker_order("w", Some("github.com/kbve/kbve#3"), "h");
        assert!(gh.contains("gh issue comment 3 -R kbve/kbve"), "{gh}");
        let loose = worker_order("w", None, "h");
        assert!(loose.contains("where this work is tracked"), "{loose}");
    }
}
