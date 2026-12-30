//! `kbve-desktop handy ...`: the commands the master agent coordinates workers with.

use crate::devops::master::MASTER_SESSION;
use crate::devops::orchestrator::{self, SpawnConfig};
use crate::devops::tmux;
use crate::devops::usage;
use std::process::Command;

const USAGE: &str = "usage: handy <command>    (<command> --help prints its usage alone)
  list                          sessions, their agent, issue and state
  spawn <issue> [--agent A] [--sandbox]
                                start a worker on an issue (wt/issue-N, draft MR)
  mr <mr> [--agent A]           send a worker back to a merge request's branch
                                (A defaults to auto: Claude, or Codex when Claude is spent)
  usage                         each engine's limits: share used and when it resets
  capacity                      how many workers may start now, the engine, and
                                what holds the rest back (pace, disk, memory, load)
  mrs                           every open MR and its next step: merge, fix,
                                review, then wait, owner or leave
  research <question...>        look into something and file tickets for the owner to
                                approve; no code, two at once
  approve [issue]               the owner only: open a held ticket to workers; without
                                a number, list the ones waiting
  skip <issue> <reason...>      leave an issue out of next for 7 days
  next [n]                      the next n issues to hand out (default 5): by
                                priority, then oldest; none blocked, human or held,
                                and one heavy build at a time across rareicon,
                                rentearth and unreal
  peek <session> [lines]        the last lines of a session's screen
  send <session> <text...>      give the agent in a session a message; refused, with nothing
                                typed, unless it is at its prompt. When it waits on a
                                choice, send only the choice's number
  stop <session>                end a worker session
  takeover <mr> [--force]       run the review-limit takeover (resolve-mr) in its
                                own session; it reports back when it exits
  tell <text...>                pass something to the master without interrupting it
  ask <text...>                 one voice-layer turn, as if the owner said it in Discord
  say <text...> | @<event> k=v  Amy says it as written; events in devops/voice_lines.txt (--list)
  review [--which] <mr>         hand an MR to the reviewer that holds it, or only name it;
                                handing starts a reviewer when the running ones are full
  reviewers                     start or stop reviewers to fit the queue now
  restart-master                the owner only: a fresh master on the current contract
  restart-reviewer <n>          a fresh reviewer n, or none if the queue needs fewer; refused
                                mid-turn or with background work in flight
  counts                        open merge requests and issues, in two quick calls
  done <text...>                tell the master a session finished, with how
  notify <title> <text...>      a macOS notification for the owner
  report <stop|permission>      a worker hook: queue its last message for the master
  inbox <busy|drain>            a master hook: track its turn, hand it queued reports
  statusline                    a session's status line: keep its rate limits, show yours";

/// Runs the CLI when the process was started as `kbve-desktop handy ...`.
pub fn run_from_args() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("handy") {
        return None;
    }
    Some(match run(&args[1..]) {
        Ok(out) => {
            if !out.is_empty() {
                println!("{}", out);
            }
            0
        }
        Err(err) => {
            eprintln!("handy: {}", err);
            1
        }
    })
}

/// Commands whose arguments are free text, so only the first can be an option.
const TEXT: &[&str] = &[
    "ask", "done", "notify", "research", "say", "send", "skip", "tell",
];

/// Commands that act and would otherwise take an unknown option as text or ignore it.
const STRICT: &[&str] = &[
    "ask",
    "done",
    "notify",
    "research",
    "restart-master",
    "restart-reviewer",
    "reviewers",
    "say",
    "send",
    "skip",
    "stop",
    "tell",
];

fn is_help(arg: &str) -> bool {
    matches!(arg, "--help" | "-h")
}

/// `--word`, but not a dash rule or a quoted sentence that starts with dashes.
fn is_option(arg: &str) -> bool {
    arg.strip_prefix("--").is_some_and(|name| {
        name.starts_with(|c: char| c.is_ascii_alphanumeric()) && !name.contains(char::is_whitespace)
    })
}

/// One command's entry in `USAGE`, with its continuation lines.
fn usage_of(cmd: &str) -> Option<String> {
    let mut lines = USAGE
        .lines()
        .skip(1)
        .skip_while(|l| l.split_whitespace().next() != Some(cmd) || l.starts_with("   "));
    let first = lines.next()?;
    let entry: Vec<&str> = std::iter::once(first)
        .chain(lines.take_while(|l| l.starts_with("   ")))
        .collect();
    Some(format!("usage: handy <command>\n{}", entry.join("\n")))
}

/// The usage to print in place of running the command, or why its options are refused.
fn preflight(args: &[String]) -> Result<Option<String>, String> {
    let [cmd, rest @ ..] = args else {
        return Ok(None);
    };
    if is_help(cmd) {
        return Ok(Some(USAGE.to_string()));
    }
    let Some(usage) = usage_of(cmd) else {
        return Ok(None);
    };
    let options = if TEXT.contains(&cmd.as_str()) {
        &rest[..rest.len().min(1)]
    } else {
        rest
    };
    if options.iter().any(|a| is_help(a)) {
        return Ok(Some(usage));
    }
    match rest.first() {
        Some(first)
            if STRICT.contains(&cmd.as_str())
                && is_option(first)
                && !(cmd == "say" && first == "--list") =>
        {
            Err(format!("{cmd} has no option {first}\n{usage}"))
        }
        _ => Ok(None),
    }
}

fn run(args: &[String]) -> Result<String, String> {
    if let Some(usage) = preflight(args)? {
        return Ok(usage);
    }
    let rest = args.get(1..).unwrap_or_default();
    if let Some(cmd) = args.first() {
        crate::devops::role::check(crate::devops::role::Role::current(), cmd, rest)?;
    }
    match args.first().map(String::as_str) {
        Some("list") => list(),
        Some("spawn") => spawn(rest),
        Some("mr") => mr(rest),
        Some("usage") => Ok(usage::usage_report(&usage::llm_usage())),
        Some("capacity") => Ok(crate::devops::capacity::report(
            &std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string()),
            &repo_path()?,
        )),
        Some("next") => next(rest),
        Some("skip") => skip(rest),
        Some("research") => research(rest),
        Some("approve") => approve(rest),
        Some("counts") => crate::devops::mrs::counts(
            &std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string()),
        ),
        Some("review") => review(rest),
        Some("reviewers") => reviewers(),
        Some("restart-master") => crate::devops::master::restart_master(),
        Some("restart-reviewer") => restart_reviewer(rest),
        Some("mrs") => crate::devops::mrs::report(
            &std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string()),
        ),
        Some("peek") => peek(rest),
        Some("send") => send(rest),
        Some("stop") => stop(rest),
        Some("notify") => notify(rest),
        Some("takeover") => takeover(rest),
        Some("done") | Some("tell") => done(rest),
        Some("ask") => {
            use crate::devops::voice::{ask, Speaker};
            let speaker = match crate::devops::role::Role::current() {
                crate::devops::role::Role::Owner => Speaker::Owner,
                _ => Speaker::Relay,
            };
            ask(&speaker, &rest.join(" "))
        }
        Some("say") => crate::devops::voice::say(rest),
        Some("report") => crate::devops::relay::report(rest),
        Some("inbox") => crate::devops::relay::inbox(rest),
        Some("statusline") => crate::devops::usage::statusline(),
        _ => Err(USAGE.to_string()),
    }
}

fn notify(args: &[String]) -> Result<String, String> {
    let [title, body @ ..] = args else {
        return Err("usage: handy notify <title> <text...>".to_string());
    };
    let body = body.join(" ");
    crate::devops::notify::owner(title, &body);
    crate::devops::workflows::record_note(title, &body);
    Ok("notified".to_string())
}

fn skip(args: &[String]) -> Result<String, String> {
    let [n, reason @ ..] = args else {
        return Err("usage: handy skip <issue> <reason...>".to_string());
    };
    let issue = n
        .trim_start_matches('#')
        .parse::<u64>()
        .map_err(|_| format!("not an issue number: {}", n))?;
    if reason.is_empty() {
        return Err("say why, so the owner can see it".to_string());
    }
    crate::devops::capacity::skip(issue, &reason.join(" "))
}

fn research(args: &[String]) -> Result<String, String> {
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    let asked_by = std::env::var(crate::devops::voice::ASKED_BY).ok();
    let session =
        crate::devops::research::start(&args.join(" "), asked_by.as_deref(), &repo, &repo_path()?)?;
    Ok(format!("{session} is looking into it"))
}

fn approve(args: &[String]) -> Result<String, String> {
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    if let Some(n) = args.first() {
        let issue = n
            .trim_start_matches('#')
            .parse::<u64>()
            .map_err(|_| format!("not an issue number: {}", n))?;
        return crate::devops::research::approve(&repo, issue);
    }
    let waiting = crate::devops::research::waiting(&repo)?;
    if waiting.is_empty() {
        return Ok("no ticket waits for approval".to_string());
    }
    Ok(waiting
        .iter()
        .map(|i| format!("#{}\t{}\t{}", i.number, i.labels.join(","), i.title))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn next(args: &[String]) -> Result<String, String> {
    let count = args.first().and_then(|n| n.parse().ok()).unwrap_or(5);
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    let issues = crate::devops::capacity::next(&repo, count)?;
    if issues.is_empty() {
        return Ok("no issue to hand out".to_string());
    }
    Ok(issues
        .iter()
        .map(|i| format!("#{}\t{}\t{}", i.number, i.labels.join(","), i.title))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn takeover(args: &[String]) -> Result<String, String> {
    let force = args.iter().any(|a| a == "--force");
    let n = args
        .iter()
        .find(|a| *a != "--force")
        .ok_or("takeover needs a merge request number")?;
    let iid = n
        .trim_start_matches('!')
        .parse::<u64>()
        .map_err(|_| format!("not a merge request number: {}", n))?;
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    let session = crate::devops::workflows::start_takeover(&repo, &repo_path()?, iid, force)?;
    Ok(format!("{}\t!{} takeover", session, iid))
}

fn done(args: &[String]) -> Result<String, String> {
    let role = crate::devops::role::Role::current();
    let who = std::env::var("HANDY_SESSION")
        .ok()
        .filter(|s| s.starts_with("handy-"))
        .unwrap_or_else(|| role.name().to_string());
    let text = args.join(" ");
    if text.is_empty() {
        return Err("usage: handy done <text...>".to_string());
    }
    crate::devops::relay::notify_master(&format!("[handy] {} {who}: {text}", role.label()))?;
    Ok(String::new())
}

fn list() -> Result<String, String> {
    let sessions = tmux::list_sessions()?;
    if sessions.is_empty() {
        return Ok("no sessions".to_string());
    }
    let mut lines: Vec<String> = sessions
        .iter()
        .map(|s| {
            let meta = s.metadata.as_ref();
            format!(
                "{}\t{}\t{}\t{}",
                s.name,
                meta.map_or("-", |m| m.agent_type.as_str()),
                meta.and_then(|m| m.issue_ref.as_deref()).unwrap_or("-"),
                crate::devops::launch::state(s)
            )
        })
        .collect();
    lines.push(tally(sessions.iter().map(|s| s.name.as_str())));
    Ok(lines.join("\n"))
}

/// The closing line of `handy list`, so a count is read rather than worked out from the rows.
fn tally<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let (mut workers, mut reviewers, mut research, mut master) = (0, 0, 0, false);
    for name in names {
        if name == MASTER_SESSION {
            master = true;
        } else if name.starts_with(crate::devops::master::REVIEWER_SESSION) {
            reviewers += 1;
        } else if name.starts_with(crate::devops::research::RESEARCH_SESSION) {
            research += 1;
        } else {
            workers += 1;
        }
    }
    format!(
        "{workers} worker{}, {reviewers} reviewer{}, {}master {}",
        if workers == 1 { "" } else { "s" },
        if reviewers == 1 { "" } else { "s" },
        if research > 0 {
            format!("{research} research, ")
        } else {
            String::new()
        },
        if master { "running" } else { "not running" }
    )
}

fn repo_path() -> Result<String, String> {
    if let Ok(path) = std::env::var("HANDY_REPO_PATH") {
        return Ok(path);
    }
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    tmux::get_session_metadata(MASTER_SESSION)
        .ok()
        .and_then(|m| m.worktree)
        .ok_or_else(|| {
            "not in a git checkout, HANDY_REPO_PATH is unset and no master names its folder"
                .to_string()
        })
}

fn spawn(args: &[String]) -> Result<String, String> {
    let mut issue = None;
    let mut agent = "auto".to_string();
    let mut sandbox = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--agent" => agent = it.next().ok_or("--agent needs a value")?.clone(),
            "--sandbox" => sandbox = true,
            n => {
                issue = Some(
                    n.trim_start_matches('#')
                        .parse::<u64>()
                        .map_err(|_| format!("not an issue number: {}", n))?,
                )
            }
        }
    }
    let issue_number = issue.ok_or("spawn needs an issue number")?;
    let agent = resolve_agent(agent)?;
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    if crate::devops::role::Role::current() != crate::devops::role::Role::Owner
        && crate::devops::research::held(
            &crate::devops::forge::get_issue(&repo, issue_number)?.labels,
        )
    {
        return Err(format!(
            "#{issue_number} waits for the owner: they open it with `handy approve {issue_number}`"
        ));
    }
    let config = SpawnConfig {
        repo,
        issue_number,
        working_labels: vec![format!("agent::{}", agent)],
        agent_type: agent,
        session_name: None,
        worktree_prefix: None,
        use_sandbox: sandbox,
        sandbox_ports: vec![],
    };
    let result = orchestrator::spawn_agent(&config, &repo_path()?)?;
    Ok(format!(
        "{}\t#{} {}\t{}",
        result.session_name, result.issue.number, result.issue.title, result.worktree.path
    ))
}

fn mr(args: &[String]) -> Result<String, String> {
    let mut number = None;
    let mut agent = "auto".to_string();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--agent" => agent = it.next().ok_or("--agent needs a value")?.clone(),
            n => {
                number = Some(
                    n.trim_start_matches('!')
                        .parse::<u64>()
                        .map_err(|_| format!("not a merge request number: {}", n))?,
                )
            }
        }
    }
    let number = number.ok_or("mr needs a merge request number")?;
    let agent = resolve_agent(agent)?;
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    let result = orchestrator::spawn_mr_agent(&repo, number, &agent, &repo_path()?)?;
    Ok(format!(
        "{}\t!{} {}\t{}",
        result.session_name, number, result.branch, result.worktree_path
    ))
}

fn resolve_agent(agent: String) -> Result<String, String> {
    if agent != "auto" {
        return Ok(agent);
    }
    usage::pick_worker(&usage::llm_usage()).map(str::to_string)
}

fn session_arg(args: &[String]) -> Result<&str, String> {
    let name = args.first().ok_or("which session?")?;
    if !name.starts_with(tmux::HANDY_PREFIX) {
        return Err(format!("{} is not a handy session", name));
    }
    Ok(name)
}

fn peek(args: &[String]) -> Result<String, String> {
    let lines = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(40);
    let out = tmux::get_session_output(session_arg(args)?, Some(lines))?;
    Ok(out.trim_end().to_string())
}

fn restart_reviewer(args: &[String]) -> Result<String, String> {
    let which = args.first().ok_or("usage: handy restart-reviewer <n>")?;
    let session = match which.parse::<u64>() {
        Ok(n) => crate::devops::master::reviewer_session(n),
        Err(_) => which.clone(),
    };
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    crate::devops::reviewers::restart(&session, &repo, &repo_path()?)
}

/// Fits the running reviewers to the queue now, without waiting for the app's next pass.
fn reviewers() -> Result<String, String> {
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    let changed = crate::devops::reviewers::scale(&repo, &repo_path()?)?;
    if changed.is_empty() {
        return Ok("the reviewers already fit the queue".to_string());
    }
    Ok(changed.join("\n"))
}

/// `handy review <mr>` hands an MR to its reviewer; `--which <mr>` only names the one holding it.
fn review(args: &[String]) -> Result<String, String> {
    let which = args.first().map(String::as_str) == Some("--which");
    let raw = args
        .get(usize::from(which))
        .ok_or("usage: handy review [--which] <mr>")?;
    let mr: u64 = raw
        .trim_start_matches('!')
        .parse()
        .map_err(|_| format!("not an MR number: {raw}"))?;
    let repo = std::env::var("HANDY_REPO").unwrap_or_else(|_| "kbve/workspace".to_string());
    let path = repo_path()?;
    if which {
        return crate::devops::reviewers::which(mr, &repo, &path);
    }
    let reviewer = crate::devops::reviewers::hand(mr, &format!("review !{mr}"), &repo, &path)?;
    Ok(format!("!{mr} handed to {reviewer}"))
}

fn send(args: &[String]) -> Result<String, String> {
    let name = session_arg(args)?;
    let text = args[1..].join(" ");
    if text.is_empty() {
        return Err("nothing to send".to_string());
    }
    if name == crate::devops::role::VOICE_SESSION {
        crate::devops::voice::say_later(&format!("[master] {text}"))?;
        return Ok("queued to be spoken to the owner".to_string());
    }
    tmux::type_line(name, &text)?;
    Ok(String::new())
}

fn stop(args: &[String]) -> Result<String, String> {
    let name = session_arg(args)?;
    if name == MASTER_SESSION || name.starts_with(crate::devops::master::REVIEWER_SESSION) {
        return Err("the master and reviewers are stopped from the app".to_string());
    }
    let mid_turn = crate::devops::master::in_a_turn(name) == Ok(true);
    let left = tmux::kill_session_and_sandbox(name)?;
    let was = if mid_turn { ", which was mid-turn" } else { "" };
    let left = left.map_or_else(String::new, |l| format!("\n{l}"));
    Ok(format!("stopped {name}{was}{left}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn handy_refuses_what_it_should_not_touch() {
        assert!(run(&args(&[])).unwrap_err().starts_with("usage"));
        assert!(stop(&args(&["handy-master"])).is_err());
        assert!(peek(&args(&["work"])).is_err());
        assert!(spawn(&args(&["abc"])).is_err());
        assert!(spawn(&args(&[])).is_err());
        assert!(mr(&args(&["#12"])).is_err());
        assert!(mr(&args(&[])).is_err());
        assert!(send(&args(&["handy-agent-x"])).is_err());
    }

    #[test]
    fn stop_says_which_sandbox_docker_left() {
        use crate::devops::docker_client::stand_in::Docker;
        use crate::devops::sandbox::{
            tests::{meta, tree},
            Sandbox,
        };
        use crate::devops::tmux_client::stand_in::{StandIn, NEVER};
        let (_dir, path) = tree();
        let started = "2026-12-26T10:00:00+00:00";
        let meta = meta(&path, "handy-issue-5-1", started);
        Sandbox::of("handy-sandbox-5", &meta).note(&path).unwrap();
        let docker = Docker::new(NEVER);
        let tmux = StandIn::patient(&format!(
            "case \"$*\" in *show-environment*) echo 'HANDY_WORKTREE={path}'
echo 'HANDY_STARTED_AT={started}';; esac"
        ));
        let said = stop(&args(&["handy-issue-5-1"])).unwrap();
        assert!(said.starts_with("stopped handy-issue-5-1"), "{said}");
        assert_eq!(said.matches("Docker is not answering").count(), 1, "{said}");
        assert!(said.contains("handy-sandbox-5 "), "{said}");
        assert!(tmux.ran("kill-session"));
        assert_eq!((docker.calls().len(), docker.alive()), (1, 0));
    }

    #[test]
    fn help_prints_usage_in_place_of_the_command() {
        for flag in ["--help", "-h"] {
            let usage = preflight(&args(&["notify", flag])).unwrap().unwrap();
            assert!(usage.contains("notify <title> <text...>"), "{usage}");
            assert!(!usage.contains("report <stop"), "{usage}");
            assert_eq!(preflight(&args(&[flag])).unwrap().as_deref(), Some(USAGE));
        }
        let spawn = preflight(&args(&["spawn", "12", "--help"]))
            .unwrap()
            .unwrap();
        assert!(spawn.contains("start a worker on an issue"), "{spawn}");
        assert!(preflight(&args(&["stop", "handy-issue-1-1", "-h"]))
            .unwrap()
            .is_some());
    }

    #[test]
    fn every_command_has_its_own_usage() {
        let source = include_str!("cli.rs");
        let body = source.split("\nfn run(").nth(1).unwrap();
        let body = body.split("\n}\n").next().unwrap();
        let commands: Vec<&str> = body
            .split("Some(\"")
            .skip(1)
            .filter_map(|s| s.split('"').next())
            .collect();
        assert!(commands.contains(&"notify") && commands.contains(&"tell"));
        for cmd in commands.iter().chain(TEXT).chain(STRICT) {
            assert!(usage_of(cmd).is_some(), "{cmd} is not in USAGE");
        }
        assert_eq!(usage_of("start"), None);
        assert_eq!(usage_of("nonsense"), None);
    }

    #[test]
    fn a_command_that_acts_refuses_an_unknown_leading_option() {
        for cmd in STRICT {
            let err = preflight(&args(&[cmd, "--dry-run", "x"])).unwrap_err();
            assert!(
                err.starts_with(&format!("{cmd} has no option --dry-run")),
                "{err}"
            );
        }
        for ok in [
            &["say", "--list"][..],
            &["takeover", "--force", "7"],
            &["review", "--which", "7"],
            &["spawn", "--agent", "codex", "7"],
        ] {
            assert_eq!(preflight(&args(ok)), Ok(None), "{ok:?}");
        }
    }

    #[test]
    fn text_after_the_first_word_is_left_alone() {
        for ok in [
            &["notify", "title", "--help"][..],
            &["tell", "run", "it", "with", "--force"],
            &["send", "handy-issue-1-1", "--help"],
            &["skip", "12", "-h", "is", "broken"],
            &["tell", "--force is what it needs"],
            &["tell", "--", "text"],
        ] {
            assert_eq!(preflight(&args(ok)), Ok(None), "{ok:?}");
        }
    }

    #[test]
    fn list_ends_with_what_is_running() {
        let names = [
            "handy-master",
            "handy-reviewer-1",
            "handy-reviewer-2",
            "handy-issue-12-1",
            "handy-mr-40-2",
        ];
        assert_eq!(
            tally(names.into_iter()),
            "2 workers, 2 reviewers, master running"
        );
        assert_eq!(
            tally(["handy-research-9", "handy-master"].into_iter()),
            "0 workers, 0 reviewers, 1 research, master running"
        );
        assert_eq!(
            tally(["handy-issue-1-1"].into_iter()),
            "1 worker, 0 reviewers, master not running"
        );
    }
}
