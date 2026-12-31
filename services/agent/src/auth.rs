use axum::http::{HeaderMap, StatusCode};
use jedi::api_key::{KEY_HEADER, is_api_key};
use jedi::key_auth::{self, Check};
use kbve::gate::{AuthError, Claims, StaffGate, extract_token, validate_token};

pub struct StaffAuth {
    jwt_secret: String,
    staff: Option<StaffGate>,
    /// HS256 and ES256/JWKS both; `None` is HS256 only.
    verifier: Option<jedi::jwks::JwtVerifier>,
}

impl StaffAuth {
    pub fn from_env() -> Option<Self> {
        let jwt_secret = env("SUPABASE_JWT_SECRET")?;
        let url = env("SUPABASE_URL");

        let staff = url.as_deref().map(|url| {
            let schema = env("AGENT_STAFF_SCHEMA").unwrap_or_else(|| "forum".into());
            let rpc = env("AGENT_STAFF_RPC").unwrap_or_else(|| "is_staff".into());
            let ttl = env("AGENT_STAFF_TTL_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(30);
            StaffGate::new(
                url,
                jwt_secret.clone(),
                env("SUPABASE_ANON_KEY"),
                schema,
                &rpc,
                ttl,
            )
        });

        let verifier = env("SUPABASE_JWKS_URI")
            .or_else(|| {
                let u = url.as_deref()?.trim().trim_end_matches('/');
                (!u.is_empty()).then(|| format!("{u}/auth/v1/.well-known/jwks.json"))
            })
            .map(|jwks_uri| {
                let v = jedi::jwks::JwtVerifier::new(
                    jwks_uri,
                    Some(jwt_secret.as_bytes()),
                    env("SUPABASE_JWT_ISSUER"),
                    None,
                );
                let bg = v.clone();
                tokio::spawn(async move {
                    bg.start(std::time::Duration::from_secs(300)).await;
                });
                v
            });

        Some(Self {
            jwt_secret,
            staff,
            verifier,
        })
    }

    #[cfg(test)]
    pub fn with_secret(secret: &str) -> Self {
        Self {
            jwt_secret: secret.to_string(),
            staff: None,
            verifier: None,
        }
    }

    fn verify(&self, headers: &HeaderMap) -> Result<Claims, AuthError> {
        let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
        let cookie = headers.get("cookie").and_then(|v| v.to_str().ok());
        let token = extract_token(auth, cookie, None).ok_or(AuthError::MissingToken)?;
        self.verify_token(&token)
    }

    fn verify_token(&self, token: &str) -> Result<Claims, AuthError> {
        match &self.verifier {
            Some(v) => v.verify::<Claims>(token).map_err(|e| match e {
                jedi::jwks::VerifyError::Expired => AuthError::TokenExpired,
                other => AuthError::InvalidToken(other.to_string()),
            }),
            None => Ok(validate_token(token, &self.jwt_secret)?.claims),
        }
    }

    /// The KBVE account behind a request: a signed-in session, or a key
    /// carrying `scope`. Headers only; a cookie would let another site write.
    pub async fn account(
        &self,
        headers: &HeaderMap,
        scope: &str,
        write: bool,
    ) -> Result<String, (StatusCode, &'static str)> {
        let token =
            header_token(headers).ok_or((StatusCode::UNAUTHORIZED, "missing bearer token"))?;
        let user_id = if is_api_key(&token) {
            let check = if write { Check::Fresh } else { Check::Cached };
            key_auth::authenticate_key(headers, &token, scope, check)
                .await
                .map_err(|r| {
                    let status = StatusCode::from_u16(r.status).unwrap_or(StatusCode::UNAUTHORIZED);
                    (status, r.reason)
                })?
                .user_id
                .clone()
        } else {
            let claims = self
                .verify_token(&token)
                .map_err(|e| (session_status(&e), "invalid session"))?;
            if claims.role != "authenticated" {
                return Err((StatusCode::FORBIDDEN, "a KBVE account is required"));
            }
            claims.sub
        };
        uuid::Uuid::parse_str(&user_id)
            .map(|id| id.hyphenated().to_string())
            .map_err(|_| (StatusCode::FORBIDDEN, "a KBVE account is required"))
    }

    pub async fn require_staff(&self, headers: &HeaderMap) -> Result<Claims, AuthError> {
        let claims = self.verify(headers)?;
        self.staff(claims).await
    }

    /// As `require_staff`, from the Authorization header alone: for writes,
    /// which a cookie would let another site make.
    pub async fn require_staff_header(&self, headers: &HeaderMap) -> Result<Claims, AuthError> {
        let token = header_token(headers).ok_or(AuthError::MissingToken)?;
        let claims = self.verify_token(&token)?;
        self.staff(claims).await
    }

    async fn staff(&self, claims: Claims) -> Result<Claims, AuthError> {
        if matches!(claims.role.as_str(), "service_role" | "supabase_admin") {
            return Ok(claims);
        }

        match &self.staff {
            Some(gate) if gate.is_staff(&claims.sub).await? => Ok(claims),
            _ => Err(AuthError::NotStaff),
        }
    }
}

pub fn session_status(err: &AuthError) -> StatusCode {
    match err {
        AuthError::MissingToken | AuthError::InvalidToken(_) | AuthError::TokenExpired => {
            StatusCode::UNAUTHORIZED
        }
        AuthError::NotStaff => StatusCode::FORBIDDEN,
        AuthError::Upstream(_) => StatusCode::BAD_GATEWAY,
    }
}

pub fn header_token(headers: &HeaderMap) -> Option<String> {
    let nonempty = |t: &str| Some(t.trim()).filter(|t| !t.is_empty()).map(String::from);
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .and_then(nonempty)
        .or_else(|| {
            headers
                .get(KEY_HEADER)
                .and_then(|v| v.to_str().ok())
                .and_then(nonempty)
        })
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.trim().is_empty())
}
