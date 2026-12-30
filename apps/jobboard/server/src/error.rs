use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use std::borrow::Cow;
use tokio_postgres::error::SqlState;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("unprocessable: {0}")]
    Unprocessable(String),
    #[error("database: {0}")]
    Database(#[from] jedi::entity::error::JediError),
    #[error("upstream: {0}")]
    Upstream(String),
    #[error("internal: {0}")]
    Internal(String),
}

impl ApiError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Unprocessable(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Upstream(_) => StatusCode::BAD_GATEWAY,
            Self::Database(_) | Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "NOT_FOUND",
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::Forbidden(_) => "FORBIDDEN",
            Self::BadRequest(_) => "BAD_REQUEST",
            Self::Conflict(_) => "CONFLICT",
            Self::Unprocessable(_) => "UNPROCESSABLE",
            Self::Database(_) => "DATABASE_ERROR",
            Self::Upstream(_) => "UPSTREAM_ERROR",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    fn client_message(&self) -> Cow<'static, str> {
        match self {
            Self::Database(e) => {
                tracing::error!(error = %e, "database error");
                Cow::Borrowed("database error")
            }
            other => Cow::Owned(other.to_string()),
        }
    }
}

#[derive(Serialize)]
struct ApiErrorBody<'a> {
    success: bool,
    code: &'a str,
    #[serde(rename = "errorMessage")]
    error_message: Cow<'a, str>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let code = self.code();
        let body = ApiErrorBody {
            success: false,
            code,
            error_message: self.client_message(),
        };
        (status, axum::Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<axum::Json<T>, ApiError>;

/// Map a postgres error to an ApiError. The full DB error (SQLSTATE, constraint,
/// detail) is logged server-side; the client gets a stable reason derived from
/// the SQLSTATE class and, for known constraints, a friendly message — never the
/// raw DB text or the offending values (which carry user data). Add a constraint
/// arm here when a new constraint should read as something other than its class
/// default.
pub fn pg_err(e: tokio_postgres::Error) -> ApiError {
    let Some(db) = e.as_db_error() else {
        // Connection/protocol failure — no SQLSTATE to classify.
        tracing::error!(error = %e, "postgres error (no db detail)");
        return ApiError::Internal("database error".into());
    };

    let sqlstate = db.code();
    let constraint = db.constraint().unwrap_or("");
    tracing::error!(
        sqlstate = sqlstate.code(),
        constraint = constraint,
        table = db.table().unwrap_or(""),
        detail = db.detail().unwrap_or(""),
        message = db.message(),
        "postgres query error",
    );

    // Constraint-specific friendly messages (preferred over the class default).
    match constraint {
        "jobboard_member_applications_one_pending_uq" => {
            return ApiError::Conflict("you already have a pending application".into());
        }
        "member_applications_user_id_fkey" => {
            return ApiError::Unprocessable(
                "your account is not provisioned on this service yet".into(),
            );
        }
        "member_application_verticals_vertical_id_fkey" => {
            return ApiError::Unprocessable("a selected vertical does not exist".into());
        }
        "member_applications_profile_draft_valid_ck"
        | "talent_profiles_links_valid_ck"
        | "talent_profiles_bio_len_ck"
        | "talent_profiles_location_len_ck" => {
            return ApiError::BadRequest("profile details failed validation".into());
        }
        _ => {}
    }

    // SQLSTATE-class defaults for anything not named above.
    match *sqlstate {
        SqlState::UNIQUE_VIOLATION => ApiError::Conflict("that record already exists".into()),
        SqlState::FOREIGN_KEY_VIOLATION => {
            ApiError::Unprocessable("a referenced record was not found".into())
        }
        SqlState::CHECK_VIOLATION => {
            ApiError::BadRequest("a field failed a validation rule".into())
        }
        SqlState::NOT_NULL_VIOLATION => ApiError::BadRequest("a required field was missing".into()),
        SqlState::STRING_DATA_RIGHT_TRUNCATION => {
            ApiError::BadRequest("a field was too long".into())
        }
        SqlState::INVALID_DATETIME_FORMAT | SqlState::DATETIME_FIELD_OVERFLOW => {
            ApiError::BadRequest("a date was not understood".into())
        }
        SqlState::INSUFFICIENT_PRIVILEGE => ApiError::Forbidden("not permitted".into()),
        _ => ApiError::Internal("database error".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn body_of(err: ApiError) -> serde_json::Value {
        let response = err.into_response();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn every_variant_has_a_status_and_a_code() {
        let cases = [
            (
                ApiError::NotFound("x".into()),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                ApiError::Unauthorized("x".into()),
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
            ),
            (
                ApiError::Forbidden("x".into()),
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
            ),
            (
                ApiError::BadRequest("x".into()),
                StatusCode::BAD_REQUEST,
                "BAD_REQUEST",
            ),
            (
                ApiError::Conflict("x".into()),
                StatusCode::CONFLICT,
                "CONFLICT",
            ),
            (
                ApiError::Unprocessable("x".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
                "UNPROCESSABLE",
            ),
            (
                ApiError::Upstream("x".into()),
                StatusCode::BAD_GATEWAY,
                "UPSTREAM_ERROR",
            ),
            (
                ApiError::Internal("x".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
            ),
        ];

        for (err, status, code) in cases {
            assert_eq!(err.status(), status, "status for {code}");
            assert_eq!(err.code(), code);
        }
    }

    /// The response the SPA parses: `success: false`, a stable machine code,
    /// and the message under the camelCase key.
    #[tokio::test]
    async fn the_error_body_carries_success_code_and_message() {
        let body = body_of(ApiError::BadRequest("title is required".into())).await;

        assert_eq!(body["success"], serde_json::json!(false));
        assert_eq!(body["code"], "BAD_REQUEST");
        assert_eq!(body["errorMessage"], "bad request: title is required");
        assert!(body.get("error_message").is_none());
    }

    /// A database error is logged in full server-side and told to the client as
    /// three words. SQLSTATEs, constraint names and the offending values -- which
    /// are user data -- must never reach the response.
    #[tokio::test]
    async fn a_database_error_is_not_described_to_the_client() {
        let leaky = jedi::entity::error::JediError::Database(
            "duplicate key value violates unique constraint \
             \"talent_profiles_user_id_key\" DETAIL: Key (email)=(someone@example.com) exists"
                .into(),
        );
        let err = ApiError::Database(leaky);

        assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(err.code(), "DATABASE_ERROR");

        let body = body_of(err).await;
        assert_eq!(body["errorMessage"], "database error");
        let rendered = body.to_string();
        assert!(!rendered.contains("talent_profiles_user_id_key"));
        assert!(!rendered.contains("example.com"));
    }

    /// Every other variant does show its message: those are written for the
    /// caller, and the SPA renders them.
    #[tokio::test]
    async fn the_other_variants_say_what_went_wrong() {
        let body = body_of(ApiError::Conflict("you already applied".into())).await;

        assert!(
            body["errorMessage"]
                .as_str()
                .unwrap()
                .contains("you already applied")
        );
    }
}
