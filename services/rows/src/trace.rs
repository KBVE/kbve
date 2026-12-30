use axum::{extract::Request, middleware::Next, response::Response};
use tracing::{Instrument, info_span};
use uuid::Uuid;

/// Keeps the request line on whatever `RUST_LOG` sets for the rest.
pub const REQUEST_LOG: &str = "rows::trace=info";

/// Per-request span keyed by a fresh request_id so Vector/ClickHouse can correlate log lines.
/// The kubelet's probes are left out: they would outnumber the real requests.
pub async fn request_trace(req: Request, next: Next) -> Response {
    if matches!(req.uri().path(), "/health" | "/ready") {
        return next.run(req).await;
    }

    let request_id = Uuid::new_v4();
    let method = req.method().as_str();
    let path = req.uri().path();
    let customer = req
        .headers()
        .get("x-customerguid")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");

    let span = info_span!(
        "request",
        id = %request_id,
        %method,
        %path,
        %customer,
        status = tracing::field::Empty,
        latency_ms = tracing::field::Empty,
    );

    let start = std::time::Instant::now();
    let resp = next.run(req).instrument(span.clone()).await;

    let latency = start.elapsed().as_millis() as u64;
    span.record("status", resp.status().as_u16());
    span.record("latency_ms", latency);

    tracing::info!(
        parent: &span,
        status = resp.status().as_u16(),
        latency_ms = latency,
        "request completed"
    );

    resp
}

#[macro_export]
macro_rules! trace_err {
    ($result:expr, $context:expr) => {
        match $result {
            Ok(val) => Ok(val),
            Err(e) => {
                tracing::error!(error = %e, context = $context, "operation failed");
                Err(e)
            }
        }
    };
}

#[macro_export]
macro_rules! success_or_err {
    ($result:expr) => {
        match $result {
            Ok(_) => axum::Json($crate::error::SuccessResponse::ok()),
            Err(e) => {
                tracing::error!(error = %e, "handler error");
                axum::Json($crate::error::SuccessResponse::err(e.to_string()))
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, middleware::from_fn, routing::get};
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;
    use tracing::instrument::WithSubscriber;

    #[derive(Clone, Default)]
    struct Lines(Arc<Mutex<Vec<u8>>>);

    impl Write for Lines {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    async fn logged(path: &str) -> Vec<serde_json::Value> {
        let lines = Lines::default();
        let sink = lines.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::new("warn,tower_http=warn")
                    .add_directive(REQUEST_LOG.parse().unwrap()),
            )
            .json()
            .with_writer(move || sink.clone())
            .finish();
        let handler = || async {
            tracing::info!(target: "rows::rest", "chatter");
            "ok"
        };
        let app = Router::new()
            .route("/api/System/Status", get(handler))
            .route("/health", get(handler))
            .route("/ready", get(handler))
            .layer(from_fn(request_trace));
        let req = Request::builder().uri(path).body(Body::empty()).unwrap();
        app.oneshot(req).with_subscriber(subscriber).await.unwrap();
        let bytes = lines.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The fields jedi's `ROWS_REQUEST_FILTER` and its queries read.
    #[tokio::test]
    async fn the_request_line_is_written_under_warn_and_nothing_else_is() {
        let lines = logged("/api/System/Status").await;
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line = &lines[0];
        assert_eq!(line["target"], "rows::trace");
        assert_eq!(line["fields"]["message"], "request completed");
        assert_eq!(line["span"]["method"], "GET");
        assert_eq!(line["span"]["path"], "/api/System/Status");
        assert_eq!(line["span"]["status"], 200);
        assert!(line["span"]["latency_ms"].is_u64(), "{line}");
    }

    #[tokio::test]
    async fn probes_write_no_request_line() {
        assert!(logged("/health").await.is_empty());
        assert!(logged("/ready").await.is_empty());
    }
}
