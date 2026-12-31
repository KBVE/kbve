//! The `forum` schema over PostgREST: table reads through the schema profile,
//! and every write through a `service_*` RPC that re-checks its own rules.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use jedi::supabase::{SupabaseClient, SupabaseConfig};

const SCHEMA: &str = "forum";

/// Spaces are admin-curated and every page's nav lists them.
const SPACES_CACHE_TTL: Duration = Duration::from_secs(300);

const COMMENT_COLUMNS: &str =
    "id,thread_id,parent_comment_id,author_id,body,depth,score,status,created_at";

// Full row shapes, unread columns included, so a column that goes missing
// fails the parse here as it did in axum-kbve.

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FeedRow {
    pub id: String,
    pub title: String,
    pub body: String,
    pub author_id: String,
    pub space_id: String,
    pub thread_type: String,
    pub status: String,
    pub comment_count: i32,
    pub view_count: i64,
    pub score: i64,
    pub upvote_count: i64,
    pub downvote_count: i64,
    pub last_activity_at: Option<String>,
    pub created_at: String,
    pub nsfw: bool,
    pub pinned: bool,
    pub slug: Option<String>,
    /// Defaulted, as are `listed`, for a feed cached before they existed.
    #[serde(default)]
    pub hot_rank: Option<f64>,
    /// In this space's feed through a listing rather than as its home.
    #[serde(default)]
    pub listed: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ThreadRow {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub body: String,
    pub author_id: String,
    pub space_id: String,
    pub thread_type: String,
    pub status: String,
    pub locked: bool,
    pub nsfw: bool,
    pub pinned: bool,
    pub comment_count: i32,
    pub score: i64,
    pub created_at: String,
    pub last_activity_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SpaceRow {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    /// Empty means any type; a space cached before the field lacks it.
    #[serde(default)]
    pub allowed_types: Vec<String>,
    /// `open` or `staff`.
    #[serde(default = "open_policy")]
    pub post_policy: String,
    #[serde(default)]
    pub thread_count: i32,
}

fn open_policy() -> String {
    "open".into()
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct ForumSettings {
    pub max_thread_listings: i32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TagRow {
    pub id: i32,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub thread_count: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CommentRow {
    pub id: String,
    pub thread_id: String,
    pub parent_comment_id: Option<String>,
    pub author_id: String,
    pub body: String,
    pub depth: i32,
    pub score: i64,
    pub status: String,
    pub created_at: String,
}

/// Enough of a thread to say its space is busy; no body.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RecentThread {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub space_id: String,
    pub created_at: String,
    pub last_activity_at: Option<String>,
}

/// A feed page after the forum's own filter. `cursor` and `full` describe the
/// page the RPC returned, so a row dropped here cannot end the paging.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct FeedPage {
    pub rows: Vec<FeedRow>,
    pub cursor: Option<String>,
    pub full: bool,
}

#[derive(Debug, Clone)]
pub struct FeedQuery<'a> {
    pub space_id: Option<&'a str>,
    pub tag_id: Option<i32>,
    pub thread_type: Option<&'a str>,
    pub sort: &'a str,
    pub cursor: Option<&'a str>,
    pub limit: i32,
    pub include_nsfw: bool,
}

impl Default for FeedQuery<'_> {
    fn default() -> Self {
        Self {
            space_id: None,
            tag_id: None,
            thread_type: None,
            sort: "hot",
            cursor: None,
            limit: 25,
            include_nsfw: false,
        }
    }
}

/// A thread id is looked up by `id`; anything else is a slug.
pub fn looks_like_thread_id(slug_or_id: &str) -> bool {
    matches!(slug_or_id.len(), 26 | 32) && slug_or_id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The hyphenated form only: it is what GoTrue issues and what the uuid
/// columns hand back, so anything else is a caller's mistake.
pub fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

#[derive(Debug)]
pub enum LookupError {
    Upstream(String),
    Ambiguous,
}

impl std::fmt::Display for LookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Upstream(e) => f.write_str(e),
            Self::Ambiguous => f.write_str("the slug names more than one thread"),
        }
    }
}

pub struct KnownThread {
    pub readable: bool,
    pub body: String,
}

pub struct ForumService {
    client: SupabaseClient,
    spaces_cache: RwLock<Option<(Instant, Vec<SpaceRow>)>>,
    /// One refetch per expiry: requests that miss together wait for it
    /// rather than each asking PostgREST.
    spaces_refresh: tokio::sync::Mutex<()>,
    settings_cache: RwLock<Option<(Instant, ForumSettings)>>,
}

impl ForumService {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        if config.service_role_key.is_none() {
            tracing::warn!("ForumService disabled: no service role key");
            return None;
        }
        match SupabaseClient::new(config.clone()) {
            Ok(client) => {
                tracing::info!("ForumService initialized");
                Some(Self {
                    client,
                    spaces_cache: RwLock::new(None),
                    spaces_refresh: tokio::sync::Mutex::new(()),
                    settings_cache: RwLock::new(None),
                })
            }
            Err(e) => {
                tracing::error!("Failed to create ForumService: {}", e);
                None
            }
        }
    }

    async fn select<T: for<'de> Deserialize<'de>>(
        &self,
        table: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, String> {
        let url = format!("{}/{}", self.client.config().rest_url(), table);
        let headers = self.client.rpc_headers(SCHEMA)?;
        let response = self
            .client
            .client()
            .get(&url)
            .headers(headers)
            .query(query)
            .send()
            .await
            .map_err(|e| format!("forum.{} network error: {}", table, e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("forum.{} {} → {}", table, status, body));
        }
        response
            .json()
            .await
            .map_err(|e| format!("forum.{} parse: {}", table, e))
    }

    /// The write paths hand these error strings back to the caller in a 400,
    /// so their wording is axum-kbve's, `label` included.
    async fn rpc(
        &self,
        function: &str,
        label: &str,
        payload: serde_json::Value,
    ) -> Result<reqwest::Response, String> {
        let url = self.client.config().rpc_url(function);
        let headers = self.client.rpc_headers(SCHEMA)?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("{} network: {}", label, e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("{} {} → {}", label, status, body));
        }
        Ok(response)
    }

    async fn rpc_json<T: for<'de> Deserialize<'de>>(
        &self,
        function: &str,
        label: &str,
        payload: serde_json::Value,
    ) -> Result<T, String> {
        self.rpc(function, label, payload)
            .await?
            .json()
            .await
            .map_err(|e| format!("{} parse: {}", label, e))
    }

    /// For RPCs that answer a bare JSON scalar; the raw text goes into a
    /// parse error so a changed return type is visible in the log.
    async fn rpc_scalar<T: for<'de> Deserialize<'de>>(
        &self,
        function: &str,
        label: &str,
        payload: serde_json::Value,
    ) -> Result<T, String> {
        let text = self
            .rpc(function, label, payload)
            .await?
            .text()
            .await
            .map_err(|e| format!("{} read: {}", label, e))?;
        serde_json::from_str(&text).map_err(|e| format!("{} parse {}: {}", label, text, e))
    }

    /// The last threads anything happened in, newest first.
    pub async fn recent_threads(&self, limit: usize) -> Result<Vec<RecentThread>, String> {
        self.select(
            "threads",
            &[
                (
                    "select",
                    "id,slug,title,space_id,created_at,last_activity_at",
                ),
                ("status", "eq.active"),
                ("nsfw", "is.false"),
                ("order", "last_activity_at.desc.nullslast"),
                ("limit", &limit.to_string()),
            ],
        )
        .await
    }

    /// The RPC falls back to `new` for a sort it does not know.
    pub async fn fetch_feed(&self, q: &FeedQuery<'_>) -> Result<FeedPage, String> {
        // Links from before the cursor was encoded still get crawled, and their
        // offset's `+` comes back from the query string as a space.
        let cursor = q
            .cursor
            .filter(|c| crate::visibility::is_feed_cursor(c))
            .map(|c| c.replace(' ', "+"));
        let rows: Vec<FeedRow> = self
            .rpc_json(
                "service_fetch_feed",
                "forum.service_fetch_feed",
                serde_json::json!({
                    "p_space_id": q.space_id,
                    "p_tag_id": q.tag_id,
                    "p_thread_type": q.thread_type,
                    "p_sort": q.sort,
                    "p_cursor": cursor,
                    "p_limit": q.limit,
                    "p_include_nsfw": q.include_nsfw,
                }),
            )
            .await?;
        let cursor = crate::page::next_cursor(&rows, q.sort);
        let full = rows.len() >= q.limit.max(1) as usize;
        Ok(FeedPage {
            rows: rows
                .into_iter()
                .filter(|r| crate::visibility::feed_row_is_listable(r, None, q.include_nsfw))
                .collect(),
            cursor,
            full,
        })
    }

    /// A thread whose space is gone is treated as missing. A slug is unique
    /// only within its space, so one that two readable threads hold is
    /// refused; an unreadable twin is passed over, so it cannot be told apart.
    pub async fn get_thread_by_slug_or_id(
        &self,
        space_slug: Option<&str>,
        slug_or_id: &str,
    ) -> Result<Option<(ThreadRow, SpaceRow)>, LookupError> {
        if !crate::visibility::is_thread_ref(slug_or_id)
            || space_slug.is_some_and(|s| !crate::visibility::is_name_slug(s))
        {
            return Ok(None);
        }
        #[derive(Deserialize)]
        struct ThreadWithSpace {
            #[serde(flatten)]
            thread: ThreadRow,
            space: Option<SpaceRow>,
        }

        let filter = format!("eq.{}", slug_or_id);
        let space_filter = space_slug.map(|s| format!("eq.{}", s));
        let mut query = vec![
            ("select", "*,space:spaces!threads_space_id_fkey(*)"),
            ("status", "neq.removed"),
            ("order", "id"),
            ("limit", "20"),
        ];
        if looks_like_thread_id(slug_or_id) {
            query.push(("id", filter.as_str()));
        } else {
            query.push(("slug", filter.as_str()));
            if let Some(space) = space_filter.as_deref() {
                query.push(("space.slug", space));
            }
        }

        let rows: Vec<ThreadWithSpace> = self
            .select("threads", &query)
            .await
            .map_err(LookupError::Upstream)?;
        let mut found = rows
            .into_iter()
            .filter_map(|row| row.space.map(|space| (row.thread, space)))
            .filter(|(thread, space)| crate::visibility::thread_is_readable(thread, space));
        let first = found.next();
        if found.next().is_some() {
            return Err(LookupError::Ambiguous);
        }
        Ok(first)
    }

    /// The active spaces among `ids`, from the cached list: a space missing
    /// from the answer is closed or never existed.
    pub async fn get_spaces_by_ids(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, SpaceRow>, String> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        Ok(self
            .list_spaces()
            .await?
            .into_iter()
            .filter(|s| ids.contains(&s.id))
            .map(|s| (s.id.clone(), s))
            .collect())
    }

    /// Resolving the space is the caller's job; `thread` has been validated
    /// by then. New tags are made by the RPC, so a refused thread makes none.
    pub async fn create_thread(
        &self,
        author_id: &str,
        space_id: &str,
        thread: &crate::compose::NewThread,
        tag_slugs: &[String],
        also_space_ids: &[String],
    ) -> Result<String, String> {
        let mut payload = serde_json::json!({
                "p_author_id": author_id,
                "p_space_id": space_id,
                "p_title": thread.title.trim(),
                "p_body": thread.body,
                "p_thread_type": thread.thread_type,
                "p_type_data": thread.type_data,
                "p_tag_ids": [],
                "p_slug": thread.slug,
                "p_nsfw": thread.nsfw,
                "p_locale": thread.locale.as_deref().unwrap_or("en"),
                // Not exposed: no job publishes a scheduled thread yet, so
                // one would never appear.
                "p_scheduled_at": null,
        });
        // Only when there are some, so a thread without listings is the call
        // it always was.
        if !also_space_ids.is_empty() {
            payload["p_also_space_ids"] = serde_json::json!(also_space_ids);
        }
        if !tag_slugs.is_empty() {
            payload["p_tag_slugs"] = serde_json::json!(tag_slugs);
        }
        self.rpc_scalar(
            "service_create_thread",
            "forum.service_create_thread",
            payload,
        )
        .await
    }

    /// Of `ids`, those that exist.
    pub async fn threads_by_ids(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, KnownThread>, String> {
        #[derive(Deserialize)]
        struct Row {
            id: String,
            status: String,
            body: String,
            space: Option<SpaceRow>,
        }
        let mut out = HashMap::new();
        for some in ids.chunks(100) {
            let filter = format!("in.({})", some.join(","));
            let rows: Vec<Row> = self
                .select(
                    "threads",
                    &[
                        (
                            "select",
                            "id,status,body,space:spaces!threads_space_id_fkey(*)",
                        ),
                        ("id", filter.as_str()),
                    ],
                )
                .await?;
            out.extend(rows.into_iter().map(|r| {
                let readable = crate::visibility::READABLE_THREAD_STATUSES
                    .contains(&r.status.as_str())
                    && r.space
                        .as_ref()
                        .is_some_and(crate::visibility::space_is_open);
                let known = KnownThread {
                    readable,
                    body: r.body,
                };
                (r.id, known)
            }));
        }
        Ok(out)
    }

    /// `posted`, `there` or `hidden`; the RPC makes one thread per id.
    #[allow(clippy::too_many_arguments)]
    pub async fn publish_thread(
        &self,
        id: &str,
        author_id: &str,
        space_id: &str,
        title: &str,
        body: &str,
        tag_ids: &[i32],
        also_space_ids: &[String],
    ) -> Result<String, String> {
        self.rpc_scalar(
            "service_publish_thread",
            "forum.service_publish_thread",
            serde_json::json!({
                "p_id": id,
                "p_author_id": author_id,
                "p_space_id": space_id,
                "p_title": title,
                "p_body": body,
                "p_tag_ids": tag_ids,
                "p_also_space_ids": also_space_ids,
            }),
        )
        .await
    }

    /// The RPC checks the caller is the author or staff, and each new space
    /// as it would a new thread's.
    pub async fn set_thread_listings(
        &self,
        actor_id: &str,
        thread_id: &str,
        space_ids: &[String],
    ) -> Result<(), String> {
        self.rpc(
            "service_set_thread_listings",
            "forum.service_set_thread_listings",
            serde_json::json!({
                "p_actor_id": actor_id,
                "p_thread_id": thread_id,
                "p_space_ids": space_ids,
            }),
        )
        .await
        .map(drop)
    }

    /// `relist` puts back what `unlist` took out. The RPC checks the caller
    /// is staff or a moderator of the space.
    pub async fn moderate_listing(
        &self,
        relist: bool,
        moderator_id: &str,
        thread_id: &str,
        space_id: &str,
        reason: Option<&str>,
    ) -> Result<(), String> {
        let (function, label) = if relist {
            ("service_relist_thread", "forum.service_relist_thread")
        } else {
            ("service_unlist_thread", "forum.service_unlist_thread")
        };
        self.rpc(
            function,
            label,
            serde_json::json!({
                "p_moderator_id": moderator_id,
                "p_thread_id": thread_id,
                "p_space_id": space_id,
                "p_reason": reason,
            }),
        )
        .await
        .map(drop)
    }

    /// The spaces a thread is listed in beyond its home, oldest first.
    pub async fn thread_listings(&self, thread_id: &str) -> Result<Vec<String>, String> {
        #[derive(Deserialize)]
        struct ListingRow {
            space_id: String,
        }
        let filter = format!("eq.{thread_id}");
        let rows: Vec<ListingRow> = self
            .select(
                "thread_listings",
                &[
                    ("select", "space_id"),
                    ("thread_id", &filter),
                    ("status", "eq.active"),
                    ("order", "added_at.asc"),
                ],
            )
            .await?;
        Ok(rows.into_iter().map(|r| r.space_id).collect())
    }

    /// Held in process for `SPACES_CACHE_TTL`, as the spaces are, since the
    /// compose page reads both together.
    pub async fn settings(&self) -> Result<ForumSettings, String> {
        if let Some((stamped, settings)) = *self.settings_cache.read().await
            && stamped.elapsed() < SPACES_CACHE_TTL
        {
            return Ok(settings);
        }
        let rows: Vec<ForumSettings> = self
            .select("settings", &[("select", "max_thread_listings")])
            .await?;
        let settings = rows
            .into_iter()
            .next()
            .ok_or_else(|| "forum.settings has no row".to_string())?;
        *self.settings_cache.write().await = Some((Instant::now(), settings));
        Ok(settings)
    }

    /// The RPC refuses a comment the caller did not write.
    pub async fn edit_comment_as_author(
        &self,
        author_id: &str,
        comment_id: &str,
        body: &str,
    ) -> Result<(), String> {
        self.rpc(
            "service_edit_comment",
            "forum.service_edit_comment",
            serde_json::json!({
                "p_author_id": author_id,
                "p_comment_id": comment_id,
                "p_body": body,
            }),
        )
        .await
        .map(drop)
    }

    /// The RPC re-checks the moderation bits before it writes.
    pub async fn staff_edit_comment(
        &self,
        user_id: &str,
        comment_id: &str,
        new_body: &str,
        reason: Option<&str>,
    ) -> Result<(), String> {
        self.rpc(
            "service_staff_edit_comment",
            "forum.service_staff_edit_comment",
            serde_json::json!({
                "p_user_id": user_id,
                "p_comment_id": comment_id,
                "p_new_body": new_body,
                "p_reason": reason,
            }),
        )
        .await
        .map(drop)
    }

    /// The moderation action's id, for the audit trail.
    pub async fn staff_remove_comment(
        &self,
        user_id: &str,
        comment_id: &str,
        reason: Option<&str>,
    ) -> Result<String, String> {
        self.rpc_scalar(
            "service_staff_remove_comment",
            "forum.service_staff_remove_comment",
            serde_json::json!({
                "p_user_id": user_id,
                "p_comment_id": comment_id,
                "p_reason": reason,
            }),
        )
        .await
    }

    pub async fn is_staff(&self, user_id: &str) -> Result<bool, String> {
        let text = self
            .rpc(
                "is_staff",
                "forum.is_staff",
                serde_json::json!({ "p_user_id": user_id }),
            )
            .await?
            .text()
            .await
            .map_err(|e| format!("forum.is_staff read: {}", e))?;
        Ok(text.trim().eq_ignore_ascii_case("true"))
    }

    pub async fn create_comment(
        &self,
        author_id: &str,
        thread_id: &str,
        body: &str,
        parent_comment_id: Option<&str>,
    ) -> Result<String, String> {
        self.rpc_scalar(
            "service_create_comment",
            "forum.service_create_comment",
            serde_json::json!({
                "p_author_id": author_id,
                "p_thread_id": thread_id,
                "p_body": body,
                "p_parent_comment_id": parent_comment_id,
                "p_quoted_comment_id": null,
            }),
        )
        .await
    }

    /// Creates a tag for any slug not seen before.
    pub async fn resolve_or_create_tag_slugs(
        &self,
        slugs: &[String],
        created_by: &str,
    ) -> Result<Vec<i32>, String> {
        if slugs.is_empty() {
            return Ok(Vec::new());
        }
        self.rpc_scalar(
            "service_resolve_or_create_tag_slugs",
            "forum.resolve_or_create_tag_slugs",
            serde_json::json!({
                "p_slugs": slugs,
                "p_created_by": created_by,
            }),
        )
        .await
    }

    /// `None` for an unknown or deprecated slug.
    pub async fn get_tag_by_slug(&self, slug: &str) -> Result<Option<TagRow>, String> {
        if !crate::visibility::is_name_slug(slug) {
            return Ok(None);
        }
        let rows: Vec<TagRow> = self
            .rpc_json(
                "service_get_tag_by_slug",
                "forum.get_tag_by_slug",
                serde_json::json!({ "p_slug": slug }),
            )
            .await?;
        Ok(rows.into_iter().next())
    }

    pub async fn list_tags(&self, limit: i32) -> Result<Vec<TagRow>, String> {
        self.rpc_json(
            "service_list_tags",
            "forum.list_tags",
            serde_json::json!({ "p_limit": limit }),
        )
        .await
    }

    pub async fn get_thread_tags(&self, thread_id: &str) -> Result<Vec<TagRow>, String> {
        #[derive(Deserialize)]
        struct ThreadTagRow {
            id: i32,
            slug: String,
            name: String,
        }

        let rows: Vec<ThreadTagRow> = self
            .rpc_json(
                "service_get_thread_tags",
                "forum.get_thread_tags",
                serde_json::json!({ "p_thread_id": thread_id }),
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| TagRow {
                id: r.id,
                slug: r.slug,
                name: r.name,
                description: None,
                thread_count: 0,
            })
            .collect())
    }

    /// Active spaces by slug, held in process for `SPACES_CACHE_TTL`.
    pub async fn list_spaces(&self) -> Result<Vec<SpaceRow>, String> {
        if let Some(rows) = self.fresh_spaces().await {
            return Ok(rows);
        }
        let _refresh = self.spaces_refresh.lock().await;
        if let Some(rows) = self.fresh_spaces().await {
            return Ok(rows);
        }

        let rows: Vec<SpaceRow> = self
            .select(
                "spaces",
                &[
                    (
                        "select",
                        "id,slug,name,description,status,allowed_types,post_policy,thread_count",
                    ),
                    ("status", "eq.active"),
                    ("order", "slug.asc"),
                    ("limit", "200"),
                ],
            )
            .await?;

        *self.spaces_cache.write().await = Some((Instant::now(), rows.clone()));
        Ok(rows)
    }

    async fn fresh_spaces(&self) -> Option<Vec<SpaceRow>> {
        self.spaces_cache
            .read()
            .await
            .as_ref()
            .filter(|(stamped, _)| stamped.elapsed() < SPACES_CACHE_TTL)
            .map(|(_, rows)| rows.clone())
    }

    /// From the cached active list, so a space page or a random-slug probe
    /// does not cost a PostgREST call.
    pub async fn get_space_by_slug(&self, slug: &str) -> Result<Option<SpaceRow>, String> {
        if !crate::visibility::is_name_slug(slug) {
            return Ok(None);
        }
        Ok(self
            .list_spaces()
            .await?
            .into_iter()
            .find(|s| s.slug == slug))
    }

    /// Oldest first, so each reply follows its parent, `COMMENTS_PAGE` at a
    /// time to keep the page render inside its latency budget. `after` is the
    /// `next` of the page before; one that does not parse starts over.
    pub async fn get_comments_for_thread(
        &self,
        thread_id: &str,
        after: Option<&str>,
    ) -> Result<CommentPage, String> {
        let thread_filter = format!("eq.{}", thread_id);
        let limit = (COMMENTS_PAGE + 1).to_string();
        let mut query = vec![
            ("select", COMMENT_COLUMNS),
            ("thread_id", thread_filter.as_str()),
            ("status", "eq.active"),
            ("order", "created_at.asc,id.asc"),
            ("limit", limit.as_str()),
        ];
        let keyset = after.and_then(comment_cursor).map(|(at, id)| {
            format!(r#"(created_at.gt."{at}",and(created_at.eq."{at}",id.gt."{id}"))"#)
        });
        if let Some(keyset) = keyset.as_deref() {
            query.push(("or", keyset));
        }
        let mut rows: Vec<CommentRow> = self.select("comments", &query).await?;
        let next = (rows.len() > COMMENTS_PAGE).then(|| {
            rows.truncate(COMMENTS_PAGE);
            let last = &rows[COMMENTS_PAGE - 1];
            format!("{}|{}", last.created_at, last.id)
        });
        Ok(CommentPage { rows, next })
    }
}

pub const COMMENTS_PAGE: usize = 200;

/// A comment page's `next`: an RFC 3339 timestamp as PostgREST writes it, `|`,
/// a comment id. A `+` in the offset may arrive as a space.
pub fn comment_cursor(s: &str) -> Option<(String, String)> {
    let s = s.replace(' ', "+");
    let (at, id) = s.split_once('|')?;
    let ok_id =
        (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    (ok_id && is_timestamp(at)).then(|| (at.to_string(), id.to_string()))
}

fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let fixed = b.len() >= 19
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    if !fixed {
        return false;
    }
    let mut rest = &b[19..];
    if let Some(frac) = rest.strip_prefix(b".") {
        let n = frac.iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=9).contains(&n) {
            return false;
        }
        rest = &frac[n..];
    }
    match rest {
        b"Z" => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

pub struct CommentPage {
    pub rows: Vec<CommentRow>,
    /// Where the next page starts, when there is one.
    pub next: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_timestamp_and_an_id_make_a_comment_cursor() {
        for ok in [
            "2025-01-02T00:00:00+00:00|C1",
            "2025-01-02T00:00:00.123456+00:00|C1",
            "2025-01-02T00:00:00.5 00:00|abc-1",
            "2025-01-02T00:00:00Z|C1",
        ] {
            assert!(comment_cursor(ok).is_some(), "{ok}");
        }
        assert_eq!(
            comment_cursor("2025-01-02T00:00:00 00:00|C1").unwrap().0,
            "2025-01-02T00:00:00+00:00"
        );
        for bad in [
            "1|x",
            "----|x",
            "2025-01-02|C1",
            "2025-01-02T00:00:00|C1",
            "2025-01-02T00:00:00.+00:00|C1",
            "2025-01-02T00:00:00+0000|C1",
            "2025-01-02T00:00:00+00:00|",
            "2025-01-02T00:00:00+00:00|a,b",
            "2025-01-02T00:00:00+00:00",
        ] {
            assert!(comment_cursor(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_a_26_or_32_char_alphanumeric_key_is_an_id() {
        assert!(looks_like_thread_id("01HZX3K9Q4V7M2N8P5R6T1W0YB"));
        assert!(looks_like_thread_id("0123456789abcdef0123456789abcdef"));
        assert!(!looks_like_thread_id("welcome-to-the-forum"));
        assert!(!looks_like_thread_id("01HZX3K9Q4V7M2N8P5R6T1W0Y-"));
        assert!(!looks_like_thread_id(
            "123e4567-e89b-12d3-a456-426614174000"
        ));
    }

    #[test]
    fn only_a_hyphenated_uuid_is_a_uuid() {
        assert!(is_uuid("123e4567-e89b-12d3-a456-426614174000"));
        assert!(is_uuid("123E4567-E89B-12D3-A456-426614174000"));
        assert!(!is_uuid("123e4567e89b12d3a456426614174000"));
        assert!(!is_uuid("123e4567-e89b-12d3-a456-42661417400g"));
        assert!(!is_uuid("u1"));
        assert!(!is_uuid(""));
    }

    #[test]
    fn a_row_ignores_extra_columns_but_needs_its_own() {
        let row: CommentRow = serde_json::from_value(serde_json::json!({
            "id": "c1", "thread_id": "t1", "parent_comment_id": null,
            "author_id": "u1", "body": "hi", "depth": 0, "score": 3,
            "status": "active", "created_at": "2025-01-02T03:04:05Z", "extra": 1
        }))
        .unwrap();
        assert_eq!(row.depth, 0);
        assert!(
            serde_json::from_value::<SpaceRow>(serde_json::json!({"id": "s", "slug": "s"}))
                .is_err()
        );
    }
}
