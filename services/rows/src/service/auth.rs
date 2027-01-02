use super::{AuthIdentity, CachedSession, OWSService};
use crate::error::RowsError;
use crate::models::*;
use crate::repo::UsersRepo;
use axum::http::HeaderMap;
use uuid::Uuid;

impl OWSService {
    /// DEPRECATED: legacy OWS local email/password login. Authentication now flows through Supabase
    /// via [`OWSService::external_login`]; this path is retained only for backwards compatibility
    /// with old OWS clients and local dev, and will be removed once those are migrated.
    pub async fn login(&self, email: &str, password: &str) -> Result<LoginResult, RowsError> {
        self.require_legacy_auth()?;
        let throttle = &self.state.login_throttle;
        if throttle.blocked(email, std::time::Instant::now()) {
            return Err(RowsError::Unavailable(
                "too many failed logins, try again later".into(),
            ));
        }
        let repo = UsersRepo(&self.state.db);
        let result = repo.login(email, password).await?;
        if result.authenticated {
            throttle.succeeded(email);
        } else {
            throttle.failed(email, std::time::Instant::now());
        }

        if result.authenticated {
            if let Some(session_guid) = result.user_session_guid {
                if let Ok(Some(session)) = repo.get_session(session_guid).await {
                    if let Some(user_guid) = session.user_guid {
                        self.state.sessions.insert(
                            session_guid,
                            CachedSession {
                                customer_guid: self.state.config.customer_guid,
                                user_guid,
                                created_at: std::time::Instant::now(),
                                age_at_caching: session.age(),
                            },
                        );
                    }
                }
            }
        }

        Ok(result)
    }

    /// DEPRECATED: legacy OWS local account creation. New accounts originate in Supabase and are
    /// provisioned on first [`OWSService::external_login`]; kept for backwards compatibility only,
    /// slated for removal.
    pub async fn register(
        &self,
        email: &str,
        password_hash: &str,
        first_name: &str,
        last_name: &str,
    ) -> Result<Uuid, RowsError> {
        self.require_legacy_auth()?;
        let repo = UsersRepo(&self.state.db);
        repo.register(
            self.state.config.customer_guid,
            email,
            password_hash,
            first_name,
            last_name,
        )
        .await
    }

    /// `ROWS_LEGACY_AUTH` off refuses email/password login and register on every transport.
    pub fn require_legacy_auth(&self) -> Result<(), RowsError> {
        if self.state.config.legacy_auth {
            Ok(())
        } else {
            Err(RowsError::Forbidden(
                "email/password login is off; sign in with Supabase via ExternalLoginAndCreateSession"
                    .into(),
            ))
        }
    }

    pub async fn logout(&self, session_guid: Uuid) -> Result<(), RowsError> {
        self.state.sessions.remove(&session_guid);
        let repo = UsersRepo(&self.state.db);
        repo.logout(session_guid).await
    }

    pub async fn get_session(&self, session_guid: Uuid) -> Result<UserSession, RowsError> {
        let repo = UsersRepo(&self.state.db);
        let session = repo
            .get_session(session_guid)
            .await?
            .ok_or_else(|| RowsError::NotFound("Session not found".into()))?;
        self.refuse_expired(session_guid, session.age())?;
        Ok(session)
    }

    fn refuse_expired(
        &self,
        session_guid: Uuid,
        age: std::time::Duration,
    ) -> Result<(), RowsError> {
        match self.state.config.session_ttl {
            Some(ttl) if age > ttl => {
                self.state.sessions.remove(&session_guid);
                Err(RowsError::Unauthorized("Session expired".into()))
            }
            _ => Ok(()),
        }
    }

    /// DashMap fast path; falls back to a DB lookup and writes through to the cache.
    ///
    /// The cached entry is cloned out: `refuse_expired` removes it, which deadlocks under a held
    /// guard.
    pub async fn resolve_session(&self, session_guid: Uuid) -> Result<CachedSession, RowsError> {
        let cached = self.state.sessions.get(&session_guid).map(|c| c.clone());
        if let Some(cached) = cached {
            self.refuse_expired(session_guid, cached.age())?;
            return Ok(cached);
        }

        let session = self.get_session(session_guid).await?;

        let user_guid = session
            .user_guid
            .ok_or_else(|| RowsError::NotFound("No user in session".into()))?;

        let cached = CachedSession {
            customer_guid: session.customer_guid,
            user_guid,
            created_at: std::time::Instant::now(),
            age_at_caching: session.age(),
        };

        self.state.sessions.insert(session_guid, cached.clone());
        Ok(cached)
    }

    /// Validates a Supabase JWT, find-or-creates the OWS user under `customer_guid`, and issues
    /// a fresh session — replacing any prior session for that user.
    pub async fn external_login(&self, access_token: &str) -> Result<LoginResult, RowsError> {
        let validated = crate::supabase::validate_jwt(access_token, &self.state.supabase)
            .map_err(|e| RowsError::BadRequest(format!("Invalid access token: {e}")))?;

        let email = validated
            .email
            .ok_or_else(|| RowsError::BadRequest("No email in token".into()))?;

        let customer_guid = self.state.config.customer_guid;
        let repo = UsersRepo(&self.state.db);

        let name_part = email.split('@').next().unwrap_or("Player");

        let provisioned = repo
            .find_or_create_supabase_user(
                customer_guid,
                validated.user_id,
                &email,
                validated.email_verified,
                name_part,
                "",
            )
            .await?;
        for revoked in &provisioned.revoked_sessions {
            self.state.sessions.remove(revoked);
        }
        let user_guid = provisioned.user_guid;

        let session_guid = repo.create_session(customer_guid, user_guid).await?;

        self.state.sessions.insert(
            session_guid,
            CachedSession {
                customer_guid,
                user_guid,
                created_at: std::time::Instant::now(),
                age_at_caching: std::time::Duration::ZERO,
            },
        );

        tracing::info!(
            email = %email,
            user_guid = %user_guid,
            session_guid = %session_guid,
            "External login succeeded"
        );

        Ok(LoginResult {
            authenticated: true,
            user_session_guid: Some(session_guid),
            error_message: String::new(),
        })
    }

    /// Confirms the caller before a protected action (e.g. handing out a world IP), reading the
    /// bearer token and optional service key from HTTP headers. Returns the [`AuthIdentity`].
    /// Transport-agnostic logic lives in [`OWSService::confirm_login_parts`], shared with gRPC.
    pub async fn confirm_login(
        &self,
        headers: &HeaderMap,
        session_guid: Option<Uuid>,
    ) -> Result<AuthIdentity, RowsError> {
        self.confirm_login_parts(
            crate::middleware::extract_bearer(headers),
            session_guid,
            crate::middleware::extract_service_key(headers),
        )
        .await
    }

    /// Transport-agnostic auth gate, in precedence order: a valid service key authenticates a trusted
    /// server-to-server caller ([`AuthIdentity::Service`]); otherwise a Supabase bearer token or a
    /// live session GUID authenticates a player ([`AuthIdentity::Player`] carrying the `user_guid` —
    /// the JWT `sub` or the session's user). Reused by both the REST and gRPC entry points.
    pub async fn confirm_login_parts(
        &self,
        bearer: Option<String>,
        session_guid: Option<Uuid>,
        service_key: Option<String>,
    ) -> Result<AuthIdentity, RowsError> {
        if let Some(key) = service_key {
            if self.state.supabase.service_key_enabled() {
                crate::supabase::validate_service_key(&key, &self.state.supabase)
                    .await
                    .map_err(|e| RowsError::Unauthorized(format!("Invalid service key: {e}")))?;
                return Ok(AuthIdentity::Service);
            }
        }

        if let Some(token) = bearer {
            if self.state.supabase.jwt_enabled() {
                let validated = crate::supabase::validate_jwt(&token, &self.state.supabase)
                    .map_err(|e| RowsError::Unauthorized(format!("Invalid access token: {e}")))?;
                return Ok(AuthIdentity::Player(validated.user_id));
            }
        }

        if let Some(sg) = session_guid {
            let cached = self
                .resolve_session(sg)
                .await
                .map_err(|_| RowsError::Unauthorized("Invalid or expired session".into()))?;
            return Ok(AuthIdentity::Player(cached.user_guid));
        }

        Err(RowsError::Unauthorized(
            "Login required: send Authorization: Bearer <jwt>, a valid session GUID, or a service key"
                .into(),
        ))
    }

    pub async fn set_selected_character_and_get_session(
        &self,
        session_guid: Uuid,
        char_name: &str,
    ) -> Result<UserSessionWithCharacter, RowsError> {
        let session = self.resolve_session(session_guid).await?;
        let character = crate::repo::CharsRepo(&self.state.db)
            .get_by_name(self.state.config.customer_guid, char_name)
            .await?;
        self.verify_character_owner(session.user_guid, char_name, character.as_ref())?;

        let repo = UsersRepo(&self.state.db);
        let _ = repo.set_selected_character(session_guid, char_name).await?;
        repo.get_session_with_character(session_guid)
            .await?
            .ok_or_else(|| RowsError::NotFound("Session not found".into()))
    }

    pub async fn get_player_groups_character_is_in(
        &self,
        caller: AuthIdentity,
        char_name: &str,
        player_group_type_id: i32,
    ) -> Result<Vec<crate::models::PlayerGroupMembership>, RowsError> {
        let customer_guid = self.state.config.customer_guid;
        if let AuthIdentity::Player(user_guid) = caller {
            let character = crate::repo::CharsRepo(&self.state.db)
                .get_by_name(customer_guid, char_name)
                .await?;
            self.verify_character_owner(user_guid, char_name, character.as_ref())?;
        }
        let repo = UsersRepo(&self.state.db);
        repo.get_player_groups_character_is_in(customer_guid, char_name, player_group_type_id)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Environment, TenantConfig};
    use crate::state::AppState;
    use std::time::{Duration, Instant};

    const HOUR: Duration = Duration::from_secs(3600);

    fn service(pool: crate::db::DbPool, ttl: Option<Duration>) -> OWSService {
        let state = AppState::builder()
            .db(pool)
            .tenant(TenantConfig {
                customer_guid: Uuid::new_v4(),
                slug: "test".into(),
                environment: Environment::Dev,
            })
            .session_ttl(ttl)
            .build()
            .expect("state");
        OWSService::new(state)
    }

    fn offline(ttl: Option<Duration>) -> OWSService {
        let pool = crate::db::connect_lazy("postgres://u:p@127.0.0.1:1/none").expect("lazy pool");
        service(pool, ttl)
    }

    fn cache(svc: &OWSService, age: Duration) -> Uuid {
        let guid = Uuid::new_v4();
        svc.state.sessions.insert(
            guid,
            CachedSession {
                customer_guid: svc.state.config.customer_guid,
                user_guid: Uuid::new_v4(),
                created_at: Instant::now(),
                age_at_caching: age,
            },
        );
        guid
    }

    #[tokio::test]
    async fn legacy_login_and_register_are_off_by_default() {
        let svc = offline(None);
        assert!(matches!(
            svc.login("a@b.c", "pw").await,
            Err(RowsError::Forbidden(_))
        ));
        assert!(matches!(
            svc.register("a@b.c", "hash", "a", "b").await,
            Err(RowsError::Forbidden(_))
        ));
    }

    #[tokio::test]
    async fn cached_session_past_the_ttl_is_refused_and_dropped() {
        let svc = offline(Some(HOUR));
        let guid = cache(&svc, HOUR * 2);
        let refused = svc.resolve_session(guid).await;
        assert!(matches!(refused, Err(RowsError::Unauthorized(_))));
        assert!(svc.state.sessions.get(&guid).is_none());
    }

    #[tokio::test]
    async fn cached_session_ages_while_it_sits_in_the_cache() {
        let svc = offline(Some(Duration::from_millis(20)));
        let guid = cache(&svc, Duration::ZERO);
        tokio::time::sleep(Duration::from_millis(40)).await;
        let refused = svc.resolve_session(guid).await;
        assert!(matches!(refused, Err(RowsError::Unauthorized(_))));
    }

    #[tokio::test]
    async fn cached_session_within_the_ttl_resolves() {
        let svc = offline(Some(HOUR));
        let guid = cache(&svc, HOUR / 2);
        assert!(svc.resolve_session(guid).await.is_ok());
    }

    #[tokio::test]
    async fn without_a_ttl_no_age_is_refused() {
        let svc = offline(None);
        let guid = cache(&svc, HOUR * 24 * 365);
        assert!(svc.resolve_session(guid).await.is_ok());
    }

    #[tokio::test]
    async fn confirm_login_refuses_an_expired_session() {
        let svc = offline(Some(HOUR));
        let guid = cache(&svc, HOUR * 2);
        let refused = svc.confirm_login_parts(None, Some(guid), None).await;
        assert!(matches!(refused, Err(RowsError::Unauthorized(_))));
    }

    /// Follows the `TEST_DATABASE_URL` skip-if-unset pattern; removes its tenant before asserting.
    #[tokio::test]
    async fn stored_session_past_the_ttl_is_refused_by_both_lookups() {
        let Some(url) = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()
            .filter(|s| !s.is_empty())
        else {
            eprintln!("SKIP stored_session_…: set TEST_DATABASE_URL to a live ows-schema Postgres");
            return;
        };
        let opts: sqlx::postgres::PgConnectOptions = url.parse().expect("parse database url");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect_with(opts.options([("search_path", "ows,public")]))
            .await
            .expect("connect to TEST_DATABASE_URL");

        let (tenant, user) = (Uuid::new_v4(), Uuid::new_v4());
        let (old, fresh) = (Uuid::new_v4(), Uuid::new_v4());
        sqlx::query(
            "INSERT INTO users (customerguid, userguid, email, passwordhash, firstname, lastname, role)
             VALUES ($1, $2, $3, 'x', 'a', 'b', 'Player')",
        )
        .bind(tenant)
        .bind(user)
        .bind(format!("{user}@ttl.test"))
        .execute(&pool)
        .await
        .expect("seed user");
        sqlx::query(
            "INSERT INTO usersessions (customerguid, usersessionguid, userguid, logindate)
             VALUES ($1, $2, $4, NOW() - interval '2 hours'), ($1, $3, $4, NOW())",
        )
        .bind(tenant)
        .bind(old)
        .bind(fresh)
        .bind(user)
        .execute(&pool)
        .await
        .expect("seed sessions");

        let capped = service(pool.clone(), Some(HOUR));
        let old_resolved = capped.resolve_session(old).await;
        let old_got = capped.get_session(old).await;
        let fresh_resolved = capped.resolve_session(fresh).await;
        let fresh_got = capped.get_session(fresh).await;
        let uncapped = service(pool.clone(), None);
        let uncapped_resolved = uncapped.resolve_session(old).await;
        let uncapped_got = uncapped.get_session(old).await;

        for cleanup in [
            "DELETE FROM usersessions WHERE customerguid = $1",
            "DELETE FROM users WHERE customerguid = $1",
        ] {
            let _ = sqlx::query(cleanup).bind(tenant).execute(&pool).await;
        }

        assert!(matches!(old_resolved, Err(RowsError::Unauthorized(_))));
        assert!(matches!(old_got, Err(RowsError::Unauthorized(_))));
        assert!(fresh_resolved.is_ok());
        assert!(fresh_got.is_ok());
        assert!(uncapped_resolved.expect("no ttl").age() >= HOUR * 2 - Duration::from_secs(5));
        assert!(uncapped_got.is_ok());
    }
}
