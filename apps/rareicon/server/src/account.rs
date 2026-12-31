//! Who Supabase says a bearer token belongs to.
//!
//! Behind the `supabase` feature: the verifier links jedi, and through it
//! reqwest and jsonwebtoken, which a laptop build of a single-player-adjacent
//! server has no use for. Without the feature every token is refused and the
//! door falls back to the guest path, which is what it did before there was
//! anybody to sign in.

use crate::identity::Identity;
#[cfg(feature = "supabase")]
use crate::identity::{PLAYER_KEY_BYTES, PlayerKey};

/// What GoTrue stamps on a session token. Anything else in the claims is the
/// database's business, not the door's.
#[cfg(feature = "supabase")]
#[derive(serde::Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    email: Option<String>,
    /// The canonical handle this stack carries for a user; the rest of the
    /// fleet (kbve-gate, chat) reads the same claim.
    #[serde(default)]
    kbve_username: Option<String>,
}

/// Every Supabase session token is issued to this audience; a service-role key
/// is not, which is the point of checking it.
#[cfg(feature = "supabase")]
const AUDIENCE: &str = "authenticated";

/// How often the JWKS is re-fetched. GoTrue rotation is rare and a missed key
/// is refreshed on the token that names it anyway.
#[cfg(feature = "supabase")]
const REFRESH: std::time::Duration = std::time::Duration::from_secs(300);

#[derive(Clone)]
pub struct Accounts {
    #[cfg(feature = "supabase")]
    verifier: jedi::jwks::JwtVerifier,
}

impl Accounts {
    /// `None` when the project is not configured, which is every laptop: the
    /// door then admits guests only rather than refusing everybody.
    pub fn from_env() -> Option<Self> {
        #[cfg(not(feature = "supabase"))]
        {
            if std::env::var("SUPABASE_URL").is_ok() {
                bevy::log::warn!(
                    "SUPABASE_URL is set but this build has no `supabase` feature: every sign-in is a guest"
                );
            }
            None
        }

        #[cfg(feature = "supabase")]
        {
            let jwks_uri = jwks_uri()?;
            let secret = hs256_secret();
            let issuer = trimmed("SUPABASE_JWT_ISSUER");

            bevy::log::info!("the door verifies sign-ins against {jwks_uri}");
            Some(Self {
                verifier: jedi::jwks::JwtVerifier::new(
                    jwks_uri,
                    secret.as_deref().map(str::as_bytes),
                    issuer,
                    Some(AUDIENCE.to_string()),
                ),
            })
        }
    }

    /// Fetch the keys once and keep them fresh. Called on the door's runtime,
    /// because `start` spawns its own loop onto whatever is running.
    #[cfg_attr(
        not(feature = "supabase"),
        expect(clippy::unused_async, reason = "one signature for both builds")
    )]
    pub async fn start(&self) {
        #[cfg(feature = "supabase")]
        self.verifier.start(REFRESH).await;
    }

    /// `None` for anything that does not verify: an expired token, a forged
    /// one, a service-role key. The caller admits a guest instead of refusing,
    /// so a player whose session lapsed mid-page still gets to play.
    #[cfg_attr(
        not(feature = "supabase"),
        expect(
            unused_variables,
            clippy::unused_async,
            reason = "one signature for both builds"
        )
    )]
    pub async fn identify(&self, token: &str) -> Option<Identity> {
        #[cfg(not(feature = "supabase"))]
        return None;

        #[cfg(feature = "supabase")]
        {
            let claims: Claims = self
                .verifier
                .verify_refreshed(token)
                .await
                .map_err(|error| bevy::log::debug!("a sign-in was refused: {error}"))
                .ok()?;

            let id = uuid_bytes(&claims.sub)?;
            Some(Identity::account(id, name_of(&claims, &id)))
        }
    }
}

#[cfg(feature = "supabase")]
fn trimmed(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The endpoint is derivable from the project URL, so a deployment that has
/// one need not carry both.
#[cfg(feature = "supabase")]
fn jwks_uri() -> Option<String> {
    trimmed("SUPABASE_JWKS_URI").or_else(|| {
        let url = trimmed("SUPABASE_URL")?;
        Some(format!(
            "{}/auth/v1/.well-known/jwks.json",
            url.trim_end_matches('/')
        ))
    })
}

/// The legacy symmetric secret, still what this project signs with. Both names
/// because the rest of the fleet answers to both.
#[cfg(feature = "supabase")]
fn hs256_secret() -> Option<String> {
    trimmed("SUPABASE_JWT_SECRET").or_else(|| trimmed("JWT_SECRET"))
}

/// A UUID as its sixteen bytes, hyphens ignored. `None` for anything that is
/// not one: the key slot is fixed-width and a `sub` that does not fit it is a
/// token this door did not expect.
#[cfg(feature = "supabase")]
fn uuid_bytes(sub: &str) -> Option<PlayerKey> {
    let mut key = [0u8; PLAYER_KEY_BYTES];
    let mut digits = sub.bytes().filter(|byte| *byte != b'-');

    for slot in &mut key {
        let high = digits.next().and_then(hex)?;
        let low = digits.next().and_then(hex)?;
        *slot = (high << 4) | low;
    }

    digits.next().is_none().then_some(key)
}

#[cfg(feature = "supabase")]
fn hex(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

/// The handle first, then the part of the email in front of the `@`, then the
/// account itself. A name is shown to other players, so the fallback never
/// leaks a whole address.
#[cfg(feature = "supabase")]
fn name_of(claims: &Claims, id: &PlayerKey) -> String {
    claims
        .kbve_username
        .as_deref()
        .and_then(|name| crate::identity::cleaned(name, crate::identity::NAME_CHARS))
        .or_else(|| {
            let local = claims.email.as_deref()?.split('@').next()?;
            crate::identity::cleaned(local, crate::identity::NAME_CHARS)
        })
        .unwrap_or_else(|| format!("player-{:06x}", crate::identity::seed_of(id) & 0xFF_FFFF))
}

#[cfg(all(test, feature = "supabase"))]
mod tests {
    use super::*;

    #[test]
    fn a_uuid_is_its_bytes_either_way_it_is_written() {
        let hyphenated = uuid_bytes("0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d");

        assert_eq!(hyphenated, uuid_bytes("0a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d"));
        assert_eq!(hyphenated.map(|key| key[0]), Some(0x0a));
    }

    #[test]
    fn a_sub_that_is_not_a_uuid_is_nobody() {
        assert_eq!(uuid_bytes(""), None);
        assert_eq!(uuid_bytes("0a1b2c3d4e5f6a7b8c9d0e1f2a3b4c"), None);
        assert_eq!(uuid_bytes("0a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d00"), None);
        assert_eq!(uuid_bytes("zzzzzzzz-4e5f-6a7b-8c9d-0e1f2a3b4c5d"), None);
    }

    fn claims(username: Option<&str>, email: Option<&str>) -> Claims {
        Claims {
            sub: String::new(),
            email: email.map(str::to_string),
            kbve_username: username.map(str::to_string),
        }
    }

    #[test]
    fn a_handle_is_the_name_when_there_is_one() {
        assert_eq!(
            name_of(&claims(Some("sabin"), Some("cyan@kbve.com")), &[0; 16]),
            "sabin"
        );
    }

    #[test]
    fn an_address_is_never_shown_whole() {
        let name = name_of(&claims(None, Some("cyan@kbve.com")), &[0; 16]);

        assert_eq!(name, "cyan");
        assert!(!name.contains('@'));
    }

    #[test]
    fn an_account_with_nothing_to_go_on_is_still_named() {
        assert!(name_of(&claims(Some("  "), None), &[7; 16]).starts_with("player-"));
    }
}
