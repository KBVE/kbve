//! One-use, path-bound tickets a browser trades its bearer for, so the token
//! need not ride in a URL or a cookie.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Body,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::{Value, json};

use crate::app::AppState;
use crate::auth::{Denied, bearer};
use crate::policy::{Need, Route};
use crate::relay::error;

pub const TTL: Duration = Duration::from_secs(30);
const MAX_LIVE: usize = 4096;
const MAX_PER_USER: usize = 32;

struct Ticket {
    user: String,
    token: String,
    path: String,
    need: Need,
    expires: Instant,
}

#[derive(Default)]
pub struct Tickets {
    live: Mutex<HashMap<String, Ticket>>,
}

pub fn fresh_id() -> Option<String> {
    let mut buf = [0u8; 32];
    rustls::crypto::aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut buf)
        .ok()?;
    Some(B64.encode(buf))
}

impl Tickets {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Ticket>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Past `MAX_PER_USER` a user's own oldest ticket goes, so nobody can use up
    /// `MAX_LIVE` alone.
    pub fn mint(
        &self,
        user: &str,
        token: String,
        path: String,
        need: Need,
        now: Instant,
    ) -> Option<String> {
        let id = fresh_id()?;
        let mut live = self.lock();
        live.retain(|_, t| t.expires > now);
        let own = || live.iter().filter(|(_, t)| t.user == user);
        if own().count() >= MAX_PER_USER
            && let Some(oldest) = own()
                .min_by_key(|(_, t)| t.expires)
                .map(|(id, _)| id.clone())
        {
            live.remove(&oldest);
        }
        if live.len() >= MAX_LIVE {
            return None;
        }
        let expires = now + TTL;
        live.insert(
            id.clone(),
            Ticket {
                user: user.to_string(),
                token,
                path,
                need,
                expires,
            },
        );
        Some(id)
    }

    /// The token it stands for; any attempt spends it, so a leaked one cannot be probed.
    pub fn consume(&self, id: &str, path: &str, need: Need, now: Instant) -> Option<String> {
        let mut live = self.lock();
        let t = live.remove(id);
        live.retain(|_, t| t.expires > now);
        let t = t?;
        (t.expires > now && t.need == need && t.path == path).then_some(t.token)
    }
}

pub async fn mint(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let Some(token) = bearer(&parts.headers) else {
        return Denied::Missing.into_response();
    };
    let Ok(bytes) = axum::body::to_bytes(body, 1024).await else {
        return error(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let path = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| Some(v.get("path")?.as_str()?.to_string()));
    let Some(path) = path else {
        return error(StatusCode::BAD_REQUEST, "Missing `path` field");
    };
    let Some(route) = Route::ticketed(&path) else {
        return error(StatusCode::BAD_REQUEST, "No ticket is issued for this path");
    };
    let user = match state.gate.user(token, route).await {
        Ok(c) => c.user,
        Err(d) => return d.into_response(),
    };
    match state
        .tickets
        .mint(&user, token.to_string(), path, route.need(), Instant::now())
    {
        Some(ticket) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"ticket": ticket, "expires_in": TTL.as_secs()})),
        )
            .into_response(),
        None => error(StatusCode::SERVICE_UNAVAILABLE, "Too many live tickets"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VNC: &str = "/dashboard/vm/vnc/windows-builder";

    #[test]
    fn a_ticket_is_spent_on_first_use() {
        let t = Tickets::default();
        let now = Instant::now();
        let id = t
            .mint("u", "u".into(), VNC.into(), Need::View, now)
            .unwrap();
        assert_eq!(t.consume(&id, VNC, Need::View, now).as_deref(), Some("u"));
        assert_eq!(t.consume(&id, VNC, Need::View, now), None);
    }

    #[test]
    fn a_ticket_holds_only_for_its_path() {
        let t = Tickets::default();
        let now = Instant::now();
        let kasm = "/dashboard/kasm/proxy";
        let id = t
            .mint("u", "u".into(), kasm.into(), Need::View, now)
            .unwrap();
        assert_eq!(
            t.consume(&id, "/dashboard/kasm/proxy/vnc.html", Need::View, now),
            None
        );
        let id = t
            .mint("u", "u".into(), VNC.into(), Need::View, now)
            .unwrap();
        assert_eq!(
            t.consume(&id, "/dashboard/vm/vnc/other", Need::View, now),
            None
        );
        assert_eq!(t.consume(&id, VNC, Need::View, now), None);
        let id = t
            .mint("u", "u".into(), kasm.into(), Need::View, now)
            .unwrap();
        assert_eq!(
            t.consume(&id, "/dashboard/kasm/proxyx", Need::View, now),
            None
        );
    }

    #[test]
    fn a_ticket_expires() {
        let t = Tickets::default();
        let now = Instant::now();
        let id = t
            .mint("u", "u".into(), VNC.into(), Need::View, now)
            .unwrap();
        assert_eq!(t.consume(&id, VNC, Need::View, now + TTL), None);
        let id = t
            .mint("u", "u".into(), VNC.into(), Need::View, now)
            .unwrap();
        let later = now + TTL + Duration::from_secs(1);
        t.mint("v", "v".into(), VNC.into(), Need::View, later)
            .unwrap();
        assert_eq!(t.lock().len(), 1);
        assert_eq!(t.consume(&id, VNC, Need::View, now), None);
    }

    #[test]
    fn a_use_sweeps_out_the_expired() {
        let t = Tickets::default();
        let now = Instant::now();
        for _ in 0..3 {
            t.mint("u", "u".into(), VNC.into(), Need::View, now)
                .unwrap();
        }
        let later = now + TTL;
        assert_eq!(t.consume("nope", VNC, Need::View, later), None);
        assert!(t.lock().is_empty());
    }

    #[test]
    fn a_flood_costs_only_the_flooder_their_own_oldest() {
        let t = Tickets::default();
        let now = Instant::now();
        let mint = |user: &str, at| t.mint(user, user.into(), VNC.into(), Need::View, at);
        let other = mint("other", now).unwrap();
        let step = |n: usize| now + Duration::from_micros(n as u64);
        let ids: Vec<String> = (0..MAX_LIVE + 8)
            .map(|n| mint("flood", step(n)).unwrap())
            .collect();
        assert_eq!(t.lock().len(), MAX_PER_USER + 1);
        let later = step(ids.len());
        let late = mint("late", later).unwrap();
        let (gone, kept) = ids.split_at(ids.len() - MAX_PER_USER);
        for id in gone {
            assert_eq!(t.consume(id, VNC, Need::View, later), None);
        }
        for (id, user) in kept
            .iter()
            .map(|id| (id, "flood"))
            .chain([(&other, "other"), (&late, "late")])
        {
            let got = t.consume(id, VNC, Need::View, later);
            assert_eq!(got.as_deref(), Some(user));
        }
    }

    #[test]
    fn a_view_ticket_does_not_manage() {
        let t = Tickets::default();
        let now = Instant::now();
        let guac = "/dashboard/guac/proxy";
        let id = t
            .mint("u", "u".into(), guac.into(), Need::View, now)
            .unwrap();
        assert_eq!(t.consume(&id, guac, Need::Manage, now), None);
        let id = t
            .mint("u", "u".into(), guac.into(), Need::Manage, now)
            .unwrap();
        assert_eq!(
            t.consume(&id, guac, Need::Manage, now).as_deref(),
            Some("u")
        );
    }

    #[test]
    fn ids_are_random_and_url_safe() {
        let (a, b) = (fresh_id().unwrap(), fresh_id().unwrap());
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        );
    }
}
