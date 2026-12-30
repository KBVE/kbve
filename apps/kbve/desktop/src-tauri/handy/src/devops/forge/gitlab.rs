//! GitLab over `glab api`, which carries the user's glab login for the host.
//! States are reported the way `gh` reports them (`OPEN`, `CLOSED`, `MERGED`).

use super::*;
use serde::Deserialize;
use serde_json::Value;
use std::process::Command;

const PER_PAGE: u32 = 100;
/// Epic tracking lists every issue on a label; past this many pages it is not an epic.
const MAX_PAGES: u32 = 20;

/// Login-keychain service holding the app's own project token.
pub const APP_TOKEN_SERVICE: &str = "kbve-desktop-gitlab";

/// Calls GitLab as the app's project bot, on its own rate limit, unless a token is already set.
/// Call before any thread starts: it writes the process environment.
pub fn use_app_token() {
    if std::env::var_os("GITLAB_TOKEN").is_some() || !cfg!(target_os = "macos") {
        return;
    }
    let Ok(out) = Command::new("security")
        .args(["find-generic-password", "-s", APP_TOKEN_SERVICE, "-w"])
        .output()
    else {
        return;
    };
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && !token.is_empty() {
        std::env::set_var("GITLAB_TOKEN", token);
    }
}

fn project(path: &str) -> String {
    format!("projects/{}", encode(path))
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn query(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", k, encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn api(
    host: &str,
    method: &str,
    endpoint: &str,
    fields: &[(&str, String)],
) -> Result<Value, String> {
    if method == "GET" && fields.is_empty() {
        let key = format!("{host} {endpoint}");
        return super::cache::get(&key, || {
            Ok((api_uncached(host, method, endpoint, fields)?, None))
        })
        .map(|(v, _)| v);
    }
    let out = api_uncached(host, method, endpoint, fields)?;
    super::cache::forget();
    Ok(out)
}

/// Runs `glab api`, giving the response's headers and body. A token GitLab has told to wait
/// is refused here, and every answer's rate limit is kept.
fn glab_api(
    host: &str,
    method: &str,
    endpoint: &str,
    fields: &[(&str, String)],
) -> Result<(String, String), String> {
    super::limit::check(host)?;
    let mut cmd = Command::new("glab");
    cmd.args(["api", "--hostname", host, "--include"]);
    cmd.args(["--method", method, endpoint]);
    for (k, v) in fields {
        cmd.arg("--raw-field").arg(format!("{}={}", k, v));
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Failed to execute glab: {}", e))?;
    let raw = String::from_utf8_lossy(&output.stdout);
    let (head, body) = split_headers(&raw);
    super::limit::note(host, head);
    if !output.status.success() {
        return Err(format!(
            "glab api {} {} failed: {}",
            method,
            endpoint,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok((head.to_string(), body.to_string()))
}

fn api_uncached(
    host: &str,
    method: &str,
    endpoint: &str,
    fields: &[(&str, String)],
) -> Result<Value, String> {
    let (_, body) = glab_api(host, method, endpoint, fields)?;
    if body.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&body).map_err(|e| format!("Failed to parse glab output: {}", e))
}

fn get<T: for<'de> Deserialize<'de>>(host: &str, endpoint: &str) -> Result<T, String> {
    serde_json::from_value(api(host, "GET", endpoint, &[])?)
        .map_err(|e| format!("Unexpected GitLab response from {}: {}", endpoint, e))
}

/// Page one, with the total page count from its headers when GitLab sends one.
fn first_page(host: &str, endpoint: &str) -> Result<(Value, Option<u32>), String> {
    super::cache::get(&format!("{host} {endpoint} +pages"), || {
        first_page_uncached(host, endpoint)
    })
}

fn first_page_uncached(host: &str, endpoint: &str) -> Result<(Value, Option<u32>), String> {
    let (head, body) = glab_api(host, "GET", endpoint, &[])?;
    let pages = head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case("x-total-pages")
            .then(|| v.trim().parse().ok())
            .flatten()
    });
    let value = serde_json::from_str(body.trim())
        .map_err(|e| format!("Failed to parse glab output: {}", e))?;
    Ok((value, pages))
}

/// How many items a list endpoint holds, from the X-Total header of a one-item page.
fn total_of(host: &str, endpoint: &str) -> Result<u64, String> {
    let endpoint = format!("{endpoint}&per_page=1");
    super::cache::get(&format!("{host} {endpoint} +total"), || {
        let (head, _) = glab_api(host, "GET", &endpoint, &[])?;
        let total =
            header_total(&head).ok_or_else(|| format!("GitLab sent no X-Total for {endpoint}"))?;
        Ok((Value::from(total), None))
    })
    .and_then(|(v, _)| v.as_u64().ok_or_else(|| "bad cached total".to_string()))
}

fn header_total(head: &str) -> Option<u64> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("x-total")
            .then(|| v.trim().parse().ok())
            .flatten()
    })
}

/// Open merge requests and issues counted by GitLab, five small requests at once.
pub fn open_counts(host: &str, path: &str) -> Result<super::OpenCounts, String> {
    let mrs = format!("{}/merge_requests?state=opened", project(path));
    let issues = format!("{}/issues?state=opened", project(path));
    let asks = [
        mrs.clone(),
        format!("{mrs}&wip=yes"),
        format!("{mrs}&labels=status%3A%3Ablocked"),
        issues.clone(),
        format!("{issues}&labels=status%3A%3Ain-progress"),
    ];
    let got: Vec<Result<u64, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = asks
            .iter()
            .map(|e| scope.spawn(move || total_of(host, e)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("count thread panicked".into()))
            })
            .collect()
    });
    let mut n = got.into_iter();
    let mut next = || n.next().unwrap_or_else(|| Err("missing count".into()));
    Ok(super::OpenCounts {
        prs: next()?,
        drafts: next()?,
        waiting: next()?,
        issues: next()?,
        in_progress: next()?,
    })
}

fn split_headers(raw: &str) -> (&str, &str) {
    if !raw.starts_with("HTTP/") {
        return ("", raw);
    }
    let mut at = 0;
    for line in raw.split_inclusive('\n') {
        at += line.len();
        if line.trim().is_empty() {
            return (&raw[..at], &raw[at..]);
        }
    }
    (raw, "")
}

/// Reads every page up to `limit`: page one says how many there are, the rest are fetched at once.
fn get_pages<T: for<'de> Deserialize<'de> + Send>(
    host: &str,
    endpoint: &str,
    limit: Option<u32>,
) -> Result<Vec<T>, String> {
    let sep = if endpoint.contains('?') { '&' } else { '?' };
    let per_page = limit.map_or(PER_PAGE, |l| l.clamp(1, PER_PAGE));
    let page_url = |page: u32| format!("{}{}per_page={}&page={}", endpoint, sep, per_page, page);
    let wanted_pages = limit.map_or(MAX_PAGES, |l| l.div_ceil(per_page).min(MAX_PAGES));

    let (first, total_pages) = first_page(host, &page_url(1))?;
    let first: Vec<T> = serde_json::from_value(first)
        .map_err(|e| format!("Unexpected GitLab response from {}: {}", endpoint, e))?;
    let full = first.len() as u32 == per_page;
    let mut all = first;

    if full && wanted_pages > 1 {
        match total_pages {
            Some(total) => {
                let last = total.min(wanted_pages);
                let rest: Vec<Result<Vec<T>, String>> = std::thread::scope(|scope| {
                    let handles: Vec<_> = (2..=last)
                        .map(|page| {
                            let url = page_url(page);
                            scope.spawn(move || get::<Vec<T>>(host, &url))
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| {
                            h.join()
                                .unwrap_or_else(|_| Err("page fetch panicked".into()))
                        })
                        .collect()
                });
                for batch in rest {
                    all.extend(batch?);
                }
            }
            None => {
                for page in 2..=wanted_pages {
                    let batch: Vec<T> = get(host, &page_url(page))?;
                    let done = (batch.len() as u32) < per_page;
                    all.extend(batch);
                    if done {
                        break;
                    }
                }
            }
        }
    }
    if let Some(l) = limit {
        all.truncate(l as usize);
    }
    Ok(all)
}

#[derive(Deserialize)]
struct GlUser {
    username: String,
}

#[derive(Deserialize)]
struct GlIssue {
    iid: u64,
    title: String,
    description: Option<String>,
    state: String,
    web_url: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    assignees: Vec<GlUser>,
    author: GlUser,
    created_at: String,
    updated_at: String,
}

impl GlIssue {
    fn into_issue(self, path: &str) -> ForgeIssue {
        ForgeIssue {
            number: self.iid,
            title: self.title,
            body: self.description,
            state: issue_state(&self.state).to_string(),
            url: self.web_url,
            labels: self.labels,
            assignees: self.assignees.into_iter().map(|u| u.username).collect(),
            author: self.author.username,
            created_at: self.created_at,
            updated_at: self.updated_at,
            repo: path.to_string(),
        }
    }
}

fn issue_state(gl: &str) -> &'static str {
    match gl {
        "opened" => "OPEN",
        _ => "CLOSED",
    }
}

fn mr_state(gl: &str) -> &'static str {
    match gl {
        "opened" => "OPEN",
        "merged" => "MERGED",
        _ => "CLOSED",
    }
}

/// `gh` takes open/closed/merged/all; GitLab says opened.
fn state_param(state: &str) -> String {
    match state {
        "open" | "OPEN" => "opened".to_string(),
        other => other.to_lowercase(),
    }
}

pub fn check_auth_status(host: &str) -> ForgeAuthStatus {
    match get::<GlUser>(host, "user") {
        Ok(user) => ForgeAuthStatus {
            authenticated: true,
            username: Some(user.username),
            scopes: vec![],
            error: None,
        },
        Err(e) => ForgeAuthStatus {
            authenticated: false,
            username: None,
            scopes: vec![],
            error: Some(e),
        },
    }
}

pub fn list_issues(
    host: &str,
    path: &str,
    state: Option<&str>,
    labels: Option<Vec<&str>>,
    limit: Option<u32>,
) -> Result<Vec<ForgeIssue>, String> {
    let mut q = vec![("state", state_param(state.unwrap_or("open")))];
    if let Some(l) = labels {
        q.push(("labels", l.join(",")));
    }
    let issues: Vec<GlIssue> = get_pages(
        host,
        &format!("{}/issues?{}", project(path), query(&q)),
        limit,
    )?;
    Ok(issues.into_iter().map(|i| i.into_issue(path)).collect())
}

#[derive(Deserialize)]
struct GlLabelRef {
    name: String,
}

#[derive(Deserialize)]
struct GlLabelEvent {
    id: u64,
    action: String,
    label: Option<GlLabelRef>,
    user: Option<GlUser>,
}

/// Who added `label` last, from the issue's label history; `None` when it was never added.
pub fn label_added_by(
    host: &str,
    path: &str,
    number: u64,
    label: &str,
) -> Result<Option<String>, String> {
    let events: Vec<GlLabelEvent> = get_pages(
        host,
        &format!("{}/issues/{}/resource_label_events", project(path), number),
        None,
    )?;
    Ok(last_adder(events, label))
}

fn last_adder(events: Vec<GlLabelEvent>, label: &str) -> Option<String> {
    events
        .into_iter()
        .filter(|e| e.label.as_ref().is_some_and(|l| l.name == label))
        .max_by_key(|e| e.id)
        .filter(|e| e.action == "add")
        .and_then(|e| e.user.map(|u| u.username))
}

pub fn get_issue(host: &str, path: &str, number: u64) -> Result<ForgeIssue, String> {
    let issue: GlIssue = get(host, &format!("{}/issues/{}", project(path), number))?;
    Ok(issue.into_issue(path))
}

pub fn create_issue(
    host: &str,
    path: &str,
    title: &str,
    body: Option<&str>,
    labels: Option<Vec<&str>>,
) -> Result<ForgeIssue, String> {
    let mut fields = vec![("title", title.to_string())];
    if let Some(b) = body {
        fields.push(("description", b.to_string()));
    }
    if let Some(l) = labels {
        fields.push(("labels", l.join(",")));
    }
    let v = api(host, "POST", &format!("{}/issues", project(path)), &fields)?;
    let issue: GlIssue = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(issue.into_issue(path))
}

pub fn add_comment(host: &str, path: &str, number: u64, body: &str) -> Result<(), String> {
    api(
        host,
        "POST",
        &format!("{}/issues/{}/notes", project(path), number),
        &[("body", body.to_string())],
    )
    .map(|_| ())
}

pub fn list_comments(host: &str, path: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    notes(host, path, "issues", number)
}

pub fn list_pr_comments(host: &str, path: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    notes(host, path, "merge_requests", number)
}

/// This token's own username. Never from the shared cache, which other accounts fill too.
fn account(host: &str) -> Result<String, String> {
    let user = api_uncached(host, "GET", "user", &[])?;
    serde_json::from_value::<GlUser>(user)
        .map(|u| u.username)
        .map_err(|e| format!("Unexpected GitLab response from user: {e}"))
}

/// An issue's notes by this token's own account.
pub fn my_notes(host: &str, path: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    let me = account(host)?;
    Ok(notes(host, path, "issues", number)?
        .into_iter()
        .filter(|n| n.author == me)
        .collect())
}

/// Adds a note and gives its id. Like `edit_note`, leaves the shared cache of reads alone.
pub fn create_note(host: &str, path: &str, number: u64, body: &str) -> Result<u64, String> {
    let endpoint = format!("{}/issues/{}/notes", project(path), number);
    api_uncached(host, "POST", &endpoint, &[("body", body.to_string())])?["id"]
        .as_u64()
        .ok_or_else(|| "GitLab gave the note no id".to_string())
}

pub fn edit_note(host: &str, path: &str, number: u64, id: u64, body: &str) -> Result<(), String> {
    let endpoint = format!("{}/issues/{}/notes/{}", project(path), number, id);
    api_uncached(host, "PUT", &endpoint, &[("body", body.to_string())]).map(|_| ())
}

fn notes(host: &str, path: &str, kind: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    #[derive(Deserialize)]
    struct GlNote {
        id: u64,
        body: String,
        author: GlUser,
        created_at: String,
        #[serde(default)]
        system: bool,
    }
    let notes: Vec<GlNote> = get_pages(
        host,
        &format!(
            "{}/{kind}/{}/notes?sort=asc&order_by=created_at",
            project(path),
            number
        ),
        None,
    )?;
    Ok(notes
        .into_iter()
        .filter(|n| !n.system)
        .map(|n| ForgeComment {
            id: n.id,
            body: n.body,
            author: n.author.username,
            created_at: n.created_at,
        })
        .collect())
}

pub fn update_labels(
    host: &str,
    path: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    put_labels(host, path, "issues", number, add, remove)
}

pub fn update_pr_labels(
    host: &str,
    path: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    put_labels(host, path, "merge_requests", number, add, remove)
}

fn put_labels(
    host: &str,
    path: &str,
    kind: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    let mut fields = vec![];
    if !add.is_empty() {
        fields.push(("add_labels", add.join(",")));
    }
    if !remove.is_empty() {
        fields.push(("remove_labels", remove.join(",")));
    }
    if fields.is_empty() {
        return Ok(());
    }
    api(
        host,
        "PUT",
        &format!("{}/{}/{}", project(path), kind, number),
        &fields,
    )
    .map(|_| ())
}

fn set_issue_state(host: &str, path: &str, number: u64, event: &str) -> Result<(), String> {
    api(
        host,
        "PUT",
        &format!("{}/issues/{}", project(path), number),
        &[("state_event", event.to_string())],
    )
    .map(|_| ())
}

pub fn close_issue(
    host: &str,
    path: &str,
    number: u64,
    comment: Option<&str>,
) -> Result<(), String> {
    if let Some(c) = comment {
        add_comment(host, path, number, c)?;
    }
    set_issue_state(host, path, number, "close")
}

pub fn reopen_issue(host: &str, path: &str, number: u64) -> Result<(), String> {
    set_issue_state(host, path, number, "reopen")
}

pub fn update_issue_body(host: &str, path: &str, number: u64, body: &str) -> Result<(), String> {
    api(
        host,
        "PUT",
        &format!("{}/issues/{}", project(path), number),
        &[("description", body.to_string())],
    )
    .map(|_| ())
}

#[derive(Deserialize)]
struct GlMergeRequest {
    iid: u64,
    title: String,
    description: Option<String>,
    state: String,
    web_url: String,
    source_branch: String,
    #[serde(default)]
    sha: Option<String>,
    #[serde(default)]
    merged_at: Option<String>,
    #[serde(default)]
    closed_at: Option<String>,
    target_branch: String,
    #[serde(default)]
    draft: bool,
    detailed_merge_status: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    author: GlUser,
    created_at: String,
    updated_at: String,
    head_pipeline: Option<GlPipeline>,
}

#[derive(Deserialize)]
struct GlPipeline {
    id: u64,
    #[serde(default)]
    sha: String,
    #[serde(default)]
    status: String,
}

impl GlMergeRequest {
    fn into_pr(self, path: &str) -> ForgePullRequest {
        let merge_status = self.detailed_merge_status.clone();
        let mergeable = match self.detailed_merge_status.as_deref() {
            Some("mergeable") => Some(true),
            Some("checking") | Some("unchecked") | Some("preparing") | None => None,
            Some(_) => Some(false),
        };
        ForgePullRequest {
            number: self.iid,
            title: self.title,
            body: self.description,
            state: mr_state(&self.state).to_string(),
            url: self.web_url,
            head_branch: self.source_branch,
            head_sha: self.sha,
            ended_at: self.merged_at.or(self.closed_at),
            base_branch: self.target_branch,
            is_draft: self.draft,
            mergeable,
            merge_status,
            labels: self.labels,
            author: self.author.username,
            created_at: self.created_at,
            updated_at: self.updated_at,
            repo: path.to_string(),
        }
    }
}

pub fn list_prs(
    host: &str,
    path: &str,
    state: Option<&str>,
    base: Option<&str>,
    head: Option<&str>,
    limit: Option<u32>,
) -> Result<Vec<ForgePullRequest>, String> {
    let mut q = vec![("state", state_param(state.unwrap_or("open")))];
    if let Some(b) = base {
        q.push(("target_branch", b.to_string()));
    }
    if let Some(h) = head {
        q.push(("source_branch", h.to_string()));
    }
    let mrs: Vec<GlMergeRequest> = get_pages(
        host,
        &format!("{}/merge_requests?{}", project(path), query(&q)),
        limit,
    )?;
    Ok(mrs.into_iter().map(|m| m.into_pr(path)).collect())
}

/// Every path an MR adds, changes, moves or deletes, from its first hundred diffs.
pub fn changed_paths(host: &str, path: &str, number: u64) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct GlDiff {
        old_path: String,
        new_path: String,
    }
    let diffs: Vec<GlDiff> = get(
        host,
        &format!(
            "{}/merge_requests/{}/diffs?per_page=100",
            project(path),
            number
        ),
    )?;
    Ok(diffs
        .into_iter()
        .flat_map(|d| [d.old_path, d.new_path])
        .collect())
}

fn get_mr(host: &str, path: &str, number: u64) -> Result<GlMergeRequest, String> {
    get(
        host,
        &format!("{}/merge_requests/{}", project(path), number),
    )
}

pub fn get_pr(host: &str, path: &str, number: u64) -> Result<ForgePullRequest, String> {
    Ok(get_mr(host, path, number)?.into_pr(path))
}

fn current_branch() -> Result<String, String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .map_err(|e| format!("Failed to execute git: {}", e))?;
    if !out.status.success() {
        return Err("No source branch given and the current branch is unknown".to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn create_pr(
    host: &str,
    path: &str,
    title: &str,
    body: Option<&str>,
    base: &str,
    head: Option<&str>,
    draft: bool,
) -> Result<ForgePullRequest, String> {
    let source = match head {
        Some(h) => h.to_string(),
        None => current_branch()?,
    };
    let title = if draft && !title.starts_with("Draft:") {
        format!("Draft: {}", title)
    } else {
        title.to_string()
    };
    let mut fields = vec![
        ("source_branch", source),
        ("target_branch", base.to_string()),
        ("title", title),
        ("remove_source_branch", "true".to_string()),
    ];
    if let Some(b) = body {
        fields.push(("description", b.to_string()));
    }
    let v = api(
        host,
        "POST",
        &format!("{}/merge_requests", project(path)),
        &fields,
    )?;
    let mr: GlMergeRequest = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(mr.into_pr(path))
}

pub fn changed_pipeline_refs(host: &str, path: &str, since: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct GlRef {
        #[serde(rename = "ref")]
        git_ref: String,
    }
    let refs: Vec<GlRef> = get(
        host,
        &format!(
            "{}/pipelines?updated_after={}&per_page=100",
            project(path),
            encode(since)
        ),
    )?;
    Ok(refs.into_iter().map(|r| r.git_ref).collect())
}

/// GitLab's detailed_merge_status, such as conflict or need_rebase.
pub fn merge_status(host: &str, path: &str, number: u64) -> Result<Option<String>, String> {
    Ok(get_mr(host, path, number)?.detailed_merge_status)
}

pub fn head_pipeline(host: &str, path: &str, number: u64) -> Result<Option<HeadPipeline>, String> {
    #[derive(Deserialize)]
    struct GlJob {
        name: String,
        status: String,
        #[serde(default)]
        allow_failure: bool,
    }
    let Some(pipeline) = get_mr(host, path, number)?.head_pipeline else {
        return Ok(None);
    };
    let failed = if pipeline.status == "failed" {
        let jobs: Vec<GlJob> = get_pages(
            host,
            &format!("{}/pipelines/{}/jobs", project(path), pipeline.id),
            None,
        )?;
        jobs.into_iter()
            .filter(|j| j.status == "failed" && !j.allow_failure)
            .map(|j| j.name)
            .collect()
    } else {
        Vec::new()
    };
    Ok(Some(HeadPipeline {
        sha: pipeline.sha,
        status: pipeline.status,
        failed,
    }))
}

pub fn get_pr_checks(host: &str, path: &str, number: u64) -> Result<PrCheckStatus, String> {
    #[derive(Deserialize)]
    struct GlJob {
        status: String,
        #[serde(default)]
        allow_failure: bool,
    }
    let Some(pipeline) = get_mr(host, path, number)?.head_pipeline else {
        return Ok(PrCheckStatus {
            state: "unknown".to_string(),
            passing: 0,
            failing: 0,
            pending: 0,
            total: 0,
        });
    };
    let jobs: Vec<GlJob> = get_pages(
        host,
        &format!("{}/pipelines/{}/jobs", project(path), pipeline.id),
        None,
    )?;
    let (mut passing, mut failing, mut pending) = (0u32, 0u32, 0u32);
    for job in &jobs {
        match job.status.as_str() {
            "success" => passing += 1,
            "failed" if !job.allow_failure => failing += 1,
            "created"
            | "pending"
            | "running"
            | "preparing"
            | "waiting_for_resource"
            | "scheduled" => pending += 1,
            _ => {}
        }
    }
    let state = if failing > 0 {
        "failure"
    } else if pending > 0 {
        "pending"
    } else if passing > 0 {
        "success"
    } else {
        "unknown"
    };
    Ok(PrCheckStatus {
        state: state.to_string(),
        passing,
        failing,
        pending,
        total: jobs.len() as u32,
    })
}

pub fn get_pr_reviews(host: &str, path: &str, number: u64) -> Result<PrReviewStatus, String> {
    #[derive(Deserialize)]
    struct GlApprovals {
        #[serde(default)]
        approved_by: Vec<Value>,
        #[serde(default)]
        approvals_left: u32,
    }
    #[derive(Deserialize)]
    struct GlReviewer {
        state: String,
    }
    let approvals: GlApprovals = get(
        host,
        &format!("{}/merge_requests/{}/approvals", project(path), number),
    )?;
    let reviewers: Vec<GlReviewer> = get(
        host,
        &format!("{}/merge_requests/{}/reviewers", project(path), number),
    )
    .unwrap_or_default();
    Ok(PrReviewStatus {
        approved: approvals.approved_by.len() as u32,
        changes_requested: reviewers
            .iter()
            .filter(|r| r.state == "requested_changes")
            .count() as u32,
        pending: approvals.approvals_left,
    })
}

/// `rebase` falls back to a plain merge: GitLab's project settings own the merge method.
pub fn merge_pr(
    host: &str,
    path: &str,
    number: u64,
    method: Option<&str>,
    delete_branch: bool,
) -> Result<(), String> {
    api(
        host,
        "PUT",
        &format!("{}/merge_requests/{}/merge", project(path), number),
        &[
            ("squash", (method == Some("squash")).to_string()),
            ("should_remove_source_branch", delete_branch.to_string()),
        ],
    )
    .map(|_| ())
}

pub fn close_pr(host: &str, path: &str, number: u64, comment: Option<&str>) -> Result<(), String> {
    if let Some(c) = comment {
        api(
            host,
            "POST",
            &format!("{}/merge_requests/{}/notes", project(path), number),
            &[("body", c.to_string())],
        )?;
    }
    api(
        host,
        "PUT",
        &format!("{}/merge_requests/{}", project(path), number),
        &[("state_event", "close".to_string())],
    )
    .map(|_| ())
}

pub fn add_pr_labels(host: &str, path: &str, number: u64, labels: &[String]) -> Result<(), String> {
    if labels.is_empty() {
        return Ok(());
    }
    api(
        host,
        "PUT",
        &format!("{}/merge_requests/{}", project(path), number),
        &[("add_labels", labels.join(","))],
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_path_is_encoded() {
        assert_eq!(project("kbve/workspace"), "projects/kbve%2Fworkspace");
        assert_eq!(query(&[("labels", "a b,c".into())]), "labels=a%20b%2Cc");
    }

    #[test]
    fn the_account_is_never_another_processs_cached_one() {
        let host = "account.example.com";
        let theirs = serde_json::json!({"username": "someone-else"});
        super::super::cache::get(&format!("{host} user"), || Ok((theirs, None))).unwrap();
        // Held, so asking GitLab is refused here and a cached answer would be the only one.
        super::super::limit::note(
            host,
            "HTTP/2.0 429 Too Many Requests\r\nRetry-After: 30\r\n",
        );
        assert!(super::super::limit::is_refusal(&account(host).unwrap_err()));
    }

    #[test]
    fn included_headers_split_from_the_body() {
        let raw = "HTTP/2.0 200 OK\r\nX-Total-Pages: 2\r\n\r\n[{\"iid\":1}]";
        assert_eq!(
            header_total("HTTP/2.0 200 OK\r\nx-total: 31\r\nX-Total-Pages: 31\r\n"),
            Some(31)
        );
        assert_eq!(
            header_total("HTTP/2.0 200 OK\r\nX-Total-Pages: 2\r\n"),
            None
        );
        let (head, body) = split_headers(raw);
        assert!(head.contains("X-Total-Pages: 2"));
        assert_eq!(body, "[{\"iid\":1}]");
        assert_eq!(split_headers("[]"), ("", "[]"));
    }

    fn label_events(raw: serde_json::Value) -> Vec<GlLabelEvent> {
        serde_json::from_value(raw).unwrap()
    }

    #[test]
    fn the_last_add_of_the_label_names_who_set_it() {
        let events = label_events(serde_json::json!([
            {"id": 3, "action": "add", "label": {"name": "dispatch::claude"}, "user": {"username": "bot"}},
            {"id": 1, "action": "add", "label": {"name": "dispatch::claude"}, "user": {"username": "owner"}},
            {"id": 2, "action": "remove", "label": {"name": "dispatch::claude"}, "user": {"username": "app"}},
            {"id": 4, "action": "add", "label": {"name": "type::feature"}, "user": {"username": "owner"}}
        ]));
        assert_eq!(
            last_adder(events, "dispatch::claude").as_deref(),
            Some("bot")
        );
    }

    #[test]
    fn a_removed_deleted_or_missing_label_has_no_adder() {
        let removed = label_events(serde_json::json!([
            {"id": 5, "action": "add", "label": {"name": "dispatch::claude"}, "user": {"username": "bot"}},
            {"id": 6, "action": "remove", "label": {"name": "dispatch::claude"}, "user": {"username": "app"}}
        ]));
        assert_eq!(last_adder(removed, "dispatch::claude"), None);
        let deleted = label_events(serde_json::json!([
            {"id": 7, "action": "add", "label": null, "user": {"username": "bot"}}
        ]));
        assert_eq!(last_adder(deleted, "dispatch::claude"), None);
        assert_eq!(last_adder(Vec::new(), "dispatch::claude"), None);
    }

    #[test]
    fn states_read_like_gh() {
        assert_eq!(issue_state("opened"), "OPEN");
        assert_eq!(mr_state("merged"), "MERGED");
        assert_eq!(mr_state("locked"), "CLOSED");
        assert_eq!(state_param("open"), "opened");
        assert_eq!(state_param("all"), "all");
    }
}
