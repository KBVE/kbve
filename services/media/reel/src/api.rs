use crate::play::plan::Rendition;
use crate::play::{PlayError, Player};
use crate::{engine, state};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};

#[derive(Clone)]
pub struct AppState {
    pub engine: engine::Engine,
    pub store: state::StateStore,
    pub token: Option<String>,
    pub player: Player,
    pub search: crate::search::Search,
    pub stream_enabled: bool,
    pub download_enabled: bool,
    pub ttl_secs: u64,
}

#[derive(Clone)]
pub struct AppStateStub {
    pub store: state::StateStore,
    pub token: Option<String>,
}

impl From<&AppState> for AppStateStub {
    fn from(s: &AppState) -> Self {
        Self {
            store: s.store.clone(),
            token: s.token.clone(),
        }
    }
}

use crate::util::now_secs;

fn derive_phase(m: &state::Metadata, live: Option<&engine::TorrentLive>) -> &'static str {
    use state::TorrentState;
    match m.state {
        TorrentState::Failed => "failed",
        TorrentState::Reaped => "reaped",
        TorrentState::Leeching => match live {
            Some(l) if l.finished => "moving",
            Some(l) if l.total_bytes > 0 && l.progress_bytes > 0 => "downloading",
            Some(l) if l.total_bytes > 0 => "connecting",
            _ => "resolving-metadata",
        },
        TorrentState::Seeding => "ready",
    }
}

#[derive(serde::Serialize)]
struct TorrentView {
    #[serde(flatten)]
    meta: state::Metadata,
    phase: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    live: Option<engine::TorrentLive>,
}

impl TorrentView {
    fn build(meta: state::Metadata, live: Option<engine::TorrentLive>) -> Self {
        let phase = derive_phase(&meta, live.as_ref());
        Self { meta, phase, live }
    }
}

#[derive(serde::Serialize, Default)]
struct Counts {
    total: usize,
    leeching: usize,
    seeding: usize,
    failed: usize,
}

#[derive(serde::Serialize)]
struct StatusReport {
    vpn_ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    vpn_exit: Option<crate::vpn::Exit>,
    trackers: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    bt_listen_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    forwarded_port: Option<u16>,
    inbound_ready: bool,
    port_rotations: u64,
    vpn_fail_streak: u32,
    streams: usize,
    counts: Counts,
    torrents: Vec<TorrentView>,
}

fn inbound_ready(listen: Option<u16>, forwarded: Option<u16>) -> bool {
    matches!((listen, forwarded), (Some(l), Some(f)) if l == f)
}

fn served_bytes(range: Option<&str>, total: u64) -> u64 {
    match crate::stream::parse_range(range, total) {
        Ok(Some(r)) => r.end.saturating_sub(r.start) + 1,
        _ => total,
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

fn check_auth(headers: &HeaderMap, token: &Option<String>) -> bool {
    match token {
        None => true,
        Some(t) => headers
            .get("Authorization")
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
            .map(|got| ct_eq(got.as_bytes(), t.as_bytes()))
            .unwrap_or(false),
    }
}

async fn list(State(st): State<AppStateStub>, headers: HeaderMap) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    Json(st.store.list()).into_response()
}

async fn status(State(st): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut live = st.engine.live_stats_map();
    let mut counts = Counts::default();
    let mut torrents = Vec::new();
    for meta in st.store.list() {
        counts.total += 1;
        match meta.state {
            state::TorrentState::Leeching => counts.leeching += 1,
            state::TorrentState::Seeding => counts.seeding += 1,
            state::TorrentState::Failed => counts.failed += 1,
            state::TorrentState::Reaped => {}
        }
        let l = live.remove(&meta.id);
        torrents.push(TorrentView::build(meta, l));
    }
    let bt_listen_port = st.engine.bt_listen_port();
    let forwarded_port = st.engine.forwarded_port();
    Json(StatusReport {
        vpn_ok: st.engine.vpn_ok(),
        vpn_exit: st.engine.vpn_exit(),
        trackers: st.engine.tracker_count(),
        bt_listen_port,
        forwarded_port,
        inbound_ready: inbound_ready(bt_listen_port, forwarded_port),
        port_rotations: st.engine.port_rotations(),
        vpn_fail_streak: st.engine.vpn_fail_streak(),
        streams: st.player.running(),
        counts,
        torrents,
    })
    .into_response()
}

async fn status_one(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let meta = match st.store.get(&id) {
        Some(m) => m,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    let live = st.engine.live_stats_map().remove(&id);
    Json(TorrentView::build(meta, live)).into_response()
}

async fn get_one(
    State(st): State<AppStateStub>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let _ = st.store.touch(&id, now_secs());
    match st.store.get(&id) {
        Some(m) => Json(m).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn touch(
    State(st): State<AppStateStub>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match st.store.touch(&id, now_secs()) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct AddReq {
    source: String,
    /// Set by the API gateway from the caller's session.
    #[serde(default)]
    account_id: Option<String>,
}

async fn add(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AddReq>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.engine.vpn_ok() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "vpn egress unavailable; try again shortly",
        )
            .into_response();
    }
    match st.engine.add(&req.source, req.account_id.clone()).await {
        Ok(id) => Json(serde_json::json!({ "id": id })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn remove(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match st.engine.delete(&id).await {
        Ok(engine::Removal::Removed) => {
            st.player.forget(&id);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(engine::Removal::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Ok(engine::Removal::Refused) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "the refund for this failed fetch is still being settled; try again in a minute",
            })),
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn stream_file(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    method: axum::http::Method,
) -> impl IntoResponse {
    stream_core(
        &headers,
        &st.token,
        st.stream_enabled,
        &st.store,
        &st.engine,
        &id,
        &method,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn stream_core<S: engine::MediaSource>(
    headers: &HeaderMap,
    token: &Option<String>,
    stream_enabled: bool,
    store: &state::StateStore,
    source: &S,
    id: &str,
    method: &axum::http::Method,
) -> axum::response::Response {
    if !check_auth(headers, token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !stream_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let meta = match store.get(id) {
        Some(m) => m,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    let head_only = *method == axum::http::Method::HEAD;
    let range = headers.get("range").and_then(|h| h.to_str().ok());
    let _ = store.touch(id, now_secs());

    match meta.state {
        state::TorrentState::Seeding => {
            let Some(path) = primary_path(&meta.path).await else {
                tracing::warn!(id = %id, path = %meta.path, "stream: nothing playable");
                return StatusCode::CONFLICT.into_response();
            };
            let ct = crate::stream::content_type_for(&path.to_string_lossy());
            if head_only {
                let total = match tokio::fs::metadata(&path).await {
                    Ok(m) => m.len(),
                    Err(e) => {
                        tracing::warn!(id = %id, path = %path.display(), error = %e, "stream: head stat failed");
                        return StatusCode::NOT_FOUND.into_response();
                    }
                };
                return crate::stream::head_response(total, range, ct);
            }
            let file = match tokio::fs::File::open(&path).await {
                Ok(f) => f,
                Err(e) => {
                    tracing::warn!(id = %id, path = %path.display(), error = %e, "stream: file open failed");
                    return StatusCode::NOT_FOUND.into_response();
                }
            };
            let total = match file.metadata().await {
                Ok(m) => m.len(),
                Err(e) => {
                    tracing::warn!(id = %id, error = %e, "stream: file stat failed");
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                }
            };
            crate::telemetry::stream_served(
                id,
                served_bytes(range, total),
                "progressive",
                range.is_some(),
            );
            crate::stream::serve_range(file, total, range, ct).await
        }
        state::TorrentState::Leeching => {
            let files = match source.entries(id) {
                Ok(Some(f)) => f,
                Ok(None) => return StatusCode::TOO_EARLY.into_response(),
                Err(e) => {
                    tracing::warn!(id = %id, error = %e, "stream: leech entries unavailable");
                    return StatusCode::TOO_EARLY.into_response();
                }
            };
            let idx = match engine::primary_file_index(&files) {
                Some(i) => i,
                None => {
                    tracing::warn!(id = %id, "stream: no media file in leeching torrent");
                    return StatusCode::CONFLICT.into_response();
                }
            };
            let name = files
                .iter()
                .find(|f| f.index == idx)
                .map(|f| f.name.clone())
                .unwrap_or_default();
            let total = files
                .iter()
                .find(|f| f.index == idx)
                .map(|f| f.len)
                .unwrap_or(0);
            let ct = crate::stream::content_type_for(&name);
            if head_only {
                return crate::stream::head_response(total, range, ct);
            }
            let stream = match source.open(id, idx).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(id = %id, error = %e, "stream: leech open failed");
                    return StatusCode::TOO_EARLY.into_response();
                }
            };
            crate::telemetry::stream_served(
                id,
                served_bytes(range, total),
                "leeching",
                range.is_some(),
            );
            crate::stream::serve_range(stream, total, range, ct).await
        }
        state::TorrentState::Failed => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "state": "failed",
                "error": meta.error.unwrap_or_else(|| "torrent failed".into()),
            })),
        )
            .into_response(),
        _ => StatusCode::CONFLICT.into_response(),
    }
}

/// The file that plays when nobody chose one.
async fn primary_path(root: &str) -> Option<std::path::PathBuf> {
    let root = std::path::PathBuf::from(root);
    tokio::task::spawn_blocking(move || {
        if root.is_file() {
            return Some(root);
        }
        let files = crate::files::list_files(&root).ok()?;
        let all = crate::play::playables(files.into_iter().map(|f| (f.name, f.size)));
        all.into_iter()
            .find(|p| p.default)
            .map(|p| root.join(p.name))
    })
    .await
    .ok()?
}

impl IntoResponse for PlayError {
    fn into_response(self) -> axum::response::Response {
        let (code, state, error) = match self {
            Self::NotFound => return StatusCode::NOT_FOUND.into_response(),
            Self::Preparing => (StatusCode::ACCEPTED, "preparing", String::new()),
            Self::Busy => (StatusCode::SERVICE_UNAVAILABLE, "busy", String::new()),
            Self::Unplayable(why) => (StatusCode::UNPROCESSABLE_ENTITY, "unplayable", why),
            Self::Failed(why) => (StatusCode::BAD_GATEWAY, "failed", why),
            Self::Bad(why) => (StatusCode::BAD_REQUEST, "bad", why),
        };
        let mut resp = (
            code,
            Json(serde_json::json!({ "state": state, "error": error })),
        )
            .into_response();
        if code == StatusCode::SERVICE_UNAVAILABLE {
            resp.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("1"),
            );
        }
        resp
    }
}

fn playlist(body: String) -> axum::response::Response {
    use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
    (
        [
            (CONTENT_TYPE, "application/vnd.apple.mpegurl"),
            (CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

#[derive(serde::Deserialize)]
struct SearchParams {
    #[serde(default)]
    q: String,
    #[serde(default)]
    kind: Option<String>,
}

async fn search(
    State(st): State<AppState>,
    headers: HeaderMap,
    axum::extract::Query(p): axum::extract::Query<SearchParams>,
) -> axum::response::Response {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.engine.vpn_ok() {
        return (StatusCode::SERVICE_UNAVAILABLE, "vpn egress unavailable").into_response();
    }
    let kind = match p.kind.as_deref().filter(|k| !k.is_empty()) {
        None => None,
        Some(k) => match k.parse() {
            Ok(k) => Some(k),
            Err(()) => return (StatusCode::BAD_REQUEST, "unknown kind").into_response(),
        },
    };
    let text = p.q.trim();
    if text.chars().count() > crate::search::MAX_QUERY {
        return (StatusCode::BAD_REQUEST, "the search is too long").into_response();
    }
    let query = crate::search::Query {
        text: text.to_string(),
        kind,
    };
    Json(st.search.run(&query).await).into_response()
}

async fn play_files(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> axum::response::Response {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match st.player.files(&id).await {
        Ok(files) => Json(files).into_response(),
        Err(e) => e.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ClipAsk {
    from: f64,
    to: f64,
    audio: Option<usize>,
}

async fn play_clip(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((id, key)): Path<(String, String)>,
    method: axum::http::Method,
    ask: Result<axum::extract::Query<ClipAsk>, axum::extract::rejection::QueryRejection>,
) -> axum::response::Response {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.download_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let Ok(axum::extract::Query(ask)) = ask else {
        return PlayError::Bad("a clip needs a start and an end".into()).into_response();
    };
    let _ = st.store.touch(&id, now_secs());
    // Asked first, so a refusal is not saved as the clip.
    let (body, name) = if method == axum::http::Method::HEAD {
        match st.player.clip_name(&id, &key, ask.from, ask.to).await {
            Ok(name) => (axum::body::Body::empty(), name),
            Err(e) => return e.into_response(),
        }
    } else {
        let (clip, name, span) = match st.player.clip(&id, &key, ask.from, ask.to, ask.audio).await
        {
            Ok(c) => c,
            Err(e) => return e.into_response(),
        };
        tracing::info!(event = "clip_made", id = %id, from = span.from, secs = span.secs(), "clip started");
        let body = axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(clip));
        (body, name)
    };
    let mime = if name.ends_with(".m4a") {
        "audio/mp4"
    } else {
        "video/mp4"
    };
    let mut resp = body.into_response();
    let h = resp.headers_mut();
    h.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static(mime),
    );
    h.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    if let Ok(v) = crate::files::content_disposition(&name).parse() {
        h.insert(axum::http::header::CONTENT_DISPOSITION, v);
    }
    resp
}

async fn play_master(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((id, key)): Path<(String, String)>,
) -> axum::response::Response {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.stream_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let _ = st.store.touch(&id, now_secs());
    match st.player.master(&id, &key).await {
        Ok(body) => playlist(body),
        Err(e) => e.into_response(),
    }
}

async fn play_part(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((id, key, grid, rendition, part)): Path<(String, String, String, String, String)>,
) -> axum::response::Response {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.stream_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let Ok(r) = rendition.parse::<Rendition>() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = st.store.touch(&id, now_secs());
    if part == "index.m3u8" {
        return match st.player.playlist(&id, &key, &grid, r).await {
            Ok(body) => playlist(body),
            Err(e) => e.into_response(),
        };
    }
    let ext = crate::play::plan::extension(r);
    let Some(n) = part
        .strip_suffix(ext)
        .and_then(|p| p.strip_suffix('.'))
        .and_then(|n| n.parse::<usize>().ok())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = match st.player.segment(&id, &key, &grid, r, n).await {
        Ok(p) => p,
        // A player takes 202 for success with an empty body.
        Err(PlayError::Preparing) => return PlayError::Busy.into_response(),
        Err(e) => return e.into_response(),
    };
    let opened = async {
        let f = tokio::fs::File::open(&path).await?;
        let len = f.metadata().await?.len();
        std::io::Result::Ok((f, len))
    };
    match opened.await {
        Ok((f, len)) => {
            use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
            let kind = if ext == "vtt" {
                "text/vtt"
            } else {
                "video/mp2t"
            };
            crate::telemetry::stream_served(&id, len, &rendition, false);
            (
                [
                    (CONTENT_TYPE, kind.to_string()),
                    (CACHE_CONTROL, "private, max-age=600".to_string()),
                    (CONTENT_LENGTH, len.to_string()),
                ],
                axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(f)),
            )
                .into_response()
        }
        // Trimmed from the cache between being found and being read.
        Err(_) => PlayError::Busy.into_response(),
    }
}

/// Bytes on disk are sparse until the torrent completes, so a download would be
/// silently truncated.
fn downloadable(meta: &state::Metadata) -> Option<axum::response::Response> {
    match &meta.state {
        state::TorrentState::Seeding => None,
        state::TorrentState::Leeching => Some((
            StatusCode::TOO_EARLY,
            Json(serde_json::json!({
                "state": "downloading",
                "error": "files are still downloading; they can be saved once the torrent completes",
            })),
        )
            .into_response()),
        other => Some(
            (
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "state": format!("{other:?}").to_lowercase() })),
            )
                .into_response(),
        ),
    }
}

async fn listing_for(meta: &state::Metadata) -> Result<Vec<crate::files::FileEntry>, ()> {
    let dir = std::path::PathBuf::from(&meta.path);
    match tokio::task::spawn_blocking(move || crate::files::list_files(&dir)).await {
        Ok(Ok(files)) => Ok(files),
        Ok(Err(e)) => {
            tracing::warn!(id = %meta.id, path = %meta.path, error = %e, "files: listing failed");
            Err(())
        }
        Err(e) => {
            tracing::warn!(id = %meta.id, error = %e, "files: listing task failed");
            Err(())
        }
    }
}

async fn files_list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.download_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let meta = match st.store.get(&id) {
        Some(m) => m,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    if let Some(resp) = downloadable(&meta) {
        return resp;
    }
    let files = match listing_for(&meta).await {
        Ok(f) => f,
        Err(()) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let _ = st.store.touch(&id, now_secs());
    let total: u64 = files.iter().map(|f| f.size).sum();
    Json(serde_json::json!({
        "id": id,
        "name": meta.name,
        "archive_name": crate::files::archive_name(&meta.name),
        "total_bytes": total,
        "expires_at": meta.last_access + st.ttl_secs,
        "files": files,
    }))
    .into_response()
}

async fn file_download(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((id, idx)): Path<(String, usize)>,
    method: axum::http::Method,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.download_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let meta = match st.store.get(&id) {
        Some(m) => m,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    if let Some(resp) = downloadable(&meta) {
        return resp;
    }
    let files = match listing_for(&meta).await {
        Ok(f) => f,
        Err(()) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let entry = match files.into_iter().nth(idx) {
        Some(e) => e,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    let path = crate::files::path_for(std::path::Path::new(&meta.path), &entry);
    let head_only = method == axum::http::Method::HEAD;
    let range = headers.get("range").and_then(|h| h.to_str().ok());
    let _ = st.store.touch(&id, now_secs());

    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!(id = %id, path = %path.display(), error = %e, "download: open failed");
            return StatusCode::NOT_FOUND.into_response();
        }
    };
    let total = match file.metadata().await {
        Ok(m) => m.len(),
        Err(e) => {
            tracing::warn!(id = %id, error = %e, "download: stat failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let mut resp = if head_only {
        crate::stream::head_response(total, range, entry.content_type)
    } else {
        crate::telemetry::download_served(
            &id,
            &entry.name,
            served_bytes(range, total),
            range.is_some(),
        );
        crate::stream::serve_range(file, total, range, entry.content_type).await
    };
    if let Ok(v) = crate::files::content_disposition(&entry.name).parse() {
        resp.headers_mut()
            .insert(axum::http::header::CONTENT_DISPOSITION, v);
    }
    resp
}

async fn archive(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !st.download_enabled {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let meta = match st.store.get(&id) {
        Some(m) => m,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    if let Some(resp) = downloadable(&meta) {
        return resp;
    }
    let files = match listing_for(&meta).await {
        Ok(f) => f,
        Err(()) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if files.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let _ = st.store.touch(&id, now_secs());
    crate::telemetry::archive_served(&id, files.len());
    let root = std::path::PathBuf::from(&meta.path);
    let disposition = crate::files::content_disposition(&crate::files::archive_name(&meta.name));
    let body = crate::files::zip_stream(root, files, id.clone());
    let mut resp = axum::response::Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "application/zip")
        .body(body)
        .unwrap();
    if let Ok(v) = disposition.parse() {
        resp.headers_mut()
            .insert(axum::http::header::CONTENT_DISPOSITION, v);
    }
    resp
}

#[derive(serde::Serialize)]
struct BillingQueue {
    charges: Vec<crate::billing::PendingCharge>,
    refunds: Vec<crate::billing::PendingRefund>,
}

/// Reel records what is owed; the gateway moves the credits.
async fn billing_queue(State(st): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let live = st.engine.live_stats_map();
    let mut charges = Vec::new();
    let mut refunds = Vec::new();
    for meta in st.store.list() {
        let live_total = live.get(&meta.id).map(|l| l.total_bytes);
        if let Some(c) = crate::billing::pending_charge(&meta, live_total) {
            charges.push(c);
        }
        if let Some(r) = crate::billing::pending_refund(&meta) {
            refunds.push(r);
        }
    }
    Json(BillingQueue { charges, refunds }).into_response()
}

#[derive(serde::Deserialize)]
struct SettleReq {
    credits: u64,
    /// Why the debit was refused. The charge is offered again until it is paid.
    #[serde(default)]
    error: Option<String>,
}

async fn billing_settle(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<SettleReq>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let now = now_secs();
    let updated = st.store.update(&id, |m| match &req.error {
        Some(e) => {
            m.billing_error = Some(e.clone());
            ((), true)
        }
        None => {
            if m.billed_at.is_some() {
                return ((), false);
            }
            m.billed_credits = Some(req.credits);
            m.billed_at = Some(now);
            m.billing_error = None;
            ((), true)
        }
    });
    match updated {
        Ok(Some(())) => {
            if req.error.is_none() {
                crate::telemetry::fetch_billed(&id, req.credits);
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn billing_refunded(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !check_auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let now = now_secs();
    let updated = st.store.update(&id, |m| {
        if m.refunded_at.is_some() {
            return ((), false);
        }
        m.refunded_at = Some(now);
        ((), true)
    });
    match updated {
        Ok(Some(())) => {
            crate::telemetry::fetch_refunded(&id);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn store_scoped_router(state: AppStateStub) -> Router {
    Router::new()
        .route("/torrents", get(list))
        .route("/torrents/{id}", get(get_one))
        .route("/torrents/{id}/touch", post(touch))
        .with_state(state)
}

pub fn router(state: AppState) -> Router {
    let stub = AppStateStub::from(&state);
    let engine_router = Router::new()
        .route("/status", get(status))
        .route("/torrents/{id}/status", get(status_one))
        .route("/torrents", post(add))
        .route("/torrents/{id}", axum::routing::delete(remove))
        .route("/torrents/{id}/stream", get(stream_file).head(stream_file))
        .route("/search", get(search))
        .route("/torrents/{id}/play", get(play_files))
        .route("/torrents/{id}/play/{key}/master.m3u8", get(play_master))
        .route(
            "/torrents/{id}/play/{key}/clip.mp4",
            get(play_clip).head(play_clip),
        )
        .route(
            "/torrents/{id}/play/{key}/{grid}/{rendition}/{part}",
            get(play_part),
        )
        .route("/torrents/{id}/files", get(files_list))
        .route(
            "/torrents/{id}/files/{idx}",
            get(file_download).head(file_download),
        )
        .route("/torrents/{id}/archive.zip", get(archive))
        .route("/billing/queue", get(billing_queue))
        .route("/torrents/{id}/billing/settle", post(billing_settle))
        .route("/torrents/{id}/billing/refunded", post(billing_refunded))
        .with_state(state);
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .merge(store_scoped_router(stub))
        .merge(engine_router)
}

#[cfg(test)]
fn store_router(store: state::StateStore, token: Option<String>) -> Router {
    store_scoped_router(AppStateStub { store, token })
}

#[cfg(test)]
mod tests {

    fn dl_meta(state: state::TorrentState) -> Metadata {
        Metadata {
            id: "t1".into(),
            name: "Album (2024) [FLAC]".into(),
            path: "/lib/t1".into(),
            size: 10,
            completed_at: Some(1),
            last_access: 1,
            state,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        }
    }

    #[test]
    fn downloads_wait_for_a_completed_torrent() {
        assert!(downloadable(&dl_meta(state::TorrentState::Seeding)).is_none());
        let err = downloadable(&dl_meta(state::TorrentState::Leeching)).unwrap();
        assert_eq!(
            err.status(),
            StatusCode::TOO_EARLY,
            "sparse files would download truncated"
        );
        let err = downloadable(&dl_meta(state::TorrentState::Reaped)).unwrap();
        assert_eq!(err.status(), StatusCode::CONFLICT);
        let err = downloadable(&dl_meta(state::TorrentState::Failed)).unwrap();
        assert_eq!(err.status(), StatusCode::CONFLICT);
    }
    use super::*;
    use crate::state::{Metadata, StateStore, TorrentState};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tempfile::tempdir;
    use tower::ServiceExt;

    use axum::http::Method;

    struct FakeSource {
        entries: Option<Vec<crate::engine::FileEntry>>,
        data: Vec<u8>,
    }

    impl crate::engine::MediaSource for FakeSource {
        fn entries(&self, _id: &str) -> anyhow::Result<Option<Vec<crate::engine::FileEntry>>> {
            Ok(self.entries.clone())
        }
        fn open<'a>(&'a self, _id: &'a str, _file_id: usize) -> crate::engine::OpenFuture<'a> {
            let data = self.data.clone();
            Box::pin(async move {
                Ok(Box::new(std::io::Cursor::new(data)) as Box<dyn crate::engine::ReadSeek>)
            })
        }
    }

    fn no_source() -> FakeSource {
        FakeSource {
            entries: None,
            data: vec![],
        }
    }

    fn bearer(token: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("Authorization", format!("Bearer {token}").parse().unwrap());
        h
    }

    fn meta_for(state: TorrentState) -> Metadata {
        Metadata {
            id: "1".into(),
            name: "m".into(),
            path: "/lib/m".into(),
            size: 0,
            completed_at: None,
            last_access: 0,
            state,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        }
    }

    fn live_for(progress: u64, total: u64, finished: bool) -> crate::engine::TorrentLive {
        crate::engine::TorrentLive {
            id: "1".into(),
            progress_bytes: progress,
            total_bytes: total,
            finished,
            download_mbps: 0.0,
            upload_mbps: 0.0,
            peers_live: 0,
            peers_seen: 0,
            peers_connecting: 0,
        }
    }

    #[test]
    fn phase_leeching_reflects_live_progress() {
        let m = meta_for(TorrentState::Leeching);
        assert_eq!(derive_phase(&m, None), "resolving-metadata");
        assert_eq!(
            derive_phase(&m, Some(&live_for(0, 100, false))),
            "connecting"
        );
        assert_eq!(
            derive_phase(&m, Some(&live_for(50, 100, false))),
            "downloading"
        );
        assert_eq!(derive_phase(&m, Some(&live_for(100, 100, true))), "moving");
    }

    #[test]
    fn inbound_ready_requires_matching_ports() {
        assert!(inbound_ready(Some(51820), Some(51820)));
        assert!(!inbound_ready(Some(51820), Some(6881)));
        assert!(!inbound_ready(Some(51820), None));
        assert!(!inbound_ready(None, Some(51820)));
        assert!(!inbound_ready(None, None));
    }

    #[test]
    fn phase_failed_and_reaped() {
        assert_eq!(
            derive_phase(&meta_for(TorrentState::Failed), None),
            "failed"
        );
        assert_eq!(
            derive_phase(&meta_for(TorrentState::Reaped), None),
            "reaped"
        );
    }

    #[test]
    fn ct_eq_matches_only_equal_slices() {
        assert!(ct_eq(b"secret", b"secret"));
        assert!(!ct_eq(b"secret", b"secreu"));
        assert!(!ct_eq(b"secret", b"secre"));
        assert!(!ct_eq(b"", b"x"));
        assert!(ct_eq(b"", b""));
    }

    #[test]
    fn check_auth_accepts_correct_bearer_rejects_wrong() {
        let tok = Some("tok123".to_string());
        assert!(check_auth(&bearer("tok123"), &tok));
        assert!(!check_auth(&bearer("wrong"), &tok));
        assert!(!check_auth(&HeaderMap::new(), &tok));
        assert!(check_auth(&HeaderMap::new(), &None));
    }

    fn store_with_one() -> StateStore {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("s.json")).unwrap();
        std::mem::forget(dir);
        s.upsert(Metadata {
            id: "1".into(),
            name: "movie".into(),
            path: "/lib/movie.mp4".into(),
            size: 5,
            completed_at: Some(10),
            last_access: 10,
            state: TorrentState::Seeding,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        })
        .unwrap();
        s
    }

    #[tokio::test]
    async fn list_returns_items() {
        let app = store_router(store_with_one(), None);
        let res = app
            .oneshot(Request::get("/torrents").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert!(String::from_utf8_lossy(&body).contains("movie"));
    }

    #[tokio::test]
    async fn get_missing_is_404() {
        let app = store_router(store_with_one(), None);
        let res = app
            .oneshot(Request::get("/torrents/999").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn auth_required_when_token_set() {
        let app = store_router(store_with_one(), Some("secret".into()));
        let res = app
            .clone()
            .oneshot(Request::get("/torrents").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        let ok = app
            .oneshot(
                Request::get("/torrents")
                    .header("Authorization", "Bearer secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
    }

    #[derive(Clone, Default)]
    struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    const READS: &[&str] = &[
        "/status",
        "/torrents",
        "/torrents/1",
        "/torrents/1/status",
        "/torrents/1/stream",
        "/torrents/1/play",
        "/torrents/1/play/k/master.m3u8",
        "/torrents/1/play/k/clip.mp4?from=0&to=1",
        "/torrents/1/play/k/g/v0/index.m3u8",
        "/torrents/1/files",
        "/torrents/1/files/0",
        "/torrents/1/archive.zip",
        "/search?q=",
        "/billing/queue",
    ];

    #[tokio::test]
    #[serial_test::serial]
    async fn a_token_in_the_address_is_refused_and_not_logged() {
        let dir = tempdir().unwrap();
        let mut cfg = crate::config::load_from_env().unwrap();
        cfg.active_dir = dir.path().join("active");
        cfg.library_dir = dir.path().join("library");
        cfg.session_dir = dir.path().join("session");
        cfg.cache_dir = dir.path().join("cache");
        cfg.trackers_cache = dir.path().join("trackers.txt");
        cfg.bt_port_file = None;
        let store = store_with_one();
        let engine = crate::engine::Engine::offline(&cfg, store.clone())
            .await
            .unwrap();
        let player = Player::start(&cfg, engine.clone(), store.clone())
            .await
            .unwrap();
        let app = router(AppState {
            engine,
            store,
            token: Some("service-token".into()),
            player,
            search: crate::search::Search::new(vec![], &[]),
            stream_enabled: true,
            download_enabled: true,
            ttl_secs: 60,
        });

        let log = Captured::default();
        let writer = log.clone();
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_max_level(tracing::Level::TRACE)
                .with_writer(move || writer.clone())
                .finish(),
        );
        tracing::info!("capture works");
        for path in READS {
            let sep = if path.contains('?') { '&' } else { '?' };
            let ask = Request::get(format!("{path}{sep}access_token=service-token"))
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(ask).await.unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
        }
        let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(logged.contains("capture works"));
        assert!(!logged.contains("access_token") && !logged.contains("service-token"));

        for path in READS {
            let mut ask = Request::get(*path).body(Body::empty()).unwrap();
            *ask.headers_mut() = bearer("service-token");
            let res = app.clone().oneshot(ask).await.unwrap();
            assert_ne!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
        }
    }

    #[tokio::test]
    async fn stream_disabled_is_503() {
        let res = stream_core(
            &HeaderMap::new(),
            &None,
            false,
            &store_with_one(),
            &no_source(),
            "1",
            &Method::GET,
        )
        .await;
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn stream_missing_id_is_404() {
        let res = stream_core(
            &HeaderMap::new(),
            &None,
            true,
            &store_with_one(),
            &no_source(),
            "999",
            &Method::GET,
        )
        .await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn stream_requires_auth_when_token_set() {
        let res = stream_core(
            &HeaderMap::new(),
            &Some("secret".into()),
            true,
            &store_with_one(),
            &no_source(),
            "1",
            &Method::GET,
        )
        .await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn stream_seeding_serves_real_file_200() {
        let dir = tempdir().unwrap();
        let lib = dir.path().join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("movie.mp4"), b"hello reel bytes").unwrap();
        let s = StateStore::load(dir.path().join("state.json")).unwrap();
        s.upsert(Metadata {
            id: "1".into(),
            name: "movie".into(),
            path: lib.display().to_string(),
            size: 16,
            completed_at: Some(10),
            last_access: 10,
            state: TorrentState::Seeding,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        })
        .unwrap();
        std::mem::forget(dir);
        let res = stream_core(
            &HeaderMap::new(),
            &None,
            true,
            &s,
            &no_source(),
            "1",
            &Method::GET,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], b"hello reel bytes");
    }

    #[tokio::test]
    async fn stream_leeching_serves_from_source_200() {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("s.json")).unwrap();
        std::mem::forget(dir);
        s.upsert(Metadata {
            id: "1".into(),
            name: "movie".into(),
            path: "/lib/movie.mkv".into(),
            size: 0,
            completed_at: None,
            last_access: 0,
            state: TorrentState::Leeching,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        })
        .unwrap();
        let source = FakeSource {
            entries: Some(vec![crate::engine::FileEntry {
                index: 0,
                name: "movie.mkv".into(),
                len: 5,
            }]),
            data: b"12345".to_vec(),
        };
        let res = stream_core(
            &HeaderMap::new(),
            &None,
            true,
            &s,
            &source,
            "1",
            &Method::GET,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], b"12345");
    }

    #[tokio::test]
    async fn stream_failed_state_is_409() {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("s.json")).unwrap();
        std::mem::forget(dir);
        s.upsert(Metadata {
            id: "1".into(),
            name: "x".into(),
            path: "/lib/x".into(),
            size: 0,
            completed_at: None,
            last_access: 0,
            state: TorrentState::Failed,
            error: Some("boom".into()),
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        })
        .unwrap();
        let res = stream_core(
            &HeaderMap::new(),
            &None,
            true,
            &s,
            &no_source(),
            "1",
            &Method::GET,
        )
        .await;
        assert_eq!(res.status(), StatusCode::CONFLICT);
    }
}
