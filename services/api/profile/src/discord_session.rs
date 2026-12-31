//! `POST /api/v1/discord/session`: a Discord Activity's OAuth code in, the
//! Discord access token and a Supabase-valid HS256 JWT for the arpg server out.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::{Deserialize, Serialize};

use crate::profile::{ProfileService, TrackerRpcError};
use crate::state::AppState;

const DISCORD_API: &str = "https://discord.com/api/v10";
const JWT_TTL_SECS: u64 = 6 * 60 * 60;

pub struct SessionBridge {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    jwt_secret: String,
    discord_api: String,
}

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_default()
}

impl SessionBridge {
    /// Under the router's 10s timeout, so a hung upstream answers with its own
    /// error code rather than a bare 408.
    fn http_client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(2))
            // reqwest keeps `apikey` when a redirect changes host.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    }

    /// `None` leaves the route answering 500 "not configured".
    pub fn from_env() -> Option<Self> {
        Self::new(
            env("DISCORD_CLIENT_ID"),
            env("DISCORD_CLIENT_SECRET"),
            env("DISCORD_REDIRECT_URI"),
            env("SUPABASE_JWT_SECRET"),
            DISCORD_API.into(),
        )
    }

    fn new(
        client_id: String,
        client_secret: String,
        redirect_uri: String,
        jwt_secret: String,
        discord_api: String,
    ) -> Option<Self> {
        if client_id.is_empty() || client_secret.is_empty() || jwt_secret.is_empty() {
            return None;
        }
        Some(Self {
            http: Self::http_client(),
            client_id,
            client_secret,
            redirect_uri,
            jwt_secret,
            discord_api,
        })
    }
}

#[derive(Deserialize)]
pub struct SessionRequest {
    code: String,
}

#[derive(Serialize)]
struct SessionResponse {
    access_token: String,
    jwt: String,
    username: String,
}

#[derive(Deserialize)]
struct DiscordToken {
    access_token: String,
}

#[derive(Deserialize)]
struct DiscordUser {
    id: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    verified: Option<bool>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    global_name: Option<String>,
}

#[derive(Deserialize)]
struct GoTrueUser {
    id: String,
}

type Failure = (StatusCode, &'static str);

/// 401 is the player's Discord auth, 502/503 a retryable upstream, 500 a
/// server fault; the Activity branches on the `error` string.
fn err((status, code): Failure) -> Response {
    (status, Json(serde_json::json!({ "error": code }))).into_response()
}

pub async fn session(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SessionRequest>,
) -> Response {
    let Some(bridge) = state.discord_session.as_ref() else {
        return err((
            StatusCode::INTERNAL_SERVER_ERROR,
            "discord session bridge not configured",
        ));
    };
    let Some(db) = state.profiles.as_ref() else {
        return err((StatusCode::SERVICE_UNAVAILABLE, "database offline"));
    };
    match run(bridge, db, &req.code).await {
        Ok(r) => Json(r).into_response(),
        Err(f) => err(f),
    }
}

async fn run(
    bridge: &SessionBridge,
    db: &ProfileService,
    code: &str,
) -> Result<SessionResponse, Failure> {
    let http = &bridge.http;

    // Activities authorize without a redirect_uri, and Discord rejects an empty one.
    let mut form: Vec<(&str, &str)> = vec![
        ("client_id", bridge.client_id.as_str()),
        ("client_secret", bridge.client_secret.as_str()),
        ("grant_type", "authorization_code"),
        ("code", code),
    ];
    if !bridge.redirect_uri.is_empty() {
        form.push(("redirect_uri", bridge.redirect_uri.as_str()));
    }
    let token: DiscordToken = match http
        .post(format!("{}/oauth2/token", bridge.discord_api))
        .form(&form)
        .send()
        .await
        .and_then(|r| r.error_for_status())
    {
        Ok(r) => r
            .json()
            .await
            .map_err(|_| (StatusCode::BAD_GATEWAY, "bad token response"))?,
        Err(e) => {
            tracing::warn!(error = %e, "discord code exchange failed");
            return Err((StatusCode::UNAUTHORIZED, "discord code exchange failed"));
        }
    };

    let user: DiscordUser = match http
        .get(format!("{}/users/@me", bridge.discord_api))
        .bearer_auth(&token.access_token)
        .send()
        .await
        .and_then(|r| r.error_for_status())
    {
        Ok(r) => r
            .json()
            .await
            .map_err(|_| (StatusCode::BAD_GATEWAY, "bad user response"))?,
        Err(e) => {
            tracing::warn!(error = %e, "discord /users/@me failed");
            return Err((StatusCode::BAD_GATEWAY, "discord user fetch failed"));
        }
    };

    let linked = match db.claim_identity_by_discord_id(&user.id).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(error = %e, discord_id = %user.id, "discord profile lookup failed");
            return Err(match e {
                TrackerRpcError::Unreachable(_) => {
                    (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                }
                TrackerRpcError::Failed(_) => {
                    (StatusCode::INTERNAL_SERVER_ERROR, "profile lookup failed")
                }
            });
        }
    };

    let (user_id, username) = match linked {
        Some((uid, Some(name))) if !name.is_empty() => (uid, name),
        other => provision_user(bridge, db, &user, other.map(|(uid, _)| uid)).await?,
    };

    let exp = now_secs().saturating_add(JWT_TTL_SECS) as i64;
    let jwt =
        mint_session_jwt(&user_id, &username, bridge.jwt_secret.as_bytes(), exp).map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "session jwt mint failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "jwt mint failed")
        })?;

    Ok(SessionResponse {
        access_token: token.access_token,
        jwt,
        username,
    })
}

/// A verified Discord email, else a synthetic one keyed on the snowflake, so
/// the GoTrue create-or-get stays idempotent either way.
fn discord_email(user: &DiscordUser) -> String {
    match (&user.email, user.verified) {
        (Some(e), Some(true)) if !e.is_empty() => e.to_lowercase(),
        _ => format!("discord_{}@users.kbve.com", user.id),
    }
}

async fn provision_user(
    bridge: &SessionBridge,
    db: &ProfileService,
    user: &DiscordUser,
    existing_uid: Option<String>,
) -> Result<(String, String), Failure> {
    let user_id = match existing_uid {
        Some(uid) => uid,
        None => gotrue_create_or_get(bridge, db, &discord_email(user), &user.id).await?,
    };
    let base = user
        .global_name
        .clone()
        .or_else(|| user.username.clone())
        .unwrap_or_default();
    match db.ensure_discord_username(&user_id, &base, &user.id).await {
        Ok(name) => Ok((user_id, name)),
        Err(e) => {
            tracing::error!(error = %e, discord_id = %user.id, user_id = %user_id, "ensure_discord_username failed");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "username provisioning failed",
            ))
        }
    }
}

async fn gotrue_create_or_get(
    bridge: &SessionBridge,
    db: &ProfileService,
    email: &str,
    discord_id: &str,
) -> Result<String, Failure> {
    let supabase = db.supabase();
    let Some(gateway_key) = supabase.service_role_key.as_deref() else {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            "supabase admin not configured",
        ));
    };
    let admin_url = format!("{}/auth/v1/admin/users", supabase.url.trim_end_matches('/'));
    // The gateway takes only a registered `apikey`; GoTrue refuses that key as
    // not_admin, so the bearer is a service_role JWT signed with its own secret.
    let admin_jwt = mint_admin_jwt(bridge.jwt_secret.as_bytes()).map_err(|e| {
        tracing::error!(error = %e, "admin jwt mint failed");
        (StatusCode::INTERNAL_SERVER_ERROR, "admin jwt mint failed")
    })?;
    let body = serde_json::json!({
        "email": email,
        "email_confirm": true,
        "user_metadata": { "provider": "discord", "discord_id": discord_id },
    });
    let resp = bridge
        .http
        .post(admin_url)
        .header("apikey", gateway_key)
        .bearer_auth(&admin_jwt)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, discord_id, "gotrue admin request failed");
            (StatusCode::BAD_GATEWAY, "gotrue admin request failed")
        })?;
    let status = resp.status();
    if status.is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return serde_json::from_str::<GoTrueUser>(&txt)
            .map(|u| u.id)
            .map_err(|_| {
                tracing::error!(
                    discord_id,
                    len = txt.len(),
                    "gotrue create returned an unparseable user"
                );
                (StatusCode::BAD_GATEWAY, "bad gotrue response")
            });
    }
    if status == StatusCode::UNPROCESSABLE_ENTITY || status == StatusCode::CONFLICT {
        return match db.user_id_by_email(email).await {
            Ok(Some(id)) => Ok(id),
            Ok(None) => Err((StatusCode::INTERNAL_SERVER_ERROR, "user not found by email")),
            Err(e) => {
                tracing::error!(error = %e, "find_user_id_by_email failed");
                Err((StatusCode::INTERNAL_SERVER_ERROR, "user lookup failed"))
            }
        };
    }
    let body = resp.text().await.unwrap_or_default();
    tracing::error!(%status, discord_id, body = %body, "gotrue admin create failed");
    Err((StatusCode::BAD_GATEWAY, "gotrue admin create failed"))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The claims GoTrue's custom-access-token hook injects, which the game server checks.
#[derive(Serialize)]
struct SessionClaims<'a> {
    sub: &'a str,
    iat: i64,
    exp: i64,
    kbve_username: &'a str,
    role: &'a str,
    aud: &'a str,
}

fn mint_session_jwt(
    sub: &str,
    kbve_username: &str,
    secret: &[u8],
    exp: i64,
) -> Result<String, jsonwebtoken::errors::Error> {
    let claims = SessionClaims {
        sub,
        iat: now_secs() as i64,
        exp,
        kbve_username,
        role: "authenticated",
        aud: "authenticated",
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret)?,
    )
}

#[derive(Serialize)]
struct AdminClaims {
    role: &'static str,
    aud: &'static str,
    iss: &'static str,
    iat: i64,
    exp: i64,
}

fn mint_admin_jwt(secret: &[u8]) -> Result<String, jsonwebtoken::errors::Error> {
    let now = now_secs() as i64;
    let claims = AdminClaims {
        role: "service_role",
        aud: "authenticated",
        iss: "supabase",
        iat: now,
        exp: now.saturating_add(60),
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::Body,
        extract::Form,
        http::{HeaderMap, Request},
        routing::{get, post},
    };
    use http_body_util::BodyExt;
    use jedi::supabase::SupabaseConfig;
    use jsonwebtoken::{DecodingKey, Validation, decode};
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tower::ServiceExt;

    const SECRET: &str = "test-jwt-secret";
    const SNOWFLAKE: &str = "123456789012345678";
    const GATEWAY_KEY: &str = "service";

    #[derive(Clone)]
    struct Upstream {
        token_status: StatusCode,
        identity: Value,
        me: Value,
        /// The address an existing KBVE account holds.
        account_email: String,
        gotrue_status: StatusCode,
        gotrue_moved_to: Option<String>,
        seen: Arc<Mutex<Vec<(String, Value)>>>,
    }

    impl Upstream {
        fn new(identity: Value) -> Self {
            Self {
                token_status: StatusCode::OK,
                identity,
                me: json!({
                    "id": SNOWFLAKE,
                    "email": "Ranger@Example.com",
                    "verified": false,
                    "username": "ranger",
                    "global_name": "Ranger",
                }),
                account_email: String::new(),
                gotrue_status: StatusCode::OK,
                gotrue_moved_to: None,
                seen: Default::default(),
            }
        }

        fn saw(&self, path: &str, body: Value) {
            self.seen.lock().unwrap().push((path.into(), body));
        }

        fn calls(&self, path: &str) -> Vec<Value> {
            self.seen
                .lock()
                .unwrap()
                .iter()
                .filter(|(p, _)| p == path)
                .map(|(_, b)| b.clone())
                .collect()
        }
    }

    /// Discord, PostgREST and GoTrue on one loopback port.
    async fn serve(up: Upstream) -> String {
        let app = Router::new()
            .route(
                "/discord/oauth2/token",
                post({
                    let up = up.clone();
                    move |Form(f): Form<HashMap<String, String>>| async move {
                        up.saw("token", json!(f));
                        (up.token_status, Json(json!({"access_token": "discord-at"})))
                    }
                }),
            )
            .route(
                "/discord/users/@me",
                get({
                    let me = up.me.clone();
                    move |headers: HeaderMap| async move {
                        assert_eq!(headers["authorization"], "Bearer discord-at");
                        Json(me)
                    }
                }),
            )
            .route(
                "/rest/v1/rpc/find_claim_identity_by_discord_id",
                post({
                    let up = up.clone();
                    move |Json(b): Json<Value>| async move {
                        up.saw("claim", b);
                        Json(up.identity.clone())
                    }
                }),
            )
            .route(
                "/rest/v1/rpc/ensure_discord_username",
                post({
                    let up = up.clone();
                    move |Json(b): Json<Value>| async move {
                        up.saw("ensure", b);
                        Json(json!("ranger_7f3a"))
                    }
                }),
            )
            .route(
                "/rest/v1/rpc/find_user_id_by_email",
                post({
                    let up = up.clone();
                    move |Json(b): Json<Value>| async move {
                        let found = b["p_email"] == up.account_email.as_str();
                        up.saw("email", b);
                        Json(if found {
                            json!("existing-uid")
                        } else {
                            Value::Null
                        })
                    }
                }),
            )
            .route(
                "/auth/v1/admin/users",
                post({
                    let up = up.clone();
                    move |headers: HeaderMap, Json(b): Json<Value>| async move {
                        if headers["apikey"] != GATEWAY_KEY {
                            return StatusCode::UNAUTHORIZED.into_response();
                        }
                        if let Some(to) = up.gotrue_moved_to {
                            return (StatusCode::TEMPORARY_REDIRECT, [("location", to)])
                                .into_response();
                        }
                        let bearer = headers["authorization"].to_str().unwrap();
                        let token = bearer.strip_prefix("Bearer ").unwrap();
                        let mut v = Validation::new(Algorithm::HS256);
                        v.validate_aud = false;
                        let claims = decode::<Value>(
                            token,
                            &DecodingKey::from_secret(SECRET.as_bytes()).unwrap(),
                            &v,
                        )
                        .unwrap()
                        .claims;
                        assert_eq!(claims["role"], "service_role");
                        let taken = b["email"] == up.account_email.as_str();
                        up.saw("gotrue", b);
                        if taken {
                            return StatusCode::UNPROCESSABLE_ENTITY.into_response();
                        }
                        (up.gotrue_status, Json(json!({"id": "new-uid"}))).into_response()
                    }
                }),
            );
        listen(app).await
    }

    async fn listen(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    fn state_for(base: &str, redirect_uri: &str) -> AppState {
        AppState {
            profiles: Some(
                ProfileService::new(SupabaseConfig {
                    url: base.into(),
                    service_role_key: Some(GATEWAY_KEY.into()),
                })
                .unwrap(),
            ),
            discord_session: SessionBridge::new(
                "cid".into(),
                "csecret".into(),
                redirect_uri.into(),
                SECRET.into(),
                format!("{base}/discord"),
            ),
            ..Default::default()
        }
    }

    async fn post_code(state: AppState) -> (StatusCode, Value) {
        let req = Request::post("/api/v1/discord/session")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"code":"oauth-code"}"#))
            .unwrap();
        let res = crate::http::router(Arc::new(state))
            .oneshot(req)
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn claims(jwt: &str) -> Value {
        let mut v = Validation::new(Algorithm::HS256);
        v.set_audience(&["authenticated"]);
        decode::<Value>(
            jwt,
            &DecodingKey::from_secret(SECRET.as_bytes()).unwrap(),
            &v,
        )
        .unwrap()
        .claims
    }

    #[tokio::test]
    async fn an_unconfigured_bridge_is_500() {
        let (status, body) = post_code(AppState::default()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body,
            json!({"error": "discord session bridge not configured"})
        );
    }

    #[tokio::test]
    async fn no_database_is_503() {
        let mut state = state_for("http://127.0.0.1:9", "");
        state.profiles = None;
        let (status, body) = post_code(state).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, json!({"error": "database offline"}));
    }

    #[tokio::test]
    async fn a_refused_code_is_401() {
        let mut up = Upstream::new(json!([]));
        up.token_status = StatusCode::BAD_REQUEST;
        let base = serve(up).await;
        let (status, body) = post_code(state_for(&base, "")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body, json!({"error": "discord code exchange failed"}));
    }

    #[tokio::test]
    async fn an_unreachable_database_is_503() {
        let base = serve(Upstream::new(json!([]))).await;
        let mut state = state_for(&base, "");
        state.profiles = Some(
            ProfileService::new(SupabaseConfig {
                url: "http://127.0.0.1:9".into(),
                service_role_key: Some("service".into()),
            })
            .unwrap(),
        );
        let (status, body) = post_code(state).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, json!({"error": "database unavailable"}));
    }

    #[tokio::test]
    async fn a_linked_member_gets_a_session_for_their_username() {
        let up = Upstream::new(json!([{
            "user_id": "linked-uid",
            "github_login": null,
            "github_id": null,
            "kbve_username": "h0lybyte",
        }]));
        let base = serve(up.clone()).await;
        let (status, body) = post_code(state_for(&base, "")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["access_token"], "discord-at");
        assert_eq!(body["username"], "h0lybyte");
        let c = claims(body["jwt"].as_str().unwrap());
        assert_eq!(c["sub"], "linked-uid");
        assert_eq!(c["kbve_username"], "h0lybyte");
        assert_eq!(c["role"], "authenticated");
        assert_eq!(
            c["exp"].as_i64().unwrap() - c["iat"].as_i64().unwrap(),
            JWT_TTL_SECS as i64
        );

        let token = &up.calls("token")[0];
        assert_eq!(token["code"], "oauth-code");
        assert_eq!(token["grant_type"], "authorization_code");
        assert!(token.get("redirect_uri").is_none());
        assert_eq!(up.calls("claim"), vec![json!({"p_discord_id": SNOWFLAKE})]);
        assert!(up.calls("gotrue").is_empty());
        assert!(up.calls("ensure").is_empty());
    }

    #[tokio::test]
    async fn a_new_member_is_registered_then_named() {
        let up = Upstream::new(json!([]));
        let base = serve(up.clone()).await;
        let (status, body) = post_code(state_for(&base, "https://arpg.kbve.com")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["username"], "ranger_7f3a");
        assert_eq!(claims(body["jwt"].as_str().unwrap())["sub"], "new-uid");

        assert_eq!(
            up.calls("token")[0]["redirect_uri"],
            "https://arpg.kbve.com"
        );
        let gotrue = &up.calls("gotrue")[0];
        assert_eq!(
            gotrue["email"],
            format!("discord_{SNOWFLAKE}@users.kbve.com")
        );
        assert_eq!(gotrue["email_confirm"], true);
        assert_eq!(gotrue["user_metadata"]["discord_id"], SNOWFLAKE);
        assert_eq!(
            up.calls("ensure"),
            vec![json!({"p_user_id": "new-uid", "p_base": "Ranger", "p_discord_id": SNOWFLAKE})]
        );
    }

    #[tokio::test]
    async fn a_linked_member_without_a_name_is_named_not_registered() {
        let up = Upstream::new(json!([{"user_id": "linked-uid", "kbve_username": null}]));
        let base = serve(up.clone()).await;
        let (status, body) = post_code(state_for(&base, "")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(up.calls("gotrue").is_empty());
        assert_eq!(up.calls("ensure")[0]["p_user_id"], "linked-uid");
    }

    #[tokio::test]
    async fn an_existing_email_resolves_to_its_user() {
        let mut up = Upstream::new(json!([]));
        up.account_email = format!("discord_{SNOWFLAKE}@users.kbve.com");
        let base = serve(up.clone()).await;
        let (status, body) = post_code(state_for(&base, "")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(claims(body["jwt"].as_str().unwrap())["sub"], "existing-uid");
        assert_eq!(
            up.calls("email"),
            vec![json!({"p_email": format!("discord_{SNOWFLAKE}@users.kbve.com")})]
        );
    }

    #[tokio::test]
    async fn a_failing_gotrue_is_502() {
        let mut up = Upstream::new(json!([]));
        up.gotrue_status = StatusCode::INTERNAL_SERVER_ERROR;
        let base = serve(up).await;
        let (status, body) = post_code(state_for(&base, "")).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body, json!({"error": "gotrue admin create failed"}));
    }

    #[tokio::test]
    async fn a_redirecting_gateway_is_502_and_the_key_stays_home() {
        let asked = Arc::new(Mutex::new(Vec::<HeaderMap>::new()));
        let other = listen(Router::new().fallback({
            let asked = asked.clone();
            move |headers: HeaderMap| async move {
                asked.lock().unwrap().push(headers);
                Json(json!({"id": "elsewhere-uid"}))
            }
        }))
        .await;
        let mut up = Upstream::new(json!([]));
        up.gotrue_moved_to = Some(format!("{other}/auth/v1/admin/users"));
        let base = serve(up.clone()).await;
        let (status, body) = post_code(state_for(&base, "")).await;
        assert!(asked.lock().unwrap().is_empty());
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body, json!({"error": "gotrue admin create failed"}));
        assert!(up.calls("ensure").is_empty());
    }

    #[tokio::test]
    async fn only_a_verified_email_signs_in_to_the_account_that_holds_it() {
        let own = format!("discord_{SNOWFLAKE}@users.kbve.com");
        for (verified, email, sub) in [
            (Some(json!(true)), "ranger@example.com", "existing-uid"),
            (Some(json!(false)), own.as_str(), "new-uid"),
            (Some(Value::Null), own.as_str(), "new-uid"),
            (None, own.as_str(), "new-uid"),
        ] {
            let mut up = Upstream::new(json!([]));
            up.account_email = "ranger@example.com".into();
            let me = up.me.as_object_mut().unwrap();
            me.remove("verified");
            if let Some(v) = &verified {
                me.insert("verified".into(), v.clone());
            }
            let base = serve(up.clone()).await;
            let (status, body) = post_code(state_for(&base, "")).await;
            assert_eq!(status, StatusCode::OK, "{verified:?}: {body}");
            let c = claims(body["jwt"].as_str().unwrap());
            assert_eq!(c["sub"], sub, "{verified:?}");
            assert_eq!(up.calls("gotrue")[0]["email"], email, "{verified:?}");
            assert_eq!(up.calls("ensure")[0]["p_user_id"], sub, "{verified:?}");
            let looked_up = usize::from(sub == "existing-uid");
            assert_eq!(up.calls("email").len(), looked_up, "{verified:?}");
        }
    }

    #[test]
    fn a_verified_email_is_used_lowercased() {
        let mut u = DiscordUser {
            id: "12345".into(),
            email: Some("A@B.com".into()),
            verified: Some(true),
            username: None,
            global_name: None,
        };
        assert_eq!(discord_email(&u), "a@b.com");
        for unproven in [Some(false), None] {
            u.verified = unproven;
            assert_eq!(discord_email(&u), "discord_12345@users.kbve.com");
        }
    }

    #[test]
    fn the_admin_jwt_is_a_short_service_role() {
        let token = mint_admin_jwt(SECRET.as_bytes()).unwrap();
        let mut v = Validation::new(Algorithm::HS256);
        v.validate_aud = false;
        let c = decode::<Value>(
            &token,
            &DecodingKey::from_secret(SECRET.as_bytes()).unwrap(),
            &v,
        )
        .unwrap()
        .claims;
        assert_eq!(c["role"], "service_role");
        assert_eq!(c["iss"], "supabase");
        assert_eq!(c["exp"].as_i64().unwrap() - c["iat"].as_i64().unwrap(), 60);
    }
}
