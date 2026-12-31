//! Everything the board reads or writes that is not its own: the forum and the
//! wallet over their HTTP APIs, and one profile RPC for the caller's handle.
//! The BBS carries no forum code, so a change to how the forum stores or
//! renders a post never has to be made here as well.

use jedi::supabase::{SupabaseClient, SupabaseConfig};
use kbve_proto::kbve::forum::v1 as wire;
use serde::Deserialize;

pub type Space = wire::ForumSpaceSummary;

#[derive(Debug, Clone, Deserialize)]
pub struct ThreadSummary {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Author {
    pub username: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Comment {
    pub author: Author,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Thread {
    pub id: String,
    pub body: String,
    pub author: Author,
    #[serde(default)]
    pub comments: Vec<Comment>,
}

/// GET /api/v1/wallet/service/balance/{user_id}.
pub type Balance = kbve_proto::kbve::wallet::v1::GetBalanceResponse;

#[derive(Deserialize)]
struct Feed {
    threads: Vec<ThreadSummary>,
}

/// A trailing slash on the configured base must not become `//api`, and an id
/// is a path segment, never a path.
fn endpoint(base: &str, segments: &[&str]) -> Result<reqwest::Url, String> {
    let mut url = reqwest::Url::parse(base).map_err(|e| format!("bad base url {base}: {e}"))?;
    url.path_segments_mut()
        .map_err(|_| format!("base url {base} cannot carry a path"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// The body is kept whole on a refusal: the forum's `{"error": ...}` carries
/// the rule the caller broke, and `rpc_reason` digs it out.
async fn refused(label: &str, response: reqwest::Response) -> String {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if body.is_empty() {
        format!("{label} {status}")
    } else {
        body
    }
}

pub struct ForumApi {
    http: reqwest::Client,
    base: String,
    /// Reads are public; only the two writes need it.
    service_key: Option<String>,
}

impl ForumApi {
    pub fn new(http: reqwest::Client, base: String, service_key: Option<String>) -> Self {
        Self {
            http,
            base,
            service_key,
        }
    }

    pub fn can_write(&self) -> bool {
        self.service_key.is_some()
    }

    pub async fn spaces(&self) -> Result<Vec<Space>, String> {
        let url = endpoint(&self.base, &["api", "v1", "forum", "spaces"])?;
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("forum spaces network: {e}"))?;
        if !response.status().is_success() {
            return Err(refused("forum spaces", response).await);
        }
        response
            .json::<wire::ForumSpaces>()
            .await
            .map(|s| s.spaces)
            .map_err(|e| format!("forum spaces parse: {e}"))
    }

    pub async fn threads(&self, space_id: &str, limit: i32) -> Result<Vec<ThreadSummary>, String> {
        let url = endpoint(&self.base, &["api", "v1", "forum", "feed"])?;
        let limit = limit.to_string();
        let response = self
            .http
            .get(url)
            .query(&[
                ("space_id", space_id),
                ("sort", "new"),
                ("limit", limit.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("forum feed network: {e}"))?;
        if !response.status().is_success() {
            return Err(refused("forum feed", response).await);
        }
        response
            .json::<Feed>()
            .await
            .map(|f| f.threads)
            .map_err(|e| format!("forum feed parse: {e}"))
    }

    pub async fn thread(&self, id: &str) -> Result<Option<Thread>, String> {
        let url = endpoint(&self.base, &["api", "v1", "forum", "t", id])?;
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("forum thread network: {e}"))?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(refused("forum thread", response).await);
        }
        response
            .json::<Thread>()
            .await
            .map(Some)
            .map_err(|e| format!("forum thread parse: {e}"))
    }

    pub async fn create_comment(
        &self,
        user_id: &str,
        thread_id: &str,
        body: &str,
    ) -> Result<(), String> {
        let url = endpoint(
            &self.base,
            &["api", "v1", "forum", "service", "t", thread_id, "comments"],
        )?;
        let request = wire::ServiceCreateCommentRequest {
            user_id: user_id.into(),
            body: body.into(),
            parent_id: None,
        };
        self.write("forum comment", url, &request).await
    }

    pub async fn create_thread(
        &self,
        user_id: &str,
        space_id: &str,
        title: &str,
        body: &str,
        thread_type: &str,
    ) -> Result<(), String> {
        let url = endpoint(&self.base, &["api", "v1", "forum", "service", "threads"])?;
        let request = wire::ServiceCreateThreadRequest {
            user_id: user_id.into(),
            space_id: Some(space_id.into()),
            title: title.into(),
            body: body.into(),
            thread_type: thread_type.into(),
            ..Default::default()
        };
        self.write("forum thread", url, &request).await
    }

    async fn write(
        &self,
        label: &str,
        url: reqwest::Url,
        payload: &impl serde::Serialize,
    ) -> Result<(), String> {
        let key = self
            .service_key
            .as_deref()
            .ok_or_else(|| format!("{label}: no service key"))?;
        let response = self
            .http
            .post(url)
            .bearer_auth(key)
            .json(payload)
            .send()
            .await
            .map_err(|e| format!("{label} network: {e}"))?;
        if !response.status().is_success() {
            return Err(refused(label, response).await);
        }
        Ok(())
    }
}

pub struct WalletApi {
    http: reqwest::Client,
    base: String,
    service_key: String,
}

impl WalletApi {
    pub fn new(http: reqwest::Client, base: String, service_key: String) -> Self {
        Self {
            http,
            base,
            service_key,
        }
    }

    pub async fn balance(&self, user_id: uuid::Uuid) -> Result<Balance, String> {
        let user_id = user_id.to_string();
        let url = endpoint(
            &self.base,
            &["api", "v1", "wallet", "service", "balance", &user_id],
        )?;
        let response = self
            .http
            .get(url)
            .bearer_auth(&self.service_key)
            .send()
            .await
            .map_err(|e| format!("wallet balance network: {e}"))?;
        if !response.status().is_success() {
            return Err(refused("wallet balance", response).await);
        }
        response
            .json::<Balance>()
            .await
            .map_err(|e| format!("wallet balance parse: {e}"))
    }
}

const SSH_KEYS_FIELD: &str = "bbs_ssh_keys";

/// The lookups the forum API cannot answer: a caller's handle in either
/// direction, and the SSH keys their account has remembered.
pub struct ProfileService {
    client: SupabaseClient,
}

impl ProfileService {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        if config.service_role_key.is_none() {
            tracing::warn!("ProfileService disabled: no service role key");
            return None;
        }
        match SupabaseClient::new(config.clone()) {
            Ok(client) => Some(Self { client }),
            Err(e) => {
                tracing::error!("Failed to create ProfileService: {}", e);
                None
            }
        }
    }

    pub async fn get_username_by_id(&self, user_id: &str) -> Result<Option<String>, String> {
        let url = self.client.config().rpc_url("get_username_by_id");
        let headers = self.client.rpc_headers("profile")?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&serde_json::json!({ "p_user_id": user_id }))
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Database error: {} - {}", status, body));
        }

        let text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response: {}", e))?;
        if text.is_empty() || text == "null" {
            return Ok(None);
        }
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("Failed to parse username: {} (response: {})", e, text))
    }

    pub async fn get_id_by_username(&self, username: &str) -> Result<Option<String>, String> {
        let url = self.client.config().rpc_url("get_id_by_username");
        let headers = self.client.rpc_headers("profile")?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&serde_json::json!({ "p_username": username }))
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("Database error: {} - {}", status, body));
        }

        let value: serde_json::Value = response
            .json()
            .await
            .map_err(|e| format!("Failed to read response: {}", e))?;
        Ok(value.as_str().map(str::to_string))
    }

    fn admin_user_url(&self, user_id: &str) -> Result<String, String> {
        let id = uuid::Uuid::parse_str(user_id).map_err(|e| format!("bad user id: {e}"))?;
        Ok(format!(
            "{}/auth/v1/admin/users/{id}",
            self.client.config().url.trim_end_matches('/')
        ))
    }

    /// Kept in `app_metadata` because only the service role can write it: a
    /// caller who could edit their own list could claim anyone's key.
    pub async fn ssh_keys(&self, user_id: &str) -> Result<Vec<String>, String> {
        let url = self.admin_user_url(user_id)?;
        let response = self
            .client
            .client()
            .get(&url)
            .headers(self.client.rpc_headers("public")?)
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;
        if !response.status().is_success() {
            return Err(format!("GoTrue error: {}", response.status()));
        }
        let user: serde_json::Value = response
            .json()
            .await
            .map_err(|e| format!("Failed to read user: {}", e))?;
        Ok(user["app_metadata"][SSH_KEYS_FIELD]
            .as_array()
            .map(|keys| {
                keys.iter()
                    .filter_map(|k| k.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// GoTrue merges `app_metadata` key by key, so this replaces the list and
    /// leaves the provider fields beside it alone.
    pub async fn set_ssh_keys(&self, user_id: &str, keys: &[String]) -> Result<(), String> {
        let url = self.admin_user_url(user_id)?;
        let response = self
            .client
            .client()
            .put(&url)
            .headers(self.client.rpc_headers("public")?)
            .json(&serde_json::json!({ "app_metadata": { SSH_KEYS_FIELD: keys } }))
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;
        if !response.status().is_success() {
            return Err(format!("GoTrue error: {}", response.status()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use axum::response::{IntoResponse, Response};
    use serde_json::{Value, json};

    use super::*;
    use crate::state::{UPSTREAM_CONNECT_TIMEOUT, UPSTREAM_TIMEOUT, upstream_client};

    const USER: &str = "6f1c2a7e-3b0d-4c55-9a51-1b7f0e2d9c11";
    const KEY: &str = "service-role-jwt";

    #[derive(Debug, Clone)]
    struct Seen {
        method: String,
        uri: String,
        auth: Option<String>,
        body: Value,
    }

    type Log = Arc<Mutex<Vec<Seen>>>;

    fn reply(status: StatusCode, body: Value) -> Response {
        (status, axum::Json(body)).into_response()
    }

    /// The forum and the wallet on one loopback port, answering in the shapes
    /// their handlers do, with every request kept for the test to inspect.
    async fn fake() -> (String, Log) {
        let log: Log = Arc::default();
        let seen = log.clone();
        let app = Router::new().fallback(move |req: Request<Body>| {
            let seen = seen.clone();
            async move {
                let method = req.method().to_string();
                let uri = req.uri().to_string();
                let path = req.uri().path().to_string();
                let auth = req
                    .headers()
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                let bytes = to_bytes(req.into_body(), 1 << 20).await.unwrap();
                let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                seen.lock().unwrap().push(Seen {
                    method,
                    uri,
                    auth,
                    body: body.clone(),
                });
                route(&path, &body)
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}/"), log)
    }

    fn route(path: &str, body: &Value) -> Response {
        let author = |name: &str| json!({"id": USER, "username": name, "avatar": null});
        match path {
            p if p.starts_with("/down/") => {
                reply(StatusCode::BAD_GATEWAY, json!({"error": "upstream error"}))
            }
            "/api/v1/forum/spaces" => reply(
                StatusCode::OK,
                json!({"spaces": [
                    {"id": "s1", "slug": "general", "name": "General", "description": null, "status": "active",
                     "allowed_types": [], "post_policy": "open", "thread_count": 3},
                    {"id": "s2", "slug": "support", "name": "Support", "description": "help", "status": "active",
                     "allowed_types": ["question"], "post_policy": "open", "thread_count": 0},
                ], "max_thread_listings": 2}),
            ),
            "/api/v1/forum/feed" => reply(
                StatusCode::OK,
                json!({"threads": [{
                    "id": "t1", "slug": "hello", "title": "Hello", "excerpt": "hi",
                    "thread_type": "discussion", "space": {"id": "s1", "slug": "general", "name": "General"},
                    "author": author("holy"), "created_at": "2025-01-02T03:04:05Z",
                    "last_activity_at": null, "comment_count": 1, "score": 0, "pinned": false, "tags": [],
                }], "next": null}),
            ),
            "/api/v1/forum/t/t1" => reply(
                StatusCode::OK,
                json!({
                    "id": "t1", "slug": "hello", "title": "Hello", "body": "first post",
                    "body_html": "<p>first post</p>", "author": author("holy"), "locked": false,
                    "comments": [{
                        "id": "c1", "author": author("byte"), "body": "a reply",
                        "body_html": "<p>a reply</p>", "created_at": "2025-01-02T03:04:05Z",
                        "parent_id": null, "depth": 0, "score": 0,
                    }],
                }),
            ),
            "/api/v1/forum/t/gone" => {
                reply(StatusCode::NOT_FOUND, json!({"error": "thread not found"}))
            }
            "/api/v1/forum/t/boom" => {
                reply(StatusCode::BAD_GATEWAY, json!({"error": "upstream error"}))
            }
            "/api/v1/forum/service/t/t1/comments" if body["body"] == "refuse" => reply(
                StatusCode::BAD_REQUEST,
                json!({"error": r#"forum.service_create_comment 400 Bad Request → {"code":"P0001","message":"body is required"}"#}),
            ),
            "/api/v1/forum/service/t/t1/comments" => reply(
                StatusCode::CREATED,
                json!({"comment_id": "c9", "thread_id": "t1"}),
            ),
            "/api/v1/forum/service/threads" => {
                reply(StatusCode::CREATED, json!({"thread_id": "t9"}))
            }
            "/rest/v1/rpc/get_id_by_username" if body["p_username"] == "h0lybyte" => {
                reply(StatusCode::OK, json!(USER))
            }
            "/rest/v1/rpc/get_id_by_username" => reply(StatusCode::OK, Value::Null),
            p if p == format!("/auth/v1/admin/users/{USER}") => reply(
                StatusCode::OK,
                json!({"id": USER, "app_metadata": {"provider": "discord", "bbs_ssh_keys": ["SHA256:abc"]}}),
            ),
            p if p == format!("/api/v1/wallet/service/balance/{USER}") => reply(
                StatusCode::OK,
                json!({"account_id": "0b9e5b0a-0f3c-4d77-8e1f-2c4b6a8d0e13", "credits": 120, "khash": 7, "updated_at": "2025-01-02T03:04:05+00:00"}),
            ),
            _ => reply(StatusCode::NOT_FOUND, json!({"error": "no route"})),
        }
    }

    fn client() -> reqwest::Client {
        upstream_client(UPSTREAM_CONNECT_TIMEOUT, UPSTREAM_TIMEOUT)
    }

    fn profiles(base: &str) -> ProfileService {
        ProfileService::from_config(&SupabaseConfig {
            url: base.trim_end_matches('/').to_string(),
            service_role_key: Some(KEY.to_string()),
        })
        .unwrap()
    }

    #[tokio::test]
    async fn a_login_name_resolves_to_its_account_or_to_nobody() {
        let (base, log) = fake().await;
        let profiles = profiles(&base);

        assert_eq!(
            profiles.get_id_by_username("h0lybyte").await.unwrap(),
            Some(USER.to_string())
        );
        assert_eq!(profiles.get_id_by_username("root").await.unwrap(), None);
        let seen = log.lock().unwrap()[0].clone();
        assert_eq!(seen.auth.as_deref(), Some(&*format!("Bearer {KEY}")));
    }

    #[tokio::test]
    async fn remembered_keys_are_read_from_app_metadata() {
        let (base, _) = fake().await;

        let keys = profiles(&base).ssh_keys(USER).await.unwrap();

        assert_eq!(keys, vec!["SHA256:abc".to_string()]);
    }

    #[tokio::test]
    async fn remembering_a_key_writes_only_the_key_list() {
        let (base, log) = fake().await;

        profiles(&base)
            .set_ssh_keys(USER, &["SHA256:abc".into(), "SHA256:def".into()])
            .await
            .unwrap();

        let seen = log.lock().unwrap()[0].clone();
        assert_eq!(seen.method, "PUT");
        assert_eq!(seen.uri, format!("/auth/v1/admin/users/{USER}"));
        assert_eq!(
            seen.body,
            json!({"app_metadata": {"bbs_ssh_keys": ["SHA256:abc", "SHA256:def"]}})
        );
    }

    #[tokio::test]
    async fn a_user_id_that_is_not_a_uuid_never_reaches_the_admin_api() {
        let (base, log) = fake().await;

        assert!(profiles(&base).ssh_keys("../../users").await.is_err());
        assert!(log.lock().unwrap().is_empty());
    }

    fn forum(base: &str, key: Option<&str>) -> ForumApi {
        ForumApi::new(client(), base.to_string(), key.map(str::to_string))
    }

    #[tokio::test]
    async fn spaces_parse_to_ids_and_names() {
        let (base, _) = fake().await;

        let spaces = forum(&base, None).spaces().await.unwrap();

        let names: Vec<(&str, &str)> = spaces
            .iter()
            .map(|s| (s.id.as_str(), s.name.as_str()))
            .collect();
        assert_eq!(names, vec![("s1", "General"), ("s2", "Support")]);
    }

    #[tokio::test]
    async fn a_board_asks_for_its_newest_threads() {
        let (base, log) = fake().await;

        let threads = forum(&base, None).threads("s1", 20).await.unwrap();

        assert_eq!(threads.len(), 1);
        assert_eq!(
            (threads[0].id.as_str(), threads[0].title.as_str()),
            ("t1", "Hello")
        );
        let seen = log.lock().unwrap()[0].clone();
        assert_eq!(seen.method, "GET");
        assert_eq!(seen.uri, "/api/v1/forum/feed?space_id=s1&sort=new&limit=20");
        assert_eq!(seen.auth, None, "a public read sent a credential");
    }

    #[tokio::test]
    async fn a_thread_carries_its_authors_and_comments_inline() {
        let (base, log) = fake().await;

        let thread = forum(&base, None).thread("t1").await.unwrap().unwrap();

        assert_eq!(thread.id, "t1");
        assert_eq!(thread.body, "first post");
        assert_eq!(thread.author.username, "holy");
        assert_eq!(thread.comments.len(), 1);
        assert_eq!(thread.comments[0].author.username, "byte");
        assert_eq!(thread.comments[0].body, "a reply");
        assert_eq!(log.lock().unwrap().len(), 1, "one request per thread read");
    }

    #[tokio::test]
    async fn a_missing_thread_is_none_not_an_error() {
        let (base, _) = fake().await;

        assert!(forum(&base, None).thread("gone").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn an_upstream_failure_is_an_error() {
        let (base, _) = fake().await;

        assert!(forum(&base, None).thread("boom").await.is_err());
        let down = forum(&format!("{base}down/"), None);
        assert!(down.spaces().await.is_err());
        assert!(down.threads("s1", 20).await.is_err());
    }

    #[tokio::test]
    async fn a_reply_is_written_as_the_service_for_the_caller() {
        let (base, log) = fake().await;

        forum(&base, Some(KEY))
            .create_comment(USER, "t1", "hello there")
            .await
            .unwrap();

        let seen = log.lock().unwrap()[0].clone();
        assert_eq!(seen.method, "POST");
        assert_eq!(seen.uri, "/api/v1/forum/service/t/t1/comments");
        assert_eq!(seen.auth.as_deref(), Some("Bearer service-role-jwt"));
        assert_eq!(
            seen.body,
            json!({"user_id": USER, "body": "hello there", "parent_id": null})
        );
    }

    #[tokio::test]
    async fn a_new_post_is_written_as_a_discussion() {
        let (base, log) = fake().await;

        forum(&base, Some(KEY))
            .create_thread(USER, "s1", "Title", "body #rust", "discussion")
            .await
            .unwrap();

        let seen = log.lock().unwrap()[0].clone();
        assert_eq!(seen.uri, "/api/v1/forum/service/threads");
        assert_eq!(seen.auth.as_deref(), Some("Bearer service-role-jwt"));
        assert_eq!(
            seen.body,
            json!({
                "user_id": USER,
                "space_id": "s1",
                "title": "Title",
                "body": "body #rust",
                "thread_type": "discussion",
                "space": null,
                "type_data": {},
                "tags": [],
                "slug": null,
                "locale": null,
                "nsfw": false,
                "also_in": [],
                "idempotency_key": null,
            })
        );
    }

    #[tokio::test]
    async fn a_refused_write_hands_back_the_rule() {
        let (base, _) = fake().await;

        let err = forum(&base, Some(KEY))
            .create_comment(USER, "t1", "refuse")
            .await
            .unwrap_err();

        assert_eq!(crate::bbs::rpc_reason(&err), "body is required");
    }

    #[tokio::test]
    async fn a_write_without_the_service_key_never_leaves_the_process() {
        let (base, log) = fake().await;
        let api = forum(&base, None);

        assert!(!api.can_write());
        assert!(api.create_comment(USER, "t1", "hi").await.is_err());
        assert!(log.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_balance_is_read_as_the_service() {
        let (base, log) = fake().await;
        let wallet = WalletApi::new(client(), base, KEY.to_string());

        let balance = wallet.balance(USER.parse().unwrap()).await.unwrap();

        assert_eq!((balance.credits, balance.khash), (120, 7));
        let seen = log.lock().unwrap()[0].clone();
        assert_eq!(seen.uri, format!("/api/v1/wallet/service/balance/{USER}"));
        assert_eq!(seen.auth.as_deref(), Some("Bearer service-role-jwt"));
    }

    #[tokio::test]
    async fn a_missing_wallet_account_is_an_error() {
        let (base, _) = fake().await;
        let wallet = WalletApi::new(client(), base, KEY.to_string());

        assert!(wallet.balance(uuid::Uuid::new_v4()).await.is_err());
    }

    #[test]
    fn an_id_is_one_path_segment_under_any_base() {
        let url = endpoint("http://forum:8080", &["api", "t", "a/b?c"]).unwrap();
        assert_eq!(url.as_str(), "http://forum:8080/api/t/a%2Fb%3Fc");
        let url = endpoint("http://forum:8080/", &["api"]).unwrap();
        assert_eq!(url.as_str(), "http://forum:8080/api");
    }
}
