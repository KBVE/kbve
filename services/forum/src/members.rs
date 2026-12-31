//! Who wrote a post: usernames from the `profile` schema and avatars from the
//! linked OAuth identities. Forum rows carry only the author's uuid.

use std::collections::HashMap;

use serde::Deserialize;

use jedi::supabase::{SupabaseClient, SupabaseConfig};

const AVATAR_TTL: std::time::Duration = std::time::Duration::from_secs(600);
const AVATAR_FETCH_CONCURRENCY: usize = 8;
const MAX_AVATARS: usize = 100;

#[derive(Debug, Clone, Deserialize)]
pub struct UserProvider {
    pub provider: String,
    pub identity_data: Option<serde_json::Value>,
    pub avatar_url: Option<String>,
}

fn identity_str(p: &UserProvider, keys: &[&str]) -> Option<String> {
    let data = p.identity_data.as_ref()?;
    keys.iter()
        .find_map(|k| data.get(*k))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// Discord, then GitHub, then Twitch -- each looked up where axum-kbve's
/// profile page looks, so a member has the same face on both.
pub fn display_avatar(providers: &[UserProvider]) -> Option<String> {
    let find = |name: &str| providers.iter().find(|p| p.provider == name);
    let discord = find("discord").and_then(|p| {
        p.avatar_url
            .clone()
            .or_else(|| identity_str(p, &["avatar_url"]))
    });
    let github = || {
        find("github")
            .and_then(|p| identity_str(p, &["avatar_url"]).or_else(|| p.avatar_url.clone()))
    };
    let twitch = || {
        find("twitch").and_then(|p| {
            p.avatar_url
                .clone()
                .or_else(|| identity_str(p, &["avatar_url", "picture"]))
        })
    };
    discord.or_else(github).or_else(twitch)
}

/// The provider's own small copy: a face is drawn at 40 px at most, and a
/// GitHub avatar is 100 KB at full size. Anything but https is no avatar.
pub fn small_avatar(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let param = match host {
        "avatars.githubusercontent.com" => "s=80",
        "cdn.discordapp.com" => "size=80",
        _ => return Some(url.to_string()),
    };
    let sep = if url.contains('?') { '&' } else { '?' };
    Some(format!("{url}{sep}{param}"))
}

pub struct MemberService {
    client: SupabaseClient,
}

impl MemberService {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        if config.service_role_key.is_none() {
            tracing::warn!("MemberService disabled: no service role key");
            return None;
        }
        match SupabaseClient::new(config.clone()) {
            Ok(client) => Some(Self { client }),
            Err(e) => {
                tracing::error!("Failed to create MemberService: {}", e);
                None
            }
        }
    }

    /// A member with no username is absent from the map. Asked 100 ids at a
    /// time to keep the URL bounded.
    pub async fn get_usernames_by_ids(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, String>, String> {
        let mut deduped: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        deduped.sort();
        deduped.dedup();
        let mut out = HashMap::with_capacity(deduped.len());
        for some in deduped.chunks(100) {
            out.extend(self.usernames_of(some).await?);
        }
        Ok(out)
    }

    async fn usernames_of(&self, ids: &[&str]) -> Result<HashMap<String, String>, String> {
        #[derive(Deserialize)]
        struct Row {
            user_id: String,
            username: String,
        }

        let in_filter = format!("in.({})", ids.join(","));

        let url = format!("{}/username", self.client.config().rest_url());
        let headers = self.client.rpc_headers("profile")?;
        let response = self
            .client
            .client()
            .get(&url)
            .headers(headers)
            .query(&[
                ("select", "user_id,username"),
                ("user_id", in_filter.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("profile.username network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("profile.username {} → {}", status, body));
        }

        let rows: Vec<Row> = response
            .json()
            .await
            .map_err(|e| format!("profile.username parse: {}", e))?;
        Ok(rows.into_iter().map(|r| (r.user_id, r.username)).collect())
    }

    pub async fn id_by_username(&self, username: &str) -> Result<Option<String>, String> {
        #[derive(Deserialize)]
        struct Row {
            user_id: String,
        }
        let url = format!("{}/username", self.client.config().rest_url());
        let filter = format!("eq.{username}");
        let response = self
            .client
            .client()
            .get(&url)
            .headers(self.client.rpc_headers("profile")?)
            .query(&[("select", "user_id"), ("username", filter.as_str())])
            .send()
            .await
            .map_err(|e| format!("profile.username network error: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("profile.username {}", response.status()));
        }
        let rows: Vec<Row> = response
            .json()
            .await
            .map_err(|e| format!("profile.username parse: {e}"))?;
        Ok(rows.into_iter().next().map(|r| r.user_id))
    }

    async fn get_user_providers(&self, user_id: &str) -> Result<Vec<UserProvider>, String> {
        let url = self.client.config().rpc_url("get_user_all_providers");
        let headers = self.client.rpc_headers("tracker")?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&serde_json::json!({ "p_user_id": user_id }))
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Database error: {} - {}", status, body));
        }

        response
            .json()
            .await
            .map_err(|e| format!("Failed to parse providers: {}", e))
    }

    /// Each member's avatar is cached for `AVATAR_TTL`, "none" included, so a
    /// thread's regulars cost nothing on the next view; misses go a few at a
    /// time and the batch stops at `MAX_AVATARS`, so one long thread cannot
    /// queue a hundred providers calls. A member with no avatar, or whose
    /// lookup failed, is absent.
    pub async fn get_avatars_by_ids(
        &self,
        ids: &[String],
        kv: Option<&jedi::state::kv::KvCache>,
    ) -> HashMap<String, String> {
        use futures_util::stream::{self, StreamExt};
        let mut deduped: Vec<String> = ids.to_vec();
        deduped.sort();
        deduped.dedup();
        deduped.truncate(MAX_AVATARS);
        stream::iter(deduped)
            .map(|id| async move {
                let avatar = self.avatar(&id, kv).await;
                avatar
                    .and_then(|url| small_avatar(&url))
                    .map(|url| (id, url))
            })
            .buffer_unordered(AVATAR_FETCH_CONCURRENCY)
            .filter_map(|pair| async move { pair })
            .collect()
            .await
    }

    async fn avatar(&self, id: &str, kv: Option<&jedi::state::kv::KvCache>) -> Option<String> {
        let fetch = || async {
            self.get_user_providers(id)
                .await
                .map(|p| display_avatar(&p))
                .map_err(|e| jedi::entity::error::JediError::Database(e.into()))
        };
        match kv {
            Some(kv) => kv
                .get_or_fetch_json(&format!("forum:avatar:{id}"), Some(AVATAR_TTL), fetch)
                .await
                .ok()
                .flatten(),
            None => fetch().await.ok().flatten(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(name: &str, avatar: Option<&str>, data: serde_json::Value) -> UserProvider {
        UserProvider {
            provider: name.into(),
            identity_data: Some(data),
            avatar_url: avatar.map(str::to_string),
        }
    }

    #[test]
    fn discord_wins_then_github_then_twitch() {
        let twitch = provider("twitch", None, json!({"picture": "t.png"}));
        let github = provider("github", Some("top.png"), json!({"avatar_url": "gh.png"}));
        let discord = provider("discord", None, json!({"avatar_url": "d.png"}));

        assert_eq!(
            display_avatar(std::slice::from_ref(&twitch)).as_deref(),
            Some("t.png")
        );
        assert_eq!(
            display_avatar(&[twitch.clone(), github.clone()]).as_deref(),
            Some("gh.png")
        );
        assert_eq!(
            display_avatar(&[twitch, github, discord]).as_deref(),
            Some("d.png")
        );
    }

    #[test]
    fn an_avatar_is_the_providers_small_one_over_https() {
        assert_eq!(
            small_avatar("https://avatars.githubusercontent.com/u/1?v=4").as_deref(),
            Some("https://avatars.githubusercontent.com/u/1?v=4&s=80")
        );
        assert_eq!(
            small_avatar("https://cdn.discordapp.com/avatars/1/a.png").as_deref(),
            Some("https://cdn.discordapp.com/avatars/1/a.png?size=80")
        );
        assert_eq!(
            small_avatar("https://static-cdn.jtvnw.net/a.png").as_deref(),
            Some("https://static-cdn.jtvnw.net/a.png")
        );
        for bad in ["http://cdn.discordapp.com/a.png", "javascript:alert(1)", ""] {
            assert_eq!(small_avatar(bad), None, "{bad}");
        }
    }

    #[test]
    fn no_linked_avatar_is_none() {
        assert_eq!(display_avatar(&[]), None);
        assert_eq!(
            display_avatar(&[provider("discord", None, json!({}))]),
            None
        );
    }
}
