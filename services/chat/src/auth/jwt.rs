use axum::{
    extract::Request,
    http::{StatusCode, header},
    middleware::Next,
    response::IntoResponse,
};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::{Deserialize, Serialize};
use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
};

pub const SUPABASE_AUDIENCE: &str = "authenticated";
// ergo's limits.nicklen in kube/irc/manifests/ergo-configmap.yaml.
pub const MAX_NICK_LEN: usize = 32;

/// The subprotocol a chat client asks for; a browser offers its access token
/// beside it, since it cannot set headers on a WebSocket. Only this is echoed.
pub const PROTOCOL: &str = "kbve.chat";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub aud: Option<String>,
    #[serde(default)]
    pub kbve_username: Option<String>,
    pub exp: u64,
    pub iat: u64,
}

impl Claims {
    // user_metadata is writable by its own user (auth.updateUser) and ergo
    // accounts are keyed by nick, so only the hook-set kbve_username may name
    // one. A name that would need rewriting is refused, not rewritten, so two
    // usernames never land on one nick.
    pub fn irc_nick(&self) -> Option<String> {
        let name = self.kbve_username.as_deref()?;
        (!name.is_empty() && sanitize_nick(name) == name && !is_service_nick(name))
            .then(|| name.to_string())
    }

    /// Staff/elevated identities allowed to run moderation actions.
    pub fn is_staff(&self) -> bool {
        matches!(
            self.role.as_deref(),
            Some("service_role") | Some("supabase_admin")
        )
    }
}

/// Nicks our own services join on (`IRC_NICK` and its kin under `kube/`). An
/// account under one would lock its service out and speak as it.
const SERVICE_NICKS: &[&str] = &[
    "bbs-bot",
    "discordsh-bot",
    "edge-bot",
    "factorio-bot",
    "kbvebot",
    "mc-server",
    "mc-velocity",
    "palworld-bot",
];
const SERVICE_PREFIXES: &[&str] = &["edge-bot-", "guest-", "hist-", "mod-"];

fn is_service_nick(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SERVICE_NICKS.contains(&name.as_str()) || SERVICE_PREFIXES.iter().any(|p| name.starts_with(p))
}

fn sanitize_nick(raw: &str) -> String {
    let mut nick: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(MAX_NICK_LEN)
        .collect();
    if nick.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        nick.insert(0, '_');
        nick.truncate(MAX_NICK_LEN);
    }
    nick
}

/// The access token offered beside [`PROTOCOL`] among the upgrade's subprotocols.
fn offered_token(headers: &header::HeaderMap) -> Option<&str> {
    let offers = || {
        headers
            .get_all(header::SEC_WEBSOCKET_PROTOCOL)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|p| !p.is_empty())
    };
    offers()
        .any(|p| p == PROTOCOL)
        .then(|| offers().find(|p| *p != PROTOCOL))
        .flatten()
}

const COUNTED_ROUTES: [&str; 5] = ["/ws", "/webirc", "/minechat", "/gamechat", "other"];
static URL_TOKENS: [AtomicU64; COUNTED_ROUTES.len()] =
    [const { AtomicU64::new(0) }; COUNTED_ROUTES.len()];

fn count_url_token(path: &str) {
    let route = COUNTED_ROUTES
        .iter()
        .position(|r| *r == path)
        .unwrap_or(COUNTED_ROUTES.len() - 1);
    URL_TOKENS[route].fetch_add(1, Ordering::Relaxed);
}

/// Requests still signed in through the URL, by route; the form can go at zero.
pub fn metrics() -> String {
    let mut out = String::from("# TYPE irc_gateway_url_token_requests_total counter\n");
    for (route, count) in COUNTED_ROUTES.iter().zip(&URL_TOKENS) {
        let count = count.load(Ordering::Relaxed);
        out.push_str(&format!(
            "irc_gateway_url_token_requests_total{{route=\"{route}\"}} {count}\n"
        ));
    }
    out
}

/// The JWT from the Authorization header, the offered subprotocols, or `?token=`.
pub fn extract_token(req: &Request) -> Option<String> {
    // Try Authorization: Bearer <token>
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .or_else(|| offered_token(req.headers()))
        .map(String::from)
        .or_else(|| {
            // Installed clients still send it this way.
            let token = req.uri().query().and_then(|q| {
                q.split('&').find_map(|pair| {
                    let (key, value) = pair.split_once('=')?;
                    if key == "token" {
                        Some(value.to_string())
                    } else {
                        None
                    }
                })
            });
            if token.is_some() {
                count_url_token(req.uri().path());
            }
            token
        })
}

/// Process-wide accept-both verifier (HS256 + ES256/JWKS); `None` when no JWKS URI is configured.
fn shared_verifier() -> Option<&'static jedi::jwks::JwtVerifier> {
    static VERIFIER: OnceLock<Option<jedi::jwks::JwtVerifier>> = OnceLock::new();
    VERIFIER
        .get_or_init(|| {
            let jwks_uri = std::env::var("SUPABASE_JWKS_URI")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    std::env::var("SUPABASE_URL").ok().and_then(|u| {
                        let u = u.trim().trim_end_matches('/');
                        (!u.is_empty()).then(|| format!("{u}/auth/v1/.well-known/jwks.json"))
                    })
                })?;
            let secret = hs256_secret();
            let issuer = std::env::var("SUPABASE_JWT_ISSUER")
                .ok()
                .filter(|s| !s.trim().is_empty());
            let verifier = jedi::jwks::JwtVerifier::new(
                jwks_uri,
                secret.as_deref().map(str::as_bytes),
                issuer,
                Some(SUPABASE_AUDIENCE.to_string()),
            );
            let bg = verifier.clone();
            tokio::spawn(async move {
                bg.start(std::time::Duration::from_secs(300)).await;
            });
            Some(verifier)
        })
        .as_ref()
}

fn hs256_secret() -> Option<String> {
    std::env::var("JWT_SECRET")
        .ok()
        .or_else(|| std::env::var("SUPABASE_JWT_SECRET").ok())
        .filter(|s| !s.is_empty())
}

/// Validate a Supabase JWT (HS256 shared secret or ES256 via GoTrue JWKS) and return claims.
pub fn validate_token(token: &str) -> Result<Claims, StatusCode> {
    if let Some(verifier) = shared_verifier() {
        return verifier.verify::<Claims>(token).map_err(|e| {
            tracing::debug!(error = %e, "jwt rejected");
            StatusCode::UNAUTHORIZED
        });
    }

    let secret = hs256_secret().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_required_spec_claims(&["sub", "exp", "iat", "aud"]);
    validation.set_audience(&[SUPABASE_AUDIENCE]);

    let out = DecodingKey::from_secret(secret.as_bytes())
        .and_then(|key| decode::<Claims>(token, &key, &validation));
    jedi::jwks::record_verify(token, out.is_ok());
    out.map(|data| data.claims)
        .map_err(|_| StatusCode::UNAUTHORIZED)
}

pub async fn require_auth(mut req: Request, next: Next) -> impl IntoResponse {
    let token = match extract_token(&req) {
        Some(t) => t,
        None => return StatusCode::UNAUTHORIZED.into_response(),
    };

    match validate_token(&token) {
        Ok(claims) => {
            req.extensions_mut().insert(claims);
            next.run(req).await.into_response()
        }
        Err(status) => status.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serial_test::serial;
    use std::time::{SystemTime, UNIX_EPOCH};

    const TEST_SECRET: &str = "kbve-jwt-secret-for-tests";

    fn claims_with_role(role: Option<&str>) -> Claims {
        Claims {
            sub: "user-1".into(),
            email: None,
            role: role.map(str::to_string),
            aud: None,
            kbve_username: None,
            exp: 0,
            iat: 0,
        }
    }

    #[test]
    fn is_staff_only_for_elevated_roles() {
        assert!(claims_with_role(Some("service_role")).is_staff());
        assert!(claims_with_role(Some("supabase_admin")).is_staff());
        assert!(!claims_with_role(Some("authenticated")).is_staff());
        assert!(!claims_with_role(None).is_staff());
    }

    fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time before unix epoch")
            .as_secs()
    }

    fn issue(secret: &str, sub: &str, exp_offset: i64) -> String {
        issue_with_aud(secret, sub, exp_offset, Some(SUPABASE_AUDIENCE))
    }

    fn issue_with_aud(secret: &str, sub: &str, exp_offset: i64, aud: Option<&str>) -> String {
        let iat = now_secs();
        let exp = (iat as i64 + exp_offset) as u64;
        let claims = Claims {
            sub: sub.to_string(),
            email: Some(format!("{sub}@example.com")),
            role: Some("authenticated".to_string()),
            aud: aud.map(String::from),
            kbve_username: None,
            exp,
            iat,
        };
        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
        )
        .expect("encode test jwt")
    }

    fn req_with_query(query: &str) -> Request {
        Request::builder()
            .uri(format!("https://chat.kbve.com/ws?{query}"))
            .body(Body::empty())
            .expect("build request")
    }

    fn req_with_bearer(token: &str) -> Request {
        Request::builder()
            .uri("https://chat.kbve.com/ws")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("build request")
    }

    #[test]
    fn extract_token_from_authorization_header() {
        let req = req_with_bearer("abc.def.ghi");
        assert_eq!(extract_token(&req).as_deref(), Some("abc.def.ghi"));
    }

    #[test]
    fn extract_token_falls_back_to_query_param() {
        let req = req_with_query("token=qry.tok.val&other=1");
        assert_eq!(extract_token(&req).as_deref(), Some("qry.tok.val"));
    }

    #[test]
    fn extract_token_prefers_authorization_over_query() {
        let req = Request::builder()
            .uri("https://chat.kbve.com/ws?token=fromquery")
            .header(header::AUTHORIZATION, "Bearer fromheader")
            .body(Body::empty())
            .expect("build request");
        assert_eq!(extract_token(&req).as_deref(), Some("fromheader"));
    }

    fn req_offering(protocols: &[&str], query: &str) -> Request {
        let mut req = Request::builder().uri(format!("https://chat.kbve.com/ws?{query}"));
        for p in protocols {
            req = req.header(header::SEC_WEBSOCKET_PROTOCOL, *p);
        }
        req.body(Body::empty()).expect("build request")
    }

    #[test]
    fn extract_token_from_the_offered_subprotocols() {
        for offer in [
            &["kbve.chat, abc.def.ghi"][..],
            &["abc.def.ghi,kbve.chat"],
            &["kbve.chat", "abc.def.ghi"],
        ] {
            let req = req_offering(offer, "token=fromquery");
            assert_eq!(extract_token(&req).as_deref(), Some("abc.def.ghi"));
        }
    }

    #[test]
    fn extract_token_leaves_other_subprotocols_alone() {
        for offer in [
            "kbve.chat",
            "text.ircv3.net",
            "text.ircv3.net, binary.ircv3.net",
        ] {
            assert_eq!(extract_token(&req_offering(&[offer], "")), None, "{offer}");
        }
    }

    #[test]
    fn extract_token_ignores_other_query_keys() {
        let req = req_with_query("foo=bar&token=tok.123");
        assert_eq!(extract_token(&req).as_deref(), Some("tok.123"));
    }

    #[test]
    fn extract_token_returns_none_when_absent() {
        let req = Request::builder()
            .uri("https://chat.kbve.com/ws")
            .body(Body::empty())
            .expect("build request");
        assert!(extract_token(&req).is_none());
    }

    #[test]
    fn extract_token_ignores_bearer_without_space() {
        let req = Request::builder()
            .uri("https://chat.kbve.com/ws")
            .header(header::AUTHORIZATION, "Bearer")
            .body(Body::empty())
            .expect("build request");
        assert!(extract_token(&req).is_none());
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_accepts_valid_token() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        let token = issue(TEST_SECRET, "user-123", 3600);
        let claims = validate_token(&token).expect("token should validate");
        assert_eq!(claims.sub, "user-123");
        assert_eq!(claims.email.as_deref(), Some("user-123@example.com"));
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_rejects_wrong_secret() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        let token = issue("different-secret", "user-456", 3600);
        let result = validate_token(&token);
        assert_eq!(result.unwrap_err(), StatusCode::UNAUTHORIZED);
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_rejects_expired_token() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        let token = issue(TEST_SECRET, "user-789", -120);
        let result = validate_token(&token);
        assert_eq!(result.unwrap_err(), StatusCode::UNAUTHORIZED);
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_returns_500_when_secret_unset() {
        std::env::remove_var("JWT_SECRET");
        let result = validate_token("anything.at.all");
        assert_eq!(result.unwrap_err(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_rejects_garbage_input() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        assert_eq!(
            validate_token("not-a-jwt").unwrap_err(),
            StatusCode::UNAUTHORIZED,
        );
        assert_eq!(validate_token("").unwrap_err(), StatusCode::UNAUTHORIZED,);
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_accepts_supabase_audience() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        let token = issue_with_aud(TEST_SECRET, "user-aud", 3600, Some(SUPABASE_AUDIENCE));
        let claims = validate_token(&token).expect("token should validate");
        assert_eq!(claims.aud.as_deref(), Some(SUPABASE_AUDIENCE));
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_rejects_wrong_audience() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        let token = issue_with_aud(TEST_SECRET, "user-bad-aud", 3600, Some("service_role"));
        assert_eq!(
            validate_token(&token).unwrap_err(),
            StatusCode::UNAUTHORIZED,
        );
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    #[serial(jwt_env)]
    fn validate_token_rejects_missing_audience() {
        std::env::set_var("JWT_SECRET", TEST_SECRET);
        let token = issue_with_aud(TEST_SECRET, "user-no-aud", 3600, None);
        assert_eq!(
            validate_token(&token).unwrap_err(),
            StatusCode::UNAUTHORIZED,
        );
        std::env::remove_var("JWT_SECRET");
    }

    fn claims_from(json: serde_json::Value) -> Claims {
        let mut base = serde_json::json!({
            "sub": "uuid-1",
            "role": "authenticated",
            "aud": SUPABASE_AUDIENCE,
            "exp": 0,
            "iat": 0,
        });
        base.as_object_mut()
            .expect("object")
            .extend(json.as_object().expect("object").clone());
        serde_json::from_value(base).expect("claims")
    }

    fn with_username(name: &str) -> Claims {
        claims_from(serde_json::json!({ "kbve_username": name }))
    }

    #[test]
    fn irc_nick_is_the_kbve_username() {
        assert_eq!(
            with_username("h0lybyte").irc_nick().as_deref(),
            Some("h0lybyte")
        );
    }

    #[test]
    fn irc_nick_refuses_a_name_our_services_join_on() {
        for name in ["kbvebot", "MC-Server", "hist-general", "mod-ann"] {
            assert_eq!(with_username(name).irc_nick(), None, "{name}");
        }
        for name in ["modern", "mc-ann", "history", "kbvebot2"] {
            assert_eq!(with_username(name).irc_nick().as_deref(), Some(name));
        }
    }

    #[test]
    fn irc_nick_ignores_user_metadata() {
        let c = claims_from(serde_json::json!({
            "user_metadata": {
                "preferred_username": "h0lybyte",
                "user_name": "h0lybyte",
                "nickname": "h0lybyte",
                "name": "h0lybyte",
            }
        }));
        assert_eq!(c.irc_nick(), None);
    }

    #[test]
    fn irc_nick_takes_kbve_username_over_user_metadata() {
        let c = claims_from(serde_json::json!({
            "kbve_username": "fudster",
            "user_metadata": { "preferred_username": "h0lybyte" }
        }));
        assert_eq!(c.irc_nick().as_deref(), Some("fudster"));
    }

    #[test]
    fn irc_nick_is_none_without_kbve_username() {
        assert_eq!(claims_from(serde_json::json!({})).irc_nick(), None);
        assert_eq!(with_username("").irc_nick(), None);
    }

    #[test]
    fn irc_nick_refuses_a_username_sanitizing_would_change() {
        for name in ["h0ly!byte", "h0ly byte", "0xcafe", "héllo", "!!!"] {
            assert_eq!(with_username(name).irc_nick(), None, "{name}");
        }
    }

    #[test]
    fn irc_nick_refuses_a_username_truncation_would_collide() {
        let base = "a".repeat(MAX_NICK_LEN);
        assert_eq!(
            with_username(&base).irc_nick().as_deref(),
            Some(base.as_str())
        );
        assert_eq!(with_username(&format!("{base}x")).irc_nick(), None);
        assert_eq!(with_username(&format!("{base}y")).irc_nick(), None);
    }

    #[test]
    fn irc_nick_keeps_the_rest_of_the_username_charset() {
        for name in ["kbve_h0ly", "h0ly-byte", "_0xcafe"] {
            assert_eq!(with_username(name).irc_nick().as_deref(), Some(name));
        }
    }
}
