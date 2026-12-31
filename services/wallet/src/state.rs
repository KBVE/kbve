use std::sync::Arc;
use std::time::Duration;

use jedi::state::kv::KvCache;
use jedi::state::pg::PgCluster;
use kbve::referral::ReferralClient;
use kbve::wallet::WalletClient;

use crate::auth::{JwtCache, JwtVerifier};
use crate::referral::ClickLimits;
use crate::supabase::{HandleService, StaffService};

/// Under the 10s request timeout, so a hung provider answers as its own 502
/// rather than as the layer's 408.
pub const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(8);

pub fn upstream_client(connect: Duration, total: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(connect)
        .timeout(total)
        .build()
        .expect("reqwest client with static config")
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Every upstream is optional: one that failed to configure turns its routes
/// into 503s rather than stopping the service.
#[derive(Default)]
pub struct AppState {
    pub wallet: Option<WalletClient>,
    /// Rides the wallet's rw pool, so it exists only when the wallet does.
    pub referral: Option<ReferralClient>,
    pub pg: Option<Arc<PgCluster>>,
    pub kv: Option<Arc<KvCache>>,
    pub jwt: Option<JwtCache>,
    /// Service routes only: GoTrue refuses the service_role key, which has
    /// no `sub`, so it is checked locally instead.
    pub verifier: Option<JwtVerifier>,
    pub staff: Option<StaffService>,
    pub handles: Option<HandleService>,
    /// No placeholder when unset: predictable bytes would make the hashes
    /// linkable across deploys.
    pub referral_secret: Option<Vec<u8>>,
    pub click_limits: ClickLimits,
    pub stripe: StripeConfig,
    pub pod: PodConfig,
}

pub struct StripeConfig {
    pub secret_key: Option<String>,
    pub webhook_secret: Option<String>,
    pub success_url: String,
    pub cancel_url: String,
    pub api_base: String,
    pub http: reqwest::Client,
    pub clock: fn() -> i64,
}

impl Default for StripeConfig {
    fn default() -> Self {
        Self {
            secret_key: None,
            webhook_secret: None,
            success_url: "https://kbve.com/store/?topup=success".to_string(),
            cancel_url: "https://kbve.com/store/?topup=cancel".to_string(),
            api_base: "https://api.stripe.com".to_string(),
            http: upstream_client(UPSTREAM_CONNECT_TIMEOUT, UPSTREAM_TIMEOUT),
            clock: unix_now,
        }
    }
}

impl StripeConfig {
    pub fn from_env() -> Self {
        let defaults = Self::default();
        Self {
            secret_key: non_empty_env("STRIPE_SECRET_KEY"),
            webhook_secret: non_empty_env("STRIPE_WEBHOOK_SECRET"),
            success_url: std::env::var("STORE_TOPUP_SUCCESS_URL").unwrap_or(defaults.success_url),
            cancel_url: std::env::var("STORE_TOPUP_CANCEL_URL").unwrap_or(defaults.cancel_url),
            ..defaults
        }
    }
}

pub struct PodConfig {
    pub api_key: Option<String>,
    pub api_base: String,
    pub webhook_secret: Option<String>,
    pub http: reqwest::Client,
}

impl Default for PodConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            api_base: "https://api.printful.com".to_string(),
            webhook_secret: None,
            http: upstream_client(UPSTREAM_CONNECT_TIMEOUT, UPSTREAM_TIMEOUT),
        }
    }
}

impl PodConfig {
    pub fn from_env() -> Self {
        let defaults = Self::default();
        Self {
            api_key: non_empty_env("POD_API_KEY"),
            api_base: std::env::var("POD_API_BASE").unwrap_or(defaults.api_base),
            webhook_secret: non_empty_env("POD_WEBHOOK_SECRET"),
            ..defaults
        }
    }
}

pub fn non_empty_env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_calls_give_up_before_the_request_does() {
        assert!(UPSTREAM_CONNECT_TIMEOUT < UPSTREAM_TIMEOUT);
        assert!(UPSTREAM_TIMEOUT < crate::http::REQUEST_TIMEOUT);
    }

    #[tokio::test]
    async fn the_upstream_client_times_out_a_silent_provider() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((sock, _)) = listener.accept().await {
                held.push(sock);
            }
        });
        let client = upstream_client(Duration::from_millis(200), Duration::from_millis(300));
        let started = std::time::Instant::now();
        let err = client
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap_err();
        assert!(err.is_timeout(), "{err}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
