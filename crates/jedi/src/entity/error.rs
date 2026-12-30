use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
#[cfg(feature = "postgres")]
use bb8::ErrorSink;
#[cfg(feature = "valkey")]
use fred::error::Error as RedisError;
use serde::Serialize;
use std::borrow::Cow;
use thiserror::Error;
use tower::BoxError;

#[derive(Debug, Error)]
pub enum JediError {
    #[error("Request timed out")]
    Timeout,

    #[error("Internal error: {0}")]
    Internal(Cow<'static, str>),

    #[error("Parse error: {0}")]
    Parse(String),

    #[error("Resource not found")]
    NotFound,

    #[error("Bad request: {0}")]
    BadRequest(String),

    #[error("Unauthorized")]
    Unauthorized,

    #[error("Forbidden")]
    Forbidden,

    #[error("Database error: {0}")]
    Database(Cow<'static, str>),

    #[error("gRPC error: {0}")]
    Grpc(String),

    #[error("Redirect to stream parsing")]
    RedirectToStream(Vec<u8>, Option<[u8; 16]>),
}

/// All a client is told of `Internal` and `Database`; the detail is only logged.
const INTERNAL_MESSAGE: &str = "Internal error";

#[derive(Serialize, Debug)]
#[serde(rename_all = "snake_case")]
pub struct ErrorResponse {
    error: String,
}

#[derive(Clone, Debug)]
pub struct JediErrorSink;

impl IntoResponse for JediError {
    fn into_response(self) -> Response {
        if matches!(self, JediError::Internal(_) | JediError::Database(_)) {
            tracing::error!("Server error occurred: {}", self);
        }

        let status = match &self {
            JediError::Timeout => StatusCode::REQUEST_TIMEOUT,
            JediError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
            JediError::NotFound => StatusCode::NOT_FOUND,
            JediError::BadRequest(_) => StatusCode::BAD_REQUEST,
            JediError::Unauthorized => StatusCode::UNAUTHORIZED,
            JediError::Forbidden => StatusCode::FORBIDDEN,
            JediError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
            JediError::Grpc(_) => StatusCode::BAD_GATEWAY,
            JediError::Parse(_) => StatusCode::BAD_REQUEST,
            JediError::RedirectToStream(_, _) => {
                tracing::error!(
                    "BUG: RedirectToStream leaked into HTTP! This should never happen."
                );
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };

        let error = match &self {
            JediError::Internal(_) | JediError::Database(_) => INTERNAL_MESSAGE.to_string(),
            _ => self.to_string(),
        };
        let body = Json(ErrorResponse { error });

        (status, body).into_response()
    }
}

impl From<std::io::Error> for JediError {
    fn from(err: std::io::Error) -> Self {
        JediError::Internal(Cow::Owned(err.to_string()))
    }
}

#[cfg(feature = "postgres")]
impl From<tokio_postgres::Error> for JediError {
    fn from(err: tokio_postgres::Error) -> Self {
        JediError::Database(Cow::Owned(err.to_string()))
    }
}

#[cfg(feature = "grpc")]
impl From<JediError> for tonic::Status {
    fn from(err: JediError) -> tonic::Status {
        if matches!(err, JediError::Internal(_) | JediError::Database(_)) {
            tracing::error!("Server error occurred: {}", err);
        }

        match err {
            JediError::Timeout => tonic::Status::deadline_exceeded(err.to_string()),
            JediError::Internal(_) => tonic::Status::internal(INTERNAL_MESSAGE),
            JediError::NotFound => tonic::Status::not_found(err.to_string()),
            JediError::BadRequest(_) => tonic::Status::invalid_argument(err.to_string()),
            JediError::Unauthorized => tonic::Status::unauthenticated(err.to_string()),
            JediError::Forbidden => tonic::Status::permission_denied(err.to_string()),
            JediError::Database(_) => tonic::Status::unavailable(INTERNAL_MESSAGE),
            JediError::Grpc(_) => tonic::Status::unknown(err.to_string()),
            JediError::Parse(_) => tonic::Status::internal(err.to_string()),
            JediError::RedirectToStream(_, _) => {
                tonic::Status::internal("BUG: RedirectToStream should not reach gRPC".to_string())
            }
        }
    }
}

#[cfg(feature = "grpc")]
impl From<tonic::Status> for JediError {
    fn from(status: tonic::Status) -> Self {
        JediError::Grpc(status.to_string())
    }
}

impl From<&'static str> for JediError {
    fn from(msg: &'static str) -> Self {
        JediError::Internal(Cow::Borrowed(msg))
    }
}

impl From<BoxError> for JediError {
    fn from(err: BoxError) -> Self {
        if err.is::<tower::timeout::error::Elapsed>() {
            JediError::Timeout
        } else {
            JediError::Internal(Cow::Owned(err.to_string()))
        }
    }
}

#[cfg(feature = "postgres")]
impl<T: std::fmt::Display> From<bb8::RunError<T>> for JediError {
    fn from(err: bb8::RunError<T>) -> Self {
        match &err {
            bb8::RunError::TimedOut => tracing::warn!("bb8 pool timeout"),
            bb8::RunError::User(e) => tracing::error!("bb8 user error: {}", e),
        }

        match err {
            bb8::RunError::TimedOut => JediError::Timeout,
            bb8::RunError::User(inner) => {
                JediError::Database(Cow::Owned(format!("bb8 pool error: {}", inner)))
            }
        }
    }
}

impl From<serde_json::Error> for JediError {
    fn from(err: serde_json::Error) -> Self {
        JediError::Parse(format!("JSON error: {}", err))
    }
}

impl From<flexbuffers::ReaderError> for JediError {
    fn from(err: flexbuffers::ReaderError) -> Self {
        JediError::Parse(format!("Flexbuffer error: {}", err))
    }
}

#[cfg(feature = "valkey")]
impl From<RedisError> for JediError {
    fn from(err: RedisError) -> Self {
        JediError::Database(Cow::Owned(format!("Redis error: {}", err)))
    }
}

#[cfg(feature = "clickhouse")]
impl From<clickhouse::error::Error> for JediError {
    fn from(err: clickhouse::error::Error) -> Self {
        JediError::Database(Cow::Owned(format!("ClickHouse error: {}", err)))
    }
}

#[cfg(feature = "postgres")]
impl<E: std::fmt::Display + Send + Sync + 'static> ErrorSink<E> for JediErrorSink {
    fn sink(&self, error: E) {
        let err = JediError::Database(Cow::Owned(format!("bb8 async error: {}", error)));
        tracing::error!("bb8 error sink captured: {}", err);
        // TODO: push to metrics, Sentry, etc.
    }

    fn boxed_clone(&self) -> Box<dyn ErrorSink<E>> {
        Box::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn internal_and_database_details_stay_out_of_the_answer() {
        for error in [
            JediError::Internal("some detail".into()),
            JediError::Database("some detail".into()),
        ] {
            let response = error.into_response();
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(&body[..], br#"{"error":"Internal error"}"#);
        }
    }

    #[cfg(feature = "grpc")]
    #[test]
    fn internal_and_database_details_stay_out_of_the_grpc_status() {
        for (error, code) in [
            (
                JediError::Internal("some detail".into()),
                tonic::Code::Internal,
            ),
            (
                JediError::Database("some detail".into()),
                tonic::Code::Unavailable,
            ),
        ] {
            let status = tonic::Status::from(error);
            assert_eq!(status.code(), code);
            assert_eq!(status.message(), INTERNAL_MESSAGE);
        }
    }
}
