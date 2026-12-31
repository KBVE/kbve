use crate::db::DbPool;
use crate::error::RowsError;
use crate::models::*;
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use uuid::Uuid;

fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error().and_then(|d| d.code()).as_deref() == Some("23505")
}

pub struct UsersRepo<'a>(pub &'a DbPool);

pub struct Provisioned {
    pub user_guid: Uuid,
    pub revoked_sessions: Vec<Uuid>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LegacyMatch {
    Same,
    Rekey,
    Refuse,
}

/// Anyone could register a legacy row under any address, so the row's email proves nothing on
/// its own; only an identity that has proven it owns that address may take the row over.
pub(crate) fn legacy_match(
    legacy_guid: Uuid,
    supabase_uuid: Uuid,
    email_verified: bool,
) -> LegacyMatch {
    if legacy_guid == supabase_uuid {
        LegacyMatch::Same
    } else if email_verified {
        LegacyMatch::Rekey
    } else {
        LegacyMatch::Refuse
    }
}

fn unusable_password_hash() -> Result<String, RowsError> {
    use argon2::{
        PasswordHasher,
        password_hash::{SaltString, rand_core::OsRng},
    };
    let salt = SaltString::generate(&mut OsRng);
    let random_pw = Uuid::new_v4().to_string();
    Ok(Argon2::default()
        .hash_password(random_pw.as_bytes(), &salt)
        .map_err(|e| RowsError::Internal(format!("Hash error: {e}")))?
        .to_string())
}

impl<'a> UsersRepo<'a> {
    /// DEPRECATED: verifies a legacy OWS local password (bcrypt via pgcrypto, argon2 fallback, with
    /// transparent rehash). Supabase is now the auth source; this and the `passwordhash` column are
    /// kept for backwards compatibility and will be removed once legacy clients are migrated.
    pub async fn login(&self, email: &str, password: &str) -> Result<LoginResult, RowsError> {
        let row: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT c.customerguid, u.userguid
             FROM users u
             JOIN customers c ON c.customerguid = u.customerguid
             WHERE u.email = $1
               AND u.passwordhash = crypt($2, u.passwordhash)",
        )
        .bind(email)
        .bind(password)
        .fetch_optional(self.0)
        .await?;

        let (customer_guid, user_guid) = match row {
            Some(r) => {
                let (cg, ug) = r;
                let pool = self.0.clone();
                let pw = password.to_string();
                let email_owned = email.to_string();
                tokio::spawn(async move {
                    use argon2::{
                        Argon2, PasswordHasher,
                        password_hash::{SaltString, rand_core::OsRng},
                    };
                    let salt = SaltString::generate(&mut OsRng);
                    if let Ok(new_hash) = Argon2::default().hash_password(pw.as_bytes(), &salt) {
                        // Scoped to the row we authenticated. `email` is only unique per
                        // (customerguid, role), so an email-only UPDATE rewrites the hash for
                        // every tenant that shares this address.
                        let _ = sqlx::query(
                            "UPDATE users SET passwordhash = $1
                             WHERE customerguid = $2 AND userguid = $3",
                        )
                        .bind(new_hash.to_string())
                        .bind(cg)
                        .bind(ug)
                        .execute(&pool)
                        .await;
                        tracing::info!(email = %email_owned, "Password migrated from bcrypt to argon2");
                    }
                });
                (cg, ug)
            }
            None => {
                let fallback: Option<(Uuid, Uuid, String)> = sqlx::query_as(
                    "SELECT c.customerguid, u.userguid, u.passwordhash
                     FROM users u
                     JOIN customers c ON c.customerguid = u.customerguid
                     WHERE u.email = $1",
                )
                .bind(email)
                .fetch_optional(self.0)
                .await?;

                let Some((cg, ug, hash)) = fallback else {
                    return Ok(LoginResult {
                        authenticated: false,
                        user_session_guid: None,
                        error_message: "Invalid email or password".into(),
                    });
                };

                let valid = PasswordHash::new(&hash)
                    .ok()
                    .and_then(|ph| {
                        Argon2::default()
                            .verify_password(password.as_bytes(), &ph)
                            .ok()
                    })
                    .is_some();

                if !valid {
                    return Ok(LoginResult {
                        authenticated: false,
                        user_session_guid: None,
                        error_message: "Invalid email or password".into(),
                    });
                }
                (cg, ug)
            }
        };

        // Tenant-scoped: `userguid` is only unique per tenant now, so an unscoped purge would
        // evict this account's live session in every OTHER tenant it belongs to.
        sqlx::query("DELETE FROM usersessions WHERE customerguid = $1 AND userguid = $2")
            .bind(customer_guid)
            .bind(user_guid)
            .execute(self.0)
            .await?;

        let session_guid = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO usersessions (customerguid, usersessionguid, userguid, logindate)
             VALUES ($1, $2, $3, NOW())",
        )
        .bind(customer_guid)
        .bind(session_guid)
        .bind(user_guid)
        .execute(self.0)
        .await?;

        Ok(LoginResult {
            authenticated: true,
            user_session_guid: Some(session_guid),
            error_message: String::new(),
        })
    }

    pub async fn get_session(&self, session_guid: Uuid) -> Result<Option<UserSession>, RowsError> {
        // logindate has no zone, so its age is only right on the clock that wrote it.
        let session = sqlx::query_as::<_, UserSession>(
            "SELECT us.customerguid, u.userguid, us.usersessionguid,
                    us.logindate AS login_date,
                    FLOOR(EXTRACT(EPOCH FROM LOCALTIMESTAMP - us.logindate))::bigint AS age_secs,
                    us.selectedcharactername AS selected_character_name,
                    u.firstname AS first_name, u.lastname AS last_name,
                    u.email, u.createdate AS create_date,
                    u.lastaccess AS last_access, u.role
             FROM usersessions us
             JOIN users u ON u.userguid = us.userguid AND u.customerguid = us.customerguid
             WHERE us.usersessionguid = $1",
        )
        .bind(session_guid)
        .fetch_optional(self.0)
        .await?;

        Ok(session)
    }

    pub async fn get_session_with_character(
        &self,
        session_guid: Uuid,
    ) -> Result<Option<crate::models::UserSessionWithCharacter>, RowsError> {
        let session = sqlx::query_as::<_, crate::models::UserSessionWithCharacter>(
            "SELECT us.customerguid, u.userguid, us.usersessionguid,
                    us.selectedcharactername AS selected_character_name,
                    u.email, u.firstname AS first_name, u.lastname AS last_name,
                    u.createdate AS create_date, u.lastaccess AS last_access, u.role,
                    c.characterid, c.charname, c.x, c.y, c.z, c.rx, c.ry, c.rz,
                    c.mapname
             FROM usersessions us
             JOIN users u ON u.userguid = us.userguid AND u.customerguid = us.customerguid
             LEFT JOIN characters c ON c.customerguid = us.customerguid
                AND c.charname = us.selectedcharactername
                AND c.userguid = us.userguid
             WHERE us.usersessionguid = $1",
        )
        .bind(session_guid)
        .fetch_optional(self.0)
        .await?;

        Ok(session)
    }

    pub async fn get_all_characters(
        &self,
        customer_guid: Uuid,
        user_guid: Uuid,
    ) -> Result<Vec<Character>, RowsError> {
        let chars = sqlx::query_as::<_, Character>(
            "SELECT * FROM characters WHERE customerguid = $1 AND userguid = $2",
        )
        .bind(customer_guid)
        .bind(user_guid)
        .fetch_all(self.0)
        .await?;

        Ok(chars)
    }

    pub async fn set_selected_character(
        &self,
        session_guid: Uuid,
        char_name: &str,
    ) -> Result<Option<UserSession>, RowsError> {
        sqlx::query(
            "UPDATE usersessions SET selectedcharactername = $2 WHERE usersessionguid = $1",
        )
        .bind(session_guid)
        .bind(char_name)
        .execute(self.0)
        .await?;

        self.get_session(session_guid).await
    }

    /// DEPRECATED: inserts a legacy OWS local account with a password hash. Supabase-backed accounts
    /// are provisioned via [`UsersRepo::find_or_create_supabase_user`]; kept for backwards
    /// compatibility, slated for removal.
    pub async fn register(
        &self,
        customer_guid: Uuid,
        email: &str,
        password_hash: &str,
        first_name: &str,
        last_name: &str,
    ) -> Result<Uuid, RowsError> {
        // AK_User is per role and case-sensitive, so it alone lets a second row shadow an
        // address that already has an account here; this path never proves the caller owns it.
        let user_guid = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO users (customerguid, userguid, email, passwordhash, firstname, lastname, role, createdate)
             SELECT $1, $2, $3, $4, $5, $6, 'Player', NOW()
             WHERE NOT EXISTS (
                 SELECT 1 FROM users WHERE customerguid = $1 AND lower(email) = lower($3)
             )",
        )
        .bind(customer_guid)
        .bind(user_guid)
        .bind(email)
        .bind(password_hash)
        .bind(first_name)
        .bind(last_name)
        .execute(self.0)
        .await;

        let taken = || RowsError::Conflict("An account with this email already exists".into());
        match inserted {
            Ok(done) if done.rows_affected() == 1 => Ok(user_guid),
            Ok(_) => Err(taken()),
            Err(e) if is_unique_violation(&e) => Err(taken()),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn logout(&self, session_guid: Uuid) -> Result<(), RowsError> {
        sqlx::query("DELETE FROM usersessions WHERE usersessionguid = $1")
            .bind(session_guid)
            .execute(self.0)
            .await?;
        Ok(())
    }

    pub async fn get_session_only(
        &self,
        session_guid: Uuid,
    ) -> Result<Option<(Uuid, Uuid)>, RowsError> {
        let row = sqlx::query_as::<_, (Uuid, Uuid)>(
            "SELECT customerguid, userguid FROM usersessions WHERE usersessionguid = $1",
        )
        .bind(session_guid)
        .fetch_optional(self.0)
        .await?;
        Ok(row)
    }

    pub async fn get_user(
        &self,
        customer_guid: Uuid,
        user_guid: Uuid,
    ) -> Result<Option<UserInfo>, RowsError> {
        let user = sqlx::query_as::<_, UserInfo>(
            "SELECT userguid AS user_guid, firstname AS first_name, lastname AS last_name,
                    email, role, createdate AS create_date
             FROM users WHERE customerguid = $1 AND userguid = $2",
        )
        .bind(customer_guid)
        .bind(user_guid)
        .fetch_optional(self.0)
        .await?;
        Ok(user)
    }

    pub async fn get_user_from_email(
        &self,
        customer_guid: Uuid,
        email: &str,
    ) -> Result<Option<UserInfo>, RowsError> {
        let user = sqlx::query_as::<_, UserInfo>(
            "SELECT userguid AS user_guid, firstname AS first_name, lastname AS last_name,
                    email, role, createdate AS create_date
             FROM users WHERE customerguid = $1 AND email = $2",
        )
        .bind(customer_guid)
        .bind(email)
        .fetch_optional(self.0)
        .await?;
        Ok(user)
    }

    pub async fn get_player_groups_character_is_in(
        &self,
        customer_guid: Uuid,
        char_name: &str,
        player_group_type_id: i32,
    ) -> Result<Vec<PlayerGroupMembership>, RowsError> {
        let groups = sqlx::query_as::<_, PlayerGroupMembership>(
            "SELECT pg.playergroupid AS player_group_id,
                    pg.customerguid AS customer_guid,
                    pg.playergroupname AS player_group_name,
                    pg.playergrouptypeid AS player_group_type_id,
                    pg.readystate AS ready_state,
                    pg.createdate AS create_date
             FROM playergroupcharacters pgc
             INNER JOIN playergroup pg ON pg.playergroupid = pgc.playergroupid
                 AND pg.customerguid = pgc.customerguid
             INNER JOIN characters c ON c.characterid = pgc.characterid
                 AND c.customerguid = pgc.customerguid
             WHERE pgc.customerguid = $1
               AND c.charname = $2
               AND (pg.playergrouptypeid = $3 OR $3 = 0)",
        )
        .bind(customer_guid)
        .bind(char_name)
        .bind(player_group_type_id)
        .fetch_all(self.0)
        .await?;
        Ok(groups)
    }

    /// Find-or-create the OWS user keyed on the Supabase UUID (`sub`), which becomes the canonical
    /// `userguid`. A legacy row matched by email (random `userguid` from the pre-Supabase era) is
    /// re-keyed onto the Supabase UUID only for a verified email; its sessions are revoked and its
    /// password replaced, so whoever registered the legacy row keeps no way in. A random argon2
    /// hash satisfies the `passwordhash` NOT NULL constraint since auth happens against Supabase.
    pub async fn find_or_create_supabase_user(
        &self,
        customer_guid: Uuid,
        supabase_uuid: Uuid,
        email: &str,
        email_verified: bool,
        first_name: &str,
        last_name: &str,
    ) -> Result<Provisioned, RowsError> {
        let found = |user_guid| Provisioned {
            user_guid,
            revoked_sessions: Vec::new(),
        };
        let mut tx = self.0.begin().await?;

        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("{customer_guid}:{supabase_uuid}"))
            .execute(&mut *tx)
            .await?;

        let by_uuid: Option<(Uuid,)> =
            sqlx::query_as("SELECT userguid FROM users WHERE customerguid = $1 AND userguid = $2")
                .bind(customer_guid)
                .bind(supabase_uuid)
                .fetch_optional(&mut *tx)
                .await?;

        if by_uuid.is_some() {
            tx.commit().await?;
            return Ok(found(supabase_uuid));
        }

        let by_email: Option<(Uuid,)> =
            sqlx::query_as("SELECT userguid FROM users WHERE customerguid = $1 AND email = $2")
                .bind(customer_guid)
                .bind(email)
                .fetch_optional(&mut *tx)
                .await?;

        if let Some((old_guid,)) = by_email {
            match legacy_match(old_guid, supabase_uuid, email_verified) {
                LegacyMatch::Same => {
                    tx.commit().await?;
                    return Ok(found(supabase_uuid));
                }
                LegacyMatch::Refuse => {
                    tracing::warn!(
                        email = %email,
                        legacy = %old_guid,
                        user_guid = %supabase_uuid,
                        "Refused to join a legacy OWS user to an unverified Supabase email"
                    );
                    return Err(RowsError::Conflict(
                        "An OWS account already uses this email; verify the email to link it"
                            .into(),
                    ));
                }
                LegacyMatch::Rekey => {}
            }

            let revoked_sessions: Vec<Uuid> = sqlx::query_scalar(
                "DELETE FROM usersessions WHERE customerguid = $1 AND userguid = $2
                 RETURNING usersessionguid",
            )
            .bind(customer_guid)
            .bind(old_guid)
            .fetch_all(&mut *tx)
            .await?;

            // One statement, because characters' FK to users has no ON UPDATE CASCADE and is
            // only checked once the statement ends.
            sqlx::query(
                "WITH moved_chars AS (
                     UPDATE characters SET userguid = $1 WHERE customerguid = $2 AND userguid = $3 RETURNING 1
                 )
                 UPDATE users SET userguid = $1, passwordhash = $4
                 WHERE customerguid = $2 AND userguid = $3",
            )
            .bind(supabase_uuid)
            .bind(customer_guid)
            .bind(old_guid)
            .bind(unusable_password_hash()?)
            .execute(&mut *tx)
            .await?;

            tx.commit().await?;
            tracing::info!(
                email = %email,
                old = %old_guid,
                new = %supabase_uuid,
                revoked = revoked_sessions.len(),
                "Re-keyed legacy OWS user onto Supabase UUID"
            );
            return Ok(Provisioned {
                user_guid: supabase_uuid,
                revoked_sessions,
            });
        }

        let password_hash = unusable_password_hash()?;

        // Conflict target must match the tenant-scoped PK on (customerguid, userguid). Targeting
        // userguid alone silently swallowed the insert whenever the same Supabase account already
        // existed under a different tenant, leaving this tenant with no users row at all.
        let inserted = match sqlx::query(
            "INSERT INTO users (customerguid, userguid, email, passwordhash, firstname, lastname, role, createdate)
             VALUES ($1, $2, $3, $4, $5, $6, 'Player', NOW())
             ON CONFLICT (customerguid, userguid) DO NOTHING",
        )
        .bind(customer_guid)
        .bind(supabase_uuid)
        .bind(email)
        .bind(&password_hash)
        .bind(first_name)
        .bind(last_name)
        .execute(&mut *tx)
        .await
        {
            Ok(done) => done.rows_affected(),
            Err(e) if is_unique_violation(&e) => {
                // `tx` drops here and rolls back; a rollback failure must not mask the Conflict.
                tracing::warn!(
                    email = %email,
                    user_guid = %supabase_uuid,
                    customer_guid = %customer_guid,
                    "OWS user provisioning hit a unique violation (AK_User)"
                );
                return Err(RowsError::Conflict(
                    "An OWS user with this email already exists under a different account".into(),
                ));
            }
            Err(e) => return Err(e.into()),
        };

        // The conflict target is the tenant-scoped PK, so a zero-row insert can only mean this
        // tenant's (customerguid, userguid) row already exists -- which the advisory lock and the
        // by_uuid SELECT above make unreachable in practice. It cannot be a row owned by another
        // tenant: that was the pre-fix ON CONFLICT (userguid) failure mode.

        tx.commit().await?;

        if inserted > 0 {
            tracing::info!(email = %email, user_guid = %supabase_uuid, "Created OWS user from Supabase auth");
        } else {
            tracing::info!(email = %email, user_guid = %supabase_uuid, "OWS user already present for tenant; skipped duplicate insert");
        }
        Ok(found(supabase_uuid))
    }

    pub async fn create_session(
        &self,
        customer_guid: Uuid,
        user_guid: Uuid,
    ) -> Result<Uuid, RowsError> {
        // Replace any prior session for this user IN THIS TENANT in one round-trip: the CTE deletes
        // the old rows, then the INSERT writes the fresh session. The delete must carry
        // `customerguid` -- `userguid` is only unique per tenant, so an unscoped purge logs the
        // account out of every other tenant it is provisioned into.
        let session_guid = Uuid::new_v4();
        sqlx::query(
            "WITH purged AS (
                 DELETE FROM usersessions WHERE customerguid = $1 AND userguid = $3
             )
             INSERT INTO usersessions (customerguid, usersessionguid, userguid, logindate)
             VALUES ($1, $2, $3, NOW())",
        )
        .bind(customer_guid)
        .bind(session_guid)
        .bind(user_guid)
        .execute(self.0)
        .await?;

        Ok(session_guid)
    }

    pub async fn list_users(&self, customer_guid: Uuid) -> Result<Vec<UserInfo>, RowsError> {
        let users = sqlx::query_as::<_, UserInfo>(
            "SELECT userguid AS user_guid, firstname AS first_name, lastname AS last_name,
                    email, role, createdate AS create_date
             FROM users WHERE customerguid = $1
             ORDER BY createdate DESC LIMIT 100",
        )
        .bind(customer_guid)
        .fetch_all(self.0)
        .await?;
        Ok(users)
    }

    pub async fn create_user_admin(
        &self,
        customer_guid: Uuid,
        first_name: &str,
        last_name: &str,
        email: &str,
        password_hash: &str,
    ) -> Result<Uuid, RowsError> {
        let user_guid = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (customerguid, userguid, firstname, lastname, email, passwordhash, role, createdate)
             VALUES ($1, $2, $3, $4, $5, $6, 'Player', NOW())",
        )
        .bind(customer_guid)
        .bind(user_guid)
        .bind(first_name)
        .bind(last_name)
        .bind(email)
        .bind(password_hash)
        .execute(self.0)
        .await?;
        Ok(user_guid)
    }

    pub async fn update_user_admin(
        &self,
        customer_guid: Uuid,
        user_guid: Uuid,
        first_name: &str,
        last_name: &str,
        email: &str,
    ) -> Result<(), RowsError> {
        sqlx::query(
            "UPDATE users SET firstname = $3, lastname = $4, email = $5
             WHERE customerguid = $1 AND userguid = $2",
        )
        .bind(customer_guid)
        .bind(user_guid)
        .bind(first_name)
        .bind(last_name)
        .bind(email)
        .execute(self.0)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{LegacyMatch, UsersRepo, legacy_match};
    use crate::error::RowsError;
    use uuid::Uuid;

    #[test]
    fn unverified_email_never_takes_a_legacy_row() {
        let (legacy, sub) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(legacy_match(legacy, sub, false), LegacyMatch::Refuse);
        assert_eq!(legacy_match(legacy, sub, true), LegacyMatch::Rekey);
        assert_eq!(legacy_match(sub, sub, false), LegacyMatch::Same);
    }

    /// Follows the `TEST_DATABASE_URL` skip-if-unset pattern; seeds a random tenant and removes
    /// it before asserting.
    #[tokio::test]
    async fn verified_rekey_moves_characters_but_not_sessions_or_password() {
        let Some(url) = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()
            .filter(|s| !s.is_empty())
        else {
            eprintln!("SKIP verified_rekey_…: set TEST_DATABASE_URL to a live ows-schema Postgres");
            return;
        };
        let opts: sqlx::postgres::PgConnectOptions = url.parse().expect("parse database url");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect_with(opts.options([("search_path", "ows,public")]))
            .await
            .expect("connect to TEST_DATABASE_URL");

        let tenant = Uuid::new_v4();
        let legacy = Uuid::new_v4();
        let sub = Uuid::new_v4();
        let email = format!("{}@rekey.test", Uuid::new_v4());
        let legacy_session = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO users (customerguid, userguid, email, passwordhash, firstname, lastname, role)
             VALUES ($1, $2, $3, 'attacker-hash', 'a', 'b', 'Player')",
        )
        .bind(tenant)
        .bind(legacy)
        .bind(&email)
        .execute(&pool)
        .await
        .expect("seed legacy user");
        sqlx::query(
            "INSERT INTO characters (customerguid, userguid, email, charname, x, y, z,
                                     perception, acrobatics, climb, stealth, classid)
             VALUES ($1, $2, $3, 'rekeyhero', 0, 0, 0, 0, 0, 0, 0, 0)",
        )
        .bind(tenant)
        .bind(legacy)
        .bind(&email)
        .execute(&pool)
        .await
        .expect("seed character");
        sqlx::query(
            "INSERT INTO usersessions (customerguid, usersessionguid, userguid, logindate)
             VALUES ($1, $2, $3, NOW())",
        )
        .bind(tenant)
        .bind(legacy_session)
        .bind(legacy)
        .execute(&pool)
        .await
        .expect("seed session");

        let repo = UsersRepo(&pool);
        let unverified = repo
            .find_or_create_supabase_user(tenant, sub, &email, false, "p", "")
            .await;
        let after_unverified: Option<Uuid> =
            sqlx::query_scalar("SELECT userguid FROM characters WHERE customerguid = $1")
                .bind(tenant)
                .fetch_optional(&pool)
                .await
                .expect("read character");
        let verified = repo
            .find_or_create_supabase_user(tenant, sub, &email, true, "p", "")
            .await;
        let chars: Vec<Uuid> =
            sqlx::query_scalar("SELECT userguid FROM characters WHERE customerguid = $1")
                .bind(tenant)
                .fetch_all(&pool)
                .await
                .expect("read characters");
        let sessions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM usersessions WHERE customerguid = $1")
                .bind(tenant)
                .fetch_one(&pool)
                .await
                .expect("count sessions");
        let users: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT userguid, passwordhash FROM users WHERE customerguid = $1")
                .bind(tenant)
                .fetch_all(&pool)
                .await
                .expect("read users");
        let shadow = repo
            .register(tenant, &email.to_uppercase(), "shadow-hash", "a", "b")
            .await;

        for cleanup in [
            "DELETE FROM usersessions WHERE customerguid = $1",
            "DELETE FROM characters WHERE customerguid = $1",
            "DELETE FROM users WHERE customerguid = $1",
        ] {
            let _ = sqlx::query(cleanup).bind(tenant).execute(&pool).await;
        }

        assert!(matches!(unverified, Err(RowsError::Conflict(_))));
        assert_eq!(after_unverified, Some(legacy));
        let verified = verified.expect("verified re-key");
        assert_eq!(verified.user_guid, sub);
        assert_eq!(verified.revoked_sessions, vec![legacy_session]);
        assert_eq!(chars, vec![sub]);
        assert_eq!(sessions, 0);
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].0, sub);
        assert_ne!(users[0].1, "attacker-hash");
        assert!(matches!(shadow, Err(RowsError::Conflict(_))));
    }
}
