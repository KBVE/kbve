//! The part of a CI job's log that says why it failed.

use std::sync::LazyLock;

use regex::Regex;

use crate::mask::{WITHHELD, shown};
use crate::triage::SAMPLE_MAX;

const LINES_MAX: usize = 20;
/// GitLab.com lets a log grow to 100 MB; the pod has 128Mi.
const TAIL_BYTES: usize = 256 * 1024;

/// The runner's own prefix on each line: time, stream, and whether it continues the last one.
static STAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{4}-\d\d-\d\dT[\d:.]+Z \d\d[OE][+ ]?").expect("a timestamp rule")
});
pub(crate) static ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("an escape rule"));
/// The runner prints each command in colour before running it.
static COMMAND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\x1b\[[0-9;]*m)+\$ ").expect("a command rule"));

/// The end of a log that arrives in pieces.
#[derive(Default)]
pub(crate) struct Tail {
    bytes: Vec<u8>,
    cut: bool,
}

impl Tail {
    pub(crate) fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > 2 * TAIL_BYTES {
            self.bytes.drain(..self.bytes.len() - TAIL_BYTES);
            self.cut = true;
        }
    }

    pub(crate) fn why(&self) -> String {
        let text = String::from_utf8_lossy(&self.bytes);
        why(match text.split_once('\n') {
            Some((_, whole_lines)) if self.cut => whole_lines,
            _ => &text,
        })
    }
}

/// A progress bar rewrites its line; what it left on screen is what counts.
fn clean(line: &str) -> String {
    let line = ANSI.replace_all(line, "");
    let left = line.trim_end().rsplit('\r').next().unwrap_or("");
    left.trim_end().to_string()
}

/// What the script's last command printed, or that command when it printed nothing. The last
/// lines of it, or [`WITHHELD`] when any line of it looks like a credential.
fn why(log: &str) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(|l| &l[STAMP.find(l).map_or(0, |m| m.end())..])
        .collect();
    let edge = |mark: &str| {
        lines
            .iter()
            .rposition(|l| l.contains(mark) && l.contains(":step_script"))
    };
    let end = edge("section_end:").unwrap_or(lines.len());
    let start = edge("section_start:").map_or(0, |i| i + 1).min(end);
    let script = &lines[start..end];
    let command = script.iter().rposition(|l| COMMAND.is_match(l));
    let printed = |from: usize| -> Vec<String> {
        script[from..]
            .iter()
            .map(|l| clean(l))
            .filter(|l| !l.is_empty())
            .collect()
    };
    let mut output = printed(command.map_or(0, |i| i + 1));
    if output.is_empty() {
        output = printed(command.unwrap_or(0));
    }
    if shown(&output.join("\n")) == WITHHELD {
        return WITHHELD.to_string();
    }
    let last = output[output.len().saturating_sub(LINES_MAX)..].join("\n");
    let skip = last.chars().count().saturating_sub(SAMPLE_MAX);
    shown(&last.chars().skip(skip).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the runner wrote it for job 18269158851, and its end for every job.
    fn log(script: &str) -> String {
        let script: String = script
            .lines()
            .map(|l| format!("2026-11-23T06:13:21.357585Z 01O {l}\n"))
            .collect();
        format!(
            "2026-11-23T06:10:05.100000Z 00O section_start:1795414205:get_sources\r\x1b[0K\n\
             2026-11-23T06:10:05.200000Z 01O Checking out c69be8d2 as detached HEAD\n\
             2026-11-23T06:10:09.200000Z 00O+section_start:1795414209:step_script\r\x1b[0K\n\
             {script}\
             2026-11-23T06:13:21.360402Z 00O section_end:1795414401:step_script\r\x1b[0K\n\
             2026-11-23T06:13:21.362743Z 00O+section_start:1795414401:cleanup_file_variables\r\x1b[0K\n\
             2026-11-23T06:13:21.362806Z 00O+\x1b[0K\x1b[36;1mCleaning up project directory\x1b[0;m\n\
             2026-11-23T06:13:21.862927Z 00O \x1b[31;1mERROR: Job failed: command terminated with exit code 1\x1b[0;m\n"
        )
    }

    const INSTALL: &str = "\x1b[32;1m$ cargo install cargo-audit\x1b[0;m\ninfo: 2 components\n";

    #[test]
    fn the_last_commands_output_says_why() {
        let error = "dashboard-feeds: cargo metadata exited 101: error: cannot update the lock \
                     file /builds/kbve/workspace/Cargo.lock because --locked was passed\n\
                     help: remove the --locked flag and use --offline instead.";
        let script = format!("{INSTALL}\x1b[32;1m$ python3 feeds.py deps\x1b[0;m\n{error}\n\n");
        assert_eq!(why(&log(&script)), error);
    }

    #[test]
    fn a_silent_command_is_named_itself() {
        let script = format!("{INSTALL}\x1b[32;1m$ test -s feeds.json\x1b[0;m\n\n");
        assert_eq!(why(&log(&script)), "$ test -s feeds.json");
    }

    #[test]
    fn a_log_without_a_script_is_read_from_its_end() {
        let raw = "Preparing\n\x1b[31;1mERROR: Job failed (system failure): pod not found\x1b[0;m";
        assert_eq!(
            why(raw),
            "Preparing\nERROR: Job failed (system failure): pod not found"
        );
        assert_eq!(why(""), "");
    }

    #[test]
    fn a_credential_anywhere_in_the_output_withholds_all_of_it() {
        let filler = "still going\n".repeat(LINES_MAX * 2);
        let script = format!("\x1b[32;1m$ ./run\x1b[0;m\nDEPLOY_TOKEN=hunter2\n{filler}");
        assert_eq!(why(&log(&script)), WITHHELD);
        let coloured = "\x1b[32;1m$ ./run\x1b[0;m\nDEPLOY_\x1b[31mTOKEN\x1b[0m=hunter2";
        assert_eq!(why(&log(coloured)), WITHHELD);
    }

    #[test]
    fn a_long_output_keeps_its_end() {
        let many = format!("{}it broke", "a step is done\n".repeat(90));
        let kept = why(&log(&format!("\x1b[32;1m$ ./run\x1b[0;m\n{many}")));
        assert_eq!(kept.lines().count(), LINES_MAX);
        assert!(kept.ends_with("done\nit broke"));
        let wide = format!(
            "\x1b[32;1m$ ./run\x1b[0;m\n{}the end",
            "so on. ".repeat(900)
        );
        let kept = why(&log(&wide));
        assert_eq!(kept.chars().count(), SAMPLE_MAX);
        assert!(kept.ends_with("the end"));
        assert_eq!(
            why(&log("\x1b[32;1m$ ./run\x1b[0;m\n10%\r50%\rfailed at 50%\r")),
            "failed at 50%"
        );
    }

    #[test]
    fn only_the_end_of_a_huge_log_is_held() {
        let mut tail = Tail::default();
        for _ in 0..200 {
            tail.push("a line of a build\n".repeat(1000).as_bytes());
            assert!(tail.bytes.len() <= 2 * TAIL_BYTES);
        }
        tail.push(b"\x1b[32;1m$ ./run\x1b[0;m\nit broke\n");
        assert_eq!(tail.why(), "it broke");
    }
}
