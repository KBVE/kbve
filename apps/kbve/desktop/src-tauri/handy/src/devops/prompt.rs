//! Typing a message to an agent. Nothing is typed unless the agent itself is at its prompt.

use super::{tmux, tmux_client as client};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::time::{Duration, Instant};

const PANE: &str = "#{pane_current_command}|||#{HANDY_AGENT_TYPE}|||#{cursor_x},#{cursor_y}";
/// How long an agent that is drawing its screen may show no prompt.
const REDRAW: Duration = Duration::from_secs(3);
/// How long an agent on a loaded machine may take to show what was typed.
const SHOW: Duration = Duration::from_secs(5);
/// How long it may take to clear its box after Enter.
const SENT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(100);
/// How long a sender waits for another to finish, which the limits above keep to about this.
const TURN: Duration = Duration::from_secs(30);
/// Bytes of a message in one tmux command, which takes 16 KB with its condition.
const CHUNK: usize = 8000;
/// Bytes of a condition that leave room for its keys.
const CONDITION: usize = 15000;
/// Said by tmux when it did not press the keys.
const REFUSED: &str = "refused";
/// The lines [`is_marked`] finds, for tmux.
const MARKED: &str = r"^( |│)*(❯|›|●) *[0-9]+\.|^( |│)+❯";
/// Ends Claude's empty box. macOS tmux cuts it in half at the end of a line, and no pattern
/// matches that line then.
const NBSP: char = '\u{a0}';
/// On a session, a message that waits in its box and how the box showed it.
const ENV_WAITING: &str = "HANDY_WAITING";

/// Why a message was not reported as sent.
#[derive(Debug, PartialEq)]
pub enum Unsent {
    /// Not typed, or nothing shows that it was.
    Nothing(String),
    /// It was typed, and Enter was not pressed.
    Typed(String),
    /// Enter was pressed, and the screen does not tell whether it was sent.
    Unknown(String),
}

impl std::fmt::Display for Unsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unsent::Nothing(why) => write!(f, "not sent: {why}"),
            Unsent::Typed(why) => write!(f, "typed but not sent, Enter was not pressed: {why}"),
            Unsent::Unknown(why) => write!(
                f,
                "unknown whether it was sent: {why}; look with `handy peek` before sending it again"
            ),
        }
    }
}

impl From<Unsent> for String {
    fn from(e: Unsent) -> String {
        e.to_string()
    }
}

/// How far a message or an answer from the app got.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum Delivery {
    Sent,
    /// Safe to send again.
    NotSent(String),
    Unknown(String),
}

impl From<Result<(), Unsent>> for Delivery {
    fn from(sent: Result<(), Unsent>) -> Self {
        match sent {
            Ok(()) => Delivery::Sent,
            Err(Unsent::Nothing(why)) => Delivery::NotSent(why),
            Err(Unsent::Typed(why)) => {
                Delivery::NotSent(format!("it was typed, but Enter was not pressed: {why}"))
            }
            Err(Unsent::Unknown(why)) => Delivery::Unknown(why),
        }
    }
}

/// A dialog that waits on a choice, as the screen shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SessionChoice {
    pub question: Vec<String>,
    /// Empty when the dialog has no numbers to press.
    pub options: Vec<ChoiceOption>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ChoiceOption {
    pub number: u8,
    pub label: String,
}

/// The right to type to a session, held from the first look at it until Enter has worked. The
/// kernel frees it when its process dies. Unlocked explicitly, as a child forked meanwhile holds
/// a copy of the file.
pub(crate) struct Typing(std::fs::File);

impl Typing {
    /// `None` when another sender still has it after `patience`.
    pub(crate) fn start(session: &str, patience: Duration) -> Result<Option<Self>, String> {
        // Beside the socket: whoever reaches the session finds the same file.
        let ask = ["display-message", "-p", "-t", &exact(session)];
        let out = client::run_ok(&[&ask[..], &["#{socket_path}"]].concat())?;
        let socket = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !std::path::Path::new(&socket).is_absolute() {
            return Err(format!("{session} is not running, or could not be read"));
        }
        let name = session.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_");
        let file = std::fs::File::create(format!("{socket}.typing-{name}"));
        let file = file.map_err(|e| format!("no lock for {session}: {e}"))?;
        let deadline = Instant::now() + patience;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(Typing(file))),
                Err(std::fs::TryLockError::Error(e)) => {
                    return Err(format!("no lock for {session}: {e}"));
                }
                Err(_) if Instant::now() >= deadline => return Ok(None),
                Err(_) => std::thread::sleep(POLL),
            }
        }
    }
}

impl Drop for Typing {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Whose prompt a pane shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Claude,
    Codex,
    Other,
}

impl Kind {
    fn of(command: &str, agent_type: &str) -> Self {
        if command.starts_with("claude") || is_version(command) {
            return Kind::Claude;
        }
        match agent_type.to_ascii_lowercase().as_str() {
            "codex" | "openai" => Kind::Codex,
            "" | "claude" => Kind::Claude,
            support if support.starts_with("support-") => Kind::Claude,
            _ => Kind::Other,
        }
    }
}

/// The text in an input box.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Draft {
    pub text: String,
    /// The box shows only its last lines.
    cut: bool,
    /// Its first line as shown.
    first: String,
    /// Empty lines in it: an Enter that was taken for a line break leaves one.
    blank: usize,
    /// Its first and last line on the screen, counted from 0.
    rows: [usize; 2],
}

impl Draft {
    fn new(text: &str, first: &str) -> Self {
        Draft {
            text: text.trim().to_string(),
            first: first.trim_end().to_string(),
            ..Draft::default()
        }
    }

    /// From the lines of a box, the first without its mark.
    fn of(lines: &[&str], first: &str, cut: bool) -> Self {
        let full = lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty());
        let text = full.collect::<Vec<_>>().join(" ");
        Draft {
            blank: lines.iter().filter(|l| l.trim().is_empty()).count(),
            cut,
            ..Draft::new(&text, first)
        }
    }

    fn on(self, first: usize, lines: usize) -> Self {
        let rows = [first, first + lines.saturating_sub(1)];
        Draft { rows, ..self }
    }

    /// Whether this is `line` and nothing else. A long paste shows as `[Pasted text #1]`, which
    /// stands for anything, so a `folded` one counts only in a box that was empty before, and
    /// only one: a second is someone else's.
    fn holds(&self, line: &str, folded: bool) -> bool {
        let (text, line) = (bare(&self.text), bare(line));
        if text.is_empty() || text == line {
            return !text.is_empty();
        }
        if self.cut && line.ends_with(&text) {
            return true;
        }
        folded
            && folds(&text).any(|(before, after)| {
                let rest = if self.cut {
                    line.split_once(before).map(|(_, rest)| rest)
                } else {
                    line.strip_prefix(before)
                };
                rest.is_some_and(|rest| rest.len() > after.len() && rest.ends_with(after))
            })
    }
}

fn bare(s: &str) -> String {
    s.split_whitespace().collect()
}

/// The text before and after each mark that agents put for a long paste.
fn folds(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let marks = ["[Pasted", "[...Truncated"];
    let starts = marks.into_iter().flat_map(|m| text.match_indices(m));
    starts.filter_map(|(at, _)| {
        let end = at + text[at..].find(']')?;
        Some((&text[..at], &text[end + 1..]))
    })
}

#[derive(Debug, PartialEq)]
enum Prompt {
    Box(Draft),
    /// A dialog that waits on a choice.
    Choice,
}

/// The program in front in a session's pane.
pub(super) struct Pane {
    pub command: String,
    kind: Kind,
    /// Column and row, counted from 0.
    cursor: Option<(usize, usize)>,
}

impl Pane {
    pub(super) fn of(session: &str) -> Result<Self, String> {
        let out = client::run_ok(&["display-message", "-p", "-t", &exact(session), PANE])?;
        let out = String::from_utf8_lossy(&out.stdout);
        let mut parts = out.trim().split("|||");
        let command = parts.next().unwrap_or_default();
        let agent_type = parts.next().unwrap_or_default();
        let at = parts.next().and_then(|at| at.split_once(','));
        if command.is_empty() {
            return Err(format!("{session} is not running, or could not be read"));
        }
        Ok(Pane {
            command: command.to_string(),
            kind: Kind::of(command, agent_type),
            cursor: at.and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))),
        })
    }

    fn must_be_agent(&self, session: &str) -> Result<(), String> {
        if self.is_agent() {
            return Ok(());
        }
        Err(format!(
            "no agent is running in {session}, only {}",
            self.command
        ))
    }

    pub(super) fn is_agent(&self) -> bool {
        is_agent(&self.command)
    }

    pub(super) fn is_claude(&self) -> bool {
        self.kind == Kind::Claude
    }

    /// Whether the agent shows its input box or a choice.
    pub(super) fn shows_prompt(&self, screen: &str) -> bool {
        prompt_in(self.kind, screen).is_some()
    }
}

/// A target that matches this session only; tmux takes a bare name for a prefix too.
fn exact(session: &str) -> String {
    format!("={session}:")
}

/// Claude's own binary is named after its version.
fn is_version(command: &str) -> bool {
    command.starts_with(|c: char| c.is_ascii_digit())
        && command
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '_')
}

/// Whether a program is one of our agents or what runs one.
fn is_agent(command: &str) -> bool {
    const NAMES: [&str; 9] = [
        "claude", "codex", "gemini", "agy", "aider", "ollama", "node", "python", "docker",
    ];
    let command = command.to_ascii_lowercase();
    is_version(&command)
        || NAMES.iter().any(|n| command.starts_with(n))
        || command.contains("docker")
}

pub(super) fn screen(session: &str) -> Result<String, String> {
    let out = client::run_ok(&["capture-pane", "-e", "-p", "-t", &exact(session)])?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn is_numbered(line: &str, marks: &[char]) -> bool {
    let line = line.trim_start_matches(['│', ' ']);
    let Some(rest) = line.strip_prefix(marks) else {
        return false;
    };
    let rest = rest.trim_start_matches(' ');
    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    after.len() < rest.len() && after.starts_with('.')
}

/// Whether a line is the selected one of a dialog: `❯ 1. Yes`, or ` ❯ No, exit`.
fn is_marked(line: &str) -> bool {
    let inner = line.trim_start_matches(['│', ' ']);
    is_numbered(line, &['❯', '›', '●']) || (inner.len() < line.len() && inner.starts_with('❯'))
}

/// The number and label of an option line, marked or not. One digit only: a key is one digit.
fn option_in(line: &str) -> Option<(u8, &str)> {
    let line = line.trim_matches(['│', ' ', NBSP]);
    let line = line.trim_start_matches(['❯', '›', '●', ' ', NBSP]);
    let (number, label) = line.split_once('.')?;
    let digit = number.len() == 1 && number != "0";
    Some((number.parse().ok().filter(|_| digit)?, label.trim()))
}

/// A dialog and the screen it was read from.
pub(super) struct Dialog {
    choice: SessionChoice,
    screen: Vec<String>,
    /// From the rule above the question to the last option, counted from 0.
    rows: [usize; 2],
    /// Whether the rule above the question is on the screen.
    whole: bool,
}

impl Dialog {
    /// Without colours: links and dim text would not read as tmux compares them.
    fn of(session: &str) -> Result<Option<Self>, String> {
        let out = client::run_ok(&["capture-pane", "-p", "-t", &exact(session)])?;
        Ok(dialog_in(&String::from_utf8_lossy(&out.stdout)))
    }

    /// A tmux condition: each of its lines still reads as it did, to the letter, or why that
    /// could not be told: tmux finds only the first line that matches, so a line that stands
    /// higher up as well could change unseen. Empty lines and repeated signs are left out.
    fn unchanged(&self) -> Result<String, String> {
        let mut all = Vec::new();
        for row in self.rows[0]..=self.rows[1] {
            let line = self.screen[row].trim_end_matches(' ');
            if line.chars().all(is_drawn) {
                continue;
            }
            // tmux on macOS cuts these last bytes off, and no pattern matches the rest.
            let cut = line.ends_with(|c: char| {
                let mut bytes = [0; 4];
                let last = c.encode_utf8(&mut bytes).bytes().next_back();
                !c.is_ascii() && matches!(last, Some(0x85 | 0xa0))
            });
            let same = |l: &String| l.trim_end_matches(' ') == line;
            let first = self.screen.iter().position(same);
            if cut || first != Some(row) {
                if line.contains(char::is_alphanumeric) {
                    let line = line.trim();
                    return Err(format!("a change of its line \"{line}\" could go unseen"));
                }
                continue;
            }
            all.push(format!("#{{==:#{{C/r:^{}$}},{}}}", exactly(line), row + 1));
        }
        Ok(both(&all))
    }
}

/// One tmux condition of all, nested as little as can be: tmux limits the depth.
fn both(all: &[String]) -> String {
    match all {
        [] => "1".to_string(),
        [one] => one.clone(),
        _ => {
            let (a, b) = all.split_at(all.len() / 2);
            format!("#{{&&:{},{}}}", both(a), both(b))
        }
    }
}

/// A tmux pattern for this text alone, inside a format.
fn exactly(text: &str) -> String {
    let mut pattern = String::new();
    for c in text.chars() {
        match c {
            '#' | ',' | '}' => pattern.push('#'),
            '\\' | '^' | '$' | '.' | '[' | '(' | ')' | '|' | '*' | '+' | '?' | '{' => {
                pattern.push('\\');
            }
            _ => {}
        }
        pattern.push(c);
    }
    pattern
}

/// Whether a character only frames a dialog.
fn is_drawn(c: char) -> bool {
    c == ' ' || c == NBSP || ('\u{2500}'..='\u{257f}').contains(&c)
}

/// The dialog around the last marked line.
fn dialog_in(screen: &str) -> Option<Dialog> {
    let lines: Vec<String> = screen.lines().map(tmux::shown_text).collect();
    let marked = lines.iter().rposition(|l| is_marked(l))?;
    let mut first = marked;
    let mut bottom = marked;
    let mut options: Vec<ChoiceOption> = Vec::new();
    if let Some((mut number, _)) = option_in(&lines[marked]) {
        while number > 1 {
            let mut above = lines[..first].iter();
            first = above.rposition(|l| option_in(l).is_some_and(|(n, _)| n == number - 1))?;
            number -= 1;
        }
        let mut goes_on = false;
        for (row, line) in lines.iter().enumerate().skip(first) {
            let text = line.trim_matches(['│', ' ', NBSP]);
            match option_in(line) {
                Some((number, label)) if usize::from(number) == options.len() + 1 => {
                    let label = label.to_string();
                    options.push(ChoiceOption { number, label });
                    bottom = row;
                    goes_on = true;
                }
                _ if !text.contains(char::is_alphanumeric) => goes_on = false,
                _ if goes_on => {
                    let label = &mut options.last_mut()?.label;
                    label.push(' ');
                    label.push_str(text);
                    bottom = row;
                }
                _ => {}
            }
        }
    }
    let rule = |l: &String| l.trim().starts_with(['─', '╭']);
    let rule = lines[..first].iter().rposition(rule);
    let top = rule.unwrap_or_default();
    let asked = lines[rule.map_or(0, |r| r + 1)..first].iter();
    let asked = asked.map(|l| l.trim_matches(['│', ' ', NBSP]));
    let question = asked.filter(|l| !l.chars().all(is_drawn));
    let question = question.map(str::to_string).collect();
    Some(Dialog {
        choice: SessionChoice { question, options },
        screen: lines,
        rows: [top, bottom],
        whole: rule.is_some(),
    })
}

fn prompt_in(kind: Kind, screen: &str) -> Option<Prompt> {
    let lines: Vec<String> = screen.lines().map(tmux::typed_text).collect();
    let mut last = lines.iter().rev().filter(|l| !l.trim().is_empty());
    match kind {
        Kind::Claude => box_in(screen).map(Prompt::Box).or_else(|| {
            let choice = last.take(20).any(|l| is_marked(l));
            choice.then_some(Prompt::Choice)
        }),
        Kind::Codex => {
            let first = last.position(|l| l.starts_with('›')).filter(|n| *n < 12)?;
            let (from, text) = filled_from_end(&lines, first);
            if is_numbered(text[0], &['›']) {
                return Some(Prompt::Choice);
            }
            let text = text.iter().take_while(|l| !l.trim().is_empty());
            let text: Vec<&str> = text.map(|l| l.trim_start_matches('›')).collect();
            let draft = Draft::of(&text, &format!("›{}", text[0]), false);
            Some(Prompt::Box(draft.on(from, text.len())))
        }
        Kind::Other => {
            if last.clone().take(20).any(|l| is_numbered(l, &['●', '❯'])) {
                return Some(Prompt::Choice);
            }
            let inner = |l: &str| l.trim_matches(['│', ' ', '\u{a0}']).to_string();
            let first = last
                .position(|l| inner(l).starts_with('>'))
                .filter(|n| *n < 12)?;
            let (from, shown) = filled_from_end(&lines, first);
            let text = shown.iter().map(|l| inner(l));
            let text = text.take_while(|l| !l.is_empty() && !l.starts_with(['╰', '─', '▀']));
            let text: Vec<String> = text.collect();
            let rows = text.len();
            let text = text.join(" ");
            let text = text.trim_start_matches('>').trim();
            // Gemini's and Ollama's hints are coloured, not dim.
            let hint = ["Type your message", "Send a message"];
            let empty = hint.iter().any(|h| text.starts_with(h));
            let draft = Draft::new(if empty { "" } else { text }, shown[0]);
            Some(Prompt::Box(draft.on(from, rows)))
        }
    }
}

/// The lines from the `n`th filled one from the end on, and where they start.
fn filled_from_end(lines: &[String], n: usize) -> (usize, Vec<&str>) {
    let filled = (0..lines.len())
        .rev()
        .filter(|&i| !lines[i].trim().is_empty());
    let from = filled.clone().nth(n).unwrap_or_default();
    (from, lines[from..].iter().map(String::as_str).collect())
}

/// Claude's input box: the lines between the screen's last two rules, the first starting `❯`,
/// or cut off under a rule like `─── ↑ 3 more ───`.
pub(super) fn box_in(screen: &str) -> Option<Draft> {
    let owned: Vec<String> = screen.lines().map(tmux::typed_text).collect();
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let rules: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i].starts_with('─'))
        .collect();
    let [.., top, bottom] = rules[..] else {
        return None;
    };
    let mut shown = lines[top + 1..bottom].to_vec();
    let first = *shown.first()?;
    let cut = lines[top].contains('↑');
    match first.strip_prefix('❯') {
        Some(rest) => shown[0] = rest,
        None if cut => {}
        None => return None,
    }
    Some(Draft::of(&shown, first, cut).on(top + 1, shown.len()))
}

/// The lines above the last rule, when a box taller than the screen has pushed its top out.
fn tall_box_in(screen: &str) -> Option<Draft> {
    let owned: Vec<String> = screen.lines().map(tmux::typed_text).collect();
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let bottom = lines.iter().position(|l| l.starts_with('─'))?;
    let first = lines[..bottom].iter().find(|l| !l.trim().is_empty())?;
    Some(Draft::of(&lines[..bottom], first, true))
}

/// One reading of an agent's screen. Keys go in only while the screen still answers to it.
pub(super) struct Look {
    kind: Kind,
    command: String,
    cursor: Option<(usize, usize)>,
    screen: String,
    prompt: Option<Prompt>,
}

impl Look {
    pub(super) fn at(session: &str) -> Result<Self, String> {
        let pane = Pane::of(session)?;
        pane.must_be_agent(session)?;
        let screen = screen(session)?;
        Ok(Look {
            prompt: prompt_in(pane.kind, &screen),
            kind: pane.kind,
            command: pane.command,
            cursor: pane.cursor,
            screen,
        })
    }

    fn is_empty_box(&self) -> bool {
        matches!(&self.prompt, Some(Prompt::Box(d)) if d.text.is_empty())
    }

    /// The box, when it holds `line` or what `line` was `shown` as.
    fn holding(&self, line: &str, shown: Option<&str>) -> Option<Draft> {
        let ours = |d: &Draft| {
            !d.text.is_empty() && (shown == Some(d.text.as_str()) || d.holds(line, false))
        };
        match &self.prompt {
            Some(Prompt::Box(d)) => Some(d.clone()).filter(ours),
            None if self.kind == Kind::Claude => {
                tall_box_in(&self.screen).filter(|d| d.holds(line, false))
            }
            _ => None,
        }
    }

    /// The first line of the screen that is so, counted from 1 as tmux does; 0 for none.
    fn first(&self, is: impl Fn(&str) -> bool) -> usize {
        let mut lines = self.screen.lines().map(tmux::shown_text);
        lines.position(|l| is(&l)).map_or(0, |i| i + 1)
    }

    /// A tmux condition: the same agent is in front, no other choice came up, the input box
    /// reads as it did, and the first screen line with the words of `line` is where it was.
    fn unchanged(&self, line: &str) -> String {
        let mut all = vec![
            format!(
                "#{{m:{},#{{pane_current_command}}}}",
                words(&self.command).join("*")
            ),
            "#{==:#{pane_in_mode},0}".to_string(),
            format!("#{{==:#{{C/r:{MARKED}}},{}}}", self.first(is_marked)),
        ];
        let words = words(line);
        if !words.is_empty() {
            let at = self.first(|l| {
                let found = words
                    .iter()
                    .try_fold(l, |rest, w| Some(rest.split_once(w)?.1));
                found.is_some()
            });
            all.push(format!("#{{==:#{{C:{}}},{at}}}", words.join("*")));
        }
        if let Some(Prompt::Box(draft)) = &self.prompt {
            let [first, last] = draft.rows;
            // Claude and most others keep the cursor in the box, where any text moves it.
            let cursor = self.cursor.filter(|(_, y)| (first..=last).contains(y));
            if let Some((x, y)) = cursor {
                all.push(format!("#{{==:#{{cursor_x}},{x}}}"));
                all.push(format!("#{{==:#{{cursor_y}},{y}}}"));
            }
            let mut rows = vec![first, last];
            rows.dedup();
            for row in rows {
                let shown = self.screen.lines().nth(row).map(tmux::shown_text);
                let shown = shown.unwrap_or_default();
                let shown = shown.trim_end_matches(' ');
                if shown.ends_with(NBSP) {
                    if cursor.is_none() {
                        all.push("0".to_string());
                    }
                    continue;
                }
                if shown.is_empty() {
                    continue;
                }
                // tmux tells only the first line that matches. When an older one reads the same,
                // text added to the box still shows as a new line that goes on after it.
                let same_at = self.first(|l| goes_on(l, shown) == Some(false));
                let more_at = self.first(|l| goes_on(l, shown) == Some(true));
                let shown = like(shown);
                all.push(format!("#{{==:#{{C/r:^{shown}$}},{same_at}}}"));
                all.push(format!("#{{==:#{{C/r:^{shown}.*[^ ]}},{more_at}}}"));
            }
        }
        both(&all)
    }

    /// Has tmux run `keys` if the screen is unchanged; tmux checks that itself in the same step,
    /// so nothing drawn since this look gets them. `Err` when it is not known whether it did.
    pub(super) fn act(
        &self,
        session: &str,
        line: &str,
        keys: &str,
        before: &[&str],
    ) -> Result<bool, String> {
        Self::press(session, &self.unchanged(line), keys, before)
    }

    /// [`Look::act`] for a key that answers `dialog`, which must still be on the screen as well.
    fn answer(&self, session: &str, dialog: &Dialog, keys: &str) -> Result<bool, Unsent> {
        let same = dialog.unchanged().and_then(|same| {
            let condition = both(&[self.unchanged(""), same]);
            let fits = condition.len() <= CONDITION;
            fits.then_some(condition).ok_or("it is too long".into())
        });
        let same = same.map_err(|why| {
            Unsent::Nothing(format!(
                "the choice in {session} is not safe to answer: {why}"
            ))
        })?;
        Self::press(session, &same, keys, &[]).map_err(Unsent::Unknown)
    }

    fn press(session: &str, condition: &str, keys: &str, before: &[&str]) -> Result<bool, String> {
        let refuse = format!("display-message -p {REFUSED}");
        let target = exact(session);
        let mut args = before.to_vec();
        args.extend(["if-shell", "-F", "-t", &target, condition, keys, &refuse]);
        let out = client::run(&args)?;
        Ok(out.status.success() && !String::from_utf8_lossy(&out.stdout).contains(REFUSED))
    }
}

/// What of a text a tmux pattern can carry as it is; joined by `*` it matches the text.
fn words(text: &str) -> Vec<&str> {
    let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '❯');
    words.filter(|w| !w.is_empty()).take(20).collect()
}

/// Whether a character means itself in a tmux pattern.
fn is_literal(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '❯' || c == '›'
}

/// A tmux pattern for a line that starts like this one.
fn like(line: &str) -> String {
    let any = |c| if is_literal(c) { c } else { '.' };
    line.chars().map(any).collect()
}

/// Whether `line` is [`like`] `start` and has more after it; `None` when it is not like it.
fn goes_on(line: &str, start: &str) -> Option<bool> {
    let line = line.trim_end_matches(' ');
    let mut rest = Some(line).filter(|l| !l.ends_with(NBSP))?.chars();
    for c in start.chars() {
        let same = rest.next()?;
        if is_literal(c) && same != c {
            return None;
        }
    }
    Some(rest.next().is_some())
}

/// A text as arguments that fit in a tmux command each. tmux takes a last `;` of one for the end
/// of its command.
fn chunks(text: &str) -> Vec<String> {
    let mut chunks = vec![String::new()];
    for c in text.chars() {
        match chunks.last_mut() {
            Some(last) if last.len() < CHUNK => last.push(c),
            _ => chunks.push(c.to_string()),
        }
    }
    let escaped = |l: String| match l.strip_suffix(';') {
        Some(l) => format!("{l}\\;"),
        None => l,
    };
    chunks.into_iter().map(escaped).collect()
}

/// The agent at a prompt, or why nothing may be typed. Waits out a redraw.
fn at_prompt(session: &str, patience: Duration) -> Result<Look, String> {
    let deadline = Instant::now() + patience;
    loop {
        let seen = Look::at(session)?;
        if seen.prompt.is_some() {
            return Ok(seen);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "the agent in {session} is not at its prompt; `handy peek {session}` shows why"
            ));
        }
        std::thread::sleep(POLL);
    }
}

/// The text in an agent's input box; None when no agent runs there or it shows no box.
pub(crate) fn input_draft(session: &str) -> Option<String> {
    match Look::at(session).ok()?.prompt {
        Some(Prompt::Box(draft)) => Some(draft.text),
        _ => None,
    }
}

/// The message on one line, never starting with what the agent takes for a shell command: a
/// line break or control key could send half of it, and the rest would start anew.
fn plain(text: &str, kind: Kind) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    // Aider runs one with `/run` as well.
    let shell: &[char] = match kind {
        Kind::Other => &['!', '/'],
        _ => &['!'],
    };
    if flat.starts_with(shell) {
        return format!("Message: {flat}");
    }
    flat.to_string()
}

/// Keys at a pane someone scrolled back in go to copy mode and are lost.
fn leave_copy_mode(session: &str) {
    let _ = client::run(&["copy-mode", "-q", "-t", &exact(session)]);
}

fn agent_ended(session: &str) -> bool {
    Pane::of(session).is_ok_and(|p| !p.is_agent())
}

fn ended(session: &str) -> String {
    format!("the agent in {session} has ended")
}

/// Types text into the empty box of an agent and says how the box shows it. As a paste, since a
/// dialog takes typed letters and numbers for answers. The caller holds [`Typing`].
pub(crate) fn type_text(session: &str, text: &str) -> Result<String, Unsent> {
    let deadline = Instant::now() + SHOW;
    leave_copy_mode(session);
    let mut sure = false;
    let line = loop {
        let seen = at_prompt(session, REDRAW).map_err(Unsent::Nothing)?;
        if !seen.is_empty_box() {
            let why = format!("{session} no longer shows an empty input box");
            return Err(Unsent::Nothing(why));
        }
        let line = plain(text, seen.kind);
        let buffer = format!("handy-{}-{session}", std::process::id());
        let paste = format!(
            "paste-buffer -p -r -d -b '{buffer}' -t '{}'",
            exact(session)
        );
        let chunks = chunks(&line);
        let (last, rest) = chunks.split_last().expect("there is always one");
        for (i, chunk) in rest.iter().enumerate() {
            let set: &[&str] = if i == 0 {
                &["set-buffer"]
            } else {
                &["set-buffer", "-a"]
            };
            let set = [set, &["-b", &buffer, "--", chunk]].concat();
            client::run_ok(&set).map_err(Unsent::Nothing)?;
        }
        let set: &[&str] = if rest.is_empty() {
            &["set-buffer"]
        } else {
            &["set-buffer", "-a"]
        };
        let load = [set, &["-b", &buffer, "--", last, ";"]].concat();
        match seen.act(session, "", &paste, &load) {
            Ok(true) => {
                sure = true;
                break line;
            }
            // It may still arrive.
            Err(_) => break line,
            Ok(false) if Instant::now() >= deadline => {
                let _ = client::run(&["delete-buffer", "-b", &buffer]);
                let why = format!("{session} took no text; `handy peek {session}` shows why");
                return Err(Unsent::Nothing(why));
            }
            Ok(false) => leave_copy_mode(session),
        }
        std::thread::sleep(POLL);
    };
    let deadline = Instant::now() + SHOW;
    loop {
        std::thread::sleep(POLL);
        let seen = Look::at(session);
        if let Ok(seen) = &seen {
            match &seen.prompt {
                Some(Prompt::Box(d)) if d.holds(&line, true) => return Ok(d.text.clone()),
                Some(Prompt::Box(_)) => {}
                _ => {
                    if let Some(d) = seen.holding(&line, None) {
                        return Ok(d.text);
                    }
                }
            }
        }
        if agent_ended(session) {
            return Err(Unsent::Nothing(ended(session)));
        }
        if Instant::now() >= deadline {
            let why = match seen {
                Ok(Look {
                    prompt: Some(Prompt::Choice),
                    ..
                }) => format!("{session} is now waiting on a choice"),
                Ok(_) => format!("{session} does not show the message in its input box"),
                Err(why) => why,
            };
            return Err(if sure {
                Unsent::Typed(why)
            } else {
                Unsent::Nothing(why)
            });
        }
    }
}

/// Presses Enter on an input box that holds `line`, or what it was `shown` as, and on nothing
/// else, then waits until the box is empty. The caller holds [`Typing`].
pub(crate) fn submit(session: &str, line: &str, shown: Option<&str>) -> Result<(), Unsent> {
    let started = Instant::now();
    // The empty lines in the box at each Enter.
    let mut pressed: Vec<usize> = Vec::new();
    let mut empty = 0;
    leave_copy_mode(session);
    loop {
        let seen = Look::at(session);
        let ours = seen.as_ref().ok().and_then(|s| s.holding(line, shown));
        let is_empty = seen.as_ref().is_ok_and(Look::is_empty_box);
        empty = if is_empty { empty + 1 } else { 0 };
        if let (Ok(seen), Some(draft)) = (&seen, ours) {
            // An Enter not yet read could answer a dialog later, so the next one waits for a
            // sign that the last was taken for a line break.
            let again = pressed.last().is_none_or(|blank| draft.blank > *blank);
            if again && pressed.len() < 3 {
                let enter = format!("send-keys -t '{}' Enter", exact(session));
                match seen.act(session, &draft.first, &enter, &[]) {
                    Ok(false) => leave_copy_mode(session),
                    _ => pressed.push(draft.blank),
                }
            }
        } else if !pressed.is_empty() && empty >= 2 {
            // Twice, because a screen caught halfway through a redraw looks empty as well.
            return Ok(());
        }
        let has_ended = agent_ended(session);
        if pressed.is_empty() && (has_ended || started.elapsed() >= SHOW) {
            return Err(if has_ended {
                Unsent::Nothing(ended(session))
            } else {
                Unsent::Typed(match seen {
                    Ok(s) if s.prompt == Some(Prompt::Choice) => {
                        format!("{session} is now waiting on a choice")
                    }
                    Ok(_) => format!("the input box of {session} does not show the message"),
                    Err(why) => why,
                })
            });
        }
        if has_ended {
            return Err(Unsent::Unknown(ended(session)));
        }
        // One empty box seen at the end of a slow wait gets its second look.
        if started.elapsed() >= SENT && empty == 0 {
            return Err(Unsent::Unknown(match seen {
                Ok(s) if s.prompt == Some(Prompt::Choice) => {
                    format!("{session} is now waiting on a choice")
                }
                Ok(s) if s.holding(line, shown).is_some() => {
                    format!("{session} still shows it in its input box after Enter")
                }
                Ok(_) => format!("{session} shows no empty input box after Enter"),
                Err(why) => why,
            }));
        }
        std::thread::sleep(POLL);
    }
}

/// Answers `dialog` with a number, if it is still on the screen to the letter.
pub(super) fn choose(
    session: &str,
    seen: &Look,
    dialog: &Dialog,
    number: &str,
) -> Result<(), Unsent> {
    // Codex draws no rule above its question.
    if !dialog.whole && seen.kind != Kind::Codex {
        let why = format!("the top of the question in {session} is not on its screen");
        return Err(Unsent::Nothing(why));
    }
    let keys = format!("send-keys -t '{}' -l {number}", exact(session));
    if !seen.answer(session, dialog, &keys)? {
        let why = format!("the choice in {session} has changed");
        return Err(Unsent::Nothing(why));
    }
    let deadline = Instant::now() + SHOW;
    while Instant::now() < deadline {
        std::thread::sleep(POLL);
        if session_choice(session).is_ok_and(|now| now.as_ref() != Some(&dialog.choice)) {
            return Ok(());
        }
    }
    let why = format!("{session} still shows the choice after its number was pressed");
    Err(Unsent::Unknown(why))
}

/// A choice as [`choose`] takes it.
#[cfg(test)]
pub(super) fn choice_seen(session: &str) -> (Look, Dialog) {
    let seen = Look::at(session).unwrap();
    (seen, Dialog::of(session).unwrap().unwrap())
}

/// Tells one message from another in [`ENV_WAITING`].
fn waiting(line: &str, shown: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    line.hash(&mut hash);
    format!("{:x} {shown}", hash.finish())
}

/// Types one message to the agent in a session and sends it, or says how far it got.
pub fn type_line(session: &str, text: &str) -> Result<(), Unsent> {
    type_line_within(session, text, TURN)
}

pub(super) fn type_line_within(session: &str, text: &str, turn: Duration) -> Result<(), Unsent> {
    type_to(session, text, turn, true)
}

/// Like [`type_line`], but never an answer: a choice on screen refuses even its number.
pub fn type_message(session: &str, text: &str) -> Result<(), Unsent> {
    type_to(session, text, TURN, false)
}

/// The dialog an agent waits on, if any.
pub fn session_choice(session: &str) -> Result<Option<SessionChoice>, String> {
    if Look::at(session)?.prompt != Some(Prompt::Choice) {
        return Ok(None);
    }
    Ok(Dialog::of(session)?.map(|d| d.choice))
}

/// Presses the number of one of the options of `asked`, if that is still what the agent asks.
pub fn answer_choice(session: &str, asked: &SessionChoice, number: u8) -> Result<(), Unsent> {
    let _typing = turn_at(session, TURN)?;
    leave_copy_mode(session);
    let seen = Look::at(session).map_err(Unsent::Nothing)?;
    let dialog = match seen.prompt {
        Some(Prompt::Choice) => Dialog::of(session).map_err(Unsent::Nothing)?,
        _ => None,
    };
    let Some(dialog) = dialog.filter(|d| d.choice == *asked) else {
        let why = format!("{session} no longer asks this");
        return Err(Unsent::Nothing(why));
    };
    if !asked.options.iter().any(|o| o.number == number) {
        return Err(Unsent::Nothing(format!(
            "{number} is not one of the options"
        )));
    }
    choose(session, &seen, &dialog, &number.to_string())
}

fn turn_at(session: &str, turn: Duration) -> Result<Typing, Unsent> {
    let typing = Typing::start(session, turn).map_err(Unsent::Nothing)?;
    typing.ok_or_else(|| {
        let why = format!("another message to {session} is still being typed");
        Unsent::Nothing(why)
    })
}

fn type_to(session: &str, text: &str, turn: Duration, answers: bool) -> Result<(), Unsent> {
    let _typing = turn_at(session, turn)?;
    leave_copy_mode(session);
    let seen = at_prompt(session, REDRAW).map_err(Unsent::Nothing)?;
    let line = plain(text, seen.kind);
    if line.is_empty() {
        return Err(Unsent::Nothing("the message is empty".to_string()));
    }
    let shown = match &seen.prompt {
        Some(Prompt::Box(draft)) if draft.text.is_empty() => type_text(session, text)?,
        // An earlier try that was typed and not sent.
        Some(Prompt::Box(draft))
            if draft.holds(&line, false)
                || tmux::session_env(session, ENV_WAITING)
                    == Ok(Some(waiting(&line, &draft.text))) =>
        {
            draft.text.clone()
        }
        Some(Prompt::Box(draft)) => {
            let draft: String = draft.text.chars().take(80).collect();
            return Err(Unsent::Nothing(format!(
                "the input box of {session} already holds unsent text ({draft})"
            )));
        }
        _ if !answers => {
            let why = format!("{session} is waiting on a choice, which a message does not answer");
            return Err(Unsent::Nothing(why));
        }
        _ => {
            let numbered = seen.screen.lines().map(tmux::shown_text);
            let numbered = numbered.rev().find(|l| is_marked(l));
            let numbered = numbered.is_some_and(|l| is_numbered(&l, &['❯', '›', '●']));
            if numbered && line.len() == 1 && line.as_bytes()[0].is_ascii_digit() {
                let dialog = Dialog::of(session).map_err(Unsent::Nothing)?;
                let dialog = dialog.ok_or_else(|| {
                    Unsent::Nothing(format!("the choice in {session} could not be read"))
                })?;
                return choose(session, &seen, &dialog, &line);
            }
            return Err(Unsent::Nothing(format!(
                "{session} is waiting on a choice and takes only its number"
            )));
        }
    };
    let sent = submit(session, &line, Some(&shown));
    if sent.is_err() {
        let _ = tmux::set_session_env(session, ENV_WAITING, &waiting(&line, &shown));
    }
    sent
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn no_message_starts_with_what_an_agent_runs_as_a_command() {
        assert_eq!(
            plain("!1310: fix it", Kind::Claude),
            "Message: !1310: fix it"
        );
        assert_eq!(plain(" \n!ls", Kind::Codex), "Message: !ls");
        assert_eq!(plain("/run ls", Kind::Other), "Message: /run ls");
        assert_eq!(plain("/compact", Kind::Claude), "/compact");
        assert_eq!(
            plain("one\r!two\u{3}\n!three", Kind::Claude),
            "one !two  !three"
        );
    }

    #[test]
    fn each_agent_is_known_by_its_program_and_its_prompt() {
        for up in [
            "claude.exe",
            "2.1.357",
            "codex",
            "node",
            "Python",
            "com.docker.cli",
        ] {
            assert!(is_agent(up), "{up}");
        }
        for other in ["zsh", "bash", "sed", "security", "env", "vim", "less"] {
            assert!(!is_agent(other), "{other}");
        }
        assert_eq!(Kind::of("claude.exe", "manual"), Kind::Claude);
        assert_eq!(Kind::of("node", "codex"), Kind::Codex);
        assert_eq!(Kind::of("node", "gemini"), Kind::Other);

        #[derive(Debug, PartialEq)]
        enum Shows {
            Text(String),
            Choice,
        }
        let held = |text: &str| Some(Shows::Text(text.to_string()));
        let of = |kind, screen: &str| {
            prompt_in(kind, screen).map(|p| match p {
                Prompt::Box(d) => Shows::Text(d.text),
                Prompt::Choice => Shows::Choice,
            })
        };
        assert_eq!(of(Kind::Claude, "────\n❯ \n────\n  auto"), held(""));
        assert_eq!(
            of(Kind::Claude, "────\n! ls\n────\n  ! for shell mode"),
            None
        );
        assert_eq!(
            of(Kind::Claude, "Proceed?\n ❯ 1. Yes\n   2. No"),
            Some(Shows::Choice)
        );
        assert_eq!(of(Kind::Claude, "workspace % "), None);
        assert_eq!(
            of(Kind::Codex, "› \x1b[2mAsk Codex\x1b[0m\n\n  gpt"),
            held("")
        );
        assert_eq!(
            of(Kind::Codex, "› 1. old\n• ok\n› half a line\n\n  gpt"),
            held("half a line")
        );
        assert_eq!(
            of(Kind::Codex, "Run it?\n› 1. Yes (y)\n  2. No"),
            Some(Shows::Choice)
        );
        assert_eq!(
            of(Kind::Other, "│ > Type your message or @path │\n╰──╯"),
            held("")
        );
        assert_eq!(of(Kind::Other, "aider v1\n> "), held(""));
        assert_eq!(of(Kind::Other, "loading"), None);
        assert_eq!(
            of(Kind::Claude, "────\n Trust it?\n\n ❯ No, exit\n   Yes"),
            Some(Shows::Choice)
        );
        assert_eq!(
            of(Kind::Codex, "› one two\n  three\n\n  gpt"),
            held("one two three")
        );
        assert_eq!(
            of(
                Kind::Other,
                "╭──╮\n│ > one two  │\n│   three    │\n╰──╯\n ~/x"
            ),
            held("one two three")
        );
    }

    #[test]
    fn a_dialog_is_read_with_its_own_options() {
        let choice_in = |screen: &str| dialog_in(screen).map(|d| d.choice);
        let labels = |c: &SessionChoice| -> Vec<String> {
            c.options.iter().map(|o| o.label.clone()).collect()
        };
        let real = choice_in(include_str!("screens/claude-permission.txt")).unwrap();
        assert_eq!(
            real.question,
            [
                "Bash command",
                "Create empty file aa1 with touch",
                "touch aa1",
                "Do you want to proceed?"
            ]
        );
        assert_eq!(
            labels(&real),
            [
                "Yes",
                "Yes, and always allow access to /tmp/work from this project",
                "Yes, and switch to auto mode · auto mode handles these prompts for you",
                "No"
            ]
        );

        let moved = "────\n Proceed?\n   1. Yes\n ❯ 2. No\n\n esc to cancel";
        let start = "────\n Proceed?\n ❯ 1. Yes\n   2. No\n\n esc to cancel";
        assert_eq!(choice_in(moved), choice_in(start));
        assert_eq!(labels(&choice_in(moved).unwrap()), ["Yes", "No"]);

        let boxed = "╭──╮\n│ Run ls? │\n│ ● 1. Yes │\n│   2. No  │\n╰──╯";
        let boxed = choice_in(boxed).unwrap();
        assert_eq!(boxed.question, ["Run ls?"]);
        assert_eq!(labels(&boxed), ["Yes", "No"]);

        let bare = choice_in("────\n Trust it?\n\n ❯ No, exit\n   Yes").unwrap();
        assert_eq!(bare.question, ["Trust it?"]);
        assert!(bare.options.is_empty());

        assert_eq!(
            choice_in("  2. No\n ❯ 3. Maybe"),
            None,
            "its top is cut off"
        );

        let below = "⏺ ok\n────\n rm\n\n **\n ❯ 1. Yes\n   2. No,\n      ask\n\n esc";
        let read = dialog_in(below).unwrap();
        assert_eq!(read.choice.question, ["rm", "**"]);
        assert_eq!(read.rows, [1, 7]);
        assert!(read.whole && !dialog_in("rm\n ❯ 1. Yes").unwrap().whole);
    }

    #[test]
    fn a_long_message_is_known_however_the_box_shows_it() {
        let said = "one two three four five six seven eight nine ten";
        let shows = |top: &str, lines: &str| {
            let screen = format!("⏺ ok\n{top}\n{lines}\n────────\n  [CAVEMAN]");
            box_in(&screen).unwrap()
        };
        let whole = shows(
            "────────",
            "❯ one two three four five six\n  seven eight nine ten",
        );
        assert!(whole.holds(said, false));
        assert!(!whole.holds("one two three four five six seven eight nine", false));
        assert!(!whole.holds(&format!("one {said}"), false));

        let top = "─── ↑ 3 more ───";
        assert!(shows(top, "  eight nine\n  ten").holds(said, false));
        assert!(!shows(top, "  eight nine").holds(said, false));
        assert!(!shows(top, "  my own\n  ten").holds(said, false));

        let pasted = shows("────────", "❯ [Pasted text #1 +2 lines]");
        assert!(pasted.holds(said, true) && !pasted.holds(said, false));
        let middle = "❯ one two [...Truncated text #1 +0 lines...] ten";
        assert!(shows("────────", middle).holds(said, true));
        assert!(!shows("────────", "❯ my [Pasted text #1]").holds(said, true));
        let two = shows("────────", "❯ [Pasted text #1][Pasted text #2]");
        assert!(!two.holds(said, true));
        let theirs = shows("────────", &format!("❯ [Pasted text #1]{said}"));
        assert!(!theirs.holds(said, true));
        let quoted = "[Pasted text #7] means a paste, one two three";
        let folded = shows(
            "────────",
            "❯ [Pasted text #7] means [...Truncated text #1] three",
        );
        assert!(folded.holds(quoted, true));
        assert!(!shows("────────", "❯ ").holds(said, true));

        let tall = "  six seven\n  eight nine ten\n────────\n  [CAVEMAN]";
        assert_eq!(box_in(tall), None);
        assert!(tall_box_in(tall).unwrap().holds(said, false));
        assert!(!tall_box_in("⏺ ten\n────────").unwrap().holds(said, false));
    }

    #[test]
    fn the_screens_of_a_real_claude_are_read() {
        let of = |screen: &str| prompt_in(Kind::Claude, screen);
        let asks = of(include_str!("screens/claude-permission.txt"));
        assert_eq!(asks, Some(Prompt::Choice));
        let Some(Prompt::Box(beside)) =
            of(include_str!("screens/claude-permission-beside-draft.txt"))
        else {
            panic!("Claude keeps a draft's box open beside the dialog");
        };
        assert!(beside.holds("a draft behind", false));

        let Some(Prompt::Box(tail)) = of(include_str!("screens/claude-scrolled-box.txt")) else {
            panic!("a scrolled box is a box");
        };
        let said = "review the merge request and check that nothing is typed into a dialog, \
then report";
        let said: Vec<&str> = said.split(' ').collect();
        let all = (0..83).map(|i| format!("w{i} {}", said[i % said.len()]));
        let all = all.collect::<Vec<_>>().join(" ");
        assert!(tail.holds(&all, false));
        assert!(!tail.holds(&format!("{all} more"), false));
    }

    #[test]
    fn a_silent_server_gets_no_keys() {
        let tmux = StandIn::new(NEVER);
        assert!(matches!(
            type_line("handy-x", "hi"),
            Err(Unsent::Nothing(_))
        ));
        assert!(!tmux.ran("send-keys") && !tmux.ran("paste-buffer"));
    }
}
