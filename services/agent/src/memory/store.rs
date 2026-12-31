//! The `memory_note*` functions through PostgREST on the primary, as the service role.

use std::time::Duration;

use serde_json::Value;

use super::Fail;

pub struct Store {
    url: String,
    service_key: String,
    http: reqwest::Client,
}

impl Store {
    pub fn new(url: &str, service_key: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client");
        Self {
            url: url.trim_end_matches('/').to_string(),
            service_key,
            http,
        }
    }

    /// Always a POST: recall counts the notes it returns, so it writes.
    pub async fn rpc(&self, name: &str, payload: Value) -> Result<Value, Fail> {
        let res = self
            .http
            .post(format!("{}/rest/v1/rpc/{name}", self.url))
            .header("apikey", &self.service_key)
            .bearer_auth(&self.service_key)
            .json(&payload)
            .send()
            .await
            .map_err(|e| Fail::store(name, e.without_url()))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        // 22023 is the functions' own refusal of an argument; its message is
        // written for the caller.
        if body["code"] == "22023"
            && let Some(message) = body["message"].as_str()
        {
            return Err(Fail::Invalid(message.to_string()));
        }
        Err(Fail::store(name, format_args!("status {status}")))
    }
}
