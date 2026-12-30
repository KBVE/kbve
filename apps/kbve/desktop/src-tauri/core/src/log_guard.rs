//! No log or print call from microphone to answer may take words or audio, only their size.
//! It goes by variable name, so text hidden in an error or behind a new name passes.

use std::path::{Path, PathBuf};

const CALLS: &[&str] = &[
    "trace", "debug", "info", "warn", "error", "println", "eprintln", "print", "eprint", "dbg",
];

/// What this code calls words, or the messages and raw lines that carry them.
const WORDS: &[&str] = &[
    "text",
    "user_text",
    "transcription",
    "transcript",
    "final_text",
    "converted_text",
    "final_result",
    "corrected_result",
    "result",
    "response",
    "final_response",
    "cleaned",
    "reply",
    "answered",
    "said",
    "heard",
    "messages",
    "history",
    "memories",
    "memory_context",
    "content",
    "prompt",
    "system_prompt",
    "query",
    "line",
    "trimmed",
    "stale",
    "json",
    "body",
    "detail",
    "request",
    "audio",
    "audio_base64",
    "tts_base64",
    "samples",
    "stdout",
    "stderr",
];

/// What may be told of them.
const SAFE: &[&str] = &[".len()", ".is_empty()", ".chars().count()", ".user_id"];

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The end of the string literal that starts at `from`.
fn string_end(src: &[char], from: usize) -> usize {
    let mut i = from + 1;
    while i < src.len() && src[i] != '"' {
        i += if src[i] == '\\' { 2 } else { 1 };
    }
    i
}

/// The arguments of every log or print call, with the line each is on.
fn calls(src: &str, helper: bool) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (n, _) in src.match_indices("!(") {
        let name = src[..n].rsplit(|c| !is_name(c)).next().unwrap_or_default();
        let line_start = src[..n].rfind('\n').map_or(0, |at| at + 1);
        // A helper's stdout is the pipe to the app, not a log.
        let piped = helper && name == "println";
        if !CALLS.contains(&name) || piped || src[line_start..n].trim_start().starts_with("//") {
            continue;
        }
        let rest: Vec<char> = src[n + 2..].chars().collect();
        let (mut depth, mut i) = (1, 0);
        while i < rest.len() {
            match rest[i] {
                '"' => i = string_end(&rest, i),
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            i += 1;
        }
        let line = src[..n].matches('\n').count() + 1;
        found.push((line, rest[..i.min(rest.len())].iter().collect()));
    }
    found
}

/// The names a call prints: its arguments, and the `{name}` captures in its format string.
fn printed(args: &str) -> Vec<String> {
    let chars: Vec<char> = args.chars().collect();
    let (mut code, mut names, mut i) = (String::new(), Vec::new(), 0);
    while i < chars.len() {
        if chars[i] == '"' {
            let end = string_end(&chars, i).min(chars.len());
            let literal: String = chars[i + 1..end].iter().collect();
            for part in literal.replace("{{", "").split('{').skip(1) {
                names.push(part.chars().take_while(|c| is_name(*c)).collect());
            }
            code.push(' ');
            i = end + 1;
        } else {
            code.push(chars[i]);
            i += 1;
        }
    }
    let mut code: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    code = code.replace(" .", ".");
    let mut at = 0;
    while at < code.len() {
        let rest = &code[at..];
        let len = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        if len == 0 {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if !SAFE.iter().any(|s| rest[len..].starts_with(s)) {
            names.push(rest[..len].to_string());
        }
        at += len;
    }
    names
}

fn leaks(src: &str, helper: bool) -> Vec<(usize, String)> {
    calls(src, helper)
        .into_iter()
        .flat_map(|(line, args)| printed(&args).into_iter().map(move |n| (line, n)))
        .filter(|(_, name)| WORDS.contains(&name.as_str()))
        .collect()
}

fn sources(dir: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != "devops" {
                sources(&path, into);
            }
        } else if path.extension().is_some_and(|e| e == "rs") && name != "log_guard.rs" {
            into.push(path);
        }
    }
}

#[test]
fn no_log_call_takes_words_or_audio() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![
        root.join("handy/src/devops/voice.rs"),
        root.join("handy/src/voice_commands.rs"),
    ];
    sources(&root.join("src"), &mut files);
    sources(&root.join("core/src"), &mut files);
    sources(&root.join("sidecars"), &mut files);
    for must in [
        "src/discord_conversation.rs",
        "core/src/discord.rs",
        "src/managers/transcription.rs",
        "sidecars/llm-sidecar/src/main.rs",
    ] {
        assert!(files.contains(&root.join(must)), "{must} is not checked");
    }
    let found: Vec<String> = files
        .iter()
        .flat_map(|f| {
            let src = std::fs::read_to_string(f).unwrap();
            leaks(&src, f.starts_with(root.join("sidecars")))
                .into_iter()
                .map(|(line, name)| format!("{}:{line} logs `{name}`", f.display()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        found.is_empty(),
        "log a length or a kind:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_guard_sees_words_however_they_are_passed() {
    for bad in [
        r#"info!("Transcribed: {}", text);"#,
        r#"info!("Transcribed: {text}");"#,
        r#"log::debug!("Messages being sent: {:?}", messages);"#,
        "warn!(\n    \"bad ({}): {}\",\n    e,\n    line.trim()\n);",
        r#"info!("for {}: {}", id, &result.text);"#,
        r#"debug!("{:?} {}", text.len(), text);"#,
        r#"println!("{}", response);"#,
    ] {
        assert!(!leaks(bad, false).is_empty(), "{bad}");
    }
    for fine in [
        r#"info!("Transcribed {} bytes", text.len());"#,
        "info!(\n    \"{} chars\",\n    text\n        .chars()\n        .count()\n);",
        r#"debug!("the text (of a reply) for {}", user_id);"#,
        r#"// debug!("{}", text);"#,
        r#"warn!("not spoken: {e}"); speak(text);"#,
    ] {
        assert!(leaks(fine, false).is_empty(), "{fine}");
    }
}
