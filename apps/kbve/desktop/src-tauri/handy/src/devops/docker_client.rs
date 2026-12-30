//! The only place that runs docker for its answer. Every call has a time limit and is killed past
//! it, and while Docker is silent new calls fail at once. Only clients are ever killed.

use super::tmux_client::{lock, timed, Miss};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How long one call may wait for Docker.
const LIMIT: Duration = Duration::from_secs(5);
/// How long Docker is left alone after a call it did not answer.
const WAIT: Duration = Duration::from_secs(30);
/// What `docker stop` gives a container before it kills it.
const STOP_GRACE: Duration = Duration::from_secs(10);
const PULL_LIMIT: Duration = Duration::from_secs(600);
/// What creating and starting a container may take on a loaded machine.
const RUN_LIMIT: Duration = Duration::from_secs(120);

struct Client {
    docker: PathBuf,
    limit: Duration,
    wait: Duration,
    run_limit: Duration,
    /// Set from the first unanswered call until one is answered.
    retry_at: Mutex<Option<Instant>>,
    listing: Mutex<()>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum NoAnswer {
    Silent,
    NotInstalled,
    NotRun(String),
}

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoAnswer::Silent => write!(f, "Docker is not answering"),
            NoAnswer::NotInstalled => write!(f, "docker is not installed"),
            NoAnswer::NotRun(e) => write!(f, "docker did not run: {e}"),
        }
    }
}

impl From<NoAnswer> for String {
    fn from(e: NoAnswer) -> Self {
        e.to_string()
    }
}

impl Client {
    fn new(docker: PathBuf, limit: Duration, wait: Duration) -> Self {
        Client {
            docker,
            limit,
            wait,
            run_limit: RUN_LIMIT,
            retry_at: Mutex::default(),
            listing: Mutex::default(),
        }
    }

    /// While Docker is silent, lets one call start per wait.
    fn admit(&self) -> Result<(), NoAnswer> {
        let mut retry_at = lock(&self.retry_at);
        if let Some(at) = *retry_at {
            if Instant::now() < at {
                return Err(NoAnswer::Silent);
            }
            *retry_at = Some(Instant::now() + self.limit + self.wait);
        }
        Ok(())
    }

    fn run<S: AsRef<OsStr>>(&self, args: &[S], more: Duration) -> Result<Output, NoAnswer> {
        let what = args.first().map(|a| a.as_ref().to_string_lossy());
        let what = what.as_deref().unwrap_or_default();
        // A second listing waits for the first, and starts nothing when that one got no answer.
        let _one = (what == "ps").then(|| lock(&self.listing));
        self.admit()?;
        self.ask(args, self.limit + more)
    }

    fn ask<S: AsRef<OsStr>>(&self, args: &[S], limit: Duration) -> Result<Output, NoAnswer> {
        match timed(Command::new(&self.docker).args(args), limit) {
            Ok(out) => {
                *lock(&self.retry_at) = None;
                Ok(out)
            }
            Err(Miss::Silent) => {
                let before = lock(&self.retry_at).replace(Instant::now() + self.wait);
                if before.is_none() {
                    let secs = limit.as_secs();
                    let what = args.first().map(|a| a.as_ref().to_string_lossy());
                    let what = what.unwrap_or_default();
                    log::warn!("docker {what} got no answer in {secs} s; Docker is not answering");
                }
                Err(NoAnswer::Silent)
            }
            Err(Miss::NotRun(e)) if e.kind() == ErrorKind::NotFound => Err(NoAnswer::NotInstalled),
            Err(Miss::NotRun(e)) => Err(NoAnswer::NotRun(e.to_string())),
        }
    }
}

static CLIENT: LazyLock<Arc<Client>> = LazyLock::new(|| {
    #[cfg(not(test))]
    let docker = "docker".into();
    #[cfg(test)]
    let docker = super::tmux_client::stand_in::PLAYER.into();
    Arc::new(Client::new(docker, LIMIT, WAIT))
});

fn client() -> Arc<Client> {
    #[cfg(test)]
    if let Some(c) = stand_in::current() {
        return c;
    }
    CLIENT.clone()
}

/// One docker command. `Err` means there is no answer to go by; what Docker refuses is an `Ok`
/// whose status failed.
pub(crate) fn run<S: AsRef<OsStr>>(args: &[S]) -> Result<Output, NoAnswer> {
    client().run(args, Duration::ZERO)
}

/// Whether a docker command was answered and succeeded.
pub(crate) fn succeeds<S: AsRef<OsStr>>(args: &[S]) -> bool {
    run(args).is_ok_and(|o| o.status.success())
}

pub(crate) fn stop(container: &str) -> Result<Output, NoAnswer> {
    client().run(&["stop", container], STOP_GRACE)
}

/// `docker run`. Docker may still carry out one that got no answer: [`look`] afterwards.
pub(crate) fn start<S: AsRef<OsStr>>(args: &[S]) -> Result<Output, NoAnswer> {
    let client = client();
    client.run(args, client.run_limit)
}

/// One command that is run even while Docker is left alone.
pub(crate) fn look<S: AsRef<OsStr>>(args: &[S]) -> Result<Output, NoAnswer> {
    let client = client();
    client.ask(args, client.limit)
}

/// Pulls `image` if Docker says it is missing, so that `docker run` need not wait for the network.
pub(crate) fn fetch(image: &str) -> Result<(), String> {
    let seen = run(&["image", "inspect", image])?;
    if seen.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&seen.stderr);
    if !why.contains("No such image") {
        return Err(format!("docker could not look for {image}: {}", why.trim()));
    }
    let out = client().run(&["pull", image], PULL_LIMIT)?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(format!("docker could not pull {image}: {}", why.trim()))
}

/// A docker played by a shell script, for the calling thread only. Every other thread of a test
/// has one that refuses everything, so no test asks the real one.
#[cfg(test)]
pub(crate) mod stand_in {
    use super::super::tmux_client::stand_in::PLAYER;
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static CURRENT: RefCell<Option<Arc<Client>>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<Arc<Client>> {
        CURRENT.with(|c| c.borrow().clone())
    }

    pub(crate) struct Docker {
        dir: tempfile::TempDir,
    }

    impl Docker {
        pub(crate) fn new(plays: &str) -> Self {
            Self::with(plays, Duration::from_secs(3), WAIT)
        }

        pub(super) fn with(plays: &str, limit: Duration, wait: Duration) -> Self {
            let me = Docker {
                dir: tempfile::tempdir().unwrap(),
            };
            let docker = me.dir.path().join("docker");
            std::os::unix::fs::symlink(PLAYER, &docker).unwrap();
            me.plays(plays);
            let mut client = Client::new(docker, limit, wait);
            client.run_limit = limit;
            let client = Arc::new(client);
            CURRENT.with(|c| *c.borrow_mut() = Some(client));
            me
        }

        pub(crate) fn plays(&self, body: &str) {
            let log = self.dir.path().join("calls");
            let part = self.dir.path().join("part");
            let script = format!("echo \"$$ $*\" >> '{}'\n{body}\n", log.display());
            std::fs::write(&part, script).unwrap();
            std::fs::rename(part, self.dir.path().join("docker.play")).unwrap();
        }

        pub(crate) fn uninstall(&self) {
            std::fs::remove_file(self.dir.path().join("docker")).unwrap();
        }

        /// Puts a file there that cannot be run.
        pub(crate) fn forbid(&self) {
            self.uninstall();
            std::fs::write(self.dir.path().join("docker"), "").unwrap();
        }

        /// Each run so far: its pid, then its arguments.
        pub(crate) fn calls(&self) -> Vec<String> {
            let text = std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default();
            text.lines().map(str::to_string).collect()
        }

        /// The runs so far that have not ended.
        pub(crate) fn alive(&self) -> usize {
            let calls = self.calls();
            let pids = calls.iter().filter_map(|c| c.split(' ').next());
            pids.filter(|pid| {
                let ps = Command::new("/bin/ps").args(["-p", pid]).output();
                ps.is_ok_and(|o| o.status.success())
            })
            .count()
        }
    }

    impl Drop for Docker {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::NEVER;
    use super::stand_in::Docker;
    use super::*;

    const ENOUGH: Duration = Duration::from_secs(3);
    const SHORT: Duration = Duration::from_millis(500);

    #[test]
    fn a_call_past_its_limit_is_killed_and_the_next_ones_start_nothing() {
        let docker = Docker::new(NEVER);
        let started = Instant::now();
        for _ in 0..20 {
            assert_eq!(run(&["info"]).unwrap_err(), NoAnswer::Silent);
        }
        assert!(started.elapsed() < ENOUGH * 3);
        assert_eq!((docker.calls().len(), docker.alive()), (1, 0));
    }

    #[test]
    fn docker_is_asked_again_after_the_wait_and_then_at_once() {
        let docker = Docker::with(NEVER, ENOUGH, SHORT);
        assert!(run(&["one"]).is_err());
        docker.plays("echo hi");
        assert!(run(&["held"]).is_err());
        std::thread::sleep(SHORT);
        assert!(run(&["two"]).is_ok() && run(&["three"]).is_ok());
        assert_eq!(docker.calls().len(), 3, "{:?}", docker.calls());
    }

    #[test]
    fn a_listing_does_not_start_while_another_waits() {
        let docker = Docker::new(NEVER);
        let shared = client();
        std::thread::scope(|s| {
            for _ in 0..20 {
                s.spawn(|| assert!(shared.run(&["ps", "-a"], Duration::ZERO).is_err()));
            }
        });
        assert_eq!((docker.calls().len(), docker.alive()), (1, 0));
    }

    #[test]
    fn a_refusal_is_an_answer() {
        let _docker = Docker::new("echo no >&2; exit 1");
        assert!(!run(&["info"]).unwrap().status.success());
        assert!(!succeeds(&["info"]));
        assert!(client().retry_at.lock().unwrap().is_none());
    }

    #[test]
    fn a_start_gets_longer_and_a_look_does_not_wait() {
        let docker = Docker::with("sleep 1; echo id", SHORT, WAIT);
        assert!(run(&["info"]).is_err());
        assert_eq!(start(&["run"]).unwrap_err(), NoAnswer::Silent);
        assert!(look(&["info"]).is_err());
        assert_eq!(docker.calls().len(), 2, "{:?}", docker.calls());
        let mut client = Client::new(client().docker.clone(), SHORT, WAIT);
        client.run_limit = ENOUGH;
        assert!(client.run(&["run"], client.run_limit).is_ok());
    }

    #[test]
    fn an_image_is_pulled_only_when_it_is_missing() {
        let docker = Docker::new("");
        assert_eq!(fetch("alpine"), Ok(()));
        assert_eq!(docker.calls().len(), 1);
        docker.plays("[ \"$1\" = pull ] || { echo 'Error: No such image: alpine' >&2; exit 1; }");
        assert_eq!(fetch("alpine"), Ok(()));
        assert!(docker.calls()[2].ends_with("pull alpine"));
        docker.plays("[ \"$1\" = pull ] || { echo 'server is busy' >&2; exit 1; }");
        assert!(fetch("alpine").unwrap_err().contains("server is busy"));
        assert_eq!(docker.calls().len(), 4, "{:?}", docker.calls());
    }
}
