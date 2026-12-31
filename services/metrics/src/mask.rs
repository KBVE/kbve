//! Text from outside reaches an issue or a log line whole, or not at all when any of it looks
//! like a credential.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::triage::SAMPLE_MAX;

pub(crate) const WITHHELD: &str = "withheld, as it may contain a credential";

static RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)-----BEGIN|BEGIN[A-Z0-9 ]*PRIVATE ?KEY",
        // A login, in a URL or without a scheme.
        r":.*@",
        r"://.*[?#].",
        r"\?.*=",
        r"(?i)(?:bearer|basic)\s*[a-z0-9._~+/=-]{6,}",
        r#"(?i)(?:token|secret|passw(?:or)?d|passphrase|pass|pwd|auth(?:orization)?|credential|[_-]key|apikey|accesskey|privatekey)s?(?:_[a-z0-9_]*)?["']*\s*[=:]"#,
        r"(?:gl(?:pat|dt|rtr?|cbt|ptt|ft|imt|agent|oas|soat|ffct|wt)-|GR1348941|gh[opusr]_|github_pat_|[sr]k_live_|xox[a-z]-|npm_|pypi-|dop_v1_|hf_|AKIA|ASIA|AIza|eyJ)[A-Za-z0-9_.~+/=-]{4,}",
        // `task-` and `disk_` end like these, so a letter before one needs a digit soon after.
        r"(?:^|[^A-Za-z])[sr]k[_-][A-Za-z0-9_-]{6,}|sk-[A-Za-z]{0,8}[0-9][A-Za-z0-9]{4,}",
        r"(?i)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
    ]
    .map(|rule| Regex::new(rule).expect("a credential rule"))
    .into()
});

/// An escape as JSON writes it, however often it was escaped again.
static ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\+(?:u([0-9a-fA-F]{4})|[nrtbf])?").expect("an escape rule"));

static RUNS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9_+/=-]{20,}").expect("a run rule"));
static HEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[0-9a-f]{20,}").expect("a hex rule"));

fn unescape(text: &str) -> String {
    ESCAPE
        .replace_all(text, |c: &Captures| {
            c.get(1)
                .and_then(|hex| u32::from_str_radix(hex.as_str(), 16).ok())
                .and_then(char::from_u32)
                .map_or_else(|| "\n".to_string(), String::from)
        })
        .into_owned()
}

/// One line of printable ASCII: anything else could hide a credential from the rules.
fn flat(text: &str, spaces: bool) -> String {
    text.chars()
        .filter_map(|c| match c {
            '`' | '\\' => None,
            c if c.is_ascii_graphic() => Some(c),
            c if spaces && c.is_whitespace() => Some(' '),
            _ => None,
        })
        .collect()
}

fn lettered_number(run: &str) -> bool {
    run.bytes().any(|b| b.is_ascii_digit()) && run.bytes().any(|b| b.is_ascii_alphabetic())
}

/// Random text changes between digits, small and capital letters about every second character;
/// words run together do not. A capital that starts a word is no change.
fn restless(run: &str) -> bool {
    let turns: Vec<bool> = run
        .as_bytes()
        .windows(2)
        .map(|w| {
            let [a, b] = [w[0], w[1]];
            a.is_ascii_alphanumeric()
                && b.is_ascii_alphanumeric()
                && (a.is_ascii_digit() != b.is_ascii_digit()
                    || (a.is_ascii_lowercase() && b.is_ascii_uppercase()))
        })
        .collect();
    turns
        .windows(19)
        .any(|w| w.iter().filter(|turn| **turn).count() >= 5)
}

fn suspicious(text: &str) -> bool {
    let decoded = unescape(text);
    let whole_word = |run: &str| !run.contains(['-', '/', '_']) && lettered_number(run);
    let views = [text, decoded.as_str()];
    views.iter().any(|t| {
        let (spaced, joined) = (flat(t, true), flat(t, false));
        RUNS.find_iter(&spaced).any(|run| whole_word(run.as_str()))
            || RUNS.find_iter(&joined).any(|run| restless(run.as_str()))
            || HEX
                .find_iter(&joined)
                .any(|run| lettered_number(run.as_str()))
            || RULES
                .iter()
                .any(|rule| rule.is_match(&spaced) || rule.is_match(&joined))
    })
}

/// `text` shortened for an issue or a log line, or [`WITHHELD`].
pub(crate) fn shown(text: &str) -> String {
    if suspicious(text) {
        return WITHHELD.to_string();
    }
    text.chars()
        .filter(|c| *c != '`' && (matches!(c, '\n' | '\t') || !c.is_control()))
        .take(SAMPLE_MAX)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Built here, so that no token-shaped text is committed.
    fn secret() -> String {
        "x1Y".repeat(8)
    }

    fn all_withheld(texts: &[String]) {
        let shown: Vec<&String> = texts.iter().filter(|t| shown(t) != WITHHELD).collect();
        assert!(shown.is_empty(), "a credential survived: {shown:#?}");
    }

    #[test]
    fn a_text_with_any_shape_of_credential_is_withheld() {
        let s = secret();
        let hex = "0a".repeat(20);
        let short = "hunter2";
        all_withheld(&[
            format!("https://u:{s}@h.example/a.yml"),
            format!("https://u:{short}/@x@h.example/a.yml"),
            format!("https://{short}@h.example/a.yml"),
            format!("https://h.example/a.yml?t={short}&b=1"),
            format!("https://h.example/a.yml#{short}"),
            format!("/a.yml?t={short}"),
            format!("registry u:{short}@h.example"),
            format!("DEPLOY_TOKEN={short}"),
            format!("DEPLOY_TOKEN_2 = {short}"),
            format!("\"password\": \"{short} {short}\""),
            format!("Authorization: Bearer {short}"),
            format!("sent bearer {short}"),
            format!("{}{short}", "glpat-"),
            format!("{}{short}", "ghp_"),
            format!("a key {}{short}", "sk-"),
            format!("gl`pat-{short}"),
            format!("trigger {hex} refused"),
            format!("key {s}/{s}+{s}="),
            format!("-----BEGIN PRIVATE KEY-----\n{short}\n-----END PRIVATE KEY-----"),
        ]);
    }

    #[test]
    fn a_credential_split_over_lines_is_withheld() {
        let (gl, url) = ("glpat-", "https://");
        let s = secret();
        all_withheld(&[
            format!("{gl}AbCd1234Ef\nGh5678IjKl"),
            format!("{gl}AbCd1234Ef\n    Gh5678IjKl"),
            format!("{gl}AbCd1234Ef\r\nGh5678IjKl"),
            format!("gl\n{}AbCd1234EfGh5678IjKl", "pat-"),
            format!("{url}bot:hun\nter2@h.io/a.yml"),
            format!("{url}h.io/a?private_token=hunt\ner2xyz"),
            format!("{url}h.io/a?private_token=\nhunter2xyz"),
            format!("DEPLOY_TOKEN={}\\\n  er2xyz", "hunt"),
            "DEPLOY_TO\nKEN=hunter2".to_string(),
            format!("{}\n  {}", &s[..11], &s[11..]),
            format!("{}\n{}", "0a".repeat(9), "0a".repeat(9)),
        ]);
    }

    #[test]
    fn a_credential_split_by_an_invisible_or_escaped_character_is_withheld() {
        let rest = "pat-AbCd1234EfGh5678IjKl";
        for gap in [
            "\u{200b}", "\u{ad}", "\u{feff}", "\u{2060}", "\u{a0}", "\u{2028}", "\0", "\u{1b}",
            "\\n", "\\\\n", "\\u200b", "\\",
        ] {
            all_withheld(&[format!("gl{gap}{rest}")]);
        }
        all_withheld(&[format!("\\u0067l{rest}"), "DEPLOY\\token=hunter2".into()]);
    }

    #[test]
    fn a_glued_prefix_and_a_pgp_block_are_withheld() {
        let pgp = "PGP PRIVATE KEY BLOCK-----";
        all_withheld(&[
            format!("x_{}AbCd1234EfGh5678IjKl", "glpat-"),
            format!("x{}AbCd1234EfGh5678IjKl", "glpat-"),
            format!("-----BEGIN {pgp}\nhunter2\n-----END {pgp}"),
            format!("-----BEGIN {pgp}"),
        ]);
    }

    #[test]
    fn gitlabs_ordinary_reasons_are_untouched() {
        for text in [
            "backup-windows: unknown keys in extends (.gmktec-rust)",
            "jobs:rareicon-world-test-windows-2 config contains unknown keys: tagz",
            "Project kbve/workspace reference main does not exist!",
            "Local file services/firecracker/ctl2/some-long-name/ci.yml does not exist!",
            "https://gitlab.com/kbve/workspace/-/pipelines/3237429322",
            "backup-windows: unknown keys in extends (.gmktec-rust)\n\
             jobs:task-runner-2 config contains unknown keys: tagz\n\
             chuckrpg-game-e2e job: undefined need: rareicon_world_test_2\n\
             Local file apps/kbve/web/ci.yml does not exist!",
            r#"{"message":"404 Project Not Found"}"#,
            r#"[{"message":"Variable $id of type CiPipelineID! was provided invalid value","locations":[{"line":1,"column":25}]}]"#,
            "30 6 * * *",
            "Eastern Time (US & Canada)",
            "windmill watch, daily",
            WITHHELD,
        ] {
            assert_eq!(shown(text), text);
        }
        assert_eq!(
            shown("backup-windows: unknown keys in `extends` (.gmktec-rust)"),
            "backup-windows: unknown keys in extends (.gmktec-rust)"
        );
    }

    #[test]
    fn a_long_text_is_shortened_after_the_check() {
        let long = "no such job. ".repeat(1000);
        assert_eq!(shown(&long).chars().count(), SAMPLE_MAX);
        all_withheld(&[format!("{long}DEPLOY_TOKEN=hunter2")]);
    }
}
