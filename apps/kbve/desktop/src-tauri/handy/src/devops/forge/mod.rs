//! Issue and change-request access over the forge a repository lives on.

mod cache;
pub mod github;
pub mod gitlab;
pub mod limit;

use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::LazyLock;

/// Credentials and tokens redacted from anything posted to a forge.
static SENSITIVE_PATTERNS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(sk-ant-[a-zA-Z0-9\-_]+|ghp_[a-zA-Z0-9]+|gho_[a-zA-Z0-9]+|github_pat_[a-zA-Z0-9_]+|glpat-[a-zA-Z0-9\-_]+|ANTHROPIC_API_KEY=[^\s]+|GH_TOKEN=[^\s]+|GITHUB_TOKEN=[^\s]+|GITLAB_TOKEN=[^\s]+|Bearer\s+[a-zA-Z0-9\-_.]+)").unwrap()
});

/// A home directory on macOS, Linux or Windows, up to the user's name.
static HOME_PATHS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(/Users/|/home/|[A-Za-z]:\\Users\\)[^/\\\s"'`]+"#).unwrap());

fn hostname() -> Option<String> {
    hostname::get()
        .ok()
        .map(|h| h.to_string_lossy().to_string())
        .filter(|h| !h.is_empty())
}

/// This machine's id as posted to a forge and stored with sessions: a hash of
/// the hostname, so neither it nor the user's name leaves the machine.
pub fn machine_id() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in format!("kbve-desktop/{}", hostname().unwrap_or_default()).bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("m-{:012x}", hash >> 16)
}

/// Whether `id` names this machine, including ids recorded as the bare hostname.
pub fn is_this_machine(id: &str) -> bool {
    id == machine_id() || hostname().is_some_and(|h| h == id || h.split('.').next() == Some(id))
}

/// Strip credentials and anything naming the user or machine from text bound for
/// a forge: tokens, home paths (to `~`), the login name and the hostname.
pub fn sanitize_for_forge(content: &str) -> String {
    let mut text = SENSITIVE_PATTERNS
        .replace_all(content, "[REDACTED]")
        .to_string();
    if let Some(home) = std::env::var("HOME").ok().filter(|h| h.len() > 1) {
        text = text.replace(&home, "~");
    }
    text = HOME_PATHS.replace_all(&text, "~").to_string();
    if let Some(host) = hostname() {
        text = text.replace(&host, &machine_id());
        if let Some(short) = host.split('.').next().filter(|s| s.len() >= 3) {
            text = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(short)))
                .map(|re| re.replace_all(&text, machine_id().as_str()).to_string())
                .unwrap_or(text);
        }
    }
    for user in [std::env::var("USER"), std::env::var("USERNAME")]
        .into_iter()
        .flatten()
    {
        if user.len() >= 3 {
            text = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(&user)))
                .map(|re| re.replace_all(&text, "user").to_string())
                .unwrap_or(text);
        }
    }
    text
}

fn clean(text: Option<&str>) -> Option<String> {
    text.map(sanitize_for_forge)
}

/// CLI authentication status for a forge.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ForgeAuthStatus {
    /// Whether the user is authenticated
    pub authenticated: bool,
    /// Username if authenticated
    pub username: Option<String>,
    /// Scopes available
    pub scopes: Vec<String>,
    /// Error message if not authenticated
    pub error: Option<String>,
}

/// An issue.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ForgeIssue {
    /// Issue number
    pub number: u64,
    /// Issue title
    pub title: String,
    /// Issue body/description
    pub body: Option<String>,
    /// Issue state (open, closed)
    pub state: String,
    /// Issue URL
    pub url: String,
    /// Labels on the issue
    pub labels: Vec<String>,
    /// Assignees
    pub assignees: Vec<String>,
    /// Author username
    pub author: String,
    /// Created timestamp
    pub created_at: String,
    /// Updated timestamp
    pub updated_at: String,
    /// Repository in owner/repo format
    pub repo: String,
}

/// An issue comment (a note, on GitLab).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ForgeComment {
    /// Comment ID
    pub id: u64,
    /// Comment body
    pub body: String,
    /// Author username
    pub author: String,
    /// Created timestamp
    pub created_at: String,
}

/// Agent metadata stored in issue comments.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct IssueAgentMetadata {
    /// Session name
    pub session: String,
    /// Machine ID
    pub machine_id: String,
    /// Worktree path
    pub worktree: Option<String>,
    /// Agent type
    pub agent_type: String,
    /// Started timestamp
    pub started_at: String,
    /// Current status
    pub status: String,
}

/// Parsed issue with agent metadata.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct IssueWithAgent {
    /// The issue
    pub issue: ForgeIssue,
    /// Agent metadata if assigned
    pub agent: Option<IssueAgentMetadata>,
}

pub(crate) const METADATA_START: &str = "<!-- HANDY_AGENT_METADATA";
pub(crate) const METADATA_END: &str = "-->";

/// A pull request (a merge request, on GitLab).
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
pub struct ForgePullRequest {
    /// PR number
    pub number: u64,
    /// PR title
    pub title: String,
    /// PR body/description
    pub body: Option<String>,
    /// PR state (open, closed, merged)
    pub state: String,
    /// PR URL
    pub url: String,
    /// Source branch
    pub head_branch: String,
    /// Commit at the head of the source branch, kept once the branch is gone
    #[serde(default)]
    pub head_sha: Option<String>,
    /// When it was merged or closed
    #[serde(default)]
    pub ended_at: Option<String>,
    /// Target branch
    pub base_branch: String,
    /// Is the PR a draft
    pub is_draft: bool,
    /// Is the PR mergeable
    pub mergeable: Option<bool>,
    /// GitLab's detailed_merge_status, such as conflict or need_rebase; none on GitHub.
    #[serde(default)]
    pub merge_status: Option<String>,
    /// Labels on the PR
    pub labels: Vec<String>,
    /// Author username
    pub author: String,
    /// Created timestamp
    pub created_at: String,
    /// Updated timestamp
    pub updated_at: String,
    /// Repository in owner/repo format
    pub repo: String,
}

impl ForgePullRequest {
    /// Merged or closed.
    pub fn has_ended(&self) -> bool {
        !self.state.eq_ignore_ascii_case("open")
    }
}

/// PR check status.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct PrCheckStatus {
    /// Overall status (pending, success, failure)
    pub state: String,
    /// Number of passing checks
    pub passing: u32,
    /// Number of failing checks
    pub failing: u32,
    /// Number of pending checks
    pub pending: u32,
    /// Total number of checks
    pub total: u32,
}

/// PR review status.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct PrReviewStatus {
    /// Number of approvals
    pub approved: u32,
    /// Number of changes requested
    pub changes_requested: u32,
    /// Number of reviews pending
    pub pending: u32,
}

/// Full PR status including checks and reviews.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct PrStatus {
    /// The PR
    pub pr: ForgePullRequest,
    /// Check status
    pub checks: PrCheckStatus,
    /// Review status
    pub reviews: PrReviewStatus,
}

/// Parse agent metadata from issue comments.
pub fn parse_agent_metadata(comments: &[ForgeComment]) -> Option<IssueAgentMetadata> {
    for comment in comments.iter().rev() {
        if let Some(mut metadata) = extract_metadata_from_comment(&comment.body) {
            if let (Some(path), Ok(home)) = (&metadata.worktree, std::env::var("HOME")) {
                if let Some(rest) = path.strip_prefix("~/") {
                    metadata.worktree = Some(format!("{}/{}", home, rest));
                }
            }
            return Some(metadata);
        }
    }
    None
}

/// Extract metadata from a comment body.
fn extract_metadata_from_comment(body: &str) -> Option<IssueAgentMetadata> {
    let start_idx = body.find(METADATA_START)?;
    let end_idx = body[start_idx..].find(METADATA_END)?;

    let json_start = start_idx + METADATA_START.len();
    let json_end = start_idx + end_idx;
    let json_str = body[json_start..json_end].trim();

    serde_json::from_str(json_str).ok()
}

/// Which forge a repository lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forge {
    GitHub,
    GitLab,
}

/// A repository as the user named it, resolved to its forge.
///
/// `github.com/owner/repo` is GitHub; anything else, a bare `group/project`
/// included, is GitLab, on `gitlab.com` unless a host is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRef {
    pub forge: Forge,
    pub host: String,
    pub path: String,
}

pub const DEFAULT_GITLAB_HOST: &str = "gitlab.com";

impl RepoRef {
    pub fn parse(repo: &str) -> Self {
        let trimmed = repo
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("git@")
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .replacen(':', "/", 1);
        let (host, path) = match trimmed.split_once('/') {
            Some((first, rest)) if first.contains('.') => (first.to_string(), rest.to_string()),
            _ => (DEFAULT_GITLAB_HOST.to_string(), trimmed.clone()),
        };
        let forge = if host == "github.com" {
            Forge::GitHub
        } else {
            Forge::GitLab
        };
        Self { forge, host, path }
    }

    pub fn issue_url(&self, number: u64) -> String {
        match self.forge {
            Forge::GitHub => format!("https://github.com/{}/issues/{}", self.path, number),
            Forge::GitLab => format!("https://{}/{}/-/issues/{}", self.host, self.path, number),
        }
    }
}

/// The branch of an issue's nth worker; `wt/*` is what the worker role may push.
pub fn worker_branch(issue_number: u64, attempt: u32) -> String {
    match attempt {
        0 | 1 => format!("wt/issue-{issue_number}"),
        n => format!("wt/issue-{issue_number}-{n}"),
    }
}

/// The issue a `wt/issue-N` or `wt/issue-N-2` branch was cut for.
pub fn issue_of_branch(branch: &str) -> Option<u64> {
    let rest = branch.strip_prefix("wt/issue-")?;
    let (issue, attempt) = rest.split_once('-').unwrap_or((rest, "1"));
    attempt.parse::<u32>().ok()?;
    issue.parse().ok()
}

/// The ref the forge keeps an MR's head under after its branch is deleted.
pub fn head_ref(repo: &str, number: u64) -> String {
    match RepoRef::parse(repo).forge {
        Forge::GitLab => format!("refs/merge-requests/{number}/head"),
        Forge::GitHub => format!("refs/pull/{number}/head"),
    }
}

/// What a worker proves on its own machine before it pushes.
const TEST_FIRST: &str = "Before each push run `moon run agentic:check-changed`, which also runs a changed migration \
     on the production database image, and put its result in the merge request; name any check you could not run and why.";

/// The task a worker agent is started with: the issue, the repo's rules, and a draft MR as the end.
pub fn worker_task(repo: &str, issue_number: u64, issue_title: Option<&str>) -> String {
    let title = issue_title.map(|t| format!(" ({})", t)).unwrap_or_default();
    let (forge, finish) = match RepoRef::parse(repo).forge {
    Forge::GitLab => (
        "GitLab",
        "push the branch and open a draft merge request with glab mr create --draft --fill --yes",
    ),
    Forge::GitHub => (
        "GitHub",
        "push the branch and open a draft pull request with gh pr create --draft --fill",
    ),
};
    format!(
    "Work on {forge} issue {repo}#{issue_number}{title}. You are a worker agent: read AGENTS.md first and follow it. \
     Implement what the issue asks, commit on the current branch with explicit paths, then {finish}. {TEST_FIRST} \
     Never push to main and never merge."
)
}

/// The task a worker is started with on an open merge request: bring it to mergeable on its own branch.
pub fn mr_worker_task(repo: &str, number: u64, title: &str, branch: &str, base: &str) -> String {
    let (forge, discussion, pipeline) = match RepoRef::parse(repo).forge {
        Forge::GitLab => (
            "GitLab merge request",
            format!("glab mr view {number} --comments"),
            format!("glab ci status --branch {branch}"),
        ),
        Forge::GitHub => (
            "GitHub pull request",
            format!("gh pr view {number} --comments"),
            format!("gh pr checks {number}"),
        ),
    };
    format!(
        "Work on {forge} {repo}!{number} ({title}) on its branch {branch}. You are a worker agent: read AGENTS.md first and follow it. \
         Bring it to mergeable: read its discussion and review findings ({discussion}) and its pipeline ({pipeline}), \
         fix failing jobs and address unresolved findings, rebase on {base} if it conflicts, and push to {branch} only. {TEST_FIRST} \
         If {branch} is not a wt/, claude/ or agy/ branch, report what you would change and stop instead of pushing. \
         Never push to {base}, never merge, and never mark it ready."
    )
}

/// A worker task quoted for a POSIX shell.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn issue_url(repo: &str, number: u64) -> String {
    RepoRef::parse(repo).issue_url(number)
}

/// Signs GitLab calls in and names whose rate limit they spend.
/// Call before any thread starts: it writes the process environment.
pub fn sign_in() {
    let preset = std::env::var_os("GITLAB_TOKEN").is_some();
    gitlab::use_app_token();
    limit::set_caller(preset);
}

/// Auth status of the default forge's CLI (glab).
pub fn check_auth_status() -> ForgeAuthStatus {
    gitlab::check_auth_status(DEFAULT_GITLAB_HOST)
}

macro_rules! dispatch {
    ($repo:expr, $f:ident($($arg:expr),*)) => {{
        let r = RepoRef::parse($repo);
        let mut out = match r.forge {
            Forge::GitHub => github::$f(&r.path $(, $arg)*),
            Forge::GitLab => gitlab::$f(&r.host, &r.path $(, $arg)*),
        };
        restore_repo(&mut out, $repo);
        out
    }};
}

/// Items keep the repo string the caller used, so it can be handed back in.
trait RestoreRepo {
    fn restore(&mut self, repo: &str);
}

impl RestoreRepo for ForgeIssue {
    fn restore(&mut self, repo: &str) {
        self.repo = repo.to_string();
    }
}

impl RestoreRepo for ForgePullRequest {
    fn restore(&mut self, repo: &str) {
        self.repo = repo.to_string();
    }
}

impl<T: RestoreRepo> RestoreRepo for Vec<T> {
    fn restore(&mut self, repo: &str) {
        self.iter_mut().for_each(|t| t.restore(repo));
    }
}

macro_rules! no_repo {
    ($($t:ty),*) => {$(impl RestoreRepo for $t { fn restore(&mut self, _: &str) {} })*};
}
no_repo!((), ForgeComment, PrCheckStatus, PrReviewStatus);

fn restore_repo<T: RestoreRepo>(out: &mut Result<T, String>, repo: &str) {
    if let Ok(v) = out {
        v.restore(repo);
    }
}

pub fn list_issues(
    repo: &str,
    state: Option<&str>,
    labels: Option<Vec<&str>>,
    limit: Option<u32>,
) -> Result<Vec<ForgeIssue>, String> {
    dispatch!(repo, list_issues(state, labels, limit))
}

pub fn get_issue(repo: &str, number: u64) -> Result<ForgeIssue, String> {
    dispatch!(repo, get_issue(number))
}

pub fn create_issue(
    repo: &str,
    title: &str,
    body: Option<&str>,
    labels: Option<Vec<&str>>,
) -> Result<ForgeIssue, String> {
    let (title, body) = (sanitize_for_forge(title), clean(body));
    dispatch!(repo, create_issue(&title, body.as_deref(), labels))
}

pub fn add_comment(repo: &str, number: u64, body: &str) -> Result<(), String> {
    let body = sanitize_for_forge(body);
    dispatch!(repo, add_comment(number, &body))
}

pub fn list_comments(repo: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    dispatch!(repo, list_comments(number))
}

pub fn list_pr_comments(repo: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    dispatch!(repo, list_pr_comments(number))
}

pub fn update_labels(
    repo: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    dispatch!(repo, update_labels(number, add, remove))
}

pub fn update_pr_labels(
    repo: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    dispatch!(repo, update_pr_labels(number, add, remove))
}

/// A merge request's newest pipeline: its commit, status and failed required jobs.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadPipeline {
    pub sha: String,
    pub status: String,
    pub failed: Vec<String>,
}

/// Why a merge request cannot merge as it stands: conflict or need_rebase. GitLab only.
/// Why an MR cannot merge as it stands, read from a listed MR without asking GitLab again.
pub fn merge_trouble_of(pr: &ForgePullRequest) -> Option<String> {
    pr.merge_status
        .clone()
        .filter(|s| s == "conflict" || s == "need_rebase")
}

/// Refs whose pipelines changed since `since` (RFC 3339), in one call; GitLab only.
pub fn changed_pipeline_refs(repo: &str, since: &str) -> Result<Vec<String>, String> {
    let r = RepoRef::parse(repo);
    match r.forge {
        Forge::GitLab => gitlab::changed_pipeline_refs(&r.host, &r.path, since),
        Forge::GitHub => Ok(Vec::new()),
    }
}

pub fn merge_trouble(repo: &str, number: u64) -> Result<Option<String>, String> {
    let r = RepoRef::parse(repo);
    let status = match r.forge {
        Forge::GitLab => gitlab::merge_status(&r.host, &r.path, number)?,
        Forge::GitHub => None,
    };
    Ok(status.filter(|s| s == "conflict" || s == "need_rebase"))
}

/// The paths a merge request changes; GitLab only.
pub fn changed_paths(repo: &str, number: u64) -> Result<Vec<String>, String> {
    let r = RepoRef::parse(repo);
    match r.forge {
        Forge::GitLab => gitlab::changed_paths(&r.host, &r.path, number),
        Forge::GitHub => Ok(Vec::new()),
    }
}

/// Who added `label` to the issue last; GitLab only, so GitHub answers `None`.
pub fn label_added_by(repo: &str, number: u64, label: &str) -> Result<Option<String>, String> {
    let r = RepoRef::parse(repo);
    match r.forge {
        Forge::GitLab => gitlab::label_added_by(&r.host, &r.path, number, label),
        Forge::GitHub => Ok(None),
    }
}

/// GitLab only; a GitHub pull request has no single head pipeline.
pub fn head_pipeline(repo: &str, number: u64) -> Result<Option<HeadPipeline>, String> {
    let r = RepoRef::parse(repo);
    match r.forge {
        Forge::GitLab => gitlab::head_pipeline(&r.host, &r.path, number),
        Forge::GitHub => Ok(None),
    }
}

/// The catalog's status:: labels (tools/labels/labels.toml).
pub const STATUS_LABELS: [&str; 5] = [
    "status::in-progress",
    "status::needs-review",
    "status::changes-requested",
    "status::approved",
    "status::blocked",
];

/// Leaves `status` as the one status:: label on an issue and a merge request.
pub fn set_status(
    repo: &str,
    issue: Option<u64>,
    mr: Option<u64>,
    status: &str,
) -> Result<(), String> {
    let others: Vec<&str> = STATUS_LABELS
        .iter()
        .copied()
        .filter(|l| *l != status)
        .collect();
    if let Some(n) = mr {
        update_pr_labels(repo, n, vec![status], others.clone())?;
    }
    if let Some(n) = issue {
        update_labels(repo, n, vec![status], others)?;
    }
    Ok(())
}

pub fn close_issue(repo: &str, number: u64, comment: Option<&str>) -> Result<(), String> {
    let comment = clean(comment);
    dispatch!(repo, close_issue(number, comment.as_deref()))
}

pub fn reopen_issue(repo: &str, number: u64) -> Result<(), String> {
    dispatch!(repo, reopen_issue(number))
}

pub fn update_issue_body(repo: &str, number: u64, body: &str) -> Result<(), String> {
    let body = sanitize_for_forge(body);
    dispatch!(repo, update_issue_body(number, &body))
}

/// What is open, by count: merge requests (drafts, waiting on the owner) and issues (in progress).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpenCounts {
    pub prs: u64,
    pub drafts: u64,
    pub waiting: u64,
    pub issues: u64,
    pub in_progress: u64,
}

pub fn open_counts(repo: &str) -> Result<OpenCounts, String> {
    let r = RepoRef::parse(repo);
    match r.forge {
        Forge::GitLab => gitlab::open_counts(&r.host, &r.path),
        Forge::GitHub => {
            let prs = list_prs(repo, Some("open"), None, Some(100))?;
            let issues = list_issues(repo, Some("open"), None, Some(500))?;
            let labelled = |labels: &[String], l: &str| labels.iter().any(|x| x == l);
            Ok(OpenCounts {
                prs: prs.len() as u64,
                drafts: prs.iter().filter(|p| p.is_draft).count() as u64,
                waiting: prs
                    .iter()
                    .filter(|p| labelled(&p.labels, "status::blocked"))
                    .count() as u64,
                issues: issues.len() as u64,
                in_progress: issues
                    .iter()
                    .filter(|i| labelled(&i.labels, "status::in-progress"))
                    .count() as u64,
            })
        }
    }
}

pub fn list_prs(
    repo: &str,
    state: Option<&str>,
    base: Option<&str>,
    limit: Option<u32>,
) -> Result<Vec<ForgePullRequest>, String> {
    dispatch!(repo, list_prs(state, base, None, limit))
}

/// Every pull or merge request from `branch`, in any state, in one call.
pub fn prs_for_branch(repo: &str, branch: &str) -> Result<Vec<ForgePullRequest>, String> {
    dispatch!(repo, list_prs(Some("all"), None, Some(branch), None))
}

pub fn get_pr(repo: &str, number: u64) -> Result<ForgePullRequest, String> {
    dispatch!(repo, get_pr(number))
}

pub fn create_pr(
    repo: &str,
    title: &str,
    body: Option<&str>,
    base: &str,
    head: Option<&str>,
    draft: bool,
) -> Result<ForgePullRequest, String> {
    let (title, body) = (sanitize_for_forge(title), clean(body));
    dispatch!(repo, create_pr(&title, body.as_deref(), base, head, draft))
}

pub fn get_pr_checks(repo: &str, number: u64) -> Result<PrCheckStatus, String> {
    dispatch!(repo, get_pr_checks(number))
}

pub fn get_pr_reviews(repo: &str, number: u64) -> Result<PrReviewStatus, String> {
    dispatch!(repo, get_pr_reviews(number))
}

pub fn merge_pr(
    repo: &str,
    number: u64,
    method: Option<&str>,
    delete_branch: bool,
) -> Result<(), String> {
    dispatch!(repo, merge_pr(number, method, delete_branch))
}

pub fn close_pr(repo: &str, number: u64, comment: Option<&str>) -> Result<(), String> {
    let comment = clean(comment);
    dispatch!(repo, close_pr(number, comment.as_deref()))
}

pub fn add_pr_labels(repo: &str, number: u64, labels: &[String]) -> Result<(), String> {
    dispatch!(repo, add_pr_labels(number, labels))
}

/// Add agent metadata comment to an issue.
pub fn add_agent_metadata_comment(
    repo: &str,
    number: u64,
    metadata: &IssueAgentMetadata,
) -> Result<(), String> {
    let metadata_json = serde_json::to_string(metadata)
        .map_err(|e| format!("Failed to serialize metadata: {}", e))?;

    let body = format!(
        r#"{}
{}
{}
🤖 **Agent Assigned**
- Session: `{}`
- Type: {}
- Machine: {}
- Started: {}"#,
        METADATA_START,
        metadata_json,
        METADATA_END,
        metadata.session,
        metadata.agent_type,
        metadata.machine_id,
        metadata.started_at
    );

    add_comment(repo, number, &body)
}

/// Get issue with agent metadata.
pub fn get_issue_with_agent(repo: &str, number: u64) -> Result<IssueWithAgent, String> {
    let issue = get_issue(repo, number)?;
    let comments = list_comments(repo, number)?;
    let agent = parse_agent_metadata(&comments);

    Ok(IssueWithAgent { issue, agent })
}

/// Get full PR status including checks and reviews.
pub fn get_pr_status(repo: &str, number: u64) -> Result<PrStatus, String> {
    let pr = get_pr(repo, number)?;
    let checks = get_pr_checks(repo, number)?;
    let reviews = get_pr_reviews(repo, number)?;

    Ok(PrStatus {
        pr,
        checks,
        reviews,
    })
}

/// Async wrapper for add labels (using update_labels)
pub async fn add_labels_async(
    repo: &str,
    issue_number: u32,
    labels: &[String],
) -> Result<(), String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        let labels: Vec<String> = labels.to_vec();
        move || {
            let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            update_labels(&repo, issue_number as u64, label_refs, vec![])
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Async wrapper for add_comment
pub async fn add_issue_comment_async(
    repo: &str,
    issue_number: u32,
    comment: &str,
) -> Result<(), String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        let comment = comment.to_string();
        move || add_comment(&repo, issue_number as u64, &comment)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Async wrapper for get_issue
pub async fn get_issue_async(repo: &str, issue_number: u32) -> Result<ForgeIssue, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        move || get_issue(&repo, issue_number as u64)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Async wrapper for list_issues
pub async fn list_issues_async(repo: &str, labels: Vec<String>) -> Result<Vec<ForgeIssue>, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        move || {
            let label_strs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            list_issues(
                &repo,
                None,
                if label_strs.is_empty() {
                    None
                } else {
                    Some(label_strs)
                },
                None,
            )
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Async wrapper for list_issues that includes ALL issues (open and closed)
/// Used for Epic tracking to maintain historical context
pub async fn list_all_issues_async(
    repo: &str,
    labels: Vec<String>,
) -> Result<Vec<ForgeIssue>, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        move || {
            let label_strs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            list_issues(
                &repo,
                Some("all"), // Include both open and closed issues
                if label_strs.is_empty() {
                    None
                } else {
                    Some(label_strs)
                },
                None,
            )
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Async wrapper for create_issue
pub async fn create_issue_async(repo: &str, title: &str, body: &str) -> Result<u32, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        let title = title.to_string();
        let body = body.to_string();
        move || {
            let issue = create_issue(&repo, &title, Some(&body), None)?;
            Ok::<u32, String>(issue.number as u32)
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

pub async fn update_issue_body_async(
    repo: &str,
    issue_number: u32,
    body: &str,
) -> Result<(), String> {
    let repo = repo.to_string();
    let body = body.to_string();
    tokio::task::spawn_blocking(move || update_issue_body(&repo, issue_number as u64, &body))
        .await
        .map_err(|e| format!("Task join error: {}", e))?
}

/// Async wrapper for create_pr
pub async fn create_pr_async(
    repo: &str,
    title: &str,
    body: &str,
    base: &str,
    head: &str,
) -> Result<String, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        let title = title.to_string();
        let body = body.to_string();
        let base = base.to_string();
        let head = head.to_string();
        move || {
            let pr = create_pr(&repo, &title, Some(&body), &base, Some(&head), false)?;
            Ok::<String, String>(pr.url)
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Add labels to a PR or MR, given its web URL.
pub async fn add_pr_labels_async(
    repo: &str,
    pr_url: &str,
    labels: Vec<String>,
) -> Result<(), String> {
    let number = pr_url
        .trim_end_matches('/')
        .split('/')
        .next_back()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| format!("Invalid PR URL: {}", pr_url))?;
    let repo = repo.to_string();
    tokio::task::spawn_blocking(move || add_pr_labels(&repo, number, &labels))
        .await
        .map_err(|e| format!("Task join error: {}", e))?
}

/// Find PRs that reference a specific issue number (async)
///
/// Searches PR bodies for references like "Fixes #123", "Closes #123", "Resolves #123",
/// or simple "#123" references. Returns all matching PRs.
pub async fn find_prs_for_issue_async(
    repo: &str,
    issue_number: u32,
) -> Result<Vec<ForgePullRequest>, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        move || {
            let mut found_prs = Vec::new();
            let issue_ref = format!("#{}", issue_number);

            let (open, merged) = std::thread::scope(|scope| {
                let open = scope.spawn(|| list_prs(&repo, Some("open"), None, Some(100)));
                let merged = list_prs(&repo, Some("merged"), None, Some(50));
                (
                    open.join()
                        .unwrap_or_else(|_| Err("open list panicked".into())),
                    merged,
                )
            });
            for pr in open.into_iter().chain(merged).flatten() {
                let cites = pr.body.as_deref().is_some_and(|b| b.contains(&issue_ref));
                if cites
                    && !found_prs
                        .iter()
                        .any(|p: &ForgePullRequest| p.number == pr.number)
                {
                    found_prs.push(pr);
                }
            }

            Ok(found_prs)
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Find a PR by head branch name (async)
///
/// Returns the first PR found that matches the given head branch name.
/// Searches both open and merged PRs.
pub async fn find_pr_by_branch_async(
    repo: &str,
    branch_name: &str,
) -> Result<Option<ForgePullRequest>, String> {
    tokio::task::spawn_blocking({
        let repo = repo.to_string();
        let branch_name = branch_name.to_string();
        move || {
            let rank = |pr: &ForgePullRequest| match pr.state.to_ascii_uppercase().as_str() {
                "OPEN" => 0,
                "MERGED" => 1,
                _ => 2,
            };
            Ok(prs_for_branch(&repo, &branch_name)?
                .into_iter()
                .filter(|pr| pr.head_branch == branch_name)
                .min_by_key(rank))
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::mr_worker_task;

    #[test]
    fn mr_worker_stays_on_the_mr_branch() {
        let task = mr_worker_task(
            "kbve/workspace",
            1149,
            "jobboard 0.1.12",
            "wt/issue-345",
            "main",
        );
        assert!(task.contains("kbve/workspace!1149"), "{}", task);
        assert!(task.contains("glab mr view 1149 --comments"), "{}", task);
        assert!(task.contains("push to wt/issue-345 only"), "{}", task);
        assert!(task.contains("never merge"), "{}", task);
        assert!(task.contains("agentic:check-changed"), "{}", task);
        let gh = mr_worker_task("github.com/kbve/kbve", 7, "t", "claude/x", "main");
        assert!(gh.contains("gh pr checks 7"), "{}", gh);
    }

    #[test]
    fn workers_get_a_wt_branch_and_a_forge_aware_task() {
        use super::{shell_quote, worker_branch, worker_task};
        assert_eq!(worker_branch(42, 1), "wt/issue-42");
        assert_eq!(worker_branch(42, 2), "wt/issue-42-2");
        let gl = worker_task("kbve/workspace", 42, Some("it's broken"));
        assert!(gl.contains("GitLab issue kbve/workspace#42 (it's broken)"));
        assert!(gl.contains("the current branch") && gl.contains("glab mr create --draft"));
        assert!(gl.contains("AGENTS.md") && gl.contains("Never push to main"));
        assert!(gl.contains("agentic:check-changed"), "{}", gl);
        let gh = worker_task("github.com/KBVE/kbve", 7, None);
        assert!(gh.contains("GitHub issue") && gh.contains("gh pr create --draft"));
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn every_worker_branch_names_its_issue() {
        for attempt in [1, 2, 11] {
            assert_eq!(issue_of_branch(&worker_branch(366, attempt)), Some(366));
        }
        assert_eq!(issue_of_branch("wt/issue-366-retry"), None);
        assert_eq!(issue_of_branch("wt/vm-console-tickets"), None);
    }

    #[test]
    fn repo_strings_resolve_to_their_forge() {
        let gl = RepoRef::parse("kbve/workspace");
        assert_eq!(
            (gl.forge, gl.host.as_str(), gl.path.as_str()),
            (Forge::GitLab, "gitlab.com", "kbve/workspace")
        );
        let gh = RepoRef::parse("https://github.com/KBVE/kbve.git");
        assert_eq!((gh.forge, gh.path.as_str()), (Forge::GitHub, "KBVE/kbve"));
        let ssh = RepoRef::parse("git@gitlab.example.org:group/sub/project.git");
        assert_eq!(
            (ssh.forge, ssh.host.as_str(), ssh.path.as_str()),
            (Forge::GitLab, "gitlab.example.org", "group/sub/project")
        );
        assert_eq!(
            issue_url("kbve/workspace", 7),
            "https://gitlab.com/kbve/workspace/-/issues/7"
        );
    }

    /// Reads kbve/workspace through glab; run by hand with `--ignored`.
    #[test]
    #[ignore]
    fn gitlab_reads_live() {
        let repo = "kbve/workspace";
        assert!(check_auth_status().authenticated);
        let issues = list_issues(repo, Some("open"), None, Some(3)).unwrap();
        assert!(issues.iter().all(|i| i.state == "OPEN" && i.repo == repo));
        let mrs = list_prs(repo, Some("merged"), None, Some(2)).unwrap();
        let mr = mrs.first().expect("a merged MR");
        assert_eq!(mr.state, "MERGED");
        let checks = get_pr_checks(repo, mr.number).unwrap();
        let reviews = get_pr_reviews(repo, mr.number).unwrap();
        let comments = list_comments(repo, issues[0].number).unwrap();
        let started = std::time::Instant::now();
        let all = list_issues(repo, Some("open"), None, None).unwrap();
        let mut numbers: Vec<u64> = all.iter().map(|i| i.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        assert!(all.len() > 100, "every page read: {}", all.len());
        assert_eq!(numbers.len(), all.len(), "pages do not overlap");
        eprintln!("{} open issues in {:?}", all.len(), started.elapsed());
        let by_branch = prs_for_branch(repo, &mr.head_branch).unwrap();
        assert!(by_branch.iter().any(|p| p.number == mr.number));
        eprintln!(
            "{:?} {:?} {:?} comments={}",
            issues.iter().map(|i| i.number).collect::<Vec<_>>(),
            checks,
            reviews,
            comments.len()
        );
    }

    use super::*;

    #[test]
    fn nothing_posted_names_the_user_or_machine() {
        let home = std::env::var("HOME").unwrap();
        let host = hostname().unwrap();
        let text = format!(
            "worktree {home}/workspace-issue-343, /Users/someone/x, /home/someone/y, \
             C:\\Users\\someone\\z, on {host}, token glpat-abc123"
        );
        let clean = sanitize_for_forge(&text);
        assert!(clean.contains("~/workspace-issue-343"), "{}", clean);
        assert!(
            !clean.contains("someone") && !clean.contains("glpat-"),
            "{}",
            clean
        );
        assert!(
            !clean.contains(&host) && clean.contains(&machine_id()),
            "{}",
            clean
        );
        if let Ok(user) = std::env::var("USER") {
            assert!(
                !clean.to_lowercase().contains(&user.to_lowercase()),
                "{}",
                clean
            );
        }

        let id = machine_id();
        assert!(id.starts_with("m-") && id.len() == 14 && id == machine_id());
        assert!(
            is_this_machine(&id) && is_this_machine(&host) && !is_this_machine("m-000000000000")
        );

        let posted = format!(
            "{}\n{{\"session\":\"s\",\"machine_id\":\"{}\",\"worktree\":\"~/workspace-issue-9\",\"agent_type\":\"claude\",\"started_at\":\"t\",\"status\":\"working\"}}\n{}",
            METADATA_START, id, METADATA_END
        );
        let comment = ForgeComment {
            id: 1,
            author: "kbve".into(),
            body: posted,
            created_at: "t".into(),
        };
        let parsed = parse_agent_metadata(&[comment]).unwrap();
        assert_eq!(
            parsed.worktree.unwrap(),
            format!("{home}/workspace-issue-9")
        );
    }

    #[test]
    fn test_extract_metadata() {
        let comment = r#"<!-- HANDY_AGENT_METADATA
{"session":"handy-agent-42","machine_id":"test-mac","worktree":null,"agent_type":"claude","started_at":"2024-01-15T10:30:00Z","status":"working"}
-->
🤖 **Agent Assigned**"#;

        let metadata = extract_metadata_from_comment(comment);
        assert!(metadata.is_some());
        let m = metadata.unwrap();
        assert_eq!(m.session, "handy-agent-42");
        assert_eq!(m.machine_id, "test-mac");
    }

    #[test]
    fn test_no_metadata() {
        let comment = "Just a regular comment without metadata";
        let metadata = extract_metadata_from_comment(comment);
        assert!(metadata.is_none());
    }
}
