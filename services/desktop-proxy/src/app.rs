use std::sync::Arc;
use std::time::Instant;

use axum::{
    Router,
    http::{HeaderMap, HeaderValue, Uri, header},
    routing::{any, get, post, put},
};

use crate::auth::{Denied, Gate, Pass, bearer};
use crate::guac::{self, Guac};
use crate::hub::Hub;
use crate::kasm::{self, Kasm};
use crate::kube::Kube;
use crate::policy::{Route, query_param};
use crate::session::{Foreign, Sessions, foreign};
use crate::ticket::{self, Tickets};
use crate::vnc;

pub struct AppState {
    pub gate: Gate,
    pub tickets: Tickets,
    pub kube: Option<Kube>,
    pub machines: Arc<jedi::machine_access::SharedInventory>,
    pub kasm: Kasm,
    pub guac: Guac,
    pub hub: Arc<Hub>,
}

impl AppState {
    /// For the routes a browser opens. A ticket is spent even when refused, and
    /// its token is checked again, so a right lost since the mint is lost here.
    pub async fn check(
        &self,
        headers: &HeaderMap,
        uri: &Uri,
        route: Route,
    ) -> Result<Pass, Denied> {
        let ticket = query_param(uri.query(), "ticket").filter(|_| bearer(headers).is_none());
        let Some(id) = ticket else {
            return self.gate.check(headers, route).await;
        };
        let token = self
            .tickets
            .consume(&id, uri.path(), route.need(), Instant::now())
            .ok_or(Denied::Ticket)?;
        let crate::auth::Caller { user, staff } = self.gate.user(&token, route).await?;
        Ok(Pass { token, user, staff })
    }

    /// A request with no credential of its own is lent the bearer of the first
    /// of its `name` cookies whose token may still use `route`, unless another
    /// site's page sent it.
    pub async fn lend(
        &self,
        sessions: &Sessions,
        headers: &mut HeaderMap,
        query: Option<&str>,
        name: &str,
        route: Route,
    ) -> Result<(), Foreign> {
        let own = ["ticket", "access_token"];
        if bearer(headers).is_some() || own.iter().any(|k| query_param(query, k).is_some()) {
            return Ok(());
        }
        let tokens = sessions.tokens(headers, name, Instant::now());
        let Some(first) = tokens.first() else {
            return Ok(());
        };
        if foreign(headers) {
            return Err(Foreign);
        }
        let mut lent = first;
        for t in &tokens {
            if self.gate.user(t, route).await.is_ok() {
                lent = t;
                break;
            }
        }
        if let Ok(v) = HeaderValue::from_str(&format!("Bearer {lent}")) {
            headers.insert(header::AUTHORIZATION, v);
        }
        Ok(())
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/dashboard/tickets", post(ticket::mint))
        .route("/dashboard/kasm/launch", get(kasm::launch))
        .route("/dashboard/kasm/launch-url/{name}", post(kasm::launch_url))
        .route("/dashboard/kasm/scale/{name}", put(kasm::scale))
        .route("/dashboard/kasm/workspaces", get(kasm::workspaces))
        .route("/dashboard/kasm/proxy", any(kasm::proxy))
        .route("/dashboard/kasm/proxy/", any(kasm::proxy))
        .route("/dashboard/kasm/proxy/{*rest}", any(kasm::proxy))
        .route("/dashboard/vm/vnc/{name}", get(vnc::vnc))
        .route("/dashboard/vm/vnc-info/{name}", get(vnc::info))
        .route("/dashboard/vm/vnc-control/{name}", post(vnc::control))
        .route("/dashboard/vm/vnc-sessions", get(vnc::sessions))
        .route(
            "/dashboard/guac/proxy/guacamole/websocket-tunnel",
            get(guac::tunnel),
        )
        .route("/dashboard/guac/proxy", any(guac::proxy))
        .route("/dashboard/guac/proxy/", any(guac::proxy))
        .route("/dashboard/guac/proxy/{*rest}", any(guac::proxy))
        .with_state(state)
}

/// The raw, still-encoded path after `prefix`, read from the URI rather than
/// a decoded capture so the path check sees exactly what is forwarded.
pub fn rest_after<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    match path.strip_prefix(prefix)? {
        "" => Some(""),
        t => t.strip_prefix('/'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_after_reads_the_raw_tail() {
        let p = "/dashboard/kasm/proxy";
        assert_eq!(rest_after("/dashboard/kasm/proxy", p), Some(""));
        assert_eq!(rest_after("/dashboard/kasm/proxy/", p), Some(""));
        assert_eq!(
            rest_after("/dashboard/kasm/proxy/a/b.js", p),
            Some("a/b.js")
        );
        assert_eq!(
            rest_after("/dashboard/kasm/proxy/%2e%2e", p),
            Some("%2e%2e")
        );
        assert_eq!(rest_after("/dashboard/kasm/proxyx", p), None);
    }
}
