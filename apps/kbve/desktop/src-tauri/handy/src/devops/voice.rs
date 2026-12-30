//! The voice layer <V>: a lean Claude Code turn per thing the owner says in Discord,
//! answered aloud, and the master's replies queued here until they can be spoken.

use super::relay::state_dir;
use super::role::VOICE_SESSION;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

const MODEL: &str = "sonnet";
/// A conversation is started afresh after this many turns or this long idle, so the
/// context resent with each turn stays small.
const MAX_TURNS: u32 = 30;
const IDLE_SECS: u64 = 60 * 60;

pub const PROMPT: &str = "You are Amy, the KBVE voice. You hear the owner over Discord \
and everything you write is read aloud. Answer in one short spoken sentence, two at most and \
under thirty words in all; give the answer first and leave detail until the owner asks for it. \
Use plain words, no markdown, no lists, no code, every number written out in full words as it is said, never as digits or in \
pairs (merge request 1190 is \"merge request one thousand one hundred and ninety\", issue 96 \
is \"issue ninety-six\"). You may only run handy commands. To answer a question about \
the work, read it yourself, quickest first: `handy counts` for how many merge requests and \
issues are open, `handy list` for what is at work, `handy usage`, `handy capacity`, `handy \
inbox`, `handy peek <session>`; `handy mrs` takes most of a minute, so use it only when asked \
what each merge request needs. `handy list` is what is running now, and its last line \
counts the workers, reviewers and master; a session's screen \
from `handy peek` is its history, so a count or state read there may be hours old and is \
never reported as current. Anything that changes work (merging, starting or \
stopping workers, taking over, closing, skipping) is the master's to do: when the owner's \
request is clear, pass it on at once with `handy tell <what the owner wants>` and say in one \
sentence what went to the master; ask back only when you are unsure what they meant. A line starting \
[master] is the master's reply to the owner: say its point in a sentence or two. Never claim \
something was done unless a command showed it.";

const OWNER_MAY: &str = " When the owner wants something looked into rather than changed, run \
`handy research <the question, in full>` and say it has started; its tickets wait for the owner. \
`handy approve` lists the tickets waiting. When the owner names one by number to approve, run \
`handy approve <issue>`; never approve one they did not name.";

/// Names who asked, for `handy research`.
pub const ASKED_BY: &str = "HANDY_ASKED_BY";

/// Whose words a turn carries; it decides what the turn may run and which conversation it joins.
#[derive(Clone, Debug, PartialEq)]
pub enum Speaker {
    Owner,
    Staff {
        discord_id: String,
        name: String,
    },
    /// The master or an app line, spoken to the owner; never an order.
    Relay,
}

impl Speaker {
    fn role(&self) -> &'static str {
        match self {
            Speaker::Owner => "voice",
            Speaker::Staff { .. } | Speaker::Relay => "staff",
        }
    }

    fn prompt(&self) -> String {
        match self {
            Speaker::Staff { name, .. } => format!(
                "{PROMPT} The person speaking now is not the owner but {name}, KBVE staff: answer \
them as you would the owner. They may ask questions, and may ask for something to be looked into: \
run `handy research <the question, in full>` and say it has started and its tickets wait for the \
owner. Anything else that changes work is the owner's to ask for: say so, pass nothing on, and \
never read them a session's screen."
            ),
            _ => format!("{PROMPT}{OWNER_MAY}"),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Conversation {
    id: String,
    turns: u32,
    last: u64,
    /// The prompt it began under; a changed prompt starts a new conversation.
    #[serde(default)]
    prompt: u64,
}

fn prompt_mark(prompt: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    prompt.hash(&mut h);
    h.finish()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn dir() -> Result<PathBuf, String> {
    let d = state_dir().map_err(|e| e.to_string())?.join("voice");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// The session to resume, or a fresh one; the bool is true when it already exists.
fn conversation(path: &Path, at: u64, mark: u64) -> (Conversation, bool) {
    let saved: Option<Conversation> = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    match saved {
        Some(c)
            if c.turns < MAX_TURNS && at.saturating_sub(c.last) < IDLE_SECS && c.prompt == mark =>
        {
            (c, true)
        }
        _ => (
            Conversation {
                id: uuid::Uuid::new_v4().to_string(),
                turns: 0,
                last: at,
                prompt: mark,
            },
            false,
        ),
    }
}

fn claude_bin() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    [
        "/opt/homebrew/bin/claude".to_string(),
        "/usr/local/bin/claude".to_string(),
        format!("{home}/.local/bin/claude"),
        format!("{home}/.claude/local/claude"),
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .unwrap_or_else(|| PathBuf::from("claude"))
}

/// Where a turn's words stay: the owner's in a saved session, staff's in no file at all.
fn kept_in(speaker: &Speaker, session: &str, resume: bool) -> Vec<String> {
    match speaker {
        Speaker::Staff { .. } => vec!["--no-session-persistence".to_string()],
        _ => vec![
            if resume { "--resume" } else { "--session-id" }.to_string(),
            session.to_string(),
        ],
    }
}

/// What staff said lately and her answers, by Discord id: in memory only.
struct StaffTalk(BTreeMap<String, Talk>);

#[derive(Default)]
struct Talk {
    turns: VecDeque<(String, String)>,
    last: u64,
}

static STAFF: Mutex<StaffTalk> = Mutex::new(StaffTalk(BTreeMap::new()));

impl StaffTalk {
    fn drop_idle(&mut self, at: u64) {
        self.0.retain(|_, t| at.saturating_sub(t.last) < IDLE_SECS);
    }

    fn with_earlier(&mut self, discord_id: &str, text: &str, at: u64) -> String {
        self.drop_idle(at);
        let Some(talk) = self.0.get(discord_id) else {
            return text.to_string();
        };
        let earlier: String = talk
            .turns
            .iter()
            .map(|(said, reply)| format!("They said: {said}\nYou answered: {reply}\n"))
            .collect();
        format!("Earlier in this conversation:\n{earlier}\nNow they say: {text}")
    }

    fn keep(&mut self, discord_id: &str, text: &str, reply: &str, at: u64) {
        let talk = self.0.entry(discord_id.to_string()).or_default();
        talk.turns.push_back((text.to_string(), reply.to_string()));
        while talk.turns.len() > MAX_TURNS as usize {
            talk.turns.pop_front();
        }
        talk.last = at;
    }

    fn forget(&mut self, discord_id: Option<&str>) {
        match discord_id {
            Some(id) => drop(self.0.remove(id)),
            None => self.0.clear(),
        }
    }
}

fn staff() -> MutexGuard<'static, StaffTalk> {
    STAFF.lock().unwrap_or_else(|e| e.into_inner())
}

/// Drops the conversation of one member of staff, or of all of them.
pub fn forget_staff(discord_id: Option<&str>) {
    staff().forget(discord_id);
}

pub fn forget_idle_staff() {
    staff().drop_idle(now());
}

fn args(kept_in: Vec<String>, prompt: &str, text: &str) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--model",
        MODEL,
        "--effort",
        "low",
        "--output-format",
        "json",
        "--system-prompt",
        prompt,
        "--tools",
        "Bash",
        "--allowedTools",
        "Bash(handy *)",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.extend(kept_in);
    a.push(text.to_string());
    a
}

/// One turn: what was said (or a `[master]` line) in, the sentence to speak out.
pub fn ask(speaker: &Speaker, text: &str) -> Result<String, String> {
    let prompt = speaker.prompt();
    if let Speaker::Staff { discord_id, .. } = speaker {
        let said = staff().with_earlier(discord_id, text, now());
        let reply = turn(speaker, args(kept_in(speaker, "", false), &prompt, &said))?;
        staff().keep(discord_id, text, &reply, now());
        return Ok(reply);
    }
    let path = dir()?.join("conversation.json");
    let at = now();
    let (mut c, resume) = conversation(&path, at, prompt_mark(&prompt));
    let reply = turn(
        speaker,
        args(kept_in(speaker, &c.id, resume), &prompt, text),
    )?;
    c.turns += 1;
    c.last = at;
    let _ = std::fs::write(&path, serde_json::to_string(&c).unwrap_or_default());
    Ok(reply)
}

/// Runs claude once. Its errors can quote the turn and callers log them, so they carry sizes.
fn turn(speaker: &Speaker, args: Vec<String>) -> Result<String, String> {
    let dir = dir()?;
    let handy = super::master::handy_bin_dir().map_err(|e| e.to_string())?;
    let path_var = format!(
        "{}:/opt/homebrew/bin:/usr/local/bin:{}",
        handy.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut cmd = Command::new(claude_bin());
    cmd.env_remove(ASKED_BY);
    if let Speaker::Staff { name, .. } = speaker {
        cmd.env(ASKED_BY, name);
    }
    let out = cmd
        .args(args)
        .current_dir(&dir)
        .env("PATH", path_var)
        .env("HANDY_ROLE", speaker.role())
        .env("HANDY_SESSION", VOICE_SESSION)
        .output()
        .map_err(|e| format!("claude: {e}"))?;
    let reply: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| {
        format!(
            "claude gave no reply: {}, {} bytes of error output",
            out.status,
            out.stderr.len()
        )
    })?;
    if reply["is_error"].as_bool() == Some(true) {
        return Err(format!(
            "claude ended in an error: {}, status {}, {} bytes",
            reply["subtype"],
            reply["api_error_status"],
            reply["result"].as_str().unwrap_or_default().len()
        ));
    }
    Ok(reply["result"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_string())
}

/// The master's reply to the owner, kept until the Discord loop can speak it.
pub fn say_later(text: &str) -> Result<(), String> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir()?.join("outbox"))
        .map_err(|e| e.to_string())?;
    writeln!(
        f,
        "{}",
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    )
    .map_err(|e| e.to_string())
}

/// Marks a queued line that is spoken as written rather than through a voice turn.
pub const VERBATIM: &str = "[say]";
const LINES: &str = include_str!("voice_lines.txt");

/// `handy say <text>`, `handy say @<event> key=value ...` or `handy say --list`.
pub fn say(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        None => Err("say what? text, @<event> key=value ..., or --list".to_string()),
        Some("--list") => Ok(LINES
            .lines()
            .filter_map(event_line)
            .map(|(name, text)| format!("@{name}  {text}"))
            .collect::<Vec<_>>()
            .join("\n")),
        Some(_) => {
            let text = line_of(args)?;
            say_later(&format!("{VERBATIM} {text}"))?;
            Ok(format!("queued: {text}"))
        }
    }
}

/// The words of a line as typed: plain text, or `@<event> key=value ...` filled in.
pub fn line_of(args: &[String]) -> Result<String, String> {
    match args.first().and_then(|first| first.strip_prefix('@')) {
        Some(event) => event_text(event, &args[1..]),
        None => Ok(args.join(" ")),
    }
}

fn event_line(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (name, text) = line.split_once('=')?;
    Some((name.trim(), text.trim()))
}

fn event_text(event: &str, fields: &[String]) -> Result<String, String> {
    let (_, template) = LINES
        .lines()
        .filter_map(event_line)
        .find(|(name, _)| *name == event)
        .ok_or_else(|| format!("no event @{event}; see handy say --list"))?;
    let mut text = template.to_string();
    for field in fields {
        let (key, value) = field
            .split_once('=')
            .ok_or_else(|| format!("{field}: expected key=value"))?;
        text = text.replace(&format!("{{{key}}}"), value);
    }
    match text.find('{') {
        Some(at) => Err(format!("@{event} still needs {}", &text[at..])),
        None => Ok(text),
    }
}

/// Text as it should be heard: commit hashes (7 to 40 hex characters with a digit and a
/// letter) are dropped, with a preposition left dangling in front of one.
pub fn speakable(text: &str) -> String {
    let hash = regex::Regex::new(r"(?i)\b(?:(?:on|at|of|to|from|for)\s+)?([0-9a-f]{7,40})\b")
        .expect("hash pattern");
    let out = hash.replace_all(text, |c: &regex::Captures| {
        let h = &c[1];
        let looks_like_hash =
            h.chars().any(|ch| ch.is_ascii_digit()) && h.chars().any(|ch| ch.is_ascii_alphabetic());
        if looks_like_hash {
            String::new()
        } else {
            c[0].to_string()
        }
    });
    let spaced = regex::Regex::new(r"\s+([,;:.])|\s{2,}").expect("space pattern");
    spaced
        .replace_all(&out, |c: &regex::Captures| {
            c.get(1).map_or(" ".to_string(), |p| p.as_str().to_string())
        })
        .trim()
        .to_string()
}

/// An event's line from voice_lines.txt with its fields filled in.
pub fn event_line_for(event: &str, fields: &[(&str, String)]) -> Result<String, String> {
    let fields: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
    event_text(event, &fields)
}

/// The oldest queued reply, taken off the queue.
pub fn next_from_master() -> Option<String> {
    let path = dir().ok()?.join("outbox");
    let all = std::fs::read_to_string(&path).ok()?;
    let mut lines = all.lines().filter(|l| !l.trim().is_empty());
    let first = lines.next()?.to_string();
    let rest: Vec<&str> = lines.collect();
    let _ = std::fs::write(
        &path,
        if rest.is_empty() {
            String::new()
        } else {
            rest.join("\n") + "\n"
        },
    );
    Some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: u64 = 7;

    fn ranger() -> Speaker {
        Speaker::Staff {
            discord_id: "999".into(),
            name: "ranger".into(),
        }
    }

    #[test]
    fn a_typed_line_is_said_as_written_or_as_its_event() {
        let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(line_of(&words("hello  there")).unwrap(), "hello there");
        assert!(line_of(&words("@mr-merged mr=7")).unwrap().contains('7'));
        assert!(line_of(&words("@no-such-event")).is_err());
    }

    #[test]
    fn a_staff_turn_is_saved_in_no_session() {
        for resume in [false, true] {
            let a = args(kept_in(&ranger(), "id-1", resume), PROMPT, "hello");
            assert!(a.iter().any(|f| f == "--no-session-persistence"));
            for saved in ["--resume", "--session-id", "--continue", "id-1"] {
                assert!(!a.iter().any(|f| f == saved), "{saved}");
            }
            for speaker in [Speaker::Owner, Speaker::Relay] {
                let a = args(kept_in(&speaker, "id-1", resume), PROMPT, "hello");
                assert!(!a.iter().any(|f| f == "--no-session-persistence"));
                assert!(a.iter().any(|f| f == "id-1"));
            }
        }
    }

    #[test]
    fn staff_talk_is_carried_in_memory_and_dropped_at_its_end() {
        let mut s = StaffTalk(BTreeMap::new());
        assert_eq!(
            s.with_earlier("1", "what is at work", 100),
            "what is at work"
        );
        s.keep("1", "what is at work", "Two workers.", 100);
        s.keep("2", "hello", "Hi.", 100);
        let next = s.with_earlier("1", "and the reviewers?", 200);
        assert!(next.contains("They said: what is at work\nYou answered: Two workers."));
        assert!(next.ends_with("Now they say: and the reviewers?"));
        assert!(!next.contains("Hi."), "another's words are not passed on");

        s.forget(Some("1"));
        assert_eq!(s.with_earlier("1", "x", 200), "x");
        assert!(s.with_earlier("2", "x", 200).contains("Hi."));
        s.drop_idle(100 + IDLE_SECS);
        assert!(s.0.is_empty(), "an idle conversation has ended");

        for i in 0..MAX_TURNS + 5 {
            s.keep("1", &format!("said {i}."), "ok", 100);
        }
        assert_eq!(s.0["1"].turns.len(), MAX_TURNS as usize);
        assert!(!s.with_earlier("1", "x", 100).contains("said 4."));
        s.forget(None);
        assert!(s.0.is_empty());
    }

    #[test]
    fn staff_speak_with_their_own_role() {
        let staff = ranger();
        assert_eq!(staff.role(), "staff");
        assert_eq!(Speaker::Owner.role(), "voice");
        assert_eq!(Speaker::Relay.role(), "staff");
        assert!(staff.prompt().contains("ranger, KBVE staff"));
        assert!(!staff.prompt().contains("handy approve"));
        assert_eq!(Speaker::Relay.prompt(), Speaker::Owner.prompt());
    }

    #[test]
    fn a_conversation_is_resumed_until_long_or_idle() {
        let dir = std::env::temp_dir().join(format!("kbve-voice-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("c.json");
        let (fresh, resume) = conversation(&path, 1000, MARK);
        assert!(!resume);
        let saved = |turns, last| {
            let c = Conversation {
                id: fresh.id.clone(),
                turns,
                last,
                prompt: MARK,
            };
            std::fs::write(&path, serde_json::to_string(&c).unwrap()).unwrap();
        };
        saved(3, 1000);
        assert!(conversation(&path, 1500, MARK).1);
        saved(MAX_TURNS, 1000);
        assert!(!conversation(&path, 1500, MARK).1);
        saved(3, 1000);
        assert!(!conversation(&path, 1000 + IDLE_SECS, MARK).1);
        let old = Conversation {
            id: fresh.id.clone(),
            turns: 1,
            last: 1000,
            prompt: MARK ^ 1,
        };
        std::fs::write(&path, serde_json::to_string(&old).unwrap()).unwrap();
        assert!(
            !conversation(&path, 1100, MARK).1,
            "a changed prompt starts afresh"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_turn_is_lean_and_hookless() {
        let a = args(
            kept_in(&Speaker::Owner, "id-1", false),
            PROMPT,
            "what is at work",
        );
        let joined = a.join(" ");
        for flag in [
            "--strict-mcp-config",
            "--disable-slash-commands",
            "disableAllHooks",
            "Bash(handy *)",
            "--session-id id-1",
        ] {
            assert!(joined.contains(flag), "{flag}");
        }
        assert_eq!(a.last().unwrap(), "what is at work");
        assert!(args(kept_in(&Speaker::Owner, "id-1", true), PROMPT, "x")
            .join(" ")
            .contains("--resume id-1"));
    }

    #[test]
    fn hashes_are_not_read_aloud() {
        assert_eq!(
            speakable("Clean review, green pipeline on ea0d8dc5; auto mode blocked merge 1227."),
            "Clean review, green pipeline; auto mode blocked merge 1227."
        );
        assert_eq!(speakable("commit 3c9c97d9d landed"), "commit landed");
        assert_eq!(
            speakable("merge request 1143 on decade"),
            "merge request 1143 on decade"
        );
        assert_eq!(speakable("seed 1234567 stays"), "seed 1234567 stays");
    }

    #[test]
    fn an_event_line_is_filled_in_and_every_event_is_well_formed() {
        assert_eq!(
            event_text("mr-merged", &["mr=1143".to_string()]).unwrap(),
            "Merge request 1143 is merged."
        );
        assert!(event_text("mr-merged", &[]).unwrap_err().contains("{mr}"));
        assert!(event_text("nope", &[]).is_err());
        assert!(event_text("test", &["oops".to_string()]).is_err());
        let events: Vec<_> = LINES.lines().filter_map(event_line).collect();
        assert!(events.len() > 1);
        for (name, text) in events {
            assert!(
                !name.is_empty() && !name.contains(' ') && !text.is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn replies_from_the_master_wait_in_order() {
        say_later("first\nline").unwrap();
        say_later("second").unwrap();
        assert_eq!(next_from_master().as_deref(), Some("first line"));
        assert_eq!(next_from_master().as_deref(), Some("second"));
        assert_eq!(next_from_master(), None);
    }
}
