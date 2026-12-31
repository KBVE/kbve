use std::sync::Arc;

use jedi::state::kv::KvCache;

use crate::auth::{JwtCache, JwtVerifier};
use crate::forum::ForumService;
use crate::members::MemberService;

/// Every upstream is optional: one that failed to configure turns its routes
/// into 503s, or leaves its slice of a page out, rather than stopping the
/// service.
#[derive(Default)]
pub struct AppState {
    pub forum: Option<ForumService>,
    pub members: Option<MemberService>,
    /// Read-through for the JSON lists; without it they go straight to
    /// PostgREST.
    pub kv: Option<Arc<KvCache>>,
    pub jwt: Option<JwtCache>,
    /// Where our other sites list the threads their articles ask for.
    pub feeds: Option<crate::publish::Feeds>,
    /// Service routes only: GoTrue refuses the service_role key, which has
    /// no `sub`, so it is checked locally instead.
    pub verifier: Option<JwtVerifier>,
    pub limits: crate::limits::WriteLimits,
}
