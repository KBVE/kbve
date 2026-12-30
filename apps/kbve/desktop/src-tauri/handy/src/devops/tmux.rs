//! tmux session management for DevOps agent sessions.
//!
//! Sessions persist independently in the tmux server, surviving app restarts.
//! Metadata is stored in tmux environment variables for recovery.

use super::sandbox::{self, Sandbox};
use super::tmux_client as client;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;

/// Session naming prefix for all Handy agent sessions
pub(crate) const SESSION_PREFIX: &str = "handy-agent-";

/// Base prefix for all Handy-related tmux sessions (includes master)
pub(crate) const HANDY_PREFIX: &str = "handy-";

pub use super::launch::launch_agent_command;
pub use super::prompt::{
    answer_choice, session_choice, type_line, type_message, Delivery, SessionChoice,
};
pub(crate) use super::prompt::{input_draft, submit, type_text, Typing, Unsent};
pub(crate) use super::tmux_client::answering;
pub use super::tmux_client::SOCKET_NAME;

const FIELD_SEP: &str = "|||";
const LIST_FORMAT: &str = "#{session_name}|||#{session_attached}|||#{session_windows}|||#{session_created}|||#{session_activity}|||#{pane_title}|||#{pane_current_command}";

/// Environment variable keys stored in tmux sessions
const ENV_ISSUE_REF: &str = "HANDY_ISSUE_REF";
const ENV_REPO: &str = "HANDY_REPO";
const ENV_WORKTREE: &str = "HANDY_WORKTREE";
const ENV_AGENT_TYPE: &str = "HANDY_AGENT_TYPE";
const ENV_MACHINE_ID: &str = "HANDY_MACHINE_ID";
const ENV_STARTED_AT: &str = "HANDY_STARTED_AT";

/// Prompt for session shells: the working directory only, never user or host.
const ZSH_PROMPT: &str = "%1~ %# ";
const BASH_PROMPT: &str = "\\W \\$ ";

/// `-e` args giving a session's shell a prompt that names no user or host.
/// zsh reads the user's own rc files through a ZDOTDIR shim, then the prompt is set
/// last, since macOS /etc/zshrc resets it to `%n@%m` after ~/.zprofile.
pub(crate) fn prompt_env() -> Vec<String> {
    let mut env = vec![
        "-e".to_string(),
        format!("PROMPT_COMMAND=PS1='{}'", BASH_PROMPT),
    ];
    match zsh_shim() {
        Ok(dir) => env.extend(["-e".to_string(), format!("ZDOTDIR={}", dir.display())]),
        Err(err) => log::warn!("zsh prompt shim unavailable: {}", err),
    }
    env
}

fn zsh_shim() -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join("kbve-desktop-zsh");
    std::fs::create_dir_all(&dir)?;
    let files = [
        (
            ".zshenv",
            format!(
                "ZDOTDIR=\"$HOME\"\n[ -f \"$HOME/.zshenv\" ] && . \"$HOME/.zshenv\"\nZDOTDIR=\"{}\"\n",
                dir.display()
            ),
        ),
        (
            ".zprofile",
            "[ -f \"$HOME/.zprofile\" ] && . \"$HOME/.zprofile\"\n".to_string(),
        ),
        (
            ".zshrc",
            format!(
                "ZDOTDIR=\"$HOME\"\n[[ $HISTFILE == {}/* ]] && HISTFILE=\"$HOME/.zsh_history\"\n[ -f \"$HOME/.zshrc\" ] && . \"$HOME/.zshrc\"\nPROMPT='{}'\nRPROMPT=''\n",
                dir.display(),
                ZSH_PROMPT
            ),
        ),
    ];
    for (name, body) in files {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
            std::fs::write(&path, body)?;
        }
    }
    Ok(dir)
}

/// Status of an agent session
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq)]
pub enum SessionStatus {
    /// Session is running and agent is active
    Running,
    /// Session exists but agent process has exited
    Stopped,
    /// Session was recovered from metadata (tmux or GitHub)
    Recovered,
}

/// Metadata stored with each agent session
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
pub struct AgentMetadata {
    /// Session name (e.g., "handy-agent-42")
    pub session: String,
    /// GitHub issue reference (e.g., "org/repo#42")
    pub issue_ref: Option<String>,
    /// Repository being worked on
    pub repo: Option<String>,
    /// Path to the worktree
    pub worktree: Option<String>,
    /// Type of agent (e.g., "claude", "aider")
    pub agent_type: String,
    /// Machine identifier for multi-machine disambiguation
    pub machine_id: String,
    /// ISO timestamp when session started
    pub started_at: String,
}

/// Information about a tmux session
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
pub struct TmuxSession {
    /// Session name
    pub name: String,
    /// Whether the session is attached
    pub attached: bool,
    /// Number of windows in the session
    pub windows: u32,
    /// Session creation time (Unix timestamp)
    pub created: u64,
    /// Agent metadata if this is a Handy session
    pub metadata: Option<AgentMetadata>,
    /// Current status
    pub status: SessionStatus,
    /// Smoothed state of agent sessions, and of research sessions as Running or Done
    pub activity: Option<super::detector::AgentActivity>,
}

/// Source of recovered session information
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub enum RecoverySource {
    /// Found in tmux, normal operation
    Tmux,
    /// Recovered from GitHub issue comment
    ForgeIssue,
    /// Confirmed by both sources
    Both,
}

/// Recommended action for a recovered session
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub enum RecoveryAction {
    /// tmux alive, continue monitoring
    Resume,
    /// tmux dead but work incomplete, offer restart
    Restart,
    /// orphan session, offer to kill/remove
    Cleanup,
    /// completed normally, nothing to do
    None,
}

/// A session recovered during startup
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct RecoveredSession {
    pub metadata: AgentMetadata,
    pub source: RecoverySource,
    pub tmux_alive: bool,
    pub worktree_exists: bool,
    pub recommended_action: RecoveryAction,
}

/// This session as a target. tmux takes a bare name for the start of another's too, so a gone
/// `handy-reviewer-1` would be `handy-reviewer-10`.
fn only(session_name: &str) -> String {
    format!("={session_name}")
}

/// Whether a tmux server runs with sessions; an error when it does not answer.
pub fn is_tmux_running() -> Result<bool, String> {
    Ok(client::run(&["list-sessions"])?.status.success())
}

/// The session already holding `issue_ref` (`repo#n` or `repo!n`), if any.
pub fn session_on(issue_ref: &str) -> Result<Option<String>, String> {
    Ok(holder_of(&list_sessions()?, issue_ref))
}

fn holder_of(sessions: &[TmuxSession], issue_ref: &str) -> Option<String> {
    sessions
        .iter()
        .find(|s| {
            s.metadata
                .as_ref()
                .and_then(|m| m.issue_ref.as_deref())
                .is_some_and(|r| r.eq_ignore_ascii_case(issue_ref))
        })
        .map(|s| s.name.clone())
}

static STARTING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Held while a worker starts on a ref; a second start on it fails until dropped.
pub struct Claim(String);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Ok(mut starting) = STARTING.lock() {
            starting.retain(|r| r != &self.0);
        }
    }
}

/// Refuses a second worker on the same issue or merge request, running or still starting.
pub fn claim(issue_ref: &str) -> Result<Claim, String> {
    let key = issue_ref.to_ascii_lowercase();
    {
        let mut starting = STARTING.lock().map_err(|e| e.to_string())?;
        if starting.contains(&key) {
            return Err(format!("{} is already starting a worker", issue_ref));
        }
        starting.push(key.clone());
    }
    let claim = Claim(key);
    if let Some(session) = session_on(issue_ref)? {
        return Err(format!(
            "{} already has a worker in {}; open that session or kill it first",
            issue_ref, session
        ));
    }
    Ok(claim)
}

/// One of our sessions as `list-sessions` gives it.
pub(crate) struct SessionRow {
    pub name: String,
    pub attached: bool,
    pub windows: u32,
    pub created: u64,
    pub activity: Option<u64>,
    pub pane_title: String,
    pub pane_command: String,
}

pub(crate) fn session_rows() -> Result<Vec<SessionRow>, String> {
    let output = client::run(&["list-sessions", "-F", LIST_FORMAT])?;
    if !output.status.success() {
        return Ok(vec![]);
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let ours = stdout.lines().filter(|l| l.starts_with(HANDY_PREFIX));
    ours.map(|l| session_row(l).ok_or_else(|| format!("session not understood: {l}")))
        .collect()
}

fn session_row(line: &str) -> Option<SessionRow> {
    let parts: Vec<&str> = line.split(FIELD_SEP).collect();
    if parts.len() < 7 {
        return None;
    }
    Some(SessionRow {
        name: parts[0].to_string(),
        attached: parts[1] != "0",
        windows: parts[2].parse().unwrap_or(1),
        created: parts[3].parse().unwrap_or(0),
        activity: parts[4].parse().ok(),
        pane_title: parts[5..parts.len() - 1].join(FIELD_SEP),
        pane_command: parts[parts.len() - 1].to_string(),
    })
}

/// Our sessions, agents and master. An error is no answer, never an empty list.
pub fn list_sessions() -> Result<Vec<TmuxSession>, String> {
    client::one_poll(|| {
        let mut sessions = Vec::new();
        for row in session_rows()? {
            let metadata = session_metadata(&row.name)?;
            let status = if is_shell(&row.pane_command) {
                SessionStatus::Stopped
            } else {
                SessionStatus::Running
            };
            sessions.push(TmuxSession {
                name: row.name,
                attached: row.attached,
                windows: row.windows,
                created: row.created,
                metadata,
                status,
                activity: None,
            });
        }
        Ok(sessions)
    })
}

/// Get metadata for a specific session from its environment variables
pub fn get_session_metadata(session_name: &str) -> Result<AgentMetadata, String> {
    session_metadata(session_name)?
        .ok_or_else(|| "Session not found or no environment set".to_string())
}

/// `None` when the session is gone; an error when it is there and could not be read.
pub(crate) fn session_metadata(session_name: &str) -> Result<Option<AgentMetadata>, String> {
    let output = client::run(&["show-environment", "-t", &only(session_name)])?;
    if !output.status.success() {
        if session_rows()?.iter().any(|r| r.name == session_name) {
            return Err(format!("the details of {session_name} could not be read"));
        }
        return Ok(None);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut env_vars: HashMap<String, String> = HashMap::new();

    for line in stdout.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if key.starts_with("HANDY_") {
                env_vars.insert(key.to_string(), value.to_string());
            }
        }
    }

    Ok(Some(AgentMetadata {
        session: session_name.to_string(),
        issue_ref: env_vars.get(ENV_ISSUE_REF).cloned(),
        repo: env_vars.get(ENV_REPO).cloned(),
        worktree: env_vars.get(ENV_WORKTREE).cloned(),
        agent_type: env_vars
            .get(ENV_AGENT_TYPE)
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        machine_id: env_vars
            .get(ENV_MACHINE_ID)
            .cloned()
            .unwrap_or_else(super::forge::machine_id),
        started_at: env_vars
            .get(ENV_STARTED_AT)
            .cloned()
            .unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
    }))
}

/// Create a new tmux session with metadata
pub fn create_session(
    session_name: &str,
    working_dir: Option<&str>,
    metadata: &AgentMetadata,
) -> Result<(), String> {
    create(session_name, working_dir, metadata, &[])
}

/// [`create_session`] with more variables on it. The session and all its variables are one
/// tmux command, so none is ever seen without them.
pub(super) fn create(
    session_name: &str,
    working_dir: Option<&str>,
    metadata: &AgentMetadata,
    more: &[(&str, &str)],
) -> Result<(), String> {
    // Validate session name - must start with handy- prefix (agents or master)
    if !session_name.starts_with(HANDY_PREFIX) {
        return Err(format!("Session name must start with '{}'", HANDY_PREFIX));
    }

    // Check if session already exists
    let existing = list_sessions()?;
    if existing.iter().any(|s| s.name == session_name) {
        return Err(format!("Session '{}' already exists", session_name));
    }

    let mut args = vec!["-d".to_string(), "-s".to_string(), session_name.to_string()];
    if let Some(dir) = working_dir {
        args.extend(["-c".to_string(), dir.to_string()]);
    }
    args.extend(prompt_env());
    let known = [
        (ENV_AGENT_TYPE, Some(&metadata.agent_type)),
        (ENV_MACHINE_ID, Some(&metadata.machine_id)),
        (ENV_STARTED_AT, Some(&metadata.started_at)),
        (ENV_ISSUE_REF, metadata.issue_ref.as_ref()),
        (ENV_REPO, metadata.repo.as_ref()),
        (ENV_WORKTREE, metadata.worktree.as_ref()),
    ];
    let known = known
        .iter()
        .filter_map(|(k, v)| Some((*k, v.as_ref()?.as_str())));
    for (key, value) in known.chain(more.iter().copied()) {
        let target = only(session_name);
        args.extend([";", "set-environment", "-t", &target, key, value].map(String::from));
    }
    let output = client::new_session(&args)?;
    if !output.status.success() {
        return Err(format!(
            "tmux error: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    configure_session(session_name);

    Ok(())
}

/// One variable from a session's environment, if set.
pub fn get_session_env_value(session_name: &str, key: &str) -> Option<String> {
    session_env(session_name, key).ok()?
}

/// [`get_session_env_value`], with an error when the server does not answer.
pub(crate) fn session_env(session_name: &str, key: &str) -> Result<Option<String>, String> {
    let out = client::run(&["show-environment", "-t", &only(session_name), key])?;
    let text = String::from_utf8_lossy(&out.stdout);
    let value = text.trim().strip_prefix(&format!("{}=", key));
    Ok(value.map(str::to_string))
}

/// Set an environment variable in a tmux session
pub(crate) fn set_session_env(session_name: &str, key: &str, value: &str) -> Result<(), String> {
    client::run_ok(&["set-environment", "-t", &only(session_name), key, value])
        .map(|_| ())
        .map_err(|e| format!("Failed to set {}: {}", key, e))
}

/// Ends a session and removes its sandbox. A sandbox that stays is only logged.
pub fn kill_session(session_name: &str) -> Result<(), String> {
    if let Some(left) = kill_session_and_sandbox(session_name)? {
        log::warn!("{session_name} ended, but {left}");
    }
    Ok(())
}

/// Ends a session, whatever Docker does; the answer says which sandbox may be left, and why.
pub fn kill_session_and_sandbox(session_name: &str) -> Result<Option<String>, String> {
    let meta = session_metadata(session_name)?;
    client::run_ok(&["kill-session", "-t", &only(session_name)])?;
    Ok(meta.and_then(|m| sandbox::end(&m).err()))
}

/// Get recent output from a session's pane
pub fn get_session_output(session_name: &str, lines: Option<u32>) -> Result<String, String> {
    let from = format!("-{}", lines.unwrap_or(100));
    let output = client::run_ok(&["capture-pane", "-t", session_name, "-p", "-S", &from])?;
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// A session's screen with its colour codes and joined lines; empty when it is gone.
pub(crate) fn capture_screen(session_name: &str) -> Result<Vec<u8>, String> {
    let output = client::run(&["capture-pane", "-p", "-e", "-J", "-t", session_name])?;
    Ok(if output.status.success() {
        output.stdout
    } else {
        Vec::new()
    })
}

/// Send a command to a session
/// If the command is empty, sends just Enter key
/// Special key sequences: Enter, Escape, Tab, Space, BSpace, Up, Down, Left, Right, etc.
pub fn send_command(session_name: &str, command: &str) -> Result<(), String> {
    if command.is_empty() {
        return send_keys(session_name, "Enter");
    }
    client::run_ok(&["send-keys", "-t", session_name, command, "Enter"]).map(|_| ())
}

/// Send an agent launch command as one atomic literal chunk with a trailing
/// carriage return, so a busy shell either receives all of it or none of it.
pub fn send_launch_command(session_name: &str, command: &str) -> Result<(), String> {
    let payload = format!("{}\r", command);
    client::run_ok(&["send-keys", "-l", "-t", session_name, "--", &payload]).map(|_| ())
}

pub(crate) fn is_shell(cmd: &str) -> bool {
    matches!(
        cmd,
        "bash" | "zsh" | "sh" | "fish" | "dash" | "ksh" | "tcsh" | "csh" | "nu" | "pwsh"
    )
}

/// The program in a session's pane. tmux answers with nothing, and no error, for a session that
/// does not exist, so nothing is an error here.
fn pane_current_command(session_name: &str) -> Result<String, String> {
    let format = "#{pane_current_command}";
    let output = client::run_ok(&["display-message", "-p", "-t", session_name, format])?;
    let command = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if command.is_empty() {
        return Err(format!("the pane of {session_name} could not be read"));
    }
    Ok(command)
}

/// Whether a session's pane runs a program other than its shell, such as an agent.
pub fn pane_runs_agent(session_name: &str) -> Result<bool, String> {
    Ok(!is_shell(&pane_current_command(session_name)?))
}

/// A screen line without colour codes or dim text; Claude shows its suggested prompt dim.
pub(super) fn typed_text(line: &str) -> String {
    text_of(line, false)
}

/// A screen line as tmux has it, without colour codes.
pub(super) fn shown_text(line: &str) -> String {
    text_of(line, true)
}

fn text_of(line: &str, with_dim: bool) -> String {
    let mut out = String::new();
    let mut dim = false;
    let mut rest = line;
    while let Some(at) = rest.find('\x1b') {
        if !dim {
            out.push_str(&rest[..at]);
        }
        let seq = &rest[at + 1..];
        let Some(end) = seq
            .strip_prefix('[')
            .and_then(|s| s.find(|c: char| c.is_ascii_alphabetic()))
        else {
            rest = seq;
            continue;
        };
        let code = &seq[1..end + 2];
        if code.ends_with('m') {
            for p in code.trim_end_matches('m').split(';') {
                match p {
                    "2" => dim = !with_dim,
                    "" | "0" | "22" => dim = false,
                    _ => {}
                }
            }
        }
        rest = &seq[end + 2..];
    }
    if !dim {
        out.push_str(rest);
    }
    out
}

/// Interrupt whatever runs in the pane and wait until a bare shell is back.
pub(super) fn stop_pane_process(session_name: &str) -> Result<(), String> {
    use std::time::{Duration, Instant};

    if !pane_runs_agent(session_name)? {
        return Ok(());
    }

    let deadline = Instant::now() + Duration::from_millis(3500);
    let mut next_interrupt = Instant::now();
    loop {
        if Instant::now() >= next_interrupt {
            send_keys(session_name, "C-c")?;
            next_interrupt = Instant::now() + Duration::from_millis(300);
        }
        std::thread::sleep(Duration::from_millis(80));
        if pane_runs_agent(session_name) == Ok(false) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Process in '{}' did not stop within 3.5s",
                session_name
            ));
        }
    }
}

/// Takes [`client::set_by_launcher`] out of the environment. Called first in `main`, before any
/// thread exists to read the environment.
pub fn clear_launcher_env() {
    for (key, _) in std::env::vars_os() {
        if client::set_by_launcher(&key.to_string_lossy()) {
            std::env::remove_var(key);
        }
    }
}

/// Variables that turn colour off in every program a session runs.
const COLOUR_OPT_OUTS: &[&str] = &["NO_COLOR", "CLICOLOR"];

/// Keeps a parent shell's colour opt-outs out of the tmux server this app starts.
/// Called first in `run`, before any thread exists to read the environment.
pub fn clear_colour_opt_outs() {
    for key in COLOUR_OPT_OUTS {
        std::env::remove_var(key);
    }
    std::env::set_var("COLORTERM", "truecolor");
}

/// Clears the opt-outs from a server already running and passes truecolor through.
pub fn prepare_server_colour() {
    let mut runs: Vec<Vec<&str>> = COLOUR_OPT_OUTS
        .iter()
        .map(|key| vec!["set-environment", "-g", "-u", key])
        .collect();
    runs.push(vec!["set-environment", "-g", "COLORTERM", "truecolor"]);
    let features = client::run(&["show-options", "-s", "terminal-features"])
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    if !features.contains("xterm-256color:RGB") {
        runs.push(vec![
            "set-option",
            "-sa",
            "terminal-features",
            "xterm-256color:RGB",
        ]);
    }
    for args in runs {
        let _ = client::run(&args);
    }
}

/// Per-session status bar and mouse. Never uses `-g`: global options would
/// clobber the user's own tmux sessions on this server.
pub(crate) fn configure_session(session_name: &str) {
    const OPTS: &[(&str, &str)] = &[
        ("mouse", "on"),
        ("status", "on"),
        ("status-style", "bg=default,fg=#e6e9ef"),
        ("status-left", ""),
        ("status-left-length", "0"),
        ("status-justify", "left"),
        ("status-right", "#[fg=#7c8495]handy · C-b d detach "),
        ("status-right-length", "120"),
    ];
    for (key, value) in OPTS {
        let _ = client::run(&["set-option", "-t", session_name, key, value]);
    }
}

/// Send raw keys to a session without appending Enter
/// Use this for special keys like Escape, Tab, or partial input
pub fn send_keys(session_name: &str, keys: &str) -> Result<(), String> {
    client::run_ok(&["send-keys", "-t", session_name, keys]).map(|_| ())
}

/// Recover agent sessions on startup
pub fn recover_sessions() -> Result<Vec<RecoveredSession>, String> {
    let sessions = list_sessions()?;
    let mut recovered = Vec::new();

    for session in sessions {
        if let Some(metadata) = session.metadata {
            // Only recover sessions from this machine
            if !super::forge::is_this_machine(&metadata.machine_id) {
                continue;
            }

            let worktree_exists = metadata
                .worktree
                .as_ref()
                .map(|p| std::path::Path::new(p).exists())
                .unwrap_or(false);

            let tmux_alive = session.status == SessionStatus::Running;

            let recommended_action = match (tmux_alive, worktree_exists) {
                (true, _) => RecoveryAction::Resume,
                (false, true) => RecoveryAction::Restart,
                (false, false) => RecoveryAction::Cleanup,
            };

            recovered.push(RecoveredSession {
                metadata,
                source: RecoverySource::Tmux,
                tmux_alive,
                worktree_exists,
                recommended_action,
            });
        }
    }

    Ok(recovered)
}

/// Result of attempting to recover/restart sessions
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct RecoveryResult {
    /// Session name
    pub session: String,
    /// Whether recovery was successful
    pub success: bool,
    /// Action that was taken
    pub action: RecoveryAction,
    /// Error message if recovery failed
    pub error: Option<String>,
}

/// Attempt to recover all sessions that need attention.
///
/// For sessions with `RecoveryAction::Restart`, this will restart the agent.
/// For sessions with `RecoveryAction::Cleanup`, this will kill the session.
/// Sessions with `RecoveryAction::Resume` are left as-is (already running).
///
/// Also cleans up any orphaned Docker containers (containers without corresponding tmux sessions).
///
/// Returns results for each session that was processed.
pub fn recover_all_sessions(
    auto_restart: bool,
    auto_cleanup: bool,
) -> Result<Vec<RecoveryResult>, String> {
    let sessions = recover_sessions()?;
    let mut results = Vec::new();

    for session in sessions {
        let result = match session.recommended_action {
            RecoveryAction::Resume => {
                // Already running, nothing to do
                RecoveryResult {
                    session: session.metadata.session.clone(),
                    success: true,
                    action: RecoveryAction::Resume,
                    error: None,
                }
            }
            RecoveryAction::Restart => {
                if auto_restart {
                    match restart_agent(&session.metadata.session) {
                        Ok(()) => RecoveryResult {
                            session: session.metadata.session.clone(),
                            success: true,
                            action: RecoveryAction::Restart,
                            error: None,
                        },
                        Err(e) => RecoveryResult {
                            session: session.metadata.session.clone(),
                            success: false,
                            action: RecoveryAction::Restart,
                            error: Some(e),
                        },
                    }
                } else {
                    RecoveryResult {
                        session: session.metadata.session.clone(),
                        success: false,
                        action: RecoveryAction::Restart,
                        error: Some("Auto-restart disabled".to_string()),
                    }
                }
            }
            RecoveryAction::Cleanup => {
                if auto_cleanup {
                    match kill_session(&session.metadata.session) {
                        Ok(()) => RecoveryResult {
                            session: session.metadata.session.clone(),
                            success: true,
                            action: RecoveryAction::Cleanup,
                            error: None,
                        },
                        Err(e) => RecoveryResult {
                            session: session.metadata.session.clone(),
                            success: false,
                            action: RecoveryAction::Cleanup,
                            error: Some(e),
                        },
                    }
                } else {
                    RecoveryResult {
                        session: session.metadata.session.clone(),
                        success: false,
                        action: RecoveryAction::Cleanup,
                        error: Some("Auto-cleanup disabled".to_string()),
                    }
                }
            }
            RecoveryAction::None => {
                // Nothing to do
                RecoveryResult {
                    session: session.metadata.session.clone(),
                    success: true,
                    action: RecoveryAction::None,
                    error: None,
                }
            }
        };

        results.push(result);
    }

    // Also clean up orphaned Docker containers
    // This catches containers that were left behind when tmux sessions were killed externally
    if let Ok(orphan_result) = super::docker::cleanup_orphaned_containers() {
        if orphan_result.removed > 0 {
            log::info!(
                "Cleaned up {} orphaned Docker containers during session recovery",
                orphan_result.removed
            );
        }
    }

    Ok(results)
}

/// Port mapping configuration for container
#[derive(Debug, Clone)]
pub struct PortMapping {
    /// Host port to bind
    pub host_port: u16,
    /// Container port to expose
    pub container_port: u16,
    /// Protocol (tcp or udp), defaults to tcp
    pub protocol: Option<String>,
}

impl PortMapping {
    /// Create a new port mapping (same port on host and container)
    pub fn new(port: u16) -> Self {
        Self {
            host_port: port,
            container_port: port,
            protocol: None,
        }
    }

    /// Create a port mapping with different host and container ports
    pub fn mapped(host_port: u16, container_port: u16) -> Self {
        Self {
            host_port,
            container_port,
            protocol: None,
        }
    }

    /// Format as Docker -p argument
    pub fn to_docker_arg(&self) -> String {
        match &self.protocol {
            Some(proto) => format!("-p {}:{}/{}", self.host_port, self.container_port, proto),
            None => format!("-p {}:{}", self.host_port, self.container_port),
        }
    }
}

/// Configuration for sandboxed agent execution
#[derive(Debug, Clone)]
pub struct SandboxedAgentConfig {
    pub(super) sandbox: Sandbox,
    /// Path to the worktree (will be mounted in container)
    pub worktree_path: String,
    /// Container memory limit (e.g., "4g")
    pub memory_limit: Option<String>,
    /// Container CPU limit (e.g., "2")
    pub cpu_limit: Option<String>,
    /// Whether to use --dangerously-skip-permissions (safe in sandbox)
    pub auto_accept: bool,
    /// Port mappings for the container (host:container)
    pub ports: Vec<PortMapping>,
    /// Whether to auto-detect common development ports from the project
    pub auto_detect_ports: bool,
    /// Whether to join the shared agent network for inter-container communication
    pub use_agent_network: bool,
    /// Whether to remap ports to unique ranges (avoids conflicts between agents)
    pub remap_ports: bool,
}

/// Build a Docker command that runs the agent inside a container
///
/// This wraps the agent command in a Docker container with:
/// - The worktree mounted at /workspace
/// - GitHub and Anthropic credentials passed from environment
/// - Resource limits applied
/// - Shared network for inter-container communication (optional)
/// - Port remapping to unique ranges (optional, avoids conflicts)
pub fn build_sandboxed_agent_command(
    agent_type: &str,
    repo: &str,
    issue_number: u64,
    issue_title: Option<&str>,
    config: &SandboxedAgentConfig,
) -> Result<String, String> {
    use super::docker;

    // First get the base agent command
    let inner_command = build_agent_command_inner(
        agent_type,
        repo,
        issue_number,
        issue_title,
        config.auto_accept,
    )?;

    // Build docker run command
    let container_name = &config.sandbox.name;
    let image = "node:20-bookworm"; // Base image with Node.js for Claude Code

    let mut docker_args = vec![
        "docker run --rm -it".to_string(),
        format!("--name {}", container_name),
        format!(
            "--label {}",
            super::forge::shell_quote(&config.sandbox.label())
        ),
        format!("-v {}:/workspace", config.worktree_path),
        "-w /workspace".to_string(),
    ];

    // Join the shared agent network if enabled
    // This allows containers to communicate via container names as hostnames
    if config.use_agent_network {
        // Ensure network exists (will be created if needed)
        if let Err(e) = docker::ensure_agent_network() {
            log::warn!("Failed to create agent network: {}", e);
        } else {
            docker_args.push(format!("--network {}", docker::get_agent_network_name()));
            // Set hostname to container name for easy discovery
            docker_args.push(format!("--hostname {}", container_name));
        }
    }

    // Add resource limits
    if let Some(ref mem) = config.memory_limit {
        docker_args.push(format!("-m {}", mem));
    }
    if let Some(ref cpu) = config.cpu_limit {
        docker_args.push(format!("--cpus {}", cpu));
    }

    // Add port mappings (with optional remapping to unique ranges)
    if config.remap_ports {
        // Remap ports to unique ranges to avoid conflicts between agents
        for port_mapping in &config.ports {
            let host_port = docker::remap_port_to_range(port_mapping.container_port, issue_number);
            let remapped = PortMapping {
                host_port,
                container_port: port_mapping.container_port,
                protocol: port_mapping.protocol.clone(),
            };
            docker_args.push(remapped.to_docker_arg());
        }
    } else {
        // Use ports as-is
        for port_mapping in &config.ports {
            docker_args.push(port_mapping.to_docker_arg());
        }
    }

    // Pass through credentials from host environment
    docker_args.push("-e GH_TOKEN".to_string());
    docker_args.push("-e GITHUB_TOKEN".to_string());
    docker_args.push("-e ANTHROPIC_API_KEY".to_string());

    // Add context env vars
    docker_args.push(format!("-e HANDY_ISSUE_REF={}#{}", repo, issue_number));
    docker_args.push(format!("-e HANDY_AGENT_TYPE={}", agent_type));
    docker_args.push(format!("-e HANDY_CONTAINER_NAME={}", container_name));

    // Add port range info so the agent knows which ports it can use
    if config.remap_ports {
        let (base, end) = docker::allocate_port_range(issue_number);
        docker_args.push(format!("-e HANDY_PORT_RANGE_BASE={}", base));
        docker_args.push(format!("-e HANDY_PORT_RANGE_END={}", end));
    }

    // Add image and command
    docker_args.push(image.to_string());
    docker_args.push("sh -c".to_string());

    // Install Claude Code and run the agent command
    let install_and_run = format!("npm install -g @anthropic/claude-code && {}", inner_command);
    docker_args.push(format!("'{}'", install_and_run.replace('\'', "'\\''")));

    Ok(docker_args.join(" "))
}

/// Build the inner agent command (used both directly and inside containers)
fn build_agent_command_inner(
    agent_type: &str,
    repo: &str,
    issue_number: u64,
    issue_title: Option<&str>,
    auto_accept: bool,
) -> Result<String, String> {
    let task =
        super::forge::shell_quote(&super::forge::worker_task(repo, issue_number, issue_title));
    let command = match agent_type.to_lowercase().as_str() {
        "claude" if auto_accept => format!("claude --dangerously-skip-permissions {}", task),
        "claude" => format!("claude {}", task),
        "aider" => format!("aider --message {}", task),
        "codex" | "openai" => format!("codex {}", task),
        "gemini" => format!("gemini-cli {}", task),
        "ollama" | "local" => format!("ollama run codellama {}", task),
        "manual" => {
            format!(
                "echo '🔧 Manual work session for issue {}#{}. The worktree is ready for you to work in.'",
                repo, issue_number
            )
        }
        _ => {
            return Err(format!(
                "Unknown agent type '{}'. Supported types: claude, aider, codex, gemini, ollama, manual",
                agent_type
            ));
        }
    };

    Ok(format!("KBVE_AGENT_ROLE=worker {}", command))
}

/// Build the command to start an agent based on type and context
///
/// Returns the shell command that should be sent to the tmux session
/// to start the appropriate agent with the issue context.
/// This is for non-sandboxed execution (auto_accept = false).
pub fn build_agent_command(
    agent_type: &str,
    repo: &str,
    issue_number: u64,
    issue_title: Option<&str>,
) -> Result<String, String> {
    // Non-sandboxed mode: don't auto-accept
    build_agent_command_inner(agent_type, repo, issue_number, issue_title, false)
}

/// The shell line that starts an agent on an issue in a session.
pub fn agent_command(
    session_name: &str,
    agent_type: &str,
    repo: &str,
    issue_number: u64,
    issue_title: Option<&str>,
) -> Result<String, String> {
    if agent_type.eq_ignore_ascii_case("claude") {
        let task = super::forge::worker_task(repo, issue_number, issue_title);
        super::relay::claude_command(super::relay::Role::Worker, session_name, &task)
    } else {
        build_agent_command(agent_type, repo, issue_number, issue_title)
    }
}

/// Restart an agent in an existing session
///
/// Use this for recovery when a session exists but the agent process has stopped.
/// This will attempt to restart the agent with the same context.
pub fn restart_agent(session_name: &str) -> Result<(), String> {
    // Get metadata to rebuild the agent command
    let metadata = get_session_metadata(session_name)?;
    if let Some(sandbox) = sandbox::of_session(&metadata)? {
        return Err(format!(
            "{session_name} was started in the sandbox {} and is not restarted without it; \
stop it and start the issue again",
            sandbox.name
        ));
    }

    let repo = metadata
        .repo
        .ok_or("Session has no repository metadata - cannot restart")?;

    let issue_number = metadata
        .issue_ref
        .as_ref()
        .and_then(|r| r.split('#').next_back())
        .and_then(|n| n.parse::<u64>().ok())
        .ok_or("Session has no valid issue reference - cannot restart")?;

    // Start the agent with the stored metadata
    let command = agent_command(
        session_name,
        &metadata.agent_type,
        &repo,
        issue_number,
        None, // We don't store the title in metadata, agent will fetch from GitHub
    )?;
    launch_agent_command(session_name, &command)
}

/// Generate a session name for an issue
pub fn session_name_for_issue(issue_number: u32) -> String {
    format!("{}{}", SESSION_PREFIX, issue_number)
}

/// Generate a session name for a manual (non-issue) session
pub fn session_name_manual(suffix: &str) -> String {
    format!("{}manual-{}", SESSION_PREFIX, suffix)
}

#[cfg(test)]
mod tests {
    use super::super::docker_client::stand_in::Docker;
    use super::super::sandbox::tests::{meta, tree};
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;
    use std::path::Path;

    #[test]
    fn no_child_inherits_the_env_of_what_started_the_app() {
        let names = ["MOON_WORKSPACE_ROOT", "RUSTUP_TOOLCHAIN", "CARGO"];
        for name in names {
            std::env::set_var(name, "/elsewhere");
        }
        clear_launcher_env();
        let env = std::process::Command::new("env").output().unwrap().stdout;
        let env = String::from_utf8_lossy(&env);
        for name in names {
            let set = format!("{name}=");
            assert!(!env.lines().any(|l| l.starts_with(&set)), "{name}");
        }
    }

    #[test]
    fn the_input_box_is_between_the_last_two_rules() {
        let rule = "──────────── handy-master ─";
        let screen = |box_lines: &str| {
            format!("❯ an old message\n⏺ reply\n{rule}\n{box_lines}\n────────\n  [CAVEMAN]\n")
        };
        let draft_in = |s: &str| super::super::prompt::box_in(s).map(|d| d.text);
        assert_eq!(draft_in(&screen("❯ ")).as_deref(), Some(""));
        assert_eq!(draft_in(&screen("❯\u{a0}")).as_deref(), Some(""));
        assert_eq!(
            draft_in(&screen("❯ accept 1158 as is\n  and open the issue")).as_deref(),
            Some("accept 1158 as is and open the issue")
        );
        assert_eq!(draft_in(&screen("Do you want to proceed?")), None);
        assert_eq!(draft_in("no box here"), None);
        let coloured = "\x1b[38;5;244m────\n\x1b[39m❯\u{a0}\x1b[2maccept 1158 as is\x1b[0m\n\x1b[38;5;244m────\n";
        assert_eq!(draft_in(coloured).as_deref(), Some(""));
        let typed = "\x1b[38;5;244m────\n\x1b[39m❯\u{a0}merge \x1b[1m1158\x1b[22m\n────\n";
        assert_eq!(draft_in(typed).as_deref(), Some("merge 1158"));
    }

    fn session(name: &str, issue_ref: Option<&str>) -> TmuxSession {
        TmuxSession {
            name: name.into(),
            attached: false,
            windows: 1,
            created: 0,
            metadata: Some(AgentMetadata {
                session: name.into(),
                issue_ref: issue_ref.map(Into::into),
                repo: None,
                worktree: None,
                agent_type: "claude".into(),
                machine_id: String::new(),
                started_at: String::new(),
            }),
            status: SessionStatus::Running,
            activity: None,
        }
    }

    #[test]
    fn holder_of_tells_issues_from_merge_requests() {
        let sessions = [
            session("handy-master", None),
            session("handy-issue-7-1", Some("kbve/workspace#7")),
            session("handy-mr-9-1", Some("kbve/workspace!9")),
        ];
        assert_eq!(
            holder_of(&sessions, "KBVE/workspace#7").as_deref(),
            Some("handy-issue-7-1")
        );
        assert_eq!(
            holder_of(&sessions, "kbve/workspace!9").as_deref(),
            Some("handy-mr-9-1")
        );
        assert_eq!(holder_of(&sessions, "kbve/workspace#9"), None);
        assert_eq!(holder_of(&sessions, "kbve/workspace!7"), None);
    }

    #[test]
    fn claim_refuses_a_second_start_until_the_first_drops() {
        let r = "test/claim!424242";
        let first = claim(r).expect("first claim");
        assert!(claim(&r.to_uppercase()).is_err());
        drop(first);
        assert!(claim(r).is_ok());
    }

    #[test]
    fn session_shells_prompt_without_user_or_host() {
        let env = prompt_env();
        let Some(zdotdir) = env.iter().find_map(|e| e.strip_prefix("ZDOTDIR=")) else {
            panic!("no ZDOTDIR in {:?}", env);
        };
        let out = std::process::Command::new("zsh")
            .args(["-lic", "print -r -- \"<$PROMPT>\""])
            .env("ZDOTDIR", zdotdir)
            .output()
            .expect("this test needs zsh");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains(&format!("<{}>", ZSH_PROMPT)), "{}", text);
    }

    #[test]
    fn test_session_name_generation() {
        assert_eq!(session_name_for_issue(42), "handy-agent-42");
        assert_eq!(session_name_manual("test"), "handy-agent-manual-test");
    }

    #[test]
    fn a_silent_server_is_an_error_and_never_an_empty_list() {
        let tmux = StandIn::new(NEVER);
        assert!(list_sessions().is_err());
        assert!(is_tmux_running().is_err());
        assert!(recover_all_sessions(true, true).is_err());
        assert!(claim("kbve/workspace#1").is_err());
        assert!(pane_runs_agent("handy-master").is_err());
        assert!(kill_session("handy-master").is_err());
        assert!(!tmux.ran("kill-session"));
    }

    /// A tmux with a sandboxed session on issue 5 in `path`.
    fn sandboxed(path: &str) -> StandIn {
        let started = "2026-12-26T10:00:00+00:00";
        let meta = meta(path, "handy-issue-5-1", started);
        Sandbox::of("handy-sandbox-5", &meta).note(path).unwrap();
        StandIn::patient(&format!(
            "case \"$*\" in *show-environment*) echo 'HANDY_ISSUE_REF=kbve/workspace#5'
echo 'HANDY_REPO=kbve/workspace'; echo 'HANDY_WORKTREE={path}'
echo 'HANDY_STARTED_AT={started}';; esac"
        ))
    }

    #[test]
    fn a_session_ends_before_docker_is_asked_and_though_it_never_answers() {
        let (_dir, path) = tree();
        let tmux = sandboxed(&path);
        let docker = Docker::new(&format!(
            "[ -e '{path}/ended' ] && touch '{path}/after'; {NEVER}"
        ));
        tmux.plays(&format!(
            "case \"$*\" in *kill-session*) touch '{path}/ended';; \
*show-environment*) echo 'HANDY_WORKTREE={path}'
echo 'HANDY_STARTED_AT=2026-12-26T10:00:00+00:00';; esac"
        ));
        let left = kill_session_and_sandbox("handy-issue-5-1")
            .unwrap()
            .unwrap();
        assert!(Path::new(&path).join("after").exists());
        assert!(left.contains("handy-sandbox-5 may still run"), "{left}");
        assert!(left.contains("not answering"), "{left}");
        assert_eq!((docker.calls().len(), docker.alive()), (1, 0));
        assert_eq!(kill_session("handy-issue-5-1"), Ok(()));
        assert_eq!(sandbox::noted(&path).unwrap().len(), 1);
    }

    #[test]
    fn a_session_without_a_sandbox_ends_without_docker() {
        let (_dir, path) = tree();
        let _tmux = sandboxed(&path);
        std::fs::remove_dir_all(Path::new(&path).join(".git/handy-sandboxes")).unwrap();
        let docker = Docker::new(NEVER);
        assert_eq!(kill_session_and_sandbox("handy-issue-5-1"), Ok(None));
        assert!(docker.calls().is_empty());
    }

    #[test]
    fn a_sandboxed_session_is_not_restarted_on_the_host() {
        let (_dir, path) = tree();
        let tmux = sandboxed(&path);
        let why = restart_agent("handy-issue-5-1").unwrap_err();
        assert!(why.contains("not restarted without it"), "{why}");
        assert!(!tmux.ran("send-keys"));
    }

    #[test]
    fn a_session_whose_metadata_got_no_answer_fails_the_whole_list() {
        let row = "handy-issue-1-1|||0|||1|||5|||6|||t|||claude";
        let tmux = StandIn::new(&format!(
            "case \"$*\" in *list-sessions*) echo '{row}';; *) {NEVER};; esac"
        ));
        assert!(list_sessions().is_err());
        drop(tmux);
        let _tmux = StandIn::patient(&format!(
            "case \"$*\" in *list-sessions*) echo '{row}';; *) echo HANDY_WORKTREE=/w;; esac"
        ));
        let found = list_sessions().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].status, SessionStatus::Running);
        let meta = found[0].metadata.as_ref().unwrap();
        assert_eq!(meta.worktree.as_deref(), Some("/w"));
    }

    #[test]
    fn a_session_that_could_not_be_read_is_not_taken_for_gone_or_idle() {
        let row = "handy-issue-1-1|||0|||1|||5|||6|||a|||b|||";
        let list = format!("*list-sessions*) echo '{row}';;");
        let _tmux = StandIn::new(&format!(
            "case \"$*\" in {list} *show-environment*) kill -9 $$;; esac"
        ));
        assert!(list_sessions().is_err(), "killed while reading");
        let tmux = StandIn::new(&format!(
            "case \"$*\" in {list} *show-environment*) exit 1;; esac"
        ));
        assert!(list_sessions().is_err());
        assert!(kill_session("handy-issue-1-1").is_err());
        assert!(!tmux.ran("kill-session"));
        assert!(pane_runs_agent("handy-issue-1-1").is_err(), "no output");
        assert_eq!(session_metadata("handy-gone"), Ok(None));
        tmux.plays(&format!("case \"$*\" in {list} esac"));
        let found = list_sessions().unwrap();
        assert_eq!(found[0].status, SessionStatus::Running);
        tmux.plays("echo handy-odd");
        assert!(list_sessions().is_err(), "a row it cannot read");
    }
}
