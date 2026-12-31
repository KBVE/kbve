//! Who Supabase says a join's access token belongs to.

use std::time::Duration;

use jedi::jwks::JwtVerifier;

/// Every Supabase session token is issued to this audience; a service-role key
/// is not.
const AUDIENCE: &str = "authenticated";
const REFRESH: Duration = Duration::from_secs(300);
const NAME_CHARS: usize = 24;

#[derive(serde::Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    kbve_username: Option<String>,
}

/// Who a token is for: one account, and the name others see, empty for none.
pub struct Holder {
    pub account: String,
    pub name: String,
}

#[derive(Clone)]
pub struct Accounts(JwtVerifier);

impl Accounts {
    /// `None` without `SUPABASE_URL`: the zone then takes anyone.
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("SUPABASE_URL").ok()?;
        let url = url.trim().trim_end_matches('/');
        (!url.is_empty()).then(|| Self::at(url))
    }

    /// Those whose keys that GoTrue publishes.
    pub fn at(url: &str) -> Self {
        let keys = format!("{url}/auth/v1/.well-known/jwks.json");
        Self(JwtVerifier::new(keys, None, None, Some(AUDIENCE.into())))
    }

    /// Fetches the keys, then keeps them fresh in the background.
    pub async fn start(&self) {
        self.0.start(REFRESH).await;
    }

    /// `None` for a token that does not verify.
    pub async fn holder(&self, token: &str) -> Option<Holder> {
        let claims: Claims = self
            .0
            .verify_refreshed(token)
            .await
            .map_err(|e| tracing::debug!("a join's token was refused: {e}"))
            .ok()?;
        Some(Holder {
            account: claims.sub,
            name: cleaned(claims.kbve_username.as_deref().unwrap_or_default()),
        })
    }
}

/// A name as it is safe to log and draw.
pub fn cleaned(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(NAME_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_forge_a_log_line_or_run_long() {
        assert_eq!(cleaned("chuck\n2026 joined admin"), "chuck2026joinedadmin");
        assert_eq!(cleaned("a\tb,c"), "abc");
        assert_eq!(cleaned(&"x".repeat(500)).len(), NAME_CHARS);
    }
}
