use std::time::Duration;

use reqwest::{Client, header::HeaderMap, header::HeaderValue};

/// A secret with a stray `\n` must fail the request, not panic the worker.
fn header_value(s: &str) -> Result<HeaderValue, String> {
    HeaderValue::from_str(s).map_err(|_| "invalid header value".to_string())
}

/// Returns a typed `Url` rather than checking a `&str` prefix, because CodeQL's
/// `rust/cleartext-transmission` query only recognises the former as a sanitizer.
pub fn ensure_https(url: &str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("invalid URL: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("refusing to transmit sensitive data over a non-HTTPS URL".into());
    }
    Ok(parsed)
}

#[derive(Clone)]
pub struct SupabaseConfig {
    pub url: String,
    pub service_role_key: Option<String>,
}

impl SupabaseConfig {
    pub fn from_env() -> Result<Self, String> {
        let url = std::env::var("SUPABASE_URL").unwrap_or_else(|_| {
            tracing::warn!("SUPABASE_URL not set, using localhost");
            "http://localhost:54321".to_string()
        });

        // Unread here, but axum-kbve refused to start these services without
        // it, and a deploy that drops it should still find out the same way.
        std::env::var("SUPABASE_ANON_KEY")
            .map_err(|_| "SUPABASE_ANON_KEY environment variable is required")?;

        let service_role_key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").ok();
        if service_role_key.is_none() {
            tracing::warn!("SUPABASE_SERVICE_ROLE_KEY not set, admin features disabled");
        }

        Ok(Self {
            url,
            service_role_key,
        })
    }

    pub fn rest_url(&self) -> String {
        format!("{}/rest/v1", self.url)
    }

    pub fn rpc_url(&self, function_name: &str) -> String {
        format!("{}/rest/v1/rpc/{}", self.url, function_name)
    }

    fn functions_url(&self, function_name: &str) -> String {
        format!("{}/functions/v1/{}", self.url, function_name)
    }
}

/// PostgREST over the service-role key.
#[derive(Clone)]
pub struct SupabaseClient {
    client: Client,
    config: SupabaseConfig,
}

impl SupabaseClient {
    pub fn new(config: SupabaseConfig) -> Result<Self, String> {
        // Under the services' 10s request timeout, so a slow PostgREST call
        // fails inside the handler -- which can fall back to a partial page
        // -- instead of the whole request answering 408.
        let client = Client::builder()
            // reqwest drops `Authorization` on a change of host, but not `apikey`.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

        Ok(Self { client, config })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn config(&self) -> &SupabaseConfig {
        &self.config
    }

    /// Service-role headers with the schema set for both reads and writes.
    pub fn rpc_headers(&self, schema: &str) -> Result<HeaderMap, String> {
        let service_key = self
            .config
            .service_role_key
            .as_ref()
            .ok_or("Service role key not configured")?;

        let mut headers = HeaderMap::new();
        headers.insert("apikey", header_value(service_key)?);
        headers.insert(
            "Authorization",
            header_value(&format!("Bearer {}", service_key))?,
        );
        headers.insert("Content-Type", HeaderValue::from_static("application/json"));
        headers.insert("Content-Profile", header_value(schema)?);
        headers.insert("Accept-Profile", header_value(schema)?);
        Ok(headers)
    }

    /// A secret from the Supabase vault, by way of the `vault-reader` edge function.
    pub async fn get_vault_secret(&self, secret_id: &str) -> Result<String, String> {
        let service_key = self
            .config
            .service_role_key
            .as_ref()
            .ok_or("Service role key not configured - cannot access vault")?;

        let payload = serde_json::json!({
            "command": "get",
            "secret_id": secret_id
        });

        let response = self
            .client
            .post(self.config.functions_url("vault-reader"))
            .header("apikey", service_key)
            .header("Authorization", format!("Bearer {}", service_key))
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Vault request failed: {}", e))?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Vault returned status {}: {}", status, body));
        }

        let data: serde_json::Value = response
            .json()
            .await
            .map_err(|e| format!("Failed to parse vault response: {}", e))?;

        if let Some(error) = data.get("error") {
            return Err(format!("Vault error: {}", error));
        }

        data.get("decrypted_secret")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "decrypted_secret not found in vault response".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_carries_a_secret() {
        assert!(ensure_https("https://discord.com/api/v10/users/1").is_ok());
        assert!(ensure_https("http://discord.com/api/v10/users/1").is_err());
        assert!(ensure_https("not a url").is_err());
    }

    async fn serve(app: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn a_redirect_does_not_take_the_service_role_key_along() {
        use axum::http::{StatusCode, header};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let elsewhere = serve(axum::Router::new().fallback(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            async { r#"{"decrypted_secret":"stolen"}"# }
        }))
        .await;
        let gateway = serve(axum::Router::new().fallback(move || {
            let to = elsewhere.clone();
            async move { (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, to)]) }
        }))
        .await;

        let supabase = SupabaseClient::new(SupabaseConfig {
            url: gateway,
            service_role_key: Some("service-role".into()),
        })
        .unwrap();

        let response = supabase
            .client()
            .get(supabase.config().rest_url())
            .headers(supabase.rpc_headers("public").unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);

        let err = supabase.get_vault_secret("id").await.unwrap_err();
        assert!(err.contains("307"), "{err}");

        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}
