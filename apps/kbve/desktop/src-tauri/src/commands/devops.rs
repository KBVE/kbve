//! DevOps-related Tauri commands.

use crate::devops::{
    check_all_dependencies,
    forge::{
        self, ForgeAuthStatus, ForgeComment, ForgeIssue, ForgePullRequest, IssueAgentMetadata,
        IssueWithAgent, PrStatus,
    },
    operations::agent_lifecycle::PrDetectionResult,
    orchestrator::{
        self, AgentStatus, CompleteWorkResult, SpawnConfig, SpawnResult, WorkflowConfig,
    },
    tmux::{
        self, AgentMetadata, Delivery, RecoveredSession, RecoveryResult, SessionChoice,
        TmuxSession, SOCKET_NAME,
    },
    tmux_client,
    worktree::{self, CollisionCheck, WorktreeConfig, WorktreeCreateResult, WorktreeInfo},
    DevOpsDependencies,
};
use crate::settings;
use tauri::{AppHandle, Emitter};

/// Check if required DevOps dependencies (gh, tmux) are installed.
/// Runs in a blocking task to avoid freezing the UI.
#[tauri::command]
#[specta::specta]
pub async fn check_devops_dependencies() -> Result<DevOpsDependencies, String> {
    tokio::task::spawn_blocking(check_all_dependencies)
        .await
        .map_err(|e| format!("Failed to check dependencies: {}", e))
}

/// Launch authentication flow for a CLI tool by creating a tmux session.
/// Returns the session name so the user can attach to it.
#[tauri::command]
#[specta::specta]
pub async fn launch_cli_auth(tool_name: String) -> Result<String, String> {
    super::blocking(move || {
        let session_name = format!("handy-auth-{}", tool_name);

        // Determine the command to run based on the tool
        let auth_command = match tool_name.as_str() {
            "glab" => "glab auth login",
            "gh" => "gh auth login",
            "claude" => "claude",
            _ => return Err(format!("Unknown tool: {}", tool_name)),
        };

        // Create a tmux session that runs the auth command
        // The session will stay open so the user can complete the OAuth flow
        let result = tmux_client::new_session(&[
            "-d",
            "-s",
            &session_name,
            "-x",
            "120",
            "-y",
            "30",
            auth_command,
        ]);

        match result {
            Ok(output) => {
                if output.status.success() {
                    // Open Terminal.app and attach to the session
                    let _ = std::process::Command::new("open")
                        .args(["-a", "Terminal"])
                        .spawn();

                    // Give Terminal a moment to open, then attach
                    std::thread::sleep(std::time::Duration::from_millis(500));

                    // Attach using the same socket
                    let _ = std::process::Command::new("osascript")
                        .args([
                            "-e",
                            &format!(
                                "tell application \"Terminal\" to do script \"tmux -N -L {} attach-session -t {}\"",
                                SOCKET_NAME,
                                session_name
                            ),
                        ])
                        .spawn();

                    Ok(session_name)
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    Err(format!("Failed to create auth session: {}", stderr))
                }
            }
            Err(e) => Err(e),
        }
    })
    .await
}

/// Attach to an existing tmux session by opening Terminal.app.
#[tauri::command]
#[specta::specta]
pub async fn attach_tmux_session(session_name: String) -> Result<(), String> {
    super::blocking(move || {
        // Open Terminal.app
        let _ = std::process::Command::new("open")
            .args(["-a", "Terminal"])
            .spawn();

        // Give Terminal a moment to open, then attach
        std::thread::sleep(std::time::Duration::from_millis(500));

        // Attach to the session using the handy socket
        let result = std::process::Command::new("osascript")
            .args([
                "-e",
                &format!(
                    "tell application \"Terminal\" to do script \"tmux -N -L {} attach-session -t {}\"",
                    SOCKET_NAME, session_name
                ),
            ])
            .output();

        match result {
            Ok(output) => {
                if output.status.success() {
                    Ok(())
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    Err(format!("Failed to attach to session: {}", stderr))
                }
            }
            Err(e) => Err(format!("Failed to run osascript: {}", e)),
        }
    })
    .await
}

/// Open an embedded PTY attached to a tmux session for xterm.js rendering.
#[tauri::command]
#[specta::specta]
pub async fn open_tmux_terminal(
    session_name: String,
    cols: u16,
    rows: u16,
    pty: tauri::State<'_, std::sync::Arc<crate::pty::PtyManager>>,
) -> Result<String, String> {
    let name = session_name.clone();
    super::blocking(move || {
        for (key, value) in [("window-size", "latest"), ("mouse", "on")] {
            tmux_client::run(&["set-option", "-t", &name, key, value])?;
        }
        Ok::<(), String>(())
    })
    .await?;

    let pane_id = format!("tmux-attach-{}", session_name);
    let (shell, args) = tmux_client::attach(&session_name);
    let cfg = crate::pty::PtySpawnConfig {
        shell: Some(shell),
        args,
        cwd: None,
        rows,
        cols,
        env: vec![("TERM".to_string(), "xterm-256color".to_string())],
    };

    match pty.spawn(pane_id.clone(), cfg.clone()) {
        Ok(()) => Ok(pane_id),
        Err(crate::pty::PtyError::AlreadyExists) => {
            let _ = pty.kill(&pane_id);
            pty.spawn(pane_id.clone(), cfg)
                .map(|_| pane_id)
                .map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// List all Handy agent tmux sessions.
#[tauri::command]
#[specta::specta]
pub async fn list_tmux_sessions(
    actor: tauri::State<'_, crate::devops::actor::DevOpsActorHandle>,
) -> Result<Vec<TmuxSession>, String> {
    let actor = actor.inner().clone();
    super::blocking(move || match actor.sessions() {
        Some(sessions) => Ok(sessions),
        None => tmux::list_sessions(),
    })
    .await
}

/// The merge requests each reviewer session holds.
#[tauri::command]
#[specta::specta]
pub async fn reviewer_claims() -> Result<Vec<crate::devops::reviewers::ReviewerClaim>, String> {
    super::blocking(|| Ok(crate::devops::reviewers::claims())).await
}

/// Get metadata for a specific tmux session.
#[tauri::command]
#[specta::specta]
pub async fn get_tmux_session_metadata(session_name: String) -> Result<AgentMetadata, String> {
    super::blocking(move || tmux::get_session_metadata(&session_name)).await
}

/// Create a new tmux session with metadata.
#[tauri::command]
#[specta::specta]
pub async fn create_tmux_session(
    actor: tauri::State<'_, crate::devops::actor::DevOpsActorHandle>,
    session_name: String,
    working_dir: Option<String>,
    issue_ref: Option<String>,
    repo: Option<String>,
    agent_type: String,
) -> Result<(), String> {
    let actor = actor.inner().clone();
    super::blocking(move || {
        let metadata = AgentMetadata {
            session: session_name.clone(),
            issue_ref,
            repo,
            worktree: working_dir.clone(),
            agent_type,
            machine_id: crate::devops::forge::machine_id(),
            started_at: chrono::Utc::now().to_rfc3339(),
        };

        let result = tmux::create_session(&session_name, working_dir.as_deref(), &metadata);
        if result.is_ok() {
            actor.poke();
        }
        result
    })
    .await
}

/// Kill a tmux session.
#[tauri::command]
#[specta::specta]
pub async fn kill_tmux_session(
    actor: tauri::State<'_, crate::devops::actor::DevOpsActorHandle>,
    session_name: String,
) -> Result<(), String> {
    let actor = actor.inner().clone();
    super::blocking(move || {
        let result =
            crate::devops::cleanup::end_session(&session_name, "the owner ended it in the app");
        if result.is_ok() {
            actor.poke();
        }
        result
    })
    .await
}

/// Get recent output from a tmux session.
#[tauri::command]
#[specta::specta]
pub async fn get_tmux_session_output(
    session_name: String,
    lines: Option<u32>,
) -> Result<String, String> {
    super::blocking(move || tmux::get_session_output(&session_name, lines)).await
}

/// Send a command to a tmux session (appends Enter key).
/// If command is empty, sends just Enter key.
#[tauri::command]
#[specta::specta]
pub async fn send_tmux_command(session_name: String, command: String) -> Result<(), String> {
    super::blocking(move || tmux::send_command(&session_name, &command)).await
}

/// Sends a message to the agent in a session as `handy send` does. A choice on its screen refuses
/// it; `answer_session_choice` answers one.
#[tauri::command]
#[specta::specta]
pub async fn send_session_message(session_name: String, text: String) -> Result<Delivery, String> {
    super::blocking(move || Ok(tmux::type_message(&session_name, &text).into())).await
}

/// The choice the agent in a session waits on, if any.
#[tauri::command]
#[specta::specta]
pub async fn get_session_choice(session_name: String) -> Result<Option<SessionChoice>, String> {
    super::blocking(move || tmux::session_choice(&session_name)).await
}

/// Answers the choice in a session with the number of one of its options, if it is still `asked`.
#[tauri::command]
#[specta::specta]
pub async fn answer_session_choice(
    session_name: String,
    asked: SessionChoice,
    number: u8,
) -> Result<Delivery, String> {
    super::blocking(move || Ok(tmux::answer_choice(&session_name, &asked, number).into())).await
}

/// Send raw keys to a tmux session without appending Enter.
/// Use for special keys: Enter, Escape, Tab, Space, BSpace, Up, Down, Left, Right, C-c, etc.
#[tauri::command]
#[specta::specta]
pub async fn send_tmux_keys(session_name: String, keys: String) -> Result<(), String> {
    super::blocking(move || tmux::send_keys(&session_name, &keys)).await
}

/// Recover agent sessions on startup.
#[tauri::command]
#[specta::specta]
pub async fn recover_tmux_sessions() -> Result<Vec<RecoveredSession>, String> {
    super::blocking(tmux::recover_sessions).await
}

/// Restart an agent in an existing tmux session.
///
/// Use this for recovery when a session exists but the agent process has stopped.
/// This reads the session metadata and restarts the appropriate agent command.
#[tauri::command]
#[specta::specta]
pub async fn restart_agent_in_session(session_name: String) -> Result<(), String> {
    super::blocking(move || tmux::restart_agent(&session_name)).await
}

/// Recover all sessions that need attention.
///
/// - `auto_restart`: If true, automatically restart agents in stopped sessions
/// - `auto_cleanup`: If true, automatically kill orphaned sessions (no worktree)
///
/// Returns results for each session that was processed.
#[tauri::command]
#[specta::specta]
pub async fn recover_all_agent_sessions(
    auto_restart: bool,
    auto_cleanup: bool,
) -> Result<Vec<RecoveryResult>, String> {
    super::blocking(move || tmux::recover_all_sessions(auto_restart, auto_cleanup)).await
}

/// Whether the session server runs; an error when it does not answer.
#[tauri::command]
#[specta::specta]
pub async fn is_tmux_running() -> Result<bool, String> {
    super::blocking(tmux::is_tmux_running).await
}

/// Every worker records its progress and ends its session; the master closes after them.
#[tauri::command]
#[specta::specta]
pub async fn unionize_sessions() -> Result<crate::devops::unionize::UnionizeResult, String> {
    super::blocking(crate::devops::unionize::unionize).await
}

/// Everything in `repo` and on this machine that waits on the owner.
#[tauri::command]
#[specta::specta]
pub async fn devops_workflows(
    repo: String,
) -> Result<Vec<crate::devops::workflows::WorkflowItem>, String> {
    super::blocking(move || crate::devops::workflows::list(&repo)).await
}

/// The owner's Take over button: queued for the master, which starts it.
#[tauri::command]
#[specta::specta]
pub async fn devops_request_takeover(iid: u32) -> Result<(), String> {
    super::blocking(move || crate::devops::workflows::ask_master_takeover(u64::from(iid))).await
}

/// Hide a master's note from Workflows.
#[tauri::command]
#[specta::specta]
pub async fn devops_dismiss_workflow(id: String) -> Result<(), String> {
    super::blocking(move || crate::devops::workflows::dismiss(&id)).await
}

/// The owner's Approve button on a held ticket: workers may start it.
#[tauri::command]
#[specta::specta]
pub async fn devops_approve_ticket(repo: String, issue: u32) -> Result<String, String> {
    super::blocking(move || crate::devops::research::approve(&repo, u64::from(issue))).await
}

/// Start the master agent in `repo_path`; false when one already runs.
#[tauri::command]
#[specta::specta]
pub async fn start_master_session(
    repo: String,
    repo_path: String,
    agent_type: String,
) -> Result<bool, String> {
    super::blocking(move || crate::devops::master::start_master(&repo, &repo_path, &agent_type))
        .await
}

// ============================================================================
// Git Worktree Commands
// ============================================================================

/// List all git worktrees in a repository.
#[tauri::command]
#[specta::specta]
pub async fn list_git_worktrees(repo_path: String) -> Result<Vec<WorktreeInfo>, String> {
    super::blocking(move || worktree::list_worktrees(&repo_path)).await
}

/// Get information about a specific worktree.
#[tauri::command]
#[specta::specta]
pub async fn get_git_worktree_info(
    repo_path: String,
    worktree_path: String,
) -> Result<WorktreeInfo, String> {
    super::blocking(move || worktree::get_worktree_info(&repo_path, &worktree_path)).await
}

/// Check for collisions before creating a worktree.
#[tauri::command]
#[specta::specta]
pub async fn check_worktree_collision(
    repo_path: String,
    worktree_path: String,
    branch_name: String,
) -> Result<CollisionCheck, String> {
    super::blocking(move || worktree::check_collision(&repo_path, &worktree_path, &branch_name))
        .await
}

/// Create a new git worktree with a new branch.
#[tauri::command]
#[specta::specta]
pub async fn create_git_worktree(
    repo_path: String,
    name: String,
    prefix: Option<String>,
    base_path: Option<String>,
    base_branch: Option<String>,
) -> Result<WorktreeCreateResult, String> {
    super::blocking(move || {
        let config = WorktreeConfig {
            prefix: prefix.unwrap_or_default(),
            base_path,
            delete_branch_on_merge: true,
            branch: None,
        };
        worktree::create_worktree(&repo_path, &name, &config, base_branch.as_deref())
    })
    .await
}

/// Create a worktree using an existing branch.
#[tauri::command]
#[specta::specta]
pub async fn create_git_worktree_existing_branch(
    repo_path: String,
    branch_name: String,
    prefix: Option<String>,
    base_path: Option<String>,
) -> Result<WorktreeCreateResult, String> {
    super::blocking(move || {
        let config = WorktreeConfig {
            prefix: prefix.unwrap_or_default(),
            base_path,
            delete_branch_on_merge: true,
            branch: None,
        };
        worktree::create_worktree_existing_branch(&repo_path, &branch_name, &config)
    })
    .await
}

/// Remove a git worktree.
#[tauri::command]
#[specta::specta]
pub async fn remove_git_worktree(
    repo_path: String,
    worktree_path: String,
    force: bool,
    delete_branch: bool,
) -> Result<(), String> {
    super::blocking(move || {
        worktree::remove_worktree(&repo_path, &worktree_path, force, delete_branch)
    })
    .await
}

/// Usage against each coding agent's subscription limits.
#[tauri::command]
#[specta::specta]
pub async fn llm_usage() -> Result<Vec<crate::devops::usage::ProviderUsage>, String> {
    super::blocking(|| Ok(crate::devops::usage::llm_usage())).await
}

/// Worktrees worth a look: finished ones safe to remove, and long untouched ones.
#[tauri::command]
#[specta::specta]
pub async fn stale_worktrees(
    repo_path: String,
) -> Result<Vec<crate::devops::stale::WorktreeHealth>, String> {
    super::blocking(move || {
        crate::devops::stale::assess(&repo_path).map(|all| {
            all.into_iter()
                .filter(crate::devops::stale::worth_showing)
                .collect()
        })
    })
    .await
}

/// Removes the given worktrees that are still stale; the rest are kept with a reason.
#[tauri::command]
#[specta::specta]
pub async fn clean_stale_worktrees(
    repo_path: String,
    paths: Vec<String>,
) -> Result<crate::devops::stale::CleanResult, String> {
    super::blocking(move || crate::devops::stale::clean(&repo_path, &paths)).await
}

/// Prune stale worktree entries.
#[tauri::command]
#[specta::specta]
pub async fn prune_git_worktrees(repo_path: String) -> Result<(), String> {
    super::blocking(move || worktree::prune_worktrees(&repo_path)).await
}

/// Get the root directory of a git repository.
#[tauri::command]
#[specta::specta]
pub async fn get_git_repo_root(path: String) -> Result<String, String> {
    super::blocking(move || worktree::get_repo_root(&path)).await
}

/// Get the default branch of a repository.
#[tauri::command]
#[specta::specta]
pub async fn get_git_default_branch(repo_path: String) -> Result<String, String> {
    super::blocking(move || worktree::get_default_branch(&repo_path)).await
}

/// Suggest local paths for a GitHub repository.
/// Searches common locations for cloned repos matching the given owner/repo format.
#[tauri::command]
#[specta::specta]
pub async fn suggest_local_repo_path(github_repo: String) -> Vec<String> {
    super::blocking(move || {
        let mut suggestions = Vec::new();

        // Extract repo name from "owner/repo" format
        let repo_name = github_repo.split('/').next_back().unwrap_or(&github_repo);

        // Get home directory using std::env
        let home = match std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .map(std::path::PathBuf::from)
        {
            Ok(h) => h,
            Err(_) => return suggestions,
        };

        // Common locations to search
        let search_paths = vec![
            home.join("Documents/GitHub"),
            home.join("Documents"),
            home.join("Projects"),
            home.join("Code"),
            home.join("repos"),
            home.join("Developer"),
            home.join("dev"),
            home.clone(),
        ];

        for base_path in search_paths {
            if !base_path.exists() {
                continue;
            }

            // Check direct match
            let direct = base_path.join(repo_name);
            if direct.exists() && direct.join(".git").exists() {
                suggestions.push(direct.to_string_lossy().to_string());
            }

            // Also check with owner prefix (e.g., KBVE/kbve -> kbve)
            if github_repo.contains('/') {
                let with_owner = base_path.join(github_repo.replace('/', "-"));
                if with_owner.exists() && with_owner.join(".git").exists() {
                    suggestions.push(with_owner.to_string_lossy().to_string());
                }
            }
        }

        // Also add current working directory if it's a git repo
        if let Ok(cwd) = std::env::current_dir() {
            if cwd.join(".git").exists() {
                let cwd_str = cwd.to_string_lossy().to_string();
                if !suggestions.contains(&cwd_str) {
                    suggestions.push(cwd_str);
                }
            }
        }

        // A checkout counts only when its origin is this repo.
        let wanted = github_repo
            .trim_start_matches("github.com/")
            .trim_end_matches(".git")
            .to_lowercase();
        suggestions.retain(|path| {
            std::process::Command::new("git")
                .args(["-C", path, "remote", "get-url", "origin"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| {
                    let url = String::from_utf8_lossy(&o.stdout).trim().to_lowercase();
                    url.trim_end_matches(".git").ends_with(&wanted)
                })
                .unwrap_or(false)
        });

        suggestions
    })
    .await
}

// ============================================================================
// GitHub Issue Commands
// ============================================================================

/// Check GitHub CLI authentication status.
#[tauri::command]
#[specta::specta]
pub async fn check_gh_auth() -> ForgeAuthStatus {
    super::blocking(forge::check_auth_status).await
}

/// What is left of each GitLab token's rate limit, as its last call saw it.
#[tauri::command]
#[specta::specta]
pub async fn gitlab_allowances() -> Vec<forge::limit::GitLabAllowance> {
    super::blocking(forge::limit::allowances).await
}

/// List a repository's issues, without their bodies.
#[tauri::command]
#[specta::specta]
pub async fn list_github_issues(
    repo: String,
    state: Option<String>,
    labels: Option<Vec<String>>,
    limit: Option<u32>,
) -> Result<Vec<ForgeIssue>, String> {
    super::blocking(move || {
        let state_ref = state.as_deref();
        let labels_ref: Option<Vec<&str>> = labels
            .as_ref()
            .map(|v| v.iter().map(|s| s.as_str()).collect());
        forge::list_issues(&repo, state_ref, labels_ref, limit).map(without_bodies)
    })
    .await
}

/// Get details of a specific GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn get_github_issue(repo: String, number: u64) -> Result<ForgeIssue, String> {
    super::blocking(move || forge::get_issue(&repo, number)).await
}

/// Get issue with agent metadata.
#[tauri::command]
#[specta::specta]
pub async fn get_github_issue_with_agent(
    repo: String,
    number: u64,
) -> Result<IssueWithAgent, String> {
    super::blocking(move || forge::get_issue_with_agent(&repo, number)).await
}

/// Create a new GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn create_github_issue(
    repo: String,
    title: String,
    body: Option<String>,
    labels: Option<Vec<String>>,
) -> Result<ForgeIssue, String> {
    super::blocking(move || {
        let body_ref = body.as_deref();
        let labels_ref: Option<Vec<&str>> = labels
            .as_ref()
            .map(|v| v.iter().map(|s| s.as_str()).collect());
        forge::create_issue(&repo, &title, body_ref, labels_ref)
    })
    .await
}

/// Add a comment to a GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn comment_on_github_issue(
    repo: String,
    number: u64,
    body: String,
) -> Result<(), String> {
    super::blocking(move || forge::add_comment(&repo, number, &body)).await
}

/// Assign an agent to a GitHub issue (adds metadata comment).
#[tauri::command]
#[specta::specta]
pub async fn assign_agent_to_issue(
    repo: String,
    number: u64,
    session: String,
    agent_type: String,
    worktree: Option<String>,
) -> Result<(), String> {
    super::blocking(move || {
        let metadata = IssueAgentMetadata {
            session,
            machine_id: crate::devops::forge::machine_id(),
            worktree,
            agent_type,
            started_at: chrono::Utc::now().to_rfc3339(),
            status: "working".to_string(),
        };
        forge::add_agent_metadata_comment(&repo, number, &metadata)
    })
    .await
}

/// List comments on a GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn list_github_issue_comments(
    repo: String,
    number: u64,
) -> Result<Vec<ForgeComment>, String> {
    super::blocking(move || forge::list_comments(&repo, number)).await
}

/// Update labels on a GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn update_github_issue_labels(
    repo: String,
    number: u64,
    add_labels: Vec<String>,
    remove_labels: Vec<String>,
) -> Result<(), String> {
    super::blocking(move || {
        let add_refs: Vec<&str> = add_labels.iter().map(|s| s.as_str()).collect();
        let remove_refs: Vec<&str> = remove_labels.iter().map(|s| s.as_str()).collect();
        forge::update_labels(&repo, number, add_refs, remove_refs)
    })
    .await
}

/// Close a GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn close_github_issue(
    repo: String,
    number: u64,
    comment: Option<String>,
) -> Result<(), String> {
    super::blocking(move || forge::close_issue(&repo, number, comment.as_deref())).await
}

/// Reopen a closed GitHub issue.
#[tauri::command]
#[specta::specta]
pub async fn reopen_github_issue(repo: String, number: u64) -> Result<(), String> {
    super::blocking(move || forge::reopen_issue(&repo, number)).await
}

// ============================================================================
// GitHub Pull Request Commands
// ============================================================================

/// List a repository's pull or merge requests, without their bodies.
#[tauri::command]
#[specta::specta]
pub async fn list_github_prs(
    repo: String,
    state: Option<String>,
    base: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<ForgePullRequest>, String> {
    super::blocking(move || {
        let state_ref = state.as_deref();
        let base_ref = base.as_deref();
        forge::list_prs(&repo, state_ref, base_ref, limit).map(without_bodies)
    })
    .await
}

trait Bodied {
    fn drop_body(&mut self);
}
impl Bodied for ForgeIssue {
    fn drop_body(&mut self) {
        self.body = None;
    }
}
impl Bodied for ForgePullRequest {
    fn drop_body(&mut self) {
        self.body = None;
    }
}

/// Lists carry no bodies: a page of descriptions is most of the payload and the board shows none.
fn without_bodies<T: Bodied>(mut items: Vec<T>) -> Vec<T> {
    items.iter_mut().for_each(Bodied::drop_body);
    items
}

/// Get details of a specific GitHub pull request.
#[tauri::command]
#[specta::specta]
pub async fn get_github_pr(repo: String, number: u64) -> Result<ForgePullRequest, String> {
    super::blocking(move || forge::get_pr(&repo, number)).await
}

/// Get full status of a pull request (PR + checks + reviews).
#[tauri::command]
#[specta::specta]
pub async fn get_github_pr_status(repo: String, number: u64) -> Result<PrStatus, String> {
    super::blocking(move || forge::get_pr_status(&repo, number)).await
}

/// Create a new GitHub pull request.
#[tauri::command]
#[specta::specta]
pub async fn create_github_pr(
    repo: String,
    title: String,
    body: Option<String>,
    base: String,
    head: Option<String>,
    draft: bool,
) -> Result<ForgePullRequest, String> {
    super::blocking(move || {
        let body_ref = body.as_deref();
        let head_ref = head.as_deref();
        forge::create_pr(&repo, &title, body_ref, &base, head_ref, draft)
    })
    .await
}

/// Merge a GitHub pull request.
#[tauri::command]
#[specta::specta]
pub async fn merge_github_pr(
    repo: String,
    number: u64,
    method: Option<String>,
    delete_branch: bool,
) -> Result<(), String> {
    super::blocking(move || forge::merge_pr(&repo, number, method.as_deref(), delete_branch)).await
}

/// Close a GitHub pull request without merging.
#[tauri::command]
#[specta::specta]
pub async fn close_github_pr(
    repo: String,
    number: u64,
    comment: Option<String>,
) -> Result<(), String> {
    super::blocking(move || forge::close_pr(&repo, number, comment.as_deref())).await
}

// ============================================================================
// Agent Orchestration Commands
// ============================================================================

/// Spawn a new agent to work on an issue.
///
/// Creates a worktree, tmux session (or Docker container if sandbox enabled),
/// and updates the issue with metadata. A ticket held for the owner is approved first.
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn spawn_agent(
    app: AppHandle,
    repo: String,
    issue_number: u64,
    agent_type: String,
    repo_path: String,
    session_name: Option<String>,
    worktree_prefix: Option<String>,
    working_labels: Option<Vec<String>>,
    use_sandbox: Option<bool>,
) -> Result<SpawnResult, String> {
    super::blocking(move || {
        // Get sandbox setting from app settings if not explicitly provided
        let sandbox_enabled = use_sandbox.unwrap_or_else(|| {
            let app_settings = settings::get_settings(&app);
            app_settings.sandbox_enabled
        });

        let config = SpawnConfig {
            repo,
            issue_number,
            agent_type,
            session_name,
            worktree_prefix,
            working_labels: working_labels.unwrap_or_default(),
            use_sandbox: sandbox_enabled,
            sandbox_ports: vec![], // Auto-detect ports from project
        };
        crate::devops::research::start_approved(&config.repo, issue_number, || {
            orchestrator::spawn_agent(&config, &repo_path)
        })
    })
    .await
}

/// Get status of all active agents.
#[tauri::command]
#[specta::specta]
pub async fn list_agent_statuses() -> Result<Vec<AgentStatus>, String> {
    super::blocking(orchestrator::list_agent_statuses).await
}

/// Clean up an agent's resources after work is complete.
#[tauri::command]
#[specta::specta]
pub async fn cleanup_agent(
    session_name: String,
    remove_worktree: bool,
    delete_branch: bool,
) -> Result<(), String> {
    super::blocking(move || {
        orchestrator::cleanup_agent(&session_name, remove_worktree, delete_branch)
    })
    .await
}

/// Create a PR from an agent's work.
#[tauri::command]
#[specta::specta]
pub async fn create_pr_from_agent(
    session_name: String,
    title: String,
    body: Option<String>,
    draft: bool,
) -> Result<ForgePullRequest, String> {
    super::blocking(move || {
        orchestrator::create_pr_from_agent(&session_name, &title, body.as_deref(), draft)
    })
    .await
}

/// Complete an agent's work with workflow automation.
///
/// Creates PR, updates issue with link, manages labels.
#[tauri::command]
#[specta::specta]
pub async fn complete_agent_work(
    session_name: String,
    pr_title: String,
    pr_body: Option<String>,
    working_labels: Vec<String>,
    pr_labels: Vec<String>,
    draft_pr: bool,
) -> Result<CompleteWorkResult, String> {
    super::blocking(move || {
        let config = WorkflowConfig {
            working_labels,
            pr_labels,
            draft_pr,
            close_on_merge: true,
        };
        orchestrator::complete_agent_work(&session_name, &pr_title, pr_body.as_deref(), &config)
    })
    .await
}

/// Check if a PR has been merged and cleanup resources if so.
#[tauri::command]
#[specta::specta]
pub async fn check_and_cleanup_merged_pr(
    session_name: String,
    pr_number: u64,
) -> Result<bool, String> {
    super::blocking(move || orchestrator::check_and_cleanup_merged_pr(&session_name, pr_number))
        .await
}

/// Get current machine identifier.
#[tauri::command]
#[specta::specta]
pub async fn get_current_machine_id() -> String {
    super::blocking(orchestrator::get_current_machine_id).await
}

/// List only agents running on this machine.
#[tauri::command]
#[specta::specta]
pub async fn list_local_agent_statuses() -> Result<Vec<AgentStatus>, String> {
    super::blocking(orchestrator::list_local_agent_statuses).await
}

/// List agents from other machines (potentially orphaned).
#[tauri::command]
#[specta::specta]
pub async fn list_remote_agent_statuses() -> Result<Vec<AgentStatus>, String> {
    super::blocking(orchestrator::list_remote_agent_statuses).await
}

/// Toggle an agent type on/off.
#[tauri::command]
#[specta::specta]
pub async fn toggle_agent_enabled(
    app: AppHandle,
    agent_type: String,
    enabled: bool,
) -> Result<Vec<String>, String> {
    super::blocking(move || {
        let mut app_settings = settings::get_settings(&app);

        if enabled {
            // Add to enabled list if not already present
            if !app_settings.enabled_agents.contains(&agent_type) {
                app_settings.enabled_agents.push(agent_type);
            }
        } else {
            // Remove from enabled list
            app_settings.enabled_agents.retain(|a| a != &agent_type);
        }

        let result = app_settings.enabled_agents.clone();
        settings::write_settings(&app, app_settings);
        Ok(result)
    })
    .await
}

/// Get list of enabled agents.
#[tauri::command]
#[specta::specta]
pub async fn get_enabled_agents(app: AppHandle) -> Vec<String> {
    super::blocking(move || {
        let app_settings = settings::get_settings(&app);
        app_settings.enabled_agents
    })
    .await
}

/// Set the list of enabled agents (bulk update).
#[tauri::command]
#[specta::specta]
pub async fn set_enabled_agents(app: AppHandle, agents: Vec<String>) -> Vec<String> {
    super::blocking(move || {
        let mut app_settings = settings::get_settings(&app);
        app_settings.enabled_agents = agents;
        let result = app_settings.enabled_agents.clone();
        settings::write_settings(&app, app_settings);
        result
    })
    .await
}

/// Get whether sandbox mode is enabled for agent spawning.
#[tauri::command]
#[specta::specta]
pub async fn get_sandbox_enabled(app: AppHandle) -> bool {
    super::blocking(move || {
        let app_settings = settings::get_settings(&app);
        app_settings.sandbox_enabled
    })
    .await
}

/// Set whether sandbox mode is enabled for agent spawning.
#[tauri::command]
#[specta::specta]
pub async fn set_sandbox_enabled(app: AppHandle, enabled: bool) -> bool {
    super::blocking(move || {
        let mut app_settings = settings::get_settings(&app);
        app_settings.sandbox_enabled = enabled;
        settings::write_settings(&app, app_settings);
        enabled
    })
    .await
}

/// Clean up orphaned Docker containers from sandbox execution.
///
/// Finds and removes containers that match `handy-sandbox-*` or `handy-support-sandbox-*`
/// but don't have a corresponding active tmux session.
///
/// Emits `orphan-container-cleaned` events for each cleaned container (for toast notifications).
#[tauri::command]
#[specta::specta]
pub async fn cleanup_orphaned_containers(
    app: AppHandle,
) -> Result<crate::devops::docker::OrphanCleanupResult, String> {
    super::blocking(move || {
        let result = crate::devops::docker::cleanup_orphaned_containers()?;

        // Emit events for each cleaned orphan so UI can show toast notifications
        for orphan in &result.cleaned_orphans {
            let _ = app.emit("orphan-container-cleaned", orphan.clone());
        }

        Ok(result)
    })
    .await
}

/// Check the status of the Claude Code authentication volume.
///
/// Returns information about whether the volume exists and has credentials.
#[tauri::command]
#[specta::specta]
pub async fn check_claude_auth_volume(
) -> Result<crate::devops::docker::ClaudeAuthVolumeStatus, String> {
    super::blocking(crate::devops::docker::check_claude_auth_volume).await
}

/// Launch an interactive container for Claude Code authentication.
///
/// Opens a new Terminal window with a container where the user can run `claude /login`.
/// Credentials are saved to a persistent Docker volume for future sandbox use.
#[tauri::command]
#[specta::specta]
pub async fn launch_claude_auth_setup() -> Result<String, String> {
    super::blocking(crate::devops::docker::launch_claude_auth_in_terminal).await
}

// ===== Epic Workflow Operations =====

/// Create a new epic issue with standardized structure
#[tauri::command]
#[specta::specta]
pub async fn create_epic(
    config: crate::devops::operations::EpicConfig,
) -> Result<crate::devops::operations::EpicInfo, String> {
    crate::devops::operations::create_epic(config).await
}

/// Create multiple sub-issues for an epic in batch
#[tauri::command]
#[specta::specta]
pub async fn create_sub_issues(
    epic_number: u32,
    epic_repo: String,
    epic_work_repo: String,
    sub_issues: Vec<crate::devops::operations::SubIssueConfig>,
) -> Result<Vec<crate::devops::operations::SubIssueInfo>, String> {
    crate::devops::operations::create_sub_issues(epic_number, epic_repo, epic_work_repo, sub_issues)
        .await
}

/// Update epic issue progress based on sub-issue completion
#[tauri::command]
#[specta::specta]
pub async fn update_epic_progress(
    epic_number: u32,
    epic_repo: String,
) -> Result<crate::devops::operations::EpicProgress, String> {
    crate::devops::operations::update_epic_progress(epic_number, epic_repo).await
}

/// Start a worker on an open merge request, on its own branch.
#[tauri::command]
#[specta::specta]
pub async fn spawn_mr_agent(
    app: AppHandle,
    repo: String,
    number: u64,
    agent_type: String,
    repo_path: String,
) -> Result<orchestrator::MrSpawnResult, String> {
    let result = super::blocking(move || {
        orchestrator::spawn_mr_agent(&repo, number, &agent_type, &repo_path)
    })
    .await;
    if result.is_ok() {
        crate::agent_voice::announce_from_app(
            &app,
            &format!("Agent started on merge request {}", number),
        );
    }
    result
}

/// Spawn an agent for a GitHub issue
#[tauri::command]
#[specta::specta]
pub async fn spawn_agent_from_issue(
    app: AppHandle,
    config: crate::devops::operations::SpawnAgentConfig,
) -> Result<crate::devops::operations::AgentSpawnResult, String> {
    let issue_ref = config.issue_ref.clone();
    let result = crate::devops::operations::spawn_agent_from_issue(config).await;
    if result.is_ok() {
        crate::agent_voice::announce_from_app(&app, &format!("Agent spawned on {}", issue_ref));
    }
    result
}

/// Complete agent work by creating a PR
#[tauri::command]
#[specta::specta]
pub async fn complete_agent_work_with_pr(
    session: String,
    pr_title: Option<String>,
) -> Result<crate::devops::operations::AgentCompletionResult, String> {
    crate::devops::operations::complete_agent_work(session, pr_title).await
}

/// Plan an Epic from a markdown file using AI agent
#[tauri::command]
#[specta::specta]
pub async fn plan_epic_from_markdown(
    app: AppHandle,
    config: crate::devops::operations::PlanFromMarkdownConfig,
) -> Result<crate::devops::operations::PlanResult, String> {
    // Get enabled agents from settings
    let app_settings = crate::settings::get_settings(&app);
    let enabled_agents = app_settings.enabled_agents;

    crate::devops::operations::plan_from_markdown(config, enabled_agents).await
}

/// List all available Epic plan templates from docs/plans directory
#[tauri::command]
#[specta::specta]
pub async fn list_epic_plan_templates(
    _app: AppHandle,
) -> Result<Vec<crate::devops::operations::PlanTemplate>, String> {
    super::blocking(move || {
        // In dev mode, look relative to current directory (project root)
        // In production, look relative to the app's resource directory
        #[cfg(debug_assertions)]
        let repo_root = {
            // In dev mode, go up from src-tauri to project root
            let current = std::env::current_dir()
                .map_err(|e| format!("Failed to get current directory: {}", e))?;

            // Check if we're in src-tauri directory
            if current.ends_with("src-tauri") {
                current
                    .parent()
                    .ok_or_else(|| "Could not find parent directory".to_string())?
                    .to_path_buf()
            } else {
                current
            }
        };

        #[cfg(not(debug_assertions))]
        let repo_root = app
            .path()
            .resource_dir()
            .map_err(|e| format!("Failed to get resource directory: {}", e))?;

        crate::devops::operations::list_plan_templates(&repo_root)
    })
    .await
}

// ===== Epic Orchestration Commands =====

/// Start orchestration for an epic - creates sub-issues and optionally spawns agents
#[tauri::command]
#[specta::specta]
pub async fn start_epic_orchestration(
    epic: crate::devops::operations::EpicInfo,
    config: crate::devops::operations::StartOrchestrationConfig,
) -> Result<crate::devops::operations::OrchestrationResult, String> {
    crate::devops::operations::start_orchestration(&epic, config).await
}

/// Get status of all phases in an epic
#[tauri::command]
#[specta::specta]
pub async fn get_epic_phase_status(
    epic_number: u32,
    epic_repo: String,
    phases: Vec<crate::devops::operations::PhaseConfig>,
) -> Result<Vec<crate::devops::operations::PhaseStatus>, String> {
    crate::devops::operations::get_epic_phase_status(epic_number, &epic_repo, &phases).await
}

/// Load an existing epic from GitHub by issue number
///
/// Parses the epic's body to extract phases and metadata for orchestration.
#[tauri::command]
#[specta::specta]
pub async fn load_epic(
    repo: String,
    epic_number: u32,
) -> Result<crate::devops::operations::EpicInfo, String> {
    crate::devops::operations::load_epic(repo, epic_number).await
}

/// Update the Epic issue on GitHub with current phase status.
///
/// Call this after phases complete to keep the Epic issue body in sync.
#[tauri::command]
#[specta::specta]
pub async fn update_epic_phase_status_on_github(
    epic_repo: String,
    epic_number: u32,
    phase_statuses: Vec<crate::devops::operations::PhaseStatus>,
) -> Result<(), String> {
    crate::devops::operations::update_epic_phase_status_on_github(
        &epic_repo,
        epic_number,
        &phase_statuses,
    )
    .await
}

/// Load an existing epic with full recovery information
///
/// Fetches the epic, all its sub-issues, and determines what work remains.
/// Useful for recovering/continuing orchestration on an existing epic.
#[tauri::command]
#[specta::specta]
pub async fn load_epic_for_recovery(
    repo: String,
    epic_number: u32,
) -> Result<crate::devops::operations::EpicRecoveryInfo, String> {
    crate::devops::operations::load_epic_for_recovery(repo, epic_number).await
}

/// Manually mark a phase's status on GitHub.
///
/// Use this for phases that were completed manually (without sub-issues)
/// or for recovery when the Epic body status doesn't match actual state.
#[tauri::command]
#[specta::specta]
pub async fn mark_epic_phase_status(
    epic_repo: String,
    epic_number: u32,
    phase_number: u32,
    new_status: String,
) -> Result<(), String> {
    crate::devops::operations::mark_phase_status(&epic_repo, epic_number, phase_number, &new_status)
        .await
}

// ===== Epic State Persistence Commands =====

/// Get the currently active Epic state (persisted across app restarts).
#[tauri::command]
#[specta::specta]
pub async fn get_active_epic_state(
    app: AppHandle,
) -> Option<crate::devops::orchestration::ActiveEpicState> {
    super::blocking(move || crate::devops::orchestration::get_active_epic(&app)).await
}

/// Set the active Epic from an EpicInfo (when linking an Epic).
#[tauri::command]
#[specta::specta]
pub async fn set_active_epic_state(
    app: AppHandle,
    epic_info: crate::devops::operations::EpicInfo,
) -> crate::devops::orchestration::ActiveEpicState {
    super::blocking(move || crate::devops::orchestration::set_active_epic(&app, &epic_info)).await
}

/// Set the active Epic from recovery info (more complete data with sub-issues).
#[tauri::command]
#[specta::specta]
pub async fn set_active_epic_from_recovery(
    app: AppHandle,
    recovery: crate::devops::operations::EpicRecoveryInfo,
) -> Result<crate::devops::orchestration::ActiveEpicState, String> {
    super::blocking(move || {
        crate::devops::orchestration::set_active_epic_from_recovery(&app, &recovery)
    })
    .await
}

/// Clear the active Epic state. If archive is true, moves to history.
#[tauri::command]
#[specta::specta]
pub async fn clear_active_epic_state(
    app: AppHandle,
    archive: bool,
) -> Option<crate::devops::orchestration::ActiveEpicState> {
    super::blocking(move || crate::devops::orchestration::clear_active_epic(&app, archive)).await
}

/// Sync the active Epic state with GitHub to get latest sub-issue status.
#[tauri::command]
#[specta::specta]
pub async fn sync_active_epic_state(
    app: AppHandle,
) -> Result<Option<crate::devops::orchestration::ActiveEpicState>, String> {
    crate::devops::orchestration::sync_active_epic(&app).await
}

/// Update a sub-issue's agent assignment in the active Epic.
#[tauri::command]
#[specta::specta]
pub async fn update_epic_sub_issue_agent(
    app: AppHandle,
    issue_number: u32,
    session_name: Option<String>,
    agent_type: Option<String>,
) -> Result<(), String> {
    super::blocking(move || {
        crate::devops::orchestration::update_epic_sub_issue_agent(
            &app,
            issue_number,
            session_name.as_deref(),
            agent_type.as_deref(),
        )
    })
    .await
}

/// Update the local repository path for the active Epic.
///
/// This path is used when spawning agents to know where to create worktrees.
#[tauri::command]
#[specta::specta]
pub async fn set_epic_local_repo_path(
    app: AppHandle,
    local_repo_path: String,
) -> Result<(), String> {
    super::blocking(move || {
        crate::devops::orchestration::set_epic_local_repo_path(&app, &local_repo_path)
    })
    .await
}

/// Handle pipeline item completion and optionally update Epic on GitHub.
///
/// Call this when a sub-issue is completed (PR merged, issue closed).
/// It syncs Epic state and optionally updates the Epic issue on GitHub
/// with the new phase progress.
#[tauri::command]
#[specta::specta]
pub async fn on_pipeline_item_complete(
    app: AppHandle,
    issue_number: u32,
    update_github: bool,
) -> Result<(), String> {
    let result =
        crate::devops::orchestration::on_pipeline_item_complete(&app, issue_number, update_github)
            .await;
    if result.is_ok() {
        crate::agent_voice::announce_from_app(
            &app,
            &format!("Issue {} completed its pipeline", issue_number),
        );
    }
    result
}

/// Merge a PR for a sub-issue that's in "Ready" state
///
/// This command:
/// 1. Finds the PR associated with the sub-issue
/// 2. Merges the PR (squash merge by default)
/// 3. Syncs the Epic state to update status
/// 4. Returns info about whether next phase can start
#[tauri::command]
#[specta::specta]
pub async fn merge_ready_pr(
    app: AppHandle,
    issue_number: u32,
    merge_method: Option<String>,
    delete_branch: bool,
) -> Result<crate::devops::orchestration::MergeResult, String> {
    let result = crate::devops::orchestration::merge_ready_pr(
        &app,
        issue_number,
        merge_method.as_deref(),
        delete_branch,
    )
    .await;
    if result.is_ok() {
        crate::agent_voice::announce_from_app(
            &app,
            &format!("Pull request for issue {} merged", issue_number),
        );
    }
    result
}

/// Process all "Ready" sub-issues for the active Epic
///
/// This command finds all sub-issues with PRs (Ready state) and merges them.
/// After each merge, it checks if the phase is complete and can start the next phase.
#[tauri::command]
#[specta::specta]
pub async fn process_ready_prs(
    app: AppHandle,
    merge_method: Option<String>,
    delete_branch: bool,
    auto_start_next_phase: bool,
) -> Result<crate::devops::orchestration::ProcessReadyResult, String> {
    crate::devops::orchestration::process_ready_prs(
        &app,
        merge_method.as_deref(),
        delete_branch,
        auto_start_next_phase,
    )
    .await
}

// ============================================================================
// Docker Sandbox Commands
// ============================================================================

/// Check if Docker is available and daemon is running
#[tauri::command]
#[specta::specta]
pub async fn is_docker_available() -> bool {
    super::blocking(crate::devops::docker::is_docker_available).await
}

/// Spawn a sandboxed agent in a Docker container
///
/// This creates an isolated container where the agent can run with
/// auto-accept permissions safely. The container has:
/// - The worktree mounted at /workspace
/// - GitHub and Anthropic credentials passed as env vars
/// - Resource limits applied
#[tauri::command]
#[specta::specta]
pub async fn spawn_sandbox(
    config: crate::devops::docker::SandboxConfig,
) -> Result<crate::devops::docker::SandboxResult, String> {
    super::blocking(move || crate::devops::docker::spawn_sandbox(&config)).await
}

/// Get status of a sandbox container
#[tauri::command]
#[specta::specta]
pub async fn get_sandbox_status(
    container_name: String,
) -> Result<crate::devops::docker::SandboxStatus, String> {
    super::blocking(move || crate::devops::docker::get_sandbox_status(&container_name)).await
}

/// Get logs from a sandbox container
#[tauri::command]
#[specta::specta]
pub async fn get_sandbox_logs(container_name: String, tail: Option<u32>) -> Result<String, String> {
    super::blocking(move || crate::devops::docker::get_sandbox_logs(&container_name, tail)).await
}

/// Stop a sandbox container
#[tauri::command]
#[specta::specta]
pub async fn stop_sandbox(container_name: String) -> Result<(), String> {
    super::blocking(move || crate::devops::docker::stop_sandbox(&container_name)).await
}

/// Remove a sandbox container
#[tauri::command]
#[specta::specta]
pub async fn remove_sandbox(container_name: String, force: bool) -> Result<(), String> {
    super::blocking(move || crate::devops::docker::remove_sandbox(&container_name, force)).await
}

/// List all Handy sandbox containers
#[tauri::command]
#[specta::specta]
pub async fn list_sandboxes() -> Result<Vec<crate::devops::docker::SandboxStatus>, String> {
    super::blocking(crate::devops::docker::list_sandboxes).await
}

/// Check if devcontainer CLI is available
#[tauri::command]
#[specta::specta]
pub async fn is_devcontainer_cli_available() -> bool {
    super::blocking(crate::devops::docker::is_devcontainer_cli_available).await
}

/// Setup a devcontainer configuration for a worktree
///
/// Creates a .devcontainer/devcontainer.json file with the official
/// Anthropic Claude Code feature configured.
#[tauri::command]
#[specta::specta]
pub async fn setup_devcontainer(
    worktree_path: String,
    issue_ref: String,
    gh_token: Option<String>,
    anthropic_key: Option<String>,
) -> Result<String, String> {
    super::blocking(move || {
        crate::devops::docker::setup_devcontainer_for_worktree(
            &worktree_path,
            &issue_ref,
            gh_token.as_deref(),
            anthropic_key.as_deref(),
        )
    })
    .await
}

/// Start a devcontainer for a workspace
///
/// Uses the devcontainer CLI to build and start the container.
#[tauri::command]
#[specta::specta]
pub async fn start_devcontainer(worktree_path: String) -> Result<String, String> {
    super::blocking(move || crate::devops::docker::start_devcontainer(&worktree_path)).await
}

/// Execute a command inside a running devcontainer
#[tauri::command]
#[specta::specta]
pub async fn exec_in_devcontainer(
    worktree_path: String,
    command: String,
) -> Result<String, String> {
    super::blocking(move || crate::devops::docker::exec_in_devcontainer(&worktree_path, &command))
        .await
}

/// Ensure the shared agent network exists for inter-container communication
///
/// Creates the 'handy-agents' Docker network if it doesn't exist.
/// Agents on this network can communicate using container names as hostnames.
#[tauri::command]
#[specta::specta]
pub async fn ensure_agent_network() -> Result<(), String> {
    super::blocking(crate::devops::docker::ensure_agent_network).await
}

/// Get network information for a sandboxed agent
///
/// Returns the allocated port range and network hostname for the agent.
/// Use this to know which ports are available and how other agents can reach this one.
#[tauri::command]
#[specta::specta]
pub async fn get_agent_network_info(
    issue_number: u64,
    container_ports: Vec<u16>,
) -> crate::devops::docker::AgentNetworkInfo {
    super::blocking(move || {
        crate::devops::docker::get_agent_network_info(issue_number, &container_ports)
    })
    .await
}

/// List all containers on the agent network
///
/// Returns container names that can be used as hostnames for inter-container communication.
#[tauri::command]
#[specta::specta]
pub async fn list_network_containers() -> Result<Vec<String>, String> {
    super::blocking(crate::devops::docker::list_network_containers).await
}

// ===== Pipeline Orchestration Commands =====

/// Assign an issue to an agent, creating worktree and tmux session.
#[tauri::command]
#[specta::specta]
pub async fn assign_issue_to_agent_pipeline(
    app: AppHandle,
    config: crate::devops::orchestration::AssignIssueConfig,
) -> Result<crate::devops::orchestration::AssignIssueResult, String> {
    super::blocking(move || crate::devops::orchestration::assign_issue_to_agent(&app, &config))
        .await
}

/// Skip an issue and update its labels.
#[tauri::command]
#[specta::specta]
pub async fn skip_issue(
    app: AppHandle,
    config: crate::devops::orchestration::SkipIssueConfig,
) -> Result<crate::devops::pipeline::PipelineItem, String> {
    super::blocking(move || crate::devops::orchestration::skip_issue(&app, &config)).await
}

/// List all pipeline items, aggregating from multiple sources.
#[tauri::command]
#[specta::specta]
pub async fn list_pipeline_items(
    app: AppHandle,
    work_repo: Option<String>,
) -> Result<Vec<crate::devops::pipeline::PipelineItem>, String> {
    super::blocking(move || {
        crate::devops::orchestration::list_pipeline_items(&app, work_repo.as_deref())
    })
    .await
}

/// Get pipeline history (completed items).
#[tauri::command]
#[specta::specta]
pub async fn get_pipeline_history(
    app: AppHandle,
    limit: Option<usize>,
) -> Vec<crate::devops::pipeline::PipelineItem> {
    super::blocking(move || crate::devops::orchestration::get_pipeline_history(&app, limit)).await
}

/// Get pipeline summary statistics.
#[tauri::command]
#[specta::specta]
pub async fn get_pipeline_summary(app: AppHandle) -> crate::devops::orchestration::PipelineSummary {
    super::blocking(move || crate::devops::orchestration::get_pipeline_summary(&app)).await
}

/// Detect and link PRs to pipeline items.
#[tauri::command]
#[specta::specta]
pub async fn detect_and_link_prs(
    app: AppHandle,
    work_repo: String,
) -> Result<Vec<crate::devops::pipeline::PipelineItem>, String> {
    super::blocking(move || crate::devops::orchestration::detect_and_link_prs(&app, &work_repo))
        .await
}

/// Sync PR status for all pipeline items with PRs.
#[tauri::command]
#[specta::specta]
pub async fn sync_all_pr_statuses(
    app: AppHandle,
) -> Result<Vec<crate::devops::pipeline::PipelineItem>, String> {
    super::blocking(move || crate::devops::orchestration::sync_all_pr_statuses(&app)).await
}

/// Update a specific pipeline item's PR status.
#[tauri::command]
#[specta::specta]
pub async fn update_pipeline_item_pr_status(
    app: AppHandle,
    item_id: String,
) -> Result<Option<crate::devops::pipeline::PipelineItem>, String> {
    super::blocking(move || {
        crate::devops::orchestration::update_pipeline_item_pr_status(&app, &item_id)
    })
    .await
}

/// Get a pipeline item by ID.
#[tauri::command]
#[specta::specta]
pub async fn get_pipeline_item(
    app: AppHandle,
    item_id: String,
) -> Option<crate::devops::pipeline::PipelineItem> {
    super::blocking(move || crate::devops::orchestration::get_pipeline_item(&app, &item_id)).await
}

/// Find a pipeline item by issue.
#[tauri::command]
#[specta::specta]
pub async fn find_pipeline_item_by_issue(
    app: AppHandle,
    repo: String,
    issue_number: u64,
) -> Option<crate::devops::pipeline::PipelineItem> {
    super::blocking(move || {
        crate::devops::orchestration::find_pipeline_item_by_issue(&app, &repo, issue_number)
    })
    .await
}

/// Find a pipeline item by session name.
#[tauri::command]
#[specta::specta]
pub async fn find_pipeline_item_by_session(
    app: AppHandle,
    session_name: String,
) -> Option<crate::devops::pipeline::PipelineItem> {
    super::blocking(move || {
        crate::devops::orchestration::find_pipeline_item_by_session(&app, &session_name)
    })
    .await
}

/// Link a PR to a pipeline item.
#[tauri::command]
#[specta::specta]
pub async fn link_pr_to_pipeline_item(
    app: AppHandle,
    item_id: String,
    pr_number: u64,
    work_repo: String,
) -> Result<crate::devops::pipeline::PipelineItem, String> {
    super::blocking(move || {
        // Fetch the PR first
        let pr = forge::get_pr(&work_repo, pr_number)?;
        crate::devops::orchestration::link_pr_to_pipeline_item(&app, &item_id, &pr)
    })
    .await
}

/// Archive a completed pipeline item.
#[tauri::command]
#[specta::specta]
pub async fn archive_pipeline_item(
    app: AppHandle,
    item_id: String,
) -> Result<Option<crate::devops::pipeline::PipelineItem>, String> {
    super::blocking(move || crate::devops::orchestration::archive_pipeline_item(&app, &item_id))
        .await
}

/// Remove a pipeline item (for cleanup).
#[tauri::command]
#[specta::specta]
pub async fn remove_pipeline_item(
    app: AppHandle,
    item_id: String,
) -> Result<Option<crate::devops::pipeline::PipelineItem>, String> {
    super::blocking(move || crate::devops::orchestration::remove_pipeline_item(&app, &item_id))
        .await
}

/// Check all active agent sessions for PR creation.
///
/// Returns a list of PR detection results for all active sessions.
/// Each result indicates whether a PR was found and if it's newly detected.
#[tauri::command]
#[specta::specta]
pub async fn check_sessions_for_prs(app: AppHandle) -> Result<Vec<PrDetectionResult>, String> {
    crate::devops::orchestration::check_sessions_for_prs(&app).await
}

/// An issue `met triage` filed for an error group, keyed as the group is.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
pub struct TriageIssue {
    pub key: String,
    pub number: u64,
    pub state: String,
    pub url: String,
}

/// The `metrics-fingerprint` key above an issue body's first fence; the sample below it is not ours.
fn triage_key(body: &str) -> Option<String> {
    body.lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with("```"))
        .find_map(|l| {
            l.strip_prefix("<!-- metrics-fingerprint: ")?
                .strip_suffix(" -->")
                .map(str::to_string)
        })
}

/// The pod-log error issues `met triage` filed, open or closed, for the dashboard's Errors card.
#[tauri::command]
#[specta::specta]
pub async fn get_triage_issues() -> Result<Vec<TriageIssue>, String> {
    super::blocking(|| {
        let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
        let issues = forge::list_issues(&repo, Some("all"), Some(vec!["area::kube"]), Some(500))?;
        Ok(issues
            .into_iter()
            .filter_map(|i| {
                Some(TriageIssue {
                    key: triage_key(i.body.as_deref()?)?,
                    number: i.number,
                    state: i.state,
                    url: i.url,
                })
            })
            .collect())
    })
    .await
}

#[cfg(test)]
mod triage_tests {
    use super::triage_key;

    #[test]
    fn the_key_comes_from_the_header_not_the_sample() {
        let body = "<!-- metrics-fingerprint: talos/18a9149f97f78855 -->\n<!-- metrics-count: 645 -->\n\n```text\n<!-- metrics-fingerprint: forged/0 -->\n```";
        assert_eq!(triage_key(body).as_deref(), Some("talos/18a9149f97f78855"));
        assert_eq!(
            triage_key("```\n<!-- metrics-fingerprint: forged/0 -->\n```"),
            None
        );
        assert_eq!(triage_key("no marker"), None);
    }
}
