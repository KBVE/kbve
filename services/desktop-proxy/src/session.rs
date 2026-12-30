//! Opaque ids a viewer page's own requests carry as a path-bound cookie; the
//! token each stands for stays here and is checked again on every use.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::{
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use tracing::warn;

use crate::relay::error;
use crate::ticket::fresh_id;

const MAX_SESSIONS: usize = 4096;
const MAX_PER_USER: usize = 32;
/// A sibling subdomain can plant same-named cookies for `.kbve.com`; this many
/// are tried before the request is taken as carrying none.
const MAX_TRIED: usize = 8;

struct Session {
    user: String,
    token: String,
    expires: Instant,
}

pub struct Sessions {
    ttl: Duration,
    live: Mutex<HashMap<String, Session>>,
}

impl Sessions {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            live: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Past `MAX_PER_USER` a user's own oldest session goes.
    pub fn open(&self, user: &str, token: String, now: Instant) -> Option<String> {
        let id = fresh_id()?;
        let mut live = self.lock();
        live.retain(|_, s| s.expires > now);
        let own = || live.iter().filter(|(_, s)| s.user == user);
        if own().count() >= MAX_PER_USER
            && let Some(oldest) = own()
                .min_by_key(|(_, s)| s.expires)
                .map(|(id, _)| id.clone())
        {
            live.remove(&oldest);
        }
        if live.len() >= MAX_SESSIONS {
            return None;
        }
        let session = Session {
            user: user.to_string(),
            token,
            expires: now + self.ttl,
        };
        live.insert(id.clone(), session);
        Some(id)
    }

    pub fn token(&self, id: &str, now: Instant) -> Option<String> {
        self.lock()
            .get(id)
            .filter(|s| s.expires > now)
            .map(|s| s.token.clone())
    }

    /// Host-only, so no sibling subdomain is sent it.
    pub fn cookie(&self, name: &str, path: &str, id: &str) -> String {
        format!(
            "{name}={id}; Path={path}; HttpOnly; Secure; SameSite=Strict; Max-Age={}",
            self.ttl.as_secs()
        )
    }

    /// The live tokens the `name` cookies stand for, in the order sent.
    pub fn tokens(&self, headers: &HeaderMap, name: &str, now: Instant) -> Vec<String> {
        cookies(headers, name)
            .take(MAX_TRIED)
            .filter_map(|id| self.token(id, now))
            .collect()
    }
}

/// Every non-empty value of the cookie `name`; the `.kbve.com` session cookie
/// rides along from every sibling subdomain and is never read.
pub fn cookies<'a>(headers: &'a HeaderMap, name: &'a str) -> impl Iterator<Item = &'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .filter_map(move |(k, v)| (k == name && !v.is_empty()).then_some(v))
}

/// Whether another site's page sent this. Ours is the https origin of the Host
/// the gateway routed here. Neither header present passes: a browser always
/// names the Origin of a socket, so only a non-browser client lacks it. Our
/// `no-referrer` policy makes a browser send `Origin: null` on a same-origin
/// POST, so `null` passes when `Sec-Fetch-Site` says same-origin.
pub fn foreign(headers: &HeaderMap) -> bool {
    let site = headers.get("sec-fetch-site");
    let same_origin = site.is_some_and(|site| site == "same-origin");
    let other_origin = headers.get(header::ORIGIN).is_some_and(|origin| {
        if origin == "null" && same_origin {
            return false;
        }
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        !host.is_some_and(|host| {
            origin
                .as_bytes()
                .eq_ignore_ascii_case(format!("https://{host}").as_bytes())
        })
    });
    let other_site = site.is_some_and(|site| site == "same-site" || site == "cross-site");
    other_origin || other_site
}

pub struct Foreign;

impl IntoResponse for Foreign {
    fn into_response(self) -> Response {
        warn!("request from another site refused");
        error(StatusCode::FORBIDDEN, "Cross-origin request refused")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const TTL: Duration = Duration::from_secs(60);

    fn with_cookies(values: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in values {
            h.append(header::COOKIE, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn a_session_stands_for_its_token_until_it_expires() {
        let s = Sessions::new(TTL);
        let now = Instant::now();
        let id = s.open("u", "jwt".into(), now).unwrap();
        assert_ne!(id, "jwt");
        assert_eq!(id.len(), 43);
        assert_eq!(s.token(&id, now).as_deref(), Some("jwt"));
        assert_eq!(s.token(&id, now + TTL), None);
        assert_eq!(s.token("jwt", now), None);
        assert_ne!(s.open("u", "jwt".into(), now).unwrap(), id);
        s.open("u", "other".into(), now + TTL).unwrap();
        assert_eq!(s.lock().len(), 1);
    }

    #[test]
    fn a_flood_costs_only_the_flooder_their_own_oldest() {
        let s = Sessions::new(TTL);
        let now = Instant::now();
        let step = |n: usize| now + Duration::from_micros(n as u64);
        let open = |user: &str, at| s.open(user, user.into(), at);
        let other = open("other", now).unwrap();
        let ids: Vec<String> = (0..MAX_SESSIONS + 8)
            .map(|n| open("flood", step(n)).unwrap())
            .collect();
        assert_eq!(s.lock().len(), MAX_PER_USER + 1);
        let later = step(ids.len());
        let late = open("late", later).unwrap();
        assert_eq!(s.token(&other, later).as_deref(), Some("other"));
        assert_eq!(s.token(&late, later).as_deref(), Some("late"));
        let (gone, kept) = ids.split_at(ids.len() - MAX_PER_USER);
        assert!(gone.iter().all(|id| s.token(id, later).is_none()));
        assert!(kept.iter().all(|id| s.token(id, later).is_some()));
    }

    #[test]
    fn only_the_named_cookie_is_read() {
        let h = with_cookies(&["sb-access-token=s; dashboard_session=d; kasm_session=k"]);
        assert_eq!(cookies(&h, "kasm_session").collect::<Vec<_>>(), ["k"]);
        let h = with_cookies(&["sb-access-token=s; kasm_session="]);
        assert_eq!(cookies(&h, "kasm_session").count(), 0);
        let h = with_cookies(&["a=1", "kasm_session=k"]);
        assert_eq!(cookies(&h, "kasm_session").collect::<Vec<_>>(), ["k"]);
    }

    #[test]
    fn a_planted_cookie_does_not_shadow_the_real_one() {
        let s = Sessions::new(TTL);
        let now = Instant::now();
        let id = s.open("u", "jwt".into(), now).unwrap();
        let h = with_cookies(&[&format!("guac_session=junk; guac_session={id}")]);
        assert_eq!(s.tokens(&h, "guac_session", now), ["jwt"]);
        let h = with_cookies(&["guac_session=junk", &format!("guac_session={id}")]);
        assert_eq!(s.tokens(&h, "guac_session", now), ["jwt"]);

        let mut many = vec!["guac_session=junk"; MAX_TRIED - 1];
        let real = format!("guac_session={id}");
        many.push(&real);
        let h = with_cookies(&[&many.join("; ")]);
        assert_eq!(s.tokens(&h, "guac_session", now), ["jwt"]);
        many.insert(0, "guac_session=junk");
        let h = with_cookies(&[&many.join("; ")]);
        assert_eq!(s.tokens(&h, "guac_session", now), Vec::<String>::new());
    }

    #[test]
    fn only_our_own_https_origin_is_not_foreign() {
        for (origin, site, want) in [
            (None, None, false),
            (Some("https://kbve.com"), None, false),
            (Some("https://KBVE.com"), Some("same-origin"), false),
            (None, Some("same-origin"), false),
            (None, Some("none"), false),
            (Some("http://kbve.com"), None, true),
            (Some("https://meme.kbve.com"), None, true),
            (Some("https://kbve.com.evil.example"), None, true),
            (Some("https://kbve.com:8443"), None, true),
            (Some("null"), None, true),
            (Some("null"), Some("same-origin"), false),
            (Some("null"), Some("same-site"), true),
            (Some("null"), Some("cross-site"), true),
            (Some("null"), Some("none"), true),
            (Some(""), None, true),
            (None, Some("same-site"), true),
            (None, Some("cross-site"), true),
        ] {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_static("kbve.com"));
            if let Some(v) = origin {
                h.insert(header::ORIGIN, HeaderValue::from_static(v));
            }
            if let Some(v) = site {
                h.insert("sec-fetch-site", HeaderValue::from_static(v));
            }
            assert_eq!(foreign(&h), want, "{origin:?} {site:?}");
        }
        let mut h = HeaderMap::new();
        h.insert(header::ORIGIN, HeaderValue::from_static("https://kbve.com"));
        assert!(foreign(&h), "no host to be the origin of");
    }
}
