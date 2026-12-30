use std::time::Duration;

use serde::Deserialize;

const VERIFY_URL: &str = "https://api.hcaptcha.com/siteverify";

pub struct Captcha {
    client: reqwest::Client,
    secret: String,
    verify_url: String,
}

#[derive(Deserialize)]
struct Verdict {
    success: bool,
    #[serde(rename = "error-codes", default)]
    error_codes: Vec<String>,
}

impl Captcha {
    pub fn from_env() -> Option<Self> {
        let secret = std::env::var("HCAPTCHA_SECRET")
            .ok()
            .filter(|s| !s.is_empty())?;
        Self::new(secret, VERIFY_URL.into())
    }

    pub fn new(secret: String, verify_url: String) -> Option<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .build()
            .inspect_err(|e| tracing::error!("captcha client: {}", e))
            .ok()?;
        Some(Self {
            client,
            secret,
            verify_url,
        })
    }

    /// Err is an upstream failure, not a refusal: the caller answers it
    /// differently so a down hCaptcha is not blamed on the voter.
    pub async fn verify(&self, token: &str) -> Result<bool, String> {
        let response = self
            .client
            .post(&self.verify_url)
            .form(&[("response", token), ("secret", self.secret.as_str())])
            .send()
            .await
            .map_err(|e| format!("hcaptcha network error: {}", e))?;
        if !response.status().is_success() {
            return Err(format!("hcaptcha {}", response.status()));
        }
        let verdict: Verdict = response
            .json()
            .await
            .map_err(|e| format!("hcaptcha parse: {}", e))?;
        if !verdict.success {
            tracing::info!(codes = ?verdict.error_codes, "captcha refused");
        }
        Ok(verdict.success)
    }
}
