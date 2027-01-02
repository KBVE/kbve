use std::borrow::Cow;
use std::sync::LazyLock;
use std::time::Duration;

use jedi::entity::pipe_clickhouse::logs::{ERROR_SIGNATURE, SIGNATURE_ERROR};
use jedi::state::sidecar::ClickHouseConfig;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::backups;
use crate::config::{Config, LogsMode, PublicConfig, PublicMode, TriageConfig};
use crate::joblog::{ANSI, Tail};
use crate::mask::shown;
use crate::public;
use crate::redact::redact;
use crate::rest::groups::{QUERY_TIMEOUT, groups_window_sql, valid_fingerprint, window_predicate};
use crate::schedules::{self, FailedJob, Failure, JobLog, Latest, Outcome};

const TITLE_MAX: usize = 200;
pub(crate) const SAMPLE_MAX: usize = 2000;
/// The read API's ceiling. The builder orders by recency, so a smaller limit
/// would let a busy window push an older, high-session group out of view.
const GROUPS_LIMIT: u32 = 1000;
/// Where [`ERROR_SIGNATURE`] cuts a message and its error.
const SIGNATURE_MESSAGE_MAX: usize = 200;
const SIGNATURE_ERROR_MAX: usize = 400;
/// The last path segment, value or word, or a URL's host with a login that may stand before it.
static CUT_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:://[^\s/]*|[^\s/"'(=]*)$"#).expect("a cut word rule"));
static UNSEEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[`\p{Cf}]").expect("an unseen character rule"));
const GITLAB_TIMEOUT: Duration = Duration::from_secs(30);
const LIMIT_TRIES: usize = 3;
const LIMIT_WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub project: String,
    pub fingerprint: String,
    pub error_type: String,
    pub message: String,
    pub events: u64,
    pub sessions: u64,
    pub first_seen: String,
    pub last_seen: String,
    /// A pod-log error group: `project` is the namespace, `error_type` the service,
    /// `message` the masked signature and `sample` one real line.
    pub pod_log: bool,
    pub sample: String,
}

#[derive(Deserialize)]
struct GroupRow {
    project: String,
    fingerprint: String,
    #[serde(default)]
    error_type: String,
    #[serde(default)]
    sample_message: String,
    events: String,
    sessions: String,
    first_seen: String,
    last_seen: String,
}

impl Group {
    /// `project` is whatever a client posted, and it lands in a title, an HTML
    /// comment and a search query. Real projects are slugs; anything else is
    /// skipped rather than escaped three different ways.
    fn from_row(row: Value) -> Option<Self> {
        let r: GroupRow = serde_json::from_value(row).ok()?;
        if !safe_project(&r.project) || !valid_fingerprint(&r.fingerprint) {
            return None;
        }
        Some(Self {
            project: r.project,
            fingerprint: r.fingerprint,
            error_type: r.error_type,
            message: r.sample_message,
            events: r.events.parse().ok()?,
            sessions: r.sessions.parse().ok()?,
            first_seen: r.first_seen,
            last_seen: r.last_seen,
            pod_log: false,
            sample: String::new(),
        })
    }

    fn from_log_row(row: Value) -> Option<Self> {
        let r: LogGroupRow = serde_json::from_value(row).ok()?;
        if !safe_project(&r.pod_namespace) || r.signature.trim().is_empty() {
            return None;
        }
        let lines = number(&r.cnt)?;
        let days = number(&r.days)?;
        Some(Self {
            fingerprint: signature_fingerprint(&r.pod_namespace, &r.signature),
            project: r.pod_namespace,
            error_type: r.service,
            message: r.signature,
            events: lines,
            sessions: days,
            first_seen: r.first_seen,
            last_seen: r.last_seen,
            pod_log: true,
            sample: r.sample,
        })
    }

    /// How much of it there was, in the words its source counts in.
    fn volume(&self) -> String {
        if self.pod_log {
            format!(
                "{} log lines, seen on {} of the last {LOG_LOOKBACK_DAYS} days",
                self.events, self.sessions
            )
        } else {
            format!("{} events from {} sessions", self.events, self.sessions)
        }
    }

    /// The message to show. The query cuts a signature before anything is redacted, and a
    /// credential cut short is not recognised, so a cut part loses its last word.
    pub(crate) fn message(&self) -> Cow<'_, str> {
        if !self.pod_log {
            return Cow::Borrowed(&self.message);
        }
        let whole = |part: &str, max: usize| {
            if part.len() < max {
                part.to_string()
            } else {
                CUT_WORD.replace(part, "…").into_owned()
            }
        };
        Cow::Owned(match self.message.split_once(SIGNATURE_ERROR) {
            Some((message, error)) => format!(
                "{}{SIGNATURE_ERROR}{}",
                whole(message, SIGNATURE_MESSAGE_MAX),
                whole(error, SIGNATURE_ERROR_MAX)
            ),
            None => whole(&self.message, SIGNATURE_MESSAGE_MAX),
        })
    }

    pub(crate) fn key(&self) -> String {
        format!("{}/{}", self.project, self.fingerprint)
    }
}

#[derive(Deserialize)]
struct LogGroupRow {
    pod_namespace: String,
    #[serde(default)]
    service: String,
    signature: String,
    cnt: Value,
    days: Value,
    first_seen: String,
    last_seen: String,
    #[serde(default)]
    sample: String,
}

/// FNV-1a over namespace and signature: stable across runs and releases, unlike `DefaultHasher`.
pub(crate) fn signature_fingerprint(namespace: &str, signature: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in namespace.bytes().chain([0]).chain(signature.bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// ClickHouse sends UInt64 as a JSON string.
pub(crate) fn number(v: &Value) -> Option<u64> {
    match v {
        Value::String(s) => s.parse().ok(),
        v => v.as_u64(),
    }
}

/// Traced upstream bugs, each counted into its open tracking issue instead of a new one.
const LOG_SKIPS: &str = include_str!("triage_log_skips.txt");

/// The skip list's error column for a line that carries none.
const NO_ERROR: &str = "-";

struct Skip {
    namespace: &'static str,
    message: &'static str,
    error: &'static str,
    issue: Option<u64>,
}

impl Skip {
    /// The error must match whole: a cause nobody traced is filed, whatever line carries it.
    fn covers(&self, namespace: &str, message: &str, error: &str) -> bool {
        (self.namespace == "*" || self.namespace == namespace)
            && (self.message == "*" || message.contains(self.message))
            && self.error == error
    }
}

fn skip_entries() -> Vec<Skip> {
    LOG_SKIPS
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let mut cols = l.split('\t');
            Some(Skip {
                namespace: cols.next()?.trim(),
                message: cols.next()?.trim(),
                error: cols.next()?.trim(),
                issue: cols
                    .next()
                    .and_then(|c| c.trim().trim_start_matches('#').parse().ok()),
            })
        })
        .collect()
}

/// The tracking issue a group is counted into, when it is a traced upstream bug.
fn tracked_by(g: &Group) -> Option<u64> {
    let (message, error) = g
        .message
        .split_once(SIGNATURE_ERROR)
        .unwrap_or((&g.message, NO_ERROR));
    skip_entries()
        .into_iter()
        .find(|s| s.covers(&g.project, message, error))
        .and_then(|s| s.issue)
}

/// Days of logs read to tell a recurring error from a one-off.
const LOG_LOOKBACK_DAYS: u32 = 7;

/// One real line, with the error a `talos`, `cnpg-system` or `argocd` line keeps apart from its
/// message. A Longhorn CSI line already ends with its own.
const LOG_SAMPLE: &str = "concat(message, if(multiIf(pod_namespace IN ('talos', 'cnpg-system'), JSONExtractString(metadata, 'error'), pod_namespace = 'argocd', JSONExtractString(metadata, 'grpc.error'), '') != '', concat(' | error: ', multiIf(pod_namespace IN ('talos', 'cnpg-system'), JSONExtractString(metadata, 'error'), pod_namespace = 'argocd', JSONExtractString(metadata, 'grpc.error'), '')), ''))";

/// An Envoy GET the client reset within a second, before any reply: a cancelled load, not ours.
/// A slow reset, another method or an upstream flag keeps its own signature.
const INSTANT_CLIENT_RESET: &str = "^GET [^ ]+ 0 DR [^ ]+ [^ ]+ [^ ]+ [0-9]{1,3}ms$";

/// The signature every instant client reset shares, so their count lands in one tracking issue.
const INSTANT_CLIENT_RESET_SIGNATURE: &str = "envoy: a GET the client reset before any reply";

/// Every error signature seen in the window, with the days it appeared on over the lookback.
fn log_groups_sql(since_hours: u32) -> String {
    format!(
        "WITH timestamp > now() - INTERVAL {since_hours} HOUR AS recent \
         SELECT pod_namespace, anyIf(service, recent) AS service, \
         if(match(message, '{INSTANT_CLIENT_RESET}'), '{INSTANT_CLIENT_RESET_SIGNATURE}', {ERROR_SIGNATURE}) AS signature, \
         countIf(recent) AS cnt, uniqExact(toDate(timestamp)) AS days, \
         min(timestamp) AS first_seen, maxIf(timestamp, recent) AS last_seen, \
         anyIf({LOG_SAMPLE}, recent) AS sample \
         FROM logs_distributed \
         WHERE level = 'error' AND timestamp > now() - INTERVAL {LOG_LOOKBACK_DAYS} DAY \
         GROUP BY pod_namespace, signature HAVING cnt > 0 ORDER BY cnt DESC LIMIT 10000"
    )
}

pub(crate) fn safe_project(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 64
        && p.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Highest sessions first, so `max_new` spends its budget on what reaches the
/// most people rather than on whatever happened to be seen last.
fn select(groups: Vec<Group>, min_events: u64, min_sessions: u64) -> Vec<Group> {
    let mut keep: Vec<Group> = groups
        .into_iter()
        .filter(|g| g.events >= min_events || g.sessions >= min_sessions)
        .collect();
    keep.sort_by(|a, b| b.sessions.cmp(&a.sessions).then(b.events.cmp(&a.events)));
    keep
}

fn fingerprint_marker(key: &str) -> String {
    format!("<!-- metrics-fingerprint: {key} -->")
}

fn count_marker(events: u64) -> String {
    format!("<!-- metrics-count: {events} -->")
}

/// Only the lines above the first fence are ours. The sample below it is user
/// agent text, and a sample carrying a forged marker would otherwise let one
/// fingerprint claim another's issue or reset its count.
pub(crate) fn header(body: &str) -> impl Iterator<Item = &str> {
    body.lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with("```"))
}

fn has_marker(body: &str, marker: &str) -> bool {
    header(body).any(|l| l == marker)
}

fn parse_count(body: &str) -> Option<u64> {
    header(body).find_map(|l| {
        l.strip_prefix("<!-- metrics-count: ")?
            .strip_suffix(" -->")?
            .parse()
            .ok()
    })
}

fn latest_count(notes_newest_first: &[String], description: &str) -> Option<u64> {
    notes_newest_first
        .iter()
        .find_map(|n| parse_count(n))
        .or_else(|| parse_count(description))
}

/// Search matches words, not the marker line, so a hit is only a candidate.
fn find_marked(issues: Vec<Issue>, marker: &str) -> Option<Issue> {
    issues.into_iter().find(|i| {
        i.description
            .as_deref()
            .is_some_and(|d| has_marker(d, marker))
    })
}

fn should_note(events: u64, last_count: Option<u64>) -> bool {
    last_count.is_none_or(|n| events >= n.saturating_mul(2))
}

/// Unparseable on either side means no reopen: reopening on a guess is the
/// noisier mistake, and the next run asks again.
pub(crate) fn should_reopen(last_seen: &str, closed_at: Option<&str>) -> bool {
    match (instant(last_seen), closed_at.and_then(instant)) {
        (Some(seen), Some(closed)) => seen > closed,
        _ => false,
    }
}

/// Millisecond key for ClickHouse's `2026-10-31 12:00:00.123` (the column is
/// UTC) and GitLab's `2026-10-31T12:00:00.123Z`, without a date crate. Any
/// offset other than UTC is refused rather than compared wrongly.
pub(crate) fn instant(ts: &str) -> Option<u64> {
    let ts = ts.trim();
    let b = ts.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let shape = b[..19].iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        10 => *c == b'T' || *c == b' ',
        13 | 16 => *c == b':',
        _ => c.is_ascii_digit(),
    });
    if !shape {
        return None;
    }
    let stamp: u64 = b[..19]
        .iter()
        .filter(|c| c.is_ascii_digit())
        .fold(0, |acc, c| acc * 10 + u64::from(c - b'0'));
    let mut rest = &ts[19..];
    let mut millis = 0u64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        let kept = digits.min(3);
        for c in frac.bytes().take(kept) {
            millis = millis * 10 + u64::from(c - b'0');
        }
        for _ in kept..3 {
            millis *= 10;
        }
        rest = &frac[digits..];
    }
    if !matches!(rest, "" | "Z" | "+00:00") {
        return None;
    }
    Some(stamp * 1000 + millis)
}

/// Without what could hide a credential from [`redact`]: colours, backticks, unseen characters.
fn plain(s: &str) -> String {
    UNSEEN
        .replace_all(&ANSI.replace_all(s, ""), "")
        .into_owned()
}

/// For the fenced block only: no credential, no backtick to close the fence, no control
/// character to play games with the renderer, and a length a person can read.
pub(crate) fn sanitize_sample(s: &str) -> String {
    let kept: String = plain(s)
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .collect();
    redact(&kept).chars().take(SAMPLE_MAX).collect()
}

/// Text from outside on one line, without its credentials.
pub(crate) fn one_line(s: &str) -> String {
    let kept: String = plain(s)
        .chars()
        .filter(|c| matches!(c, '\n' | '\r' | '\t') || !c.is_control())
        .collect();
    redact(&kept.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn title(g: &Group) -> String {
    let error_type = if g.error_type.trim().is_empty() {
        "Error"
    } else {
        g.error_type.as_str()
    };
    // A title renders as markdown: `@name` in a client message would ping a
    // real user, so the zero-width space breaks the mention.
    let full = one_line(&format!("[{}] {}: {}", g.project, error_type, g.message()))
        .replace('@', "@\u{200b}");
    if full.chars().count() <= TITLE_MAX {
        return full;
    }
    let mut capped: String = full.chars().take(TITLE_MAX - 1).collect();
    capped.push('…');
    capped
}

/// A pod log carries its namespace, and `chuckrpg` holds both the site and the `psx` zone.
/// The daily `labels-issues` job wants this area on any title with either word.
fn is_chuckrpg(project: &str) -> bool {
    project.split(['-', '_', '.']).any(|word| {
        ["chuckrpg", "psx"]
            .iter()
            .any(|game| word.eq_ignore_ascii_case(game))
    })
}

fn area_label(g: &Group) -> &'static str {
    let project = g.project.as_str();
    if is_chuckrpg(project) {
        "area::chuckrpg"
    } else if g.pod_log {
        "area::kube"
    } else if project.starts_with("rareicon") {
        "area::rareicon"
    } else if project.starts_with("rentearth") {
        "area::rentearth"
    } else {
        "area::apps"
    }
}

fn description(g: &Group, since_hours: u32) -> String {
    if g.pod_log {
        return log_description(g, since_hours);
    }
    let sample = sanitize_sample(&format!("{}: {}", g.error_type, g.message));
    format!(
        "{}\n{}\n\n\
         - **Project:** `{}`\n\
         - **Fingerprint:** `{}`\n\
         - **Events (last {since_hours}h):** {}\n\
         - **Sessions (last {since_hours}h):** {}\n\
         - **First seen:** {}\n\
         - **Last seen:** {}\n\
         - **Events:** `GET /api/v1/events?fingerprint={}`\n\n\
         Sample message:\n\n```text\n{}\n```\n",
        fingerprint_marker(&g.key()),
        count_marker(g.events),
        g.project,
        g.fingerprint,
        g.events,
        g.sessions,
        one_line(&g.first_seen),
        one_line(&g.last_seen),
        g.fingerprint,
        sample,
    )
}

fn log_description(g: &Group, since_hours: u32) -> String {
    let sample = if g.sample.trim().is_empty() {
        g.message()
    } else {
        Cow::Borrowed(g.sample.as_str())
    };
    format!(
        "{}\n{}\n\n\
         - **Namespace:** `{}`\n\
         - **Service:** `{}`\n\
         - **Signature:** `{}`\n\
         - **Error lines (last {since_hours}h):** {}\n\
         - **Days seen (last {LOG_LOOKBACK_DAYS}):** {}\n\
         - **First seen:** {}\n\
         - **Last seen:** {}\n\
         - **Logs:** https://kbve.com/dashboard/clickhouse/\n\n\
         Find what produces this line and fix that; filtering or silencing the log is not a fix. \
         A known upstream bug goes in `services/metrics/src/triage_log_skips.txt` with its issue link.\n\n\
         Sample line:\n\n```text\n{}\n```\n",
        fingerprint_marker(&g.key()),
        count_marker(g.events),
        g.project,
        one_line(&g.error_type),
        one_line(&g.message()),
        g.events,
        g.sessions,
        one_line(&g.first_seen),
        one_line(&g.last_seen),
        sanitize_sample(&sample),
    )
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Issue {
    pub iid: u64,
    pub state: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub closed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    Create {
        key: String,
        title: String,
        description: String,
        labels: String,
    },
    Note {
        iid: u64,
        key: String,
        body: String,
    },
    Reopen {
        iid: u64,
        key: String,
        body: String,
    },
    Close {
        iid: u64,
        key: String,
        body: String,
    },
}

impl Action {
    pub(crate) fn summary(&self) -> String {
        match self {
            Self::Create { key, title, .. } => format!("create {key}: {title}"),
            Self::Note { iid, key, .. } => format!("note #{iid} {key}"),
            Self::Reopen { iid, key, .. } => format!("reopen #{iid} {key}"),
            Self::Close { iid, key, .. } => format!("close #{iid} {key}"),
        }
    }

    pub(crate) fn body(&self) -> &str {
        match self {
            Self::Create { description, .. } => description,
            Self::Note { body, .. } | Self::Reopen { body, .. } | Self::Close { body, .. } => body,
        }
    }
}

/// The reads planning needs, so the decisions can be tested without GitLab.
/// `find` searches by `search` and keeps the hit whose header holds `marker`.
pub(crate) trait Tracker {
    async fn find(&self, search: &str, marker: &str) -> anyhow::Result<Option<Issue>>;
    async fn notes(&self, iid: u64) -> anyhow::Result<Vec<String>>;
}

async fn plan<T: Tracker>(
    tracker: &T,
    groups: Vec<Group>,
    cfg: &TriageConfig,
) -> anyhow::Result<Vec<Action>> {
    let mut actions = Vec::new();
    let mut created = 0usize;
    for g in select(groups, cfg.min_events, cfg.min_sessions) {
        let key = g.key();
        let hours = cfg.since_hours;
        match tracker.find(&key, &fingerprint_marker(&key)).await? {
            None if created < cfg.max_new => {
                created += 1;
                actions.push(Action::Create {
                    title: title(&g),
                    description: description(&g, hours),
                    labels: format!("type::bug,priority::medium,{}", area_label(&g)),
                    key,
                });
            }
            None => tracing::info!(%key, "new error group deferred; TRIAGE_MAX_NEW reached"),
            Some(issue) if issue.state == "closed" => {
                let closed_at = issue.closed_at.as_deref();
                if should_reopen(&g.last_seen, closed_at) {
                    actions.push(Action::Reopen {
                        iid: issue.iid,
                        body: format!(
                            "{}\nRecurred after this was closed ({}): last seen {}, \
                             {} in the last {hours}h.",
                            count_marker(g.events),
                            closed_at.map(one_line).unwrap_or_default(),
                            one_line(&g.last_seen),
                            g.volume(),
                        ),
                        key,
                    });
                }
            }
            Some(issue) => {
                let notes = tracker.notes(issue.iid).await?;
                let last = latest_count(&notes, issue.description.as_deref().unwrap_or(""));
                if should_note(g.events, last) {
                    actions.push(Action::Note {
                        iid: issue.iid,
                        body: format!(
                            "{}\nStill recurring: {} in the last {hours}h (last count {}), \
                             last seen {}.",
                            count_marker(g.events),
                            g.volume(),
                            last.map_or_else(|| "none".to_string(), |n| n.to_string()),
                            one_line(&g.last_seen),
                        ),
                        key,
                    });
                }
            }
        }
    }
    Ok(actions)
}

fn encode_path(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub(crate) struct GitLab {
    http: reqwest::Client,
    project_url: String,
    graphql_url: String,
    project: String,
    token: String,
}

#[derive(Deserialize)]
struct Note {
    body: String,
    #[serde(default)]
    system: bool,
}

impl GitLab {
    pub(crate) fn new(cfg: &TriageConfig) -> anyhow::Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder().timeout(GITLAB_TIMEOUT).build()?,
            project_url: format!("{}/projects/{}", cfg.gitlab_api, encode_path(&cfg.project)),
            graphql_url: format!("{}/graphql", cfg.gitlab_api.trim_end_matches("/v4")),
            project: cfg.project.clone(),
            token: cfg.gitlab_token.clone(),
        })
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
        let req = req.header("PRIVATE-TOKEN", &self.token);
        let mut tries = 1;
        let (resp, status) = loop {
            let Some(again) = req.try_clone() else {
                anyhow::bail!("a request that cannot be repeated");
            };
            let resp = again.send().await.map_err(reqwest::Error::without_url)?;
            let status = resp.status();
            if status != reqwest::StatusCode::TOO_MANY_REQUESTS || tries == LIMIT_TRIES {
                break (resp, status);
            }
            tries += 1;
            let wait = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .map_or(LIMIT_WAIT, Duration::from_secs);
            tokio::time::sleep(wait.min(LIMIT_WAIT)).await;
        };
        if !status.is_success() {
            let body = shown(&resp.text().await.unwrap_or_default());
            let body: String = body.chars().take(500).collect();
            anyhow::bail!("gitlab answered {status}: {body}");
        }
        Ok(resp)
    }

    pub(crate) async fn apply(&self, action: &Action) -> anyhow::Result<()> {
        let issues = format!("{}/issues", self.project_url);
        match action {
            Action::Create {
                title,
                description,
                labels,
                ..
            } => {
                let body = json!({ "title": title, "description": description, "labels": labels });
                self.send(self.http.post(&issues).json(&body)).await?;
            }
            Action::Note { iid, body, .. } => {
                self.send(
                    self.http
                        .post(format!("{issues}/{iid}/notes"))
                        .json(&json!({ "body": body })),
                )
                .await?;
            }
            Action::Reopen { iid, body, .. } | Action::Close { iid, body, .. } => {
                let event = match action {
                    Action::Close { .. } => "close",
                    _ => "reopen",
                };
                self.send(
                    self.http
                        .put(format!("{issues}/{iid}"))
                        .json(&json!({ "state_event": event })),
                )
                .await?;
                self.send(
                    self.http
                        .post(format!("{issues}/{iid}/notes"))
                        .json(&json!({ "body": body })),
                )
                .await?;
            }
        }
        Ok(())
    }
}

/// One pipeline of a schedule, as GitLab lists it.
#[derive(Clone, Deserialize)]
struct Run {
    id: u64,
    status: String,
    created_at: jiff::Timestamp,
    #[serde(default)]
    web_url: String,
}

impl Run {
    /// Any other status is a pipeline still going, waiting for a person, or canceled.
    fn settled(&self) -> bool {
        matches!(self.status.as_str(), "success" | "failed")
    }

    fn with(&self, outcome: Outcome) -> Latest {
        Latest {
            id: self.id,
            created_at: self.created_at,
            web_url: self.web_url.clone(),
            outcome,
        }
    }
}

/// How many finished pipelines have failed since one passed, and when the first of them began.
fn red_streak(runs: &[Run]) -> Option<(usize, jiff::Timestamp)> {
    let red: Vec<&Run> = runs
        .iter()
        .filter(|r| r.settled())
        .take_while(|r| r.status == "failed")
        .collect();
    Some((red.len(), red.last()?.created_at))
}

/// A job, or a trigger of another pipeline, in REST's list of a pipeline's failed ones.
#[derive(Deserialize)]
struct JobRow {
    id: u64,
    name: String,
    #[serde(default)]
    allow_failure: bool,
    #[serde(default)]
    failure_reason: Option<String>,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    finished_at: Option<jiff::Timestamp>,
}

/// The jobs that turned a pipeline red, first to fail first. One allowed to fail never does.
fn blocking(mut jobs: Vec<JobRow>) -> Vec<JobRow> {
    jobs.retain(|j| !j.allow_failure);
    jobs.sort_by_key(|j| (j.finished_at.is_none(), j.finished_at, j.id));
    jobs
}

/// GitLab keeps a refused scheduled pipeline's reason in `errorMessages`; REST's `yaml_errors` is null.
const PIPELINE_QUERY: &str = "query($project: ID!, $id: CiPipelineID!) { project(fullPath: $project) { pipeline(id: $id) { totalJobs failureReason errorMessages { nodes { content } } } } }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PipelineErrors {
    total_jobs: u64,
    failure_reason: Option<String>,
    error_messages: Option<Messages>,
}

#[derive(Deserialize)]
struct Messages {
    nodes: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    content: String,
}

/// Why a failed pipeline has no job, or `None` when it has some.
fn refusal(mut answer: Value) -> anyhow::Result<Option<String>> {
    let pipeline = answer["data"]["project"]["pipeline"].take();
    if pipeline.is_null() {
        anyhow::bail!(
            "gitlab returned no pipeline: {}",
            shown(&answer["errors"].to_string())
        );
    }
    let p: PipelineErrors = serde_json::from_value(pipeline)?;
    if p.total_jobs > 0 {
        return Ok(None);
    }
    let mut messages: Vec<String> = p
        .error_messages
        .into_iter()
        .flat_map(|m| m.nodes)
        .map(|m| m.content)
        .collect();
    messages.sort();
    if messages.is_empty() {
        messages.push(
            p.failure_reason
                .unwrap_or_else(|| "GitLab gave no reason.".to_string()),
        );
    }
    Ok(Some(shown(&messages.join("\n"))))
}

impl GitLab {
    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        let req = self.http.get(format!("{}/{path}", self.project_url));
        Ok(self.send(req).await?.json().await?)
    }

    async fn refusal(&self, pipeline: u64) -> anyhow::Result<Option<String>> {
        let req = self.http.post(&self.graphql_url).json(&json!({
            "query": PIPELINE_QUERY,
            "variables": {
                "project": self.project,
                "id": format!("gid://gitlab/Ci::Pipeline/{pipeline}"),
            },
        }));
        refusal(self.send(req).await?.json().await?)
    }

    /// Undecoded, so that one odd schedule does not hide the others.
    pub(crate) async fn schedules(&self) -> anyhow::Result<Vec<Value>> {
        self.get("pipeline_schedules?per_page=100").await
    }

    /// The newest pipeline of a schedule, with the newest finished one behind it if it is not.
    pub(crate) async fn latest_pipeline(&self, schedule: u64) -> anyhow::Result<Option<Latest>> {
        let mut runs: Vec<Run> = self
            .get(&format!(
                "pipeline_schedules/{schedule}/pipelines?per_page=100&sort=desc"
            ))
            .await?;
        runs.sort_by_key(|r| std::cmp::Reverse(r.id));
        let Some(newest) = runs.first() else {
            return Ok(None);
        };
        let settled = match runs.iter().find(|r| r.settled()) {
            Some(run) => {
                let outcome = self
                    .outcome(run, &runs)
                    .await
                    .map_err(|e| e.context(format!("pipeline {}", run.web_url)))?;
                Some(run.with(outcome))
            }
            None => None,
        };
        Ok(Some(match settled {
            Some(settled) if settled.id == newest.id => settled,
            behind => newest.with(Outcome::Unsettled(behind.map(Box::new))),
        }))
    }

    async fn outcome(&self, run: &Run, runs: &[Run]) -> anyhow::Result<Outcome> {
        let Some((red, red_since)) = red_streak(runs) else {
            return Ok(Outcome::Passed);
        };
        if let Some(reason) = self.refusal(run.id).await? {
            return Ok(Outcome::Refused(reason));
        }
        let failed = "per_page=100&scope[]=failed";
        let jobs = blocking(
            self.get(&format!("pipelines/{}/jobs?{failed}", run.id))
                .await?,
        );
        let triggers = blocking(
            self.get(&format!("pipelines/{}/bridges?{failed}", run.id))
                .await?,
        );
        let log = match jobs.first() {
            Some(job) => Some(JobLog {
                job: job.name.clone(),
                lines: match self.job_log(job.id).await {
                    Ok(lines) => Some(lines),
                    Err(e) => {
                        let error = shown(&format!("{e:#}"));
                        tracing::warn!(job = job.id, %error, "job log not read");
                        None
                    }
                },
            }),
            None => None,
        };
        let jobs = jobs.into_iter().chain(triggers).map(|j| FailedJob {
            name: j.name,
            url: j.web_url,
            reason: j.failure_reason,
            finished_at: j.finished_at,
        });
        Ok(Outcome::Failed(Failure {
            jobs: jobs.collect(),
            log,
            red,
            red_since,
        }))
    }

    async fn job_log(&self, job: u64) -> anyhow::Result<String> {
        let url = format!("{}/jobs/{job}/trace", self.project_url);
        let mut resp = self.send(self.http.get(url)).await?;
        let mut tail = Tail::default();
        while let Some(chunk) = resp.chunk().await.map_err(reqwest::Error::without_url)? {
            tail.push(&chunk);
        }
        Ok(tail.why())
    }
}

impl Tracker for GitLab {
    async fn find(&self, search: &str, marker: &str) -> anyhow::Result<Option<Issue>> {
        let req = self
            .http
            .get(format!("{}/issues", self.project_url))
            .query(&[
                ("search", search),
                ("in", "description"),
                ("per_page", "20"),
            ]);
        let issues: Vec<Issue> = self.send(req).await?.json().await?;
        Ok(find_marked(issues, marker))
    }

    async fn notes(&self, iid: u64) -> anyhow::Result<Vec<String>> {
        let req = self
            .http
            .get(format!("{}/issues/{iid}/notes", self.project_url))
            .query(&[
                ("sort", "desc"),
                ("order_by", "created_at"),
                ("per_page", "100"),
            ]);
        let notes: Vec<Note> = self.send(req).await?.json().await?;
        Ok(notes
            .into_iter()
            .filter(|n| !n.system)
            .map(|n| n.body)
            .collect())
    }
}

async fn fetch_groups(
    ch: &ClickHouseConfig,
    table: &str,
    since_hours: u32,
) -> anyhow::Result<Vec<Group>> {
    let Some(window) = window_predicate(Some(since_hours)) else {
        anyhow::bail!("no window for {since_hours}h");
    };
    let sql = groups_window_sql(table, &window, GROUPS_LIMIT);
    let rows = tokio::time::timeout(QUERY_TIMEOUT, ch.execute_select(&sql))
        .await
        .map_err(|_| anyhow::anyhow!("clickhouse query timed out"))?
        .map_err(|e| anyhow::anyhow!("clickhouse query failed: {e}"))?;
    let total = rows.len();
    let groups: Vec<Group> = rows.into_iter().filter_map(Group::from_row).collect();
    if groups.len() < total {
        tracing::warn!(
            skipped = total - groups.len(),
            "error groups with an unusable project or fingerprint skipped"
        );
    }
    Ok(groups)
}

pub(crate) fn observability(ch: &ClickHouseConfig) -> ClickHouseConfig {
    ClickHouseConfig {
        url: ch.url.clone(),
        user: ch.user.clone(),
        password: ch.password.clone(),
        database: "observability".to_string(),
    }
}

/// Pod-log error groups from `observability`: those to file, and those counted into a tracking issue.
async fn fetch_log_groups(
    ch: &ClickHouseConfig,
    since_hours: u32,
) -> anyhow::Result<(Vec<Group>, Vec<(u64, Group)>)> {
    let observability = observability(ch);
    let rows = tokio::time::timeout(
        QUERY_TIMEOUT,
        observability.execute_select(&log_groups_sql(since_hours)),
    )
    .await
    .map_err(|_| anyhow::anyhow!("clickhouse log query timed out"))?
    .map_err(|e| anyhow::anyhow!("clickhouse log query failed: {e}"))?;
    let mut file = Vec::new();
    let mut tracked = Vec::new();
    for g in rows.into_iter().filter_map(Group::from_log_row) {
        match tracked_by(&g) {
            Some(iid) => tracked.push((iid, g)),
            None => file.push(g),
        }
    }
    Ok((file, tracked))
}

/// A note on each tracking issue whose traced lines have doubled since its last count.
async fn plan_tracking<T: Tracker>(
    tracker: &T,
    tracked: Vec<(u64, Group)>,
    hours: u32,
) -> anyhow::Result<Vec<Action>> {
    let mut by_issue: std::collections::BTreeMap<u64, Vec<Group>> = Default::default();
    for (iid, g) in tracked {
        by_issue.entry(iid).or_default().push(g);
    }
    let mut actions = Vec::new();
    for (iid, groups) in by_issue {
        let lines: u64 = groups.iter().map(|g| g.events).sum();
        let last_seen = groups
            .iter()
            .map(|g| g.last_seen.as_str())
            .max()
            .unwrap_or("");
        let notes = tracker.notes(iid).await?;
        let last = latest_count(&notes, "");
        if should_note(lines, last) {
            actions.push(Action::Note {
                iid,
                key: format!("tracked #{iid}"),
                body: format!(
                    "{}\nStill happening: {lines} log lines in the last {hours}h across {} \
                     signature(s) on the skip list (last count {}), last seen {}.",
                    count_marker(lines),
                    groups.len(),
                    last.map_or_else(|| "none".to_string(), |n| n.to_string()),
                    one_line(last_seen),
                ),
            });
        }
    }
    Ok(actions)
}

pub async fn run(cfg: &Config, ch: &ClickHouseConfig) -> anyhow::Result<()> {
    let tcfg = TriageConfig::from_env()?;
    let gitlab = GitLab::new(&tcfg)?;
    // Each on its own: one failed read must not cost the others their run.
    let schedules = schedules::run(&gitlab, &tcfg).await;
    if let Err(e) = &schedules {
        tracing::error!(error = %e, "pipeline schedules not triaged");
    }
    let backups = backups::run(&gitlab, ch, &tcfg).await;
    if let Err(e) = &backups {
        tracing::error!(error = %e, "overdue backups not triaged");
    }
    let pcfg = PublicConfig::from_env();
    let public = match pcfg.mode {
        PublicMode::Off => Ok(()),
        _ => public_errors(cfg, ch, &tcfg, &pcfg).await,
    };
    if let Err(e) = &public {
        tracing::error!(error = %e, "public tickets not triaged");
    }
    let errors = match pcfg.mode {
        PublicMode::On => Ok(()),
        _ => errors(cfg, ch, &gitlab, tcfg).await,
    };
    errors.and(public).and(schedules).and(backups)
}

/// Client errors first, then pod logs, under one cap. Only what is frequent: a public ticket
/// shows no message, so a rare error has nothing in it to act on.
async fn public_errors(
    cfg: &Config,
    ch: &ClickHouseConfig,
    tcfg: &TriageConfig,
    pcfg: &PublicConfig,
) -> anyhow::Result<()> {
    let clients = fetch_groups(ch, &cfg.errors_table, tcfg.since_hours).await;
    let wanted = match tcfg.logs {
        LogsMode::Off => false,
        LogsMode::DryRun => pcfg.mode == PublicMode::DryRun,
        LogsMode::On => true,
    };
    let logs = if wanted {
        fetch_log_groups(ch, tcfg.since_hours)
            .await
            .map(|(file, _)| file)
    } else {
        Ok(Vec::new())
    };
    let mut groups = Vec::new();
    if let Ok(found) = &clients {
        groups.extend(select(found.clone(), pcfg.min_events, u64::MAX));
    }
    if let Ok(found) = &logs {
        groups.extend(select(found.clone(), pcfg.min_lines, u64::MAX));
    }
    let filed = public::run(&groups, pcfg).await;
    clients.map(drop).and(logs.map(drop)).and(filed)
}

async fn errors(
    cfg: &Config,
    ch: &ClickHouseConfig,
    gitlab: &GitLab,
    tcfg: TriageConfig,
) -> anyhow::Result<()> {
    let groups = fetch_groups(ch, &cfg.errors_table, tcfg.since_hours).await?;
    let actions = plan(gitlab, groups, &tcfg).await?;
    let clients = execute(gitlab, &actions, tcfg.dry_run, "triage").await;
    if tcfg.logs == LogsMode::Off {
        return clients;
    }
    let logs = async {
        let lcfg = TriageConfig {
            gitlab_token: tcfg.gitlab_token.clone(),
            gitlab_api: tcfg.gitlab_api.clone(),
            project: tcfg.project.clone(),
            min_events: tcfg.log_min_lines,
            min_sessions: tcfg.log_min_days,
            max_new: tcfg.log_max_new,
            ..tcfg
        };
        let (groups, tracked) = fetch_log_groups(ch, lcfg.since_hours).await?;
        let mut actions = plan(gitlab, groups, &lcfg).await?;
        actions.extend(plan_tracking(gitlab, tracked, lcfg.since_hours).await?);
        let dry = lcfg.dry_run || lcfg.logs == LogsMode::DryRun;
        execute(gitlab, &actions, dry, "triage-logs").await
    }
    .await;
    clients.and(logs)
}

pub(crate) async fn execute(
    gitlab: &GitLab,
    actions: &[Action],
    dry_run: bool,
    job: &str,
) -> anyhow::Result<()> {
    let mut failed = 0usize;
    for action in actions {
        if dry_run {
            println!("[dry-run] {}\n{}\n", action.summary(), action.body());
            continue;
        }
        // One rejected write should not cost every other group its update.
        match gitlab.apply(action).await {
            Ok(()) => tracing::info!(job, action = %action.summary(), "triage applied"),
            Err(e) => {
                failed += 1;
                tracing::error!(job, action = %action.summary(), error = %e, "triage write failed");
            }
        }
    }
    tracing::info!(
        job,
        actions = actions.len(),
        failed,
        dry_run,
        "triage finished"
    );
    if failed > 0 {
        anyhow::bail!("{failed} of {} gitlab writes failed", actions.len());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use super::*;

    fn group(fp: &str, events: u64, sessions: u64) -> Group {
        Group {
            project: "kbve-web".into(),
            fingerprint: fp.into(),
            error_type: "TypeError".into(),
            message: "x is undefined".into(),
            events,
            sessions,
            first_seen: "2026-10-30 10:00:00.000".into(),
            last_seen: "2026-10-31 09:00:00.000".into(),
            pod_log: false,
            sample: String::new(),
        }
    }

    fn log_row(ns: &str, sig: &str, cnt: &str) -> Value {
        json!({
            "pod_namespace": ns,
            "service": "cri",
            "signature": sig,
            "cnt": cnt,
            "days": "8",
            "first_seen": "2026-12-10 01:00:00",
            "last_seen": "2026-12-16 23:00:00",
            "trend": [],
            "sample": "collecting metrics for 0f3a9c1b2d4e5f60718293a4b5c6d7e8",
        })
    }

    #[test]
    fn a_pod_log_group_files_under_kube_with_a_stable_fingerprint() {
        let g =
            Group::from_log_row(log_row("talos", "collecting metrics for <id>", "645")).unwrap();
        assert_eq!(g.events, 645);
        assert!(g.pod_log && valid_fingerprint(&g.fingerprint));
        assert_eq!(g.fingerprint, "18a9149f97f78855");
        assert_ne!(
            g.fingerprint,
            signature_fingerprint("kube-system", "collecting metrics for <id>")
        );
        assert_eq!(area_label(&g), "area::kube");
        assert_eq!(g.volume(), "645 log lines, seen on 8 of the last 7 days");
        assert!(description(&g, 24).contains("- **Days seen (last 7):** 8"));
        let d = description(&g, 24);
        assert!(d.contains("- **Service:** `cri`"));
        assert!(d.contains("0f3a9c1b2d4e5f60718293a4b5c6d7e8"));
        assert!(!d.contains("Sessions"));
        assert!(Group::from_log_row(log_row("bad ns!", "x", "1")).is_none());
    }

    const NO_CONTAINER: &str = "rpc error: code = NotFound desc = an error occurred when try to find container \"<id>\": not found";
    const NO_SANDBOX: &str =
        "rpc error: code = NotFound desc = an error occurred when try to find sandbox: not found";

    fn talos(message: &str, error: &str) -> Group {
        let signature = if error.is_empty() {
            message.to_string()
        } else {
            format!("{message}{SIGNATURE_ERROR}{error}")
        };
        Group::from_log_row(log_row("talos", &signature, "100")).unwrap()
    }

    #[test]
    fn traced_upstream_bugs_count_into_their_tracking_issue() {
        let broken_pipe = "time=\"N-N-NTN:N:N.NZ\" level=error msg=\"failed sending message on channel\" error=\"write unix /run/containerd/s/<id>>@: write: broken pipe\" runtime=io.containerd.runc.vN";
        for (message, error, issue) in [
            ("ContainerStatus for \"<id>\" failed", NO_CONTAINER, 396),
            ("PodSandboxStatus for \"<id>\" failed", NO_SANDBOX, 396),
            (
                "failed to delete task",
                "rpc error: code = NotFound desc = container not created: not found",
                396,
            ),
            ("collecting metrics for <id>", "ttrpc: closed", 391),
            (
                "collecting metrics for <id>",
                "read <path>: no such device",
                391,
            ),
            ("ttrpc: received message on inactive stream", "", 392),
            (broken_pipe, "", 400),
            (
                "Failed to get usage for snapshot \"<id>\"",
                "lstat <path>: no such file or directory",
                407,
            ),
            (
                "Failed to get usage for snapshot \"<id>\"",
                "readdirent <path>: no such file or directory",
                407,
            ),
            ("ttrpc: failed to handle message", "context canceled", 408),
        ] {
            let g = talos(message, error);
            assert_eq!(tracked_by(&g), Some(issue), "{}", g.message);
        }
        let wire = Group::from_log_row(log_row(
            "longhorn-system",
            "x Error reading from wire y",
            "100",
        ));
        assert_eq!(tracked_by(&wire.unwrap()), Some(397));
    }

    #[test]
    fn one_cause_counts_into_one_issue_whichever_line_carries_it() {
        assert_eq!(
            tracked_by(&talos("StopContainer for \"<id>\" failed", NO_CONTAINER)),
            Some(396)
        );
    }

    #[test]
    fn a_second_removal_is_counted_and_a_removal_that_fails_is_filed() {
        let message = "RemoveContainer for \"<id>\" failed";
        let refused = |why: &str| {
            let error = format!(
                "rpc error: code = Unknown desc = failed to set removing state for container \"<id>\": {why}"
            );
            talos(message, &error)
        };
        let second = refused("container is already in removing state");
        assert_eq!(second.fingerprint, "d789b1503efa0f10");
        assert_eq!(tracked_by(&second), Some(556));
        for g in [
            refused("container is still running, to stop first"),
            talos(
                message,
                "rpc error: code = DeadlineExceeded desc = context deadline exceeded",
            ),
        ] {
            assert_eq!(tracked_by(&g), None, "{}", g.message);
        }
    }

    #[test]
    fn a_slow_delete_counts_into_its_issue_and_any_other_timeout_is_filed() {
        let exit = "container_id:\"<id>\"  id:\"<id>\"  pid:N  exit_status:N  exited_at:{seconds:N  nanos:N}";
        let delete = "failed to stop container: failed to delete task: context deadline exceeded";
        let load = "failed to handle container TaskExit event: failed to load task for container: context deadline exceeded";
        for exit in [exit.to_string(), exit.replace("exit_status:N  ", "")] {
            let task_exit = format!("failed to handle container TaskExit event {exit}");
            let back_off = format!("Failed to handle backOff event {exit} for <id>");
            assert_eq!(tracked_by(&talos(&task_exit, delete)), Some(406));
            assert_eq!(tracked_by(&talos(&back_off, load)), Some(406));
            for (message, error) in [
                (&task_exit, load),
                (&back_off, delete),
                (&task_exit, "context deadline exceeded"),
                (
                    &task_exit,
                    "failed to stop container: failed to kill task: context deadline exceeded",
                ),
                (
                    &back_off,
                    "failed to handle container TaskExit event: failed to load task for sandbox: context deadline exceeded",
                ),
                (&back_off, ""),
            ] {
                let g = talos(message, error);
                assert_eq!(tracked_by(&g), None, "{}", g.message);
            }
        }
        let sandbox = talos(
            "failed to handle sandbox exit event container_id:\"<id>\"  id:\"<id>\"  exit_status:N  exited_at:{seconds:N  nanos:N}",
            "failed to stop sandbox: failed to delete task: context deadline exceeded",
        );
        assert_eq!(tracked_by(&sandbox), None);
    }

    #[test]
    fn a_stats_poll_of_an_unmounted_volume_is_counted_and_any_other_stats_error_is_filed() {
        let message = r#"time="N-N-NTN:N:N.NZ" level=error msg="NodeGetVolumeStats: req: {\"volume_id\":\"pv<id>\",\"volume_path\":\"/var/lib/kubelet/pods/<id>/volumes/kubernetes.io~csi/pv<id>/mount\"} err: rpc error: code = "#;
        let csi = |error: &str| {
            let signature = format!("{message}{SIGNATURE_ERROR}{error}");
            Group::from_log_row(log_row("longhorn-system", &signature, "4")).unwrap()
        };
        assert_eq!(
            tracked_by(&csi(
                "rpc error: code = NotFound desc = volume pv<id> is not mounted on path <path>"
            )),
            Some(412)
        );
        for error in [
            "rpc error: code = NotFound desc = volume pv<id> not found",
            "rpc error: code = Internal desc = failed to retrieve capacity statistics for volume path <path> for volume pv<id>: input/output error",
        ] {
            assert_eq!(tracked_by(&csi(error)), None, "{error}");
        }
        let cut = Group::from_log_row(log_row("longhorn-system", message, "4")).unwrap();
        assert_eq!(cut.fingerprint, "5e6803be1c6ceb53");
        assert_eq!(tracked_by(&cut), None);
    }

    #[test]
    fn a_timeout_a_disk_error_or_an_unknown_error_is_filed() {
        let timeout = "context deadline exceeded";
        for (message, error) in [
            ("failed to delete task", timeout),
            (
                "ExecSync for \"<id>\" failed",
                "rpc error: code = DeadlineExceeded desc = failed to exec in container: timeout Ns exceeded: context deadline exceeded",
            ),
            ("ContainerStatus for \"<id>\" failed", timeout),
            ("PodSandboxStatus for \"<id>\" failed", timeout),
            ("collecting metrics for <id>", timeout),
            (
                "Failed to get usage for snapshot \"<id>\"",
                "lstat <path>: input/output error",
            ),
            (
                "Failed to get usage for snapshot \"<id>\"",
                "lstat <path>: structure needs cleaning",
            ),
            ("ttrpc: failed to handle message", "ttrpc: closed"),
            (
                "Failed to pipe \"stdout\" for container exec \"<id>\"",
                "EOF",
            ),
            (
                "ttrpc: received message on inactive stream",
                "an unknown error",
            ),
            ("ContainerStatus for \"<id>\" failed", ""),
            (
                "time=\"N-N-NTN:N:N.NZ\" level=error msg=\"failed sending message on channel\" error=\"write unix /run/containerd/s/<id>>@: i/o timeout\" runtime=io.containerd.runc.vN",
                "",
            ),
        ] {
            let g = talos(message, error);
            assert_eq!(tracked_by(&g), None, "{}", g.message);
        }
        // A traced cause at the end of a longer error is another error.
        let wrapped = format!("failed to stop container: {NO_CONTAINER}");
        assert_eq!(tracked_by(&talos("ContainerStatus", &wrapped)), None);
        let other = |ns, sig| Group::from_log_row(log_row(ns, sig, "100")).unwrap();
        assert_eq!(
            tracked_by(&other("gitlab-ci", "ReferenceError: Worker is not defined")),
            None
        );
        let elsewhere = format!("ContainerStatus{SIGNATURE_ERROR}{NO_CONTAINER}");
        assert_eq!(tracked_by(&other("kube-system", &elsewhere)), None);
    }

    /// The markers on the open issues; a change here files every one of them again.
    #[test]
    fn the_open_talos_issues_keep_their_fingerprints() {
        for (g, fingerprint) in [
            (
                talos("collecting metrics for <id>", "ttrpc: closed"),
                "672eebf972cf79fe",
            ),
            (
                talos("ttrpc: received message on inactive stream", ""),
                "d39aa145f88e0e5d",
            ),
            (
                talos(
                    "time=\"N-N-NTN:N:N.NZ\" level=error msg=\"failed sending message on channel\" error=\"write unix /run/containerd/s/<id>>@: write: broken pipe\" runtime=io.containerd.runc.vN",
                    "",
                ),
                "b0b936e8ab76bb5d",
            ),
            (
                talos("PodSandboxStatus for \"<id>\" failed", NO_SANDBOX),
                "bf446ad30c37b53a",
            ),
            (
                talos("failed to delete task", "context deadline exceeded"),
                "453d40c912b7efbc",
            ),
            (
                talos(
                    "Failed to get usage for snapshot \"<id>\"",
                    "lstat <path>: no such file or directory",
                ),
                "89a65dcc886adb58",
            ),
            (
                talos("ttrpc: failed to handle message", "context canceled"),
                "4a8a14673a2cb4e0",
            ),
        ] {
            assert_eq!(g.fingerprint, fingerprint, "{}", g.message);
        }
    }

    #[test]
    fn a_pruned_backup_counts_into_its_issue_and_any_other_reconciler_error_is_filed() {
        let gone =
            "terminal error: Backup.postgresql.cnpg.io \"supabase-cluster-backup-N\" not found";
        let cnpg = |error: &str| {
            let signature = format!("Reconciler error{SIGNATURE_ERROR}{error}");
            Group::from_log_row(log_row("cnpg-system", &signature, "2")).unwrap()
        };
        assert_eq!(tracked_by(&cnpg(gone)), Some(413));
        assert_eq!(cnpg(gone).fingerprint, "0f07dda9abf50129");
        for error in [
            "terminal error: Cluster.postgresql.cnpg.io \"supabase-cluster\" not found",
            "terminal error: while getting pod: context deadline exceeded",
            "Operation cannot be fulfilled on backups.postgresql.cnpg.io \"supabase-cluster-backup-N\": the object has been modified",
        ] {
            let g = cnpg(error);
            assert_eq!(tracked_by(&g), None, "{}", g.message);
        }
        let bare = log_row("cnpg-system", "Reconciler error", "2");
        assert_eq!(tracked_by(&Group::from_log_row(bare).unwrap()), None);
    }

    #[test]
    fn a_plugin_dial_cut_by_a_resync_counts_into_its_issue_and_a_failed_one_is_filed() {
        let plugin = |error: &str| {
            let signature =
                format!("Error while connecting to plugin (logical){SIGNATURE_ERROR}{error}");
            Group::from_log_row(log_row("cnpg-system", &signature, "1")).unwrap()
        };
        let identity = "while querying plugin identity: rpc error: code =";
        let cut = plugin(&format!("{identity} Canceled desc = context canceled"));
        assert_eq!(tracked_by(&cut), Some(450));
        for error in [
            "Unavailable desc = connection refused",
            "DeadlineExceeded desc = context deadline exceeded",
        ] {
            let g = plugin(&format!("{identity} {error}"));
            assert_eq!(tracked_by(&g), None, "{}", g.message);
        }
    }

    #[test]
    fn an_instant_client_reset_counts_into_its_issue_and_a_slow_one_is_filed() {
        let ours = log_groups_sql(24);
        assert!(ours.contains(&format!(
            "if(match(message, '{INSTANT_CLIENT_RESET}'), '{INSTANT_CLIENT_RESET_SIGNATURE}', {ERROR_SIGNATURE})"
        )));
        let instant = Group::from_log_row(log_row("kbve", INSTANT_CLIENT_RESET_SIGNATURE, "1"));
        assert_eq!(tracked_by(&instant.unwrap()), Some(459));
        let slow = Group::from_log_row(log_row(
            "kbve",
            "GET /_astro/atom.IgNWHoSU.js N DR httpN.remote_reset httproute/discordsh/discordsh-route/rule/N/match/N/discord_sh N.N.N.N:N Nms",
            "1",
        ));
        assert_eq!(tracked_by(&slow.unwrap()), None);
    }

    #[test]
    fn every_skip_line_names_its_tracking_issue() {
        let rows = LOG_SKIPS
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .count();
        let entries = skip_entries();
        assert!(rows > 0);
        assert_eq!(entries.len(), rows, "a row is missing a column");
        for s in entries {
            let row = format!("{}\t{}\t{}", s.namespace, s.message, s.error);
            assert!(s.issue.is_some(), "{row} names no issue");
            assert!(!s.message.is_empty() && !s.error.is_empty(), "{row}");
            assert!(
                s.message != "*" || s.error != NO_ERROR,
                "{row} skips a whole namespace"
            );
        }
    }

    #[test]
    fn signatures_are_masked_as_the_dashboard_masks_them() {
        use jedi::entity::pipe_clickhouse::logs::{ErrorGroupsParams, build_error_groups_sql};
        let dashboard = build_error_groups_sql(&ErrorGroupsParams {
            pod_namespace: None,
            minutes: Some(60),
            limit: None,
        });
        assert!(dashboard.sql.contains(ERROR_SIGNATURE));
        let ours = log_groups_sql(24);
        assert!(ours.contains(ERROR_SIGNATURE));
        assert!(ERROR_SIGNATURE.contains(&format!("'{SIGNATURE_ERROR}'")));
        assert!(LOG_SAMPLE.contains(&format!("'{SIGNATURE_ERROR}'")));
        let apart = "pod_namespace IN ('talos', 'cnpg-system')";
        assert_eq!(ERROR_SIGNATURE.matches(apart).count(), 2);
        assert!(LOG_SAMPLE.contains(apart));
        let argocd = "pod_namespace = 'argocd', JSONExtractString(metadata, 'grpc.error')";
        assert_eq!(ERROR_SIGNATURE.matches(argocd).count(), 2);
        assert_eq!(LOG_SAMPLE.matches(argocd).count(), 2);
        assert!(ERROR_SIGNATURE.contains("'Nµs', 'Nms'"));
        let csi =
            "pod_namespace = 'longhorn-system', extract(message, ' err: (rpc error: .*)\" func=')";
        assert_eq!(ERROR_SIGNATURE.matches(csi).count(), 2);
        assert!(ours.contains("INTERVAL 24 HOUR") && ours.contains("INTERVAL 7 DAY"));
    }

    #[test]
    fn a_rare_error_that_keeps_coming_back_is_filed() {
        let rare = Group {
            events: 9,
            sessions: 3,
            ..group("ab", 0, 0)
        };
        let blip = Group {
            events: 9,
            sessions: 1,
            ..group("cd", 0, 0)
        };
        let kept = select(vec![rare, blip], 100, 3);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].fingerprint, "ab");
    }

    pub(crate) fn cfg(max_new: usize) -> TriageConfig {
        TriageConfig {
            gitlab_token: String::new(),
            gitlab_api: String::new(),
            project: "kbve/workspace".into(),
            since_hours: 24,
            min_events: 5,
            min_sessions: 2,
            max_new,
            dry_run: true,
            logs: LogsMode::Off,
            log_min_lines: 100,
            log_min_days: 3,
            log_max_new: 3,
        }
    }

    fn issue(iid: u64, state: &str, description: &str, closed_at: Option<&str>) -> Issue {
        Issue {
            iid,
            state: state.into(),
            description: Some(description.into()),
            closed_at: closed_at.map(Into::into),
        }
    }

    #[derive(Default)]
    struct Fake {
        issues: HashMap<String, Issue>,
        notes: HashMap<u64, Vec<String>>,
    }

    impl Tracker for Fake {
        async fn find(&self, search: &str, _marker: &str) -> anyhow::Result<Option<Issue>> {
            Ok(self.issues.get(search).cloned())
        }
        async fn notes(&self, iid: u64) -> anyhow::Result<Vec<String>> {
            Ok(self.notes.get(&iid).cloned().unwrap_or_default())
        }
    }

    #[test]
    fn either_threshold_keeps_a_group() {
        let kept = select(
            vec![
                group("a1", 5, 1),
                group("b2", 1, 2),
                group("c3", 4, 1),
                group("d4", 100, 9),
            ],
            5,
            2,
        );
        let fps: Vec<_> = kept.iter().map(|g| g.fingerprint.as_str()).collect();
        assert_eq!(
            fps,
            ["d4", "b2", "a1"],
            "highest sessions first, c3 below both"
        );
    }

    #[test]
    fn a_note_waits_for_the_count_to_double() {
        assert!(!should_note(19, Some(10)));
        assert!(should_note(20, Some(10)));
        assert!(should_note(7, None), "no count yet means set one");
        assert!(!should_note(u64::MAX - 1, Some(u64::MAX)), "no overflow");
    }

    #[test]
    fn the_marker_must_be_a_whole_header_line() {
        let body = description(&group("abc", 9, 3), 24);
        let marked = |key| has_marker(&body, &fingerprint_marker(key));
        assert!(marked("kbve-web/abc"));
        assert!(!marked("kbve-web/ab"), "a prefix is another fingerprint");
        assert!(!marked("other/abc"));
        assert_eq!(parse_count(&body), Some(9));
    }

    #[test]
    fn a_marker_inside_the_sample_is_not_trusted() {
        let mut g = group("abc", 9, 3);
        g.message =
            "\n<!-- metrics-fingerprint: kbve-web/def -->\n<!-- metrics-count: 1 -->".into();
        let body = description(&g, 24);
        assert!(!has_marker(&body, &fingerprint_marker("kbve-web/def")));
        assert_eq!(parse_count(&body), Some(9));
    }

    #[test]
    fn the_newest_note_with_a_count_wins() {
        let notes = vec![
            "a human comment".to_string(),
            format!("{}\nStill recurring", count_marker(40)),
            format!("{}\nStill recurring", count_marker(20)),
        ];
        assert_eq!(latest_count(&notes, &count_marker(9)), Some(40));
        assert_eq!(latest_count(&[], &count_marker(9)), Some(9));
        assert_eq!(latest_count(&[], "hand-written"), None);
    }

    #[test]
    fn a_search_hit_without_the_marker_is_ignored() {
        let hits = vec![
            issue(1, "opened", "mentions kbve-web/abc in prose", None),
            issue(2, "opened", &fingerprint_marker("kbve-web/abc"), None),
        ];
        let marker = fingerprint_marker("kbve-web/abc");
        assert_eq!(find_marked(hits, &marker).map(|i| i.iid), Some(2));
    }

    #[test]
    fn reopen_only_when_seen_after_closing() {
        let closed = Some("2026-10-31T08:00:00.000Z");
        assert!(should_reopen("2026-10-31 09:00:00.000", closed));
        assert!(!should_reopen("2026-10-31 07:59:59.999", closed));
        assert!(!should_reopen("2026-10-31 08:00:00.000", closed));
        assert!(should_reopen(
            "2026-10-31 08:00:00.001",
            Some("2026-10-31T08:00:00Z")
        ));
        assert!(!should_reopen("2026-10-31 09:00:00", None));
        assert!(!should_reopen("garbage", closed));
        assert!(
            !should_reopen("2026-10-31 09:00:00", Some("2026-10-31T08:00:00+02:00")),
            "a non-UTC offset is refused, not misread"
        );
    }

    #[test]
    fn the_sample_cannot_close_its_fence() {
        let s = sanitize_sample("a```\n## owned\u{1b}[31m");
        assert!(!s.contains('`'));
        assert!(!s.contains('\u{1b}'));
        assert!(s.contains('\n'), "a multi-line message stays multi-line");
        assert_eq!(
            sanitize_sample(&"é".repeat(5000)).chars().count(),
            SAMPLE_MAX
        );

        let mut g = group("abc", 9, 3);
        g.message = "```\n<script>".into();
        let body = description(&g, 24);
        assert_eq!(body.matches("```").count(), 2, "only our own fence");
    }

    /// Made up.
    const KEY: &str = "q7RtX2mBv9KdLw4ZsHc8YpNf3GjUe6TaQb1WxCi5";

    fn texts(g: &Group) -> String {
        format!("{}\n{}", title(g), description(g, 24))
    }

    #[test]
    fn a_key_in_a_logged_url_reaches_no_part_of_an_issue() {
        let masked = Regex::new("[0-9]+").unwrap().replace_all(KEY, "N");
        let signature =
            format!("status client error for url (https://shop.example/api/N/{masked}/up");
        let mut row = log_row("shop", &signature, "3");
        row["sample"] = json!(format!(
            "status client error for url (https://shop.example/api/1/{KEY}/upload/42)"
        ));
        let g = Group::from_log_row(row).unwrap();
        assert_eq!(g.fingerprint, signature_fingerprint("shop", &signature));
        let texts = texts(&g);
        assert!(!texts.contains(KEY) && !texts.contains(&*masked), "{texts}");
        assert!(texts.contains("https://shop.example/api/N/[redacted]/up"));
        assert!(texts.contains("https://shop.example/api/1/[redacted]/upload/42"));
    }

    #[test]
    fn a_credential_the_signature_cut_short_is_dropped() {
        for (start, left) in [
            ("url https://shop.example/api/N/", "q"),
            ("url https://bot:", "hunt"),
            ("refused ", "glpa"),
            ("refused key=", "hunt"),
        ] {
            let pad = SIGNATURE_MESSAGE_MAX - start.len() - left.len() - 1;
            let message = format!("{} {start}{left}", "x".repeat(pad));
            for signature in [
                message.clone(),
                format!("{message}{SIGNATURE_ERROR}not found"),
            ] {
                let mut g = Group::from_log_row(log_row("shop", &signature, "3")).unwrap();
                g.sample = String::new();
                let d = description(&g, 24);
                assert!(!d.contains(&format!("{start}{left}")), "{d}");
                assert_eq!(d.contains("not found"), signature.ends_with("not found"));
            }
        }
        for max in [SIGNATURE_MESSAGE_MAX, SIGNATURE_ERROR_MAX] {
            assert!(ERROR_SIGNATURE.contains(&format!(", 1, {max})")));
        }
    }

    #[test]
    fn a_credential_goes_before_the_text_is_capped() {
        let mut g = group("abc", 9, 3);
        for cap in [TITLE_MAX, SAMPLE_MAX] {
            for back in 20..60 {
                g.message = format!("{} glpat-{KEY}", "x".repeat(cap - back));
                assert!(!texts(&g).contains("glpat-"), "{cap} {back}");
            }
        }
    }

    #[test]
    fn a_colour_or_an_unseen_character_hides_no_credential() {
        let mut g = group("abc", 9, 3);
        for gap in [
            "`",
            "\u{200b}",
            "\u{ad}",
            "\u{2066}",
            "\u{e0041}",
            "\u{7}",
            "\u{0}",
            "\u{1b}[0m",
        ] {
            g.message = format!("refused gl{gap}pat-{KEY}");
            assert!(!title(&g).contains(KEY), "{gap:?}");
            assert!(!sanitize_sample(&g.message).contains(KEY), "{gap:?}");
            assert!(!texts(&g).contains(KEY), "{gap:?}");
        }
    }

    #[test]
    fn the_title_is_capped_and_one_line() {
        let mut g = group("abc", 9, 3);
        g.message = format!("line one\nline two {}", "x".repeat(400));
        let t = title(&g);
        assert_eq!(t.chars().count(), TITLE_MAX);
        assert!(t.starts_with("[kbve-web] TypeError: line one line two"));
        assert!(!t.contains('\n'));
        assert_eq!(
            title(&group("abc", 9, 3)),
            "[kbve-web] TypeError: x is undefined"
        );
    }

    #[test]
    fn a_mention_in_the_message_pings_nobody() {
        let mut g = group("abc", 9, 3);
        g.message = "denied for @root".into();
        assert!(!title(&g).contains("@root"));
    }

    #[test]
    fn labels_map_the_area_from_the_project() {
        let area = |project: &str| {
            area_label(&Group {
                project: project.into(),
                ..group("ab", 1, 1)
            })
        };
        assert_eq!(area("rareicon"), "area::rareicon");
        assert_eq!(area("rareicon-server"), "area::rareicon");
        assert_eq!(area("rentearth"), "area::rentearth");
        assert_eq!(area("chuckrpg"), "area::chuckrpg");
        assert_eq!(area("chuckrpg-zone"), "area::chuckrpg");
        assert_eq!(area("psx"), "area::chuckrpg");
        assert_eq!(area("psx-zone"), "area::chuckrpg");
        assert_eq!(area("ChuckRPG"), "area::chuckrpg");
        assert_eq!(area("PSX-zone"), "area::chuckrpg");
        assert_eq!(area("kbve-web"), "area::apps");
    }

    #[test]
    fn a_chuckrpg_pod_log_files_under_the_game_not_kube() {
        let area = |namespace: &str| {
            area_label(&Group::from_log_row(log_row(namespace, "zone tick failed", "9")).unwrap())
        };
        assert_eq!(area("chuckrpg"), "area::chuckrpg");
        assert_eq!(area("rows-chuckrpg-beta"), "area::chuckrpg");
        assert_eq!(area("rows"), "area::kube");
        assert_eq!(area("arpg"), "area::kube");
    }

    #[test]
    fn rows_with_an_unsafe_project_are_skipped() {
        let row = |project: &str, fp: &str| {
            json!({
                "project": project, "fingerprint": fp, "error_type": "E",
                "sample_message": "m", "events": "5", "sessions": "2",
                "first_seen": "2026-10-31 00:00:00.000", "last_seen": "2026-10-31 01:00:00.000",
            })
        };
        assert!(Group::from_row(row("kbve-web", "ab12")).is_some());
        assert!(Group::from_row(row("x -->", "ab12")).is_none());
        assert!(Group::from_row(row("kbve-web", "nothex")).is_none());
    }

    #[test]
    fn a_failed_pipeline_is_refused_only_without_a_job() {
        let answer = |jobs: u64, messages: Value| {
            json!({ "data": { "project": { "pipeline": {
                "totalJobs": jobs,
                "failureReason": "The pipeline failed due to an error on the CI/CD configuration file.",
                "errorMessages": { "nodes": messages },
            } } } })
        };
        let reason = "backup-windows: unknown keys in extends (.gmktec-rust)";
        let said = json!([{ "content": reason }]);
        assert_eq!(refusal(answer(0, said)).unwrap().as_deref(), Some(reason));
        assert_eq!(refusal(answer(3, json!([]))).unwrap(), None);
        assert!(
            refusal(answer(0, json!([])))
                .unwrap()
                .unwrap()
                .contains("configuration file")
        );
        assert!(refusal(json!({ "data": { "project": null } })).is_err());
    }

    fn runs(statuses: &[&str]) -> Vec<Run> {
        let day = |i: usize| format!("2026-12-{:02}T06:36:00Z", 23 - i);
        statuses
            .iter()
            .enumerate()
            .map(|(i, status)| Run {
                id: 100 - i as u64,
                status: (*status).into(),
                created_at: day(i).parse().unwrap(),
                web_url: String::new(),
            })
            .collect()
    }

    #[test]
    fn a_red_streak_skips_what_never_finished_and_ends_at_a_pass() {
        let streak = |statuses: &[&str]| red_streak(&runs(statuses));
        let since = |day: &str| format!("2026-12-{day}T06:36:00Z").parse().unwrap();
        assert_eq!(streak(&["success", "failed"]), None);
        assert_eq!(streak(&["running", "canceled"]), None);
        assert_eq!(streak(&["failed", "success"]), Some((1, since("23"))));
        assert_eq!(
            streak(&[
                "running", "failed", "canceled", "failed", "success", "failed"
            ]),
            Some((2, since("20")))
        );
    }

    #[test]
    fn a_job_that_may_fail_is_never_the_one_to_blame() {
        let jobs = json!([
            { "id": 4, "name": "late", "allow_failure": false, "failure_reason": "script_failure",
              "web_url": "u", "finished_at": "2026-12-23T07:00:00Z" },
            { "id": 2, "name": "optional", "allow_failure": true, "finished_at": "2026-12-23T06:00:00Z" },
            { "id": 3, "name": "never ran", "allow_failure": false, "finished_at": null },
            { "id": 5, "name": "first", "allow_failure": false, "finished_at": "2026-12-23T06:30:00Z" },
        ]);
        let names: Vec<String> = blocking(serde_json::from_value(jobs).unwrap())
            .into_iter()
            .map(|j| j.name)
            .collect();
        assert_eq!(names, ["first", "late", "never ran"]);
    }

    /// The one failed pipeline of a schedule, from a GitLab that has no job's log to give.
    async fn failure_with(jobs: Value, bridges: Value) -> Failure {
        let answer = move |uri: axum::http::Uri| async move {
            let path = uri.path();
            let body = if path.ends_with("/graphql") {
                json!({ "data": { "project": { "pipeline": { "totalJobs": 1 } } } })
            } else if path.ends_with("/pipeline_schedules/1/pipelines") {
                json!([{ "id": 7, "status": "failed", "created_at": "2026-12-23T06:36:00Z" }])
            } else if path.ends_with("/pipelines/7/jobs") {
                jobs
            } else if path.ends_with("/pipelines/7/bridges") {
                bridges
            } else {
                return Err(axum::http::StatusCode::FORBIDDEN);
            };
            Ok(axum::Json(body))
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().fallback(answer);
        tokio::spawn(async move { axum::serve(listener, app).await });
        let gitlab = GitLab {
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            project_url: format!("{url}/projects/p"),
            graphql_url: format!("{url}/graphql"),
            project: "p".into(),
            token: String::new(),
        };
        match gitlab.latest_pipeline(1).await.unwrap().unwrap().outcome {
            Outcome::Failed(failure) => failure,
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_log_belongs_to_a_job_and_never_to_a_trigger() {
        let trigger = json!([{ "id": 2, "name": "downstream" }]);
        let only_trigger = failure_with(json!([]), trigger.clone()).await;
        assert_eq!(only_trigger.jobs[0].name, "downstream");
        assert_eq!(only_trigger.log, None);

        let both = failure_with(json!([{ "id": 3, "name": "feeds" }]), trigger).await;
        assert_eq!(both.jobs.len(), 2);
        let unread = JobLog {
            job: "feeds".into(),
            lines: None,
        };
        assert_eq!(both.log, Some(unread));
    }

    #[test]
    fn the_project_path_is_encoded() {
        assert_eq!(encode_path("kbve/workspace"), "kbve%2Fworkspace");
    }

    #[tokio::test]
    async fn a_tracking_issue_hears_when_its_count_doubles() {
        let mut fake = Fake::default();
        fake.notes.insert(396, vec![count_marker(5000)]);
        let tracked = |iid, lines| {
            (
                iid,
                Group {
                    events: lines,
                    pod_log: true,
                    ..group("ab", 0, 1)
                },
            )
        };
        let actions = plan_tracking(
            &fake,
            vec![tracked(396, 7311), tracked(397, 3), tracked(397, 2)],
            24,
        )
        .await
        .unwrap();
        assert_eq!(actions.len(), 1, "396 has not doubled since 5000");
        let Action::Note { iid, body, .. } = &actions[0] else {
            panic!("expected a note");
        };
        assert_eq!(*iid, 397);
        assert!(body.contains(&count_marker(5)));
        assert!(body.contains("5 log lines in the last 24h across 2 signature(s)"));
    }

    #[tokio::test]
    async fn a_flood_opens_at_most_max_new() {
        let groups = (0..20).map(|i| group(&format!("{i:x}0"), 10, i)).collect();
        let actions = plan(&Fake::default(), groups, &cfg(5)).await.unwrap();
        assert_eq!(actions.len(), 5);
        let Action::Create { key, labels, .. } = &actions[0] else {
            panic!("expected a create");
        };
        assert_eq!(key, "kbve-web/130", "the most sessions goes first");
        assert_eq!(labels, "type::bug,priority::medium,area::apps");
    }

    #[tokio::test]
    async fn existing_issues_are_noted_or_reopened_by_the_rules() {
        let mut fake = Fake::default();
        let open = format!(
            "{}\n{}",
            fingerprint_marker("kbve-web/a1"),
            count_marker(10)
        );
        fake.issues
            .insert("kbve-web/a1".into(), issue(1, "opened", &open, None));
        fake.issues
            .insert("kbve-web/b2".into(), issue(2, "opened", &open, None));
        fake.notes
            .insert(2, vec![format!("{}\n", count_marker(30))]);
        fake.issues.insert(
            "kbve-web/c3".into(),
            issue(3, "closed", "", Some("2026-10-31T08:00:00.000Z")),
        );
        fake.issues.insert(
            "kbve-web/d4".into(),
            issue(4, "closed", "", Some("2026-10-31T10:00:00.000Z")),
        );
        let groups = vec![
            group("a1", 20, 3),
            group("b2", 50, 3),
            group("c3", 9, 3),
            group("d4", 9, 3),
        ];
        let actions = plan(&fake, groups, &cfg(0)).await.unwrap();
        let summaries: Vec<_> = actions.iter().map(Action::summary).collect();
        assert_eq!(summaries, ["note #1 kbve-web/a1", "reopen #3 kbve-web/c3"]);
        assert!(actions[1].body().starts_with(&count_marker(9)));
    }

    #[test]
    fn a_refusal_carries_no_credential() {
        let secret = "x1Y".repeat(8);
        let reason = format!(
            "Remote file `https://bot:{secret}@example.com/ci.yml?private_token={secret}` \
             could not be fetched with glpat-{secret}"
        );
        let answer = json!({ "data": { "project": { "pipeline": {
            "totalJobs": 0, "failureReason": null,
            "errorMessages": { "nodes": [{ "content": reason }] },
        } } } });
        assert_eq!(
            refusal(answer).unwrap().as_deref(),
            Some(crate::mask::WITHHELD)
        );
        let refused = json!({ "errors": [{ "message": format!("bad gl\npat-{secret}") }] });
        let error = refusal(refused).unwrap_err().to_string();
        assert!(error.ends_with(crate::mask::WITHHELD), "not withheld");
    }
}
