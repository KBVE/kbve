//! `/gl` — GitLab issues, boards, merge requests and info for the project routed to this server.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use tracing::warn;

use crate::discord::bot::{Context, Error};
use crate::discord::branding;
use crate::discord::commands::github_board::{
    issue_detail_reply, issues_reply, noticeboard_reply, pulls_reply, repo_reply, taskboard_reply,
};
use crate::discord::github_permissions::{CommandRateLimiter, CommandTier, check_tier};
use crate::discord::gitlab::{self, GitlabClient, GitlabRoute};
use crate::discord::worker_snapshot;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, poise::ChoiceParameter)]
enum BoardKind {
    #[name = "notice"]
    Notice,
    #[name = "task"]
    Task,
}

fn limiter() -> &'static CommandRateLimiter {
    static LIMITER: OnceLock<CommandRateLimiter> = OnceLock::new();
    LIMITER.get_or_init(|| CommandRateLimiter::new(5, 60))
}

async fn gl_check(ctx: Context<'_>) -> Result<bool, Error> {
    if limiter().check_user(ctx.author().id.get()) {
        return Ok(true);
    }
    send_error(
        ctx,
        "You're using GitLab commands too quickly. Please wait a moment.",
    )
    .await?;
    Ok(false)
}

/// GitLab issues, boards, merge requests and project info.
#[poise::command(
    slash_command,
    guild_only,
    check = "gl_check",
    subcommands("issue", "issues", "mrs", "board", "repo", "agents", "dispatch")
)]
pub async fn gl(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// The project this server syncs, so another server's members cannot read it through the bot.
fn project_for(
    routes: &HashMap<(String, String), GitlabRoute>,
    guild: u64,
) -> Option<(String, String)> {
    let mut routed: Vec<_> = routes
        .iter()
        .filter(|(_, r)| r.guild_id.get() == guild)
        .map(|(k, _)| k.clone())
        .collect();
    routed.sort();
    routed.into_iter().next()
}

struct Target {
    client: GitlabClient,
    owner: String,
    repo: String,
}

impl Target {
    fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    fn web(&self, path: &str) -> String {
        format!("https://gitlab.com/{}/-/{path}", self.full_name())
    }
}

fn target(ctx: Context<'_>) -> Result<Target, String> {
    let guild = ctx.guild_id().map(|g| g.get()).unwrap_or_default();
    let (owner, repo) =
        project_for(gitlab::routes(), guild).ok_or("This server has no GitLab project linked.")?;
    let client = GitlabClient::from_env().ok_or("The bot has no GitLab token configured.")?;
    Ok(Target {
        client,
        owner,
        repo,
    })
}

async fn send_error(ctx: Context<'_>, msg: &str) -> Result<(), Error> {
    ctx.send(poise::CreateReply::default().content(msg).ephemeral(true))
        .await?;
    Ok(())
}

async fn run<F>(ctx: Context<'_>, name: &str, work: F) -> Result<(), Error>
where
    F: std::future::Future<Output = Result<poise::CreateReply, String>>,
{
    match tokio::time::timeout(COMMAND_TIMEOUT, work).await {
        Ok(Ok(reply)) => {
            ctx.send(reply).await?;
            Ok(())
        }
        Ok(Err(msg)) => send_error(ctx, &msg).await,
        Err(_) => {
            warn!(command = name, "gl command timed out");
            send_error(ctx, "GitLab took too long to answer — please try again.").await
        }
    }
}

fn gitlab_err(e: gitlab::GitlabError) -> String {
    warn!(error = %e, "gitlab request failed");
    "GitLab request failed — please try again.".to_owned()
}

/// View one issue by its number.
#[poise::command(slash_command, guild_only)]
async fn issue(ctx: Context<'_>, #[description = "Issue number"] number: u64) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Read).await? {
        return Ok(());
    }
    ctx.defer().await?;
    run(ctx, "issue", async {
        let t = target(ctx)?;
        let issue = t
            .client
            .issue(&t.owner, &t.repo, number)
            .await
            .map_err(gitlab_err)?
            .ok_or_else(|| format!("Issue #{number} not found."))?;
        issue_detail_reply(ctx, &issue, &t.full_name(), false).await
    })
    .await
}

/// List open issues.
#[poise::command(slash_command, guild_only)]
async fn issues(
    ctx: Context<'_>,
    #[description = "Max results (default: 10, max: 25)"] limit: Option<u8>,
) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Read).await? {
        return Ok(());
    }
    ctx.defer().await?;
    run(ctx, "issues", async {
        let t = target(ctx)?;
        let issues = t
            .client
            .open_issues(&t.owner, &t.repo, limit.unwrap_or(10).clamp(1, 25))
            .await
            .map_err(gitlab_err)?;
        issues_reply(ctx, &issues, &t.full_name(), &t.web("issues"), false).await
    })
    .await
}

/// List open merge requests.
#[poise::command(slash_command, guild_only)]
async fn mrs(
    ctx: Context<'_>,
    #[description = "Max results (default: 10, max: 25)"] limit: Option<u8>,
) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Read).await? {
        return Ok(());
    }
    ctx.defer().await?;
    run(ctx, "mrs", async {
        let t = target(ctx)?;
        let mrs = t
            .client
            .open_mrs(&t.owner, &t.repo, limit.unwrap_or(10).clamp(1, 25))
            .await
            .map_err(gitlab_err)?;
        pulls_reply(
            ctx,
            &mrs,
            &t.full_name(),
            &t.web("merge_requests"),
            "MRs",
            false,
        )
        .await
    })
    .await
}

/// Notice board (blockers and stale work) or task board.
#[poise::command(slash_command, guild_only)]
async fn board(
    ctx: Context<'_>,
    #[description = "Which board"] kind: BoardKind,
    #[description = "Stale threshold in days for the notice board (default: 3)"] stale_days: Option<
        u64,
    >,
    #[description = "Phase name shown on the task board"] phase: Option<String>,
) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Board).await? {
        return Ok(());
    }
    ctx.defer().await?;
    run(ctx, "board", async {
        let t = target(ctx)?;
        let issues = t
            .client
            .open_issues(&t.owner, &t.repo, 100)
            .await
            .map_err(gitlab_err)?;
        match kind {
            BoardKind::Notice => {
                let mrs = t
                    .client
                    .open_mrs(&t.owner, &t.repo, 100)
                    .await
                    .map_err(gitlab_err)?;
                noticeboard_reply(
                    ctx,
                    &issues,
                    &mrs,
                    &t.full_name(),
                    stale_days.unwrap_or(3),
                    false,
                )
                .await
            }
            BoardKind::Task => {
                let phase = phase.as_deref().unwrap_or("Current Phase");
                let url = format!("https://gitlab.com/{}", t.full_name());
                taskboard_reply(ctx, &issues, &t.full_name(), phase, &url, false).await
            }
        }
    })
    .await
}

/// Show the project's info card.
#[poise::command(slash_command, guild_only)]
async fn repo(ctx: Context<'_>) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Read).await? {
        return Ok(());
    }
    ctx.defer().await?;
    run(ctx, "repo", async {
        let t = target(ctx)?;
        let (project, languages) = tokio::join!(
            t.client.project(&t.owner, &t.repo),
            t.client.languages(&t.owner, &t.repo),
        );
        let project = project.map_err(gitlab_err)?;
        let languages = languages.unwrap_or_else(|e| {
            warn!(error = %e, "gitlab languages failed, card shown without them");
            Vec::new()
        });
        repo_reply(ctx, &project, &languages, false).await
    })
    .await
}

/// Show what the desktop's workers are on.
#[poise::command(slash_command, guild_only)]
async fn agents(ctx: Context<'_>) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Read).await? {
        return Ok(());
    }
    ctx.defer().await?;
    run(ctx, "agents", async {
        let t = target(ctx)?;
        if (t.owner.as_str(), t.repo.as_str()) != worker_snapshot::PROJECT {
            return Err(format!("No desktop works on {}.", t.full_name()));
        }
        let notes = t
            .client
            .notes(&t.owner, &t.repo, worker_snapshot::TRACKING_ISSUE)
            .await
            .map_err(|e| {
                warn!(error = %e, "gl agents: snapshot not read");
                worker_snapshot::UNREADABLE.to_owned()
            })?;
        let private = t
            .client
            .private_among(&t.owner, &t.repo, &worker_snapshot::mrs(&notes))
            .await
            .inspect_err(|e| warn!(error = %e, "gl agents: confidential issues not read"))
            .ok();
        let web = format!("https://gitlab.com/{}/-", t.full_name());
        let now = jiff::Timestamp::now().as_second();
        let embed = poise::serenity_prelude::CreateEmbed::new()
            .title("Desktop workers")
            .description(worker_snapshot::describe(
                &notes,
                private.as_ref(),
                &web,
                now,
            ))
            .color(branding::GH_GREEN)
            .author(branding::embed_author());
        Ok(poise::CreateReply::default().embed(embed))
    })
    .await
}

/// The label the desktop master polls for; it honours it only when this bot's account set it.
pub const DISPATCH_LABEL: &str = "dispatch::claude";

/// `GITLAB_DISPATCH_USERS=<discord user id>[,...]`; unset or empty lets nobody dispatch.
fn dispatchers() -> &'static [u64] {
    static IDS: OnceLock<Vec<u64>> = OnceLock::new();
    IDS.get_or_init(|| parse_ids(&std::env::var("GITLAB_DISPATCH_USERS").unwrap_or_default()))
}

fn parse_ids(spec: &str) -> Vec<u64> {
    spec.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| match s.parse::<u64>() {
            Ok(id) if id != 0 => Some(id),
            _ => {
                warn!(entry = s, "GITLAB_DISPATCH_USERS: not a user id");
                None
            }
        })
        .collect()
}

fn may_dispatch(allowed: &[u64], user: u64) -> bool {
    allowed.contains(&user)
}

/// Hand this thread's issue to the desktop master, which starts a worker on it.
#[poise::command(slash_command, guild_only)]
async fn dispatch(ctx: Context<'_>) -> Result<(), Error> {
    if !check_tier(ctx, CommandTier::Admin).await? {
        return Ok(());
    }
    if !may_dispatch(dispatchers(), ctx.author().id.get()) {
        warn!(
            user = ctx.author().id.get(),
            "gl dispatch refused: not allowlisted"
        );
        return send_error(ctx, "You are not allowed to dispatch issues.").await;
    }
    ctx.defer().await?;
    run(ctx, "dispatch", async {
        let t = target(ctx)?;
        let store = &ctx.data().app.github_store;
        if !store.is_enabled() {
            return Err("Thread lookup is unavailable.".to_owned());
        }
        let issue = store
            .get_issue_by_thread_id(ctx.channel_id().get() as i64)
            .await
            .map_err(|e| {
                warn!(error = %e, "gl dispatch: thread lookup failed");
                "Thread lookup failed — please try again.".to_owned()
            })?
            .ok_or("Run this inside an issue's thread.")?;
        if !issue.owner.eq_ignore_ascii_case(&t.owner)
            || !issue.repo.eq_ignore_ascii_case(&t.repo)
            || issue.is_pull_request
        {
            return Err(format!("This thread is not an issue of {}.", t.full_name()));
        }
        if issue.state != "open" {
            return Err(format!("#{} is closed.", issue.number));
        }
        t.client
            .add_labels(&t.owner, &t.repo, issue.number, &[DISPATCH_LABEL])
            .await
            .map_err(gitlab_err)?;
        Ok(poise::CreateReply::default().content(format!(
            "Dispatched #{} to the desktop master (`{DISPATCH_LABEL}`). Its worker and draft MR show up here once it is picked up.",
            issue.number
        )))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use poise::serenity_prelude as serenity;

    #[test]
    fn a_server_reaches_only_the_project_routed_to_it() {
        let route = |guild| GitlabRoute {
            guild_id: serenity::GuildId::new(guild),
            forum_channel_id: serenity::ChannelId::new(9),
        };
        let key = |repo: &str| ("kbve".to_owned(), repo.to_owned());
        let routes = HashMap::from([(key("private"), route(1)), (key("other"), route(2))]);
        assert_eq!(project_for(&routes, 1), Some(key("private")));
        assert_eq!(project_for(&routes, 2), Some(key("other")));
        assert_eq!(project_for(&routes, 3), None);
        assert_eq!(project_for(&routes, 0), None);
    }

    #[test]
    fn no_subcommand_runs_in_dms_or_takes_a_project() {
        let subs = gl().subcommands;
        assert!(subs.iter().any(|c| c.name == "repo"));
        for c in subs {
            assert!(c.guild_only, "{} runs in DMs", c.name);
            assert!(
                c.parameters
                    .iter()
                    .all(|p| !["repo", "project", "owner"].contains(&p.name.as_str())),
                "{} takes a project",
                c.name
            );
        }
    }

    #[test]
    fn only_allowlisted_users_dispatch() {
        let allowed = parse_ids(" 111, x, 0, 222 ,");
        assert_eq!(allowed, [111, 222]);
        assert!(may_dispatch(&allowed, 111));
        assert!(may_dispatch(&allowed, 222));
        assert!(!may_dispatch(&allowed, 333));
        assert!(!may_dispatch(&parse_ids(""), 111));
    }

    #[test]
    fn dispatch_and_agents_are_subcommands() {
        for name in ["dispatch", "agents"] {
            assert!(gl().subcommands.iter().any(|c| c.name == name), "{name}");
        }
    }

    #[test]
    fn gl_is_registered_beside_gh() {
        let names: Vec<_> = super::super::all().into_iter().map(|c| c.name).collect();
        assert!(names.iter().any(|n| n == "gh"));
        assert!(names.iter().any(|n| n == "gl"));
    }
}
