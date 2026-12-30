//! Starting an agent in a session: it ends with the agent running, or with no session.

use super::prompt::{self, Pane};
use super::tmux::{self, AgentMetadata, SessionStatus, TmuxSession};
use std::time::{Duration, Instant};

/// Set on a session from its creation until its agent runs.
pub(super) const ENV_LAUNCH: &str = "HANDY_LAUNCH";
pub(super) const STARTING: &str = "starting";
const UP: &str = "up";
const POLL: Duration = Duration::from_millis(100);

/// How long each step may take. Together they stay under the two minutes an agent's own shell
/// call gets, so a start is not cut off halfway.
struct Patience {
    /// For the shell to show its prompt.
    shell: Duration,
    /// For a typed command to leave a trace, before it is typed again.
    typed: Duration,
    /// For the agent to run, from the first typing.
    agent: Duration,
    /// For an agent whose prompt is only a guess and does not show. Claude's is known.
    settle: Duration,
    /// For the server to end a session.
    undo: Duration,
}

const PATIENCE: Patience = Patience {
    shell: Duration::from_secs(30),
    typed: Duration::from_secs(8),
    agent: Duration::from_secs(45),
    settle: Duration::from_secs(10),
    undo: Duration::from_secs(if cfg!(test) { 5 } else { 20 }),
};

/// Past this a session still marked as starting was given up on.
const LONGEST_START: u64 = 120;

#[derive(Debug)]
pub struct NotStarted {
    pub why: String,
    /// The session could not be ended, so an agent may yet run in it.
    pub session_left: bool,
}

impl From<NotStarted> for String {
    fn from(e: NotStarted) -> String {
        if e.session_left {
            format!("{}; its session could not be ended", e.why)
        } else {
            e.why
        }
    }
}

/// Makes a session and starts an agent in it. A failed start ends the session again.
pub fn start_session(dir: &str, metadata: &AgentMetadata, command: &str) -> Result<(), NotStarted> {
    start(dir, metadata, command, &PATIENCE)
}

fn start(
    dir: &str,
    metadata: &AgentMetadata,
    command: &str,
    patience: &Patience,
) -> Result<(), NotStarted> {
    let session = &metadata.session;
    // A manual session is the owner's shell, with a line of text and no agent.
    if metadata.agent_type.eq_ignore_ascii_case("manual") {
        return tmux::create_session(session, Some(dir), metadata)
            .and_then(|()| tmux::send_launch_command(session, command))
            .or_else(|why| undo(metadata, why, patience));
    }
    tmux::create(session, Some(dir), metadata, &[(ENV_LAUNCH, STARTING)])
        .and_then(|()| run(session, command, patience))
        .or_else(|why| undo(metadata, why, patience))
}

/// Starts an agent in a session that exists, ending what runs in it first.
pub fn launch_agent_command(session: &str, command: &str) -> Result<(), String> {
    tmux::stop_pane_process(session)?;
    run(session, command, &PATIENCE)
}

/// `Ok(None)` while the server is silent; an error once it says the session is gone.
fn look(session: &str) -> Result<Option<(Pane, String)>, String> {
    let seen = Pane::of(session).and_then(|p| Ok((p, prompt::screen(session)?)));
    match seen {
        Ok(seen) => Ok(Some(seen)),
        Err(_) if tmux::answering().is_err() => Ok(None),
        Err(e) => Err(e),
    }
}

fn lines(screen: &str) -> Vec<String> {
    let text = screen
        .lines()
        .map(tmux::typed_text)
        .map(|l| l.trim_end().to_string());
    text.filter(|l| !l.is_empty()).collect()
}

/// The screen of a shell at its prompt.
fn shell_ready(session: &str, deadline: Instant) -> Result<Vec<String>, String> {
    loop {
        if let Some((pane, screen)) = look(session)? {
            let shown = lines(&screen);
            if tmux::is_shell(&pane.command) && !shown.is_empty() {
                return Ok(shown);
            }
        }
        if Instant::now() >= deadline {
            tmux::answering()?;
            return Err(format!("the shell of {session} never showed a prompt"));
        }
        std::thread::sleep(POLL);
    }
}

fn run(session: &str, command: &str, patience: &Patience) -> Result<(), String> {
    let ready_by = Instant::now() + patience.shell;
    shell_ready(session, ready_by)?;
    // A message left at the shell would run with the command typed behind it.
    tmux::send_keys(session, "C-u")?;
    // The input box an ended agent left on screen is not the new one's.
    tmux::send_keys(session, "C-l")?;
    std::thread::sleep(POLL * 3);
    let mut before = shell_ready(session, ready_by)?;
    let deadline = Instant::now() + patience.agent;
    let send = || match tmux::send_launch_command(session, command) {
        // Whether it was typed is not known, so it is not typed again.
        Err(_) if tmux::answering().is_err() => Ok(()),
        sent => sent,
    };
    send()?;
    let mut typed = Instant::now();
    let mut ran_since: Option<Instant> = None;
    loop {
        std::thread::sleep(POLL);
        if let Some((pane, screen)) = look(session)? {
            let shown = lines(&screen);
            if pane.is_agent() {
                let since = *ran_since.get_or_insert_with(Instant::now);
                let settled = !pane.is_claude() && since.elapsed() >= patience.settle;
                if settled || pane.shows_prompt(&screen) {
                    let _ = tmux::set_session_env(session, ENV_LAUNCH, UP);
                    return Ok(());
                }
            } else if tmux::is_shell(&pane.command) {
                // The same prompt again, below something new: the command has ended.
                let ended = shown != before && shown.last() == before.last();
                if ran_since.is_some() || ended {
                    // GNU env prints a usage hint below its error.
                    let mut said = shown.iter().rev().skip(1);
                    let said = said.find(|l| !l.starts_with("env: use -"));
                    let said = said.cloned().unwrap_or_default();
                    let said: String = said.chars().take(200).collect();
                    return Err(format!("the agent did not stay up in {session}: {said}"));
                }
                if shown == before && typed.elapsed() >= patience.typed {
                    tmux::send_keys(session, "C-c")?;
                    std::thread::sleep(POLL * 3);
                    before = shell_ready(session, deadline)?;
                    send()?;
                    typed = Instant::now();
                }
            }
        }
        // One seen running is only waited on until it settles.
        if Instant::now() >= deadline && ran_since.is_none() {
            tmux::answering()?;
            return Err(format!("no agent came up in {session}"));
        }
        if Instant::now() >= deadline + patience.settle {
            tmux::answering()?;
            return Err(format!("the agent in {session} did not settle"));
        }
    }
}

/// Ends the session of a failed start, unless its agent came up after all.
fn undo(metadata: &AgentMetadata, why: String, patience: &Patience) -> Result<(), NotStarted> {
    let session = &metadata.session;
    let deadline = Instant::now() + patience.undo;
    loop {
        match tmux::session_metadata(session) {
            Ok(Some(m)) if m.started_at == metadata.started_at => {
                if Pane::of(session).is_ok_and(|p| p.is_agent()) {
                    let _ = tmux::set_session_env(session, ENV_LAUNCH, UP);
                    return Ok(());
                }
                match tmux::kill_session(session) {
                    Ok(()) => {
                        return Err(NotStarted {
                            why,
                            session_left: false,
                        })
                    }
                    Err(e) => log::warn!("ending {session}: {e}"),
                }
            }
            // Gone, or another start's session of the same name.
            Ok(_) => {
                return Err(NotStarted {
                    why,
                    session_left: false,
                })
            }
            Err(e) => log::warn!("ending {session}: {e}"),
        }
        if Instant::now() >= deadline {
            return Err(NotStarted {
                why,
                session_left: true,
            });
        }
        std::thread::sleep(POLL * 3);
    }
}

fn never_up(s: &TmuxSession) -> bool {
    s.status == SessionStatus::Stopped
        && tmux::get_session_env_value(&s.name, ENV_LAUNCH).as_deref() == Some(STARTING)
}

fn age(s: &TmuxSession) -> u64 {
    let now = chrono::Utc::now().timestamp();
    u64::try_from(now).unwrap_or(0).saturating_sub(s.created)
}

/// Whether a session's agent is still on its way up.
pub fn is_starting(s: &TmuxSession) -> bool {
    age(s) <= LONGEST_START && never_up(s)
}

/// A session's state in `handy list`.
pub fn state(s: &TmuxSession) -> String {
    match never_up(s) {
        true if age(s) <= LONGEST_START => "Starting".to_string(),
        true => "Failed".to_string(),
        false => format!("{:?}", s.status),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::orchestrator::start_worker;
    use super::super::prompt::{type_line_within, Look, Typing, Unsent};
    use super::super::tmux_client::stand_in::{Private, StandIn, NEVER};
    use super::super::worktree::{create_worktree, Fresh, WorktreeConfig, WorktreeCreateResult};
    use super::*;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const SESSION: &str = "handy-issue-5-1";

    /// Gives an agent that shows nothing yet next to no time, which must not matter for Claude.
    const HASTY: Patience = Patience {
        settle: POLL,
        ..PATIENCE
    };

    fn metadata(worktree: &str) -> AgentMetadata {
        AgentMetadata {
            session: SESSION.into(),
            issue_ref: Some("kbve/workspace#5".into()),
            repo: Some("kbve/workspace".into()),
            worktree: Some(worktree.into()),
            agent_type: "claude".into(),
            machine_id: "m".into(),
            started_at: chrono::Utc::now().to_rfc3339(),
        }
    }

    /// Not a test: the agent the others start, which is a copy of this binary named
    /// `claude`. It keeps an input box as Claude does: a leading `!` runs a command, a tall text
    /// scrolls, a long paste is folded, the cursor stays in it; `crowded`, someone else's comes in just before ours. It writes what it is sent to `LOG`, and while `LOG.ask`
    /// exists it shows a permission prompt about what that file holds, and writes down the key
    /// that answers it.
    #[test]
    #[ignore = "the stand-in agent of the other tests"]
    fn plays_an_agent() {
        let (Ok(mode), Ok(log)) = (std::env::var("PLAY"), std::env::var("LOG")) else {
            return;
        };
        let ask = PathBuf::from(format!("{log}.ask"));
        let raw = ["raw", "-echo", "min", "0", "time", "1"];
        let _ = Command::new("stty").args(raw).status();
        let mut out = std::io::stdout();
        std::thread::sleep(Duration::from_millis(1500));
        if mode == "exits" {
            let _ = Command::new("stty").arg("sane").status();
            println!("not logged in");
            std::process::exit(1);
        }
        let note = |line: &str| {
            let mut to = std::fs::File::options();
            let mut to = to.create(true).append(true).open(&log).unwrap();
            writeln!(to, "{line}").unwrap();
        };
        let (mut held, mut keys) = (String::new(), Vec::new());
        let (mut pasting, mut breaks) = (false, mode == "breaks");
        let (mut shown, mut folds) = (String::new(), 0);
        let mut drawn = String::new();
        loop {
            let about = std::fs::read_to_string(&ask).ok();
            let asks = about.is_some();
            let about = about.unwrap_or_default();
            let screen = if asks {
                let about = about.lines().map(|l| format!(" {l}\r\n"));
                let about = about.collect::<String>();
                format!("────\r\n Bash command\r\n{about} Proceed?\r\n ❯ 1. Yes\r\n   2. No\r\n")
            } else {
                let (mark, text) = match shown.strip_prefix('!') {
                    Some(command) => ('!', command),
                    None => ('❯', shown.as_str()),
                };
                let mut lines: Vec<String> = Vec::new();
                for line in text.split('\n') {
                    let chars: Vec<char> = line.chars().collect();
                    lines.extend(
                        chars
                            .chunks(76)
                            .map(|c| format!("  {}", String::from_iter(c))),
                    );
                    if chars.is_empty() {
                        lines.push("  ".to_string());
                    }
                }
                lines[0].replace_range(..2, &format!("{mark}\u{a0}"));
                let over = lines.len().saturating_sub(8);
                let more = if over > 0 {
                    format!(" ↑ {over} more ")
                } else {
                    String::new()
                };
                let (row, last) = (lines.len() - over + 1, lines.last().unwrap());
                let cursor = format!("\x1b[{row};{}H", last.chars().count() + 1);
                let lines = lines[over..].join("\r\n");
                format!("───{more}───\r\n{lines}\r\n────\r\n{cursor}")
            };
            if screen != drawn {
                write!(out, "\x1b[?2004h\x1b[2J\x1b[H{screen}").unwrap();
                out.flush().unwrap();
                drawn = screen;
                std::fs::write(format!("{log}.drawn"), &about).unwrap();
            }
            let mut byte = [0; 1];
            if std::io::stdin().read(&mut byte).unwrap_or(0) == 0 {
                continue;
            }
            keys.push(byte[0]);
            if let Some(text) = keys.strip_suffix(b"\x1b[200~") {
                assert!(text.is_empty());
                (pasting, keys) = (true, Vec::new());
            } else if let Some(text) = keys.strip_suffix(b"\x1b[201~") {
                let mut texts = vec![String::from_utf8_lossy(text).into_owned()];
                if mode == "crowded" {
                    texts.insert(0, "mine ".repeat(200));
                }
                for text in texts {
                    held += &text;
                    if text.len() > 800 {
                        folds += 1;
                        shown += &format!("[Pasted text #{folds}]");
                    } else {
                        shown += &text;
                    }
                }
                (pasting, keys) = (false, Vec::new());
                if mode == "asks" {
                    std::fs::write(&ask, "").unwrap();
                }
            }
            if pasting || keys.is_empty() || keys[0] == 0x1b {
                continue;
            }
            keys.clear();
            match byte[0] {
                key @ (b'\r' | b'1' | b'2' | b'y') if asks => {
                    let about = about.replace('\n', " ");
                    note(format!("ANSWERED {key} {about}").trim_end());
                    let _ = std::fs::remove_file(&ask);
                }
                _ if asks => {}
                b'\r' if mode == "deaf" => note("ENTER"),
                b'\r' if breaks => {
                    held.push('\n');
                    shown.push('\n');
                    breaks = false;
                }
                b'\r' if held == "leave" => {
                    let _ = Command::new("stty").arg("sane").status();
                    return;
                }
                b'\r' => {
                    if let Some(command) = held.strip_prefix('!') {
                        let _ = Command::new("sh").args(["-c", command]).status();
                    }
                    if !held.is_empty() {
                        note(held.trim_end());
                    }
                    held.clear();
                    shown.clear();
                }
                0x15 => {
                    held.clear();
                    shown.clear();
                }
                c => {
                    held.push(char::from(c));
                    shown.push(char::from(c));
                }
            }
        }
    }

    /// A copy of this binary under the agent's name, kept until the next build. Never a hard link:
    /// macOS kills starts of a new binary for some seconds after it is given a second name.
    fn copied() -> &'static Path {
        static COPY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        COPY.get_or_init(|| {
            let me = std::env::current_exe().unwrap();
            let copy = me.with_file_name("stand-in").join("claude");
            let build = |p: &Path| {
                let of = std::fs::metadata(p).ok()?;
                Some((of.modified().ok()?, of.len()))
            };
            if build(&copy) != build(&me) {
                std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
                let part = copy.with_extension(std::process::id().to_string());
                std::fs::copy(&me, &part).unwrap();
                std::fs::rename(part, &copy).unwrap();
            }
            copy
        })
    }

    pub(crate) struct Agent {
        dir: tempfile::TempDir,
    }

    impl Agent {
        pub(crate) fn new() -> Self {
            Agent {
                dir: tempfile::tempdir().unwrap(),
            }
        }

        pub(crate) fn log(&self) -> PathBuf {
            self.dir.path().join("log")
        }

        /// What it was sent and what it was made to answer, a line each.
        pub(crate) fn got(&self) -> String {
            std::fs::read_to_string(self.log()).unwrap_or_default()
        }

        fn ask_file(&self) -> PathBuf {
            self.dir.path().join("log.ask")
        }

        /// Puts a permission prompt up, or takes it down unanswered.
        pub(crate) fn asks(&self, session: &str, up: bool) {
            if up {
                std::fs::write(self.ask_file(), "").unwrap();
            } else {
                std::fs::remove_file(self.ask_file()).unwrap();
            }
            until("the prompt changes", || {
                prompt::screen(session).unwrap().contains("Proceed?") == up
            });
        }

        /// Holds what it asked about when it last drew.
        fn drawn_file(&self) -> PathBuf {
            self.dir.path().join("log.drawn")
        }

        /// Has it ask about something, in place of what it asks now if anything.
        fn asks_about(&self, what: &str) {
            let new = self.ask_file().with_extension("new");
            std::fs::write(&new, what).unwrap();
            std::fs::rename(new, self.ask_file()).unwrap();
        }

        /// Starts it in a session, new or at its shell again.
        pub(crate) fn start(&self, session: &str, dir: &str, mode: &str) {
            let command = self.command(mode);
            if tmux::list_sessions()
                .unwrap()
                .iter()
                .any(|s| s.name == session)
            {
                return launch_agent_command(session, &command).unwrap();
            }
            let metadata = AgentMetadata {
                session: session.into(),
                ..metadata(dir)
            };
            start(dir, &metadata, &command, &PATIENCE).unwrap();
        }

        pub(crate) fn command(&self, mode: &str) -> String {
            format!(
                "PLAY={mode} LOG='{}' '{}' --exact devops::launch::tests::plays_an_agent \
--ignored --nocapture",
                self.log().display(),
                copied().display()
            )
        }
    }

    fn listed() -> Option<TmuxSession> {
        let mut all = tmux::list_sessions().unwrap().into_iter();
        all.find(|s| s.name == SESSION)
    }

    pub(crate) fn until(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(POLL);
        }
    }

    #[test]
    fn a_slow_agent_is_waited_for_and_gets_messages_as_text_until_it_ends() {
        let tmux = Private::new();
        let agent = Agent::new();
        let dir = tmux.dir().to_str().unwrap();
        start(dir, &metadata(dir), &agent.command("slow"), &HASTY).unwrap();
        assert_eq!(state(&listed().unwrap()), "Running");
        assert_eq!(tmux::input_draft(SESSION).as_deref(), Some(""));

        let ran = tmux.dir().join("ran");
        let touch = format!("!touch {}", ran.display());
        tmux::type_line(SESSION, &touch).unwrap();
        tmux::type_line(SESSION, &format!("it's\r{touch}")).unwrap();
        let got = || std::fs::read_to_string(agent.log()).unwrap_or_default();
        until("both arrive", || got().lines().count() == 2);
        assert_eq!(got(), format!("Message: {touch}\nit's {touch}\n"));
        assert!(!ran.exists());

        assert_eq!(
            tmux::type_text(SESSION, "half a line").unwrap(),
            "half a line"
        );
        assert!(
            tmux::type_line(SESSION, "more").is_err_and(|e| e.to_string().contains("half a line"))
        );
        tmux::type_line(SESSION, "half a line").unwrap();
        assert!(
            tmux::type_line("handy-issue-5", "x").is_err(),
            "a prefix is no session"
        );

        assert!(tmux::type_text(SESSION, "leave").is_ok());
        let before_enter = Look::at(SESSION).unwrap();
        let left = tmux::type_line(SESSION, "leave");
        assert!(matches!(left, Err(Unsent::Unknown(_))), "{left:?}");
        until("it ends", || !tmux::pane_runs_agent(SESSION).unwrap());
        assert!(
            prompt::screen(SESSION).unwrap().contains('❯'),
            "its box is still there"
        );
        let refused = tmux::type_line(SESSION, &touch[1..]).unwrap_err();
        assert!(
            refused.to_string().contains("no agent is running"),
            "{refused}"
        );
        let enter = format!("send-keys -t {SESSION} Enter");
        assert_eq!(before_enter.act(SESSION, "leave", &enter, &[]), Ok(false));
        let gone = tmux::submit(SESSION, "leave", None);
        assert!(matches!(gone, Err(Unsent::Nothing(_))), "{gone:?}");
        assert_eq!(tmux::input_draft(SESSION), None);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!ran.exists());
        assert!(!prompt::screen(SESSION).unwrap().contains("touch"));
        assert_eq!(state(&listed().unwrap()), "Stopped");
    }

    #[test]
    fn messages_of_every_length_arrive_once() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "breaks");
        let words = |n: usize| {
            let all = (0..n)
                .map(|i| format!("w{i}, #{{it's}} {{$HOME}}"))
                .collect::<Vec<_>>();
            all.join(" ")
        };
        let mut sent = Vec::new();
        let huge = format!("{};{}", "x".repeat(7999), words(1200));
        for text in ["ok;".to_string(), words(9), words(35), words(160), huge] {
            assert_eq!(tmux::type_line(SESSION, &text), Ok(()), "{}", text.len());
            sent.push(text);
        }
        let lengths: Vec<usize> = sent.iter().map(String::len).collect();
        assert!(
            lengths[2] > 8 * 76 && lengths[2] < 800 && lengths[3] > 3000 && lengths[4] > 30000,
            "{lengths:?}"
        );
        assert_eq!(agent.got(), format!("{}\n", sent.join("\n")));
    }

    #[test]
    fn a_permission_prompt_that_comes_up_midway_is_never_answered() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "asks");
        let long = "1 yes, y ".repeat(340);
        let long = long.trim();
        for text in ["1", "yes, do 1 and 2", long] {
            // It comes up on the paste, so between the typing and Enter.
            let sent = tmux::type_line(SESSION, text);
            assert!(
                matches!(&sent, Err(Unsent::Typed(why)) if why.contains("a choice")),
                "{sent:?}"
            );
            assert_eq!(agent.got(), "");
            let refused = tmux::type_line(SESSION, "yes");
            assert!(matches!(refused, Err(Unsent::Nothing(_))), "{refused:?}");

            agent.asks(SESSION, false);
            let shown = tmux::input_draft(SESSION).unwrap();
            assert_eq!(tmux::submit(SESSION, text, Some(&shown)), Ok(()));
            assert_eq!(agent.got(), format!("{text}\n"));
            std::fs::remove_file(agent.log()).unwrap();
        }

        // Between a look at the screen and the keys that go by it.
        let paste = format!("send-keys -t {SESSION} -l 1");
        let empty = Look::at(SESSION).unwrap();
        agent.asks(SESSION, true);
        assert_eq!(empty.act(SESSION, "", &paste, &[]), Ok(false));
        agent.asks(SESSION, false);
        let held = tmux::type_text(SESSION, "ok");
        assert!(matches!(held, Err(Unsent::Typed(_))), "{held:?}");
        agent.asks(SESSION, false);
        let full = Look::at(SESSION).unwrap();
        agent.asks(SESSION, true);
        let enter = format!("send-keys -t {SESSION} Enter");
        assert_eq!(full.act(SESSION, "❯ ok", &enter, &[]), Ok(false));
        std::thread::sleep(POLL * 5);
        assert_eq!(agent.got(), "", "no key reached the prompt");

        assert_eq!(tmux::type_line(SESSION, "1"), Ok(()));
        assert_eq!(agent.got(), format!("ANSWERED {}\n", b'1'));
    }

    #[test]
    fn a_message_from_the_app_never_reaches_a_shell_or_answers_a_choice() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "slow");
        let say = |text: &str| tmux::Delivery::from(tmux::type_message(SESSION, text));
        let answer = |asked: &tmux::SessionChoice, number| {
            tmux::Delivery::from(tmux::answer_choice(SESSION, asked, number))
        };
        let refused = |d: tmux::Delivery, with: &str| match d {
            tmux::Delivery::NotSent(why) => assert!(why.contains(with), "{why}"),
            other => panic!("{other:?}"),
        };
        assert_eq!(say("hello"), tmux::Delivery::Sent);
        assert_eq!(agent.got(), "hello\n");
        assert_eq!(tmux::session_choice(SESSION), Ok(None));

        agent.asks(SESSION, true);
        for text in ["1", "yes"] {
            refused(say(text), "waiting on a choice");
        }
        let asked = tmux::session_choice(SESSION).unwrap().unwrap();
        assert_eq!(asked.question, ["Bash command", "Proceed?"]);
        let labels: Vec<_> = asked.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, ["Yes", "No"]);
        refused(answer(&asked, 3), "not one of the options");
        let mut other = asked.clone();
        other.question[0] = "Another command".into();
        refused(answer(&other, 1), "no longer asks");
        assert_eq!(agent.got(), "hello\n", "no key reached the prompt");

        assert_eq!(answer(&asked, 2), tmux::Delivery::Sent);
        assert_eq!(agent.got(), format!("hello\nANSWERED {}\n", b'2'));
        refused(answer(&asked, 2), "no longer asks");

        let left = say("leave");
        assert!(matches!(left, tmux::Delivery::Unknown(_)), "{left:?}");
        until("it ends", || !tmux::pane_runs_agent(SESSION).unwrap());
        let ran = tmux.dir().join("ran");
        refused(
            say(&format!("touch {}", ran.display())),
            "no agent is running",
        );
        refused(answer(&asked, 1), "no agent is running");
        std::thread::sleep(Duration::from_millis(500));
        assert!(!ran.exists());
        assert!(!prompt::screen(SESSION).unwrap().contains("touch"));
    }

    #[test]
    fn an_answer_never_reaches_a_prompt_that_took_the_place_of_the_one_asked() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "slow");
        let shows = |what: &str| {
            until("the prompt is drawn", || {
                prompt::screen(SESSION).unwrap().contains(what)
            });
        };
        let long = "a ".repeat(30);
        let odd = r##"a.b [c] {d} #{pane_id} #, x}, (e|f)* $H ^\\ "q" 'é' ❯ 50%: ;"##;
        for (old, new, sure) in [
            ("ls notes", "rm -rf notes", true),
            ("rm ./notes", "rm ~/notes", true),
            (&format!("{long}b"), &format!("{long}c"), true),
            (odd, &odd.replace("f)*", "f)+"), true),
            // The same line stands above the one that changes.
            ("ls\nls", "ls\nrm", false),
        ] {
            let read = || prompt::choice_seen(SESSION);
            let until_asks = |what: &str| {
                let lines: Vec<&str> = what.lines().map(str::trim).collect();
                until("the prompt is drawn", || {
                    tmux::session_choice(SESSION)
                        .unwrap()
                        .is_some_and(|c| c.question[1..c.question.len() - 1] == lines)
                });
            };
            agent.asks_about(old);
            until_asks(old);
            let (seen, dialog) = read();
            agent.asks_about(new);
            until_asks(new);
            let refused = prompt::choose(SESSION, &seen, &dialog, "1");
            assert!(matches!(refused, Err(Unsent::Nothing(_))), "{refused:?}");
            assert_eq!(agent.got(), "", "{new}");
            agent.asks_about(old);
            until_asks(old);
            let (seen, dialog) = read();
            let answered = prompt::choose(SESSION, &seen, &dialog, "1");
            if sure {
                assert_eq!(answered, Ok(()), "{old}");
                assert_eq!(agent.got(), format!("ANSWERED 49 {old}\n"));
                std::fs::remove_file(agent.log()).unwrap();
            } else {
                assert!(
                    matches!(&answered, Err(Unsent::Nothing(why)) if why.contains("unseen")),
                    "{answered:?}"
                );
                agent.asks(SESSION, false);
            }
        }

        // During the call, which here waits for another sender.
        agent.asks_about("ls notes");
        shows("ls notes");
        let asked = tmux::session_choice(SESSION).unwrap().unwrap();
        let typing = Typing::start(SESSION, Duration::ZERO).unwrap().unwrap();
        let sent = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(POLL * 3);
                agent.asks_about("rm -rf notes");
                until("the new prompt is drawn", || {
                    std::fs::read_to_string(agent.drawn_file()).unwrap() == "rm -rf notes"
                });
                std::thread::sleep(POLL * 3);
                drop(typing);
            });
            tmux::answer_choice(SESSION, &asked, 1)
        });
        assert!(matches!(sent, Err(Unsent::Nothing(_))), "{sent:?}");
        assert_eq!(agent.got(), "");
    }

    /// How many of 60 answers reach a prompt that changes at any moment around them. An agent
    /// that has moved on and not drawn it yet can still get one, so this only counts them.
    #[test]
    #[ignore = "a measurement"]
    fn answers_while_the_prompt_changes() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "slow");
        let shows = |what: &str| {
            until("the prompt is drawn", || {
                prompt::screen(SESSION).unwrap().contains(what)
            });
        };
        let (mut right, mut refused, mut wrong) = (0, 0, 0);
        for n in 0..60 {
            agent.asks_about("ls notes");
            shows("ls notes");
            let asked = tmux::session_choice(SESSION).unwrap().unwrap();
            // The stand-in looks every 100 ms, so its phase varies too.
            std::thread::sleep(Duration::from_millis(n * 37 % 100));
            let sent = std::thread::scope(|s| {
                s.spawn(|| {
                    std::thread::sleep(Duration::from_millis(n * 2));
                    agent.asks_about("rm -rf notes");
                });
                tmux::answer_choice(SESSION, &asked, 1)
            });
            let pressed = !matches!(sent, Err(Unsent::Nothing(_)));
            until("the key arrives", || !pressed || !agent.got().is_empty());
            match agent.got().as_str() {
                "" => refused += 1,
                "ANSWERED 49 ls notes\n" => right += 1,
                _ => wrong += 1,
            }
            let _ = std::fs::remove_file(agent.log());
            let _ = std::fs::remove_file(agent.ask_file());
            until("the prompt is gone", || {
                !prompt::screen(SESSION).unwrap().contains("Proceed?")
            });
        }
        println!("{right} right, {refused} refused, {wrong} wrong");
    }

    /// Not a test: a sender of the next ones, in a process of its own. It sends the text in each
    /// file `<n>.<ME>` once `<n>.go` is there and says how it went; `holds` only takes the lock.
    #[test]
    #[ignore = "a sender of the other tests"]
    fn plays_a_sender() {
        let (Ok(dir), Ok(me)) = (std::env::var("SEND_IN"), std::env::var("ME")) else {
            return;
        };
        let dir = Path::new(&dir);
        Private::join(dir);
        if me == "holds" {
            let _typing = Typing::start(SESSION, Duration::ZERO).unwrap().unwrap();
            std::fs::write(dir.join("held"), "").unwrap();
            std::thread::sleep(Duration::from_secs(600));
        }
        for n in 0.. {
            while !dir.join(format!("{n}.go")).exists() {
                if dir.join("done").exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let text = std::fs::read_to_string(dir.join(format!("{n}.{me}"))).unwrap();
            let said = format!("{:?}", tmux::type_line(SESSION, &text));
            std::fs::write(dir.join("part").with_extension(&me), said).unwrap();
            let part = dir.join("part").with_extension(&me);
            std::fs::rename(part, dir.join(format!("{n}.{me}.said"))).unwrap();
        }
    }

    /// Ended with the test.
    struct Sender(std::process::Child);

    impl Sender {
        fn new(dir: &Path, me: &str) -> Self {
            let args = ["--exact", "devops::launch::tests::plays_a_sender"];
            let child = Command::new(std::env::current_exe().unwrap())
                .args(args)
                .arg("--ignored")
                .envs([("SEND_IN", dir.as_os_str()), ("ME", me.as_ref())])
                .stdout(std::process::Stdio::null())
                .spawn();
            Sender(child.unwrap())
        }
    }

    impl Drop for Sender {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn two_senders_at_once_have_their_messages_arrive_alone() {
        const ROUNDS: usize = 12;
        let tmux = Private::new();
        let agent = Agent::new();
        let dir = tmux.dir();
        agent.start(SESSION, dir.to_str().unwrap(), "slow");
        let _senders = ["a", "b"].map(|me| Sender::new(dir, me));
        for n in 0..ROUNDS {
            let long = if n % 2 == 1 {
                " word".repeat(300)
            } else {
                String::new()
            };
            let texts = ["a", "b"].map(|me| {
                let text = format!("{me}{n} fix it{long}");
                std::fs::write(dir.join(format!("{n}.{me}")), &text).unwrap();
                text
            });
            std::fs::write(dir.join(format!("{n}.go")), "").unwrap();
            let said = ["a", "b"].map(|me| {
                let said = dir.join(format!("{n}.{me}.said"));
                until("it says how it went", || said.exists());
                std::fs::read_to_string(said).unwrap()
            });
            let got = agent.got();
            let mut got: Vec<&str> = got.lines().collect();
            got.sort();
            assert_eq!(said, ["Ok(())", "Ok(())"], "round {n}: {got:?}");
            assert_eq!(got, texts, "round {n}");
            assert_eq!(tmux::input_draft(SESSION).as_deref(), Some(""));
            std::fs::remove_file(agent.log()).unwrap();
        }
        std::fs::write(dir.join("done"), "").unwrap();
    }

    #[test]
    fn a_sender_waits_its_turn_and_not_for_a_dead_one() {
        let tmux = Private::new();
        let agent = Agent::new();
        let dir = tmux.dir();
        agent.start(SESSION, dir.to_str().unwrap(), "slow");
        let holder = Sender::new(dir, "holds");
        until("it has the lock", || dir.join("held").exists());
        let refused = type_line_within(SESSION, "one", POLL * 3);
        assert!(
            matches!(&refused, Err(Unsent::Nothing(why)) if why.contains("being typed")),
            "{refused:?}"
        );
        assert_eq!(tmux::input_draft(SESSION).as_deref(), Some(""));
        drop(holder);
        assert_eq!(type_line_within(SESSION, "two", POLL * 3), Ok(()));
        assert_eq!(agent.got(), "two\n");
    }

    /// Text from someone who is not held back by our lock: typed, or as a paste.
    fn by_hand(text: &str, pasted: bool) {
        let client = |args: &[&str]| super::super::tmux_client::run_ok(args).unwrap();
        if pasted {
            client(&["set-buffer", "-b", "hand", "--", text]);
            client(&["paste-buffer", "-p", "-d", "-b", "hand", "-t", SESSION]);
        } else {
            client(&["send-keys", "-t", SESSION, "-l", text]);
        }
    }

    #[test]
    fn text_that_comes_in_after_the_look_is_neither_pasted_onto_nor_sent() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "slow");
        // An earlier message that reads like the box.
        assert_eq!(tmux::type_line(SESSION, "message"), Ok(()));
        by_hand("message", false);
        until("it shows", || {
            tmux::input_draft(SESSION).as_deref() == Some("message")
        });
        assert_eq!(tmux::type_line(SESSION, "message"), Ok(()));
        std::fs::remove_file(agent.log()).unwrap();

        let paste = format!("send-keys -t {SESSION} -l ours");
        let enter = format!("send-keys -t {SESSION} Enter");
        let long = "mine ".repeat(200);
        let draft = || tmux::input_draft(SESSION).unwrap();
        for (text, pasted) in [("mine", false), ("mine", true), (long.as_str(), true)] {
            let empty = Look::at(SESSION).unwrap();
            by_hand(text, pasted);
            until("it shows", || !draft().is_empty());
            let theirs = draft();
            assert_eq!(empty.act(SESSION, "", &paste, &[]), Ok(false));
            for ours in ["ours", &"ours ".repeat(200)] {
                let sent = tmux::type_line(SESSION, ours);
                assert!(matches!(sent, Err(Unsent::Nothing(_))), "{sent:?}");
            }
            std::thread::sleep(POLL * 3);
            assert_eq!(draft(), theirs);
            tmux::send_keys(SESSION, "C-u").unwrap();
            until("it is gone", || draft().is_empty());

            for ours in ["ours", &"ours ".repeat(30), &"ours ".repeat(200)] {
                let ours = ours.trim();
                let shown = tmux::type_text(SESSION, ours).unwrap();
                let full = Look::at(SESSION).unwrap();
                by_hand(text, pasted);
                until("it shows", || draft() != shown);
                assert_eq!(full.act(SESSION, "", &enter, &[]), Ok(false));
                tmux::send_keys(SESSION, "C-u").unwrap();
                until("it is gone", || draft().is_empty());
            }
        }
        assert_eq!(agent.got(), "");
    }

    #[test]
    fn a_paste_that_beats_ours_to_the_box_is_not_sent_with_it() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "crowded");
        for ours in ["ours", &"ours ".repeat(200)] {
            let sent = tmux::type_line(SESSION, ours);
            assert!(matches!(sent, Err(Unsent::Typed(_))), "{sent:?}");
            assert_eq!(agent.got(), "");
            tmux::send_keys(SESSION, "C-u").unwrap();
            until("it is gone", || {
                tmux::input_draft(SESSION).as_deref() == Some("")
            });
        }
    }

    #[test]
    fn an_enter_without_effect_is_unknown_and_not_pressed_again() {
        let tmux = Private::new();
        let agent = Agent::new();
        agent.start(SESSION, tmux.dir().to_str().unwrap(), "deaf");
        let long = "again ".repeat(500);
        let sent = tmux::type_line(SESSION, &long);
        assert!(matches!(sent, Err(Unsent::Unknown(_))), "{sent:?}");
        assert_eq!(agent.got(), "ENTER\n");
        let other = tmux::type_line(SESSION, "else");
        assert!(matches!(other, Err(Unsent::Nothing(_))), "{other:?}");
        let again = tmux::type_line(SESSION, &long);
        assert!(
            matches!(again, Err(Unsent::Unknown(_))),
            "its own text is known: {again:?}"
        );
        assert_eq!(agent.got(), "ENTER\nENTER\n");
    }

    #[test]
    fn text_left_at_the_shell_does_not_run_with_the_agent() {
        let tmux = Private::new();
        let dir = tmux.dir().to_str().unwrap();
        tmux::create_session(SESSION, Some(dir), &metadata(dir)).unwrap();
        shell_ready(SESSION, Instant::now() + PATIENCE.shell).unwrap();
        let ran = tmux.dir().join("ran");
        let left = format!("touch {}; ", ran.display());
        tmux::send_keys(SESSION, &left).unwrap();
        until("it waits", || {
            prompt::screen(SESSION).unwrap().contains("touch")
        });
        let agent = Agent::new();
        agent.start(SESSION, dir, "slow");
        assert_eq!(tmux::type_line(SESSION, "hello"), Ok(()));
        assert!(!ran.exists());
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn repo_with_worktree(dir: &Path) -> (PathBuf, WorktreeCreateResult) {
        let repo = dir.join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join(".gitignore"), "ignored\n").unwrap();
        git(&repo, &["add", ".gitignore"]);
        git(&repo, &["commit", "-q", "-m", "one"]);
        let made = worktree(&repo);
        (repo, made)
    }

    fn worktree(repo: &Path) -> WorktreeCreateResult {
        let config = WorktreeConfig {
            branch: Some("wt/issue-5".into()),
            ..Default::default()
        };
        create_worktree(repo.to_str().unwrap(), "issue-5", &config, None).unwrap()
    }

    #[test]
    fn a_missing_agent_leaves_no_session_worktree_or_branch() {
        let tmux = Private::new();
        let (repo, made) = repo_with_worktree(tmux.dir());
        let at = repo.to_str().unwrap();
        let path = made.path.clone();
        let meta = metadata(&path);
        let missing = || Ok("env /nowhere/claude 'it'\\''s'".to_string());

        let started = Instant::now();
        let fresh = Some(Fresh::new(made));
        let why = start_worker(at, &path, fresh, &meta, missing()).unwrap_err();
        assert!(
            why.contains("No such file") && why.contains("no session, worktree"),
            "{why}"
        );
        assert!(
            started.elapsed() < PATIENCE.agent,
            "a command that ended is not waited out"
        );
        assert!(listed().is_none() && !Path::new(&path).exists());
        assert_eq!(git(&repo, &["branch", "--list", "wt/*"]), "");

        for work in ["note.txt", "ignored"] {
            let fresh = Some(Fresh::new(worktree(&repo)));
            std::fs::write(Path::new(&path).join(work), "work").unwrap();
            let why = start_worker(at, &path, fresh, &meta, missing()).unwrap_err();
            assert!(why.contains("is kept") && why.contains(work), "{why}");
            assert!(listed().is_none() && Path::new(&path).join(work).exists());
            std::fs::remove_file(Path::new(&path).join(work)).unwrap();
            git(&repo, &["worktree", "remove", &path]);
            git(&repo, &["branch", "-D", "wt/issue-5"]);
        }

        let fresh = Fresh::new(worktree(&repo));
        git(
            Path::new(&path),
            &["commit", "-q", "--allow-empty", "-m", "work"],
        );
        assert!(fresh.undo(at).is_err_and(|e| e.contains("new commits")));
        assert!(Path::new(&path).exists());
    }

    #[test]
    fn an_agent_that_exits_at_once_is_a_failed_start() {
        let tmux = Private::new();
        let agent = Agent::new();
        let dir = tmux.dir().to_str().unwrap();
        let why = start(dir, &metadata(dir), &agent.command("exits"), &HASTY).unwrap_err();
        assert!(
            why.why.contains("not logged in") && !why.session_left,
            "{why:?}"
        );
        assert!(listed().is_none());
    }

    #[test]
    fn a_session_left_half_started_is_listed_as_failed() {
        let tmux = Private::new();
        let dir = tmux.dir().to_str().unwrap();
        tmux::create(
            SESSION,
            Some(dir),
            &metadata(dir),
            &[(ENV_LAUNCH, STARTING)],
        )
        .unwrap();
        let mut half = listed().unwrap();
        assert_eq!(state(&half), "Starting");
        assert!(is_starting(&half));
        half.created = 1;
        assert_eq!(state(&half), "Failed");
        assert!(!is_starting(&half));
        assert_eq!(half.metadata.unwrap().worktree.as_deref(), Some(dir));

        let why = start(dir, &metadata(dir), "true", &PATIENCE).unwrap_err();
        assert!(why.why.contains("already exists") && !why.session_left);
        assert!(listed().is_some(), "another start's session stays");
    }

    #[test]
    fn a_worktree_stays_while_its_session_may_still_run() {
        let dir = tempfile::tempdir().unwrap();
        let _tmux = StandIn::new(NEVER);
        let (repo, made) = repo_with_worktree(dir.path());
        let (path, meta) = (made.path.clone(), metadata(&made.path));
        let fresh = Some(Fresh::new(made));
        let run = Ok("claude".to_string());
        let why = start_worker(repo.to_str().unwrap(), &path, fresh, &meta, run).unwrap_err();
        assert!(
            why.contains("not answering") && why.contains("are left"),
            "{why}"
        );
        assert!(Path::new(&path).exists());
    }
}
