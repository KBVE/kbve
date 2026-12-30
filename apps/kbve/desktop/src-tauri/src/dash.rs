//! The page's way to the requests of `kbve_desktop_core::dash`, with the signed-in session's token.
use crate::auth::{Access, Auth};
use kbve_desktop_core::dash::{
    checked_method, checked_path, feed_url, metrics_url, read_feed, read_metrics, send, KbveAnswer,
    KbveResponse,
};
use tauri::State;

/// Runs `ask` off the caller with a usable token, or not at all without one.
async fn with_token(
    auth: &Auth,
    ask: impl FnOnce(&str) -> Result<KbveResponse, String> + Send + 'static,
) -> Result<KbveAnswer, String> {
    let token = match auth.access() {
        Access::Held { token, .. } => token,
        Access::Waiting => return Ok(KbveAnswer::Waiting),
        Access::SignedOut => return Err("sign in first".into()),
    };
    crate::commands::blocking(move || {
        ask(&token).map(|KbveResponse { status, body }| KbveAnswer::Answered { status, body })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn kbve_request(
    method: String,
    path: String,
    body: Option<String>,
    content_type: Option<String>,
    auth: State<'_, Auth>,
) -> Result<KbveAnswer, String> {
    let method = checked_method(&method)?;
    checked_path(&path)?;
    with_token(&auth, move |token| {
        send(method, &path, body, content_type, token)
    })
    .await
}

/// GETs an allowed path from metrics.kbve.com.
#[tauri::command]
#[specta::specta]
pub async fn metrics_read(path: String, auth: State<'_, Auth>) -> Result<KbveAnswer, String> {
    metrics_url(&path)?;
    with_token(&auth, move |token| read_metrics(&path, token)).await
}

/// GETs one of kbve.com's public feeds, so the session's token stays here.
#[tauri::command]
#[specta::specta]
pub async fn feed_read(path: String) -> Result<KbveAnswer, String> {
    feed_url(&path)?;
    crate::commands::blocking(move || {
        read_feed(&path).map(|KbveResponse { status, body }| KbveAnswer::Answered { status, body })
    })
    .await
}
