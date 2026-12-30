use askama::Template;
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    response::{Html, IntoResponse, Json, Redirect, Response},
    routing::{any, get},
};
use jedi::entity::error::JediError;
use jedi::entity::itch::{ClientVersion, ItchClient, ItchPlatform, ItchUpload};
use jedi::state::fresh::Fresh;
use jedi::transport::{cache_headers, security_headers};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tower_http::{
    compression::CompressionLayer, cors::CorsLayer, services::ServeDir, trace::TraceLayer,
};
use tracing_subscriber::EnvFilter;

const LIST_KEEP: Duration = Duration::from_secs(15 * 60);
/// itch.io signs a link for a minute, so one is handed out with most of it left.
const LINK_KEEP: Duration = Duration::from_secs(20);
const RETRY: Duration = Duration::from_secs(60);
const DOWNLOAD_UNAVAILABLE: &str = "Downloads are unavailable right now. Please try again later.";

struct DownloadState {
    itch: ItchClient,
    game_id: u64,
    channel: Option<String>,
    uploads: Fresh<Vec<ItchUpload>>,
    /// One for each [`ItchPlatform`], in its order.
    links: [Fresh<String>; 3],
}

impl DownloadState {
    fn new(itch: ItchClient, game_id: u64, channel: Option<String>) -> Self {
        Self {
            itch,
            game_id,
            channel,
            uploads: Fresh::new(LIST_KEEP, RETRY).or_stale(),
            links: std::array::from_fn(|_| Fresh::new(LINK_KEEP, RETRY)),
        }
    }

    async fn uploads(&self) -> Result<Arc<Vec<ItchUpload>>, JediError> {
        self.uploads
            .get(|| self.itch.list_uploads(self.game_id))
            .await
    }

    async fn clients(&self) -> Result<Vec<ClientVersion>, JediError> {
        Ok(ItchClient::versions_from_uploads(&self.uploads().await?))
    }

    async fn link(&self, platform: ItchPlatform) -> Result<Arc<String>, JediError> {
        let uploads = self.uploads().await?;
        let upload = ItchClient::pick_upload(&uploads, platform, self.channel.as_deref())
            .ok_or(JediError::NotFound)?;
        self.links[platform as usize]
            .get(|| self.itch.download_url(upload.id))
            .await
    }
}

#[derive(Template)]
#[template(path = "askama/downloads.html")]
struct DownloadsTemplate {
    game: String,
    clients: Option<Vec<ClientRow>>,
}

struct ClientRow {
    platform: String,
    slug: String,
    version: String,
    state: String,
    live: bool,
    updated: String,
}

impl From<&ClientVersion> for ClientRow {
    fn from(c: &ClientVersion) -> Self {
        Self {
            platform: c.platform.name().to_string(),
            slug: c.platform.slug().to_string(),
            version: c.user_version.clone().unwrap_or_else(|| "—".to_string()),
            state: c.state.clone().unwrap_or_else(|| "unknown".to_string()),
            live: c.live,
            updated: c.updated_at.clone().unwrap_or_default(),
        }
    }
}

fn health_body(clients: Value) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "chuckrpg-web",
        "version": env!("CARGO_PKG_VERSION"),
        "clients": clients,
    }))
}

/// Probed all day, so it tells what is known and never asks itch.io.
async fn health(State(state): State<Arc<DownloadState>>) -> Json<Value> {
    let known = state.uploads.last();
    health_body(json!(known.map(|u| ItchClient::versions_from_uploads(&u))))
}

async fn health_basic() -> Json<Value> {
    health_body(Value::Null)
}

/// The sign-in pages have no index of their own, and /old was a game before the
/// one at /play.
fn moved() -> Router {
    let to = |at: &'static str| get(move || async move { Redirect::temporary(at) });
    Router::new()
        .route("/auth/", to("/auth/login/"))
        .route("/old", to("/play/"))
        .route("/old/{*rest}", to("/play/"))
        .route("/old/", to("/play/"))
}

async fn downloads_page(State(state): State<Arc<DownloadState>>) -> Response {
    let (status, clients) = match state.clients().await {
        Ok(list) => (
            StatusCode::OK,
            Some(list.iter().map(ClientRow::from).collect()),
        ),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, None),
    };
    let tpl = DownloadsTemplate {
        game: "ChuckRPG".to_string(),
        clients,
    };
    match tpl.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(e) => {
            tracing::error!("downloads template render failed: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "render error").into_response()
        }
    }
}

async fn downloads_json(State(state): State<Arc<DownloadState>>) -> Response {
    match state.clients().await {
        Ok(clients) => Json(clients).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, DOWNLOAD_UNAVAILABLE).into_response(),
    }
}

async fn download(
    State(state): State<Arc<DownloadState>>,
    Path(platform): Path<String>,
) -> Response {
    let Some(platform) = ItchPlatform::parse(&platform) else {
        return JediError::BadRequest(format!("unknown platform: {platform}")).into_response();
    };
    match state.link(platform).await {
        Ok(url) => Redirect::temporary(&url).into_response(),
        Err(e @ JediError::NotFound) => e.into_response(),
        Err(_) => (StatusCode::BAD_GATEWAY, DOWNLOAD_UNAVAILABLE).into_response(),
    }
}

fn download_state() -> Option<Arc<DownloadState>> {
    let api_key = std::env::var("ITCH_API").ok()?;
    let game_id = std::env::var("ITCH_GAME_ID").ok()?.parse().ok()?;
    let channel = std::env::var("ITCH_CHANNEL").ok().filter(|c| !c.is_empty());
    Some(Arc::new(DownloadState::new(
        ItchClient::new(api_key),
        game_id,
        channel,
    )))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let static_dir = std::env::var("STATIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("templates/dist"));

    tracing::info!("serving static files from {}", static_dir.display());

    // ServeDir's own miss is a bare 404 with an empty body. The site build
    // already emits a themed 404.html at the root, so read it once at startup
    // and hand it back with the status ServeDir was going to return anyway.
    let not_found_page = match std::fs::read_to_string(static_dir.join("404.html")) {
        Ok(html) => Some(html),
        Err(e) => {
            tracing::warn!("no 404.html in {}: {e}", static_dir.display());
            None
        }
    };

    let not_found_svc = any(move || {
        let page = not_found_page.clone();
        async move {
            match page {
                Some(html) => (StatusCode::NOT_FOUND, Html(html)).into_response(),
                None => (StatusCode::NOT_FOUND, "Not Found").into_response(),
            }
        }
    });

    let static_svc = ServeDir::new(&static_dir)
        .precompressed_br()
        .precompressed_gzip()
        .append_index_html_on_directories(true)
        .not_found_service(not_found_svc);

    let app: Router = match download_state() {
        Some(state) => {
            tracing::info!("itch downloads enabled for game {}", state.game_id);
            Router::new()
                .route("/health", get(health))
                .route("/api/health", get(health))
                .route("/downloads", get(downloads_page))
                .route("/api/downloads", get(downloads_json))
                .route("/downloads/{platform}", get(download))
                .with_state(state)
        }
        None => {
            tracing::warn!("ITCH_API/ITCH_GAME_ID unset; /downloads disabled");
            Router::new()
                .route("/health", get(health_basic))
                .route("/api/health", get(health_basic))
        }
    };

    // fallback_service first: a layer wraps the routes registered before it,
    // so layering ahead of the fallback left every static page -- which is
    // nearly the whole site -- without any of these headers.
    let app = app
        .merge(moved())
        .fallback_service(static_svc)
        // Both from jedi so every static-site service sets the same thing:
        // this one set no security headers at all, and cached nothing, while
        // axum-rareicon and herbmail-api set all three.
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(axum::middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port: u16 = std::env::var("HTTP_PORT")
        .unwrap_or_else(|_| "4322".to_string())
        .parse()
        .expect("HTTP_PORT must be a valid port");

    let addr: SocketAddr = format!("{host}:{port}").parse().unwrap();
    tracing::info!(
        "chuckrpg-web v{} listening on {addr}",
        env!("CARGO_PKG_VERSION")
    );

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    const FAKE_KEY: &str = "not-a-real-key";

    async fn download_from_stub(status: StatusCode, body: &'static str) -> (StatusCode, String) {
        let stub = Router::new().fallback(move || async move { (status, body) });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, stub).await.unwrap() });

        let app: Router = Router::new()
            .route("/downloads/{platform}", get(download))
            .with_state(Arc::new(DownloadState::new(
                ItchClient::new(FAKE_KEY).with_base(format!("http://{addr}")),
                1,
                None,
            )));
        let request = axum::http::Request::builder()
            .uri("/downloads/windows")
            .body(Body::empty())
            .expect("request builds");
        let response = app.oneshot(request).await.expect("service responds");
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn an_itch_failure_is_a_bad_gateway_with_a_plain_message() {
        for (status, body) in [
            (StatusCode::UNAUTHORIZED, "no"),
            (StatusCode::NOT_FOUND, "no"),
            (StatusCode::TOO_MANY_REQUESTS, "no"),
            (StatusCode::INTERNAL_SERVER_ERROR, "no"),
            (StatusCode::OK, "not json"),
            (StatusCode::OK, r#"{"errors":["invalid key"]}"#),
        ] {
            let (answered, text) = download_from_stub(status, body).await;
            assert_eq!(answered, StatusCode::BAD_GATEWAY, "{status}");
            assert_eq!(text, DOWNLOAD_UNAVAILABLE, "{status}");
            assert!(!text.contains(FAKE_KEY), "{status}");
        }
    }

    async fn answer(app: &Router, path: &str) -> (StatusCode, String) {
        let request = axum::http::Request::builder()
            .uri(path)
            .body(Body::empty())
            .expect("request builds");
        let response = app.clone().oneshot(request).await.expect("responds");
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn a_refused_refresh_keeps_the_last_good_list() {
        const REFUSED: &str = r#"{"errors":["invalid key"]}"#;
        const GOOD: &str = r#"{"uploads":[{"id":7,"p_windows":true,
            "build":{"id":1,"user_version":"9.9.9","state":"completed"}}]}"#;
        let body = Arc::new(RwLock::new(REFUSED));
        let served = body.clone();
        let stub = Router::new().fallback(move || async move { *served.read().await });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, stub).await.unwrap() });
        let itch = ItchClient::new(FAKE_KEY).with_base(format!("http://{addr}"));
        let mut state = DownloadState::new(itch, 1, None);
        state.uploads = Fresh::new(Duration::ZERO, Duration::ZERO).or_stale();
        let app: Router = Router::new()
            .route("/downloads", get(downloads_page))
            .route("/api/downloads", get(downloads_json))
            .with_state(Arc::new(state));

        for path in ["/downloads", "/api/downloads"] {
            let (status, text) = answer(&app, path).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
            assert!(text.contains(DOWNLOAD_UNAVAILABLE), "{path}: {text}");
        }

        *body.write().await = GOOD;
        answer(&app, "/api/downloads").await;
        *body.write().await = REFUSED;
        for path in ["/downloads", "/api/downloads"] {
            let (status, text) = answer(&app, path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert!(text.contains("9.9.9"), "{path}: {text}");
        }

        *body.write().await = r#"{"uploads":[]}"#;
        let (status, text) = answer(&app, "/downloads").await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains("No client builds available"), "{text}");
        assert_eq!(answer(&app, "/api/downloads").await.1, "[]");
    }

    #[tokio::test]
    async fn a_platform_without_a_build_is_not_found() {
        let (answered, _) = download_from_stub(StatusCode::OK, r#"{"uploads":[]}"#).await;
        assert_eq!(answered, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_hundred_downloads_are_two_calls_to_itch() {
        let calls = Arc::new(AtomicU32::new(0));
        let seen = calls.clone();
        let stub = Router::new().fallback(move |uri: axum::http::Uri| async move {
            seen.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            Json(if uri.path().ends_with("/uploads") {
                json!({"uploads": [{"id": 7, "p_windows": true}]})
            } else {
                json!({"url": "https://example.com/build.zip"})
            })
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, stub).await.unwrap() });

        let itch = ItchClient::new(FAKE_KEY).with_base(format!("http://{addr}"));
        let state = Arc::new(DownloadState::new(itch, 1, None));
        let _ = health(State(state.clone())).await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let mut people = tokio::task::JoinSet::new();
        for _ in 0..100 {
            people.spawn(download(State(state.clone()), Path("windows".to_string())));
        }
        for response in people.join_all().await {
            assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
            assert_eq!(
                response.headers()["location"],
                "https://example.com/build.zip"
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn what_has_moved_leads_to_where_it_is() {
        for (from, to) in [
            ("/auth/", "/auth/login/"),
            ("/old", "/play/"),
            ("/old/", "/play/"),
            ("/old/assets/index.js", "/play/"),
        ] {
            let request = axum::http::Request::builder()
                .uri(from)
                .body(Body::empty())
                .expect("request builds");
            let response = moved().oneshot(request).await.expect("service responds");
            assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT, "{from}");
            assert_eq!(response.headers()["location"], to, "{from}");
        }
    }
}
