//! The master session: one coordinating agent that starts and reviews the workers.

use super::forge::{self, shell_quote};
use super::launch;
use super::tmux::{self, AgentMetadata};
use std::path::PathBuf;

pub const MASTER_SESSION: &str = "handy-master";
/// Reviewer sessions are this followed by a number from 1.
pub const REVIEWER_SESSION: &str = "handy-reviewer-";

pub fn reviewer_session(n: u64) -> String {
    format!("{REVIEWER_SESSION}{n}")
}

pub(super) fn reviewer_number(session: &str) -> Option<u64> {
    session.strip_prefix(REVIEWER_SESSION)?.parse().ok()
}

/// Running reviewer sessions, by number.
pub fn live_reviewers() -> Result<Vec<String>, String> {
    let mut live: Vec<u64> = tmux::list_sessions()?
        .iter()
        .filter_map(|s| reviewer_number(&s.name))
        .collect();
    live.sort_unstable();
    live.dedup();
    Ok(live.into_iter().map(reviewer_session).collect())
}

/// A Claude Code pane in a turn shows this.
pub(crate) fn in_a_turn(session: &str) -> Result<bool, String> {
    tmux::get_session_output(session, Some(15)).map(|s| shows_a_turn(&s))
}

pub(crate) fn shows_a_turn(screen: &str) -> bool {
    screen.contains("esc to interrupt")
}

/// The reviewer's opening prompt.
pub const REVIEWER_TASK: &str = "Start: run `handy mrs` and take each MR it marks merge or \
review whose number `handy review --which <mr>` says is yours, newest first, then wait for the \
master or the app to hand you more; one no reviewer holds is not yours until then.";

/// The master's opening prompt. It coordinates through `handy` and waits for the
/// owner before it spawns anyone.
pub fn master_task(repo: &str) -> String {
    let issues = match forge::RepoRef::parse(repo).forge {
        forge::Forge::GitHub => "gh issue list",
        forge::Forge::GitLab => "glab issue list",
    };
    format!(
        "You are the master agent for {repo}, running inside the KBVE desktop app. \
Read AGENTS.md first and follow it: your role is reviewer. You coordinate workers; \
you do not implement issues yourself. \
`handy list` shows every session; `handy spawn <issue>` starts a worker on an issue \
in its own worktree on wt/issue-N, or wt/issue-N-2 once an MR from that one has ended, and the worker ends in a draft MR; \
`handy mr <mr>` sends a worker back to an MR's branch to answer review findings; \
both pick Claude, or Codex when Claude is spent. Review and merging belong to the reviewer \
sessions handy-reviewer-N (<R>): hand each MR ready for review or merge with \
`handy review <mr>`, which sends it to the reviewer that holds it, and act on its reports by sending workers, takeovers \
or the owner what it found. Reports also arrive when an MR's pipeline finishes: hand a pass to \
the reviewer, send a worker back on a failure. When a review says an MR has gone three rounds with \
findings, stop sending workers: start `handy takeover <mr>`, which fixes or answers every \
finding in its own session and reports when done, then review it once more with an engine \
that wrote none of it. Only a review after the takeover that marks it status::blocked goes \
to the owner, with what the reviews still disagree on. \
`handy peek <session>` reads a worker's screen, `handy send <session> <text>` answers it, \
`handy stop <session>` ends it. Find work with `{issues}`. \
Finish before starting: `handy mrs` lists every open MR with its next step, merge, \
fix, review, then the ones to wait on, leave or hand the owner; hand merge and review to the \
reviewer and send workers on fix, \
leaving any MR another session touched recently. Then keep the workers busy without \
waiting to be told: whenever a report arrives or a worker finishes, run `handy capacity`, which says how many may start now and on which \
engine, from each engine's weekly pace, disk, memory and load; start that many with \
`handy spawn` on the issues `handy next` lists, in its order; any that need the owner, \
hardware or a device, `handy skip <issue> <reason>` so the rotation moves past them. \
rareicon, rentearth and unreal share one worker at a time between them, on an issue or an MR: `handy next` leaves \
out all three while one is in use and a second start is refused, so queue that work rather than retrying it. \
When a question needs looking into before it is work, `handy research <question>` starts a \
session that files tickets for the owner to approve. \
The app runs as many reviewers as the queue needs, at least one: `handy review` starts one when the \
rest are full, and an idle one holding no MR is stopped, so do not start reviewers yourself. \
The app also nudges you every ten minutes while slots are free. A worker whose MR waits only on review, its pipeline \
or the owner has nothing left to do: `handy stop` it to free its slot (its worktree and \
MR stay; `handy mr` brings a worker back for findings). The owner may still name \
issues, which go first. Start by summarising the open issues and the running sessions, \
then begin handing out work."
    )
}

/// Directory holding the `handy` shim, put first on the master's PATH. Tests get
/// their own, or a test binary would replace the running app in the shared shim.
pub fn handy_bin_dir() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let name = if cfg!(test) {
        format!("kbve-desktop-bin-test-{}", std::process::id())
    } else {
        "kbve-desktop-bin".to_string()
    };
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("handy");
    let body = format!(
        "#!/bin/sh\nexec {} handy \"$@\"\n",
        shell_quote(&exe.to_string_lossy())
    );
    if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        std::fs::write(&path, body)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(dir)
}

fn master_command(agent_type: &str, repo: &str, repo_path: &str) -> Result<String, String> {
    let task = shell_quote(&master_task(repo));
    let agent = match agent_type.to_lowercase().as_str() {
        "claude" => super::relay::claude_command(
            super::relay::Role::Master,
            MASTER_SESSION,
            &master_task(repo),
        )?,
        "codex" | "openai" => format!("KBVE_AGENT_ROLE=reviewer codex {}", task),
        "gemini" => format!("KBVE_AGENT_ROLE=reviewer gemini-cli {}", task),
        other => return Err(format!("'{}' cannot run the master", other)),
    };
    let bin = handy_bin_dir().map_err(|e| format!("handy shim: {}", e))?;
    Ok(format!(
        "PATH={}:\"$PATH\" HANDY_REPO={} HANDY_REPO_PATH={} {}",
        shell_quote(&bin.to_string_lossy()),
        shell_quote(repo),
        shell_quote(repo_path),
        agent
    ))
}

/// Start the master agent, or report it already runs. A master pane left at a bare
/// shell is replaced. Returns whether a new master was started.
pub fn start_master(repo: &str, repo_path: &str, agent_type: &str) -> Result<bool, String> {
    let exists = tmux::list_sessions()?
        .iter()
        .any(|s| s.name == MASTER_SESSION);
    if exists {
        if tmux::pane_runs_agent(MASTER_SESSION)? {
            return Ok(false);
        }
        tmux::kill_session(MASTER_SESSION)?;
    }

    let command = master_command(agent_type, repo, repo_path)?;
    let metadata = AgentMetadata {
        session: MASTER_SESSION.to_string(),
        issue_ref: None,
        repo: Some(repo.to_string()),
        worktree: Some(repo_path.to_string()),
        agent_type: agent_type.to_string(),
        machine_id: crate::devops::forge::machine_id(),
        started_at: chrono::Utc::now().to_rfc3339(),
    };
    launch::start_session(repo_path, &metadata, &command)?;
    if agent_type.eq_ignore_ascii_case("claude") {
        for n in 1..=super::reviewers::MIN_REVIEWERS {
            if let Err(e) = start_reviewer(&reviewer_session(n), repo, repo_path) {
                log::warn!("reviewer {n} not started: {e}");
            }
        }
    }
    Ok(true)
}

/// Stops the master and starts a fresh one on the same repo, folder and engine, so it
/// takes up the current contract with an empty context. Workers and reviewers keep running.
pub fn restart_master() -> Result<String, String> {
    let meta = tmux::get_session_metadata(MASTER_SESSION)
        .map_err(|e| format!("no master to restart: {e}"))?;
    let repo = meta.repo.ok_or("the master names no repo")?;
    let path = meta.worktree.ok_or("the master names no folder")?;
    tmux::kill_session(MASTER_SESSION)?;
    start_master(&repo, &path, &meta.agent_type)?;
    Ok(format!(
        "master restarted on {repo} with {}",
        meta.agent_type
    ))
}

/// Starts the reviewer beside the master unless one already runs.
pub fn start_reviewer(session: &str, repo: &str, repo_path: &str) -> Result<bool, String> {
    let exists = tmux::list_sessions()?.iter().any(|s| s.name == session);
    if exists {
        if tmux::pane_runs_agent(session)? {
            return Ok(false);
        }
        tmux::kill_session(session)?;
    }
    super::reviewers::forget_stop(session);
    start_beside_master(
        super::relay::Role::Reviewer,
        session,
        REVIEWER_TASK,
        repo,
        repo_path,
    )?;
    Ok(true)
}

/// Starts a Claude session for `role` in the main checkout, with `handy` on its PATH.
pub(super) fn start_beside_master(
    role: super::relay::Role,
    session: &str,
    task: &str,
    repo: &str,
    repo_path: &str,
) -> Result<(), String> {
    let bin = handy_bin_dir().map_err(|e| format!("handy shim: {}", e))?;
    let command = format!(
        "PATH={}:\"$PATH\" HANDY_REPO={} HANDY_REPO_PATH={} {}",
        shell_quote(&bin.to_string_lossy()),
        shell_quote(repo),
        shell_quote(repo_path),
        super::relay::claude_command(role, session, task)?
    );
    let metadata = AgentMetadata {
        session: session.to_string(),
        issue_ref: None,
        repo: Some(repo.to_string()),
        worktree: Some(repo_path.to_string()),
        agent_type: "claude".to_string(),
        machine_id: crate::devops::forge::machine_id(),
        started_at: chrono::Utc::now().to_rfc3339(),
    };
    Ok(launch::start_session(repo_path, &metadata, &command)?)
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn master_runs_as_reviewer_with_handy_on_path() {
        let cmd = master_command("claude", "kbve/workspace", "/tmp/ws").unwrap();
        assert!(cmd.contains("KBVE_AGENT_ROLE=reviewer"), "{}", cmd);
        assert!(
            cmd.contains("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=false"),
            "{}",
            cmd
        );
        assert!(cmd.contains("HANDY_REPO='kbve/workspace'"), "{}", cmd);
        assert!(cmd.contains("kbve-desktop-bin"), "{}", cmd);
        assert!(cmd.contains("claude --name 'handy-master'"), "{}", cmd);
        assert_eq!(reviewer_number("handy-reviewer-12"), Some(12));
        assert_eq!(reviewer_number("handy-master"), None);
        assert!(master_task("kbve/workspace").contains("glab issue list"));
        assert!(master_task("github.com/kbve/kbve").contains("gh issue list"));
        assert!(master_command("manual", "kbve/workspace", "/tmp/ws").is_err());

        let dir = handy_bin_dir().unwrap();
        assert!(!dir.ends_with("kbve-desktop-bin"), "{}", dir.display());
        let body = std::fs::read_to_string(dir.join("handy")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(body.starts_with("#!/bin/sh\nexec ") && body.contains(" handy \"$@\""));
    }

    #[test]
    fn a_silent_server_starts_and_replaces_no_master() {
        let tmux = StandIn::new(NEVER);
        assert!(start_master("kbve/workspace", "/tmp", "claude").is_err());
        assert!(restart_master().is_err());
        assert!(live_reviewers().is_err());
        drop(tmux);
        let row = format!("{MASTER_SESSION}|||0|||1|||5|||6|||t|||claude");
        let reviewer = row.replace(MASTER_SESSION, "handy-reviewer-1");
        for unread in [NEVER, "exit 1", "kill -9 $$", "true"] {
            let tmux = StandIn::new(&format!(
                "case \"$*\" in *list-sessions*) echo '{row}'; echo '{reviewer}';; \
*display-message*|*capture-pane*) {unread};; esac"
            ));
            assert!(start_master("kbve/workspace", "/tmp", "claude").is_err());
            assert!(start_reviewer("handy-reviewer-1", "kbve/workspace", "/tmp").is_err());
            assert!(!tmux.ran("kill-session") && !tmux.ran("new-session"));
            assert!(unread == "true" || in_a_turn(MASTER_SESSION).is_err());
        }
    }
}
