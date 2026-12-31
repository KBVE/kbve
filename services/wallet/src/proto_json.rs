//! kbve.wallet.v1 answers: request text parsed into 400s, database JSON read as
//! the proto types it, drift reported as a 500.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use jiff::Timestamp;
use kbve_proto::enum_text::currency_kind;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::ledger::enum_value;
use crate::wallet::jedi_error_response;

pub(crate) fn invalid_argument(message: String) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "error": "invalid_argument", "message": message })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
pub(crate) fn parse_time(field: &str, text: &str) -> Result<Timestamp, Response> {
    text.parse::<Timestamp>()
        .map_err(|_| invalid_argument(format!("{field} must be an RFC 3339 time")))
}

#[allow(clippy::result_large_err)]
pub(crate) fn parse_cursor(field: &str, text: Option<&str>) -> Result<Option<Timestamp>, Response> {
    text.map(|t| parse_time(field, t)).transpose()
}

#[allow(clippy::result_large_err)]
pub(crate) fn parse_uuid(field: &str, text: &str) -> Result<Uuid, Response> {
    Uuid::parse_str(text).map_err(|_| invalid_argument(format!("{field} must be a UUID")))
}

/// Database JSON as the proto types it; a shape the proto lacks is drift.
pub(crate) fn from_json<T: DeserializeOwned>(
    what: &str,
    v: serde_json::Value,
) -> Result<T, JediError> {
    serde_json::from_value(v).map_err(|e| {
        JediError::Internal(std::borrow::Cow::Owned(format!(
            "{what} is not kbve.wallet.v1: {e}"
        )))
    })
}

pub(crate) fn currency(text: &str) -> Result<i32, JediError> {
    enum_value("currency", text.into(), currency_kind::value)
}

pub(crate) fn answer<T: serde::Serialize>(body: Result<T, JediError>) -> Response {
    match body {
        Ok(body) => Json(body).into_response(),
        Err(e) => jedi_error_response(e),
    }
}

/// The name of a request's enum value; 0 takes `default`, or is a 400 without one.
#[allow(clippy::result_large_err)]
pub(crate) fn named(
    field: &str,
    value: i32,
    name: fn(i32) -> Option<String>,
    default: Option<&str>,
) -> Result<String, Response> {
    match (value, default) {
        (0, Some(d)) => Ok(d.to_string()),
        (0, None) => Err(invalid_argument(format!("{field} is required"))),
        (v, _) => name(v).ok_or_else(|| invalid_argument(format!("{field} is unknown"))),
    }
}
