//! Subscription usage for the coding agents: Claude from the status line of sessions the
//! app starts, Codex from its session logs, Antigravity from `agy usage`; the last numbers
//! seen are kept on disk until their windows reset.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CLAUDE_FILE: &str = "claude-usage.json";

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct UsageWindow {
    pub label: String,
    /// 0.0 to 1.0 of the window's limit used.
    pub used: f64,
    /// RFC 3339.
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ProviderUsage {
    pub provider: String,
    pub windows: Vec<UsageWindow>,
    /// When the numbers were read, RFC 3339.
    pub as_of: Option<String>,
    /// Why there are no numbers, when there are none.
    pub note: Option<String>,
}

fn rfc3339(unix: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(unix, 0).map(|t| t.to_rfc3339())
}

fn window_label(minutes: i64) -> String {
    match minutes {
        300 => "5 hours".to_string(),
        10080 => "Week".to_string(),
        m if m % 1440 == 0 => format!("{} days", m / 1440),
        m if m % 60 == 0 => format!("{} hours", m / 60),
        m => format!("{m} minutes"),
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn claude_config_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".claude")))
}

/// The owner's own status line command, so handy sessions keep showing it.
fn user_statusline() -> Option<String> {
    let path = claude_config_dir()?.join("settings.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let cmd = v.pointer("/statusLine/command")?.as_str()?.to_string();
    (!cmd.contains(" handy statusline")).then_some(cmd)
}

/// `handy statusline`: saves the rate limits Claude Code passes in, then shows the
/// owner's own status line.
pub fn statusline() -> Result<String, String> {
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(limits) = v.get("rate_limits").filter(|l| !l.is_null()) {
            let saved = serde_json::json!({
                "rate_limits": limits,
                "captured_at": chrono::Utc::now().to_rfc3339(),
            });
            if let Ok(dir) = super::relay::state_dir() {
                let _ = std::fs::write(dir.join(CLAUDE_FILE), saved.to_string());
            }
        }
    }
    let Some(cmd) = user_statusline() else {
        return Ok(String::new());
    };
    let mut child = Command::new("sh")
        .args(["-c", &cmd])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(raw.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

fn claude_from(saved: &serde_json::Value) -> ProviderUsage {
    let limits = &saved["rate_limits"];
    let windows = [("five_hour", "5 hours"), ("seven_day", "Week")]
        .iter()
        .filter_map(|(key, label)| {
            let w = limits.get(key)?;
            let pct = w.get("used_percentage")?.as_f64()?;
            let resets_at = match w.get("resets_at") {
                Some(serde_json::Value::Number(n)) => n.as_i64().and_then(rfc3339),
                Some(serde_json::Value::String(s)) => Some(s.clone()),
                _ => None,
            };
            Some(UsageWindow {
                label: label.to_string(),
                used: pct / 100.0,
                resets_at,
            })
        })
        .collect();
    ProviderUsage {
        provider: "Claude".to_string(),
        windows,
        as_of: saved["captured_at"].as_str().map(str::to_string),
        note: None,
    }
}

fn claude() -> ProviderUsage {
    let saved = super::relay::state_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(CLAUDE_FILE)).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    match saved {
        Some(v) => claude_from(&v),
        None => ProviderUsage {
            provider: "Claude".to_string(),
            windows: vec![],
            as_of: None,
            note: Some(
                "Shown once a session the app started has drawn its status line.".to_string(),
            ),
        },
    }
}

/// `.jsonl` files under `dir`, newest first, walking date folders; at most `limit`.
fn newest_files(dir: &Path, depth: usize, limit: usize, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for path in entries.into_iter().rev() {
        if out.len() >= limit {
            return;
        }
        if path.is_dir() && depth > 0 {
            newest_files(&path, depth - 1, limit, out);
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            out.push(path);
        }
    }
}

fn codex_from_log(text: &str) -> Option<ProviderUsage> {
    text.lines().rev().find_map(|line| {
        if !line.contains("\"rate_limits\"") {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        let limits = v
            .pointer("/payload/rate_limits")
            .or_else(|| v.get("rate_limits"))?;
        let windows: Vec<UsageWindow> = ["primary", "secondary"]
            .iter()
            .filter_map(|k| {
                let w = limits.get(k)?;
                Some(UsageWindow {
                    label: window_label(w.get("window_minutes")?.as_i64()?),
                    used: w.get("used_percent")?.as_f64()? / 100.0,
                    resets_at: w
                        .get("resets_at")
                        .and_then(|r| r.as_i64())
                        .and_then(rfc3339),
                })
            })
            .collect();
        (!windows.is_empty()).then(|| ProviderUsage {
            provider: "Codex".to_string(),
            windows,
            as_of: v
                .get("timestamp")
                .and_then(|t| t.as_str())
                .map(str::to_string),
            note: None,
        })
    })
}

fn codex() -> ProviderUsage {
    // A session can log only a limit with no windows, so look back past it.
    let mut logs = Vec::new();
    if let Some(dir) = home().map(|h| h.join(".codex/sessions")) {
        newest_files(&dir, 3, 50, &mut logs);
    }
    let found = logs.iter().find_map(|f| {
        std::fs::read_to_string(f)
            .ok()
            .and_then(|t| codex_from_log(&t))
    });
    found.unwrap_or(ProviderUsage {
        provider: "Codex".to_string(),
        windows: vec![],
        as_of: None,
        note: Some("No Codex session log with rate limits yet.".to_string()),
    })
}

fn agy_from(v: &serde_json::Value) -> Vec<UsageWindow> {
    v.pointer("/command/data/groups")
        .and_then(|g| g.as_array())
        .into_iter()
        .flatten()
        .flat_map(|group| {
            let name = group["name"].as_str().unwrap_or("Antigravity").to_string();
            group["buckets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |b| {
                    Some(UsageWindow {
                        label: format!("{}, {}", name, b["window"].as_str().unwrap_or("limit")),
                        used: 1.0 - b["remaining_fraction"].as_f64()?,
                        resets_at: b["reset_time"].as_str().map(str::to_string),
                    })
                })
        })
        .collect()
}

fn agy() -> ProviderUsage {
    let bin = which_agy();
    let read = bin
        .and_then(|b| Command::new(b).args(["usage", "--json"]).output().ok())
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok());
    match read {
        Some(v) => ProviderUsage {
            provider: "Antigravity".to_string(),
            windows: agy_from(&v),
            as_of: Some(chrono::Utc::now().to_rfc3339()),
            note: None,
        },
        None => ProviderUsage {
            provider: "Antigravity".to_string(),
            windows: vec![],
            as_of: None,
            note: Some("agy is not installed or not signed in.".to_string()),
        },
    }
}

fn which_agy() -> Option<PathBuf> {
    let local = home()?.join(".local/bin/agy");
    if local.exists() {
        return Some(local);
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join("agy"))
            .find(|p| p.exists())
    })
}

const KNOWN_FILE: &str = "llm-usage.json";

/// Tauri's app data dir for `com.kbve.desktop`, reachable from the CLI without an app handle.
fn known_path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".local/share")))?
    };
    Some(base.join("com.kbve.desktop").join(KNOWN_FILE))
}

fn still_open(w: &UsageWindow, now: chrono::DateTime<chrono::Utc>) -> bool {
    w.resets_at
        .as_deref()
        .and_then(|r| chrono::DateTime::parse_from_rfc3339(r).ok())
        .is_some_and(|r| r > now)
}

/// Fresh numbers replace the known ones; a provider with none falls back to its last
/// known windows until each resets.
fn remember(
    fresh: Vec<ProviderUsage>,
    known: &mut Vec<ProviderUsage>,
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<ProviderUsage> {
    fresh
        .into_iter()
        .map(|u| {
            if !u.windows.is_empty() {
                known.retain(|k| k.provider != u.provider);
                known.push(u.clone());
                return u;
            }
            let Some(k) = known.iter().find(|k| k.provider == u.provider) else {
                return u;
            };
            let windows: Vec<UsageWindow> = k
                .windows
                .iter()
                .filter(|w| still_open(w, now))
                .cloned()
                .collect();
            if windows.is_empty() {
                return u;
            }
            ProviderUsage {
                windows,
                as_of: k.as_of.clone(),
                ..u
            }
        })
        .collect()
}

pub fn llm_usage() -> Vec<ProviderUsage> {
    let fresh = vec![claude(), codex(), agy()];
    let Some(path) = known_path() else {
        return fresh;
    };
    let mut known: Vec<ProviderUsage> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let out = remember(fresh, &mut known, chrono::Utc::now());
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string(&known) {
        let _ = std::fs::write(&path, text);
    }
    out
}

/// A window used past this share leaves its engine out of new work.
pub const BUSY_AT: f64 = 0.9;

fn full(w: &UsageWindow) -> bool {
    let reset = w
        .resets_at
        .as_deref()
        .and_then(|r| chrono::DateTime::parse_from_rfc3339(r).ok());
    w.used >= BUSY_AT && reset.is_none_or(|r| r > chrono::Utc::now())
}

/// The engine for a new worker: Claude, then Codex, the first with room. Unknown usage counts as room.
pub fn pick_worker(usage: &[ProviderUsage]) -> Result<&'static str, String> {
    let mut soonest: Option<&str> = None;
    for (provider, agent) in [("Claude", "claude"), ("Codex", "codex")] {
        let Some(u) = usage.iter().find(|u| u.provider == provider) else {
            return Ok(agent);
        };
        let spent: Vec<&UsageWindow> = u.windows.iter().filter(|w| full(w)).collect();
        if spent.is_empty() {
            return Ok(agent);
        }
        for r in spent.iter().filter_map(|w| w.resets_at.as_deref()) {
            if soonest.is_none_or(|s| r < s) {
                soonest = Some(r);
            }
        }
    }
    Err(format!(
        "Claude and Codex are both past {}% of a limit; the soonest resets at {}",
        (BUSY_AT * 100.0) as u32,
        soonest.unwrap_or("an unknown time")
    ))
}

/// `handy usage`: one line per engine, each window's share and reset.
pub fn usage_report(usage: &[ProviderUsage]) -> String {
    usage
        .iter()
        .map(|u| {
            let windows: Vec<String> = u
                .windows
                .iter()
                .map(|w| {
                    format!(
                        "{} {:.0}%{}",
                        w.label,
                        w.used * 100.0,
                        w.resets_at
                            .as_deref()
                            .map(|r| format!(" (resets {r})"))
                            .unwrap_or_default()
                    )
                })
                .collect();
            let body = if windows.is_empty() {
                u.note.clone().unwrap_or_else(|| "no data".to_string())
            } else {
                windows.join(", ")
            };
            format!("{}\t{}", u.provider, body)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(name: &str, used: &[f64]) -> ProviderUsage {
        ProviderUsage {
            provider: name.to_string(),
            windows: used
                .iter()
                .map(|u| UsageWindow {
                    label: "5 hours".to_string(),
                    used: *u,
                    resets_at: Some("2999-01-01T00:00:00Z".to_string()),
                })
                .collect(),
            as_of: None,
            note: None,
        }
    }

    #[test]
    fn workers_go_to_claude_then_codex_then_nobody() {
        let both = |c: &[f64], x: &[f64]| vec![provider("Claude", c), provider("Codex", x)];
        assert_eq!(pick_worker(&both(&[0.4, 0.1], &[0.0])), Ok("claude"));
        assert_eq!(pick_worker(&both(&[0.95, 0.1], &[0.2])), Ok("codex"));
        assert!(pick_worker(&both(&[0.95], &[0.99]))
            .unwrap_err()
            .contains("2999-01-01"));
        assert_eq!(pick_worker(&[]), Ok("claude"));
    }

    #[test]
    fn a_window_past_its_reset_has_room_again() {
        let mut claude = provider("Claude", &[0.99]);
        claude.windows[0].resets_at = Some("2000-01-01T00:00:00Z".to_string());
        assert_eq!(pick_worker(&[claude]), Ok("claude"));
    }

    #[test]
    fn claude_reads_both_windows() {
        let saved = serde_json::json!({
            "rate_limits": {
                "five_hour": { "used_percentage": 42.0, "resets_at": 1797343497 },
                "seven_day": { "used_percentage": 7.5, "resets_at": "2026-12-20T00:00:00Z" }
            },
            "captured_at": "2026-12-15T06:00:00Z"
        });
        let u = claude_from(&saved);
        assert_eq!(u.windows.len(), 2);
        assert!((u.windows[0].used - 0.42).abs() < 1e-9);
        assert!(u.windows[0]
            .resets_at
            .as_deref()
            .unwrap()
            .starts_with("2026-12-15"));
        assert_eq!(
            u.windows[1].resets_at.as_deref(),
            Some("2026-12-20T00:00:00Z")
        );
    }

    #[test]
    fn codex_takes_the_last_rate_limits_in_its_log() {
        let log = concat!(
            r#"{"timestamp":"t1","payload":{"rate_limits":{"primary":{"used_percent":10.0,"window_minutes":300,"resets_at":1797343497}}}}"#,
            "\n",
            r#"{"timestamp":"t2","payload":{"rate_limits":{"primary":{"used_percent":18.0,"window_minutes":300,"resets_at":1797343497},"secondary":{"used_percent":4.0,"window_minutes":10080,"resets_at":1797663833}}}}"#,
            "\n",
            r#"{"timestamp":"t3","payload":{"type":"message"}}"#,
            "\n",
        );
        let u = codex_from_log(log).unwrap();
        assert_eq!(u.as_of.as_deref(), Some("t2"));
        assert_eq!(u.windows[0].label, "5 hours");
        assert_eq!(u.windows[1].label, "Week");
        assert!((u.windows[1].used - 0.04).abs() < 1e-9);
    }

    #[test]
    fn codex_skips_a_limit_with_no_windows() {
        let log = r#"{"timestamp":"t1","payload":{"rate_limits":{"limit_id":"premium","primary":null,"secondary":null}}}"#;
        assert!(codex_from_log(log).is_none());
    }

    #[test]
    fn a_provider_gone_quiet_shows_its_last_known_windows_until_they_reset() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-15T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let mut seen = provider("Codex", &[0.3, 0.6]);
        seen.as_of = Some("2026-12-15T10:00:00Z".to_string());
        seen.windows[0].resets_at = Some("2026-12-15T11:00:00Z".to_string());
        let mut known = Vec::new();
        remember(vec![seen], &mut known, now);

        let quiet = ProviderUsage {
            windows: vec![],
            note: Some("no log".to_string()),
            ..provider("Codex", &[])
        };
        let out = remember(vec![quiet.clone()], &mut known, now);
        assert_eq!(out[0].windows.len(), 1);
        assert!((out[0].windows[0].used - 0.6).abs() < 1e-9);
        assert_eq!(out[0].as_of.as_deref(), Some("2026-12-15T10:00:00Z"));

        let later = chrono::DateTime::parse_from_rfc3339("3000-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let out = remember(vec![quiet], &mut known, later);
        assert!(out[0].windows.is_empty());
        assert_eq!(out[0].note.as_deref(), Some("no log"));
    }

    #[test]
    fn agy_turns_remaining_into_used() {
        let v = serde_json::json!({ "command": { "data": { "groups": [{
            "name": "Gemini Models",
            "buckets": [{ "window": "weekly", "remaining_fraction": 0.68, "reset_time": "2026-12-22T04:09:27Z" }]
        }]}}});
        let w = agy_from(&v);
        assert_eq!(w[0].label, "Gemini Models, weekly");
        assert!((w[0].used - 0.32).abs() < 1e-9);
    }
}
