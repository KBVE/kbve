use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::{Mutex, OnceCell};

use jedi::supabase::SupabaseClient;

const API_BASE: &str = "https://discord.com/api/v10";
/// The discordsh bot's token, the same secret the bot itself reads.
const TOKEN_VAULT_ID: &str = "39781c47-be8f-4a10-ae3a-714da299ca07";

pub struct Discord {
    http: reqwest::Client,
    api_base: String,
    token: OnceCell<String>,
    vault: Option<SupabaseClient>,
    app_id: OnceCell<String>,
    bot_guilds: Mutex<Option<(Instant, Arc<HashSet<String>>)>>,
}

/// How long the bot's guild list is trusted. A guild the bot was just added
/// to is asked about directly by `guild`, so this only delays a badge.
const BOT_GUILDS_TTL: Duration = Duration::from_secs(60);
/// Discord's page size for /users/@me/guilds.
const GUILD_PAGE: usize = 200;
/// CREATE_INSTANT_INVITE: all the bot asks for when it is to make the invite.
pub const INVITE_PERMISSIONS: u64 = 1;

/// A guild as the signed-in user's own token lists it.
#[derive(Debug, Deserialize, PartialEq, Clone)]
pub struct UserGuild {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    #[serde(default)]
    pub owner: bool,
    pub approximate_member_count: Option<i64>,
    pub approximate_presence_count: Option<i64>,
}

#[derive(Debug, PartialEq)]
pub struct Guild {
    pub id: String,
    pub name: Option<String>,
    pub owner_id: Option<String>,
    pub icon: Option<String>,
    pub member_count: Option<i64>,
    pub presence_count: Option<i64>,
    pub system_channel_id: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct User {
    pub id: String,
    pub username: String,
    pub avatar: Option<String>,
    #[serde(default)]
    pub bot: bool,
}

#[derive(Debug, PartialEq)]
pub enum Lookup<T> {
    Found(T),
    /// The invite is dead, or the bot is not in the guild.
    Missing,
}

#[derive(Deserialize)]
struct InviteBody {
    guild: Option<GuildBody>,
    approximate_member_count: Option<i64>,
    approximate_presence_count: Option<i64>,
}

#[derive(Deserialize)]
struct GuildBody {
    id: String,
    name: Option<String>,
    owner_id: Option<String>,
    icon: Option<String>,
    approximate_member_count: Option<i64>,
    approximate_presence_count: Option<i64>,
    #[serde(default)]
    system_channel_id: Option<String>,
}

#[derive(Deserialize)]
struct Me {
    id: String,
}

impl Discord {
    fn client() -> Option<reqwest::Client> {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .build()
            .inspect_err(|e| tracing::error!("discord client: {}", e))
            .ok()
    }

    /// DISCORD_TOKEN for local runs; otherwise the vault, read on first use
    /// so a vault that is briefly down does not keep the service from starting.
    pub fn from_env(vault: Option<SupabaseClient>) -> Option<Self> {
        let token = OnceCell::new();
        if let Some(t) = std::env::var("DISCORD_TOKEN")
            .ok()
            .filter(|t| !t.is_empty())
        {
            let _ = token.set(t);
        } else if vault.is_none() {
            return None;
        }
        Some(Self {
            http: Self::client()?,
            api_base: API_BASE.into(),
            token,
            vault,
            app_id: OnceCell::new(),
            bot_guilds: Mutex::default(),
        })
    }

    #[cfg(test)]
    pub fn with_token(token: &str, api_base: String) -> Self {
        Self {
            http: Self::client().unwrap(),
            api_base,
            token: OnceCell::from(token.to_string()),
            vault: None,
            app_id: OnceCell::new(),
            bot_guilds: Mutex::default(),
        }
    }

    async fn token(&self) -> Result<&str, String> {
        self.token
            .get_or_try_init(|| async {
                let vault = self.vault.as_ref().ok_or("no bot token source")?;
                vault.get_vault_secret(TOKEN_VAULT_ID).await
            })
            .await
            .map(String::as_str)
    }

    async fn get<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<Lookup<T>, String> {
        let token = self.token().await?;
        let response = self
            .http
            .get(format!("{}{}", self.api_base, path))
            .header("Authorization", format!("Bot {token}"))
            .send()
            .await
            .map_err(|e| format!("discord {path} network error: {}", e))?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::FORBIDDEN {
            return Ok(Lookup::Missing);
        }
        if !status.is_success() {
            return Err(format!("discord {path} {status}"));
        }
        response
            .json()
            .await
            .map(Lookup::Found)
            .map_err(|e| format!("discord {path} parse: {}", e))
    }

    /// Which guild an invite leads to. No owner: an invite does not say.
    pub async fn invite(&self, code: &str) -> Result<Lookup<Guild>, String> {
        Ok(
            match self
                .get::<InviteBody>(&format!("/invites/{code}?with_counts=true"))
                .await?
            {
                Lookup::Found(InviteBody {
                    guild: Some(g),
                    approximate_member_count,
                    approximate_presence_count,
                }) => Lookup::Found(Guild {
                    id: g.id,
                    name: g.name,
                    owner_id: None,
                    icon: g.icon,
                    member_count: approximate_member_count,
                    presence_count: approximate_presence_count,
                    system_channel_id: None,
                }),
                _ => Lookup::Missing,
            },
        )
    }

    /// The guild as our bot sees it, owner included; Missing until the bot
    /// has been added to it.
    pub async fn guild(&self, id: &str) -> Result<Lookup<Guild>, String> {
        Ok(
            match self
                .get::<GuildBody>(&format!("/guilds/{id}?with_counts=true"))
                .await?
            {
                Lookup::Found(g) => Lookup::Found(Guild {
                    id: g.id,
                    name: g.name,
                    owner_id: g.owner_id,
                    icon: g.icon,
                    member_count: g.approximate_member_count,
                    presence_count: g.approximate_presence_count,
                    system_channel_id: g.system_channel_id,
                }),
                Lookup::Missing => Lookup::Missing,
            },
        )
    }

    async fn post<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> Result<T, String> {
        let token = self.token().await?;
        let response = self
            .http
            .post(format!("{}{}", self.api_base, path))
            .header("Authorization", format!("Bot {token}"))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("discord {path} network error: {}", e))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("discord {path} {status}"));
        }
        response
            .json()
            .await
            .map_err(|e| format!("discord {path} parse: {}", e))
    }

    pub async fn user(&self, id: &str) -> Result<Lookup<User>, String> {
        self.get::<User>(&format!("/users/{id}")).await
    }

    /// Discord refuses a DM to anyone who shares no guild with the bot;
    /// that is an Err like any other, and the caller does not retry it.
    pub async fn dm(&self, recipient_id: &str, content: &str) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Channel {
            id: String,
        }
        let channel: Channel = self
            .post(
                "/users/@me/channels",
                serde_json::json!({ "recipient_id": recipient_id }),
            )
            .await?;
        self.post::<serde_json::Value>(
            &format!("/channels/{}/messages", channel.id),
            serde_json::json!({ "content": content, "allowed_mentions": { "parse": [] } }),
        )
        .await
        .map(|_| ())
    }

    /// The link that adds our bot to one guild. Presence alone lets it see
    /// the owner; INVITE_PERMISSIONS also lets it make the listing's invite.
    pub async fn bot_invite_url(&self, guild_id: &str, permissions: u64) -> Result<String, String> {
        let app_id = self
            .app_id
            .get_or_try_init(|| async {
                match self.get::<Me>("/users/@me").await? {
                    Lookup::Found(me) => Ok(me.id),
                    Lookup::Missing => Err("discord /users/@me refused the bot token".to_string()),
                }
            })
            .await?;
        Ok(format!(
            "https://discord.com/oauth2/authorize?client_id={app_id}&scope=bot&permissions={permissions}&guild_id={guild_id}&disable_guild_select=true"
        ))
    }
    /// As the signed-in user, not the bot. Unauthorized is Missing: the
    /// token has expired or been revoked, and only a new sign-in mends it.
    async fn as_user<T: for<'de> Deserialize<'de>>(
        &self,
        user_token: &str,
        path: &str,
    ) -> Result<Lookup<T>, String> {
        let response = self
            .http
            .get(format!("{}{}", self.api_base, path))
            .header("Authorization", format!("Bearer {user_token}"))
            .send()
            .await
            .map_err(|e| format!("discord {path} network error: {}", e))?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Ok(Lookup::Missing);
        }
        if !status.is_success() {
            return Err(format!("discord {path} {status}"));
        }
        response
            .json()
            .await
            .map(Lookup::Found)
            .map_err(|e| format!("discord {path} parse: {}", e))
    }

    /// Whose token this is, and the guilds it can see.
    pub async fn user_guilds(
        &self,
        user_token: &str,
    ) -> Result<Lookup<(String, Vec<UserGuild>)>, String> {
        let me = match self.as_user::<Me>(user_token, "/users/@me").await? {
            Lookup::Found(me) => me,
            Lookup::Missing => return Ok(Lookup::Missing),
        };
        match self
            .as_user::<Vec<UserGuild>>(user_token, "/users/@me/guilds?with_counts=true")
            .await?
        {
            Lookup::Found(guilds) => Ok(Lookup::Found((me.id, guilds))),
            Lookup::Missing => Ok(Lookup::Missing),
        }
    }

    /// Every guild the bot is in, cached so a page of owned guilds is one
    /// lookup rather than one request a guild.
    pub async fn bot_guild_ids(&self) -> Result<Arc<HashSet<String>>, String> {
        #[derive(Deserialize)]
        struct Partial {
            id: String,
        }
        let mut cached = self.bot_guilds.lock().await;
        if let Some((at, ids)) = cached.as_ref()
            && at.elapsed() < BOT_GUILDS_TTL
        {
            return Ok(ids.clone());
        }
        let mut ids = HashSet::new();
        let mut after: Option<String> = None;
        loop {
            let path = match &after {
                Some(a) => format!("/users/@me/guilds?limit={GUILD_PAGE}&after={a}"),
                None => format!("/users/@me/guilds?limit={GUILD_PAGE}"),
            };
            let page = match self.get::<Vec<Partial>>(&path).await? {
                Lookup::Found(p) => p,
                Lookup::Missing => return Err("discord refused the bot's guild list".into()),
            };
            let full = page.len() == GUILD_PAGE;
            after = page.last().map(|g| g.id.clone());
            ids.extend(page.into_iter().map(|g| g.id));
            if !full {
                break;
            }
        }
        let ids = Arc::new(ids);
        *cached = Some((Instant::now(), ids.clone()));
        Ok(ids)
    }

    /// A permanent invite made by the bot, in the system channel when there is
    /// one, else in the topmost text channel. None when it can make one nowhere:
    /// a channel's overwrites can deny what the guild-wide permission grants.
    pub async fn create_invite(&self, guild: &Guild) -> Result<Option<String>, String> {
        #[derive(Deserialize)]
        struct Invite {
            code: String,
        }
        let channels = match self
            .get::<Vec<Channel>>(&format!("/guilds/{}/channels", guild.id))
            .await?
        {
            Lookup::Found(c) => c,
            Lookup::Missing => return Ok(None),
        };
        let text = in_sidebar_order(channels);
        let candidates = invite_channels(
            guild.system_channel_id.as_deref(),
            text.iter().map(|c| c.id.as_str()),
        );
        for channel in candidates {
            match self
                .post::<Invite>(
                    &format!("/channels/{channel}/invites"),
                    serde_json::json!({ "max_age": 0, "max_uses": 0, "unique": false }),
                )
                .await
            {
                Ok(invite) => return Ok(Some(invite.code)),
                Err(e) if e.ends_with("403 Forbidden") => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}

#[derive(Deserialize)]
struct Channel {
    id: String,
    #[serde(rename = "type")]
    kind: u8,
    #[serde(default)]
    position: i64,
    #[serde(default)]
    parent_id: Option<String>,
}

const TEXT: u8 = 0;
const CATEGORY: u8 = 4;
const ANNOUNCEMENT: u8 = 5;
const INVITE_TRIES: usize = 8;

/// `position` only orders a channel within its category, so a channel's
/// category goes first; channels outside any category sit above them all.
fn in_sidebar_order(channels: Vec<Channel>) -> Vec<Channel> {
    let categories: HashMap<String, i64> = channels
        .iter()
        .filter(|c| c.kind == CATEGORY)
        .map(|c| (c.id.clone(), c.position))
        .collect();
    let mut usable: Vec<Channel> = channels
        .into_iter()
        .filter(|c| c.kind == TEXT || c.kind == ANNOUNCEMENT)
        .collect();
    usable.sort_by_key(|c| {
        let category = c.parent_id.as_ref().and_then(|p| categories.get(p));
        (category.copied().unwrap_or(-1), c.position)
    });
    usable
}

/// The channels an invite is tried in, in order: the system channel, then the
/// rest top down. Rules-gated servers hide their first few from the bot, and
/// each refusal is one more 403 against the bot, so the tries are bounded.
fn invite_channels<'a>(
    system: Option<&'a str>,
    text: impl Iterator<Item = &'a str>,
) -> Vec<&'a str> {
    let mut out: Vec<&str> = system.into_iter().collect();
    for id in text {
        if out.len() >= INVITE_TRIES {
            break;
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Only what the user owns: verifying, and so listing by pick, is the owner's.
pub fn owned(guilds: Vec<UserGuild>) -> Vec<UserGuild> {
    guilds.into_iter().filter(|g| g.owner).collect()
}

pub fn avatar_url(user: &User) -> Option<String> {
    user.avatar
        .as_ref()
        .map(|hash| format!("https://cdn.discordapp.com/avatars/{}/{hash}.png", user.id))
}

pub fn icon_url(guild: &Guild) -> Option<String> {
    guild
        .icon
        .as_ref()
        .map(|hash| format!("https://cdn.discordapp.com/icons/{}/{hash}.png", guild.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invite_is_tried_in_the_system_channel_first_and_a_bounded_number_of_times() {
        let text = ["a", "sys", "b", "c"];
        assert_eq!(
            invite_channels(Some("sys"), text.into_iter()),
            vec!["sys", "a", "b", "c"]
        );
        assert_eq!(
            invite_channels(None, text.into_iter()),
            vec!["a", "sys", "b", "c"]
        );
        assert!(invite_channels(None, std::iter::empty()).is_empty());
        let many: Vec<String> = (0..20).map(|n| n.to_string()).collect();
        assert_eq!(
            invite_channels(None, many.iter().map(String::as_str)).len(),
            INVITE_TRIES
        );
    }

    #[test]
    fn channels_are_tried_in_the_order_the_sidebar_shows() {
        let channel = |id: &str, kind, position, parent: Option<&str>| Channel {
            id: id.into(),
            kind,
            position,
            parent_id: parent.map(str::to_string),
        };
        let sorted = in_sidebar_order(vec![
            channel("lower-cat", CATEGORY, 5, None),
            channel("upper-cat", CATEGORY, 1, None),
            channel("low", TEXT, 0, Some("lower-cat")),
            channel("news", ANNOUNCEMENT, 3, Some("upper-cat")),
            channel("voice", 2, 0, Some("upper-cat")),
            channel("loose", TEXT, 9, None),
        ]);
        let ids: Vec<&str> = sorted.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["loose", "news", "low"]);
    }

    #[test]
    fn only_owned_guilds_are_offered() {
        let g = |id: &str, owner| UserGuild {
            id: id.into(),
            name: id.into(),
            icon: None,
            owner,
            approximate_member_count: None,
            approximate_presence_count: None,
        };
        let kept = owned(vec![g("1", true), g("2", false), g("3", true)]);
        assert_eq!(
            kept.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
            ["1", "3"]
        );
    }
}
