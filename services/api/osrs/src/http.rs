use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;

use crate::prices::{PRICE_STALE, Prices};

pub fn router(prices: Arc<Prices>) -> Router {
    let middleware = tower::ServiceBuilder::new()
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .layer(axum::error_handling::HandleErrorLayer::new(
            |_: tower::BoxError| async { StatusCode::SERVICE_UNAVAILABLE },
        ))
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(4096))
        .timeout(Duration::from_secs(5));

    Router::new()
        .route("/api/v1/osrs/{item}", get(item))
        .route("/health", get(health))
        .with_state(prices)
        .layer(middleware)
}

/// Ready once the mapping and a price table have loaded. A stale table stays
/// ready, since the one replica still answers, and says so in the body.
async fn health(State(prices): State<Arc<Prices>>) -> Response {
    match (prices.catalog(), prices.price_age()) {
        (Some(_), Some(age)) if age > PRICE_STALE => {
            format!("OK stale prices {}s old", age.as_secs()).into_response()
        }
        (Some(_), Some(_)) => "OK".into_response(),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "warming up").into_response(),
    }
}

async fn item(State(prices): State<Arc<Prices>>, Path(query): Path<String>) -> Response {
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    let Some(catalog) = prices.catalog() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            no_store,
            Json(json!({ "error": "OSRS cache is warming up, retry shortly" })),
        )
            .into_response();
    };
    let Some(item) = catalog.find(&query) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Item not found", "query": query })),
        )
            .into_response();
    };
    let Some(age) = prices.price_age() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            no_store,
            Json(json!({ "error": "OSRS prices are warming up, retry shortly" })),
        )
            .into_response();
    };

    let p = prices.price(item.id);
    let avg = match (p.high, p.low) {
        (Some(h), Some(l)) => Some((h + l) / 2),
        (h, l) => h.or(l),
    };
    let cache = if age > PRICE_STALE {
        "no-store"
    } else {
        "public, max-age=30, stale-while-revalidate=30"
    };
    (
        [
            (header::CACHE_CONTROL, cache.to_string()),
            (
                header::HeaderName::from_static("x-prices-age"),
                age.as_secs().to_string(),
            ),
        ],
        Json(json!({
            "id": item.id,
            "name": item.name,
            "high": p.high,
            "low": p.low,
            "avg": avg,
            "high_time": p.high_time,
            "low_time": p.low_time,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::{Catalog, Item, Price};
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use std::collections::HashMap;
    use tower::ServiceExt;

    /// The order every service's router uses: over the shared limit a request
    /// is turned away at once, on any route, instead of queueing unbounded.
    #[tokio::test]
    async fn over_the_shared_limit_a_request_is_shed_at_once() {
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let started_tx = Arc::new(std::sync::Mutex::new(Some(started_tx)));
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let release_rx = Arc::new(std::sync::Mutex::new(Some(release_rx)));
        let app = Router::new()
            .route(
                "/slow",
                axum::routing::get(move || {
                    let started = started_tx.lock().unwrap().take();
                    let release = release_rx.lock().unwrap().take();
                    async move {
                        if let Some(s) = started {
                            let _ = s.send(());
                        }
                        if let Some(r) = release {
                            let _ = r.await;
                        }
                        "done"
                    }
                }),
            )
            .route("/fast", axum::routing::get(|| async { "fast" }))
            .layer(
                tower::ServiceBuilder::new()
                    .layer(axum::error_handling::HandleErrorLayer::new(
                        |_: tower::BoxError| async { StatusCode::SERVICE_UNAVAILABLE },
                    ))
                    .load_shed()
                    .layer(tower::limit::GlobalConcurrencyLimitLayer::new(1))
                    .timeout(Duration::from_secs(5)),
            );

        let held = tokio::spawn(
            app.clone()
                .oneshot(Request::get("/slow").body(Body::empty()).unwrap()),
        );
        started_rx.await.unwrap();
        let shed = tokio::time::timeout(
            Duration::from_secs(1),
            app.clone()
                .oneshot(Request::get("/fast").body(Body::empty()).unwrap()),
        )
        .await
        .expect("a request over the limit waited instead of being shed")
        .unwrap();
        assert_eq!(shed.status(), StatusCode::SERVICE_UNAVAILABLE);
        release_tx.send(()).unwrap();
        assert_eq!(held.await.unwrap().unwrap().status(), StatusCode::OK);
    }

    async fn fetch(prices: Arc<Prices>, uri: &str) -> (StatusCode, String, String) {
        let res = router(prices)
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let cache = res
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|v| v.to_str().unwrap().to_string())
            .unwrap_or_default();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, cache, String::from_utf8(bytes.to_vec()).unwrap())
    }

    async fn get(prices: Arc<Prices>, uri: &str) -> (StatusCode, serde_json::Value) {
        let (status, _, body) = fetch(prices, uri).await;
        (
            status,
            serde_json::from_str(&body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn whip() -> Arc<Prices> {
        let prices = Arc::new(Prices::default());
        prices.set_catalog(Catalog::new(vec![Item {
            id: 4151,
            name: "Abyssal whip".into(),
        }]));
        prices
    }

    fn whip_price() -> HashMap<u32, Price> {
        HashMap::from([(
            4151,
            Price {
                high: Some(10),
                high_time: Some(1),
                low: Some(6),
                low_time: Some(2),
            },
        )])
    }

    #[tokio::test]
    async fn no_price_table_is_an_uncached_503_and_not_ready() {
        let prices = whip();
        let (status, cache, _) = fetch(prices.clone(), "/api/v1/osrs/4151").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(cache, "no-store");
        assert_eq!(
            get(prices, "/health").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn a_stale_price_table_is_served_uncached_and_reported() {
        let prices = whip();
        prices.set_latest_at(
            whip_price(),
            std::time::Instant::now() - PRICE_STALE - Duration::from_secs(1),
        );
        let (status, cache, _) = fetch(prices.clone(), "/api/v1/osrs/4151").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache, "no-store");
        let (status, _, body) = fetch(prices.clone(), "/health").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.starts_with("OK stale"), "{body}");

        prices.set_latest(whip_price());
        let (_, cache, _) = fetch(prices.clone(), "/api/v1/osrs/4151").await;
        assert!(cache.starts_with("public"), "{cache}");
        assert_eq!(fetch(prices, "/health").await.2, "OK");
    }

    #[tokio::test]
    async fn warming_up_is_503_not_404() {
        let prices = Arc::new(Prices::default());
        assert_eq!(
            get(prices.clone(), "/api/v1/osrs/4151").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            get(prices, "/health").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn answers_in_axum_kbves_shape() {
        let prices = whip();
        prices.set_latest(whip_price());

        let (status, body) = get(prices.clone(), "/api/v1/osrs/abyssal-whip").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({"id":4151,"name":"Abyssal whip","high":10,"low":6,"avg":8,"high_time":1,"low_time":2})
        );
        assert_eq!(
            get(prices, "/api/v1/osrs/nope").await.0,
            StatusCode::NOT_FOUND
        );
    }
}
