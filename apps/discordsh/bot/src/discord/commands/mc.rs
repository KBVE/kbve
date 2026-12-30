//! `/mc` — the Minecraft network through the Velocity proxy's control endpoint.

use std::sync::Arc;

use kbve_proto::kbve::platform::v1::{
    GameExecRequest, GameRoster, GameSayRequest, GameTellRequest,
};
use poise::CreateReply;
use poise::serenity_prelude as serenity;
use tracing::info;

use crate::discord::access;
use crate::discord::bot::{Context, Error};
use crate::discord::mc_control::{GAME, McControl};

const MAX_OUTPUT: usize = 1500;

#[poise::command(
    slash_command,
    subcommands("who", "exec", "kick", "ban", "tell", "say"),
    subcommand_required
)]
pub async fn mc(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// Who is online, server by server.
#[poise::command(slash_command)]
pub async fn who(ctx: Context<'_>) -> Result<(), Error> {
    let Some(mc) = configured(ctx).await? else {
        return Ok(());
    };
    ctx.defer().await?;
    match mc.roster().await {
        Ok(roster) => {
            ctx.send(CreateReply::default().embed(roster_embed(&roster)))
                .await?;
        }
        Err(e) => {
            ctx.send(CreateReply::default().content(format!("❌ {e}")))
                .await?;
        }
    }
    Ok(())
}

/// Run a console command on the proxy or a backend. Staff only.
#[poise::command(slash_command)]
pub async fn exec(
    ctx: Context<'_>,
    #[description = "proxy, a backend (lobby, mc), or @player for their backend"] target: String,
    #[description = "The command, without a leading slash"] command: String,
) -> Result<(), Error> {
    run(ctx, target, command).await
}

/// Kick a player from whichever backend they are on. Staff only.
#[poise::command(slash_command)]
pub async fn kick(
    ctx: Context<'_>,
    #[description = "Player name"] player: String,
    #[description = "Reason shown to them"] reason: Option<String>,
) -> Result<(), Error> {
    let command = with_reason(format!("kick {player}"), reason);
    run(ctx, format!("@{player}"), command).await
}

/// Ban a player on whichever backend they are on. Staff only.
#[poise::command(slash_command)]
pub async fn ban(
    ctx: Context<'_>,
    #[description = "Player name"] player: String,
    #[description = "Reason"] reason: Option<String>,
) -> Result<(), Error> {
    let command = with_reason(format!("ban {player}"), reason);
    run(ctx, format!("@{player}"), command).await
}

/// Send one online player a private message. Staff only.
#[poise::command(slash_command)]
pub async fn tell(
    ctx: Context<'_>,
    #[description = "Player name"] player: String,
    #[description = "Message"] message: String,
) -> Result<(), Error> {
    let Some(mc) = staff(ctx).await? else {
        return Ok(());
    };
    let req = GameTellRequest {
        player: player.clone(),
        sender: ctx.author().display_name().to_owned(),
        message,
        game: GAME.into(),
    };
    let reply = match mc.tell(&req).await {
        Ok(_) => format!("✅ sent to `{player}`"),
        Err(e) => format!("❌ {e}"),
    };
    ctx.send(CreateReply::default().content(reply).ephemeral(true))
        .await?;
    Ok(())
}

/// Announce to every online player. Staff only.
#[poise::command(slash_command)]
pub async fn say(
    ctx: Context<'_>,
    #[description = "Announcement"] message: String,
) -> Result<(), Error> {
    let Some(mc) = staff(ctx).await? else {
        return Ok(());
    };
    let req = GameSayRequest {
        sender: actor(ctx),
        message,
        game: GAME.into(),
    };
    let reply = match mc.say(&req).await {
        Ok(_) => "✅ announced network-wide".to_owned(),
        Err(e) => format!("❌ {e}"),
    };
    ctx.send(CreateReply::default().content(reply).ephemeral(true))
        .await?;
    Ok(())
}

async fn run(ctx: Context<'_>, target: String, command: String) -> Result<(), Error> {
    let Some(mc) = staff(ctx).await? else {
        return Ok(());
    };
    ctx.defer_ephemeral().await?;
    let command = command.trim().trim_start_matches('/').to_owned();
    let req = GameExecRequest {
        target: target.trim().to_owned(),
        command,
        actor: actor(ctx),
        game: GAME.into(),
    };
    info!(actor = %req.actor, target = %req.target, cmd = %req.command, "/mc exec");
    let reply = match mc.exec(&req).await {
        Ok(r) => exec_reply(r.ok, &r.target, &r.output),
        Err(e) => format!("❌ {e}"),
    };
    ctx.send(CreateReply::default().content(reply).ephemeral(true))
        .await?;
    Ok(())
}

async fn configured(ctx: Context<'_>) -> Result<Option<Arc<McControl>>, Error> {
    match ctx.data().app.mc_control.clone() {
        Some(mc) => Ok(Some(mc)),
        None => {
            ctx.send(
                CreateReply::default()
                    .content("The Minecraft control endpoint is not configured on this bot.")
                    .ephemeral(true),
            )
            .await?;
            Ok(None)
        }
    }
}

async fn staff(ctx: Context<'_>) -> Result<Option<Arc<McControl>>, Error> {
    let Some(mc) = configured(ctx).await? else {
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
    match access::role_staff(guild_id, perms, &roles, &mc.staff_roles) {
        Ok(()) => Ok(Some(mc)),
        Err(denied) => {
            info!(user = %ctx.author().id, reason = ?denied, "/mc refused");
            access::refuse(ctx, denied).await?;
            Ok(None)
        }
    }
}

fn actor(ctx: Context<'_>) -> String {
    format!("{} ({})", ctx.author().name, ctx.author().id)
}

fn with_reason(command: String, reason: Option<String>) -> String {
    match reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
    {
        Some(r) => format!("{command} {r}"),
        None => command,
    }
}

fn exec_reply(ok: bool, target: &str, output: &str) -> String {
    let head = if ok {
        format!("✅ ran on `{target}`")
    } else {
        format!("⚠️ `{target}`")
    };
    let output = output.trim();
    if output.is_empty() {
        return if ok {
            format!("{head} (no output)")
        } else {
            format!("{head}: failed")
        };
    }
    let clipped: String = output.chars().take(MAX_OUTPUT).collect();
    format!("{head}\n```\n{}\n```", clipped.replace("```", "'''"))
}

fn roster_embed(roster: &GameRoster) -> serenity::CreateEmbed {
    let total: usize = roster.servers.iter().map(|s| s.players.len()).sum();
    let mut embed = serenity::CreateEmbed::new()
        .title(format!("Online players: {total}"))
        .colour(0x00BCD4);
    if roster.servers.is_empty() {
        return embed.description("The proxy has no backends.");
    }
    for s in &roster.servers {
        let names = if s.players.is_empty() {
            "—".to_owned()
        } else {
            s.players.join(", ")
        };
        embed = embed.field(format!("{} ({})", s.server, s.players.len()), names, false);
    }
    embed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_is_appended_only_when_given() {
        assert_eq!(with_reason("kick Alex".into(), None), "kick Alex");
        assert_eq!(
            with_reason("kick Alex".into(), Some("  ".into())),
            "kick Alex"
        );
        assert_eq!(
            with_reason("kick Alex".into(), Some("griefing".into())),
            "kick Alex griefing"
        );
    }

    #[test]
    fn exec_output_cannot_close_its_code_block() {
        let reply = exec_reply(true, "proxy", "a```b");
        assert_eq!(reply, "✅ ran on `proxy`\n```\na'''b\n```");
        assert_eq!(exec_reply(false, "mc", ""), "⚠️ `mc`: failed");
        assert_eq!(exec_reply(true, "mc", " "), "✅ ran on `mc` (no output)");
    }
}
