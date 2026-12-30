//! Who may run a privileged command, decided from the interaction alone.
//!
//! The decision is a pure function so the slash commands and the buttons that
//! share an action cannot drift apart.

use poise::serenity_prelude as serenity;

use crate::discord::bot::{Context, Error};

/// The kbve server. The bot's GitHub token and status thread belong to it, so
/// write-tier commands are only honoured here.
pub const HOME_GUILD_ID: u64 = 342732838598082562;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    OutsideGuild,
    OutsideHome,
    MissingPermission,
}

impl Denied {
    pub fn message(self) -> &'static str {
        match self {
            Denied::OutsideGuild => "This command only works inside a server.",
            Denied::OutsideHome => "This command only works in the KBVE server.",
            Denied::MissingPermission => "You need additional permissions to use this command.",
        }
    }
}

/// A DM carries no member, so no permissions can be proven and it is refused
/// outright; poise's `required_permissions` lets DMs through.
pub fn decide(
    guild_id: Option<u64>,
    member_permissions: Option<serenity::Permissions>,
    required: Option<serenity::Permissions>,
    home_only: bool,
) -> Result<(), Denied> {
    let Some(guild_id) = guild_id else {
        return Err(Denied::OutsideGuild);
    };
    if home_only && guild_id != HOME_GUILD_ID {
        return Err(Denied::OutsideHome);
    }
    let perms = member_permissions.unwrap_or_else(serenity::Permissions::empty);
    match required {
        _ if perms.administrator() => Ok(()),
        None => Ok(()),
        Some(required) if perms.contains(required) => Ok(()),
        Some(_) => Err(Denied::MissingPermission),
    }
}

/// Restart and status-thread cleanup, whether from a command or a button.
pub fn admin(
    guild_id: Option<u64>,
    member_permissions: Option<serenity::Permissions>,
) -> Result<(), Denied> {
    decide(
        guild_id,
        member_permissions,
        Some(serenity::Permissions::ADMINISTRATOR),
        true,
    )
}

/// Staff commands (`/mc`, `/ci`): the KBVE server, and one of the staff roles or Administrator.
pub fn role_staff(
    guild_id: Option<u64>,
    member_permissions: Option<serenity::Permissions>,
    member_roles: &[u64],
    staff_roles: &[u64],
) -> Result<(), Denied> {
    decide(guild_id, member_permissions, None, true)?;
    let admin = member_permissions.is_some_and(|p| p.administrator());
    if admin || member_roles.iter().any(|r| staff_roles.contains(r)) {
        Ok(())
    } else {
        Err(Denied::MissingPermission)
    }
}

/// Reads permissions from the interaction's member, which Discord resolves for
/// the invoking channel, rather than from the cache.
pub async fn invoker(ctx: Context<'_>) -> (Option<u64>, Option<serenity::Permissions>) {
    let guild_id = ctx.guild_id().map(|g| g.get());
    let perms = match guild_id {
        Some(_) => ctx.author_member().await.and_then(|m| m.permissions),
        None => None,
    };
    (guild_id, perms)
}

pub async fn refuse(ctx: Context<'_>, denied: Denied) -> Result<(), Error> {
    ctx.send(
        poise::CreateReply::default()
            .content(denied.message())
            .ephemeral(true),
    )
    .await?;
    Ok(())
}

/// Poise check for `/restart` and `/cleanup`.
pub async fn admin_check(ctx: Context<'_>) -> Result<bool, Error> {
    let (guild_id, perms) = invoker(ctx).await;
    match admin(guild_id, perms) {
        Ok(()) => Ok(true),
        Err(denied) => {
            refuse(ctx, denied).await?;
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER_GUILD: u64 = 1;
    const ADMIN: serenity::Permissions = serenity::Permissions::ADMINISTRATOR;

    #[test]
    fn dm_is_refused_even_with_nothing_required() {
        assert_eq!(decide(None, None, None, false), Err(Denied::OutsideGuild));
        assert_eq!(
            decide(None, Some(ADMIN), Some(ADMIN), true),
            Err(Denied::OutsideGuild)
        );
    }

    #[test]
    fn home_only_refuses_another_server_even_for_its_admin() {
        assert_eq!(
            decide(Some(OTHER_GUILD), Some(ADMIN), Some(ADMIN), true),
            Err(Denied::OutsideHome)
        );
        assert_eq!(
            admin(Some(OTHER_GUILD), Some(ADMIN)),
            Err(Denied::OutsideHome)
        );
    }

    #[test]
    fn home_server_needs_the_permission() {
        assert_eq!(admin(Some(HOME_GUILD_ID), Some(ADMIN)), Ok(()));
        assert_eq!(
            admin(
                Some(HOME_GUILD_ID),
                Some(serenity::Permissions::MANAGE_MESSAGES)
            ),
            Err(Denied::MissingPermission)
        );
        assert_eq!(
            admin(Some(HOME_GUILD_ID), None),
            Err(Denied::MissingPermission)
        );
    }

    #[test]
    fn administrator_satisfies_any_requirement() {
        assert_eq!(
            decide(
                Some(HOME_GUILD_ID),
                Some(ADMIN),
                Some(serenity::Permissions::MANAGE_THREADS),
                true
            ),
            Ok(())
        );
    }

    #[test]
    fn mc_staff_needs_a_staff_role_or_administrator_at_home() {
        let staff = [10, 20];
        assert_eq!(role_staff(Some(HOME_GUILD_ID), None, &[20], &staff), Ok(()));
        assert_eq!(
            role_staff(Some(HOME_GUILD_ID), Some(ADMIN), &[], &staff),
            Ok(())
        );
        assert_eq!(
            role_staff(Some(HOME_GUILD_ID), None, &[30], &staff),
            Err(Denied::MissingPermission)
        );
        assert_eq!(
            role_staff(Some(OTHER_GUILD), None, &[20], &staff),
            Err(Denied::OutsideHome)
        );
        assert_eq!(
            role_staff(None, None, &[20], &staff),
            Err(Denied::OutsideGuild)
        );
    }

    #[test]
    fn unrestricted_outside_home_is_allowed_when_not_home_only() {
        assert_eq!(decide(Some(OTHER_GUILD), None, None, false), Ok(()));
    }
}
