//! Which reviewer holds each merge request, and how many reviewers run for the queue.

use super::master::{live_reviewers, reviewer_number, reviewer_session, start_reviewer};
use super::mrs::Step;
use super::relay::state_dir;
use super::tmux::{self, Unsent};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Reviewers that run with nothing waiting.
pub const MIN_REVIEWERS: u64 = 1;
/// The most reviewers the queue may call up.
pub const MAX_REVIEWERS: u64 = 6;
/// MRs waiting on review or merge that call up one more reviewer.
const MRS_PER_REVIEWER: usize = 6;
/// How long a spare reviewer rests after its last turn before it is stopped.
const IDLE_SECS: i64 = 10 * 60;
/// How long a reviewer just started gets to show its input box.
const START_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Claim {
    reviewer: String,
    at: i64,
    /// False until a line about the MR reached the reviewer.
    #[serde(default)]
    told: bool,
}

type Claims = BTreeMap<u64, Claim>;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Queue {
    claims: Claims,
    /// MRs the last triage found waiting on review or merge.
    waiting: usize,
    /// The last pass left every waiting MR with a holder. Until then a reviewer without a claim
    /// may still hold MRs, so none is spare.
    #[serde(default)]
    settled: bool,
}

/// A reviewer's last finished turn, from its Stop hook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Stop {
    at: i64,
    /// Background tasks and scheduled wakeups left in flight.
    in_flight: usize,
}

/// An MR and the reviewer holding it, for the board.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct ReviewerClaim {
    pub mr: u32,
    pub reviewer: String,
}

/// Reviewers a queue calls for: one per MRS_PER_REVIEWER, within the floor and the most.
fn wanted(waiting: usize) -> usize {
    (waiting.div_ceil(MRS_PER_REVIEWER)).clamp(MIN_REVIEWERS as usize, MAX_REVIEWERS as usize)
}

fn load_of(claims: &Claims, reviewer: &str) -> usize {
    claims.values().filter(|c| c.reviewer == reviewer).count()
}

/// The least loaded of the lowest-numbered reviewers the queue calls for, so the rest run dry;
/// None when one more has to start first.
fn pick(claims: &Claims, mr: u64, running: &[String]) -> Option<String> {
    let others = claims.keys().filter(|n| **n != mr).count();
    running
        .get(..wanted(others + 1))?
        .iter()
        .min_by_key(|r| load_of(claims, r))
        .cloned()
}

/// While claims are incomplete, the reviewer `mr % running` names, unless it is full: the same
/// one each time it is asked.
fn by_number(claims: &Claims, mr: u64, running: &[String]) -> Option<String> {
    let at = mr.checked_rem(running.len() as u64)?;
    let reviewer = running.get(at as usize)?;
    (load_of(claims, reviewer) < MRS_PER_REVIEWER).then(|| reviewer.clone())
}

fn first_free(running: &[String]) -> u64 {
    (1..)
        .find(|n| !running.contains(&reviewer_session(*n)))
        .unwrap_or(1)
}

/// Drops the claims whose MR is closed or no longer a reviewer's turn. One made since the
/// triage began, or whose reviewer is mid-turn, stays.
fn release(claims: &mut Claims, steps: &[(u64, &Step)], since: i64, in_turn: &[String]) {
    claims.retain(|mr, c| {
        c.at >= since
            || in_turn.contains(&c.reviewer)
            || steps
                .iter()
                .find(|(n, _)| n == mr)
                .is_some_and(|(_, s)| !matches!(s, Step::Fix(_) | Step::Owner | Step::Held(_)))
    });
}

/// Drops the claims among `asked` whose MR is merged or closed, and says how many. One the forge
/// does not answer for stays.
fn drop_ended(
    claims: &mut Claims,
    fleet: &impl Fleet,
    asked: impl Fn(u64, &Claim) -> bool,
) -> usize {
    let before = claims.len();
    claims.retain(|mr, c| {
        !asked(*mr, c)
            || !fleet.ended(*mr).unwrap_or_else(|e| {
                warn(&format!("!{mr} stays with {}: {e}", c.reviewer));
                false
            })
    });
    before - claims.len()
}

/// MRs that need a reviewer: those triage says so of, and those one already holds.
fn waiting(claims: &Claims, steps: &[(u64, &Step)]) -> usize {
    let unclaimed = steps
        .iter()
        .filter(|(n, s)| matches!(s, Step::Review | Step::Merge) && !claims.contains_key(n))
        .count();
    claims.len() + unclaimed
}

/// What a reviewer's screen and last Stop hook say of it.
#[derive(Debug, Default)]
struct Seen {
    in_turn: bool,
    /// The footer counts a background shell, monitor or agent.
    background: bool,
    /// An empty input box is on screen: no dialog, no half-typed line.
    clear_input: bool,
    stop: Option<Stop>,
}

impl Seen {
    fn of(session: &str) -> Self {
        let screen = tmux::get_session_output(session, Some(15));
        Seen {
            in_turn: super::master::in_a_turn(session).unwrap_or(true),
            background: screen.map_or(true, |s| background_in(&s)),
            clear_input: tmux::input_draft(session).as_deref() == Some(""),
            stop: last_stop(session),
        }
    }

    /// Why ending the session now would lose work; None when nothing says so.
    fn at_work(&self) -> Option<&'static str> {
        if self.in_turn {
            return Some("is mid-turn");
        }
        if self.background || self.stop.as_ref().is_some_and(|s| s.in_flight > 0) {
            return Some("has a background task or reminder in flight");
        }
        None
    }

    /// Nothing in flight, on the word of a Stop hook and not only the screen.
    fn at_rest(&self) -> bool {
        self.at_work().is_none() && self.clear_input && self.stop.is_some()
    }

    fn idle_for(&self, now: i64) -> i64 {
        self.stop.as_ref().map_or(0, |s| now - s.at)
    }
}

/// Whether a session is mid-turn or has a background task in flight, as its screen tells.
pub(super) fn busy(session: &str) -> Result<bool, String> {
    let screen = tmux::get_session_output(session, Some(15))?;
    Ok(super::master::shows_a_turn(&screen) || background_in(&screen))
}

/// Whether the lines under the input box count work in flight, as in `· 1 shell ·`.
fn background_in(screen: &str) -> bool {
    let footer = screen.rsplit("\n─").next().unwrap_or_default();
    footer.split(['·', '\n']).any(|part| {
        let mut words = part.split_whitespace();
        let counted = words.next().is_some_and(|w| w.parse::<u32>().is_ok());
        counted
            && words.any(|w| {
                let one = w.trim_end_matches('s');
                ["shell", "monitor", "agent", "task", "workflow"].contains(&one)
            })
    })
}

/// Spare reviewers to stop, highest number first, never below what the queue calls for.
fn spare(running: &[String], wanted: usize, mut may_stop: impl FnMut(&str) -> bool) -> Vec<String> {
    let extra = running.len().saturating_sub(wanted);
    running
        .iter()
        .rev()
        .filter(|r| may_stop(r))
        .take(extra)
        .cloned()
        .collect()
}

fn queue_file() -> Result<PathBuf, String> {
    let dir = state_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("reviewers.json"))
}

fn read_queue(file: &Path) -> Result<Queue, String> {
    let body = std::fs::read(file).map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

/// The kept claims. When the file is missing or unreadable, those the running reviewers'
/// sessions carry, unsettled; an error when the sessions do not answer.
fn queue_or_noted(file: &Path, fleet: &impl Fleet) -> Result<Queue, String> {
    let lost = match read_queue(file) {
        Ok(queue) => return Ok(queue),
        Err(e) => e,
    };
    let mut claims = Claims::new();
    for reviewer in fleet.running()? {
        for mr in fleet.noted(&reviewer)? {
            let claim = Claim {
                reviewer: reviewer.clone(),
                at: 0,
                told: true,
            };
            claims.insert(mr, claim);
        }
    }
    warn(&format!(
        "no reviewer claims in {}: {lost}; {} taken from the sessions",
        file.display(),
        claims.len()
    ));
    Ok(Queue {
        claims,
        ..Queue::default()
    })
}

/// Writes on each reviewer's session the MRs it was told it holds.
fn note_claims(before: &Claims, now: &Claims, fleet: &impl Fleet) {
    let reviewers: BTreeSet<&String> = before
        .values()
        .chain(now.values())
        .map(|c| &c.reviewer)
        .collect();
    for reviewer in reviewers {
        let of = |c: &Claim| c.told && c.reviewer == *reviewer;
        let mrs: Vec<u64> = now
            .iter()
            .filter(|(_, c)| of(c))
            .map(|(mr, _)| *mr)
            .collect();
        if let Err(e) = fleet.note(reviewer, &mrs) {
            log::debug!("claims not noted on {reviewer}: {e}");
        }
    }
}

/// Logs a warning, on stderr in the `handy` command, which has no logger.
fn warn(line: &str) {
    if log::max_level() == log::LevelFilter::Off {
        eprintln!("{line}");
    } else {
        log::warn!("{line}");
    }
}

/// Runs `act` on the queue while no other process hands out MRs or stops a reviewer. It is
/// saved even when `act` fails, since sessions may have changed by then.
fn with_queue<T>(
    file: &Path,
    fleet: &impl Fleet,
    act: impl FnOnce(&mut Queue) -> Result<T, String>,
) -> Result<T, String> {
    let lock = std::fs::File::create(file.with_extension("lock")).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let mut queue = queue_or_noted(file, fleet)?;
    let before = queue.claims.clone();
    let out = act(&mut queue);
    let part = file.with_extension("part");
    let body = serde_json::to_vec(&queue).map_err(|e| e.to_string())?;
    std::fs::write(&part, body)
        .and_then(|()| std::fs::rename(&part, file))
        .map_err(|e| format!("reviewer queue not saved: {e}"))?;
    note_claims(&before, &queue.claims, fleet);
    out
}

fn stop_file(session: &str) -> std::io::Result<std::path::PathBuf> {
    Ok(state_dir()?.join(format!("stop-{session}.json")))
}

fn last_stop(session: &str) -> Option<Stop> {
    serde_json::from_slice(&std::fs::read(stop_file(session).ok()?).ok()?).ok()
}

/// What a Stop hook's input leaves in flight; None from a Claude Code that does not say.
fn in_flight(input: &serde_json::Value) -> Option<usize> {
    let count = |key: &str| input.get(key)?.as_array().map(Vec::len);
    Some(count("background_tasks")? + count("session_crons")?)
}

/// Keeps what a reviewer left running when its turn ended. A turn that failed says nothing,
/// so that reviewer is not taken for idle.
pub(super) fn note_stop(session: &str, event: &str, input: &serde_json::Value) {
    if reviewer_number(session).is_none() || event == "permission" {
        return;
    }
    let stop = in_flight(input)
        .filter(|_| event == "stop")
        .map(|in_flight| Stop {
            at: chrono::Utc::now().timestamp(),
            in_flight,
        });
    match (stop, stop_file(session)) {
        (Some(s), Ok(file)) => {
            let _ = std::fs::write(file, serde_json::to_vec(&s).unwrap_or_default());
        }
        _ => forget_stop(session),
    }
}

/// A session starting under a reused name has not finished a turn yet.
pub(super) fn forget_stop(session: &str) {
    if let Ok(file) = stop_file(session) {
        let _ = std::fs::remove_file(file);
    }
}

/// The reviewer sessions a queue is fitted to.
trait Fleet {
    /// Every reviewer session, with an agent in it or not.
    fn live(&self) -> Result<Vec<String>, String>;
    /// Sessions with an agent in them, by number.
    fn running(&self) -> Result<Vec<String>, String>;
    fn seen(&self, reviewer: &str) -> Seen;
    fn in_turn(&self, reviewer: &str) -> Result<bool, String>;
    /// False when it already ran.
    fn start(&self, reviewer: &str) -> Result<bool, String>;
    /// Types a line into a reviewer, once its input box is up when it only now started.
    fn tell(&self, reviewer: &str, line: &str, started: bool) -> Result<(), Unsent>;
    /// Whether it has rested long enough to be stopped.
    fn rested(&self, reviewer: &str) -> bool;
    /// Stops it unless it took up work since; true when it is gone.
    fn stop(&self, reviewer: &str) -> bool;
    /// Ends the session whatever it is doing.
    fn kill(&self, reviewer: &str) -> Result<(), String>;
    /// Whether the forge says an MR is merged or closed.
    fn ended(&self, mr: u64) -> Result<bool, String>;
    /// Keeps on its session which MRs a reviewer holds, for as long as the session lives.
    fn note(&self, reviewer: &str, mrs: &[u64]) -> Result<(), String>;
    fn noted(&self, reviewer: &str) -> Result<Vec<u64>, String>;
}

const NOTED_MRS: &str = "HANDY_REVIEWS";

struct Tmux<'a> {
    repo: &'a str,
    repo_path: &'a str,
}

impl Fleet for Tmux<'_> {
    fn live(&self) -> Result<Vec<String>, String> {
        live_reviewers()
    }

    fn seen(&self, reviewer: &str) -> Seen {
        Seen::of(reviewer)
    }

    fn kill(&self, reviewer: &str) -> Result<(), String> {
        tmux::kill_session(reviewer)?;
        forget_stop(reviewer);
        Ok(())
    }

    fn ended(&self, mr: u64) -> Result<bool, String> {
        let state = super::forge::get_pr(self.repo, mr)?.state;
        Ok(["merged", "closed"].contains(&state.to_lowercase().as_str()))
    }

    fn running(&self) -> Result<Vec<String>, String> {
        running_reviewers()
    }

    fn in_turn(&self, reviewer: &str) -> Result<bool, String> {
        super::master::in_a_turn(reviewer)
    }

    fn start(&self, reviewer: &str) -> Result<bool, String> {
        start_reviewer(reviewer, self.repo, self.repo_path)
    }

    fn tell(&self, reviewer: &str, line: &str, started: bool) -> Result<(), Unsent> {
        let deadline = Instant::now() + START_WAIT;
        while started && tmux::input_draft(reviewer).is_none() {
            if Instant::now() >= deadline {
                let why = format!("{reviewer} started but shows no input box");
                return Err(Unsent::Nothing(why));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        tmux::type_line(reviewer, line)
    }

    fn rested(&self, reviewer: &str) -> bool {
        let seen = Seen::of(reviewer);
        seen.at_rest() && seen.idle_for(chrono::Utc::now().timestamp()) >= IDLE_SECS
    }

    fn stop(&self, reviewer: &str) -> bool {
        let gone = Seen::of(reviewer).at_rest() && tmux::kill_session(reviewer).is_ok();
        if gone {
            forget_stop(reviewer);
        }
        gone
    }

    fn note(&self, reviewer: &str, mrs: &[u64]) -> Result<(), String> {
        let mrs: Vec<String> = mrs.iter().map(u64::to_string).collect();
        tmux::set_session_env(reviewer, NOTED_MRS, &mrs.join(","))
    }

    fn noted(&self, reviewer: &str) -> Result<Vec<u64>, String> {
        let mrs = tmux::session_env(reviewer, NOTED_MRS)?.unwrap_or_default();
        Ok(mrs.split(',').filter_map(|mr| mr.parse().ok()).collect())
    }
}

fn running_reviewers() -> Result<Vec<String>, String> {
    let mut running = Vec::new();
    for s in live_reviewers()? {
        if tmux::pane_runs_agent(&s)? {
            running.push(s);
        }
    }
    Ok(running)
}

/// The running reviewer that holds the MR, claiming one for it, started if the queue calls
/// for one more. True when it was started here.
fn settle(q: &mut Queue, mr: u64, fleet: &impl Fleet) -> Result<(String, bool), String> {
    let running = fleet.running()?;
    let claims = &mut q.claims;
    let holder = claims.get_mut(&mr);
    if let Some(c) = holder.filter(|c| running.contains(&c.reviewer)) {
        c.at = chrono::Utc::now().timestamp();
        return Ok((c.reviewer.clone(), false));
    }
    let before = (!q.settled).then(|| by_number(claims, mr, &running));
    let choice = before.flatten().or_else(|| pick(claims, mr, &running));
    let (reviewer, started) = match choice {
        Some(r) => (r, false),
        None => {
            let next = reviewer_session(first_free(&running));
            match fleet.start(&next) {
                Ok(started) => (next, started),
                Err(e) => {
                    fleet.running()?;
                    let least = running.iter().min_by_key(|r| load_of(claims, r));
                    (least.ok_or(e)?.clone(), false)
                }
            }
        }
    };
    let claim = Claim {
        reviewer: reviewer.clone(),
        at: chrono::Utc::now().timestamp(),
        told: false,
    };
    claims.insert(mr, claim);
    Ok((reviewer, started))
}

/// Types a line about MRs into the reviewer holding them, and keeps whether it arrived. One that
/// may have counts as told, or the next round would hand the MRs over twice.
fn tell(
    claims: &mut Claims,
    mrs: &[u64],
    (reviewer, started): (&str, bool),
    line: &str,
    fleet: &impl Fleet,
) -> Result<(), String> {
    let sent = fleet.tell(reviewer, line, started);
    for mr in mrs {
        if let Some(c) = claims.get_mut(mr) {
            c.told = matches!(sent, Ok(()) | Err(Unsent::Unknown(_)));
        }
    }
    Ok(sent?)
}

/// Names the running reviewer that holds an MR, and changes nothing.
pub fn which(mr: u64, repo: &str, repo_path: &str) -> Result<String, String> {
    which_in(&queue_file()?, mr, &Tmux { repo, repo_path })
}

fn which_in(file: &Path, mr: u64, fleet: &impl Fleet) -> Result<String, String> {
    let holder = queue_or_noted(file, fleet)?.claims.remove(&mr);
    let running = fleet.running()?;
    Ok(holder
        .map(|c| c.reviewer)
        .filter(|r| running.contains(r))
        .unwrap_or_else(|| format!("no running reviewer holds !{mr} yet")))
}

/// Types `line` about an MR into the session of the reviewer it belongs to.
pub fn hand(mr: u64, line: &str, repo: &str, repo_path: &str) -> Result<String, String> {
    hand_in(&queue_file()?, mr, line, &Tmux { repo, repo_path })
}

fn hand_in(file: &Path, mr: u64, line: &str, fleet: &impl Fleet) -> Result<String, String> {
    with_queue(file, fleet, |q| {
        let (reviewer, started) = settle(q, mr, fleet)?;
        tell(&mut q.claims, &[mr], (&reviewer, started), line, fleet)?;
        Ok(reviewer)
    })
}

/// Whether any reviewer runs to hand an MR to.
pub fn any_running() -> Result<bool, String> {
    Ok(!running_reviewers()?.is_empty())
}

/// The MRs held by reviewers, for the board.
pub fn claims() -> Vec<ReviewerClaim> {
    queue_file()
        .ok()
        .and_then(|f| read_queue(&f).ok())
        .unwrap_or_default()
        .claims
        .into_iter()
        .filter_map(|(mr, c)| {
            Some(ReviewerClaim {
                mr: mr.try_into().ok()?,
                reviewer: c.reviewer,
            })
        })
        .collect()
}

/// Triages the open MRs, then hands out the ones no running reviewer holds, starts reviewers up
/// to what the queue calls for and stops idle ones above it.
pub fn scale(repo: &str, repo_path: &str) -> Result<Vec<String>, String> {
    let since = chrono::Utc::now().timestamp();
    let mrs = super::mrs::triage(repo)?;
    let steps: Vec<(u64, &Step)> = mrs.iter().map(|(n, _, s)| (*n, s)).collect();
    fit(&queue_file()?, &steps, since, &Tmux { repo, repo_path })
}

fn fit(
    file: &Path,
    steps: &[(u64, &Step)],
    since: i64,
    fleet: &impl Fleet,
) -> Result<Vec<String>, String> {
    with_queue(file, fleet, |q| {
        let mut changed = Vec::new();
        let running = fleet.running()?;
        let mut in_turn = Vec::new();
        for r in &running {
            if fleet.in_turn(r)? {
                in_turn.push(r.clone());
            }
        }
        release(&mut q.claims, steps, since, &in_turn);
        drop_ended(&mut q.claims, fleet, |mr, _| {
            !steps.iter().any(|(n, _)| *n == mr)
        });
        q.waiting = waiting(&q.claims, steps);

        let mut to_tell: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        let mut fresh = Vec::new();
        let mut all_held = true;
        for mr in unheld(&q.claims, steps, &running) {
            match settle(q, mr, fleet) {
                Ok((to, started)) => {
                    if started {
                        changed.push(format!("{to} started"));
                        fresh.push(to.clone());
                    }
                    to_tell.entry(to).or_default().push(mr);
                }
                Err(e) => {
                    all_held = false;
                    warn(&format!("!{mr} has no reviewer: {e}"));
                }
            }
        }
        for (to, mrs) in &to_tell {
            let names: Vec<String> = mrs.iter().map(|mr| format!("!{mr}")).collect();
            let names = names.join(", ");
            let started = fresh.contains(to);
            let line = format!("review {names}");
            match tell(&mut q.claims, mrs, (to, started), &line, fleet) {
                Ok(()) => changed.push(format!("{names} handed to {to}")),
                Err(e) => warn(&format!(
                    "{to} holds {names}, which it was told is not certain: {e}"
                )),
            }
        }
        let was_settled = std::mem::replace(&mut q.settled, all_held);

        let need = wanted(q.waiting);
        let mut running = fleet.running()?;
        while running.len() < need {
            let next = reviewer_session(first_free(&running));
            if let Err(e) = fleet.start(&next) {
                warn(&format!("{next} not started: {e}"));
                break;
            }
            changed.push(format!("{next} started"));
            running.push(next);
        }
        running.sort_by_key(|s| reviewer_number(s));

        if !(was_settled && all_held) {
            return Ok(changed);
        }
        let claims = &q.claims;
        for session in spare(&running, need, |r| {
            load_of(claims, r) == 0 && fleet.rested(r)
        }) {
            if fleet.stop(&session) {
                changed.push(format!("{session} stopped"));
            }
        }
        Ok(changed)
    })
}

/// The MRs to hand out: those waiting that nobody holds, and those whose reviewer is gone or
/// was never told. One a worker is on waits for the worker.
fn unheld(claims: &Claims, steps: &[(u64, &Step)], running: &[String]) -> Vec<u64> {
    let mut mrs: Vec<u64> = steps
        .iter()
        .filter(|(n, s)| matches!(s, Step::Review | Step::Merge) && !claims.contains_key(n))
        .map(|(n, _)| *n)
        .collect();
    let lost = |c: &Claim| !c.told || !running.contains(&c.reviewer);
    let worked_on = |mr: &u64| {
        steps
            .iter()
            .any(|(n, s)| n == mr && matches!(s, Step::Held(_)))
    };
    let again = claims.iter().filter(|(n, c)| lost(c) && !worked_on(n));
    mrs.extend(again.map(|(n, _)| *n));
    mrs.sort_unstable();
    mrs
}

/// A fresh reviewer under the same name, told which MRs are still its own. One the queue does
/// not need is stopped instead.
pub fn restart(session: &str, repo: &str, repo_path: &str) -> Result<String, String> {
    if reviewer_number(session).is_none() {
        return Err(format!("{session} is not a reviewer session"));
    }
    restart_in(&queue_file()?, session, &Tmux { repo, repo_path })
}

fn restart_in(file: &Path, session: &str, fleet: &impl Fleet) -> Result<String, String> {
    with_queue(file, fleet, |q| {
        if !fleet.live()?.iter().any(|s| s == session) {
            return Err(format!(
                "{session} is not running; the app starts reviewers as the queue needs them"
            ));
        }
        let seen = fleet.seen(session);
        if let Some(why) = seen.at_work() {
            return Err(format!("{session} {why}; restart it after its next report"));
        }
        let ended = drop_ended(&mut q.claims, fleet, |_, c| c.reviewer == session);
        q.waiting = q.waiting.saturating_sub(ended);
        let held: Vec<u64> = q
            .claims
            .iter()
            .filter(|(_, c)| c.reviewer == session)
            .map(|(mr, _)| *mr)
            .collect();
        let need = wanted(q.waiting.max(q.claims.len()));
        let extra = fleet.running()?.len() > need;
        fleet.kill(session)?;
        if q.settled && extra && held.is_empty() && seen.at_rest() {
            return Ok(format!(
                "{session} stopped: the queue needs {need} reviewer{}",
                if need == 1 { "" } else { "s" }
            ));
        }
        fleet.start(session)?;
        if !held.is_empty() {
            let names: Vec<String> = held.iter().map(|mr| format!("!{mr}")).collect();
            let line = format!("[handy] still yours: {}", names.join(", "));
            tell(&mut q.claims, &held, (session, true), &line, fleet)?;
        }
        Ok(format!("{session} restarted"))
    })
}

#[cfg(test)]
mod tests {
    use super::super::master::REVIEWER_SESSION as REVIEWER;
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;
    use std::cell::{Cell, RefCell};

    fn sessions(ns: &[u64]) -> Vec<String> {
        ns.iter().map(|n| reviewer_session(*n)).collect()
    }

    fn held(by: &[(u64, u64)]) -> Claims {
        by.iter()
            .map(|(mr, n)| {
                let claim = Claim {
                    reviewer: reviewer_session(*n),
                    at: 100,
                    told: true,
                };
                (*mr, claim)
            })
            .collect()
    }

    fn resting(at: i64) -> Seen {
        Seen {
            clear_input: true,
            stop: Some(Stop { at, in_flight: 0 }),
            ..Seen::default()
        }
    }

    #[test]
    fn reviewers_follow_the_queue_between_the_floor_and_the_most() {
        assert_eq!(wanted(0), 1);
        assert_eq!(wanted(6), 1);
        assert_eq!(wanted(7), 2);
        assert_eq!(wanted(13), 3);
        assert_eq!(wanted(500), MAX_REVIEWERS as usize);
    }

    #[test]
    fn a_new_mr_goes_to_the_reviewers_that_stay() {
        let three = sessions(&[1, 2, 3]);
        assert_eq!(pick(&held(&[]), 7, &three), Some(reviewer_session(1)));
        let six = held(&[(1, 1), (2, 1), (3, 1), (4, 2), (5, 2), (6, 3)]);
        assert_eq!(
            pick(&six, 7, &three),
            Some(reviewer_session(2)),
            "seven MRs call for two, so the third runs dry"
        );
        assert_eq!(
            pick(&six, 7, &sessions(&[2, 5])),
            Some(reviewer_session(5)),
            "numbers may have gaps"
        );
    }

    #[test]
    fn a_reviewer_starts_when_the_running_ones_are_full() {
        assert_eq!(pick(&held(&[]), 7, &[]), None);
        let full = held(&[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1)]);
        assert_eq!(pick(&full, 7, &sessions(&[1])), None);
        assert_eq!(
            pick(&full, 6, &sessions(&[1])),
            Some(reviewer_session(1)),
            "an MR moving is not counted twice"
        );
        assert_eq!(first_free(&sessions(&[1, 3])), 2);
        assert_eq!(first_free(&[]), 1);
    }

    #[test]
    fn a_claim_ends_when_the_mr_leaves_the_reviewer() {
        let (merge, review, fix) = (Step::Merge, Step::Review, Step::Fix("x".into()));
        let (wait, owner, leave) = (
            Step::Wait("pipeline running".into()),
            Step::Owner,
            Step::Leave("another session".into()),
        );
        let steps = [
            (1, &merge),
            (2, &review),
            (3, &wait),
            (4, &leave),
            (5, &fix),
            (6, &owner),
        ];
        let all = held(&[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1), (7, 1)]);

        let mut claims = all.clone();
        release(&mut claims, &steps, 200, &[]);
        assert_eq!(claims.keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);

        let mut claims = all.clone();
        release(&mut claims, &steps, 200, &sessions(&[1]));
        assert_eq!(claims, all, "its reviewer is mid-turn");

        let mut claims = all.clone();
        release(&mut claims, &steps, 100, &[]);
        assert_eq!(claims, all, "handed over while the triage ran");
    }

    #[test]
    fn the_queue_counts_held_and_unclaimed_mrs_once() {
        let (review, wait, fix) = (
            Step::Review,
            Step::Wait("pipeline running".into()),
            Step::Fix("x".into()),
        );
        let steps = [
            (1, &review),
            (2, &review),
            (3, &wait),
            (4, &wait),
            (5, &fix),
        ];
        assert_eq!(waiting(&held(&[(1, 1), (3, 1)]), &steps), 3);
        assert_eq!(waiting(&held(&[]), &steps), 2);
    }

    #[test]
    fn only_spare_reviewers_stop_from_the_highest() {
        let three = sessions(&[1, 2, 3]);
        assert_eq!(spare(&three, 1, |_| true), sessions(&[3, 2]));
        assert_eq!(spare(&three, 2, |_| true), sessions(&[3]));
        assert_eq!(
            spare(&three, 1, |r| r != reviewer_session(3)),
            sessions(&[2, 1]),
            "the one at work is the one that stays"
        );
        assert!(spare(&three, 1, |_| false).is_empty());
        assert!(spare(&sessions(&[4]), 1, |_| true).is_empty());
    }

    #[test]
    fn a_reviewer_at_work_is_not_at_rest() {
        assert!(resting(0).at_rest());
        assert_eq!(resting(40).idle_for(100), 60);
        let turn = Seen {
            in_turn: true,
            ..resting(0)
        };
        assert!(!turn.at_rest() && turn.at_work().is_some());
        let shell = Seen {
            background: true,
            ..resting(0)
        };
        assert!(!shell.at_rest() && shell.at_work().is_some());
        let reminder = Seen {
            stop: Some(Stop {
                at: 0,
                in_flight: 1,
            }),
            ..resting(0)
        };
        assert!(!reminder.at_rest() && reminder.at_work().is_some());
        let dialog = Seen {
            clear_input: false,
            ..resting(0)
        };
        assert!(!dialog.at_rest());
        let unheard = Seen {
            stop: None,
            ..resting(0)
        };
        assert!(!unheard.at_rest() && unheard.at_work().is_none());
    }

    #[test]
    fn the_footer_shows_background_work() {
        let screen = |mode: &str| {
            format!("⏺ 1 task left\n\n✻ Baked for 2s\n\n── handy-reviewer-1 ─\n❯ \n────\n  [X]\n  ⏵⏵ {mode}")
        };
        assert!(background_in(&screen(
            "auto mode on · 1 shell · ↓ to manage"
        )));
        assert!(background_in(&screen("auto mode on · 2 monitors")));
        assert!(!background_in(&screen("auto mode on (shift+tab to cycle)")));
    }

    #[test]
    fn a_stop_hook_says_what_is_in_flight() {
        let input = serde_json::json!({
            "background_tasks": [{ "type": "shell" }],
            "session_crons": [{ "recurring": false }],
        });
        assert_eq!(in_flight(&input), Some(2));
        let none = serde_json::json!({ "background_tasks": [], "session_crons": [] });
        assert_eq!(in_flight(&none), Some(0));
        assert_eq!(in_flight(&serde_json::json!({})), None);
    }

    #[test]
    fn claims_outlive_the_process_even_when_the_hand_over_failed() {
        let all = held(&[(1173, 2)]);
        let file = queue_file().unwrap();
        let fleet = Paper::with(&[2]);
        let failed: Result<(), String> = with_queue(&file, &fleet, |q| {
            q.claims = all.clone();
            Err("not told".into())
        });
        assert!(failed.is_err());
        let again = with_queue(&file, &fleet, |q| Ok(q.claims.clone()));
        assert_eq!(again, Ok(all));
        assert_eq!(claims()[0].mr, 1173);
    }

    #[test]
    fn a_failed_turn_is_not_a_rest() {
        let session = "handy-reviewer-91";
        let none = serde_json::json!({ "background_tasks": [], "session_crons": [] });
        note_stop(session, "stop", &none);
        assert_eq!(last_stop(session).map(|s| s.in_flight), Some(0));
        note_stop(session, "permission", &none);
        assert!(last_stop(session).is_some());
        note_stop(session, "failure", &none);
        assert_eq!(last_stop(session), None);
    }

    /// Reviewers as sessions on paper: all at rest, and every line told to them kept.
    #[derive(Default)]
    struct Paper {
        running: RefCell<Vec<String>>,
        told: RefCell<Vec<(String, String)>>,
        stopped: RefCell<Vec<String>>,
        deaf: Cell<bool>,
        unclear: Cell<bool>,
        no_start: Cell<bool>,
        silent: Cell<bool>,
        dies_on_start: Cell<bool>,
        busy: Cell<bool>,
        ended: RefCell<Vec<u64>>,
        no_forge: Cell<bool>,
        notes: RefCell<BTreeMap<String, Vec<u64>>>,
    }

    impl Paper {
        fn with(ns: &[u64]) -> Self {
            Paper {
                running: RefCell::new(sessions(ns)),
                ..Paper::default()
            }
        }

        /// The claims in the file, each checked to have been told to its running holder.
        fn told_claims(&self, file: &Path) -> Vec<u64> {
            let claims = read_queue(file).unwrap().claims;
            for (mr, c) in &claims {
                assert!(self.running().unwrap().contains(&c.reviewer), "!{mr} {c:?}");
                let told = self.told.borrow();
                let names = |line: &str| line.split([' ', ',']).any(|w| w == format!("!{mr}"));
                assert!(
                    told.iter().any(|(r, l)| *r == c.reviewer && names(l)),
                    "{} holds !{mr} and was never told: {told:?}",
                    c.reviewer
                );
            }
            claims.into_keys().collect()
        }
    }

    impl Fleet for Paper {
        fn live(&self) -> Result<Vec<String>, String> {
            self.running()
        }
        fn seen(&self, _: &str) -> Seen {
            Seen {
                in_turn: self.busy.get(),
                ..resting(0)
            }
        }
        fn kill(&self, reviewer: &str) -> Result<(), String> {
            self.stop(reviewer);
            Ok(())
        }
        fn ended(&self, mr: u64) -> Result<bool, String> {
            if self.no_forge.get() {
                return Err("GitLab did not answer".into());
            }
            Ok(self.ended.borrow().contains(&mr))
        }
        fn running(&self) -> Result<Vec<String>, String> {
            if self.silent.get() {
                return Err("no answer".into());
            }
            let mut running = self.running.borrow().clone();
            running.sort_by_key(|s| reviewer_number(s));
            Ok(running)
        }
        fn in_turn(&self, _: &str) -> Result<bool, String> {
            Ok(self.busy.get())
        }
        fn start(&self, reviewer: &str) -> Result<bool, String> {
            if self.dies_on_start.get() {
                self.silent.set(true);
            }
            if self.no_start.get() || self.silent.get() {
                return Err("no room".into());
            }
            self.running.borrow_mut().push(reviewer.into());
            Ok(true)
        }
        fn tell(&self, reviewer: &str, line: &str, _: bool) -> Result<(), Unsent> {
            if self.deaf.get() {
                return Err(Unsent::Nothing("no input box".into()));
            }
            if self.unclear.get() {
                return Err(Unsent::Unknown("a choice is up".into()));
            }
            self.told.borrow_mut().push((reviewer.into(), line.into()));
            Ok(())
        }
        fn rested(&self, _: &str) -> bool {
            true
        }
        fn stop(&self, reviewer: &str) -> bool {
            self.running.borrow_mut().retain(|r| r != reviewer);
            self.stopped.borrow_mut().push(reviewer.into());
            self.notes.borrow_mut().remove(reviewer);
            true
        }
        fn note(&self, reviewer: &str, mrs: &[u64]) -> Result<(), String> {
            let mut notes = self.notes.borrow_mut();
            notes.insert(reviewer.into(), mrs.to_vec());
            Ok(())
        }
        fn noted(&self, reviewer: &str) -> Result<Vec<u64>, String> {
            Ok(self
                .notes
                .borrow()
                .get(reviewer)
                .cloned()
                .unwrap_or_default())
        }
    }

    fn later() -> i64 {
        chrono::Utc::now().timestamp() + 60
    }

    fn all_review(mrs: std::ops::RangeInclusive<u64>) -> Vec<(u64, &'static Step)> {
        mrs.map(|n| (n, &Step::Review)).collect()
    }

    #[test]
    fn a_hand_over_before_the_first_pass_costs_no_reviewer_its_mrs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1, 2, 3]);
        assert_eq!(
            hand_in(&file, 1174, "review !1174", &fleet),
            Ok(reviewer_session(2)),
            "the one it was already with"
        );
        fit(&file, &all_review(1173..=1175), later(), &fleet).unwrap();
        assert!(fleet.stopped.borrow().is_empty());
        assert_eq!(fleet.told_claims(&file), [1173, 1174, 1175]);
        fit(&file, &all_review(1173..=1175), later(), &fleet).unwrap();
        assert!(fleet.stopped.borrow().is_empty(), "each holds one");
    }

    #[test]
    fn a_corrupt_file_stops_nobody_and_every_mr_is_held_again() {
        let dir = tempfile::tempdir().unwrap();
        for hand_first in [true, false] {
            let file = dir.path().join(format!("{hand_first}.json"));
            std::fs::write(&file, "{\"claims\":{\"1173\"").unwrap();
            let fleet = Paper::with(&[1, 2, 3]);
            if hand_first {
                hand_in(&file, 1173, "review !1173", &fleet).unwrap();
            }
            fit(&file, &all_review(1173..=1174), later(), &fleet).unwrap();
            assert!(fleet.stopped.borrow().is_empty());
            assert_eq!(fleet.told_claims(&file), [1173, 1174]);
        }
    }

    #[test]
    fn a_lost_file_costs_no_running_reviewer_its_claims() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1, 2, 3]);
        fit(&file, &all_review(1430..=1435), later(), &fleet).unwrap();
        let before = read_queue(&file).unwrap().claims;
        let told = fleet.told.borrow().len();
        let holders = |claims: &Claims| -> Vec<(u64, String)> {
            let of = |(mr, c): (&u64, &Claim)| (*mr, c.reviewer.clone());
            claims.iter().map(of).collect()
        };
        for broken in [None, Some("{\"claims\":{\"14")] {
            std::fs::remove_file(&file).unwrap();
            if let Some(body) = broken {
                std::fs::write(&file, body).unwrap();
            }
            for (mr, reviewer) in holders(&before) {
                assert_eq!(which_in(&file, mr, &fleet), Ok(reviewer));
            }
            fleet.silent.set(true);
            assert!(which_in(&file, 1430, &fleet).is_err());
            assert!(hand_in(&file, 1430, "x", &fleet).is_err());
            assert!(read_queue(&file).is_err(), "nothing is saved over it");
            fleet.silent.set(false);
            fit(&file, &all_review(1430..=1435), later(), &fleet).unwrap();
            assert_eq!(
                holders(&read_queue(&file).unwrap().claims),
                holders(&before)
            );
            assert_eq!(fleet.told.borrow().len(), told, "nobody is told again");
        }
        fit(&file, &[], later(), &fleet).unwrap();
        assert!(fleet.notes.borrow().values().all(Vec::is_empty));
    }

    #[test]
    fn a_session_carries_its_claims() {
        let tmux =
            StandIn::patient("case \"$*\" in *show-env*) echo 'HANDY_REVIEWS=1430,1454';; esac");
        let fleet = Tmux {
            repo: "kbve/workspace",
            repo_path: "/tmp",
        };
        assert_eq!(fleet.note("handy-reviewer-3", &[1430, 1454]), Ok(()));
        assert!(tmux.ran("set-environment -t =handy-reviewer-3 HANDY_REVIEWS 1430,1454"));
        assert_eq!(fleet.noted("handy-reviewer-3"), Ok(vec![1430, 1454]));
        tmux.plays("true");
        assert_eq!(fleet.noted("handy-reviewer-3"), Ok(vec![]));
        tmux.plays(NEVER);
        assert!(fleet.noted("handy-reviewer-3").is_err());
    }

    #[test]
    fn asking_which_claims_nothing_and_a_pass_hands_out_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        hand_in(&file, 1, "review !1", &fleet).unwrap();
        fleet.start(&reviewer_session(2)).unwrap();
        let before = std::fs::read(&file).unwrap();
        assert_eq!(which_in(&file, 1, &fleet), Ok(reviewer_session(1)));
        for mr in 2..=8 {
            assert!(!which_in(&file, mr, &fleet).unwrap().contains(REVIEWER));
        }
        assert_eq!(std::fs::read(&file).unwrap(), before);
        fit(&file, &all_review(1..=8), later(), &fleet).unwrap();
        assert_eq!(fleet.told_claims(&file), (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn a_reviewer_that_could_not_be_told_is_told_on_the_next_pass() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        fleet.deaf.set(true);
        assert!(hand_in(&file, 5, "review !5", &fleet).is_err());
        fit(&file, &all_review(5..=6), later(), &fleet).unwrap();
        fleet.deaf.set(false);
        fit(&file, &all_review(5..=6), later(), &fleet).unwrap();
        assert_eq!(fleet.told_claims(&file), [5, 6]);
        let told = fleet.told.borrow().len();
        fit(&file, &all_review(5..=6), later(), &fleet).unwrap();
        assert_eq!(fleet.told.borrow().len(), told, "told once");
    }

    #[test]
    fn a_reviewer_that_may_have_been_told_is_not_told_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        fleet.unclear.set(true);
        assert!(hand_in(&file, 5, "review !5", &fleet).is_err_and(|e| e.contains("unknown")));
        fleet.unclear.set(false);
        fit(&file, &all_review(5..=5), later(), &fleet).unwrap();
        assert!(fleet.told.borrow().is_empty());
    }

    #[test]
    fn a_pass_that_finds_no_file_stops_nobody_and_the_next_one_may() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1, 2, 3]);
        fit(&file, &[], later(), &fleet).unwrap();
        assert!(fleet.stopped.borrow().is_empty());
        fit(&file, &[], later(), &fleet).unwrap();
        assert_eq!(*fleet.stopped.borrow(), sessions(&[3, 2]));
    }

    #[test]
    fn one_reviewer_is_not_given_a_whole_backlog() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        fit(&file, &all_review(1..=14), later(), &fleet).unwrap();
        assert_eq!(fleet.told_claims(&file).len(), 14);
        let claims = read_queue(&file).unwrap().claims;
        for r in fleet.running().unwrap() {
            assert!((1..=6).contains(&load_of(&claims, &r)), "{claims:?}");
        }
    }

    #[test]
    fn an_mr_nobody_can_take_leaves_the_queue_unsettled() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[]);
        fleet.no_start.set(true);
        fit(&file, &all_review(1..=1), later(), &fleet).unwrap();
        assert!(!read_queue(&file).unwrap().settled);
        *fleet.running.borrow_mut() = sessions(&[1, 2]);
        fit(&file, &all_review(1..=8), later(), &fleet).unwrap();
        assert!(fleet.stopped.borrow().is_empty());
        assert_eq!(fleet.told_claims(&file).len(), 8);
        assert!(read_queue(&file).unwrap().settled);
    }

    #[test]
    fn a_silent_server_moves_no_mr_and_starts_or_stops_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1, 2, 3]);
        for _ in 0..2 {
            fit(&file, &all_review(1..=13), later(), &fleet).unwrap();
        }
        let before = std::fs::read(&file).unwrap();
        fleet.silent.set(true);
        assert!(fit(&file, &[], later(), &fleet).is_err());
        assert!(hand_in(&file, 99, "review !99", &fleet).is_err());
        assert!(which_in(&file, 1, &fleet).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(fleet.stopped.borrow().is_empty());
        assert_eq!(*fleet.running.borrow(), sessions(&[1, 2, 3]));
    }

    #[test]
    fn an_mr_stays_put_when_the_server_falls_silent_on_a_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        keep(
            &file,
            held(&[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1)]),
        );
        fleet.dies_on_start.set(true);
        assert!(hand_in(&file, 7, "review !7", &fleet).is_err());
        assert!(!read_queue(&file).unwrap().claims.contains_key(&7));
    }

    #[test]
    fn the_real_fleet_reports_silence_and_types_and_kills_nothing() {
        let tmux = StandIn::new(NEVER);
        let fleet = Tmux {
            repo: "kbve/workspace",
            repo_path: "/tmp",
        };
        let r = reviewer_session(1);
        assert!(fleet.running().is_err());
        assert!(fleet.in_turn(&r).is_err());
        assert!(fleet.start(&r).is_err());
        assert!(!fleet.rested(&r) && !fleet.stop(&r));
        assert!(any_running().is_err());
        assert!(!tmux.ran("kill-session") && !tmux.ran("new-session"));
    }

    fn keep(file: &Path, claims: Claims) {
        with_queue(file, &Paper::default(), |q| {
            q.claims = claims;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn an_mr_a_worker_is_on_waits_for_the_worker() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let worker = Step::Held("handy-mr-5-1".into());
        let fleet = Paper::with(&[1]);
        keep(&file, held(&[(5, 1)]));
        fit(&file, &[(5, &worker)], later(), &fleet).unwrap();
        let q = read_queue(&file).unwrap();
        assert!(q.claims.is_empty(), "{:?}", q.claims);
        assert_eq!(q.waiting, 0);

        keep(&file, held(&[(5, 2)]));
        fit(&file, &[(5, &worker)], 100, &fleet).unwrap();
        assert!(
            fleet.told.borrow().is_empty(),
            "claimed while the triage ran, and its reviewer died"
        );

        fit(&file, &all_review(5..=5), later(), &fleet).unwrap();
        assert_eq!(fleet.told_claims(&file), [5], "the worker is done");
    }

    #[test]
    fn a_second_hand_over_refreshes_the_claim() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1, 2]);
        keep(&file, held(&[(5, 2)]));
        let since = chrono::Utc::now().timestamp();
        hand_in(&file, 5, "review !5", &fleet).unwrap();
        let fix = Step::Fix("review findings".into());
        fit(&file, &[(5, &fix)], since, &fleet).unwrap();
        let claims = read_queue(&file).unwrap().claims;
        assert_eq!(
            claims.get(&5).map(|c| c.reviewer.clone()),
            Some(reviewer_session(2)),
            "the triage began before the hand-over"
        );
    }

    /// A settled queue where the claims are all that waits.
    fn keep_settled(file: &Path, claims: Claims) {
        with_queue(file, &Paper::default(), |q| {
            q.waiting = claims.len();
            q.settled = true;
            q.claims = claims;
            Ok(())
        })
        .unwrap();
    }

    fn held_mrs(file: &Path) -> Vec<u64> {
        read_queue(file).unwrap().claims.into_keys().collect()
    }

    #[test]
    fn a_claim_ends_with_its_mr_even_when_its_reviewer_is_mid_turn() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        fleet.busy.set(true);
        *fleet.ended.borrow_mut() = vec![5];
        keep_settled(&file, held(&[(5, 1), (6, 1), (7, 1)]));

        fleet.no_forge.set(true);
        fit(&file, &all_review(7..=7), later(), &fleet).unwrap();
        assert_eq!(held_mrs(&file), [5, 6, 7], "GitLab did not answer");

        fleet.no_forge.set(false);
        fit(&file, &all_review(7..=7), later(), &fleet).unwrap();
        assert_eq!(held_mrs(&file), [6, 7], "!6 is open, past the triage");
    }

    #[test]
    fn a_restart_names_only_the_mrs_still_open() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1]);
        let one = reviewer_session(1);
        *fleet.ended.borrow_mut() = vec![5, 7];
        keep_settled(&file, held(&[(5, 1), (6, 1), (7, 1)]));

        fleet.no_forge.set(true);
        restart_in(&file, &one, &fleet).unwrap();
        fleet.no_forge.set(false);
        restart_in(&file, &one, &fleet).unwrap();
        fleet.ended.borrow_mut().push(6);
        restart_in(&file, &one, &fleet).unwrap();

        let lines: Vec<String> = fleet.told.take().into_iter().map(|(_, l)| l).collect();
        assert_eq!(
            lines,
            ["[handy] still yours: !5, !6, !7", "[handy] still yours: !6"],
            "all of them while GitLab is silent, and nothing once none is open"
        );
        assert_eq!(*fleet.running.borrow(), [one], "the floor keeps it");
    }

    #[test]
    fn a_reviewer_with_only_merged_mrs_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("q.json");
        let fleet = Paper::with(&[1, 2]);
        let mut claims = held(&[(1, 1)]);
        claims.extend(held(&[
            (11, 2),
            (12, 2),
            (13, 2),
            (14, 2),
            (15, 2),
            (16, 2),
        ]));
        *fleet.ended.borrow_mut() = (11..=16).collect();
        keep_settled(&file, claims);
        let said = restart_in(&file, &reviewer_session(2), &fleet).unwrap();
        assert!(said.contains("stopped"), "{said}");
        assert_eq!(*fleet.running.borrow(), sessions(&[1]));
        assert!(fleet.told.borrow().is_empty());
        assert_eq!(held_mrs(&file), [1]);
    }
}
