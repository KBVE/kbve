use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use jedi::client_ip::extract_client_ip;
use serde_json::json;

use crate::error::ApiError;
use crate::queue::RowSender;
use crate::state::AppState;
use crate::telemetry::{
    ErrorBatch, ErrorEvent, PerfBatch, PerfEvent, PreparedRow, ProductBatch, ProductEvent,
};

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

fn client_ip(headers: &HeaderMap) -> String {
    extract_client_ip(headers).map_or_else(|| "unknown".into(), |ip| ip.to_string())
}

/// Constant-time string comparison so the token check can't be probed by timing.
fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Everything the three ingest routes do before they know what they are
/// ingesting: authenticate, rate-limit, and bound the batch. Factored out
/// because a guard that exists on two routes out of three is a hole, and three
/// copies of it is how that happens.
fn admit(app: &AppState, headers: &HeaderMap, batch_len: usize) -> Result<String, ApiError> {
    if let Some(expected) = &app.cfg.ingest_token {
        let provided = header_str(headers, "x-kbve-ingest");
        if !ct_eq(provided, expected) {
            metrics::counter!("metrics_ingest_rejected_total", "reason" => "unauthorized")
                .increment(1);
            return Err(ApiError::Unauthorized);
        }
    }

    let ip = client_ip(headers);
    if !app.allow_ip(&ip) {
        metrics::counter!("metrics_ingest_rejected_total", "reason" => "rate_limited_ip")
            .increment(1);
        return Err(ApiError::RateLimited);
    }
    if !app.allow_global() {
        metrics::counter!("metrics_ingest_rejected_total", "reason" => "rate_limited_global")
            .increment(1);
        return Err(ApiError::RateLimited);
    }
    if batch_len == 0 {
        return Err(ApiError::BadRequest("empty batch".into()));
    }
    if batch_len > app.cfg.max_batch {
        metrics::counter!("metrics_ingest_rejected_total", "reason" => "batch_too_large")
            .increment(1);
        return Err(ApiError::TooLarge(format!(
            "batch exceeds {} events",
            app.cfg.max_batch
        )));
    }
    Ok(header_str(headers, "user-agent").to_string())
}

/// Who is posting, as far as ingest can tell.
enum Caller {
    Anonymous,
    Service,
    User(String),
}

fn caller(app: &AppState, headers: &HeaderMap) -> Caller {
    let service = header_str(headers, "x-kbve-service");
    if let Some(expected) = &app.cfg.service_token {
        if ct_eq(service, expected) {
            return Caller::Service;
        }
    }
    let Some(auth) = &app.auth else {
        return Caller::Anonymous;
    };
    match auth.verify(headers) {
        // The anon key is a signed token too, and it is in every page that
        // talks to Supabase: only a signed-in user is somebody.
        Ok(claims) if claims.role == "authenticated" => Caller::User(claims.sub),
        _ => Caller::Anonymous,
    }
}

/// What an event says about where it came from.
trait Posted {
    fn project(&self) -> &str;
    fn user_id(&mut self) -> &mut Option<String>;
}

macro_rules! posted {
    ($($event:ty),*) => {$(
        impl Posted for $event {
            fn project(&self) -> &str {
                &self.project
            }
            fn user_id(&mut self) -> &mut Option<String> {
                &mut self.user_id
            }
        }
    )*};
}

posted!(ErrorEvent, PerfEvent, ProductEvent);

/// A batch for any of [`Config::auth_projects`](crate::config::Config) is
/// refused unless a signed-in user or a service posts it, and a user's events
/// are theirs by their token, whatever the body says. Every other project is
/// taken as before, without a token being looked at.
fn vouch<T: Posted>(app: &AppState, headers: &HeaderMap, events: &mut [T]) -> Result<(), ApiError> {
    let guarded = |event: &T| {
        let project = event.project().trim();
        app.cfg
            .auth_projects
            .iter()
            .any(|guarded| guarded == project)
    };
    if !events.iter().any(guarded) {
        return Ok(());
    }
    match caller(app, headers) {
        Caller::Anonymous => {
            metrics::counter!("metrics_ingest_rejected_total", "reason" => "unauthenticated")
                .increment(1);
            Err(ApiError::Unauthorized)
        }
        Caller::Service => Ok(()),
        Caller::User(sub) => {
            for event in events.iter_mut().filter(|event| guarded(event)) {
                *event.user_id() = Some(sub.clone());
            }
            Ok(())
        }
    }
}

/// Sanitize each event, cap it against its project's budget, and queue it.
/// `lens` labels the counters so a drop can be attributed to one pipeline
/// rather than to ingest in general.
fn enqueue<T, F>(
    app: &AppState,
    tx: &RowSender,
    events: Vec<T>,
    user_agent: &str,
    lens: &'static str,
    into_row: F,
) -> (u64, u64)
where
    F: Fn(T, &str) -> Option<PreparedRow>,
{
    let mut accepted = 0u64;
    let mut dropped = 0u64;
    for event in events {
        match into_row(event, user_agent) {
            Some(prepared) => {
                if !app.allow_project(&prepared.project) {
                    dropped += 1;
                    metrics::counter!("metrics_ingest_dropped_total", "reason" => "project_capped", "lens" => lens)
                        .increment(1);
                    continue;
                }
                if tx.try_send(prepared.line) {
                    accepted += 1;
                } else {
                    dropped += 1;
                    metrics::counter!("metrics_ingest_dropped_total", "reason" => "queue_full", "lens" => lens)
                        .increment(1);
                }
            }
            None => {
                dropped += 1;
                metrics::counter!("metrics_ingest_dropped_total", "reason" => "sanitized", "lens" => lens)
                    .increment(1);
            }
        }
    }
    if accepted > 0 {
        metrics::counter!("metrics_ingest_accepted_total", "lens" => lens).increment(accepted);
    }
    (accepted, dropped)
}

fn accepted_response(accepted: u64, dropped: u64) -> impl IntoResponse {
    (
        StatusCode::ACCEPTED,
        Json(json!({ "accepted": accepted, "dropped": dropped })),
    )
}

pub async fn ingest_errors(
    State(app): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut batch): Json<ErrorBatch>,
) -> Result<impl IntoResponse, ApiError> {
    let user_agent = admit(&app, &headers, batch.events.len())?;
    vouch(&app, &headers, &mut batch.events)?;
    let (accepted, dropped) = enqueue(
        &app,
        &app.sinks.errors,
        batch.events,
        &user_agent,
        "errors",
        |e, ua| e.into_row(ua),
    );
    Ok(accepted_response(accepted, dropped))
}

pub async fn ingest_perf(
    State(app): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut batch): Json<PerfBatch>,
) -> Result<impl IntoResponse, ApiError> {
    let user_agent = admit(&app, &headers, batch.events.len())?;
    vouch(&app, &headers, &mut batch.events)?;
    let (accepted, dropped) = enqueue(
        &app,
        &app.sinks.perf,
        batch.events,
        &user_agent,
        "perf",
        PerfEvent::into_row,
    );
    Ok(accepted_response(accepted, dropped))
}

pub async fn ingest_events(
    State(app): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut batch): Json<ProductBatch>,
) -> Result<impl IntoResponse, ApiError> {
    let user_agent = admit(&app, &headers, batch.events.len())?;
    vouch(&app, &headers, &mut batch.events)?;
    let (accepted, dropped) = enqueue(
        &app,
        &app.sinks.events,
        batch.events,
        &user_agent,
        "product",
        ProductEvent::into_row,
    );
    Ok(accepted_response(accepted, dropped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::queue::{Row, queue};
    use crate::state::Sinks;
    use jedi::state::sidecar::ClickHouseConfig;
    use std::sync::Arc;
    use tokio::sync::mpsc;
    use tower::ServiceExt;

    /// A router whose queues are held open by the returned receivers, so a test
    /// can read back exactly what ingest enqueued.
    fn harness(
        token: Option<&str>,
    ) -> (
        axum::Router,
        mpsc::Receiver<Row>,
        mpsc::Receiver<Row>,
        mpsc::Receiver<Row>,
    ) {
        let mut cfg = Config::from_env();
        cfg.ingest_token = token.map(str::to_string);
        harness_for(cfg, None)
    }

    fn harness_for(
        cfg: Config,
        auth: Option<crate::auth::StaffAuth>,
    ) -> (
        axum::Router,
        mpsc::Receiver<Row>,
        mpsc::Receiver<Row>,
        mpsc::Receiver<Row>,
    ) {
        let bytes = cfg.queue_max_bytes;
        let (errors, errors_rx) = queue(16, bytes);
        let (perf, perf_rx) = queue(16, bytes);
        let (events, events_rx) = queue(16, bytes);
        let state = Arc::new(crate::state::AppState::new(
            cfg,
            ClickHouseConfig {
                url: "http://127.0.0.1:1".to_string(),
                user: "test".to_string(),
                password: String::new(),
                database: "telemetry".to_string(),
            },
            Sinks {
                errors,
                perf,
                events,
            },
            auth,
        ));
        (crate::rest::router(state), errors_rx, perf_rx, events_rx)
    }

    async fn post(app: &axum::Router, path: &str, token: Option<&str>, body: &str) -> StatusCode {
        let mut req = axum::http::Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("x-kbve-ingest", t);
        }
        app.clone()
            .oneshot(req.body(axum::body::Body::from(body.to_string())).unwrap())
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn every_lens_enforces_the_ingest_token() {
        // The guard is shared by all three routes precisely so it cannot be
        // present on two of them and missing on the third.
        let (app, _e, _p, _v) = harness(Some("secret"));
        for (path, body) in [
            (
                "/api/v1/ingest/errors",
                r#"{"events":[{"project":"p","message":"m"}]}"#,
            ),
            (
                "/api/v1/ingest/perf",
                r#"{"events":[{"project":"p","metric":"lcp","value":1}]}"#,
            ),
            (
                "/api/v1/ingest/events",
                r#"{"events":[{"project":"p","name":"click"}]}"#,
            ),
        ] {
            assert_eq!(
                post(&app, path, None, body).await,
                StatusCode::UNAUTHORIZED,
                "{path}"
            );
            assert_eq!(
                post(&app, path, Some("wrong"), body).await,
                StatusCode::UNAUTHORIZED,
                "{path}"
            );
            assert_eq!(
                post(&app, path, Some("secret"), body).await,
                StatusCode::ACCEPTED,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn each_lens_queues_onto_its_own_sink() {
        // A row on the wrong queue would be inserted into the wrong table, which
        // fails the batch rather than the row.
        let (app, mut errors_rx, mut perf_rx, mut events_rx) = harness(None);
        assert_eq!(
            post(
                &app,
                "/api/v1/ingest/perf",
                None,
                r#"{"events":[{"project":"p","metric":"ttfb","value":12.5}]}"#
            )
            .await,
            StatusCode::ACCEPTED
        );
        let line = perf_rx.try_recv().expect("perf row queued");
        assert!(line.contains("\"metric\":\"ttfb\""));
        assert!(errors_rx.try_recv().is_err(), "nothing on the errors queue");
        assert!(
            events_rx.try_recv().is_err(),
            "nothing on the product queue"
        );
    }

    #[tokio::test]
    async fn ingest_answers_at_once_when_the_queue_is_out_of_bytes() {
        let mut cfg = Config::from_env();
        cfg.ingest_token = None;
        cfg.queue_max_bytes = 1;
        let (app, mut errors_rx, _p, _v) = harness_for(cfg, None);
        let sent = post(
            &app,
            "/api/v1/ingest/errors",
            None,
            r#"{"events":[{"project":"p","message":"m"}]}"#,
        );
        let status = tokio::time::timeout(std::time::Duration::from_secs(5), sent)
            .await
            .expect("a full queue must not hold the request");
        assert_eq!(status, StatusCode::ACCEPTED);
        assert!(errors_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_empty_batch_is_a_bad_request_on_every_lens() {
        let (app, _e, _p, _v) = harness(None);
        for path in [
            "/api/v1/ingest/errors",
            "/api/v1/ingest/perf",
            "/api/v1/ingest/events",
        ] {
            assert_eq!(
                post(&app, path, None, r#"{"events":[]}"#).await,
                StatusCode::BAD_REQUEST,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn a_sanitized_away_event_is_dropped_not_rejected() {
        // The batch was well-formed; the event inside it was not usable. That is
        // a 202 with dropped=1, not a 4xx -- the client cannot do anything about
        // it and retrying would not help.
        let (app, _e, mut perf_rx, _v) = harness(None);
        assert_eq!(
            post(
                &app,
                "/api/v1/ingest/perf",
                None,
                r#"{"events":[{"project":"p","metric":"nonsense","value":1}]}"#
            )
            .await,
            StatusCode::ACCEPTED
        );
        assert!(
            perf_rx.try_recv().is_err(),
            "an unknown metric must not be queued"
        );
    }

    fn hdrs(xff: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        if !xff.is_empty() {
            h.insert("x-forwarded-for", xff.parse().unwrap());
        }
        h
    }

    #[test]
    fn client_ip_is_the_gateways_peer() {
        assert_eq!(client_ip(&hdrs("1.1.1.1, 9.9.9.9, 8.8.8.8")), "8.8.8.8");
        assert_eq!(client_ip(&hdrs("")), "unknown");
    }

    #[test]
    fn cf_connecting_ip_counts_only_from_a_cloudflare_peer() {
        let mut h = hdrs("5.5.5.5");
        h.insert("cf-connecting-ip", "1.1.1.1".parse().unwrap());
        assert_eq!(client_ip(&h), "5.5.5.5");
        h.insert("x-forwarded-for", "9.9.9.9, 162.158.1.2".parse().unwrap());
        assert_eq!(client_ip(&h), "1.1.1.1");
    }

    #[test]
    fn ct_eq_matches_and_rejects() {
        assert!(ct_eq("secret-token", "secret-token"));
        assert!(!ct_eq("secret-token", "secret-toke"));
        assert!(!ct_eq("secret-token", "wrong"));
        assert!(!ct_eq("", "x"));
    }

    const SECRET: &str = "a-test-secret";
    const SERVICE: &str = "a-service-token";

    fn signed(role: &str, sub: &str) -> String {
        let exp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600;
        jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &json!({ "sub": sub, "role": role, "exp": exp }),
            &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap()
    }

    fn guarded() -> (
        axum::Router,
        mpsc::Receiver<Row>,
        mpsc::Receiver<Row>,
        mpsc::Receiver<Row>,
    ) {
        let mut cfg = Config::from_env();
        cfg.ingest_token = None;
        cfg.auth_projects = vec!["rareicon".to_string()];
        cfg.service_token = Some(SERVICE.to_string());
        harness_for(cfg, Some(crate::auth::StaffAuth::with_secret(SECRET)))
    }

    async fn post_as(
        app: &axum::Router,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> StatusCode {
        let mut req = axum::http::Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json");
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        app.clone()
            .oneshot(req.body(axum::body::Body::from(body.to_string())).unwrap())
            .await
            .unwrap()
            .status()
    }

    const LENSES: [(&str, &str); 3] = [
        (
            "/api/v1/ingest/errors",
            r#"{"events":[{"project":"rareicon","message":"m"}]}"#,
        ),
        (
            "/api/v1/ingest/perf",
            r#"{"events":[{"project":"rareicon","metric":"lcp","value":1}]}"#,
        ),
        (
            "/api/v1/ingest/events",
            r#"{"events":[{"project":"rareicon","name":"walker_halted"}]}"#,
        ),
    ];

    #[tokio::test]
    async fn a_guarded_project_takes_nothing_from_nobody() {
        let (app, _e, _p, _v) = guarded();
        let anon_key = format!("Bearer {}", signed("anon", "anon"));
        for (path, body) in LENSES {
            assert_eq!(
                post_as(&app, path, &[], body).await,
                StatusCode::UNAUTHORIZED,
                "{path}"
            );
            assert_eq!(
                post_as(&app, path, &[("authorization", &anon_key)], body).await,
                StatusCode::UNAUTHORIZED,
                "the anon key passed on {path}"
            );
            assert_eq!(
                post_as(&app, path, &[("x-kbve-service", "wrong")], body).await,
                StatusCode::UNAUTHORIZED,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn every_other_project_is_taken_as_before() {
        let (app, _e, _p, _v) = guarded();
        assert_eq!(
            post_as(
                &app,
                "/api/v1/ingest/events",
                &[],
                r#"{"events":[{"project":"kbve","name":"click"}]}"#
            )
            .await,
            StatusCode::ACCEPTED
        );
    }

    #[tokio::test]
    async fn a_signed_in_users_events_are_theirs_by_their_token() {
        let (app, _e, _p, mut events_rx) = guarded();
        let bearer = format!("Bearer {}", signed("authenticated", "user-1"));
        assert_eq!(
            post_as(
                &app,
                "/api/v1/ingest/events",
                &[("authorization", &bearer)],
                r#"{"events":[{"project":"rareicon","name":"walker_halted","user_id":"somebody-else"}]}"#
            )
            .await,
            StatusCode::ACCEPTED
        );
        let line = events_rx.try_recv().expect("the event was queued");
        assert!(line.contains(r#""user_id":"user-1""#), "{}", &*line);
    }

    #[tokio::test]
    async fn a_service_posts_as_nobody() {
        let (app, _e, _p, mut events_rx) = guarded();
        for (path, body) in LENSES {
            assert_eq!(
                post_as(&app, path, &[("x-kbve-service", SERVICE)], body).await,
                StatusCode::ACCEPTED,
                "{path}"
            );
        }
        let line = events_rx.try_recv().expect("the event was queued");
        assert!(line.contains(r#""user_id":"""#), "{}", &*line);
    }
}
