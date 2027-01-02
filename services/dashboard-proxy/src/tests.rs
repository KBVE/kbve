use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query},
    http::{HeaderMap, Method, Request, StatusCode, Uri, header},
    response::IntoResponse,
    routing::{any, get, post},
};
use base64::Engine;
use http_body_util::BodyExt;
use jedi::jwks::JwtVerifier;
use jedi::jwt_cache::{JwtCache, staff_perm};
use jedi::state::sidecar::ClickHouseConfig;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::app::{Accounts, AppState, Tenant, VibeshineHost, router};
use crate::auth::Gate;
use crate::forward::{ClientOpts, Cred, Upstream, client};
use crate::policy::Svc;
use crate::reel::Reel;
use crate::schedules::Schedules;

// The pair jedi's own jwks tests sign with, and a second key that GoTrue never
// published, for tokens signed by someone else under the same kid.
const SIGNING_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgcQKUcXyjWM4V3Gsv
hgr4Y9UmEnfYaHnLNsULig02JTKhRANCAASPauAQkujSBFsB4Du7tolD77HvIP7k
yyfz2pDnPyf9CnGecKIzKxs/kG+/eRJw5squYKKhDR+TX5jIMpMfiiVf
-----END PRIVATE KEY-----
";
const FORGED_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgeY6RtVWGYILj99Ph
7WwVM3Pf5fOKOQQOngcOZkAPm4uhRANCAASVBKF96kRmL5JmBjy3yqbxW5TdLLZP
XdhvQPolm19CJ4s+F1sAubJzcCt+psucuSDODuKgBcE4Bv7dokqtJlov
-----END PRIVATE KEY-----
";
const JWKS: &str = r#"{"keys":[{"kty":"EC","crv":"P-256","x":"j2rgEJLo0gRbAeA7u7aJQ--x7yD-5Msn89qQ5z8n_Qo","y":"cZ5wojMrGz-Qb795EnDmyq5goqENH5NfmMgykx-KJV8","kid":"test-es256","alg":"ES256","use":"sig"}]}"#;
const ACCOUNT: &str = "6f1d3f3e-1d7a-4c55-9d0e-2b8f3f4a9c01";

#[path = "tests_machines.rs"]
mod machine_routes;

fn mint(sub: &str, exp_in: i64, pem: &str) -> String {
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some("test-es256".into());
    let claims = json!({
        "sub": sub,
        "aud": "authenticated",
        "role": "authenticated",
        "exp": chrono_now() + exp_in,
    });
    encode(
        &header,
        &claims,
        &EncodingKey::from_ec_pem(pem.as_bytes()).unwrap(),
    )
    .unwrap()
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn sub_of(headers: &HeaderMap) -> String {
    let token = crate::auth::bearer(headers).unwrap_or_default();
    let payload = token.split('.').nth(1).unwrap_or_default();
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .unwrap_or_default();
    let claims: Value = serde_json::from_slice(&raw).unwrap_or_default();
    claims["sub"].as_str().unwrap_or_default().to_string()
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

type Seen = Arc<Mutex<Vec<String>>>;

/// GoTrue, PostgREST and every upstream in one. Upstreams echo what reached
/// them; the wallet RPC records the bearer it was asked with.
async fn mock() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let rpc_seen = seen.clone();
    let app = Router::new()
        .route(
            "/auth/v1/.well-known/jwks.json",
            get(|| async { ([(header::CONTENT_TYPE, "application/json")], JWKS) }),
        )
        .route(
            "/auth/v1/user",
            get(|headers: HeaderMap| async move {
                Json(json!({"id": sub_of(&headers), "role": "authenticated"}))
            }),
        )
        .route(
            "/rest/v1/rpc/{function}",
            post(move |Path(function): Path<String>, headers: HeaderMap, body: String| {
                let seen = rpc_seen.clone();
                async move {
                    match function.as_str() {
                        "staff_permissions" => {
                            if sub_of(&headers) == "unknown" {
                                return StatusCode::BAD_GATEWAY.into_response();
                            }
                            let perms = match sub_of(&headers).as_str() {
                                "viewer" => staff_perm::DASHBOARD_VIEW,
                                "manager" => {
                                    staff_perm::DASHBOARD_VIEW | staff_perm::DASHBOARD_MANAGE
                                }
                                _ => 0,
                            };
                            Json(json!(perms)).into_response()
                        }
                        "proxy_wallet_get_balance" => {
                            if headers.get("apikey").and_then(|v| v.to_str().ok()) != Some("anon") {
                                return StatusCode::UNAUTHORIZED.into_response();
                            }
                            seen.lock()
                                .unwrap()
                                .push(crate::auth::bearer(&headers).unwrap_or_default().into());
                            Json(json!([{"account_id": ACCOUNT, "credits": 0}])).into_response()
                        }
                        "kbve_api_key_resolve" => {
                            let scope = serde_json::from_str::<Value>(&body).unwrap_or_default()
                                ["p_scope"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string();
                            let key = headers.get("x-kbve-key").and_then(|v| v.to_str().ok());
                            match (key, scope.as_str()) {
                                (Some("kbve_00000001_ops"), "ops:read")
                                | (Some("kbve_00000004_run"), "ops:run") => {
                                    Json(json!({"user_id": "keyholder"})).into_response()
                                }
                                (
                                    Some(
                                        "kbve_00000001_ops" | "kbve_00000002_mail"
                                        | "kbve_00000004_run",
                                    ),
                                    _,
                                ) => {
                                    (StatusCode::FORBIDDEN, Json(json!({"code": "42501"})))
                                        .into_response()
                                }
                                _ => (StatusCode::UNAUTHORIZED, Json(json!({"code": "28000"})))
                                    .into_response(),
                            }
                        }
                        _ => StatusCode::NOT_FOUND.into_response(),
                    }
                }
            }),
        )
        .route(
            "/reel/torrents",
            any(|method: Method, headers: HeaderMap, body: String| async move {
                Json(json!({
                    "method": method.as_str(),
                    "authorization": headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()),
                    "body": serde_json::from_str::<Value>(&body).unwrap_or_default(),
                }))
            }),
        )
        .route(
            "/vibeshine/api/webrtc/sessions",
            any(|method: Method| async move {
                match method {
                    Method::POST => Json(json!({"status": true, "session": {"id": ONE}})),
                    _ => Json(json!({"sessions": [
                        {"id": ONE, "width": 1280, "height": 720, "fps": 60, "bitrate_kbps": 8000, "codec": "h264", "has_remote_offer": true},
                        {"id": TWO, "width": 1280, "height": 720, "fps": 60, "bitrate_kbps": 8000, "codec": "h264", "has_remote_offer": true},
                        "not a session",
                    ]})),
                }
            }),
        )
        .route(
            &format!("/vibeshine/api/webrtc/sessions/{TWO}/answer"),
            get(|| async { Json(json!({"type": "answer", "sdp": format!("v=0\r\na={LAN_CANDIDATE}\r\n")})) }),
        )
        .route(
            &format!("/vibeshine/api/webrtc/sessions/{TWO}/ice/stream"),
            get(|| async {
                let data = json!({"candidate": LAN_CANDIDATE, "sdpMid": "0"});
                format!("id: 1\nevent: candidate\ndata: {data}\n\n")
            }),
        )
        .fallback(|method: Method, uri: Uri, headers: HeaderMap| async move {
            let hs: HashMap<String, String> = headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
                .collect();
            (
                [
                    (
                        header::SET_COOKIE,
                        "sb-access-token=stolen; Domain=.kbve.com",
                    ),
                    (header::X_FRAME_OPTIONS, "DENY"),
                ],
                Json(json!({"method": method.as_str(), "uri": uri.to_string(), "headers": hs})),
            )
        });
    (serve(app).await, seen)
}

/// GitLab's schedule API: schedule 1 is idle until played, 2 is always running,
/// 3 never shows the pipeline a play made, 4 refuses to be played.
/// Plays are recorded by schedule id.
async fn gitlab() -> (String, Seen) {
    let played: Seen = Arc::default();
    let (get_played, post_played) = (played.clone(), played.clone());
    let authed =
        |h: &HeaderMap| h.get("private-token").and_then(|v| v.to_str().ok()) == Some("gl-token");
    let reads = Router::new()
        .route(
            "/projects/1/runners",
            get(|| async {
                Json(json!([
                    {"id": 9, "description": "gmktec", "status": "online", "paused": false},
                    {"id": 8, "description": "air", "status": "offline", "paused": true},
                    {"id": 7, "description": "theirs", "is_shared": true},
                ]))
            }),
        )
        .route(
            "/runners/{id}",
            get(|Path(id): Path<u64>| async move {
                if id == 8 {
                    return StatusCode::FORBIDDEN.into_response();
                }
                Json(json!({"tag_list": ["gmktec"], "contacted_at": "2026-12-25T01:00:00Z"}))
                    .into_response()
            }),
        )
        .route(
            "/projects/1/jobs",
            get(|uri: axum::http::Uri| async move {
                let running = uri.query().unwrap_or_default().contains("running");
                Json(json!([{
                    "id": if running { 1 } else { 2 }, "name": "kbve-web-test", "ref": "main",
                    "created_at": "2026-12-25T01:00:00Z", "tag_list": ["kbve-k8s"],
                    "runner": running.then(|| json!({"id": 9})),
                }]))
            }),
        );
    let app = reads
        .route(
            "/projects/1/pipeline_schedules/{id}",
            get(move |Path(id): Path<u64>, headers: HeaderMap| async move {
                if !authed(&headers) {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                let last = match id {
                    1 if get_played.lock().unwrap().is_empty() => {
                        json!({"id": 100, "status": "success", "web_url": "https://gl/p/100"})
                    }
                    1 => json!({"id": 101, "status": "created", "web_url": "https://gl/p/101"}),
                    2 => json!({"id": 200, "status": "running", "web_url": "https://gl/p/200"}),
                    3 | 4 => {
                        json!({"id": 300, "status": "success", "web_url": "https://gl/p/300"})
                    }
                    _ => return StatusCode::NOT_FOUND.into_response(),
                };
                Json(json!({
                    "id": id, "description": format!("schedule {id}"), "cron": "0 6 * * 1",
                    "cron_timezone": "UTC", "active": true,
                    "next_run_at": "2026-12-21T06:00:00.000Z", "last_pipeline": last,
                }))
                .into_response()
            }),
        )
        .route(
            "/projects/1/pipeline_schedules/{id}/play",
            post(move |Path(id): Path<u64>, headers: HeaderMap| async move {
                if !authed(&headers) {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                post_played.lock().unwrap().push(id.to_string());
                if id == 4 {
                    return StatusCode::TOO_MANY_REQUESTS.into_response();
                }
                (StatusCode::CREATED, Json(json!({"message": "201 Created"}))).into_response()
            }),
        );
    (serve(app).await, played)
}

struct Fixture {
    state: Arc<AppState>,
    seen: Seen,
    played: Seen,
}

async fn fixture() -> Fixture {
    fixture_with(None).await
}

async fn fixture_with(clickhouse: Option<ClickHouseConfig>) -> Fixture {
    fixture_full(clickhouse, None).await
}

async fn fixture_full(
    clickhouse: Option<ClickHouseConfig>,
    prometheus: Option<crate::cluster::Prometheus>,
) -> Fixture {
    fixture_argo(clickhouse, prometheus, Argo::Mock).await
}

/// Where the fixture's Argo CD upstream points.
enum Argo {
    Mock,
    At(String),
    Off,
}

async fn fixture_argo(
    clickhouse: Option<ClickHouseConfig>,
    prometheus: Option<crate::cluster::Prometheus>,
    argo: Argo,
) -> Fixture {
    let (url, seen) = mock().await;
    let verifier = JwtVerifier::new(
        format!("{url}/auth/v1/.well-known/jwks.json"),
        None,
        None,
        Some("authenticated".into()),
    );
    verifier.refresh().await.unwrap();
    let c = || client(ClientOpts::default()).unwrap();
    let at = |slug: &str| format!("{url}/{slug}");

    let mut upstreams = HashMap::new();
    upstreams.insert(
        Svc::Workflows,
        Upstream::new(at("workflows"), Cred::Caller, c()),
    );
    upstreams.insert(
        Svc::Edge,
        Upstream::new(at("edge"), Cred::Caller, c())
            .with_header("apikey", "anon")
            .unwrap(),
    );
    upstreams.insert(
        Svc::Firecracker,
        Upstream::new(at("firecracker"), Cred::None, c()),
    );
    upstreams.insert(
        Svc::FirecrackerNet,
        Upstream::new(at("firecracker-net"), Cred::None, c()),
    );
    let argo = match argo {
        Argo::Mock => Some(at("argo")),
        Argo::At(u) => Some(u),
        Argo::Off => None,
    };
    if let Some(base) = argo {
        upstreams.insert(
            Svc::Argo,
            Upstream::new(base, Cred::Bearer("argo-token".into()), c()),
        );
    }
    upstreams.insert(Svc::Grafana, Upstream::new(at("grafana"), Cred::None, c()));
    upstreams.insert(
        Svc::Forgejo,
        Upstream::new(at("forgejo"), Cred::Bearer("forgejo-token".into()), c()),
    );
    upstreams.insert(
        Svc::Cube,
        Upstream::new(at("cube"), Cred::Bearer("cube-token".into()), c()),
    );
    upstreams.insert(
        Svc::Vm,
        Upstream::new(at("vm"), Cred::Bearer("sa-token".into()), c()),
    );
    upstreams.insert(
        Svc::Vibeshine,
        Upstream::new(at("vibeshine"), Cred::Bearer("vibeshine-token".into()), c()),
    );
    upstreams.insert(Svc::Agent, Upstream::new(at("agent"), Cred::Caller, c()));
    let mut chuckrpg = HashMap::new();
    chuckrpg.insert(
        "beta".to_string(),
        Tenant {
            api: Upstream::new(at("rows"), Cred::None, c())
                .with_header("x-customerguid", "guid-beta")
                .unwrap(),
            docs: Some(Upstream::new(at("rows-docs"), Cred::None, c())),
        },
    );

    let (gitlab_url, played) = gitlab().await;
    let state = Arc::new(AppState {
        gate: Gate::new(verifier, JwtCache::new(url.clone(), "anon".into())).with_keys(
            jedi::api_key::ApiKeyResolver::new(url.clone(), "anon".into()),
        ),
        upstreams,
        chuckrpg,
        clickhouse,
        prometheus,
        accounts: Accounts::new(&url, "anon".into(), c()),
        vibeshine_health: crate::health::Health::start(
            c(),
            &at("vibeshine"),
            Cred::Bearer("webrtc-token".into()),
            Cred::Bearer("vibeshine-token".into()),
            crate::health::EVERY,
        ),
        vibeshine_webrtc: Upstream::new(at("vibeshine"), Cred::Bearer("webrtc-token".into()), c()),
        vibeshine_open: Upstream::new(at("vibeshine"), Cred::Bearer("webrtc-token".into()), c()),
        vibeshine_open_wait: crate::VIBESHINE_IDLE,
        vibeshine_open_deadline: crate::VIBESHINE_SLOW,
        vibeshine_reach: crate::reach::Reach::new(Some("203.0.113.7".into())),
        vibeshine_sessions: crate::sessions::Sessions::default(),
        vibeshine_ghosts: crate::ghosts::Ghosts::new(crate::ghosts::WINDOW),
        vibeshine_machine: machine_routes::gmktec(machine_routes::loaded()),
        reel: Some(Reel::new(
            Upstream::new(at("reel"), Cred::Bearer("reel-token".into()), c()),
            "media-key",
        )),
        schedules: Some(
            Schedules::new(
                &gitlab_url,
                "1",
                "https://gl/kbve/workspace",
                "gl-token".into(),
                c(),
            )
            .with_allowed(
                &[
                    ("dashboard-feeds", 1),
                    ("windmill-watch", 2),
                    ("slow-start", 3),
                    ("refused", 4),
                ],
                (Duration::from_millis(10), 50),
            ),
        ),
    });
    Fixture {
        state,
        seen,
        played,
    }
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

async fn send(state: &Arc<AppState>, method: &str, uri: &str, headers: &[(&str, &str)]) -> Reply {
    send_body(state, method, uri, headers, Body::empty()).await
}

async fn send_body(
    state: &Arc<AppState>,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: Body,
) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = router(state.clone())
        .oneshot(req.body(body).unwrap())
        .await
        .unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Reply {
        status: parts.status,
        headers: parts.headers,
        body: serde_json::from_slice(&bytes).unwrap_or_default(),
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

#[tokio::test]
async fn a_failed_staff_lookup_is_try_again_not_a_refusal() {
    let f = fixture().await;
    let auth = bearer(&mint("unknown", 3600, SIGNING_PEM));
    let uri = "/dashboard/grafana/proxy/api/health";
    let r = send(&f.state, "GET", uri, &[("authorization", &auth)]).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.body["error"], "authentication unavailable");
}

#[tokio::test]
async fn every_route_answers_each_caller_as_the_plan_says() {
    let f = fixture().await;
    let callers: [(&str, Option<String>); 6] = [
        ("none", None),
        ("plain", Some(mint("plain", 3600, SIGNING_PEM))),
        ("viewer", Some(mint("viewer", 3600, SIGNING_PEM))),
        ("manager", Some(mint("manager", 3600, SIGNING_PEM))),
        ("forged", Some(mint("manager", 3600, FORGED_PEM))),
        ("expired", Some(mint("manager", -3600, SIGNING_PEM))),
    ];
    const W: &str = "/dashboard/workflows/proxy/api/w/kbve";
    let cases: Vec<(&str, String, [u16; 6])> = vec![
        ("GET", format!("{W}/scripts/list"), [401, 403, 200, 200, 401, 401]),
        ("POST", format!("{W}/jobs/run/p/f/web/poem"), [401, 403, 200, 200, 401, 401]),
        ("POST", format!("{W}/jobs/run/p/f/web/staff/x"), [401, 403, 403, 200, 401, 401]),
        ("POST", format!("{W}/jobs/run/p/u/admin/x"), [401, 403, 403, 200, 401, 401]),
        ("GET", format!("{W}/jobs/run_wait_result/p/u/admin/x"), [401, 403, 403, 200, 401, 401]),
        ("POST", format!("{W}/scripts/create"), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/edge/proxy/health".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/edge/proxy/mc".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/firecracker/proxy/vm".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/firecracker/proxy/vm/create".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/firecracker-net/proxy/vm".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/argo/proxy/api/v1/applications".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/argo/proxy/api/v1/applications/kbve/sync".into(), [401, 403, 403, 200, 401, 401]),
        ("POST", "/dashboard/cluster/v1/deployments".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/ci/schedules/list".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/ci/schedules/run".into(), [401, 403, 403, 400, 401, 401]),
        ("POST", "/dashboard/ci/runners/list".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/grafana/proxy/api/datasources/proxy/uid/prom/api/v1/query".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/grafana/proxy/api/dashboards/db".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/forgejo/proxy/api/v1/repos/search".into(), [401, 403, 200, 200, 401, 401]),
        ("DELETE", "/dashboard/forgejo/proxy/api/v1/repos/kbve/x".into(), [405, 405, 405, 405, 405, 405]),
        ("POST", "/dashboard/cube/proxy/load".into(), [401, 403, 200, 200, 401, 401]),
        ("GET", "/dashboard/vm/proxy/apis/kubevirt.io/v1/namespaces/angelscript/virtualmachines".into(), [401, 403, 200, 200, 401, 401]),
        ("PUT", "/dashboard/vm/proxy/apis/subresources.kubevirt.io/v1/namespaces/angelscript/virtualmachines/a/start".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/chuckrpg/proxy/beta/api/System/Health".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/chuckrpg/proxy/beta/api/System/Restart".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/dashboard/chuckrpg/proxy/beta/api-docs/openapi.json".into(), [401, 403, 200, 200, 401, 401]),
        ("GET", "/dashboard/firecracker/proxy/openapi.json".into(), [401, 403, 200, 200, 401, 401]),
        ("GET", "/fc/app".into(), [401, 403, 403, 200, 401, 401]),
        ("POST", "/fc/app/api/x".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/fc/public".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/fc/public/app/".into(), [200, 200, 200, 200, 200, 200]),
        ("POST", "/fc/public/app/api/x".into(), [200, 200, 200, 200, 200, 200]),
        ("GET", "/api/v1/fc/list".into(), [401, 403, 403, 200, 401, 401]),
        ("POST", "/api/v1/fc/deploy".into(), [401, 403, 403, 200, 401, 401]),
        ("GET", "/api/v1/vibeshine/status".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/api/v1/vibeshine/webrtc/sessions".into(), [401, 403, 200, 200, 401, 401]),
        ("GET", "/dashboard/vibeshine/proxy/api/apps".into(), [401, 403, 200, 200, 401, 401]),
        ("GET", "/dashboard/agent/proxy/v1/tasks".into(), [401, 403, 200, 200, 401, 401]),
        ("POST", "/dashboard/agent/proxy/v1/tasks/add".into(), [401, 403, 403, 200, 401, 401]),
        ("POST", "/dashboard/agent/proxy/v1/machine/take".into(), [404, 404, 404, 404, 404, 404]),
        ("POST", "/dashboard/vibeshine/proxy/api/apps/close".into(), [401, 403, 403, 200, 401, 401]),
        ("POST", "/dashboard/vibeshine/proxy/api/restart".into(), [401, 403, 403, 200, 401, 401]),
    ];
    let mut wrong = Vec::new();
    for (method, uri, want) in &cases {
        for ((who, token), want) in callers.iter().zip(want) {
            let auth = token.as_deref().map(bearer);
            let headers: Vec<(&str, &str)> = auth
                .as_deref()
                .map(|a| vec![("authorization", a)])
                .unwrap_or_default();
            let got = send(&f.state, method, uri, &headers).await.status.as_u16();
            if got != *want {
                wrong.push(format!("{method} {uri} as {who}: {got}, want {want}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn refusals_come_before_any_upstream() {
    let f = fixture().await;
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let auth = [("authorization", manager.as_str())];
    for (uri, want) in [
        ("/dashboard/vm/proxy/api/v1/namespaces/kbve/secrets", 404),
        ("/dashboard/edge/proxy/a/../b", 400),
        (
            "/dashboard/workflows/proxy/api/w/kbve/jobs/run/p/f/web/%2e%2e/%2e%2e/u/admin/x",
            400,
        ),
        ("/dashboard/chuckrpg/proxy/nope/api/System/Health", 404),
        ("/dashboard/kasm/proxy/x", 404),
        ("/fc/a.b", 400),
        ("/fc/public/", 400),
        ("/fc/public/../app", 400),
        ("/fc/app/%2e%2e/x", 400),
        ("/api/v1/fc/a/../b", 400),
        ("/api/v1/vibeshine/webrtc/a//b", 400),
    ] {
        assert_eq!(
            send(&f.state, "GET", uri, &auth).await.status.as_u16(),
            want,
            "{uri}"
        );
    }
    assert_eq!(
        send(&f.state, "POST", "/dashboard/clickhouse/proxy", &auth)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_cookie_or_query_token_alone_is_not_a_session() {
    let f = fixture().await;
    let token = mint("manager", 3600, SIGNING_PEM);
    let cookie =
        format!("sb-access-token={token}; dashboard_session={token}; kasm_session={token}");
    let r = send(
        &f.state,
        "GET",
        "/dashboard/edge/proxy/health",
        &[("cookie", &cookie)],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let uri = format!("/dashboard/edge/proxy/health?access_token={token}");
    assert_eq!(
        send(&f.state, "GET", &uri, &[]).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn upstreams_get_only_what_the_proxy_sends() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let auth = bearer(&viewer);
    let r = send(
        &f.state,
        "GET",
        &format!("/dashboard/argo/proxy/api/v1/applications?access_token={viewer}&a=1"),
        &[
            ("authorization", &auth),
            ("cookie", "sb-access-token=x"),
            ("x-kbve-account-id", "attacker"),
            ("x-kbve-role", "admin"),
            ("x-forwarded-for", "1.2.3.4"),
            ("apikey", "service-role"),
            ("x-webauth-user", "admin"),
            ("x-customerguid", "other"),
            ("x-keep", "1"),
        ],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["uri"], "/argo/api/v1/applications?a=1");
    let h = &r.body["headers"];
    assert_eq!(h["authorization"], "Bearer argo-token");
    assert_eq!(h["x-keep"], "1");
    for gone in [
        "cookie",
        "x-kbve-account-id",
        "x-kbve-role",
        "x-forwarded-for",
        "apikey",
        "x-webauth-user",
        "x-customerguid",
    ] {
        assert!(h.get(gone).is_none(), "{gone} reached the upstream");
    }
    assert!(r.headers.get(header::SET_COOKIE).is_none());
    assert_eq!(r.headers[header::CONTENT_SECURITY_POLICY], "sandbox");
    assert_eq!(r.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
}

#[tokio::test]
async fn windmill_and_edge_see_the_callers_own_session() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let auth = bearer(&viewer);
    let r = send(
        &f.state,
        "POST",
        "/dashboard/workflows/proxy/api/w/kbve/jobs/run/p/f/web/poem",
        &[("authorization", &auth)],
    )
    .await;
    assert_eq!(r.body["uri"], "/workflows/api/w/kbve/jobs/run/p/f/web/poem");
    assert_eq!(r.body["headers"]["authorization"], auth);

    let r = send(
        &f.state,
        "GET",
        "/dashboard/edge/proxy/health",
        &[("authorization", &auth), ("apikey", "service-role")],
    )
    .await;
    assert_eq!(r.body["headers"]["authorization"], auth);
    assert_eq!(r.body["headers"]["apikey"], "anon");
}

#[tokio::test]
async fn firecracker_net_bills_the_callers_own_account() {
    let f = fixture().await;
    let manager = mint("manager", 3600, SIGNING_PEM);
    let auth = bearer(&manager);
    let r = send(
        &f.state,
        "POST",
        "/dashboard/firecracker-net/proxy/vm/create",
        &[("authorization", &auth), ("x-kbve-account-id", "attacker")],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["headers"]["x-kbve-account-id"], ACCOUNT);
    assert!(r.body["headers"].get("authorization").is_none());
    assert_eq!(*f.seen.lock().unwrap(), vec![manager.clone()]);

    send(
        &f.state,
        "GET",
        "/dashboard/firecracker-net/proxy/vm",
        &[("authorization", &auth)],
    )
    .await;
    assert_eq!(f.seen.lock().unwrap().len(), 1, "account is looked up once");

    let r = send(
        &f.state,
        "GET",
        "/dashboard/firecracker/proxy/vm",
        &[("authorization", &auth), ("x-kbve-account-id", "attacker")],
    )
    .await;
    assert!(r.body["headers"].get("x-kbve-account-id").is_none());
}

#[tokio::test]
async fn fc_reaches_ctl_net_by_endpoint_name() {
    let f = fixture().await;
    let manager = mint("manager", 3600, SIGNING_PEM);
    let auth = bearer(&manager);

    let r = send(
        &f.state,
        "GET",
        "/fc/app/a/b?c=1",
        &[("authorization", &auth), ("x-kbve-account-id", "attacker")],
    )
    .await;
    assert_eq!(r.body["uri"], "/firecracker-net/proxy/app/a/b?c=1");
    assert!(r.body["headers"].get("x-kbve-account-id").is_none());
    assert!(r.body["headers"].get("authorization").is_none());

    let r = send(
        &f.state,
        "GET",
        "/fc/public/app/",
        &[
            ("cookie", "sb-access-token=x"),
            ("x-kbve-account-id", "attacker"),
        ],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["uri"], "/firecracker-net/public-proxy/app");
    assert!(r.body["headers"].get("cookie").is_none());
    assert!(r.body["headers"].get("x-kbve-account-id").is_none());
    assert!(r.headers.get(header::SET_COOKIE).is_none());
    assert_eq!(r.headers[header::CONTENT_SECURITY_POLICY], "sandbox");
    assert!(f.seen.lock().unwrap().is_empty());

    let r = send(
        &f.state,
        "POST",
        "/api/v1/fc/deploy",
        &[("authorization", &auth), ("x-kbve-account-id", "attacker")],
    )
    .await;
    assert_eq!(r.body["uri"], "/firecracker-net/fc/deploy");
    assert_eq!(r.body["headers"]["x-kbve-account-id"], ACCOUNT);
    assert_eq!(*f.seen.lock().unwrap(), vec![manager]);
}

#[tokio::test]
async fn vibeshine_signals_on_its_own_token_and_reports_reachability() {
    let f = fixture().await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    f.state.vibeshine_sessions.opened(ONE, "viewer").unwrap();

    let r = send(
        &f.state,
        "GET",
        &format!("/api/v1/vibeshine/webrtc/sessions/{ONE}/ice/stream?since=4"),
        &h,
    )
    .await;
    assert_eq!(
        r.body["uri"],
        format!("/vibeshine/api/webrtc/sessions/{ONE}/ice/stream?since=4")
    );
    assert_eq!(r.body["headers"]["authorization"], "Bearer webrtc-token");

    let r = send(&f.state, "GET", "/dashboard/vibeshine/proxy/api/apps", &h).await;
    assert_eq!(r.body["uri"], "/vibeshine/api/apps");
    assert_eq!(r.body["headers"]["authorization"], "Bearer vibeshine-token");

    let r = send(&f.state, "GET", "/api/v1/vibeshine/status", &h).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["reachable"], true);
    assert_eq!(r.body["upstream_status"], 200);
    assert!(r.body["latency_ms"].is_u64());
    for check in ["stream", "control"] {
        assert_eq!(r.body[check]["state"], "up");
        assert_eq!(r.body[check]["since_first_check"], true);
        assert!(r.body[check]["since"].is_u64());
    }

    let mut state = Arc::try_unwrap(f.state).ok().unwrap();
    let c = client(ClientOpts::default()).unwrap();
    let off = "http://127.0.0.1:9";
    state.vibeshine_health =
        crate::health::Health::start(c, off, Cred::None, Cred::None, crate::health::EVERY);
    let r = send(&Arc::new(state), "GET", "/api/v1/vibeshine/status", &h).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["reachable"], false);
    assert!(r.body["error"].is_string());
    assert_eq!(r.body["stream"]["state"], "unreachable");
    assert!(r.body["stream"]["down_since"].is_u64());
    let said = r.body.to_string();
    assert!(
        !said.contains("127.0.0.1") && !said.contains("://"),
        "{said}"
    );
}

#[tokio::test]
async fn the_metrics_are_served_from_the_last_check() {
    let f = fixture().await;
    f.state
        .vibeshine_health
        .now(crate::health::TIMEOUT)
        .await
        .unwrap();
    let res = router(f.state.clone())
        .oneshot(Request::get("/metrics").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "text/plain; version=0.0.4");
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let text = std::str::from_utf8(&body).unwrap();
    assert!(text.ends_with("\nvibeshine_up 1\n"), "{text}");
}

/// Session ids as Vibeshine spells them.
const ONE: &str = "0A1B2C3D-4E5F-6789-ABCD-EF0123456789";
const TWO: &str = "11111111-2222-3333-4444-555555555555";
const THREE: &str = "C3C3C3C3-0000-0000-0000-000000000000";

const LAN_CANDIDATE: &str = "candidate:1 1 udp 2122260223 192.168.1.50 55583 typ host";

#[tokio::test]
async fn vibeshine_offers_players_the_host_s_public_address_on_the_same_port() {
    let f = fixture().await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    f.state.vibeshine_sessions.opened(TWO, "viewer").unwrap();

    let r = send(
        &f.state,
        "GET",
        &format!("/api/v1/vibeshine/webrtc/sessions/{TWO}/answer"),
        &h,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    let sdp = r.body["sdp"].as_str().unwrap();
    assert!(sdp.contains(LAN_CANDIDATE));
    assert!(sdp.contains(" 203.0.113.7 55583 typ srflx raddr 192.168.1.50 rport 55583\r\n"));

    let res = router(f.state.clone())
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/vibeshine/webrtc/sessions/{TWO}/ice/stream"
                ))
                .header("authorization", &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let text =
        String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert_eq!(text.matches("event: candidate").count(), 2, "{text}");
    assert_eq!(text.matches("id: ").count(), 1, "{text}");
    assert!(text.contains("203.0.113.7 55583 typ srflx"));
}

#[tokio::test]
async fn only_the_one_who_opened_a_vibeshine_stream_signals_on_it_or_ends_it() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    const S: &str = "/api/v1/vibeshine/webrtc/sessions";
    let one = format!("{S}/{ONE}");
    let ask = async |method: &str, uri: &str, auth: &str| {
        send(&f.state, method, uri, &[("authorization", auth)]).await
    };

    let r = ask("POST", S, &viewer).await;
    assert_eq!(
        r.body["session"]["id"], ONE,
        "the reply survives being read"
    );

    for (method, uri) in [
        ("DELETE", one.clone()),
        ("POST", format!("{one}/offer")),
        ("POST", format!("{one}/ice")),
        ("GET", format!("{one}/answer")),
        ("GET", format!("{one}/ice/stream")),
    ] {
        let r = ask(method, &uri, &manager).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(r.body["error"], "This stream was opened by someone else");
    }
    for uri in [S, one.as_str()] {
        assert_eq!(
            ask("GET", uri, &manager).await.status,
            StatusCode::OK,
            "{uri}"
        );
    }
    let lower = ONE.to_lowercase();
    let mixed = format!("{}{}", &ONE[..4], &lower[4..]);
    for id in [
        format!("%3{}", &ONE[1..]),
        lower,
        mixed,
        ONE.replace('-', ""),
    ] {
        for auth in [&viewer, &manager] {
            let r = ask("POST", &format!("{S}/{id}/offer"), auth).await;
            assert_eq!(r.status, StatusCode::NOT_FOUND, "{id}");
        }
    }
    for method in ["PUT", "PATCH", "POST"] {
        let r = ask(method, &one, &viewer).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{method}");
    }

    let offer = format!("{one}/offer");
    assert_eq!(ask("POST", &offer, &viewer).await.status, StatusCode::OK);
    assert_eq!(ask("DELETE", &one, &viewer).await.status, StatusCode::OK);
}

#[tokio::test]
async fn staff_end_any_vibeshine_stream_but_only_by_asking_to() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    // THREE was opened before this proxy started, as after a restart.
    f.state.vibeshine_sessions.opened(ONE, "someone").unwrap();
    for id in [THREE, ONE] {
        let uri = format!("/api/v1/vibeshine/webrtc/sessions/{id}");
        for (method, path, staff) in [
            ("DELETE", uri.clone(), 200),
            ("POST", format!("{uri}/offer"), 403),
            ("POST", format!("{uri}/ice"), 403),
            ("GET", format!("{uri}/answer"), 403),
            ("GET", format!("{uri}/ice/stream"), 403),
        ] {
            let forced = format!("{path}?force=1");
            for (who, auth, path, want) in [
                ("viewer", &viewer, &path, 403),
                ("viewer", &viewer, &forced, 403),
                ("manager", &manager, &path, 403),
                ("manager", &manager, &forced, staff),
            ] {
                let r = send(&f.state, method, path, &[("authorization", auth)]).await;
                assert_eq!(r.status.as_u16(), want, "{who} {method} {path}");
            }
        }
        for (who, auth, want) in [("viewer", &viewer, 403), ("manager", &manager, 200)] {
            let r = send(&f.state, "GET", &uri, &[("authorization", auth)]).await;
            assert_eq!(r.status.as_u16(), want, "{who} reads {id}");
        }
    }
}

#[tokio::test]
async fn a_viewer_sees_every_stream_s_settings_but_only_their_own_ids() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    f.state.vibeshine_sessions.opened(ONE, "viewer").unwrap();
    let list = "/api/v1/vibeshine/webrtc/sessions";

    let r = send(&f.state, "GET", list, &[("authorization", &viewer)]).await;
    assert_eq!(r.status, StatusCode::OK);
    let s = r.body["sessions"].as_array().unwrap();
    assert_eq!(s[0]["id"], ONE);
    assert!(s[1].get("id").is_none(), "{s:?}");
    for one in &s[..2] {
        assert_eq!(one["width"], 1280);
        assert_eq!(one["codec"], "h264");
        assert_eq!(one["has_remote_offer"], true);
    }
    assert_eq!(s[2], "not a session");
    assert!(!r.body.to_string().contains(TWO));

    let r = send(&f.state, "GET", list, &[("authorization", &manager)]).await;
    assert_eq!(r.body["sessions"][1]["id"], TWO);
}

#[tokio::test]
async fn a_viewer_at_the_cap_opens_no_more() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    for i in 0..crate::sessions::MAX_PER_USER {
        f.state
            .vibeshine_sessions
            .opened(&format!("{i:08}-0000-0000-0000-000000000000"), "viewer")
            .unwrap();
    }
    let open = "/api/v1/vibeshine/webrtc/sessions";
    let r = send(&f.state, "POST", open, &[("authorization", &viewer)]).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let r = send(&f.state, "POST", open, &[("authorization", &manager)]).await;
    assert_eq!(r.status, StatusCode::OK, "no one else is held back");
}

/// A host whose create says `reply`, recording every call it gets.
async fn host_answering(reply: &'static str) -> (Arc<AppState>, Arc<Mutex<Vec<String>>>) {
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = calls.clone();
    let app = Router::new().fallback(move |method: Method, uri: Uri| {
        let seen = seen.clone();
        async move {
            seen.lock()
                .unwrap()
                .push(format!("{method} {}", uri.path()));
            reply
        }
    });
    let f = fixture().await;
    let mut state = Arc::try_unwrap(f.state).ok().unwrap();
    let c = client(ClientOpts::default()).unwrap();
    let url = serve(app).await;
    state.vibeshine_open = Upstream::new(url.clone(), Cred::None, c.clone());
    state.vibeshine_webrtc = Upstream::new(url, Cred::None, c);
    (Arc::new(state), calls)
}

#[tokio::test]
async fn a_stream_whose_owner_cannot_be_kept_is_ended_on_the_host() {
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    const OPEN: &str = "/api/v1/vibeshine/webrtc/sessions";

    let (state, calls) = host_answering("made one").await;
    let r = send(&state, "POST", OPEN, &h).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert_eq!(*calls.lock().unwrap(), ["POST /api/webrtc/sessions"]);

    let (state, calls) =
        host_answering(r#"{"session":{"id":"0a1b2c3d-4e5f-6789-abcd-ef0123456789"}}"#).await;
    let r = send(&state, "POST", OPEN, &h).await;
    assert_eq!(
        r.status,
        StatusCode::BAD_GATEWAY,
        "an id not in the host's spelling"
    );
    assert_eq!(calls.lock().unwrap().len(), 1);

    let (state, calls) =
        host_answering(r#"{"session":{"id":"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"}}"#).await;
    for i in 0..crate::sessions::MAX_PER_USER {
        let id = format!("{i:08}-0000-0000-0000-000000000000");
        state.vibeshine_sessions.opened(&id, "viewer").unwrap();
    }
    let r = send(&state, "POST", OPEN, &h).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        calls.lock().unwrap().is_empty(),
        "refused before the host was asked"
    );
    // The cap filled while the host was opening it.
    let made = Json(json!({"session": {"id": ONE}})).into_response();
    let r = crate::app::opened(&state, "viewer", made).await;
    assert_eq!(r.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(state.vibeshine_sessions.owner(ONE), None);
    assert_eq!(
        *calls.lock().unwrap(),
        [format!("DELETE /api/webrtc/sessions/{ONE}")]
    );

    let (state, calls) =
        host_answering(r#"{"session":{"id":"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"}}"#).await;
    let r = send(&state, "POST", OPEN, &h).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        state.vibeshine_sessions.owner(ONE).as_deref(),
        Some("viewer")
    );
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_host_that_accepts_and_says_nothing_times_out() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    let f = fixture().await;
    let mut state = Arc::try_unwrap(f.state).ok().unwrap();
    let quick = crate::vibeshine_client(None, std::time::Duration::from_millis(200)).unwrap();
    state.vibeshine_webrtc = Upstream::new(base, Cred::None, quick);
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(
        &Arc::new(state),
        "GET",
        "/api/v1/vibeshine/webrtc/sessions",
        &[("authorization", &auth)],
    )
    .await;
    assert_eq!(r.status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(r.body["error"], "vibeshine-webrtc upstream timed out");
}

#[derive(Default)]
struct FakeHost {
    offered: AtomicBool,
    calls: Mutex<Vec<String>>,
}

impl FakeHost {
    async fn called(&self, call: &str) {
        let seen = async {
            while !self.calls.lock().unwrap().iter().any(|c| c == call) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(20), seen)
            .await
            .unwrap_or_else(|_| panic!("{call} in {:?}", self.calls.lock().unwrap()));
    }
}

const OPEN: &str = "/api/v1/vibeshine/webrtc/sessions";
const SHORT: Duration = Duration::from_secs(1);

/// A host that takes `create` to open a stream, behind a proxy that waits
/// `SHORT` for an offer.
async fn with_fake_host(create: Duration) -> (Arc<AppState>, Arc<FakeHost>) {
    let host = Arc::new(FakeHost::default());
    let h = host.clone();
    let app = Router::new().fallback(move |method: Method, uri: Uri| {
        let h = h.clone();
        async move {
            let path = uri.path().trim_start_matches("/api/webrtc/sessions");
            let call = format!("{method} {path}");
            h.calls.lock().unwrap().push(call.clone());
            match call.as_str() {
                "POST " => tokio::time::sleep(create).await,
                "POST /0A1B2C3D-4E5F-6789-ABCD-EF0123456789/offer" => {
                    h.offered.store(true, Ordering::SeqCst)
                }
                _ => {}
            }
            Json(json!({"status": true, "session": {
                "id": "0A1B2C3D-4E5F-6789-ABCD-EF0123456789",
                "has_remote_offer": h.offered.load(Ordering::SeqCst),
            }}))
        }
    });
    let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
    let c = crate::vibeshine_client(None, crate::VIBESHINE_IDLE).unwrap();
    let url = serve(app).await;
    state.vibeshine_webrtc = Upstream::new(url.clone(), Cred::None, c.clone());
    state.vibeshine_open = Upstream::new(url, Cred::None, c);
    state.vibeshine_ghosts = crate::ghosts::Ghosts::new(SHORT);
    (Arc::new(state), host)
}

#[tokio::test]
async fn a_vibeshine_stream_left_without_an_offer_is_ended_on_the_host() {
    let (state, host) = with_fake_host(Duration::ZERO).await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(&state, "POST", OPEN, &[("authorization", &auth)]).await;
    assert_eq!(
        r.body["session"]["id"],
        "0A1B2C3D-4E5F-6789-ABCD-EF0123456789"
    );
    host.called("DELETE /0A1B2C3D-4E5F-6789-ABCD-EF0123456789")
        .await;
    assert_eq!(
        *host.calls.lock().unwrap(),
        [
            "POST ",
            "GET /0A1B2C3D-4E5F-6789-ABCD-EF0123456789",
            "DELETE /0A1B2C3D-4E5F-6789-ABCD-EF0123456789"
        ]
    );
}

#[tokio::test]
async fn a_vibeshine_stream_that_got_its_offer_is_never_ended() {
    let (state, host) = with_fake_host(Duration::ZERO).await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    send(&state, "POST", OPEN, &h).await;
    let r = send(
        &state,
        "POST",
        &format!("{OPEN}/0A1B2C3D-4E5F-6789-ABCD-EF0123456789/offer"),
        &h,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    host.called("GET /0A1B2C3D-4E5F-6789-ABCD-EF0123456789")
        .await;
    tokio::time::sleep(SHORT * 3).await;
    assert_eq!(
        *host.calls.lock().unwrap(),
        [
            "POST ",
            "POST /0A1B2C3D-4E5F-6789-ABCD-EF0123456789/offer",
            "GET /0A1B2C3D-4E5F-6789-ABCD-EF0123456789"
        ]
    );
}

#[tokio::test]
async fn anothers_offer_neither_reaches_a_waiting_stream_nor_keeps_it() {
    let (state, host) = with_fake_host(Duration::ZERO).await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    send(&state, "POST", OPEN, &[("authorization", &viewer)]).await;
    let r = send(
        &state,
        "POST",
        &format!("{OPEN}/{ONE}/offer"),
        &[("authorization", &manager)],
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    host.called(&format!("DELETE /{ONE}")).await;
    assert_eq!(
        *host.calls.lock().unwrap(),
        [
            "POST ".to_string(),
            format!("GET /{ONE}"),
            format!("DELETE /{ONE}")
        ]
    );
    let forgotten = async {
        while state.vibeshine_sessions.owner(ONE).is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), forgotten)
        .await
        .expect("the viewer is forgotten");
}

#[tokio::test]
async fn a_vibeshine_stream_whose_viewer_leaves_as_it_opens_is_still_ended() {
    let (state, host) = with_fake_host(SHORT).await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    tokio::select! {
        _ = send(&state, "POST", OPEN, &h) => panic!("the viewer stayed"),
        () = host.called("POST ") => {}
    }
    host.called("DELETE /0A1B2C3D-4E5F-6789-ABCD-EF0123456789")
        .await;
}

#[tokio::test]
async fn a_vibeshine_stream_opened_after_its_viewer_was_told_it_timed_out_is_ended() {
    let (state, host) = with_fake_host(SHORT).await;
    let mut state = Arc::try_unwrap(state).ok().unwrap();
    state.vibeshine_open_wait = SHORT / 10;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(&Arc::new(state), "POST", OPEN, &[("authorization", &auth)]).await;
    assert_eq!(r.status, StatusCode::GATEWAY_TIMEOUT);
    host.called("DELETE /0A1B2C3D-4E5F-6789-ABCD-EF0123456789")
        .await;
}

fn stalled() -> Body {
    use futures_util::StreamExt;
    let first = futures_util::stream::once(async { Ok::<_, std::io::Error>("{\"sdp\":") });
    Body::from_stream(first.chain(futures_util::stream::pending()))
}

#[tokio::test]
async fn a_stalled_offer_body_does_not_keep_its_stream() {
    let (state, host) = with_fake_host(Duration::ZERO).await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    send(&state, "POST", OPEN, &h).await;
    let (uri, ended) = (format!("{OPEN}/{ONE}/offer"), format!("DELETE /{ONE}"));
    tokio::select! {
        _ = send_body(&state, "POST", &uri, &h, stalled()) => {
            panic!("the stalled offer was answered first")
        }
        () = host.called(&ended) => {}
    }
    assert!(
        !host
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.ends_with("/offer"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_signalling_body_too_slow_or_too_big_is_refused() {
    let r = crate::app::read_in_time(stalled()).await.unwrap_err();
    assert_eq!(r.0, StatusCode::REQUEST_TIMEOUT);
    let big = Body::from(vec![b' '; 512 * 1024]);
    let r = crate::app::read_in_time(big).await.unwrap_err();
    assert_eq!(r.0, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn one_user_opening_many_at_once_is_held_back_and_no_one_else_is() {
    let (state, host) = with_fake_host(SHORT * 3).await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let mut opens = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let (state, auth) = (state.clone(), viewer.clone());
        opens.spawn(async move {
            send(&state, "POST", OPEN, &[("authorization", &auth)])
                .await
                .status
        });
    }
    let four = async {
        while host
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "POST ")
            .count()
            < 4
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), four)
        .await
        .unwrap();
    let r = send(&state, "POST", OPEN, &[("authorization", &viewer)]).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    let r = send(&state, "POST", OPEN, &[("authorization", &manager)]).await;
    assert_eq!(r.status, StatusCode::OK);
    while let Some(status) = opens.join_next().await {
        assert_eq!(status.unwrap(), StatusCode::OK);
    }
}

#[tokio::test]
async fn a_stream_the_reaper_cannot_watch_is_refused_and_ended() {
    let (state, calls) =
        host_answering(r#"{"session":{"id":"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"}}"#).await;
    for i in 0..crate::ghosts::MAX_WATCHED {
        let id = format!("{i:08X}-0000-0000-0000-000000000000");
        state
            .vibeshine_ghosts
            .watch(VibeshineHost(state.clone()), &id, &format!("u{i}"))
            .unwrap();
    }
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(&state, "POST", OPEN, &[("authorization", &auth)]).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(state.vibeshine_sessions.owner(ONE), None);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            "POST /api/webrtc/sessions".to_string(),
            format!("DELETE /api/webrtc/sessions/{ONE}")
        ]
    );
}

#[tokio::test]
async fn only_the_hosts_own_not_found_is_taken_for_gone() {
    use crate::ghosts::{Host, Look};
    for (code, body, want) in [
        (400, r#"{"error":"Session not found"}"#, Look::Gone),
        (400, r#"{"error":"Bad Request"}"#, Look::Unknown),
        (400, "", Look::Unknown),
        (404, r#"{"error":"Session not found"}"#, Look::Unknown),
        (
            200,
            r#"{"session":{"has_remote_offer":false}}"#,
            Look::Waiting,
        ),
        (
            200,
            r#"{"session":{"has_remote_offer":true}}"#,
            Look::Offered,
        ),
    ] {
        let code = StatusCode::from_u16(code).unwrap();
        let app = Router::new().fallback(move || async move { (code, body) });
        let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
        let c = client(ClientOpts::default()).unwrap();
        state.vibeshine_webrtc = Upstream::new(serve(app).await, Cred::None, c);
        assert_eq!(
            VibeshineHost(Arc::new(state)).look(ONE).await,
            want,
            "{code} {body}"
        );
    }
}

#[tokio::test]
async fn a_vibeshine_stream_is_ended_only_when_the_host_says_so() {
    use crate::ghosts::{End, Host};
    for (code, body, want) in [
        (200, r#"{"status":true}"#, End::Ended),
        (200, r#"{"error":"Session not found"}"#, End::Refused),
        (401, "", End::Refused),
        (500, "", End::Unclear),
    ] {
        let code = StatusCode::from_u16(code).unwrap();
        let app = Router::new().fallback(move || async move { (code, body) });
        let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
        let c = client(ClientOpts::default()).unwrap();
        state.vibeshine_webrtc = Upstream::new(serve(app).await, Cred::None, c);
        let state = Arc::new(state);
        state.vibeshine_sessions.opened(ONE, "viewer").unwrap();
        assert_eq!(
            VibeshineHost(state.clone()).end(ONE).await,
            want,
            "{code} {body}"
        );
        assert_eq!(
            state.vibeshine_sessions.owner(ONE).is_none(),
            want == End::Ended,
            "{code} {body}"
        );
    }

    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
    let c = client(ClientOpts::default()).unwrap();
    state.vibeshine_webrtc = Upstream::new(base, Cred::None, c);
    tokio::time::pause();
    assert_eq!(VibeshineHost(Arc::new(state)).end(ONE).await, End::Unclear);
}

#[tokio::test]
async fn a_vibeshine_stream_this_proxy_never_saw_opened_is_left_alone() {
    let (state, host) = with_fake_host(Duration::ZERO).await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    let theirs = "C3C3C3C3-0000-0000-0000-000000000000";
    send(&state, "GET", OPEN, &h).await;
    let r = send(&state, "POST", &format!("{OPEN}/{theirs}/offer"), &h).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    tokio::time::sleep(SHORT * 3).await;
    assert_eq!(*host.calls.lock().unwrap(), ["GET "]);
}

/// A host answering each method with its own `(status, body)`.
async fn host_by_method(answers: &'static [(&'static str, u16, &'static str)]) -> Arc<AppState> {
    let app = Router::new().fallback(move |method: Method| async move {
        let (_, code, body) = answers
            .iter()
            .find(|(m, ..)| *m == method.as_str())
            .copied()
            .unwrap_or(("", 500, ""));
        (StatusCode::from_u16(code).unwrap(), body)
    });
    let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
    let c = client(ClientOpts::default()).unwrap();
    let url = serve(app).await;
    state.vibeshine_webrtc = Upstream::new(url.clone(), Cred::None, c.clone());
    state.vibeshine_open = Upstream::new(url, Cred::None, c);
    state.vibeshine_ghosts = crate::ghosts::Ghosts::new(SHORT);
    Arc::new(state)
}

#[tokio::test]
async fn a_viewers_end_the_host_did_not_carry_out_keeps_the_stream_watched() {
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    let not_found = r#"{"error":"Session not found"}"#;
    let waiting = r#"{"session":{"has_remote_offer":false}}"#;
    for (reply, (look_code, look), ended) in [
        (not_found, (200, waiting), false),
        (not_found, (500, ""), false),
        // Its peer failed and the host dropped it, with or without the reaper.
        (not_found, (400, not_found), true),
        (r#"{"status":true}"#, (200, waiting), true),
    ] {
        let answers: &'static [(&str, u16, &str)] = Box::leak(Box::new([
            (
                "POST",
                200,
                r#"{"session":{"id":"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"}}"#,
            ),
            ("DELETE", 200, reply),
            ("GET", look_code, look),
        ]));
        let state = host_by_method(answers).await;
        assert_eq!(send(&state, "POST", OPEN, &h).await.status, StatusCode::OK);
        let r = send(&state, "DELETE", &format!("{OPEN}/{ONE}"), &h).await;
        assert_eq!(r.status, StatusCode::OK, "{reply}");
        assert_eq!(
            state.vibeshine_sessions.owner(ONE).is_none(),
            ended,
            "{reply} {look}"
        );
        assert_eq!(
            state.vibeshine_ghosts.watches(ONE),
            !ended,
            "{reply} {look}"
        );
    }
}

#[tokio::test]
async fn an_end_whose_caller_leaves_before_the_reply_still_gives_back_the_slot() {
    let app = Router::new().fallback(|method: Method| async move {
        match method {
            Method::POST => (
                StatusCode::OK,
                Body::from(r#"{"session":{"id":"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"}}"#),
            ),
            Method::DELETE => (StatusCode::OK, stalled()),
            _ => (
                StatusCode::BAD_REQUEST,
                Body::from(r#"{"error":"Session not found"}"#),
            ),
        }
    });
    let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
    let c = client(ClientOpts::default()).unwrap();
    let url = serve(app).await;
    state.vibeshine_webrtc = Upstream::new(url.clone(), Cred::None, c.clone());
    state.vibeshine_open = Upstream::new(url, Cred::None, c);
    let state = Arc::new(state);
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    assert_eq!(send(&state, "POST", OPEN, &h).await.status, StatusCode::OK);
    let uri = format!("{OPEN}/{ONE}");
    let gone = tokio::time::timeout(SHORT, send(&state, "DELETE", &uri, &h));
    assert!(gone.await.is_err(), "the reply stalls");
    let freed = async {
        while state.vibeshine_sessions.owner(ONE).is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), freed)
        .await
        .expect("the owner is let go");
    assert!(!state.vibeshine_ghosts.watches(ONE));
}

#[tokio::test]
async fn a_stream_the_host_no_longer_has_gives_back_its_owners_slot() {
    let state = host_by_method(&[
        (
            "POST",
            200,
            r#"{"session":{"id":"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"}}"#,
        ),
        ("GET", 400, r#"{"error":"Session not found"}"#),
    ])
    .await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(&state, "POST", OPEN, &[("authorization", &auth)]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        state.vibeshine_sessions.owner(ONE).as_deref(),
        Some("viewer")
    );
    let freed = async {
        while state.vibeshine_sessions.owner(ONE).is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), freed)
        .await
        .expect("the owner is let go");
    assert!(!state.vibeshine_ghosts.watches(ONE));
}

#[tokio::test]
async fn an_open_whose_reply_trickles_past_its_deadline_gives_back_its_permit() {
    let app = Router::new().fallback(|| async { stalled() });
    let mut state = Arc::try_unwrap(fixture().await.state).ok().unwrap();
    let c = crate::vibeshine_client(None, crate::VIBESHINE_SLOW).unwrap();
    state.vibeshine_open = Upstream::new(serve(app).await, Cred::None, c);
    state.vibeshine_open_deadline = SHORT;
    let state = Arc::new(state);
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = tokio::time::timeout(
        SHORT * 10,
        send(&state, "POST", OPEN, &[("authorization", &auth)]),
    )
    .await
    .expect("answered at the deadline");
    assert_eq!(r.status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(state.vibeshine_ghosts.opening_for("viewer"), 0);
}

#[tokio::test]
async fn two_opens_for_the_last_slot_do_not_both_get_it() {
    let f = fixture().await;
    for i in 0..crate::sessions::MAX_PER_USER - 1 {
        let id = format!("{i:08}-0000-0000-0000-000000000000");
        f.state.vibeshine_sessions.opened(&id, "viewer").unwrap();
    }
    let Ok(first) = crate::app::admit(&f.state, "viewer") else {
        panic!("the last slot is refused");
    };
    let Err(second) = crate::app::admit(&f.state, "viewer") else {
        panic!("a second open got the last slot");
    };
    assert_eq!(second.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(f.state.vibeshine_ghosts.opening_for("viewer"), 1);
    drop(first);
    assert!(crate::app::admit(&f.state, "viewer").is_ok());
}

#[tokio::test]
async fn chuckrpg_names_the_tenant_and_carries_its_guid() {
    let f = fixture().await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(
        &f.state,
        "GET",
        "/dashboard/chuckrpg/proxy/beta/api/System/Health",
        &[("authorization", &auth), ("x-customerguid", "other")],
    )
    .await;
    assert_eq!(r.body["uri"], "/rows/api/System/Health");
    assert_eq!(r.body["headers"]["x-customerguid"], "guid-beta");
}

#[tokio::test]
async fn the_rows_spec_alone_comes_from_the_docs_port_without_the_guid() {
    let f = fixture().await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let get = |tail: &'static str| {
        let (state, auth) = (f.state.clone(), auth.clone());
        async move {
            let uri = format!("/dashboard/chuckrpg/proxy/beta/{tail}");
            send(&state, "GET", &uri, &[("authorization", &auth)])
                .await
                .body
        }
    };
    let spec = get("api-docs/openapi.json").await;
    assert_eq!(spec["uri"], "/rows-docs/api-docs/openapi.json");
    assert!(spec["headers"].get("x-customerguid").is_none());
    assert_eq!(get("swagger-ui/").await["uri"], "/rows/swagger-ui/");
}

// The deployment mounts a 10-minute projected token; one read at start would
// go stale within the hour.
#[tokio::test]
async fn the_vm_route_sends_the_token_the_kubelet_last_wrote() {
    let f = fixture().await;
    let mut state = Arc::try_unwrap(f.state).ok().unwrap();
    let file = std::env::temp_dir().join(format!("dashboard-proxy-token-{}", std::process::id()));
    std::fs::write(&file, "first\n").unwrap();
    let vm = state.upstreams.remove(&Svc::Vm).unwrap();
    state.upstreams.insert(
        Svc::Vm,
        Upstream::new(vm.base, Cred::TokenFile(file.clone()), vm.client),
    );
    let state = Arc::new(state);
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let uri = "/dashboard/vm/proxy/apis/kubevirt.io/v1/virtualmachines";

    let r = send(&state, "GET", uri, &[("authorization", &auth)]).await;
    assert_eq!(r.body["headers"]["authorization"], "Bearer first");
    std::fs::write(&file, "rotated\n").unwrap();
    let r = send(&state, "GET", uri, &[("authorization", &auth)]).await;
    assert_eq!(r.body["headers"]["authorization"], "Bearer rotated");
    std::fs::remove_file(&file).unwrap();
}

#[tokio::test]
async fn the_typed_reads_take_staff_sessions_and_ops_keys_and_nothing_else() {
    let f = fixture().await;
    let callers: [(&str, Option<String>); 6] = [
        ("none", None),
        ("plain", Some(mint("plain", 3600, SIGNING_PEM))),
        ("viewer", Some(mint("viewer", 3600, SIGNING_PEM))),
        ("ops key", Some("kbve_00000001_ops".into())),
        ("mail key", Some("kbve_00000002_mail".into())),
        ("dead key", Some("kbve_00000003_gone".into())),
    ];
    // 503 is past the gate: the fixture has no ClickHouse.
    let typed = [401, 403, 503, 503, 403, 401];
    let cases: Vec<(String, [u16; 6])> = [
        "errors",
        "logs",
        "stats",
        "volume",
        "alerts/recent",
        "alerts/firing",
        "alerts/severity",
        "alerts/top",
        "rows/requests",
        "rows/status",
        "rows/endpoints",
        "rows/errors",
        "factorio/current",
        "factorio/snapshots",
        "factorio/players",
        "factorio/chat",
        "factorio/rotations",
        "advisor",
    ]
    .iter()
    .map(|r| (format!("/dashboard/clickhouse/v1/{r}"), typed))
    .collect();
    let mut wrong = Vec::new();
    for (uri, want) in &cases {
        for ((who, token), want) in callers.iter().zip(want) {
            let mut req = Request::builder().method("POST").uri(uri.as_str());
            if let Some(t) = token {
                req = req.header("authorization", bearer(t));
            }
            let res = router(f.state.clone())
                .oneshot(req.body(Body::from("{}")).unwrap())
                .await
                .unwrap();
            if res.status().as_u16() != *want {
                wrong.push(format!("{uri} as {who}: {}, want {want}", res.status()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A ClickHouse that answers `reply(sql)` and keeps every query it was sent.
async fn clickhouse(reply: fn(&str) -> String) -> (ClickHouseConfig, Arc<Mutex<Vec<String>>>) {
    let sent: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = sent.clone();
    let app = Router::new().route(
        "/",
        post(move |sql: String| async move {
            kept.lock().unwrap().push(sql.clone());
            reply(&sql)
        }),
    );
    let config = ClickHouseConfig {
        url: serve(app).await,
        user: "kbve_dashboard_reader".into(),
        password: "pw".into(),
        database: "observability".into(),
    };
    (config, sent)
}

async fn post_as(state: &Arc<AppState>, uri: &str, body: &str) -> (StatusCode, Value) {
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let res = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("authorization", viewer)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn advisor_reads_the_last_two_runs_of_advisor_lints() {
    let (ch, sent) = clickhouse(|sql| {
        if sql.contains("HAVING count() = 1") {
            "{\"change\":\"cleared\",\"lint\":\"auth_rls_initplan\",\"level\":\"WARN\",\"cache_key\":\"k\",\"detail\":\"d\"}\n".into()
        } else if sql.contains("arrayJoin(categories)") {
            "{\"level\":\"ERROR\",\"category\":\"SECURITY\",\"lints\":3}\n".into()
        } else {
            "{\"run_at\":\"2026-11-18 06:17:00.000\"}\n{\"run_at\":\"2026-11-18 00:17:00.000\"}\n".into()
        }
    })
    .await;
    let f = fixture_with(Some(ch)).await;
    let (status, body) = post_as(&f.state, "/dashboard/clickhouse/v1/advisor", "{}").await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({
            "runs": ["2026-11-18 06:17:00.000", "2026-11-18 00:17:00.000"],
            "counts": [{"level": "ERROR", "category": "SECURITY", "lints": 3}],
            "changes": [{"change": "cleared", "lint": "auth_rls_initplan", "level": "WARN", "cache_key": "k", "detail": "d"}],
        })
    );
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 3);
    for sql in sent.iter() {
        assert!(
            sql.split("FROM ")
                .skip(1)
                .all(|f| ["advisor.lints", "(", "runs)"]
                    .iter()
                    .any(|t| f.starts_with(t))),
            "{sql}"
        );
    }
}

#[tokio::test]
async fn a_read_asks_for_numbers_and_refuses_a_row_off_contract() {
    let (ch, sent) = clickhouse(|sql| {
        if sql.contains("severity,") {
            "{\"severity\":\"critical\",\"distinct_alerts\":3,\"total_events\":19,\"firing_events\":4,\"resolved_events\":1}\n".into()
        } else {
            "{\"alertname\":\"X\",\"distinct_instances\":\"2\",\"total_events\":6,\"firing_events\":4}\n".into()
        }
    })
    .await;
    let f = fixture_with(Some(ch)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/clickhouse/v1/alerts/severity",
        r#"{"minutes":30}"#,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["count"], 1);
    assert_eq!(body["rows"][0]["firing_events"], 4);
    let (status, body) = post_as(&f.state, "/dashboard/clickhouse/v1/alerts/top", "{}").await;
    assert_eq!(
        (status.as_u16(), body["error"].as_str()),
        (502, Some("clickhouse row off contract"))
    );
    let (status, _) = post_as(
        &f.state,
        "/dashboard/clickhouse/v1/alerts/top",
        r#"{"minutes":"x"}"#,
    )
    .await;
    assert_eq!(status, 400);
    let sent = sent.lock().unwrap();
    assert!(sent[0].contains("INTERVAL 30 MINUTE"), "{}", sent[0]);
    assert!(
        sent.iter()
            .all(|q| q.contains("output_format_json_quote_64bit_integers = 0"))
    );
}

#[tokio::test]
async fn a_hostile_filter_reaches_clickhouse_only_as_a_parameter() {
    type Asked = (HashMap<String, String>, String);
    let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
    let kept = asked.clone();
    let app = Router::new().route(
        "/",
        post(
            move |Query(args): Query<HashMap<String, String>>, sql: String| async move {
                kept.lock().unwrap().push((args, sql));
                ""
            },
        ),
    );
    let ch = ClickHouseConfig {
        url: serve(app).await,
        user: "kbve_dashboard_reader".into(),
        password: "pw".into(),
        database: "observability".into(),
    };
    let f = fixture_with(Some(ch)).await;
    let hostile = "x' OR 1=1 --";
    let cases = [
        ("errors", "pod_namespace"),
        ("logs", "pod_namespace"),
        ("volume", "pod_namespace"),
        ("factorio/chat", "server_id"),
        ("factorio/rotations", "server_id"),
    ];
    for (read, field) in cases {
        let (status, body) = post_as(
            &f.state,
            &format!("/dashboard/clickhouse/v1/{read}"),
            &json!({ field: hostile }).to_string(),
        )
        .await;
        assert_eq!(status, 200, "{read}: {body}");
        let (args, sql) = asked.lock().unwrap().pop().unwrap();
        assert_eq!(args[&format!("param_{field}")], hostile, "{read}");
        assert!(sql.contains(&format!("{{{field}:String}}")), "{sql}");
        assert!(!sql.contains("1=1"), "{sql}");
    }
}

#[tokio::test]
async fn reel_routes_answer_each_caller_as_axum_did() {
    let f = fixture().await;
    let callers: [(&str, Option<String>); 5] = [
        ("none", None),
        ("plain", Some(mint("plain", 3600, SIGNING_PEM))),
        ("viewer", Some(mint("viewer", 3600, SIGNING_PEM))),
        ("forged", Some(mint("manager", 3600, FORGED_PEM))),
        ("expired", Some(mint("manager", -3600, SIGNING_PEM))),
    ];
    let cases: [(&str, &str, [u16; 5]); 9] = [
        ("GET", "/api/v1/reel/status", [401, 403, 200, 401, 401]),
        ("GET", "/api/v1/reel/torrents", [401, 403, 200, 401, 401]),
        ("GET", "/api/v1/reel/search?q=x", [401, 403, 200, 401, 401]),
        (
            "DELETE",
            "/api/v1/reel/torrents/abc",
            [401, 403, 200, 401, 401],
        ),
        ("GET", "/api/v1/reel/media-token", [401, 403, 200, 401, 401]),
        (
            "GET",
            "/api/v1/reel/billing/queue",
            [404, 404, 404, 404, 404],
        ),
        (
            "POST",
            "/api/v1/reel/torrents/abc/billing/settle",
            [404, 404, 404, 404, 404],
        ),
        ("POST", "/api/v1/reel/torrents/", [404, 404, 404, 404, 404]),
        (
            "GET",
            "/api/v1/reel/torrents/a/../b",
            [400, 400, 400, 400, 400],
        ),
    ];
    let mut wrong = Vec::new();
    for (method, uri, want) in &cases {
        for ((who, token), want) in callers.iter().zip(want) {
            let auth = token.as_deref().map(bearer);
            let headers: Vec<(&str, &str)> = auth
                .as_deref()
                .map(|a| vec![("authorization", a)])
                .unwrap_or_default();
            let got = send(&f.state, method, uri, &headers).await.status.as_u16();
            if got != *want {
                wrong.push(format!("{method} {uri} as {who}: {got}, want {want}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn a_media_token_reads_by_header_query_or_cookie_and_never_writes() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let minted = send(
        &f.state,
        "GET",
        "/api/v1/reel/media-token",
        &[("authorization", &viewer)],
    )
    .await;
    assert_eq!(minted.body["exp"], crate::reel::MEDIA_TTL_SECS);
    let tok = minted.body["token"].as_str().unwrap().to_string();
    assert!(tok.starts_with("rmt."));

    const PLAY: &str = "/api/v1/reel/torrents/abc/play/k/master.m3u8";
    let by_query = send(
        &f.state,
        "GET",
        &format!("{PLAY}?access_token={tok}&x=1"),
        &[],
    )
    .await;
    assert_eq!(by_query.status, StatusCode::OK);
    assert_eq!(
        by_query.body["uri"],
        "/reel/torrents/abc/play/k/master.m3u8?x=1"
    );
    assert_eq!(
        by_query.body["headers"]["authorization"],
        "Bearer reel-token"
    );
    assert!(by_query.body["headers"].get("cookie").is_none());

    let cookie = format!("reel_media_token={tok}");
    assert_eq!(
        send(&f.state, "GET", PLAY, &[("cookie", &cookie)])
            .await
            .status,
        StatusCode::OK
    );
    let header = bearer(&tok);
    assert_eq!(
        send(&f.state, "HEAD", PLAY, &[("authorization", &header)])
            .await
            .status,
        StatusCode::OK
    );
    for method in ["DELETE", "POST"] {
        assert_eq!(
            send(
                &f.state,
                method,
                "/api/v1/reel/torrents/abc",
                &[("authorization", &header)]
            )
            .await
            .status,
            StatusCode::UNAUTHORIZED,
            "{method}"
        );
    }

    let forged = crate::reel::mint(b"not-the-key", chrono_now() + 60, "viewer");
    let r = send(
        &f.state,
        "GET",
        &format!("{PLAY}?access_token={forged}"),
        &[],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["error"], "Invalid or expired media token");

    let stale = format!("reel_media_token={forged}");
    assert_eq!(
        send(
            &f.state,
            "GET",
            "/api/v1/reel/status",
            &[("authorization", &viewer), ("cookie", &stale)]
        )
        .await
        .status,
        StatusCode::OK,
        "a stale cookie does not shadow a session"
    );
}

#[tokio::test]
async fn an_add_is_stamped_with_the_callers_account() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let auth = bearer(&viewer);
    let headers = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
    ];
    let r = send_body(
        &f.state,
        "POST",
        "/api/v1/reel/torrents",
        &headers,
        Body::from(r#"{"source":"magnet:?xt=x","account_id":"someone-else"}"#),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["authorization"], "Bearer reel-token");
    assert_eq!(r.body["body"]["account_id"], ACCOUNT);
    assert_eq!(r.body["body"]["source"], "magnet:?xt=x");
    assert_eq!(f.seen.lock().unwrap().as_slice(), [viewer]);

    for bad in ["not json", "[1]"] {
        assert_eq!(
            send_body(
                &f.state,
                "POST",
                "/api/v1/reel/torrents",
                &headers,
                Body::from(bad)
            )
            .await
            .status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
}

/// A Prometheus that answers every instant and range query with `reply(query)` as its result.
async fn prometheus(
    reply: fn(&str) -> Value,
) -> (crate::cluster::Prometheus, Arc<Mutex<Vec<String>>>) {
    let sent: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = sent.clone();
    let app = Router::new().route(
        "/api/v1/{kind}",
        get(
            move |axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>| async move {
                let query = q.get("query").cloned().unwrap_or_default();
                kept.lock().unwrap().push(query.clone());
                Json(json!({"status": "success", "data": {"result": reply(&query)}}))
            },
        ),
    );
    let url = serve(app).await;
    let c = client(ClientOpts::default()).unwrap();
    (crate::cluster::Prometheus::new(url, c), sent)
}

fn sample(labels: Value, v: &str) -> Value {
    json!({"metric": labels, "value": [1_765_000_000.0, v]})
}

fn kbve_namespace(q: &str) -> Value {
    let web = |p: &str| json!({"namespace": "kbve", "pod": p});
    let (a, b) = (
        "kbve-web-deployment-986d566bd-gwk2x",
        "kbve-web-deployment-986d566bd-7vwhs",
    );
    let job = "feeds-29409120-x7k2p";
    if q.starts_with("kube_pod_info{") {
        json!([
            sample(json!({"pod": a, "node": "talos-4bn-whr"}), "1"),
            sample(json!({"pod": b, "node": "talos-4bn-whr"}), "1"),
            sample(json!({"pod": job, "node": "talos-4bn-whr"}), "1"),
        ])
    } else if q.starts_with("kube_pod_owner{") {
        json!([
            sample(
                json!({"pod": a, "owner_kind": "ReplicaSet", "owner_name": "kbve-web-deployment-986d566bd"}),
                "1"
            ),
            sample(
                json!({"pod": b, "owner_kind": "ReplicaSet", "owner_name": "kbve-web-deployment-986d566bd"}),
                "1"
            ),
            sample(
                json!({"pod": job, "owner_kind": "Job", "owner_name": "feeds-29409120"}),
                "1"
            ),
        ])
    } else if q.starts_with("kube_replicaset_owner{") {
        json!([sample(
            json!({"replicaset": "kbve-web-deployment-986d566bd", "owner_kind": "Deployment", "owner_name": "kbve-web-deployment"}),
            "1"
        )])
    } else if q.starts_with("kube_pod_status_phase{") {
        json!([
            sample(json!({"pod": a, "phase": "Running"}), "1"),
            sample(json!({"pod": b, "phase": "Running"}), "1"),
            sample(json!({"pod": job, "phase": "Succeeded"}), "1"),
        ])
    } else if q.starts_with("kube_pod_status_ready{") {
        json!([sample(web(a), "1"), sample(web(b), "0")])
    } else if q.contains("increase(kube_pod_container_status_restarts_total") {
        json!([sample(web(b), "2")])
    } else if q.contains("container_memory_working_set_bytes") && q.starts_with("sum by (pod)") {
        json!([sample(web(a), "4562944"), sample(web(b), "5390336")])
    } else if q.contains("resource_requests") {
        json!([
            sample(json!({"pod": a, "resource": "memory"}), "67108864"),
            sample(json!({"pod": a, "resource": "cpu"}), "0.05"),
        ])
    } else if q.starts_with("sum(container_memory_working_set_bytes") {
        json!([{"metric": {}, "values": [[1_765_000_000.0, "9953280"], [1_765_000_060.0, "9953281"]]}])
    } else {
        json!([])
    }
}

/// kilobase as Prometheus answered it on 2026-12-14: supabase's Postgres is a CNPG `Cluster`, not a StatefulSet.
fn kilobase_namespace(q: &str) -> Value {
    let pg = ["supabase-cluster-2", "supabase-cluster-10"];
    let auth = "supabase-auth-64d7cf56cd-crgld";
    let at = |p: &str| json!({"namespace": "kilobase", "pod": p});
    if q.starts_with("kube_pod_info{") {
        json!([
            sample(at(pg[0]), "1"),
            sample(at(pg[1]), "1"),
            sample(at(auth), "1")
        ])
    } else if q.starts_with("kube_pod_owner{") {
        json!([
            sample(
                json!({"pod": pg[0], "owner_kind": "Cluster", "owner_name": "supabase-cluster"}),
                "1"
            ),
            sample(
                json!({"pod": pg[1], "owner_kind": "Cluster", "owner_name": "supabase-cluster"}),
                "1"
            ),
            sample(
                json!({"pod": auth, "owner_kind": "ReplicaSet", "owner_name": "supabase-auth-64d7cf56cd"}),
                "1"
            ),
        ])
    } else if q.starts_with("kube_replicaset_owner{") {
        json!([sample(
            json!({"replicaset": "supabase-auth-64d7cf56cd", "owner_kind": "Deployment", "owner_name": "supabase-auth"}),
            "1"
        )])
    } else if q.starts_with("kube_pod_status_phase{") {
        json!([
            sample(json!({"pod": pg[0], "phase": "Running"}), "1"),
            sample(json!({"pod": pg[1], "phase": "Running"}), "1"),
            sample(json!({"pod": auth, "phase": "Running"}), "1"),
        ])
    } else if q.starts_with("kube_pod_status_ready{") {
        json!([
            sample(at(pg[0]), "1"),
            sample(at(pg[1]), "1"),
            sample(at(auth), "1")
        ])
    } else if q.contains("container_memory_working_set_bytes") && q.starts_with("sum by (pod)") {
        json!([
            sample(at(pg[0]), "2147483648"),
            sample(at(pg[1]), "1073741824"),
            sample(at(auth), "20971520")
        ])
    } else if q.starts_with("sum(container_memory_working_set_bytes") {
        json!([{"metric": {}, "values": [[1_765_000_000.0, "3221225472"], [1_765_000_060.0, "3221225473"]]}])
    } else {
        json!([])
    }
}

#[tokio::test]
async fn cluster_namespace_names_operator_owned_workloads() {
    let (p, _) = prometheus(kilobase_namespace).await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/namespace",
        r#"{"namespace":"kilobase"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let got: Vec<(&str, &str, u64)> = body["workloads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["kind"].as_str().unwrap(),
                w["name"].as_str().unwrap(),
                w["pods"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("Cluster", "supabase-cluster", 2),
            ("Deployment", "supabase-auth", 1)
        ]
    );
}

/// The supabase failure: the map offered `Cluster/supabase-cluster` and the workload read refused the kind.
#[tokio::test]
async fn cluster_workload_opens_an_operator_owned_workload() {
    let (p, sent) = prometheus(kilobase_namespace).await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/workload",
        r#"{"namespace":"kilobase","kind":"Cluster","name":"supabase-cluster"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["usage"]["pods"], 2);
    assert_eq!(body["usage"]["memory_bytes"], 3221225472u64);
    assert_eq!(body["memory"].as_array().unwrap().len(), 2);
    let sent = sent.lock().unwrap();
    let series: Vec<&String> = sent.iter().filter(|q| q.starts_with("sum(")).collect();
    assert_eq!(series.len(), 3, "{sent:?}");
    assert!(
        series
            .iter()
            .all(|q| q.contains(r#"pod=~"supabase-cluster-10|supabase-cluster-2""#)),
        "{series:?}"
    );
}

#[test]
fn cluster_operator_pods_with_dots_are_selected_literally() {
    let row = |name: &str| crate::cluster::PodRow {
        pod: kbve_proto::kbve::platform::v1::ClusterPod {
            name: name.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let rows = [
        row("database.primary-1"),
        row("database-2"),
        row("Bad_Name"),
    ];
    assert_eq!(
        crate::cluster::pod_selector("Cluster", "database", &rows).as_deref(),
        Some(r"database\\.primary-1|database-2")
    );
    assert_eq!(
        crate::cluster::pod_selector("ReplicaSet", "web-6d4f", &[row("adopted")]).as_deref(),
        Some("adopted")
    );
    assert!(!crate::cluster::valid_pod_name("a..b"));
    assert!(!crate::cluster::valid_pod_name("a.-b"));
}

#[test]
fn cluster_long_workload_names_keep_their_truncated_pods() {
    let row = |name: &str| crate::cluster::PodRow {
        pod: kbve_proto::kbve::platform::v1::ClusterPod {
            name: name.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let job = "aaaaaaaaaaaaaaaaaaaaaaaaaaaa.bbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    assert_eq!(job.len(), 58);
    let pod = format!("{job}x7k2p");
    let sel = crate::cluster::pod_selector("Job", job, &[row(&pod)]).unwrap();
    let re = regex::Regex::new(&format!("^(?:{})$", sel.replace(r"\\", r"\"))).unwrap();
    assert!(re.is_match(&pod), "{sel}");
    assert!(
        re.is_match(&format!("{job}q9z1m")),
        "a past pod of the job: {sel}"
    );
    assert!(!re.is_match(&format!("{job}x7k2")), "{sel}");

    let deploy = "d".repeat(50);
    let gone = format!("{deploy}-6d4f8b9-k2p7x");
    let cut = &gone[..58];
    let sel = crate::cluster::pod_selector("Deployment", &deploy, &[]).unwrap();
    let re = regex::Regex::new(&format!("^(?:{sel})$")).unwrap();
    assert!(re.is_match(&format!("{cut}x7k2p")), "{sel}");
    assert!(re.is_match(&format!("{deploy}-6d4f8b9-k2p7x")), "{sel}");

    let short = crate::cluster::pod_selector("Job", "migrate", &[row("migrate-x7k2p")]).unwrap();
    assert_eq!(short, "migrate-[a-z0-9]+|migrate-x7k2p");
}

#[test]
fn cluster_any_kind_a_crd_may_declare_is_valid() {
    for k in ["Cluster", "GameServer", "secret", "myKind", "Foo-Bar", "x"] {
        assert!(crate::cluster::valid_kind(k), "{k}");
    }
    for k in [
        "",
        "9Lives",
        "-Foo",
        "Foo-",
        "Foo.Bar",
        "Foo_Bar",
        "Pod|.*",
        &"K".repeat(64),
    ] {
        assert!(!crate::cluster::valid_kind(k), "{k}");
    }
}

#[tokio::test]
async fn cluster_static_pods_are_their_own_workloads() {
    let (p, _) = prometheus(|q| {
        let pods = ["kube-apiserver-talos-4bn-whr", "etcd-talos-4bn-whr"];
        if q.starts_with("kube_pod_info{") {
            json!(pods.map(|p| sample(json!({"pod": p}), "1")))
        } else if q.starts_with("kube_pod_owner{") {
            json!(pods.map(|p| sample(
                json!({"pod": p, "owner_kind": "Node", "owner_name": "talos-4bn-whr"}),
                "1"
            )))
        } else {
            json!([])
        }
    })
    .await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/namespace",
        r#"{"namespace":"kube-system"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let names: Vec<(&str, &str)> = body["workloads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| (w["kind"].as_str().unwrap(), w["name"].as_str().unwrap()))
        .collect();
    assert_eq!(
        names,
        [
            ("Pod", "etcd-talos-4bn-whr"),
            ("Pod", "kube-apiserver-talos-4bn-whr")
        ]
    );
}

#[tokio::test]
async fn cluster_workload_opens_a_dotted_static_pod() {
    let (p, sent) = prometheus(|q| {
        let pod = "etcd.talos-1";
        if q.starts_with("kube_pod_info{") {
            json!([sample(json!({"pod": pod}), "1")])
        } else if q.starts_with("kube_pod_owner{") {
            json!([sample(
                json!({"pod": pod, "owner_kind": "Node", "owner_name": "talos-1"}),
                "1"
            )])
        } else {
            json!([])
        }
    })
    .await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/workload",
        r#"{"namespace":"kube-system","kind":"Pod","name":"etcd.talos-1"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["pods"][0]["name"], "etcd.talos-1");
    let sent = sent.lock().unwrap();
    let series: Vec<&String> = sent.iter().filter(|q| q.starts_with("sum(")).collect();
    assert_eq!(series.len(), 3, "{sent:?}");
    assert!(
        series
            .iter()
            .all(|q| q.contains(r#"pod=~"etcd\\.talos-1""#)),
        "{series:?}"
    );
}

#[tokio::test]
async fn cluster_reads_need_view_or_an_ops_key() {
    let (p, _) = prometheus(|_| json!([])).await;
    let f = fixture_full(None, Some(p)).await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let nobody = mint("nobody", 3600, SIGNING_PEM);
    let callers: [(&str, Option<&str>, u16); 4] = [
        ("anonymous", None, 401),
        ("non-staff", Some(&nobody), 403),
        ("viewer", Some(&viewer), 200),
        ("ops key", Some("kbve_00000001_ops"), 200),
    ];
    for (who, token, want) in callers {
        let mut req = Request::builder()
            .method("POST")
            .uri("/dashboard/cluster/v1/overview");
        if let Some(t) = token {
            req = req.header("authorization", bearer(t));
        }
        let res = router(f.state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), want, "{who}");
    }
}

#[tokio::test]
async fn cluster_overview_joins_node_exporter_to_the_kubelet_node() {
    let (p, _) = prometheus(|q| match q {
        "kube_node_info" => json!([sample(
            json!({"node": "talos-4bn-whr", "internal_ip": "142.132.206.74", "os_image": "Talos (v1.14.5)", "kernel_version": "6.18.58-talos", "kubelet_version": "v1.36.6"}),
            "1"
        )]),
        q if q.contains(r#"resource="memory"}"#) && q.starts_with("kube_node_status_capacity") => {
            json!([sample(json!({"node": "talos-4bn-whr"}), "608112656384")])
        }
        "node_memory_MemTotal_bytes - node_memory_MemAvailable_bytes" => {
            json!([sample(json!({"instance": "142.132.206.74:9100"}), "1000")])
        }
        q if q.starts_with("sum by (namespace) (container_memory") => json!([
            sample(json!({"namespace": "kbve"}), "365375488"),
            sample(json!({"namespace": "monitoring"}), "1")
        ]),
        q if q.starts_with("sum by (namespace) (increase") => json!([sample(json!({"namespace": "kbve"}), "2.4")]),
        _ => json!([]),
    })
    .await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(&f.state, "/dashboard/cluster/v1/overview", "{}").await;
    assert_eq!(status, 200, "{body}");
    let node = &body["nodes"][0];
    assert_eq!(node["name"], "talos-4bn-whr");
    assert_eq!(node["os_image"], "Talos (v1.14.5)");
    assert_eq!(node["memory_bytes"], 608112656384u64);
    assert_eq!(node["memory_used_bytes"], 1000);
    assert_eq!(body["namespaces"][0]["name"], "kbve");
    assert_eq!(body["namespaces"][0]["memory_bytes"], 365375488);
    assert_eq!(body["namespaces"][0]["restarts"], 2);
    assert_eq!(body["namespaces"][1]["name"], "monitoring");
    assert_eq!(body["peers"], json!([]));
}

#[tokio::test]
async fn cluster_overview_says_when_no_restart_count_was_read() {
    fn pods(q: &str) -> Value {
        if q.starts_with("sum by (namespace) ((kube_pod_status_phase") {
            json!([sample(json!({"namespace": "kbve"}), "2")])
        } else {
            json!([])
        }
    }
    fn pods_and_restarts(q: &str) -> Value {
        if q.starts_with("sum by (namespace) (increase") {
            json!([sample(json!({"namespace": "kbve"}), "0")])
        } else {
            pods(q)
        }
    }
    let overview = |reply: fn(&str) -> Value| async move {
        let (p, _) = prometheus(reply).await;
        let f = fixture_full(None, Some(p)).await;
        let (status, body) = post_as(&f.state, "/dashboard/cluster/v1/overview", "{}").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["namespaces"][0]["pods"], 2);
        body
    };
    let unread = overview(pods).await;
    assert_eq!(unread["restarts_error"], "no restart counts", "{unread}");
    let zero = overview(pods_and_restarts).await;
    assert!(zero.get("restarts_error").is_none(), "{zero}");
}

#[tokio::test]
async fn cluster_namespace_groups_pods_by_their_deployment() {
    let (p, sent) = prometheus(kbve_namespace).await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/namespace",
        r#"{"namespace":"kbve"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["workloads"],
        json!([{
            "kind": "Deployment",
            "name": "kbve-web-deployment",
            "memory_bytes": 9953280,
            "cpu_cores": 0.0,
            "pods": 2,
            "ready_pods": 1,
            "restarts": 2,
            "memory_request_bytes": 67108864,
            "memory_limit_bytes": 0,
            "cpu_request_cores": 0.05,
            "cpu_limit_cores": 0.0,
        }])
    );
    assert!(
        sent.lock()
            .unwrap()
            .iter()
            .all(|q| q.contains(r#"namespace="kbve""#))
    );
}

#[tokio::test]
async fn cluster_workload_reads_its_pods_and_series() {
    let (p, sent) = prometheus(kbve_namespace).await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/workload",
        r#"{"namespace":"kbve","kind":"Deployment","name":"kbve-web-deployment","minutes":30}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["usage"]["pods"], 2);
    assert_eq!(body["pods"].as_array().unwrap().len(), 2);
    assert_eq!(
        body["memory"],
        json!([{"t": 1765000000, "v": 9953280.0}, {"t": 1765000060, "v": 9953281.0}])
    );
    assert!(
        sent.lock()
            .unwrap()
            .iter()
            .any(|q| q.contains(r#"pod=~"kbve-web-deployment-[a-z0-9]+-[a-z0-9]+|"#))
    );
}

#[tokio::test]
async fn cluster_reads_refuse_names_that_are_not_kubernetes_names() {
    let (p, sent) = prometheus(|_| json!([])).await;
    let f = fixture_full(None, Some(p)).await;
    for (uri, body) in [
        (
            "/dashboard/cluster/v1/namespace",
            r#"{"namespace":"kbve\"} or vector(1)"}"#,
        ),
        ("/dashboard/cluster/v1/namespace", r#"{"namespace":""}"#),
        (
            "/dashboard/cluster/v1/workload",
            r#"{"namespace":"kbve","kind":"Deployment","name":"web.*"}"#,
        ),
        (
            "/dashboard/cluster/v1/workload",
            r#"{"namespace":"kbve","kind":"Pod|.*","name":"web"}"#,
        ),
        (
            "/dashboard/cluster/v1/workload",
            r#"{"namespace":"kbve","kind":"9secret","name":"web"}"#,
        ),
    ] {
        let (status, _) = post_as(&f.state, uri, body).await;
        assert_eq!(status, 400, "{body}");
    }
    assert!(sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn cluster_reads_without_prometheus_are_unavailable() {
    let f = fixture().await;
    let (status, _) = post_as(&f.state, "/dashboard/cluster/v1/overview", "{}").await;
    assert_eq!(status, 503);
}

async fn schedules_as(
    state: &Arc<AppState>,
    route: &str,
    token: Option<&str>,
    body: &str,
) -> Reply {
    let auth = token.map(bearer);
    let headers: Vec<(&str, &str)> = auth
        .as_deref()
        .map(|a| vec![("authorization", a)])
        .unwrap_or_default();
    send_body(
        state,
        "POST",
        &format!("/dashboard/ci/schedules/{route}"),
        &headers,
        Body::from(body.to_string()),
    )
    .await
}

#[tokio::test]
async fn schedules_are_listed_for_view_or_an_ops_key() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let plain = mint("plain", 3600, SIGNING_PEM);
    let callers: [(&str, Option<&str>, u16); 6] = [
        ("none", None, 401),
        ("plain", Some(&plain), 403),
        ("viewer", Some(&viewer), 200),
        ("ops key", Some("kbve_00000001_ops"), 200),
        ("run key", Some("kbve_00000004_run"), 403),
        ("mail key", Some("kbve_00000002_mail"), 403),
    ];
    for (who, token, want) in callers {
        let r = schedules_as(&f.state, "list", token, "{}").await;
        assert_eq!(r.status.as_u16(), want, "{who}");
    }
    let r = schedules_as(&f.state, "list", Some(&viewer), "{}").await;
    let names: Vec<_> = r.body["schedules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["dashboard-feeds", "windmill-watch", "slow-start", "refused"]
    );
    assert_eq!(r.body["schedules"][0]["cron"], "0 6 * * 1");
    assert_eq!(r.body["schedules"][1]["last_pipeline"]["status"], "running");
    assert!(f.played.lock().unwrap().is_empty());
}

#[tokio::test]
async fn runners_are_listed_with_their_jobs() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send_body(
        &f.state,
        "POST",
        "/dashboard/ci/runners/list",
        &[("authorization", viewer.as_str())],
        Body::from("{}"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.body);
    let runners = r.body["runners"].as_array().unwrap();
    assert_eq!(runners.len(), 2, "the shared one is left out");
    assert_eq!(runners[0]["detail"]["tags"][0], "gmktec");
    assert!(
        runners[1].get("detail").is_none(),
        "refused details are left unset"
    );
    assert_eq!(r.body["running"][0]["runner_id"], 9);
    assert_eq!(r.body["waiting"][0]["id"], 2);
    assert_eq!(r.body["truncated"], false);
}

#[tokio::test]
async fn a_run_needs_manage_or_a_run_key_and_an_allowed_name() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let manager = mint("manager", 3600, SIGNING_PEM);
    let callers: [(&str, Option<&str>, u16); 6] = [
        ("none", None, 401),
        ("viewer", Some(&viewer), 403),
        ("ops key", Some("kbve_00000001_ops"), 403),
        ("mail key", Some("kbve_00000002_mail"), 403),
        ("manager", Some(&manager), 404),
        ("run key", Some("kbve_00000004_run"), 404),
    ];
    for (who, token, want) in callers {
        for name in ["nope", "1", "4563682"] {
            let body = json!({"name": name}).to_string();
            let r = schedules_as(&f.state, "run", token, &body).await;
            assert_eq!(r.status.as_u16(), want, "{who} naming {name}");
        }
    }
    assert!(f.played.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_run_plays_once_and_names_the_pipeline_it_started() {
    let f = fixture().await;
    let r = schedules_as(
        &f.state,
        "run",
        Some("kbve_00000004_run"),
        r#"{"name": "dashboard-feeds"}"#,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["name"], "dashboard-feeds");
    assert_eq!(r.body["pipeline"]["id"], 101);
    assert_eq!(
        r.body["pipelines_url"],
        "https://gl/kbve/workspace/-/pipelines?source=schedule"
    );
    assert_eq!(*f.played.lock().unwrap(), ["1"]);

    let manager = mint("manager", 3600, SIGNING_PEM);
    let again = schedules_as(
        &f.state,
        "run",
        Some(&manager),
        r#"{"name": "dashboard-feeds"}"#,
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(*f.played.lock().unwrap(), ["1"]);
}

#[tokio::test]
async fn a_schedule_still_running_is_not_played() {
    let f = fixture().await;
    let manager = mint("manager", 3600, SIGNING_PEM);
    let r = schedules_as(
        &f.state,
        "run",
        Some(&manager),
        r#"{"name": "windmill-watch"}"#,
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert!(f.played.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_play_whose_pipeline_is_not_seen_yet_blocks_the_next() {
    let f = fixture().await;
    let manager = mint("manager", 3600, SIGNING_PEM);
    let run = || schedules_as(&f.state, "run", Some(&manager), r#"{"name": "slow-start"}"#);

    let (a, b) = tokio::join!(run(), run());
    let mut got = [a.status.as_u16(), b.status.as_u16()];
    got.sort();
    assert_eq!(got, [200, 409]);
    assert_eq!(run().await.status, StatusCode::CONFLICT);
    assert_eq!(*f.played.lock().unwrap(), ["3"]);
}

#[tokio::test]
async fn a_caller_who_hangs_up_after_the_play_still_blocks_the_next() {
    let f = fixture().await;
    let manager = mint("manager", 3600, SIGNING_PEM);
    let run = || schedules_as(&f.state, "run", Some(&manager), r#"{"name": "slow-start"}"#);

    tokio::select! {
        _ = run() => panic!("the run answered before it was dropped"),
        () = async {
            while f.played.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        } => {}
    }
    assert_eq!(run().await.status, StatusCode::CONFLICT);
    assert_eq!(*f.played.lock().unwrap(), ["3"]);
}

#[tokio::test]
async fn a_play_gitlab_refused_does_not_block_the_next() {
    let f = fixture().await;
    let manager = mint("manager", 3600, SIGNING_PEM);
    for _ in 0..2 {
        let r = schedules_as(&f.state, "run", Some(&manager), r#"{"name": "refused"}"#).await;
        assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    }
    assert_eq!(*f.played.lock().unwrap(), ["4", "4"]);
}

/// The names Argo CD's list filter knows (`appFields`, v3.5.13), of those the proxy could want.
const ARGO_FIELDS: [&str; 9] = [
    "metadata.name",
    "spec.destination",
    "spec.project",
    "status.health",
    "status.sync.status",
    "status.sync.revision",
    "status.operationState.phase",
    "status.operationState.startedAt",
    "status.operationState.finishedAt",
];

/// `app` with only the asked fields Argo CD knows; the rest are dropped, as it does.
fn argo_filtered(app: &Value, fields: &str) -> Value {
    let mut out = json!({});
    for f in ARGO_FIELDS {
        if !fields
            .split(',')
            .any(|a| a.strip_prefix("items.") == Some(f))
        {
            continue;
        }
        let path = f.split('.');
        let v = path.clone().fold(app, |v, k| &v[k]);
        if !v.is_null() {
            *path.fold(&mut out, |o, k| &mut o[k]) = v.clone();
        }
    }
    out
}

/// Argo CD's `/api/v1/applications`, answering `status` with `body`.
async fn argo(status: StatusCode, body: Value) -> String {
    let app = Router::new().route(
        "/api/v1/applications",
        get(
            move |Query(q): Query<HashMap<String, String>>, headers: HeaderMap| async move {
                if crate::auth::bearer(&headers) != Some("argo-token") {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                let mut body = body;
                if let (Some(fields), Some(items)) = (q.get("fields"), body["items"].as_array_mut())
                {
                    for app in items {
                        *app = argo_filtered(app, fields);
                    }
                }
                (status, Json(body)).into_response()
            },
        ),
    );
    serve(app).await
}

fn firing(q: &str) -> Value {
    match q {
        q if q.starts_with("ALERTS{") => json!([
            sample(
                json!({"alertname": "KubeDeploymentReplicasMismatch", "alertstate": "firing", "severity": "warning", "namespace": "kbve", "deployment": "kbve-web-deployment"}),
                "1"
            ),
            sample(
                json!({"alertname": "KubePodCrashLooping", "alertstate": "firing", "severity": "critical", "namespace": "kbve", "pod": "kbve-web-deployment-986d566bd-gwk2x"}),
                "1"
            ),
            sample(
                json!({"alertname": "NodeFilesystemAlmostFull", "alertstate": "firing", "severity": "warning", "instance": "142.132.206.74:9100"}),
                "1"
            ),
            sample(
                json!({"alertname": "TargetDown", "alertstate": "firing", "severity": "warning", "namespace": "gone"}),
                "1"
            ),
        ]),
        q if q.starts_with("sum by (namespace) (container_memory") => json!([
            sample(json!({"namespace": "kbve"}), "365375488"),
            sample(json!({"namespace": "monitoring"}), "1")
        ]),
        _ => json!([]),
    }
}

#[tokio::test]
async fn cluster_overview_joins_argo_apps_and_firing_alerts_by_namespace() {
    let (p, sent) = prometheus(firing).await;
    let argo = argo(
        StatusCode::OK,
        json!({"items": [
            {
                "metadata": {"name": "kbve-web"},
                "spec": {"destination": {"namespace": "kbve"}},
                "status": {
                    "health": {"status": "Degraded"},
                    "sync": {"status": "OutOfSync", "revision": "0123456789abcdef"},
                    "operationState": {"phase": "Succeeded", "startedAt": "2026-12-16T06:00:00Z", "finishedAt": "2026-12-16T06:01:00Z"},
                    "reconciledAt": "2026-12-16T06:40:00Z"
                }
            },
            {
                "metadata": {"name": "crds"},
                "spec": {"destination": {"namespace": "nothing-runs-here"}},
                "status": {"health": {"status": "Missing"}, "sync": {"status": "OutOfSync"}}
            },
            {
                "metadata": {"name": "cluster-scoped"},
                "spec": {"destination": {}},
                "status": {"health": {"status": "Healthy"}, "sync": {"status": "Synced"}}
            }
        ]}),
    )
    .await;
    let f = fixture_argo(None, Some(p), Argo::At(argo)).await;
    let (status, body) = post_as(&f.state, "/dashboard/cluster/v1/overview", "{}").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.get("apps_error").is_none(), "{body}");
    assert!(body.get("alerts_error").is_none(), "{body}");

    let names: Vec<&str> = body["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["gone", "kbve", "monitoring", "nothing-runs-here"]);
    let ns = |name: &str| {
        body["namespaces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["name"] == name)
            .unwrap()
            .clone()
    };
    let kbve = ns("kbve");
    assert_eq!(
        kbve["apps"],
        json!([{
            "name": "kbve-web",
            "health": "Degraded",
            "sync": "OutOfSync",
            "revision": "0123456789abcdef",
            "synced_at": 1_797_400_860,
            "operation": "Succeeded",
            "operation_started_at": 1_797_400_800,
            "reconciled_at": 0,
        }])
    );
    assert_eq!(kbve["alerts"][0]["name"], "KubePodCrashLooping");
    assert_eq!(
        kbve["alerts"][0]["pod"],
        "kbve-web-deployment-986d566bd-gwk2x"
    );
    assert_eq!(kbve["alerts"][1]["workload_kind"], "Deployment");
    assert_eq!(kbve["alerts"][1]["workload"], "kbve-web-deployment");
    assert_eq!(kbve["memory_bytes"], 365375488);
    assert_eq!(ns("monitoring")["apps"], json!([]));
    assert_eq!(ns("nothing-runs-here")["apps"][0]["health"], "Missing");
    assert_eq!(ns("nothing-runs-here")["memory_bytes"], 0);
    assert_eq!(ns("gone")["alerts"][0]["name"], "TargetDown");
    assert_eq!(body["alerts"][0]["name"], "NodeFilesystemAlmostFull");
    assert_eq!(body["alerts"].as_array().unwrap().len(), 1);
    assert!(
        sent.lock()
            .unwrap()
            .iter()
            .any(|q| q == r#"ALERTS{alertstate="firing",severity!="none"}"#)
    );
}

#[tokio::test]
async fn deployments_reads_the_health_argo_reports() {
    let argo = argo(
        StatusCode::OK,
        json!({"items": [{
            "metadata": {"name": "kbve-web"},
            "spec": {"destination": {"namespace": "kbve"}},
            "status": {"health": {"status": "Healthy"}, "sync": {"status": "Synced"}}
        }, {
            "metadata": {"name": "broken"},
            "spec": {"destination": {"namespace": "kbve"}},
            "status": {"health": {"status": "Degraded"}, "sync": {"status": "Synced"}}
        }]}),
    )
    .await;
    let f = fixture_argo(None, None, Argo::At(argo)).await;
    let (status, body) = post_as(&f.state, "/dashboard/cluster/v1/deployments", "{}").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!((&body["total"], &body["healthy"]), (&json!(2), &json!(1)));
    assert_eq!(body["attention"][0]["name"], "broken");
    assert_eq!(body["attention"][0]["namespace"], "kbve");
}

#[tokio::test]
async fn cluster_overview_says_which_read_failed_and_still_answers() {
    let sent: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = sent.clone();
    let prom = Router::new().route(
        "/api/v1/{kind}",
        get(move |Query(q): Query<HashMap<String, String>>| async move {
            let query = q.get("query").cloned().unwrap_or_default();
            kept.lock().unwrap().push(query.clone());
            if query.starts_with("ALERTS{") {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            Json(json!({"status": "success", "data": {"result": firing(&query)}})).into_response()
        }),
    );
    let p =
        crate::cluster::Prometheus::new(serve(prom).await, client(ClientOpts::default()).unwrap());
    let argo = argo(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": "boom"})).await;
    let f = fixture_argo(None, Some(p), Argo::At(argo)).await;
    let (status, body) = post_as(&f.state, "/dashboard/cluster/v1/overview", "{}").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["apps_error"], "Argo CD read failed");
    assert_eq!(body["alerts_error"], "prometheus query failed");
    let names: Vec<&str> = body["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["kbve", "monitoring"]);
    assert_eq!(body["namespaces"][0]["apps"], json!([]));
    assert_eq!(body["namespaces"][0]["alerts"], json!([]));
    assert_eq!(body["alerts"], json!([]));
    assert!(
        sent.lock()
            .unwrap()
            .iter()
            .any(|q| q.starts_with("ALERTS{"))
    );
}

#[tokio::test]
async fn cluster_overview_without_argo_says_so() {
    let (p, _) = prometheus(firing).await;
    let f = fixture_argo(None, Some(p), Argo::Off).await;
    let (status, body) = post_as(&f.state, "/dashboard/cluster/v1/overview", "{}").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["apps_error"], "Argo CD proxy not configured");
    assert!(body.get("alerts_error").is_none(), "{body}");
    assert_eq!(
        body["namespaces"][1]["alerts"][0]["name"],
        "KubePodCrashLooping"
    );
}

#[tokio::test]
async fn cluster_workload_reads_its_restarts_series() {
    let (p, sent) = prometheus(kbve_namespace).await;
    let f = fixture_full(None, Some(p)).await;
    let (status, body) = post_as(
        &f.state,
        "/dashboard/cluster/v1/workload",
        r#"{"namespace":"kbve","kind":"Deployment","name":"kbve-web-deployment"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body["restarts"].is_array(), "{body}");
    assert!(sent.lock().unwrap().iter().any(|q| q.starts_with(
        r#"sum(increase(kube_pod_container_status_restarts_total{namespace="kbve",pod=~"kbve-web-deployment-"#
    ) && q.ends_with("[30s]))")));
}

async fn reused_only_while_busy(client: reqwest::Client, idle: Duration) {
    use std::sync::atomic::AtomicUsize;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let opened = Arc::new(AtomicUsize::new(0));
    let count = opened.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                while matches!(sock.read(&mut buf).await, Ok(n) if n > 0) {
                    let reply = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
                    if sock.write_all(reply).await.is_err() {
                        break;
                    }
                }
            });
        }
    });

    let ask = || async {
        client
            .get(&url)
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
    };
    ask().await;
    ask().await;
    assert_eq!(opened.load(Ordering::SeqCst), 1, "a busy one is reused");
    tokio::time::sleep(idle + Duration::from_millis(300)).await;
    ask().await;
    assert_eq!(opened.load(Ordering::SeqCst), 2, "an idle one is not");
}

/// Vibeshine closes an idle connection at 5s; reusing one as it does fails the call.
#[tokio::test]
async fn a_vibeshine_connection_is_not_reused_once_idle() {
    let client = crate::vibeshine_client(None, Duration::from_secs(5)).unwrap();
    reused_only_while_busy(client, crate::VIBESHINE_POOL_IDLE).await;
}

/// Cube closes an idle connection at 5s.
#[tokio::test]
async fn an_upstream_connection_is_not_reused_once_idle() {
    let client = crate::forward::client(Default::default()).unwrap();
    reused_only_while_busy(client, crate::forward::POOL_IDLE).await;
}
