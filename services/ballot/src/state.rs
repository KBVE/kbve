use std::time::Duration;

use jedi::jwt_cache::JwtCache;

use crate::captcha::Captcha;
use crate::discord::Discord;
use crate::limit::{Dedup, IpLimit};
use crate::vote::Ballot;

/// A missing upstream turns the vote route into a 503 rather than stopping
/// the service, and never into a vote that skipped a check.
pub struct AppState {
    pub jwt: Option<JwtCache>,
    pub captcha: Option<Captcha>,
    pub ballot: Option<Ballot>,
    pub discord: Option<Discord>,
    pub limit: IpLimit,
    /// Per account and per address, for reads that poll: the server picker
    /// and its bot check.
    pub reads: IpLimit,
    pub events: Dedup,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            jwt: None,
            captcha: None,
            ballot: None,
            discord: None,
            // A voter's own cap is 50 a day; an address well past that is
            // many accounts, or one retrying a refused captcha in a loop.
            limit: IpLimit::new(30, Duration::from_secs(600)),
            // A bot-add popup polled every 2s for two minutes is 60; a few
            // of those and some refreshes stay well under this.
            reads: IpLimit::new(300, Duration::from_secs(600)),
            events: Dedup::new(Duration::from_secs(3600)),
        }
    }
}
