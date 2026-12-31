use std::sync::Arc;

use kbve::lot::proxy::LotClient;

use crate::auth::JwtCache;
use crate::players::McService;

/// An upstream that failed to configure turns its routes into 503s rather
/// than stopping the service.
pub struct AppState {
    pub jwt: Option<JwtCache>,
    pub lots: Option<LotClient>,
    pub players: Arc<McService>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            jwt: None,
            lots: None,
            players: Arc::new(McService::new(Vec::new(), None)),
        }
    }
}
