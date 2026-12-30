//! Self-service profiles & portfolio (Phase 2).
//!
//! Capability is profile existence: the talent/client rows are materialized at
//! membership approval, so an update against a missing row means the caller
//! lacks that capability (403). Every route is scoped to the signed-in user —
//! there are no admin paths here.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult, pg_err};
use crate::media_url::{is_https, is_youtube};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/me/profile", get(get_my_profile))
        .route("/me/talent", put(update_talent))
        .route("/me/client", put(update_client))
        .route(
            "/me/portfolio",
            get(list_portfolio).post(create_portfolio_item),
        )
        .route(
            "/me/portfolio/{id}",
            put(update_portfolio_item).delete(delete_portfolio_item),
        )
}

fn default_currency() -> String {
    "USD".to_string()
}

fn links_array(v: serde_json::Value) -> serde_json::Value {
    if v.is_array() {
        v
    } else {
        serde_json::json!([])
    }
}

// ─────────────────────────── read own profile ───────────────────────────

async fn get_my_profile(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
) -> ApiResult<serde_json::Value> {
    let conn = app.db.read().await?;

    let talent = conn
        .query_opt(
            "SELECT headline, bio, years_experience, availability, rate_min, rate_max,
                    currency, location, links, updated_at::text
             FROM jobboard.talent_profiles WHERE user_id = $1",
            &[&user.user_id],
        )
        .await
        .map_err(pg_err)?
        .map(|r| {
            serde_json::json!({
                "headline": r.get::<_, String>(0),
                "bio": r.get::<_, String>(1),
                "years_experience": r.get::<_, i32>(2),
                "availability": r.get::<_, i32>(3),
                "rate_min": r.get::<_, i64>(4),
                "rate_max": r.get::<_, i64>(5),
                "currency": r.get::<_, String>(6),
                "location": r.get::<_, String>(7),
                "links": r.get::<_, serde_json::Value>(8),
                "updated_at": r.get::<_, String>(9),
            })
        });

    let client = conn
        .query_opt(
            "SELECT org_name, company_size, website, about, updated_at::text
             FROM jobboard.client_profiles WHERE user_id = $1",
            &[&user.user_id],
        )
        .await
        .map_err(pg_err)?
        .map(|r| {
            serde_json::json!({
                "org_name": r.get::<_, String>(0),
                "company_size": r.get::<_, i32>(1),
                "website": r.get::<_, String>(2),
                "about": r.get::<_, String>(3),
                "updated_at": r.get::<_, String>(4),
            })
        });

    Ok(Json(
        serde_json::json!({ "talent": talent, "client": client }),
    ))
}

// ─────────────────────────── update talent profile ───────────────────────────

#[derive(Deserialize)]
struct TalentUpdate {
    #[serde(default)]
    headline: String,
    #[serde(default)]
    bio: String,
    #[serde(default)]
    years_experience: i32,
    #[serde(default)]
    availability: i32,
    #[serde(default)]
    rate_min: i64,
    #[serde(default)]
    rate_max: i64,
    #[serde(default = "default_currency")]
    currency: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    links: serde_json::Value,
}

async fn update_talent(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Json(body): Json<TalentUpdate>,
) -> ApiResult<serde_json::Value> {
    if body.headline.len() > 200 {
        return Err(ApiError::BadRequest("headline too long".into()));
    }
    if body.bio.len() > 5000 {
        return Err(ApiError::BadRequest("bio too long".into()));
    }
    if !(0..=100).contains(&body.years_experience) {
        return Err(ApiError::BadRequest("years_experience out of range".into()));
    }
    if !(0..=2).contains(&body.availability) {
        return Err(ApiError::BadRequest("availability out of range".into()));
    }
    if body.rate_min < 0 || body.rate_max < 0 || body.rate_min > body.rate_max {
        return Err(ApiError::BadRequest("invalid rate range".into()));
    }
    let links = links_array(body.links);

    let conn = app.db.write().await?;
    let n = conn
        .execute(
            "UPDATE jobboard.talent_profiles
             SET headline = $2, bio = $3, years_experience = $4, availability = $5,
                 rate_min = $6, rate_max = $7, currency = $8, location = $9, links = $10
             WHERE user_id = $1",
            &[
                &user.user_id,
                &body.headline,
                &body.bio,
                &body.years_experience,
                &body.availability,
                &body.rate_min,
                &body.rate_max,
                &body.currency,
                &body.location,
                &links,
            ],
        )
        .await
        .map_err(pg_err)?;
    if n == 0 {
        return Err(ApiError::Forbidden(
            "no talent profile — taker capability required".into(),
        ));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

// ─────────────────────────── update client profile ───────────────────────────

#[derive(Deserialize)]
struct ClientUpdate {
    #[serde(default)]
    org_name: String,
    #[serde(default)]
    company_size: i32,
    #[serde(default)]
    website: String,
    #[serde(default)]
    about: String,
}

async fn update_client(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Json(body): Json<ClientUpdate>,
) -> ApiResult<serde_json::Value> {
    if body.org_name.len() > 200 {
        return Err(ApiError::BadRequest("org_name too long".into()));
    }
    if body.company_size < 0 {
        return Err(ApiError::BadRequest("company_size out of range".into()));
    }
    if body.website.len() > 500 {
        return Err(ApiError::BadRequest("website too long".into()));
    }
    if body.about.len() > 2000 {
        return Err(ApiError::BadRequest("about too long".into()));
    }

    let conn = app.db.write().await?;
    let n = conn
        .execute(
            "UPDATE jobboard.client_profiles
             SET org_name = $2, company_size = $3, website = $4, about = $5
             WHERE user_id = $1",
            &[
                &user.user_id,
                &body.org_name,
                &body.company_size,
                &body.website,
                &body.about,
            ],
        )
        .await
        .map_err(pg_err)?;
    if n == 0 {
        return Err(ApiError::Forbidden(
            "no client profile — poster capability required".into(),
        ));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

// ─────────────────────────── portfolio CRUD ───────────────────────────

const MAX_MEDIA: usize = 20;
const MAX_MEDIA_TEXT: usize = 2048;

/// A portfolio media item, as `Media` in web/src/api/types.ts.
#[derive(Deserialize, Serialize)]
pub(crate) struct Media {
    kind: MediaKind,
    url: String,
    #[serde(default)]
    caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    poster_url: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum MediaKind {
    Image,
    Video,
    Youtube,
    Itch,
    Audio,
}

impl Media {
    fn fits(&self) -> bool {
        !self.url.is_empty()
            && self.url.len() <= MAX_MEDIA_TEXT
            && self.caption.len() <= MAX_MEDIA_TEXT
            && self
                .poster_url
                .as_ref()
                .is_none_or(|p| p.len() <= MAX_MEDIA_TEXT)
    }

    /// Whether the page would show this address; an itch link that is no embed is shown as a link.
    fn url_allowed(&self) -> bool {
        match self.kind {
            MediaKind::Youtube => is_youtube(&self.url),
            MediaKind::Image | MediaKind::Video | MediaKind::Itch | MediaKind::Audio => {
                is_https(&self.url)
            }
        }
    }

    fn poster_allowed(&self) -> bool {
        self.poster_url
            .as_deref()
            .is_none_or(|p| p.is_empty() || is_https(p))
    }

    fn without_refused_poster(mut self) -> Self {
        if !self.poster_allowed() {
            self.poster_url = None;
        }
        self
    }
}

fn checked_media(media: serde_json::Value) -> Result<serde_json::Value, ApiError> {
    if media.is_null() {
        return Ok(serde_json::json!([]));
    }
    let items: Vec<Media> =
        serde_json::from_value(media).map_err(|e| ApiError::BadRequest(format!("media: {e}")))?;
    if items.len() > MAX_MEDIA {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_MEDIA} media items"
        )));
    }
    if !items.iter().all(Media::fits) {
        return Err(ApiError::BadRequest(format!(
            "media url is required and text is at most {MAX_MEDIA_TEXT} chars"
        )));
    }
    if !items.iter().all(|m| m.url_allowed() && m.poster_allowed()) {
        return Err(ApiError::BadRequest(
            "media addresses must be plain https links, or a YouTube video for youtube".into(),
        ));
    }
    Ok(serde_json::json!(items))
}

/// Stored media as the client may render it: anything `checked_media` would refuse is dropped.
pub(crate) fn stored_media(media: serde_json::Value) -> serde_json::Value {
    let items: Vec<Media> = match media {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|m| serde_json::from_value::<Media>(m).ok())
            .filter(|m| m.fits() && m.url_allowed())
            .map(Media::without_refused_poster)
            .take(MAX_MEDIA)
            .collect(),
        _ => Vec::new(),
    };
    serde_json::json!(items)
}

async fn list_portfolio(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
) -> ApiResult<serde_json::Value> {
    let conn = app.db.read().await?;
    let rows = conn
        .query(
            "SELECT id, vertical_id, title, description, source, media, sort_order, created_at::text
             FROM jobboard.portfolio_items
             WHERE user_id = $1
             ORDER BY sort_order, created_at DESC, id DESC",
            &[&user.user_id],
        )
        .await
        .map_err(pg_err)?;

    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": r.get::<_, Uuid>(0).to_string(),
                "vertical_id": r.get::<_, i64>(1),
                "title": r.get::<_, String>(2),
                "description": r.get::<_, String>(3),
                "source": r.get::<_, String>(4),
                "media": stored_media(r.get(5)),
                "sort_order": r.get::<_, i32>(6),
                "created_at": r.get::<_, String>(7),
            })
        })
        .collect();

    Ok(Json(serde_json::json!({ "portfolio": items })))
}

#[derive(Deserialize)]
struct PortfolioCreate {
    vertical_id: i64,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    media: serde_json::Value,
    #[serde(default)]
    sort_order: i32,
}

async fn create_portfolio_item(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Json(body): Json<PortfolioCreate>,
) -> ApiResult<serde_json::Value> {
    let title = body.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(ApiError::BadRequest("title must be 1..200 chars".into()));
    }
    if body.description.len() > 5000 {
        return Err(ApiError::BadRequest("description too long".into()));
    }
    let media = checked_media(body.media)?;

    let conn = app.db.write().await?;
    // Portfolio is a talent capability — the FK is to auth.users, so gate on the
    // talent profile existing rather than letting any signed-in user post.
    let has_talent = conn
        .query_opt(
            "SELECT 1 FROM jobboard.talent_profiles WHERE user_id = $1",
            &[&user.user_id],
        )
        .await
        .map_err(pg_err)?
        .is_some();
    if !has_talent {
        return Err(ApiError::Forbidden(
            "no talent profile — taker capability required".into(),
        ));
    }

    let row = conn
        .query_one(
            "INSERT INTO jobboard.portfolio_items
                 (user_id, vertical_id, title, description, source, media, sort_order)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING id, created_at::text",
            &[
                &user.user_id,
                &body.vertical_id,
                &title,
                &body.description,
                &body.source,
                &media,
                &body.sort_order,
            ],
        )
        .await
        .map_err(pg_err)?;

    Ok(Json(serde_json::json!({
        "id": row.get::<_, Uuid>(0).to_string(),
        "created_at": row.get::<_, String>(1),
    })))
}

#[derive(Deserialize)]
struct PortfolioUpdate {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    media: serde_json::Value,
    #[serde(default)]
    sort_order: i32,
}

async fn update_portfolio_item(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<PortfolioUpdate>,
) -> ApiResult<serde_json::Value> {
    let title = body.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(ApiError::BadRequest("title must be 1..200 chars".into()));
    }
    if body.description.len() > 5000 {
        return Err(ApiError::BadRequest("description too long".into()));
    }
    let media = checked_media(body.media)?;

    // vertical_id is intentionally immutable — portfolio_tags composite-FK it,
    // so changing it would orphan the tags.
    let conn = app.db.write().await?;
    let n = conn
        .execute(
            "UPDATE jobboard.portfolio_items
             SET title = $3, description = $4, source = $5, media = $6, sort_order = $7
             WHERE id = $1 AND user_id = $2",
            &[
                &id,
                &user.user_id,
                &title,
                &body.description,
                &body.source,
                &media,
                &body.sort_order,
            ],
        )
        .await
        .map_err(pg_err)?;
    if n == 0 {
        return Err(ApiError::NotFound(format!("portfolio item {id}")));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

async fn delete_portfolio_item(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<serde_json::Value> {
    let conn = app.db.write().await?;
    let n = conn
        .execute(
            "DELETE FROM jobboard.portfolio_items WHERE id = $1 AND user_id = $2",
            &[&id, &user.user_id],
        )
        .await
        .map_err(pg_err)?;
    if n == 0 {
        return Err(ApiError::NotFound(format!("portfolio item {id}")));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `links` is a jsonb column, so the row can hold whatever an older write
    /// put there -- null included. The SPA iterates it, so anything that is not
    /// an array leaves the client mapping over a non-array.
    #[test]
    fn links_array_passes_arrays_through_and_replaces_everything_else() {
        let links = json!([{"label": "site", "url": "https://kbve.com"}]);
        assert_eq!(links_array(links.clone()), links);
        assert_eq!(links_array(json!([])), json!([]));

        for not_an_array in [
            json!(null),
            json!({}),
            json!({"label": "site"}),
            json!("https://kbve.com"),
            json!(7),
            json!(false),
        ] {
            assert_eq!(links_array(not_an_array), json!([]));
        }
    }

    #[test]
    fn media_is_checked_item_by_item_on_write() {
        let good = json!([{"kind": "image", "url": "https://x/y.png", "caption": "a"}]);
        assert_eq!(checked_media(good.clone()).unwrap(), good);
        assert_eq!(checked_media(json!(null)).unwrap(), json!([]));
        assert_eq!(
            checked_media(json!([{"kind": "video", "url": "https://x/v.mp4"}])).unwrap(),
            json!([{"kind": "video", "url": "https://x/v.mp4", "caption": ""}])
        );
        for bad in [
            json!({}),
            json!("https://x/y.png"),
            json!([7]),
            json!([{"kind": "image", "url": "https://x/y.png", "caption": {"text": "a"}}]),
            json!([{"kind": "gif", "url": "https://x/y.gif"}]),
            json!([{"kind": "image"}]),
            json!([{"kind": "image", "url": ""}]),
            json!([{"kind": "image", "url": "https://x/y.png", "poster_url": 3}]),
            json!([{"kind": "image", "url": format!("https://x/{}", "u".repeat(MAX_MEDIA_TEXT))}]),
            json!(vec![
                json!({"kind": "image", "url": "https://x/y.png"});
                MAX_MEDIA + 1
            ]),
        ] {
            assert!(
                matches!(checked_media(bad.clone()), Err(ApiError::BadRequest(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn saved_addresses_are_the_ones_the_page_shows() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../../media-addresses.json")).unwrap();
        let saves = |item: serde_json::Value| checked_media(json!([item])).is_ok();
        for (kind, rule) in [
            ("image", "asset"),
            ("video", "asset"),
            ("audio", "asset"),
            ("youtube", "youtube"),
            ("itch", "itch"),
        ] {
            for (list, want) in [("accept", true), ("refuse", false)] {
                for url in cases[rule][list].as_array().unwrap() {
                    let item = json!({"kind": kind, "url": url});
                    assert_eq!(saves(item.clone()), want, "{item}");
                    assert_eq!(stored_media(json!([item])) != json!([]), want, "{item}");
                }
            }
        }
        let with_poster = |p: &serde_json::Value| json!({"kind": "image", "url": "https://x/y.png", "poster_url": p});
        for p in cases["asset"]["accept"].as_array().unwrap() {
            assert!(saves(with_poster(p)), "{p}");
        }
        for p in cases["asset"]["refuse"].as_array().unwrap() {
            assert_eq!(saves(with_poster(p)), p == "", "{p}");
        }
    }

    #[test]
    fn a_stored_poster_the_page_refuses_is_dropped_and_its_item_kept() {
        let stored = json!([{"kind": "image", "url": "https://x/y.png", "caption": "",
                             "poster_url": "http://x/p.png"}]);
        assert_eq!(
            stored_media(stored),
            json!([{"kind": "image", "url": "https://x/y.png", "caption": ""}])
        );
    }

    #[test]
    fn stored_media_that_is_not_media_never_reaches_the_client() {
        let good = json!({"kind": "itch", "url": "https://x.itch.io", "caption": "",
                          "poster_url": "https://x/p.png"});
        let stored = json!([
            good,
            {"kind": "image", "url": "https://x/y.png", "caption": {"text": "a"}},
            {"kind": "gif", "url": "https://x/y.gif"},
            "https://x/y.png",
            null,
        ]);
        assert_eq!(stored_media(stored), json!([good]));
        assert_eq!(stored_media(json!({"kind": "image"})), json!([]));
        assert_eq!(stored_media(json!(null)), json!([]));
    }

    #[test]
    fn a_rate_with_no_currency_is_quoted_in_usd() {
        assert_eq!(default_currency(), "USD");
    }
}
