//! Docker and Dev Container management for sandboxed agent execution.
//!
//! This module provides two approaches for running agents in isolation:
//!
//! 1. **Dev Containers** (recommended): Uses VS Code Dev Container spec with
//!    Anthropic's official devcontainer feature for Claude Code. This creates
//!    a reproducible, versioned environment as part of the repo.
//!
//! 2. **Direct Docker**: Simpler approach using Docker directly for quick
//!    sandboxing when a full devcontainer setup isn't needed.
//!
//! The Dev Container approach is preferred because:
//! - Official Anthropic support via `ghcr.io/anthropics/devcontainer-features/claude-code`
//! - Versioned environment (`.devcontainer/devcontainer.json` in repo)
//! - VS Code compatibility
//! - Proper toolchain configuration

use super::docker_client as docker;
use super::sandbox::{self, Sandbox};
use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::process::Command;
use std::sync::LazyLock;

/// Anthropic's official devcontainer feature for Claude Code
const CLAUDE_DEVCONTAINER_FEATURE: &str =
    "ghcr.io/anthropics/devcontainer-features/claude-code:1.0";

/// Regex patterns for sanitizing sensitive data from error messages and logs
static SENSITIVE_PATTERNS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(sk-ant-[a-zA-Z0-9\-_]+|ghp_[a-zA-Z0-9]+|gho_[a-zA-Z0-9]+|github_pat_[a-zA-Z0-9_]+|ANTHROPIC_API_KEY=[^\s]+|GH_TOKEN=[^\s]+|GITHUB_TOKEN=[^\s]+|Bearer\s+[a-zA-Z0-9\-_.]+)").unwrap()
});

/// Sanitize a string to remove sensitive credentials before logging or displaying.
///
/// This removes:
/// - Anthropic API keys (sk-ant-*)
/// - GitHub tokens (ghp_*, gho_*, github_pat_*)
/// - Environment variable assignments with sensitive values
/// - Bearer tokens
/// - Home directory paths (replaced with ~)
pub fn sanitize_sensitive_data(content: &str) -> String {
    // First, redact known sensitive patterns
    let sanitized = SENSITIVE_PATTERNS.replace_all(content, "[REDACTED]");

    // Replace home directory with ~ to avoid leaking username
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return sanitized.replace(&home, "~");
        }
    }

    sanitized.to_string()
}

/// Sanitize Docker command output for safe display/logging
fn sanitize_docker_error(stderr: &str) -> String {
    sanitize_sensitive_data(stderr)
}

/// Default Docker image for direct Docker mode (Node.js based for Claude Code CLI)
const DEFAULT_AGENT_IMAGE: &str = "node:20-bookworm";

/// Container name prefix for Handy agent containers
const CONTAINER_PREFIX: &str = "handy-sandbox-";

/// Docker network name for inter-agent communication
const AGENT_NETWORK: &str = "handy-agents";

/// Base port for agent port range allocation
const PORT_RANGE_BASE: u16 = 30000;

/// Size of each agent's port range (agent 0 gets 30000-30099, agent 1 gets 30100-30199, etc.)
const PORT_RANGE_SIZE: u16 = 100;

/// Sandbox mode - how to run the isolated agent
#[derive(Debug, Clone, Serialize, Deserialize, Type, Default)]
pub enum SandboxMode {
    /// Use Dev Container (recommended) - creates .devcontainer/devcontainer.json
    /// and uses the official Anthropic devcontainer feature
    #[default]
    DevContainer,
    /// Use direct Docker container (simpler but less integrated)
    DirectDocker,
}

/// Configuration for spawning a sandboxed agent container
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct SandboxConfig {
    /// Sandbox mode - DevContainer (recommended) or DirectDocker
    pub mode: SandboxMode,
    /// Docker image to use (for DirectDocker mode)
    pub image: Option<String>,
    /// Working directory to mount (the worktree path)
    pub workdir: String,
    /// GitHub token for API access (passed as env var)
    pub gh_token: Option<String>,
    /// Anthropic API key for Claude (passed as env var)
    pub anthropic_api_key: Option<String>,
    /// Issue reference (org/repo#number)
    pub issue_ref: String,
    /// Agent type (claude, aider, etc.)
    pub agent_type: String,
    /// Whether to auto-accept all operations (safe in sandbox)
    pub auto_accept: bool,
    /// Memory limit (e.g., "4g")
    pub memory_limit: Option<String>,
    /// CPU limit (e.g., "2")
    pub cpu_limit: Option<String>,
    /// Network mode: "bridge" (default), "none" (air-gapped), or "host"
    pub network_mode: Option<String>,
}

/// Result of spawning a sandboxed container
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct SandboxResult {
    /// Container ID
    pub container_id: String,
    /// Container name
    pub container_name: String,
    /// Whether the container started successfully
    pub started: bool,
}

/// Status of a running sandbox container
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct SandboxStatus {
    /// Container ID
    pub container_id: String,
    /// Container name
    pub container_name: String,
    /// Whether container is running
    pub running: bool,
    /// Exit code if stopped
    pub exit_code: Option<i32>,
    /// Container status string
    pub status: String,
}

/// Check if Docker is available and daemon is running
pub fn is_docker_available() -> bool {
    docker::succeeds(&["info"])
}

/// Check if the handy-agents network exists
pub fn network_exists() -> bool {
    docker::succeeds(&["network", "inspect", AGENT_NETWORK])
}

/// Create the handy-agents Docker network for inter-container communication
///
/// This network allows sandboxed agents to communicate with each other using
/// container names as hostnames (e.g., `handy-sandbox-123:3000`).
pub fn ensure_agent_network() -> Result<(), String> {
    if network_exists() {
        return Ok(());
    }

    let output = docker::run(&["network", "create", "--driver", "bridge", AGENT_NETWORK])
        .map_err(|e| format!("Failed to create network: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Ignore "already exists" error (race condition)
        if !stderr.contains("already exists") {
            return Err(format!("Failed to create network: {}", stderr));
        }
    }

    log::info!("Created Docker network: {}", AGENT_NETWORK);
    Ok(())
}

/// Get the Docker network name for agent containers
pub fn get_agent_network_name() -> &'static str {
    AGENT_NETWORK
}

/// Allocate a unique port range for an agent based on issue number
///
/// Each agent gets a range of PORT_RANGE_SIZE ports to avoid conflicts.
/// Port ranges are deterministic based on issue number modulo 100.
///
/// Returns (base_port, end_port) tuple, e.g., (30000, 30099) for slot 0
pub fn allocate_port_range(issue_number: u64) -> (u16, u16) {
    // Use issue number modulo 100 to determine slot (supports 100 concurrent agents)
    let slot = (issue_number % 100) as u16;
    let base = PORT_RANGE_BASE + (slot * PORT_RANGE_SIZE);
    let end = base + PORT_RANGE_SIZE - 1;
    (base, end)
}

/// Remap a container port to a unique host port within the agent's allocated range
///
/// For example, if an agent needs port 3000 and has range 30100-30199,
/// this maps container:3000 -> host:30100
pub fn remap_port_to_range(container_port: u16, issue_number: u64) -> u16 {
    let (base, _end) = allocate_port_range(issue_number);
    // Map container port to range: 3000 -> base + (3000 % PORT_RANGE_SIZE)
    // This keeps relative port offsets consistent
    base + (container_port % PORT_RANGE_SIZE)
}

/// Information about an agent's network configuration
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AgentNetworkInfo {
    /// The Docker network name
    pub network_name: String,
    /// Container hostname (can be used by other containers to connect)
    pub container_hostname: String,
    /// Allocated host port range (base, end)
    pub host_port_range: (u16, u16),
    /// Port mappings from container port to host port
    pub port_mappings: Vec<(u16, u16)>,
}

/// Get network info for a sandboxed agent
pub fn get_agent_network_info(issue_number: u64, container_ports: &[u16]) -> AgentNetworkInfo {
    let container_name = container_name_for_issue(issue_number);
    let (base, end) = allocate_port_range(issue_number);

    let port_mappings: Vec<(u16, u16)> = container_ports
        .iter()
        .map(|&cp| (cp, remap_port_to_range(cp, issue_number)))
        .collect();

    AgentNetworkInfo {
        network_name: AGENT_NETWORK.to_string(),
        container_hostname: container_name,
        host_port_range: (base, end),
        port_mappings,
    }
}

/// List all containers on the handy-agents network
pub fn list_network_containers() -> Result<Vec<String>, String> {
    if !network_exists() {
        return Ok(vec![]);
    }

    let output = docker::run(&[
        "network",
        "inspect",
        AGENT_NETWORK,
        "--format",
        "{{range .Containers}}{{.Name}} {{end}}",
    ])
    .map_err(|e| format!("Failed to inspect network: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Failed to inspect network: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let containers: Vec<String> = stdout
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    Ok(containers)
}

/// Get the GitHub token from gh CLI
fn get_gh_token() -> Option<String> {
    Command::new("gh")
        .args(["auth", "token"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Get the Anthropic API key from environment
fn get_anthropic_key() -> Option<String> {
    std::env::var("ANTHROPIC_API_KEY")
        .ok()
        .filter(|s| !s.is_empty())
}

/// Generate a container name for an issue
pub fn container_name_for_issue(issue_number: u64) -> String {
    format!("{}{}", CONTAINER_PREFIX, issue_number)
}

/// Spawn a sandboxed agent container
///
/// This creates and starts a Docker container with:
/// - The worktree mounted at /workspace
/// - GitHub and Anthropic credentials passed as env vars
/// - Resource limits applied
/// - The agent command started with auto-accept flags
/// - A non-root user (required for Claude Code's --dangerously-skip-permissions)
pub fn spawn_sandbox(config: &SandboxConfig) -> Result<SandboxResult, String> {
    // Parse issue number from issue_ref
    let issue_number = config
        .issue_ref
        .split('#')
        .next_back()
        .and_then(|n| n.parse::<u64>().ok())
        .ok_or("Invalid issue reference format")?;

    let container_name = container_name_for_issue(issue_number);

    sandbox::make_room(&config.issue_ref, &container_name, None)?;
    let sandbox = Sandbox::alone(&container_name);

    let image = config
        .image
        .clone()
        .unwrap_or_else(|| DEFAULT_AGENT_IMAGE.to_string());

    docker::fetch(&image)?;

    // Build docker run command
    let mut args = vec![
        "run".to_string(),
        "-d".to_string(), // Detached
        "--name".to_string(),
        container_name.clone(),
        "--label".to_string(),
        sandbox.label(),
        // Mount worktree as /workspace
        "-v".to_string(),
        format!("{}:/workspace", config.workdir),
        "-w".to_string(),
        "/workspace".to_string(),
    ];

    // Mount the persistent Claude auth volume
    // This volume contains credentials from the one-time auth setup container
    // The volume is mounted directly to the user's .claude directory
    args.push("-v".to_string());
    args.push(format!("{}:/tmp/claude-auth:ro", CLAUDE_AUTH_VOLUME));

    // Mount GitHub CLI auth from host (if available) - gh tokens work fine from host
    if let Ok(home) = std::env::var("HOME") {
        let gh_dir = format!("{}/.config/gh", home);
        if std::path::Path::new(&gh_dir).exists() {
            args.push("-v".to_string());
            args.push(format!("{}:/tmp/host-auth/.config/gh:ro", gh_dir));
        }
    }

    // Add resource limits
    if let Some(ref mem) = config.memory_limit {
        args.push("-m".to_string());
        args.push(mem.clone());
    }
    if let Some(ref cpu) = config.cpu_limit {
        args.push("--cpus".to_string());
        args.push(cpu.clone());
    }

    // Add network mode
    let network = config
        .network_mode
        .clone()
        .unwrap_or_else(|| "bridge".to_string());
    args.push("--network".to_string());
    args.push(network);

    // Add GitHub token
    let gh_token = config.gh_token.clone().or_else(get_gh_token);
    if let Some(token) = gh_token {
        args.push("-e".to_string());
        args.push(format!("GH_TOKEN={}", token));
        args.push("-e".to_string());
        args.push(format!("GITHUB_TOKEN={}", token));
    }
    args.push("-e".to_string());
    args.push("KBVE_AGENT_ROLE=worker".to_string());

    // Add Anthropic API key
    let anthropic_key = config.anthropic_api_key.clone().or_else(get_anthropic_key);
    if let Some(key) = anthropic_key {
        args.push("-e".to_string());
        args.push(format!("ANTHROPIC_API_KEY={}", key));
    }

    // Add issue context as env vars
    args.push("-e".to_string());
    args.push(format!("HANDY_ISSUE_REF={}", config.issue_ref));
    args.push("-e".to_string());
    args.push(format!("HANDY_AGENT_TYPE={}", config.agent_type));

    // Add the image
    args.push(image);

    // Build the agent command based on type, wrapped in a setup script
    // that creates a non-root user (required for --dangerously-skip-permissions)
    let agent_cmd =
        build_sandboxed_agent_command(&config.agent_type, &config.issue_ref, config.auto_accept)?;
    let setup_script = build_nonroot_setup_script(&agent_cmd);

    // Add command as shell execution
    args.push("sh".to_string());
    args.push("-c".to_string());
    args.push(setup_script);

    // Log the docker command (sanitized - hide sensitive env vars)
    let safe_args: Vec<String> = args
        .iter()
        .map(|arg| {
            if arg.contains("GH_TOKEN=")
                || arg.contains("GITHUB_TOKEN=")
                || arg.contains("ANTHROPIC_API_KEY=")
            {
                "[REDACTED_ENV_VAR]".to_string()
            } else {
                arg.clone()
            }
        })
        .collect();
    log::debug!("Spawning sandbox container: docker {}", safe_args.join(" "));

    // Run docker command
    sandbox.note(&config.workdir)?;
    let container_id = match docker::start(&args) {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Docker failed: {}", sanitize_docker_error(&stderr)));
        }
        Err(docker::NoAnswer::Silent) => sandbox::started_after_all(&sandbox)?,
        Err(e) => return Err(format!("Failed to run docker: {}", e)),
    };

    Ok(SandboxResult {
        container_id,
        container_name,
        started: true,
    })
}

/// Build a setup script that creates a non-root user and runs the agent command
///
/// This is required because Claude Code's --dangerously-skip-permissions flag
/// refuses to run with root/sudo privileges for security reasons.
///
/// The script always creates a non-root 'agent' user (or reuses 'node' if it exists
/// in node-based images). On macOS with Docker Desktop/OrbStack, mounted volumes
/// may appear as root-owned, so we can't rely on workspace UID detection.
///
/// IMPORTANT: We use `exec gosu` to completely replace the shell process with
/// the non-root user's process. This ensures Claude Code sees a clean non-root
/// environment without any sudo/su context in the process tree.
///
/// Authentication is loaded from:
/// - /tmp/claude-auth - Persistent Docker volume with Claude Code credentials
/// - /tmp/host-auth/.config/gh - GitHub CLI auth from host
fn build_nonroot_setup_script(agent_cmd: &str) -> String {
    format!(
        r#"
set -e

# Always use a non-root user for Claude Code
# On macOS with Docker Desktop/OrbStack, mounted volumes may appear as root-owned,
# so we can't rely on workspace UID detection.

# Check if 'node' user exists (common in node:* images) and use it
# Otherwise create an 'agent' user
if id "node" &>/dev/null; then
    AGENT_USER="node"
    AGENT_HOME=$(getent passwd "node" | cut -d: -f6)
    echo "Using existing 'node' user"
else
    AGENT_USER="agent"
    AGENT_HOME="/home/agent"

    # Create agent group and user (ignore errors if they exist)
    groupadd agent 2>/dev/null || true
    useradd -m -s /bin/bash -g agent agent 2>/dev/null || true

    echo "Created 'agent' user"
fi

# Ensure home directory structure exists
mkdir -p "$AGENT_HOME/.config"
mkdir -p "$AGENT_HOME/.claude"

# Copy Claude Code auth from persistent volume (set up via one-time auth container)
if [ -d /tmp/claude-auth ] && [ "$(ls -A /tmp/claude-auth 2>/dev/null)" ]; then
    echo "Copying Claude Code credentials from auth volume..."
    cp -r /tmp/claude-auth/* "$AGENT_HOME/.claude/" 2>/dev/null || true
else
    echo "WARNING: No Claude auth found in volume. Run 'Setup Auth' in Handy DevOps settings."
fi

# Copy GitHub CLI auth from host (if mounted)
if [ -d /tmp/host-auth/.config/gh ]; then
    mkdir -p "$AGENT_HOME/.config/gh"
    cp -r /tmp/host-auth/.config/gh/* "$AGENT_HOME/.config/gh/" 2>/dev/null || true
    echo "Copied GitHub CLI auth from host"
fi

# Fix ownership of home directory
chown -R "$AGENT_USER:$AGENT_USER" "$AGENT_HOME" 2>/dev/null || true

# Give the user ownership of the workspace
# This is safe because we're in an isolated container
chown -R "$AGENT_USER:$AGENT_USER" /workspace 2>/dev/null || true

# Install gh CLI, gosu, and expect (for automating the interactive prompt)
apt-get update && apt-get install -y gh gosu expect > /dev/null 2>&1 || true

# Install Claude Code globally (as root, so it's available to all users)
npm install -g @anthropic-ai/claude-code

# Create expect script file to automate the bypass permissions warning dialog
# Use a here-doc with Tcl's format command to create the escape character
cat > /tmp/auto-accept.exp << 'EXPECT_SCRIPT'
#!/usr/bin/expect -f
set timeout -1
set cmd [lindex $argv 0]

# Define the escape sequence for down arrow using Tcl format (char 27 = ESC)
set DOWN_ARROW [format "%c\[B" 27]

spawn -noecho {{*}}$cmd
expect {{
    "No, exit" {{
        send $DOWN_ARROW
        sleep 0.2
        send "\r"
        exp_continue
    }}
    eof
}}
wait
EXPECT_SCRIPT
chmod +x /tmp/auto-accept.exp

# Create wrapper script that runs Claude via expect
# Use unquoted heredoc so CLAUDE_CMD variable expands
CLAUDE_CMD='{agent_cmd}'
cat > /tmp/run-agent.sh << AGENT_SCRIPT
#!/bin/bash
cd /workspace
exec /tmp/auto-accept.exp "$CLAUDE_CMD"
AGENT_SCRIPT
chmod +x /tmp/run-agent.sh
chown "$AGENT_USER:$AGENT_USER" /tmp/run-agent.sh /tmp/auto-accept.exp

# Use gosu to exec as the user - this replaces the current process entirely
# Unlike su/sudo, gosu doesn't leave any privileged process in the chain
exec gosu "$AGENT_USER" /tmp/run-agent.sh
"#,
        agent_cmd = agent_cmd.replace('\'', "'\\''"),
    )
}

/// Build the command to run inside the sandbox container
fn build_sandboxed_agent_command(
    agent_type: &str,
    issue_ref: &str,
    auto_accept: bool,
) -> Result<String, String> {
    let (repo, issue_number) = parse_issue_ref(issue_ref)?;

    let task = super::forge::shell_quote(&super::forge::worker_task(&repo, issue_number, None));
    let command = match agent_type.to_lowercase().as_str() {
        "claude" if auto_accept => format!("claude --dangerously-skip-permissions {}", task),
        "claude" => format!("claude {}", task),
        "aider" if auto_accept => format!("aider --yes-always --message {}", task),
        "aider" => format!("aider --message {}", task),
        _ => {
            return Err(format!(
                "Agent type '{}' is not supported for sandboxed execution. Supported: claude, aider",
                agent_type
            ));
        }
    };

    Ok(command)
}

/// Parse issue reference like "org/repo#123" into (repo, number)
fn parse_issue_ref(issue_ref: &str) -> Result<(String, u64), String> {
    let parts: Vec<&str> = issue_ref.split('#').collect();
    if parts.len() != 2 {
        return Err(format!(
            "Invalid issue reference: {}. Expected format: org/repo#123",
            issue_ref
        ));
    }

    let repo = parts[0].to_string();
    let number = parts[1]
        .parse::<u64>()
        .map_err(|_| format!("Invalid issue number: {}", parts[1]))?;

    Ok((repo, number))
}

/// Get status of a sandbox container
pub fn get_sandbox_status(container_name: &str) -> Result<SandboxStatus, String> {
    let output = docker::run(&[
        "inspect",
        "--format",
        "{{.Id}}\t{{.State.Running}}\t{{.State.ExitCode}}\t{{.State.Status}}",
        container_name,
    ])
    .map_err(|e| format!("Failed to inspect container: {}", e))?;

    if !output.status.success() {
        return Err(format!("Container '{}' not found", container_name));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = stdout.trim().split('\t').collect();

    if parts.len() < 4 {
        return Err("Invalid docker inspect output".to_string());
    }

    Ok(SandboxStatus {
        container_id: parts[0].to_string(),
        container_name: container_name.to_string(),
        running: parts[1] == "true",
        exit_code: parts[2].parse().ok(),
        status: parts[3].to_string(),
    })
}

/// Get logs from a sandbox container
pub fn get_sandbox_logs(container_name: &str, tail: Option<u32>) -> Result<String, String> {
    let mut args = vec!["logs".to_string()];

    if let Some(n) = tail {
        args.push("--tail".to_string());
        args.push(n.to_string());
    }

    args.push(container_name.to_string());

    let output = docker::run(&args).map_err(|e| format!("Failed to get logs: {}", e))?;

    // Docker logs outputs to stderr for stderr, stdout for stdout
    // Combine both
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    Ok(format!("{}{}", stdout, stderr))
}

/// Stop a sandbox container
pub fn stop_sandbox(container_name: &str) -> Result<(), String> {
    let output =
        docker::stop(container_name).map_err(|e| format!("Failed to stop container: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Failed to stop container: {}", stderr));
    }

    Ok(())
}

/// Remove a sandbox container
pub fn remove_sandbox(container_name: &str, force: bool) -> Result<(), String> {
    let mut args = vec!["rm".to_string()];
    if force {
        args.push("-f".to_string());
    }
    args.push(container_name.to_string());

    let output = docker::run(&args).map_err(|e| format!("Failed to remove container: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Failed to remove container: {}", stderr));
    }

    Ok(())
}

/// List all Handy sandbox containers
pub fn list_sandboxes() -> Result<Vec<SandboxStatus>, String> {
    let output = docker::run(&[
        "ps",
        "-a",
        "--filter",
        &format!("name={}", CONTAINER_PREFIX),
        "--format",
        "{{.ID}}\t{{.Names}}\t{{.State}}\t{{.Status}}",
    ])
    .map_err(|e| format!("Failed to list containers: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Docker failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut sandboxes = Vec::new();

    for line in stdout.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 4 {
            sandboxes.push(SandboxStatus {
                container_id: parts[0].to_string(),
                container_name: parts[1].to_string(),
                running: parts[2] == "running",
                exit_code: None, // Would need separate inspect call
                status: parts[3].to_string(),
            });
        }
    }

    Ok(sandboxes)
}

/// Information about a cleaned up orphan container
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CleanedOrphanInfo {
    /// Container name
    pub container_name: String,
    /// Issue number associated with this container (if parseable)
    pub issue_number: Option<u32>,
}

/// Result of cleaning up orphaned containers
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct OrphanCleanupResult {
    /// Number of orphaned containers found
    pub found: usize,
    /// Number of containers successfully removed
    pub removed: usize,
    /// Container names that were removed
    pub removed_containers: Vec<String>,
    /// Detailed info about cleaned containers (includes issue numbers for toasts)
    pub cleaned_orphans: Vec<CleanedOrphanInfo>,
    /// Any errors encountered
    pub errors: Vec<String>,
}

/// The issue of `org/repo#123`; none for a merge request.
pub(super) fn issue_number(issue_ref: &str) -> Option<u32> {
    issue_ref.split('#').next_back()?.parse().ok()
}

/// Find and remove orphaned Handy Docker containers
///
/// An orphaned container is one that:
/// - Has a name matching `handy-sandbox-*` or `handy-support-sandbox-*`
/// - Was not started by a session that runs, whatever other session is on its issue
///
/// This helps clean up containers that were left behind when:
/// - The app crashed
/// - A tmux session was killed externally
/// - Docker did not answer when their session ended
pub fn cleanup_orphaned_containers() -> Result<OrphanCleanupResult, String> {
    let mut result = OrphanCleanupResult {
        found: 0,
        removed: 0,
        removed_containers: vec![],
        cleaned_orphans: vec![],
        errors: vec![],
    };
    let listed = sandbox::all().map_err(|e| format!("Failed to list containers: {}", e))?;
    let containers = match listed {
        Ok(containers) => containers,
        // Nothing can be removed until it runs again
        Err(e) if e.contains("Cannot connect to the Docker daemon") => return Ok(result),
        Err(e) => return Err(format!("Docker failed: {}", e)),
    };
    if containers.is_empty() {
        return Ok(result);
    }
    let sessions = super::tmux::list_sessions()?;
    for c in containers.iter().filter(|c| c.session(&sessions).is_none()) {
        result.found += 1;
        match c.remove() {
            Ok(()) => {
                log::info!("Removed orphaned container: {}", c.name);
                result.removed += 1;
                result.removed_containers.push(c.name.clone());
                result.cleaned_orphans.push(CleanedOrphanInfo {
                    container_name: c.name.clone(),
                    issue_number: c.issue(),
                });
            }
            Err(e) => {
                log::warn!("Failed to remove container {}: {}", c.name, e);
                result.errors.push(format!("{}: {}", c.name, e));
            }
        }
    }
    Ok(result)
}

/// Configuration for a devcontainer.json file
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DevContainerConfig {
    /// Name for the devcontainer
    pub name: String,
    /// Base image to use
    pub image: String,
    /// Features to include (like claude-code)
    pub features: Vec<DevContainerFeature>,
    /// Environment variables
    pub container_env: std::collections::HashMap<String, String>,
    /// Post-create command to run
    pub post_create_command: Option<String>,
}

/// A devcontainer feature reference
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DevContainerFeature {
    /// Feature identifier (e.g., "ghcr.io/anthropics/devcontainer-features/claude-code:1.0")
    pub id: String,
    /// Feature options as key-value string pairs (values are JSON strings)
    pub options: std::collections::HashMap<String, String>,
}

impl Default for DevContainerConfig {
    fn default() -> Self {
        let features = vec![DevContainerFeature {
            id: CLAUDE_DEVCONTAINER_FEATURE.to_string(),
            options: std::collections::HashMap::new(),
        }];

        Self {
            name: "Handy Agent Sandbox".to_string(),
            image: "mcr.microsoft.com/devcontainers/base:ubuntu".to_string(),
            features,
            container_env: std::collections::HashMap::new(),
            post_create_command: None,
        }
    }
}

/// Generate devcontainer.json content for a sandboxed agent
pub fn generate_devcontainer_json(config: &DevContainerConfig) -> String {
    let mut features_map = serde_json::Map::new();
    for feature in &config.features {
        if feature.options.is_empty() {
            features_map.insert(feature.id.clone(), serde_json::json!({}));
        } else {
            // Convert string options to JSON values
            let options_obj: serde_json::Map<String, serde_json::Value> = feature
                .options
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                .collect();
            features_map.insert(feature.id.clone(), serde_json::Value::Object(options_obj));
        }
    }

    let devcontainer = serde_json::json!({
        "name": config.name,
        "image": config.image,
        "features": features_map,
        "containerEnv": config.container_env,
        "postCreateCommand": config.post_create_command,
        "customizations": {
            "vscode": {
                "extensions": [
                    "anthropics.claude-code"
                ]
            }
        }
    });

    serde_json::to_string_pretty(&devcontainer).unwrap_or_default()
}

/// Create a devcontainer configuration for an issue worktree
///
/// This creates a .devcontainer/devcontainer.json in the worktree directory
/// with the official Anthropic Claude Code feature configured.
pub fn setup_devcontainer_for_worktree(
    worktree_path: &str,
    issue_ref: &str,
    gh_token: Option<&str>,
    anthropic_key: Option<&str>,
) -> Result<String, String> {
    use std::fs;
    use std::path::Path;

    let devcontainer_dir = Path::new(worktree_path).join(".devcontainer");
    let devcontainer_file = devcontainer_dir.join("devcontainer.json");

    // Create .devcontainer directory if it doesn't exist
    fs::create_dir_all(&devcontainer_dir)
        .map_err(|e| format!("Failed to create .devcontainer directory: {}", e))?;

    // Build the config
    let mut config = DevContainerConfig {
        name: format!("Handy Agent - {}", issue_ref),
        ..Default::default()
    };

    // Add environment variables for credentials
    if let Some(token) = gh_token {
        config
            .container_env
            .insert("GH_TOKEN".to_string(), token.to_string());
        config
            .container_env
            .insert("GITHUB_TOKEN".to_string(), token.to_string());
    }
    if let Some(key) = anthropic_key {
        config
            .container_env
            .insert("ANTHROPIC_API_KEY".to_string(), key.to_string());
    }

    // Add issue context
    config
        .container_env
        .insert("HANDY_ISSUE_REF".to_string(), issue_ref.to_string());

    // Generate and write the devcontainer.json
    let json_content = generate_devcontainer_json(&config);
    fs::write(&devcontainer_file, &json_content)
        .map_err(|e| format!("Failed to write devcontainer.json: {}", e))?;

    Ok(devcontainer_file.to_string_lossy().to_string())
}

/// Check if devcontainer CLI is available
pub fn is_devcontainer_cli_available() -> bool {
    Command::new("devcontainer")
        .args(["--version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Start a devcontainer for the given workspace
///
/// Uses the devcontainer CLI to build and start the container.
/// Falls back to VS Code if CLI is not available.
pub fn start_devcontainer(worktree_path: &str) -> Result<String, String> {
    if !is_devcontainer_cli_available() {
        return Err(
            "devcontainer CLI not found. Install with: npm install -g @devcontainers/cli"
                .to_string(),
        );
    }

    // Start the devcontainer
    let output = Command::new("devcontainer")
        .args(["up", "--workspace-folder", worktree_path])
        .output()
        .map_err(|e| format!("Failed to start devcontainer: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Failed to start devcontainer: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.to_string())
}

/// Execute a command inside a running devcontainer
pub fn exec_in_devcontainer(worktree_path: &str, command: &str) -> Result<String, String> {
    if !is_devcontainer_cli_available() {
        return Err("devcontainer CLI not found".to_string());
    }

    let output = Command::new("devcontainer")
        .args([
            "exec",
            "--workspace-folder",
            worktree_path,
            "sh",
            "-c",
            command,
        ])
        .output()
        .map_err(|e| format!("Failed to exec in devcontainer: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if !output.status.success() {
        return Err(format!("Command failed: {}{}", stdout, stderr));
    }

    Ok(format!("{}{}", stdout, stderr))
}

/// Volume name for persistent Claude Code authentication
const CLAUDE_AUTH_VOLUME: &str = "handy-claude-auth";

/// Status of the Claude Code authentication volume
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ClaudeAuthVolumeStatus {
    /// Whether the volume exists
    pub exists: bool,
    /// Whether the volume has authentication data
    pub has_auth: bool,
    /// Volume name
    pub volume_name: String,
    /// Last authentication time (if known)
    pub last_auth: Option<String>,
}

/// Check if the Claude Code authentication volume exists and has credentials
pub fn check_claude_auth_volume() -> Result<ClaudeAuthVolumeStatus, String> {
    // Check if volume exists
    let output = docker::run(&["volume", "inspect", CLAUDE_AUTH_VOLUME])
        .map_err(|e| format!("Failed to inspect volume: {}", e))?;

    let exists = output.status.success();

    if !exists {
        return Ok(ClaudeAuthVolumeStatus {
            exists: false,
            has_auth: false,
            volume_name: CLAUDE_AUTH_VOLUME.to_string(),
            last_auth: None,
        });
    }

    docker::fetch("alpine:latest")?;

    // Check if volume has auth data by running a quick container to check for .credentials.json
    // Claude Code stores credentials in .credentials.json (not .claude.json as previously thought)
    let check_output = docker::start(&[
            "run", "--rm",
            "-v", &format!("{}:/claude-auth:ro", CLAUDE_AUTH_VOLUME),
            "alpine:latest",
            "sh", "-c",
            "test -f /claude-auth/.credentials.json && cat /claude-auth/.credentials.json | head -1 || echo 'NO_AUTH'"
        ])
        .map_err(|e| format!("Failed to check auth data: {}", e))?;

    let check_result = String::from_utf8_lossy(&check_output.stdout)
        .trim()
        .to_string();
    let has_auth = check_output.status.success()
        && !check_result.contains("NO_AUTH")
        && check_result.starts_with('{');

    // Try to get last modified time of auth file
    let last_auth = if has_auth {
        let stat_output = docker::start(&[
            "run",
            "--rm",
            "-v",
            &format!("{}:/claude-auth:ro", CLAUDE_AUTH_VOLUME),
            "alpine:latest",
            "stat",
            "-c",
            "%y",
            "/claude-auth/.credentials.json",
        ])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        stat_output
    } else {
        None
    };

    Ok(ClaudeAuthVolumeStatus {
        exists,
        has_auth,
        volume_name: CLAUDE_AUTH_VOLUME.to_string(),
        last_auth,
    })
}

/// Create the Claude Code authentication volume if it doesn't exist
pub fn ensure_claude_auth_volume() -> Result<(), String> {
    let output = docker::run(&["volume", "create", CLAUDE_AUTH_VOLUME])
        .map_err(|e| format!("Failed to create volume: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Ignore "already exists" error
        if !stderr.contains("already exists") {
            return Err(format!("Failed to create volume: {}", stderr));
        }
    }

    log::info!("Ensured Claude auth volume exists: {}", CLAUDE_AUTH_VOLUME);
    Ok(())
}

/// Launch Claude auth container in Terminal.app
///
/// This writes a shell script to /tmp and opens Terminal to run it.
/// The script runs an interactive Docker container for Claude Code authentication.
pub fn launch_claude_auth_in_terminal() -> Result<String, String> {
    // Ensure the auth volume exists
    ensure_claude_auth_volume()?;

    let container_name = "handy-claude-auth-setup";

    // Remove any existing auth container first
    let _ = docker::run(&["rm", "-f", container_name]);

    // Write a shell script that runs the docker command
    let script_path = "/tmp/handy-claude-auth-setup.sh";
    let script_content = format!(
        r#"#!/bin/bash
echo "=================================================="
echo "   Claude Code Authentication Setup"
echo "=================================================="
echo ""
echo "Starting Docker container..."
docker run -it --rm \
    --name {container_name} \
    -v {volume}:/home/node/.claude \
    -e HOME=/home/node \
    -w /home/node \
    node:20-bookworm \
    bash -c '
        echo "Installing Claude Code..."
        npm install -g @anthropic-ai/claude-code > /dev/null 2>&1
        echo "[OK] Claude Code installed"
        echo ""
        echo "Now run: claude /login"
        echo ""
        echo "After authenticating, your credentials will be saved"
        echo "for all future Handy sandbox containers."
        echo ""
        echo "Type exit when done."
        echo "=================================================="
        exec bash
    '
echo ""
echo "Done. You can close this window."
"#,
        container_name = container_name,
        volume = CLAUDE_AUTH_VOLUME
    );

    // Write the script
    std::fs::write(script_path, &script_content)
        .map_err(|e| format!("Failed to write script: {}", e))?;

    // Make it executable
    let _ = Command::new("chmod").args(["+x", script_path]).output();

    // Open Terminal and run the script
    let result = Command::new("open")
        .args(["-a", "Terminal", script_path])
        .output();

    match result {
        Ok(output) => {
            if output.status.success() {
                log::info!("Launched Claude auth container via Terminal");
                Ok(container_name.to_string())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                Err(format!("Failed to open Terminal: {}", stderr))
            }
        }
        Err(e) => Err(format!("Failed to run open command: {}", e)),
    }
}

/// Get the volume name for Claude authentication
pub fn get_claude_auth_volume_name() -> &'static str {
    CLAUDE_AUTH_VOLUME
}

#[cfg(test)]
mod tests {
    use super::super::docker_client::stand_in::Docker;
    use super::super::sandbox::tests::tree;
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn test_container_name_for_issue() {
        assert_eq!(container_name_for_issue(123), "handy-sandbox-123");
    }

    #[test]
    fn test_parse_issue_ref() {
        let (repo, num) = parse_issue_ref("org/repo#456").unwrap();
        assert_eq!(repo, "org/repo");
        assert_eq!(num, 456);
    }

    #[test]
    fn test_parse_issue_ref_invalid() {
        assert!(parse_issue_ref("invalid").is_err());
        assert!(parse_issue_ref("org/repo").is_err());
    }

    #[test]
    fn no_answer_is_not_a_container_without_a_session() {
        let _tmux = StandIn::new(NEVER);
        let docker = Docker::new("echo 'c1|handy-sandbox-5|running|'");
        assert!(cleanup_orphaned_containers().is_err());
        assert_eq!(docker.calls().len(), 1);
    }

    fn page_sandbox(workdir: &str) -> Result<SandboxResult, String> {
        spawn_sandbox(&SandboxConfig {
            mode: SandboxMode::DirectDocker,
            image: None,
            workdir: workdir.to_string(),
            gh_token: Some("none".to_string()),
            anthropic_api_key: Some("none".to_string()),
            issue_ref: "kbve/workspace#5".to_string(),
            agent_type: "claude".to_string(),
            auto_accept: true,
            memory_limit: None,
            cpu_limit: None,
            network_mode: None,
        })
    }

    #[test]
    fn a_run_without_an_answer_is_looked_at_again() {
        let _tmux = StandIn::patient("exit 1");
        let (_dir, path) = tree();
        let seen = |after: &str| {
            let docker = Docker::new("");
            docker.plays(&format!(
                "case \"$1\" in run) touch '{path}/ran'; {NEVER};; \
ps) [ ! -e '{path}/ran' ] || {{ {after}; }};; esac"
            ));
            let said = page_sandbox(&path);
            std::fs::remove_file(format!("{path}/ran")).unwrap();
            assert_eq!(docker.alive(), 0);
            (said, docker.calls())
        };
        let (said, _) = seen("echo 'c1|handy-sandbox-5|running|'");
        assert_eq!(said.unwrap().container_id, "c1");
        let (said, calls) = seen("echo 'c1|handy-sandbox-5|created|'");
        assert!(said.unwrap_err().contains("was removed"));
        assert!(calls.last().unwrap().ends_with("rm -f c1"));
        for state in ["paused", "restarting", "exited"] {
            let (said, calls) = seen(&format!("echo 'c1|handy-sandbox-5|{state}|'"));
            let said = said.unwrap_err();
            assert!(said.contains(&format!("is {state} and was left")), "{said}");
            assert!(said.contains("c1"), "{said}");
            assert!(!calls.iter().any(|c| c.contains(" rm -f ")));
        }
        for after in [":", NEVER] {
            let (said, _) = seen(after);
            let said = said.unwrap_err();
            assert!(said.contains("handy-sandbox-5 may still start"), "{said}");
        }
        assert_eq!(sandbox::noted(&path).unwrap().len(), 7);
    }
}
