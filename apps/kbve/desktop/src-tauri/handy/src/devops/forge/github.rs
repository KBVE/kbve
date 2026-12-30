//! GitHub CLI integration for issue management.
//!
//! Uses the `gh` CLI to interact with GitHub issues, providing
//! task queue functionality for coding agents.

use super::*;

const ALL: u32 = 2000;
use serde::Deserialize;
use std::process::Command;

/// Check GitHub CLI authentication status.
pub fn check_auth_status() -> ForgeAuthStatus {
    let output = Command::new("gh")
        .args(["auth", "status", "--show-token"])
        .output();

    match output {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let combined = format!("{}{}", stdout, stderr);

            if output.status.success() || combined.contains("Logged in to") {
                // Parse username from output
                let username = combined
                    .lines()
                    .find(|line| line.contains("Logged in to"))
                    .and_then(|line| {
                        // Format: "✓ Logged in to github.com account username (keyring)"
                        line.split("account ")
                            .nth(1)
                            .map(|s| s.split_whitespace().next().unwrap_or("").to_string())
                    });

                // Parse scopes
                let scopes = combined
                    .lines()
                    .find(|line| line.contains("Token scopes:"))
                    .map(|line| {
                        line.split("Token scopes:")
                            .nth(1)
                            .unwrap_or("")
                            .split(',')
                            .map(|s| s.trim().trim_matches('\'').to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();

                ForgeAuthStatus {
                    authenticated: true,
                    username,
                    scopes,
                    error: None,
                }
            } else {
                ForgeAuthStatus {
                    authenticated: false,
                    username: None,
                    scopes: vec![],
                    error: Some(combined.trim().to_string()),
                }
            }
        }
        Err(e) => ForgeAuthStatus {
            authenticated: false,
            username: None,
            scopes: vec![],
            error: Some(format!("Failed to run gh: {}", e)),
        },
    }
}

/// List issues from a repository.
pub fn list_issues(
    repo: &str,
    state: Option<&str>,
    labels: Option<Vec<&str>>,
    limit: Option<u32>,
) -> Result<Vec<ForgeIssue>, String> {
    let mut args = vec![
        "issue",
        "list",
        "--repo",
        repo,
        "--json",
        "number,title,body,state,url,labels,assignees,author,createdAt,updatedAt",
    ];

    let state_str;
    if let Some(s) = state {
        state_str = s.to_string();
        args.push("--state");
        args.push(&state_str);
    }

    let labels_str;
    if let Some(l) = labels {
        labels_str = l.join(",");
        args.push("--label");
        args.push(&labels_str);
    }

    // gh lists 30 when no limit is given; no limit here means all of them.
    let limit_str = limit.unwrap_or(ALL).to_string();
    args.push("--limit");
    args.push(&limit_str);

    let output = Command::new("gh")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue list failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json_str = String::from_utf8_lossy(&output.stdout);

    // Parse the JSON response
    #[derive(Deserialize)]
    struct GhIssue {
        number: u64,
        title: String,
        body: Option<String>,
        state: String,
        url: String,
        labels: Vec<GhLabel>,
        assignees: Vec<GhUser>,
        author: GhUser,
        #[serde(rename = "createdAt")]
        created_at: String,
        #[serde(rename = "updatedAt")]
        updated_at: String,
    }

    #[derive(Deserialize)]
    struct GhLabel {
        name: String,
    }

    #[derive(Deserialize)]
    struct GhUser {
        login: String,
    }

    let gh_issues: Vec<GhIssue> =
        serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse gh output: {}", e))?;

    Ok(gh_issues
        .into_iter()
        .map(|i| ForgeIssue {
            number: i.number,
            title: i.title,
            body: i.body,
            state: i.state,
            url: i.url,
            labels: i.labels.into_iter().map(|l| l.name).collect(),
            assignees: i.assignees.into_iter().map(|a| a.login).collect(),
            author: i.author.login,
            created_at: i.created_at,
            updated_at: i.updated_at,
            repo: repo.to_string(),
        })
        .collect())
}

/// Get details of a specific issue.
pub fn get_issue(repo: &str, number: u64) -> Result<ForgeIssue, String> {
    let output = Command::new("gh")
        .args([
            "issue",
            "view",
            &number.to_string(),
            "--repo",
            repo,
            "--json",
            "number,title,body,state,url,labels,assignees,author,createdAt,updatedAt",
        ])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue view failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json_str = String::from_utf8_lossy(&output.stdout);

    #[derive(Deserialize)]
    struct GhIssue {
        number: u64,
        title: String,
        body: Option<String>,
        state: String,
        url: String,
        labels: Vec<GhLabel>,
        assignees: Vec<GhUser>,
        author: GhUser,
        #[serde(rename = "createdAt")]
        created_at: String,
        #[serde(rename = "updatedAt")]
        updated_at: String,
    }

    #[derive(Deserialize)]
    struct GhLabel {
        name: String,
    }

    #[derive(Deserialize)]
    struct GhUser {
        login: String,
    }

    let gh_issue: GhIssue =
        serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse gh output: {}", e))?;

    Ok(ForgeIssue {
        number: gh_issue.number,
        title: gh_issue.title,
        body: gh_issue.body,
        state: gh_issue.state,
        url: gh_issue.url,
        labels: gh_issue.labels.into_iter().map(|l| l.name).collect(),
        assignees: gh_issue.assignees.into_iter().map(|a| a.login).collect(),
        author: gh_issue.author.login,
        created_at: gh_issue.created_at,
        updated_at: gh_issue.updated_at,
        repo: repo.to_string(),
    })
}

/// Create a new issue.
pub fn create_issue(
    repo: &str,
    title: &str,
    body: Option<&str>,
    labels: Option<Vec<&str>>,
) -> Result<ForgeIssue, String> {
    let mut args = vec!["issue", "create", "--repo", repo, "--title", title];

    let body_str;
    if let Some(b) = body {
        body_str = b.to_string();
        args.push("--body");
        args.push(&body_str);
    }

    let labels_str;
    if let Some(l) = labels {
        labels_str = l.join(",");
        args.push("--label");
        args.push(&labels_str);
    }

    let output = Command::new("gh")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue create failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    // Output is the issue URL, parse the number from it
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let number = url
        .split('/')
        .next_back()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| "Failed to parse issue number from URL".to_string())?;

    // Fetch the full issue details
    get_issue(repo, number)
}

/// Add a comment to an issue.
pub fn add_comment(repo: &str, number: u64, body: &str) -> Result<(), String> {
    let output = Command::new("gh")
        .args([
            "issue",
            "comment",
            &number.to_string(),
            "--repo",
            repo,
            "--body",
            body,
        ])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue comment failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}

/// List comments on an issue.
/// A pull request's conversation is its issue's.
pub fn list_pr_comments(repo: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    list_comments(repo, number)
}

pub fn list_comments(repo: &str, number: u64) -> Result<Vec<ForgeComment>, String> {
    let output = Command::new("gh")
        .args([
            "issue",
            "view",
            &number.to_string(),
            "--repo",
            repo,
            "--json",
            "comments",
        ])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue view failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json_str = String::from_utf8_lossy(&output.stdout);

    #[derive(Deserialize)]
    struct GhComments {
        comments: Vec<GhComment>,
    }

    #[derive(Deserialize)]
    struct GhComment {
        id: String,
        body: String,
        author: GhUser,
        #[serde(rename = "createdAt")]
        created_at: String,
    }

    #[derive(Deserialize)]
    struct GhUser {
        login: String,
    }

    let gh_comments: GhComments =
        serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse gh output: {}", e))?;

    Ok(gh_comments
        .comments
        .into_iter()
        .map(|c| ForgeComment {
            id: c.id.parse().unwrap_or(0),
            body: c.body,
            author: c.author.login,
            created_at: c.created_at,
        })
        .collect())
}

/// Update issue labels.
/// Labels that don't exist in the repo are silently skipped.
pub fn update_labels(
    repo: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    // Add labels one at a time, skipping any that don't exist
    for label in &add {
        let output = Command::new("gh")
            .args([
                "issue",
                "edit",
                &number.to_string(),
                "--repo",
                repo,
                "--add-label",
                label,
            ])
            .output()
            .map_err(|e| format!("Failed to execute gh: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            // Skip labels that don't exist in the repo
            if stderr.contains("not found") {
                eprintln!("Warning: label '{}' not found in repo, skipping", label);
                continue;
            }
            return Err(format!(
                "gh issue edit (add label '{}') failed: {}",
                label, stderr
            ));
        }
    }

    // Remove labels one at a time, skipping any that don't exist
    for label in &remove {
        let output = Command::new("gh")
            .args([
                "issue",
                "edit",
                &number.to_string(),
                "--repo",
                repo,
                "--remove-label",
                label,
            ])
            .output()
            .map_err(|e| format!("Failed to execute gh: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            // Skip labels that don't exist in the repo
            if stderr.contains("not found") {
                eprintln!("Warning: label '{}' not found in repo, skipping", label);
                continue;
            }
            return Err(format!(
                "gh issue edit (remove label '{}') failed: {}",
                label, stderr
            ));
        }
    }

    Ok(())
}

/// Close an issue with an optional comment.
pub fn close_issue(repo: &str, number: u64, comment: Option<&str>) -> Result<(), String> {
    // Add closing comment if provided
    if let Some(c) = comment {
        add_comment(repo, number, c)?;
    }

    let output = Command::new("gh")
        .args(["issue", "close", &number.to_string(), "--repo", repo])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue close failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}

/// Reopen a closed issue.
pub fn reopen_issue(repo: &str, number: u64) -> Result<(), String> {
    let output = Command::new("gh")
        .args(["issue", "reopen", &number.to_string(), "--repo", repo])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh issue reopen failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}

// ============================================================================
// Pull Request Functions
// ============================================================================

/// List pull requests from a repository.
pub fn list_prs(
    repo: &str,
    state: Option<&str>,
    base: Option<&str>,
    head: Option<&str>,
    limit: Option<u32>,
) -> Result<Vec<ForgePullRequest>, String> {
    let mut args = vec![
        "pr",
        "list",
        "--repo",
        repo,
        "--json",
        "number,title,body,state,url,headRefName,headRefOid,mergedAt,closedAt,baseRefName,isDraft,mergeable,labels,author,createdAt,updatedAt",
    ];

    let state_str;
    if let Some(s) = state {
        state_str = s.to_string();
        args.push("--state");
        args.push(&state_str);
    }

    let base_str;
    if let Some(b) = base {
        base_str = b.to_string();
        args.push("--base");
        args.push(&base_str);
    }
    if let Some(h) = head {
        args.push("--head");
        args.push(h);
    }

    // gh lists 30 when no limit is given; no limit here means all of them.
    let limit_str = limit.unwrap_or(ALL).to_string();
    args.push("--limit");
    args.push(&limit_str);

    let output = Command::new("gh")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh pr list failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json_str = String::from_utf8_lossy(&output.stdout);

    #[derive(Deserialize)]
    struct GhPr {
        number: u64,
        title: String,
        body: Option<String>,
        state: String,
        url: String,
        #[serde(rename = "headRefName")]
        head_ref_name: String,
        #[serde(rename = "headRefOid")]
        head_ref_oid: Option<String>,
        #[serde(rename = "mergedAt")]
        merged_at: Option<String>,
        #[serde(rename = "closedAt")]
        closed_at: Option<String>,
        #[serde(rename = "baseRefName")]
        base_ref_name: String,
        #[serde(rename = "isDraft")]
        is_draft: bool,
        mergeable: Option<String>,
        labels: Vec<GhLabel>,
        author: GhUser,
        #[serde(rename = "createdAt")]
        created_at: String,
        #[serde(rename = "updatedAt")]
        updated_at: String,
    }

    #[derive(Deserialize)]
    struct GhLabel {
        name: String,
    }

    #[derive(Deserialize)]
    struct GhUser {
        login: String,
    }

    let gh_prs: Vec<GhPr> =
        serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse gh output: {}", e))?;

    Ok(gh_prs
        .into_iter()
        .map(|p| ForgePullRequest {
            number: p.number,
            title: p.title,
            body: p.body,
            state: p.state,
            url: p.url,
            head_branch: p.head_ref_name,
            head_sha: p.head_ref_oid,
            ended_at: p.merged_at.or(p.closed_at),
            base_branch: p.base_ref_name,
            is_draft: p.is_draft,
            mergeable: p.mergeable.map(|m| m == "MERGEABLE"),
            merge_status: None,
            labels: p.labels.into_iter().map(|l| l.name).collect(),
            author: p.author.login,
            created_at: p.created_at,
            updated_at: p.updated_at,
            repo: repo.to_string(),
        })
        .collect())
}

/// Get details of a specific pull request.
pub fn get_pr(repo: &str, number: u64) -> Result<ForgePullRequest, String> {
    let output = Command::new("gh")
        .args([
            "pr",
            "view",
            &number.to_string(),
            "--repo",
            repo,
            "--json",
            "number,title,body,state,url,headRefName,headRefOid,mergedAt,closedAt,baseRefName,isDraft,mergeable,labels,author,createdAt,updatedAt",
        ])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh pr view failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json_str = String::from_utf8_lossy(&output.stdout);

    #[derive(Deserialize)]
    struct GhPr {
        number: u64,
        title: String,
        body: Option<String>,
        state: String,
        url: String,
        #[serde(rename = "headRefName")]
        head_ref_name: String,
        #[serde(rename = "headRefOid")]
        head_ref_oid: Option<String>,
        #[serde(rename = "mergedAt")]
        merged_at: Option<String>,
        #[serde(rename = "closedAt")]
        closed_at: Option<String>,
        #[serde(rename = "baseRefName")]
        base_ref_name: String,
        #[serde(rename = "isDraft")]
        is_draft: bool,
        mergeable: Option<String>,
        labels: Vec<GhLabel>,
        author: GhUser,
        #[serde(rename = "createdAt")]
        created_at: String,
        #[serde(rename = "updatedAt")]
        updated_at: String,
    }

    #[derive(Deserialize)]
    struct GhLabel {
        name: String,
    }

    #[derive(Deserialize)]
    struct GhUser {
        login: String,
    }

    let gh_pr: GhPr =
        serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse gh output: {}", e))?;

    Ok(ForgePullRequest {
        number: gh_pr.number,
        title: gh_pr.title,
        body: gh_pr.body,
        state: gh_pr.state,
        url: gh_pr.url,
        head_branch: gh_pr.head_ref_name,
        head_sha: gh_pr.head_ref_oid,
        ended_at: gh_pr.merged_at.or(gh_pr.closed_at),
        base_branch: gh_pr.base_ref_name,
        is_draft: gh_pr.is_draft,
        mergeable: gh_pr.mergeable.map(|m| m == "MERGEABLE"),
        merge_status: None,
        labels: gh_pr.labels.into_iter().map(|l| l.name).collect(),
        author: gh_pr.author.login,
        created_at: gh_pr.created_at,
        updated_at: gh_pr.updated_at,
        repo: repo.to_string(),
    })
}

/// Create a new pull request.
pub fn create_pr(
    repo: &str,
    title: &str,
    body: Option<&str>,
    base: &str,
    head: Option<&str>,
    draft: bool,
) -> Result<ForgePullRequest, String> {
    let mut args = vec![
        "pr", "create", "--repo", repo, "--title", title, "--base", base,
    ];

    let body_str;
    if let Some(b) = body {
        body_str = b.to_string();
        args.push("--body");
        args.push(&body_str);
    }

    let head_str;
    if let Some(h) = head {
        head_str = h.to_string();
        args.push("--head");
        args.push(&head_str);
    }

    if draft {
        args.push("--draft");
    }

    let output = Command::new("gh")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh pr create failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    // Output is the PR URL, parse the number from it
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let number = url
        .split('/')
        .next_back()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| "Failed to parse PR number from URL".to_string())?;

    // Fetch the full PR details
    get_pr(repo, number)
}

/// Get PR check status.
pub fn get_pr_checks(repo: &str, number: u64) -> Result<PrCheckStatus, String> {
    let output = Command::new("gh")
        .args([
            "pr",
            "checks",
            &number.to_string(),
            "--repo",
            repo,
            "--json",
            "name,state,conclusion",
        ])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    // gh pr checks returns non-zero if checks are failing, so we parse regardless
    let json_str = String::from_utf8_lossy(&output.stdout);

    #[derive(Deserialize)]
    struct GhCheck {
        #[allow(dead_code)]
        name: String,
        state: String,
        conclusion: Option<String>,
    }

    let checks: Vec<GhCheck> = if json_str.trim().is_empty() {
        vec![]
    } else {
        serde_json::from_str(&json_str).unwrap_or_default()
    };

    let mut passing = 0u32;
    let mut failing = 0u32;
    let mut pending = 0u32;

    for check in &checks {
        match check.state.as_str() {
            "COMPLETED" => {
                if check.conclusion.as_deref() == Some("SUCCESS") {
                    passing += 1;
                } else {
                    failing += 1;
                }
            }
            "IN_PROGRESS" | "QUEUED" | "PENDING" => pending += 1,
            _ => {}
        }
    }

    let total = checks.len() as u32;
    let state = if failing > 0 {
        "failure".to_string()
    } else if pending > 0 {
        "pending".to_string()
    } else if passing > 0 {
        "success".to_string()
    } else {
        "unknown".to_string()
    };

    Ok(PrCheckStatus {
        state,
        passing,
        failing,
        pending,
        total,
    })
}

/// Get PR review status.
pub fn get_pr_reviews(repo: &str, number: u64) -> Result<PrReviewStatus, String> {
    let output = Command::new("gh")
        .args([
            "pr",
            "view",
            &number.to_string(),
            "--repo",
            repo,
            "--json",
            "reviews",
        ])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh pr view failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json_str = String::from_utf8_lossy(&output.stdout);

    #[derive(Deserialize)]
    struct GhReviews {
        reviews: Vec<GhReview>,
    }

    #[derive(Deserialize)]
    struct GhReview {
        state: String,
    }

    let reviews: GhReviews =
        serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse gh output: {}", e))?;

    let mut approved = 0u32;
    let mut changes_requested = 0u32;
    let mut pending = 0u32;

    for review in &reviews.reviews {
        match review.state.as_str() {
            "APPROVED" => approved += 1,
            "CHANGES_REQUESTED" => changes_requested += 1,
            "PENDING" => pending += 1,
            _ => {}
        }
    }

    Ok(PrReviewStatus {
        approved,
        changes_requested,
        pending,
    })
}

/// Merge a pull request.
pub fn merge_pr(
    repo: &str,
    number: u64,
    method: Option<&str>,
    delete_branch: bool,
) -> Result<(), String> {
    let number_str = number.to_string();
    let mut args = vec!["pr", "merge", &number_str, "--repo", repo];

    match method {
        Some("squash") => args.push("--squash"),
        Some("rebase") => args.push("--rebase"),
        _ => args.push("--merge"),
    }

    if delete_branch {
        args.push("--delete-branch");
    }

    let output = Command::new("gh")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh pr merge failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}

/// Close a pull request without merging.
pub fn close_pr(repo: &str, number: u64, comment: Option<&str>) -> Result<(), String> {
    if let Some(c) = comment {
        // Add comment first
        let comment_output = Command::new("gh")
            .args([
                "pr",
                "comment",
                &number.to_string(),
                "--repo",
                repo,
                "--body",
                c,
            ])
            .output()
            .map_err(|e| format!("Failed to execute gh: {}", e))?;

        if !comment_output.status.success() {
            return Err(format!(
                "gh pr comment failed: {}",
                String::from_utf8_lossy(&comment_output.stderr)
            ));
        }
    }

    let output = Command::new("gh")
        .args(["pr", "close", &number.to_string(), "--repo", repo])
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if !output.status.success() {
        return Err(format!(
            "gh pr close failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}

pub fn update_issue_body(repo: &str, number: u64, body: &str) -> Result<(), String> {
    gh_ok(&[
        "issue",
        "edit",
        &number.to_string(),
        "--repo",
        repo,
        "--body",
        body,
    ])
}

/// Best effort per label: a repo without the status:: catalog has nothing to set.
pub fn update_pr_labels(
    repo: &str,
    number: u64,
    add: Vec<&str>,
    remove: Vec<&str>,
) -> Result<(), String> {
    let number = number.to_string();
    for (flag, labels) in [("--add-label", add), ("--remove-label", remove)] {
        for label in labels {
            if let Err(e) = gh_ok(&["pr", "edit", &number, "--repo", repo, flag, label]) {
                log::warn!("{} {} on #{}: {}", flag, label, number, e);
            }
        }
    }
    Ok(())
}

pub fn add_pr_labels(repo: &str, number: u64, labels: &[String]) -> Result<(), String> {
    for label in labels {
        gh_ok(&[
            "pr",
            "edit",
            &number.to_string(),
            "--repo",
            repo,
            "--add-label",
            label,
        ])?;
    }
    Ok(())
}

fn gh_ok(args: &[&str]) -> Result<(), String> {
    let output = Command::new("gh")
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute gh: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "gh {} failed: {}",
            args[..2].join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}
