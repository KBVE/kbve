//! The two PostgREST lookups this service borrows from other domains: the
//! staff gate (`forum.is_staff`) and the referral handle lookup
//! (`profile.get_id_by_username`). Both run over the service-role key.

use jedi::supabase::{SupabaseClient, SupabaseConfig};

fn client_from(config: &SupabaseConfig, name: &str) -> Option<SupabaseClient> {
    if config.service_role_key.is_none() {
        tracing::warn!("{name} disabled: no service role key");
        return None;
    }
    match SupabaseClient::new(config.clone()) {
        Ok(client) => {
            tracing::info!("{name} initialized");
            Some(client)
        }
        Err(e) => {
            tracing::error!("Failed to create {name}: {}", e);
            None
        }
    }
}

pub struct StaffService {
    client: SupabaseClient,
}

impl StaffService {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        client_from(config, "ForumService").map(|client| Self { client })
    }

    pub async fn is_staff(&self, user_id: &str) -> Result<bool, String> {
        let url = self.client.config().rpc_url("is_staff");
        let headers = self.client.rpc_headers("forum")?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&serde_json::json!({ "p_user_id": user_id }))
            .send()
            .await
            .map_err(|e| format!("forum.is_staff network: {}", e))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("forum.is_staff {} → {}", status, body));
        }
        let text = response
            .text()
            .await
            .map_err(|e| format!("forum.is_staff read: {}", e))?;
        Ok(text.trim().eq_ignore_ascii_case("true"))
    }
}

pub struct HandleService {
    client: SupabaseClient,
}

impl HandleService {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        client_from(config, "ProfileService").map(|client| Self { client })
    }

    pub async fn get_id_by_username(&self, username: &str) -> Result<Option<String>, String> {
        let url = self.client.config().rpc_url("get_id_by_username");
        let headers = self.client.rpc_headers("profile")?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&serde_json::json!({ "p_username": username.to_lowercase() }))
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
}
