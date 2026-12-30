//! What GitLab says is left of each token's rate limit, and the hold a 429 puts on that token,
//! kept in the handy state dir so the app and every `handy` call keep to them together.

use crate::devops::role::Role;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// The hold when a 429 names no time: gitlab.com's burst window is a minute.
const DEFAULT_HOLD: i64 = 60;
/// A longer wait than this is a clock or header gone wrong.
const MAX_HOLD: i64 = 3600;
const FORGET_AFTER: i64 = 24 * 3600;

/// One token's allowance as GitLab last reported it. Times are unix seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GitLabAllowance {
    /// Whose token it is: app, owner, shell, master, reviewer or worker.
    pub caller: String,
    pub host: String,
    pub limit: Option<u32>,
    pub remaining: Option<u32>,
    pub resets_at: Option<i64>,
    /// No call is made on this token before then.
    pub held_until: Option<i64>,
    pub seen_at: i64,
}

static CALLER: OnceLock<String> = OnceLock::new();

/// Names whose token this process spends; `preset` is whether it was started with one.
pub fn set_caller(preset: bool) {
    let signed_in = std::env::var_os("GITLAB_TOKEN").is_some();
    let _ = CALLER.set(caller_name(preset, signed_in, Role::current()).to_string());
}

fn caller_name(preset: bool, signed_in: bool, role: Role) -> &'static str {
    match (preset, signed_in, role) {
        (true, _, Role::Master) => "master",
        (true, _, Role::Reviewer) => "reviewer",
        (true, _, Role::Worker | Role::Voice | Role::Staff | Role::Research) => "worker",
        (true, _, Role::Owner) => "shell",
        (false, true, _) => "app",
        (false, false, _) => "owner",
    }
}

fn caller() -> &'static str {
    CALLER.get().map_or("owner", String::as_str)
}

/// Whether this process spends the app's own token.
pub fn is_app() -> bool {
    caller() == "app"
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn dir() -> Option<PathBuf> {
    let d = crate::devops::relay::state_dir().ok()?.join("forge-limits");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn file(caller: &str, host: &str, ext: &str) -> Option<PathBuf> {
    Some(dir()?.join(format!("{caller}@{host}.{ext}")))
}

fn write(path: Option<PathBuf>, body: &str) {
    static N: AtomicU64 = AtomicU64::new(0);
    let Some(path) = path else { return };
    let n = N.fetch_add(1, Ordering::Relaxed);
    let mut tmp = path.clone().into_os_string();
    tmp.push(format!(".{}-{n}.tmp", std::process::id()));
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn held_until(caller: &str, host: &str, now: i64) -> Option<i64> {
    let raw = std::fs::read_to_string(file(caller, host, "hold")?).ok()?;
    raw.trim().parse().ok().filter(|until| *until > now)
}

/// Refuses a call on a token GitLab has told to wait, without asking GitLab.
pub fn check(host: &str) -> Result<(), String> {
    let Some(until) = held_until(caller(), host, now()) else {
        return Ok(());
    };
    let at = chrono::DateTime::from_timestamp(until, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_default();
    Err(format!(
        "{host} is rate limiting the {} token; no calls until {at} (HTTP 429)",
        caller()
    ))
}

/// Whether an error is a rate limit, GitLab's own or a hold kept for it.
pub fn is_refusal(error: &str) -> bool {
    error.contains("HTTP 429")
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

fn number<T: std::str::FromStr>(head: &str, name: &str) -> Option<T> {
    header(head, name)?.parse().ok()
}

/// When a refused token may call again: Retry-After in seconds or as a date, else RateLimit-Reset.
fn hold_end(head: &str, now: i64) -> i64 {
    let retry_after = header(head, "retry-after").and_then(|v| {
        v.parse::<i64>().ok().map(|s| now + s).or_else(|| {
            chrono::DateTime::parse_from_rfc2822(v)
                .ok()
                .map(|t| t.timestamp())
        })
    });
    retry_after
        .or_else(|| number(head, "ratelimit-reset"))
        .unwrap_or(now + DEFAULT_HOLD)
        .min(now + MAX_HOLD)
}

/// Keeps what a response's headers say about this process's token.
pub fn note(host: &str, head: &str) {
    note_as(caller(), host, head, now());
}

fn note_as(caller: &str, host: &str, head: &str, now: i64) {
    let refused = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        == Some("429");
    let remaining = number(head, "ratelimit-remaining");
    if !refused && remaining.is_none() {
        return;
    }
    let seen = GitLabAllowance {
        caller: caller.to_string(),
        host: host.to_string(),
        limit: number(head, "ratelimit-limit"),
        remaining: if refused { Some(0) } else { remaining },
        resets_at: number(head, "ratelimit-reset"),
        held_until: None,
        seen_at: now,
    };
    if let Ok(body) = serde_json::to_string(&seen) {
        write(file(caller, host, "json"), &body);
    }
    if refused {
        write(file(caller, host, "hold"), &hold_end(head, now).to_string());
    }
}

/// Every token seen in the last day. A window that has reset counts as full again.
pub fn allowances() -> Vec<GitLabAllowance> {
    allowances_at(now())
}

fn allowances_at(now: i64) -> Vec<GitLabAllowance> {
    let Some(entries) = dir().and_then(|d| std::fs::read_dir(d).ok()) else {
        return Vec::new();
    };
    let mut all: Vec<GitLabAllowance> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .filter(|a: &GitLabAllowance| now - a.seen_at < FORGET_AFTER)
        .map(|mut a| {
            a.held_until = held_until(&a.caller, &a.host, now);
            if a.held_until.is_some() {
                a.remaining = Some(0);
            } else if a.resets_at.is_some_and(|r| r <= now) {
                a.remaining = a.limit;
                a.resets_at = None;
            }
            a
        })
        .collect();
    all.sort_by(|a, b| (&a.host, &a.caller).cmp(&(&b.host, &b.caller)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_797_633_000;

    fn seen(host: &str, now: i64) -> Vec<GitLabAllowance> {
        allowances_at(now)
            .into_iter()
            .filter(|a| a.host == host)
            .collect()
    }

    #[test]
    fn a_hold_ends_when_gitlab_says() {
        let end = |h: &str| hold_end(&format!("HTTP/2.0 429 Too Many Requests\r\n{h}"), NOW);
        assert_eq!(
            end("Retry-After: 7\r\nRateLimit-Reset: 1797633030\r\n"),
            NOW + 7
        );
        assert_eq!(end("Ratelimit-Reset: 1797633030\r\n"), NOW + 30);
        let date = chrono::DateTime::from_timestamp(NOW + 20, 0)
            .unwrap()
            .format("%a, %d %b %Y %H:%M:%S GMT");
        assert_eq!(end(&format!("Retry-After: {date}\r\n")), NOW + 20);
        assert_eq!(end(""), NOW + DEFAULT_HOLD);
        assert_eq!(end("Retry-After: 999999\r\n"), NOW + MAX_HOLD);
    }

    #[test]
    fn a_refused_token_is_held_until_its_time_and_the_others_are_not() {
        let host = "held.example.com";
        let ok = "HTTP/2.0 200 OK\r\nRatelimit-Limit: 100\r\nRatelimit-Remaining: 96\r\nRatelimit-Reset: 1797633060\r\n";
        note_as("app", host, ok, NOW);
        note_as("worker", host, ok, NOW);
        note_as(
            "worker",
            host,
            "HTTP/2.0 429 Too Many Requests\r\nRatelimit-Limit: 100\r\nRetry-After: 30\r\nRatelimit-Reset: 1797633030\r\n",
            NOW,
        );
        // A call already out when the 429 came back does not lift the hold.
        note_as("worker", host, ok, NOW + 1);
        assert_eq!(held_until("worker", host, NOW + 1), Some(NOW + 30));
        assert_eq!(held_until("app", host, NOW + 1), None);

        let all = seen(host, NOW + 1);
        assert_eq!(
            all.iter()
                .map(|a| (a.caller.as_str(), a.remaining, a.held_until))
                .collect::<Vec<_>>(),
            [("app", Some(96), None), ("worker", Some(0), Some(NOW + 30))]
        );
        assert_eq!(held_until("worker", host, NOW + 30), None);
        assert!(seen(host, NOW + 61)
            .iter()
            .all(|a| a.remaining == Some(100) && a.resets_at.is_none()));
        assert!(seen(host, NOW + 2 * FORGET_AFTER).is_empty());
    }

    #[test]
    fn a_held_token_is_refused_without_a_call() {
        let host = "refused.example.com";
        assert!(check(host).is_ok());
        note(
            host,
            "HTTP/2.0 429 Too Many Requests\r\nRetry-After: 30\r\n",
        );
        assert!(is_refusal(&check(host).unwrap_err()));
        assert!(check("other.example.com").is_ok());
        assert!(!is_refusal(
            "glab api GET projects/x/issues/429 failed: 404 Not Found (HTTP 404)"
        ));
    }

    #[test]
    fn a_call_is_counted_against_the_token_it_spends() {
        assert_eq!(caller_name(true, true, Role::Reviewer), "reviewer");
        assert_eq!(caller_name(true, true, Role::Voice), "worker");
        assert_eq!(caller_name(false, true, Role::Master), "app");
        assert_eq!(caller_name(false, false, Role::Owner), "owner");
    }
}
