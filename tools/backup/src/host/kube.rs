//! kubectl, with the credentials the environment's KUBECONFIG names.

use anyhow::{Context, Result, bail};
use base64::Engine;
use std::io::Read;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub struct Pod {
    pub name: String,
    pub image: Option<String>,
}

/// Kills `pid` when the reader it hands out goes quiet, or when it runs too long.
pub struct Watchdog {
    last: Arc<AtomicU64>,
    ended: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    fired: Arc<OnceLock<String>>,
    start: Instant,
    thread: Option<thread::JoinHandle<()>>,
}

pub struct Progress<R> {
    inner: R,
    last: Arc<AtomicU64>,
    ended: Arc<AtomicBool>,
    start: Instant,
}

impl<R: Read> Read for Progress<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.last
            .store(self.start.elapsed().as_secs(), Ordering::Relaxed);
        if n == 0 && !buf.is_empty() {
            self.ended.store(true, Ordering::Relaxed);
        }
        Ok(n)
    }
}

impl Watchdog {
    pub fn start(pid: u32, quiet: Duration, total: Option<Duration>) -> Self {
        let (last, done, fired) = (
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(OnceLock::new()),
        );
        let start = Instant::now();
        let (l, d, f) = (last.clone(), done.clone(), fired.clone());
        let thread = thread::spawn(move || {
            while !d.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(500));
                let silent = start
                    .elapsed()
                    .as_secs()
                    .saturating_sub(l.load(Ordering::Relaxed));
                let why = if silent > quiet.as_secs() {
                    format!("sent nothing for {}s", quiet.as_secs())
                } else if let Some(t) = total.filter(|t| start.elapsed() > *t) {
                    format!("was not done after {}s", t.as_secs())
                } else {
                    continue;
                };
                let _ = f.set(why);
                kill(pid);
                return;
            }
        });
        Self {
            last,
            ended: Arc::default(),
            done,
            fired,
            start,
            thread: Some(thread),
        }
    }

    pub fn reader<R: Read>(&self, inner: R) -> Progress<R> {
        Progress {
            inner,
            last: self.last.clone(),
            ended: self.ended.clone(),
            start: self.start,
        }
    }

    /// Whether the reader it handed out reached the end of the stream.
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// Why it had to kill, if it did.
    pub fn stop(mut self) -> Option<String> {
        self.done.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.fired.get().cloned()
    }
}

#[cfg(unix)]
fn kill(pid: u32) {
    // SAFETY: kill(2) with a pid this process spawned and has not reaped.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
}

#[cfg(windows)]
fn kill(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .output();
}

pub fn kubectl_command() -> Command {
    Command::new(std::env::var("KUBECTL").unwrap_or_else(|_| "kubectl".into()))
}

/// Runs `cmd`, killing it past `timeout`.
pub fn run(mut cmd: Command, timeout: Duration) -> Result<Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start kubectl")?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("timed out after {}s", timeout.as_secs());
        }
        thread::sleep(Duration::from_millis(100));
    };
    Ok(Output {
        status,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

pub fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    })
}

/// How long a kubectl whose stream ended, and then its stderr, get to finish.
const GRACE: Duration = Duration::from_secs(5);

fn within(limit: Duration, mut done: impl FnMut() -> Result<bool>) -> Result<bool> {
    let deadline = Instant::now() + limit;
    while !done()? {
        if Instant::now() >= deadline {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

/// How a streaming kubectl finished.
pub struct Finish {
    pub status: ExitStatus,
    /// The status is this program's doing, not the container's.
    stopped: bool,
    pub stderr: String,
}

impl std::fmt::Display for Finish {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.stopped {
            write!(f, "stopped by backup: {}", self.stderr)
        } else {
            write!(f, "{}: {}", self.status, self.stderr)
        }
    }
}

/// Waits for `child` once its stream was read, or stops it when the read `failed`. A failure
/// before the stream `ended` closed kubectl's stdout, so even its own exit says nothing of tar.
pub fn finish(
    child: &mut Child,
    stderr: thread::JoinHandle<Vec<u8>>,
    failed: bool,
    ended: bool,
) -> Result<Finish> {
    let stopped = failed && !(ended && within(GRACE, || Ok(child.try_wait()?.is_some()))?);
    if stopped {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let stderr = if within(GRACE, || Ok(stderr.is_finished()))? {
        stderr.join().unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(Finish {
        status,
        stopped,
        stderr: String::from_utf8_lossy(&stderr).trim().to_owned(),
    })
}

fn ok(out: Output) -> Result<String> {
    if !out.status.success() {
        bail!(
            "{}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn client_version() -> Result<String> {
    let mut cmd = kubectl_command();
    cmd.args(["version", "--client", "-o", "json"]);
    let v: serde_json::Value = serde_json::from_str(&ok(run(cmd, Duration::from_secs(20))?)?)?;
    Ok(format!(
        "kubectl {}",
        v["clientVersion"]["gitVersion"]
            .as_str()
            .unwrap_or("unknown")
    ))
}

/// The pod `name`, asked for by name because the account may not list pods.
pub fn get_pod(namespace: &str, name: &str, selector: &str, container: &str) -> Result<Pod> {
    let mut cmd = kubectl_command();
    cmd.args(["get", "pod", name, "-n", namespace, "-o", "json"]);
    let pod = serde_json::from_str(&ok(run(cmd, Duration::from_secs(30))?)?)?;
    usable(&pod, name, selector, container)
}

/// `selector` is `key=value` terms joined by commas.
fn usable(pod: &serde_json::Value, name: &str, selector: &str, container: &str) -> Result<Pod> {
    if pod["status"]["phase"] != "Running" || !pod["metadata"]["deletionTimestamp"].is_null() {
        bail!("pod {name} is not running");
    }
    for term in selector.split(',') {
        let (k, v) = term
            .split_once('=')
            .with_context(|| format!("selector {selector} is not key=value"))?;
        if pod["metadata"]["labels"][k] != v {
            bail!("pod {name} is not {term}");
        }
    }
    let containers = pod["spec"]["containers"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let Some(c) = containers.iter().find(|c| c["name"] == container) else {
        bail!("pod {name} has no container {container}");
    };
    Ok(Pod {
        name: name.to_owned(),
        image: c["image"].as_str().map(str::to_owned),
    })
}

/// When the kubeconfig's token expires, in Unix seconds; `None` when it never does.
pub fn credential_expiry() -> Result<Option<i64>> {
    let mut cmd = kubectl_command();
    cmd.args(["config", "view", "--raw", "--minify"]);
    cmd.args(["-o", "jsonpath={.users[0].user.token}"]);
    token_expiry(&ok(run(cmd, Duration::from_secs(20))?)?)
}

/// The errors never quote the token.
fn token_expiry(token: &str) -> Result<Option<i64>> {
    let claims = token
        .trim()
        .split('.')
        .nth(1)
        .and_then(|p| {
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(p)
                .ok()
        })
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .context("the kubeconfig's token is not a JWT")?;
    match &claims["exp"] {
        serde_json::Value::Null => Ok(None),
        exp => Ok(Some(exp.as_i64().context("the token's exp is not a time")?)),
    }
}

fn exec(namespace: &str, pod: &str, container: &str, argv: &[String]) -> Command {
    let mut cmd = kubectl_command();
    cmd.args(["exec", "-n", namespace, pod, "-c", container, "--"])
        .args(argv);
    cmd
}

/// Runs `argv` in the container; its output on failure.
pub fn exec_wait(
    namespace: &str,
    pod: &str,
    container: &str,
    argv: &[String],
    timeout: Duration,
) -> Result<String> {
    ok(run(exec(namespace, pod, container, argv), timeout)?)
}

/// Starts `argv` in the container with its stdout piped back.
pub fn exec_stream(namespace: &str, pod: &str, container: &str, argv: &[String]) -> Result<Child> {
    exec(namespace, pod, container, argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start kubectl exec")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pod_is_used_only_when_it_runs_and_is_the_rows() {
        let pod = |phase: &str| {
            serde_json::json!({
                "metadata": {"labels": {"app": "backup-reader-beta"}},
                "status": {"phase": phase},
                "spec": {"containers": [{"name": "reader", "image": "python:3"}]},
            })
        };
        let get = |phase, selector, container| {
            usable(&pod(phase), "p-0", selector, container)
                .map(|p| p.name)
                .map_err(|e| e.to_string())
        };
        let app = "app=backup-reader-beta";
        assert_eq!(get("Running", app, "reader").unwrap(), "p-0");
        assert!(get("Pending", app, "reader").is_err());
        assert!(get("Running", "app=other", "reader").is_err());
        assert!(get("Running", app, "other").is_err());
        assert!(get("Running", "app", "reader").is_err());
    }

    #[test]
    fn a_tokens_expiry_is_read_from_its_claims() {
        let jwt = |claims: &str| {
            let b = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims);
            format!("e30.{b}.c2ln\n")
        };
        assert_eq!(
            token_expiry(&jwt(r#"{"exp":1805000000}"#)).unwrap(),
            Some(1_805_000_000)
        );
        assert_eq!(token_expiry(&jwt(r#"{"iss":"x"}"#)).unwrap(), None);
        let e = token_expiry("not-a-jwt").unwrap_err().to_string();
        assert!(!e.contains("not-a-jwt"), "{e}");
    }

    fn shell(script: &str) -> Command {
        let mut c;
        if cfg!(windows) {
            c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", script]);
        } else {
            c = Command::new("sh");
            c.args(["-c", script]);
        }
        c
    }

    #[test]
    fn a_silent_stream_is_killed() {
        // `exec`, so sh becomes sleep: killing a sh that forked sleep would
        // leave sleep holding the pipe open for the full 30 seconds.
        let script = if cfg!(windows) {
            "Start-Sleep 30"
        } else {
            "exec sleep 30"
        };
        let mut child = shell(script).stdout(Stdio::piped()).spawn().unwrap();
        let watch = Watchdog::start(child.id(), Duration::from_secs(1), None);
        let mut out = Vec::new();
        let started = Instant::now();
        let _ = watch
            .reader(child.stdout.take().unwrap())
            .read_to_end(&mut out);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!child.wait().unwrap().success());
        assert_eq!(watch.stop().unwrap(), "sent nothing for 1s");
    }

    #[test]
    fn a_kubectl_that_outlives_its_stream_is_stopped_and_said_to_be() {
        let script = if cfg!(windows) {
            "Start-Sleep 60"
        } else {
            "exec sleep 60"
        };
        for ended in [false, true] {
            let mut child = shell(script).stderr(Stdio::piped()).spawn().unwrap();
            let stderr = drain(child.stderr.take());
            let started = Instant::now();
            let end = finish(&mut child, stderr, true, ended).unwrap();
            assert!(started.elapsed() < Duration::from_secs(30));
            assert_eq!(end.to_string(), "stopped by backup: ");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_stream_that_runs_too_long_is_killed_while_it_still_sends() {
        let mut child = shell("while :; do echo x; sleep 0.1; done")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let limit = Some(Duration::from_secs(1));
        let watch = Watchdog::start(child.id(), Duration::from_secs(20), limit);
        let mut out = Vec::new();
        let _ = watch
            .reader(child.stdout.take().unwrap())
            .read_to_end(&mut out);
        assert!(!child.wait().unwrap().success());
        assert_eq!(watch.stop().unwrap(), "was not done after 1s");
        assert!(!out.is_empty());
    }

    #[test]
    fn a_stream_that_ends_is_left_alone() {
        let mut child = shell("echo hi").stdout(Stdio::piped()).spawn().unwrap();
        let watch = Watchdog::start(child.id(), Duration::from_secs(5), None);
        let mut out = Vec::new();
        watch
            .reader(child.stdout.take().unwrap())
            .read_to_end(&mut out)
            .unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(watch.stop(), None);
        assert_eq!(out.trim_ascii_end(), b"hi");
    }
}
