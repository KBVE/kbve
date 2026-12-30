use axum::http::{HeaderMap, header};
use serde::Deserialize;

use super::jwks::{JwtVerifier, VerifyError};

/// Set by the site's Supabase client, so a page fetch carries the session
/// without script having to attach a header.
const SB_ACCESS_TOKEN_COOKIE: &str = "sb-access-token";

fn extract_bearer_token(auth_header: &str) -> Option<&str> {
    auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
}

fn extract_cookie_value<'a>(cookie_header: &'a str, name: &str) -> Option<&'a str> {
    cookie_header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(k, v)| (k == name).then_some(v))
}

/// The bearer header wins over the cookie.
pub fn extract_request_token(headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(extract_bearer_token)
        .map(str::trim)
        .filter(|t| !t.is_empty());
    if let Some(t) = bearer {
        return Some(t.to_string());
    }

    headers
        .get(header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .and_then(|c| extract_cookie_value(c, SB_ACCESS_TOKEN_COOKIE))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceRoleError {
    #[error(transparent)]
    Invalid(#[from] VerifyError),
    #[error("role {0:?} is not service_role")]
    NotServiceRole(Option<String>),
}

#[derive(Deserialize)]
struct RoleClaims {
    role: Option<String>,
}

/// Verified locally rather than through GoTrue's `/auth/v1/user`, which
/// refuses any token without a `sub` -- and the service_role key has none.
pub async fn verify_service_role(
    verifier: &JwtVerifier,
    token: &str,
) -> Result<(), ServiceRoleError> {
    let claims: RoleClaims = verifier.verify_refreshed(token).await?;
    match claims.role.as_deref() {
        Some("service_role") => Ok(()),
        _ => Err(ServiceRoleError::NotServiceRole(claims.role)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(k.clone(), HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn the_bearer_header_wins_over_the_cookie() {
        let h = headers(&[
            (header::AUTHORIZATION, "Bearer abc"),
            (header::COOKIE, "sb-access-token=xyz"),
        ]);
        assert_eq!(extract_request_token(&h).as_deref(), Some("abc"));
    }

    #[test]
    fn the_cookie_is_found_among_others() {
        let h = headers(&[(header::COOKIE, "theme=dark; sb-access-token= xyz ;x=1")]);
        assert_eq!(extract_request_token(&h).as_deref(), Some("xyz"));
    }

    #[test]
    fn an_empty_or_foreign_credential_is_no_token() {
        assert_eq!(extract_request_token(&HeaderMap::new()), None);
        let h = headers(&[(header::AUTHORIZATION, "Bearer   ")]);
        assert_eq!(extract_request_token(&h), None);
        let h = headers(&[(header::AUTHORIZATION, "Basic abc")]);
        assert_eq!(extract_request_token(&h), None);
        let h = headers(&[(header::COOKIE, "sb-access-token=")]);
        assert_eq!(extract_request_token(&h), None);
    }

    const SECRET: &[u8] = b"service-role-test-secret";

    fn mint(secret: &[u8], claims: serde_json::Value) -> String {
        jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap()
    }

    fn exp(offset: i64) -> i64 {
        jiff::Timestamp::now().as_second() + offset
    }

    fn verifier() -> JwtVerifier {
        JwtVerifier::new("http://127.0.0.1:9/unused", Some(SECRET), None, None)
    }

    #[tokio::test]
    async fn a_service_role_key_without_a_sub_passes() {
        let token = mint(
            SECRET,
            serde_json::json!({"iss": "supabase", "role": "service_role", "exp": exp(3600)}),
        );
        assert!(verify_service_role(&verifier(), &token).await.is_ok());
    }

    #[tokio::test]
    async fn a_user_token_is_not_service_role() {
        let token = mint(
            SECRET,
            serde_json::json!({"sub": "u1", "role": "authenticated", "exp": exp(3600)}),
        );
        assert!(matches!(
            verify_service_role(&verifier(), &token).await,
            Err(ServiceRoleError::NotServiceRole(Some(r))) if r == "authenticated"
        ));
    }

    #[tokio::test]
    async fn a_token_signed_with_another_secret_is_invalid() {
        let token = mint(
            b"some-other-secret",
            serde_json::json!({"role": "service_role", "exp": exp(3600)}),
        );
        assert!(matches!(
            verify_service_role(&verifier(), &token).await,
            Err(ServiceRoleError::Invalid(_))
        ));
    }

    #[tokio::test]
    async fn an_expired_service_role_key_is_invalid() {
        let token = mint(
            SECRET,
            serde_json::json!({"role": "service_role", "exp": exp(-3600)}),
        );
        assert!(matches!(
            verify_service_role(&verifier(), &token).await,
            Err(ServiceRoleError::Invalid(VerifyError::Expired))
        ));
    }
}
