//! How many more workers may start now, and which issues they take next.

use super::forge::{self, ForgeIssue};
use super::tmux;
use super::usage::{self, ProviderUsage, UsageWindow};
use chrono::{DateTime, Utc};
use std::process::Command;

const WEEK_SECS: f64 = 7.0 * 86_400.0;
/// A weekly window may run this far ahead of the share of its week gone by.
const PACE_SLACK: f64 = 0.10;
const DISK_FLOOR_GB: f64 = 60.0;
/// A worktree plus its cargo target dirs.
const DISK_PER_WORKER_GB: f64 = 20.0;
const MEM_FLOOR_GB: f64 = 8.0;
const MEM_PER_WORKER_GB: f64 = 4.0;
const LOAD_PER_CPU: f64 = 1.5;
/// Below this share of idle CPU no worker starts; macOS load average counts threads waiting on
/// disk (Spotlight, XProtect), so it reads busy while cores sit free.
const IDLE_FLOOR: f64 = 20.0;
/// Open MRs past which no new worker starts: the queue is finished before it grows.
const MR_CEILING: usize = 25;
/// Open MRs past which one worker starts per round, not PER_ROUND.
const MR_SLOW: usize = 15;
/// Starts per round, so usage and load are read again before more.
const PER_ROUND: u32 = 3;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Machine {
    pub free_disk_gb: Option<f64>,
    pub free_mem_gb: Option<f64>,
    pub load: Option<f64>,
    /// Share of CPU idle, percent, averaged over a few seconds.
    pub idle: Option<f64>,
    pub cpus: usize,
}

#[derive(Debug, PartialEq)]
pub struct Capacity {
    pub start: u32,
    pub engine: Option<&'static str>,
    pub why: Vec<String>,
}

fn is_week(w: &UsageWindow) -> bool {
    w.label.to_lowercase().contains("week")
}

/// Past its share of the week, with slack; a 5-hour window only when nearly full.
fn over_pace(w: &UsageWindow, now: DateTime<Utc>) -> bool {
    if w.used >= usage::BUSY_AT {
        return true;
    }
    if !is_week(w) {
        return false;
    }
    let Some(resets) = w
        .resets_at
        .as_deref()
        .and_then(|r| DateTime::parse_from_rfc3339(r).ok())
    else {
        return false;
    };
    let left = (resets.with_timezone(&Utc) - now).num_seconds() as f64;
    let gone = (1.0 - left / WEEK_SECS).clamp(0.0, 1.0);
    w.used > gone + PACE_SLACK
}

fn engine_room(
    usage: &[ProviderUsage],
    now: DateTime<Utc>,
    why: &mut Vec<String>,
) -> Option<&'static str> {
    for (provider, agent) in [("Claude", "claude"), ("Codex", "codex")] {
        let Some(u) = usage.iter().find(|u| u.provider == provider) else {
            return Some(agent);
        };
        match u.windows.iter().find(|w| over_pace(w, now)) {
            None => return Some(agent),
            Some(w) => why.push(format!(
                "{provider} {} at {:.0}% is ahead of pace",
                w.label,
                w.used * 100.0
            )),
        }
    }
    None
}

fn room(free: Option<f64>, floor: f64, each: f64, what: &str, why: &mut Vec<String>) -> u32 {
    let Some(free) = free else { return u32::MAX };
    let n = ((free - floor) / each).floor().max(0.0) as u32;
    if n == 0 {
        why.push(format!("{what}: {free:.0} GB free, keeping {floor:.0} GB"));
    }
    n
}

pub fn decide(
    usage: &[ProviderUsage],
    m: &Machine,
    open_mrs: Option<usize>,
    now: DateTime<Utc>,
) -> Capacity {
    let mut why = Vec::new();
    let engine = engine_room(usage, now, &mut why);
    let disk = room(
        m.free_disk_gb,
        DISK_FLOOR_GB,
        DISK_PER_WORKER_GB,
        "disk",
        &mut why,
    );
    let mem = room(
        m.free_mem_gb,
        MEM_FLOOR_GB,
        MEM_PER_WORKER_GB,
        "memory",
        &mut why,
    );
    let busy = match m.idle {
        Some(idle) => {
            let busy = idle < IDLE_FLOOR;
            if busy {
                why.push(format!("cpu {idle:.0}% idle"));
            }
            busy
        }
        None => {
            let busy = m
                .load
                .is_some_and(|l| l > m.cpus.max(1) as f64 * LOAD_PER_CPU);
            if busy {
                why.push(format!(
                    "load {:.1} on {} cpus",
                    m.load.unwrap_or(0.0),
                    m.cpus
                ));
            }
            busy
        }
    };
    let queue = match open_mrs {
        Some(n) if n >= MR_CEILING => {
            why.push(format!("{n} open MRs: finish them before starting more"));
            0
        }
        Some(n) if n >= MR_SLOW => {
            why.push(format!("{n} open MRs: one start at a time"));
            1
        }
        _ => PER_ROUND,
    };
    let start = if engine.is_none() || busy {
        0
    } else {
        disk.min(mem).min(queue)
    };
    Capacity { start, engine, why }
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_df(text: &str) -> Option<f64> {
    let kb: f64 = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse()
        .ok()?;
    Some(kb / 1024.0 / 1024.0)
}

fn parse_vm_stat(text: &str) -> Option<f64> {
    let page: f64 = text
        .lines()
        .next()?
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let pages = |name: &str| -> f64 {
        text.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.rsplit(':').next())
            .and_then(|v| v.trim().trim_end_matches('.').parse().ok())
            .unwrap_or(0.0)
    };
    let free = pages("Pages free") + pages("Pages inactive") + pages("Pages speculative");
    Some(free * page / 1024f64.powi(3))
}

/// The mean idle share of `top`'s samples after its first, which counts from boot.
fn parse_top_idle(text: &str) -> Option<f64> {
    let idles: Vec<f64> = text
        .lines()
        .filter(|l| l.starts_with("CPU usage:"))
        .skip(1)
        .filter_map(|l| {
            l.split(',')
                .find(|p| p.contains("idle"))?
                .trim()
                .trim_end_matches("idle")
                .trim()
                .trim_end_matches('%')
                .parse()
                .ok()
        })
        .collect();
    (!idles.is_empty()).then(|| idles.iter().sum::<f64>() / idles.len() as f64)
}

fn parse_loadavg(text: &str) -> Option<f64> {
    text.trim()
        .trim_start_matches('{')
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

pub fn machine(path: &str) -> Machine {
    Machine {
        free_disk_gb: run("df", &["-k", path]).as_deref().and_then(parse_df),
        free_mem_gb: run("vm_stat", &[]).as_deref().and_then(parse_vm_stat),
        load: run("sysctl", &["-n", "vm.loadavg"])
            .as_deref()
            .and_then(parse_loadavg),
        idle: run("top", &["-l", "3", "-n", "0", "-s", "2"])
            .as_deref()
            .and_then(parse_top_idle),
        cpus: std::thread::available_parallelism().map_or(1, |n| n.get()),
    }
}

fn open_mrs(repo: &str) -> Option<usize> {
    forge::list_prs(repo, Some("open"), None, Some(100))
        .ok()
        .map(|p| p.len())
}

pub fn report(repo: &str, path: &str) -> String {
    let c = decide(
        &usage::llm_usage(),
        &machine(path),
        open_mrs(repo),
        Utc::now(),
    );
    let mut line = format!("{}\t{}", c.start, c.engine.unwrap_or("-"));
    if !c.why.is_empty() {
        line.push('\t');
        line.push_str(&c.why.join("; "));
    }
    line
}

/// Labels that mean someone already holds the issue, or that no worker should.
const SKIP: [&str; 7] = [
    super::mrs::HOLD_LABEL,
    "status::blocked",
    "agent::human",
    "status::in-progress",
    "status::needs-review",
    "status::changes-requested",
    "status::approved",
];

fn rank(issue: &ForgeIssue) -> u8 {
    let has = |l: &str| issue.labels.iter().any(|x| x == l);
    if has("priority::critical") {
        0
    } else if has("priority::high") {
        1
    } else if has("priority::medium") {
        2
    } else if has("priority::low") {
        4
    } else {
        3
    }
}

/// One worker at a time across all of them: Bevy and Unreal builds side by side overload the machine.
const HEAVY: [&str; 3] = ["area::rareicon", "area::rentearth", "area::unreal"];

pub fn heavy_area(labels: &[String]) -> Option<&'static str> {
    HEAVY.into_iter().find(|a| labels.iter().any(|l| l == a))
}

/// An MR's area: its own label, else its `wt/issue-N` issue's.
pub fn mr_area(repo: &str, pr: &forge::ForgePullRequest) -> Result<Option<&'static str>, String> {
    if let Some(area) = heavy_area(&pr.labels) {
        return Ok(Some(area));
    }
    match forge::issue_of_branch(&pr.head_branch) {
        Some(n) => Ok(heavy_area(&forge::get_issue(repo, n)?.labels)),
        None => Ok(None),
    }
}

/// The session holding the heavy slot and its area. An exited agent holds none, one still starting does.
fn heavy_in_use(repo: &str) -> Result<Option<(&'static str, String)>, String> {
    for s in tmux::list_sessions()? {
        if s.status == tmux::SessionStatus::Stopped && !super::launch::is_starting(&s) {
            continue;
        }
        let Some((r, kind, n)) = s
            .metadata
            .as_ref()
            .and_then(|m| m.issue_ref.as_deref())
            .and_then(super::agent_refs::parse_ref)
        else {
            continue;
        };
        if r != repo {
            continue;
        }
        let area = match kind {
            super::agent_refs::RefKind::Issue => heavy_area(&forge::get_issue(repo, n)?.labels),
            super::agent_refs::RefKind::Mr => mr_area(repo, &forge::get_pr(repo, n)?)?,
        };
        if let Some(area) = area {
            return Ok(Some((area, s.name)));
        }
    }
    Ok(None)
}

/// Refuses a second heavy worker; the claim covers one still starting.
pub fn claim_heavy(repo: &str, area: Option<&str>) -> Result<Option<tmux::Claim>, String> {
    let Some(area) = area else { return Ok(None) };
    let claim = tmux::claim(&format!("{repo}@heavy"))?;
    match heavy_in_use(repo)? {
        Some((held, session)) => Err(format!(
            "{area} is a heavy build and only one runs at a time: {session} is in {held}; wait for it or stop it first"
        )),
        None => Ok(Some(claim)),
    }
}

/// Keeps the first heavy issue, or none while the heavy slot is in use.
fn one_heavy(issues: Vec<ForgeIssue>, in_use: bool) -> Vec<ForgeIssue> {
    let mut taken = in_use;
    issues
        .into_iter()
        .filter(|i| heavy_area(&i.labels).is_none() || !std::mem::replace(&mut taken, true))
        .collect()
}

/// Open issues nobody holds, by priority and then age; `held` are issue numbers in hand.
pub fn order(issues: Vec<ForgeIssue>, held: &[u64]) -> Vec<ForgeIssue> {
    let mut out: Vec<ForgeIssue> = issues
        .into_iter()
        .filter(|i| !held.contains(&i.number))
        .filter(|i| !i.labels.iter().any(|l| SKIP.contains(&l.as_str())))
        .collect();
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.created_at.cmp(&b.created_at)));
    out
}

fn held(repo: &str) -> Result<Vec<u64>, String> {
    let mut out: Vec<u64> = tmux::list_sessions()?
        .iter()
        .filter_map(|s| s.metadata.as_ref()?.issue_ref.clone())
        .filter_map(|r| super::agent_refs::parse_ref(&r))
        .filter(|(r, kind, _)| r == repo && *kind == super::agent_refs::RefKind::Issue)
        .map(|(_, _, n)| n)
        .collect();
    if let Ok(prs) = forge::list_prs(repo, Some("open"), None, Some(100)) {
        out.extend(
            prs.iter()
                .filter_map(|p| forge::issue_of_branch(&p.head_branch)),
        );
    }
    Ok(out)
}

pub fn next(repo: &str, count: usize) -> Result<Vec<ForgeIssue>, String> {
    let issues = forge::list_issues(repo, Some("open"), None, Some(300))?;
    let mut out = held(repo)?;
    out.extend(skipped(&skips(), now_secs()));
    let in_use = heavy_in_use(repo)?.is_some();
    Ok(one_heavy(order(issues, &out), in_use)
        .into_iter()
        .take(count)
        .collect())
}

const SKIPS: &str = "skipped-issues.json";
/// A skipped issue comes back into the rotation after this long.
const SKIP_SECS: u64 = 7 * 86_400;

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Skip {
    until: u64,
    reason: String,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn skips_path() -> Option<std::path::PathBuf> {
    super::relay::state_dir().ok().map(|d| d.join(SKIPS))
}

fn skips() -> std::collections::HashMap<u64, Skip> {
    skips_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn skipped(all: &std::collections::HashMap<u64, Skip>, now: u64) -> Vec<u64> {
    all.iter()
        .filter(|(_, s)| s.until > now)
        .map(|(n, _)| *n)
        .collect()
}

/// `handy skip <issue> <reason>`: out of the rotation for a week, so `next` moves on.
pub fn skip(issue: u64, reason: &str) -> Result<String, String> {
    let path = skips_path().ok_or("no state dir")?;
    let now = now_secs();
    let mut all = skips();
    all.retain(|_, s| s.until > now);
    all.insert(
        issue,
        Skip {
            until: now + SKIP_SECS,
            reason: reason.to_string(),
        },
    );
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(format!("#{issue} out of the rotation for 7 days: {reason}"))
}

/// The heartbeat's line for an idle master when workers may start and work is waiting.
pub fn rotation_line(c: &Capacity, waiting: usize) -> Option<String> {
    (c.start > 0 && waiting > 0).then(|| {
        format!(
            "[handy] rotation: handy capacity allows {} more on {}. Start them on handy next, \
in its order; handy skip <issue> <reason> any you cannot take, so the rotation moves on.",
            c.start,
            c.engine.unwrap_or("an engine")
        )
    })
}

/// Open MRs come before new issues: finishing frees review, CI and the owner.
pub fn backlog_line(actionable: usize) -> Option<String> {
    (actionable > 0).then(|| {
        format!(
            "[handy] backlog: {actionable} open merge request(s) need a step. Run handy mrs and \
work them first, in its order: merge what is clean, review what has no review on its head, \
send a worker with handy mr for findings, conflicts or a failed pipeline. Then fill free \
slots from handy next."
        )
    })
}

/// Run by the app's watcher: nudges an idle master to fill free slots.
pub fn heartbeat(repo: &str, path: &str) -> Result<(), String> {
    if super::relay::master_is_busy() {
        return Ok(());
    }
    let backlog = super::mrs::triage(repo)?
        .iter()
        .filter(|(_, _, s)| s.actionable())
        .count();
    if let Some(line) = backlog_line(backlog) {
        return super::relay::notify_master(&line);
    }
    let c = decide(
        &usage::llm_usage(),
        &machine(path),
        open_mrs(repo),
        Utc::now(),
    );
    if c.start == 0 {
        return Ok(());
    }
    let waiting = next(repo, 1)?.len();
    match rotation_line(&c, waiting) {
        Some(line) => super::relay::notify_master(&line),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    fn window(label: &str, used: f64, resets: &str) -> UsageWindow {
        UsageWindow {
            label: label.to_string(),
            used,
            resets_at: Some(resets.to_string()),
        }
    }

    fn engines(claude: Vec<UsageWindow>, codex: Vec<UsageWindow>) -> Vec<ProviderUsage> {
        [("Claude", claude), ("Codex", codex)]
            .into_iter()
            .map(|(p, w)| ProviderUsage {
                provider: p.to_string(),
                windows: w,
                as_of: None,
                note: None,
            })
            .collect()
    }

    fn roomy() -> Machine {
        Machine {
            free_disk_gb: Some(446.0),
            free_mem_gb: Some(80.0),
            load: Some(4.0),
            idle: None,
            cpus: 16,
        }
    }

    #[test]
    fn an_engine_under_its_weekly_pace_has_room() {
        let now: DateTime<Utc> = "2026-12-15T21:00:00Z".parse().unwrap();
        // 64% of the week gone.
        let reset = "2026-12-18T05:00:00Z";
        let c = decide(
            &engines(vec![window("Week", 0.44, reset)], vec![]),
            &roomy(),
            None,
            now,
        );
        assert_eq!((c.start, c.engine), (PER_ROUND, Some("claude")));

        let usage = engines(
            vec![window("Week", 0.80, reset)],
            vec![window("5 hours", 0.37, "2026-12-16T00:42:25Z")],
        );
        let c = decide(&usage, &roomy(), None, now);
        assert_eq!(c.engine, Some("codex"));
        assert!(c.why[0].contains("ahead of pace"));

        let usage = engines(
            vec![window("Week", 0.80, reset)],
            vec![window("5 hours", 0.95, "2026-12-16T00:42:25Z")],
        );
        assert_eq!(decide(&usage, &roomy(), None, now).start, 0);
    }

    #[test]
    fn the_machine_caps_what_the_engines_allow() {
        let now = Utc::now();
        let none = engines(vec![], vec![]);
        let tight = Machine {
            free_disk_gb: Some(85.0),
            ..roomy()
        };
        assert_eq!(decide(&none, &tight, None, now).start, 1);
        let full = Machine {
            free_mem_gb: Some(9.0),
            ..roomy()
        };
        assert_eq!(decide(&none, &full, None, now).start, 0);
        let loaded = Machine {
            load: Some(30.0),
            ..roomy()
        };
        assert_eq!(decide(&none, &loaded, None, now).start, 0);
        let idle_despite_load = Machine {
            idle: Some(55.0),
            ..loaded.clone()
        };
        assert_eq!(
            decide(&none, &idle_despite_load, None, now).start,
            PER_ROUND
        );
        let pinned = Machine {
            idle: Some(10.0),
            ..roomy()
        };
        assert_eq!(decide(&none, &pinned, None, now).start, 0);
    }

    #[test]
    fn a_long_mr_queue_slows_then_stops_new_workers() {
        let now = Utc::now();
        let none: Vec<ProviderUsage> = vec![];
        let m = roomy();
        assert_eq!(decide(&none, &m, Some(MR_SLOW - 1), now).start, PER_ROUND);
        assert_eq!(decide(&none, &m, Some(MR_SLOW), now).start, 1);
        let full = decide(&none, &m, Some(MR_CEILING), now);
        assert_eq!(full.start, 0);
        assert!(full.why[0].contains("open MRs"), "{:?}", full.why);
    }

    #[test]
    fn the_rotation_nudges_only_with_room_and_work() {
        let room = Capacity {
            start: 2,
            engine: Some("codex"),
            why: vec![],
        };
        assert!(rotation_line(&room, 5)
            .unwrap()
            .contains("allows 2 more on codex"));
        assert!(rotation_line(&room, 0).is_none());
        let full = Capacity {
            start: 0,
            engine: None,
            why: vec![],
        };
        assert!(rotation_line(&full, 5).is_none());
    }

    #[test]
    fn the_mr_backlog_is_named_before_new_issues() {
        assert!(backlog_line(0).is_none());
        assert!(backlog_line(4).unwrap().contains("4 open merge request(s)"));
    }

    #[test]
    fn a_skip_lapses_after_its_week() {
        let mut all = std::collections::HashMap::new();
        all.insert(
            7,
            Skip {
                until: 100,
                reason: "owner".into(),
            },
        );
        assert_eq!(skipped(&all, 99), vec![7]);
        assert!(skipped(&all, 100).is_empty());
    }

    #[test]
    fn machine_readings_parse() {
        assert_eq!(
            parse_df("Filesystem 1024-blocks Used Available Capacity\n/dev/disk3s5 100 50 1048576 76% /\n"),
            Some(1.0)
        );
        let vm = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 65536.\nPages active: 9.\nPages inactive: 65536.\n";
        assert_eq!(parse_vm_stat(vm), Some(2.0));
        assert_eq!(parse_loadavg("{ 2.10 1.90 1.80 }\n"), Some(2.1));
        let top = "Processes: 9\nCPU usage: 1.0% user, 1.0% sys, 98.0% idle \nx\nCPU usage: 30.0% user, 10.0% sys, 60.0% idle \nCPU usage: 50.0% user, 10.0% sys, 40.0% idle \n";
        assert_eq!(parse_top_idle(top), Some(50.0));
        assert_eq!(parse_top_idle("nothing"), None);
    }

    fn issue(n: u64, labels: &[&str], at: &str) -> ForgeIssue {
        ForgeIssue {
            number: n,
            title: String::new(),
            body: None,
            state: "opened".into(),
            url: String::new(),
            labels: labels.iter().map(|s| s.to_string()).collect(),
            assignees: vec![],
            author: String::new(),
            created_at: at.into(),
            updated_at: at.into(),
            repo: "r".into(),
        }
    }

    #[test]
    fn heavy_builds_share_one_worker_across_areas() {
        let at = "2026-01-01";
        let waiting = || {
            vec![
                issue(1, &["area::rareicon"], at),
                issue(2, &["area::rareicon"], at),
                issue(3, &["area::rentearth"], at),
                issue(4, &["area::kube"], at),
                issue(5, &["area::kube"], at),
                issue(6, &["area::unreal"], at),
                issue(7, &["area::unreal"], at),
            ]
        };
        let numbers = |in_use: bool| -> Vec<u64> {
            one_heavy(waiting(), in_use)
                .iter()
                .map(|i| i.number)
                .collect()
        };
        assert_eq!(numbers(false), vec![1, 4, 5]);
        assert_eq!(numbers(true), vec![4, 5]);
    }

    #[test]
    fn issues_go_by_priority_then_age_and_skip_the_held() {
        let got = order(
            vec![
                issue(1, &[], "2026-01-01"),
                issue(2, &["priority::high"], "2026-06-01"),
                issue(3, &["priority::low"], "2025-01-01"),
                issue(4, &["priority::high"], "2026-02-01"),
                issue(5, &["status::blocked"], "2020-01-01"),
                issue(6, &["agent::human"], "2020-01-01"),
                issue(9, &["hold::owner", "priority::critical"], "2020-01-01"),
                issue(8, &["status::approved"], "2020-01-01"),
                issue(7, &["priority::critical"], "2026-12-01"),
            ],
            &[7],
        );
        assert_eq!(
            got.iter().map(|i| i.number).collect::<Vec<_>>(),
            vec![4, 2, 1, 3]
        );
    }

    #[test]
    fn no_answer_is_not_a_free_heavy_slot_or_an_unheld_issue() {
        let tmux = StandIn::new(NEVER);
        assert!(held("kbve/workspace").is_err() && heavy_in_use("kbve/workspace").is_err());
        assert_eq!(tmux.calls().len(), 1);
    }
}
