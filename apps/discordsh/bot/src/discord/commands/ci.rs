//! `/ci` — dashboard-proxy's allowlisted pipeline schedules, played with the bot's ops:run key.

use std::sync::Arc;

use poise::CreateReply;
use tracing::info;

use crate::discord::access;
use crate::discord::bot::{Context, Error};
use crate::discord::ci_schedules::CiSchedules;

#[poise::command(slash_command, subcommands("schedules", "run"), subcommand_required)]
pub async fn ci(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// The schedules /ci run may start, with each one's last pipeline. Staff only.
#[poise::command(slash_command)]
pub async fn schedules(ctx: Context<'_>) -> Result<(), Error> {
    let Some(ci) = staff(ctx).await? else {
        return Ok(());
    };
    ctx.defer_ephemeral().await?;
    let reply = match ci.list().await {
        Ok(list) if list.schedules.is_empty() => "No schedules are allowed.".to_owned(),
        Ok(list) => list
            .schedules
            .iter()
            .map(|s| {
                let last = s.last_pipeline.as_ref().map_or_else(
                    || "not run yet".to_owned(),
                    |p| format!("[#{}]({}) {}", p.id, p.web_url, p.status),
                );
                format!("`{}` `{}` {}: {last}", s.name, s.cron, s.cron_timezone)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Err(e) => format!("❌ {e}"),
    };
    ctx.send(CreateReply::default().content(reply).ephemeral(true))
        .await?;
    Ok(())
}

/// Start an allowlisted pipeline schedule now. Staff only.
#[poise::command(slash_command)]
pub async fn run(
    ctx: Context<'_>,
    #[description = "Schedule name, e.g. windmill-watch or dashboard-feeds"] name: String,
) -> Result<(), Error> {
    let Some(ci) = staff(ctx).await? else {
        return Ok(());
    };
    ctx.defer_ephemeral().await?;
    let name = name.trim().to_owned();
    let reply = match ci.run(&name).await {
        Ok(r) => {
            info!(user = %ctx.author().id, name, pipeline = ?r.pipeline.as_ref().map(|p| p.id), "/ci run");
            match r.pipeline {
                Some(p) => format!("✅ `{name}` started [pipeline #{}]({})", p.id, p.web_url),
                None => format!(
                    "✅ `{name}` started; GitLab has not named the pipeline yet ([pipelines]({}))",
                    r.pipelines_url
                ),
            }
        }
        Err(e) => format!("❌ {e}"),
    };
    ctx.send(CreateReply::default().content(reply).ephemeral(true))
        .await?;
    Ok(())
}

async fn staff(ctx: Context<'_>) -> Result<Option<Arc<CiSchedules>>, Error> {
    let Some(ci) = ctx.data().app.ci_schedules.clone() else {
        ctx.send(
            CreateReply::default()
                .content("Pipeline schedules are not configured on this bot.")
                .ephemeral(true),
        )
        .await?;
        return Ok(None);
    };
    let guild_id = ctx.guild_id().map(|g| g.get());
    let member = match guild_id {
        Some(_) => ctx.author_member().await,
        None => None,
    };
    let perms = member.as_ref().and_then(|m| m.permissions);
    let roles: Vec<u64> = member
        .as_ref()
        .map(|m| m.roles.iter().map(|r| r.get()).collect())
        .unwrap_or_default();
    match access::role_staff(guild_id, perms, &roles, &ci.staff_roles) {
        Ok(()) => Ok(Some(ci)),
        Err(denied) => {
            info!(user = %ctx.author().id, reason = ?denied, "/ci refused");
            access::refuse(ctx, denied).await?;
            Ok(None)
        }
    }
}
