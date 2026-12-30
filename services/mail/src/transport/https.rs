use anyhow::Result;
use std::{net::SocketAddr, time::Duration};

use axum::{
    Router,
    http::{HeaderName, HeaderValue, Method, header},
    response::IntoResponse,
    routing::get,
};
use tokio::net::TcpListener;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tracing::info;

/// Ceilings, not budgets. These wrap every merged router, so whatever they say
/// is what actually applies -- a route's own, larger limit is unreachable
/// underneath them. They are therefore set to the widest any route needs, and
/// each router narrows from there: `mail` to 128 KiB, `friends` to 16 KiB,
/// `hooks` to the 32 MiB inbound mail with attachments requires.
///
/// Held at 1 MiB / 10s, the hook rejected any message over 1 MiB and `/mail/send`
/// could time out at 10s while its own SMTP relay was still inside a 15s connect.
const MAX_BODY_CEILING: usize = 32 * 1024 * 1024;
const REQUEST_TIMEOUT_CEILING: Duration = Duration::from_secs(30);

/// Without a limit beneath it, load_shed had nothing to shed: the router is
/// always ready. Kept low because one request can hold a thread's bodies or
/// a hook's message in memory.
const MAX_INFLIGHT: usize = 256;

/// Comma-separated origin allowlist; entries may be exact or `scheme://*.suffix`.
pub fn allowed_origins() -> Vec<String> {
    std::env::var("MAIL_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn origin_allowed(allowed: &[String], origin: &str) -> bool {
    allowed.iter().any(|entry| {
        if let Some((scheme, host_pat)) = entry.split_once("://") {
            if let Some(suffix) = host_pat.strip_prefix("*.") {
                return origin
                    .strip_prefix(scheme)
                    .and_then(|rest| rest.strip_prefix("://"))
                    .is_some_and(|host| {
                        host.strip_suffix(suffix)
                            .is_some_and(|lead| lead.ends_with('.') && lead.len() > 1)
                    });
            }
        }
        entry == origin
    })
}

fn cors_layer(allowed: Vec<String>) -> CorsLayer {
    let allow = if allowed.is_empty() {
        tracing::warn!("MAIL_ALLOWED_ORIGINS unset — CORS allows any origin; set it in production");
        AllowOrigin::any()
    } else {
        AllowOrigin::predicate(move |origin: &HeaderValue, _| {
            origin.to_str().is_ok_and(|o| origin_allowed(&allowed, o))
        })
    };
    CorsLayer::new()
        .allow_origin(allow)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
}

/// An empty allowlist means `AllowOrigin::any()`, so a missing or misspelled
/// `MAIL_ALLOWED_ORIGINS` silently turns every browser on the internet into a
/// permitted origin against an API that holds the service key. That used to be
/// a startup warning, which nothing reads. Refuse to boot instead, and make the
/// permissive mode something a deployment has to ask for by name.
fn resolve_origins() -> Result<Vec<String>> {
    let allowed = allowed_origins();
    if !allowed.is_empty() {
        return Ok(allowed);
    }
    if std::env::var("MAIL_ALLOW_ANY_ORIGIN").as_deref() == Ok("true") {
        tracing::warn!(
            "MAIL_ALLOW_ANY_ORIGIN=true — CORS allows any origin; never set in production"
        );
        return Ok(allowed);
    }
    anyhow::bail!(
        "MAIL_ALLOWED_ORIGINS is empty; set the origin allowlist, or \
         MAIL_ALLOW_ANY_ORIGIN=true to allow any origin (local development only)"
    )
}

pub async fn serve() -> Result<()> {
    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("HTTP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5600);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    // Before the listener binds: a boot that fails is a CrashLoopBackOff a
    // human sees, where a warning is a line nobody greps for.
    let origins = resolve_origins()?;

    let listener = TcpListener::bind(addr).await?;
    info!("HTTP listening on http://{addr}");

    axum::serve(listener, router(origins))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

pub fn router(allowed: Vec<String>) -> Router {
    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(cors_layer(allowed))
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
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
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
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(MAX_INFLIGHT))
        .timeout(REQUEST_TIMEOUT_CEILING)
        .layer(tower_http::limit::RequestBodyLimitLayer::new(
            MAX_BODY_CEILING,
        ));

    Router::new()
        .route("/health", get(health))
        .merge(super::hooks::router())
        .merge(super::discord::router())
        .merge(super::mail::router())
        .merge(super::friends::router())
        .fallback(not_found)
        .layer(middleware)
}

async fn health() -> impl IntoResponse {
    let kv = jedi::key_limits::get_key_limits().and_then(|l| l.kv());
    axum::Json(serde_json::json!({
        "status": "ok",
        "kv_l2": jedi::state::kv::health_detail(kv),
    }))
}

// axum's own 404 is an empty body with no content type, which behind nosniff
// a browser opening /mail/ saves as a file instead of showing.
async fn not_found() -> impl IntoResponse {
    (
        axum::http::StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({ "error": "not found" })),
    )
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, extract::Request, http::StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[test]
    fn exact_origin_match() {
        let allowed = vec!["https://kbve.com".to_string()];
        assert!(origin_allowed(&allowed, "https://kbve.com"));
        assert!(!origin_allowed(&allowed, "https://evil.kbve.com"));
    }

    #[test]
    #[serial_test::serial]
    fn an_empty_origin_allowlist_refuses_to_boot_unless_asked_for() {
        unsafe {
            std::env::remove_var("MAIL_ALLOWED_ORIGINS");
            std::env::remove_var("MAIL_ALLOW_ANY_ORIGIN");
        }
        assert!(resolve_origins().is_err());

        unsafe { std::env::set_var("MAIL_ALLOW_ANY_ORIGIN", "true") };
        assert_eq!(resolve_origins().unwrap(), Vec::<String>::new());

        // Only the exact string opts in; a typo must not open the door.
        unsafe { std::env::set_var("MAIL_ALLOW_ANY_ORIGIN", "1") };
        assert!(resolve_origins().is_err());

        unsafe {
            std::env::remove_var("MAIL_ALLOW_ANY_ORIGIN");
            std::env::set_var("MAIL_ALLOWED_ORIGINS", "https://kbve.com");
        }
        assert_eq!(resolve_origins().unwrap(), vec!["https://kbve.com"]);

        unsafe { std::env::remove_var("MAIL_ALLOWED_ORIGINS") };
    }

    #[test]
    fn wildcard_subdomain_match() {
        let allowed = vec!["https://*.kbve.com".to_string()];
        assert!(origin_allowed(&allowed, "https://mail.kbve.com"));
        assert!(!origin_allowed(&allowed, "https://evilkbve.com"));
        assert!(!origin_allowed(&allowed, "http://mail.kbve.com"));
        assert!(!origin_allowed(&allowed, "https://kbve.com"));
    }

    #[tokio::test]
    async fn health_responds_ok() {
        let response = router(vec![])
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
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body, serde_json::json!({"status": "ok", "kv_l2": null}));
    }

    #[tokio::test]
    async fn responses_carry_security_headers_and_are_not_cacheable() {
        let response = router(vec![])
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        let headers = response.headers();
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
        assert_eq!(
            headers.get("referrer-policy").unwrap(),
            "strict-origin-when-cross-origin"
        );
        assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    }

    /// The gateway forwards all of /mail to this service, so the Discord
    /// read, which answers for any snowflake, must not live under it.
    #[tokio::test]
    async fn the_discord_read_is_not_under_the_public_prefix() {
        for uri in [
            "/mail/discord/threads?discord_id=123456789012345678",
            "/mail/discord/threads",
        ] {
            let response = router(vec![])
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }

    #[tokio::test]
    async fn an_unknown_path_answers_json_not_a_download() {
        let response = router(vec![])
            .oneshot(
                Request::builder()
                    .uri("/mail/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], br#"{"error":"not found"}"#);
    }

    #[tokio::test]
    async fn mail_routes_are_mounted_and_require_a_bearer() {
        let response = router(vec![])
            .oneshot(
                Request::builder()
                    .uri("/mail/me")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn the_stalwart_hook_is_mounted_and_refuses_calls_without_a_secret() {
        unsafe { std::env::remove_var("STALWART_HOOK_SECRET") };

        let response = router(vec![])
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/hooks/stalwart")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// The hook route asks for 32 MiB because inbound mail carries attachments.
    /// The global limit wraps it and so decides first: a message larger than the
    /// global cap never reaches the route that was sized for it.
    ///
    /// The body has to actually be read for either limit to engage, so this
    /// authenticates and uses a non-`data` stage -- the handler then runs the
    /// `Json` extractor over the whole body and returns `accept` without
    /// touching Supabase.
    #[tokio::test]
    #[serial_test::serial]
    async fn the_stalwart_hook_accepts_a_body_larger_than_the_global_limit() {
        unsafe { std::env::set_var("STALWART_HOOK_SECRET", "test-secret") };

        let oversized = "x".repeat(2 * 1024 * 1024);
        let response = router(vec![])
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/hooks/stalwart")
                    .header("content-type", "application/json")
                    .header("authorization", "Bearer test-secret")
                    .body(Body::from(format!(
                        "{{\"context\":{{\"stage\":\"connect\"}},\"pad\":\"{oversized}\"}}"
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();

        unsafe { std::env::remove_var("STALWART_HOOK_SECRET") };

        assert_eq!(response.status(), StatusCode::OK);
    }

    /// The friends routes take `{username, accept}` and nothing else. They have
    /// no limit of their own, so this pins the ceiling they inherit.
    #[tokio::test]
    async fn the_friends_route_rejects_an_oversized_body() {
        let oversized = "x".repeat(1024 * 1024);
        let response = router(vec![])
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mail/friends")
                    .header("content-type", "application/json")
                    .body(Body::from(format!("{{\"username\":\"{oversized}\"}}")))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }
}
