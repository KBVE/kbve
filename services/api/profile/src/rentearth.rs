//! RentEarth characters, keyed by the same auth.users id as the profile.

use serde::Deserialize;

use jedi::supabase::{SupabaseClient, SupabaseConfig};

#[derive(Debug, Clone)]
pub struct RentEarthCharacterSummary {
    pub first_name: String,
    pub display_name: String,
    pub level: i32,
    pub last_login_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RentEarthProfile {
    pub characters: Vec<RentEarthCharacterSummary>,
}

#[derive(Debug, Deserialize)]
struct CharacterRow {
    first_name: String,
    level: i32,
    last_login_at: Option<String>,
}

pub struct RentEarthService {
    client: SupabaseClient,
}

impl RentEarthProfile {
    /// The character played most recently.
    pub fn active(&self) -> Option<&RentEarthCharacterSummary> {
        self.characters
            .iter()
            .max_by_key(|c| c.last_login_at.as_deref().unwrap_or(""))
    }
}

impl RentEarthService {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        if config.service_role_key.is_none() {
            tracing::warn!("RentEarthService disabled: no service role key");
            return None;
        }
        match SupabaseClient::new(config.clone()) {
            Ok(client) => {
                tracing::info!("RentEarthService initialized");
                Some(Self { client })
            }
            Err(e) => {
                tracing::error!("Failed to create RentEarthService: {}", e);
                None
            }
        }
    }

    pub async fn get_characters_by_user_id(
        &self,
        user_id: &str,
        username: &str,
    ) -> Result<Vec<RentEarthCharacterSummary>, String> {
        let url = self.client.config().rpc_url("get_characters_for_profile");
        let headers = self.client.rpc_headers("rentearth")?;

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
            // An environment whose migrations predate the RPC has no characters.
            if body.contains("function") && body.contains("does not exist") {
                tracing::debug!("RentEarth RPC not found, returning empty character list");
                return Ok(Vec::new());
            }
            return Err(format!("Database error: {} - {}", status, body));
        }

        let rows: Vec<CharacterRow> = response
            .json()
            .await
            .map_err(|e| format!("Failed to parse characters: {}", e))?;

        let characters = rows
            .into_iter()
            .map(|row| RentEarthCharacterSummary {
                display_name: format!("{} of Haus {}", row.first_name, username),
                first_name: row.first_name,
                level: row.level,
                last_login_at: row.last_login_at,
            })
            .collect();

        Ok(characters)
    }

    pub async fn get_profile(
        &self,
        user_id: &str,
        username: &str,
    ) -> Result<Option<RentEarthProfile>, String> {
        let characters = self.get_characters_by_user_id(user_id, username).await?;

        if characters.is_empty() {
            return Ok(None);
        }
        Ok(Some(RentEarthProfile { characters }))
    }
}
