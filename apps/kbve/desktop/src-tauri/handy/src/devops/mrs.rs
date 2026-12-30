//! The open merge requests and the step each one needs next, finishing before starting.

use super::agent_refs::{parse_ref, RefKind};
use super::forge;
use super::tmux;
use chrono::{DateTime, Utc};

/// An MR outside the handy workflow touched this recently belongs to whoever touched it.
const OTHERS_QUIET_SECS: i64 = 2 * 3600;

/// An MR the owner checks before it merges; the merge gate refuses it too.
pub const HOLD_LABEL: &str = "hold::owner";

/// Production SQL: the owner merges it and plays dbmate-up, never a reviewer.
pub const OWNER_PATHS: [&str; 1] = ["schemas/sql/"];

pub fn owners_paths(paths: &[String]) -> bool {
    paths
        .iter()
        .any(|p| OWNER_PATHS.iter().any(|o| p.starts_with(o)))
}

/// A clean, green MR that changes production SQL, for the owner to merge.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SqlMr {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub sha: String,
}

fn sql_file() -> Option<std::path::PathBuf> {
    Some(super::relay::state_dir().ok()?.join("sql-mrs.json"))
}

/// The SQL MRs the last triage left for the owner.
pub fn sql_for_owner() -> Vec<SqlMr> {
    sql_file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Whether the MR at `sha` changes production SQL, asked of GitLab once per commit.
fn changes_sql(repo: &str, number: u64, sha: &str, known: &[SqlMr]) -> bool {
    if known.iter().any(|m| m.number == number && m.sha == sha) {
        return true;
    }
    forge::changed_paths(repo, number).is_ok_and(|p| owners_paths(&p))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Merge,
    Fix(String),
    Review,
    Wait(String),
    /// The worker session on it.
    Held(String),
    Owner,
    Leave(String),
}

impl Step {
    pub fn actionable(&self) -> bool {
        matches!(self, Step::Merge | Step::Fix(_) | Step::Review)
    }

    fn word(&self) -> String {
        match self {
            Step::Merge => "merge".into(),
            Step::Fix(why) => format!("fix\t{why}"),
            Step::Review => "review".into(),
            Step::Wait(why) => format!("wait\t{why}"),
            Step::Held(session) => format!("wait\t{session} is on it"),
            Step::Owner => "owner".into(),
            Step::Leave(why) => format!("leave\t{why}"),
        }
    }
}

#[derive(Debug, Default)]
pub struct Facts {
    pub title: String,
    pub branch: String,
    pub labels: Vec<String>,
    pub quiet_secs: i64,
    pub held: Option<String>,
    pub trouble: Option<String>,
    pub pipeline: Option<(String, String)>,
    /// (sha, findings) of each kbve-review marker.
    pub reviews: Vec<(String, u32)>,
}

fn ours(branch: &str) -> bool {
    ["wt/issue-", "claude/", "agy/", "codex/", "openrouter/"]
        .iter()
        .any(|p| branch.starts_with(p))
}

pub fn step(f: &Facts) -> Step {
    let has = |l: &str| f.labels.iter().any(|x| x == l);
    if f.title.to_uppercase().contains("DO NOT MERGE") {
        return Step::Leave("marked do not merge".into());
    }
    if has("status::blocked") || has(HOLD_LABEL) {
        return Step::Owner;
    }
    if let Some(s) = &f.held {
        return Step::Held(s.clone());
    }
    if !ours(&f.branch) && f.quiet_secs < OTHERS_QUIET_SECS {
        return Step::Leave(format!(
            "another session touched it {}m ago",
            f.quiet_secs / 60
        ));
    }
    if let Some(t) = &f.trouble {
        return Step::Fix(format!("{t}: rebase onto main"));
    }
    match f.pipeline.as_ref().map(|(_, s)| s.as_str()) {
        Some("failed") => return Step::Fix("pipeline failed".into()),
        Some("running" | "pending" | "created" | "waiting_for_resource") => {
            return Step::Wait("pipeline running".into())
        }
        _ => {}
    }
    let head = f.pipeline.as_ref().map(|(sha, _)| sha.as_str());
    let on_head: Vec<u32> = f
        .reviews
        .iter()
        .filter(|(sha, _)| Some(sha.as_str()) == head)
        .map(|(_, n)| *n)
        .collect();
    if on_head.contains(&0) {
        return Step::Merge;
    }
    if !on_head.is_empty() || has("status::changes-requested") {
        return Step::Fix("review findings".into());
    }
    Step::Review
}

fn reviews(body: &str) -> Option<(String, u32)> {
    let at = body.find("<!-- kbve-review ")?;
    let tail = &body[at..];
    let field = |name: &str| -> Option<&str> {
        let from = tail.find(&format!("{name}="))? + name.len() + 1;
        tail[from..].split([' ', '-']).next()
    };
    Some((field("sha")?.to_string(), field("findings")?.parse().ok()?))
}

fn sessions_on(repo: &str) -> Result<Vec<(RefKind, u64, String)>, String> {
    Ok(tmux::list_sessions()?
        .into_iter()
        .filter_map(|s| {
            let (r, kind, n) = parse_ref(s.metadata.as_ref()?.issue_ref.as_deref()?)?;
            (r == repo).then_some((kind, n, s.name))
        })
        .collect())
}

pub fn triage(repo: &str) -> Result<Vec<(u64, String, Step)>, String> {
    let prs = forge::list_prs(repo, Some("open"), None, Some(100))?;
    let sessions = sessions_on(repo)?;
    let now = Utc::now();
    let known = sql_for_owner();
    let mut sql = Vec::new();
    let mut out = Vec::new();
    for pr in prs {
        let issue = forge::issue_of_branch(&pr.head_branch);
        let held = sessions
            .iter()
            .find(|(k, n, _)| {
                (*k == RefKind::Mr && *n == pr.number)
                    || (*k == RefKind::Issue && Some(*n) == issue)
            })
            .map(|(_, _, s)| s.clone());
        let quiet_secs = DateTime::parse_from_rfc3339(&pr.updated_at)
            .map_or(i64::MAX, |t| (now - t.with_timezone(&Utc)).num_seconds());
        let mut facts = Facts {
            title: pr.title.clone(),
            branch: pr.head_branch.clone(),
            labels: pr.labels.clone(),
            quiet_secs,
            held,
            ..Facts::default()
        };
        if facts.held.is_none() {
            facts.trouble = forge::merge_trouble(repo, pr.number).ok().flatten();
            facts.pipeline = forge::head_pipeline(repo, pr.number)
                .ok()
                .flatten()
                .map(|p| (p.sha, p.status));
            facts.reviews = forge::list_pr_comments(repo, pr.number)
                .unwrap_or_default()
                .iter()
                .filter_map(|c| reviews(&c.body))
                .collect();
        }
        let mut next = step(&facts);
        if next == Step::Merge {
            let sha = facts.pipeline.as_ref().map_or("", |(sha, _)| sha.as_str());
            if changes_sql(repo, pr.number, sha, &known) {
                next = Step::Owner;
                sql.push(SqlMr {
                    number: pr.number,
                    title: pr.title.clone(),
                    url: pr.url.clone(),
                    sha: sha.to_string(),
                });
            }
        }
        out.push((pr.number, pr.title, next));
    }
    if let Some(f) = sql_file() {
        let _ = std::fs::write(f, serde_json::to_vec(&sql).unwrap_or_default());
    }
    out.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
    Ok(out)
}

/// How long one triage serves every session that asks; each costs several API calls per MR.
const SHARED_FOR: std::time::Duration = std::time::Duration::from_secs(120);

pub fn report(repo: &str) -> Result<String, String> {
    let cache = super::relay::state_dir()
        .map_err(|e| e.to_string())?
        .join(format!("mrs-{}.txt", repo.replace('/', "_")));
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < SHARED_FOR);
    if fresh {
        if let Ok(text) = std::fs::read_to_string(&cache) {
            return Ok(text);
        }
    }
    let text = fresh_report(repo)?;
    let _ = std::fs::write(&cache, &text);
    Ok(text)
}

fn fresh_report(repo: &str) -> Result<String, String> {
    let rows = triage(repo)?;
    if rows.is_empty() {
        return Ok("no open merge requests".into());
    }
    Ok(rows
        .iter()
        .map(|(n, title, s)| format!("!{n}\t{}\t{title}", s.word()))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Open merge requests and issues counted, without the per-request triage `report` does.
pub fn counts(repo: &str) -> Result<String, String> {
    forge::open_counts(repo).map(|c| count_line(&c))
}

fn count_line(c: &forge::OpenCounts) -> String {
    format!(
        "open merge requests: {} ({} draft, {} waiting on the owner)\n\
open issues: {} ({} in progress)",
        c.prs, c.drafts, c.waiting, c.issues, c.in_progress
    )
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    fn facts(branch: &str) -> Facts {
        Facts {
            title: "fix: x".into(),
            branch: branch.into(),
            quiet_secs: 10 * 3600,
            pipeline: Some(("h".repeat(40), "success".into())),
            ..Facts::default()
        }
    }

    #[test]
    fn an_owner_hold_waits_on_the_owner() {
        let f = Facts {
            labels: vec!["status::approved".into(), HOLD_LABEL.into()],
            branch: "wt/issue-1".into(),
            ..Facts::default()
        };
        assert_eq!(step(&f), Step::Owner);
    }

    #[test]
    fn production_sql_is_the_owners() {
        let paths = |v: &[&str]| v.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert!(owners_paths(&paths(&[
            "apps/x/a.rs",
            "schemas/sql/dbmate/migrations/1_wallet.sql"
        ])));
        assert!(!owners_paths(&paths(&[
            "apps/x/a.rs",
            "schemas/proto/x.proto"
        ])));
    }

    #[test]
    fn each_mr_gets_the_step_it_needs() {
        let head = "h".repeat(40);
        let f = facts("wt/issue-1");
        assert_eq!(step(&f), Step::Review);

        let mut f = facts("wt/issue-1");
        f.reviews = vec![(head.clone(), 0)];
        assert_eq!(step(&f), Step::Merge);

        let mut f = facts("wt/issue-1");
        f.reviews = vec![(head.clone(), 2), ("o".repeat(40), 0)];
        assert_eq!(step(&f), Step::Fix("review findings".into()));

        let mut f = facts("wt/issue-1");
        f.reviews = vec![("o".repeat(40), 0)];
        assert_eq!(step(&f), Step::Review, "a clean review of an older commit");

        let mut f = facts("wt/issue-1");
        f.trouble = Some("conflict".into());
        assert!(matches!(step(&f), Step::Fix(_)));

        let mut f = facts("wt/issue-1");
        f.pipeline = Some((head.clone(), "failed".into()));
        assert_eq!(step(&f), Step::Fix("pipeline failed".into()));

        let mut f = facts("wt/issue-1");
        f.held = Some("handy-mr-1-1".into());
        f.trouble = Some("conflict".into());
        assert_eq!(step(&f), Step::Held("handy-mr-1-1".into()));
        assert_eq!(step(&f).word(), "wait\thandy-mr-1-1 is on it");

        let mut f = facts("wt/issue-1");
        f.labels = vec!["status::blocked".into()];
        assert_eq!(step(&f), Step::Owner);
    }

    #[test]
    fn another_sessions_fresh_mr_is_left_alone() {
        let mut f = facts("wt/vm-shared-watch");
        f.quiet_secs = 600;
        assert!(matches!(step(&f), Step::Leave(_)));
        f.quiet_secs = 3 * 86_400;
        assert_eq!(step(&f), Step::Review);
        let mut f = facts("wt/integration");
        f.title = "Draft: DO NOT MERGE: every open draft together".into();
        assert!(matches!(step(&f), Step::Leave(_)));
    }

    #[test]
    fn finishing_sorts_before_starting() {
        let mut v = [
            Step::Review,
            Step::Leave("x".into()),
            Step::Merge,
            Step::Fix("y".into()),
        ];
        v.sort();
        assert_eq!(v[0], Step::Merge);
        assert!(matches!(v[1], Step::Fix(_)));
        assert!(v[2].actionable() && !v[3].actionable());
    }

    #[test]
    fn a_review_marker_reads() {
        let body = format!(
            "### Codex review\n<!-- kbve-review engine=codex sha={} findings=2 -->",
            "a".repeat(40)
        );
        assert_eq!(reviews(&body), Some(("a".repeat(40), 2)));
        assert_eq!(reviews("plain"), None);
    }

    #[test]
    fn no_answer_is_not_an_mr_without_a_worker() {
        let tmux = StandIn::new(NEVER);
        assert!(sessions_on("kbve/workspace").is_err());
        assert_eq!(tmux.calls().len(), 1);
    }
}
