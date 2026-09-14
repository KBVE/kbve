use std::{sync::OnceLock, time::Duration};

use axum::{
    Json, Router,
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::Response,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::{info, warn};

#[derive(Deserialize)]
pub struct HookRequest {
    pub context: Context,
    #[serde(default)]
    pub envelope: Option<Envelope>,
    #[serde(default)]
    pub message: Option<Message>,
}

#[derive(Deserialize)]
pub struct Context {
    pub stage: String,
}

#[derive(Deserialize)]
pub struct Envelope {
    pub from: Address,
    pub to: Vec<Address>,
}

#[derive(Deserialize)]
pub struct Address {
    pub address: String,
}

#[derive(Deserialize)]
pub struct Message {
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    pub contents: String,
}

pub fn router() -> Router {
    Router::new()
        .route("/hooks/stalwart", post(stalwart_hook))
        .layer(
            tower::ServiceBuilder::new()
                .layer(
                    tower_http::trace::TraceLayer::new_for_http().make_span_with(
                        tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
                    ),
                )
                .layer(axum::middleware::from_fn(hook_auth))
                .layer(tower_http::timeout::TimeoutLayer::with_status_code(
                    axum::http::StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(30),
                ))
                // `Json` enforces axum's own 2 MiB `DefaultBodyLimit` before the
                // layer below is ever consulted, so the 32 MiB this route asks
                // for only takes effect once that is out of the way. Disabling
                // it does not uncap anything: `RequestBodyLimitLayer` is then
                // the single limit, and it is the explicit one.
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(tower_http::limit::RequestBodyLimitLayer::new(
                    32 * 1024 * 1024,
                )),
        )
}

async fn hook_auth(request: Request, next: Next) -> Result<Response, StatusCode> {
    match bearer_authorized(request.headers()) {
        None => {
            warn!("STALWART_HOOK_SECRET not configured — refusing hook call");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
        Some(false) => Err(StatusCode::UNAUTHORIZED),
        Some(true) => Ok(next.run(request).await),
    }
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client")
    })
}

fn accept() -> Json<Value> {
    Json(json!({ "action": "accept" }))
}

fn discard() -> Json<Value> {
    Json(json!({ "action": "discard" }))
}

fn reject(status: u16, message: &str) -> Json<Value> {
    Json(json!({
        "action": "reject",
        "response": { "status": status, "message": message }
    }))
}

/// The 550 this service hands back names the domain the message was actually
/// addressed to. herbmail-api hard-coded `herbmail.com`; mail is shared across
/// domains, so a wrong name in the bounce would mislead the sending MTA.
fn no_such_user(recipients: &[&str]) -> String {
    match recipients
        .iter()
        .find_map(|r| r.rsplit_once('@'))
        .map(|(_, domain)| domain.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
    {
        Some(domain) => format!("no such user at {domain}"),
        None => "no such user".to_string(),
    }
}

/// Constant-time comparison so the hook secret cannot be probed by timing.
/// `==` on `&str` short-circuits at the first differing byte, which leaks the
/// length of the matching prefix one request at a time.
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

fn bearer_authorized(headers: &HeaderMap) -> Option<bool> {
    let secret = std::env::var("STALWART_HOOK_SECRET").ok()?;
    if secret.is_empty() {
        return None;
    }
    let expected = format!("Bearer {secret}");
    Some(
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map(|v| ct_eq(v, &expected))
            .unwrap_or(false),
    )
}

fn subject_of(message: &Message) -> Option<String> {
    message
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("subject"))
        .map(|(_, value)| value.trim().to_string())
}

async fn stalwart_hook(Json(req): Json<HookRequest>) -> Result<Json<Value>, StatusCode> {
    if req.context.stage != "data" {
        return Ok(accept());
    }

    let (Some(envelope), Some(message)) = (req.envelope, req.message) else {
        warn!("data-stage hook without envelope/message");
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    };

    let supabase_url = std::env::var("SUPABASE_URL").map_err(|_| {
        warn!("SUPABASE_URL not configured");
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let service_key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").map_err(|_| {
        warn!("SUPABASE_SERVICE_ROLE_KEY not configured");
        StatusCode::SERVICE_UNAVAILABLE
    })?;

    let recipients: Vec<&str> = envelope.to.iter().map(|a| a.address.as_str()).collect();
    let payload = json!({
        "p_from": envelope.from.address,
        "p_recipients": recipients,
        "p_subject": subject_of(&message),
        "p_body": message.contents,
        "p_headers": message.headers,
    });

    let result = http_client()
        .post(format!("{supabase_url}/rest/v1/rpc/stalwart_ingest"))
        .header("apikey", &service_key)
        .bearer_auth(&service_key)
        .json(&payload)
        .send()
        .await
        .and_then(|r| r.error_for_status());

    let response = match result {
        Ok(r) => r,
        Err(e) => {
            warn!(error = %e, "stalwart_ingest rpc failed");
            return Err(StatusCode::BAD_GATEWAY);
        }
    };

    let verdict: Value = response.json().await.map_err(|e| {
        warn!(error = %e, "stalwart_ingest rpc returned invalid json");
        StatusCode::BAD_GATEWAY
    })?;

    let accepted = verdict
        .get("accepted")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let rejected = verdict
        .get("rejected")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);

    info!(accepted, rejected, "stalwart hook ingested message");

    if accepted > 0 {
        Ok(discard())
    } else {
        Ok(reject(550, &no_such_user(&recipients)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn data_stage_body() -> String {
        serde_json::json!({
            "context": { "stage": "data" },
            "envelope": {
                "from": { "address": "someone@example.com" },
                "to": [{ "address": "h0lybyte@herbmail.com" }]
            },
            "message": {
                "headers": [["Subject", "hello"]],
                "contents": "Subject: hello\r\n\r\nhi",
                "size": 24
            }
        })
        .to_string()
    }

    #[test]
    fn ct_eq_matches_and_rejects() {
        assert!(ct_eq("Bearer hunter2", "Bearer hunter2"));
        assert!(!ct_eq("Bearer hunter2", "Bearer hunter3"));
        // A shared prefix must not read as a match; that is the whole point.
        assert!(!ct_eq("Bearer hunter", "Bearer hunter2"));
        assert!(!ct_eq("", "Bearer hunter2"));
        assert!(ct_eq("", ""));
    }

    #[test]
    #[serial_test::serial]
    fn bearer_authorized_distinguishes_unset_from_wrong() {
        unsafe { std::env::remove_var("STALWART_HOOK_SECRET") };
        let mut headers = HeaderMap::new();
        // Unset -> None, which the middleware turns into 503 rather than 401:
        // a misconfigured service must not read as a failed credential.
        assert_eq!(bearer_authorized(&headers), None);

        unsafe { std::env::set_var("STALWART_HOOK_SECRET", "hunter2") };
        assert_eq!(bearer_authorized(&headers), Some(false));

        headers.insert(header::AUTHORIZATION, "Bearer wrong".parse().unwrap());
        assert_eq!(bearer_authorized(&headers), Some(false));

        headers.insert(header::AUTHORIZATION, "Bearer hunter2".parse().unwrap());
        assert_eq!(bearer_authorized(&headers), Some(true));

        unsafe { std::env::remove_var("STALWART_HOOK_SECRET") };
    }

    #[test]
    fn the_bounce_names_the_domain_the_message_was_addressed_to() {
        assert_eq!(
            no_such_user(&["h0lybyte@HerbMail.com"]),
            "no such user at herbmail.com"
        );
        assert_eq!(
            no_such_user(&["someone@kbve.com", "other@herbmail.com"]),
            "no such user at kbve.com"
        );
    }

    #[test]
    fn an_address_without_a_domain_falls_back_to_the_bare_bounce() {
        assert_eq!(no_such_user(&[]), "no such user");
        assert_eq!(no_such_user(&["postmaster"]), "no such user");
        assert_eq!(no_such_user(&["postmaster@"]), "no such user");
    }

    fn request(auth: Option<&str>, body: String) -> axum::http::Request<Body> {
        let mut builder = axum::http::Request::builder()
            .method("POST")
            .uri("/hooks/stalwart")
            .header("content-type", "application/json");
        if let Some(auth) = auth {
            builder = builder.header("authorization", auth);
        }
        builder.body(Body::from(body)).unwrap()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn rejects_without_secret_configured() {
        std::env::remove_var("STALWART_HOOK_SECRET");
        let response = router()
            .oneshot(request(None, data_stage_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn rejects_bad_bearer() {
        std::env::set_var("STALWART_HOOK_SECRET", "right-secret");
        let response = router()
            .oneshot(request(Some("Bearer wrong-secret"), data_stage_body()))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        std::env::remove_var("STALWART_HOOK_SECRET");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn accepts_non_data_stage() {
        std::env::set_var("STALWART_HOOK_SECRET", "s3cret");
        let body = serde_json::json!({ "context": { "stage": "rcpt" } }).to_string();
        let response = router()
            .oneshot(request(Some("Bearer s3cret"), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["action"], "accept");
        std::env::remove_var("STALWART_HOOK_SECRET");
    }
}
