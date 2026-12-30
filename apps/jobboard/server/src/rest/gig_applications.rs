//! Applications to a gig: a taker applies and withdraws, the poster shortlists,
//! declines or accepts. Accepting fills the gig and proposes a wallet contract.

use super::browse::{decode_cursor, encode_cursor, iso, page_size};
use super::gigs::{FILLED, OPEN, publicly_visible};
use crate::auth::{AuthUser, bearer_token};
use crate::error::{ApiError, ApiResult, pg_err};
use crate::state::AppState;
use crate::wallet::{self, Proposal, ProposeError};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use tokio_postgres::{GenericClient, Row};
use uuid::Uuid;

const SUBMITTED: i32 = 0;
const SHORTLISTED: i32 = 1;
const ACCEPTED: i32 = 2;
const DECLINED: i32 = 3;
const WITHDRAWN: i32 = 4;

const RATE_HOURLY: i32 = 3;
const MAX_PORTFOLIO_ITEMS: usize = 20;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/gigs/{id}/applications", post(apply).get(list_for_gig))
        .route("/me/gig-applications", get(list_mine))
        .route("/gig-applications/{id}/withdraw", post(withdraw))
        .route("/gig-applications/{id}/shortlist", post(shortlist))
        .route("/gig-applications/{id}/decline", post(decline))
        .route("/gig-applications/{id}/accept", post(accept))
}

const SELECT: &str = concat!(
    "SELECT a.id, a.gig_id, a.cover_message, a.proposed_rate, a.proposed_rate_type, a.status, ",
    iso!("a.created_at"),
    ", (extract(epoch FROM a.created_at) * 1000000)::bigint,
            g.title::text, g.status, g.currency,
            a.applicant_id, pu.username::text, tp.headline,
            e.id, e.status, e.contract_id, e.arbiter_id, e.agreed_rate
     FROM jobboard.applications a
     JOIN jobboard.gigs g ON g.id = a.gig_id
     LEFT JOIN profile.username pu ON pu.user_id = a.applicant_id
     LEFT JOIN jobboard.talent_profiles tp ON tp.user_id = a.applicant_id
     LEFT JOIN jobboard.engagements e ON e.gig_id = a.gig_id AND a.status = 2"
);

fn application_json(r: &Row, portfolio: Vec<serde_json::Value>) -> serde_json::Value {
    let applicant = r.get::<_, Option<Uuid>>(11).map(|_| {
        serde_json::json!({
            "handle": r.get::<_, Option<String>>(12).unwrap_or_default(),
            "headline": r.get::<_, Option<String>>(13).unwrap_or_default(),
        })
    });
    let engagement = r.get::<_, Option<Uuid>>(14).map(|id| {
        serde_json::json!({
            "id": id,
            "status": r.get::<_, i32>(15),
            "contract_id": r.get::<_, Option<Uuid>>(16),
            "arbiter_id": r.get::<_, Option<Uuid>>(17),
            "agreed_rate": r.get::<_, Option<i64>>(18),
        })
    });
    serde_json::json!({
        "id": r.get::<_, Uuid>(0),
        "gig_id": r.get::<_, Uuid>(1),
        "cover_message": r.get::<_, String>(2),
        "proposed_rate": r.get::<_, i64>(3),
        "proposed_rate_type": r.get::<_, i32>(4),
        "status": r.get::<_, i32>(5),
        "created_at": r.get::<_, String>(6),
        "gig_title": r.get::<_, String>(8),
        "gig_status": r.get::<_, i32>(9),
        "currency": r.get::<_, String>(10),
        "applicant": applicant,
        "portfolio_items": portfolio,
        "engagement": engagement,
    })
}

async fn with_portfolio(
    conn: &impl GenericClient,
    rows: &[Row],
) -> Result<Vec<serde_json::Value>, ApiError> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.get(0)).collect();
    let mut items: HashMap<Uuid, Vec<serde_json::Value>> = HashMap::new();
    if !ids.is_empty() {
        for r in conn
            .query(
                "SELECT ap.application_id, p.id, p.title
                 FROM jobboard.application_portfolio_items ap
                 JOIN jobboard.portfolio_items p ON p.id = ap.portfolio_item_id
                 WHERE ap.application_id = ANY($1)
                 ORDER BY p.sort_order, p.created_at DESC, p.id DESC",
                &[&ids],
            )
            .await
            .map_err(pg_err)?
        {
            items.entry(r.get(0)).or_default().push(
                serde_json::json!({ "id": r.get::<_, Uuid>(1), "title": r.get::<_, String>(2) }),
            );
        }
    }
    Ok(rows
        .iter()
        .map(|r| application_json(r, items.remove(&r.get(0)).unwrap_or_default()))
        .collect())
}

async fn load(conn: &impl GenericClient, id: Uuid) -> Result<serde_json::Value, ApiError> {
    let rows = conn
        .query(&format!("{SELECT} WHERE a.id = $1"), &[&id])
        .await
        .map_err(pg_err)?;
    with_portfolio(conn, &rows)
        .await?
        .pop()
        .ok_or_else(|| ApiError::NotFound(format!("application {id}")))
}

// ─────────────────────────── apply ───────────────────────────

#[derive(Deserialize)]
struct ApplyInput {
    #[serde(default)]
    cover_message: String,
    #[serde(default)]
    proposed_rate: i64,
    #[serde(default)]
    proposed_rate_type: i32,
    #[serde(default)]
    portfolio_item_ids: Vec<Uuid>,
}

fn validate(body: &ApplyInput) -> Result<(String, Vec<Uuid>), ApiError> {
    let cover = body.cover_message.trim();
    if cover.is_empty() || cover.chars().count() > 10000 {
        return Err(ApiError::BadRequest(
            "cover_message must be 1..10000 chars".into(),
        ));
    }
    if body.proposed_rate < 0 {
        return Err(ApiError::BadRequest("proposed_rate out of range".into()));
    }
    if !(0..=3).contains(&body.proposed_rate_type) {
        return Err(ApiError::BadRequest(
            "proposed_rate_type out of range".into(),
        ));
    }
    let items: BTreeSet<Uuid> = body.portfolio_item_ids.iter().copied().collect();
    if items.len() > MAX_PORTFOLIO_ITEMS {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_PORTFOLIO_ITEMS} portfolio items"
        )));
    }
    Ok((cover.to_string(), items.into_iter().collect()))
}

async fn apply(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(gig): Path<Uuid>,
    Json(body): Json<ApplyInput>,
) -> ApiResult<serde_json::Value> {
    let (cover, items) = validate(&body)?;
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;

    let row = tx
        .query_opt(
            "SELECT poster_id, status FROM jobboard.gigs WHERE id = $1 FOR SHARE",
            &[&gig],
        )
        .await
        .map_err(pg_err)?;
    let (poster, status): (Option<Uuid>, i32) = match row {
        Some(r)
            if publicly_visible(r.get(1)) || r.get::<_, Option<Uuid>>(0) == Some(user.user_id) =>
        {
            (r.get(0), r.get(1))
        }
        _ => return Err(ApiError::NotFound(format!("gig {gig}"))),
    };
    if poster == Some(user.user_id) {
        return Err(ApiError::Forbidden(
            "you cannot apply to your own gig".into(),
        ));
    }
    if status != OPEN {
        return Err(ApiError::Conflict(
            "this gig is not taking applications".into(),
        ));
    }
    let taker = tx
        .query_opt(
            "SELECT 1 FROM jobboard.talent_profiles WHERE user_id = $1",
            &[&user.user_id],
        )
        .await
        .map_err(pg_err)?;
    if taker.is_none() {
        return Err(ApiError::Forbidden(
            "no talent profile — taker capability required".into(),
        ));
    }

    let id: Uuid = tx
        .query_opt(
            "INSERT INTO jobboard.applications
                 (gig_id, applicant_id, cover_message, proposed_rate, proposed_rate_type)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (gig_id, applicant_id) DO NOTHING
             RETURNING id",
            &[
                &gig,
                &user.user_id,
                &cover,
                &body.proposed_rate,
                &body.proposed_rate_type,
            ],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(|| ApiError::Conflict("you already applied to this gig".into()))?
        .get(0);
    let linked = tx
        .execute(
            "INSERT INTO jobboard.application_portfolio_items (application_id, portfolio_item_id)
             SELECT $1, p.id FROM jobboard.portfolio_items p
             WHERE p.id = ANY($2) AND p.user_id = $3",
            &[&id, &items, &user.user_id],
        )
        .await
        .map_err(pg_err)?;
    if linked != items.len() as u64 {
        return Err(ApiError::Unprocessable(
            "a portfolio item is not yours or does not exist".into(),
        ));
    }
    let view = load(&tx, id).await?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(view))
}

// ─────────────────────────── lists ───────────────────────────

#[derive(Deserialize, Default)]
struct ListQuery {
    gig_id: Option<Uuid>,
    cursor: Option<String>,
    limit: Option<i64>,
}

const PAGE: &str = "
       AND ($2::bigint IS NULL
            OR ((extract(epoch FROM a.created_at) * 1000000)::bigint, a.id) < ($2, $3::uuid))
     ORDER BY a.created_at DESC, a.id DESC
     LIMIT $4";

async fn page(
    conn: &impl GenericClient,
    filter: &str,
    owner: Uuid,
    query: &ListQuery,
    extra: &[&(dyn tokio_postgres::types::ToSql + Sync)],
) -> Result<serde_json::Value, ApiError> {
    let (after_key, after_id) = decode_cursor(query.cursor.as_deref())?;
    let limit = page_size(query.limit);
    let fetch = limit + 1;
    let mut params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
        vec![&owner, &after_key, &after_id, &fetch];
    params.extend_from_slice(extra);
    let rows = conn
        .query(&format!("{SELECT} WHERE {filter}{PAGE}"), &params)
        .await
        .map_err(pg_err)?;
    let shown = &rows[..rows.len().min(limit as usize)];
    let next_cursor = (rows.len() > shown.len())
        .then(|| shown.last())
        .flatten()
        .map(|r| encode_cursor(r.get(7), r.get(0)));
    Ok(serde_json::json!({
        "applications": with_portfolio(conn, shown).await?,
        "next_cursor": next_cursor,
    }))
}

async fn list_mine(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> ApiResult<serde_json::Value> {
    // The primary: the site reads this right after it applies.
    let conn = app.db.write().await?;
    let view = page(
        &*conn,
        "a.applicant_id = $1 AND ($5::uuid IS NULL OR a.gig_id = $5)",
        user.user_id,
        &query,
        &[&query.gig_id],
    )
    .await?;
    Ok(Json(view))
}

async fn list_for_gig(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(gig): Path<Uuid>,
    Query(query): Query<ListQuery>,
) -> ApiResult<serde_json::Value> {
    let mut conn = app.db.write().await?;
    let row = conn
        .query_opt(
            "SELECT poster_id, status FROM jobboard.gigs WHERE id = $1",
            &[&gig],
        )
        .await
        .map_err(pg_err)?;
    match row {
        Some(r) if r.get::<_, Option<Uuid>>(0) == Some(user.user_id) => {}
        Some(r) if publicly_visible(r.get(1)) => {
            return Err(ApiError::Forbidden(
                "only the poster may see who applied".into(),
            ));
        }
        _ => return Err(ApiError::NotFound(format!("gig {gig}"))),
    }
    super::cancelled_contracts::free_logged(&mut conn, Some(gig)).await;
    let view = page(&*conn, "a.gig_id = $1 AND a.status <> 4", gig, &query, &[]).await?;
    Ok(Json(view))
}

// ─────────────────────────── withdraw, shortlist, decline ───────────────────────────

/// What a status may move to outside of accepting. Moving to where it is already is a no-op.
fn can_move(from: i32, to: i32) -> bool {
    from == to
        || match to {
            SHORTLISTED => from == SUBMITTED,
            DECLINED | WITHDRAWN => matches!(from, SUBMITTED | SHORTLISTED),
            _ => false,
        }
}

struct Locked {
    gig: Uuid,
    applicant: Option<Uuid>,
    status: i32,
    poster: Option<Uuid>,
}

/// The gig is locked before its application, the order `accept` and `reopen` take.
async fn lock(conn: &impl GenericClient, id: Uuid) -> Result<Locked, ApiError> {
    let not_found = || ApiError::NotFound(format!("application {id}"));
    let gig: Uuid = conn
        .query_opt(
            "SELECT gig_id FROM jobboard.applications WHERE id = $1",
            &[&id],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(not_found)?
        .get(0);
    let poster = conn
        .query_opt(
            "SELECT poster_id FROM jobboard.gigs WHERE id = $1 FOR NO KEY UPDATE",
            &[&gig],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(not_found)?
        .get(0);
    let a = conn
        .query_opt(
            "SELECT applicant_id, status FROM jobboard.applications
             WHERE id = $1 FOR NO KEY UPDATE",
            &[&id],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(not_found)?;
    Ok(Locked {
        gig,
        applicant: a.get(0),
        status: a.get(1),
        poster,
    })
}

/// To anyone but its two parties an application does not exist.
fn require_party(a: &Locked, id: Uuid, user: Uuid, side: Option<Uuid>) -> Result<(), ApiError> {
    if side == Some(user) {
        Ok(())
    } else if a.poster == Some(user) || a.applicant == Some(user) {
        Err(ApiError::Forbidden(
            "that is for the other side of the application to do".into(),
        ))
    } else {
        Err(ApiError::NotFound(format!("application {id}")))
    }
}

async fn move_to(app: &AppState, user: Uuid, id: Uuid, to: i32) -> ApiResult<serde_json::Value> {
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let a = lock(&tx, id).await?;
    let side = if to == WITHDRAWN {
        a.applicant
    } else {
        a.poster
    };
    require_party(&a, id, user, side)?;
    if !can_move(a.status, to) {
        return Err(ApiError::Conflict(
            "the application has already been settled".into(),
        ));
    }
    set_status(&tx, id, to).await?;
    let view = load(&tx, id).await?;
    tx.commit().await.map_err(pg_err)?;
    Ok(Json(view))
}

async fn set_status(conn: &impl GenericClient, id: Uuid, to: i32) -> Result<(), ApiError> {
    conn.execute(
        "UPDATE jobboard.applications SET status = $2 WHERE id = $1",
        &[&id, &to],
    )
    .await
    .map_err(pg_err)?;
    Ok(())
}

async fn withdraw(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<serde_json::Value> {
    move_to(&app, user.user_id, id, WITHDRAWN).await
}

async fn shortlist(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<serde_json::Value> {
    move_to(&app, user.user_id, id, SHORTLISTED).await
}

async fn decline(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<serde_json::Value> {
    move_to(&app, user.user_id, id, DECLINED).await
}

// ─────────────────────────── accept ───────────────────────────

#[derive(Deserialize)]
struct AcceptInput {
    arbiter_id: Uuid,
    /// The whole price in the gig's minor units. Needed when the applicant
    /// proposed no rate, or an hourly one.
    #[serde(default)]
    agreed_rate: Option<i64>,
}

fn agreed_cents(asked: Option<i64>, proposed: i64, rate_type: i32) -> Result<i64, ApiError> {
    let cents = match asked {
        Some(c) => c,
        None if rate_type != RATE_HOURLY => proposed,
        None => 0,
    };
    if cents > 0 {
        Ok(cents)
    } else if asked.is_some() {
        Err(ApiError::BadRequest("agreed_rate must be positive".into()))
    } else {
        Err(ApiError::BadRequest(
            "agreed_rate is required: the application names no total price".into(),
        ))
    }
}

/// How long a proposal whose answer was lost could still be running in the
/// wallet, whose requests end after 10 s.
const IN_FLIGHT: &str = "1 minute";

/// An engagement this acceptance holds, before the wallet has been asked.
struct Claim {
    engagement: Uuid,
    proposal: Proposal,
}

/// Commits the match and its terms before the wallet is called, so that every
/// retry asks for the same contract on the same key, the engagement's id.
/// `None` once the contract is stored.
async fn claim(
    app: &AppState,
    user: Uuid,
    id: Uuid,
    body: &AcceptInput,
) -> Result<Option<Claim>, ApiError> {
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let a = lock(&tx, id).await?;
    require_party(&a, id, user, a.poster)?;
    let taker = a.applicant.ok_or_else(|| {
        ApiError::Unprocessable("the applicant's account no longer exists".into())
    })?;

    let gig = tx
        .query_one(
            concat!(
                "SELECT g.status, g.title::text, g.currency,
                        CASE WHEN g.deadline > now() + interval '1 minute' THEN ",
                iso!("g.deadline"),
                " END, a.proposed_rate, a.proposed_rate_type
                 FROM jobboard.applications a JOIN jobboard.gigs g ON g.id = a.gig_id
                 WHERE a.id = $1"
            ),
            &[&id],
        )
        .await
        .map_err(pg_err)?;
    let existing = tx
        .query_opt(
            "SELECT id, contract_id, arbiter_id, agreed_rate
             FROM jobboard.engagements WHERE gig_id = $1",
            &[&a.gig],
        )
        .await
        .map_err(pg_err)?;

    let (engagement, arbiter, cents) = match existing {
        Some(e) if a.status == ACCEPTED => {
            let (Some(arbiter), Some(cents)) =
                (e.get::<_, Option<Uuid>>(2), e.get::<_, Option<i64>>(3))
            else {
                return Err(ApiError::Internal("an engagement without terms".into()));
            };
            if body.arbiter_id != arbiter || body.agreed_rate.is_some_and(|r| r != cents) {
                return Err(ApiError::Conflict(
                    "this application was already accepted on other terms".into(),
                ));
            }
            if e.get::<_, Option<Uuid>>(1).is_some() {
                return Ok(None);
            }
            (e.get::<_, Uuid>(0), arbiter, cents)
        }
        Some(_) => return Err(ApiError::Conflict("this gig is already filled".into())),
        None => {
            if !matches!(a.status, SUBMITTED | SHORTLISTED) {
                return Err(ApiError::Conflict(
                    "the application has already been settled".into(),
                ));
            }
            if gig.get::<_, i32>(0) != OPEN {
                return Err(ApiError::Conflict("this gig is not open".into()));
            }
            if gig.get::<_, &str>(2) != "USD" {
                return Err(ApiError::Unprocessable(
                    "only a gig priced in USD can become a contract".into(),
                ));
            }
            if body.arbiter_id == user || body.arbiter_id == taker {
                return Err(ApiError::BadRequest(
                    "the arbiter must be neither the poster nor the taker".into(),
                ));
            }
            let cents = agreed_cents(body.agreed_rate, gig.get(4), gig.get(5))?;
            to_credits(cents)?;
            let e: Uuid = tx
                .query_one(
                    "INSERT INTO jobboard.engagements
                         (gig_id, poster_id, taker_id, arbiter_id, agreed_rate)
                     VALUES ($1, $2, $3, $4, $5) RETURNING id",
                    &[&a.gig, &user, &taker, &body.arbiter_id, &cents],
                )
                .await
                .map_err(pg_err)?
                .get(0);
            set_status(&tx, id, ACCEPTED).await?;
            tx.execute(
                "UPDATE jobboard.gigs SET status = $2 WHERE id = $1",
                &[&a.gig, &FILLED],
            )
            .await
            .map_err(pg_err)?;
            (e, body.arbiter_id, cents)
        }
    };
    let claim = Claim {
        engagement,
        proposal: Proposal {
            taker,
            arbiter,
            gig: a.gig,
            application: id,
            title: gig.get::<_, String>(1).trim().to_string(),
            credits: to_credits(cents)?,
            deadline: gig.get(3),
            key: engagement,
        },
    };
    tx.commit().await.map_err(pg_err)?;
    Ok(Some(claim))
}

fn to_credits(cents: i64) -> Result<i64, ApiError> {
    wallet::credits(cents).ok_or_else(|| ApiError::BadRequest("agreed_rate is too large".into()))
}

/// Undoes a match no contract stands behind: the application returns to the
/// shortlist. A gig staff took down stays down. The caller holds the engagement's
/// row, which is locked before the gig wherever both are.
pub(super) async fn reopen(
    conn: &impl GenericClient,
    engagement: Uuid,
    gig: Uuid,
) -> Result<(), ApiError> {
    conn.execute(
        "UPDATE jobboard.gigs SET status = $2 WHERE id = $1 AND status = $3",
        &[&gig, &OPEN, &FILLED],
    )
    .await
    .map_err(pg_err)?;
    conn.execute(
        "UPDATE jobboard.applications SET status = $2 WHERE gig_id = $1 AND status = $3",
        &[&gig, &SHORTLISTED, &ACCEPTED],
    )
    .await
    .map_err(pg_err)?;
    conn.execute(
        "DELETE FROM jobboard.engagements WHERE id = $1",
        &[&engagement],
    )
    .await
    .map_err(pg_err)?;
    Ok(())
}

/// What the poster reads: why there is no contract, and what to do next.
fn refusal(status: u16, code: &str, message: &str, next: &str) -> ApiError {
    match (status, code) {
        (404, "account_missing") => ApiError::Unprocessable(format!(
            "you, the applicant or the arbiter has no KBVE wallet account; ask KBVE staff to add the missing one. {next}"
        )),
        (400 | 422, _) => ApiError::Unprocessable(format!(
            "the wallet refused the contract ({message}); check that KBVE staff made this person an arbiter. {next}"
        )),
        (401, _) => {
            ApiError::Unauthorized(format!("the wallet did not accept your session. {next}"))
        }
        (403, _) => ApiError::Forbidden(format!(
            "the wallet refused the contract: {message}. {next}"
        )),
        (409, _) => ApiError::Conflict(format!(
            "the wallet may already hold a contract for this gig ({message}). {next}"
        )),
        _ => ApiError::Upstream(format!("no contract was proposed: {message}. {next}")),
    }
}

const UNDONE: &str = "The acceptance was undone, so you can accept again";
const WAIT: &str = "The acceptance stands for now, because an earlier try may still be running: \
                    propose the contract again in a minute";
const STANDS: &str = "The acceptance stands: propose the contract again, and ask KBVE staff if \
                      that keeps failing";

/// The try before this one, if any, and this one's stamp.
struct Sent {
    before: Option<String>,
    /// Another try may still be running in the wallet.
    recently: bool,
    at: String,
}

/// Records, before the wallet is asked, that it was. `None` once a contract is stored.
async fn stamp(app: &AppState, engagement: Uuid) -> Result<Option<Sent>, ApiError> {
    let conn = app.db.write().await?;
    let row = conn
        .query_opt(
            &format!(
                "WITH was AS (
                     SELECT id, contract_id, proposal_sent_at AS at
                     FROM jobboard.engagements WHERE id = $1 FOR UPDATE
                 )
                 UPDATE jobboard.engagements e SET proposal_sent_at = clock_timestamp()
                 FROM was WHERE e.id = was.id
                 RETURNING was.contract_id, was.at::text,
                           coalesce(was.at > clock_timestamp() - interval '{IN_FLIGHT}', false),
                           e.proposal_sent_at::text"
            ),
            &[&engagement],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(undone)?;
    Ok(row.get::<_, Option<Uuid>>(0).is_none().then(|| Sent {
        before: row.get(1),
        recently: row.get(2),
        at: row.get(3),
    }))
}

fn undone() -> ApiError {
    ApiError::Conflict("the acceptance was undone; try again".into())
}

/// Holds the engagement's row while the wallet answers, so tries take turns.
/// A refusal undoes the match only when no other try can have made a contract.
async fn settle(app: &AppState, bearer: &str, c: &Claim) -> Result<(), ApiError> {
    let Some(sent) = stamp(app, c.engagement).await? else {
        return Ok(());
    };
    let mut conn = app.db.write().await?;
    let tx = conn.transaction().await.map_err(pg_err)?;
    let row = tx
        .query_opt(
            "SELECT contract_id, proposal_sent_at::text FROM jobboard.engagements
             WHERE id = $1 FOR UPDATE",
            &[&c.engagement],
        )
        .await
        .map_err(pg_err)?
        .ok_or_else(undone)?;
    if row.get::<_, Option<Uuid>>(0).is_some() {
        return Ok(());
    }
    let newest = row.get::<_, Option<String>>(1).as_deref() == Some(sent.at.as_str());
    match wallet::propose(app, bearer, &c.proposal).await {
        Ok(contract) => {
            tx.execute(
                "UPDATE jobboard.engagements SET contract_id = $2 WHERE id = $1",
                &[&c.engagement, &contract],
            )
            .await
            .map_err(pg_err)?;
            tx.commit().await.map_err(pg_err)
        }
        Err(ProposeError::Refused {
            status,
            code,
            message,
        }) => {
            tracing::warn!(status, code, message, engagement = %c.engagement, "wallet refused a contract");
            let denied = wallet::denies_the_key(status, &code, &message);
            let none_made = match &sent.before {
                None => status != 409,
                Some(_) => denied && !sent.recently,
            };
            let next = if newest && none_made {
                reopen(&tx, c.engagement, c.proposal.gig).await?;
                UNDONE
            } else if denied {
                if newest {
                    // This try made nothing, so the wait runs from the one before it.
                    tx.execute(
                        "UPDATE jobboard.engagements
                         SET proposal_sent_at = ($2::text)::timestamptz WHERE id = $1",
                        &[&c.engagement, &sent.before],
                    )
                    .await
                    .map_err(pg_err)?;
                }
                WAIT
            } else {
                STANDS
            };
            tx.commit().await.map_err(pg_err)?;
            Err(refusal(status, &code, &message, next))
        }
        Err(ProposeError::Unknown(e)) => {
            tracing::error!(error = %e, engagement = %c.engagement, "wallet propose outcome unknown");
            Err(ApiError::Upstream(
                "accepted, but the wallet did not confirm the contract; accept again to finish"
                    .into(),
            ))
        }
    }
}

async fn accept(
    State(app): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<AcceptInput>,
) -> ApiResult<serde_json::Value> {
    let bearer = bearer_token(&headers)
        .ok_or_else(|| ApiError::Unauthorized("missing bearer token".into()))?
        .to_string();
    // Its own task: a caller who hangs up must not stop it halfway.
    let work = tokio::spawn(async move {
        if let Some(c) = claim(&app, user.user_id, id, &body).await? {
            settle(&app, &bearer, &c).await?;
        }
        let conn = app.db.write().await?;
        load(&*conn, id).await
    });
    let view = work
        .await
        .map_err(|e| ApiError::Internal(format!("accept task: {e}")))??;
    Ok(Json(view))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settled_application_moves_nowhere_else() {
        for from in [ACCEPTED, DECLINED, WITHDRAWN] {
            for to in [SHORTLISTED, DECLINED, WITHDRAWN] {
                assert_eq!(can_move(from, to), from == to, "{from} -> {to}");
            }
        }
        assert!(can_move(SUBMITTED, SHORTLISTED));
        assert!(can_move(SHORTLISTED, DECLINED));
        assert!(can_move(SHORTLISTED, WITHDRAWN));
    }

    #[test]
    fn only_accept_accepts() {
        assert!(!can_move(SUBMITTED, ACCEPTED));
        assert!(!can_move(SHORTLISTED, ACCEPTED));
    }

    #[test]
    fn an_hourly_or_missing_rate_needs_an_agreed_total() {
        assert_eq!(agreed_cents(None, 5000, 1).unwrap(), 5000);
        assert_eq!(agreed_cents(Some(7000), 5000, 1).unwrap(), 7000);
        assert_eq!(agreed_cents(Some(7000), 50, RATE_HOURLY).unwrap(), 7000);
        assert!(agreed_cents(None, 50, RATE_HOURLY).is_err());
        assert!(agreed_cents(None, 0, 1).is_err());
        assert!(agreed_cents(Some(0), 5000, 1).is_err());
    }
}
