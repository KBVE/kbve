//! Spoken status questions answered from tmux and GitLab counts, without the voice layer.
//!
//! Read-only: anything that changes work falls through to `devops::voice`.

use crate::devops::agent_refs::{parse_ref, RefKind};
use crate::devops::master::{MASTER_SESSION, REVIEWER_SESSION};
use crate::devops::tmux::{self, SessionStatus, TmuxSession};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceCommand {
    Workers,
    Overview,
    Counts,
}

const PREAMBLE: &[&[&str]] = &[
    &["amy"],
    &["a", "b"],
    &["hey"],
    &["hi"],
    &["okay"],
    &["ok"],
    &["so"],
    &["uh"],
    &["um"],
    &["uhm"],
    &["hmm"],
    &["well"],
    &["alright"],
    &["right"],
    &["yeah"],
    &["and"],
    &["now"],
    &["i", "mean"],
    &["can", "you", "tell", "me"],
    &["could", "you", "tell", "me"],
    &["tell", "me"],
    &["let", "me", "know"],
];

const OPENERS: &[&[&str]] = &[
    &["how", "many"],
    &["how", "are"],
    &["how", "is"],
    &["hows"],
    &["what"],
    &["whats"],
    &["which"],
    &["who"],
    &["whos"],
    &["where", "are"],
    &["are"],
    &["is"],
    &["any"],
    &["status"],
];

const VETO: &[&str] = &[
    "start", "starting", "stop", "stopping", "kill", "spawn", "merge", "merged", "merging", "tell",
    "told", "close", "restart", "bump", "clean", "cleaned", "skip", "hand", "send", "take",
    "launch", "assign", "add", "adding", "more", "fewer", "less", "pause", "cancel", "fire",
    "should", "could", "would", "can", "think", "why", "happened", "did", "done", "finished",
    "stuck", "wrong", "fail", "failed", "failing", "broken", "error", "peek", "screen", "issue",
    "issues", "request", "requests", "mr", "mrs",
];

const WORKER_WORDS: &[&str] = &["worker", "workers", "agent", "agents"];
const OVERVIEW_WORDS: &[&str] = &[
    "master",
    "masters",
    "reviewer",
    "reviewers",
    "everyone",
    "everybody",
    "everything",
    "team",
    "fleet",
];

const MAX_WORDS: usize = 16;

const COUNTED: &[&str] = &[
    "issue", "issues", "request", "requests", "mr", "mrs", "merge",
];

/// "How many merge requests are open", "how many issues": a count, never a change.
fn asks_counts(words: &[&str]) -> bool {
    words.starts_with(&["how", "many"])
        && words.iter().any(|w| COUNTED.contains(w) && *w != "merge")
        && !words.iter().any(|w| {
            (VETO.contains(w) && !COUNTED.contains(w)) || w.chars().any(|c| c.is_ascii_digit())
        })
}

/// Match a transcript against the known spoken questions.
pub fn parse(text: &str) -> Option<VoiceCommand> {
    let t = text.to_lowercase();
    if [
        "agent status",
        "agent report",
        "list agents",
        "list the agents",
    ]
    .iter()
    .any(|p| t.contains(p))
    {
        return Some(VoiceCommand::Workers);
    }
    if ["session status", "list sessions", "list the sessions"]
        .iter()
        .any(|p| t.contains(p))
    {
        return Some(VoiceCommand::Overview);
    }

    let cleaned: String = t
        .chars()
        .filter(|c| *c != '\'' && *c != '\u{2019}')
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut words: &[&str] = &cleaned.split_whitespace().collect::<Vec<_>>();
    while let Some(p) = PREAMBLE.iter().find(|p| words.starts_with(p)) {
        words = &words[p.len()..];
    }
    if words.is_empty() || words.len() > MAX_WORDS {
        return None;
    }
    if asks_counts(words) {
        return Some(VoiceCommand::Counts);
    }
    if !OPENERS.iter().any(|o| words.starts_with(o)) {
        return None;
    }
    if words
        .iter()
        .any(|w| VETO.contains(w) || w.chars().any(|c| c.is_ascii_digit()))
    {
        return None;
    }
    if words.iter().any(|w| OVERVIEW_WORDS.contains(w)) {
        return Some(VoiceCommand::Overview);
    }
    if words.iter().any(|w| WORKER_WORDS.contains(w)) {
        return Some(VoiceCommand::Workers);
    }
    None
}

/// Execute a voice command and return the sentence to speak back.
pub fn execute(command: VoiceCommand) -> String {
    if command == VoiceCommand::Counts {
        let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
        return match crate::devops::forge::open_counts(&repo) {
            Ok(c) => counts_line(&c),
            Err(e) => format!("I could not count them: {}", e),
        };
    }
    match tmux::list_sessions() {
        Ok(sessions) => {
            let seats: Vec<Seat> = sessions.iter().filter_map(seat).collect();
            if command == VoiceCommand::Workers {
                workers_line(&seats)
            } else {
                overview_line(&seats)
            }
        }
        Err(e) => format!("I could not read the sessions: {}", e),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Master,
    Reviewer,
    Worker(Option<(RefKind, u64)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seat {
    role: Role,
    running: bool,
}

fn seat(s: &TmuxSession) -> Option<Seat> {
    let role = role_of(
        &s.name,
        s.metadata.as_ref().and_then(|m| m.issue_ref.as_deref()),
    )?;
    Some(Seat {
        role,
        running: s.status == SessionStatus::Running,
    })
}

fn role_of(name: &str, issue_ref: Option<&str>) -> Option<Role> {
    if name == MASTER_SESSION {
        return Some(Role::Master);
    }
    if name.starts_with(REVIEWER_SESSION) {
        return Some(Role::Reviewer);
    }
    let from_name = |prefix: &str, kind: RefKind| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.split('-').next())
            .and_then(|n| n.parse().ok())
            .map(|n| (kind, n))
    };
    let target = issue_ref
        .and_then(parse_ref)
        .map(|(_, kind, n)| (kind, n))
        .or_else(|| from_name("handy-issue-", RefKind::Issue))
        .or_else(|| from_name("handy-mr-", RefKind::Mr));
    if name.starts_with("handy-issue-") || name.starts_with("handy-mr-") {
        return Some(Role::Worker(target));
    }
    None
}

const LISTED: usize = 4;

fn target_words(target: Option<(RefKind, u64)>) -> String {
    match target {
        Some((RefKind::Issue, n)) => format!("issue {}", number_words(n)),
        Some((RefKind::Mr, n)) => format!("merge request {}", number_words(n)),
        None => "something unnamed".to_string(),
    }
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {}", rest.join(", "), last),
    }
}

fn worker_targets(seats: &[Seat], running: bool) -> Vec<Option<(RefKind, u64)>> {
    seats
        .iter()
        .filter(|s| s.running == running)
        .filter_map(|s| match s.role {
            Role::Worker(t) => Some(t),
            _ => None,
        })
        .collect()
}

fn on_what(targets: &[Option<(RefKind, u64)>]) -> String {
    let mut named: Vec<String> = targets
        .iter()
        .take(LISTED)
        .map(|t| target_words(*t))
        .collect();
    if targets.len() > LISTED {
        named.push(format!(
            "{} more",
            number_words((targets.len() - LISTED) as u64)
        ));
    }
    join_and(&named)
}

fn workers_clause(seats: &[Seat]) -> String {
    let running = worker_targets(seats, true);
    let stopped = worker_targets(seats, false).len();
    let mut line = match running.len() {
        0 => "no workers are running".to_string(),
        1 => format!("one worker is running, on {}", on_what(&running)),
        n => format!(
            "{} workers are running, on {}",
            number_words(n as u64),
            on_what(&running)
        ),
    };
    match stopped {
        0 => {}
        1 => line.push_str(", and one more has stopped"),
        n => line.push_str(&format!(
            ", and {} more have stopped",
            number_words(n as u64)
        )),
    }
    line
}

fn workers_line(seats: &[Seat]) -> String {
    sentence(&workers_clause(seats))
}

fn overview_line(seats: &[Seat]) -> String {
    let master = match seats.iter().find(|s| s.role == Role::Master) {
        Some(s) if s.running => "the master is up",
        Some(_) => "the master's session is open but idle",
        None => "the master is not running",
    };
    let reviewers: Vec<&Seat> = seats.iter().filter(|s| s.role == Role::Reviewer).collect();
    let up = reviewers.iter().filter(|s| s.running).count();
    let reviewers = match (up, reviewers.len()) {
        (_, 0) => "no reviewers are running".to_string(),
        (1, 1) => "its one reviewer is running".to_string(),
        (u, t) if u == t => format!("all {} reviewers are running", number_words(t as u64)),
        (u, t) => format!(
            "{} of {} reviewers are running",
            number_words(u as u64),
            number_words(t as u64)
        ),
    };
    format!(
        "{} and {}. {}",
        sentence_case(master),
        reviewers,
        sentence(&workers_clause(seats))
    )
}

fn how_many(n: u64, one: &str, many: &str) -> String {
    if n == 0 {
        format!("no {many} are")
    } else if n == 1 {
        format!("one {one} is")
    } else {
        format!("{} {many} are", number_words(n))
    }
}

fn counts_line(c: &crate::devops::forge::OpenCounts) -> String {
    let mut mrs = format!(
        "{} open",
        how_many(c.prs, "merge request", "merge requests")
    );
    let mut aside = Vec::new();
    if c.drafts > 0 {
        aside.push(format!("{} draft", number_words(c.drafts)));
    }
    if c.waiting > 0 {
        aside.push(format!("{} waiting on you", number_words(c.waiting)));
    }
    if !aside.is_empty() {
        mrs = format!("{mrs}, {}", join_and(&aside));
    }
    let mut issues = format!("{} open", how_many(c.issues, "issue", "issues"));
    if c.in_progress > 0 {
        issues = format!("{issues}, {} in progress", number_words(c.in_progress));
    }
    format!("{} {}", sentence(&mrs), sentence(&issues))
}

fn sentence_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn sentence(s: &str) -> String {
    format!("{}.", sentence_case(s))
}

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

fn below_hundred(n: u64) -> String {
    match n {
        0..=19 => ONES[n as usize].to_string(),
        _ if n.is_multiple_of(10) => TENS[(n / 10) as usize].to_string(),
        _ => format!("{}-{}", TENS[(n / 10) as usize], ONES[(n % 10) as usize]),
    }
}

fn below_thousand(n: u64) -> String {
    match (n / 100, n % 100) {
        (0, r) => below_hundred(r),
        (h, 0) => format!("{} hundred", ONES[h as usize]),
        (h, r) => format!("{} hundred and {}", ONES[h as usize], below_hundred(r)),
    }
}

/// A number as it is said, in the voice prompt's style: 1190 is "one thousand one hundred and ninety".
fn number_words(n: u64) -> String {
    if n < 1000 {
        return below_thousand(n);
    }
    if n >= 1_000_000 {
        return n.to_string();
    }
    let (thousands, rest) = (n / 1000, n % 1000);
    match rest {
        0 => format!("{} thousand", below_thousand(thousands)),
        1..=99 => format!(
            "{} thousand and {}",
            below_thousand(thousands),
            below_hundred(rest)
        ),
        _ => format!(
            "{} thousand {}",
            below_thousand(thousands),
            below_thousand(rest)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_counts_are_asked_and_said() {
        for q in [
            "Amy, how many merge requests are open?",
            "how many issues are open",
            "okay how many MRs are there",
            "how many open issues do we have",
        ] {
            assert_eq!(parse(q), Some(VoiceCommand::Counts), "{q}");
        }
        for q in [
            "how many merge requests should we merge",
            "how many issues failed",
            "how many issues are on milestone 4",
            "merge request 1207, how many comments",
        ] {
            assert_ne!(parse(q), Some(VoiceCommand::Counts), "{q}");
        }
        let c = crate::devops::forge::OpenCounts {
            prs: 31,
            drafts: 4,
            waiting: 2,
            issues: 171,
            in_progress: 6,
        };
        assert_eq!(
            counts_line(&c),
            "Thirty-one merge requests are open, four draft and two waiting on you. \
One hundred and seventy-one issues are open, six in progress."
        );
        let one = crate::devops::forge::OpenCounts {
            prs: 1,
            issues: 0,
            ..Default::default()
        };
        assert_eq!(
            counts_line(&one),
            "One merge request is open. No issues are open."
        );
    }

    fn worker(kind: RefKind, n: u64, running: bool) -> Seat {
        Seat {
            role: Role::Worker(Some((kind, n))),
            running,
        }
    }

    fn up(role: Role) -> Seat {
        Seat {
            role,
            running: true,
        }
    }

    #[test]
    fn owner_transcripts_match() {
        assert_eq!(
            parse("Amy, how many workers are running right now?"),
            Some(VoiceCommand::Workers)
        );
        assert_eq!(
            parse("Okay, I mean, what's the situation with the workers and masters?"),
            Some(VoiceCommand::Overview)
        );
        assert_eq!(
            parse("Amy, what is the situation with the workers and masters?"),
            Some(VoiceCommand::Overview)
        );
        assert_eq!(
            parse("A B? What's the situation with the workers and masters?"),
            Some(VoiceCommand::Overview)
        );
        assert_eq!(
            parse("Okay, A B. What's the situation with the workers and masters?"),
            Some(VoiceCommand::Overview)
        );
    }

    #[test]
    fn other_status_questions_match() {
        assert_eq!(
            parse("amy which workers are running"),
            Some(VoiceCommand::Workers)
        );
        assert_eq!(
            parse("Amy, are any workers running?"),
            Some(VoiceCommand::Workers)
        );
        assert_eq!(
            parse("what are the agents doing"),
            Some(VoiceCommand::Workers)
        );
        assert_eq!(
            parse("Amy, is the master running?"),
            Some(VoiceCommand::Overview)
        );
        assert_eq!(
            parse("how are the reviewers doing"),
            Some(VoiceCommand::Overview)
        );
        assert_eq!(
            parse("Amy can you tell me how many workers there are"),
            Some(VoiceCommand::Workers)
        );
        assert_eq!(parse("agent status please"), Some(VoiceCommand::Workers));
        assert_eq!(parse("List Sessions now"), Some(VoiceCommand::Overview));
    }

    #[test]
    fn requests_that_change_work_fall_through() {
        for text in [
            "Amy, tell the master to start two more workers",
            "bump up the numbers and get everything cleaned up",
            "Amy, stop the worker on issue three hundred",
            "what should the workers do next",
            "are the workers stuck",
            "which worker is on issue 121",
            "Amy, can you add a worker",
            "is everything merged",
            "what happened with the workers",
            "the workers are slow so let's give the master a nudge and see what happens",
            "workers",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn ordinary_talk_falls_through() {
        for text in [
            "hey amy how are you today",
            "tell me about rust lifetimes",
            "what's on the agenda",
            "what is the master plan for dinner tonight and should we cook or order in maybe",
            "",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn numbers_are_said_in_full() {
        assert_eq!(number_words(0), "zero");
        assert_eq!(number_words(96), "ninety-six");
        assert_eq!(number_words(121), "one hundred and twenty-one");
        assert_eq!(number_words(300), "three hundred");
        assert_eq!(number_words(1190), "one thousand one hundred and ninety");
        assert_eq!(number_words(1207), "one thousand two hundred and seven");
        assert_eq!(number_words(2005), "two thousand and five");
        assert_eq!(number_words(12000), "twelve thousand");
    }

    #[test]
    fn sessions_take_their_role() {
        assert_eq!(role_of("handy-master", None), Some(Role::Master));
        assert_eq!(role_of("handy-reviewer-2", None), Some(Role::Reviewer));
        assert_eq!(
            role_of("handy-issue-121-1797554425", None),
            Some(Role::Worker(Some((RefKind::Issue, 121))))
        );
        assert_eq!(
            role_of("handy-mr-1207-1797554425", Some("kbve/workspace!1207")),
            Some(Role::Worker(Some((RefKind::Mr, 1207))))
        );
        assert_eq!(role_of("__handy_monitor", None), None);
        assert_eq!(role_of("handy-sandbox-3", None), None);
    }

    #[test]
    fn workers_are_read_aloud() {
        assert_eq!(workers_line(&[]), "No workers are running.");
        assert_eq!(
            workers_line(&[
                worker(RefKind::Issue, 317, true),
                worker(RefKind::Mr, 1207, true),
            ]),
            "Two workers are running, on issue three hundred and seventeen and merge request one thousand two hundred and seven."
        );
        assert_eq!(
            workers_line(&[
                worker(RefKind::Issue, 5, true),
                worker(RefKind::Issue, 6, false)
            ]),
            "One worker is running, on issue five, and one more has stopped."
        );
        let many: Vec<Seat> = (1..=6).map(|n| worker(RefKind::Issue, n, true)).collect();
        assert_eq!(
            workers_line(&many),
            "Six workers are running, on issue one, issue two, issue three, issue four and two more."
        );
    }

    #[test]
    fn overview_is_read_aloud() {
        let seats = [
            up(Role::Master),
            up(Role::Reviewer),
            up(Role::Reviewer),
            up(Role::Reviewer),
            worker(RefKind::Issue, 121, true),
            worker(RefKind::Issue, 124, true),
        ];
        assert_eq!(
            overview_line(&seats),
            "The master is up and all three reviewers are running. Two workers are running, on issue one hundred and twenty-one and issue one hundred and twenty-four."
        );
        assert_eq!(
            overview_line(&[]),
            "The master is not running and no reviewers are running. No workers are running."
        );
    }
}
