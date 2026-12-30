//! The only place that runs tmux. Every client has a time limit and is killed past it, and
//! while the server is silent new clients are held back. Only clients are ever killed.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{mpsc, Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Custom socket name to avoid macOS /private/tmp permission issues
pub const SOCKET_NAME: &str = if cfg!(test) {
    "kbve-desktop-test"
} else {
    "handy"
};

/// Whether the moon task or cargo that started this app set `name`: `MOON_WORKSPACE_ROOT` sends
/// `moon run` to that task's checkout, and the other two override `rust-toolchain.toml`.
pub(crate) fn set_by_launcher(name: &str) -> bool {
    name.starts_with("MOON_") || ["RUSTUP_TOOLCHAIN", "CARGO"].contains(&name)
}

/// Keeps proto's notice to agents off stdout, where a script reads it as data. Claude Code also has
/// it from `.claude/settings.json`; Codex and Gemini read no such file.
const PROTO_REPORTER: &str = "PROTO_REPORTER=text";

/// How long one client may wait for the server.
pub(crate) const LIMIT: Duration = Duration::from_secs(5);
const FIRST_WAIT: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Health {
    /// Unanswered tries in a row, each one after the wait the last one set.
    misses: u32,
    retry_at: Option<Instant>,
    trying: bool,
}

const LSOF: &str = if cfg!(target_os = "macos") {
    "/usr/sbin/lsof"
} else {
    "/usr/bin/lsof"
};

struct Client {
    tmux: PathBuf,
    ps: PathBuf,
    lsof: PathBuf,
    /// `TMUX_TMPDIR`, under which tmux puts its sockets.
    tmpdir: Option<OsString>,
    limit: Duration,
    first_wait: Duration,
    health: Mutex<Health>,
    poll: Mutex<()>,
}

pub(super) enum Miss {
    Silent,
    NotRun(std::io::Error),
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn silent() -> String {
    "the session server is not answering; its sessions are not known to be gone".to_string()
}

fn drain(
    pipe: Option<impl Read + Send + 'static>,
    first: bool,
    to: mpsc::Sender<(bool, Vec<u8>)>,
) -> std::io::Result<()> {
    let read = move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        let _ = to.send((first, buf));
    };
    std::thread::Builder::new().spawn(read).map(|_| ())
}

/// A client that does not outlive its use, however that ends.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts one process at a time. macOS marks a new pipe close-on-exec only after making it, so a
/// tmux server started in between would hold the pipe open for as long as it runs.
fn alone<T>(spawn: impl FnOnce() -> T) -> T {
    static STARTING: Mutex<()> = Mutex::new(());
    let _one = lock(&STARTING);
    spawn()
}

/// Runs `cmd` to its end, or kills it once `limit` has passed.
pub(super) fn timed(cmd: &mut Command, limit: Duration) -> Result<Output, Miss> {
    let deadline = Instant::now() + limit;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = alone(|| cmd.spawn()).map_err(Miss::NotRun)?;
    collect(&mut Running(child).0, deadline)
        .map_err(Miss::NotRun)?
        .ok_or(Miss::Silent)
}

fn collect(child: &mut Child, deadline: Instant) -> std::io::Result<Option<Output>> {
    let (tx, rx) = mpsc::channel();
    drain(child.stdout.take(), true, tx.clone())?;
    drain(child.stderr.take(), false, tx)?;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    for _ in 0..2 {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok((true, buf)) => stdout = buf,
            Ok((false, buf)) => stderr = buf,
            Err(_) => return Ok(None),
        }
    }
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(Output {
                status,
                stdout,
                stderr,
            }));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The folder tmux keeps its socket folders in, resolved as tmux does.
fn socket_root(tmpdir: Option<&OsStr>) -> Option<PathBuf> {
    let set = tmpdir.filter(|d| !d.is_empty()).map(OsStr::to_owned);
    let mut roots = set.into_iter().chain(["/tmp".into()]);
    roots.find_map(|d| Path::new(&d).canonicalize().ok())
}

/// A tmux process of this user, server or client.
#[derive(Debug, PartialEq)]
struct Process<'a> {
    pid: &'a str,
    /// A detached server's parent is pid 1; a client's is what started it.
    detached: bool,
    uid: &'a str,
}

/// Whether `args`, the end of a `ps` line from the program's name on, are of a tmux run as
/// `tmux -N ...`, which never becomes a server. Only a first `-N` is surely the flag.
fn never_serves<'a>(mut args: impl Iterator<Item = &'a str>) -> bool {
    // Linux names the program `tmux: client`.
    if args.next() == Some("tmux:") {
        args.next();
    }
    args.nth(1) == Some("-N")
}

/// The tmux processes in `ps` output (pid, ppid, uid, state, program, arguments) that may be a
/// server. `None` when the output lacks this very process, so cannot be all of it.
fn processes(ps: &str) -> Option<Vec<Process<'_>>> {
    let me = std::process::id().to_string();
    let mut whole = false;
    let mut found = Vec::new();
    for line in ps.lines() {
        let mut words = line.split_whitespace();
        let mut next = || words.next();
        let (pid, ppid, uid, state, program) = (next()?, next()?, next()?, next()?, next()?);
        whole |= pid == me;
        let client = never_serves(std::iter::once(program).chain(words));
        if program.starts_with("tmux") && !state.starts_with('Z') && !client {
            let detached = ppid == "1";
            found.push(Process { pid, detached, uid });
        }
    }
    whole.then_some(found)
}

/// The paths `pid` has unix sockets bound to in `lsof -Fptn` output; `None` when it is not there.
fn bound<'a>(lsof: &'a str, pid: &str) -> Option<Vec<&'a str>> {
    let mut lines = lsof
        .lines()
        .skip_while(|l| l.strip_prefix('p') != Some(pid));
    lines.next()?;
    let mut unix = false;
    let mut paths = Vec::new();
    for line in lines.take_while(|l| !l.starts_with('p')) {
        match line.split_at_checked(1) {
            Some(("t", kind)) => unix = kind == "unix",
            Some(("n", name)) if unix && name.starts_with('/') => {
                // Linux adds ` type=STREAM (LISTEN)`.
                paths.push(name.split(" type=").next().unwrap_or(name));
            }
            _ => {}
        }
    }
    Some(paths)
}

/// Whether `lsof` shows for each of `all` that it does not serve our socket.
fn all_elsewhere(all: &[Process], lsof: &str, root: &Path) -> bool {
    all.iter().all(|p| {
        let ours = root.join(format!("tmux-{}", p.uid)).join(SOCKET_NAME);
        bound(lsof, p.pid).is_some_and(|paths| {
            let named = !paths.is_empty() || !p.detached;
            named && paths.iter().all(|at| Path::new(at) != ours)
        })
    })
}

/// Leave to start a client; dropping it, by a panic too, lets the next retry start.
struct Leave<'a> {
    client: &'a Client,
    retry: bool,
}

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        if self.retry {
            lock(&self.client.health).trying = false;
        }
    }
}

impl Client {
    fn new(bins: [PathBuf; 3], limit: Duration, first_wait: Duration) -> Self {
        let [tmux, ps, lsof] = bins;
        Client {
            tmux,
            ps,
            lsof,
            tmpdir: std::env::var_os("TMUX_TMPDIR"),
            limit,
            first_wait,
            health: Mutex::default(),
            poll: Mutex::default(),
        }
    }

    /// Lets a client start, or while the server is silent only one per wait.
    fn admit(&self) -> Result<Leave<'_>, String> {
        let mut h = lock(&self.health);
        let retry = h.retry_at.is_some();
        if let Some(at) = h.retry_at {
            if h.trying || Instant::now() < at {
                return Err(silent());
            }
            h.trying = true;
        }
        Ok(Leave {
            client: self,
            retry,
        })
    }

    fn missed(&self) -> String {
        let mut h = lock(&self.health);
        let now = Instant::now();
        if h.retry_at.is_none_or(|at| now >= at) {
            let wait = self.first_wait * 2u32.pow(h.misses.min(6));
            h.misses += 1;
            h.retry_at = Some(now + wait.min(LONGEST_WAIT));
        }
        silent()
    }

    fn ask<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Output, Miss> {
        let mut cmd = Command::new(&self.tmux);
        cmd.envs(self.tmpdir.iter().map(|d| ("TMUX_TMPDIR", d)));
        timed(cmd.args(["-L", SOCKET_NAME]).args(args), self.limit)
    }

    /// Whether it is proved that no server runs on our socket. A server too busy to accept, or
    /// whose socket file is gone, still has the socket bound, which only the kernel can tell.
    fn no_server_runs(&self) -> bool {
        // A client that ends between the two readings leaves nothing to go by the first time.
        (0..2).any(|_| self.none_bound().unwrap_or(false))
    }

    fn none_bound(&self) -> Option<bool> {
        let read = |cmd: &mut Command| timed(cmd, self.limit).ok();
        let columns = "pid=,ppid=,uid=,stat=,ucomm=,args=";
        let ps = read(Command::new(&self.ps).args(["-xo", columns, "-ww"]))?;
        let ps = String::from_utf8_lossy(ps.status.success().then_some(&ps.stdout)?);
        let all = processes(&ps)?;
        if all.is_empty() {
            return Some(true);
        }
        let pids: Vec<&str> = all.iter().map(|p| p.pid).collect();
        let lsof =
            read(Command::new(&self.lsof).args(["-nP", "-w", "-Fptn", "-p", &pids.join(",")]))?;
        let lsof = String::from_utf8_lossy(&lsof.stdout);
        Some(all_elsewhere(
            &all,
            &lsof,
            &socket_root(self.tmpdir.as_deref())?,
        ))
    }

    /// Whether a client that failed was refused by a live server, or by there being none.
    fn failure_is_an_answer(&self, listing: bool) -> bool {
        if !listing {
            match self.ask(&["list-sessions"]) {
                Ok(o) if o.status.success() => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        self.no_server_runs()
    }

    fn run<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Output, String> {
        let _leave = self.admit()?;
        match self.ask(args) {
            Ok(o) => {
                let listing = args.first().is_some_and(|a| a.as_ref() == "list-sessions");
                let answered = o.status.success()
                    || (o.status.code().is_some() && self.failure_is_an_answer(listing));
                if !answered {
                    return Err(self.missed());
                }
                let mut h = lock(&self.health);
                (h.misses, h.retry_at) = (0, None);
                Ok(o)
            }
            Err(Miss::Silent) => Err(self.missed()),
            Err(Miss::NotRun(e)) => Err(format!("Failed to run tmux: {e}")),
        }
    }

    fn new_session<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Output, String> {
        let live = self.run(&["list-sessions"])?.status.success();
        if live {
            self.forget_launcher_env()?;
        }
        let mut all: Vec<&OsStr> = live.then_some("-N".as_ref()).into_iter().collect();
        all.extend(["new-session", "-e", PROTO_REPORTER].map(OsStr::new));
        all.extend(args.iter().map(AsRef::as_ref));
        self.run(&all)
    }

    /// Unsets what the server got from what it was started under, which every new session would
    /// inherit.
    fn forget_launcher_env(&self) -> Result<(), String> {
        let env = self.run(&["show-environment", "-g"])?;
        let env = String::from_utf8_lossy(&env.stdout);
        let names = env.lines().filter_map(|l| Some(l.split_once('=')?.0));
        for name in names.filter(|n| set_by_launcher(n)) {
            let out = self.run(&["set-environment", "-g", "-u", name])?;
            if !out.status.success() {
                let why = String::from_utf8_lossy(&out.stderr);
                return Err(format!("tmux kept {name}: {why}"));
            }
        }
        Ok(())
    }
}

static CLIENT: LazyLock<Arc<Client>> = LazyLock::new(|| {
    #[cfg(not(test))]
    let bins = ["tmux".into(), "/bin/ps".into(), LSOF.into()];
    #[cfg(test)]
    let bins = [(); 3].map(|()| stand_in::PLAYER.into());
    Arc::new(Client::new(bins, LIMIT, FIRST_WAIT))
});

fn client() -> Arc<Client> {
    #[cfg(test)]
    if let Some(c) = stand_in::current() {
        return c;
    }
    CLIENT.clone()
}

/// One tmux command on our socket. `Err` means there is no answer to go by. An `Ok` whose status
/// failed is a live server's refusal, or no server at all; from `list-sessions` only the latter.
pub fn run<S: AsRef<OsStr>>(args: &[S]) -> Result<Output, String> {
    client().run(args)
}

/// [`run`], with what tmux refuses an error too.
pub(crate) fn run_ok<S: AsRef<OsStr>>(args: &[S]) -> Result<Output, String> {
    let out = run(args)?;
    if out.status.success() {
        return Ok(out);
    }
    Err(format!(
        "tmux error: {}",
        String::from_utf8_lossy(&out.stderr)
    ))
}

/// `new-session` with `args`. A client that cannot connect starts a second server in the place
/// of a live one and cuts off every session, so `-N` forbids that unless none runs.
pub fn new_session<S: AsRef<OsStr>>(args: &[S]) -> Result<Output, String> {
    client().new_session(args)
}

/// `Err` from the first command the server left unanswered until it answers one again.
pub(crate) fn answering() -> Result<(), String> {
    match lock(&client().health).retry_at {
        Some(_) => Err(silent()),
        None => Ok(()),
    }
}

/// Runs a poll of the sessions once the one before it has ended.
pub(crate) fn one_poll<T>(poll: impl FnOnce() -> T) -> T {
    let client = client();
    let _one = lock(&client.poll);
    poll()
}

/// `tmux -V`, which asks no server.
pub(crate) fn version() -> Option<String> {
    let client = client();
    let out = timed(Command::new(&client.tmux).arg("-V"), client.limit).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().nth(1).map(str::to_string)
}

/// Program and arguments of a client that stays attached to `session`. `attach-session` starts
/// a server too when it cannot connect, hence `-N`.
pub fn attach(session: &str) -> (String, Vec<String>) {
    let args = ["-N", "-L", SOCKET_NAME, "attach-session", "-t", session];
    ("tmux".into(), args.map(String::from).to_vec())
}

/// Becomes the tmux client `$@`, killed once stdin closes: the server never lets go of a control
/// client whose app died with output unread. A client that has exited is no longer the watcher's
/// parent, and its pid may be another process's by then. `cat` fails, rather than ends, once tmux has
/// made the stdin they share non-blocking.
const ENDS_WITH_STDIN: &str = r#"exec 3<&0
{ until cat; do sleep 2; done
mine=$(exec sh -c 'echo $PPID')
[ "$(ps -o ppid= -p "$mine")" -eq $$ ] && kill -9 $$; } <&3 >/dev/null 2>&1 &
exec "$@" 3<&-"#;

/// Starts a control-mode client, which ends with this process. Its caller ends it when it says
/// nothing within [`LIMIT`].
pub(crate) fn control(session: &str) -> std::io::Result<tokio::process::Child> {
    let client = client();
    let mut cmd = tokio::process::Command::new("/bin/sh");
    cmd.envs(client.tmpdir.iter().map(|d| ("TMUX_TMPDIR", d)));
    cmd.args(["-c", ENDS_WITH_STDIN, "sh"]).arg(&client.tmux);
    cmd.args(["-N", "-L", SOCKET_NAME, "-C"]);
    cmd.args(["attach-session", "-t", session]);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    alone(|| cmd.spawn())
}

/// A tmux played by a shell script, for the calling thread only. Every other thread of a test
/// has one without a server, so no test asks a real one through [`run`].
#[cfg(test)]
pub(crate) mod stand_in {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static CURRENT: RefCell<Option<Arc<Client>>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<Arc<Client>> {
        CURRENT.with(|c| c.borrow().clone())
    }

    pub(crate) const PLAYER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/devops/stand_in.sh");

    /// Long enough for a script to start on a loaded Mac.
    pub(super) const ENOUGH: Duration = Duration::from_secs(3);

    /// Answers nothing, as a server stuck in a system call.
    pub(crate) const NEVER: &str = "exec sleep 600";

    pub(crate) struct StandIn {
        dir: tempfile::TempDir,
    }

    impl StandIn {
        pub(crate) fn new(tmux: &str) -> Self {
            Self::with(tmux, ENOUGH, FIRST_WAIT)
        }

        /// For a tmux that answers, however loaded the Mac is.
        pub(crate) fn patient(tmux: &str) -> Self {
            Self::with(tmux, ENOUGH * 20, FIRST_WAIT)
        }

        /// For one that answers some calls and not others.
        pub(crate) fn fitful(tmux: &str) -> Self {
            Self::with(tmux, ENOUGH * 3, FIRST_WAIT)
        }

        pub(super) fn with(tmux: &str, limit: Duration, first_wait: Duration) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let me = StandIn { dir };
            let bins = ["tmux", "ps", "lsof"].map(|name| me.path(name));
            for bin in &bins {
                std::os::unix::fs::symlink(PLAYER, bin).unwrap();
            }
            me.plays(tmux);
            me.processes("", "exit 1");
            let client = Client::new(bins, limit, first_wait);
            CURRENT.with(|c| *c.borrow_mut() = Some(Arc::new(client)));
            me
        }

        /// Changes what tmux does from here on.
        pub(crate) fn plays(&self, tmux: &str) {
            let log = self.dir.path().join("calls");
            self.script(
                "tmux",
                &format!("echo \"$$ $*\" >> '{}'\n{tmux}", log.display()),
            );
        }

        /// What `ps` does beside listing this process, and what `lsof` does.
        pub(crate) fn processes(&self, ps: &str, lsof: &str) {
            self.script("ps", &format!("echo \"$PPID 9 501 S me\"\n{ps}"));
            self.script("lsof", lsof);
        }

        pub(super) fn script(&self, name: &str, body: &str) {
            let part = self.path("part");
            std::fs::write(&part, format!("{body}\n")).unwrap();
            std::fs::rename(part, self.path(&format!("{name}.play"))).unwrap();
        }

        fn path(&self, name: &str) -> PathBuf {
            Path::new(self.dir.path()).join(name)
        }

        /// Each run so far: its pid, then its arguments.
        pub(crate) fn calls(&self) -> Vec<String> {
            let text = std::fs::read_to_string(self.path("calls")).unwrap_or_default();
            text.lines().map(str::to_string).collect()
        }

        pub(crate) fn ran(&self, command: &str) -> bool {
            self.calls().iter().any(|c| c.contains(command))
        }

        /// The clients started so far that still run.
        pub(crate) fn alive(&self) -> usize {
            self.calls()
                .iter()
                .filter_map(|c| c.split(' ').next())
                .filter(|pid| {
                    let ps = Command::new("/bin/ps").args(["-p", pid]).output();
                    ps.is_ok_and(|o| o.status.success())
                })
                .count()
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = None);
        }
    }

    /// Fails a test that would otherwise pass without having run.
    pub(super) fn needs_tmux() {
        let found = timed(Command::new("tmux").arg("-V"), ENOUGH).is_ok();
        assert!(found, "this test needs tmux");
    }

    /// One that edits its line, as every shell handy types to does; Debian's `sh` does not.
    const SHELL: &str = if cfg!(target_os = "macos") {
        "/bin/sh"
    } else {
        "/bin/bash"
    };

    /// A real tmux server of a test's own, in its own folder, for the calling thread.
    pub(crate) struct Private {
        dir: tempfile::TempDir,
        client: Arc<Client>,
    }

    impl Private {
        /// Has the calling thread use the server another process keeps in `dir`.
        pub(crate) fn join(dir: &Path) {
            let bins = ["tmux".into(), "/bin/ps".into(), LSOF.into()];
            let mut client = Client::new(bins, ENOUGH * 20, FIRST_WAIT);
            client.tmpdir = Some(dir.into());
            CURRENT.with(|c| *c.borrow_mut() = Some(Arc::new(client)));
        }

        pub(crate) fn new() -> Self {
            needs_tmux();
            let dir = tempfile::tempdir().unwrap();
            let bins = ["tmux".into(), "/bin/ps".into(), LSOF.into()];
            // The first server after a build waits for macOS to scan the new test binary.
            let mut client = Client::new(bins, ENOUGH * 20, FIRST_WAIT);
            client.tmpdir = Some(dir.path().into());
            let client = Arc::new(client);
            let me = Private { dir, client };
            // A test that is killed drops nothing, so the server also ends itself.
            let ends = format!(
                "while kill -0 {}; do sleep 5; done 2>/dev/null; tmux kill-server",
                std::process::id()
            );
            for args in [
                &["-f", "/dev/null", "new-session", "-d", &ends][..],
                &["set-option", "-g", "default-shell", SHELL],
            ] {
                assert!(me.client.ask(args).is_ok_and(|o| o.status.success()));
            }
            CURRENT.with(|c| *c.borrow_mut() = Some(me.client.clone()));
            me
        }

        pub(crate) fn dir(&self) -> &Path {
            self.dir.path()
        }
    }

    impl Drop for Private {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = None);
            let _ = self.client.ask(&["kill-server"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stand_in::{needs_tmux, StandIn, ENOUGH, NEVER};
    use super::*;

    const SHORT: Duration = Duration::from_millis(500);

    #[test]
    fn a_test_without_a_stand_in_asks_no_real_tmux() {
        assert_eq!(client().tmux, Path::new(stand_in::PLAYER));
        assert!(run(&["list-sessions"]).is_ok_and(|o| !o.status.success()));
        assert!(answering().is_ok());
    }

    #[test]
    fn a_client_past_its_limit_is_killed() {
        let tmux = StandIn::new(NEVER);
        let started = Instant::now();
        assert!(run(&["list-sessions"]).is_err());
        assert!(started.elapsed() < ENOUGH * 3);
        assert_eq!(tmux.calls().len(), 1);
        assert_eq!(tmux.alive(), 0);
        assert!(answering().is_err());
    }

    #[test]
    fn a_silent_server_is_asked_less_and_less_until_it_answers() {
        let tmux = StandIn::with(NEVER, ENOUGH, SHORT);
        let misses = || lock(&client().health).misses;
        assert!(run(&["one"]).is_err());
        for _ in 0..50 {
            assert!(run(&["held"]).is_err());
        }
        assert!(!tmux.ran("held"), "{:?}", tmux.calls());
        std::thread::sleep(SHORT);
        assert!(run(&["two"]).is_err());
        assert_eq!((misses(), tmux.calls().len()), (2, 2));
        std::thread::sleep(SHORT);
        assert!(run(&["held"]).is_err(), "the second wait is longer");
        assert!(!tmux.ran("held"));
        tmux.plays("echo hi");
        std::thread::sleep(SHORT);
        assert!(run(&["three"]).is_ok());
        assert!(answering().is_ok());
        assert_eq!(misses(), 0);
    }

    #[test]
    fn polls_wait_for_each_other_and_only_the_first_starts_a_client() {
        let tmux = StandIn::new(NEVER);
        let shared = client();
        let refused = std::thread::scope(|s| {
            let polls: Vec<_> = (0..20)
                .map(|_| {
                    s.spawn(|| {
                        let _one = lock(&shared.poll);
                        shared.run(&["list-sessions"]).is_err()
                    })
                })
                .collect();
            polls.into_iter().filter_map(|p| p.join().ok()).all(|e| e)
        });
        assert!(refused);
        assert_eq!(tmux.calls().len(), 1);
        assert_eq!(tmux.alive(), 0);
    }

    const REFUSED: &str = "echo 'no server running on /tmp/x' >&2; exit 1";
    const NO_FILE: &str =
        "echo 'error connecting to /tmp/x (No such file or directory)' >&2; exit 1";

    /// `lsof` output of pid 7 bound to `socket` under this machine's tmux folder.
    fn serves(socket: &str) -> String {
        let root = socket_root(client().tmpdir.as_deref()).unwrap();
        format!(
            "echo p7; echo f3; echo tunix; echo n{}/tmux-501/{socket}",
            root.display()
        )
    }

    #[test]
    fn a_failure_is_no_server_only_when_that_is_proved() {
        let (ours, other) = (serves(SOCKET_NAME), serves("default"));
        let server = "echo '7 1 501 Ss tmux'";
        let cases = [
            ("refused, none runs", REFUSED, "", "exit 1", true),
            ("refused, one runs", REFUSED, server, ours.as_str(), false),
            ("no socket file, none runs", NO_FILE, "", "exit 1", true),
            ("no socket file, one runs", NO_FILE, server, &ours, false),
            ("another server only", NO_FILE, server, &other, true),
            (
                "unknown wording, none runs",
                "echo odd >&2; exit 1",
                "",
                "exit 1",
                true,
            ),
            (
                "unknown wording, one runs",
                "echo odd >&2; exit 1",
                server,
                &ours,
                false,
            ),
            ("no wording, one runs", "exit 1", server, &ours, false),
            ("killed by a signal", "kill -9 $$", "", "exit 1", false),
            ("ps fails", REFUSED, "exit 1", "exit 1", false),
            ("ps hangs", REFUSED, NEVER, "exit 1", false),
            ("lsof fails", REFUSED, server, "exit 1", false),
        ];
        for (what, tmux, ps, lsof, none) in cases {
            let played = StandIn::new(tmux);
            played.processes(ps, lsof);
            let listed = run(&["list-sessions"]);
            assert_eq!(listed.is_ok(), none, "{what}: {listed:?}");
            assert_eq!(new_session(&["-d"]).is_ok(), none, "{what}");
            assert_eq!(played.ran("new-session"), none, "{what}");
            assert_eq!(answering().is_ok(), none, "{what}");
        }
        let cut = StandIn::new(REFUSED);
        cut.script("ps", "true");
        assert!(run(&["list-sessions"]).is_err(), "ps listed nothing at all");
    }

    #[test]
    fn a_live_server_may_refuse_and_is_never_replaced() {
        let tmux = StandIn::new("case \"$*\" in *list-sessions*) ;; *) exit 1;; esac");
        assert!(run(&["kill-session"]).is_ok_and(|o| !o.status.success()));
        assert!(new_session(&["-d"]).is_ok_and(|o| !o.status.success()));
        assert!(tmux.ran("-N new-session"));
        assert!(attach("x").1.contains(&"-N".to_string()));
    }

    #[test]
    fn every_new_session_keeps_the_proto_notice_off_stdout() {
        for (server, listed) in [("runs", "exit 0"), ("is yet to start", REFUSED)] {
            let tmux = StandIn::new(&format!("case \"$*\" in *list-sessions*) {listed};; esac"));
            tmux.processes("", "exit 1");
            assert!(new_session(&["-d"]).is_ok_and(|o| o.status.success()));
            let set = format!("new-session -e {PROTO_REPORTER} -d");
            assert!(tmux.ran(&set), "a server {server}: {:?}", tmux.calls());
        }
    }

    #[test]
    fn a_server_is_told_by_the_socket_it_has_bound() {
        let me = std::process::id();
        let ps = format!("{me} 1 501 S me\n 7 1 501 Ss tmux: server\n8 1 501 Z tmux\n9 7 501 S vi");
        let found = processes(&ps).unwrap();
        let (pid, uid, detached) = ("7", "501", true);
        assert_eq!(found, [Process { pid, detached, uid }]);
        assert_eq!(processes("7 1 501 Ss tmux"), None);

        let served_by = |program: &str| {
            let ps = format!("{me} 1 501 S me me\n7 1 501 S {program}");
            processes(&ps).unwrap().len() == 1
        };
        let monitor = "tmux -N -L handy -C attach-session -t __handy_monitor";
        for name in ["tmux", "tmux: client"] {
            assert!(!served_by(&format!("{name} {monitor}")), "{name}");
        }
        for args in [
            "tmux -L handy new-session -d -s __handy_monitor",
            "tmux -L handy -C attach-session -t x",
            "tmux -f -N new-session",
            "tmux",
            "",
        ] {
            for name in ["tmux", "tmux: server"] {
                assert!(served_by(&format!("{name} {args}")), "{name} {args}");
            }
        }

        let ours = format!("/t/tmux-501/{SOCKET_NAME}");
        let elsewhere = |detached: bool, lsof: &str| {
            all_elsewhere(&[Process { pid, detached, uid }], lsof, Path::new("/t"))
        };
        for by in [true, false] {
            assert!(!elsewhere(by, &format!("p7\nf3\ntunix\nn{ours}\n")));
            assert!(!elsewhere(
                by,
                &format!("p7\nf3\ntunix\nn{ours} type=STREAM (LISTEN)\n")
            ));
            assert!(elsewhere(
                by,
                &format!("p7\nftxt\ntREG\nn{ours}\nf3\ntunix\nn/u/tmux-501/x\n")
            ));
            assert!(
                !elsewhere(by, "p70\nf3\ntunix\nn/t/tmux-501/x\n"),
                "not listed"
            );
        }
        assert!(
            !elsewhere(true, "p7\nf3\ntunix\nn->0xa5\n"),
            "between two sockets"
        );
        assert!(elsewhere(false, "p7\nf3\ntunix\nn->0xa5\n"), "a client");
    }

    #[test]
    fn the_watcher_kills_only_a_client_that_still_runs() {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};

        // Descriptor 4 tells of each kill, and ends with the watcher.
        let told = "exec 4>&1\nkill() { echo killed >&4; command kill \"$@\"; }";
        let script = format!("{told}\n{ENDS_WITH_STDIN}");
        let start = |client: &[&str]| {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", &script, "sh"]).args(client);
            // As tmux makes it.
            let (app, stdin) = UnixStream::pair().unwrap();
            stdin.set_nonblocking(true).unwrap();
            cmd.stdin(OwnedFd::from(stdin)).stdout(Stdio::piped());
            (app, Running(alone(|| cmd.spawn()).unwrap()))
        };
        let heard = |client: &mut Child| {
            let mut said = String::new();
            let out = client.stdout.as_mut().unwrap();
            out.read_to_string(&mut said).unwrap();
            said
        };

        let (app, mut runs) = start(&["sleep", "60"]);
        std::thread::sleep(Duration::from_secs(1));
        assert!(runs.0.try_wait().unwrap().is_none(), "the app still runs");
        drop(app);
        assert_eq!(heard(&mut runs.0), "killed\n");
        assert_eq!(runs.0.wait().unwrap().code(), None, "ended by the signal");

        let (app, mut exited) = start(&["true"]);
        assert!(exited.0.wait().unwrap().success());
        drop(app);
        assert_eq!(heard(&mut exited.0), "", "its pid may be another's");
    }

    #[test]
    fn a_panic_during_a_retry_does_not_hold_back_the_next() {
        let tmux = StandIn::with(NEVER, ENOUGH, SHORT);
        assert!(run(&["one"]).is_err());
        std::thread::sleep(SHORT);
        let shared = client();
        let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _leave = shared.admit().unwrap();
            assert!(shared.admit().is_err(), "one at a time");
            panic!("no thread to read with");
        }));
        assert!(died.is_err());
        tmux.plays("true");
        assert!(run(&["two"]).is_ok());
        assert!(answering().is_ok());
    }

    /// Ends the private server with this pid, which no socket file may reach any more.
    struct Server(String);

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = Command::new("/bin/kill").arg(&self.0).status();
        }
    }

    #[test]
    fn a_real_server_whose_socket_file_is_gone_is_seen_and_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let bins = ["tmux".into(), "/bin/ps".into(), LSOF.into()];
        let mut real = Client::new(bins, ENOUGH * 3, FIRST_WAIT);
        real.tmpdir = Some(dir.path().into());
        needs_tmux();
        let made = real.ask(&["-f", "/dev/null", "new-session", "-d", "sleep 60"]);
        assert!(made.is_ok_and(|o| o.status.success()));
        let Ok(told) = real.ask(&["display-message", "-p", "#{pid} #{socket_path}"]) else {
            panic!("the private server did not answer");
        };
        let told = String::from_utf8(told.stdout).unwrap();
        let (pid, path) = told.trim().split_once(' ').unwrap();
        let server = Server(pid.into());
        assert!(!real.no_server_runs());
        std::fs::remove_file(path).unwrap();
        assert!(real.run(&["list-sessions"]).is_err());
        assert!(!Path::new(path).exists());
        drop(server);
        let deadline = Instant::now() + ENOUGH * 3;
        while !real.no_server_runs() {
            assert!(Instant::now() < deadline, "the ended server is still seen");
        }
    }

    #[test]
    fn a_new_session_does_not_get_the_launcher_env_of_a_running_server() {
        let dir = tempfile::tempdir().unwrap();
        let bins = ["tmux".into(), "/bin/ps".into(), LSOF.into()];
        let mut real = Client::new(bins, ENOUGH * 3, FIRST_WAIT);
        real.tmpdir = Some(dir.path().into());
        needs_tmux();
        let ok = |args: &[&str]| {
            let out = real.ask(args).unwrap_or_else(|_| panic!("no answer"));
            assert!(out.status.success(), "{args:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        ok(&["-f", "/dev/null", "new-session", "-d", "sleep 60"]);
        let _server = Server(ok(&["display-message", "-p", "#{pid}"]).trim().into());
        let launcher = [
            "MOON_WORKSPACE_ROOT",
            "MOON_TARGET",
            "RUSTUP_TOOLCHAIN",
            "CARGO",
        ];
        for name in launcher.into_iter().chain(["CARGO_HOME", "OTHER"]) {
            ok(&["set-environment", "-g", name, "/elsewhere"]);
        }
        let seen = dir.path().join("seen");
        let print = format!("env > {0}.part; mv {0}.part {0}", seen.display());
        assert!(real
            .new_session(&["-d", &print])
            .is_ok_and(|o| o.status.success()));
        let deadline = Instant::now() + ENOUGH * 3;
        while !seen.exists() {
            assert!(Instant::now() < deadline, "the session did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        let env = std::fs::read_to_string(seen).unwrap();
        for kept in ["OTHER=/elsewhere", "CARGO_HOME=/elsewhere", PROTO_REPORTER] {
            assert!(env.lines().any(|l| l == kept), "{kept}");
        }
        for name in launcher {
            let set = format!("{name}=");
            assert!(!env.lines().any(|l| l.starts_with(&set)), "{name}");
        }
    }

    #[test]
    fn nothing_else_starts_tmux() {
        fn sources(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        let handy = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let app = handy.parent().unwrap();
        for src in [handy.join("src"), app.join("src")] {
            let before = files.len();
            sources(&src, &mut files);
            assert!(files.len() > before + 40, "{}", src.display());
        }
        for file in files.iter().filter(|f| !f.ends_with("tmux_client.rs")) {
            let text = std::fs::read_to_string(file).unwrap();
            let direct = text.contains(concat!("new(\"", "tmux\")"));
            assert!(!direct, "{} runs tmux itself", file.display());
        }
    }
}
