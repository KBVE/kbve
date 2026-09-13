use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use serde_json::json;
use std::{process::ExitCode, time::Duration};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const GUEST_POLL_INTERVAL: Duration = Duration::from_secs(2);

const TOOLS: &[(&str, &[&str])] = &[
    ("kubectl", &["kubectl", "version", "--client", "--short"]),
    ("curl", &["curl", "--version"]),
    ("wget", &["wget", "--version"]),
    ("jq", &["jq", "--version"]),
    ("virsh", &["virsh", "--version"]),
];

#[inline]
fn init_tracing(default_filter: &str) {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| default_filter.into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

#[derive(Parser)]
#[command(name = "kbve-kubectl", version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Print version and available tools
    Info,
    /// Run a shell script (passthrough to /bin/sh)
    Run {
        script: String,
        #[arg(trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Execute a command inside a KubeVirt VM via QEMU Guest Agent
    GuestExec {
        #[arg(long)]
        vm: String,
        #[arg(long, default_value = "angelscript")]
        namespace: String,
        #[arg(long)]
        command: String,
        #[arg(long, default_value = "300")]
        timeout: u64,
        #[arg(trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Roll an Agones GameServer when its desired image drifts from the running pod image
    RotateGameserver {
        #[arg(long)]
        namespace: String,
        #[arg(long)]
        gameserver: String,
        #[arg(long, default_value = "factorio")]
        container: String,
        #[arg(long, default_value = "180")]
        delete_timeout: u64,
        #[arg(long)]
        watch: bool,
        #[arg(long, default_value = "15")]
        interval: u64,
        #[arg(long)]
        backup: bool,
        #[arg(long, default_value = "")]
        world: String,
        #[arg(long, default_value = "/palworld/Pal/Saved")]
        save_path: String,
        #[arg(long, default_value = "/palworld/backups")]
        backup_dir: String,
        #[arg(long, default_value = "5")]
        backup_keep: u32,
    },
    /// Restart an Agones GameServer unconditionally (for config/env changes that
    /// leave the image tag unchanged, which rotate-gameserver deliberately skips)
    RestartGameserver {
        #[arg(long)]
        namespace: String,
        #[arg(long)]
        gameserver: String,
        #[arg(long, default_value = "palworld")]
        container: String,
        #[arg(long, default_value = "180")]
        delete_timeout: u64,
        #[arg(long, default_value = "600")]
        ready_timeout: u64,
        #[arg(long)]
        backup: bool,
        #[arg(long, default_value = "")]
        world: String,
        #[arg(long, default_value = "/palworld/Pal/Saved")]
        save_path: String,
        #[arg(long, default_value = "/palworld/backups")]
        backup_dir: String,
        #[arg(long, default_value = "5")]
        backup_keep: u32,
    },
}

// ---------------------------------------------------------------------------
// Guest Agent types
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct GuestExecResponse {
    #[serde(rename = "return")]
    ret: GuestExecReturn,
}

#[derive(Deserialize)]
struct GuestExecReturn {
    pid: i64,
}

#[derive(Deserialize)]
struct GuestExecStatusResponse {
    #[serde(rename = "return")]
    ret: GuestExecStatusReturn,
}

#[derive(Deserialize)]
struct GuestExecStatusReturn {
    exited: bool,
    /// Present when the process exited on its own. qemu-ga sends this OR
    /// `signal`, never both.
    #[serde(default)]
    exitcode: Option<i64>,
    /// Present when the process was killed. Was not deserialized at all, so a
    /// guest command that took a SIGKILL or SIGSEGV arrived with `exitcode:
    /// None`, which `unwrap_or(0)` then read as success.
    #[serde(default)]
    signal: Option<i64>,
    #[serde(default, rename = "out-data")]
    out_data: Option<String>,
    #[serde(default, rename = "err-data")]
    err_data: Option<String>,
}

/// What a finished guest process is reported as.
#[derive(Debug, PartialEq, Eq)]
enum GuestOutcome {
    Exited(i64),
    Signalled(i64),
    /// `exited: true` with neither field. Not a state qemu-ga documents, so it
    /// is treated as a failure rather than assumed to be a clean exit --
    /// assuming the latter is what hid killed processes.
    Unknown,
}

fn guest_outcome(exitcode: Option<i64>, signal: Option<i64>) -> GuestOutcome {
    match (exitcode, signal) {
        (Some(c), _) => GuestOutcome::Exited(c),
        (None, Some(s)) => GuestOutcome::Signalled(s),
        (None, None) => GuestOutcome::Unknown,
    }
}

/// A process killed by signal N conventionally reports as 128+N.
fn guest_exit_status(outcome: &GuestOutcome) -> u8 {
    match outcome {
        GuestOutcome::Exited(0) => 0,
        GuestOutcome::Exited(c) => (*c).clamp(1, 255) as u8,
        GuestOutcome::Signalled(s) => s.saturating_add(128).clamp(1, 255) as u8,
        GuestOutcome::Unknown => 1,
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[inline]
async fn kubectl_output(args: &[&str]) -> Result<String, String> {
    kubectl_output_with_timeout(args, DEFAULT_TIMEOUT).await
}

async fn kubectl_output_with_timeout(args: &[&str], timeout: Duration) -> Result<String, String> {
    let output = tokio::time::timeout(
        timeout,
        tokio::process::Command::new("kubectl").args(args).output(),
    )
    .await
    .map_err(|_| "kubectl timed out".to_string())?
    .map_err(|e| format!("kubectl spawn failed: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("kubectl failed: {stderr}"));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

async fn virsh_guest_cmd(
    pod: &str,
    namespace: &str,
    domain: &str,
    payload: &str,
) -> Result<String, String> {
    kubectl_output(&[
        "exec",
        pod,
        "-n",
        namespace,
        "-c",
        "compute",
        "--",
        "virsh",
        "qemu-agent-command",
        domain,
        payload,
    ])
    .await
}

fn decode_b64(data: &Option<String>) -> String {
    match data {
        Some(s) if !s.is_empty() => B64
            .decode(s)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_else(|_| s.clone()),
        _ => String::new(),
    }
}

#[inline]
async fn check_tool(name: &'static str, cmd: &'static [&'static str]) -> (&'static str, String) {
    let output = tokio::process::Command::new(cmd[0])
        .args(&cmd[1..])
        .stderr(std::process::Stdio::null())
        .output()
        .await;

    match output {
        Ok(o) if o.status.success() => {
            let ver = String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("available")
                .trim()
                .to_string();
            (name, ver)
        }
        _ => (name, "not found".to_string()),
    }
}

fn resolve_pod_name(jsonpath_output: &str) -> Result<&str, String> {
    let pods: Vec<&str> = jsonpath_output.split_whitespace().collect();
    match pods.len() {
        0 => Err("no virt-launcher pod found".to_string()),
        1 => Ok(pods[0]),
        n => {
            tracing::warn!("found {n} pods, using first: {}", pods[0]);
            Ok(pods[0])
        }
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn cmd_info() -> ExitCode {
    println!("kbve-kubectl v{VERSION}");
    println!();

    let handles: Vec<_> = TOOLS
        .iter()
        .map(|&(name, cmd)| tokio::spawn(check_tool(name, cmd)))
        .collect();

    for handle in handles {
        if let Ok((name, ver)) = handle.await {
            println!("  {name}: {ver}");
        }
    }

    ExitCode::SUCCESS
}

async fn cmd_run(script: &str, args: &[String]) -> ExitCode {
    let status = tokio::process::Command::new("/bin/sh")
        .arg(script)
        .args(args)
        .status()
        .await;

    match status {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(s) => {
            let code = s.code().unwrap_or(1);
            ExitCode::from(code.clamp(1, 255) as u8)
        }
        Err(e) => {
            tracing::error!("failed to execute script: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn cmd_guest_exec(
    vm: &str,
    namespace: &str,
    command: &str,
    args: &[String],
    timeout_secs: u64,
) -> ExitCode {
    let label = &format!("vm.kubevirt.io/name={vm}");

    // Phase 1: find exactly one running virt-launcher pod
    let pod_raw = match kubectl_output(&[
        "get",
        "pods",
        "-n",
        namespace,
        "-l",
        label,
        "--field-selector=status.phase=Running",
        "-o",
        "jsonpath={.items[*].metadata.name}",
    ])
    .await
    {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };

    let pod = match resolve_pod_name(&pod_raw) {
        Ok(p) => p.to_string(),
        Err(e) => {
            tracing::error!("VM {vm}: {e}");
            return ExitCode::FAILURE;
        }
    };

    // Phase 2: get libvirt domain
    let domain_raw = match kubectl_output(&[
        "exec", &pod, "-n", namespace, "-c", "compute", "--", "virsh", "list", "--name",
    ])
    .await
    {
        Ok(o) => o,
        Err(e) => {
            tracing::error!("domain lookup failed: {e}");
            return ExitCode::FAILURE;
        }
    };

    let domain = match domain_raw.lines().find(|l| !l.trim().is_empty()) {
        Some(d) => d.trim().to_string(),
        None => {
            tracing::error!("no libvirt domain in pod {pod}");
            return ExitCode::FAILURE;
        }
    };

    // Phase 3: submit guest-exec
    let exec_payload = json!({
        "execute": "guest-exec",
        "arguments": {
            "path": command,
            "arg": args,
            "capture-output": true,
        }
    })
    .to_string();

    tracing::info!("guest-exec {command} on {vm} (pod={pod}, domain={domain})");

    let exec_result = match virsh_guest_cmd(&pod, namespace, &domain, &exec_payload).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("guest-exec submit failed: {e}");
            return ExitCode::FAILURE;
        }
    };

    let pid = match serde_json::from_str::<GuestExecResponse>(&exec_result) {
        Ok(r) => r.ret.pid,
        Err(e) => {
            tracing::error!("failed to parse guest-exec response: {e} — raw: {exec_result}");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!("guest process started (pid={pid}), polling for completion...");

    // Phase 4: poll guest-exec-status until exited or timeout.
    //
    // `--timeout` is the deadline. It used to be capped at a GUEST_POLL_TIMEOUT
    // of 300s, silently: asking for 900 waited 300 and then reported "did not
    // exit within 900s". 300 is still the default, but it comes from the flag
    // rather than from a second constant that overrode it.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let status_payload = json!({
        "execute": "guest-exec-status",
        "arguments": { "pid": pid }
    })
    .to_string();

    loop {
        if tokio::time::Instant::now() >= deadline {
            tracing::error!("guest process {pid} did not exit within {timeout_secs}s");
            return ExitCode::FAILURE;
        }

        tokio::time::sleep(GUEST_POLL_INTERVAL).await;

        let status_raw = match virsh_guest_cmd(&pod, namespace, &domain, &status_payload).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("status poll failed (retrying): {e}");
                continue;
            }
        };

        let status = match serde_json::from_str::<GuestExecStatusResponse>(&status_raw) {
            Ok(s) => s.ret,
            Err(e) => {
                tracing::warn!("status parse failed (retrying): {e}");
                continue;
            }
        };

        if !status.exited {
            continue;
        }

        let stdout = decode_b64(&status.out_data);
        let stderr = decode_b64(&status.err_data);
        let outcome = guest_outcome(status.exitcode, status.signal);

        if !stdout.is_empty() {
            print!("{stdout}");
        }
        if !stderr.is_empty() {
            eprint!("{stderr}");
        }

        return match outcome {
            GuestOutcome::Exited(0) => {
                tracing::info!("guest process {pid} exited successfully");
                ExitCode::SUCCESS
            }
            GuestOutcome::Exited(code) => {
                tracing::error!("guest process {pid} exited with code {code}");
                ExitCode::from(guest_exit_status(&outcome))
            }
            GuestOutcome::Signalled(sig) => {
                tracing::error!("guest process {pid} was killed by signal {sig}");
                ExitCode::from(guest_exit_status(&outcome))
            }
            GuestOutcome::Unknown => {
                tracing::error!(
                    "guest process {pid} reported exited with neither exitcode nor signal"
                );
                ExitCode::from(guest_exit_status(&outcome))
            }
        };
    }
}

async fn rotate_once(
    namespace: &str,
    gameserver: &str,
    container: &str,
    delete_timeout: u64,
    backup: &BackupOpts,
) -> Result<(), String> {
    let gs_ref = format!("gs/{gameserver}");
    let pod_ref = format!("pod/{gameserver}");
    let image_path =
        format!("{{.spec.template.spec.containers[?(@.name==\"{container}\")].image}}");
    let pod_image_path = format!("{{.spec.containers[?(@.name==\"{container}\")].image}}");

    let desired = kubectl_output(&[
        "-n",
        namespace,
        "get",
        &gs_ref,
        "-o",
        &format!("jsonpath={image_path}"),
    ])
    .await
    .unwrap_or_default();

    let running = kubectl_output(&[
        "-n",
        namespace,
        "get",
        &pod_ref,
        "-o",
        &format!("jsonpath={pod_image_path}"),
    ])
    .await
    .unwrap_or_default();

    let state = kubectl_output(&[
        "-n",
        namespace,
        "get",
        &gs_ref,
        "-o",
        "jsonpath={.status.state}",
    ])
    .await
    .unwrap_or_default();

    tracing::info!("desired={desired} running={running} state={state}");

    let timeout_arg = format!("--timeout={delete_timeout}s");
    let wrapper_timeout = Duration::from_secs(delete_timeout.saturating_add(30));
    let delete_args = [
        "-n",
        namespace,
        "delete",
        &gs_ref,
        &timeout_arg,
        "--ignore-not-found",
    ];

    match rotate_decision(&desired, &running, &state) {
        RotateDecision::Skip(reason) => {
            tracing::info!("no rotation: {reason}");
            Ok(())
        }
        RotateDecision::Delete(reason) => {
            if backup.enabled {
                match backup_before_rotate(namespace, gameserver, container, backup).await {
                    Ok(name) => tracing::info!("pre-rotate backup created: {name}"),
                    Err(e) => {
                        tracing::error!(
                            "pre-rotate backup FAILED, aborting rotation this pass: {e}"
                        );
                        return Ok(());
                    }
                }
            }
            tracing::warn!(
                "rotating gs ({reason}): running={running} desired={desired} state={state}"
            );
            kubectl_output_with_timeout(&delete_args, wrapper_timeout)
                .await
                .map_err(|e| format!("rotate delete failed: {e}"))?;
            tracing::info!("delete sent; ArgoCD selfHeal will recreate from {desired}");
            Ok(())
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum RotateDecision {
    Skip(String),
    Delete(&'static str),
}

/// Decides whether to recreate a GameServer, given its desired image (from the
/// GS spec, which ArgoCD keeps in sync with git), the running pod image, and the
/// Agones state. Recreation is a `kubectl delete` — ArgoCD selfHeal recreates
/// the GS at the desired image.
fn rotate_decision(desired: &str, running: &str, state: &str) -> RotateDecision {
    if desired.is_empty() {
        return RotateDecision::Skip("missing gs".into());
    }
    // Unhealthy with no pod: nothing to preserve, recreate to recover.
    if state == "Unhealthy" && running.is_empty() {
        return RotateDecision::Delete("unhealthy-no-pod");
    }
    if running.is_empty() {
        return RotateDecision::Skip(format!("missing pod (state={state})"));
    }
    // No image drift. A freshly recreated pod already runs the desired image, so
    // it is never rotated here — even while it is Unhealthy during a slow boot.
    // This is what prevents a delete loop.
    if desired == running {
        return RotateDecision::Skip("images match".into());
    }
    // Image drift below.
    match state {
        // Healthy: graceful roll to the new image.
        "Ready" | "Allocated" => RotateDecision::Delete("drift-healthy"),
        // Stuck on the OLD image and it will never become Ready (e.g. a bad
        // image, or a boot bug fixed by the new image). Recreate to adopt it.
        // Without this, an Unhealthy GS with drift deadlocks and needs a manual
        // `kubectl delete gameserver`.
        "Unhealthy" => RotateDecision::Delete("drift-unhealthy-stuck"),
        // Transient boot states (Scheduled/Starting/RequestReady/...): a pod is
        // actively coming up; defer so an in-progress boot is not interrupted.
        _ => RotateDecision::Skip(format!(
            "drift but state={state} — deferring until boot settles"
        )),
    }
}

struct BackupOpts {
    enabled: bool,
    world: String,
    save_path: String,
    backup_dir: String,
    keep: u32,
}

fn epoch_secs() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string())
}

async fn resolve_world(
    namespace: &str,
    pod: &str,
    container: &str,
    save_path: &str,
) -> Result<String, String> {
    let path = format!("{save_path}/Config/WindowsServer/GameUserSettings.ini");
    let args = exec_script_args(pod, namespace, container, "cat \"$1\"", &[&path]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let ini = kubectl_output(&refs)
        .await
        .map_err(|e| format!("read GameUserSettings.ini: {e}"))?;
    parse_dedicated_server_name(&ini).ok_or_else(|| "DedicatedServerName not found".to_string())
}

async fn backup_before_rotate(
    namespace: &str,
    gameserver: &str,
    container: &str,
    opts: &BackupOpts,
) -> Result<String, String> {
    let world = if opts.world.is_empty() {
        resolve_world(namespace, gameserver, container, &opts.save_path).await?
    } else {
        opts.world.clone()
    };
    validate_world(&world)?;
    let ts = epoch_secs();
    let args = backup_tar_args(
        gameserver,
        namespace,
        container,
        &opts.save_path,
        &world,
        &opts.backup_dir,
        &ts,
    );
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = kubectl_output_with_timeout(&refs, Duration::from_secs(120))
        .await
        .map_err(|e| format!("backup exec failed: {e}"))?;
    tracing::info!("backup ok: {out}");
    let pa = prune_args(
        gameserver,
        namespace,
        container,
        &opts.backup_dir,
        opts.keep,
    );
    let prefs: Vec<&str> = pa.iter().map(String::as_str).collect();
    if let Err(e) = kubectl_output(&prefs).await {
        tracing::warn!("backup prune failed (non-fatal): {e}");
    }
    Ok(format!("backup-{world}-{ts}.tar.gz"))
}

/// Reject a world name that would break out of the shell word or the save
/// directory it is meant to name.
///
/// The name is not ours: with `--world` unset it is read out of the game's own
/// `GameUserSettings.ini`, which the server writes from admin-editable
/// settings. Quoting alone is not enough -- a name is also a path component
/// handed to `tar`, so `..` has to go too.
fn validate_world(world: &str) -> Result<(), String> {
    if world.is_empty() {
        return Err("world name is empty".to_string());
    }
    if world == ".." || world.contains('/') || world.contains('\\') {
        return Err(format!("world name {world:?} contains a path separator"));
    }
    if let Some(bad) = world.chars().find(|c| c.is_control()) {
        return Err(format!("world name contains a control character {bad:?}"));
    }
    Ok(())
}

/// Build `kubectl exec ... -- sh -c <script> sh <args...>`.
///
/// The values go in as positional parameters rather than being interpolated
/// into the script. They used to be pasted into single quotes, which a single
/// quote in any of them ends: a world of `a'; rm -rf /; '` ran as its own
/// command inside the game container, and the world name is read from a config
/// file the server writes. `sh -c` takes the word after the script as `$0`, so
/// the caller's first value is `$1`.
fn exec_script_args(
    pod: &str,
    namespace: &str,
    container: &str,
    script: &str,
    params: &[&str],
) -> Vec<String> {
    let mut args = vec![
        "exec".to_string(),
        pod.to_string(),
        "-n".to_string(),
        namespace.to_string(),
        "-c".to_string(),
        container.to_string(),
        "--".to_string(),
        "sh".to_string(),
        "-c".to_string(),
        script.to_string(),
        // $0. sh needs a name here before it starts counting at $1.
        "sh".to_string(),
    ];
    args.extend(params.iter().map(|p| p.to_string()));
    args
}

const BACKUP_TAR_SCRIPT: &str = "set -eu; \
mkdir -p \"$1\"; \
archive=\"$1/backup-$2-$3.tar.gz\"; \
tar czf \"$archive\" -C \"$4\" \
\"SaveGames/0/$2\" \
'Config/WindowsServer/GameUserSettings.ini' \
'Config/WindowsServer/PalWorldSettings.ini'; \
ls -l \"$archive\"";

fn backup_tar_args(
    pod: &str,
    namespace: &str,
    container: &str,
    save_path: &str,
    world: &str,
    backup_dir: &str,
    ts: &str,
) -> Vec<String> {
    exec_script_args(
        pod,
        namespace,
        container,
        BACKUP_TAR_SCRIPT,
        &[backup_dir, world, ts, save_path],
    )
}

const PRUNE_SCRIPT: &str =
    "ls -1t \"$1\"/backup-*.tar.gz 2>/dev/null | tail -n +\"$2\" | xargs -r rm -f";

fn prune_args(
    pod: &str,
    namespace: &str,
    container: &str,
    backup_dir: &str,
    keep: u32,
) -> Vec<String> {
    let start = keep.saturating_add(1).to_string();
    exec_script_args(
        pod,
        namespace,
        container,
        PRUNE_SCRIPT,
        &[backup_dir, &start],
    )
}

fn parse_dedicated_server_name(ini: &str) -> Option<String> {
    ini.split(['(', ')', ',', '\n', '\r'])
        .find_map(|field| field.trim().strip_prefix("DedicatedServerName="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
}

const HEARTBEAT_PATH: &str = "/tmp/.rotator-heartbeat";

fn touch_heartbeat() {
    if let Err(e) = std::fs::write(HEARTBEAT_PATH, b"ok") {
        tracing::warn!("heartbeat write failed: {e}");
    }
}

async fn cmd_rotate_gameserver(
    namespace: &str,
    gameserver: &str,
    container: &str,
    delete_timeout: u64,
    watch: bool,
    interval: u64,
    backup: &BackupOpts,
) -> ExitCode {
    if !watch {
        return match rotate_once(namespace, gameserver, container, delete_timeout, backup).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                tracing::error!("{e}");
                ExitCode::FAILURE
            }
        };
    }

    tracing::info!("watchdog start: interval={interval}s gs={gameserver} ns={namespace}");
    let beat = interval.max(1);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(beat));
        loop {
            touch_heartbeat();
            ticker.tick().await;
        }
    });

    let mut ticker = tokio::time::interval(Duration::from_secs(interval.max(1)));
    loop {
        ticker.tick().await;
        if let Err(e) = rotate_once(namespace, gameserver, container, delete_timeout, backup).await
        {
            tracing::error!("rotate pass failed: {e}");
        }
    }
}

async fn gs_state(namespace: &str, gameserver: &str) -> String {
    kubectl_output(&[
        "-n",
        namespace,
        "get",
        &format!("gs/{gameserver}"),
        "-o",
        "jsonpath={.status.state}",
    ])
    .await
    .unwrap_or_default()
}

async fn wait_for_ready(
    namespace: &str,
    gameserver: &str,
    ready_timeout: u64,
) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(ready_timeout);
    let mut ticker = tokio::time::interval(Duration::from_secs(10));
    loop {
        ticker.tick().await;
        let state = gs_state(namespace, gameserver).await;
        tracing::info!("waiting for Ready: state={state}");
        if state == "Ready" || state == "Allocated" {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "timed out after {ready_timeout}s waiting for {gameserver} Ready (state={state})"
            ));
        }
    }
}

/// Unconditional restart: backup, delete the GameServer (ArgoCD selfHeal
/// recreates it from the desired spec, picking up env/config changes), then wait
/// for it to come back Ready. Unlike rotate-gameserver this does NOT gate on
/// image drift — it exists for config-only changes where the image tag is
/// unchanged.
async fn cmd_restart_gameserver(
    namespace: &str,
    gameserver: &str,
    container: &str,
    delete_timeout: u64,
    ready_timeout: u64,
    backup: &BackupOpts,
) -> ExitCode {
    let state = gs_state(namespace, gameserver).await;
    if state.is_empty() {
        tracing::error!("gameserver {gameserver} not found in {namespace}");
        return ExitCode::FAILURE;
    }
    tracing::info!("restart requested: gs={gameserver} ns={namespace} state={state}");

    if backup.enabled {
        match backup_before_rotate(namespace, gameserver, container, backup).await {
            Ok(name) => tracing::info!("pre-restart backup created: {name}"),
            Err(e) => {
                tracing::error!("pre-restart backup FAILED, aborting restart: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    let timeout_arg = format!("--timeout={delete_timeout}s");
    let wrapper_timeout = Duration::from_secs(delete_timeout.saturating_add(30));
    let delete_args = [
        "-n",
        namespace,
        "delete",
        &format!("gs/{gameserver}"),
        &timeout_arg,
        "--ignore-not-found",
    ];
    tracing::warn!("deleting gs {gameserver}; ArgoCD selfHeal will recreate from desired spec");
    if let Err(e) = kubectl_output_with_timeout(&delete_args, wrapper_timeout).await {
        tracing::error!("restart delete failed: {e}");
        return ExitCode::FAILURE;
    }

    match wait_for_ready(namespace, gameserver, ready_timeout).await {
        Ok(()) => {
            tracing::info!("restart complete: {gameserver} is Ready");
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> ExitCode {
    init_tracing("kbve_kubectl=info");
    let cli = Cli::parse();

    match cli.command {
        Commands::Info => cmd_info().await,
        Commands::Run { script, args } => cmd_run(&script, &args).await,
        Commands::GuestExec {
            vm,
            namespace,
            command,
            timeout,
            args,
        } => cmd_guest_exec(&vm, &namespace, &command, &args, timeout).await,
        Commands::RotateGameserver {
            namespace,
            gameserver,
            container,
            delete_timeout,
            watch,
            interval,
            backup,
            world,
            save_path,
            backup_dir,
            backup_keep,
        } => {
            let backup_opts = BackupOpts {
                enabled: backup,
                world,
                save_path,
                backup_dir,
                keep: backup_keep,
            };
            cmd_rotate_gameserver(
                &namespace,
                &gameserver,
                &container,
                delete_timeout,
                watch,
                interval,
                &backup_opts,
            )
            .await
        }
        Commands::RestartGameserver {
            namespace,
            gameserver,
            container,
            delete_timeout,
            ready_timeout,
            backup,
            world,
            save_path,
            backup_dir,
            backup_keep,
        } => {
            let backup_opts = BackupOpts {
                enabled: backup,
                world,
                save_path,
                backup_dir,
                keep: backup_keep,
            };
            cmd_restart_gameserver(
                &namespace,
                &gameserver,
                &container,
                delete_timeout,
                ready_timeout,
                &backup_opts,
            )
            .await
        }
    }
}

#[cfg(test)]
mod rotate_tests {
    use super::{RotateDecision, rotate_decision};

    fn del(d: &str, r: &str, s: &str) -> bool {
        matches!(rotate_decision(d, r, s), RotateDecision::Delete(_))
    }

    #[test]
    fn healthy_drift_rotates() {
        assert!(del("0.0.6", "0.0.5", "Ready"));
        assert!(del("0.0.6", "0.0.5", "Allocated"));
    }

    #[test]
    fn unhealthy_drift_rotates_the_deadlock_case() {
        // The bug: Unhealthy GS stuck on the old image with drift used to be
        // skipped forever, needing a manual delete. Now it rotates.
        assert!(del("0.0.6", "0.0.5", "Unhealthy"));
    }

    #[test]
    fn unhealthy_no_pod_recovers() {
        assert!(del("0.0.6", "", "Unhealthy"));
    }

    #[test]
    fn fresh_booting_pod_never_rotates_no_delete_loop() {
        // Newly recreated pod already runs the desired image; even while it is
        // Unhealthy during a slow boot it must NOT be rotated.
        assert!(!del("0.0.6", "0.0.6", "Unhealthy"));
        assert!(!del("0.0.6", "0.0.6", "Scheduled"));
        assert!(!del("0.0.6", "0.0.6", "Ready"));
    }

    #[test]
    fn transient_states_with_drift_defer() {
        assert!(!del("0.0.6", "0.0.5", "Scheduled"));
        assert!(!del("0.0.6", "0.0.5", "Starting"));
        assert!(!del("0.0.6", "0.0.5", "RequestReady"));
    }

    #[test]
    fn missing_gs_or_pod_skips() {
        assert!(!del("", "", "Ready"));
        assert!(!del("0.0.6", "", "Ready"));
        assert!(!del("0.0.6", "", "Scheduled"));
    }

    #[test]
    fn matching_images_skip() {
        assert!(!del("0.0.6", "0.0.6", "Allocated"));
    }

    /// qemu-ga reports `exitcode` OR `signal`, never both. `signal` was not
    /// deserialized, so a killed process arrived as `exitcode: None` and
    /// `unwrap_or(0)` read it as a clean exit -- a guest command that was
    /// OOM-killed or segfaulted reported SUCCESS to the job that ran it.
    #[test]
    fn a_signalled_guest_process_is_not_a_success() {
        use super::{GuestOutcome, guest_exit_status, guest_outcome};

        assert_eq!(guest_outcome(Some(0), None), GuestOutcome::Exited(0));
        assert_eq!(guest_exit_status(&GuestOutcome::Exited(0)), 0);

        assert_eq!(guest_outcome(Some(3), None), GuestOutcome::Exited(3));
        assert_eq!(guest_exit_status(&GuestOutcome::Exited(3)), 3);

        // SIGKILL. 128+9, the convention a shell reports.
        assert_eq!(guest_outcome(None, Some(9)), GuestOutcome::Signalled(9));
        assert_eq!(guest_exit_status(&GuestOutcome::Signalled(9)), 137);
        // SIGSEGV.
        assert_eq!(guest_exit_status(&GuestOutcome::Signalled(11)), 139);

        // Neither field: not a documented state, so fail rather than assume 0.
        assert_eq!(guest_outcome(None, None), GuestOutcome::Unknown);
        assert_eq!(guest_exit_status(&GuestOutcome::Unknown), 1);
    }

    /// Every non-zero outcome has to stay inside a u8 and never land on 0,
    /// which would turn a failure back into a success at the process boundary.
    #[test]
    fn guest_exit_status_never_reports_zero_for_a_failure() {
        use super::{GuestOutcome, guest_exit_status};
        for c in [1i64, 255, 256, 1000, -1, i64::MIN, i64::MAX] {
            assert_ne!(guest_exit_status(&GuestOutcome::Exited(c)), 0, "exit {c}");
        }
        for sig in [1i64, 64, 127, 200, i64::MAX] {
            assert_ne!(
                guest_exit_status(&GuestOutcome::Signalled(sig)),
                0,
                "signal {sig}"
            );
        }
    }

    #[test]
    fn guest_exec_status_parses_signal_and_exitcode() {
        let killed: super::GuestExecStatusResponse =
            serde_json::from_str(r#"{"return":{"exited":true,"signal":9}}"#).unwrap();
        assert_eq!(killed.ret.exitcode, None);
        assert_eq!(killed.ret.signal, Some(9));

        let clean: super::GuestExecStatusResponse =
            serde_json::from_str(r#"{"return":{"exited":true,"exitcode":0,"out-data":"aGk="}}"#)
                .unwrap();
        assert_eq!(clean.ret.exitcode, Some(0));
        assert_eq!(clean.ret.signal, None);
        assert_eq!(super::decode_b64(&clean.ret.out_data), "hi");
    }

    #[test]
    fn backup_tar_args_scopes_to_world_and_config() {
        let a = super::backup_tar_args(
            "palworld",
            "palworld",
            "palworld",
            "/palworld/Pal/Saved",
            "CB8B6E",
            "/palworld/backups",
            "1737",
        );
        assert_eq!(a[0], "exec");
        assert_eq!(a[1], "palworld");
        assert_eq!(&a[2..7], &["-n", "palworld", "-c", "palworld", "--"]);
        assert_eq!(a[7], "sh");
        assert_eq!(a[8], "-c");
        let script = &a[9];
        assert!(script.contains("-C \"$4\""));
        assert!(script.contains("\"SaveGames/0/$2\""));
        assert!(script.contains("Config/WindowsServer/GameUserSettings.ini"));
        assert!(script.contains("Config/WindowsServer/PalWorldSettings.ini"));

        // $0 then $1..$4. The values are arguments, never part of the script.
        assert_eq!(
            &a[10..],
            &[
                "sh",
                "/palworld/backups",
                "CB8B6E",
                "1737",
                "/palworld/Pal/Saved"
            ]
        );
    }

    /// The world name reaches here from the game's own GameUserSettings.ini.
    /// Interpolating it into the script let a single quote close the quoting
    /// and start a new command inside the game container.
    #[test]
    fn backup_tar_args_keeps_a_hostile_world_out_of_the_script() {
        let hostile = "a'; rm -rf /; '";
        let a = super::backup_tar_args(
            "palworld",
            "palworld",
            "palworld",
            "/palworld/Pal/Saved",
            hostile,
            "/palworld/backups",
            "1737",
        );
        let script = &a[9];
        assert!(
            !script.contains("rm -rf"),
            "world name reached the script body: {script}"
        );
        assert!(
            a.contains(&hostile.to_string()),
            "world should be an argument"
        );
    }

    #[test]
    fn validate_world_rejects_what_tar_would_escape_with() {
        assert!(super::validate_world("CB8B6E").is_ok());
        // A quote is harmless once the value is an argument rather than script
        // text, so validation does not need to reject it. A path separator is
        // a different matter: the name is also a directory tar is told to read.
        assert!(super::validate_world("a'; id; '").is_ok());
        assert!(super::validate_world("a'; rm -rf /; '").is_err());
        assert!(super::validate_world("").is_err());
        assert!(super::validate_world("..").is_err());
        assert!(super::validate_world("../../etc").is_err());
        assert!(super::validate_world("a\\b").is_err());
        assert!(super::validate_world("a\nb").is_err());
    }

    #[test]
    fn prune_args_keeps_n_newest() {
        let a = super::prune_args("palworld", "palworld", "palworld", "/palworld/backups", 5);
        assert_eq!(
            &a[0..7],
            &["exec", "palworld", "-n", "palworld", "-c", "palworld", "--"]
        );
        let script = &a[9];
        assert!(script.contains("ls -1t \"$1\"/backup-*.tar.gz"));
        assert!(script.contains("tail -n +\"$2\""));
        assert!(script.contains("xargs -r rm -f"));
        assert_eq!(&a[10..], &["sh", "/palworld/backups", "6"]);
    }

    #[test]
    fn parse_world_plain_line() {
        let ini = "[/Script/Pal.PalGameLocalSettings]\nDedicatedServerName=CB8B6E\n";
        assert_eq!(
            super::parse_dedicated_server_name(ini).as_deref(),
            Some("CB8B6E")
        );
    }

    #[test]
    fn parse_world_option_settings_block() {
        let ini = "OptionSettings=(Difficulty=None,DedicatedServerName=\"CB8B6E\",PublicPort=8211)";
        assert_eq!(
            super::parse_dedicated_server_name(ini).as_deref(),
            Some("CB8B6E")
        );
    }

    #[test]
    fn parse_world_none_when_absent() {
        assert_eq!(
            super::parse_dedicated_server_name("[Settings]\nFoo=bar\n"),
            None
        );
        assert_eq!(
            super::parse_dedicated_server_name("DedicatedServerName=\n"),
            None
        );
    }

    #[test]
    fn backup_opts_disabled_by_default_is_noop_shape() {
        let opts = super::BackupOpts {
            enabled: false,
            world: String::new(),
            save_path: "/palworld/Pal/Saved".to_string(),
            backup_dir: "/palworld/backups".to_string(),
            keep: 5,
        };
        assert!(!opts.enabled);
        assert_eq!(opts.keep, 5);
    }
}
