use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::time::Duration;

use tokio::process::{Child, ChildStderr, ChildStdout};

/// How long a kill waits for a jailer still building its chroot to reach the
/// clone, so the firecracker it hands off to has a pid to be killed by.
const JAILER_SETUP_GRACE: Duration = Duration::from_secs(10);

/// The process a VM's lifetime is measured by.
///
/// Under `--new-pid-ns` that is not the process ctl spawned: the jailer clones
/// firecracker into the new namespace, writes its pid, and exits 0 at once.
/// Waiting on the jailer reported every jailed VM finished and clean the moment
/// it started, and a timeout or destroy killed a process already gone.
pub enum VmProcess {
    Direct(Child),
    Jailed(JailedVmm),
}

pub struct JailedVmm {
    jailer: Child,
    pid_file: PathBuf,
    vmm_pid: Option<i32>,
    vmm_status: Option<ExitStatus>,
}

impl VmProcess {
    pub fn jailed(jailer: Child, pid_file: PathBuf) -> Self {
        Self::Jailed(JailedVmm {
            jailer,
            pid_file,
            vmm_pid: None,
            vmm_status: None,
        })
    }

    fn spawned(&mut self) -> &mut Child {
        match self {
            Self::Direct(c) => c,
            Self::Jailed(j) => &mut j.jailer,
        }
    }

    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.spawned().stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.spawned().stderr.take()
    }

    /// Cancel-safe: a wait dropped part-way keeps what it learned, so a kill
    /// that wins the race against it still finds firecracker.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        match self {
            Self::Direct(c) => c.wait().await,
            Self::Jailed(j) => j.wait().await,
        }
    }

    /// Returns once the VMM is gone and reaped, so its files can be removed.
    pub async fn kill(&mut self) {
        match self {
            Self::Direct(c) => {
                let _ = c.kill().await;
            }
            Self::Jailed(j) => j.kill().await,
        }
    }
}

impl JailedVmm {
    async fn wait(&mut self) -> io::Result<ExitStatus> {
        let jailer = self.jailer.wait().await?;
        let pid = self.read_vmm_pid();
        if !jailer.success() {
            // A jailer that fails after its clone leaves firecracker running.
            if pid.is_some() {
                self.kill_vmm().await;
            }
            return Ok(jailer);
        }
        if pid.is_none() {
            return Err(io::Error::other(format!(
                "jailer exited cleanly without writing {}",
                self.pid_file.display()
            )));
        }
        self.wait_vmm().await
    }

    async fn kill(&mut self) {
        if tokio::time::timeout(JAILER_SETUP_GRACE, self.jailer.wait())
            .await
            .is_err()
        {
            let _ = self.jailer.kill().await;
        }
        if self.read_vmm_pid().is_some() {
            self.kill_vmm().await;
        }
    }

    fn read_vmm_pid(&mut self) -> Option<i32> {
        if self.vmm_pid.is_none() {
            self.vmm_pid = std::fs::read_to_string(&self.pid_file)
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .filter(|&pid: &i32| pid > 0);
        }
        self.vmm_pid
    }

    async fn kill_vmm(&mut self) {
        let Some(pid) = self.vmm_pid else { return };
        if self.vmm_status.is_some() {
            return;
        }
        // Unreaped, the pid cannot have been recycled. SIGKILL because the
        // VMM is init of its namespace, and init takes from an ancestor only
        // the signals it has a handler for, or SIGKILL.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        if let Err(e) = self.wait_vmm().await {
            tracing::warn!("firecracker pid {pid} not reaped after SIGKILL: {e}");
        }
    }

    async fn wait_vmm(&mut self) -> io::Result<ExitStatus> {
        if let Some(status) = self.vmm_status {
            return Ok(status);
        }
        let pid = self
            .vmm_pid
            .ok_or_else(|| io::Error::other("no firecracker pid"))?;
        let status = wait_reparented(pid).await?;
        self.vmm_status = Some(status);
        Ok(status)
    }
}

/// Make the jailer's orphaned firecracker a child of this process, so its exit
/// status can be reaped here rather than by whatever init the pod has.
#[cfg(target_os = "linux")]
pub fn become_subreaper() -> io::Result<()> {
    if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn become_subreaper() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "child subreaper is Linux-only",
    ))
}

#[cfg(target_os = "linux")]
fn try_reap(pid: i32) -> io::Result<Option<ExitStatus>> {
    use std::os::unix::process::ExitStatusExt;
    loop {
        let mut status = 0;
        match unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) } {
            0 => return Ok(None),
            r if r == pid => return Ok(Some(ExitStatus::from_raw(status))),
            _ => {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn pidfd_open(pid: i32) -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) })
}

#[cfg(target_os = "linux")]
async fn wait_reparented(pid: i32) -> io::Result<ExitStatus> {
    // Kernels without pidfd_open fall back to polling.
    let pidfd = pidfd_open(pid)
        .ok()
        // SAFETY: the OwnedFd is a valid descriptor, and AsyncFd holds it until dropped.
        .and_then(|fd| unsafe { tokio::io::unix::AsyncFd::register(fd) }.ok());
    loop {
        if let Some(status) = try_reap(pid)? {
            return Ok(status);
        }
        match &pidfd {
            Some(fd) => fd.readable().await?.clear_ready(),
            None => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

#[cfg(not(target_os = "linux"))]
async fn wait_reparented(_pid: i32) -> io::Result<ExitStatus> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "jailed VMs are Linux-only",
    ))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::time::Instant;

    /// Stands in for `jailer --new-pid-ns`: puts the "VMM" in the background,
    /// writes its pid where the jailer would, and exits 0 straight away.
    fn fake_jailer(dir: &std::path::Path, vmm: &str) -> VmProcess {
        become_subreaper().expect("subreaper");
        let pid_file = dir.join("firecracker.pid");
        let script = format!(
            "{vmm} & echo $! > {pf}.tmp && mv {pf}.tmp {pf}",
            pf = pid_file.display()
        );
        let child = tokio::process::Command::new("sh")
            .args(["-c", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn fake jailer");
        VmProcess::jailed(child, pid_file)
    }

    fn alive(pid: i32) -> bool {
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[tokio::test]
    async fn the_vmm_exit_status_is_reported_not_the_jailers() {
        let dir = tempfile::tempdir().unwrap();
        let mut vm = fake_jailer(dir.path(), "sh -c 'echo out; sleep 0.3; exit 7'");
        let stdout = vm.take_stdout();
        let started = Instant::now();
        let status = vm.wait().await.expect("wait");
        assert_eq!(status.code(), Some(7));
        assert!(started.elapsed() >= Duration::from_millis(300));
        let out = crate::read_child_pipe(stdout).await;
        assert_eq!(out.trim(), "out");
    }

    #[tokio::test]
    async fn kill_reaches_the_vmm_and_returns_once_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let mut vm = fake_jailer(dir.path(), "exec sleep 30");
        let waited = tokio::time::timeout(Duration::from_millis(500), vm.wait()).await;
        assert!(waited.is_err(), "wait returned while the VMM was running");
        let VmProcess::Jailed(j) = &vm else {
            unreachable!()
        };
        let pid = j.vmm_pid.expect("pid read once the jailer exited");
        assert!(alive(pid));
        vm.kill().await;
        assert!(!alive(pid), "VMM survived the kill");
        let status = vm.wait().await.expect("status after kill");
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&status),
            Some(libc::SIGKILL)
        );
    }

    #[tokio::test]
    async fn a_jailer_exiting_without_a_pid_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let child = tokio::process::Command::new("true").spawn().unwrap();
        let mut vm = VmProcess::jailed(child, dir.path().join("firecracker.pid"));
        assert!(vm.wait().await.is_err());
    }

    #[tokio::test]
    async fn a_failing_jailer_reports_its_own_status() {
        let dir = tempfile::tempdir().unwrap();
        let child = tokio::process::Command::new("sh")
            .args(["-c", "exit 3"])
            .spawn()
            .unwrap();
        let mut vm = VmProcess::jailed(child, dir.path().join("firecracker.pid"));
        assert_eq!(vm.wait().await.unwrap().code(), Some(3));
    }
}
