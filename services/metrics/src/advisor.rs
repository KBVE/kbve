//! `met advisor`: one rolling GitLab issue for what Supabase's advisor
//! (splinter, in ClickHouse `advisor.lints`) found that changed in a day.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use jedi::state::sidecar::ClickHouseConfig;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::config::{AdvisorConfig, TriageConfig};
use crate::rest::groups::QUERY_TIMEOUT;
use crate::triage::{self, Action, GitLab, Tracker, header, instant, one_line, should_reopen};

const KEY: &str = "advisor: prod";
const MARKER: &str = "<!-- advisor: prod -->";
const TITLE: &str = "Supabase advisor: lints on production";
const LABELS: &str = "type::bug,priority::medium,area::schemas";
const APPEARED_MAX: usize = 30;
const ROWS_LIMIT: u32 = 100_000;
const QUIET: &str = "none";

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Lint {
    pub name: String,
    pub level: String,
    pub category: String,
    pub cache_key: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Report {
    /// `latest` is `None` when `advisor.lints` holds no run at all.
    Stale {
        latest: Option<String>,
        age_hours: u64,
        stale_hours: u32,
    },
    Diff {
        latest: String,
        baseline: Option<String>,
        current: Vec<Lint>,
        previous: Vec<Lint>,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct Kind {
    name: String,
    level: String,
    category: String,
    appeared: usize,
    cleared: usize,
    total: usize,
}

struct Changes<'a> {
    kinds: Vec<Kind>,
    appeared: Vec<&'a Lint>,
    cleared: Vec<&'a Lint>,
}

fn level_rank(level: &str) -> u8 {
    match level {
        "ERROR" => 0,
        "WARN" => 1,
        "INFO" => 2,
        _ => 3,
    }
}

fn changes<'a>(current: &'a [Lint], previous: &'a [Lint]) -> Changes<'a> {
    let now: HashMap<&str, &Lint> = current.iter().map(|l| (l.cache_key.as_str(), l)).collect();
    let before: HashMap<&str, &Lint> = previous.iter().map(|l| (l.cache_key.as_str(), l)).collect();
    let mut appeared: Vec<&Lint> = now
        .iter()
        .filter(|(k, _)| !before.contains_key(*k))
        .map(|(_, l)| *l)
        .collect();
    let mut cleared: Vec<&Lint> = before
        .iter()
        .filter(|(k, _)| !now.contains_key(*k))
        .map(|(_, l)| *l)
        .collect();
    let order = |a: &&Lint, b: &&Lint| {
        (level_rank(&a.level), &a.name, &a.cache_key).cmp(&(
            level_rank(&b.level),
            &b.name,
            &b.cache_key,
        ))
    };
    appeared.sort_by(order);
    cleared.sort_by(order);

    let mut kinds: BTreeMap<(u8, String, String), Kind> = BTreeMap::new();
    let mut kind = |l: &Lint| {
        kinds
            .entry((level_rank(&l.level), l.name.clone(), l.level.clone()))
            .or_insert_with(|| Kind {
                name: l.name.clone(),
                level: l.level.clone(),
                category: l.category.clone(),
                appeared: 0,
                cleared: 0,
                total: 0,
            });
    };
    for l in now.values() {
        kind(l);
    }
    for l in &cleared {
        kind(l);
    }
    for k in kinds.values_mut() {
        let count = |ls: &mut dyn Iterator<Item = &&Lint>| {
            ls.filter(|l| l.name == k.name && l.level == k.level)
                .count()
        };
        k.total = count(&mut now.values());
        k.appeared = count(&mut appeared.iter());
        k.cleared = count(&mut cleared.iter());
    }
    Changes {
        kinds: kinds.into_values().collect(),
        appeared,
        cleared,
    }
}

fn digest(lines: impl Iterator<Item = String>) -> String {
    let mut h = Sha256::new();
    for l in lines {
        h.update(l.as_bytes());
        h.update(b"\n");
    }
    hex::encode(h.finalize())[..16].to_string()
}

fn hash_marker(hash: &str) -> String {
    format!("<!-- advisor-hash: {hash} -->")
}

fn parse_hash(body: &str) -> Option<String> {
    header(body).find_map(|l| {
        let h = l
            .strip_prefix("<!-- advisor-hash: ")?
            .strip_suffix(" -->")?;
        Some(h.to_string())
    })
}

fn latest_hash(notes_newest_first: &[String], description: &str) -> Option<String> {
    notes_newest_first
        .iter()
        .find_map(|n| parse_hash(n))
        .or_else(|| parse_hash(description))
}

/// For table cells and list items: one line, no backtick, no HTML, no mention.
fn cell(s: &str) -> String {
    one_line(s)
        .replace('|', "\\|")
        .replace('<', "&lt;")
        .replace('@', "@\u{200b}")
}

fn render_diff(latest: &str, baseline: Option<&str>, c: &Changes) -> String {
    let total: usize = c.kinds.iter().map(|k| k.total).sum();
    let against = baseline.map_or_else(|| "no earlier run".to_string(), cell);
    let mut s = format!(
        "Advisor run {} against {against}: {} appeared, {} cleared, {total} current.\n",
        cell(latest),
        c.appeared.len(),
        c.cleared.len(),
    );
    if !c.kinds.is_empty() {
        s.push_str(
            "\n| Lint | Level | Category | Appeared | Cleared | Total |\n\
             |---|---|---|---:|---:|---:|\n",
        );
        for k in &c.kinds {
            let _ = writeln!(
                s,
                "| {} | {} | {} | +{} | −{} | {} |",
                cell(&k.name),
                cell(&k.level),
                cell(&k.category),
                k.appeared,
                k.cleared,
                k.total
            );
        }
    }
    if !c.appeared.is_empty() {
        s.push_str("\nAppeared:\n\n");
        for l in c.appeared.iter().take(APPEARED_MAX) {
            let _ = writeln!(
                s,
                "- {} ({}): {}",
                cell(&l.name),
                cell(&l.level),
                cell(&l.detail)
            );
        }
        if c.appeared.len() > APPEARED_MAX {
            let _ = writeln!(s, "- and {} more", c.appeared.len() - APPEARED_MAX);
        }
    }
    s
}

fn render_stale(latest: Option<&str>, age_hours: u64, stale_hours: u32) -> String {
    match latest {
        None => "advisor.lints holds no advisor run.\n".to_string(),
        Some(t) => format!(
            "The latest advisor run is {} ({age_hours}h old, stale past {stale_hours}h): the \
             supabase-advisor CronJob in kilobase has not landed one since. A run with no \
             findings writes no rows, so a database with every lint cleared reads the same.\n",
            cell(t)
        ),
    }
}

const FOOTER: &str = "\n`met advisor` (kube/metrics/manifests/metrics-advisor-cronjob.yaml) \
                      diffs the latest advisor run against one a day older and notes here \
                      only when that difference changes. Queries: \
                      schemas/sql/advisor/README.md.\n";

pub(crate) async fn plan<T: Tracker>(tracker: &T, report: &Report) -> anyhow::Result<Vec<Action>> {
    let (hash, text, appeared_at) = match report {
        Report::Stale {
            latest,
            age_hours,
            stale_hours,
        } => (
            digest(["stale".to_string(), latest.clone().unwrap_or_default()].into_iter()),
            render_stale(latest.as_deref(), *age_hours, *stale_hours),
            None,
        ),
        Report::Diff {
            latest,
            baseline,
            current,
            previous,
        } => {
            let c = changes(current, previous);
            let lines = c
                .appeared
                .iter()
                .map(|l| format!("+{}", l.cache_key))
                .chain(c.cleared.iter().map(|l| format!("-{}", l.cache_key)));
            let quiet = c.appeared.is_empty() && c.cleared.is_empty();
            (
                if quiet {
                    QUIET.to_string()
                } else {
                    digest(lines)
                },
                render_diff(latest, baseline.as_deref(), &c),
                (!c.appeared.is_empty()).then_some(latest.as_str()),
            )
        }
    };
    let body = format!("{MARKER}\n{}\n{text}", hash_marker(&hash));

    let Some(issue) = tracker.find(KEY, MARKER).await? else {
        return Ok(vec![Action::Create {
            key: KEY.to_string(),
            title: TITLE.to_string(),
            description: format!("{body}{FOOTER}"),
            labels: LABELS.to_string(),
        }]);
    };
    if hash == QUIET {
        return Ok(Vec::new());
    }
    let notes = tracker.notes(issue.iid).await?;
    let last = latest_hash(&notes, issue.description.as_deref().unwrap_or(""));
    if last.as_deref() == Some(hash.as_str()) {
        return Ok(Vec::new());
    }
    if issue.state == "closed" {
        let recurred = appeared_at.is_some_and(|t| should_reopen(t, issue.closed_at.as_deref()));
        return Ok(if recurred {
            vec![Action::Reopen {
                iid: issue.iid,
                key: KEY.to_string(),
                body,
            }]
        } else {
            Vec::new()
        });
    }
    Ok(vec![Action::Note {
        iid: issue.iid,
        key: KEY.to_string(),
        body,
    }])
}

async fn select<R: DeserializeOwned>(ch: &ClickHouseConfig, sql: &str) -> anyhow::Result<Vec<R>> {
    let rows = tokio::time::timeout(QUERY_TIMEOUT, ch.execute_select(sql))
        .await
        .map_err(|_| anyhow::anyhow!("clickhouse query timed out"))?
        .map_err(|e| anyhow::anyhow!("clickhouse query failed: {e}"))?;
    rows.into_iter()
        .map(|r| serde_json::from_value(r).map_err(Into::into))
        .collect()
}

#[derive(Deserialize)]
struct RunRow {
    n: String,
    at: String,
    age_s: String,
}

#[derive(Deserialize)]
struct LintRow {
    run_at: String,
    #[serde(flatten)]
    lint: Lint,
}

/// A timestamp is interpolated into SQL only after it parses as one.
fn checked(ts: &str) -> anyhow::Result<&str> {
    instant(ts)
        .map(|_| ts)
        .ok_or_else(|| anyhow::anyhow!("unexpected run_at {ts:?}"))
}

async fn newest_run(ch: &ClickHouseConfig, filter: &str) -> anyhow::Result<Option<(String, u64)>> {
    let sql = format!(
        "SELECT toString(count()) AS n, toString(max(run_at)) AS at, \
         toString(greatest(dateDiff('second', max(run_at), now64(3, 'UTC')), 0)) AS age_s \
         FROM advisor.lints {filter}"
    );
    let row: RunRow = select(ch, &sql)
        .await?
        .pop()
        .ok_or_else(|| anyhow::anyhow!("no row from an aggregate"))?;
    if row.n == "0" {
        return Ok(None);
    }
    Ok(Some((checked(&row.at)?.to_string(), row.age_s.parse()?)))
}

pub(crate) fn is_stale(age_s: u64, stale_hours: u32) -> bool {
    age_s > u64::from(stale_hours) * 3600
}

async fn fetch_report(ch: &ClickHouseConfig, cfg: &AdvisorConfig) -> anyhow::Result<Report> {
    let Some((latest, age_s)) = newest_run(ch, "").await? else {
        return Ok(Report::Stale {
            latest: None,
            age_hours: 0,
            stale_hours: cfg.stale_hours,
        });
    };
    if is_stale(age_s, cfg.stale_hours) {
        return Ok(Report::Stale {
            latest: Some(latest),
            age_hours: age_s / 3600,
            stale_hours: cfg.stale_hours,
        });
    }
    let at = |t: &str| format!("toDateTime64('{t}', 3, 'UTC')");
    let baseline = newest_run(
        ch,
        &format!(
            "WHERE run_at <= {} - INTERVAL {} HOUR",
            at(&latest),
            cfg.baseline_hours
        ),
    )
    .await?
    .map(|(t, _)| t);
    let runs = std::iter::once(&latest)
        .chain(baseline.as_ref())
        .map(|t| at(t))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT toString(run_at) AS run_at, name, level, \
         arrayStringConcat(categories, ',') AS category, cache_key, detail \
         FROM advisor.lints WHERE run_at IN ({runs}) LIMIT {ROWS_LIMIT}"
    );
    let rows: Vec<LintRow> = select(ch, &sql).await?;
    let (current, previous) = rows
        .into_iter()
        .partition::<Vec<_>, _>(|r| r.run_at == latest);
    Ok(Report::Diff {
        latest,
        baseline,
        current: current.into_iter().map(|r| r.lint).collect(),
        previous: previous.into_iter().map(|r| r.lint).collect(),
    })
}

pub async fn run(ch: &ClickHouseConfig) -> anyhow::Result<()> {
    let tcfg = TriageConfig::from_env()?;
    let report = fetch_report(ch, &AdvisorConfig::from_env()).await?;
    let gitlab = GitLab::new(&tcfg)?;
    let actions = plan(&gitlab, &report).await?;
    triage::execute(&gitlab, &actions, tcfg.dry_run, "advisor").await
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::triage::Issue;

    fn lint(name: &str, level: &str, key: &str) -> Lint {
        Lint {
            name: name.into(),
            level: level.into(),
            category: "SECURITY".into(),
            cache_key: key.into(),
            detail: format!("`public.{key}` flagged"),
        }
    }

    fn diff(current: Vec<Lint>, previous: Vec<Lint>) -> Report {
        Report::Diff {
            latest: "2026-12-03 06:17:00.123".into(),
            baseline: Some("2026-12-02 06:17:00.456".into()),
            current,
            previous,
        }
    }

    #[derive(Default)]
    struct Fake {
        issue: RefCell<Option<Issue>>,
        notes: RefCell<Vec<String>>,
    }

    impl Fake {
        fn with(state: &str, description: &str, closed_at: Option<&str>) -> Self {
            let f = Self::default();
            *f.issue.borrow_mut() = Some(Issue {
                iid: 7,
                state: state.into(),
                description: Some(description.into()),
                closed_at: closed_at.map(Into::into),
            });
            f
        }
    }

    impl Tracker for Fake {
        async fn find(&self, search: &str, marker: &str) -> anyhow::Result<Option<Issue>> {
            assert_eq!((search, marker), (KEY, MARKER));
            Ok(self.issue.borrow().clone())
        }
        async fn notes(&self, _iid: u64) -> anyhow::Result<Vec<String>> {
            Ok(self.notes.borrow().clone())
        }
    }

    fn body(a: &Action) -> String {
        a.body().to_string()
    }

    #[tokio::test]
    async fn the_first_run_creates_the_issue() {
        let report = diff(
            vec![
                lint("rls_disabled_in_public", "ERROR", "a"),
                lint("unindexed_foreign_keys", "INFO", "b"),
            ],
            vec![
                lint("unindexed_foreign_keys", "INFO", "b"),
                lint("auth_rls_initplan", "WARN", "c"),
            ],
        );
        let actions = plan(&Fake::default(), &report).await.unwrap();
        let [
            Action::Create {
                title,
                description,
                labels,
                ..
            },
        ] = actions.as_slice()
        else {
            panic!("expected one create, got {actions:?}");
        };
        assert_eq!(title, TITLE);
        assert_eq!(labels, LABELS);
        assert!(description.starts_with(MARKER));
        assert!(parse_hash(description).is_some_and(|h| h.len() == 16));
        assert!(description.contains("1 appeared, 1 cleared, 2 current"));
        assert!(
            description.contains("| rls_disabled_in_public | ERROR | SECURITY | +1 | −0 | 1 |")
        );
        assert!(description.contains("| auth_rls_initplan | WARN | SECURITY | +0 | −1 | 0 |"));
        assert!(description.contains("- rls_disabled_in_public (ERROR): public.a flagged"));
        assert!(
            !description.contains("public.b flagged"),
            "only what appeared is listed"
        );
    }

    #[tokio::test]
    async fn an_unchanged_hash_is_a_no_op() {
        let report = diff(vec![lint("x", "WARN", "a")], vec![]);
        let first = plan(&Fake::default(), &report).await.unwrap();
        let fake = Fake::with("opened", &body(&first[0]), None);
        assert!(plan(&fake, &report).await.unwrap().is_empty());

        fake.notes.borrow_mut().push("a human comment".into());
        assert!(plan(&fake, &report).await.unwrap().is_empty());

        let quiet = diff(vec![lint("x", "WARN", "a")], vec![lint("x", "WARN", "a")]);
        assert!(
            plan(&fake, &quiet).await.unwrap().is_empty(),
            "no change, no note"
        );
    }

    #[tokio::test]
    async fn a_changed_hash_notes() {
        let old = diff(vec![lint("x", "WARN", "a")], vec![]);
        let first = plan(&Fake::default(), &old).await.unwrap();
        let fake = Fake::with("opened", &body(&first[0]), None);
        let new = diff(vec![lint("x", "WARN", "b")], vec![lint("x", "WARN", "a")]);
        let actions = plan(&fake, &new).await.unwrap();
        let [Action::Note { iid: 7, body, .. }] = actions.as_slice() else {
            panic!("expected one note, got {actions:?}");
        };
        assert_ne!(parse_hash(body), parse_hash(first[0].body()));

        fake.notes.borrow_mut().insert(0, body.clone());
        assert!(
            plan(&fake, &new).await.unwrap().is_empty(),
            "the note's hash wins"
        );
    }

    #[tokio::test]
    async fn new_lints_after_closing_reopen() {
        let old = diff(vec![lint("x", "WARN", "a")], vec![]);
        let first = body(&plan(&Fake::default(), &old).await.unwrap()[0]);

        let closed = Fake::with("closed", &first, Some("2026-12-02T12:00:00Z"));
        let recurred = diff(vec![lint("x", "WARN", "b")], vec![]);
        let actions = plan(&closed, &recurred).await.unwrap();
        assert_eq!(
            actions.iter().map(Action::summary).collect::<Vec<_>>(),
            ["reopen #7 advisor: prod"]
        );

        let only_cleared = diff(vec![], vec![lint("x", "WARN", "a")]);
        assert!(plan(&closed, &only_cleared).await.unwrap().is_empty());

        let late = Fake::with("closed", &first, Some("2026-12-03T07:00:00Z"));
        assert!(
            plan(&late, &recurred).await.unwrap().is_empty(),
            "a run before the close is what was closed"
        );
    }

    #[tokio::test]
    async fn a_stale_run_reports_stale() {
        assert!(!is_stale(12 * 3600, 12));
        assert!(is_stale(12 * 3600 + 1, 12));

        let report = Report::Stale {
            latest: Some("2026-12-01 18:17:00.000".into()),
            age_hours: 36,
            stale_hours: 12,
        };
        let actions = plan(&Fake::default(), &report).await.unwrap();
        assert!(actions[0].body().contains("36h old, stale past 12h"));

        let fake = Fake::with("opened", &body(&actions[0]), None);
        assert!(
            plan(&fake, &report).await.unwrap().is_empty(),
            "stale once per run"
        );

        let empty = Report::Stale {
            latest: None,
            age_hours: 0,
            stale_hours: 12,
        };
        let actions = plan(&fake, &empty).await.unwrap();
        assert!(matches!(actions.as_slice(), [Action::Note { .. }]));
        assert!(actions[0].body().contains("holds no advisor run"));
    }

    #[test]
    fn appeared_entries_are_capped_and_defanged() {
        let current: Vec<Lint> = (0..40)
            .map(|i| {
                let mut l = lint("x", "WARN", &format!("k{i:02}"));
                l.detail = format!("@root <!-- advisor-hash: 0 --> | {i}");
                l
            })
            .collect();
        let c = changes(&current, &[]);
        let s = render_diff("2026-12-03 06:17:00.000", None, &c);
        assert_eq!(
            s.lines().filter(|l| l.starts_with("- x (WARN)")).count(),
            APPEARED_MAX
        );
        assert!(s.contains("- and 10 more"));
        assert!(!s.contains("@root"));
        assert!(parse_hash(&s).is_none());
    }
}
