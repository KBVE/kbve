use anyhow::Result;
use std::{net::SocketAddr, time::Duration};

use axum::{
    extract::Request,
    http::{header, request::Parts as RequestParts, HeaderName, HeaderValue, Method, StatusCode},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use tokio::net::TcpListener;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tracing::info;

pub async fn serve() -> Result<()> {
    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("HTTP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4321);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let listener = tuned_listener(addr)?;

    info!("HTTP listening on http://{addr}");

    info!(web_origin = %crate::web::web_origin(), "page routes redirect to the site");

    let app = router();

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn router() -> Router {
    let max_inflight: usize = num_cpus::get().max(1) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            // The path only: a client may carry its token in the query string.
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                |req: &axum::http::Request<axum::body::Body>| {
                    tracing::info_span!(
                        "request",
                        method = %req.method(),
                        path = %req.uri().path(),
                        version = ?req.version(),
                    )
                },
            ),
        )
        .layer(build_cors_layer())
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(axum::error_handling::HandleErrorLayer::new(
            |err: tower::BoxError| async move {
                if err.is::<tower::timeout::error::Elapsed>() {
                    (axum::http::StatusCode::REQUEST_TIMEOUT, "request timed out")
                } else if err.is::<tower::load_shed::error::Overloaded>() {
                    (
                        axum::http::StatusCode::SERVICE_UNAVAILABLE,
                        "service overloaded",
                    )
                } else {
                    tracing::warn!(error = %err, "middleware error");
                    (
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        "internal server error",
                    )
                }
            },
        ))
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        .timeout(Duration::from_secs(30))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    let web_router = crate::web::build_web_router();

    let api_router = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/metrics", get(metrics))
        .route("/ws", get(crate::gateway::websocket::ws_handler))
        .route("/webirc", get(crate::gateway::websocket::ws_handler))
        // JSON-framed WebSocket for game clients (Minecraft, Unity, etc.).
        // Terminates the IRC protocol server-side; clients only see
        // ChatMessage JSON. See gateway::minechat for the full contract.
        .route("/minechat", get(crate::gateway::minechat::ws_handler))
        .route("/gamechat", get(crate::gateway::minechat::game_ws_handler))
        .nest("/api/v1", crate::gateway::rest::api_router());

    api_router.merge(web_router).layer(middleware)
}

static START_TIME: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub fn init_start_time() {
    START_TIME.get_or_init(std::time::Instant::now);
}

pub(crate) fn is_origin_allowed(origin: &HeaderValue, _parts: &RequestParts) -> bool {
    let raw = match origin.to_str() {
        Ok(s) => s,
        Err(_) => return false,
    };
    if let Some(host) = raw.strip_prefix("https://") {
        let host = host.split('/').next().unwrap_or(host);
        if host == "kbve.com" || host.ends_with(".kbve.com") {
            return true;
        }
    }
    if let Some(host) = raw.strip_prefix("http://") {
        let host = host.split('/').next().unwrap_or(host);
        if host == "localhost"
            || host.starts_with("localhost:")
            || host == "127.0.0.1"
            || host.starts_with("127.0.0.1:")
        {
            return true;
        }
    }
    if let Ok(extra) = std::env::var("CORS_EXTRA_ORIGINS") {
        for allowed in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if allowed == raw {
                return true;
            }
        }
    }
    false
}

/// Origin gate for WebSocket upgrades.
///
/// CorsLayer does not cover these: CORS is a response-header contract the
/// browser enforces on XHR/fetch, and it exempts WebSocket entirely -- a page
/// on any origin can open a socket here and the layer never sees it. The check
/// has to happen in the handler.
///
/// A request with no Origin is allowed. Non-browser clients (IRC bots, the
/// game clients on /minechat and /gamechat) do not send one, and rejecting
/// those would break them; they still have to present a valid JWT. Origin is
/// browser-set and unforgeable from script, so its presence is what makes it
/// worth checking at all.
pub(crate) fn is_ws_origin_allowed(headers: &header::HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let parts = Request::builder()
        .uri("/ws")
        .body(())
        .expect("static request builds")
        .into_parts()
        .0;
    is_origin_allowed(origin, &parts)
}

fn build_cors_layer() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(is_origin_allowed))
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static("x-requested-with"),
        ])
        .allow_credentials(true)
        .max_age(std::time::Duration::from_secs(600))
}

async fn health() -> impl IntoResponse {
    let kv = crate::gateway::kv::get().map(|kv| kv.as_ref());
    Json(health_body(kv))
}

fn health_body(kv: Option<&jedi::state::kv::KvCache>) -> serde_json::Value {
    serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_seconds": uptime().as_secs(),
        "blocklist": crate::gateway::firewall::health(),
        "kv_l2": jedi::state::kv::health_detail(kv),
    })
}

fn uptime() -> Duration {
    START_TIME.get().map(|t| t.elapsed()).unwrap_or_default()
}

async fn ready() -> StatusCode {
    if crate::gateway::firewall::ready(uptime()) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

async fn metrics() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        crate::gateway::firewall::metrics() + &crate::auth::jwt::metrics(),
    )
}

fn tuned_listener(addr: SocketAddr) -> Result<TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};

    let domain = match addr {
        SocketAddr::V4(_) => Domain::IPV4,
        SocketAddr::V6(_) => Domain::IPV6,
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;

    socket.set_reuse_address(true)?;
    socket.set_keepalive(true)?;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use socket2::TcpKeepalive;
        let ka = TcpKeepalive::new()
            .with_time(Duration::from_secs(30))
            .with_interval(Duration::from_secs(10));
        let _ = socket.set_tcp_keepalive(&ka);
    }

    socket.bind(&addr.into())?;
    socket.listen(1024)?;

    let std_listener = std::net::TcpListener::from(socket);
    std_listener.set_nonblocking(true)?;
    Ok(TcpListener::from_std(std_listener)?)
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, extract::Request, http::StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_router() -> Router {
        let middleware = tower::ServiceBuilder::new()
            .layer(SetResponseHeaderLayer::overriding(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ))
            .layer(SetResponseHeaderLayer::overriding(
                header::X_FRAME_OPTIONS,
                HeaderValue::from_static("DENY"),
            ))
            .layer(SetResponseHeaderLayer::overriding(
                HeaderName::from_static("referrer-policy"),
                HeaderValue::from_static("strict-origin-when-cross-origin"),
            ));

        Router::new()
            .route("/health", get(health))
            .layer(middleware)
    }

    #[tokio::test]
    async fn test_health_endpoint() {
        let app = test_router();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert!(json["uptime_seconds"].is_number());
        assert!(json.get("kv_l2").is_some());
    }

    #[tokio::test]
    async fn a_valkey_outage_shows_in_health() {
        use jedi::state::kv::{connect_valkey_pool, KvCache, KvCacheConfig};

        let pool = connect_valkey_pool("redis://127.0.0.1:1", 1).await.unwrap();
        let config = KvCacheConfig {
            l2_enabled: true,
            ..KvCacheConfig::from_env()
        };
        let body = health_body(Some(&KvCache::new(config, Some(pool))));
        assert_eq!(body["status"], "ok");
        assert_eq!(body["kv_l2"], false);
    }

    #[tokio::test]
    async fn test_security_headers() {
        let app = test_router();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(
            response.headers().get("x-content-type-options").unwrap(),
            "nosniff"
        );
        assert_eq!(response.headers().get("x-frame-options").unwrap(), "DENY");
        assert_eq!(
            response.headers().get("referrer-policy").unwrap(),
            "strict-origin-when-cross-origin"
        );
    }

    fn parts_for(uri: &str) -> RequestParts {
        Request::builder().uri(uri).body(()).unwrap().into_parts().0
    }

    #[test]
    fn cors_allows_kbve_apex() {
        let origin = HeaderValue::from_static("https://kbve.com");
        assert!(is_origin_allowed(&origin, &parts_for("/")));
    }

    #[test]
    fn cors_allows_kbve_subdomain() {
        for sub in ["chat", "docs", "rareicon", "edge.staging"] {
            let raw = format!("https://{sub}.kbve.com");
            let origin = HeaderValue::from_str(&raw).unwrap();
            assert!(is_origin_allowed(&origin, &parts_for("/")), "{raw}");
        }
    }

    #[test]
    fn cors_rejects_foreign_origin() {
        for raw in [
            "https://evil.example.com",
            "https://kbve.com.attacker.net",
            "http://kbve.com",
            "https://notkbve.com",
        ] {
            let origin = HeaderValue::from_str(raw).unwrap();
            assert!(!is_origin_allowed(&origin, &parts_for("/")), "{raw}");
        }
    }

    #[test]
    fn cors_allows_localhost_for_dev() {
        for raw in [
            "http://localhost",
            "http://localhost:4321",
            "http://127.0.0.1:5173",
        ] {
            let origin = HeaderValue::from_str(raw).unwrap();
            assert!(is_origin_allowed(&origin, &parts_for("/")), "{raw}");
        }
    }

    #[test]
    fn cors_extra_env_origins() {
        unsafe {
            std::env::set_var(
                "CORS_EXTRA_ORIGINS",
                "https://partner.example, https://other.test",
            );
        }
        let allowed = HeaderValue::from_static("https://partner.example");
        let other = HeaderValue::from_static("https://other.test");
        let denied = HeaderValue::from_static("https://not-listed.test");
        assert!(is_origin_allowed(&allowed, &parts_for("/")));
        assert!(is_origin_allowed(&other, &parts_for("/")));
        assert!(!is_origin_allowed(&denied, &parts_for("/")));
        unsafe {
            std::env::remove_var("CORS_EXTRA_ORIGINS");
        }
    }

    const CHAT_ROUTES: [&str; 4] = ["/ws", "/webirc", "/minechat", "/gamechat"];

    /// Runs `check` against the real router with a token it accepts.
    async fn with_gateway<F: std::future::Future<Output = ()>>(
        check: impl FnOnce(SocketAddr, String) -> F,
    ) {
        const SECRET: &str = "kbve-jwt-secret-for-tests";
        std::env::set_var("JWT_SECRET", SECRET);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let token = jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &serde_json::json!({
                "sub": "user-1",
                "aud": crate::auth::jwt::SUPABASE_AUDIENCE,
                "kbve_username": "fudster",
                "iat": now,
                "exp": now + 3600,
            }),
            &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router()).await });
        check(addr, token).await;
        server.abort();
        std::env::remove_var("JWT_SECRET");
    }

    /// The status of an upgrade, and the subprotocol the server chose.
    async fn upgrade(
        addr: SocketAddr,
        route: &str,
        query: &str,
        header: Option<(HeaderName, String)>,
    ) -> (StatusCode, Option<String>) {
        use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Error};

        let mut req = format!("ws://{addr}{route}?game=psx{query}")
            .into_client_request()
            .unwrap();
        if let Some((name, value)) = header {
            req.headers_mut().insert(name, value.parse().unwrap());
        }
        match tokio_tungstenite::connect_async(req).await {
            Ok((_, res)) => {
                let chosen = res.headers().get(header::SEC_WEBSOCKET_PROTOCOL);
                let chosen = chosen.map(|v| v.to_str().unwrap().to_string());
                (res.status(), chosen)
            }
            Err(Error::Http(res)) => (res.status(), None),
            Err(e) => panic!("{route}: {e}"),
        }
    }

    #[tokio::test]
    #[serial_test::serial(jwt_env)]
    async fn every_chat_route_takes_the_token_as_a_subprotocol() {
        with_gateway(|addr, token| async move {
            for route in CHAT_ROUTES {
                let offer =
                    |t: &str| Some((header::SEC_WEBSOCKET_PROTOCOL, format!("kbve.chat, {t}")));
                let (status, chosen) = upgrade(addr, route, "", offer(&token)).await;
                assert_eq!(status, StatusCode::SWITCHING_PROTOCOLS, "{route}");
                assert_eq!(chosen.as_deref(), Some("kbve.chat"), "{route}");

                let (status, _) = upgrade(addr, route, "", offer("not.a.jwt")).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{route}");
                let (status, _) = upgrade(addr, route, "", None).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{route}");
            }
        })
        .await;
    }

    #[tokio::test]
    #[serial_test::serial(jwt_env)]
    async fn every_chat_route_takes_the_token_as_a_header() {
        with_gateway(|addr, token| async move {
            for route in CHAT_ROUTES {
                let bearer = Some((header::AUTHORIZATION, format!("Bearer {token}")));
                let (status, chosen) = upgrade(addr, route, "", bearer).await;
                assert_eq!(status, StatusCode::SWITCHING_PROTOCOLS, "{route}");
                assert_eq!(chosen, None, "{route}");
            }
        })
        .await;
    }

    /// Installed clients still sign in this way; the cut-over turns this into a refusal.
    #[tokio::test]
    #[serial_test::serial(jwt_env)]
    async fn every_chat_route_still_takes_the_token_in_the_url_and_counts_it() {
        fn counted(route: &str) -> u64 {
            let name = format!("irc_gateway_url_token_requests_total{{route=\"{route}\"}} ");
            let all = crate::auth::jwt::metrics();
            let line = all.lines().find_map(|l| l.strip_prefix(&name));
            line.expect(route).parse().unwrap()
        }
        with_gateway(|addr, token| async move {
            for route in CHAT_ROUTES {
                let before = counted(route);
                let (status, _) = upgrade(addr, route, &format!("&token={token}"), None).await;
                assert_eq!(status, StatusCode::SWITCHING_PROTOCOLS, "{route}");
                assert!(counted(route) > before, "{route}");
            }
        })
        .await;
    }

    fn headers_with_origin(raw: &str) -> header::HeaderMap {
        let mut h = header::HeaderMap::new();
        h.insert(header::ORIGIN, HeaderValue::from_str(raw).unwrap());
        h
    }

    #[test]
    fn ws_allows_kbve_origins() {
        for raw in [
            "https://kbve.com",
            "https://chat.kbve.com",
            "http://localhost:4321",
        ] {
            assert!(is_ws_origin_allowed(&headers_with_origin(raw)), "{raw}");
        }
    }

    #[test]
    fn ws_rejects_foreign_origin() {
        for raw in ["https://evil.example.com", "https://kbve.com.attacker.net"] {
            assert!(!is_ws_origin_allowed(&headers_with_origin(raw)), "{raw}");
        }
    }

    #[test]
    fn ws_allows_missing_origin_for_non_browser_clients() {
        // IRC bots and the /minechat, /gamechat game clients send no Origin.
        // They still have to present a valid JWT.
        assert!(is_ws_origin_allowed(&header::HeaderMap::new()));
    }
}
