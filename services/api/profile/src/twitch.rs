//! Helix over an app access token from the client-credentials flow, refreshed
//! well before it expires.

use std::time::{Duration, Instant};

use reqwest::Client;
use serde::Deserialize;
use tokio::sync::RwLock;

const TWITCH_API_BASE: &str = "https://api.twitch.tv/helix";
const TWITCH_OAUTH_URL: &str = "https://id.twitch.tv/oauth2/token";
const TOKEN_REFRESH_BUFFER: Duration = Duration::from_secs(3600);

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

struct TokenState {
    access_token: String,
    expires_at: Instant,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TwitchUser {
    pub profile_image_url: String,
}

#[derive(Deserialize)]
struct Page<T> {
    data: Vec<T>,
}

pub struct TwitchClient {
    client: Client,
    client_id: String,
    client_secret: String,
    token: RwLock<Option<TokenState>>,
    /// One refresh at a time: when the token lapsed, every concurrent lookup
    /// asked Twitch's OAuth endpoint for its own.
    refresh: tokio::sync::Mutex<()>,
}

impl TwitchClient {
    /// Fetches a first token so bad credentials surface at startup rather than
    /// on the first profile view.
    pub async fn init() -> Option<Self> {
        let (client_id, client_secret) = match (
            std::env::var("TWITCH_CLIENT_ID"),
            std::env::var("TWITCH_CLIENT_SECRET"),
        ) {
            (Ok(id), Ok(secret)) => (id, secret),
            (Err(_), _) => {
                tracing::info!("Twitch client not configured: TWITCH_CLIENT_ID not set");
                return None;
            }
            (_, Err(_)) => {
                tracing::info!("Twitch client not configured: TWITCH_CLIENT_SECRET not set");
                return None;
            }
        };

        let client = match Client::builder().timeout(Duration::from_secs(10)).build() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to create Twitch client: {}", e);
                return None;
            }
        };
        let twitch = Self {
            client,
            client_id,
            client_secret,
            token: RwLock::new(None),
            refresh: tokio::sync::Mutex::new(()),
        };

        match twitch.get_token().await {
            Ok(_) => {
                tracing::info!("Twitch client initialized with valid token");
                Some(twitch)
            }
            Err(e) => {
                tracing::error!("Failed to fetch initial Twitch token: {}", e);
                None
            }
        }
    }

    async fn fetch_token(&self) -> Result<TokenState, String> {
        let response = self
            .client
            .post(TWITCH_OAUTH_URL)
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("grant_type", "client_credentials"),
            ])
            .send()
            .await
            .map_err(|e| format!("Token request failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Token request failed: {} - {}", status, body));
        }

        let token: TokenResponse = response
            .json()
            .await
            .map_err(|e| format!("Failed to parse token response: {}", e))?;

        tracing::debug!(
            "Twitch OAuth token obtained, expires in {} seconds",
            token.expires_in
        );

        Ok(TokenState {
            access_token: token.access_token,
            expires_at: Instant::now() + Duration::from_secs(token.expires_in),
        })
    }

    async fn current_token(&self) -> Option<String> {
        self.token
            .read()
            .await
            .as_ref()
            .filter(|state| state.expires_at > Instant::now() + TOKEN_REFRESH_BUFFER)
            .map(|state| state.access_token.clone())
    }

    async fn get_token(&self) -> Result<String, String> {
        if let Some(token) = self.current_token().await {
            return Ok(token);
        }
        let _refresh = self.refresh.lock().await;
        if let Some(token) = self.current_token().await {
            return Ok(token);
        }

        tracing::info!("Refreshing Twitch OAuth token");
        let state = self.fetch_token().await?;
        let token = state.access_token.clone();
        *self.token.write().await = Some(state);
        Ok(token)
    }

    async fn helix<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, String> {
        let token = self.get_token().await?;
        let response = self
            .client
            .get(format!("{}/{}", TWITCH_API_BASE, path))
            .query(query)
            .header("Authorization", format!("Bearer {}", token))
            .header("Client-Id", &self.client_id)
            .send()
            .await
            .map_err(|e| format!("Twitch API request failed: {}", e))?;

        match response.status().as_u16() {
            200 => response
                .json::<Page<T>>()
                .await
                .map(|p| p.data)
                .map_err(|e| format!("Failed to parse Twitch response: {}", e)),
            401 => {
                tracing::warn!("Twitch API returned 401, token may be invalid");
                *self.token.write().await = None;
                Err("Twitch authentication failed".to_string())
            }
            429 => {
                tracing::warn!("Twitch API rate limited");
                Err("Rate limited by Twitch API".to_string())
            }
            status => {
                let body = response.text().await.unwrap_or_default();
                tracing::error!("Twitch API error {}: {}", status, body);
                Err(format!("Twitch API error: {}", status))
            }
        }
    }

    pub async fn get_user_by_login(&self, login: &str) -> Result<Option<TwitchUser>, String> {
        Ok(self
            .helix::<TwitchUser>("users", &[("login", login)])
            .await?
            .into_iter()
            .next())
    }

    pub async fn is_user_live(&self, login: &str) -> Result<bool, String> {
        Ok(!self
            .helix::<serde::de::IgnoredAny>("streams", &[("user_login", login)])
            .await?
            .is_empty())
    }
}
