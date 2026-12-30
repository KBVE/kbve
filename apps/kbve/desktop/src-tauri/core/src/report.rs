//! Sends the app's own errors to metrics.kbve.com: where in the code, fixed words, and a cause
//! from [`CAUSES`]. An error's text can quote what was said or typed, so it never goes along.

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{LazyLock, OnceLock};
use std::time::{Duration, Instant};

const INGEST: &str = "https://metrics.kbve.com/api/v1/ingest/errors";
const PROJECT: &str = "kbve-desktop";
const THREAD: &str = "error-reports";
const WAITING: usize = 64;
const SAME_AGAIN: Duration = Duration::from_secs(600);
const HOUR: Duration = Duration::from_secs(3600);
const PER_HOUR: usize = 30;
const FRAMES: usize = 20;

/// What an error's text is searched for, in lower case, and what is told of it.
const CAUSES: &[(&str, &str)] = &[
    ("connection refused", "connection refused"),
    ("timed out", "timed out"),
    ("timeout", "timed out"),
    ("broken pipe", "broken pipe"),
    ("empty response", "empty response"),
    ("no such file", "file missing"),
    ("does not exist", "file missing"),
    ("permission denied", "permission denied"),
    ("not authorized", "not authorized"),
    ("unauthorized", "not authorized"),
    ("dns error", "dns error"),
    ("error sending request", "request not sent"),
    ("load failed", "request not sent"),
    ("sidecar not available", "helper not running"),
    ("panicked at", "panicked"),
    ("crashed", "crashed"),
];

/// The page errors whose message the web engine writes. Any other type's is ours or a user's.
const ENGINE_ERRORS: &[&str] = &["TypeError", "ReferenceError", "SyntaxError", "RangeError"];

static ON: AtomicBool = AtomicBool::new(false);
static QUEUE: OnceLock<SyncSender<Job>> = OnceLock::new();

enum Job {
    Send(Report),
    Flush(SyncSender<()>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Report {
    kind: String,
    message: String,
    stack: String,
    handled: bool,
}

/// Starts the one thread that sends. Without it, as in tests, nothing is ever sent.
pub fn start(version: &str, on: bool) {
    ON.store(on, Ordering::Relaxed);
    let (tx, rx) = sync_channel(WAITING);
    if QUEUE.set(tx).is_err() {
        return;
    }
    crate::caught::watch();
    let version = version.to_string();
    let spawned = std::thread::Builder::new()
        .name(THREAD.into())
        .spawn(move || send_all(&rx, &version));
    if let Err(e) = spawned {
        log::warn!("Error reports are not sent: {e}");
    }
}

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

fn queue(report: Report) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    if let Some(tx) = QUEUE.get() {
        let _ = tx.try_send(Job::Send(report));
    }
}

/// A panic, by its place. One that nobody catches may end the app, so it waits for the send.
pub(crate) fn panicked(at: Option<&Location>, caught: bool) {
    queue(panic_report(at.map(|l| (l.file(), l.line())), caught));
    let sending = std::thread::current().name() == Some(THREAD);
    if caught || sending || !ON.load(Ordering::Relaxed) {
        return;
    }
    let (done, wait) = sync_channel(1);
    if let Some(Ok(())) = QUEUE.get().map(|tx| tx.try_send(Job::Flush(done))) {
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }
}

fn panic_report(at: Option<(&str, u32)>, caught: bool) -> Report {
    let place = at.map_or("an unknown place".into(), |(file, line)| place(file, line));
    Report {
        kind: "Panic".into(),
        message: format!("panicked at {place}"),
        stack: place,
        handled: caught,
    }
}

/// `file` from its crate on, so that no home folder is told.
fn place(file: &str, line: u32) -> String {
    let file = file.replace('\\', "/");
    let from = match file.starts_with('/') || file.contains(':') {
        true => file.rfind("/src/").map_or_else(
            || file.rfind('/').map_or(0, |at| at + 1),
            |at| file[..at].rfind('/').map_or(0, |at| at + 1),
        ),
        false => 0,
    };
    format!("{}:{line}", &file[from..])
}

fn cause(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    CAUSES
        .iter()
        .find(|(sign, _)| text.contains(sign))
        .map(|(_, told)| *told)
}

/// The app's logger, which also reports each error the app's own crates log.
pub struct ReportingLogger(pub Box<dyn log::Log>);

impl log::Log for ReportingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        self.0.enabled(metadata)
    }

    fn log(&self, record: &log::Record) {
        self.0.log(record);
        if let Some(report) = logged(record) {
            queue(report);
        }
    }

    fn flush(&self) {
        self.0.flush();
    }
}

fn logged(record: &log::Record) -> Option<Report> {
    if record.level() != log::Level::Error || !record.target().starts_with("kbve_") {
        return None;
    }
    let place = place(record.file()?, record.line()?);
    let fixed = record.args().as_str();
    let told = fixed.or_else(|| cause(&record.args().to_string()));
    Some(Report {
        kind: "Logged".into(),
        message: match told {
            Some(told) => format!("error at {place}: {told}"),
            None => format!("error at {place}"),
        },
        stack: place,
        handled: true,
    })
}

/// An error nothing in the page caught.
pub fn from_page(kind: &str, message: &str, stack: &str) {
    queue(page_report(kind, message, stack));
}

fn page_report(kind: &str, message: &str, stack: &str) -> Report {
    static FRAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"((?:src|assets|packages|node_modules)/[\w@./+-]+\.(?:tsx?|m?js|jsx))(?:\?[^:)\s]*)?(:\d+(?::\d+)?)",
        )
        .unwrap()
    });
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)".*"|'.*'|`.*`|\w+://\S+|\S+@\S+"#).unwrap());
    let named =
        !kind.is_empty() && kind.len() <= 40 && kind.chars().all(|c| c.is_ascii_alphanumeric());
    let kind = if named { kind } else { "Error" };
    let frames: Vec<String> = stack
        .lines()
        .filter_map(|l| FRAME.captures(l))
        .take(FRAMES)
        .map(|c| format!("{}{}", &c[1], &c[2]))
        .collect();
    let told = match ENGINE_ERRORS.contains(&kind) {
        true => Some(
            QUOTED
                .replace_all(message, "[..]")
                .chars()
                .take(300)
                .collect(),
        ),
        false => cause(message).map(String::from),
    };
    Report {
        kind: kind.into(),
        message: match told {
            Some(told) => format!("{kind} in the page: {told}"),
            None => format!("{kind} in the page"),
        },
        stack: frames.join("\n"),
        handled: false,
    }
}

/// Lets the same report through once in [`SAME_AGAIN`], and [`PER_HOUR`] of all in an hour.
#[derive(Default)]
struct Limit {
    same: HashMap<(String, String), (Instant, u32)>,
    sent: VecDeque<Instant>,
}

impl Limit {
    /// How many of the same were held back since the last one, or `None` to hold this one back.
    fn pass(&mut self, report: &Report, now: Instant) -> Option<u32> {
        self.same
            .retain(|_, (at, _)| now.duration_since(*at) < HOUR);
        while self
            .sent
            .front()
            .is_some_and(|at| now.duration_since(*at) >= HOUR)
        {
            self.sent.pop_front();
        }
        let key = (report.message.clone(), report.stack.clone());
        let held = match self.same.get_mut(&key) {
            Some((at, held)) if now.duration_since(*at) < SAME_AGAIN => {
                *held += 1;
                return None;
            }
            Some((_, held)) => *held,
            None => 0,
        };
        if self.sent.len() >= PER_HOUR {
            return None;
        }
        self.sent.push_back(now);
        self.same.insert(key, (now, 0));
        Some(held)
    }
}

fn batch(report: &Report, held: u32, version: &str, session: &str) -> Value {
    let environment = if cfg!(debug_assertions) {
        "development"
    } else {
        "production"
    };
    json!({ "events": [{
        "project": PROJECT,
        "platform": "desktop",
        "release": version,
        "environment": environment,
        "error_type": report.kind,
        "message": report.message,
        "stack": report.stack,
        "session_id": session,
        "handled": report.handled,
        "extra": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "held_back": held },
    }] })
}

fn send_all(jobs: &Receiver<Job>, version: &str) {
    let session = uuid::Uuid::new_v4().to_string();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent(format!("KBVE-Desktop/{version}"))
        .build();
    let Ok(client) = client else { return };
    let mut limit = Limit::default();
    while let Ok(job) = jobs.recv() {
        let report = match job {
            Job::Send(report) => report,
            Job::Flush(done) => {
                let _ = done.try_send(());
                continue;
            }
        };
        if !ON.load(Ordering::Relaxed) {
            continue;
        }
        let Some(held) = limit.pass(&report, Instant::now()) else {
            continue;
        };
        if let Err(e) = post(&client, &batch(&report, held, version, &session)) {
            log::debug!("An error report was dropped: {e}");
        }
    }
}

fn post(client: &reqwest::blocking::Client, batch: &Value) -> Result<(), String> {
    let answer = client.post(INGEST).json(batch).send();
    match answer.map_err(|e| e.to_string())?.status() {
        s if s.is_success() => Ok(()),
        s => Err(s.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "my doctor called";

    fn log_of(level: log::Level, target: &str, args: std::fmt::Arguments) -> Option<Report> {
        logged(
            &log::Record::builder()
                .level(level)
                .target(target)
                .file(Some("src/voice.rs"))
                .line(Some(7))
                .args(args)
                .build(),
        )
    }

    #[test]
    fn a_logged_error_tells_its_place_and_cause_and_not_its_text() {
        let error = log::Level::Error;
        let cases = [
            (format!("Speech failed: {SAID}"), "error at src/voice.rs:7"),
            (
                format!("{SAID}: Connection refused (os error 61)"),
                "error at src/voice.rs:7: connection refused",
            ),
        ];
        for (text, told) in cases {
            let r = log_of(error, "kbve_desktop_lib::voice", format_args!("{text}")).unwrap();
            assert_eq!(
                (r.message.as_str(), r.stack.as_str()),
                (told, "src/voice.rs:7")
            );
        }
        let fixed = log_of(error, "kbve_handy", format_args!("Recorder not available")).unwrap();
        assert_eq!(
            fixed.message,
            "error at src/voice.rs:7: Recorder not available"
        );
    }

    #[test]
    fn warnings_and_other_crates_are_not_reported() {
        assert_eq!(
            log_of(log::Level::Warn, "kbve_handy", format_args!("x")),
            None
        );
        assert_eq!(log_of(log::Level::Error, "hyper", format_args!("x")), None);
    }

    #[test]
    fn a_place_holds_no_home_folder() {
        for (file, told) in [
            ("core/src/discord.rs", "core/src/discord.rs:3"),
            (
                "/Users/someone/.cargo/registry/src/index-1/tokio-1.2/src/task.rs",
                "tokio-1.2/src/task.rs:3",
            ),
            ("C:\\Users\\someone\\app\\src\\a.rs", "app/src/a.rs:3"),
            ("/Users/someone/build.rs", "build.rs:3"),
        ] {
            assert_eq!(place(file, 3), told);
        }
        assert!(!panic_report(Some(("src/a.rs", 1)), false).handled);
    }

    #[test]
    fn a_page_error_keeps_its_code_places_only() {
        let stack = format!(
            "Error: {SAID}\n    at say (http://localhost:1420/src/views/chat.tsx?t=17:51:9)\n\
             send@http://localhost:1420/@fs/Users/someone/workspace/packages/dash/src/a.ts:4:2\n{SAID}"
        );
        let r = page_report("Error", SAID, &stack);
        assert_eq!(r.message, "Error in the page");
        assert_eq!(
            r.stack,
            "src/views/chat.tsx:51:9\npackages/dash/src/a.ts:4:2"
        );

        let parse = page_report("SyntaxError", &format!("Unexpected \"{SAID}\" \"x\""), "");
        assert_eq!(parse.message, "SyntaxError in the page: Unexpected [..]");
        assert_eq!(page_report(SAID, SAID, "").message, "Error in the page");
        assert_eq!(
            page_report("TypeError", "Load failed", "").message,
            "TypeError in the page: Load failed"
        );
    }

    #[test]
    fn a_failure_that_loops_is_told_once_with_its_count() {
        let (mut limit, start) = (Limit::default(), Instant::now());
        let report = |n: usize| panic_report(Some(("src/a.rs", n as u32)), true);
        assert_eq!(limit.pass(&report(0), start), Some(0));
        for _ in 0..500 {
            assert_eq!(limit.pass(&report(0), start), None);
        }
        assert_eq!(limit.pass(&report(0), start + SAME_AGAIN), Some(500));
    }

    #[test]
    fn an_hour_holds_only_so_many() {
        let (mut limit, start) = (Limit::default(), Instant::now());
        let report = |n: usize| panic_report(Some(("src/a.rs", n as u32)), true);
        let passed = (0..200).filter(|n| limit.pass(&report(*n), start).is_some());
        assert_eq!(passed.count(), PER_HOUR);
        assert_eq!(limit.pass(&report(999), start + HOUR), Some(0));
    }

    #[test]
    fn nothing_is_queued_before_the_start() {
        from_page("Error", SAID, "");
        assert!(QUEUE.get().is_none());
    }

    /// Sends one real report: cargo test -p kbve-desktop-core -- --ignored the_service_takes
    #[test]
    #[ignore = "posts to metrics.kbve.com"]
    fn the_service_takes_a_report() {
        let client = reqwest::blocking::Client::builder()
            .user_agent("KBVE-Desktop/test")
            .build()
            .unwrap();
        let mut report = panic_report(Some(("core/src/report.rs", 1)), true);
        report.kind = "Test".into();
        report.message = "a test report from the desktop app's own tests".into();
        post(&client, &batch(&report, 0, "0.0.0-test", "test")).unwrap();
    }
}
