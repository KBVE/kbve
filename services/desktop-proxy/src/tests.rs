use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{
        Path, Request, State,
        ws::{Message as AxumMsg, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{any, get, post, put},
};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use jedi::jwks::JwtVerifier;
use jedi::jwt_cache::{JwtCache, staff_perm};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::{Message as TungMsg, client::IntoClientRequest};
use tower::ServiceExt;

use crate::app::{AppState, router};
use crate::auth::Gate;
use crate::guac::Guac;
use crate::kasm::Kasm;
use crate::kube::{self, Kube};
use crate::policy::Need;
use crate::rfb::{self, Follow, Reader};
use crate::ticket::Tickets;

// The pair jedi's own jwks tests sign with, and a key GoTrue never published.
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
const SA_TOKEN: &str = "sa-token";
/// A VM on which DASHBOARD_VIEW drives; windows-builder's own marks are in `machine_routes`.
const VM: &str = "test-desktop";

#[path = "tests_machines.rs"]
mod machine_routes;

fn mint(sub: &str, exp_in: i64, pem: &str) -> String {
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some("test-es256".into());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let claims = json!({
        "sub": sub,
        "aud": "authenticated",
        "role": "authenticated",
        "exp": now + exp_in,
    });
    encode(
        &header,
        &claims,
        &EncodingKey::from_ec_pem(pem.as_bytes()).unwrap(),
    )
    .unwrap()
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

fn basic(pw: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("kasm_user:{pw}"))
    )
}

fn header_of(headers: &HeaderMap, name: header::HeaderName) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// GoTrue, the apiserver, kasm-vpn (web, websockify, nav shim) and Guacamole.
#[derive(Default)]
struct Mock {
    password: Mutex<String>,
    seen: Mutex<Vec<String>>,
}

type M = Arc<Mock>;

impl Mock {
    fn pw(&self) -> String {
        self.password.lock().unwrap().clone()
    }
    fn saw(&self, what: impl Into<String>) {
        self.seen.lock().unwrap().push(what.into());
    }
    fn count(&self, prefix: &str) -> usize {
        self.all(prefix).len()
    }
    /// What follows `prefix`, in the order it was seen.
    fn all(&self, prefix: &str) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .filter_map(|s| s.strip_prefix(prefix))
            .map(str::to_string)
            .collect()
    }
}

fn sa(headers: &HeaderMap) -> bool {
    header_of(headers, header::AUTHORIZATION) == format!("Bearer {SA_TOKEN}")
}

async fn echo(m: M, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    if uri.path().starts_with("/kasm/")
        && header_of(&headers, header::AUTHORIZATION) != basic(&m.pw())
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let hs: serde_json::Map<String, Value> = headers
        .iter()
        .map(|(k, v)| (k.to_string(), json!(v.to_str().unwrap_or_default())))
        .collect();
    (
        [
            (
                header::SET_COOKIE,
                "sb-access-token=stolen; Domain=.kbve.com",
            ),
            (header::X_FRAME_OPTIONS, "DENY"),
            (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'"),
        ],
        Json(json!({"method": method.as_str(), "uri": uri.to_string(), "headers": hs})),
    )
        .into_response()
}

/// Greets, then echoes what it is sent; counts its connections under `tag`.
async fn ws_echo(socket: WebSocket, m: M, tag: &'static str, greeting: String) {
    m.saw(tag);
    let (mut tx, mut rx) = socket.split();
    if tx
        .send(AxumMsg::Binary(Bytes::from(greeting)))
        .await
        .is_err()
    {
        return;
    }
    while let Some(Ok(msg)) = rx.next().await {
        let text = match msg {
            AxumMsg::Binary(b) => String::from_utf8_lossy(&b).into_owned(),
            AxumMsg::Text(t) => format!("text:{}", t.as_str()),
            AxumMsg::Close(_) => break,
            _ => continue,
        };
        if text == "flood" {
            let much = Bytes::from(vec![b'x'; 5 * 1024 * 1024]);
            if tx.send(AxumMsg::Binary(much)).await.is_err() {
                break;
            }
            continue;
        }
        if tx
            .send(AxumMsg::Binary(Bytes::from(format!("echo:{text}"))))
            .await
            .is_err()
        {
            break;
        }
    }
}

// What the fake screen does when one of these is pressed, besides noting it.
const FLOOD: u8 = 0xf0;
const HALF: u8 = 0xf1;
const REST: u8 = 0xf2;
const RESIZE: u8 = 0xf3;
const CURSOR: u8 = 0xf4;
const HANG_UP: u8 = 0xf5;

/// One update of one Raw rectangle, every byte of it `fill`.
fn picture(w: u16, h: u16, fill: u8) -> Vec<u8> {
    let mut m = rect(w, h, 0);
    m.resize(m.len() + usize::from(w) * usize::from(h) * 4, fill);
    m
}

fn rect(w: u16, h: u16, encoding: i32) -> Vec<u8> {
    let mut m = vec![0, 0, 0, 1, 0, 0, 0, 0];
    m.extend(w.to_be_bytes());
    m.extend(h.to_be_bytes());
    m.extend(encoding.to_be_bytes());
    m
}

fn cursor() -> Vec<u8> {
    let mut m = rect(2, 2, -239);
    m.extend([0xc0; 2 * 2 * 4 + 2]);
    m
}

/// A VNC server that notes what it is told. A full frame is all 0xee; an
/// incremental one is never due, so it is only noted.
async fn fake_screen(socket: WebSocket, m: M) {
    m.saw("vnc");
    let (mut tx, rx) = socket.split();
    let frames = Box::pin(rx.map(|msg| match msg {
        Ok(AxumMsg::Binary(b)) => Some(b),
        Ok(AxumMsg::Close(_)) | Err(_) => None,
        Ok(_) => Some(Bytes::new()),
    }));
    let mut rx = Reader::new(frames);
    let mut size = (16u16, 16u16);
    // Midway through a message, and whether a full frame is due after it.
    let (mut cut, mut owed) = (false, false);
    let mut init: Vec<u8> = vec![0, 16, 0, 16];
    init.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    init.extend([0, 0, 0, 4]);
    init.extend(b"QEMU");
    // Cut where no message ends, as the real one's socket is.
    macro_rules! say {
        ($b:expr) => {
            for chunk in $b.chunks(60_001) {
                let chunk = Bytes::copy_from_slice(chunk);
                if tx.send(AxumMsg::Binary(chunk)).await.is_err() {
                    return;
                }
            }
        };
    }
    macro_rules! hear {
        ($n:expr) => {
            match rx.take($n).await {
                Some(b) => b,
                None => {
                    m.saw("gone");
                    return;
                }
            }
        };
    }
    say!(rfb::VERSION);
    assert_eq!(hear!(12), rfb::VERSION);
    say!([1, 1]);
    assert_eq!(hear!(1), [1]);
    say!([0; 4]);
    assert_eq!(hear!(1), [1], "shared");
    say!(init);
    loop {
        let len = loop {
            match rfb::client_len(&rx.buf).unwrap() {
                Some(n) => break n,
                None => {
                    let n = rx.buf.len() + 1;
                    let got = hear!(n);
                    rx.buf.splice(0..0, got);
                }
            }
        };
        let msg = hear!(len);
        let hex: String = msg.iter().map(|b| format!("{b:02x}")).collect();
        match msg[0] {
            rfb::SET_PIXEL_FORMAT | rfb::SET_ENCODINGS => m.saw(format!("setup:{hex}")),
            rfb::ASK_FRAME if msg[1] == 1 => m.saw("ask:more"),
            rfb::ASK_FRAME => {
                m.saw("ask:full");
                if cut {
                    owed = true;
                } else {
                    say!(picture(size.0, size.1, 0xee));
                }
            }
            _ => m.saw(format!("input:{hex}")),
        }
        if msg[0] != rfb::KEY || msg[1] != 1 {
            continue;
        }
        let half = picture(8, 8, 0xaa);
        match msg[7] {
            FLOOD => say!(picture(1280, 1024, 0xff)),
            HALF => {
                cut = true;
                say!(half[..100]);
            }
            REST => {
                say!(half[100..]);
                cut = false;
                if std::mem::take(&mut owed) {
                    say!(picture(size.0, size.1, 0xee));
                }
            }
            RESIZE => {
                size = (32, 8);
                say!(rect(32, 8, -223));
            }
            CURSOR => say!(cursor()),
            HANG_UP => return,
            _ => {}
        }
    }
}

async fn mock() -> (String, M) {
    let m: M = Arc::default();
    *m.password.lock().unwrap() = "Password0000000001".into();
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
            "/rest/v1/rpc/staff_permissions",
            post(|headers: HeaderMap| async move {
                let perms = match sub_of(&headers).as_str() {
                    "viewer" => staff_perm::DASHBOARD_VIEW,
                    "manager" => staff_perm::DASHBOARD_VIEW | staff_perm::DASHBOARD_MANAGE,
                    "unknown" => return StatusCode::BAD_GATEWAY.into_response(),
                    _ => 0,
                };
                Json(json!(perms)).into_response()
            }),
        )
        .route(
            "/api/v1/namespaces/kasm/secrets/kasm-vnc-pw",
            get(|State(m): State<M>, headers: HeaderMap| async move {
                if !sa(&headers) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                m.saw("secret");
                let pw = base64::engine::general_purpose::STANDARD.encode(m.pw());
                Json(json!({"data": {"password": pw}})).into_response()
            }),
        )
        .route(
            "/apis/apps/v1/namespaces/kasm/deployments",
            get(|headers: HeaderMap| async move {
                if !sa(&headers) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                Json(json!({"items": [{"metadata": {"name": "kasm-vpn"}}]})).into_response()
            }),
        )
        .route(
            "/apis/apps/v1/namespaces/kasm/deployments/{name}/scale",
            put(
                |State(m): State<M>, headers: HeaderMap, Json(body): Json<Value>| async move {
                    if !sa(&headers) {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    m.saw(format!("scale:{body}"));
                    Json(body).into_response()
                },
            ),
        )
        .route(
            "/apis/subresources.kubevirt.io/v1/namespaces/angelscript/virtualmachineinstances/{name}/vnc",
            get(
                |State(m): State<M>, Path(name): Path<String>, headers: HeaderMap, ws: WebSocketUpgrade| async move {
                    if name == "stopped" {
                        let said = json!({"kind": "Status", "message": "VMI is not running"});
                        return (StatusCode::CONFLICT, Json(said)).into_response();
                    }
                    if name == "unreachable" {
                        std::future::pending::<()>().await;
                    }
                    if !sa(&headers) || !matches!(name.as_str(), VM | "windows-builder" | "watch-only") {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    ws.on_upgrade(move |s| fake_screen(s, m))
                },
            ),
        )
        .route(
            "/kasm/websockify",
            get(|State(m): State<M>, headers: HeaderMap, ws: WebSocketUpgrade| async move {
                if header_of(&headers, header::AUTHORIZATION) != basic(&m.pw()) {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                let origin = header_of(&headers, header::ORIGIN);
                ws.protocols(["binary"])
                    .on_upgrade(move |s| ws_echo(s, m, "kasm-ws", format!("KASM origin={origin}")))
            }),
        )
        .route(
            "/nav/open",
            post(|State(m): State<M>, headers: HeaderMap, Json(body): Json<Value>| async move {
                if header_of(&headers, header::AUTHORIZATION) != format!("Bearer {}", m.pw()) {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                m.saw(format!("nav:{}", body["url"].as_str().unwrap_or_default()));
                "opened".into_response()
            }),
        )
        .route(
            "/guac/guacamole/websocket-tunnel",
            get(|State(m): State<M>, uri: Uri, ws: WebSocketUpgrade| async move {
                let q = uri.query().unwrap_or_default().to_string();
                ws.protocols(["guacamole"])
                    .on_upgrade(move |s| ws_echo(s, m, "guac-ws", format!("query:{q}")))
            }),
        )
        .route(
            "/kasm/{*rest}",
            any(|State(m): State<M>, method: Method, uri: Uri, headers: HeaderMap| echo(m, method, uri, headers)),
        )
        .route(
            "/guac/{*rest}",
            any(|State(m): State<M>, method: Method, uri: Uri, headers: HeaderMap| echo(m, method, uri, headers)),
        )
        .with_state(m.clone());
    (serve(app).await, m)
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

struct Fixture {
    state: Arc<AppState>,
    mock: M,
}

async fn fixture() -> Fixture {
    let (url, mock) = mock().await;
    let verifier = JwtVerifier::new(
        format!("{url}/auth/v1/.well-known/jwks.json"),
        None,
        None,
        Some("authenticated".into()),
    );
    verifier.refresh().await.unwrap();
    let token = std::env::temp_dir().join(format!(
        "desktop-proxy-sa-{}-{}",
        std::process::id(),
        url.rsplit(':').next().unwrap()
    ));
    std::fs::write(&token, format!("{SA_TOKEN}\n")).unwrap();
    let c = || reqwest::Client::builder().build().unwrap();
    let state = Arc::new(AppState {
        gate: Gate::new(verifier, JwtCache::new(url.clone(), "anon".into())),
        tickets: Tickets::default(),
        machines: machine_routes::loaded(),
        kube: Some(Kube {
            base: url.clone(),
            token,
            client: c(),
            tls: kube::cluster_tls(None).unwrap(),
        }),
        kasm: Kasm::new(
            format!("{url}/kasm"),
            format!("{url}/nav/open"),
            c(),
            kube::any_cert_tls().unwrap(),
        ),
        guac: Guac::new(format!("{url}/guac"), c()),
        hub: Arc::default(),
    });
    Fixture { state, mock }
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

async fn send(
    state: &Arc<AppState>,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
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

/// The `kasm_session=<id>` pair `/dashboard/kasm/launch` sets for `token`.
async fn kasm_session(state: &Arc<AppState>, token: &str) -> String {
    let auth = bearer(token);
    let r = send(
        state,
        "GET",
        "/dashboard/kasm/launch",
        &[("authorization", &auth)],
        None,
    )
    .await;
    let cookie = header_of(&r.headers, header::SET_COOKIE);
    cookie.split(';').next().unwrap().to_string()
}

#[tokio::test]
async fn a_failed_staff_lookup_is_try_again_not_a_refusal() {
    let f = fixture().await;
    let auth = bearer(&mint("unknown", 3600, SIGNING_PEM));
    let auth = [("authorization", auth.as_str())];
    let ticket = json!({"path": format!("/dashboard/vm/vnc/{VM}")});
    for (method, uri, body) in [
        ("GET", "/dashboard/kasm/workspaces", None),
        ("POST", "/dashboard/tickets", Some(ticket)),
    ] {
        let r = send(&f.state, method, uri, &auth, body).await;
        assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
    }
}

#[tokio::test]
async fn every_route_answers_each_caller_as_the_policy_says() {
    let f = fixture().await;
    let callers: [(&str, Option<String>); 6] = [
        ("none", None),
        ("plain", Some(mint("plain", 3600, SIGNING_PEM))),
        ("viewer", Some(mint("viewer", 3600, SIGNING_PEM))),
        ("manager", Some(mint("manager", 3600, SIGNING_PEM))),
        ("forged", Some(mint("manager", 3600, FORGED_PEM))),
        ("expired", Some(mint("manager", -3600, SIGNING_PEM))),
    ];
    let cases: Vec<(&str, String, Option<Value>, [u16; 6])> = vec![
        (
            "GET",
            "/dashboard/kasm/workspaces".into(),
            None,
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "PUT",
            "/dashboard/kasm/scale/kasm-vpn".into(),
            Some(json!({"replicas": 1})),
            [401, 403, 403, 200, 401, 401],
        ),
        (
            "GET",
            "/dashboard/kasm/launch".into(),
            None,
            [401, 403, 302, 302, 401, 401],
        ),
        (
            "POST",
            "/dashboard/kasm/launch-url/kasm-vpn".into(),
            Some(json!({"url": "https://example.com/"})),
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "GET",
            "/dashboard/kasm/proxy/vnc.html".into(),
            None,
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "POST",
            "/dashboard/kasm/proxy/api/x".into(),
            None,
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "GET",
            format!("/dashboard/vm/vnc/{VM}"),
            None,
            [401, 403, 400, 400, 401, 401],
        ),
        (
            "GET",
            format!("/dashboard/vm/vnc-info/{VM}"),
            None,
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "POST",
            format!("/dashboard/vm/vnc-control/{VM}"),
            Some(json!({"action": "take", "viewer_id": "v"})),
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "GET",
            "/dashboard/vm/vnc-sessions".into(),
            None,
            [401, 403, 200, 200, 401, 401],
        ),
        (
            "GET",
            "/dashboard/guac/proxy/guacamole/".into(),
            None,
            [401, 403, 403, 200, 401, 401],
        ),
        (
            "POST",
            "/dashboard/guac/proxy/guacamole/api/tokens".into(),
            None,
            [401, 403, 403, 200, 401, 401],
        ),
        (
            "GET",
            "/dashboard/guac/proxy/guacamole/websocket-tunnel".into(),
            None,
            [401, 403, 403, 400, 401, 401],
        ),
    ];
    let mut wrong = Vec::new();
    for (method, uri, body, want) in &cases {
        for ((who, token), want) in callers.iter().zip(want) {
            let auth = token.as_deref().map(bearer);
            let headers: Vec<(&str, &str)> = auth
                .as_deref()
                .map(|a| vec![("authorization", a)])
                .unwrap_or_default();
            let got = send(&f.state, method, uri, &headers, body.clone())
                .await
                .status
                .as_u16();
            if got != *want {
                wrong.push(format!("{method} {uri} as {who}: {got}, want {want}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

type Case<'a> = (&'a str, String, Vec<(&'a str, &'a str)>, u16);

#[tokio::test]
async fn a_url_token_counts_nowhere_and_a_cookie_only_where_it_was_set() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let manager = mint("manager", 3600, SIGNING_PEM);
    let kasm_cookie = kasm_session(&f.state, &viewer).await;
    let jwt_cookie = format!("kasm_session={viewer}");
    let site_cookie = format!("sb-access-token={manager}; dashboard_session={manager}");
    let cases: Vec<Case> = vec![
        (
            "GET",
            format!("/dashboard/vm/vnc-info/{VM}?access_token={viewer}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/vm/vnc/{VM}?access_token={viewer}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/vm/vnc-sessions?access_token={viewer}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/kasm/launch?access_token={viewer}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/kasm/proxy/vnc.html?access_token={viewer}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/guac/proxy/guacamole/?access_token={manager}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/guac/proxy/guacamole/websocket-tunnel?access_token={manager}"),
            vec![],
            401,
        ),
        (
            "GET",
            format!("/dashboard/kasm/workspaces?access_token={viewer}"),
            vec![],
            401,
        ),
        (
            "PUT",
            format!("/dashboard/kasm/scale/kasm-vpn?access_token={manager}"),
            vec![],
            401,
        ),
        (
            "POST",
            format!("/dashboard/kasm/launch-url/kasm-vpn?access_token={manager}"),
            vec![],
            401,
        ),
        (
            "GET",
            "/dashboard/kasm/proxy/vnc.html".into(),
            vec![("cookie", kasm_cookie.as_str())],
            200,
        ),
        (
            "GET",
            "/dashboard/kasm/proxy/vnc.html".into(),
            vec![("cookie", jwt_cookie.as_str())],
            401,
        ),
        (
            "GET",
            format!("/dashboard/vm/vnc-info/{VM}"),
            vec![("cookie", kasm_cookie.as_str())],
            401,
        ),
        (
            "GET",
            "/dashboard/kasm/proxy/vnc.html".into(),
            vec![("cookie", site_cookie.as_str())],
            401,
        ),
        (
            "GET",
            "/dashboard/guac/proxy/guacamole/".into(),
            vec![("cookie", site_cookie.as_str())],
            401,
        ),
    ];
    for (method, uri, headers, want) in cases {
        let got = send(&f.state, method, &uri, &headers, None).await.status;
        assert_eq!(got.as_u16(), want, "{method} {uri} {headers:?}");
    }
}

#[tokio::test]
async fn a_bearer_buys_a_ticket_only_for_what_it_may_open() {
    let f = fixture().await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let vnc = format!("/dashboard/vm/vnc/{VM}");
    let guac = "/dashboard/guac/proxy/guacamole/";
    for (auth, path, want) in [
        (None, vnc.as_str(), 401),
        (Some(viewer.as_str()), "/dashboard/kasm/scale/kasm-vpn", 400),
        (Some(viewer.as_str()), guac, 403),
        (Some(viewer.as_str()), vnc.as_str(), 200),
        (Some(manager.as_str()), guac, 200),
    ] {
        let headers: Vec<(&str, &str)> =
            auth.map(|a| vec![("authorization", a)]).unwrap_or_default();
        let r = send(
            &f.state,
            "POST",
            "/dashboard/tickets",
            &headers,
            Some(json!({"path": path})),
        )
        .await;
        assert_eq!(r.status.as_u16(), want, "{auth:?} {path}");
    }

    let r = send(
        &f.state,
        "POST",
        "/dashboard/tickets",
        &[("authorization", viewer.as_str())],
        Some(json!({"path": vnc})),
    )
    .await;
    assert_eq!(header_of(&r.headers, header::CACHE_CONTROL), "no-store");
    let id = r.body["ticket"].as_str().unwrap();
    let now = std::time::Instant::now();
    assert_eq!(
        f.state
            .tickets
            .consume(id, &vnc, Need::View, now)
            .as_deref(),
        viewer.strip_prefix("Bearer ")
    );
    assert_eq!(f.state.tickets.consume(id, &vnc, Need::View, now), None);
}

async fn ticket(state: &Arc<AppState>, who: &str, path: &str) -> String {
    let auth = bearer(&mint(who, 3600, SIGNING_PEM));
    let r = send(
        state,
        "POST",
        "/dashboard/tickets",
        &[("authorization", &auth)],
        Some(json!({"path": path})),
    )
    .await;
    r.body["ticket"].as_str().expect("a ticket").to_string()
}

#[tokio::test]
async fn a_ticket_opens_its_path_once() {
    let f = fixture().await;
    let info = format!("/dashboard/vm/vnc-info/{VM}");
    for (path, want) in [
        (info.as_str(), 200),
        ("/dashboard/vm/vnc-sessions", 200),
        ("/dashboard/kasm/launch", 302),
        ("/dashboard/kasm/proxy/vnc.html", 200),
        ("/dashboard/guac/proxy/guacamole/", 200),
    ] {
        let uri = format!("{path}?ticket={}", ticket(&f.state, "manager", path).await);
        let r = send(&f.state, "GET", &uri, &[], None).await;
        assert_eq!(r.status.as_u16(), want, "{path}");
        let r = send(&f.state, "GET", &uri, &[], None).await;
        assert_eq!(r.status.as_u16(), 401, "{path} replayed");
    }
}

#[tokio::test]
async fn one_users_flood_of_tickets_leaves_anothers_alone() {
    let f = fixture().await;
    let path = "/dashboard/vm/vnc-sessions";
    let before = ticket(&f.state, "manager", path).await;
    let first = ticket(&f.state, "viewer", path).await;
    for _ in 0..40 {
        ticket(&f.state, "viewer", path).await;
    }
    let after = ticket(&f.state, "manager", path).await;
    for (id, want) in [(first, 401), (before, 200), (after, 200)] {
        let uri = format!("{path}?ticket={id}");
        assert_eq!(got(&f.state, &uri, &[]).await, want);
    }
}

/// A viewer's ticketed URL for `vm`'s screen.
async fn screen(state: &Arc<AppState>, vm: &str, viewer_id: &str) -> String {
    let path = format!("/dashboard/vm/vnc/{vm}");
    let id = ticket(state, "viewer", &path).await;
    format!("{path}?ticket={id}&viewer_id={viewer_id}")
}

async fn got(state: &Arc<AppState>, uri: &str, headers: &[(&str, &str)]) -> u16 {
    send(state, "GET", uri, headers, None).await.status.as_u16()
}

#[tokio::test]
async fn a_ticket_is_no_good_elsewhere_or_later() {
    let f = fixture().await;
    let info = format!("/dashboard/vm/vnc-info/{VM}");

    let id = ticket(&f.state, "viewer", &info).await;
    let other = format!("/dashboard/vm/vnc-info/other?ticket={id}");
    assert_eq!(got(&f.state, &other, &[]).await, 401);
    let spent = format!("{info}?ticket={id}");
    assert_eq!(got(&f.state, &spent, &[]).await, 401, "spent by the miss");

    let id = ticket(&f.state, "viewer", "/dashboard/vm/vnc-info").await;
    let below = format!("{info}?ticket={id}");
    assert_eq!(got(&f.state, &below, &[]).await, 401);

    let id = ticket(&f.state, "manager", &info).await;
    let unticketed = format!("/dashboard/kasm/workspaces?ticket={id}");
    assert_eq!(got(&f.state, &unticketed, &[]).await, 401);

    let token = mint("viewer", 3600, SIGNING_PEM);
    let past = std::time::Instant::now()
        .checked_sub(crate::ticket::TTL)
        .unwrap();
    let id = f
        .state
        .tickets
        .mint("viewer", token.clone(), info.clone(), Need::View, past)
        .unwrap();
    let expired = format!("{info}?ticket={id}");
    assert_eq!(got(&f.state, &expired, &[]).await, 401, "expired");

    // A bad ticket is final, whatever else the request carries.
    let cookie = kasm_session(&f.state, &token).await;
    let both = format!("{info}?ticket=nope&access_token={token}");
    assert_eq!(got(&f.state, &both, &[]).await, 401);
    let kasm = "/dashboard/kasm/proxy/vnc.html?ticket=nope";
    assert_eq!(got(&f.state, kasm, &[("cookie", &cookie)]).await, 401);
}

#[tokio::test]
async fn a_ticket_carries_no_right_its_holder_lacks() {
    let f = fixture().await;
    let guac = "/dashboard/guac/proxy/guacamole/";
    let now = std::time::Instant::now();
    for (who, exp_in, need, want) in [
        ("viewer", 3600, Need::Manage, 403),
        ("plain", 3600, Need::Manage, 403),
        ("manager", -3600, Need::Manage, 401),
        ("manager", 3600, Need::View, 401),
        ("manager", 3600, Need::Manage, 200),
    ] {
        let token = mint(who, exp_in, SIGNING_PEM);
        let id = f
            .state
            .tickets
            .mint(who, token, guac.into(), need, now)
            .unwrap();
        let uri = format!("{guac}?ticket={id}");
        assert_eq!(
            got(&f.state, &uri, &[]).await,
            want,
            "{who} {exp_in} {need:?}"
        );
    }
}

#[tokio::test]
async fn a_ticket_never_reaches_an_upstream() {
    let f = fixture().await;
    let path = "/dashboard/kasm/proxy/app/ui.js";
    let id = ticket(&f.state, "viewer", path).await;
    let uri = format!("{path}?a=1&ticket={id}");
    let r = send(&f.state, "GET", &uri, &[], None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["uri"], "/kasm/app/ui.js?a=1");
    assert!(!r.body.to_string().contains(&id));

    let path = "/dashboard/kasm/launch";
    let id = ticket(&f.state, "viewer", path).await;
    let r = send(&f.state, "GET", &format!("{path}?ticket={id}"), &[], None).await;
    assert!(!format!("{:?}", r.headers).contains(&id));

    let base = serve(router(f.state.clone())).await;
    let path = "/dashboard/guac/proxy/guacamole/websocket-tunnel";
    let id = ticket(&f.state, "manager", path).await;
    let uri = format!("{path}?ticket={id}&GUAC_WIDTH=800");
    let proto = [("sec-websocket-protocol", "guacamole")];
    let (mut ws, _) = connect(&base, &uri, &proto).await.unwrap();
    assert_eq!(next_text(&mut ws).await, "query:GUAC_WIDTH=800");
}

#[tokio::test]
async fn each_tab_and_each_reconnect_needs_its_own_ticket() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let path = format!("/dashboard/vm/vnc/{VM}");
    let a = ticket(&f.state, "viewer", &path).await;
    let b = ticket(&f.state, "viewer", &path).await;
    let a_uri = format!("{path}?ticket={a}&viewer_id=a");
    let b_uri = format!("{path}?ticket={b}&viewer_id=b");
    let mut a_ws = Watcher::join(&base, &a_uri).await;
    let _b_ws = Watcher::join(&base, &b_uri).await;

    // The screen is the ticket's user's, as control sees it.
    let own = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let other = bearer(&mint("manager", 3600, SIGNING_PEM));
    assert_eq!(
        control(&f.state, &other, "release", "a").await,
        json!(false)
    );
    assert_eq!(control(&f.state, &own, "take", "b").await, json!(true));
    assert_eq!(control(&f.state, &own, "deny", "a").await, json!(true));
    assert_eq!(control(&f.state, &own, "release", "a").await, json!(true));
    assert_eq!(control(&f.state, &own, "take", "b").await, json!(true));

    a_ws.ws.close(None).await.unwrap();
    assert!(connect(&base, &a_uri, &[]).await.is_err());
    let fresh = ticket(&f.state, "viewer", &path).await;
    let again = format!("{path}?ticket={fresh}&viewer_id=a");
    assert!(connect(&base, &again, &[]).await.is_ok());
}

#[tokio::test]
async fn walks_and_bad_names_are_refused() {
    let f = fixture().await;
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let auth = [("authorization", manager.as_str())];
    for (method, uri, body, want) in [
        ("GET", "/dashboard/kasm/proxy/a/../b", None, 400),
        ("GET", "/dashboard/guac/proxy/%2e%2e/x", None, 400),
        ("GET", "/dashboard/vm/vnc-info/a.b", None, 400),
        (
            "PUT",
            "/dashboard/kasm/scale/a.b",
            Some(json!({"replicas": 1})),
            400,
        ),
        (
            "PUT",
            "/dashboard/kasm/scale/kasm-vpn",
            Some(json!({"replicas": 2})),
            400,
        ),
        (
            "POST",
            "/dashboard/kasm/launch-url/kasm-vpn",
            Some(json!({"url": "http://localhost/"})),
            400,
        ),
        (
            "POST",
            "/dashboard/kasm/launch-url/kasm-vpn",
            Some(json!({})),
            400,
        ),
        (
            "POST",
            "/dashboard/vm/vnc-control/test-desktop",
            Some(json!({"action": "steal", "viewer_id": "v"})),
            400,
        ),
        (
            "POST",
            "/dashboard/vm/vnc-control/test-desktop",
            Some(json!({"action": "take"})),
            400,
        ),
    ] {
        assert_eq!(
            send(&f.state, method, uri, &auth, body)
                .await
                .status
                .as_u16(),
            want,
            "{method} {uri}"
        );
    }
    assert_eq!(f.mock.count("nav:"), 0);
    assert_eq!(f.mock.count("scale:"), 0);
}

#[tokio::test]
async fn kasm_gets_its_password_and_nothing_of_the_caller() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let uri = "/dashboard/kasm/proxy/app/ui.js?a=1&access_token=x";
    let r = send(
        &f.state,
        "GET",
        uri,
        &[
            ("authorization", &bearer(&viewer)),
            ("cookie", &format!("kasm_session={viewer}")),
            ("x-kbve-account-id", "someone"),
            ("x-forwarded-for", "1.2.3.4"),
        ],
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["uri"], "/kasm/app/ui.js?a=1");
    let seen = &r.body["headers"];
    assert_eq!(seen["authorization"], basic(&f.mock.pw()));
    for gone in ["cookie", "x-kbve-account-id", "x-forwarded-for"] {
        assert!(seen.get(gone).is_none(), "{gone} reached kasm");
    }
    assert!(!r.headers.contains_key(header::SET_COOKIE));
    assert_eq!(header_of(&r.headers, header::X_FRAME_OPTIONS), "SAMEORIGIN");
    assert_eq!(
        header_of(&r.headers, header::CONTENT_SECURITY_POLICY),
        "frame-ancestors 'self'"
    );
}

#[tokio::test]
async fn a_rotated_kasm_password_is_read_again_after_a_401() {
    let f = fixture().await;
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    assert_eq!(
        send(&f.state, "GET", "/dashboard/kasm/proxy/vnc.html", &h, None)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(f.mock.count("secret"), 1);
    *f.mock.password.lock().unwrap() = "Password0000000002".into();
    let r = send(&f.state, "GET", "/dashboard/kasm/proxy/vnc.html", &h, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        r.body["headers"]["authorization"],
        basic("Password0000000002")
    );
    assert_eq!(f.mock.count("secret"), 2);

    *f.mock.password.lock().unwrap() = "Password0000000003".into();
    let r = send(
        &f.state,
        "POST",
        "/dashboard/kasm/launch-url/kasm-vpn",
        &h,
        Some(json!({"url": "https://example.com/a"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        r.body,
        json!({"success": true, "workspace": "kasm-vpn", "upstream": "opened"})
    );
    assert_eq!(f.mock.count("nav:https://example.com/a"), 1);
}

#[tokio::test]
async fn launch_redirects_into_novnc_with_a_path_bound_cookie() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let r = send(
        &f.state,
        "GET",
        "/dashboard/kasm/launch",
        &[("authorization", &bearer(&viewer))],
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FOUND);
    assert_eq!(
        header_of(&r.headers, header::LOCATION),
        format!(
            "/dashboard/kasm/proxy/?password={}&autoconnect=1&resize=remote&path=dashboard/kasm/proxy/websockify",
            f.mock.pw()
        )
    );
    let cookie = header_of(&r.headers, header::SET_COOKIE);
    let (pair, attrs) = cookie.split_once(';').unwrap();
    assert_eq!(
        attrs,
        " Path=/dashboard/kasm/proxy/; HttpOnly; Secure; SameSite=Strict; Max-Age=14400"
    );
    let id = pair.strip_prefix("kasm_session=").unwrap();
    assert!(!id.is_empty() && !cookie.contains(&viewer));
    assert_eq!(header_of(&r.headers, header::CACHE_CONTROL), "no-store");
    let r = send(
        &f.state,
        "GET",
        "/dashboard/kasm/proxy/vnc.html",
        &[("cookie", pair)],
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body["headers"].get("cookie").is_none());
}

#[tokio::test]
async fn scale_and_workspaces_speak_to_the_apiserver_as_the_pod() {
    let f = fixture().await;
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let h = [("authorization", manager.as_str())];
    let r = send(
        &f.state,
        "PUT",
        "/dashboard/kasm/scale/kasm-vpn",
        &h,
        Some(json!({"replicas": 0})),
    )
    .await;
    assert_eq!(
        r.body,
        json!({"success": true, "deployment": "kasm-vpn", "replicas": 0})
    );
    let scaled = f
        .mock
        .seen
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.starts_with("scale:"))
        .cloned();
    let body: Value =
        serde_json::from_str(scaled.unwrap().strip_prefix("scale:").unwrap()).unwrap();
    assert_eq!(body["kind"], "Scale");
    assert_eq!(
        body["metadata"],
        json!({"name": "kasm-vpn", "namespace": "kasm"})
    );
    assert_eq!(body["spec"]["replicas"], 0);

    let r = send(&f.state, "GET", "/dashboard/kasm/workspaces", &h, None).await;
    assert_eq!(r.body["items"][0]["metadata"]["name"], "kasm-vpn");
}

async fn connect(
    base: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> Result<
    (
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        HeaderMap,
    ),
    tokio_tungstenite::tungstenite::Error,
> {
    let mut req = format!("{}{path}", kube::ws_scheme(base))
        .into_client_request()
        .unwrap();
    for (k, v) in headers {
        req.headers_mut().insert(
            header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            HeaderValue::from_str(v).unwrap(),
        );
    }
    let (ws, resp) = tokio_tungstenite::connect_async(req).await?;
    Ok((ws, resp.headers().clone()))
}

async fn next_text<S>(ws: &mut S) -> String
where
    S: futures_util::Stream<Item = Result<TungMsg, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("no frame within 5s")
            .expect("socket ended")
            .expect("socket failed");
        match msg {
            TungMsg::Binary(b) => return String::from_utf8_lossy(&b).into_owned(),
            TungMsg::Text(t) => return t.as_str().to_owned(),
            _ => continue,
        }
    }
}

async fn control(state: &Arc<AppState>, auth: &str, action: &str, who: &str) -> Value {
    send(
        state,
        "POST",
        &format!("/dashboard/vm/vnc-control/{VM}"),
        &[("authorization", auth)],
        Some(json!({"action": action, "viewer_id": who})),
    )
    .await
    .body["ok"]
        .clone()
}

async fn until<F: Fn() -> bool>(what: &str, f: F) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

impl Mock {
    async fn sees(&self, prefix: &str, want: &[&str]) {
        self.sees_within(3, prefix, want).await;
    }

    async fn sees_within(&self, secs: u32, prefix: &str, want: &[&str]) {
        for _ in 0..secs * 20 {
            if self.all(prefix) == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(self.all(prefix), want);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn key(down: u8, sym: u8) -> [u8; 8] {
    [rfb::KEY, down, 0, 0, 0, 0, 0, sym]
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A viewer past its handshake. `follow` fails the test on a stream that
/// starts anywhere but between messages.
struct Watcher {
    ws: Ws,
    follow: Follow,
    size: (u16, u16),
    part: Vec<u8>,
    ready: std::collections::VecDeque<Vec<u8>>,
}

/// noVNC 1.7's setup at depth 24 (core/rfb.js `_negotiateServerInit`).
fn novnc_setup() -> Vec<u8> {
    let mut m = vec![rfb::SET_PIXEL_FORMAT, 0, 0, 0];
    m.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]);
    let encodings: [i32; 13] = [
        1, 7, -260, 16, 0, -26, -254, -223, -224, -258, -261, -308, -239,
    ];
    m.extend([rfb::SET_ENCODINGS, 0, 0, encodings.len() as u8]);
    m.extend(encodings.iter().flat_map(|e| e.to_be_bytes()));
    m
}

impl Watcher {
    async fn join(base: &str, path: &str) -> Self {
        let mut w = Self::meet(base, path).await;
        w.say(novnc_setup()).await;
        w
    }

    /// Up to the screen's init, before the viewer has set itself up.
    async fn meet(base: &str, path: &str) -> Self {
        let (ws, _) = connect(base, path, &[]).await.unwrap();
        let mut w = Self {
            ws,
            follow: Follow::new((0, 0)),
            size: (0, 0),
            part: Vec::new(),
            ready: Default::default(),
        };
        assert_eq!(w.bytes().await, rfb::VERSION);
        w.say(rfb::VERSION).await;
        assert_eq!(w.bytes().await, [1, 1]);
        w.say([1]).await;
        assert_eq!(w.bytes().await, [0; 4]);
        w.say([1]).await;
        let init = w.bytes().await;
        assert_eq!(&init[24..], b"QEMU");
        w.size = (rfb::u16_at(&init, 0), rfb::u16_at(&init, 2));
        w
    }

    async fn say(&mut self, b: impl AsRef<[u8]>) {
        let b = Bytes::copy_from_slice(b.as_ref());
        self.ws.send(TungMsg::Binary(b)).await.unwrap();
    }

    async fn bytes(&mut self) -> Vec<u8> {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(5), self.ws.next())
                .await
                .expect("no frame within 5s")
                .expect("socket ended")
                .expect("socket failed");
            match msg {
                TungMsg::Binary(b) => return b.to_vec(),
                TungMsg::Close(c) => panic!("closed: {c:?}"),
                _ => continue,
            }
        }
    }

    /// The next whole message.
    async fn message(&mut self) -> Vec<u8> {
        loop {
            if let Some(m) = self.ready.pop_front() {
                return m;
            }
            let got = Bytes::from(self.bytes().await);
            for (starts, piece) in self.follow.feed(&got).expect("a stream that reads") {
                if starts.is_some() && !self.part.is_empty() {
                    self.ready.push_back(std::mem::take(&mut self.part));
                }
                self.part.extend_from_slice(&piece);
            }
            if self.follow.idle() && !self.part.is_empty() {
                self.ready.push_back(std::mem::take(&mut self.part));
            }
        }
    }

    /// Reads until `want` comes, and returns what came before it.
    async fn reads_to(&mut self, want: &[u8]) -> Vec<Vec<u8>> {
        let mut before = Vec::new();
        loop {
            match self.message().await {
                m if m == want => return before,
                m => before.push(m),
            }
            assert!(before.len() < 20, "never came");
        }
    }

    /// Gives the proxy time to have passed on what it should not have.
    async fn drained(&mut self) {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

#[tokio::test]
async fn vnc_viewers_share_one_upstream_and_only_the_controller_types() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let proto = [("sec-websocket-protocol", "binary.k8s.io")];

    let (_, granted) = connect(&base, &screen(&f.state, VM, "z").await, &proto)
        .await
        .unwrap();
    assert_eq!(
        header_of(&granted, header::SEC_WEBSOCKET_PROTOCOL),
        "binary.k8s.io"
    );
    until("z to come", || f.mock.count("vnc") == 1).await;
    until("z to leave", || f.state.hub.list().is_empty()).await;

    let mut a = Watcher::join(&base, &screen(&f.state, VM, "a").await).await;
    let mut b = Watcher::join(&base, &screen(&f.state, VM, "b").await).await;
    assert_eq!(f.mock.count("vnc"), 2, "one upstream for both");

    let info = f.state.hub.info(&format!("angelscript/{VM}"));
    assert_eq!(info.viewers, 2);
    assert_eq!(info.controller_viewer_id.as_deref(), Some("a"));

    b.say(key(1, 0x62)).await;
    b.say([rfb::POINTER, 1, 0, 1, 0, 1]).await;
    b.say([rfb::CUT_TEXT, 0, 0, 0, 0, 0, 0, 1, b'x']).await;
    b.say([rfb::QEMU, 0, 0, 1, 0, 0, 0, 0x62, 0, 0, 0, 1]).await;
    // Two messages at once are two messages, and a watcher's still go nowhere.
    b.say([key(0, 0x63), key(0, 0x64)].concat()).await;
    b.say(rfb::ask_frame(true, (16, 16))).await;
    b.drained().await;
    let up = key(0, 0x61);
    a.say(&up[..3]).await;
    a.say(&up[3..]).await;
    f.mock.sees("input:", &[&hex(&up)]).await;

    let auth = bearer(&viewer);
    let h = [("authorization", auth.as_str())];
    assert_eq!(control(&f.state, &auth, "take", "b").await, json!(true));
    let r = send(
        &f.state,
        "GET",
        &format!("/dashboard/vm/vnc-info/{VM}"),
        &h,
        None,
    )
    .await;
    assert_eq!(r.body["pending"]["requester_viewer_id"], "b");
    assert_eq!(control(&f.state, &auth, "deny", "b").await, json!(false));
    assert_eq!(control(&f.state, &auth, "deny", "a").await, json!(true));
    assert_eq!(control(&f.state, &auth, "release", "a").await, json!(true));
    assert_eq!(control(&f.state, &auth, "take", "b").await, json!(true));
    let r = send(
        &f.state,
        "GET",
        &format!("/dashboard/vm/vnc-info/{VM}"),
        &h,
        None,
    )
    .await;
    assert_eq!(r.body["controller_viewer_id"], "b");
    assert_eq!(r.body["pending"], Value::Null);
    assert_eq!(r.body["has_primary"], true);
    let r = send(&f.state, "GET", "/dashboard/vm/vnc-sessions", &h, None).await;
    assert_eq!(r.body["sessions"][0]["viewers"], 2);

    a.say(key(0, 0x62)).await;
    a.drained().await;
    b.say(key(0, 0x63)).await;
    f.mock
        .sees("input:", &[&hex(&key(0, 0x61)), &hex(&key(0, 0x63))])
        .await;

    a.ws.close(None).await.unwrap();
    b.ws.close(None).await.unwrap();
    let hub = f.state.hub.clone();
    until("the last viewer to close the session", || {
        hub.list().is_empty()
    })
    .await;
}

async fn closing<S>(ws: &mut S) -> (u16, String)
where
    S: futures_util::Stream<Item = Result<TungMsg, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("no close within 5s")
            .expect("ended without a close frame")
            .expect("socket failed");
        if let TungMsg::Close(frame) = msg {
            let frame = frame.expect("a close says why");
            return (frame.code.into(), frame.reason.as_str().to_owned());
        }
    }
}

#[tokio::test]
async fn a_screen_that_will_not_open_says_why() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let path = screen(&f.state, "stopped", "a").await;
    let (mut ws, _) = connect(&base, &path, &[]).await.unwrap();
    let (code, reason) = closing(&mut ws).await;
    assert_eq!(code, 1011);
    assert_eq!(reason, "The screen is not running");
    assert!(f.state.hub.list().is_empty());
}

struct Show {
    f: Fixture,
    base: String,
    token: String,
}

impl Show {
    async fn new() -> Self {
        let f = fixture().await;
        let base = serve(router(f.state.clone())).await;
        let token = mint("viewer", 3600, SIGNING_PEM);
        Self { f, base, token }
    }

    async fn path(&self, vm: &str, id: &str) -> String {
        screen(&self.f.state, vm, id).await
    }

    async fn joins(&self, id: &str) -> Watcher {
        Watcher::join(&self.base, &self.path(VM, id).await).await
    }

    async fn control(&self, action: &str, id: &str) {
        let ok = control(&self.f.state, &bearer(&self.token), action, id).await;
        assert_eq!(ok, json!(true), "{action} {id}");
    }
}

#[tokio::test]
async fn a_viewer_joins_a_screen_however_much_it_has_shown() {
    let show = Show::new().await;
    let full = picture(16, 16, 0xee);
    let mut a = show.joins("a").await;
    a.reads_to(&full).await;
    for _ in 0..2 {
        a.say(key(1, FLOOD)).await;
        a.reads_to(&picture(1280, 1024, 0xff)).await;
    }

    let mut b = show.joins("b").await;
    let before = b.reads_to(&full).await;
    let sent: usize = before.iter().map(Vec::len).sum();
    assert!(sent < 1024, "the past was replayed: {sent} bytes");
    a.reads_to(&full).await;
    a.say(key(1, 0x61)).await;
    let mock = show.f.mock.clone();
    until("a to still drive", || {
        mock.all("input:").contains(&hex(&key(1, 0x61)))
    })
    .await;
    assert_eq!(show.f.mock.count("vnc"), 1);
    assert_eq!(show.f.mock.count("ask:full"), 2, "one each");
}

#[tokio::test]
async fn a_viewer_who_joins_mid_frame_starts_at_the_next() {
    let show = Show::new().await;
    let full = picture(16, 16, 0xee);
    let mut a = show.joins("a").await;
    a.reads_to(&full).await;
    a.say(key(1, HALF)).await;
    show.f.mock.sees("input:", &[&hex(&key(1, HALF))]).await;
    a.drained().await;

    let mut b = show.joins("b").await;
    let mock = show.f.mock.clone();
    until("b's frame to be asked for", || mock.count("ask:full") == 2).await;
    a.say(key(1, REST)).await;
    let half = picture(8, 8, 0xaa);
    let before = b.reads_to(&full).await;
    assert_eq!(before, [rect(16, 16, -223)], "only its primer");
    a.reads_to(&half).await;
    a.reads_to(&full).await;
}

#[tokio::test]
async fn a_late_viewer_is_told_the_size_and_the_cursor() {
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    a.reads_to(&picture(16, 16, 0xee)).await;
    a.say(key(1, RESIZE)).await;
    a.reads_to(&rect(32, 8, -223)).await;
    a.say(key(1, CURSOR)).await;
    a.reads_to(&cursor()).await;

    let mut b = show.joins("b").await;
    assert_eq!(b.size, (32, 8));
    let before = b.reads_to(&picture(32, 8, 0xee)).await;
    let primer = [&[0, 0, 0, 2][..], &cursor()[4..], &rect(32, 8, -223)[4..]].concat();
    assert_eq!(before, [primer], "desktop size last");
}

#[tokio::test]
async fn the_hub_alone_sets_the_screen_up() {
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    a.reads_to(&picture(16, 16, 0xee)).await;
    a.say(novnc_setup()).await;
    a.drained().await;
    let set_up = rfb::set_up();
    show.f
        .mock
        .sees("setup:", &[&hex(&set_up[..20]), &hex(&set_up[20..])])
        .await;
}

#[tokio::test]
async fn a_viewer_that_cannot_take_the_shared_stream_is_refused() {
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    a.reads_to(&picture(16, 16, 0xee)).await;

    let raw_only = [rfb::SET_ENCODINGS, 0, 0, 1, 0, 0, 0, 0];
    let mut rgb565 = novnc_setup();
    rgb565[4..17].copy_from_slice(&[16, 16, 0, 1, 0, 31, 0, 63, 0, 31, 11, 5, 0]);
    let ask = rfb::ask_frame(false, (16, 16)).to_vec();
    for (setup, why) in [
        (raw_only.to_vec(), "cannot decode"),
        (rgb565, "pixel format"),
        (ask, "did not say"),
    ] {
        let path = show.path(VM, "b").await;
        let mut b = Watcher::meet(&show.base, &path).await;
        b.say(&setup).await;
        let (code, reason) = closing(&mut b.ws).await;
        assert_eq!(code, 1003, "{reason}");
        assert!(reason.contains(why), "{reason}");
    }

    let mut c = show.joins("c").await;
    c.reads_to(&picture(16, 16, 0xee)).await;
    c.say(raw_only).await;
    let (code, reason) = closing(&mut c.ws).await;
    assert_eq!(
        (code, reason.contains("cannot decode")),
        (1003, true),
        "{reason}"
    );
    a.say(rfb::ask_frame(false, (16, 16))).await;
    a.reads_to(&picture(16, 16, 0xee)).await;
}

#[tokio::test]
async fn the_picture_keeps_moving_whoever_stops_asking_for_it() {
    let show = Show::new().await;
    let mock = show.f.mock.clone();
    let ask = rfb::ask_frame(true, (16, 16));

    // Holds control, and stalls in its handshake.
    let (_stalled, _) = connect(&show.base, &show.path(VM, "s").await, &[])
        .await
        .unwrap();
    until("it to be let in", || show.f.state.hub.list().len() == 1).await;
    let mut a = show.joins("a").await;
    for _ in 0..3 {
        a.say(&ask).await;
    }
    mock.sees("ask:more", &["", "", ""]).await;

    // a paces, and has frozen.
    let mut b = show.joins("b").await;
    let asks = mock.count("ask:more");
    b.say(&ask).await;
    until("b's request to count", || mock.count("ask:more") > asks).await;

    // Nor do the others' requests add up.
    let asks = mock.count("ask:more");
    for _ in 0..50 {
        b.say(&ask).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let more = mock.count("ask:more") - asks;
    assert!((1..10).contains(&more), "{more} of 50");

    a.ws.close(None).await.unwrap();
    until("a to leave", || show.f.state.hub.list()[0].viewers == 2).await;
    let asks = mock.count("ask:more");
    for _ in 0..3 {
        b.say(&ask).await;
    }
    until("b to pace", || mock.count("ask:more") >= asks + 3).await;
}

/// How long the screen takes to answer after a flood of the shortest messages
/// that reach nothing upstream, sent `size` bytes at a time.
async fn flood(w: &mut Watcher, size: usize) -> Duration {
    let flood = novnc_setup()[..20].repeat(rfb::MAX_FRAME / 20);
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let began = std::time::Instant::now();
        for part in flood.chunks(size) {
            w.say(part).await;
        }
        w.say(key(1, CURSOR)).await;
        w.reads_to(&cursor()).await;
        best = best.min(began.elapsed());
    }
    best
}

#[tokio::test]
async fn a_flood_costs_the_same_however_it_is_framed() {
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    a.reads_to(&picture(16, 16, 0xee)).await;
    let in_parts = flood(&mut a, 4096).await;
    let at_once = flood(&mut a, rfb::MAX_FRAME).await;
    // Equal if each message costs the same; a hundredfold if each costs a copy
    // of all that follows it.
    assert!(
        at_once < in_parts * 8,
        "{at_once:?} at once, {in_parts:?} in parts"
    );
}

#[tokio::test]
async fn a_viewer_may_paste_all_the_screen_takes_and_no_more() {
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    let mut paste = vec![rfb::CUT_TEXT, 0, 0, 0, 0, 0x10, 0, 0];
    paste.resize(8 + (1 << 20), b'x');
    a.say(&paste).await;
    show.f.mock.sees("input:", &[&hex(&paste)]).await;

    // Whole messages, so only its length is wrong with it.
    let long = [rfb::SET_ENCODINGS, 0, 0, 0].repeat(rfb::MAX_FRAME / 4 + 1);
    let refused = async {
        let _ = a.ws.send(TungMsg::Binary(long.into())).await;
        while let Some(Ok(_)) = a.ws.next().await {}
    };
    let refused = tokio::time::timeout(Duration::from_secs(5), refused).await;
    assert!(refused.is_ok(), "still connected");
}

#[tokio::test]
async fn what_the_last_controller_held_is_let_go() {
    const CTRL: u8 = 0xe3;
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    let mut b = show.joins("b").await;
    let down = hex(&key(1, CTRL));
    let up = hex(&key(0, CTRL));
    let (press, unpress) = ("050100050006", "050000050006");

    a.say(key(1, CTRL)).await;
    a.say([rfb::POINTER, 1, 0, 5, 0, 6]).await;
    let mut seen = vec![down.as_str(), press];
    show.f.mock.sees("input:", &seen).await;
    show.control("release", "a").await;
    seen.extend([up.as_str(), unpress]);
    show.f.mock.sees("input:", &seen).await;

    show.control("take", "b").await;
    b.say(key(1, CTRL)).await;
    seen.push(&down);
    show.f.mock.sees("input:", &seen).await;
    show.control("take", "a").await;
    seen.push(&up);
    show.f.mock.sees_within(8, "input:", &seen).await;
    b.say(key(0, CTRL)).await;

    a.say(key(1, CTRL)).await;
    seen.push(&down);
    show.f.mock.sees("input:", &seen).await;
    a.ws.close(None).await.unwrap();
    seen.push(&up);
    show.f.mock.sees("input:", &seen).await;

    b.say(key(1, CTRL)).await;
    b.say(key(0, CTRL)).await;
    seen.extend([down.as_str(), up.as_str()]);
    show.f.mock.sees("input:", &seen).await;
    show.control("release", "b").await;
    show.control("take", "b").await;
    b.drained().await;
    show.f.mock.sees("input:", &seen).await;

    b.say(key(1, CTRL)).await;
    b.ws.close(None).await.unwrap();
    seen.extend([down.as_str(), up.as_str()]);
    show.f.mock.sees("input:", &seen).await;
}

#[tokio::test]
async fn a_viewer_who_asks_for_the_whole_screen_gets_it() {
    let show = Show::new().await;
    let mock = show.f.mock.clone();
    let mut a = show.joins("a").await;
    a.reads_to(&picture(16, 16, 0xee)).await;
    a.say(rfb::ask_frame(false, (16, 16))).await;
    until("a's full request to pass", || mock.count("ask:full") == 2).await;
    a.reads_to(&picture(16, 16, 0xee)).await;
    a.say(rfb::ask_frame(true, (16, 16))).await;
    until("a's next to pass", || mock.count("ask:more") == 1).await;
    assert_eq!(mock.count("ask:full"), 2);
}

#[tokio::test]
async fn what_is_held_is_let_go_when_control_is_released_and_taken_straight_back() {
    const SHIFT: u8 = 0xe1;
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    let _b = show.joins("b").await;
    let (down, up) = (hex(&key(1, SHIFT)), hex(&key(0, SHIFT)));
    a.say(key(1, SHIFT)).await;
    show.f.mock.sees("input:", &[&down]).await;
    show.control("release", "a").await;
    show.control("take", "a").await;
    show.f.mock.sees("input:", &[&down, &up]).await;
    a.say(key(1, 0x61)).await;
    let typed = hex(&key(1, 0x61));
    show.f.mock.sees("input:", &[&down, &up, &typed]).await;
}

#[tokio::test]
async fn a_screen_that_hangs_up_says_goodbye_and_opens_again() {
    let show = Show::new().await;
    let mut a = show.joins("a").await;
    let mut b = show.joins("b").await;
    a.say(key(1, HANG_UP)).await;
    assert_eq!(closing(&mut a.ws).await.0, 1001);
    assert_eq!(closing(&mut b.ws).await.0, 1001);
    let mut c = show.joins("c").await;
    c.reads_to(&picture(16, 16, 0xee)).await;
}

#[tokio::test]
async fn an_unreachable_screen_holds_up_no_other() {
    let show = Show::new().await;
    let path = show.path("unreachable", "a").await;
    let (_stuck, _) = connect(&show.base, &path, &[]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let joined = tokio::time::timeout(Duration::from_secs(3), show.joins("b"));
    assert!(joined.await.is_ok());
}

#[tokio::test]
async fn a_browser_that_stops_answering_gives_up_the_screen() {
    let f = fixture().await;
    let mut state = Arc::try_unwrap(f.state).ok().unwrap();
    state.hub = Arc::new(crate::hub::Hub::beating(crate::hub::Beat {
        every: Duration::from_millis(100),
        dead: Duration::from_millis(500),
    }));
    let state = Arc::new(state);
    let base = serve(router(state.clone())).await;
    let mut ws = Watcher::join(&base, &screen(&state, VM, "a").await)
        .await
        .ws;

    // Reading answers the pings; an idle viewer who still does keeps its place.
    let idle = tokio::time::timeout(Duration::from_millis(1500), async {
        while let Some(Ok(_)) = ws.next().await {}
    });
    assert!(idle.await.is_err(), "dropped while it was answering");
    assert_eq!(state.hub.list().len(), 1);

    // `ws` is still open, only no longer read.
    let hub = state.hub.clone();
    until("the silent viewer to be dropped", || hub.list().is_empty()).await;
    drop(ws);
}

#[tokio::test]
async fn one_viewer_cannot_act_under_anothers_id() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let _a = Watcher::join(&base, &screen(&f.state, VM, "a").await).await;

    let other = bearer(&mint("manager", 3600, SIGNING_PEM));
    for action in ["release", "deny", "take"] {
        assert_eq!(control(&f.state, &other, action, "a").await, json!(false));
    }
    let own = bearer(&viewer);
    assert_eq!(control(&f.state, &own, "release", "a").await, json!(true));
}

#[tokio::test]
async fn the_kasm_viewer_reaches_websockify_by_its_cookie() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let cookie = kasm_session(&f.state, &viewer).await;
    let (mut ws, granted) = connect(
        &base,
        "/dashboard/kasm/proxy/websockify",
        &[("cookie", &cookie), ("sec-websocket-protocol", "binary")],
    )
    .await
    .unwrap();
    assert_eq!(
        header_of(&granted, header::SEC_WEBSOCKET_PROTOCOL),
        "binary"
    );
    let kasm_upstream = f.state.kasm.upstream.clone();
    assert_eq!(
        next_text(&mut ws).await,
        format!("KASM origin={kasm_upstream}")
    );
    ws.send(TungMsg::Binary(Bytes::from_static(b"k")))
        .await
        .unwrap();
    assert_eq!(next_text(&mut ws).await, "echo:k");

    let refused = connect(&base, "/dashboard/kasm/proxy/websockify", &[]).await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn one_users_flood_of_launches_leaves_anothers_console_open() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let manager = mint("manager", 3600, SIGNING_PEM);
    let before = kasm_session(&f.state, &manager).await;
    let first = kasm_session(&f.state, &viewer).await;
    for _ in 0..40 {
        kasm_session(&f.state, &viewer).await;
    }
    let after = kasm_session(&f.state, &manager).await;
    for (cookie, want) in [(first, 401), (before, 200), (after, 200)] {
        let uri = "/dashboard/kasm/proxy/vnc.html";
        assert_eq!(got(&f.state, uri, &[("cookie", &cookie)]).await, want);
    }
}

#[tokio::test]
async fn a_kasm_desktop_is_shared_unread() {
    let show = Show::new().await;
    let cookie = kasm_session(&show.f.state, &show.token).await;
    let ws = "/dashboard/kasm/proxy/websockify";
    let headers = [("cookie", cookie.as_str())];
    let (mut a, _) = connect(&show.base, ws, &headers).await.unwrap();
    assert!(next_text(&mut a).await.starts_with("KASM"));
    let (mut b, _) = connect(&show.base, ws, &headers).await.unwrap();
    assert!(next_text(&mut b).await.starts_with("KASM"), "replayed");
    let say = |s: &'static str| TungMsg::Binary(Bytes::from_static(s.as_bytes()));
    b.send(say("from-b")).await.unwrap();
    a.send(say("from-a")).await.unwrap();
    assert_eq!(next_text(&mut a).await, "echo:from-a");
    assert_eq!(next_text(&mut b).await, "echo:from-a", "b only watches");
    assert_eq!(show.f.mock.count("kasm-ws"), 1);

    a.send(say("flood")).await.unwrap();
    assert_eq!(next_text(&mut a).await.len(), 5 * 1024 * 1024);
    let (mut c, _) = connect(&show.base, ws, &headers).await.unwrap();
    let (code, reason) = closing(&mut c).await;
    assert_eq!(code, 1013);
    assert!(reason.ends_with("has left"), "cut short: {reason}");
    a.send(say("still")).await.unwrap();
    assert_eq!(next_text(&mut a).await, "echo:still");
    a.send(TungMsg::Text("typed".into())).await.unwrap();
    assert_eq!(
        next_text(&mut a).await,
        "echo:text:typed",
        "text stays text"
    );
}

#[tokio::test]
async fn another_sites_page_cannot_open_the_kasm_socket() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let cookie = kasm_session(&f.state, &viewer).await;
    let auth = bearer(&viewer);
    let ws = "/dashboard/kasm/proxy/websockify";
    let own = base.replace("http://", "https://");
    let (mut ok, _) = connect(&base, ws, &[("cookie", &cookie), ("origin", &own)])
        .await
        .unwrap();
    assert!(next_text(&mut ok).await.starts_with("KASM origin="));

    let id = ticket(&f.state, "viewer", ws).await;
    let ticketed = format!("{ws}?ticket={id}");
    for origin in ["https://meme.kbve.com", "https://evil.example", "null"] {
        for (path, cred) in [
            (ws, ("cookie", cookie.as_str())),
            (ws, ("authorization", auth.as_str())),
            (ticketed.as_str(), ("x-none", "")),
        ] {
            match connect(&base, path, &[cred, ("origin", origin)]).await {
                Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
                    assert_eq!(r.status(), StatusCode::FORBIDDEN, "{origin} {path}")
                }
                other => panic!("{origin} opened {path}: {:?}", other.map(|_| ())),
            }
        }
    }
    assert_eq!(f.mock.count("kasm-ws"), 1);
}

#[tokio::test]
async fn another_sites_page_cannot_spend_the_kasm_cookie() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let cookie = kasm_session(&f.state, &viewer).await;
    let auth = bearer(&viewer);
    let c = ("cookie", cookie.as_str());
    let b = ("authorization", auth.as_str());
    let own = ("origin", "https://kbve.com");
    let sibling = ("origin", "https://meme.kbve.com");
    let cases = vec![
        ("POST", vec![c], 200),
        ("POST", vec![c, own], 200),
        ("POST", vec![c, sibling], 403),
        ("DELETE", vec![c, ("origin", "null")], 403),
        ("GET", vec![c, ("sec-fetch-site", "same-origin")], 200),
        ("GET", vec![c, ("sec-fetch-site", "none")], 200),
        ("GET", vec![c, ("sec-fetch-site", "same-site")], 403),
        ("POST", vec![b, sibling], 200),
        ("POST", vec![sibling], 401),
    ];
    for (method, mut headers, want) in cases {
        headers.push(("host", "kbve.com"));
        let uri = "/dashboard/kasm/proxy/api/x";
        let got = send(&f.state, method, uri, &headers, None).await.status;
        assert_eq!(got.as_u16(), want, "{method} {headers:?}");
    }
}

#[tokio::test]
async fn a_planted_kasm_cookie_does_not_shadow_the_real_one() {
    let f = fixture().await;
    let viewer = mint("viewer", 3600, SIGNING_PEM);
    let real = kasm_session(&f.state, &viewer).await;
    let uri = "/dashboard/kasm/proxy/vnc.html";
    let both = format!("kasm_session=junk; {real}");
    assert_eq!(got(&f.state, uri, &[("cookie", &both)]).await, 200);
    let split = [("cookie", "kasm_session=junk"), ("cookie", real.as_str())];
    let mut req = Request::builder().uri(uri);
    for (k, v) in split {
        req = req.header(k, v);
    }
    let res = router(f.state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let flood = format!("{}; {real}", ["kasm_session=junk"; 8].join("; "));
    assert_eq!(got(&f.state, uri, &[("cookie", &flood)]).await, 401);
}

/// The `guac_session=<id>` pair redeeming a ticket for `path` sets, and its attributes.
async fn guac_session(state: &Arc<AppState>, path: &str) -> (String, String) {
    let id = ticket(state, "manager", path).await;
    let r = send(state, "GET", &format!("{path}?ticket={id}"), &[], None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(header_of(&r.headers, header::CACHE_CONTROL), "no-store");
    let cookie = header_of(&r.headers, header::SET_COOKIE);
    let (pair, attrs) = cookie.split_once(';').unwrap();
    (pair.to_string(), attrs.to_string())
}

#[tokio::test]
async fn the_guacamole_page_fetches_its_own_files_by_the_ticket_cookie() {
    let f = fixture().await;
    let page = "/dashboard/guac/proxy/guacamole/";
    let (pair, attrs) = guac_session(&f.state, page).await;
    assert_eq!(
        attrs,
        " Path=/dashboard/guac/proxy/; HttpOnly; Secure; SameSite=Strict; Max-Age=900"
    );
    assert!(pair.starts_with("guac_session=") && !attrs.contains("Domain"));

    let c = ("cookie", pair.as_str());
    for sub in ["app.js", "api/tokens", "api/session/data/x"] {
        let uri = format!("{page}{sub}");
        let r = send(&f.state, "GET", &uri, &[c], None).await;
        assert_eq!(r.status, StatusCode::OK, "{sub}");
        assert_eq!(r.body["uri"], format!("/guac/guacamole/{sub}"));
        assert!(r.body["headers"].get("cookie").is_none());
        assert!(r.body["headers"].get("authorization").is_none());
        assert_eq!(header_of(&r.headers, header::SET_COOKIE), "");
        assert_eq!(got(&f.state, &uri, &[]).await, 401, "{sub} bare");
    }
    let login = format!("{page}api/tokens");
    let null_origin = [c, ("origin", "null"), ("sec-fetch-site", "same-origin")];
    let r = send(&f.state, "POST", &login, &null_origin, None).await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "same-origin POST under no-referrer"
    );
    let null_cross = [c, ("origin", "null"), ("sec-fetch-site", "cross-site")];
    let r = send(&f.state, "POST", &login, &null_cross, None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let junk_first = format!("guac_session=junk; {pair}");
    assert_eq!(
        got(
            &f.state,
            &format!("{page}app.js"),
            &[("cookie", &junk_first)]
        )
        .await,
        200
    );

    let base = serve(router(f.state.clone())).await;
    let tunnel = format!("{page}websocket-tunnel?GUAC_WIDTH=800");
    let proto = ("sec-websocket-protocol", "guacamole");
    let (mut ws, _) = connect(&base, &tunnel, &[c, proto]).await.unwrap();
    assert_eq!(next_text(&mut ws).await, "query:GUAC_WIDTH=800");
    assert!(connect(&base, &tunnel, &[proto]).await.is_err());
}

#[tokio::test]
async fn the_guacamole_cookie_is_only_ours_to_spend() {
    let f = fixture().await;
    let page = "/dashboard/guac/proxy/guacamole/";
    let (pair, _) = guac_session(&f.state, page).await;
    let c = ("cookie", pair.as_str());
    let host = ("host", "kbve.com");
    let app = format!("{page}app.js");
    for (headers, want) in [
        (vec![c, host, ("origin", "https://kbve.com")], 200),
        (vec![c, host, ("origin", "https://meme.kbve.com")], 403),
        (vec![c, host, ("sec-fetch-site", "same-site")], 403),
    ] {
        let r = send(&f.state, "POST", &app, &headers, None).await;
        assert_eq!(r.status.as_u16(), want, "{headers:?}");
    }

    let base = serve(router(f.state.clone())).await;
    let tunnel = format!("{page}websocket-tunnel");
    let sibling = ("origin", "https://meme.kbve.com");
    match connect(&base, &tunnel, &[c, sibling]).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
            assert_eq!(r.status(), StatusCode::FORBIDDEN)
        }
        other => panic!("a sibling opened the tunnel: {:?}", other.map(|_| ())),
    }

    let kasm = kasm_session(&f.state, &mint("manager", 3600, SIGNING_PEM)).await;
    let crossed = kasm.replacen("kasm_session", "guac_session", 1);
    assert_eq!(got(&f.state, &app, &[("cookie", &crossed)]).await, 401);

    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let r = send(&f.state, "GET", page, &[("authorization", &manager)], None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        header_of(&r.headers, header::SET_COOKIE),
        "",
        "only a ticket buys one"
    );
}

#[tokio::test]
async fn a_stale_guacamole_cookie_neither_outranks_a_fresh_token_nor_hides_a_live_one() {
    let f = fixture().await;
    let page = "/dashboard/guac/proxy/guacamole/";
    let sessions = &f.state.guac.sessions;
    let now = std::time::Instant::now();
    let stale = sessions
        .open("manager", mint("manager", -3600, SIGNING_PEM), now)
        .unwrap();
    let stale = format!("guac_session={stale}");
    let (live, _) = guac_session(&f.state, page).await;
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));

    let fresh = [("authorization", manager.as_str()), ("cookie", &stale)];
    assert_eq!(got(&f.state, page, &fresh).await, 200);
    assert_eq!(got(&f.state, page, &[("cookie", &stale)]).await, 401);
    let both = format!("{stale}; {live}");
    assert_eq!(got(&f.state, page, &[("cookie", &both)]).await, 200);
}

#[tokio::test]
async fn a_proxied_page_sends_no_referer_onward() {
    let f = fixture().await;
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    for uri in [
        "/dashboard/guac/proxy/guacamole/",
        "/dashboard/kasm/proxy/vnc.html",
        "/dashboard/kasm/launch",
    ] {
        let r = send(&f.state, "GET", uri, &[("authorization", &manager)], None).await;
        assert_eq!(
            header_of(&r.headers, header::REFERRER_POLICY),
            "no-referrer",
            "{uri}"
        );
    }
}

#[tokio::test]
async fn the_guacamole_tunnel_is_bridged_with_its_subprotocol() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let path = "/dashboard/guac/proxy/guacamole/websocket-tunnel?GUAC_WIDTH=800";
    let proto = ("sec-websocket-protocol", "guacamole");

    match connect(&base, path, &[proto, ("authorization", &viewer)]).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
            assert_eq!(r.status(), StatusCode::FORBIDDEN)
        }
        other => panic!("viewer reached guacamole: {:?}", other.map(|_| ())),
    }
    assert_eq!(f.mock.count("guac-ws"), 0);

    let (mut ws, granted) = connect(&base, path, &[proto, ("authorization", &manager)])
        .await
        .unwrap();
    assert_eq!(
        header_of(&granted, header::SEC_WEBSOCKET_PROTOCOL),
        "guacamole"
    );
    assert_eq!(next_text(&mut ws).await, "query:GUAC_WIDTH=800");
    ws.send(TungMsg::Text("4.sync;".into())).await.unwrap();
    assert_eq!(next_text(&mut ws).await, "echo:text:4.sync;");
}

#[tokio::test]
async fn no_upstream_url_host_or_token_reaches_a_response() {
    const SECRET: &str = "kbve_secret_123";
    let loud = Router::new().fallback(|uri: Uri| async move {
        if uri.path().ends_with("/secrets/kasm-vnc-pw") {
            let pw = base64::engine::general_purpose::STANDARD.encode("Password0000000001");
            return Json(json!({"data": {"password": pw}})).into_response();
        }
        let said = format!(
            "token={SECRET} at https://kasm-vpn.kasm.svc.cluster.local:8443/x?sig={SECRET}"
        );
        (StatusCode::INTERNAL_SERVER_ERROR, said).into_response()
    });
    let loud = serve(loud).await;
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let asks = [
        ("GET", "/dashboard/kasm/workspaces", &viewer, None),
        (
            "PUT",
            "/dashboard/kasm/scale/kasm-vpn",
            &manager,
            Some(json!({"replicas": 1})),
        ),
        (
            "POST",
            "/dashboard/kasm/launch-url/kasm-vpn",
            &viewer,
            Some(json!({"url": "https://example.com/"})),
        ),
        ("GET", "/dashboard/kasm/launch", &viewer, None),
        ("GET", "/dashboard/kasm/proxy/vnc.html", &viewer, None),
    ];
    for (base, kube_answers) in [(loud.as_str(), true), ("http://127.0.0.1:9", false)] {
        for (method, uri, auth, body) in &asks {
            // The proxy hands on Kasm's own pages, whatever they say.
            if kube_answers && uri.starts_with("/dashboard/kasm/proxy/") {
                continue;
            }
            let f = fixture().await;
            let mut state = Arc::try_unwrap(f.state).ok().unwrap();
            state.kube.as_mut().unwrap().base = base.to_string();
            state.kasm = Kasm::new(
                format!("{base}/kasm"),
                format!("{base}/nav/open"),
                reqwest::Client::new(),
                kube::any_cert_tls().unwrap(),
            );
            let mut req = Request::builder()
                .method(*method)
                .uri(*uri)
                .header("authorization", auth.as_str());
            if body.is_some() {
                req = req.header("content-type", "application/json");
            }
            let body = body
                .as_ref()
                .map_or_else(Body::empty, |v| Body::from(v.to_string()));
            let res = router(Arc::new(state))
                .oneshot(req.body(body).unwrap())
                .await
                .unwrap();
            let status = res.status();
            let location = header_of(res.headers(), header::LOCATION);
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            let text = format!("{location} {}", String::from_utf8_lossy(&bytes));
            let what =
                format!("{method} {uri}, apiserver answering {kube_answers}: {status} {text}");
            if !(kube_answers && *uri == "/dashboard/kasm/launch") {
                assert!(
                    status.is_client_error() || status.is_server_error(),
                    "{what}"
                );
            }
            for leak in [
                SECRET,
                "svc.cluster.local",
                "127.0.0.1",
                "://",
                "/api/v1",
                "/apis/",
            ] {
                assert!(!text.contains(leak), "{leak} in {what}");
            }
        }
    }
}
