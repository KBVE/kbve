use super::*;
use crate::config::{Environment, TenantConfig};
use axum::body::{Body, to_bytes};
use std::cell::RefCell;
use std::sync::Once;
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

const KEY: &str = "the-service-key";
const SERVICE: &str = "Valid service key required for this endpoint";
const OPERATOR: &str = "Operator token required for this endpoint";

const NEWLY_GATED: &[(&str, &str, &str)] = &[
    ("POST", "/api/Characters/AddOrUpdateCustomData", SERVICE),
    ("POST", "/api/Abilities/AddAbilityToCharacter", SERVICE),
    ("POST", "/api/Abilities/RemoveAbilityFromCharacter", SERVICE),
    ("POST", "/api/Abilities/UpdateAbilityOnCharacter", SERVICE),
    ("POST", "/api/GlobalData/AddOrUpdateGlobalDataItem", SERVICE),
    ("POST", "/api/System/ReportBuild", SERVICE),
    ("POST", "/api/Zones/AddZone", OPERATOR),
    ("GET", "/api/System/FleetStatus", OPERATOR),
    ("GET", "/api/System/Health", OPERATOR),
    ("GET", "/api/System/ActivePlayers", OPERATOR),
    ("GET", "/api/System/InstanceLog", OPERATOR),
    ("GET", "/api/System/DeploymentInfo", OPERATOR),
    ("POST", "/api/System/VerifyDeployment", OPERATOR),
];

const ALWAYS_GATED: &[(&str, &str)] = &[
    ("POST", "/api/Instance/SetZoneInstanceStatus"),
    ("POST", "/api/Instance/UpdateNumberOfPlayers"),
    ("POST", "/api/Instance/RegisterLauncher"),
    ("GET", "/api/Instance/StartInstanceLauncher"),
    ("POST", "/api/Instance/ShutDownInstanceLauncher"),
    ("POST", "/api/Instance/SpinUpServerInstance"),
    ("POST", "/api/Instance/ShutDownServerInstance"),
    ("POST", "/api/Characters/UpdateCharacterStats"),
    ("POST", "/api/Characters/UpdateAllPlayerPositions"),
    ("POST", "/api/Characters/PlayerLogout"),
    ("GET", "/api/Users"),
    ("POST", "/api/Users"),
    ("PUT", "/api/Users"),
    ("POST", "/api/System/RestartGameServer"),
    ("POST", "/api/System/RestartFleet"),
];

const UNGATED: &[(&str, &str)] = &[
    ("POST", "/api/Characters/GetCustomData"),
    ("POST", "/api/Abilities/GetAbilityBars"),
    ("GET", "/api/Abilities/GetAbilities"),
];

struct App {
    router: Router,
    guid: Uuid,
}

impl App {
    fn new(enforce: bool) -> Self {
        Self::build(enforce, false)
    }

    fn build(enforce: bool, legacy_auth: bool) -> Self {
        use argon2::password_hash::{PasswordHasher, SaltString};
        let guid = Uuid::new_v4();
        let db = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgres://u:p@127.0.0.1:1/none")
            .unwrap();
        let mut state = AppState::builder()
            .db(db)
            .tenant(TenantConfig {
                customer_guid: guid,
                slug: "test".into(),
                environment: Environment::Dev,
            })
            .authz_enforce(enforce)
            .legacy_auth(legacy_auth)
            .build()
            .unwrap();
        let salt = SaltString::from_b64("cm93cy10ZXN0LXNhbHQ").unwrap();
        let hash = argon2::Argon2::default()
            .hash_password(KEY.as_bytes(), &salt)
            .unwrap();
        Arc::get_mut(&mut state).unwrap().supabase.service_key_hash = Some(hash.to_string());
        let svc = Arc::new(OWSService::new(state.clone()));
        Self {
            router: router(state, svc),
            guid,
        }
    }

    async fn post_json(&self, path: &str, body: serde_json::Value) -> (StatusCode, String) {
        let req = Request::builder()
            .method("POST")
            .uri(path)
            .header("x-customerguid", self.guid.to_string())
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let body = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// A POST is `text/plain`, which the handler's `Json` extractor refuses with 415 before it
    /// touches anything, so reaching 415 means the gate let the call through.
    async fn call(&self, method: &str, path: &str, extra: &[(&str, &str)]) -> (StatusCode, String) {
        let content_type = if path.starts_with("/api/System/Restart") {
            "application/json"
        } else {
            "text/plain"
        };
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("x-customerguid", self.guid.to_string())
            .header("content-type", content_type);
        for (name, value) in extra {
            req = req.header(*name, *value);
        }
        let req = req.body(Body::from("{}")).unwrap();
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let body = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }
}

#[tokio::test]
async fn log_only_refuses_nothing() {
    let app = App::new(false);
    let none: &[(&str, &str)] = &[];
    let wrong: &[(&str, &str)] = &[
        ("x-service-key", "wrong"),
        ("authorization", "Bearer wrong"),
    ];
    for (method, path, _) in NEWLY_GATED {
        for extra in [none, wrong] {
            let (status, body) = app.call(method, path, extra).await;
            let expected = match *method {
                "POST" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                _ => StatusCode::OK,
            };
            assert_eq!(status, expected, "{method} {path}: {body}");
        }
    }
}

#[tokio::test]
async fn enforcing_refuses_every_newly_gated_route() {
    let app = App::new(true);
    for (method, path, message) in NEWLY_GATED {
        let (status, body) = app.call(method, path, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        assert!(body.contains(message), "{method} {path}: {body}");
    }
}

#[tokio::test]
async fn enforcing_lets_the_service_key_through_its_own_routes_only() {
    let app = App::new(true);
    for (method, path, message) in NEWLY_GATED {
        let (status, _) = app.call(method, path, &[("x-service-key", KEY)]).await;
        let passed = status != StatusCode::UNAUTHORIZED;
        assert_eq!(passed, *message == SERVICE, "{method} {path}: {status}");
    }
}

#[tokio::test]
async fn gates_that_already_enforced_ignore_the_switch() {
    for enforce in [false, true] {
        let app = App::new(enforce);
        for (method, path) in ALWAYS_GATED {
            let (status, _) = app.call(method, path, &[]).await;
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} {enforce}"
            );
        }
    }
}

#[tokio::test]
async fn sibling_reads_stay_open_when_enforcing() {
    let app = App::new(true);
    for (method, path) in UNGATED {
        let (status, _) = app.call(method, path, &[]).await;
        assert_ne!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
}

const LEGACY_OFF: &str = "email/password login is off";

fn legacy_calls() -> [(&'static str, serde_json::Value); 2] {
    [
        (
            "/api/Users/LoginAndCreateSession",
            serde_json::json!({"email": "a@b.c", "password": "pw"}),
        ),
        (
            "/api/Users/RegisterUser",
            serde_json::json!({"email": "a@b.c", "password": "pw", "firstName": "a", "lastName": "b"}),
        ),
    ]
}

#[tokio::test]
async fn legacy_login_and_register_are_refused_unless_turned_on() {
    let off = App::build(false, false);
    for (path, body) in legacy_calls() {
        let (_, resp) = off.post_json(path, body).await;
        assert!(resp.contains(LEGACY_OFF), "{path}: {resp}");
    }
    let (status, _) = off
        .post_json(legacy_calls()[0].0, legacy_calls()[0].1.clone())
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, resp) = off
        .post_json(legacy_calls()[1].0, legacy_calls()[1].1.clone())
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(resp.contains("\"success\":false"), "{resp}");

    let on = App::build(false, true);
    for (path, body) in legacy_calls() {
        let (_, resp) = on.post_json(path, body).await;
        assert!(!resp.contains(LEGACY_OFF), "{path}: {resp}");
    }
}

#[tokio::test]
async fn external_login_is_not_behind_the_legacy_switch() {
    let (_, body) = App::build(false, false)
        .post_json(
            "/api/Users/ExternalLoginAndCreateSession",
            serde_json::json!({}),
        )
        .await;
    assert!(!body.contains(LEGACY_OFF), "{body}");
    assert!(body.contains("Missing accessToken"), "{body}");
}

thread_local! {
    static LOG: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

struct ThreadLog;

impl std::io::Write for ThreadLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = LOG.try_with(|log| log.borrow_mut().extend_from_slice(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Process-wide because a thread-scoped subscriber loses events whose callsite another test's
/// thread registered first. Each `tokio::test` stays on its own thread, so the logs stay apart.
fn capture_logs() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        tracing_subscriber::fmt()
            .json()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(|| ThreadLog)
            .init();
    });
}

#[tokio::test]
async fn the_log_names_route_and_reason_but_no_credential() {
    capture_logs();
    let app = App::new(false);
    let presented = [
        ("x-service-key", "presented-key-51f0"),
        ("authorization", "Bearer presented-token-9c2e"),
    ];
    app.call("POST", "/api/Abilities/AddAbilityToCharacter", &presented)
        .await;
    app.call("POST", "/api/Zones/AddZone?key=query-secret", &presented)
        .await;
    app.call("POST", "/api/System/ReportBuild", &[]).await;

    let log = LOG.with(|log| String::from_utf8(log.take()).unwrap());
    let refusals: Vec<(String, String)> = log
        .lines()
        .filter(|l| l.contains("authz: would refuse (log-only)"))
        .map(|l| {
            let event: serde_json::Value = serde_json::from_str(l).unwrap();
            let field = |name: &str| event["fields"][name].as_str().unwrap().to_string();
            (field("route"), field("reason"))
        })
        .collect();
    let expected = [
        (
            "/api/Abilities/AddAbilityToCharacter",
            "x-service-key does not verify",
        ),
        ("/api/Zones/AddZone", "ROWS_FLEET_RESTART_TOKEN is not set"),
        ("/api/System/ReportBuild", "no x-service-key header"),
    ]
    .map(|(route, reason)| (route.to_string(), reason.to_string()));
    assert_eq!(refusals, expected);
    for secret in ["presented-key", "presented-token", "query-secret"] {
        assert!(!log.contains(secret), "{secret} in {log}");
    }
}
