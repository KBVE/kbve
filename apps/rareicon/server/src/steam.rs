//! Who Steam says a Web API auth ticket belongs to, by `steam_webapi`.
//!
//! Not a feature of its own, because it links nothing `deploy` does not
//! already; `STEAM_WEB_API_KEY` unset is off.

use steam_webapi::{PARTNER, WebApi};

use crate::identity::{Identity, seed_of, steam_key};

mod inventory;

/// The string the client passed to `GetAuthTicketForWebApi`.
pub const IDENTITY: &str = "rareicon";

#[derive(Clone)]
pub struct Steam {
    api: WebApi,
}

impl Steam {
    pub fn from_env() -> Option<Self> {
        let key = trimmed("STEAM_WEB_API_KEY")?;
        let apps = apps(trimmed("STEAM_APP_IDS").as_deref().unwrap_or(""));
        if apps.is_empty() {
            bevy::log::warn!("STEAM_APP_IDS names no app: steam tickets are ignored");
            return None;
        }

        let steam = Self::new(key, apps.clone(), PARTNER.to_string())?;
        bevy::log::info!("the door verifies steam tickets for apps {apps:?}");
        Some(steam)
    }

    fn new(key: String, apps: Vec<u32>, base: String) -> Option<Self> {
        WebApi::new(key, IDENTITY.to_string(), apps, base)
            .map(|api| Self { api })
            .map_err(|unusable| bevy::log::warn!("steam tickets are ignored: {unusable:?}"))
            .ok()
    }

    /// `None` for anything Steam does not vouch for; the door falls through
    /// to the secret rather than refusing.
    pub async fn identify(&self, ticket: &str, app: u32) -> Option<Identity> {
        let steamid = self
            .api
            .authenticate(ticket, app)
            .await
            .map_err(|refusal| bevy::log::debug!("a steam ticket was refused: {refusal:?}"))
            .ok()?;

        let name = self
            .persona(steamid)
            .await
            .unwrap_or_else(|| fallback_name(steamid));
        Some(Identity::steam(steamid, name))
    }

    /// Only whose ticket it is: a lobby announced every thirty seconds has no
    /// use for the persona lookup [`Self::identify`] adds.
    pub async fn steamid(&self, ticket: &str, app: u32) -> Option<u64> {
        self.api
            .authenticate(ticket, app)
            .await
            .map_err(|refusal| bevy::log::debug!("a lobby's steam ticket was refused: {refusal:?}"))
            .ok()
    }

    async fn persona(&self, steamid: u64) -> Option<String> {
        self.api
            .persona(steamid)
            .await
            .map_err(|refusal| bevy::log::debug!("no steam persona for a player: {refusal:?}"))
            .ok()
            .flatten()
            .and_then(|raw| sanitized(&raw))
    }
}

fn trimmed(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// A bad entry is dropped, not fatal: one typo should not close Steam to the
/// apps beside it.
fn apps(raw: &str) -> Vec<u32> {
    raw.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| {
            entry
                .parse()
                .map_err(|_| bevy::log::warn!("STEAM_APP_IDS holds a bad app id: {entry:?}"))
                .ok()
        })
        .collect()
}

fn sanitized(raw: &str) -> Option<String> {
    crate::identity::cleaned(raw, crate::identity::NAME_CHARS)
}

fn fallback_name(steamid: u64) -> String {
    format!("steam-{:06x}", seed_of(&steam_key(steamid)) & 0xFF_FFFF)
}

#[cfg(test)]
pub(crate) fn unreachable(apps: Vec<u32>) -> Steam {
    // Port 9 on loopback refuses at once: a test that reaches Steam is a test
    // that has stopped asking the question it was written for.
    Steam::new(
        "0123456789ABCDEF".to_string(),
        apps,
        "http://127.0.0.1:9".to_string(),
    )
    .expect("a client")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_list_reads_past_a_typo() {
        assert_eq!(apps("2238370, nope ,480,"), vec![2_238_370, 480]);
        assert!(apps("").is_empty());
    }

    #[test]
    fn a_blank_persona_is_no_name() {
        assert_eq!(sanitized(" ga\u{0}be\n ").as_deref(), Some("gabe"));
        assert_eq!(sanitized(" \t\u{7}"), None);
        assert_eq!(
            sanitized("adm\u{202E}nim\u{200B}").as_deref(),
            Some("admnim")
        );
        assert!(fallback_name(76_561_197_960_287_930).starts_with("steam-"));
    }
}
