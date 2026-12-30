use kbve::entity::client::vault::VaultClient;
use tracing::{info, warn};

use crate::discord::access::HOME_GUILD_ID;

/// Environment variable names checked (in order) for a GitHub token.
const ENV_KEYS: &[&str] = &["GITHUB_TOKEN", "GITHUB_TOKEN_API", "GITHUB_TOKEN_PAT"];

/// What a call does on GitHub, not which Discord tier let it through: a
/// Read-tier command like `/gh claim` still assigns. Without a guild there is
/// no one to answer for a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubAction {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    Env,
    GuildVault,
}

/// The env token is the home server's, so another server acts with the token
/// it stored itself or not at all. That holds for reads too: with
/// `GITHUB_ALLOWED_REPOS` unset the policy is open, so a lent token would read
/// whatever it can see, private repos included. No per-user GitHub token is
/// stored (a link carries only the login), so the invoker cannot be acted as.
pub fn token_sources(guild_id: Option<u64>, action: GitHubAction) -> &'static [TokenSource] {
    match (guild_id, action) {
        (Some(HOME_GUILD_ID), _) => &[TokenSource::Env, TokenSource::GuildVault],
        (Some(_), _) => &[TokenSource::GuildVault],
        (None, GitHubAction::Read) => &[TokenSource::Env],
        (None, GitHubAction::Write) => &[],
    }
}

fn env_token() -> Option<String> {
    ENV_KEYS.iter().find_map(|key| {
        std::env::var(key)
            .ok()
            .filter(|v| !v.is_empty())
            .inspect(|_| {
                info!(source = key, "Using GitHub token from env var");
            })
    })
}

async fn vault_token(guild_id: Option<u64>) -> Option<String> {
    let Some(gid) = guild_id else {
        warn!("No guild_id provided for GitHub token vault lookup");
        return None;
    };
    let Some(vault) = VaultClient::from_env() else {
        warn!("Supabase vault not configured for GitHub token lookup");
        return None;
    };
    let tag = format!("github_pat:{gid}");
    info!(guild_id = gid, tag = %tag, "Fetching GitHub token from Supabase Vault");
    match vault.get_secret_by_tag(&tag).await {
        Ok(token) => {
            info!(guild_id = gid, "GitHub token retrieved from Supabase Vault");
            Some(token)
        }
        Err(e) => {
            warn!(error = %e, guild_id = gid, "Failed to fetch GitHub token from vault");
            None
        }
    }
}

/// Resolve a GitHub personal-access token from the sources
/// [`token_sources`] allows, in order: env vars (`GITHUB_TOKEN`,
/// `GITHUB_TOKEN_API`, `GITHUB_TOKEN_PAT`, first non-empty wins), then the
/// Supabase Vault secret tagged `github_pat:<guild_id>`.
pub async fn resolve_github_token(guild_id: Option<u64>, action: GitHubAction) -> Option<String> {
    for source in token_sources(guild_id, action) {
        let token = match source {
            TokenSource::Env => env_token(),
            TokenSource::GuildVault => vault_token(guild_id).await,
        };
        if token.is_some() {
            return token;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    const OTHER_GUILD: u64 = 1;

    #[test]
    fn another_server_never_borrows_the_env_token() {
        for action in [GitHubAction::Read, GitHubAction::Write] {
            assert_eq!(
                token_sources(Some(OTHER_GUILD), action),
                &[TokenSource::GuildVault]
            );
        }
    }

    #[test]
    fn home_server_uses_the_env_token_first() {
        for action in [GitHubAction::Read, GitHubAction::Write] {
            assert_eq!(
                token_sources(Some(HOME_GUILD_ID), action),
                &[TokenSource::Env, TokenSource::GuildVault]
            );
        }
    }

    #[test]
    fn no_guild_reads_with_env_and_never_writes() {
        assert_eq!(token_sources(None, GitHubAction::Read), &[TokenSource::Env]);
        assert!(token_sources(None, GitHubAction::Write).is_empty());
    }

    #[test]
    #[serial]
    fn claim_from_another_server_ignores_the_env_token() {
        unsafe {
            std::env::set_var("GITHUB_TOKEN", "tok-env");
            std::env::remove_var("SUPABASE_URL");
            std::env::remove_var("SUPABASE_SERVICE_ROLE_KEY");
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let other = rt.block_on(resolve_github_token(Some(OTHER_GUILD), GitHubAction::Write));
        let home = rt.block_on(resolve_github_token(
            Some(HOME_GUILD_ID),
            GitHubAction::Write,
        ));
        assert_eq!(other, None);
        assert_eq!(home, Some("tok-env".to_string()));

        unsafe {
            std::env::remove_var("GITHUB_TOKEN");
        }
    }

    #[test]
    #[serial]
    fn test_env_priority_first_wins() {
        unsafe {
            std::env::set_var("GITHUB_TOKEN", "tok-env");
            std::env::set_var("GITHUB_TOKEN_API", "tok-api");
            std::env::set_var("GITHUB_TOKEN_PAT", "tok-pat");
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(resolve_github_token(None, GitHubAction::Read));
        assert_eq!(result, Some("tok-env".to_string()));

        unsafe {
            std::env::remove_var("GITHUB_TOKEN");
            std::env::remove_var("GITHUB_TOKEN_API");
            std::env::remove_var("GITHUB_TOKEN_PAT");
        }
    }

    #[test]
    #[serial]
    fn test_env_skips_empty() {
        unsafe {
            std::env::set_var("GITHUB_TOKEN", "");
            std::env::set_var("GITHUB_TOKEN_API", "tok-api");
            std::env::remove_var("GITHUB_TOKEN_PAT");
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(resolve_github_token(None, GitHubAction::Read));
        assert_eq!(result, Some("tok-api".to_string()));

        unsafe {
            std::env::remove_var("GITHUB_TOKEN");
            std::env::remove_var("GITHUB_TOKEN_API");
        }
    }

    #[test]
    #[serial]
    fn test_env_fallback_to_pat() {
        unsafe {
            std::env::remove_var("GITHUB_TOKEN");
            std::env::remove_var("GITHUB_TOKEN_API");
            std::env::set_var("GITHUB_TOKEN_PAT", "tok-pat");
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(resolve_github_token(None, GitHubAction::Read));
        assert_eq!(result, Some("tok-pat".to_string()));

        unsafe {
            std::env::remove_var("GITHUB_TOKEN_PAT");
        }
    }

    #[test]
    #[serial]
    fn test_no_env_no_guild_returns_none() {
        unsafe {
            std::env::remove_var("GITHUB_TOKEN");
            std::env::remove_var("GITHUB_TOKEN_API");
            std::env::remove_var("GITHUB_TOKEN_PAT");
            std::env::remove_var("SUPABASE_URL");
            std::env::remove_var("SUPABASE_SERVICE_ROLE_KEY");
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(resolve_github_token(None, GitHubAction::Read));
        assert_eq!(result, None);
    }

    #[test]
    #[serial]
    fn test_no_env_no_vault_config_returns_none() {
        unsafe {
            std::env::remove_var("GITHUB_TOKEN");
            std::env::remove_var("GITHUB_TOKEN_API");
            std::env::remove_var("GITHUB_TOKEN_PAT");
            std::env::remove_var("SUPABASE_URL");
            std::env::remove_var("SUPABASE_SERVICE_ROLE_KEY");
        }

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(resolve_github_token(Some(123456), GitHubAction::Read));
        assert_eq!(result, None);
    }
}
