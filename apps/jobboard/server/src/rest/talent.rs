//! Talent: the public directory of taker profiles and a profile by handle. A
//! handle is the member's KBVE username; a profile without one is not listed.

use super::browse::{
    Tags, decode_cursor, encode_cursor, filter, like_pattern, page_size, tags_by_owner,
};
use super::profiles::stored_media;
use crate::error::{ApiError, ApiResult, pg_err};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio_postgres::GenericClient;
use uuid::Uuid;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/talent", get(list_talent))
        .route("/talent/{handle}", get(get_talent))
}

/// Reputation is earned from completed engagements until a ledger of its own
/// exists; the site's rank ladder reads it.
const REPUTATION_PER_ENGAGEMENT: i64 = 100;

const RANKS: [(i64, &str); 6] = [
    (12000, "legend"),
    (5000, "master"),
    (2000, "veteran"),
    (750, "artisan"),
    (250, "adventurer"),
    (0, "recruit"),
];

fn rank_for(reputation: i64) -> &'static str {
    RANKS
        .iter()
        .find(|(min, _)| reputation >= *min)
        .map_or("recruit", |(_, tier)| tier)
}

const TALENT_WITH: &str = "WITH t AS (
    SELECT tp.user_id, pu.username::text AS handle, tp.headline, tp.location,
           tp.years_experience, tp.availability, tp.rate_min, tp.rate_max, tp.currency, tp.bio,
           (SELECT count(*) FROM jobboard.engagements e
             WHERE e.taker_id = tp.user_id AND e.status = 1) * $1::bigint AS reputation,
           (SELECT coalesce(avg(r.rating), 0)::float8 FROM jobboard.reviews r
             WHERE r.reviewee_id = tp.user_id) AS rating_avg,
           (SELECT count(*) FROM jobboard.reviews r WHERE r.reviewee_id = tp.user_id) AS rating_count
    FROM jobboard.talent_profiles tp
    JOIN profile.username pu ON pu.user_id = tp.user_id
)
SELECT user_id, handle, headline, location, years_experience, availability, rate_min,
       rate_max, currency, bio, reputation, rating_avg, rating_count
FROM t";

const TALENT_TAGS: &str =
    "SELECT tt.user_id, x.id, x.vertical_id, x.kind, x.name, x.label, x.status
     FROM jobboard.talent_taxonomy tt
     JOIN jobboard.taxonomy x ON x.id = tt.taxonomy_id
     WHERE tt.user_id = ANY($1)
     ORDER BY x.kind, x.label";

const PORTFOLIO_TAGS: &str =
    "SELECT pt.portfolio_item_id, x.id, x.vertical_id, x.kind, x.name, x.label, x.status
     FROM jobboard.portfolio_tags pt
     JOIN jobboard.taxonomy x ON x.id = pt.taxonomy_id
     WHERE pt.portfolio_item_id = ANY($1)
     ORDER BY x.kind, x.label";

fn talent_json(
    r: &tokio_postgres::Row,
    tags: Tags,
    vertical_slugs: Vec<String>,
    portfolio: Vec<serde_json::Value>,
) -> serde_json::Value {
    let handle: String = r.get(1);
    let reputation: i64 = r.get(10);
    serde_json::json!({
        "user_id": r.get::<_, Uuid>(0).to_string(),
        "handle": handle,
        "display_name": handle,
        "avatar_url": "",
        "headline": r.get::<_, String>(2),
        "location": r.get::<_, String>(3),
        "years_experience": r.get::<_, i32>(4),
        "availability": r.get::<_, i32>(5),
        "rate_min": r.get::<_, i64>(6),
        "rate_max": r.get::<_, i64>(7),
        "currency": r.get::<_, String>(8),
        "bio": r.get::<_, String>(9),
        "vertical_slugs": vertical_slugs,
        "disciplines": tags.disciplines,
        "tools": tags.tools,
        "skills": tags.skills,
        "reputation": reputation,
        "rank": rank_for(reputation),
        "badges": [],
        "rating_avg": r.get::<_, f64>(11),
        "rating_count": r.get::<_, i64>(12),
        "portfolio": portfolio,
    })
}

async fn vertical_slugs(
    conn: &impl GenericClient,
    users: &[Uuid],
) -> Result<HashMap<Uuid, Vec<String>>, ApiError> {
    let rows = conn
        .query(
            "SELECT tv.user_id, v.slug
             FROM jobboard.talent_verticals tv
             JOIN jobboard.verticals v ON v.id = tv.vertical_id
             WHERE tv.user_id = ANY($1)
             ORDER BY v.sort_order, v.slug",
            &[&users],
        )
        .await
        .map_err(pg_err)?;
    let mut out: HashMap<Uuid, Vec<String>> = HashMap::new();
    for r in rows {
        out.entry(r.get(0)).or_default().push(r.get(1));
    }
    Ok(out)
}

async fn portfolio(
    conn: &impl GenericClient,
    user: Uuid,
) -> Result<Vec<serde_json::Value>, ApiError> {
    let rows = conn
        .query(
            "SELECT id, title, description, source, media
             FROM jobboard.portfolio_items
             WHERE user_id = $1
             ORDER BY sort_order, created_at DESC, id DESC",
            &[&user],
        )
        .await
        .map_err(pg_err)?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.get(0)).collect();
    let mut tags = tags_by_owner(conn, PORTFOLIO_TAGS, &ids).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let id: Uuid = r.get(0);
            let t = tags.remove(&id).unwrap_or_default();
            let tags = [t.disciplines, t.tools, t.skills].concat();
            serde_json::json!({
                "id": id.to_string(),
                "title": r.get::<_, String>(1),
                "description": r.get::<_, String>(2),
                "source": r.get::<_, String>(3),
                "media": stored_media(r.get(4)),
                "tags": tags,
            })
        })
        .collect())
}

#[derive(Deserialize, Default)]
struct TalentQuery {
    q: Option<String>,
    discipline: Option<String>,
    tool: Option<String>,
    availability: Option<i32>,
    cursor: Option<String>,
    limit: Option<i64>,
}

const LIST_WHERE: &str = "
     WHERE ($2::text IS NULL OR (handle || ' ' || headline) ILIKE $2)
       AND ($3::text IS NULL OR EXISTS (
            SELECT 1 FROM jobboard.talent_taxonomy tt JOIN jobboard.taxonomy x ON x.id = tt.taxonomy_id
            WHERE tt.user_id = t.user_id AND x.kind = 1 AND x.name = $3))
       AND ($4::text IS NULL OR EXISTS (
            SELECT 1 FROM jobboard.talent_taxonomy tt JOIN jobboard.taxonomy x ON x.id = tt.taxonomy_id
            WHERE tt.user_id = t.user_id AND x.kind = 2 AND x.name = $4))
       AND ($5::int IS NULL OR availability = $5)
       AND ($6::bigint IS NULL OR (reputation, user_id) < ($6, $7::uuid))
     ORDER BY reputation DESC, user_id DESC
     LIMIT $8";

async fn list_talent(
    State(app): State<Arc<AppState>>,
    Query(query): Query<TalentQuery>,
) -> ApiResult<serde_json::Value> {
    if query.availability.is_some_and(|a| !(0..=2).contains(&a)) {
        return Err(ApiError::BadRequest("availability out of range".into()));
    }
    let (after_key, after_id) = decode_cursor(query.cursor.as_deref())?;
    let limit = page_size(query.limit);
    let fetch = limit + 1;
    let q = filter(query.q).map(|q| like_pattern(&q));

    let conn = app.db.read().await?;
    let sql = format!("{TALENT_WITH}{LIST_WHERE}");
    let rows = conn
        .query(
            &sql,
            &[
                &REPUTATION_PER_ENGAGEMENT,
                &q,
                &filter(query.discipline),
                &filter(query.tool),
                &query.availability,
                &after_key,
                &after_id,
                &fetch,
            ],
        )
        .await
        .map_err(pg_err)?;

    let more = rows.len() as i64 > limit;
    let page = &rows[..rows.len().min(limit as usize)];
    let next_cursor = more
        .then(|| page.last())
        .flatten()
        .map(|r| encode_cursor(r.get(10), r.get(0)));

    let ids: Vec<Uuid> = page.iter().map(|r| r.get(0)).collect();
    let mut tags = tags_by_owner(&*conn, TALENT_TAGS, &ids).await?;
    let mut slugs = vertical_slugs(&*conn, &ids).await?;
    let talent: Vec<serde_json::Value> = page
        .iter()
        .map(|r| {
            let id: Uuid = r.get(0);
            talent_json(
                r,
                tags.remove(&id).unwrap_or_default(),
                slugs.remove(&id).unwrap_or_default(),
                Vec::new(),
            )
        })
        .collect();

    Ok(Json(
        serde_json::json!({ "talent": talent, "next_cursor": next_cursor }),
    ))
}

async fn get_talent(
    State(app): State<Arc<AppState>>,
    Path(handle): Path<String>,
) -> ApiResult<serde_json::Value> {
    let conn = app.db.read().await?;
    let sql = format!("{TALENT_WITH} WHERE handle = lower($2)");
    let row = conn
        .query_opt(&sql, &[&REPUTATION_PER_ENGAGEMENT, &handle.trim()])
        .await
        .map_err(pg_err)?
        .ok_or_else(|| ApiError::NotFound(format!("talent {handle}")))?;
    let id: Uuid = row.get(0);
    let mut tags = tags_by_owner(&*conn, TALENT_TAGS, &[id]).await?;
    let mut slugs = vertical_slugs(&*conn, &[id]).await?;
    let items = portfolio(&*conn, id).await?;
    Ok(Json(talent_json(
        &row,
        tags.remove(&id).unwrap_or_default(),
        slugs.remove(&id).unwrap_or_default(),
        items,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_follows_the_sites_ladder() {
        assert_eq!(rank_for(0), "recruit");
        assert_eq!(rank_for(249), "recruit");
        assert_eq!(rank_for(250), "adventurer");
        assert_eq!(rank_for(750), "artisan");
        assert_eq!(rank_for(1999), "artisan");
        assert_eq!(rank_for(2000), "veteran");
        assert_eq!(rank_for(5000), "master");
        assert_eq!(rank_for(12000), "legend");
        assert_eq!(rank_for(1_000_000), "legend");
    }
}
