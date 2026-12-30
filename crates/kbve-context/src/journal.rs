//! A session's journal and the short summary it is read back as after compaction.

pub const MAX_ENTRY: usize = 1024;
pub const MAX_SUMMARY: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Prompt,
    Edit,
    Command,
    Error,
}

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EntryKind::Prompt => "prompt",
            EntryKind::Edit => "edit",
            EntryKind::Command => "command",
            EntryKind::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Option<EntryKind> {
        Some(match s {
            "prompt" => EntryKind::Prompt,
            "edit" => EntryKind::Edit,
            "command" => EntryKind::Command,
            "error" => EntryKind::Error,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    pub text: String,
    pub worktree: String,
    pub at_ms: i64,
}

/// `s` cut to at most `max` bytes on a char boundary, marked with `…` when cut and it fits.
pub fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.len() <= max {
        return s.to_string();
    }
    let mark = if max >= '…'.len_utf8() { "…" } else { "" };
    let mut at = max - mark.len();
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}{mark}", &s[..at])
}

fn one_line(s: &str, max: usize) -> String {
    clip(&s.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

struct Budget {
    out: String,
    left: usize,
}

impl Budget {
    fn push(&mut self, line: &str) -> bool {
        let need = line.len() + 1;
        if need > self.left {
            return false;
        }
        self.out.push_str(line);
        self.out.push('\n');
        self.left -= need;
        true
    }
}

/// At most [`MAX_SUMMARY`] bytes: the latest ask, then errors, files edited,
/// commands and earlier asks, newest first, as far as they fit. `entries` is
/// oldest first.
pub fn summarize(entries: &[Entry], kept_out: u64) -> String {
    let footer = format!("Kept out of context: {kept_out} bytes");
    let mut b = Budget {
        out: String::new(),
        left: MAX_SUMMARY - footer.len(),
    };
    let newest = |kind: EntryKind| entries.iter().rev().filter(move |e| e.kind == kind);
    let mut prompts = newest(EntryKind::Prompt);

    if let Some(p) = prompts.next() {
        b.push(&format!("Task: {}", one_line(&p.text, 640)));
    }
    let section = |b: &mut Budget, head: &str, lines: Vec<String>| {
        if lines.is_empty() || !b.push(head) {
            return;
        }
        for line in lines {
            if !b.push(&format!("- {line}")) {
                break;
            }
        }
    };
    section(
        &mut b,
        "Errors:",
        newest(EntryKind::Error)
            .take(4)
            .map(|e| one_line(&e.text, 240))
            .collect(),
    );
    let mut files: Vec<String> = Vec::new();
    for e in newest(EntryKind::Edit) {
        let f = one_line(&e.text, 160);
        if !files.contains(&f) {
            files.push(f);
        }
    }
    let mut edited = String::from("Edited:");
    for f in files.iter().take(24) {
        if edited.len() + f.len() + 2 > 480 {
            break;
        }
        edited.push(' ');
        edited.push_str(f);
        edited.push(',');
    }
    if !files.is_empty() {
        b.push(edited.trim_end_matches(','));
    }
    section(
        &mut b,
        "Commands:",
        newest(EntryKind::Command)
            .take(6)
            .map(|e| one_line(&e.text, 160))
            .collect(),
    );
    section(
        &mut b,
        "Earlier asks:",
        prompts.take(3).map(|e| one_line(&e.text, 160)).collect(),
    );
    b.out.push_str(&footer);
    b.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: EntryKind, text: &str) -> Entry {
        Entry {
            kind,
            text: text.into(),
            worktree: "w".into(),
            at_ms: 0,
        }
    }

    #[test]
    fn kinds_round_trip() {
        for k in [
            EntryKind::Prompt,
            EntryKind::Edit,
            EntryKind::Command,
            EntryKind::Error,
        ] {
            assert_eq!(EntryKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(EntryKind::parse("other"), None);
    }

    #[test]
    fn clip_respects_bytes_and_chars() {
        assert_eq!(clip("  short  ", 10), "short");
        assert_eq!(clip("abcd", 2), "ab");
        assert_eq!(clip("abcd", 3), "…");
        let c = clip(&"é".repeat(100), 21);
        assert!(c.len() <= 21 && c.ends_with('…'));
    }

    #[test]
    fn summary_leads_with_the_latest_ask_and_dedups_files() {
        let entries = vec![
            e(EntryKind::Prompt, "first ask"),
            e(EntryKind::Edit, "src/a.rs"),
            e(EntryKind::Command, "cargo test"),
            e(EntryKind::Error, "error[E0308]: mismatched types"),
            e(EntryKind::Edit, "src/b.rs"),
            e(EntryKind::Edit, "src/a.rs"),
            e(EntryKind::Prompt, "second\nask"),
        ];
        let s = summarize(&entries, 12345);
        assert!(s.starts_with("Task: second ask\n"), "{s}");
        assert!(s.contains("Edited: src/a.rs, src/b.rs\n"), "{s}");
        assert!(s.contains("- error[E0308]: mismatched types"));
        assert!(s.contains("- cargo test"));
        assert!(s.contains("Earlier asks:\n- first ask"));
        assert!(s.ends_with("Kept out of context: 12345 bytes"));
    }

    #[test]
    fn summary_never_exceeds_the_cap() {
        let mut entries = Vec::new();
        for i in 0..500 {
            entries.push(e(
                EntryKind::Prompt,
                &format!("ask {i} {}", "ä".repeat(900)),
            ));
            entries.push(e(
                EntryKind::Edit,
                &format!("src/{i}/{}.rs", "f".repeat(150)),
            ));
            entries.push(e(EntryKind::Command, &"cargo ".repeat(200)));
            entries.push(e(EntryKind::Error, &"panicked ".repeat(200)));
        }
        let s = summarize(&entries, u64::MAX);
        assert!(s.len() <= MAX_SUMMARY, "{}", s.len());
        assert!(s.starts_with("Task: ask 499"));
        assert!(s.ends_with(&format!("{} bytes", u64::MAX)));
        assert_eq!(summarize(&[], 0), "Kept out of context: 0 bytes");
    }
}
