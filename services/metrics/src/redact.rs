//! Takes credentials out of text and leaves the rest readable. `tools/agentic/redact.py` holds the
//! same rules: change both.

use std::sync::LazyLock;

use regex::{Captures, Regex};

pub(crate) const REDACTED: &str = "[redacted]";

const VALUE: &str =
    r#"(?:\\+"[^"]*"?|"(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.)*'?|\[[^\]]*\]?|[^\s&"':][^\s&"']*)"#;

const SEP: &str = r#"["'\\]*[ \t]*(?:=>|:=|=+|:|%3[DdN])[ \t]*(?:Some\()?"#;

const NAME: &str = r"(?:token|secret|passw(?:or)?d|passphrase|pass|pwd|credential|cookie|(?:api|access|private|secret|signing|encryption|service|master|auth|client|account|ssh|deploy|license|anon|role|webhook)[_-]?key)s?(?:_[a-z0-9_]*)?";

/// The 250 commonest letter pairs of an English word list and of this repo's file names, by first
/// letter, and the 15 commonest German ones they lack, from the words of macOS's translations.
const PAIRS: &str = "bcdefghiklmnprstuvwy aeilopruv aehiklortuy aeiloruxy abcdefghilmnoprstuvwx \
    aefilortu aeghilnorsu aeilnortuy abcdefglmnoprstvz - abeiotu \
    adeilotuy abdeilmopu acdefgiknostuz abcdfgiklmnoprstuvw aehilnoprstu lu \
    abcdegiklmnoprstuy acehiklmopqstu acefhilorstuyz abcdefgilmnprst aei \
    aeino - alps eu";

static COMMON: LazyLock<Vec<&[u8]>> =
    LazyLock::new(|| PAIRS.split(' ').map(str::as_bytes).collect());

/// Characters that show nothing and are not in Unicode's `Cf`, so the callers leave them.
static UNSEEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"[\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2065\u3164\ufe00-\ufe0f\uffa0\ufff0-\ufff8",
        r"\U000e0000-\U000e0fff]"
    ))
    .expect("an unseen character rule")
});

/// The suffixes of a pod whose name was cut to fit. Only a long name is cut.
static CUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([a-z0-9N-]{30,})-[bcdfghjklmnpqrstvwxz2456789N]{12,15}\b")
        .expect("a cut name rule")
});

/// Random parts of a name that is no key: a Longhorn instance manager, the hash of a web asset.
static KNOWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"k8s|(?:instance-manager-[0-9a-f]{32}",
        r"|[.-][A-Za-z0-9_-]{4,8}\.[a-z0-9]{2,5})\b"
    ))
    .expect("a known name rule")
});

/// The rules know only a space and a tab between a name and its value.
static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\S\n\r\t]").expect("a space rule"));

/// Group 1 is kept, the rest of a match is not. A log signature reads digits as `N` and long hex
/// as `<id>`, so no rule may ask for a digit.
static RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?s)()-----BEGIN [A-Z0-9 ]*PRIVATE KEY.*?(?:-----END [A-Z0-9 ]*-----|$)".to_string(),
        // The first `@` rule stops at a slash, the second lets a password hold one but not a port.
        r#"(://)[^\s/"']*@"#.to_string(),
        r#"(://)[^\s/:@"']+:[^\s/@"']*[^\s/@"'0-9][^\s/@"']*/[^\s@"']*@"#.to_string(),
        r#"((?:^|[\s"'=(]))[^\s:/@"'=(]+:[^\s/@"']+@(?:tcp\(|localhost|[A-Za-z0-9_-]+\.)"#
            .to_string(),
        format!(
            r#"(?i)(authorization{SEP}(?:\[?["'\\]+)?)(?:(?:basic|bearer|token|digest|negotiate|bot|apikey)[ \t]+[^\s"',\\]+|[^\s"',\\:][^\s"',\\]*(?:[ \t]+[^\s"',\\]{{8,}})?)"#
        ),
        format!(r"(?i)({NAME}{SEP}){VALUE}"),
        format!(r#"(?i)(\bauth(?:=|["'\\]+[ \t]*:[ \t]*)){VALUE}"#),
        r"(?i)(--[a-z-]*(?:token|secret|password|key)[ \t]+)[^\s-]\S*".to_string(),
        r#"(?i)([?&;](?:[a-z0-9_.-]*[_.-])?(?:key|sig|signature|credential|code|jwt|session|sid|otp|hash)=)[^\s&"']+"#
            .to_string(),
        r"(?i)(\bbearer[ \t]+)[a-z0-9._~+/=<>-]{6,}".to_string(),
        r"(\b(?:[Bb]asic|BASIC)[ \t]+)[A-Za-z0-9+/]*[A-Z0-9=][A-Za-z0-9+/=]{5,}".to_string(),
        r"()(?:eyJ|gl(?:pat|dt|rtr?|cbt|ptt|ft|imt|agent|oas|soat|ffct|wt)-|GR1348941|gh[opusr]_|github_pat_|[sr]k_(?:live|test)_|xox[a-z]-|dop_v1_|whsec_)(?:<id>|[A-Za-z0-9_.~+=-]){4,}"
            .to_string(),
        r"((?:^|[^A-Za-z0-9]))[sr]k-(?:<id>|[A-Za-z0-9_.~+=-]){8,}".to_string(),
        r"()(?:(?:npm_|hf_)[A-Za-z0-9]{20,}|pypi-[A-Za-z0-9_-]{20,}|(?:AKIA|ASIA)[A-Z0-9]{8,}|AIza[A-Za-z0-9_-]{10,})"
            .to_string(),
    ]
    .iter()
    .map(|rule| Regex::new(rule).expect("a redaction rule"))
    .collect()
});

/// A query parameter whatever its name, a path segment, and the line after a secret name. Group 1 is
/// kept, group 2 goes when a part of it is random. Go's JSON writes `&` as an escape.
static OPAQUE: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        r#"((?:[?&;#]|\\u(?:0026|N))(?:[^\s=&?;#/"'\\]+=)?)((?:<id>|[^\s&?;#"'()<>\\]){12,})"#
            .to_string(),
        r"(/)((?:<id>|[A-Za-z0-9_~+=.:%@-]){12,})".to_string(),
        format!(
            r#"(?i)({NAME}{SEP}(?:\[redacted\])?\r?\n[ \t]*(?:-[ \t]+)?["']?)([^\s"']{{12,}})"#
        ),
    ]
    .map(|rule| Regex::new(&rule).expect("an opaque value rule"))
});

/// Whether at least three pairs of neighbours, and three in ten, are rare in words. A digit beside
/// a letter counts as rare, a small letter before a capital is where a word starts.
fn unlike_words(run: &[u8]) -> bool {
    let masked = !run.iter().any(u8::is_ascii_digit);
    let at = |b: u8| if masked && b == b'N' { b'0' } else { b };
    let (mut pairs, mut odd) = (0, 0);
    for w in run.windows(2) {
        let (a, b) = (at(w[0]), at(w[1]));
        if !(a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric())
            || (a.is_ascii_lowercase() && b.is_ascii_uppercase())
        {
            continue;
        }
        pairs += 1;
        let rare = match (a.is_ascii_digit(), b.is_ascii_digit()) {
            (true, true) => false,
            (false, false) => !COMMON[usize::from(a.to_ascii_lowercase() - b'a')]
                .contains(&b.to_ascii_lowercase()),
            _ => true,
        };
        odd += usize::from(rare);
    }
    odd >= 3 && odd * 10 >= pairs * 3
}

/// Whether a run of letters and digits is a key rather than words or an id.
/// A plain hex run is an id: one as long as a commit hash or a digest, or shorter than a key, stays.
fn random(run: &str) -> bool {
    let masked: Vec<u8> = run
        .bytes()
        .map(|b| if b == b'N' { b'0' } else { b })
        .collect();
    let all = |test: fn(&u8) -> bool| masked.iter().all(test);
    if run.len() < 12 || all(u8::is_ascii_digit) {
        return false;
    }
    let letters = all(u8::is_ascii_alphabetic);
    if !letters
        && (all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            || all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F')))
    {
        return run.len() >= 20 && !matches!(run.len(), 40 | 64);
    }
    if run.len() >= 16 {
        return unlike_words(run.as_bytes());
    }
    let turns = masked
        .windows(2)
        .filter(|w| {
            w[0].is_ascii_digit() != w[1].is_ascii_digit()
                || (w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase())
        })
        .count();
    !letters && turns >= 5
}

/// Whether a run is random, or the parts between `-` and `_` are when read as one. That needs small
/// and capital letters, which no pod name or UUID mixes; a capital `N` may be a masked number.
fn random_parts(part: &str) -> bool {
    let bytes = part.as_bytes();
    let joined = part.len() >= 16
        && bytes.iter().any(u8::is_ascii_lowercase)
        && bytes.iter().any(|b| b.is_ascii_uppercase() && *b != b'N');
    (joined && unlike_words(bytes)) || part.split(['-', '_']).any(random)
}

/// Run it on the whole text: a credential cut short may no longer look like one.
pub(crate) fn redact(text: &str) -> String {
    let mut out = SPACE
        .replace_all(&UNSEEN.replace_all(text, ""), " ")
        .into_owned();
    for rule in RULES.iter() {
        out = rule
            .replace_all(&out, format!("${{1}}{REDACTED}"))
            .into_owned();
    }
    for rule in OPAQUE.iter() {
        out = rule
            .replace_all(&out, |c: &Captures| {
                if KNOWN
                    .replace_all(&CUT.replace_all(&c[2], "$1"), "")
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                    .any(random_parts)
                {
                    format!("{}{REDACTED}", &c[1])
                } else {
                    c[0].to_string()
                }
            })
            .into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made up, and built here so that no token-shaped text is committed.
    const KEY: &str = "q7RtX2mBv9KdLw4ZsHc8YpNf3GjUe6TaQb1WxCi5";

    /// Random keys with few turns: small letters and digits, and letters alone.
    const FEW_TURNS: [&str; 3] = [
        "abqmztkwpx48hvndyrtl93gmcezu57ws",
        "hvnd48yrtlgm7cez",
        "qRtXmBvKdLwZsHcYpMfGjUeT",
    ];

    fn gone(text: &str, secret: &str) {
        let out = redact(text);
        assert!(!out.contains(secret), "{secret} survived: {out}");
        assert!(out.contains(REDACTED), "{out}");
        assert_eq!(redact(&out), out, "a second pass changes nothing");
    }

    #[test]
    fn any_space_may_stand_between_a_name_and_its_value() {
        for name in [
            "password:",
            "DEPLOY_TOKEN=",
            "Authorization:",
            "bearer",
            "--token",
        ] {
            for space in ["\u{a0}", "\u{3000}"] {
                gone(&format!("refused {name}{space}{KEY}"), KEY);
            }
        }
    }

    #[test]
    fn a_key_in_a_url_path_goes_and_the_rest_stays() {
        assert_eq!(
            redact(&format!(
                "HTTP status client error (429 Too Many Requests) for url (https://shop.example/api/1/{KEY}/upload/42/download)"
            )),
            "HTTP status client error (429 Too Many Requests) for url (https://shop.example/api/1/[redacted]/upload/42/download)"
        );
        for key in [
            KEY.to_string(),
            format!("{}-{}_{}", &KEY[..14], &KEY[14..28], &KEY[28..]),
            KEY.to_lowercase(),
            KEY[..20].to_string(),
            "0a1b2c3d".repeat(4),
            format!("bot123456:{KEY}"),
        ] {
            gone(&format!("GET /api/{key}/me 500"), &key);
        }
        for key in FEW_TURNS {
            gone(&format!("GET /api/{key}/me 500"), key);
        }
    }

    #[test]
    fn a_random_query_value_goes_whatever_its_name() {
        let masked = Regex::new("[0-9]+").unwrap().replace_all(KEY, "N");
        for key in [KEY, &masked, &"0a1b2c3d".repeat(4)]
            .into_iter()
            .chain(FEW_TURNS)
        {
            for name in [
                "appid", "app_id", "k", "t", "ticket", "state", "hmac", "x[]",
            ] {
                assert_eq!(
                    redact(&format!(
                        "for url (https://h.example/a?{name}={key}&page=2)"
                    )),
                    format!("for url (https://h.example/a?{name}=[redacted]&page=2)")
                );
                gone(&format!("https://h.example/a?page=2&{name}={key}"), key);
            }
            gone(&format!("https://h.example/a?{key}"), key);
            gone(&format!("https://h.example/a?ids=1,{key}"), key);
            gone(&format!(r"https://h.example/a?p=2\u0026k={key}"), key);
        }
        gone(&format!("https://h.example/a?k=ab/cd+{KEY}%3D"), "ab/cd");
    }

    /// Made-up keys that need the letter pairs, or their parts read as one, to be told from words.
    const RARE: [&str; 6] = [
        "KDwqTRjxvbLZhgPq",
        "vTq-Zk3_xWd9-Rb7",
        "xK9-dQ2_vB7-mZ4_wT1-pL8_",
        "qzxkvjwpfhgtbdmc",
        "7qkzvx33wmbtrdhp",
        "QZVXKJWPHTBGMDCFRLSN",
    ];

    #[test]
    fn a_rare_form_of_a_key_in_a_url_goes() {
        for key in RARE {
            gone(&format!("GET https://h.example/api/{key}/me 500"), key);
            gone(&format!("https://h.example/a?v={key}&page=2"), key);
        }
    }

    #[test]
    fn a_short_key_behind_a_prefix_goes() {
        for key in ["7q8x9b5zkw4t", "7q8x9b5zkw4t2m", "7q8x9b5zkw4t2mc"] {
            for prefix in ["key-", "my-app-"] {
                gone(&format!("GET https://h.example/api/{prefix}{key}/me"), key);
                gone(&format!("https://h.example/a?v={prefix}{key}"), key);
            }
        }
    }

    #[test]
    fn a_random_value_on_the_line_after_its_name_goes() {
        for text in [
            format!("password:\n  {KEY}\nnext"),
            format!("api_key:\r\n\t- \"{KEY}\""),
            format!("client_secret: |\n  {KEY}"),
            format!("DEPLOY_TOKEN=\n{KEY}"),
        ] {
            gone(&text, KEY);
        }
        let words = "failed to read token:\nservices/metrics/src/redact.rs:12 gone";
        assert_eq!(redact(words), words);
    }

    #[test]
    fn an_unseen_character_splits_no_key() {
        for unseen in ['\u{34f}', '\u{fe0f}', '\u{e0100}', '\u{3164}', '\u{180b}'] {
            let split = format!("{}{unseen}{}", &KEY[..9], &KEY[9..]);
            assert_eq!(
                redact(&format!("https://h.example/a/{split}/b")),
                "https://h.example/a/[redacted]/b"
            );
            assert_eq!(redact(&format!("gl{unseen}pat-{KEY}")), REDACTED);
        }
    }

    /// The accepted limit: a commit hash and a digest look the same.
    #[test]
    fn a_hex_key_as_long_as_a_commit_or_a_digest_stays() {
        for times in [5, 8] {
            let text = format!("https://h.example/a/{}/b", "0a1b2c3d".repeat(times));
            assert_eq!(redact(&text), text);
        }
    }

    /// The accepted limit: nothing around it says that it is a credential.
    #[test]
    fn a_bare_random_string_stays() {
        for text in [
            KEY.to_string(),
            format!("refused {KEY}, retrying"),
            format!("trace_id={KEY}"),
        ] {
            assert_eq!(redact(&text), text);
        }
    }

    #[test]
    fn a_key_goes_from_a_signature_that_reads_digits_as_n() {
        let digits = Regex::new("[0-9]+").unwrap();
        let masked = digits.replace_all(KEY, "N");
        gone(
            &format!("for url (https://shop.example/api/N/{masked}/upload"),
            &masked,
        );
        let token = format!("{}{masked}", "glpat-");
        gone(&format!("clone with {token} failed"), &masked);
    }

    #[test]
    fn a_login_in_a_url_goes() {
        for url in [
            "postgres://app:hunter2@db.example:5432/app",
            "https://hunter2@h.example/a",
            "https://u:hunter2/x@h.example/a",
            "registry u:hunter2@h.example",
            "u:hunter2@tcp(db:3306)/app",
        ] {
            gone(url, "hunter2");
        }
        assert_eq!(
            redact("postgres://app:hunter2@db.example:5432/app"),
            "postgres://[redacted]db.example:5432/app"
        );
    }

    #[test]
    fn a_secret_query_parameter_goes_and_the_others_stay() {
        assert_eq!(
            redact("https://h.example/a?page=2&api_key=hunter2&sort=up"),
            "https://h.example/a?page=2&api_key=[redacted]&sort=up"
        );
        for name in [
            "key",
            "sig",
            "X-Amz-Signature",
            "access_token",
            "private_token",
            "code",
        ] {
            gone(&format!("https://h.example/a?{name}=hunter2"), "hunter2");
        }
        gone("https://h.example/#access_token=hunter2", "hunter2");
    }

    #[test]
    fn an_authorization_value_goes() {
        for text in [
            "Authorization: Bearer hunter2",
            "Authorization: Basic hunter2=",
            "Authorization: hunter2",
            "Authorization: Custom hunter2hunter2",
            r#"{"authorization":"Bearer hunter2"}"#,
            r#"{\"authorization\":\"Bearer hunter2\"}"#,
            r#""authorization": ["Bearer hunter2"]"#,
            "sent bearer hunter2",
            "sent Basic aHVudGVyMg==hunter2",
        ] {
            gone(text, "hunter2");
        }
    }

    #[test]
    fn a_value_with_a_secret_name_goes() {
        for text in [
            "DEPLOY_TOKEN=hunter2",
            "DEPLOY_TOKEN_2 = hunter2",
            "password: hunter2",
            "dbPassword=hunter2",
            "x-api-key: hunter2",
            "auth=hunter2",
            "run --token hunter2",
            "client_secret%3Dhunter2",
            r#"password: Some("hunter2")"#,
            r#""password": "a b \" hunter2""#,
            r#"{\"apiKey\":\"hunter2\"}"#,
            r#"tokens: ["a", "hunter2"]"#,
            "password='it is hunter2'",
        ] {
            gone(text, "hunter2");
        }
    }

    #[test]
    fn a_known_token_goes_wherever_it_stands() {
        for prefix in [
            "glpat-",
            "ghp_",
            "github_pat_",
            "sk-",
            "sk-ant-",
            "xoxb-",
            "npm_",
            "eyJ",
            "AIza",
        ] {
            gone(&format!("refused {prefix}{KEY}, retrying"), KEY);
        }
        let upper = KEY[..16].to_uppercase();
        gone(&format!("{}{upper} is not active", "AKIA"), &upper);
        let jwt = format!("{}{KEY}.{KEY}.{KEY}", "eyJ");
        assert_eq!(
            redact(&format!("bad jwt {jwt} here")),
            "bad jwt [redacted] here"
        );
        let pem = "PRIVATE KEY-----";
        gone(
            &format!("-----BEGIN RSA {pem}\nhunter2\n-----END RSA {pem}"),
            "hunter2",
        );
        gone(&format!("-----BEGIN {pem} hunter2"), "hunter2");
    }

    #[test]
    fn what_a_person_needs_to_find_the_bug_stays() {
        let hash = "0a1b2c3d4e".repeat(4);
        let digest = "0a1b2c3d".repeat(8);
        let uuid = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
        for text in [
            format!("collecting metrics for {}", &digest[..32]),
            format!("https://gitlab.com/kbve/workspace/-/commit/{hash}"),
            format!("pull registry.example/kbve/metrics:0.2.14@sha256:{digest} failed"),
            format!("pull https://registry.example/v2/kbve/blobs/sha256:{digest} failed"),
            format!("/var/lib/kubelet/pods/{uuid}/volumes/kubernetes.io~csi/pvc-{uuid}/mount"),
            "lstat /run/containerd/io.containerd.runtime.v2.task/k8s.io: gone".into(),
            "at https://kbve.com/_astro/GraphNeighborhood-C7f3xK9d.js:12:3456".into(),
            "pod /api/v1/namespaces/chuckrpg/pods/chuckrpg-6d5f7c9b8d-x2kqp".into(),
            "https://gitlab.com/kbve/workspace/-/pipelines/3237429322".into(),
            format!("/pods/instance-manager-{}/log", &digest[..32]),
            "/pods/clickhouse-operator-altinity-clickhouse-operator-656f98759tdx2s/log".into(),
            format!("/volumes/pvc-{uuid}-e-0/snapshots"),
            "https://ghcr.io/v2/k8snetworkplumbingwg/multus-cni/manifests/v4.3.2-thick".into(),
            "https://kbve.com/_astro/ClientRouter-x_Q3-zK9.js".into(),
            "https://h.example/KBVEQuestDBModule/GetCharacterByName?v=NetworkTimeSeriesPoint"
                .into(),
            "/hilfe/Aufnahmefunktion/Anrufsverzeichnis/Alkoholkonzentration".into(),
            "https://h.example/a?q=Netzwerkzugangsdaten-Benutzerkonto-Druckauftrag".into(),
            "2026-12-25T06:57:00.613814Z ERROR kbve::auth::token::store: gone".into(),
            "Unexpected token '<', \"<!DOCTYPE \"... is not valid JSON".into(),
            "failed to delete task-runner-2 on disk-12345678".into(),
            "password authentication failed for user \"app\"".into(),
            "https://h.example:8080/@scope/pkg".into(),
            format!("https://h.example/a?id={uuid}&commit={hash}&digest=sha256:{digest}"),
            "https://h.example/a?start=2026-12-25T06:57:00.613814Z&at=20261225T065700Z".into(),
            "https://h.example/a?redirect=https://kbve.com/arcade/leaderboard&sort=created_at"
                .into(),
            "POST /api/Users/GetPlayerSession?view=MovementComponent".into(),
        ] {
            assert_eq!(redact(&text), text);
        }
    }
}
