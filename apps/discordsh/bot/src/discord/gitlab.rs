//! GitLab projects synced into forum threads: their routes, and the notes API replies go back through.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use jedi::entity::github::{
    GitHubIssue, GitHubLabel, GitHubPull, GitHubRef, GitHubRepo, GitHubUser,
};
use poise::serenity_prelude as serenity;
use serde::Deserialize;
use tokio::sync::OnceCell;
use tracing::warn;

const API: &str = "https://gitlab.com/api/v4";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitlabRoute {
    pub guild_id: serenity::GuildId,
    pub forum_channel_id: serenity::ChannelId,
}

/// `GITLAB_ISSUE_ROUTES=owner/repo=<guild>:<forum>[,...]`, keyed lowercase like the vault routes.
pub fn routes() -> &'static HashMap<(String, String), GitlabRoute> {
    static ROUTES: OnceLock<HashMap<(String, String), GitlabRoute>> = OnceLock::new();
    ROUTES.get_or_init(|| parse_routes(&std::env::var("GITLAB_ISSUE_ROUTES").unwrap_or_default()))
}

pub fn is_gitlab(owner: &str, repo: &str) -> bool {
    routes().contains_key(&(owner.to_ascii_lowercase(), repo.to_ascii_lowercase()))
}

fn parse_routes(spec: &str) -> HashMap<(String, String), GitlabRoute> {
    let mut out = HashMap::new();
    for entry in spec.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let Some((project, target)) = entry.split_once('=') else {
            warn!(entry, "GITLAB_ISSUE_ROUTES: entry without '='");
            continue;
        };
        let (Some((owner, repo)), Some((guild, forum))) = (
            project.trim().split_once('/'),
            target.trim().split_once(':'),
        ) else {
            warn!(entry, "GITLAB_ISSUE_ROUTES: want owner/repo=guild:forum");
            continue;
        };
        let (Ok(guild), Ok(forum)) = (guild.parse::<u64>(), forum.parse::<u64>()) else {
            warn!(entry, "GITLAB_ISSUE_ROUTES: guild and forum must be ids");
            continue;
        };
        if guild == 0 || forum == 0 || owner.is_empty() || repo.is_empty() || repo.contains('/') {
            warn!(entry, "GITLAB_ISSUE_ROUTES: bad entry");
            continue;
        }
        out.insert(
            (owner.to_ascii_lowercase(), repo.to_ascii_lowercase()),
            GitlabRoute {
                guild_id: serenity::GuildId::new(guild),
                forum_channel_id: serenity::ChannelId::new(forum),
            },
        );
    }
    out
}

#[derive(Debug, thiserror::Error)]
pub enum GitlabError {
    #[error("gitlab http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("gitlab {status}: {body}")]
    Status {
        status: reqwest::StatusCode,
        body: String,
    },
}

#[derive(Deserialize)]
struct Note {
    id: i64,
}

#[derive(Deserialize)]
struct User {
    username: String,
}

/// A comment on an issue, and when it was last edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueNote {
    pub body: String,
    pub author: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
struct GlNote {
    body: String,
    author: User,
    updated_at: String,
}

#[derive(Deserialize)]
struct GlLabel {
    name: String,
    #[serde(default)]
    color: Option<String>,
}

/// Labels come back as names, or as objects with `with_labels_details=true`.
#[derive(Deserialize)]
#[serde(untagged)]
enum GlLabelField {
    Detailed(GlLabel),
    Name(String),
}

impl From<GlLabelField> for GitHubLabel {
    fn from(l: GlLabelField) -> Self {
        match l {
            GlLabelField::Detailed(l) => GitHubLabel {
                name: l.name,
                color: l.color.map(|c| c.trim_start_matches('#').to_owned()),
            },
            GlLabelField::Name(name) => GitHubLabel { name, color: None },
        }
    }
}

fn login(u: User) -> GitHubUser {
    GitHubUser { login: u.username }
}

fn state(gitlab: &str) -> String {
    if gitlab == "opened" { "open" } else { "closed" }.to_owned()
}

#[derive(Deserialize)]
struct GlIssue {
    iid: u64,
    title: String,
    state: String,
    author: User,
    #[serde(default)]
    labels: Vec<GlLabelField>,
    created_at: String,
    updated_at: String,
    web_url: String,
    #[serde(default)]
    assignees: Vec<User>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    user_notes_count: u64,
    #[serde(default)]
    confidential: bool,
}

impl GlIssue {
    fn into_public(self) -> Option<GitHubIssue> {
        if self.confidential {
            return None;
        }
        Some(GitHubIssue {
            number: self.iid,
            title: self.title,
            state: state(&self.state),
            user: login(self.author),
            labels: self.labels.into_iter().map(Into::into).collect(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            html_url: self.web_url,
            pull_request: None,
            assignees: self.assignees.into_iter().map(login).collect(),
            body: self.description,
            comments: self.user_notes_count,
            issue_type: None,
        })
    }
}

#[derive(Deserialize)]
struct GlMr {
    iid: u64,
    title: String,
    state: String,
    author: User,
    source_branch: String,
    #[serde(default)]
    sha: Option<String>,
    created_at: String,
    updated_at: String,
    web_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    labels: Vec<GlLabelField>,
    #[serde(default)]
    assignees: Vec<User>,
}

/// Whether `text` holds `prefix` and then exactly the number `n`.
fn has_number(text: &str, prefix: &str, n: u64) -> bool {
    let wanted = format!("{prefix}{n}");
    text.match_indices(&wanted)
        .any(|(at, _)| !text[at + wanted.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

impl GlMr {
    /// GitLab names an MR made from an issue `Resolve "<title>"` on branch `<iid>-<slug>`, and a
    /// worker's branch is `wt/issue-<iid>` or `wt/issue-<iid>-2`: each would show the issue.
    fn names_any(&self, confidential: &[GlIssue]) -> bool {
        confidential.iter().any(|i| {
            self.source_branch.starts_with(&format!("{}-", i.iid))
                || has_number(&self.source_branch, "issue-", i.iid)
                || has_number(&self.title, "#", i.iid)
                || (!i.title.is_empty() && self.title.contains(&i.title))
        })
    }
}

/// The issues and merge requests whose numbers may not be shown.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Private {
    pub issues: HashSet<u64>,
    pub mrs: HashSet<u64>,
}

impl From<GlMr> for GitHubPull {
    fn from(mr: GlMr) -> Self {
        GitHubPull {
            number: mr.iid,
            title: mr.title,
            state: state(&mr.state),
            user: login(mr.author),
            head: GitHubRef {
                ref_name: mr.source_branch,
                sha: mr.sha.unwrap_or_default(),
            },
            created_at: mr.created_at,
            updated_at: mr.updated_at,
            html_url: mr.web_url,
            draft: mr.draft,
            labels: mr.labels.into_iter().map(Into::into).collect(),
            assignees: mr.assignees.into_iter().map(login).collect(),
        }
    }
}

#[derive(Deserialize)]
struct GlProject {
    path: String,
    path_with_namespace: String,
    #[serde(default)]
    description: Option<String>,
    web_url: String,
    #[serde(default)]
    default_branch: Option<String>,
}

impl GlProject {
    fn into_repo(self, open_issues: u64) -> GitHubRepo {
        GitHubRepo {
            name: self.path,
            full_name: self.path_with_namespace,
            description: self.description.filter(|d| !d.trim().is_empty()),
            html_url: self.web_url,
            default_branch: self.default_branch.unwrap_or_else(|| "none".to_owned()),
            open_issues_count: open_issues,
        }
    }
}

#[derive(Deserialize)]
struct GlIssueStats {
    statistics: GlStatistics,
}

#[derive(Deserialize)]
struct GlStatistics {
    counts: GlCounts,
}

#[derive(Deserialize)]
struct GlCounts {
    opened: u64,
}

/// Issues, merge requests and notes on a routed project, as the discord.sh project token.
pub struct GitlabClient {
    api: String,
    token: String,
    http: reqwest::Client,
}

impl GitlabClient {
    pub fn from_env() -> Option<Self> {
        let token = std::env::var("GITLAB_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty())?;
        Some(Self::new(API, &token))
    }

    fn new(api: &str, token: &str) -> Self {
        Self {
            api: api.to_owned(),
            token: token.to_owned(),
            http: reqwest::Client::new(),
        }
    }

    fn project_url(&self, owner: &str, repo: &str) -> String {
        format!(
            "{}/projects/{}",
            self.api,
            urlencode(&format!("{owner}/{repo}"))
        )
    }

    fn notes_url(&self, owner: &str, repo: &str, iid: u32) -> String {
        format!("{}/issues/{iid}/notes", self.project_url(owner, repo))
    }

    fn open_issues_url(&self, owner: &str, repo: &str, limit: u8) -> String {
        format!(
            "{}/issues?state=opened&confidential=false&with_labels_details=true&order_by=updated_at&per_page={limit}",
            self.project_url(owner, repo)
        )
    }

    fn open_mrs_url(&self, owner: &str, repo: &str, limit: u8) -> String {
        format!(
            "{}/merge_requests?state=opened&with_labels_details=true&order_by=updated_at&per_page={limit}",
            self.project_url(owner, repo)
        )
    }

    async fn get(&self, url: &str) -> Result<reqwest::Response, GitlabError> {
        let resp = self
            .http
            .get(url)
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await?;
        check(resp).await
    }

    async fn get_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T, GitlabError> {
        Ok(self.get(url).await?.json::<T>().await?)
    }

    /// The project, its open issues counted without the confidential ones.
    pub async fn project(&self, owner: &str, repo: &str) -> Result<GitHubRepo, GitlabError> {
        let url = self.project_url(owner, repo);
        let stats_url = format!("{url}/issues_statistics?confidential=false");
        let (project, stats) = tokio::try_join!(
            self.get_json::<GlProject>(&url),
            self.get_json::<GlIssueStats>(&stats_url),
        )?;
        Ok(project.into_repo(stats.statistics.counts.opened))
    }

    /// Languages by percent of the code, largest first.
    pub async fn languages(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Vec<(String, f64)>, GitlabError> {
        let url = format!("{}/languages", self.project_url(owner, repo));
        let shares: HashMap<String, f64> = self.get_json(&url).await?;
        let mut shares: Vec<_> = shares.into_iter().collect();
        shares.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(shares)
    }

    /// Every confidential issue, or an error: a missed page would let an MR naming one through.
    async fn confidential_issues(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Vec<GlIssue>, GitlabError> {
        let url = format!(
            "{}/issues?confidential=true&state=all&order_by=created_at&sort=asc&per_page=100",
            self.project_url(owner, repo)
        );
        let mut all = Vec::new();
        let mut page = 1u32;
        loop {
            let resp = self.get(&format!("{url}&page={page}")).await?;
            let next = match resp.headers().get("x-next-page") {
                Some(v) => v.to_str().ok().and_then(|v| v.parse().ok()),
                None => Some(page + 1),
            };
            let issues: Vec<GlIssue> = resp.json().await?;
            let done = issues.is_empty();
            all.extend(issues);
            match next {
                Some(n) if !done => page = n,
                _ => return Ok(all),
            }
        }
    }

    /// `None` for a missing issue and for a confidential one, so neither is told apart.
    pub async fn issue(
        &self,
        owner: &str,
        repo: &str,
        iid: u64,
    ) -> Result<Option<GitHubIssue>, GitlabError> {
        let url = format!(
            "{}/issues/{iid}?with_labels_details=true",
            self.project_url(owner, repo)
        );
        match self.get_json::<GlIssue>(&url).await {
            Ok(issue) => Ok(issue.into_public()),
            Err(GitlabError::Status { status, .. }) if status == reqwest::StatusCode::NOT_FOUND => {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    pub async fn open_issues(
        &self,
        owner: &str,
        repo: &str,
        limit: u8,
    ) -> Result<Vec<GitHubIssue>, GitlabError> {
        let issues: Vec<GlIssue> = self
            .get_json(&self.open_issues_url(owner, repo, limit))
            .await?;
        Ok(issues
            .into_iter()
            .filter_map(GlIssue::into_public)
            .collect())
    }

    pub async fn open_mrs(
        &self,
        owner: &str,
        repo: &str,
        limit: u8,
    ) -> Result<Vec<GitHubPull>, GitlabError> {
        let mrs: Vec<GlMr> = self
            .get_json(&self.open_mrs_url(owner, repo, limit))
            .await?;
        let hidden = self.confidential_issues(owner, repo).await?;
        Ok(mrs
            .into_iter()
            .filter(|mr| !mr.names_any(&hidden))
            .map(GitHubPull::from)
            .collect())
    }

    /// Every confidential issue, and those of `mrs` that name one or that GitLab did not return.
    pub async fn private_among(
        &self,
        owner: &str,
        repo: &str,
        mrs: &[u64],
    ) -> Result<Private, GitlabError> {
        let confidential = self.confidential_issues(owner, repo).await?;
        let mut private = Private {
            issues: confidential.iter().map(|i| i.iid).collect(),
            mrs: mrs.iter().copied().collect(),
        };
        if private.mrs.is_empty() {
            return Ok(private);
        }
        let asked: String = private
            .mrs
            .iter()
            .map(|n| format!("&iids%5B%5D={n}"))
            .collect();
        let url = format!(
            "{}/merge_requests?state=all&per_page=100{asked}",
            self.project_url(owner, repo)
        );
        let found: Vec<GlMr> = self.get_json(&url).await?;
        for mr in found.iter().filter(|mr| !mr.names_any(&confidential)) {
            private.mrs.remove(&mr.iid);
        }
        Ok(private)
    }

    /// The hundred comments of an issue edited last, a confidential issue's too.
    pub async fn notes(
        &self,
        owner: &str,
        repo: &str,
        iid: u32,
    ) -> Result<Vec<IssueNote>, GitlabError> {
        let url = format!(
            "{}?activity_filter=only_comments&order_by=updated_at&sort=desc&per_page=100",
            self.notes_url(owner, repo, iid)
        );
        let notes: Vec<GlNote> = self.get_json(&url).await?;
        Ok(notes
            .into_iter()
            .map(|n| IssueNote {
                body: n.body,
                author: n.author.username,
                updated_at: n.updated_at,
            })
            .collect())
    }

    pub async fn create(
        &self,
        owner: &str,
        repo: &str,
        iid: u32,
        body: &str,
    ) -> Result<i64, GitlabError> {
        let resp = self
            .http
            .post(self.notes_url(owner, repo, iid))
            .header("PRIVATE-TOKEN", &self.token)
            .json(&serde_json::json!({ "body": body }))
            .send()
            .await?;
        Ok(check(resp).await?.json::<Note>().await?.id)
    }

    pub async fn update(
        &self,
        owner: &str,
        repo: &str,
        iid: u32,
        note: i64,
        body: &str,
    ) -> Result<(), GitlabError> {
        let resp = self
            .http
            .put(format!("{}/{note}", self.notes_url(owner, repo, iid)))
            .header("PRIVATE-TOKEN", &self.token)
            .json(&serde_json::json!({ "body": body }))
            .send()
            .await?;
        check(resp).await.map(|_| ())
    }

    pub async fn add_labels(
        &self,
        owner: &str,
        repo: &str,
        iid: u32,
        labels: &[&str],
    ) -> Result<(), GitlabError> {
        let resp = self
            .http
            .put(format!("{}/issues/{iid}", self.project_url(owner, repo)))
            .header("PRIVATE-TOKEN", &self.token)
            .json(&serde_json::json!({ "add_labels": labels.join(",") }))
            .send()
            .await?;
        check(resp).await.map(|_| ())
    }

    pub async fn delete(
        &self,
        owner: &str,
        repo: &str,
        iid: u32,
        note: i64,
    ) -> Result<(), GitlabError> {
        let resp = self
            .http
            .delete(format!("{}/{note}", self.notes_url(owner, repo, iid)))
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await?;
        check(resp).await.map(|_| ())
    }

    /// The token's own username, so the forward sync can drop the bot's notes as echoes.
    pub async fn username(&self) -> Option<&str> {
        static NAME: OnceCell<Option<String>> = OnceCell::const_new();
        NAME.get_or_init(|| async {
            let resp = self
                .http
                .get(format!("{}/user", self.api))
                .header("PRIVATE-TOKEN", &self.token)
                .send()
                .await
                .ok()?;
            let user = check(resp).await.ok()?.json::<User>().await.ok()?;
            Some(user.username)
        })
        .await
        .as_deref()
    }
}

async fn check(resp: reqwest::Response) -> Result<reqwest::Response, GitlabError> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = resp.text().await.unwrap_or_default();
    Err(GitlabError::Status {
        status,
        body: body.chars().take(300).collect(),
    })
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_parse_and_skip_bad_entries() {
        let r = parse_routes(
            " kbve/workspace=342732838598082562:1478278376925036617 , bad, a/b/c=1:2, x/y=0:2, KBVE/Other=1:2",
        );
        assert_eq!(r.len(), 2);
        assert_eq!(
            r[&("kbve".into(), "workspace".into())],
            GitlabRoute {
                guild_id: serenity::GuildId::new(342732838598082562),
                forum_channel_id: serenity::ChannelId::new(1478278376925036617),
            }
        );
        assert!(r.contains_key(&("kbve".into(), "other".into())));
    }

    fn issue_json(confidential: bool) -> serde_json::Value {
        serde_json::json!({
            "iid": 276, "title": "gl commands", "state": "opened",
            "author": {"username": "h0lybyte"},
            "labels": [{"name": "type::feature", "color": "#428BCA"}],
            "created_at": "2026-11-28T00:00:00Z", "updated_at": "2026-12-03T00:00:00Z",
            "web_url": "https://gitlab.com/kbve/workspace/-/issues/276",
            "assignees": [{"username": "a"}, {"username": "b"}],
            "description": "body", "user_notes_count": 4, "confidential": confidential
        })
    }

    #[test]
    fn issue_converts_to_the_github_shape() {
        let issue: GlIssue = serde_json::from_value(issue_json(false)).unwrap();
        let gh = issue.into_public().unwrap();
        assert_eq!(gh.number, 276);
        assert_eq!(gh.state, "open");
        assert_eq!(gh.user.login, "h0lybyte");
        assert_eq!(gh.labels[0].name, "type::feature");
        assert_eq!(gh.labels[0].color.as_deref(), Some("428BCA"));
        assert_eq!(gh.assignees.len(), 2);
        assert_eq!(gh.comments, 4);
        assert!(gh.pull_request.is_none());
    }

    #[test]
    fn confidential_issue_is_never_public() {
        let issue: GlIssue = serde_json::from_value(issue_json(true)).unwrap();
        assert!(issue.into_public().is_none());
    }

    #[test]
    fn closed_issue_and_plain_labels_convert() {
        let mut v = issue_json(false);
        v["state"] = "closed".into();
        v["labels"] = serde_json::json!(["bug"]);
        v.as_object_mut().unwrap().remove("assignees");
        let gh = serde_json::from_value::<GlIssue>(v)
            .unwrap()
            .into_public()
            .unwrap();
        assert_eq!(gh.state, "closed");
        assert_eq!(gh.labels[0].name, "bug");
        assert!(gh.labels[0].color.is_none());
        assert!(gh.assignees.is_empty());
    }

    #[test]
    fn draft_mr_converts_to_a_pull() {
        let mr: GlMr = serde_json::from_value(serde_json::json!({
            "iid": 908, "title": "Draft: osrs", "state": "opened",
            "author": {"username": "bot"}, "source_branch": "wt/osrs", "sha": "abc",
            "created_at": "2026-12-02T00:00:00Z", "updated_at": "2026-12-02T00:00:00Z",
            "web_url": "https://gitlab.com/kbve/workspace/-/merge_requests/908",
            "draft": true, "labels": []
        }))
        .unwrap();
        let pr = GitHubPull::from(mr);
        assert_eq!(pr.number, 908);
        assert!(pr.draft);
        assert_eq!(pr.head.ref_name, "wt/osrs");
        assert_eq!(pr.state, "open");
    }

    fn mr(title: &str, branch: &str) -> GlMr {
        serde_json::from_value(serde_json::json!({
            "iid": 1, "title": title, "state": "opened", "author": {"username": "u"},
            "source_branch": branch, "created_at": "x", "updated_at": "x", "web_url": "x"
        }))
        .unwrap()
    }

    #[test]
    fn mr_naming_a_confidential_issue_is_hidden() {
        let secret: GlIssue = serde_json::from_value({
            let mut v = issue_json(true);
            v["iid"] = 42.into();
            v["title"] = "rotate the leaked key".into();
            v
        })
        .unwrap();
        let hidden = [secret];
        assert!(mr("Resolve \"rotate the leaked key\"", "fix-it").names_any(&hidden));
        assert!(mr("chore: tidy", "42-rotate-the-leaked-key").names_any(&hidden));
        assert!(!mr("chore: tidy", "420-other").names_any(&hidden));
        assert!(!mr("chore: tidy", "wt/osrs").names_any(&hidden));
        for branch in ["wt/issue-42", "wt/issue-42-2", "claude/issue-42-slug"] {
            assert!(mr("chore: tidy", branch).names_any(&hidden), "{branch}");
        }
        for branch in ["wt/issue-420", "wt/issue-4", "wt/issue-7-42"] {
            assert!(!mr("chore: tidy", branch).names_any(&hidden), "{branch}");
        }
        assert!(mr("fix: tidy (#42)", "fix").names_any(&hidden));
        assert!(!mr("fix: tidy (#421)", "fix").names_any(&hidden));
    }

    #[test]
    fn list_urls_drop_confidential_and_closed() {
        let issues = GitlabClient::new(API, "t").open_issues_url("kbve", "workspace", 10);
        assert!(issues.starts_with("https://gitlab.com/api/v4/projects/kbve%2Fworkspace/issues?"));
        assert!(issues.contains("state=opened"));
        assert!(issues.contains("confidential=false"));
        assert!(issues.contains("per_page=10"));
        let mrs = GitlabClient::new(API, "t").open_mrs_url("kbve", "workspace", 25);
        assert!(mrs.contains("/merge_requests?state=opened"));
    }

    #[test]
    fn project_path_is_encoded() {
        assert_eq!(
            GitlabClient::new(API, "t").notes_url("kbve", "workspace", 157),
            "https://gitlab.com/api/v4/projects/kbve%2Fworkspace/issues/157/notes"
        );
    }

    fn project_json() -> serde_json::Value {
        serde_json::json!({
            "id": 7, "path": "workspace", "path_with_namespace": "kbve/workspace",
            "description": "monorepo", "default_branch": "main", "visibility": "private",
            "web_url": "https://gitlab.com/kbve/workspace", "open_issues_count": 61
        })
    }

    #[test]
    fn project_converts_to_the_github_shape() {
        let p: GlProject = serde_json::from_value(project_json()).unwrap();
        let repo = p.into_repo(50);
        assert_eq!(repo.name, "workspace");
        assert_eq!(repo.full_name, "kbve/workspace");
        assert_eq!(repo.description.as_deref(), Some("monorepo"));
        assert_eq!(repo.default_branch, "main");
        assert_eq!(repo.html_url, "https://gitlab.com/kbve/workspace");
        assert_eq!(repo.open_issues_count, 50);
    }

    #[test]
    fn empty_project_converts_without_branch_or_description() {
        let mut v = project_json();
        v["description"] = "".into();
        v["default_branch"] = serde_json::Value::Null;
        let repo = serde_json::from_value::<GlProject>(v).unwrap().into_repo(0);
        assert!(repo.description.is_none());
        assert_eq!(repo.default_branch, "none");
    }

    use wiremock::matchers::{header, path, query_param};
    use wiremock::{Mock, MockBuilder, MockServer, ResponseTemplate};

    const PROJECT: &str = "/projects/kbve%2Fworkspace";

    fn client(server: &MockServer) -> GitlabClient {
        GitlabClient::new(&server.uri(), "t")
    }

    fn at(suffix: &str) -> MockBuilder {
        Mock::given(path(format!("{PROJECT}{suffix}"))).and(header("PRIVATE-TOKEN", "t"))
    }

    fn ok(body: serde_json::Value) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(body)
    }

    #[tokio::test]
    async fn project_open_count_leaves_out_confidential_issues() {
        let server = MockServer::start().await;
        at("").respond_with(ok(project_json())).mount(&server).await;
        at("/issues_statistics")
            .and(query_param("confidential", "false"))
            .respond_with(ok(serde_json::json!({
                "statistics": {"counts": {"all": 90, "closed": 40, "opened": 50}}
            })))
            .mount(&server)
            .await;
        let repo = client(&server).project("kbve", "workspace").await.unwrap();
        assert_eq!(repo.open_issues_count, 50);
    }

    #[tokio::test]
    async fn project_without_a_public_count_is_an_error() {
        let server = MockServer::start().await;
        at("").respond_with(ok(project_json())).mount(&server).await;
        assert!(client(&server).project("kbve", "workspace").await.is_err());
    }

    #[tokio::test]
    async fn languages_come_largest_first() {
        let server = MockServer::start().await;
        at("/languages")
            .respond_with(ok(serde_json::json!({
                "Astro": 4.5, "Rust": 71.25, "TypeScript": 20
            })))
            .mount(&server)
            .await;
        let langs = client(&server)
            .languages("kbve", "workspace")
            .await
            .unwrap();
        let names: Vec<_> = langs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Rust", "TypeScript", "Astro"]);
        assert_eq!(langs[0].1, 71.25);
    }

    #[tokio::test]
    async fn add_labels_puts_them_on_the_issue() {
        use wiremock::matchers::{body_json, method};
        let server = MockServer::start().await;
        at("/issues/369")
            .and(method("PUT"))
            .and(body_json(
                serde_json::json!({"add_labels": "dispatch::claude"}),
            ))
            .respond_with(ok(serde_json::json!({"iid": 369})))
            .expect(1)
            .mount(&server)
            .await;
        client(&server)
            .add_labels("kbve", "workspace", 369, &["dispatch::claude"])
            .await
            .unwrap();
    }

    fn secret(iid: u64) -> serde_json::Value {
        let mut v = issue_json(true);
        v["iid"] = iid.into();
        v["title"] = format!("secret {iid}").into();
        serde_json::json!([v])
    }

    /// MR 1 names confidential issue 42, MR 2 names none; the issue pages are the given ones.
    async fn open_mrs_with(pages: Vec<ResponseTemplate>) -> Result<Vec<u64>, GitlabError> {
        let server = MockServer::start().await;
        let mr = |iid: u64, title: &str| {
            serde_json::json!({
                "iid": iid, "title": title, "state": "opened", "author": {"username": "u"},
                "source_branch": "fix", "created_at": "x", "updated_at": "x", "web_url": "x"
            })
        };
        at("/merge_requests")
            .respond_with(ok(serde_json::json!([
                mr(1, "Resolve \"secret 42\""),
                mr(2, "chore: tidy")
            ])))
            .mount(&server)
            .await;
        for (i, page) in pages.into_iter().enumerate() {
            at("/issues")
                .and(query_param("confidential", "true"))
                .and(query_param("page", (i + 1).to_string()))
                .respond_with(page)
                .expect(1)
                .mount(&server)
                .await;
        }
        let mrs = client(&server).open_mrs("kbve", "workspace", 25).await?;
        Ok(mrs.into_iter().map(|m| m.number).collect())
    }

    #[tokio::test]
    async fn mr_naming_a_confidential_issue_past_the_first_page_is_hidden() {
        let shown = open_mrs_with(vec![
            ok(secret(41)).insert_header("x-next-page", "2"),
            ok(secret(42)).insert_header("x-next-page", ""),
        ])
        .await;
        assert_eq!(shown.unwrap(), [2]);
    }

    #[tokio::test]
    async fn confidential_pages_without_a_header_run_to_the_empty_one() {
        let shown = open_mrs_with(vec![
            ok(secret(41)),
            ok(secret(42)),
            ok(serde_json::json!([])),
        ])
        .await;
        assert_eq!(shown.unwrap(), [2]);
    }

    #[tokio::test]
    async fn mrs_are_withheld_when_a_confidential_page_fails() {
        let shown = open_mrs_with(vec![
            ok(secret(41)).insert_header("x-next-page", "2"),
            ResponseTemplate::new(500),
        ])
        .await;
        assert!(shown.is_err());
    }

    #[tokio::test]
    async fn private_mrs_are_those_naming_a_confidential_issue_and_those_not_returned() {
        let server = MockServer::start().await;
        let mr = |iid: u64, branch: &str| {
            serde_json::json!({
                "iid": iid, "title": "chore: tidy", "state": "merged",
                "author": {"username": "u"}, "source_branch": branch,
                "created_at": "x", "updated_at": "x", "web_url": "x"
            })
        };
        at("/issues")
            .and(query_param("confidential", "true"))
            .respond_with(ok(secret(42)).insert_header("x-next-page", ""))
            .mount(&server)
            .await;
        at("/merge_requests")
            .and(query_param("state", "all"))
            .respond_with(ok(serde_json::json!([
                mr(1, "wt/issue-42-2"),
                mr(2, "wt/issue-7")
            ])))
            .expect(1)
            .mount(&server)
            .await;
        let ask = async |mrs: &[u64]| {
            let got = client(&server)
                .private_among("kbve", "workspace", mrs)
                .await;
            got.unwrap()
        };
        let want = |mrs: &[u64]| Private {
            issues: [42].into(),
            mrs: mrs.iter().copied().collect(),
        };
        assert_eq!(ask(&[1, 2, 3]).await, want(&[1, 3]));
        assert_eq!(ask(&[]).await, want(&[]));
    }

    #[tokio::test]
    async fn private_among_fails_when_either_list_does() {
        for (issues, mrs) in [(500, 200), (200, 500)] {
            let server = MockServer::start().await;
            let answer =
                |status| ResponseTemplate::new(status).set_body_json(serde_json::json!([]));
            at("/issues")
                .respond_with(answer(issues))
                .mount(&server)
                .await;
            at("/merge_requests")
                .respond_with(answer(mrs))
                .mount(&server)
                .await;
            let got = client(&server)
                .private_among("kbve", "workspace", &[1])
                .await;
            assert!(got.is_err());
        }
    }

    #[tokio::test]
    async fn notes_carry_who_wrote_them_and_when_they_were_edited() {
        let server = MockServer::start().await;
        at("/issues/532/notes")
            .and(query_param("order_by", "updated_at"))
            .and(query_param("sort", "desc"))
            .respond_with(ok(serde_json::json!([{
                "id": 1, "body": "b", "author": {"username": "u"}, "system": false,
                "created_at": "2026-12-24T00:00:00Z", "updated_at": "2026-12-24T00:09:00Z"
            }])))
            .mount(&server)
            .await;
        let notes = client(&server).notes("kbve", "workspace", 532).await;
        let want = IssueNote {
            body: "b".into(),
            author: "u".into(),
            updated_at: "2026-12-24T00:09:00Z".into(),
        };
        assert_eq!(notes.unwrap(), [want]);
    }
}
