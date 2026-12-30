//! The desktop's running workers, from the note the KBVE desktop app keeps on a tracking issue.
//! `apps/kbve/desktop/src-tauri/handy/src/devops/worker_snapshot.rs` writes it: change the two together.

use serde::Deserialize;

use crate::discord::gitlab::{IssueNote, Private};

pub const PROJECT: (&str, &str) = ("kbve", "workspace");
pub const TRACKING_ISSUE: u32 = 532;
/// The desktop app's GitLab account (project token `kbve-desktop`); nobody else's note counts.
const DESKTOP_BOT: &str = "project_86517033_bot_9d6ee273f7492900f40a5588d9a89f17";
const MARK: &str = "<!-- HANDY_WORKERS -->";
const VERSION: u32 = 1;
/// The app writes at least every 10 minutes, so this is two missed writes and some slack.
const STALE_SECS: i64 = 25 * 60;
const MAX_ROWS: usize = 25;

pub const UNREADABLE: &str = "The desktop is offline: its snapshot could not be read.";
const NUMBERS_HIDDEN: &str =
    "Issue and MR numbers are left out: GitLab did not say which are private.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Working,
    Waiting,
    MrOpen,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            State::Working => "working",
            State::Waiting => "waiting",
            State::MrOpen => "MR open",
        }
    }
}

#[derive(Debug, Deserialize)]
struct Worker {
    issue: Option<u64>,
    mr: Option<u64>,
    state: State,
    since: i64,
}

#[derive(Debug, Deserialize)]
struct Snapshot {
    v: u32,
    machine: String,
    workers: Vec<Worker>,
}

fn is_machine_id(id: &str) -> bool {
    id.strip_prefix("m-").is_some_and(|hex| {
        hex.len() == 12 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// The snapshot and when GitLab last saw it written, on GitLab's clock and not the desktop's.
fn parse(note: &IssueNote) -> Option<(Snapshot, i64)> {
    if note.author != DESKTOP_BOT {
        return None;
    }
    let fenced = note.body.strip_prefix(MARK)?.trim();
    let json = fenced.strip_prefix("```json")?.strip_suffix("```")?;
    let snapshot: Snapshot = serde_json::from_str(json).ok()?;
    let written = note.updated_at.parse::<jiff::Timestamp>().ok()?.as_second();
    (snapshot.v == VERSION && is_machine_id(&snapshot.machine)).then_some((snapshot, written))
}

fn age(secs: i64) -> String {
    let mins = secs.max(0) / 60;
    match (mins / 1440, mins / 60 % 24, mins % 60) {
        (0, 0, 0) => "under 1m".to_owned(),
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// The merge requests the snapshots name, to ask GitLab which are private.
pub fn mrs(notes: &[IssueNote]) -> Vec<u64> {
    let found = notes.iter().filter_map(parse);
    found
        .flat_map(|(s, _)| s.workers)
        .filter_map(|w| w.mr)
        .collect()
}

fn is_private(w: &Worker, private: &Private) -> bool {
    w.issue.is_some_and(|n| private.issues.contains(&n))
        || w.mr.is_some_and(|n| private.mrs.contains(&n))
}

fn row(w: &Worker, private: Option<&Private>, web: &str, now: i64) -> String {
    let on = match private {
        None => "a worker".to_owned(),
        Some(p) if is_private(w, p) => "a private issue".to_owned(),
        Some(_) => {
            let issue = w.issue.map(|n| format!("[#{n}]({web}/issues/{n})"));
            let mr = w.mr.map(|n| format!("[!{n}]({web}/merge_requests/{n})"));
            issue.into_iter().chain(mr).collect::<Vec<_>>().join(" ")
        }
    };
    format!("{on} · {} · {}", w.state.label(), age(now - w.since))
}

fn section(s: &Snapshot, written: i64, private: Option<&Private>, web: &str, now: i64) -> String {
    let mut lines = vec![format!(
        "**{}** · updated {} ago",
        s.machine,
        age(now - written)
    )];
    if s.workers.is_empty() {
        lines.push("No workers running.".to_owned());
    }
    // The desktop sorts by issue number, so a private row left in place would bound its number.
    let mut workers: Vec<&Worker> = s.workers.iter().collect();
    workers.sort_by_key(|w| private.is_some_and(|p| is_private(w, p)));
    if private.is_none() {
        workers.sort_by_key(|w| w.since);
    }
    let shown = workers.into_iter().take(MAX_ROWS);
    lines.extend(shown.map(|w| row(w, private, web, now)));
    if s.workers.len() > MAX_ROWS {
        lines.push(format!("and {} more", s.workers.len() - MAX_ROWS));
    }
    lines.join("\n")
}

/// What `/gl agents` says. `web` is the project's `.../-` address, `now` unix seconds. With no
/// `private`, GitLab did not say what is confidential, and no number is shown.
pub fn describe(notes: &[IssueNote], private: Option<&Private>, web: &str, now: i64) -> String {
    let mut found: Vec<_> = notes.iter().filter_map(parse).collect();
    found.sort_by_key(|(_, written)| std::cmp::Reverse(*written));
    let Some((_, last)) = found.first() else {
        return UNREADABLE.to_owned();
    };
    if now - last > STALE_SECS {
        return format!(
            "The desktop is offline: its last update was {} ago.",
            age(now - last)
        );
    }
    let fresh = found.iter().filter(|(_, w)| now - w <= STALE_SECS);
    let mut sections: Vec<String> = fresh
        .map(|(s, written)| section(s, *written, private, web, now))
        .collect();
    if private.is_none() {
        sections.push(NUMBERS_HIDDEN.to_owned());
    }
    sections.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The desktop's tests write this same line.
    const SAMPLE: &str = r#"{"v":1,"machine":"m-0123456789ab","at":1798070700,"workers":[{"issue":373,"mr":null,"state":"working","since":1798070668},{"issue":463,"mr":1490,"state":"mr_open","since":1798060000},{"issue":null,"mr":1480,"state":"waiting","since":1798050000}]}"#;
    const WRITTEN: i64 = 1798070700;
    const WEB: &str = "https://gitlab.com/kbve/workspace/-";

    /// `describe` with nothing confidential.
    fn describe(notes: &[IssueNote], web: &str, now: i64) -> String {
        super::describe(notes, Some(&Private::default()), web, now)
    }

    fn private(issues: &[u64], mrs: &[u64]) -> Private {
        Private {
            issues: issues.iter().copied().collect(),
            mrs: mrs.iter().copied().collect(),
        }
    }

    fn note(json: &str) -> IssueNote {
        IssueNote {
            body: format!("{MARK}\n```json\n{json}\n```"),
            author: DESKTOP_BOT.to_owned(),
            updated_at: jiff::Timestamp::from_second(WRITTEN).unwrap().to_string(),
        }
    }

    #[test]
    fn the_desktops_format_is_read() {
        assert_eq!(
            describe(&[note(SAMPLE)], WEB, WRITTEN + 180),
            "**m-0123456789ab** · updated 3m ago\n\
             [#373](https://gitlab.com/kbve/workspace/-/issues/373) · working · 3m\n\
             [#463](https://gitlab.com/kbve/workspace/-/issues/463) \
             [!1490](https://gitlab.com/kbve/workspace/-/merge_requests/1490) · MR open · 3h 1m\n\
             [!1480](https://gitlab.com/kbve/workspace/-/merge_requests/1480) · waiting · 5h 48m"
        );
    }

    #[test]
    fn a_private_issue_and_its_mr_show_a_row_without_numbers_after_the_others() {
        let shown = |p: &Private| super::describe(&[note(SAMPLE)], Some(p), WEB, WRITTEN + 180);
        let on_issue = shown(&private(&[463], &[]));
        assert_eq!(
            on_issue,
            "**m-0123456789ab** · updated 3m ago\n\
             [#373](https://gitlab.com/kbve/workspace/-/issues/373) · working · 3m\n\
             [!1480](https://gitlab.com/kbve/workspace/-/merge_requests/1480) · waiting · 5h 48m\n\
             a private issue · MR open · 3h 1m"
        );
        assert_eq!(shown(&private(&[], &[1490])), on_issue);
        let on_mr = shown(&private(&[], &[1480]));
        assert!(!on_mr.contains("1480"));
        assert!(on_mr.ends_with("\na private issue · waiting · 5h 48m"));
    }

    #[test]
    fn without_the_confidential_list_every_row_stays_and_no_number_shows() {
        let shown = super::describe(&[note(SAMPLE)], None, WEB, WRITTEN + 180);
        assert_eq!(
            shown,
            format!(
                "**m-0123456789ab** · updated 3m ago\n\
                 a worker · waiting · 5h 48m\n\
                 a worker · MR open · 3h 1m\n\
                 a worker · working · 3m\n\n{NUMBERS_HIDDEN}"
            )
        );
    }

    #[test]
    fn the_mrs_to_ask_about_are_the_believed_snapshots() {
        let mut other = note(SAMPLE);
        other.author = "someone".to_owned();
        assert_eq!(mrs(&[note(SAMPLE)]), [1490, 1480]);
        assert!(mrs(&[other]).is_empty());
    }

    #[test]
    fn a_stale_snapshot_is_the_desktop_offline_and_shows_no_rows() {
        let shown = |after| describe(&[note(SAMPLE)], WEB, WRITTEN + after);
        assert!(shown(STALE_SECS).contains("#373"));
        assert_eq!(
            shown(STALE_SECS + 1),
            "The desktop is offline: its last update was 25m ago."
        );
        assert_eq!(
            shown(3 * 86_400),
            "The desktop is offline: its last update was 3d 0h ago."
        );
    }

    #[test]
    fn an_unreadable_snapshot_is_the_desktop_offline_never_zero_workers() {
        let mut undated = note(SAMPLE);
        undated.updated_at = "soon".to_owned();
        let bad = [
            note("{}"),
            note("not json"),
            note(&SAMPLE.replace("\"v\":1", "\"v\":2")),
            note(&SAMPLE.replace("working", "dancing")),
            undated,
        ];
        assert_eq!(describe(&[], WEB, WRITTEN), UNREADABLE);
        for n in bad {
            assert_eq!(describe(&[n], WEB, WRITTEN), UNREADABLE);
        }
    }

    #[test]
    fn a_running_desktop_without_workers_says_so() {
        let idle = note(r#"{"v":1,"machine":"m-0123456789ab","at":1,"workers":[]}"#);
        assert_eq!(
            describe(&[idle], WEB, WRITTEN + 5),
            "**m-0123456789ab** · updated under 1m ago\nNo workers running."
        );
    }

    #[test]
    fn only_the_desktops_account_and_an_anonymous_machine_are_believed() {
        let mut other = note(SAMPLE);
        other.author = "someone".to_owned();
        assert_eq!(describe(&[other], WEB, WRITTEN), UNREADABLE);
        for name in ["someones-mac.local", "m-@everyone12", "m-0123"] {
            let named = note(&SAMPLE.replace("m-0123456789ab", name));
            assert_eq!(describe(&[named], WEB, WRITTEN), UNREADABLE);
        }
    }

    #[test]
    fn text_added_to_a_snapshot_is_never_shown() {
        let extra = SAMPLE.replace("\"mr\":null", "\"mr\":null,\"title\":\"a secret title\"");
        let shown = describe(&[note(&extra)], WEB, WRITTEN);
        assert!(shown.contains("#373") && !shown.contains("secret"));
    }

    #[test]
    fn of_two_machines_only_the_fresh_one_is_shown() {
        let mut gone = note(&SAMPLE.replace("m-0123456789ab", "m-ba9876543210"));
        gone.updated_at = "2026-01-01T00:00:00Z".to_owned();
        let shown = describe(&[gone, note(SAMPLE)], WEB, WRITTEN);
        assert!(shown.contains("m-0123456789ab") && !shown.contains("m-ba9876543210"));
    }

    #[test]
    fn a_long_list_fits_one_embed() {
        let one = r#"{"issue":99999,"mr":99999,"state":"mr_open","since":1}"#;
        let many = vec![one; 60].join(",");
        let json = format!(r#"{{"v":1,"machine":"m-0123456789ab","at":1,"workers":[{many}]}}"#);
        let shown = describe(&[note(&json)], WEB, WRITTEN);
        assert!(shown.ends_with("and 35 more"));
        assert!(shown.chars().count() <= 4096);
    }
}
