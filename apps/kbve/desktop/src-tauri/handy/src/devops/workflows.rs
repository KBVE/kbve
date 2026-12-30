//! What waits on the owner: merge requests at the review limit, workers on a
//! permission prompt, and the master's `handy notify` notes.

use super::{forge, relay, tmux};
use serde::{Deserialize, Serialize};
use std::path::Path;

const NOTES: &str = "owner-notes.jsonl";
const DISMISSED: &str = "owner-notes-dismissed";
const NOTE_DAYS: u64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum WorkflowKind {
    ReviewLimit,
    TakenOver,
    TakeoverUnderway,
    Permission,
    OwnerNote,
    ProductionSql,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct WorkflowItem {
    pub id: String,
    pub kind: WorkflowKind,
    pub title: String,
    pub detail: String,
    pub url: Option<String>,
    pub session: Option<String>,
    /// Seconds since the epoch, where known.
    pub at: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Note {
    id: String,
    title: String,
    body: String,
    at: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Kept beside the relay's inbox so `handy notify` and the app read one place.
pub fn record_note(title: &str, body: &str) {
    let Ok(dir) = relay::state_dir() else { return };
    let at = now();
    let note = Note {
        id: format!("{at}-{:x}", fxhash(title, body)),
        title: title.to_string(),
        body: body.to_string(),
        at,
    };
    if let Ok(line) = serde_json::to_string(&note) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(NOTES))
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn fxhash(a: &str, b: &str) -> u64 {
    a.bytes().chain(b.bytes()).fold(0xcbf29ce484222325, |h, c| {
        (h ^ u64::from(c)).wrapping_mul(0x100000001b3)
    })
}

fn dismissed(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(DISMISSED))
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

pub fn dismiss(id: &str) -> Result<(), String> {
    use std::io::Write;
    let dir = relay::state_dir().map_err(|e| e.to_string())?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(DISMISSED))
        .map_err(|e| e.to_string())?;
    writeln!(f, "{id}").map_err(|e| e.to_string())
}

fn notes(dir: &Path, now: u64) -> Vec<WorkflowItem> {
    let gone = dismissed(dir);
    let Ok(text) = std::fs::read_to_string(dir.join(NOTES)) else {
        return Vec::new();
    };
    let mut out: Vec<WorkflowItem> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Note>(l).ok())
        .filter(|n| now.saturating_sub(n.at) < NOTE_DAYS * 86_400 && !gone.contains(&n.id))
        .map(|n| WorkflowItem {
            id: n.id,
            kind: WorkflowKind::OwnerNote,
            title: n.title,
            detail: n.body,
            url: None,
            session: None,
            at: Some(n.at),
        })
        .collect();
    out.reverse();
    out
}

/// Claude Code's permission dialog, as it reads on screen.
fn asks_permission(screen: &str) -> Option<String> {
    let lines: Vec<&str> = screen.lines().collect();
    let at = lines.iter().rposition(|l| l.contains("Do you want to"))?;
    if !lines[at..].iter().any(|l| l.contains("1. Yes")) {
        return None;
    }
    Some(lines[at].trim().trim_start_matches('│').trim().to_string())
}

fn permissions() -> Result<Vec<WorkflowItem>, String> {
    Ok(tmux::list_sessions()?
        .iter()
        .filter(|s| s.name.starts_with("handy-"))
        .filter_map(|s| {
            let screen = tmux::get_session_output(&s.name, Some(30)).ok()?;
            let question = asks_permission(&screen)?;
            let on = s
                .metadata
                .as_ref()
                .and_then(|m| m.issue_ref.clone())
                .unwrap_or_else(|| s.name.clone());
            Some(WorkflowItem {
                id: format!("permission:{}", s.name),
                kind: WorkflowKind::Permission,
                title: format!("{on} asks for permission"),
                detail: question,
                url: None,
                session: Some(s.name.clone()),
                at: None,
            })
        })
        .collect())
}

/// A takeover asked of the master counts as under way this long before it may be asked again.
const ASKED_FOR: u64 = 2 * 3600;

fn requests_dir() -> std::io::Result<std::path::PathBuf> {
    let dir = relay::state_dir()?.join("takeovers");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn asked_at(dir: &Path, iid: u64) -> Option<u64> {
    std::fs::read_to_string(dir.join(iid.to_string()))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Why a takeover of `iid` may not be asked for now: one runs, or one was asked recently.
fn underway(
    iid: u64,
    running: &[String],
    asked: Option<u64>,
    now: u64,
) -> Option<(String, Option<String>)> {
    let session = takeover_session(iid);
    if running.contains(&session) {
        return Some((
            format!("{session} is fixing or answering each finding; the master reviews it once more after."),
            Some(session),
        ));
    }
    let at = asked.filter(|at| now.saturating_sub(*at) < ASKED_FOR)?;
    let mins = now.saturating_sub(at) / 60;
    Some((
        format!("Asked the master {mins}m ago; it starts the takeover once it is free."),
        None,
    ))
}

/// The harness's takeover left its marker on the MR.
fn taken_over(repo: &str, iid: u64) -> bool {
    forge::list_pr_comments(repo, iid)
        .is_ok_and(|notes| notes.iter().any(|n| n.body.contains("<!-- kbve-resolve ")))
}

fn running_sessions() -> Result<Vec<String>, String> {
    let sessions = tmux::list_sessions()?;
    Ok(sessions.into_iter().map(|s| s.name).collect())
}

fn review_limits(repo: &str, running: &[String]) -> Vec<WorkflowItem> {
    let Ok(prs) = forge::list_prs(repo, Some("open"), None, Some(100)) else {
        return Vec::new();
    };
    let dir = requests_dir().ok();
    let now = now();
    prs.into_iter()
        .filter(|p| p.labels.iter().any(|l| l == "status::blocked"))
        .map(|p| {
            let asked = dir.as_deref().and_then(|d| asked_at(d, p.number));
            let (kind, detail, session) = match underway(p.number, running, asked, now) {
                Some((detail, session)) => (WorkflowKind::TakeoverUnderway, detail, session),
                None if taken_over(&p.repo, p.number) => (
                    WorkflowKind::TakenOver,
                    "Taken over already, and the review after it still has findings: merge or close it by hand."
                        .to_string(),
                    None,
                ),
                None => (
                    WorkflowKind::ReviewLimit,
                    "Three reviews did not converge. A takeover fixes or answers each finding; after one, merge or close it by hand."
                        .to_string(),
                    None,
                ),
            };
            WorkflowItem {
                id: format!("review:{}!{}", p.repo, p.number),
                kind,
                title: format!("!{} {}", p.number, p.title),
                detail,
                url: Some(p.url),
                session,
                at: None,
            }
        })
        .collect()
}

pub fn takeover_session(iid: u64) -> String {
    format!("{}takeover-{iid}", tmux::HANDY_PREFIX)
}

fn takeover_command(session: &str, repo_path: &str, iid: u64, force: bool, handy: &str) -> String {
    let force = if force { " --force" } else { "" };
    format!(
        "cd '{repo_path}' && python3 tools/claude/claude.py resolve-mr {iid}{force}; \
HANDY_SESSION={session} '{handy}' done 'takeover of MR {iid} exited' $?; exit"
    )
}

/// Runs `resolve-mr` in its own session, so the master is not held for its length.
pub fn start_takeover(
    repo: &str,
    repo_path: &str,
    iid: u64,
    force: bool,
) -> Result<String, String> {
    let session = takeover_session(iid);
    if tmux::list_sessions()?.iter().any(|s| s.name == session) {
        return Err(format!("{session} is already running"));
    }
    if let Ok(dir) = requests_dir() {
        let _ = std::fs::remove_file(dir.join(iid.to_string()));
    }
    let handy = super::master::handy_bin_dir()
        .map_err(|e| e.to_string())?
        .join("handy");
    let metadata = tmux::AgentMetadata {
        session: session.clone(),
        issue_ref: Some(format!("{repo}!{iid}")),
        repo: Some(repo.to_string()),
        // No worktree: cleanup would take it for this session's own and remove it.
        worktree: None,
        agent_type: "claude".to_string(),
        machine_id: forge::machine_id(),
        started_at: chrono::Utc::now().to_rfc3339(),
    };
    tmux::create_session(&session, Some(repo_path), &metadata)?;
    tmux::send_command(
        &session,
        &takeover_command(&session, repo_path, iid, force, &handy.to_string_lossy()),
    )?;
    Ok(session)
}

/// The owner's Take over button: the master starts it, and judges what follows.
pub fn ask_master_takeover(iid: u64) -> Result<(), String> {
    let dir = requests_dir().map_err(|e| e.to_string())?;
    if let Some((why, _)) = underway(iid, &running_sessions()?, asked_at(&dir, iid), now()) {
        return Err(why);
    }
    std::fs::write(dir.join(iid.to_string()), now().to_string()).map_err(|e| e.to_string())?;
    relay::notify_master(&format!(
        "[handy] <O> owner: take over !{iid} with `handy takeover {iid}`, then get it its final \
review from an engine that wrote none of it."
    ))
}

fn production_sql() -> Vec<WorkflowItem> {
    super::mrs::sql_for_owner()
        .into_iter()
        .map(|m| WorkflowItem {
            id: format!("sql-{}", m.number),
            kind: WorkflowKind::ProductionSql,
            title: format!("!{} {}", m.number, m.title),
            detail: "Clean review, green pipeline, changes schemas/sql/: merge it yourself, \
then play dbmate-up."
                .to_string(),
            url: Some(m.url),
            session: None,
            at: None,
        })
        .collect()
}

pub fn list(repo: &str) -> Result<Vec<WorkflowItem>, String> {
    let asked = permissions()?;
    let running = running_sessions()?;
    let mut out = production_sql();
    out.extend(review_limits(repo, &running));
    out.extend(asked);
    if let Ok(dir) = relay::state_dir() {
        out.extend(notes(&dir, now()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn a_permission_dialog_is_read_off_the_screen() {
        let screen =
            "⏺ Bash(rm -rf target)\n╭──╮\n│ Do you want to proceed?\n│ ❯ 1. Yes\n│   2. No\n";
        assert_eq!(
            asks_permission(screen).as_deref(),
            Some("Do you want to proceed?")
        );
        assert!(asks_permission("⏺ Done.\n❯ ").is_none());
        assert!(asks_permission("I asked: Do you want to keep it?\n❯ ").is_none());
    }

    #[test]
    fn a_takeover_is_under_way_from_the_ask_until_it_ends() {
        let now = 10_000;
        assert!(underway(7, &[], None, now).is_none());
        let (why, session) = underway(7, &[], Some(now - 300), now).unwrap();
        assert!(why.contains("5m ago") && session.is_none());
        assert!(underway(7, &[], Some(now - ASKED_FOR), now).is_none());
        let running = vec!["handy-takeover-7".to_string()];
        let (_, session) = underway(7, &running, None, now).unwrap();
        assert_eq!(session.as_deref(), Some("handy-takeover-7"));
        assert!(underway(8, &running, None, now).is_none());
    }

    #[test]
    fn a_takeover_reports_its_exit_to_the_master() {
        let cmd = takeover_command("handy-takeover-7", "/w", 7, true, "/b/handy");
        assert!(cmd.starts_with("cd '/w' && python3 tools/claude/claude.py resolve-mr 7 --force;"));
        assert!(cmd.ends_with(
            "HANDY_SESSION=handy-takeover-7 '/b/handy' done 'takeover of MR 7 exited' $?; exit"
        ));
        assert!(!cmd.contains('!'), "zsh expands ! in an interactive line");
        assert!(!takeover_command("s", "/w", 7, false, "h").contains("--force"));
    }

    #[test]
    fn notes_age_out_and_stay_dismissed() {
        let dir = std::env::temp_dir().join(format!("kbve-wf-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = 10 * 86_400;
        let lines = [
            Note {
                id: "old".into(),
                title: "t".into(),
                body: "b".into(),
                at: 1,
            },
            Note {
                id: "new".into(),
                title: "!1163".into(),
                body: "merge by hand".into(),
                at: now - 60,
            },
            Note {
                id: "gone".into(),
                title: "t".into(),
                body: "b".into(),
                at: now - 30,
            },
        ]
        .iter()
        .map(|n| serde_json::to_string(n).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
        std::fs::write(dir.join(NOTES), lines).unwrap();
        std::fs::write(dir.join(DISMISSED), "gone\n").unwrap();
        let got = notes(&dir, now);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "!1163");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_answer_lists_no_workflows_and_asks_no_takeover() {
        let tmux = StandIn::new(NEVER);
        assert!(list("kbve/workspace").is_err() && ask_master_takeover(1).is_err());
        assert_eq!(tmux.calls().len(), 1);
    }
}
