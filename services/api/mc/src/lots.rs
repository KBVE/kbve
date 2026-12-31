//! `/api/v1/mc/lots/*`: the public schematic catalog and the caller's own lots.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use kbve::lot::proxy::LotClient;
use kbve::lot::{
    LotChunkCursor, LotError, LotState, OwnedLotRow, PlayerBuildRow, ShownPrice, ViewportLotRow,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::auth::resolve_user;
use crate::state::AppState;

/// `state` is the `mc.lot_state` smallint the site switches on, not the
/// crate's snake_case name.
#[derive(Serialize)]
pub struct OwnedLotDto {
    pub lot_id: String,
    pub chunk_x_min: i32,
    pub chunk_x_max: i32,
    pub chunk_z_min: i32,
    pub chunk_z_max: i32,
    pub block_x_min: i32,
    pub block_x_max: i32,
    pub block_z_min: i32,
    pub block_z_max: i32,
    pub chunk_area: i32,
    pub anchor_y: i16,
    pub state: i16,
    pub current_schematic_id: Option<String>,
    pub price_credits: i64,
    pub price_khash: i64,
}

impl From<OwnedLotRow> for OwnedLotDto {
    fn from(r: OwnedLotRow) -> Self {
        Self {
            lot_id: r.lot_id,
            chunk_x_min: r.chunk_x_min,
            chunk_x_max: r.chunk_x_max,
            chunk_z_min: r.chunk_z_min,
            chunk_z_max: r.chunk_z_max,
            block_x_min: r.block_x_min,
            block_x_max: r.block_x_max,
            block_z_min: r.block_z_min,
            block_z_max: r.block_z_max,
            chunk_area: r.chunk_area,
            anchor_y: r.anchor_y,
            state: r.state as i16,
            current_schematic_id: r.current_schematic_id,
            price_credits: r.price_credits,
            price_khash: r.price_khash,
        }
    }
}

#[derive(Serialize)]
pub struct ViewportLotDto {
    pub lot_id: String,
    pub chunk_x_min: i32,
    pub chunk_x_max: i32,
    pub chunk_z_min: i32,
    pub chunk_z_max: i32,
    pub block_x_min: i32,
    pub block_x_max: i32,
    pub block_z_min: i32,
    pub block_z_max: i32,
    pub anchor_y: i16,
    pub is_owned: bool,
    pub is_owned_by_me: bool,
    pub state: i16,
    pub current_schematic_id: Option<String>,
}

impl From<ViewportLotRow> for ViewportLotDto {
    fn from(r: ViewportLotRow) -> Self {
        Self {
            lot_id: r.lot_id,
            chunk_x_min: r.chunk_x_min,
            chunk_x_max: r.chunk_x_max,
            chunk_z_min: r.chunk_z_min,
            chunk_z_max: r.chunk_z_max,
            block_x_min: r.block_x_min,
            block_x_max: r.block_x_max,
            block_z_min: r.block_z_min,
            block_z_max: r.block_z_max,
            anchor_y: r.anchor_y,
            is_owned: r.is_owned,
            is_owned_by_me: r.is_owned_by_me,
            state: r.state as i16,
            current_schematic_id: r.current_schematic_id,
        }
    }
}

/// `action_kind` and `apply_state` are the smallints of `kbve.mc.v1.PlayerBuild`.
#[derive(Serialize)]
pub struct PlayerBuildDto {
    pub build_id: String,
    pub lot_id: String,
    pub action_kind: i16,
    pub schematic_id: Option<String>,
    pub apply_state: i16,
    pub price_credits: i64,
    pub price_khash: i64,
    pub queued_at: String,
    pub applied_at: Option<String>,
    pub failed_at: Option<String>,
    pub refunded_at: Option<String>,
}

impl From<PlayerBuildRow> for PlayerBuildDto {
    fn from(r: PlayerBuildRow) -> Self {
        Self {
            build_id: r.build_id,
            lot_id: r.lot_id,
            action_kind: r.action_kind as i16,
            schematic_id: r.schematic_id,
            apply_state: r.apply_state as i16,
            price_credits: r.price_credits,
            price_khash: r.price_khash,
            queued_at: r.queued_at.to_string(),
            applied_at: r.applied_at.map(|t| t.to_string()),
            failed_at: r.failed_at.map(|t| t.to_string()),
            refunded_at: r.refunded_at.map(|t| t.to_string()),
        }
    }
}

fn default_world() -> String {
    "minecraft:overworld".to_string()
}

fn default_lot_list_limit() -> i32 {
    256
}

fn default_builds_limit() -> i32 {
    20
}

fn default_viewport_limit() -> i32 {
    1000
}

#[derive(Deserialize)]
pub struct ListSchematicsQuery {
    pub category: Option<String>,
}

#[derive(Deserialize)]
pub struct ListLotsQuery {
    #[serde(default = "default_world")]
    pub world: String,
    #[serde(default = "default_lot_list_limit")]
    pub limit: i32,
    pub after_chunk_x: Option<i32>,
    pub after_chunk_z: Option<i32>,
    pub after_lot_id: Option<String>,
}

impl ListLotsQuery {
    fn into_parts(self) -> (String, i32, LotChunkCursor) {
        (
            self.world,
            self.limit,
            LotChunkCursor {
                after_chunk_x: self.after_chunk_x,
                after_chunk_z: self.after_chunk_z,
                after_lot_id: self.after_lot_id,
            },
        )
    }
}

#[derive(Deserialize)]
pub struct ViewportQuery {
    #[serde(default = "default_world")]
    pub world: String,
    pub min_chunk_x: i32,
    pub max_chunk_x: i32,
    pub min_chunk_z: i32,
    pub max_chunk_z: i32,
    pub state: Option<i16>,
    #[serde(default = "default_viewport_limit")]
    pub limit: i32,
}

#[derive(Deserialize)]
pub struct ListBuildsQuery {
    #[serde(default = "default_builds_limit")]
    pub limit: i32,
}

#[derive(Deserialize)]
pub struct PurchaseLotBody {
    pub lot_id: String,
    pub idempotency_key: Uuid,
    pub expected_credits: Option<i64>,
    pub expected_khash: Option<i64>,
}

#[derive(Deserialize)]
pub struct QueueBuildBody {
    pub lot_id: String,
    pub schematic_id: String,
    pub idempotency_key: Uuid,
}

#[derive(Deserialize)]
pub struct QueueDemolishBody {
    pub lot_id: String,
    pub idempotency_key: Uuid,
}

fn lot_service_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "Lot service unavailable"})),
    )
        .into_response()
}

/// 422 and a whole sentence, because a page that predates the expected price
/// shows the message as it is.
fn price_changed(price_credits: i64, price_khash: i64) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": "price_changed",
            "message": "This is not the price you were shown, so nothing was charged. Reload the page to see the price now.",
            "price_credits": price_credits,
            "price_khash": price_khash,
        })),
    )
        .into_response()
}

pub fn lot_error_response(err: LotError) -> Response {
    let (status, code) = match &err {
        LotError::PriceChanged {
            price_credits,
            price_khash,
        } => return price_changed(*price_credits, *price_khash),
        LotError::NotAuthenticated => (StatusCode::UNAUTHORIZED, "not_authenticated"),
        LotError::NotAuthorized => (StatusCode::FORBIDDEN, "not_authorized"),
        LotError::LotNotFound => (StatusCode::NOT_FOUND, "lot_not_found"),
        LotError::SchematicNotFound => (StatusCode::NOT_FOUND, "schematic_not_found"),
        LotError::BuildNotFound => (StatusCode::NOT_FOUND, "build_not_found"),
        LotError::LotNotVacant => (StatusCode::CONFLICT, "lot_not_vacant"),
        LotError::LotNotOwned => (StatusCode::FORBIDDEN, "lot_not_owned"),
        LotError::LotNotReady(_) => (StatusCode::CONFLICT, "lot_not_ready"),
        LotError::ActiveJobConflict => (StatusCode::CONFLICT, "active_job_conflict"),
        LotError::BuildsNotOpen => (StatusCode::CONFLICT, "builds_not_open"),
        LotError::ChunkOverlap => (StatusCode::CONFLICT, "chunk_overlap"),
        LotError::ReplayMismatch => (StatusCode::CONFLICT, "replay_mismatch"),
        LotError::InsufficientFunds => (StatusCode::PAYMENT_REQUIRED, "insufficient_funds"),
        LotError::InvalidArgument(_) => (StatusCode::BAD_REQUEST, "invalid_argument"),
        LotError::NullArgument(_) => (StatusCode::UNPROCESSABLE_ENTITY, "null_argument"),
        LotError::Wallet(_) | LotError::Pool(_) | LotError::Db(_) => {
            tracing::error!(error = %err, "lot upstream failure");
            (StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    };
    (
        status,
        Json(json!({"error": code, "message": err.to_string()})),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
fn state_filter(v: Option<i16>) -> Result<Option<LotState>, Response> {
    match v {
        None => Ok(None),
        Some(v) => LotState::from_pg(v).map(Some).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "invalid state filter"})),
            )
                .into_response()
        }),
    }
}

/// Auth first, then the client: an anonymous caller gets 401 even while the
/// database is down.
#[allow(clippy::result_large_err)]
async fn caller<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
) -> Result<(Uuid, &'a LotClient), Response> {
    let user_id = resolve_user(state, headers).await?;
    let client = state.lots.as_ref().ok_or_else(lot_service_unavailable)?;
    Ok((user_id, client))
}

fn reply<T: Serialize, D: Serialize + From<T>>(result: Result<Vec<T>, LotError>) -> Response {
    match result {
        Ok(rows) => Json(rows.into_iter().map(D::from).collect::<Vec<_>>()).into_response(),
        Err(e) => lot_error_response(e),
    }
}

pub async fn list_schematics(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListSchematicsQuery>,
) -> Response {
    let Some(client) = state.lots.as_ref() else {
        return lot_service_unavailable();
    };
    match client.list_schematics(q.category).await {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => lot_error_response(e),
    }
}

pub async fn builds_open(State(state): State<Arc<AppState>>) -> Response {
    let Some(client) = state.lots.as_ref() else {
        return lot_service_unavailable();
    };
    match client.lot_builds_open().await {
        Ok(open) => Json(json!({ "open": open })).into_response(),
        Err(e) => lot_error_response(e),
    }
}

pub async fn list_vacant(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<ListLotsQuery>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (world, limit, cursor) = q.into_parts();
    match client.list_vacant_lots(user_id, world, limit, cursor).await {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => lot_error_response(e),
    }
}

pub async fn list_my_active(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<ListLotsQuery>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (world, limit, cursor) = q.into_parts();
    reply::<_, OwnedLotDto>(
        client
            .list_my_active_lots(user_id, world, limit, cursor)
            .await,
    )
}

pub async fn list_my_transitional(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<ListLotsQuery>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (world, limit, cursor) = q.into_parts();
    reply::<_, OwnedLotDto>(
        client
            .list_my_transitional_lots(user_id, world, limit, cursor)
            .await,
    )
}

pub async fn list_my_builds(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<ListBuildsQuery>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    reply::<_, PlayerBuildDto>(client.list_my_builds(user_id, q.limit).await)
}

pub async fn list_viewport(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<ViewportQuery>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let filter = match state_filter(q.state) {
        Ok(f) => f,
        Err(r) => return r,
    };
    reply::<_, ViewportLotDto>(
        client
            .list_lots_in_viewport(
                user_id,
                q.world,
                q.min_chunk_x,
                q.max_chunk_x,
                q.min_chunk_z,
                q.max_chunk_z,
                filter,
                q.limit,
            )
            .await,
    )
}

pub async fn me_purchase(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<PurchaseLotBody>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match client
        .purchase_lot(
            user_id,
            body.lot_id,
            body.idempotency_key,
            ShownPrice {
                credits: body.expected_credits,
                khash: body.expected_khash,
            },
        )
        .await
    {
        Ok(purchase_id) => Json(json!({ "purchase_id": purchase_id })).into_response(),
        Err(e) => lot_error_response(e),
    }
}

pub async fn me_queue_build(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<QueueBuildBody>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match client
        .queue_build_on_lot(
            user_id,
            body.lot_id,
            body.schematic_id,
            body.idempotency_key,
        )
        .await
    {
        Ok(build_id) => Json(json!({ "build_id": build_id })).into_response(),
        Err(e) => lot_error_response(e),
    }
}

pub async fn me_queue_demolish(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<QueueDemolishBody>,
) -> Response {
    let (user_id, client) = match caller(&state, &headers).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match client
        .queue_demolish_lot(user_id, body.lot_id, body.idempotency_key)
        .await
    {
        Ok(build_id) => Json(json!({ "build_id": build_id })).into_response(),
        Err(e) => lot_error_response(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned_row(state: LotState) -> OwnedLotRow {
        OwnedLotRow {
            lot_id: "lot_1".into(),
            chunk_x_min: 0,
            chunk_x_max: 1,
            chunk_z_min: 2,
            chunk_z_max: 3,
            block_x_min: 0,
            block_x_max: 31,
            block_z_min: 32,
            block_z_max: 63,
            chunk_area: 4,
            anchor_y: 64,
            state,
            current_schematic_id: Some("cottage".into()),
            price_credits: 100,
            price_khash: 0,
        }
    }

    #[test]
    fn owned_lots_carry_the_numeric_state() {
        let v = serde_json::to_value(OwnedLotDto::from(owned_row(LotState::UnderBuild))).unwrap();
        assert_eq!(v["state"], json!(3));
        assert_eq!(v["current_schematic_id"], json!("cottage"));
        assert_eq!(v.as_object().unwrap().len(), 15);
    }

    #[test]
    fn viewport_lots_carry_the_numeric_state() {
        let row = ViewportLotRow {
            lot_id: "lot_2".into(),
            chunk_x_min: 0,
            chunk_x_max: 0,
            chunk_z_min: 0,
            chunk_z_max: 0,
            block_x_min: 0,
            block_x_max: 15,
            block_z_min: 0,
            block_z_max: 15,
            anchor_y: 70,
            is_owned: true,
            is_owned_by_me: false,
            state: LotState::Built,
            current_schematic_id: None,
        };
        let v = serde_json::to_value(ViewportLotDto::from(row)).unwrap();
        assert_eq!(v["state"], json!(2));
        assert_eq!(v["is_owned_by_me"], json!(false));
        assert!(v["current_schematic_id"].is_null());
    }

    #[test]
    fn a_failed_build_says_that_it_was_refunded() {
        let row = PlayerBuildRow {
            build_id: "b1".into(),
            lot_id: "lot_1".into(),
            action_kind: kbve::lot::BuildActionKind::Build,
            schematic_id: Some("cottage".into()),
            apply_state: kbve::lot::BuildApplyState::Failed,
            price_credits: 500,
            price_khash: 0,
            queued_at: "2026-12-24T01:00:00Z".parse().unwrap(),
            applied_at: None,
            failed_at: Some("2026-12-24T01:05:00Z".parse().unwrap()),
            refunded_at: Some("2026-12-24T01:05:00Z".parse().unwrap()),
        };
        let v = serde_json::to_value(PlayerBuildDto::from(row)).unwrap();
        assert_eq!(v["action_kind"], json!(0));
        assert_eq!(v["apply_state"], json!(2));
        assert_eq!(v["refunded_at"], json!("2026-12-24T01:05:00Z"));
        assert!(v["applied_at"].is_null());
        assert_eq!(v.as_object().unwrap().len(), 11);
    }

    #[test]
    fn list_query_defaults_to_the_overworld() {
        let q: ListLotsQuery = serde_json::from_value(json!({})).unwrap();
        let (world, limit, cursor) = q.into_parts();
        assert_eq!(world, "minecraft:overworld");
        assert_eq!(limit, 256);
        assert!(cursor.after_chunk_x.is_none() && cursor.after_lot_id.is_none());
    }

    #[test]
    fn viewport_query_defaults_its_limit() {
        let q: ViewportQuery = serde_json::from_value(json!({
            "min_chunk_x": -4, "max_chunk_x": 4, "min_chunk_z": -4, "max_chunk_z": 4
        }))
        .unwrap();
        assert_eq!(q.limit, 1000);
        assert_eq!(q.world, "minecraft:overworld");
    }

    #[test]
    fn a_state_filter_outside_the_domain_is_refused() {
        assert_eq!(state_filter(None).unwrap(), None);
        assert_eq!(state_filter(Some(4)).unwrap(), Some(LotState::Demolishing));
        assert_eq!(
            state_filter(Some(5)).unwrap_err().status(),
            StatusCode::BAD_REQUEST
        );
    }

    #[tokio::test]
    async fn a_refusal_over_the_price_answers_with_the_price() {
        let res = lot_error_response(LotError::PriceChanged {
            price_credits: 600,
            price_khash: 40,
        });
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = axum::body::to_bytes(res.into_body(), 4096).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], "price_changed");
        assert_eq!(
            (&body["price_credits"], &body["price_khash"]),
            (&json!(600), &json!(40))
        );
    }

    #[test]
    fn a_purchase_without_a_price_still_reads() {
        let body: PurchaseLotBody = serde_json::from_value(json!({
            "lot_id": "a_1", "idempotency_key": "d9000000-0000-4000-8000-000000000001"
        }))
        .unwrap();
        assert_eq!((body.expected_credits, body.expected_khash), (None, None));
    }

    #[test]
    fn lot_errors_map_to_their_statuses() {
        let cases = [
            (LotError::NotAuthenticated, StatusCode::UNAUTHORIZED),
            (LotError::LotNotOwned, StatusCode::FORBIDDEN),
            (LotError::LotNotFound, StatusCode::NOT_FOUND),
            (LotError::LotNotVacant, StatusCode::CONFLICT),
            (
                LotError::LotNotReady("lot a_1 is not in a buildable state (state=3)".into()),
                StatusCode::CONFLICT,
            ),
            (LotError::BuildsNotOpen, StatusCode::CONFLICT),
            (LotError::ReplayMismatch, StatusCode::CONFLICT),
            (LotError::InsufficientFunds, StatusCode::PAYMENT_REQUIRED),
            (
                LotError::InvalidArgument("x".into()),
                StatusCode::BAD_REQUEST,
            ),
            (
                LotError::NullArgument("x".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                LotError::Pool("down".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ];
        for (err, status) in cases {
            assert_eq!(lot_error_response(err).status(), status);
        }
    }
}
