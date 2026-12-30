use std::sync::Arc;

use crate::appearance::Appearance;
use crate::auth::JwtCache;
use crate::cache::ProfileCache;
use crate::discord::DiscordClient;
use crate::forum::ForumService;
use crate::profile::{DiscordInfo, ProfileService, TwitchInfo, UserProfile};
use crate::rentearth::{RentEarthProfile, RentEarthService};
use crate::twitch::TwitchClient;

/// Every upstream is optional: one that failed to configure turns its routes
/// into 503s, or leaves its slice of a profile out, rather than stopping the
/// service.
#[derive(Default)]
pub struct AppState {
    pub profiles: Option<ProfileService>,
    pub cache: ProfileCache,
    pub discord: Option<DiscordClient>,
    pub twitch: Option<TwitchClient>,
    pub rentearth: Option<RentEarthService>,
    pub forum: Option<ForumService>,
    pub jwt: Option<JwtCache>,
    pub discord_session: Option<crate::discord_session::SessionBridge>,
    pub sitemap: crate::sitemap::SitemapCache,
    pub cards: crate::card::CardService,
}

impl AppState {
    /// Cache-first; a miss runs the whole enrichment pipeline once.
    pub async fn profile(&self, username: &str) -> Option<Arc<UserProfile>> {
        self.cache
            .get_or_load(username, |u| async move {
                let mut profile = self.fetch_profile_from_db(&u).await?;
                // Each source fills its own part of the profile, so they
                // run side by side: in turn, a cold view waited on every
                // upstream's latency added together.
                let (discord, twitch, rentearth, appearance) = tokio::join!(
                    self.enrich_with_discord(profile.discord.take()),
                    self.enrich_with_twitch(profile.twitch.take()),
                    self.rentearth_for(&profile.user_id, &profile.username),
                    self.appearance_for(&profile.user_id),
                );
                profile.discord = discord;
                profile.twitch = twitch;
                profile.degraded = appearance.is_err();
                profile.appearance = appearance.ok().flatten();
                if rentearth.is_some() {
                    profile.rentearth = rentearth;
                }
                Some(profile)
            })
            .await
    }

    async fn fetch_profile_from_db(&self, username: &str) -> Option<UserProfile> {
        match self
            .profiles
            .as_ref()?
            .get_profile_by_username(username)
            .await
        {
            Ok(profile) => profile,
            Err(e) => {
                tracing::error!("Database error fetching profile: {}", e);
                None
            }
        }
    }

    async fn enrich_with_discord(&self, mut info: Option<DiscordInfo>) -> Option<DiscordInfo> {
        let (Some(client), Some(discord_id)) = (&self.discord, info.as_ref().map(|d| d.id.clone()))
        else {
            return info;
        };

        match client.get_guild_member(&discord_id).await {
            Ok(Some(member)) => {
                if let Some(discord) = info.as_mut() {
                    discord.is_guild_member = Some(true);
                    discord.guild_nickname = member.nick.clone();

                    if member.nick.is_some() {
                        discord.username = member.nick.clone();
                    }

                    if let Some(avatar_hash) = &member.avatar {
                        discord.avatar_url = Some(DiscordClient::guild_avatar_url(
                            client.guild_id(),
                            &discord_id,
                            avatar_hash,
                        ));
                    } else if let Some(avatar) =
                        member.user.as_ref().and_then(|u| u.avatar.as_ref())
                    {
                        discord.avatar_url = Some(DiscordClient::avatar_url(&discord_id, avatar));
                    }

                    if discord.username.is_none()
                        && let Some(user) = &member.user
                    {
                        discord.username = user.global_name.clone().or(Some(user.username.clone()));
                    }

                    discord.joined_at = member.joined_at.clone();
                    discord.role_names = client.role_names(&member.roles);
                    discord.role_ids = member.roles;
                    discord.is_boosting = Some(member.premium_since.is_some());
                }
                tracing::debug!("Enriched Discord profile for user {}", discord_id);
            }
            Ok(None) => {
                if let Some(discord) = info.as_mut() {
                    discord.is_guild_member = Some(false);
                }
                tracing::debug!("User {} not in Discord guild", discord_id);
            }
            Err(e) => {
                tracing::warn!("Failed to fetch Discord guild member: {}", e);
            }
        }

        info
    }

    async fn enrich_with_twitch(&self, mut info: Option<TwitchInfo>) -> Option<TwitchInfo> {
        let (Some(client), Some(login)) =
            (&self.twitch, info.as_ref().and_then(|t| t.username.clone()))
        else {
            return info;
        };

        let (live, user) = tokio::join!(
            client.is_user_live(&login),
            client.get_user_by_login(&login)
        );
        match live {
            Ok(is_live) => {
                if let Some(twitch) = info.as_mut() {
                    twitch.is_live = Some(is_live);
                }
                if is_live {
                    tracing::debug!("User {} is live on Twitch", login);
                }
            }
            Err(e) => {
                tracing::warn!("Failed to check Twitch live status for {}: {}", login, e);
            }
        }

        match user {
            Ok(Some(user)) => {
                if let Some(twitch) = info.as_mut() {
                    twitch.avatar_url = Some(user.profile_image_url);
                }
                tracing::debug!("Enriched Twitch profile for user {}", login);
            }
            Ok(None) => tracing::debug!("Twitch user {} not found", login),
            Err(e) => tracing::warn!("Failed to fetch Twitch user {}: {}", login, e),
        }

        info
    }

    async fn appearance_for(&self, user_id: &str) -> Result<Option<Appearance>, ()> {
        let Some(profiles) = self.profiles.as_ref() else {
            return Ok(None);
        };
        match profiles.get_appearance(user_id).await {
            Ok(a) => Ok(a.map(Appearance::sanitized)),
            Err(e) => {
                tracing::warn!("Failed to fetch appearance for {}: {}", user_id, e);
                Err(())
            }
        }
    }

    async fn rentearth_for(&self, user_id: &str, username: &str) -> Option<RentEarthProfile> {
        let service = self.rentearth.as_ref()?;
        match service.get_profile(user_id, username).await {
            Ok(Some(rentearth)) => {
                tracing::debug!(
                    "Enriched RentEarth profile for user {} with {} characters",
                    username,
                    rentearth.characters.len()
                );
                Some(rentearth)
            }
            Ok(None) => {
                tracing::debug!("No RentEarth characters for user {}", username);
                None
            }
            Err(e) => {
                tracing::warn!("Failed to fetch RentEarth data for {}: {}", username, e);
                None
            }
        }
    }
}
