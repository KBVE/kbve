use askama::Template;
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    response::{Html, IntoResponse, Json, Redirect, Response},
    routing::{any, get},
};
use jedi::entity::error::JediError;
use jedi::entity::itch::{ClientVersion, ItchClient, ItchPlatform};
use jedi::transport::{cache_headers, security_headers};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tower_http::{
    compression::CompressionLayer, cors::CorsLayer, services::ServeDir, trace::TraceLayer,
};
use tracing_subscriber::EnvFilter;

const REFRESH_SECS: u64 = 60;

#[derive(Clone)]
struct DownloadState {
    itch: ItchClient,
    game_id: u64,
    channel: Option<String>,
    snapshot: Arc<RwLock<Vec<ClientVersion>>>,
}

impl DownloadState {
    async fn refresh(&self) {
        match self.itch.client_versions(self.game_id).await {
            Ok(v) => *self.snapshot.write().await = v,
            Err(e) => tracing::warn!("itch client_versions refresh failed: {e}"),
        }
    }
}

#[derive(Template)]
#[template(path = "askama/downloads.html")]
struct DownloadsTemplate {
    game: String,
    clients: Vec<ClientRow>,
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
        "service": "axum-chuckrpg",
        "version": env!("CARGO_PKG_VERSION"),
        "clients": clients,
    }))
}

async fn health(State(state): State<Arc<DownloadState>>) -> Json<Value> {
    health_body(json!(*state.snapshot.read().await))
}

async fn health_basic() -> Json<Value> {
    health_body(Value::Null)
}

async fn downloads_page(State(state): State<Arc<DownloadState>>) -> Response {
    let snapshot = state.snapshot.read().await;
    let clients = snapshot.iter().map(ClientRow::from).collect();
    let tpl = DownloadsTemplate {
        game: "ChuckRPG".to_string(),
        clients,
    };
    match tpl.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            tracing::error!("downloads template render failed: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "render error").into_response()
        }
    }
}

async fn downloads_json(State(state): State<Arc<DownloadState>>) -> Json<Vec<ClientVersion>> {
    Json(state.snapshot.read().await.clone())
}

async fn download(
    State(state): State<Arc<DownloadState>>,
    Path(platform): Path<String>,
) -> Result<Redirect, JediError> {
    let platform = ItchPlatform::parse(&platform)
        .ok_or_else(|| JediError::BadRequest(format!("unknown platform: {platform}")))?;
    let url = state
        .itch
        .resolve_download(state.game_id, platform, state.channel.as_deref())
        .await?;
    Ok(Redirect::temporary(&url))
}

fn download_state() -> Option<Arc<DownloadState>> {
    let api_key = std::env::var("ITCH_API").ok()?;
    let game_id = std::env::var("ITCH_GAME_ID").ok()?.parse().ok()?;
    let channel = std::env::var("ITCH_CHANNEL").ok().filter(|c| !c.is_empty());
    Some(Arc::new(DownloadState {
        itch: ItchClient::new(api_key),
        game_id,
        channel,
        snapshot: Arc::new(RwLock::new(Vec::new())),
    }))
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
            state.refresh().await;
            let bg = state.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(REFRESH_SECS));
                loop {
                    tick.tick().await;
                    bg.refresh().await;
                }
            });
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
    tracing::info!("axum-chuckrpg listening on {addr}");

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
