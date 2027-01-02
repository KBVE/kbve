//! Error groups as issues of the public repository.
//!
//! Anyone can read them and a client chooses what it reports, so a ticket is made of fixed
//! words and checked values only. What was logged stays in the dashboard.

use std::time::Duration;

use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::{PublicConfig, PublicMode};
use crate::triage::{Group, instant, one_line, safe_project, should_reopen};

const LABEL: &str = "auto::metrics";
const TIMEOUT: Duration = Duration::from_secs(30);
/// GitHub asks for a second between writes.
const PAUSE: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const BEGIN: &str = "<!-- metrics:begin -->";
const END: &str = "<!-- metrics:end -->";

/// What a client may call itself, and the area its tickets get.
const PROJECTS: &[(&str, &str)] = &[
    ("arpg", "area::apps"),
    ("astro-kbve", "area::apps"),
    ("chuckrpg", "area::chuckrpg"),
    ("cityvote", "area::apps"),
    ("discordsh", "area::apps"),
    ("herbmail", "area::apps"),
    ("kbve-desktop", "area::apps"),
    ("memesh", "area::apps"),
    ("psx", "area::chuckrpg"),
    ("rareicon", "area::rareicon"),
    ("rareicon-web", "area::rareicon"),
    ("rentearth", "area::rentearth"),
    ("rentearth-web", "area::rentearth"),
    ("supportdate", "area::apps"),
];

/// Any other name a client gives its error is shown as `Error`.
const KINDS: &[&str] = &[
    "AbortError",
    "AggregateError",
    "ChunkLoadError",
    "DataCloneError",
    "EvalError",
    "InvalidStateError",
    "NetworkError",
    "NotAllowedError",
    "NotFoundError",
    "NotSupportedError",
    "QuotaExceededError",
    "RangeError",
    "ReferenceError",
    "SecurityError",
    "SyntaxError",
    "TimeoutError",
    "TypeError",
    "URIError",
    "panic",
];

/// Build output. A failed run is on GitHub already.
const BUILDS: &[&str] = &["arc-dbmate", "arc-runners", "gitlab-ci"];

/// Only the step is told, and a ticket is only touched when it rises.
const STEPS: &[u64] = &[
    10, 30, 100, 300, 1_000, 3_000, 10_000, 30_000, 100_000, 300_000, 1_000_000,
];

fn step(events: u64) -> usize {
    STEPS.iter().take_while(|s| events >= **s).count()
}

fn volume(step: usize) -> String {
    match step {
        0 => format!("fewer than {} a day", STEPS[0]),
        n => format!("{} or more a day", STEPS[n - 1]),
    }
}

/// The day of a timestamp that is one.
fn day(ts: &str) -> &str {
    match instant(ts) {
        Some(_) => &ts.trim()[..10],
        None => "unknown",
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Report {
    key: String,
    title: String,
    source: String,
    kind: &'static str,
    area: &'static str,
    step: usize,
    first_seen: String,
    last_seen: String,
}

impl Report {
    /// `None` for a build and for a client nobody here knows.
    fn of(g: &Group) -> Option<Self> {
        let hash = g.fingerprint.as_str();
        if !safe_project(&g.project)
            || hash.is_empty()
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || (g.pod_log && BUILDS.contains(&g.project.as_str()))
        {
            return None;
        }
        let (source, kind, area) = if g.pod_log {
            let service = g.error_type.trim();
            let source = if safe_project(service) {
                format!("{}/{service}", g.project)
            } else {
                g.project.clone()
            };
            (source, "error log", "area::kube")
        } else {
            let (name, area) = PROJECTS.iter().find(|(p, _)| *p == g.project)?;
            let kind = KINDS
                .iter()
                .find(|k| **k == g.error_type.trim())
                .unwrap_or(&"Error");
            (name.to_string(), *kind, *area)
        };
        let short = &hash[..hash.len().min(8)];
        Some(Self {
            key: g.key(),
            title: format!("{source}: recurring {kind} ({short})"),
            source,
            kind,
            area,
            step: step(g.events),
            first_seen: g.first_seen.clone(),
            last_seen: g.last_seen.clone(),
        })
    }

    fn block(&self) -> String {
        format!(
            "{BEGIN}\n{}\n{}\n\n\
             - **Where:** `{}`\n\
             - **What:** {}\n\
             - **How often:** {}\n\
             - **First seen:** {}\n\
             - **Last seen:** {}\n\
             - **Details, for staff:** the line `public ticket` with `{}` in \
             https://kbve.com/dashboard/clickhouse/\n\n\
             This repository is public, so the message itself is not here. Please do not paste \
             logs, addresses or names into this ticket.\n{END}",
            marker(&self.key),
            step_marker(self.step),
            self.source,
            self.kind,
            volume(self.step),
            day(&self.first_seen),
            day(&self.last_seen),
            self.key,
        )
    }
}

fn marker(key: &str) -> String {
    format!("<!-- metrics-fingerprint: {key} -->")
}

fn step_marker(step: usize) -> String {
    format!("<!-- metrics-step: {step} -->")
}

#[derive(Debug, Clone, Deserialize)]
struct Author {
    login: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Ticket {
    number: u64,
    state: String,
    #[serde(default)]
    state_reason: Option<String>,
    #[serde(default)]
    closed_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    user: Author,
    #[serde(default)]
    pull_request: Option<Value>,
}

impl Ticket {
    /// Our part of the text and what follows it, which is a person's.
    fn parts(&self) -> Option<(&str, &str)> {
        self.body
            .as_deref()?
            .trim_start()
            .strip_prefix(BEGIN)?
            .split_once(END)
    }

    fn is_for(&self, key: &str) -> bool {
        let wanted = marker(key);
        self.parts()
            .is_some_and(|(ours, _)| ours.lines().any(|l| l.trim() == wanted))
    }

    fn step(&self) -> usize {
        self.parts()
            .and_then(|(ours, _)| {
                ours.lines().find_map(|l| {
                    l.trim()
                        .strip_prefix("<!-- metrics-step: ")?
                        .strip_suffix(" -->")?
                        .parse()
                        .ok()
                })
            })
            .unwrap_or(0)
    }

    fn with(&self, block: &str) -> String {
        format!("{block}{}", self.parts().map_or("", |(_, rest)| rest))
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Change {
    Open {
        key: String,
        title: String,
        body: String,
        area: &'static str,
    },
    /// Rewrites our part of the text, which notifies nobody.
    Update {
        key: String,
        number: u64,
        body: String,
    },
    Reopen {
        key: String,
        number: u64,
        body: String,
        comment: String,
    },
}

impl Change {
    fn key(&self) -> &str {
        match self {
            Self::Open { key, .. } | Self::Update { key, .. } | Self::Reopen { key, .. } => key,
        }
    }
}

/// `tickets` are those this account opened under [`LABEL`]: a stranger's with a copied marker
/// is none of ours.
fn plan(reports: Vec<Report>, tickets: &[Ticket], cfg: &PublicConfig) -> Vec<Change> {
    let mut open = tickets.iter().filter(|t| t.state == "open").count();
    let mut new = 0;
    let mut changes = Vec::new();
    for r in reports {
        match tickets.iter().find(|t| t.is_for(&r.key)) {
            None if new < cfg.max_new && open < cfg.max_open => {
                new += 1;
                open += 1;
                changes.push(Change::Open {
                    body: r.block(),
                    key: r.key,
                    title: r.title,
                    area: r.area,
                });
            }
            None => tracing::info!(key = %r.key, new, open, "error group deferred"),
            Some(t) if t.state == "open" => {
                if r.step > t.step() {
                    changes.push(Change::Update {
                        number: t.number,
                        body: t.with(&r.block()),
                        key: r.key,
                    });
                }
            }
            // Closed as "not planned" is a person's word that it may go on.
            Some(t) if matches!(t.state_reason.as_deref(), Some("not_planned" | "duplicate")) => {}
            Some(t) => {
                if should_reopen(&r.last_seen, t.closed_at.as_deref()) {
                    changes.push(Change::Reopen {
                        number: t.number,
                        body: t.with(&r.block()),
                        comment: format!(
                            "Seen again on {}, after this was closed.",
                            day(&r.last_seen)
                        ),
                        key: r.key,
                    });
                }
            }
        }
    }
    changes
}

struct GitHub {
    http: reqwest::Client,
    api: String,
    repo: String,
    token: String,
}

impl GitHub {
    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> anyhow::Result<reqwest::Response> {
        let mut waited = false;
        loop {
            let mut req = self
                .http
                .request(method.clone(), format!("{}{path}", self.api))
                .header(USER_AGENT, "kbve-metrics")
                .header(ACCEPT, "application/vnd.github+json")
                .bearer_auth(&self.token);
            if let Some(body) = body {
                req = req.json(body);
            }
            let resp = req.send().await.map_err(reqwest::Error::without_url)?;
            let status = resp.status();
            if status.is_success() {
                return Ok(resp);
            }
            let after = resp
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .map(Duration::from_secs);
            let limited = status == StatusCode::TOO_MANY_REQUESTS || after.is_some();
            let wait = after.unwrap_or(LONGEST_WAIT);
            if limited && !waited && wait <= LONGEST_WAIT {
                waited = true;
                tokio::time::sleep(wait).await;
                continue;
            }
            // Its answer may quote the request, so only the status is told.
            anyhow::bail!("github answered {status}");
        }
    }

    async fn tickets(&self) -> anyhow::Result<Vec<Ticket>> {
        let me: Author = self.send(Method::GET, "/user", None).await?.json().await?;
        let mut all: Vec<Ticket> = Vec::new();
        for page in 1.. {
            let path = format!(
                "/repos/{}/issues?state=all&labels={LABEL}&creator={}&per_page=100&page={page}",
                self.repo, me.login
            );
            let some: Vec<Ticket> = self.send(Method::GET, &path, None).await?.json().await?;
            let last = some.len() < 100;
            all.extend(some);
            if last {
                break;
            }
        }
        all.retain(|t| t.pull_request.is_none() && t.user.login == me.login);
        Ok(all)
    }

    async fn apply(&self, change: &Change) -> anyhow::Result<()> {
        let issues = format!("/repos/{}/issues", self.repo);
        match change {
            Change::Open {
                title, body, area, ..
            } => {
                let new = json!({ "title": title, "body": body,
                    "labels": [LABEL, "type::bug", "priority::medium", area] });
                self.send(Method::POST, &issues, Some(&new)).await?;
            }
            Change::Update { number, body, .. } => {
                let path = format!("{issues}/{number}");
                self.send(Method::PATCH, &path, Some(&json!({ "body": body })))
                    .await?;
            }
            Change::Reopen {
                number,
                body,
                comment,
                ..
            } => {
                let path = format!("{issues}/{number}");
                self.send(
                    Method::PATCH,
                    &path,
                    Some(&json!({ "state": "open", "body": body })),
                )
                .await?;
                let path = format!("{path}/comments");
                self.send(Method::POST, &path, Some(&json!({ "body": comment })))
                    .await?;
            }
        }
        Ok(())
    }
}

/// `groups` come most urgent first.
pub(crate) async fn run(groups: &[Group], cfg: &PublicConfig) -> anyhow::Result<()> {
    let reports: Vec<Report> = groups.iter().filter_map(Report::of).collect();
    if reports.len() < groups.len() {
        tracing::warn!(
            skipped = groups.len() - reports.len(),
            "error groups of builds and unknown clients not filed"
        );
    }
    let github = match &cfg.token {
        Some(token) => Some(GitHub {
            http: reqwest::Client::builder().timeout(TIMEOUT).build()?,
            api: cfg.api.clone(),
            repo: cfg.repo.clone(),
            token: token.clone(),
        }),
        None if cfg.mode == PublicMode::On => anyhow::bail!("GITHUB_TOKEN is required"),
        None => None,
    };
    let tickets = match &github {
        Some(g) => g.tickets().await?,
        None => Vec::new(),
    };
    let changes = plan(reports, &tickets, cfg);
    let mut failed = 0;
    for change in &changes {
        if let Some(g) = groups.iter().find(|g| g.key() == change.key()) {
            // At warn, as info lines are not kept.
            tracing::warn!(key = change.key(), seen = %one_line(&g.message()), "public ticket");
        }
        match &github {
            Some(g) if cfg.mode == PublicMode::On => {
                if let Err(e) = g.apply(change).await {
                    failed += 1;
                    tracing::error!(error = %e, "ticket not written");
                }
                tokio::time::sleep(PAUSE).await;
            }
            // Printed bare, the name of an error would be read back from the log as an error.
            _ => tracing::info!(?change, "dry run"),
        }
    }
    tracing::info!(changes = changes.len(), failed, mode = ?cfg.mode, "public tickets done");
    if failed > 0 {
        anyhow::bail!("{failed} of {} tickets not written", changes.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const HASH: &str = "00c0ffee00c0ffee";
    const SECRET: &str = "jane@example.com";

    fn group(project: &str, kind: &str, events: u64) -> Group {
        Group {
            project: project.into(),
            fingerprint: HASH.into(),
            error_type: kind.into(),
            message: format!("{SECRET} at 10.1.2.3"),
            events,
            sessions: 4,
            first_seen: "2027-01-01 01:02:03.000".into(),
            last_seen: "2027-01-03 04:05:06.000".into(),
            pod_log: false,
            sample: format!("{SECRET} sample"),
        }
    }

    fn pod(namespace: &str, service: &str) -> Group {
        Group {
            pod_log: true,
            ..group(namespace, service, 500)
        }
    }

    fn cfg(mode: PublicMode, api: &str) -> PublicConfig {
        PublicConfig {
            mode,
            token: Some("t".into()),
            api: api.into(),
            repo: "o/r".into(),
            max_new: 2,
            max_open: 3,
            min_events: 10,
            min_lines: 100,
        }
    }

    fn report(events: u64) -> Report {
        Report::of(&group("arpg", "TypeError", events)).unwrap()
    }

    fn ticket(state: &str, body: String) -> Ticket {
        Ticket {
            number: 7,
            state: state.into(),
            state_reason: None,
            closed_at: None,
            body: Some(body),
            user: Author {
                login: "bot".into(),
            },
            pull_request: None,
        }
    }

    fn planned(reports: Vec<Report>, tickets: &[Ticket]) -> Vec<Change> {
        plan(reports, tickets, &cfg(PublicMode::On, ""))
    }

    #[test]
    fn nothing_that_was_logged_is_in_a_ticket() {
        let hostile = Group {
            first_seen: format!("{SECRET} 2027"),
            ..group("arpg", SECRET, 12)
        };
        let odd_service = pod("kbve", SECRET);
        for g in [hostile, odd_service] {
            let r = Report::of(&g).unwrap();
            let text = format!("{}\n{}", r.title, r.block());
            for private in ["jane", "example.com", "10.1.2.3", "sample", "04:05", "500"] {
                assert!(!text.contains(private), "{private} in {text}");
            }
        }
    }

    #[test]
    fn a_ticket_says_where_what_how_often_and_when() {
        let r = report(12);
        assert_eq!(r.title, "arpg: recurring TypeError (00c0ffee)");
        let text = r.block();
        for said in [
            "- **Where:** `arpg`",
            "- **What:** TypeError",
            "- **How often:** 10 or more a day",
            "- **First seen:** 2027-01-01",
            "- **Last seen:** 2027-01-03",
        ] {
            assert!(text.contains(said), "{said} not in {text}");
        }
        assert_eq!(
            Report::of(&pod("kbve", "envoy")).unwrap().source,
            "kbve/envoy"
        );
    }

    #[test]
    fn a_build_an_unknown_client_and_an_odd_fingerprint_are_not_filed() {
        assert!(Report::of(&pod("gitlab-ci", "build")).is_none());
        assert!(Report::of(&group("buy-my-thing", "TypeError", 99)).is_none());
        let odd = Group {
            fingerprint: "--> hello".into(),
            ..group("arpg", "TypeError", 99)
        };
        assert!(Report::of(&odd).is_none());
    }

    #[test]
    fn new_tickets_stop_at_both_caps() {
        let many = |n: usize| -> Vec<Report> {
            (0..n)
                .map(|i| Report {
                    key: format!("arpg/{i}"),
                    ..report(12)
                })
                .collect()
        };
        assert_eq!(planned(many(5), &[]).len(), 2);
        let other = ticket("open", String::new());
        assert_eq!(planned(many(5), &[other.clone(), other.clone()]).len(), 1);
        assert!(planned(many(5), &[other.clone(), other.clone(), other]).is_empty());
    }

    #[test]
    fn an_open_ticket_is_rewritten_only_on_a_rise_and_keeps_what_people_wrote() {
        let old = ticket(
            "open",
            format!("{}\n\nA person's words", report(12).block()),
        );
        assert!(planned(vec![report(29)], std::slice::from_ref(&old)).is_empty());
        assert!(planned(vec![report(3)], std::slice::from_ref(&old)).is_empty());
        let changes = planned(vec![report(31)], &[old]);
        let [
            Change::Update {
                body, number: 7, ..
            },
        ] = changes.as_slice()
        else {
            panic!("{changes:?}");
        };
        assert!(body.contains("30 or more a day"));
        assert!(body.ends_with("\n\nA person's words"));
    }

    #[test]
    fn a_closed_ticket_opens_again_only_when_it_was_meant_to_be_fixed() {
        let closed = |reason: &str, at: &str| Ticket {
            state_reason: Some(reason.into()),
            closed_at: Some(at.into()),
            ..ticket("closed", report(12).block())
        };
        let before = "2027-01-02T00:00:00Z";
        let changes = planned(vec![report(12)], &[closed("completed", before)]);
        assert!(matches!(changes.as_slice(), [Change::Reopen { .. }]));
        for quiet in [
            closed("completed", "2027-01-04T00:00:00Z"),
            closed("not_planned", before),
            closed("duplicate", before),
        ] {
            assert!(planned(vec![report(12)], &[quiet]).is_empty());
        }
    }

    type Calls = Arc<Mutex<Vec<(String, String)>>>;

    /// GitHub with one stranger's ticket that copies our marker. The first write is refused.
    async fn github() -> (String, Calls) {
        let calls = Calls::default();
        let seen = calls.clone();
        let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
            let seen = seen.clone();
            async move {
                let (method, path) = (req.method().to_string(), req.uri().path().to_string());
                let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap();
                let body = String::from_utf8(body.to_vec()).unwrap();
                let mut seen = seen.lock().unwrap();
                let write = method != "GET";
                seen.push((format!("{method} {path}"), body));
                let writes = seen.iter().filter(|(c, _)| !c.starts_with("GET")).count();
                if write && writes == 1 {
                    return (
                        StatusCode::FORBIDDEN,
                        [("retry-after", "0")],
                        "{}".to_string(),
                    );
                }
                let answer = match path.as_str() {
                    "/user" => json!({ "login": "bot" }),
                    _ if write => json!({}),
                    _ => json!([{ "number": 1, "state": "open", "user": { "login": "stranger" },
                        "body": report(12).block() }]),
                };
                (StatusCode::OK, [("x-none", "0")], answer.to_string())
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (url, calls)
    }

    #[tokio::test]
    async fn a_refused_write_is_repeated_and_a_strangers_ticket_is_not_ours() {
        let (url, calls) = github().await;
        let groups = [group("arpg", "TypeError", 12)];
        run(&groups, &cfg(PublicMode::On, &url)).await.unwrap();
        let calls = calls.lock().unwrap();
        let writes: Vec<_> = calls
            .iter()
            .filter(|(c, _)| !c.starts_with("GET"))
            .collect();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0], writes[1]);
        assert_eq!(writes[0].0, "POST /repos/o/r/issues");
        assert!(writes[0].1.contains("auto::metrics"));
        assert!(!writes[0].1.contains(SECRET));
    }

    #[tokio::test]
    async fn a_dry_run_writes_nothing() {
        let (url, calls) = github().await;
        let groups = [group("arpg", "TypeError", 12)];
        run(&groups, &cfg(PublicMode::DryRun, &url)).await.unwrap();
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .all(|(c, _)| c.starts_with("GET"))
        );
    }
}
