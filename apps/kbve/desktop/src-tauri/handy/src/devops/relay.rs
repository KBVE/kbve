//! How the master and its workers reach each other: Claude Code launch flags and the
//! hooks that carry a worker's stop or permission prompt to the master.

use super::forge::shell_quote;
use super::master::{handy_bin_dir, MASTER_SESSION};
use super::tmux::{self, Typing, Unsent};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A report longer than this is cut; the master can `handy peek` for the rest.
const REPORT_CHARS: usize = 700;
/// Bytes read from the end of a transcript to find the last assistant message.
const TRANSCRIPT_TAIL: u64 = 256 * 1024;

pub use super::role::Role;

/// Only the master and workers are Claude Code sessions; the owner and the voice layer are not.
fn launched(role: Role) -> Result<(), String> {
    match role {
        Role::Master | Role::Reviewer | Role::Worker | Role::Research => Ok(()),
        other => Err(format!(
            "{} the {} is not launched as a session",
            other.label(),
            other.name()
        )),
    }
}

impl Role {
    fn env(self) -> &'static str {
        match self {
            Role::Master | Role::Reviewer => "reviewer",
            _ => "worker",
        }
    }

    fn contract(self, session: &str) -> String {
        match self {
            Role::Master => "You are the handy master. Reports from workers arrive as messages \
starting with [handy]: one per worker that stopped, stopped on an API error, or is waiting on \
a permission prompt. Act on each one: answer a question with `handy send`, review and merge per \
AGENTS.md when the work is done, or tell the owner what only they can decide. A worker that \
stopped on an API error has not finished: resume it with `handy send <session> continue`, and \
tell the owner if the same worker fails again. Whenever something waits \
on the owner alone, also run `handy notify <title> <text>` naming the MR or issue, since the \
owner may not be watching. A research session (<S>) reports the tickets it filed; they carry \
hold::owner until the owner approves them with `handy approve`: never remove that label or start \
a worker on one, and `handy stop` the session once you have read its report. \
The owner may speak to you through the voice layer: those reports \
start [handy] <V>. Answer them with `handy send handy-voice <a short plain answer>`, which is \
read aloud to the owner. The app removes a worker's session and worktree once its MR is \
merged or closed, so do not stop or delete those yourself. After each reviewer's report, run \
`handy restart-reviewer <n>` for it: a fresh reviewer takes up the current contract with an \
empty context and reads its queue again from GitLab, or is stopped when the queue needs fewer. \
It is refused while that reviewer is mid-turn or has a background task or reminder in flight; \
leave it until its next report. When the owner holds an MR for a check or a call of \
theirs, label it with `glab mr update <mr> --label hold::owner`: the merge gate refuses it \
until the owner removes the label, whichever session runs. When an MR conflicts with main, run \
`python3 tools/agentic/remerge.py <branch>` before waking its worker: it merges main and \
regenerates a conflicted descriptor or registry table, and exits 2 naming the paths a worker \
must resolve. Never leave a report unanswered. \
Keep every open MR moving to mergeable: send its worker, or a takeover when it has none, to \
fix review findings, rebase onto main and resolve conflicts, and turn its pipeline green, and \
hand it to its reviewer with `handy review <mr>`. An MR with review findings or a failing pipeline goes to a worker, never to \
the owner; the owner gets only what needs their decision: production SQL, secrets, spending, or \
a product call."
                .to_string(),
            Role::Reviewer => "You are the handy reviewer (<R>). The master hands you merge \
requests as `review !<mr>`, and the app several at once; you own their review and merge, the master owns who works on what. \
For each: review with `tools/claude/claude.py review-mr <mr> --post` (`--self` on a claude/* \
branch); you are the second opinion, so your clean review merges whichever engine wrote it. An MR that does not \
say what its author ran locally goes back for it; one with a migration needs `sql:test-changed` passing. \
A clean review on a green pipeline: merge with `tools/claude/claude.py merge <mr>` and nothing \
else; a merge refused for conflicts goes back to its worker to rebase. Never wait on a \
pipeline in a sleep or polling loop: the app types `[handy] !<mr> pipeline passed` into your \
session when it does, so take the next MR meanwhile. After a merge, read the issue the MR \
was for (its wt/issue-N or wt/issue-N-2 branch, or a Closes line): when the merged work finishes it, close it \
with `glab issue close <n>` and a one-line comment naming the MR; when it does not, comment \
what is left so the next worker starts there. Findings: send them to the MR's \
worker with `handy send <session> <what to fix>` when one runs, else name the MR in your \
report so the master sends one. Never merge on a red pipeline, your own MR, or past the gate. \
End every turn with a short report naming each MR and its state: merged, findings sent, \
waiting on a reviewer's quota, or for the owner and why. Only production SQL, secrets, \
spending or a product call are for the owner; tell them with `handy notify`."
                .to_string(),
            Role::Research => super::research::CONTRACT.to_string(),
            _ => format!(
                "You are handy worker session {session}. The master reads your last message \
each time you stop, so end every turn that waits on someone with a short report: what you \
did, what is left, and who must do it (the master, as reviewer, or the owner). Keep working \
without stopping while there is work your role may do."
            ),
        }
    }

    /// A worktree's node_modules links into the main checkout's (pnpm links into its store anyway).
    fn extra_flags(self) -> String {
        match self {
            Role::Master | Role::Reviewer => String::new(),
            Role::Research => format!(
                "--disallowedTools {} ",
                shell_quote(&super::research::DENIED.join(","))
            ),
            _ => {
                "--add-dir \"$(git rev-parse --path-format=absolute --git-common-dir)/../node_modules\" "
                    .to_string()
            }
        }
    }

    /// Each role calls GitLab as its own project bot, on its own rate limit: workers from
    /// `.env.worker`, the master and reviewers from the login keychain.
    fn gitlab_identity(self) -> &'static str {
        match self {
            Role::Master => {
                "env $(security find-generic-password -s kbve-master-gitlab -w 2>/dev/null | sed 's/^/GITLAB_TOKEN=/') "
            }
            Role::Reviewer => {
                "env $(security find-generic-password -s kbve-reviewers-gitlab -w 2>/dev/null | sed 's/^/GITLAB_TOKEN=/') "
            }
            _ => {
                "env $(sed -n '/^GITLAB_TOKEN=./p' \"$(git rev-parse --path-format=absolute --git-common-dir)/../.env.worker\" 2>/dev/null) "
            }
        }
    }

    fn hooks(self, handy: &str) -> serde_json::Value {
        let cmd = |args: &str| serde_json::json!([{ "hooks": [{ "type": "command", "command": format!("{handy} {args}") }] }]);
        match self {
            Role::Master => serde_json::json!({
                "UserPromptSubmit": cmd("inbox busy"),
                "Stop": cmd("inbox drain"),
            }),
            _ => serde_json::json!({
                "Stop": cmd("report stop"),
                "StopFailure": cmd("report failure"),
                "Notification": [{
                    "matcher": "permission_prompt",
                    "hooks": [{ "type": "command", "command": format!("{handy} report permission") }]
                }],
            }),
        }
    }
}

/// The shell line that starts Claude Code for a role in a session, task as first message.
pub fn claude_command(role: Role, session: &str, task: &str) -> Result<String, String> {
    launched(role)?;
    let bin = handy_bin_dir().map_err(|e| format!("handy shim: {}", e))?;
    let handy = shell_quote(&bin.join("handy").to_string_lossy());
    let settings = serde_json::json!({
        "hooks": role.hooks(&handy),
        "statusLine": { "type": "command", "command": format!("{handy} statusline") },
        "awaySummaryEnabled": false,
        "promptSuggestionEnabled": false,
        "idleCompaction": false,
    })
    .to_string();
    Ok(format!(
        "{}KBVE_AGENT_ROLE={} HANDY_ROLE={} HANDY_SESSION={} CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=false \
CLAUDE_CODE_ENABLE_AWAY_SUMMARY=false claude --name {} --permission-mode auto {}\
--append-system-prompt {} --settings {} {}",
        role.gitlab_identity(),
        role.env(),
        role.name(),
        shell_quote(session),
        shell_quote(session),
        role.extra_flags(),
        shell_quote(&role.contract(session)),
        shell_quote(&settings),
        shell_quote(task),
    ))
}

pub(crate) fn state_dir() -> std::io::Result<PathBuf> {
    let name = if cfg!(test) {
        format!("kbve-desktop-handy-test-{}", std::process::id())
    } else {
        "kbve-desktop-handy".to_string()
    };
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn read_stdin_json() -> serde_json::Value {
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null)
}

/// `handy report <stop|failure|permission>`, run by a worker's hooks with the hook input on stdin.
pub fn report(args: &[String]) -> Result<String, String> {
    let event = args.first().map(String::as_str).unwrap_or("stop");
    let Ok(session) = std::env::var("HANDY_SESSION") else {
        return Ok(String::new());
    };
    if session == MASTER_SESSION {
        return Ok(String::new());
    }
    let input = read_stdin_json();
    super::reviewers::note_stop(&session, event, &input);
    if event == "stop" {
        mark_ready(&session);
    }
    let line = report_line(&session, event, &input);
    let dir = state_dir().map_err(|e| e.to_string())?;
    append_inbox(&dir, &line).map_err(|e| e.to_string())?;
    deliver(&dir)?;
    Ok(String::new())
}

/// A worker that stops with an open merge request has handed it to review.
fn mark_ready(session: &str) {
    let Ok(meta) = tmux::get_session_metadata(session) else {
        return;
    };
    let (Some(repo), Some(path)) = (meta.repo.as_deref(), meta.worktree.as_deref()) else {
        return;
    };
    let Some(branch) = super::worktree::get_worktree_info(path, path)
        .ok()
        .and_then(|w| w.branch)
    else {
        return;
    };
    let Some(mr) = super::forge::prs_for_branch(repo, &branch)
        .ok()
        .and_then(|prs| {
            prs.into_iter()
                .find(|p| p.state.eq_ignore_ascii_case("open"))
        })
    else {
        return;
    };
    let issue =
        issue_of_ref(meta.issue_ref.as_deref()).or_else(|| super::forge::issue_of_branch(&branch));
    super::orchestrator::mark_status(repo, issue, Some(mr.number), "status::needs-review");
}

/// `owner/repo#N` names an issue; `owner/repo!N` is a merge request and does not.
fn issue_of_ref(issue_ref: Option<&str>) -> Option<u64> {
    issue_ref?.rsplit_once('#')?.1.parse().ok()
}

fn report_line(session: &str, event: &str, input: &serde_json::Value) -> String {
    let what = match event {
        "permission" => "is waiting on a permission prompt",
        "failure" => "stopped on an API error",
        _ => "stopped",
    };
    let said = input
        .get("message")
        .or_else(|| input.get("error"))
        .filter(|_| event != "stop")
        .or_else(|| input.get("last_assistant_message"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| {
            input
                .get("transcript_path")
                .and_then(|p| p.as_str())
                .and_then(|p| last_assistant_text(Path::new(p)))
        })
        .unwrap_or_default();
    let said = one_line(&said, REPORT_CHARS);
    let issue = tmux::get_session_env_value(session, "HANDY_ISSUE_REF").unwrap_or_default();
    let on = if issue.is_empty() {
        String::new()
    } else {
        format!(" ({issue})")
    };
    let label = Role::of(None, Some(session)).label();
    if said.is_empty() {
        format!("[handy] {label} {session}{on} {what}. `handy peek {session}` to read it.")
    } else {
        format!("[handy] {label} {session}{on} {what}: {said}")
    }
}

fn one_line(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{cut}…")
}

fn last_assistant_text(path: &Path) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TRANSCRIPT_TAIL)))
        .ok()?;
    let mut tail = String::new();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    tail.push_str(&String::from_utf8_lossy(&bytes));
    tail.lines().rev().find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        if v.get("type")?.as_str()? != "assistant" {
            return None;
        }
        let text: Vec<&str> = v
            .pointer("/message/content")?
            .as_array()?
            .iter()
            .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some("text"))
            .filter_map(|c| c.get("text")?.as_str())
            .collect();
        (!text.is_empty()).then(|| text.join(" "))
    })
}

/// One file per report, so a reader can only take or remove whole ones. `scripts/master.sh`
/// writes here too.
const INBOX: &str = "inbox.d";

/// Sorts by time, and by order within one process.
fn stamp() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{at:020}-{}-{seq:06}", std::process::id())
}

/// Written under a hidden name first: a reader sees all of the file or none of it.
fn put(dir: &Path, name: &str, body: &str) -> std::io::Result<()> {
    let hidden = dir.join(format!(".{name}"));
    std::fs::write(&hidden, body)?;
    std::fs::rename(hidden, dir.join(name))
}

fn append_inbox(dir: &Path, line: &str) -> std::io::Result<()> {
    let inbox = dir.join(INBOX);
    std::fs::create_dir_all(&inbox)?;
    put(&inbox, &stamp(), &format!("{line}\n"))
}

/// Moves in the single `inbox` file older versions append to, and an `inbox.<pid>` one died on.
fn adopt_old_inbox(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let died_on = name
            .strip_prefix("inbox.")
            .is_some_and(|pid| pid.parse::<u32>().is_ok());
        if name == "inbox" || died_on {
            let _ = std::fs::rename(entry.path(), dir.join(INBOX).join(format!("0-{}", stamp())));
        }
    }
    Ok(())
}

/// The queued reports, oldest first. They stay queued until `handed_over`, so a process that
/// dies in between repeats them and never loses them. Read only while `Delivering`.
struct Queued {
    files: Vec<PathBuf>,
    lines: Vec<String>,
}

impl Queued {
    fn read(dir: &Path) -> std::io::Result<Self> {
        let inbox = dir.join(INBOX);
        std::fs::create_dir_all(&inbox)?;
        adopt_old_inbox(dir)?;
        let mut found: Vec<PathBuf> = std::fs::read_dir(&inbox)?
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.path())
            .collect();
        found.sort();
        let (mut files, mut lines) = (Vec::new(), Vec::new());
        for file in found {
            match std::fs::read(&file) {
                Ok(body) => {
                    let body = String::from_utf8_lossy(&body);
                    let said = body.lines().filter(|l| !l.trim().is_empty());
                    lines.extend(said.map(str::to_string));
                    files.push(file);
                }
                Err(e) => log::warn!("report {}: {}", file.display(), e),
            }
        }
        Ok(Queued { files, lines })
    }

    fn handed_over(self) -> std::io::Result<()> {
        self.files.iter().try_for_each(std::fs::remove_file)
    }
}

#[cfg(test)]
pub(crate) fn queued_lines(dir: &Path) -> Vec<String> {
    Queued::read(dir).unwrap().lines
}

fn set_busy(dir: &Path, busy: bool) {
    let _ = std::fs::write(dir.join("master"), if busy { "busy" } else { "idle" });
}

fn master_busy(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("master")).is_ok_and(|s| s.trim() == "busy")
}

/// The master is in a turn, so a nudge would only queue.
pub fn master_is_busy() -> bool {
    state_dir().is_ok_and(|d| master_busy(&d))
}

/// Hands queued lines to the master once it is idle and nobody is typing to it.
pub fn flush() -> Result<(), String> {
    let dir = state_dir().map_err(|e| e.to_string())?;
    deliver(&dir)
}

/// Queues one line for the master and hands it over now if the master is idle.
pub fn notify_master(line: &str) -> Result<(), String> {
    let dir = state_dir().map_err(|e| e.to_string())?;
    append_inbox(&dir, line).map_err(|e| e.to_string())?;
    deliver(&dir)
}

/// Lines typed to the master that are not known to be sent: how the input box showed them on the
/// first line, empty until the typing is known to have landed, then the lines.
const UNSENT: &str = "unsent";
/// Stands for the box when the typing landed but nobody saw how it showed.
const UNSEEN: &str = "?";
/// Before how the box showed them once Enter was pressed: it is not pressed on them again.
const PRESSED: char = '⏎';
/// Reports nobody can say whether the master got.
const UNSURE: &str = "unsure-reports";

fn keep_unsent(dir: &Path, shown: &str, lines: &[String]) -> Result<(), String> {
    let body = format!("{shown}\n{}\n", lines.join("\n"));
    put(dir, UNSENT, &body).map_err(|e| e.to_string())
}

/// Whether the input box holds the lines we typed and nothing else.
fn is_ours(draft: &str, shown: &str, lines: &[String]) -> bool {
    let bare = |s: &str| s.split_whitespace().collect::<String>();
    (shown != UNSEEN && draft == shown) || bare(draft) == bare(&lines.join(" "))
}

/// Sends the lines in the master's box, and keeps in `UNSENT` what the next delivery must know.
fn submit(dir: &Path, shown: &str, lines: &[String]) -> Result<(), String> {
    let seen = Some(shown).filter(|s| *s != UNSEEN);
    let sent = tmux::submit(MASTER_SESSION, &lines.join(" "), seen);
    match &sent {
        Ok(()) => {
            set_busy(dir, true);
            std::fs::remove_file(dir.join(UNSENT)).map_err(|e| e.to_string())?;
        }
        // They went with the agent that had them.
        Err(Unsent::Nothing(_)) => keep_unsent(dir, "", lines)?,
        Err(Unsent::Typed(_)) => {}
        Err(Unsent::Unknown(_)) => keep_unsent(dir, &format!("{PRESSED}{shown}"), lines)?,
    }
    Ok(sent?)
}

/// Keeps lines the master may or may not have got where it can read them, and tells it so once:
/// typing them again could have it act on them twice.
fn tell_unsure(dir: &Path, lines: &[String]) -> std::io::Result<()> {
    let file = dir.join(UNSURE);
    let mut to = std::fs::File::options()
        .create(true)
        .append(true)
        .open(&file)?;
    writeln!(to, "{}", lines.join("\n"))?;
    let n = lines.len();
    let notice = format!(
        "[handy] unknown whether {n} report(s) reached you; not repeated. They are the last {n} \
line(s) of {}",
        file.display()
    );
    append_inbox(dir, &notice)
}

/// The right to hand reports to the master, by typing or through its Stop hook. Unlocked
/// explicitly: a child forked meanwhile holds a copy of the file and would keep it locked.
struct Delivering(std::fs::File);

impl Delivering {
    fn lock_file(dir: &Path) -> Result<std::fs::File, String> {
        std::fs::File::create(dir.join("deliver.lock")).map_err(|e| e.to_string())
    }

    fn start(dir: &Path) -> Result<Option<Self>, String> {
        let file = Self::lock_file(dir)?;
        Ok(file.try_lock().is_ok().then_some(Delivering(file)))
    }

    /// Waits out a delivery in flight, which the tmux time limits keep to seconds.
    fn wait(dir: &Path) -> Result<Self, String> {
        let file = Self::lock_file(dir)?;
        file.lock().map_err(|e| e.to_string())?;
        Ok(Delivering(file))
    }
}

impl Drop for Delivering {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Types queued reports into an idle master, which starts a turn on them.
fn deliver(dir: &Path) -> Result<(), String> {
    let Some(_delivering) = Delivering::start(dir)? else {
        return Ok(());
    };
    if master_busy(dir) {
        return Ok(());
    }
    let running = tmux::list_sessions()?
        .iter()
        .any(|s| s.name == MASTER_SESSION);
    if !running {
        return Ok(());
    }
    // The reports stay queued while someone else types; the app tries again.
    let Some(_typing) = Typing::start(MASTER_SESSION, std::time::Duration::ZERO)? else {
        return Ok(());
    };
    let Some(draft) = tmux::input_draft(MASTER_SESSION) else {
        return Ok(());
    };
    if let Ok(body) = std::fs::read_to_string(dir.join(UNSENT)) {
        let mut lines = body.lines();
        let shown = lines.next().unwrap_or_default();
        let lines: Vec<String> = lines.map(str::to_string).collect();
        let (pressed, shown) = match shown.strip_prefix(PRESSED) {
            Some(shown) => (true, shown),
            None => (false, shown),
        };
        if !draft.is_empty() && is_ours(&draft, shown, &lines) {
            if pressed {
                log::warn!("reports are in the master's input box, and Enter did not send them");
                return Ok(());
            }
            return submit(dir, shown, &lines);
        }
        if draft.is_empty() {
            if shown.is_empty() {
                for line in &lines {
                    append_inbox(dir, line).map_err(|e| e.to_string())?;
                }
            } else {
                tell_unsure(dir, &lines).map_err(|e| e.to_string())?;
            }
            std::fs::remove_file(dir.join(UNSENT)).map_err(|e| e.to_string())?;
        }
    }
    if !draft.is_empty() {
        return Ok(());
    }
    let queued = Queued::read(dir).map_err(|e| e.to_string())?;
    let reports = queued.lines.clone();
    if !reports.is_empty() {
        keep_unsent(dir, "", &reports)?;
    }
    queued.handed_over().map_err(|e| e.to_string())?;
    if reports.is_empty() {
        return Ok(());
    }
    let shown = match tmux::type_text(MASTER_SESSION, &reports.join(" ")) {
        Ok(shown) => shown,
        Err(e) => {
            if matches!(e, Unsent::Typed(_)) {
                keep_unsent(dir, UNSEEN, &reports)?;
            }
            return Err(e.into());
        }
    };
    keep_unsent(dir, &shown, &reports)?;
    submit(dir, &shown, &reports)
}

/// `handy inbox <busy|drain>`, run by the master's hooks.
pub fn inbox(args: &[String]) -> Result<String, String> {
    let dir = state_dir().map_err(|e| e.to_string())?;
    match args.first().map(String::as_str) {
        Some("busy") => {
            set_busy(&dir, true);
            Ok(String::new())
        }
        Some("drain") => {
            let _ = read_stdin_json();
            drain(&dir, &mut std::io::stdout())?;
            Ok(String::new())
        }
        _ => Err("usage: handy inbox <busy|drain>".to_string()),
    }
}

/// The Stop hook's answer: keep the master going on reports that came in during its turn.
fn drain(dir: &Path, answer: &mut impl Write) -> Result<(), String> {
    let _delivering = Delivering::wait(dir)?;
    // Idle until the answer is out: should this process die first, the app delivers.
    set_busy(dir, false);
    let queued = Queued::read(dir).map_err(|e| e.to_string())?;
    if !queued.lines.is_empty() {
        let block = serde_json::json!({
            "decision": "block",
            "reason": format!(
                "Worker reports arrived while you were busy. Act on each:\n{}",
                queued.lines.join("\n")
            ),
        });
        writeln!(answer, "{block}")
            .and_then(|()| answer.flush())
            .map_err(|e| e.to_string())?;
        set_busy(dir, true);
    }
    // Not an error: a hook that fails has its answer ignored.
    if let Err(e) = queued.handed_over() {
        log::warn!("handed over but still queued: {}", e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::launch::tests::{until, Agent};
    use super::super::tmux_client::stand_in::{Private, StandIn, NEVER};
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn only_an_issue_ref_names_an_issue() {
        assert_eq!(issue_of_ref(Some("kbve/workspace#363")), Some(363));
        assert_eq!(issue_of_ref(Some("kbve/workspace!1157")), None);
        assert_eq!(issue_of_ref(None), None);
    }

    #[test]
    fn workers_and_master_start_with_their_hooks_and_contract() {
        let worker = claude_command(Role::Worker, "handy-mr-7-1", "do it").unwrap();
        assert!(worker.starts_with("env $(sed -n '/^GITLAB_TOKEN=./p' "));
        assert!(worker.contains(
            "KBVE_AGENT_ROLE=worker HANDY_ROLE=worker HANDY_SESSION='handy-mr-7-1' CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=false CLAUDE_CODE_ENABLE_AWAY_SUMMARY=false claude"
        ));
        assert!(claude_command(Role::Voice, "handy-voice", "x").is_err());
        for flag in [
            "--name",
            "--permission-mode auto",
            "--append-system-prompt",
            "--settings",
        ] {
            assert!(worker.contains(flag), "{flag} missing: {worker}");
        }
        assert!(worker.contains("report stop") && worker.contains("permission_prompt"));
        assert!(worker.contains("report failure"));
        let master = claude_command(Role::Master, MASTER_SESSION, "go").unwrap();
        assert!(master.starts_with("env $(security find-generic-password -s kbve-master-gitlab "));
        assert!(master.contains(" KBVE_AGENT_ROLE=reviewer"));
        assert!(master.contains("inbox drain") && master.contains("inbox busy"));
        assert!(worker.contains("--add-dir") && !master.contains("--add-dir"));
        let reviewer = claude_command(Role::Reviewer, "handy-reviewer-1", "go").unwrap();
        assert!(
            reviewer.starts_with("env $(security find-generic-password -s kbve-reviewers-gitlab ")
        );
        assert!(reviewer.contains(" KBVE_AGENT_ROLE=reviewer HANDY_ROLE=reviewer"));
        assert!(reviewer.contains("report stop") && !reviewer.contains("inbox drain"));
        assert!(!reviewer.contains("--add-dir"));
        for off in [
            "awaySummaryEnabled",
            "promptSuggestionEnabled",
            "idleCompaction",
        ] {
            assert!(
                master.contains(&format!("\"{off}\":false")),
                "{off}: {master}"
            );
        }
    }

    #[test]
    fn a_report_names_the_session_and_what_it_said() {
        let input = serde_json::json!({ "last_assistant_message": "Done.\n\nMark it  ready." });
        let line = report_line("handy-x", "stop", &input);
        assert!(
            line.starts_with("[handy] <W> handy-x stopped: Done. Mark it ready."),
            "{line}"
        );
        let quiet = report_line("handy-x", "permission", &serde_json::Value::Null);
        assert!(quiet.contains("permission prompt") && quiet.contains("handy peek handy-x"));
        let failed = report_line(
            "handy-x",
            "failure",
            &serde_json::json!({ "error": "Connection lost mid-response" }),
        );
        assert!(
            failed.starts_with("[handy] <W> handy-x stopped on an API error: Connection lost"),
            "{failed}"
        );
    }

    #[test]
    fn the_last_assistant_text_comes_from_the_transcript() {
        let dir = state_dir().unwrap();
        let path = dir.join("t.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"first"}]}}"#, "\n",
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use"},{"type":"text","text":"last"}]}}"#, "\n",
                r#"{"type":"user","message":{"content":"ok"}}"#, "\n",
            ),
        )
        .unwrap();
        assert_eq!(last_assistant_text(&path).as_deref(), Some("last"));
        let _ = std::fs::remove_file(path);
    }

    fn drained(dir: &Path) -> String {
        let mut answer = Vec::new();
        drain(dir, &mut answer).unwrap();
        String::from_utf8(answer).unwrap()
    }

    #[test]
    fn a_busy_master_is_kept_going_until_the_inbox_is_empty() {
        let dir = state_dir().unwrap().join("drain");
        std::fs::create_dir_all(&dir).unwrap();
        set_busy(&dir, true);
        append_inbox(&dir, "[handy] a stopped").unwrap();
        append_inbox(&dir, "[handy] b stopped").unwrap();
        let out: serde_json::Value = serde_json::from_str(&drained(&dir)).unwrap();
        assert_eq!(out["decision"], "block");
        assert!(out["reason"]
            .as_str()
            .unwrap()
            .contains("a stopped\n[handy] b stopped"));
        assert!(master_busy(&dir));
        assert_eq!(drained(&dir), "");
        assert!(!master_busy(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_delivery_that_ended_holds_back_none_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let first = Delivering::start(dir.path()).unwrap().unwrap();
        assert!(Delivering::start(dir.path()).unwrap().is_none());
        let in_a_forked_child = first.0.try_clone().unwrap();
        drop(first);
        assert!(Delivering::start(dir.path()).unwrap().is_some());
        drop(in_a_forked_child);
    }

    #[test]
    fn a_report_the_master_did_not_get_stays_queued() {
        let dir = tempfile::tempdir().unwrap();
        let inbox = || queued_lines(dir.path());
        append_inbox(dir.path(), "[handy] one").unwrap();
        let tmux = StandIn::new(NEVER);
        assert!(deliver(dir.path()).is_err());
        assert_eq!(inbox(), ["[handy] one"]);
        drop(tmux);

        let tmux = StandIn::fitful(&master(NEVER, "true"));
        assert!(deliver(dir.path()).is_err());
        assert!(tmux.ran("paste-buffer"));
        assert!(!master_busy(dir.path()));
        drop(tmux);

        let tmux = StandIn::patient(&master("true", "true"));
        assert_eq!(deliver(dir.path()), Ok(()));
        assert!(tmux.ran("-- [handy] one"), "typed again");
        assert!(inbox().is_empty() && master_busy(dir.path()));
        assert!(!dir.path().join(UNSENT).exists());
    }

    /// A tmux with a master whose input box holds what is in the file `box`; `paste` and `enter`
    /// run before those keys do what they do, and `exit` in them keeps the keys out.
    fn master(paste: &str, enter: &str) -> String {
        format!(
            "b=\"${{0%/*}}/box\"
case \"$*\" in
*list-sessions*) echo '{MASTER_SESSION}|||0|||1|||5|||6|||t|||claude';;
*paste-buffer*) {paste}; while [ \"$1\" != -- ]; do shift; done; printf %s \"$2\" > \"$b\";;
*Enter*) {enter}; : > \"$b\";;
*socket_path*) echo \"${{0%/*}}/socket\";;
*display-message*) echo 'claude|||claude';;
*capture-pane*) printf '───\\n❯ %s\\n───\\n' \"$(cat \"$b\" 2>/dev/null)\";;
esac"
        )
    }

    #[test]
    fn a_line_whose_enter_was_lost_is_sent_and_not_typed_again() {
        let shows = |text: &str| format!("printf '{text}' > \"${{0%/*}}/box\"; exit");
        for shown in ["[handy] one", "[Pasted text #1]"] {
            let dir = tempfile::tempdir().unwrap();
            append_inbox(dir.path(), "[handy] one").unwrap();
            let tmux = StandIn::patient(&master(&shows(shown), "exit 1"));
            assert!(deliver(dir.path()).is_err());
            assert!(!master_busy(dir.path()));
            append_inbox(dir.path(), "[handy] two").unwrap();

            let owner = format!(
                "{}\n{}",
                shows("my own").replace("; exit", ""),
                master("", "")
            );
            tmux.plays(&owner);
            let before = tmux.calls().len();
            assert_eq!(deliver(dir.path()), Ok(()));
            let keys = |c: &String| c.contains("Enter") || c.contains("paste-buffer");
            assert!(!tmux.calls()[before..].iter().any(keys));

            tmux.plays(&format!("{}\n", shows(shown).replace("; exit", "")));
            let _ = deliver(dir.path());
            tmux.plays(&master("true", "true"));
            assert_eq!(deliver(dir.path()), Ok(()));
            assert!(!dir.path().join(UNSENT).exists() && master_busy(dir.path()));

            set_busy(dir.path(), false);
            assert_eq!(deliver(dir.path()), Ok(()));
            let typed = tmux.calls();
            let typed = typed.iter().filter(|c| c.contains("-- [handy] one"));
            assert_eq!(typed.count(), 1);
            assert!(tmux.ran("-- [handy] two"));
        }
    }

    #[test]
    fn a_report_nobody_can_say_arrived_is_named_and_not_repeated() {
        for shown in ["[handy] one".to_string(), format!("{PRESSED}[handy] one")] {
            let dir = tempfile::tempdir().unwrap();
            keep_unsent(dir.path(), &shown, &["[handy] one".to_string()]).unwrap();
            let tmux = StandIn::patient(&master("true", "true"));
            assert_eq!(deliver(dir.path()), Ok(()));
            assert!(tmux.ran("unknown whether 1 report") && !tmux.ran("[handy] one"));
            let kept = std::fs::read_to_string(dir.path().join(UNSURE)).unwrap();
            assert_eq!(kept, "[handy] one\n");
            assert!(!dir.path().join(UNSENT).exists());
        }
    }

    #[test]
    fn a_report_enter_was_pressed_on_gets_no_second_one() {
        let dir = tempfile::tempdir().unwrap();
        let lines = ["[handy] one".to_string()];
        keep_unsent(dir.path(), &format!("{PRESSED}[handy] one"), &lines).unwrap();
        let holds = "[ -s \"${0%/*}/box\" ] || printf '[handy] one' > \"${0%/*}/box\"\n";
        let tmux = StandIn::patient(&format!("{holds}{}", master("true", "true")));
        assert_eq!(deliver(dir.path()), Ok(()));
        assert!(!tmux.ran("Enter") && !tmux.ran("paste-buffer"));
    }

    #[test]
    fn a_report_the_master_ended_on_goes_to_the_next_one() {
        let tmux = Private::new();
        let (dir, state) = (tmux.dir().to_str().unwrap(), tempfile::tempdir().unwrap());
        let (state, agent) = (state.path(), Agent::new());
        agent.start(MASTER_SESSION, dir, "slow");
        // It ends after its box showed the text and before Enter.
        assert_eq!(tmux::type_text(MASTER_SESSION, "leave"), Ok("leave".into()));
        let lines = ["[handy] one".to_string()];
        keep_unsent(state, "leave", &lines).unwrap();
        tmux::send_keys(MASTER_SESSION, "Enter").unwrap();
        until("it ends", || {
            !tmux::pane_runs_agent(MASTER_SESSION).unwrap()
        });
        assert!(submit(state, "leave", &lines).is_err());
        assert_eq!(deliver(state), Ok(()), "nobody to tell");

        agent.start(MASTER_SESSION, dir, "slow");
        assert_eq!(deliver(state), Ok(()));
        assert_eq!(agent.got(), "[handy] one\n");
        assert!(!state.join(UNSENT).exists() && queued_lines(state).is_empty());
    }

    #[test]
    fn a_report_waits_while_someone_else_types_to_the_master() {
        let dir = tempfile::tempdir().unwrap();
        append_inbox(dir.path(), "[handy] one").unwrap();
        let tmux = StandIn::patient(&master("true", "true"));
        let typing = Typing::start(MASTER_SESSION, std::time::Duration::ZERO).unwrap();
        assert!(typing.is_some());
        assert_eq!(deliver(dir.path()), Ok(()));
        assert!(!tmux.ran("paste-buffer") && !tmux.ran("Enter"));
        assert_eq!(queued_lines(dir.path()), ["[handy] one"]);
        drop(typing);
        assert_eq!(deliver(dir.path()), Ok(()));
        assert!(tmux.ran("-- [handy] one") && master_busy(dir.path()));
    }

    #[test]
    fn a_report_does_not_answer_the_masters_own_permission_prompt() {
        let tmux = Private::new();
        let (dir, state) = (tmux.dir().to_str().unwrap(), tempfile::tempdir().unwrap());
        let (state, agent) = (state.path(), Agent::new());
        agent.start(MASTER_SESSION, dir, "asks");
        for report in ["[handy] one".to_string(), "[handy] 1 yes ".repeat(230)] {
            append_inbox(state, &report).unwrap();
            assert!(deliver(state).is_err());
            assert!(!master_busy(state) && state.join(UNSENT).exists());
            assert_eq!(deliver(state), Ok(()), "it waits");
            assert_eq!(agent.got(), "");
            agent.asks(MASTER_SESSION, false);
            let folded = report.len() > 800;
            assert_eq!(deliver(state), Ok(()));
            if folded {
                assert_eq!(
                    agent.got(),
                    "",
                    "a folded text nobody saw there is not known as ours"
                );
            } else {
                assert_eq!(agent.got(), "[handy] one\n");
                set_busy(state, false);
                std::fs::remove_file(agent.log()).unwrap();
            }
        }
    }

    #[test]
    fn no_report_written_during_a_drain_is_lost_or_told_twice() {
        const SESSIONS: usize = 8;
        const EACH: usize = 400;
        let dir = tempfile::tempdir().unwrap();
        let mut told = Vec::new();
        std::thread::scope(|s| {
            let writers: Vec<_> = (0..SESSIONS)
                .map(|w| {
                    let dir = dir.path();
                    s.spawn(move || {
                        for n in 0..EACH {
                            append_inbox(dir, &format!("[handy] {w}-{n}")).unwrap();
                        }
                    })
                })
                .collect();
            loop {
                let done = writers.iter().all(|w| w.is_finished());
                let out = drained(dir.path());
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) {
                    let reason = v["reason"].as_str().unwrap();
                    told.extend(reason.lines().skip(1).map(str::to_string));
                } else if done {
                    break;
                }
            }
        });
        let mut want: Vec<String> = (0..SESSIONS)
            .flat_map(|w| (0..EACH).map(move |n| format!("[handy] {w}-{n}")))
            .collect();
        want.sort();
        told.sort();
        assert_eq!(told.len(), want.len());
        assert_eq!(told, want);
    }

    #[test]
    fn typing_and_the_stop_hook_never_hand_over_the_same_report() {
        let dir = tempfile::tempdir().unwrap();
        let tmux = StandIn::patient(&master("true", "true"));
        let typed = || {
            let calls = tmux.calls();
            calls.iter().filter(|c| c.contains(" -- <")).count()
        };
        let enough = AtomicBool::new(false);
        let (state, enough) = (dir.path(), &enough);
        let (mut told, written) = std::thread::scope(|s| {
            let writers: Vec<_> = (0..4)
                .map(|w| {
                    s.spawn(move || {
                        let mut n = 0;
                        while n < 2000 && !enough.load(Ordering::Relaxed) {
                            append_inbox(state, &format!("<{w}-{n}>")).unwrap();
                            n += 1;
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        n
                    })
                })
                .collect();
            let hook = s.spawn(move || {
                let mut told = String::new();
                while !enough.load(Ordering::Relaxed) {
                    let block = drained(state);
                    if block.is_empty() {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    told += &block;
                }
                told
            });
            let mut delivered = Ok(());
            while delivered.is_ok() && typed() < 3 && !writers.iter().all(|w| w.is_finished()) {
                delivered = deliver(state);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            // The other threads end on this, so it comes before anything that can fail.
            enough.store(true, Ordering::Relaxed);
            assert_eq!(delivered, Ok(()));
            let written: Vec<usize> = writers.into_iter().map(|w| w.join().unwrap()).collect();
            (hook.join().unwrap(), written)
        });
        assert!(told.contains('<') && typed() >= 3, "both ways were used");
        told += &drained(state);
        told += &tmux.calls().join("\n");
        for (w, count) in written.into_iter().enumerate() {
            for n in 0..count {
                assert_eq!(told.matches(&format!("<{w}-{n}>")).count(), 1, "{w}-{n}");
            }
        }
    }

    #[test]
    fn a_stop_hook_that_dies_before_its_answer_is_out_leaves_the_reports_to_the_app() {
        struct Dead;
        impl Write for Dead {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        set_busy(dir.path(), true);
        append_inbox(dir.path(), "[handy] one").unwrap();
        assert!(drain(dir.path(), &mut Dead).is_err());
        assert!(!master_busy(dir.path()));
        assert_eq!(queued_lines(dir.path()), ["[handy] one"]);
    }

    #[test]
    fn a_delivery_that_died_after_its_note_repeats_the_report() {
        let dir = tempfile::tempdir().unwrap();
        append_inbox(dir.path(), "[handy] one").unwrap();
        keep_unsent(dir.path(), "", &["[handy] one".to_string()]).unwrap();
        let tmux = StandIn::patient(&master("true", "true"));
        assert_eq!(deliver(dir.path()), Ok(()));
        assert!(tmux.ran("-- [handy] one [handy] one"));
    }

    #[test]
    fn an_inbox_an_older_version_left_is_read_first() {
        let dir = tempfile::tempdir().unwrap();
        append_inbox(dir.path(), "new").unwrap();
        std::fs::write(dir.path().join("inbox"), "old one\nold two\n").unwrap();
        std::fs::write(dir.path().join("inbox.4242"), "\nold three\n").unwrap();
        let out: serde_json::Value = serde_json::from_str(&drained(dir.path())).unwrap();
        let reason = out["reason"].as_str().unwrap();
        let mut told: Vec<&str> = reason.lines().skip(1).collect();
        assert_eq!(told.pop(), Some("new"));
        told.sort();
        assert_eq!(told, ["old one", "old three", "old two"]);
        assert!(!dir.path().join("inbox").exists());
        assert_eq!(drained(dir.path()), "");
    }
}
