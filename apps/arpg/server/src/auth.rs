//! Local Supabase JWT verification for the arpg server, over the shared jedi
//! JWKS verifier. The HS256 secret is optional: GoTrue signs sessions ES256.

use std::sync::Arc;

use simgrid::auth::{TokenVerifier, VerifiedUser};

pub struct JwksVerifier {
    inner: jedi::jwks::JwtVerifier,
}

#[async_trait::async_trait]
impl TokenVerifier for JwksVerifier {
    async fn verify(&self, token: &str) -> Result<VerifiedUser, String> {
        if token.is_empty() {
            return Err("missing session token".into());
        }
        let claims: simgrid::auth::SupabaseClaims = self
            .inner
            .verify_refreshed(token)
            .await
            .map_err(|e| e.to_string())?;
        if claims.kbve_username.is_empty() {
            return Err("token missing kbve_username".into());
        }
        Ok(VerifiedUser {
            sub: claims.sub,
            kbve_username: claims.kbve_username,
        })
    }
}

/// `None` without a JWKS URI (`SUPABASE_JWKS_URI`, else derived from
/// `SUPABASE_URL`). HS256 tokens are refused unless `SUPABASE_JWT_SECRET` is set.
pub async fn jwks_verifier() -> Option<Arc<dyn TokenVerifier>> {
    verifier_from(|k| std::env::var(k).ok()).await
}

async fn verifier_from(var: impl Fn(&str) -> Option<String>) -> Option<Arc<dyn TokenVerifier>> {
    let var = |k: &str| var(k).filter(|s| !s.trim().is_empty());
    let jwks_uri = var("SUPABASE_JWKS_URI").or_else(|| {
        let url = var("SUPABASE_URL")?;
        let base = url.trim().trim_end_matches('/');
        (!base.is_empty()).then(|| format!("{base}/auth/v1/.well-known/jwks.json"))
    })?;
    let secret = var("SUPABASE_JWT_SECRET");
    let inner = jedi::jwks::JwtVerifier::new(
        jwks_uri,
        secret.as_deref().map(str::as_bytes),
        var("SUPABASE_JWT_ISSUER"),
        None,
    );
    inner.start(std::time::Duration::from_secs(300)).await;
    Some(Arc::new(JwksVerifier { inner }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};

    // The throwaway keypair of jedi's own jwks tests.
    const ES256_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgcQKUcXyjWM4V3Gsv
hgr4Y9UmEnfYaHnLNsULig02JTKhRANCAASPauAQkujSBFsB4Du7tolD77HvIP7k
yyfz2pDnPyf9CnGecKIzKxs/kG+/eRJw5squYKKhDR+TX5jIMpMfiiVf
-----END PRIVATE KEY-----
";
    const ES256_JWKS: &str = r#"{"keys":[{"kty":"EC","crv":"P-256","x":"j2rgEJLo0gRbAeA7u7aJQ--x7yD-5Msn89qQ5z8n_Qo","y":"cZ5wojMrGz-Qb795EnDmyq5goqENH5NfmMgykx-KJV8","kid":"test-es256","alg":"ES256","use":"sig"}]}"#;
    const SECRET: &str = "legacy-shared-secret";

    async fn gotrue() -> String {
        let app = axum::Router::new().route(
            "/auth/v1/.well-known/jwks.json",
            axum::routing::get(|| async { ES256_JWKS }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        url
    }

    fn sign(alg: Algorithm, key: &EncodingKey, username: &str) -> String {
        let mut header = Header::new(alg);
        header.kid = (alg == Algorithm::ES256).then(|| "test-es256".into());
        let claims = serde_json::json!({
            "sub": "u1",
            "exp": 4102444800u64,
            "kbve_username": username,
            "user_metadata": { "kbve_username": "victim" },
        });
        encode(&header, &claims, key).unwrap()
    }

    fn es256(username: &str) -> String {
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        sign(Algorithm::ES256, &key, username)
    }

    fn hs256() -> String {
        let key = EncodingKey::from_secret(SECRET.as_bytes()).unwrap();
        sign(Algorithm::HS256, &key, "me")
    }

    async fn verifier(secret: Option<&str>) -> Arc<dyn TokenVerifier> {
        let url = gotrue().await;
        verifier_from(|k| match k {
            "SUPABASE_URL" => Some(url.clone()),
            "SUPABASE_JWT_SECRET" => secret.map(String::from),
            _ => None,
        })
        .await
        .expect("a url is enough for a verifier")
    }

    #[tokio::test]
    async fn without_the_secret_only_es256_is_admitted() {
        for secret in [None, Some("")] {
            let v = verifier(secret).await;
            assert_eq!(v.verify(&es256("me")).await.unwrap().kbve_username, "me");
            assert!(v.verify(&hs256()).await.is_err());
            assert!(v.verify("").await.is_err());
        }
    }

    #[tokio::test]
    async fn with_the_secret_both_are_admitted() {
        let v = verifier(Some(SECRET)).await;
        assert!(v.verify(&es256("me")).await.is_ok());
        assert!(v.verify(&hs256()).await.is_ok());
    }

    #[tokio::test]
    async fn a_token_with_no_username_claim_is_refused() {
        assert!(verifier(None).await.verify(&es256("")).await.is_err());
    }

    #[tokio::test]
    async fn no_url_is_no_verifier() {
        assert!(verifier_from(|_| None).await.is_none());
    }
}
