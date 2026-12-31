use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;

use crate::appearance::{Appearance, field_for_constraint};
use crate::rentearth::RentEarthProfile;
use jedi::supabase::{SupabaseClient, SupabaseConfig};

// A superset of the database's `^[a-z0-9_-]{3,63}$`, uppercase tolerated so a
// typed name still validates. It must accept everything the database stores, or
// `/@username` 400s on real accounts (hyphens, digit-leading, OAuth-generated).
fn username_regex() -> &'static Regex {
    static USERNAME_REGEX: OnceLock<Regex> = OnceLock::new();
    USERNAME_REGEX
        .get_or_init(|| Regex::new(r"^[a-zA-Z0-9_-]{3,63}$").expect("Invalid username regex"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsernameError {
    TooShort,
    TooLong,
    InvalidCharacters,
    Empty,
}

impl std::fmt::Display for UsernameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UsernameError::TooShort => write!(f, "Username must be at least 3 characters"),
            UsernameError::TooLong => write!(f, "Username must be at most 63 characters"),
            UsernameError::InvalidCharacters => write!(
                f,
                "Username can only contain letters, numbers, and underscores"
            ),
            UsernameError::Empty => write!(f, "Username cannot be empty"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetUsernameError {
    AlreadyHasOne,
    Taken,
    NotAllowed,
    Invalid(String),
    Upstream,
}

impl SetUsernameError {
    pub fn status(&self) -> u16 {
        match self {
            Self::AlreadyHasOne | Self::Taken => 409,
            Self::NotAllowed => 422,
            Self::Invalid(_) => 400,
            Self::Upstream => 502,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::AlreadyHasOne => "You already have a username",
            Self::Taken => "That username is taken",
            Self::NotAllowed => "That username is not allowed",
            Self::Invalid(m) => m,
            Self::Upstream => "The username could not be set right now",
        }
    }
}

/// Reads the SQLSTATE PostgREST passes through: 23505 for a held, reserved or
/// already-set name, 22023 for a banned or malformed one.
pub fn classify_set_username_failure(body: &str) -> SetUsernameError {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(body) else {
        return SetUsernameError::Upstream;
    };
    let code = json
        .get("code")
        .and_then(|c| c.as_str())
        .unwrap_or_default();
    let message = json
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or_default();
    match code {
        "23505" if message.contains("already has a username") => SetUsernameError::AlreadyHasOne,
        "23505" => SetUsernameError::Taken,
        "22023" => SetUsernameError::NotAllowed,
        _ => SetUsernameError::Upstream,
    }
}

/// Checked before any database call; returns the lowercased name.
pub fn validate_username(username: &str) -> Result<String, UsernameError> {
    let trimmed = username.trim();

    if trimmed.is_empty() {
        return Err(UsernameError::Empty);
    }
    if trimmed.len() < 3 {
        return Err(UsernameError::TooShort);
    }
    if trimmed.len() > 63 {
        return Err(UsernameError::TooLong);
    }
    if !username_regex().is_match(trimmed) {
        return Err(UsernameError::InvalidCharacters);
    }

    Ok(trimmed.to_lowercase())
}

/// A row of `tracker.get_user_all_providers`.
#[derive(Debug, Clone, Deserialize)]
pub struct UserProvider {
    pub provider: String,
    pub provider_id: String,
    pub identity_data: Option<serde_json::Value>,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UserProfile {
    pub user_id: String,
    pub username: String,
    pub discord: Option<DiscordInfo>,
    pub github: Option<GithubInfo>,
    pub twitch: Option<TwitchInfo>,
    /// Signs in with Google; nothing from that account is shown.
    pub google: bool,
    pub rentearth: Option<RentEarthProfile>,
    pub appearance: Option<Appearance>,
    /// A part of the profile failed to load, so the cache keeps it only briefly.
    pub degraded: bool,
}

#[derive(Debug, Clone)]
pub struct DiscordInfo {
    pub id: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub is_guild_member: Option<bool>,
    pub guild_nickname: Option<String>,
    pub joined_at: Option<String>,
    pub role_ids: Vec<String>,
    pub role_names: Vec<String>,
    pub is_boosting: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct GithubInfo {
    pub id: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TwitchInfo {
    pub id: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub is_live: Option<bool>,
}

#[derive(Debug)]
pub enum SetAppearanceError {
    /// The database's CHECK on this field refused the value.
    Refused(&'static str),
    Upstream(String),
}

pub struct ProfileService {
    client: SupabaseClient,
}

impl ProfileService {
    pub fn new(config: SupabaseConfig) -> Result<Self, String> {
        Ok(Self {
            client: SupabaseClient::new(config)?,
        })
    }

    pub fn supabase(&self) -> &SupabaseConfig {
        self.client.config()
    }

    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        if config.service_role_key.is_none() {
            tracing::warn!("ProfileService disabled: no service role key");
            return None;
        }
        match Self::new(config.clone()) {
            Ok(service) => {
                tracing::info!("ProfileService initialized");
                Some(service)
            }
            Err(e) => {
                tracing::error!("Failed to create ProfileService: {}", e);
                None
            }
        }
    }

    pub async fn get_id_by_username(&self, username: &str) -> Result<Option<String>, String> {
        let url = self.client.config().rpc_url("get_id_by_username");
        let headers = self.client.rpc_headers("profile")?;

        let payload = serde_json::json!({
            "p_username": username.to_lowercase()
        });

        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Database error: {} - {}", status, body));
        }

        let text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response: {}", e))?;

        if text.is_empty() || text == "null" {
            return Ok(None);
        }

        let uuid: String = serde_json::from_str(&text)
            .map_err(|e| format!("Failed to parse UUID: {} (response: {})", e, text))?;

        Ok(Some(uuid))
    }

    pub async fn get_user_providers(&self, user_id: &str) -> Result<Vec<UserProvider>, String> {
        let url = self.client.config().rpc_url("get_user_all_providers");
        let headers = self.client.rpc_headers("tracker")?;

        let payload = serde_json::json!({
            "p_user_id": user_id
        });

        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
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

    /// Avatar URLs and display names live in top-level fields or inside
    /// `identity_data` depending on the provider and when the identity was
    /// linked, so each tries several in priority order. Enrichment fields are
    /// left unset for the caller.
    pub fn extract_provider_infos(
        providers: &[UserProvider],
    ) -> (Option<DiscordInfo>, Option<GithubInfo>, Option<TwitchInfo>) {
        let discord = providers.iter().find(|p| p.provider == "discord").map(|p| {
            let avatar_url = p.avatar_url.clone().or_else(|| {
                p.identity_data
                    .as_ref()
                    .and_then(|d| d.get("avatar_url"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            });

            let username = p.username.clone().or_else(|| {
                p.identity_data.as_ref().and_then(|d| {
                    d.get("full_name")
                        .or_else(|| d.get("name"))
                        .or_else(|| d.get("global_name"))
                        .or_else(|| d.get("custom_claims").and_then(|c| c.get("global_name")))
                        .or_else(|| d.get("preferred_username"))
                        .or_else(|| d.get("user_name"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                })
            });

            DiscordInfo {
                id: p.provider_id.clone(),
                username,
                avatar_url,
                is_guild_member: None,
                guild_nickname: None,
                joined_at: None,
                role_ids: Vec::new(),
                role_names: Vec::new(),
                is_boosting: None,
            }
        });

        let github = providers.iter().find(|p| p.provider == "github").map(|p| {
            let avatar_url = p
                .identity_data
                .as_ref()
                .and_then(|d| d.get("avatar_url"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| p.avatar_url.clone());

            GithubInfo {
                id: p.provider_id.clone(),
                username: p.username.clone().or_else(|| {
                    p.identity_data
                        .as_ref()
                        .and_then(|d| d.get("user_name").or_else(|| d.get("preferred_username")))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                }),
                avatar_url,
            }
        });

        let twitch = providers.iter().find(|p| p.provider == "twitch").map(|p| {
            let avatar_url = p.avatar_url.clone().or_else(|| {
                p.identity_data
                    .as_ref()
                    .and_then(|d| d.get("avatar_url").or_else(|| d.get("picture")))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            });

            // `p.username` is the site username, not the Twitch handle.
            let username = p
                .identity_data
                .as_ref()
                .and_then(|d| {
                    d.get("nickname")
                        .or_else(|| d.get("name"))
                        .or_else(|| d.get("ref"))
                        .or_else(|| d.get("preferred_username"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                })
                .or_else(|| p.username.clone());

            TwitchInfo {
                id: p.provider_id.clone(),
                username,
                avatar_url,
                is_live: None,
            }
        });

        (discord, github, twitch)
    }

    pub async fn get_profile_by_username(
        &self,
        username: &str,
    ) -> Result<Option<UserProfile>, String> {
        let validated_username =
            validate_username(username).map_err(|e| format!("Invalid username: {}", e))?;

        let user_id = match self.get_id_by_username(&validated_username).await? {
            Some(id) => id,
            None => return Ok(None),
        };

        let providers = self.get_user_providers(&user_id).await?;
        let (discord, github, twitch) = Self::extract_provider_infos(&providers);
        let google = providers.iter().any(|p| p.provider == "google");

        Ok(Some(UserProfile {
            user_id,
            username: username.to_string(),
            discord,
            github,
            twitch,
            google,
            rentearth: None,
            appearance: None,
            degraded: false,
        }))
    }

    pub async fn get_profile_by_user_id(
        &self,
        user_id: &str,
    ) -> Result<Option<UserProfile>, String> {
        let username = match self.get_username_by_id(user_id).await? {
            Some(name) => name,
            None => return Ok(None),
        };

        let providers = self.get_user_providers(user_id).await?;
        let (discord, github, twitch) = Self::extract_provider_infos(&providers);
        let google = providers.iter().any(|p| p.provider == "google");

        Ok(Some(UserProfile {
            user_id: user_id.to_string(),
            username,
            discord,
            github,
            twitch,
            google,
            rentearth: None,
            appearance: None,
            degraded: false,
        }))
    }

    /// The JWT has already been verified and named the user, so the RPC runs on
    /// the service key with the user id as a parameter. Returns the canonical username.
    pub async fn set_username(
        &self,
        user_id: &str,
        username: &str,
    ) -> Result<String, SetUsernameError> {
        let validated =
            validate_username(username).map_err(|e| SetUsernameError::Invalid(e.to_string()))?;

        let url = self.client.config().rpc_url("service_add_username");
        let headers = self.client.rpc_headers("profile").map_err(|e| {
            tracing::error!(error = %e, "service_add_username headers");
            SetUsernameError::Upstream
        })?;

        let payload = serde_json::json!({
            "p_user_id": user_id,
            "p_username": validated
        });

        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "service_add_username request");
                SetUsernameError::Upstream
            })?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            let refused = classify_set_username_failure(&body);
            if refused == SetUsernameError::Upstream {
                tracing::error!(%status, %body, "service_add_username failed");
            }
            return Err(refused);
        }

        let upstream = |e: String| {
            tracing::error!(error = %e, "service_add_username response");
            SetUsernameError::Upstream
        };

        let text = response.text().await.map_err(|e| upstream(e.to_string()))?;

        if text.is_empty() || text == "null" {
            return Err(upstream("empty response".into()));
        }

        #[derive(Deserialize)]
        struct UsernameRow {
            username: String,
        }

        let row: UsernameRow =
            serde_json::from_str(&text).map_err(|e| upstream(format!("{e} (response: {text})")))?;

        tracing::info!("Username '{}' set for user {}", row.username, user_id);
        Ok(row.username)
    }

    pub async fn sitemap_usernames(&self) -> Result<Vec<crate::sitemap::SitemapEntry>, String> {
        let url = self.client.config().rpc_url("service_sitemap_usernames");
        let headers = self.client.rpc_headers("profile")?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&serde_json::json!({}))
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
            .map_err(|e| format!("Failed to parse sitemap usernames: {}", e))
    }

    pub async fn get_appearance(&self, user_id: &str) -> Result<Option<Appearance>, String> {
        let url = self.client.config().rpc_url("service_get_appearance");
        let headers = self.client.rpc_headers("profile")?;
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
        let text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response: {}", e))?;
        if text.is_empty() || text == "null" {
            return Ok(None);
        }
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("Failed to parse appearance: {}", e))
    }

    /// Replaces the member's whole appearance. The caller has validated it; a
    /// CHECK the database still refuses comes back as the field it guards.
    pub async fn set_appearance(
        &self,
        user_id: &str,
        a: &Appearance,
    ) -> Result<Appearance, SetAppearanceError> {
        let url = self.client.config().rpc_url("service_set_appearance");
        let headers = self
            .client
            .rpc_headers("profile")
            .map_err(SetAppearanceError::Upstream)?;
        let colors = a.colors.clone().unwrap_or_default();
        let payload = serde_json::json!({
            "p_user_id": user_id,
            "p_banner_photo_id": a.banner_photo_id,
            "p_bio": a.bio,
            "p_status": a.status,
            "p_accent_color": colors.accent,
            "p_backdrop_color": colors.backdrop,
            "p_links": a.links,
        });
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| SetAppearanceError::Upstream(format!("Network error: {}", e)))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            if let Ok(err) = serde_json::from_str::<serde_json::Value>(&body)
                && err.get("code").and_then(|c| c.as_str()) == Some("23514")
            {
                let message = err.get("message").and_then(|m| m.as_str()).unwrap_or("");
                return Err(SetAppearanceError::Refused(field_for_constraint(message)));
            }
            return Err(SetAppearanceError::Upstream(format!(
                "Database error: {} - {}",
                status, body
            )));
        }
        response
            .json()
            .await
            .map_err(|e| SetAppearanceError::Upstream(format!("Failed to parse appearance: {}", e)))
    }

    pub async fn get_username_by_id(&self, user_id: &str) -> Result<Option<String>, String> {
        let url = self.client.config().rpc_url("get_username_by_id");
        let headers = self.client.rpc_headers("profile")?;

        let payload = serde_json::json!({
            "p_user_id": user_id
        });

        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Database error: {} - {}", status, body));
        }

        let text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response: {}", e))?;

        if text.is_empty() || text == "null" {
            return Ok(None);
        }

        let username: String = serde_json::from_str(&text)
            .map_err(|e| format!("Failed to parse username: {} (response: {})", e, text))?;

        Ok(Some(username))
    }

    async fn tracker_rpc(
        &self,
        function: &str,
        payload: serde_json::Value,
    ) -> Result<String, TrackerRpcError> {
        let headers = self
            .client
            .rpc_headers("tracker")
            .map_err(TrackerRpcError::Failed)?;
        let response = self
            .client
            .client()
            .post(self.client.config().rpc_url(function))
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| TrackerRpcError::Unreachable(e.to_string()))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| TrackerRpcError::Unreachable(e.to_string()))?;
        if !status.is_success() {
            return Err(TrackerRpcError::Failed(format!("{status} - {body}")));
        }
        Ok(body)
    }

    /// The KBVE user linked to a Discord snowflake, and their username if set.
    pub async fn claim_identity_by_discord_id(
        &self,
        discord_id: &str,
    ) -> Result<Option<(String, Option<String>)>, TrackerRpcError> {
        #[derive(Deserialize)]
        struct Row {
            user_id: String,
            kbve_username: Option<String>,
        }
        let body = self
            .tracker_rpc(
                "find_claim_identity_by_discord_id",
                serde_json::json!({ "p_discord_id": discord_id }),
            )
            .await?;
        let rows: Vec<Row> =
            serde_json::from_str(&body).map_err(|e| TrackerRpcError::Failed(e.to_string()))?;
        Ok(rows
            .into_iter()
            .next()
            .map(|r| (r.user_id, r.kbve_username)))
    }

    pub async fn ensure_discord_username(
        &self,
        user_id: &str,
        base: &str,
        discord_id: &str,
    ) -> Result<String, TrackerRpcError> {
        let body = self
            .tracker_rpc(
                "ensure_discord_username",
                serde_json::json!({
                    "p_user_id": user_id,
                    "p_base": base,
                    "p_discord_id": discord_id,
                }),
            )
            .await?;
        serde_json::from_str(&body).map_err(|e| TrackerRpcError::Failed(e.to_string()))
    }

    pub async fn user_id_by_email(&self, email: &str) -> Result<Option<String>, TrackerRpcError> {
        let body = self
            .tracker_rpc(
                "find_user_id_by_email",
                serde_json::json!({ "p_email": email.to_lowercase() }),
            )
            .await?;
        serde_json::from_str(&body).map_err(|e| TrackerRpcError::Failed(e.to_string()))
    }
}

#[derive(Debug)]
pub enum TrackerRpcError {
    Unreachable(String),
    Failed(String),
}

impl std::fmt::Display for TrackerRpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(e) => write!(f, "database unreachable: {e}"),
            Self::Failed(e) => write!(f, "database error: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_username_is_trimmed_and_lowercased() {
        assert_eq!(validate_username("  Holy_Byte "), Ok("holy_byte".into()));
        assert_eq!(validate_username("9lives"), Ok("9lives".into()));
        assert_eq!(validate_username("a-b-c"), Ok("a-b-c".into()));
    }

    #[test]
    fn a_refused_username_is_classified_by_sqlstate_and_never_echoed() {
        let cases = [
            (
                r#"{"code":"23505","details":"Key (username)=(holy) already exists.","hint":null,"message":"duplicate key value violates unique constraint \"idx_profile_username_unique\""}"#,
                SetUsernameError::Taken,
                409,
            ),
            (
                r#"{"code":"23505","details":null,"hint":null,"message":"Username \"holy\" is reserved by another user."}"#,
                SetUsernameError::Taken,
                409,
            ),
            (
                r#"{"code":"23505","details":null,"hint":null,"message":"User 7c0e already has a username"}"#,
                SetUsernameError::AlreadyHasOne,
                409,
            ),
            (
                r#"{"code":"22023","details":"Banned pattern matched: \"^admin\"","hint":null,"message":"Username is not allowed"}"#,
                SetUsernameError::NotAllowed,
                422,
            ),
            (
                r#"{"code":"42501","details":null,"hint":null,"message":"permission denied for function service_add_username"}"#,
                SetUsernameError::Upstream,
                502,
            ),
            ("<html>bad gateway</html>", SetUsernameError::Upstream, 502),
        ];
        for (body, want, status) in cases {
            let got = classify_set_username_failure(body);
            assert_eq!(got, want, "{body}");
            assert_eq!(got.status(), status, "{body}");
            for leak in [
                "constraint",
                "Database error",
                "reserved by",
                "Banned",
                "permission",
            ] {
                assert!(!got.message().contains(leak), "{body}");
            }
        }
        assert_ne!(
            SetUsernameError::AlreadyHasOne.message(),
            SetUsernameError::Taken.message()
        );
    }

    #[test]
    fn a_username_is_refused_by_length_then_by_shape() {
        assert_eq!(validate_username("   "), Err(UsernameError::Empty));
        assert_eq!(validate_username("ab"), Err(UsernameError::TooShort));
        assert_eq!(
            validate_username(&"a".repeat(64)),
            Err(UsernameError::TooLong)
        );
        assert!(validate_username(&"a".repeat(63)).is_ok());
        assert_eq!(
            validate_username("bad name!"),
            Err(UsernameError::InvalidCharacters)
        );
        assert_eq!(
            validate_username("dot.name"),
            Err(UsernameError::InvalidCharacters)
        );
    }

    fn provider(name: &str, id: &str, data: serde_json::Value) -> UserProvider {
        UserProvider {
            provider: name.into(),
            provider_id: id.into(),
            identity_data: Some(data),
            username: None,
            avatar_url: None,
        }
    }

    #[test]
    fn providers_fall_back_through_identity_data() {
        let providers = vec![
            provider(
                "discord",
                "d1",
                json!({"global_name": "Holy", "avatar_url": "https://d/a.png"}),
            ),
            provider(
                "github",
                "g1",
                json!({"preferred_username": "hb", "avatar_url": "https://g/a.png"}),
            ),
            provider(
                "twitch",
                "t1",
                json!({"nickname": "holystream", "picture": "https://t/a.png"}),
            ),
        ];
        let (d, g, t) = ProfileService::extract_provider_infos(&providers);
        let d = d.unwrap();
        assert_eq!(d.username.as_deref(), Some("Holy"));
        assert_eq!(d.avatar_url.as_deref(), Some("https://d/a.png"));
        let g = g.unwrap();
        assert_eq!(g.username.as_deref(), Some("hb"));
        let t = t.unwrap();
        assert_eq!(t.username.as_deref(), Some("holystream"));
        assert_eq!(t.avatar_url.as_deref(), Some("https://t/a.png"));
    }
}
