//! What the desktop's workers are on, kept in one GitLab note for discord.sh's `/gl agents`.
//! `apps/discordsh/bot/src/discord/worker_snapshot.rs` reads it: change the two together.

use super::agent_refs::{parse_ref, RefKind};
use super::forge::{self, gitlab, ForgePullRequest};
use super::role::Role;
use super::tmux::{self, SessionStatus, TmuxSession};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::OnceLock;
use std::time::Duration;

const REPO: &str = "kbve/workspace";
/// Confidential: gl-webhook skips such an issue, so no edit reaches a Discord thread.
const TRACKING_ISSUE: u64 = 532;
const MARK: &str = "<!-- HANDY_WORKERS -->";
const VERSION: u32 = 1;
const EVERY: Duration = Duration::from_secs(60);
/// An unchanged snapshot is written again after this long; the bot calls 25 minutes offline.
const KEEPALIVE_SECS: i64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Working,
    Waiting,
    MrOpen,
}

/// Every field is published. Numbers and the state only: no text a session or an issue carries.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Worker {
    issue: Option<u64>,
    mr: Option<u64>,
    state: State,
    /// Unix seconds.
    since: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Snapshot {
    v: u32,
    machine: String,
    at: i64,
    workers: Vec<Worker>,
}

fn body(workers: &[Worker], at: i64) -> Result<String, String> {
    let snapshot = Snapshot {
        v: VERSION,
        machine: forge::machine_id(),
        at,
        workers: workers.to_vec(),
    };
    let json = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
    Ok(format!("{MARK}\n```json\n{json}\n```"))
}

/// Whether `text` is a snapshot this machine wrote.
fn is_ours(text: &str) -> bool {
    let json = text
        .strip_prefix(MARK)
        .and_then(|t| t.trim().strip_prefix("```json"))
        .and_then(|t| t.strip_suffix("```"));
    json.and_then(|j| serde_json::from_str::<Snapshot>(j).ok())
        .is_some_and(|s| s.machine == forge::machine_id())
}

fn worker(session: &TmuxSession, busy: bool, mrs: &[ForgePullRequest]) -> Option<Worker> {
    let (_, kind, number) = on(session)?;
    let (issue, mr) = match kind {
        RefKind::Issue => {
            let of_issue = mrs
                .iter()
                .filter(|m| forge::issue_of_branch(&m.head_branch) == Some(number));
            (Some(number), of_issue.map(|m| m.number).max())
        }
        RefKind::Mr => {
            let open = mrs.iter().find(|m| m.number == number);
            let issue = open.and_then(|m| forge::issue_of_branch(&m.head_branch));
            (issue, Some(number))
        }
    };
    let open = mr.is_some_and(|n| mrs.iter().any(|m| m.number == n));
    let started = session
        .metadata
        .as_ref()
        .and_then(|m| chrono::DateTime::parse_from_rfc3339(&m.started_at).ok());
    Some(Worker {
        issue,
        mr,
        state: match (busy, open) {
            (true, _) => State::Working,
            (false, true) => State::MrOpen,
            (false, false) => State::Waiting,
        },
        since: started.map_or(session.created as i64, |t| t.timestamp()),
    })
}

/// What a running worker of this repo is on; `None` for any other session.
fn on(session: &TmuxSession) -> Option<(String, RefKind, u64)> {
    if session.status == SessionStatus::Stopped
        || Role::of(None, Some(&session.name)) != Role::Worker
    {
        return None;
    }
    parse_ref(session.metadata.as_ref()?.issue_ref.as_deref()?)
        .filter(|(repo, _, _)| repo.eq_ignore_ascii_case(REPO))
}

/// The workers as they are now; an error when tmux or GitLab did not tell, never an empty list.
fn read() -> Result<Vec<Worker>, String> {
    let sessions: Vec<TmuxSession> = tmux::list_sessions()?
        .into_iter()
        .filter(|s| on(s).is_some())
        .collect();
    if sessions.is_empty() {
        return Ok(Vec::new());
    }
    let mrs = forge::list_prs(REPO, Some("open"), None, Some(100))?;
    let mut workers = Vec::new();
    for session in &sessions {
        let busy = super::reviewers::busy(&session.name)?;
        workers.extend(worker(session, busy, &mrs));
    }
    workers.sort();
    Ok(workers)
}

trait Notes {
    fn find(&self) -> Result<Option<u64>, String>;
    fn create(&self, body: &str) -> Result<u64, String>;
    fn edit(&self, note: u64, body: &str) -> Result<(), String>;
}

struct Live;

impl Notes for Live {
    fn find(&self) -> Result<Option<u64>, String> {
        let r = forge::RepoRef::parse(REPO);
        let mine = gitlab::my_notes(&r.host, &r.path, TRACKING_ISSUE)?;
        Ok(mine.into_iter().find(|n| is_ours(&n.body)).map(|n| n.id))
    }
    fn create(&self, body: &str) -> Result<u64, String> {
        let r = forge::RepoRef::parse(REPO);
        gitlab::create_note(&r.host, &r.path, TRACKING_ISSUE, body)
    }
    fn edit(&self, note: u64, body: &str) -> Result<(), String> {
        let r = forge::RepoRef::parse(REPO);
        gitlab::edit_note(&r.host, &r.path, TRACKING_ISSUE, note, body)
    }
}

#[derive(Default)]
struct Publisher {
    note: Option<u64>,
    last: Option<(Vec<Worker>, i64)>,
}

impl Publisher {
    fn publish(
        &mut self,
        notes: &impl Notes,
        workers: Vec<Worker>,
        now: i64,
    ) -> Result<(), String> {
        let current = self
            .last
            .as_ref()
            .is_some_and(|(was, at)| *was == workers && (0..KEEPALIVE_SECS).contains(&(now - at)));
        if current {
            return Ok(());
        }
        let body = body(&workers, now)?;
        // Taken, so a note deleted by hand is looked for again after the failed edit.
        let note = match self.note.take() {
            Some(n) => Some(n),
            None => notes.find()?,
        };
        self.note = Some(match note {
            Some(n) => notes.edit(n, &body).map(|()| n)?,
            None => notes.create(&body)?,
        });
        self.last = Some((workers, now));
        Ok(())
    }
}

/// Publishes once per `every` until told to stop, or until the sender is gone.
fn run(
    stop: &Receiver<()>,
    every: Duration,
    notes: &impl Notes,
    mut read: impl FnMut() -> Result<Vec<Worker>, String>,
) {
    let mut publisher = Publisher::default();
    while stop.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
        let workers = read();
        if stop.try_recv() != Err(TryRecvError::Empty) {
            return;
        }
        let now = chrono::Utc::now().timestamp();
        if let Err(e) = workers.and_then(|w| publisher.publish(notes, w, now)) {
            log::debug!("worker snapshot: {e}");
        }
    }
}

static STOP: OnceLock<Sender<()>> = OnceLock::new();

/// Only under the app's own GitLab account, the one the bot believes.
pub fn spawn() {
    if !forge::limit::is_app() {
        log::info!("worker snapshot: not published, the app has no GitLab token of its own");
        return;
    }
    let (tx, rx) = channel();
    if STOP.set(tx).is_ok() {
        std::thread::spawn(move || run(&rx, EVERY, &Live, read));
    }
}

pub fn stop() {
    if let Some(tx) = STOP.get() {
        let _ = tx.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::super::tmux::AgentMetadata;
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;
    use std::cell::{Cell, RefCell};

    /// The bot's tests read this same line.
    const SAMPLE: &str = r#"{"v":1,"machine":"m-0123456789ab","at":1798070700,"workers":[{"issue":373,"mr":null,"state":"working","since":1798070668},{"issue":463,"mr":1490,"state":"mr_open","since":1798060000},{"issue":null,"mr":1480,"state":"waiting","since":1798050000}]}"#;

    #[derive(Default)]
    struct Fake {
        there: Cell<Option<u64>>,
        finds: Cell<u32>,
        written: RefCell<Vec<String>>,
        broken: Cell<bool>,
    }

    impl Fake {
        fn writes(&self) -> usize {
            self.written.borrow().len()
        }
    }

    impl Notes for Fake {
        fn find(&self) -> Result<Option<u64>, String> {
            self.finds.set(self.finds.get() + 1);
            Ok(self.there.get())
        }
        fn create(&self, body: &str) -> Result<u64, String> {
            assert!(self.there.get().is_none(), "a second note");
            self.there.set(Some(7));
            self.written.borrow_mut().push(body.to_string());
            Ok(7)
        }
        fn edit(&self, note: u64, body: &str) -> Result<(), String> {
            if self.broken.get() || self.there.get() != Some(note) {
                return Err("404".into());
            }
            self.written.borrow_mut().push(body.to_string());
            Ok(())
        }
    }

    fn session(name: &str, on: &str) -> TmuxSession {
        TmuxSession {
            name: name.into(),
            attached: false,
            windows: 1,
            created: 5,
            metadata: Some(AgentMetadata {
                session: name.into(),
                issue_ref: Some(on.into()),
                repo: Some(REPO.into()),
                worktree: Some("/Users/someone/workspace-issue-1".into()),
                agent_type: "claude".into(),
                machine_id: "someones-mac.local".into(),
                started_at: "2026-12-24T00:04:28.095572+00:00".into(),
            }),
            status: SessionStatus::Running,
            activity: None,
        }
    }

    fn mr(number: u64, branch: &str) -> ForgePullRequest {
        ForgePullRequest {
            number,
            title: "a secret title".into(),
            head_branch: branch.into(),
            ..ForgePullRequest::default()
        }
    }

    fn at_work(issue: u64) -> Worker {
        Worker {
            issue: Some(issue),
            mr: None,
            state: State::Working,
            since: 1,
        }
    }

    #[test]
    fn the_format_is_the_one_the_bot_reads() {
        let read: Snapshot = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), SAMPLE);
        assert_eq!(read.workers[1].state, State::MrOpen);
        let text = body(&read.workers, read.at).unwrap();
        let ours = SAMPLE.replace("m-0123456789ab", &forge::machine_id());
        assert_eq!(text, format!("{MARK}\n```json\n{ours}\n```"));
        assert!(is_ours(&text));
        assert!(!is_ours(&format!("{MARK}\n```json\n{SAMPLE}\n```")));
        assert!(!is_ours("changed the description"));
    }

    #[test]
    fn nothing_that_names_a_person_a_machine_or_the_work_is_published() {
        let mrs = [mr(1490, "wt/issue-373")];
        let s = session("handy-issue-373-1798070661", "kbve/workspace#373");
        let text = body(&[worker(&s, false, &mrs).unwrap()], 9).unwrap();
        let json = text.trim_start_matches(MARK).trim();
        let json = json.trim_start_matches("```json").trim_end_matches("```");
        let id = forge::machine_id();
        assert_eq!(
            json.trim(),
            format!(
                r#"{{"v":1,"machine":"{id}","at":9,"workers":[{{"issue":373,"mr":1490,"state":"mr_open","since":1798070668}}]}}"#
            )
        );
        assert_eq!(forge::sanitize_for_forge(&text), text);
    }

    #[test]
    fn a_worker_is_working_waiting_or_has_its_mr_open() {
        let mrs = [
            mr(1480, "wt/issue-528"),
            mr(1490, "wt/issue-463-2"),
            mr(1491, "x"),
        ];
        let told = |on: &str, busy| {
            let w = worker(&session("handy-issue-1-1", on), busy, &mrs).unwrap();
            (w.issue, w.mr, w.state)
        };
        let (i, m) = (|n| format!("{REPO}#{n}"), |n| format!("{REPO}!{n}"));
        assert_eq!(told(&i(373), true), (Some(373), None, State::Working));
        assert_eq!(told(&i(373), false), (Some(373), None, State::Waiting));
        assert_eq!(told(&i(463), false), (Some(463), Some(1490), State::MrOpen));
        assert_eq!(told(&i(463), true), (Some(463), Some(1490), State::Working));
        assert_eq!(
            told(&m(1480), false),
            (Some(528), Some(1480), State::MrOpen)
        );
        assert_eq!(told(&m(1300), false), (None, Some(1300), State::Waiting));
    }

    #[test]
    fn only_running_workers_of_this_repo_are_shown() {
        assert!(on(&session("handy-issue-1-1", "kbve/workspace#1")).is_some());
        assert!(on(&session("handy-issue-1-1", "someone/private#1")).is_none());
        for name in ["handy-master", "handy-reviewer-1", "handy-research-1"] {
            assert!(on(&session(name, "kbve/workspace#1")).is_none(), "{name}");
        }
        let mut ended = session("handy-issue-1-1", "kbve/workspace#1");
        ended.status = SessionStatus::Stopped;
        assert!(on(&ended).is_none());
    }

    #[test]
    fn a_silent_tmux_is_no_answer_not_zero_workers() {
        let _tmux = StandIn::new(NEVER);
        assert!(read().is_err());
    }

    #[test]
    fn one_note_is_edited_and_only_on_a_change_or_to_stay_fresh() {
        let (notes, mut p) = (Fake::default(), Publisher::default());
        p.publish(&notes, vec![at_work(1)], 1000).unwrap();
        p.publish(&notes, vec![at_work(1)], 1060).unwrap();
        assert_eq!(notes.writes(), 1);
        p.publish(&notes, vec![at_work(1), at_work(2)], 1120)
            .unwrap();
        p.publish(&notes, vec![], 1180).unwrap();
        assert_eq!(notes.writes(), 3);
        p.publish(&notes, vec![], 1180 + KEEPALIVE_SECS - 1)
            .unwrap();
        assert_eq!(notes.writes(), 3);
        p.publish(&notes, vec![], 1180 + KEEPALIVE_SECS).unwrap();
        assert_eq!((notes.writes(), notes.finds.get()), (4, 1));
    }

    #[test]
    fn a_restarted_app_takes_up_its_note() {
        let notes = Fake::default();
        notes.there.set(Some(7));
        Publisher::default().publish(&notes, vec![], 1).unwrap();
        assert_eq!((notes.writes(), notes.there.get()), (1, Some(7)));
    }

    #[test]
    fn a_failed_write_is_tried_again_and_a_deleted_note_made_again() {
        let (notes, mut p) = (Fake::default(), Publisher::default());
        p.publish(&notes, vec![], 1).unwrap();
        notes.broken.set(true);
        assert!(p.publish(&notes, vec![at_work(1)], 61).is_err());
        notes.broken.set(false);
        p.publish(&notes, vec![at_work(1)], 121).unwrap();
        assert_eq!(notes.writes(), 2);
        notes.there.set(None);
        assert!(p.publish(&notes, vec![], 181).is_err());
        p.publish(&notes, vec![], 241).unwrap();
        assert_eq!((notes.writes(), notes.there.get()), (3, Some(7)));
    }

    #[test]
    fn nothing_is_written_once_told_to_stop_nor_when_the_workers_are_unknown() {
        let notes = Fake::default();
        let (tx, rx) = channel();
        let mut reads = 0;
        run(&rx, Duration::from_millis(1), &notes, || {
            reads += 1;
            if reads == 1 {
                return Err("no answer".into());
            }
            tx.send(()).unwrap();
            Ok(vec![at_work(1)])
        });
        assert_eq!((reads, notes.writes()), (2, 0));
    }
}
