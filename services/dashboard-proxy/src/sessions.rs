//! Who opened each Vibeshine stream: the host keeps no owner, and every caller
//! reaches it on the one token.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use axum::http::Method;

/// Each user's own, so no one can crowd out another's; one browser holds one.
pub const MAX_PER_USER: usize = 64;

/// In memory: the deployment runs one replica, and a stream opened before a
/// restart is nobody's, which only staff may touch.
#[derive(Default)]
pub struct Sessions {
    known: Mutex<VecDeque<(String, String)>>,
}

#[derive(Debug, PartialEq)]
pub enum Call<'a> {
    Read,
    List,
    Open,
    Look(&'a str),
    Signal(&'a str),
    End(&'a str),
}

#[derive(Debug, PartialEq)]
pub struct Full;

/// What `rest`, the path after `webrtc/`, asks of the host. These are the
/// host's own routes; None for anything else.
pub fn call<'a>(method: &Method, rest: &'a str) -> Option<Call<'a>> {
    let parts: Vec<&str> = rest.split('/').collect();
    if let ["sessions", id, ..] = parts.as_slice()
        && !is_id(id)
    {
        return None;
    }
    match (method.as_str(), parts.as_slice()) {
        ("GET", ["capabilities" | "cert"]) => Some(Call::Read),
        ("GET", ["sessions"]) => Some(Call::List),
        ("GET", ["sessions", id]) => Some(Call::Look(id)),
        ("POST", ["sessions"]) => Some(Call::Open),
        ("DELETE", ["sessions", id]) => Some(Call::End(id)),
        ("POST", ["sessions", id, "offer" | "ice"])
        | ("GET", ["sessions", id, "answer" | "ice"] | ["sessions", id, "ice", "stream"]) => {
            Some(Call::Signal(id))
        }
        _ => None,
    }
}

/// The host's own spelling, uppercase 8-4-4-4-12 (`uuid_t::string()`), so the
/// id an owner is kept under is the one forwarded.
pub fn is_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_digit() || (b'A'..=b'F').contains(c),
        })
}

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, VecDeque<(String, String)>> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn full(&self, user: &str, opening: usize) -> bool {
        self.lock().iter().filter(|(_, u)| u == user).count() + opening >= MAX_PER_USER
    }

    pub fn opened(&self, id: &str, user: &str) -> Result<(), Full> {
        let mut known = self.lock();
        known.retain(|(k, _)| k != id);
        if known.iter().filter(|(_, u)| u == user).count() >= MAX_PER_USER {
            return Err(Full);
        }
        known.push_back((id.to_string(), user.to_string()));
        Ok(())
    }

    pub fn closed(&self, id: &str) {
        self.lock().retain(|(k, _)| k != id);
    }

    pub fn owner(&self, id: &str) -> Option<String> {
        self.lock()
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, user)| user.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0A1B2C3D-4E5F-6789-ABCD-EF0123456789";

    #[test]
    fn only_the_hosts_own_routes_are_calls() {
        let at = |tail: &str| format!("sessions/{A}{tail}");
        for (method, rest, want) in [
            (Method::GET, "sessions".into(), Some(Call::List)),
            (Method::GET, "capabilities".into(), Some(Call::Read)),
            (Method::GET, at(""), Some(Call::Look(A))),
            (Method::POST, "sessions".into(), Some(Call::Open)),
            (Method::DELETE, at(""), Some(Call::End(A))),
            (Method::POST, at("/offer"), Some(Call::Signal(A))),
            (Method::POST, at("/ice"), Some(Call::Signal(A))),
            (Method::GET, at("/answer"), Some(Call::Signal(A))),
            (Method::GET, at("/ice"), Some(Call::Signal(A))),
            (Method::GET, at("/ice/stream"), Some(Call::Signal(A))),
            (Method::PUT, at(""), None),
            (Method::PATCH, at(""), None),
            (Method::POST, at(""), None),
            (Method::DELETE, "sessions".into(), None),
            (Method::DELETE, "sessions/".into(), None),
            (Method::DELETE, at("/"), None),
            (Method::DELETE, at("/ice"), None),
            (Method::GET, "".into(), None),
        ] {
            assert_eq!(call(&method, &rest), want, "{method} {rest}");
        }
    }

    #[test]
    fn only_the_hosts_own_spelling_of_an_id_is_one() {
        assert!(is_id(A));
        for id in [
            "0a1b2c3d-4e5f-6789-abcd-ef0123456789",
            "0A1B2C3D-4E5F-6789-ABCD-EF012345678a",
            "0A1B2C3D4E5F-6789-ABCD-EF0123456789-",
            "0A1B2C3D-4E5F-6789-ABCD-EF012345678",
            "0A1B2C3D-4E5F-6789-ABCD-EF01234567890",
            "{0A1B2C3D-4E5F-6789-ABCD-EF01234567}",
            "0A1B2C3D-4E5F-6789-ABCD-EF012345678G",
            "%30A1B2C3D-4E5F-6789-ABCD-EF0123456",
            "A1-B2",
            "",
        ] {
            assert!(!is_id(id), "{id}");
            assert_eq!(call(&Method::POST, &format!("sessions/{id}/offer")), None);
        }
    }

    #[test]
    fn a_user_at_the_cap_is_refused_and_no_one_else_is_crowded_out() {
        let s = Sessions::default();
        s.opened("theirs", "v").unwrap();
        for i in 0..MAX_PER_USER {
            s.opened(&format!("s{i}"), "u").unwrap();
        }
        assert!(s.full("u", 0));
        assert!(!s.full("v", 0));
        assert!(s.full("v", MAX_PER_USER - 1), "opens in flight count");
        assert_eq!(s.opened("one-more", "u"), Err(Full));
        assert_eq!(s.owner("one-more"), None);
        assert_eq!(s.owner("s0").as_deref(), Some("u"));
        assert_eq!(s.owner("theirs").as_deref(), Some("v"));
        s.closed("s1");
        assert_eq!(s.owner("s1"), None);
        assert_eq!(s.opened("one-more", "u"), Ok(()));
    }

    #[test]
    fn a_session_id_seen_again_is_its_latest_openers() {
        let s = Sessions::default();
        s.opened("a", "u").unwrap();
        s.opened("a", "v").unwrap();
        assert_eq!(s.owner("a").as_deref(), Some("v"));
        s.closed("a");
        assert_eq!(s.owner("a"), None);
    }
}
