//! The slice of the `forum` schema a profile shows: a member's public forum
//! stats, recent posts, and whether they are staff. Rows carry only the columns
//! read here; PostgREST's extra columns are ignored by serde.

use std::collections::HashMap;

use serde::Deserialize;

use jedi::supabase::{SupabaseClient, SupabaseConfig};

const SCHEMA: &str = "forum";

#[derive(Debug, Clone, Deserialize)]
pub struct ThreadRow {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub space_id: String,
    pub pinned: bool,
    pub comment_count: i32,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpaceRow {
    pub id: String,
    pub slug: String,
}

/// From the `public_user_profiles` view, which hides ban reasons and
/// notification preferences and so is safe to show anyone.
#[derive(Debug, Clone, Deserialize)]
pub struct ForumPublicProfile {
    pub karma: i64,
    pub post_count: i64,
    pub comment_count: i64,
    pub upvotes_received: i64,
    pub signature: Option<String>,
    pub joined_forum_at: String,
    pub last_active_at: Option<String>,
    pub trust_level: i16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CommentRow {
    pub id: String,
    pub thread_id: String,
    pub body: String,
    pub score: i64,
    pub created_at: String,
}

pub struct ForumService {
    client: SupabaseClient,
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
                Some(Self { client })
            }
            Err(e) => {
                tracing::error!("Failed to create ForumService: {}", e);
                None
            }
        }
    }

    /// Under a ban now: set, and either open-ended or not yet expired.
    pub async fn is_banned_now(&self, user_id: &str) -> Result<bool, String> {
        #[derive(Deserialize)]
        struct Row {}
        let user_filter = format!("eq.{user_id}");
        let unexpired = format!(
            "(ban_expires_at.is.null,ban_expires_at.gt.\"{}\")",
            crate::sitemap::utc_now_iso()
        );
        let rows: Vec<Row> = self
            .select(
                "forum_user_profiles",
                &[
                    ("select", "user_id"),
                    ("user_id", user_filter.as_str()),
                    ("is_banned", "is.true"),
                    ("or", unexpired.as_str()),
                    ("limit", "1"),
                ],
            )
            .await?;
        Ok(!rows.is_empty())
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
            .map_err(|e| format!("forum.{} network: {}", table, e))?;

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

    /// Capped at 100 ids to keep the URL bounded.
    pub async fn get_spaces_by_ids(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, SpaceRow>, String> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut deduped: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        deduped.sort();
        deduped.dedup();
        deduped.truncate(100);
        let in_filter = format!("in.({})", deduped.join(","));

        let rows: Vec<SpaceRow> = self
            .select("spaces", &[("select", "*"), ("id", in_filter.as_str())])
            .await?;
        Ok(rows.into_iter().map(|s| (s.id.clone(), s)).collect())
    }

    /// `Ok(None)` for a member with no forum activity yet.
    pub async fn get_public_profile(
        &self,
        user_id: &str,
    ) -> Result<Option<ForumPublicProfile>, String> {
        let user_filter = format!("eq.{}", user_id);
        let rows: Vec<ForumPublicProfile> = self
            .select(
                "public_user_profiles",
                &[
                    ("select", "*"),
                    ("user_id", user_filter.as_str()),
                    ("limit", "1"),
                ],
            )
            .await?;
        Ok(rows.into_iter().next())
    }

    pub async fn list_threads_by_author(
        &self,
        author_id: &str,
        limit: i32,
    ) -> Result<Vec<ThreadRow>, String> {
        let author_filter = format!("eq.{}", author_id);
        let limit = limit.clamp(1, 50).to_string();
        self.select(
            "threads",
            &[
                ("select", "*"),
                ("author_id", author_filter.as_str()),
                ("status", "in.(active,locked,archived)"),
                ("order", "created_at.desc"),
                ("limit", limit.as_str()),
            ],
        )
        .await
    }

    pub async fn list_comments_by_author(
        &self,
        author_id: &str,
        limit: i32,
    ) -> Result<Vec<CommentRow>, String> {
        let author_filter = format!("eq.{}", author_id);
        let limit = limit.clamp(1, 50).to_string();
        self.select(
            "comments",
            &[
                (
                    "select",
                    "id,thread_id,parent_comment_id,author_id,body,depth,score,status,created_at",
                ),
                ("author_id", author_filter.as_str()),
                ("status", "eq.active"),
                ("order", "created_at.desc"),
                ("limit", limit.as_str()),
            ],
        )
        .await
    }

    pub async fn is_staff(&self, user_id: &str) -> Result<bool, String> {
        let url = self.client.config().rpc_url("is_staff");
        let headers = self.client.rpc_headers(SCHEMA)?;
        let payload = serde_json::json!({ "p_user_id": user_id });
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("forum.is_staff network: {}", e))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("forum.is_staff {} → {}", status, body));
        }
        let text = response
            .text()
            .await
            .map_err(|e| format!("forum.is_staff read: {}", e))?;
        Ok(text.trim().eq_ignore_ascii_case("true"))
    }
}
