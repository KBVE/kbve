//! Gigs: public browse and detail, poster-owned post/edit/publish/close, staff
//! takedown. Posting needs the poster capability: a client profile row.

use super::browse::{
    Tags, decode_cursor, encode_cursor, filter, iso, page_size, tags_by_owner, viewer,
};
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult, pg_err};
use crate::membership::require_admin;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio_postgres::GenericClient;
use uuid::Uuid;

const DRAFT: i32 = 0;
const PENDING_REVIEW: i32 = 1;
pub(super) const OPEN: i32 = 2;
pub(super) const FILLED: i32 = 4;
const CLOSED: i32 = 8;
const AUDIT_KIND_GIG: i32 = 2;
const MAX_TAGS: usize = 30;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/gigs", get(list_gigs).post(create_gig))
        .route("/me/gigs", get(my_gigs))
        .route("/gigs/{id}", get(get_gig).put(update_gig))
        .route("/gigs/{id}/publish", post(publish_gig))
        .route("/gigs/{id}/close", post(close_gig))
        .route("/admin/gigs/{id}/takedown", post(takedown_gig))
}

const GIG_SELECT: &str = concat!(
    "SELECT g.id, g.vertical_id, v.slug, g.title::text, g.summary::text, g.description,
            g.budget_type, g.budget_min, g.budget_max, g.currency, ",
    iso!("g.deadline"),
    ", g.location_pref, g.status, ",
    iso!("g.published_at"),
    ", ",
    iso!("g.created_at"),
    ", g.poster_id, pu.username::text, cp.org_name,
            (SELECT count(*) FROM jobboard.applications a
              WHERE a.gig_id = g.id AND a.status <> 4),
            coalesce((extract(epoch FROM g.published_at) * 1000000)::bigint, 0),
            (extract(epoch FROM g.created_at) * 1000000)::bigint
     FROM jobboard.gigs g
     JOIN jobboard.verticals v ON v.id = g.vertical_id
     LEFT JOIN profile.username pu ON pu.user_id = g.poster_id
     LEFT JOIN jobboard.client_profiles cp ON cp.user_id = g.poster_id"
);

const GIG_TAGS: &str = "SELECT gt.gig_id, t.id, t.vertical_id, t.kind, t.name, t.label, t.status
     FROM jobboard.gig_taxonomy gt
     JOIN jobboard.taxonomy t ON t.id = gt.taxonomy_id
     WHERE gt.gig_id = ANY($1)
     ORDER BY t.kind, t.label";

fn gig_json(r: &tokio_postgres::Row, tags: Tags) -> serde_json::Value {
    let poster = r.get::<_, Option<Uuid>>(15).map(|_| {
        let handle = r.get::<_, Option<String>>(16).unwrap_or_default();
        serde_json::json!({
            "handle": handle,
            "display_name": handle,
            "org_name": r.get::<_, Option<String>>(17).unwrap_or_default(),
            "avatar_url": "",
        })
    });
    serde_json::json!({
        "id": r.get::<_, Uuid>(0).to_string(),
        "vertical_id": r.get::<_, i64>(1),
        "vertical_slug": r.get::<_, String>(2),
        "title": r.get::<_, String>(3),
        "summary": r.get::<_, String>(4),
        "description": r.get::<_, String>(5),
        "budget_type": r.get::<_, i32>(6),
        "budget_min": r.get::<_, i64>(7),
        "budget_max": r.get::<_, i64>(8),
        "currency": r.get::<_, String>(9),
        "deadline": r.get::<_, Option<String>>(10),
        "location_pref": r.get::<_, i32>(11),
        "status": r.get::<_, i32>(12),
        "published_at": r.get::<_, Option<String>>(13),
        "created_at": r.get::<_, String>(14),
        "poster": poster,
        "disciplines": tags.disciplines,
        "tools": tags.tools,
        "skills": tags.skills,
        "applicant_count": r.get::<_, i64>(18),
    })
}

/// One snapshot for a gig and its tags, so a concurrent edit cannot split them.
async fn snapshot(
    conn: &mut tokio_postgres::Client,
) -> Result<tokio_postgres::Transaction<'_>, ApiError> {
    conn.build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await
        .map_err(pg_err)
}

async fn load_gig(
    conn: &impl GenericClient,
    id: Uuid,
) -> Result<Option<(i32, Option<Uuid>, serde_json::Value)>, ApiError> {
    let sql = format!("{GIG_SELECT} WHERE g.id = $1");
    let Some(row) = conn.query_opt(&sql, &[&id]).await.map_err(pg_err)? else {
        return Ok(None);
    };
    let mut tags = tags_by_owner(conn, GIG_TAGS, &[id]).await?;
    let status: i32 = row.get(12);
    let poster: Option<Uuid> = row.get(15);
    Ok(Some((
        status,
        poster,
        gig_json(&row, tags.remove(&id).unwrap_or_default()),
    )))
}

pub(super) fn publicly_visible(status: i32) -> bool {
    matches!(status, 2 | 4 | 8 | 16)
}

fn can_edit(status: i32) -> bool {
    matches!(status, DRAFT | OPEN)
}

fn can_publish(status: i32) -> bool {
    status == DRAFT
}

/// A draft is never closed: a closed gig is public, and a draft never was.
fn can_close(status: i32) -> bool {
    status == OPEN
}

fn require_owner(poster: Option<Uuid>, user: Uuid) -> Result<(), ApiError> {
    if poster == Some(user) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "only the poster may change this gig".into(),
        ))
    }
}

// ─────────────────────────── browse ───────────────────────────

#[derive(Deserialize, Default)]
struct GigQuery {
    q: Option<String>,
    discipline: Option<String>,
    tool: Option<String>,
    skill: Option<String>,
    location_pref: Option<i32>,
    budget_min: Option<i64>,
    cursor: Option<String>,
    limit: Option<i64>,
}

const LIST_WHERE: &str = "
     WHERE g.status = 2 AND v.status > 0
       AND ($1::text IS NULL OR g.search_vector @@ websearch_to_tsquery('english', $1))
       AND ($2::text IS NULL OR EXISTS (
            SELECT 1 FROM jobboard.gig_taxonomy gt JOIN jobboard.taxonomy t ON t.id = gt.taxonomy_id
            WHERE gt.gig_id = g.id AND t.kind = 1 AND t.name = $2))
       AND ($3::text IS NULL OR EXISTS (
            SELECT 1 FROM jobboard.gig_taxonomy gt JOIN jobboard.taxonomy t ON t.id = gt.taxonomy_id
            WHERE gt.gig_id = g.id AND t.kind = 2 AND t.name = $3))
       AND ($4::text IS NULL OR EXISTS (
            SELECT 1 FROM jobboard.gig_taxonomy gt JOIN jobboard.taxonomy t ON t.id = gt.taxonomy_id
            WHERE gt.gig_id = g.id AND t.kind = 3 AND t.name = $4))
       AND ($5::int IS NULL OR g.location_pref = $5)
       AND ($6::bigint IS NULL OR g.budget_max >= $6)
       AND ($7::bigint IS NULL
            OR ((extract(epoch FROM g.published_at) * 1000000)::bigint, g.id) < ($7, $8::uuid))
     ORDER BY g.published_at DESC, g.id DESC
     LIMIT $9";

async fn list_gigs(
    State(app): State<Arc<AppState>>,
    Query(query): Query<GigQuery>,
) -> ApiResult<serde_json::Value> {
    if query.location_pref.is_some_and(|l| !(0..=2).contains(&l)) {
        return Err(ApiError::BadRequest("location_pref out of range".into()));
    }
    if query.budget_min.is_some_and(|b| b < 0) {
        return Err(ApiError::BadRequest("budget_min out of range".into()));
    }
    let (after_key, after_id) = decode_cursor(query.cursor.as_deref())?;
    let limit = page_size(query.limit);
    let fetch = limit + 1;

    let mut conn = app.db.read().await?;
    let tx = snapshot(&mut conn).await?;
    let sql = format!("{GIG_SELECT}{LIST_WHERE}");
    let rows = tx
        .query(
            &sql,
            &[
                &filter(query.q),
                &filter(query.discipline),
                &filter(query.tool),
                &filter(query.skill),
                &query.location_pref,
                &query.budget_min,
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
        .map(|r| encode_cursor(r.get(19), r.get(0)));

    let ids: Vec<Uuid> = page.iter().map(|r| r.get(0)).collect();
    let mut tags = tags_by_owner(&tx, GIG_TAGS, &ids).await?;
    let gigs: Vec<serde_json::Value> = page
        .iter()
        .map(|r| {
            let id: Uuid = r.get(0);
            gig_json(r, tags.remove(&id).unwrap_or_default())
        })
        .collect();

    Ok(Json(
        serde_json::json!({ "gigs": gigs, "next_cursor": next_cursor }),
    ))
}

#[derive(Deserialize, Default)]
struct MyGigsQuery {
    cursor: Option<String>,
    limit: Option<i64>,
}

/// The caller's own gigs in every state, newest first.
async fn my_gigs(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Query(query): Query<MyGigsQuery>,
) -> ApiResult<serde_json::Value> {
    let (after_key, after_id) = decode_cursor(query.cursor.as_deref())?;
    let limit = page_size(query.limit);
    // The primary: the site reads this right after it accepts.
    let mut conn = app.db.write().await?;
    let tx = snapshot(&mut conn).await?;
    let sql = format!(
        "{GIG_SELECT}
         WHERE g.poster_id = $1
           AND ($2::bigint IS NULL
                OR ((extract(epoch FROM g.created_at) * 1000000)::bigint, g.id) < ($2, $3::uuid))
         ORDER BY g.created_at DESC, g.id DESC
         LIMIT $4"
    );
    let rows = tx
        .query(&sql, &[&user.user_id, &after_key, &after_id, &(limit + 1)])
        .await
        .map_err(pg_err)?;
    let page = &rows[..rows.len().min(limit as usize)];
    let next_cursor = (rows.len() > page.len())
        .then(|| page.last())
        .flatten()
        .map(|r| encode_cursor(r.get(20), r.get(0)));
    let ids: Vec<Uuid> = page.iter().map(|r| r.get(0)).collect();
    let mut tags = tags_by_owner(&tx, GIG_TAGS, &ids).await?;
    let gigs: Vec<serde_json::Value> = page
        .iter()
        .map(|r| {
            let id: Uuid = r.get(0);
            gig_json(r, tags.remove(&id).unwrap_or_default())
        })
        .collect();
    Ok(Json(
        serde_json::json!({ "gigs": gigs, "next_cursor": next_cursor }),
    ))
}

/// A draft or a held gig is shown only to its poster and to staff; to anyone
/// else it does not exist.
async fn get_gig(
    State(app): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<serde_json::Value> {
    let not_found = || ApiError::NotFound(format!("gig {id}"));
    let loaded = {
        let mut conn = app.db.read().await?;
        let tx = snapshot(&mut conn).await?;
        load_gig(&tx, id).await?
    };
    let (status, poster, gig) = loaded.ok_or_else(not_found)?;
    if !publicly_visible(status) {
        let user = viewer(&app, &headers).await.ok_or_else(not_found)?;
        if poster != Some(user.user_id) && require_admin(&app, user.user_id).await.is_err() {
            return Err(not_found());
        }
    }
    Ok(Json(gig))
}

// ─────────────────────────── post & edit ───────────────────────────

#[derive(Deserialize)]
struct GigInput {
    #[serde(default)]
    title: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    budget_type: i32,
    #[serde(default)]
    budget_min: i64,
    #[serde(default)]
    budget_max: i64,
    #[serde(default = "default_currency")]
    currency: String,
    #[serde(default)]
    location_pref: i32,
    #[serde(default)]
    deadline: Option<String>,
    #[serde(default)]
    tag_ids: Vec<i64>,
    #[serde(default)]
    vertical_id: Option<i64>,
    /// Post without publishing. The site's post form publishes at once.
    #[serde(default)]
    draft: bool,
}

fn default_currency() -> String {
    "USD".to_string()
}

struct Valid {
    title: String,
    deadline: Option<String>,
    tag_ids: Vec<i64>,
}

fn validate(body: &GigInput) -> Result<Valid, ApiError> {
    let title = body.title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(ApiError::BadRequest("title must be 1..120 chars".into()));
    }
    if body.summary.chars().count() > 200 {
        return Err(ApiError::BadRequest("summary too long".into()));
    }
    if body.description.chars().count() > 20000 {
        return Err(ApiError::BadRequest("description too long".into()));
    }
    if !(0..=3).contains(&body.budget_type) {
        return Err(ApiError::BadRequest("budget_type out of range".into()));
    }
    if body.budget_min < 0 || body.budget_max < 0 || body.budget_min > body.budget_max {
        return Err(ApiError::BadRequest("invalid budget range".into()));
    }
    if body.currency.len() != 3 || !body.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(ApiError::BadRequest(
            "currency must be an ISO-4217 code".into(),
        ));
    }
    if !(0..=2).contains(&body.location_pref) {
        return Err(ApiError::BadRequest("location_pref out of range".into()));
    }
    let tag_ids: Vec<i64> = body
        .tag_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if tag_ids.len() > MAX_TAGS {
        return Err(ApiError::BadRequest(format!("at most {MAX_TAGS} tags")));
    }
    let deadline = body
        .deadline
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_string);
    // Postgres reads "infinity" as a timestamp, which the API would show as null.
    if deadline
        .as_deref()
        .is_some_and(|d| !d.bytes().any(|b| b.is_ascii_digit()))
    {
        return Err(ApiError::BadRequest("deadline must be a date".into()));
    }
    Ok(Valid {
        title: title.to_string(),
        deadline,
        tag_ids,
    })
}

/// The gig's vertical: named, carried by its tags, or kept from before. Every
/// tag must be active and in that one vertical, or the tag rows would not hold.
async fn resolve_vertical(
    conn: &impl GenericClient,
    named: Option<i64>,
    current: Option<i64>,
    tag_ids: &[i64],
) -> Result<i64, ApiError> {
    let rows = if tag_ids.is_empty() {
        Vec::new()
    } else {
        conn.query(
            "SELECT DISTINCT vertical_id FROM jobboard.taxonomy WHERE id = ANY($1) AND status > 0",
            &[&tag_ids],
        )
        .await
        .map_err(pg_err)?
    };
    let found: i64 = if tag_ids.is_empty() {
        0
    } else {
        conn.query_one(
            "SELECT count(*) FROM jobboard.taxonomy WHERE id = ANY($1) AND status > 0",
            &[&tag_ids],
        )
        .await
        .map_err(pg_err)?
        .get(0)
    };
    if found != tag_ids.len() as i64 {
        return Err(ApiError::Unprocessable(
            "a selected tag does not exist".into(),
        ));
    }
    let tag_vertical = match rows.as_slice() {
        [] => None,
        [one] => Some(one.get::<_, i64>(0)),
        _ => {
            return Err(ApiError::BadRequest(
                "tags span more than one vertical".into(),
            ));
        }
    };
    let vertical = match (named, tag_vertical) {
        (Some(n), Some(t)) if n != t => {
            return Err(ApiError::BadRequest(
                "tags are not in the gig's vertical".into(),
            ));
        }
        (Some(n), _) => n,
        (None, Some(t)) => t,
        (None, None) => {
            current.ok_or_else(|| ApiError::BadRequest("vertical_id required".into()))?
        }
    };
    if Some(vertical) != current {
        let active = conn
            .query_opt(
                "SELECT 1 FROM jobboard.verticals WHERE id = $1 AND status > 0",
                &[&vertical],
            )
            .await
            .map_err(pg_err)?;
        if active.is_none() {
            return Err(ApiError::Unprocessable(
                "the vertical does not exist".into(),
            ));
        }
    }
    Ok(vertical)
}

/// The vertical of an untagged post, which the site's form sends without one:
/// the poster's own first, else the first open one.
async fn default_vertical(conn: &impl GenericClient, poster: Uuid) -> Result<i64, ApiError> {
    conn.query_opt(
        "SELECT v.id FROM jobboard.verticals v
         LEFT JOIN jobboard.client_verticals cv ON cv.vertical_id = v.id AND cv.user_id = $1
         WHERE v.status > 0
         ORDER BY cv.user_id IS NULL, v.sort_order, v.id
         LIMIT 1",
        &[&poster],
    )
    .await
    .map_err(pg_err)?
    .map(|r| r.get(0))
    .ok_or_else(|| ApiError::Unprocessable("no vertical is open".into()))
}

async fn write_tags(
    conn: &impl GenericClient,
    gig: Uuid,
    vertical: i64,
    tag_ids: &[i64],
) -> Result<(), ApiError> {
    if !tag_ids.is_empty() {
        conn.execute(
            "INSERT INTO jobboard.gig_taxonomy (gig_id, vertical_id, taxonomy_id)
             SELECT $1, $2, unnest($3::bigint[])",
            &[&gig, &vertical, &tag_ids],
        )
        .await
        .map_err(pg_err)?;
    }
    Ok(())
}

async fn create_gig(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Json(body): Json<GigInput>,
) -> ApiResult<serde_json::Value> {
    let v = validate(&body)?;
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;

    let poster = tx
        .query_opt(
            "SELECT 1 FROM jobboard.client_profiles WHERE user_id = $1",
            &[&user.user_id],
        )
        .await
        .map_err(pg_err)?;
    if poster.is_none() {
        return Err(ApiError::Forbidden(
            "no client profile — poster capability required".into(),
        ));
    }

    let named = match body.vertical_id {
        None if v.tag_ids.is_empty() => Some(default_vertical(&tx, user.user_id).await?),
        named => named,
    };
    let vertical = resolve_vertical(&tx, named, None, &v.tag_ids).await?;
    let status = if body.draft { DRAFT } else { OPEN };
    let id: Uuid = tx
        .query_one(
            "INSERT INTO jobboard.gigs
                 (poster_id, vertical_id, title, summary, description, budget_type,
                  budget_min, budget_max, currency, deadline, location_pref, status, published_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::text::timestamptz, $11, $12,
                     CASE WHEN $12 = 0 THEN NULL ELSE now() END)
             RETURNING id",
            &[
                &user.user_id,
                &vertical,
                &v.title,
                &body.summary,
                &body.description,
                &body.budget_type,
                &body.budget_min,
                &body.budget_max,
                &body.currency,
                &v.deadline,
                &body.location_pref,
                &status,
            ],
        )
        .await
        .map_err(pg_err)?
        .get(0);
    write_tags(&tx, id, vertical, &v.tag_ids).await?;
    let (_, _, gig) = load_gig(&tx, id)
        .await?
        .ok_or_else(|| ApiError::Internal("posted gig vanished".into()))?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(gig))
}

async fn lock_owned(
    conn: &impl GenericClient,
    id: Uuid,
    user: Uuid,
) -> Result<(i32, i64), ApiError> {
    let row = conn
        .query_opt(
            "SELECT poster_id, status, vertical_id FROM jobboard.gigs WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(|| ApiError::NotFound(format!("gig {id}")))?;
    require_owner(row.get(0), user)?;
    Ok((row.get(1), row.get(2)))
}

async fn update_gig(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<GigInput>,
) -> ApiResult<serde_json::Value> {
    let v = validate(&body)?;
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let (status, current) = lock_owned(&tx, id, user.user_id).await?;
    if !can_edit(status) {
        return Err(ApiError::Conflict(
            "this gig can no longer be edited".into(),
        ));
    }
    let vertical = resolve_vertical(&tx, body.vertical_id, Some(current), &v.tag_ids).await?;

    // The tag rows reference (gig, vertical), so they go before the vertical can change.
    tx.execute(
        "DELETE FROM jobboard.gig_taxonomy WHERE gig_id = $1",
        &[&id],
    )
    .await
    .map_err(pg_err)?;
    tx.execute(
        "UPDATE jobboard.gigs
         SET vertical_id = $2, title = $3, summary = $4, description = $5, budget_type = $6,
             budget_min = $7, budget_max = $8, currency = $9, deadline = $10::text::timestamptz,
             location_pref = $11
         WHERE id = $1",
        &[
            &id,
            &vertical,
            &v.title,
            &body.summary,
            &body.description,
            &body.budget_type,
            &body.budget_min,
            &body.budget_max,
            &body.currency,
            &v.deadline,
            &body.location_pref,
        ],
    )
    .await
    .map_err(pg_err)?;
    write_tags(&tx, id, vertical, &v.tag_ids).await?;
    let (_, _, gig) = load_gig(&tx, id)
        .await?
        .ok_or_else(|| ApiError::Internal("edited gig vanished".into()))?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(gig))
}

async fn publish_gig(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<serde_json::Value> {
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let (status, vertical) = lock_owned(&tx, id, user.user_id).await?;
    if !can_publish(status) {
        return Err(ApiError::Conflict("only a draft can be published".into()));
    }
    let open = tx
        .query_opt(
            "SELECT 1 FROM jobboard.verticals WHERE id = $1 AND status > 0",
            &[&vertical],
        )
        .await
        .map_err(pg_err)?;
    if open.is_none() {
        return Err(ApiError::Unprocessable(
            "the gig's vertical is closed".into(),
        ));
    }
    let retired = tx
        .query_opt(
            "SELECT 1 FROM jobboard.gig_taxonomy gt
             JOIN jobboard.taxonomy t ON t.id = gt.taxonomy_id
             WHERE gt.gig_id = $1 AND t.status <= 0
             LIMIT 1",
            &[&id],
        )
        .await
        .map_err(pg_err)?;
    if retired.is_some() {
        return Err(ApiError::Unprocessable(
            "a tag on the gig is no longer offered".into(),
        ));
    }
    tx.execute(
        "UPDATE jobboard.gigs SET status = $2, published_at = now() WHERE id = $1",
        &[&id, &OPEN],
    )
    .await
    .map_err(pg_err)?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(
        serde_json::json!({ "success": true, "id": id, "status": OPEN }),
    ))
}

async fn close_gig(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<serde_json::Value> {
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let (status, _) = lock_owned(&tx, id, user.user_id).await?;
    if !can_close(status) {
        return Err(ApiError::Conflict("this gig cannot be closed".into()));
    }
    tx.execute(
        "UPDATE jobboard.gigs SET status = $2 WHERE id = $1",
        &[&id, &CLOSED],
    )
    .await
    .map_err(pg_err)?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(
        serde_json::json!({ "success": true, "id": id, "status": CLOSED }),
    ))
}

// ─────────────────────────── admin ───────────────────────────

#[derive(Deserialize, Default)]
struct TakedownInput {
    #[serde(default)]
    reason: String,
}

/// Holds the gig in pending review: out of browse, hidden from everyone but
/// its poster and staff, and not something the poster can publish again.
async fn takedown_gig(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    body: Option<Json<TakedownInput>>,
) -> ApiResult<serde_json::Value> {
    require_admin(&app, user.user_id).await?;
    let reason = body.map(|Json(b)| b.reason).unwrap_or_default();
    if reason.len() > 2000 {
        return Err(ApiError::BadRequest("reason too long".into()));
    }
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let n = tx
        .execute(
            "UPDATE jobboard.gigs SET status = $2 WHERE id = $1",
            &[&id, &PENDING_REVIEW],
        )
        .await
        .map_err(pg_err)?;
    if n == 0 {
        return Err(ApiError::NotFound(format!("gig {id}")));
    }
    tx.execute(
        "INSERT INTO jobboard.audit_log (actor_id, action, target_kind, target_id, detail)
         VALUES ($1, 'gig.takedown', $2, $3, $4)",
        &[
            &user.user_id,
            &AUDIT_KIND_GIG,
            &id.to_string(),
            &serde_json::json!({ "reason": reason }),
        ],
    )
    .await
    .map_err(pg_err)?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(
        serde_json::json!({ "success": true, "id": id, "status": PENDING_REVIEW }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> GigInput {
        serde_json::from_value(serde_json::json!({ "title": "  Pixel artist  " })).unwrap()
    }

    #[test]
    fn only_published_states_are_public() {
        assert!(!publicly_visible(DRAFT));
        assert!(!publicly_visible(PENDING_REVIEW));
        for s in [2, 4, 8, 16] {
            assert!(publicly_visible(s));
        }
    }

    #[test]
    fn a_held_gig_cannot_be_edited_published_or_closed_by_its_poster() {
        assert!(!can_edit(PENDING_REVIEW));
        assert!(!can_publish(PENDING_REVIEW));
        assert!(!can_close(PENDING_REVIEW));
    }

    #[test]
    fn only_a_draft_publishes_and_a_closed_gig_stays_closed() {
        assert!(can_publish(DRAFT));
        assert!(!can_publish(OPEN));
        assert!(!can_publish(CLOSED));
        assert!(!can_edit(CLOSED));
        assert!(!can_close(CLOSED));
    }

    #[test]
    fn a_draft_cannot_be_closed_into_public_view() {
        assert!(!can_close(DRAFT));
        assert!(can_close(OPEN));
    }

    #[test]
    fn someone_elses_gig_is_forbidden() {
        let me = Uuid::new_v4();
        assert!(require_owner(Some(me), me).is_ok());
        assert!(matches!(
            require_owner(Some(Uuid::new_v4()), me),
            Err(ApiError::Forbidden(_))
        ));
        assert!(matches!(
            require_owner(None, me),
            Err(ApiError::Forbidden(_))
        ));
    }

    #[test]
    fn validate_trims_the_title_and_dedupes_tags() {
        let mut body = input();
        body.tag_ids = vec![3, 1, 3];
        body.deadline = Some("  ".into());
        let v = validate(&body).unwrap();
        assert_eq!(v.title, "Pixel artist");
        assert_eq!(v.tag_ids, vec![1, 3]);
        assert_eq!(v.deadline, None);
    }

    #[test]
    fn validate_rejects_what_the_table_would() {
        let cases: Vec<fn(&mut GigInput)> = vec![
            |b| b.title = "   ".into(),
            |b| b.title = "x".repeat(121),
            |b| b.summary = "x".repeat(201),
            |b| b.budget_type = 4,
            |b| {
                b.budget_min = 10;
                b.budget_max = 5;
            },
            |b| b.budget_min = -1,
            |b| b.currency = "usd".into(),
            |b| b.location_pref = 3,
            |b| b.tag_ids = (0..31).collect(),
        ];
        for (i, edit) in cases.into_iter().enumerate() {
            let mut body = input();
            edit(&mut body);
            assert!(
                matches!(validate(&body), Err(ApiError::BadRequest(_))),
                "case {i}"
            );
        }
    }

    #[test]
    fn a_deadline_without_digits_is_refused() {
        for d in ["infinity", "-infinity", "+Infinity", "now"] {
            let mut body = input();
            body.deadline = Some(d.into());
            assert!(
                matches!(validate(&body), Err(ApiError::BadRequest(_))),
                "{d}"
            );
        }
    }

    #[test]
    fn a_post_publishes_unless_it_asks_to_be_a_draft() {
        assert!(!input().draft);
    }
}
