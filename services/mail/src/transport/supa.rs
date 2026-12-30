//! Bearer verification and the Supabase RPC calls every mail surface shares.

use std::{sync::OnceLock, time::Duration};

use axum::{
    Json,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use jedi::api_key::{KEY_HEADER, is_api_key};
use jedi::jwks::{JwtVerifier, VerifyError};
use jedi::jwt_cache::{JwtCacheError, TokenInfo, get_jwt_cache};
use jedi::key_auth::{self, Check};
use kbve_proto::kbve::mail::v1::Failure;
use serde_json::Value;
use tracing::warn;

#[derive(Debug)]
pub struct Reject(StatusCode, String, Option<Duration>);

impl IntoResponse for Reject {
    fn into_response(self) -> Response {
        let mut res = (self.0, Json(Failure { error: self.1 })).into_response();
        if let Some(wait) = self.2 {
            res.headers_mut()
                .insert(header::RETRY_AFTER, wait.as_secs().max(1).into());
        }
        res
    }
}

pub fn error(status: StatusCode, reason: &str) -> Reject {
    Reject(status, reason.to_string(), None)
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client")
    })
}

pub fn bearer(headers: &HeaderMap) -> Result<String, Reject> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "missing bearer token"))
}

static VERIFIER: OnceLock<Option<JwtVerifier>> = OnceLock::new();

/// Without a verifier every bearer goes to GoTrue, as before; with one, only
/// tokens this service could have been issued do.
pub fn init_verifier() -> Option<JwtVerifier> {
    VERIFIER.get_or_init(JwtVerifier::from_env).clone()
}

/// GoTrue answers for any token that merely decodes, two round trips each and
/// nothing cached on failure, so an unsigned token minted per request was a
/// free amplifier. The signature is checked here first; GoTrue still runs
/// after it, because it is what knows a session was revoked.
async fn check_signature(verifier: Option<&JwtVerifier>, token: &str) -> Result<(), Reject> {
    let Some(verifier) = verifier else {
        return Ok(());
    };
    match verifier.verify_refreshed::<Value>(token).await {
        Ok(_) => Ok(()),
        Err(VerifyError::Expired) => Err(error(StatusCode::UNAUTHORIZED, "token expired")),
        Err(VerifyError::Fetch(e)) => {
            warn!(error = %e, "jwks unavailable");
            Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                "authentication unavailable",
            ))
        }
        Err(_) => Err(error(StatusCode::UNAUTHORIZED, "invalid token")),
    }
}

pub async fn authenticate(headers: &HeaderMap) -> Result<std::sync::Arc<TokenInfo>, Reject> {
    let token = bearer(headers)?;
    let token = token.as_str();
    check_signature(VERIFIER.get().and_then(Option::as_ref), token).await?;
    let cache = get_jwt_cache().ok_or_else(|| {
        warn!("jwt cache not initialized");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "authentication unavailable",
        )
    })?;
    cache.verify_and_cache(token).await.map_err(|e| match e {
        JwtCacheError::TokenExpired => error(StatusCode::UNAUTHORIZED, "token expired"),
        JwtCacheError::InvalidToken(_) => error(StatusCode::UNAUTHORIZED, "invalid token"),
        other => {
            warn!(error = %other, "jwt verification failed");
            error(StatusCode::UNAUTHORIZED, "authentication failed")
        }
    })
}

/// A session JWT, or a KBVE API key carrying `scope` (`mail:read`,
/// `mail:send`). The database decides whether a key is live; see
/// `jedi::api_key`.
pub async fn authenticate_for(
    headers: &HeaderMap,
    scope: &str,
) -> Result<std::sync::Arc<TokenInfo>, Reject> {
    authenticate_key(headers, scope, false, true).await
}

/// A second scope on a request already counted by another `authenticate_*`.
pub async fn require_scope(headers: &HeaderMap, scope: &str) -> Result<(), Reject> {
    authenticate_key(headers, scope, false, false)
        .await
        .map(drop)
}

/// For a write made with the service key: a key is checked against the
/// database every time, so one revoked a moment ago cannot still send.
pub async fn authenticate_fresh_for(
    headers: &HeaderMap,
    scope: &str,
) -> Result<std::sync::Arc<TokenInfo>, Reject> {
    authenticate_key(headers, scope, true, true).await
}

async fn authenticate_key(
    headers: &HeaderMap,
    scope: &str,
    fresh: bool,
    count: bool,
) -> Result<std::sync::Arc<TokenInfo>, Reject> {
    let token = bearer(headers)?;
    if !is_api_key(&token) {
        return authenticate(headers).await;
    }
    let check = match (fresh, count) {
        (true, _) => Check::Fresh,
        (false, true) => Check::Cached,
        (false, false) => Check::Uncounted,
    };
    key_auth::authenticate_key(headers, &token, scope, check)
        .await
        .map_err(|r| {
            Reject(
                StatusCode::from_u16(r.status).unwrap_or(StatusCode::UNAUTHORIZED),
                r.reason.into(),
                r.retry_after,
            )
        })
}

pub struct Supabase {
    url: String,
    service_key: String,
    anon_key: String,
}

pub fn supabase() -> Result<Supabase, Reject> {
    let url = std::env::var("SUPABASE_URL").map_err(|_| {
        warn!("SUPABASE_URL not configured");
        error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
    })?;
    let service_key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").map_err(|_| {
        warn!("SUPABASE_SERVICE_ROLE_KEY not configured");
        error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
    })?;
    let anon_key = std::env::var("SUPABASE_ANON_KEY").map_err(|_| {
        warn!("SUPABASE_ANON_KEY not configured");
        error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
    })?;
    Ok(Supabase {
        url,
        service_key,
        anon_key,
    })
}

pub async fn rpc(db: &Supabase, name: &str, payload: Value) -> Result<Value, Reject> {
    let result = http_client()
        .post(format!("{}/rest/v1/rpc/{name}", db.url))
        .header("apikey", &db.service_key)
        .bearer_auth(&db.service_key)
        .json(&payload)
        .send()
        .await
        .and_then(|r| r.error_for_status());
    let response = match result {
        Ok(r) => r,
        Err(e) => {
            warn!(rpc = name, error = %e, "supabase rpc failed");
            return Err(error(StatusCode::BAD_GATEWAY, "mail store error"));
        }
    };
    response.json().await.map_err(|e| {
        warn!(rpc = name, error = %e, "supabase rpc returned invalid json");
        error(StatusCode::BAD_GATEWAY, "mail store error")
    })
}

/// Reads go to PostgREST as the user, never as the service key.
///
/// The read functions take no owner parameter: they derive the mailbox from
/// `auth.uid()`, which is the `sub` of the token PostgREST verified. So there
/// is no id for this service to derive wrongly, and the service key -- held by
/// every other workload in the cluster -- cannot call them at all, because it
/// carries no `sub` to be anyone.
pub async fn rpc_as_user(
    db: &Supabase,
    name: &str,
    payload: Value,
    token: &str,
) -> Result<Value, Reject> {
    // A key is not a JWT: PostgREST runs as anon and the function asks
    // apikeys.caller() for the key's owner from the header.
    let request = http_client()
        .post(format!("{}/rest/v1/rpc/{name}", db.url))
        .header("apikey", &db.anon_key);
    let request = if is_api_key(token) {
        request.bearer_auth(&db.anon_key).header(KEY_HEADER, token)
    } else {
        request.bearer_auth(token)
    };
    let response = request.json(&payload).send().await.map_err(|e| {
        warn!(rpc = name, error = %e, "supabase rpc failed");
        error(StatusCode::BAD_GATEWAY, "mail store error")
    })?;

    // A token this service accepted can still be refused downstream -- expiry
    // between the two checks, or a grant that does not cover the caller. That
    // is the user's 401, not a bad gateway.
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        warn!(rpc = name, %status, "supabase rejected the caller's token");
        return Err(error(StatusCode::UNAUTHORIZED, "authentication failed"));
    }
    if !status.is_success() {
        warn!(rpc = name, %status, "supabase rpc returned an error status");
        return Err(error(StatusCode::BAD_GATEWAY, "mail store error"));
    }

    response.json().await.map_err(|e| {
        warn!(rpc = name, error = %e, "supabase rpc returned invalid json");
        error(StatusCode::BAD_GATEWAY, "mail store error")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SECRET: &[u8] = b"test-secret-at-least-32-bytes-long!!";

    fn verifier() -> JwtVerifier {
        JwtVerifier::new("http://127.0.0.1:9/unused", Some(SECRET), None, None)
    }

    fn token(key: &[u8], exp_offset: i64) -> String {
        let claims = json!({
            "sub": "00000000-0000-4000-8000-000000000001",
            "role": "authenticated",
            "exp": chrono_now() + exp_offset,
        });
        jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(key).unwrap(),
        )
        .unwrap()
    }

    fn chrono_now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    #[tokio::test]
    async fn only_a_token_we_could_have_issued_reaches_gotrue() {
        let v = verifier();
        assert!(check_signature(Some(&v), &token(SECRET, 600)).await.is_ok());
        for bad in [
            token(b"someone-elses-secret-32-bytes-long!!", 600),
            "e30.eyJleHAiOjk5OTk5OTk5OTl9.sig".to_string(),
            "not-a-jwt".to_string(),
        ] {
            let Err(Reject(status, ..)) = check_signature(Some(&v), &bad).await else {
                panic!("{bad} passed");
            };
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let Err(Reject(status, reason, _)) = check_signature(Some(&v), &token(SECRET, -600)).await
        else {
            panic!("an expired token passed");
        };
        assert_eq!(
            (status, reason.as_str()),
            (StatusCode::UNAUTHORIZED, "token expired")
        );
    }

    #[tokio::test]
    async fn without_a_verifier_gotrue_decides() {
        assert!(check_signature(None, "not-a-jwt").await.is_ok());
    }

    /// PostgREST stand-in that echoes the auth headers it was sent.
    async fn echo_postgrest() -> String {
        use axum::{Router, routing::post};
        let app = Router::new().route(
            "/rest/v1/rpc/{name}",
            post(|headers: HeaderMap| async move {
                let get = |h: &str| {
                    headers
                        .get(h)
                        .map(|v| v.to_str().unwrap().to_string())
                        .unwrap_or_default()
                };
                Json(json!({
                    "authorization": get("authorization"),
                    "key": get(KEY_HEADER),
                    "apikey": get("apikey"),
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    fn db(url: String) -> Supabase {
        Supabase {
            url,
            service_key: "service".into(),
            anon_key: "anon".into(),
        }
    }

    #[tokio::test]
    async fn a_key_reaches_the_database_in_its_header_never_as_a_bearer() {
        let db = db(echo_postgrest().await);
        let key = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let sent = rpc_as_user(&db, "herbmail_inbox_list", json!({}), key)
            .await
            .unwrap();
        assert_eq!(sent["key"], key);
        assert_eq!(sent["authorization"], "Bearer anon");
        assert_eq!(sent["apikey"], "anon");
    }

    #[tokio::test]
    async fn a_session_still_reaches_the_database_as_its_bearer() {
        let db = db(echo_postgrest().await);
        let sent = rpc_as_user(&db, "herbmail_inbox_list", json!({}), "eyJ.session.jwt")
            .await
            .unwrap();
        assert_eq!(sent["authorization"], "Bearer eyJ.session.jwt");
        assert_eq!(sent["key"], "");
    }

    #[tokio::test]
    async fn a_key_without_a_resolver_is_unavailable_not_a_guess() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            "Bearer kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                .parse()
                .unwrap(),
        );
        let Err(Reject(status, ..)) = authenticate_for(&headers, "mail:read").await else {
            panic!("a key passed with no resolver");
        };
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }
}
