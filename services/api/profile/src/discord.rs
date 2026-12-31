use std::collections::HashMap;

use reqwest::Client;
use serde::Deserialize;

use jedi::supabase::{SupabaseClient, SupabaseConfig, ensure_https};

const DISCORD_API_BASE: &str = "https://discord.com/api/v10";
const DISCORD_BOT_TOKEN_VAULT_ID: &str = "39781c47-be8f-4a10-ae3a-714da299ca07";
const DEFAULT_GUILD_ID: &str = "342732838598082562";

#[derive(Debug, Clone, Deserialize)]
pub struct DiscordGuildMember {
    pub nick: Option<String>,
    /// The member's guild-specific avatar, which overrides the user's own.
    pub avatar: Option<String>,
    pub roles: Vec<String>,
    pub joined_at: Option<String>,
    pub premium_since: Option<String>,
    pub user: Option<DiscordUser>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscordUser {
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct DiscordRole {
    id: String,
    name: String,
}

pub struct DiscordClient {
    client: Client,
    bot_token: String,
    guild_id: String,
    /// role id -> name, fetched once at startup; empty if that fetch failed.
    roles: HashMap<String, String>,
}

/// The vault first, then `DISCORD_BOT_TOKEN`. Neither is fatal: without a token
/// profiles are served unenriched.
async fn bot_token(supabase: Option<&SupabaseConfig>) -> Option<String> {
    tracing::info!("Attempting to retrieve Discord bot token from Supabase vault...");
    let vault = match supabase {
        Some(config) => match SupabaseClient::new(config.clone()) {
            Ok(client) => client.get_vault_secret(DISCORD_BOT_TOKEN_VAULT_ID).await,
            Err(e) => Err(format!("Supabase client error: {}", e)),
        },
        None => Err("Supabase config error: SUPABASE_ANON_KEY not set".to_string()),
    };

    match vault {
        Ok(token) => {
            tracing::info!("Discord bot token read from the vault");
            Some(token)
        }
        Err(vault_err) => {
            tracing::error!("Vault fetch failed: {}", vault_err);
            tracing::warn!("Falling back to environment variables for Discord bot token...");
            match std::env::var("DISCORD_BOT_TOKEN") {
                Ok(token) => {
                    tracing::warn!("Discord bot token read from DISCORD_BOT_TOKEN");
                    Some(token)
                }
                Err(_) => {
                    tracing::error!(
                        "Failed to retrieve Discord bot token from both vault and environment variables"
                    );
                    None
                }
            }
        }
    }
}

impl DiscordClient {
    pub async fn init(supabase: Option<&SupabaseConfig>) -> Option<Self> {
        let guild_id = std::env::var("DISCORD_GUILD_ID").unwrap_or_else(|_| {
            tracing::info!(
                "DISCORD_GUILD_ID not set, using default: {}",
                DEFAULT_GUILD_ID
            );
            DEFAULT_GUILD_ID.to_string()
        });
        let bot_token = bot_token(supabase).await?;

        let client = match Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to create Discord client: {}", e);
                return None;
            }
        };

        let mut discord = Self {
            client,
            bot_token,
            guild_id,
            roles: HashMap::new(),
        };
        match discord.get_guild_roles().await {
            Ok(roles) => {
                discord.roles = roles.into_iter().map(|r| (r.id, r.name)).collect();
                tracing::info!("Cached {} Discord guild roles", discord.roles.len());
            }
            Err(e) => tracing::error!("Failed to fetch guild roles: {}", e),
        }
        Some(discord)
    }

    async fn get(&self, url: &str) -> Result<reqwest::Response, String> {
        self.client
            .get(ensure_https(url)?)
            .header("Authorization", format!("Bot {}", self.bot_token))
            .header("User-Agent", "KBVE-Bot/1.0")
            .send()
            .await
            .map_err(|e| format!("Discord API request failed: {}", e))
    }

    /// `Ok(None)` when the user is not in the guild.
    pub async fn get_guild_member(
        &self,
        user_id: &str,
    ) -> Result<Option<DiscordGuildMember>, String> {
        let url = format!(
            "{}/guilds/{}/members/{}",
            DISCORD_API_BASE, self.guild_id, user_id
        );
        let response = self.get(&url).await?;

        match response.status().as_u16() {
            200 => response
                .json()
                .await
                .map(Some)
                .map_err(|e| format!("Failed to parse Discord response: {}", e)),
            404 => Ok(None),
            429 => {
                tracing::warn!("Discord API rate limited");
                Err("Rate limited by Discord API".to_string())
            }
            status => {
                let body = response.text().await.unwrap_or_default();
                tracing::error!("Discord API error {}: {}", status, body);
                Err(format!("Discord API error: {}", status))
            }
        }
    }

    async fn get_guild_roles(&self) -> Result<Vec<DiscordRole>, String> {
        let url = format!("{}/guilds/{}/roles", DISCORD_API_BASE, self.guild_id);
        let response = self.get(&url).await?;

        match response.status().as_u16() {
            200 => response
                .json()
                .await
                .map_err(|e| format!("Failed to parse Discord roles: {}", e)),
            429 => {
                tracing::warn!("Discord API rate limited");
                Err("Rate limited by Discord API".to_string())
            }
            status => {
                let body = response.text().await.unwrap_or_default();
                tracing::error!("Discord API error {}: {}", status, body);
                Err(format!("Discord API error: {}", status))
            }
        }
    }

    pub fn guild_id(&self) -> &str {
        &self.guild_id
    }

    /// In the order given; unknown ids and `@everyone` are dropped.
    pub fn role_names(&self, role_ids: &[String]) -> Vec<String> {
        role_ids
            .iter()
            .filter_map(|id| self.roles.get(id).cloned())
            .filter(|name| name != "@everyone")
            .collect()
    }

    pub fn avatar_url(user_id: &str, avatar_hash: &str) -> String {
        format!(
            "https://cdn.discordapp.com/avatars/{}/{}.{}?size=256",
            user_id,
            avatar_hash,
            avatar_ext(avatar_hash)
        )
    }

    pub fn guild_avatar_url(guild_id: &str, user_id: &str, avatar_hash: &str) -> String {
        format!(
            "https://cdn.discordapp.com/guilds/{}/users/{}/avatars/{}.{}?size=256",
            guild_id,
            user_id,
            avatar_hash,
            avatar_ext(avatar_hash)
        )
    }
}

fn avatar_ext(avatar_hash: &str) -> &'static str {
    if avatar_hash.starts_with("a_") {
        "gif"
    } else {
        "png"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_animated_avatar_is_a_gif() {
        assert_eq!(
            DiscordClient::avatar_url("1", "a_abc"),
            "https://cdn.discordapp.com/avatars/1/a_abc.gif?size=256"
        );
        assert_eq!(
            DiscordClient::guild_avatar_url("g", "1", "abc"),
            "https://cdn.discordapp.com/guilds/g/users/1/avatars/abc.png?size=256"
        );
    }
}
