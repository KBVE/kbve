use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use reqwest::{
    StatusCode,
    header::{HeaderMap, RETRY_AFTER},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::entity::error::JediError;

const DEFAULT_BASE: &str = "https://itch.io/api/1";
const MAX_REASON: usize = 100;
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long a 429 stops every call, when itch.io does not say.
const DEFAULT_HOLD: Duration = Duration::from_secs(60);
const MAX_HOLD: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItchPlatform {
    Windows,
    #[serde(rename = "macos")]
    Mac,
    Linux,
}

impl ItchPlatform {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "windows" | "win" | "win64" | "win32" => Some(Self::Windows),
            "mac" | "macos" | "osx" | "darwin" => Some(Self::Mac),
            "linux" | "lin" => Some(Self::Linux),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Mac => "macOS",
            Self::Linux => "Linux",
        }
    }

    pub fn slug(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Mac => "macos",
            Self::Linux => "linux",
        }
    }

    fn matches(&self, u: &ItchUpload) -> bool {
        match self {
            Self::Windows => u.p_windows,
            Self::Mac => u.p_osx,
            Self::Linux => u.p_linux,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ItchBuild {
    pub id: u64,
    #[serde(default)]
    pub user_version: Option<String>,
    #[serde(default)]
    pub version: Option<u64>,
    #[serde(default)]
    pub state: Option<String>,
}

impl ItchBuild {
    pub fn is_live(&self) -> bool {
        self.state.as_deref() == Some("completed")
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ItchUpload {
    pub id: u64,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub channel_name: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub demo: bool,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub build: Option<ItchBuild>,
    #[serde(default)]
    pub p_windows: bool,
    #[serde(default)]
    pub p_linux: bool,
    #[serde(default)]
    pub p_osx: bool,
    #[serde(default)]
    pub p_android: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ClientVersion {
    pub platform: ItchPlatform,
    pub upload_id: u64,
    pub channel: Option<String>,
    pub user_version: Option<String>,
    pub build_id: Option<u64>,
    pub state: Option<String>,
    pub live: bool,
    pub updated_at: Option<String>,
}

impl ClientVersion {
    fn from_upload(platform: ItchPlatform, u: &ItchUpload) -> Self {
        let build = u.build.as_ref();
        Self {
            platform,
            upload_id: u.id,
            channel: u.channel_name.clone(),
            user_version: build.and_then(|b| b.user_version.clone()),
            build_id: build.map(|b| b.id),
            state: build.and_then(|b| b.state.clone()),
            live: build.map(ItchBuild::is_live).unwrap_or(true),
            updated_at: u.updated_at.clone(),
        }
    }
}

#[derive(Deserialize)]
struct UploadsEnvelope {
    uploads: Vec<ItchUpload>,
}

#[derive(Deserialize)]
struct DownloadEnvelope {
    url: String,
}

#[derive(Clone)]
pub struct ItchClient {
    http: Arc<reqwest::Client>,
    api_key: String,
    base: String,
    hold: Arc<Mutex<Option<Instant>>>,
}

impl ItchClient {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            http: Arc::new(
                reqwest::Client::builder()
                    // On by default; a redirect's target needs only its own request.
                    .referer(false)
                    .timeout(TIMEOUT)
                    .build()
                    .expect("reqwest client builds"),
            ),
            api_key: api_key.into(),
            base: DEFAULT_BASE.to_string(),
            hold: Arc::default(),
        }
    }

    pub fn with_base(mut self, base: impl Into<String>) -> Self {
        self.base = base.into();
        self
    }

    async fn fetch<T: DeserializeOwned>(&self, path: &str) -> Result<T, JediError> {
        if self.hold().is_some_and(|until| Instant::now() < until) {
            return Err(JediError::Internal(
                "itch.io: waiting out a rate limit".into(),
            ));
        }
        let url = format!("{}/{}/{path}", self.base, self.api_key);
        let resp = self.http.get(&url).send().await.map_err(map_reqwest)?;
        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            *self.hold() = Some(Instant::now() + retry_after(resp.headers()));
        }
        let resp = resp.error_for_status().map_err(map_reqwest)?;
        let body: Value = resp.json().await.map_err(map_reqwest)?;
        if let Some(reason) = self.refusal(&body) {
            return Err(JediError::Internal(
                format!("itch.io refused: {reason}").into(),
            ));
        }
        serde_json::from_value(body)
            .map_err(|_| JediError::Internal("itch.io: unexpected answer".into()))
    }

    fn hold(&self) -> MutexGuard<'_, Option<Instant>> {
        self.hold.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// itch.io refuses with HTTP 200 and an `errors` list.
    fn refusal<'a>(&self, body: &'a Value) -> Option<&'a str> {
        let reason = match body.get("errors")? {
            Value::Null => return None,
            Value::Array(errors) if errors.is_empty() => return None,
            Value::Array(errors) => errors[0].as_str(),
            other => other.as_str(),
        };
        let printable = |r: &&str| {
            r.len() <= MAX_REASON
                && !r.contains(&self.api_key)
                && !r.contains("://")
                && !r.contains(char::is_control)
        };
        Some(reason.filter(printable).unwrap_or("no printable reason"))
    }

    pub async fn list_uploads(&self, game_id: u64) -> Result<Vec<ItchUpload>, JediError> {
        let body: UploadsEnvelope = self.fetch(&format!("game/{game_id}/uploads")).await?;
        Ok(body.uploads)
    }

    /// The link is signed and lasts a minute.
    pub async fn download_url(&self, upload_id: u64) -> Result<String, JediError> {
        let body: DownloadEnvelope = self.fetch(&format!("upload/{upload_id}/download")).await?;
        Ok(body.url)
    }

    pub fn pick_upload(
        uploads: &[ItchUpload],
        platform: ItchPlatform,
        channel: Option<&str>,
    ) -> Option<ItchUpload> {
        uploads
            .iter()
            .filter(|u| platform.matches(u))
            .filter(|u| match channel {
                Some(c) => u.channel_name.as_deref() == Some(c),
                None => true,
            })
            .min_by_key(|u| (u.demo as u8, u.id))
            .cloned()
    }

    /// Fetch and select uploads for callers without a local upload cache.
    pub async fn client_versions(&self, game_id: u64) -> Result<Vec<ClientVersion>, JediError> {
        Ok(Self::versions_from_uploads(
            &self.list_uploads(game_id).await?,
        ))
    }

    pub async fn resolve_download(
        &self,
        game_id: u64,
        platform: ItchPlatform,
        channel: Option<&str>,
    ) -> Result<String, JediError> {
        let uploads = self.list_uploads(game_id).await?;
        let upload = Self::pick_upload(&uploads, platform, channel).ok_or(JediError::NotFound)?;
        self.download_url(upload.id).await
    }

    /// Select versions from an existing upload snapshot.
    pub fn versions_from_uploads(uploads: &[ItchUpload]) -> Vec<ClientVersion> {
        [
            ItchPlatform::Windows,
            ItchPlatform::Mac,
            ItchPlatform::Linux,
        ]
        .into_iter()
        .filter_map(|platform| {
            Self::pick_upload(uploads, platform, None)
                .map(|u| ClientVersion::from_upload(platform, &u))
        })
        .collect()
    }
}

fn retry_after(headers: &HeaderMap) -> Duration {
    headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .map_or(DEFAULT_HOLD, Duration::from_secs)
        .min(MAX_HOLD)
}

/// The request URL holds the key, so an error loses it before anything can print it.
fn map_reqwest(err: reqwest::Error) -> JediError {
    if err.is_timeout() {
        JediError::Timeout
    } else {
        JediError::Internal(format!("itch.io: {}", err.without_url()).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        response::{IntoResponse, Redirect},
        routing::get,
    };
    use std::sync::atomic::{AtomicU32, Ordering};

    const FAKE_KEY: &str = "not-a-real-key";

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    async fn stub(status: StatusCode, body: &'static str) -> String {
        serve(Router::new().fallback(move || async move { (status, body) })).await
    }

    async fn assert_key_is_kept(base: String) {
        let client = ItchClient::new(FAKE_KEY).with_base(base);
        for error in [
            client.list_uploads(1).await.unwrap_err(),
            client.download_url(2).await.unwrap_err(),
        ] {
            assert!(matches!(error, JediError::Internal(_)), "{error:?}");
            for text in [error.to_string(), format!("{error:?}")] {
                assert!(!text.contains(FAKE_KEY), "{text}");
            }
            let body = axum::body::to_bytes(error.into_response().into_body(), usize::MAX)
                .await
                .unwrap();
            let body = String::from_utf8_lossy(&body);
            assert!(!body.contains(FAKE_KEY), "{body}");
        }
    }

    #[tokio::test]
    async fn a_refusal_does_not_carry_the_key() {
        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::NOT_FOUND,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            assert_key_is_kept(stub(status, "no").await).await;
        }
    }

    #[tokio::test]
    async fn an_unreadable_answer_does_not_carry_the_key() {
        assert_key_is_kept(stub(StatusCode::OK, "not json").await).await;
    }

    #[tokio::test]
    async fn an_answer_with_errors_is_an_error_with_its_reason() {
        let base = stub(StatusCode::OK, r#"{"errors":["invalid key"]}"#).await;
        let client = ItchClient::new(FAKE_KEY).with_base(base.clone());
        for error in [
            client.list_uploads(1).await.unwrap_err(),
            client.download_url(2).await.unwrap_err(),
        ] {
            let text = error.to_string();
            assert!(text.contains("invalid key"), "{text}");
            assert!(!text.contains(&base), "{text}");
        }
        assert_key_is_kept(base).await;
    }

    #[tokio::test]
    async fn a_reason_that_repeats_the_request_is_dropped() {
        for body in [
            r#"{"errors":["bad key not-a-real-key"]}"#,
            r#"{"errors":["no such page http://stub.invalid/game/1"]}"#,
            r#"{"errors":[{"code":1}]}"#,
        ] {
            let base = stub(StatusCode::OK, body).await;
            let client = ItchClient::new(FAKE_KEY).with_base(base.clone());
            let text = client.list_uploads(1).await.unwrap_err().to_string();
            assert!(text.ends_with("no printable reason"), "{text}");
            assert_key_is_kept(base).await;
        }
    }

    #[tokio::test]
    async fn an_empty_list_and_a_good_one_are_answers() {
        for (body, ids) in [
            (r#"{"uploads":[]}"#, vec![]),
            (r#"{"errors":[],"uploads":[{"id":7}]}"#, vec![7]),
        ] {
            let client = ItchClient::new(FAKE_KEY).with_base(stub(StatusCode::OK, body).await);
            let uploads = client.list_uploads(1).await.unwrap();
            assert_eq!(uploads.iter().map(|u| u.id).collect::<Vec<_>>(), ids);
        }
    }

    #[tokio::test]
    async fn a_redirect_is_followed_without_a_referer() {
        let echo = |headers: HeaderMap| async move {
            let referer = headers.get("referer").map(|v| v.to_str().unwrap());
            Json(serde_json::json!({ "url": referer.unwrap_or("none") }))
        };
        let app = Router::new()
            .route("/moved", get(echo))
            .fallback(|| async { Redirect::temporary("/moved") });
        let client = ItchClient::new(FAKE_KEY).with_base(serve(app).await);
        assert_eq!(client.download_url(1).await.unwrap(), "none");
    }

    #[tokio::test]
    async fn a_rate_limit_stops_the_calls_that_follow() {
        let calls = Arc::new(AtomicU32::new(0));
        let seen = calls.clone();
        let app = Router::new().fallback(move || async move {
            seen.fetch_add(1, Ordering::SeqCst);
            (StatusCode::TOO_MANY_REQUESTS, [(RETRY_AFTER, "30")], "no")
        });
        let client = ItchClient::new(FAKE_KEY).with_base(serve(app).await);
        assert!(client.list_uploads(1).await.is_err());
        assert!(client.clone().download_url(2).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_hold_is_what_itch_asks_for_within_reason() {
        let asked = |v: &'static str| {
            retry_after(&HeaderMap::from_iter([(RETRY_AFTER, v.parse().unwrap())]))
        };
        assert_eq!(asked("30"), Duration::from_secs(30));
        assert_eq!(asked("999999"), MAX_HOLD);
        assert_eq!(asked("soon"), DEFAULT_HOLD);
        assert_eq!(retry_after(&HeaderMap::new()), DEFAULT_HOLD);
    }

    #[tokio::test]
    async fn no_answer_does_not_carry_the_key() {
        assert_key_is_kept("http://127.0.0.1:9".into()).await;
    }
    #[tokio::test]
    async fn game_services_can_list_versions_and_resolve_a_channel() {
        let app = Router::new().fallback(|uri: axum::http::Uri| async move {
            if uri.path().ends_with("/game/8/uploads") {
                Json(serde_json::json!({"uploads":[{"id":7,"p_linux":true,"channel_name":"main"}]}))
            } else {
                assert!(uri.path().ends_with("/upload/7/download"));
                Json(serde_json::json!({"url":"https://example.invalid/download"}))
            }
        });
        let client = ItchClient::new(FAKE_KEY).with_base(serve(app).await);
        let versions = client.client_versions(8).await.unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].upload_id, 7);
        assert_eq!(
            client
                .resolve_download(8, ItchPlatform::Linux, Some("main"))
                .await
                .unwrap(),
            "https://example.invalid/download"
        );
        assert!(matches!(
            client
                .resolve_download(8, ItchPlatform::Linux, Some("other"))
                .await,
            Err(JediError::NotFound)
        ));
    }
}
