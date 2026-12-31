use std::sync::Arc;
use std::time::Duration;

use jedi::jwt_cache::JwtCache;
use jedi::state::kv::KvCache;

use crate::upstream::{ForumApi, ProfileService, WalletApi};

/// A caller is staring at a terminal while these run, so a hung upstream
/// shows the offline screen well before they give up on the board.
pub const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
pub const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(8);

pub fn upstream_client(connect: Duration, total: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(connect)
        .timeout(total)
        .build()
        .expect("reqwest client with static config")
}

/// Every upstream is optional: one that failed to configure turns its screen
/// into the offline notice, or its route into a 503, rather than stopping the
/// board.
#[derive(Default)]
pub struct AppState {
    pub forum: Option<ForumApi>,
    pub wallet: Option<WalletApi>,
    pub profiles: Option<ProfileService>,
    pub kv: Option<Arc<KvCache>>,
    /// Verifies the website caller redeeming a claim code, through GoTrue.
    pub jwt: Option<JwtCache>,
    pub listeners: crate::bbs::Listeners,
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
}
