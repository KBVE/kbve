use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, header},
    routing::{get, post},
};
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::state::AppState;
use crate::{contracts, deployments, ledger, market, pod, referral, store, topup, wallet};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub fn router(state: Arc<AppState>) -> Router {
    let max_inflight = std::thread::available_parallelism().map_or(1, |n| n.get()) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(tower_http::cors::CorsLayer::permissive())
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(axum::error_handling::HandleErrorLayer::new(
            |err: tower::BoxError| async move {
                if err.is::<tower::timeout::error::Elapsed>() {
                    (StatusCode::REQUEST_TIMEOUT, "request timed out")
                } else if err.is::<tower::load_shed::error::Overloaded>() {
                    (StatusCode::SERVICE_UNAVAILABLE, "service overloaded")
                } else {
                    tracing::warn!(error = %err, "middleware error");
                    (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
                }
            },
        ))
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        .timeout(REQUEST_TIMEOUT)
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    Router::new()
        .route("/health", get(health))
        .route("/api/v1/wallet/me/balance", get(wallet::me_balance))
        .route("/api/v1/wallet/me/coupons", get(wallet::me_coupons))
        .route("/api/v1/wallet/me/ledger", get(ledger::me_ledger))
        .route(
            "/api/v1/wallet/me/deployments",
            get(deployments::me_deployments),
        )
        .route(
            "/api/v1/wallet/me/deployments/stats",
            get(deployments::me_deployment_stats),
        )
        .route(
            "/dashboard/firecracker/deployments",
            get(deployments::staff::deployments),
        )
        .route(
            "/dashboard/firecracker/stats",
            get(deployments::staff::stats),
        )
        .route(
            "/api/v1/wallet/me/redeem-coupon",
            post(wallet::me_redeem_coupon),
        )
        .route("/api/v1/referral/{handle}", get(referral::redirect_default))
        .route(
            "/api/v1/referral/{handle}/{slug}",
            get(referral::redirect_slug),
        )
        .route("/referral/{handle}", get(referral::redirect_default))
        .route("/referral/{handle}/", get(referral::redirect_default))
        .route("/referral/{handle}/{slug}", get(referral::redirect_slug))
        .route("/referral/{handle}/{slug}/", get(referral::redirect_slug))
        .route(
            "/api/v1/referral/{handle}/",
            get(referral::redirect_default),
        )
        .route(
            "/api/v1/referral/{handle}/{slug}/",
            get(referral::redirect_slug),
        )
        .route(
            "/api/v1/referral/me/targets",
            get(referral::me_list_targets),
        )
        .route("/api/v1/referral/me/stats", get(referral::me_stats))
        .route(
            "/api/v1/referral/me/targets/{slug}/enable",
            post(referral::me_enable_target),
        )
        .route(
            "/api/v1/referral/me/targets/{slug}/disable",
            post(referral::me_disable_target),
        )
        .route(
            "/api/v1/referral/me/targets/{slug}/set-default",
            post(referral::me_set_default),
        )
        .route(
            "/api/v1/wallet/service/balance/{user_id}",
            get(wallet::service_balance),
        )
        .route(
            "/api/v1/wallet/service/credit",
            post(wallet::service_credit),
        )
        .route(
            "/api/v1/wallet/service/credit-user",
            post(wallet::service_credit_user),
        )
        .route("/api/v1/wallet/service/debit", post(wallet::service_debit))
        .route(
            "/api/v1/wallet/service/debit-discord",
            post(wallet::service_debit_discord),
        )
        .route(
            "/api/v1/wallet/service/balance-discord",
            post(wallet::service_balance_discord),
        )
        .route(
            "/api/v1/wallet/service/transfer",
            post(wallet::service_transfer),
        )
        .route(
            "/api/v1/wallet/service/redeem-coupon",
            post(wallet::service_redeem_coupon),
        )
        .route(
            "/api/v1/wallet/service/revoke-coupon",
            post(wallet::service_revoke_coupon),
        )
        .route(
            "/api/v1/wallet/service/verify-balance/{account_id}",
            get(wallet::service_verify_balance),
        )
        .route(
            "/api/v1/market/listings",
            get(market::list_active).post(market::create_listing),
        )
        .route(
            "/api/v1/market/listings/{listing_id}",
            get(market::listing_detail),
        )
        .route(
            "/api/v1/market/listings/{listing_id}/bid",
            post(market::place_bid),
        )
        .route(
            "/api/v1/market/listings/{listing_id}/buy-now",
            post(market::buy_now),
        )
        .route(
            "/api/v1/market/listings/{listing_id}/cancel",
            post(market::cancel_listing),
        )
        .route("/api/v1/market/me/listings", get(market::me_listings))
        .route("/api/v1/market/me/bids", get(market::me_bids))
        .route("/api/v1/contracts", post(contracts::propose))
        .route("/api/v1/contracts/me", get(contracts::list_mine))
        .route("/api/v1/contracts/{id}", get(contracts::detail))
        .route(
            "/api/v1/contracts/{id}/terms",
            post(contracts::change_terms),
        )
        .route("/api/v1/contracts/{id}/accept", post(contracts::accept))
        .route("/api/v1/contracts/{id}/dispute", post(contracts::dispute))
        .route("/api/v1/contracts/{id}/decline", post(contracts::decline))
        .route("/api/v1/contracts/{id}/cancel", post(contracts::cancel))
        .route(
            "/api/v1/contracts/{id}/milestones/{seq}/submit",
            post(contracts::submit),
        )
        .route(
            "/api/v1/contracts/{id}/milestones/{seq}/release",
            post(contracts::release),
        )
        .route(
            "/api/v1/contracts/{id}/milestones/{seq}/decide",
            post(contracts::decide),
        )
        .route(
            "/api/v1/contracts/staff/disputes",
            get(contracts::staff::disputes),
        )
        .route(
            "/api/v1/contracts/staff/arbiters/{user_id}/grant",
            post(contracts::staff::grant_arbiter),
        )
        .route(
            "/api/v1/contracts/staff/arbiters/{user_id}/revoke",
            post(contracts::staff::revoke_arbiter),
        )
        .route("/api/v1/store/products", get(store::list_products))
        .route("/api/v1/store/products/{slug}", get(store::product_detail))
        .route("/api/v1/store/me/entitlements", get(store::my_entitlements))
        .route("/api/v1/store/products/{slug}/buy", post(store::buy))
        .route(
            "/api/v1/store/service/buy-discord",
            post(store::service_buy_discord),
        )
        .route(
            "/api/v1/store/service/inventory-discord",
            post(store::service_inventory_discord),
        )
        .route(
            "/api/v1/store/staff/products",
            post(store::staff_upsert_product),
        )
        .route(
            "/api/v1/store/staff/products/{product_id}/status",
            post(store::staff_set_product_status),
        )
        .route(
            "/api/v1/store/staff/products/{product_id}/variants",
            post(store::staff_upsert_variant),
        )
        .route(
            "/api/v1/store/staff/variants/{variant_id}/status",
            post(store::staff_set_variant_status),
        )
        .route(
            "/api/v1/store/variants/{variant_id}/buy",
            post(store::buy_physical),
        )
        .route("/api/v1/store/me/orders", get(store::my_orders))
        .route("/api/v1/store/me/purchases", get(store::my_purchases))
        .route("/api/v1/inventory/me/items", get(store::my_inventory))
        .route("/api/v1/store/staff/orders", get(store::staff_list_orders))
        .route(
            "/api/v1/store/staff/orders/{order_id}/advance",
            post(store::staff_advance_order),
        )
        .route(
            "/api/v1/store/staff/orders/{order_id}/refund",
            post(store::staff_refund_order),
        )
        .route("/api/v1/wallet/topup/checkout", post(topup::checkout))
        .route("/api/v1/wallet/topup/webhook", post(topup::webhook))
        .route(
            "/api/v1/store/staff/orders/{order_id}/submit-pod",
            post(pod::submit_pod),
        )
        .route("/api/v1/store/pod/webhook", post(pod::webhook))
        .with_state(state)
        .layer(middleware)
}

async fn health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "kv_l2": jedi::state::kv::health_detail(state.kv.as_deref()),
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::auth::{JwtCache, JwtVerifier};
    use crate::state::{StripeConfig, upstream_client};
    use crate::supabase::StaffService;
    use axum::Json;
    use axum::body::Body;
    use axum::http::{HeaderMap, Request};
    use base64::Engine;
    use http_body_util::BodyExt;
    use serde_json::json;
    use std::collections::HashMap;
    use std::io::{self, Write};
    use std::sync::Once;
    use tower::ServiceExt;

    const USER: &str = "6f1c2a7e-3b0d-4c55-9a51-1b7f0e2d9c11";
    const ACCOUNT: &str = "0b9e5b0a-0f3c-4d77-8e1f-2c4b6a8d0e13";
    const KEY: &str = "5d3a8f2e-1c4b-4e6d-9f7a-0b2c4d6e8f10";

    /// None skips the test, except where a run has to have a database.
    pub(crate) fn database_url() -> Option<String> {
        static SAID: Once = Once::new();
        let url = std::env::var("WALLET_TEST_DATABASE_URL").ok();
        if url.is_none() {
            assert!(
                std::env::var_os("WALLET_TEST_DATABASE_REQUIRED").is_none(),
                "WALLET_TEST_DATABASE_REQUIRED is set and WALLET_TEST_DATABASE_URL is not"
            );
            // Not eprintln!, which the harness hides when a test passes.
            SAID.call_once(|| {
                let _ = writeln!(io::stderr(), "SKIP: WALLET_TEST_DATABASE_URL unset");
            });
        }
        url
    }

    async fn send(state: AppState, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
        let res = router(Arc::new(state)).oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    fn json_of(body: &str) -> serde_json::Value {
        serde_json::from_str(body).unwrap_or_else(|_| panic!("not json: {body:?}"))
    }

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    /// GoTrue on loopback. The token's payload names the role it should be
    /// treated as, so one fake serves both member and service callers.
    async fn fake_gotrue() -> JwtCache {
        fn claims(headers: &HeaderMap) -> serde_json::Value {
            let token = headers[header::AUTHORIZATION]
                .to_str()
                .unwrap()
                .trim_start_matches("Bearer ")
                .to_string();
            let claims = token.split('.').nth(1).unwrap();
            serde_json::from_slice(
                &base64::engine::general_purpose::URL_SAFE_NO_PAD
                    .decode(claims)
                    .unwrap(),
            )
            .unwrap()
        }
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|headers: HeaderMap| async move {
                    let claims = claims(&headers);
                    Json(json!({"id": claims["sub"], "role": claims["role"]}))
                }),
            )
            .route(
                "/rest/v1/rpc/staff_permissions",
                post(|headers: HeaderMap| async move {
                    let perms = &claims(&headers)["perms"];
                    let status = if perms == "down" {
                        StatusCode::BAD_GATEWAY
                    } else {
                        StatusCode::OK
                    };
                    (status, Json(perms.as_i64().unwrap_or(0)))
                }),
            );
        JwtCache::new(serve(app).await, "anon".into())
    }

    const SECRET: &[u8] = b"wallet-test-jwt-secret";

    fn mint(secret: &[u8], claims: serde_json::Value) -> String {
        jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap()
    }

    pub(crate) fn token_for(sub: &str, role: &str) -> String {
        mint(
            SECRET,
            json!({"sub": sub, "role": role, "exp": 4_102_444_800_i64}),
        )
    }

    fn verifier() -> JwtVerifier {
        JwtVerifier::new("http://127.0.0.1:9/unused", Some(SECRET), None, None)
    }

    fn member() -> String {
        token_for(USER, "authenticated")
    }

    /// Shaped like the real service_role key: no `sub`.
    fn service() -> String {
        mint(
            SECRET,
            json!({"iss": "supabase", "role": "service_role", "exp": 4_102_444_800_i64}),
        )
    }

    pub(crate) async fn authed() -> AppState {
        AppState {
            jwt: Some(fake_gotrue().await),
            verifier: Some(verifier()),
            ..AppState::default()
        }
    }

    /// PostgREST on loopback answering `forum.is_staff` with a fixed body
    /// and status.
    pub(crate) async fn fake_staff(status: StatusCode, body: &'static str) -> StaffService {
        let app = Router::new().route(
            "/rest/v1/rpc/is_staff",
            post(move || async move { (status, body) }),
        );
        StaffService::from_config(&jedi::supabase::SupabaseConfig {
            url: serve(app).await,
            service_role_key: Some("service".into()),
        })
        .unwrap()
    }

    pub(crate) fn request(
        method: &str,
        uri: &str,
        body: &str,
        token: Option<&str>,
    ) -> Request<Body> {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        req.body(Body::from(body.to_string())).unwrap()
    }

    fn credit_body() -> String {
        json!({"account_id": ACCOUNT, "currency": "credits", "amount": 5,
               "source_kind": "reward", "idempotency_key": KEY})
        .to_string()
    }

    /// Every caller-scoped route, with a body it would accept.
    fn user_routes() -> Vec<(&'static str, String, String)> {
        let key = json!({"idempotency_key": KEY}).to_string();
        vec![
            ("GET", "/api/v1/wallet/me/balance".into(), String::new()),
            ("GET", "/api/v1/wallet/me/coupons".into(), String::new()),
            ("GET", "/api/v1/wallet/me/ledger".into(), String::new()),
            (
                "POST",
                "/api/v1/wallet/me/redeem-coupon".into(),
                json!({"coupon_id": 1, "idempotency_key": KEY}).to_string(),
            ),
            ("GET", "/api/v1/referral/me/targets".into(), String::new()),
            ("GET", "/api/v1/referral/me/stats".into(), String::new()),
            (
                "POST",
                "/api/v1/referral/me/targets/steam/enable".into(),
                "{}".into(),
            ),
            (
                "POST",
                "/api/v1/referral/me/targets/steam/disable".into(),
                String::new(),
            ),
            (
                "POST",
                "/api/v1/referral/me/targets/steam/set-default".into(),
                String::new(),
            ),
            (
                "POST",
                "/api/v1/market/listings".into(),
                json!({"src_item_id": KEY, "expires_at": "2030-01-01T00:00:00Z",
                       "idempotency_key": KEY})
                .to_string(),
            ),
            (
                "POST",
                "/api/v1/market/listings/1/bid".into(),
                json!({"amount": 5, "idempotency_key": KEY}).to_string(),
            ),
            (
                "POST",
                "/api/v1/market/listings/1/buy-now".into(),
                key.clone(),
            ),
            (
                "POST",
                "/api/v1/market/listings/1/cancel".into(),
                "{}".into(),
            ),
            ("GET", "/api/v1/market/me/listings".into(), String::new()),
            ("GET", "/api/v1/market/me/bids".into(), String::new()),
            (
                "POST",
                "/api/v1/contracts".into(),
                json!({"as_role": "poster", "counterparty_id": KEY, "arbiter_id": ACCOUNT,
                       "milestones": [{"title": "work", "amount": 5}], "arbiter_fee": 0,
                       "idempotency_key": KEY})
                .to_string(),
            ),
            (
                "GET",
                "/api/v1/contracts/me?role=taker&status=active".into(),
                String::new(),
            ),
            ("GET", format!("/api/v1/contracts/{KEY}"), String::new()),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/terms"),
                json!({"terms_version": 1, "milestones": [], "arbiter_fee": 1}).to_string(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/accept"),
                json!({"terms_version": 1, "idempotency_key": KEY}).to_string(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/dispute"),
                json!({"reason": "late"}).to_string(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/decline"),
                "{}".into(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/cancel"),
                "{}".into(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/milestones/1/submit"),
                "{}".into(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/milestones/1/release"),
                key.clone(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/{KEY}/milestones/1/decide"),
                json!({"to_taker": 0, "reason": "undone", "idempotency_key": KEY}).to_string(),
            ),
            ("GET", "/api/v1/store/me/entitlements".into(), String::new()),
            ("POST", "/api/v1/store/products/hat/buy".into(), key.clone()),
            (
                "POST",
                format!("/api/v1/store/variants/{KEY}/buy"),
                key.clone(),
            ),
            ("GET", "/api/v1/store/me/orders".into(), String::new()),
            ("GET", "/api/v1/store/me/purchases".into(), String::new()),
            ("GET", "/api/v1/inventory/me/items".into(), String::new()),
            (
                "POST",
                "/api/v1/wallet/topup/checkout".into(),
                json!({"pack_id": "small"}).to_string(),
            ),
        ]
    }

    fn service_routes() -> Vec<(&'static str, String, String)> {
        let discord = json!({"discord_id": "1", "amount": 5, "idempotency_key": KEY}).to_string();
        vec![
            (
                "GET",
                format!("/api/v1/wallet/service/balance/{USER}"),
                String::new(),
            ),
            (
                "POST",
                "/api/v1/wallet/service/credit".into(),
                credit_body(),
            ),
            (
                "POST",
                "/api/v1/wallet/service/credit-user".into(),
                json!({"user_id": USER, "currency": "credits", "amount": 5,
                       "source_kind": "reward", "idempotency_key": KEY})
                .to_string(),
            ),
            ("POST", "/api/v1/wallet/service/debit".into(), credit_body()),
            (
                "POST",
                "/api/v1/wallet/service/debit-discord".into(),
                discord,
            ),
            (
                "POST",
                "/api/v1/wallet/service/balance-discord".into(),
                json!({"discord_id": "1"}).to_string(),
            ),
            (
                "POST",
                "/api/v1/wallet/service/transfer".into(),
                json!({"from_account": ACCOUNT, "to_account": USER, "currency": "credits",
                       "amount": 5, "source_kind": "transfer", "idempotency_key": KEY})
                .to_string(),
            ),
            (
                "POST",
                "/api/v1/wallet/service/redeem-coupon".into(),
                json!({"coupon_id": 1, "idempotency_key": KEY}).to_string(),
            ),
            (
                "POST",
                "/api/v1/wallet/service/revoke-coupon".into(),
                json!({"coupon_id": 1}).to_string(),
            ),
            (
                "GET",
                format!("/api/v1/wallet/service/verify-balance/{ACCOUNT}"),
                String::new(),
            ),
            (
                "POST",
                "/api/v1/store/service/buy-discord".into(),
                json!({"discord_id": "1", "slug": "hat", "idempotency_key": KEY}).to_string(),
            ),
            (
                "POST",
                "/api/v1/store/service/inventory-discord".into(),
                json!({"discord_id": "1"}).to_string(),
            ),
        ]
    }

    #[tokio::test]
    async fn the_staff_deployment_history_needs_dashboard_manage() {
        use jedi::jwt_cache::staff_perm::{DASHBOARD_MANAGE, DASHBOARD_VIEW};
        let with_perms = |perms: i32| {
            mint(
                SECRET,
                json!({"sub": USER, "role": "authenticated", "perms": perms,
                       "exp": 4_102_444_800_i64}),
            )
        };
        let viewer = with_perms(DASHBOARD_VIEW);
        let manager = with_perms(DASHBOARD_VIEW | DASHBOARD_MANAGE);
        for uri in [
            "/dashboard/firecracker/deployments?limit=5",
            "/dashboard/firecracker/stats",
        ] {
            for (token, want) in [
                (None, StatusCode::UNAUTHORIZED),
                (Some(member()), StatusCode::FORBIDDEN),
                (Some(viewer.clone()), StatusCode::FORBIDDEN),
                (Some(manager.clone()), StatusCode::SERVICE_UNAVAILABLE),
            ] {
                let (status, _, body) =
                    send(authed().await, request("GET", uri, "", token.as_deref())).await;
                assert_eq!(status, want, "{uri}: {body}");
            }
            let (_, _, body) = send(
                authed().await,
                request("GET", uri, "", Some(manager.as_str())),
            )
            .await;
            assert_eq!(json_of(&body)["error"], "wallet not configured");
        }
    }

    #[tokio::test]
    async fn a_failed_staff_lookup_is_try_again_not_a_refusal() {
        let token = mint(
            SECRET,
            json!({"sub": USER, "role": "authenticated", "perms": "down",
                   "exp": 4_102_444_800_i64}),
        );
        let uri = "/dashboard/firecracker/stats";
        let (status, _, body) = send(authed().await, request("GET", uri, "", Some(&token))).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("Try again"), "{body}");
    }

    fn staff_routes() -> Vec<(&'static str, String, String)> {
        let status = json!({"status": "hidden"}).to_string();
        vec![
            (
                "POST",
                "/api/v1/store/staff/products".into(),
                json!({"slug": "hat", "title": "Hat", "price": 5}).to_string(),
            ),
            (
                "POST",
                format!("/api/v1/store/staff/products/{KEY}/status"),
                status.clone(),
            ),
            (
                "POST",
                format!("/api/v1/store/staff/products/{KEY}/variants"),
                json!({"sku": "hat-red", "price": 5}).to_string(),
            ),
            (
                "POST",
                format!("/api/v1/store/staff/variants/{KEY}/status"),
                status,
            ),
            ("GET", "/api/v1/store/staff/orders".into(), String::new()),
            (
                "POST",
                "/api/v1/store/staff/orders/1/advance".into(),
                json!({"to_status": "shipped"}).to_string(),
            ),
            (
                "POST",
                "/api/v1/store/staff/orders/1/refund".into(),
                "{}".into(),
            ),
            (
                "POST",
                "/api/v1/store/staff/orders/1/submit-pod".into(),
                String::new(),
            ),
            (
                "GET",
                "/api/v1/contracts/staff/disputes".into(),
                String::new(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/staff/arbiters/{KEY}/grant"),
                "{}".into(),
            ),
            (
                "POST",
                format!("/api/v1/contracts/staff/arbiters/{KEY}/revoke"),
                "{}".into(),
            ),
        ]
    }

    #[tokio::test]
    async fn health_is_ok() {
        let (status, _, body) = send(
            AppState::default(),
            Request::get("/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body, json!({"status": "ok", "kv_l2": null}));
    }

    #[tokio::test]
    async fn a_valkey_outage_shows_in_health_and_stays_ready() {
        use jedi::state::kv::{KvCache, KvCacheConfig, connect_valkey_pool};

        let pool = connect_valkey_pool("redis://127.0.0.1:1", 1).await.unwrap();
        let config = KvCacheConfig {
            l2_enabled: true,
            ..KvCacheConfig::from_env()
        };
        let state = AppState {
            kv: Some(KvCache::new(config, Some(pool))),
            ..AppState::default()
        };
        let (status, _, body) =
            send(state, Request::get("/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body, json!({"status": "ok", "kv_l2": false}));
    }

    #[tokio::test]
    async fn responses_carry_the_security_headers() {
        let (_, headers, _) = send(
            AppState::default(),
            Request::get("/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(
            headers["referrer-policy"],
            "strict-origin-when-cross-origin"
        );
    }

    #[tokio::test]
    async fn a_body_over_one_mebibyte_is_refused() {
        let big = "x".repeat(1024 * 1024 + 1);
        let (status, _, _) = send(
            AppState::default(),
            request("POST", "/api/v1/wallet/topup/webhook", &big, None),
        )
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn user_routes_without_a_token_are_401() {
        for (method, uri, body) in user_routes() {
            let (status, _, resp) =
                send(AppState::default(), request(method, &uri, &body, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Missing authentication"}),
                "{method} {uri}"
            );
        }
    }

    #[tokio::test]
    async fn a_key_only_reads_the_wallet() {
        let key = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let mut reads = 0;
        for (method, uri, body) in user_routes() {
            let (status, _, resp) =
                send(AppState::default(), request(method, &uri, &body, Some(key))).await;
            if method == "GET" {
                reads += 1;
                assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
                assert_eq!(
                    json_of(&resp),
                    json!({"error": "authentication unavailable"}),
                    "{method} {uri} goes to the key resolver"
                );
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
                assert_eq!(
                    json_of(&resp),
                    json!({"error": "an api key can only read the wallet"}),
                    "{method} {uri}"
                );
            }
        }
        assert_eq!(reads, 13);
        for (method, uri, body) in staff_routes() {
            let (status, _, _) =
                send(AppState::default(), request(method, &uri, &body, Some(key))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn the_session_cookie_authenticates_a_user_route() {
        let req = Request::get("/api/v1/wallet/me/balance")
            .header(
                header::COOKIE,
                format!("theme=dark; sb-access-token={}", member()),
            )
            .body(Body::empty())
            .unwrap();
        let (status, _, body) = send(authed().await, req).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "Wallet service unavailable"})
        );
    }

    #[tokio::test]
    async fn user_routes_without_a_verifier_are_503() {
        for (method, uri, body) in user_routes() {
            let (status, _, resp) = send(
                AppState::default(),
                request(method, &uri, &body, Some(&member())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(json_of(&resp), json!({"error": "Auth service unavailable"}));
        }
    }

    #[tokio::test]
    async fn a_rejected_token_is_401() {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async { (StatusCode::UNAUTHORIZED, "bad jwt") }),
        );
        let state = AppState {
            jwt: Some(JwtCache::new(serve(app).await, "anon".into())),
            ..AppState::default()
        };
        let (status, _, body) = send(
            state,
            request("GET", "/api/v1/wallet/me/balance", "", Some(&member())),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(&body), json!({"error": "Invalid or expired token"}));
    }

    #[tokio::test]
    async fn a_sub_that_is_not_a_uuid_is_401() {
        let (status, _, body) = send(
            authed().await,
            request(
                "GET",
                "/api/v1/wallet/me/balance",
                "",
                Some(&token_for("not-a-uuid", "authenticated")),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            json_of(&body),
            json!({"error": "JWT sub is not a valid UUID"})
        );
    }

    #[tokio::test]
    async fn verified_user_routes_without_the_service_are_503() {
        for (method, uri, body) in user_routes() {
            let (status, _, resp) = send(
                authed().await,
                request(method, &uri, &body, Some(&member())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            let want = if uri.starts_with("/api/v1/wallet/me/ledger") {
                json!({"error": "PgCluster unavailable"})
            } else if uri.starts_with("/api/v1/referral/") {
                json!({"error": "referral client uninitialized"})
            } else if uri.starts_with("/api/v1/wallet/topup/") {
                json!({"error": "stripe not configured"})
            } else {
                json!({"error": "Wallet service unavailable"})
            };
            assert_eq!(json_of(&resp), want, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn anon_reads_without_the_service_are_503() {
        for uri in [
            "/api/v1/store/products",
            "/api/v1/store/products/hat",
            "/api/v1/market/listings",
            "/api/v1/market/listings/1",
            "/api/v1/market/listings?limit=500",
        ] {
            let (status, _, body) = send(
                AppState::default(),
                Request::get(uri).body(Body::empty()).unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&body),
                json!({"error": "Wallet service unavailable"})
            );
        }
    }

    #[tokio::test]
    async fn service_routes_need_a_bearer_header() {
        for (method, uri, body) in service_routes() {
            let (status, _, resp) = send(authed().await, request(method, &uri, &body, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Missing Authorization header"})
            );

            let mut req = request(method, &uri, &body, None);
            req.headers_mut()
                .insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
            let (status, _, resp) = send(authed().await, req).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            assert_eq!(json_of(&resp), json!({"error": "Invalid bearer token"}));

            // A session cookie is never a service credential.
            let mut req = request(method, &uri, &body, None);
            req.headers_mut().insert(
                header::COOKIE,
                HeaderValue::from_str(&format!("sb-access-token={}", service())).unwrap(),
            );
            let (status, _, _) = send(authed().await, req).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn service_routes_refuse_a_member_token() {
        for (method, uri, body) in service_routes() {
            let (status, _, resp) = send(
                authed().await,
                request(method, &uri, &body, Some(&member())),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
            assert_eq!(json_of(&resp), json!({"error": "service_role required"}));
        }
    }

    #[tokio::test]
    async fn service_routes_without_a_verifier_are_503() {
        for (method, uri, body) in service_routes() {
            let (status, _, _) = send(
                AppState::default(),
                request(method, &uri, &body, Some(&service())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn the_service_role_key_passes_though_gotrue_refuses_it() {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async {
                (
                    StatusCode::FORBIDDEN,
                    Json(json!({"code": 403, "error_code": "bad_jwt",
                                "msg": "invalid claim: missing sub claim"})),
                )
            }),
        );
        let gotrue = JwtCache::new(serve(app).await, "anon".into());
        assert!(gotrue.verify_and_cache(&service()).await.is_err());
        for (method, uri, body) in service_routes() {
            let state = AppState {
                jwt: Some(gotrue.clone()),
                verifier: Some(verifier()),
                ..AppState::default()
            };
            let (status, _, resp) =
                send(state, request(method, &uri, &body, Some(&service()))).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Wallet service unavailable"})
            );

            let state = AppState {
                verifier: Some(verifier()),
                ..AppState::default()
            };
            let (status, _, resp) =
                send(state, request(method, &uri, &body, Some(&member()))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
            assert_eq!(json_of(&resp), json!({"error": "service_role required"}));
        }
    }

    #[tokio::test]
    async fn a_forged_or_expired_service_key_is_401() {
        let forged = mint(
            b"not-the-secret",
            json!({"role": "service_role", "exp": 4_102_444_800_i64}),
        );
        let expired = mint(
            SECRET,
            json!({"role": "service_role", "exp": 1_000_000_000_i64}),
        );
        for (method, uri, body) in service_routes() {
            for token in [&forged, &expired, &"e30.e30.sig".to_string()] {
                let (status, _, resp) =
                    send(authed().await, request(method, &uri, &body, Some(token))).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
                assert_eq!(json_of(&resp), json!({"error": "Invalid or expired token"}));
            }
        }
    }

    #[tokio::test]
    async fn service_routes_without_the_wallet_are_503() {
        for (method, uri, body) in service_routes() {
            let (status, _, resp) = send(
                authed().await,
                request(method, &uri, &body, Some(&service())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Wallet service unavailable"})
            );
        }
    }

    #[tokio::test]
    async fn service_amounts_currencies_and_kinds_are_checked_before_the_wallet() {
        let mut cases = Vec::new();
        for uri in [
            "/api/v1/wallet/service/credit",
            "/api/v1/wallet/service/debit",
        ] {
            for (field, value, error) in [
                ("amount", json!(0), "invalid amount"),
                ("amount", json!(-5), "invalid amount"),
            ] {
                let mut body: serde_json::Value = serde_json::from_str(&credit_body()).unwrap();
                body[field] = value;
                cases.push((uri, body, error));
            }
        }
        cases.push((
            "/api/v1/wallet/service/debit-discord",
            json!({"discord_id": "1", "amount": 0, "idempotency_key": KEY}),
            "invalid amount",
        ));
        cases.push((
            "/api/v1/wallet/service/transfer",
            json!({"from_account": ACCOUNT, "to_account": USER, "currency": "credits",
                   "amount": -1, "source_kind": "transfer", "idempotency_key": KEY}),
            "invalid amount",
        ));
        for (uri, body, error) in cases {
            let (status, _, resp) = send(
                authed().await,
                request("POST", uri, &body.to_string(), Some(&service())),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} {body}");
            assert_eq!(json_of(&resp)["error"], error, "{uri} {body}");
        }
        for (field, value) in [("currency", json!("usd")), ("source_kind", json!("gift"))] {
            let mut body: serde_json::Value = serde_json::from_str(&credit_body()).unwrap();
            body[field] = value;
            let (status, _, _) = send(
                authed().await,
                request(
                    "POST",
                    "/api/v1/wallet/service/credit",
                    &body.to_string(),
                    Some(&service()),
                ),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        }
    }

    #[tokio::test]
    async fn market_amounts_are_checked_before_the_wallet() {
        for (uri, body, field) in [
            (
                "/api/v1/market/listings",
                json!({"src_item_id": KEY, "expires_at": "2030-01-01T00:00:00Z",
                       "idempotency_key": KEY, "qty": 0}),
                "qty",
            ),
            (
                "/api/v1/market/listings",
                json!({"src_item_id": KEY, "expires_at": "2030-01-01T00:00:00Z",
                       "idempotency_key": KEY, "buy_now_price": -1}),
                "buy_now_price",
            ),
            (
                "/api/v1/market/listings",
                json!({"src_item_id": KEY, "expires_at": "2030-01-01T00:00:00Z",
                       "idempotency_key": KEY, "min_bid": 0}),
                "min_bid",
            ),
            (
                "/api/v1/market/listings/1/bid",
                json!({"amount": 0, "idempotency_key": KEY}),
                "amount",
            ),
        ] {
            let (status, _, resp) = send(
                authed().await,
                request("POST", uri, &body.to_string(), Some(&member())),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} {body}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "invalid_argument",
                       "message": format!("{field} must be a positive integer")})
            );
        }
    }

    #[tokio::test]
    async fn malformed_bodies_and_paths_are_refused_before_auth() {
        for (method, uri, body) in [
            ("POST", "/api/v1/wallet/me/redeem-coupon", "{"),
            (
                "POST",
                "/api/v1/wallet/me/redeem-coupon",
                r#"{"coupon_id":1}"#,
            ),
            ("POST", "/api/v1/wallet/service/credit", r#"{"amount":"5"}"#),
            ("POST", "/api/v1/market/listings", "{}"),
            ("POST", "/api/v1/market/listings/abc/bid", r#"{"amount":1}"#),
            (
                "POST",
                "/api/v1/market/listings",
                r#"{"src_item_id":"nope","expires_at":"2030-01-01T00:00:00Z","idempotency_key":"nope"}"#,
            ),
            (
                "POST",
                "/api/v1/market/listings/1/bid",
                r#"{"amount":1,"idempotency_key":"nope"}"#,
            ),
            (
                "GET",
                "/api/v1/market/me/bids?before_placed_at=yesterday",
                "",
            ),
            (
                "POST",
                "/api/v1/store/products/hat/buy",
                r#"{"idempotency_key":"nope"}"#,
            ),
            ("POST", "/api/v1/store/variants/not-a-uuid/buy", "{}"),
            ("GET", "/api/v1/contracts/not-a-uuid", ""),
            ("GET", "/api/v1/contracts/me?role=owner", ""),
            ("GET", "/api/v1/contracts/me?before_id=1", ""),
            (
                "POST",
                "/api/v1/contracts",
                r#"{"counterparty_id":"x","idempotency_key":"nope"}"#,
            ),
            (
                "POST",
                "/api/v1/store/service/buy-discord",
                r#"{"discord_id":"1","slug":"hat","idempotency_key":"nope"}"#,
            ),
            ("GET", "/api/v1/inventory/me/items?before_id=x", ""),
            (
                "GET",
                "/api/v1/store/me/orders?before_created_at=yesterday",
                "",
            ),
            ("GET", "/api/v1/store/staff/orders?status=archived", ""),
            (
                "POST",
                "/api/v1/store/staff/orders/1/advance",
                r#"{"to_status":"unspecified"}"#,
            ),
            ("GET", "/api/v1/wallet/service/balance/not-a-uuid", ""),
            ("POST", "/api/v1/store/staff/orders/x/refund", "{}"),
            ("POST", "/api/v1/wallet/topup/checkout", "[]"),
            ("GET", "/api/v1/market/listings?limit=many", ""),
            ("GET", "/api/v1/wallet/me/ledger?before_id=x", ""),
        ] {
            let (status, _, _) = send(AppState::default(), request(method, uri, body, None)).await;
            assert!(
                status.is_client_error() && status != StatusCode::UNAUTHORIZED,
                "{method} {uri} {body}: {status}"
            );
        }
        let mut req = request(
            "POST",
            "/api/v1/wallet/me/redeem-coupon",
            &json!({"coupon_id": 1, "idempotency_key": KEY}).to_string(),
            None,
        );
        req.headers_mut().remove(header::CONTENT_TYPE);
        let (status, _, _) = send(AppState::default(), req).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }

    #[tokio::test]
    async fn the_wrong_method_is_405() {
        for (method, uri) in [
            ("GET", "/api/v1/wallet/me/redeem-coupon"),
            ("POST", "/api/v1/wallet/me/balance"),
            ("DELETE", "/api/v1/market/listings"),
            ("GET", "/api/v1/wallet/topup/webhook"),
            ("POST", "/api/v1/referral/me/stats"),
        ] {
            let (status, _, _) = send(
                AppState::default(),
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn the_ledger_checks_its_cluster_before_its_query() {
        let (status, _, body) = send(
            authed().await,
            request(
                "GET",
                "/api/v1/wallet/me/ledger?source_kinds=&limit=1000",
                "",
                Some(&member()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json_of(&body), json!({"error": "PgCluster unavailable"}));
    }

    #[tokio::test]
    async fn staff_routes_without_a_token_are_401() {
        for (method, uri, body) in staff_routes() {
            let (status, _, _) =
                send(AppState::default(), request(method, &uri, &body, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn staff_routes_without_the_staff_check_are_503() {
        for (method, uri, body) in staff_routes() {
            let (status, _, resp) = send(
                authed().await,
                request(method, &uri, &body, Some(&member())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "staff check service unavailable"})
            );
        }
    }

    #[tokio::test]
    async fn staff_routes_refuse_a_member() {
        for (method, uri, body) in staff_routes() {
            let state = AppState {
                staff: Some(fake_staff(StatusCode::OK, "false").await),
                ..authed().await
            };
            let (status, _, resp) =
                send(state, request(method, &uri, &body, Some(&member()))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "staff permissions required"})
            );
        }
    }

    #[tokio::test]
    async fn a_failing_staff_check_is_502() {
        for (method, uri, body) in staff_routes() {
            let state = AppState {
                staff: Some(fake_staff(StatusCode::INTERNAL_SERVER_ERROR, "boom").await),
                ..authed().await
            };
            let (status, _, resp) =
                send(state, request(method, &uri, &body, Some(&member()))).await;
            assert_eq!(status, StatusCode::BAD_GATEWAY, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "staff check upstream error"})
            );
        }
    }

    #[tokio::test]
    async fn staff_pass_through_to_the_wallet() {
        for (method, uri, body) in staff_routes() {
            let state = AppState {
                staff: Some(fake_staff(StatusCode::OK, " TRUE\n").await),
                ..authed().await
            };
            let (status, _, resp) =
                send(state, request(method, &uri, &body, Some(&member()))).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            let want = if uri.ends_with("/submit-pod") {
                json!({"error": "pod not configured"})
            } else {
                json!({"error": "Wallet service unavailable"})
            };
            assert_eq!(json_of(&resp), want, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn referral_redirects_need_the_hash_secret_first() {
        for uri in [
            "/referral/alice",
            "/referral/alice/",
            "/referral/alice/steam",
            "/referral/alice/steam/",
            "/api/v1/referral/alice",
            "/api/v1/referral/alice/",
            "/api/v1/referral/alice/steam",
            "/api/v1/referral/alice/steam/",
        ] {
            let (status, _, body) = send(
                AppState::default(),
                Request::get(uri).body(Body::empty()).unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&body),
                json!({"error": "REFERRAL_HASH_SECRET unset"})
            );

            let state = AppState {
                referral_secret: Some(b"s".to_vec()),
                ..AppState::default()
            };
            let (status, _, body) =
                send(state, Request::get(uri).body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&body),
                json!({"error": "referral client uninitialized"})
            );
        }
    }

    #[tokio::test]
    async fn me_routes_win_over_a_handle_named_me() {
        let (status, _, body) = send(
            authed().await,
            request("GET", "/api/v1/referral/me/stats", "", Some(&member())),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "referral client uninitialized"})
        );

        let (status, _, body) = send(
            AppState::default(),
            Request::get("/api/v1/referral/me/stats")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(&body), json!({"error": "Missing authentication"}));
    }

    #[tokio::test]
    async fn checkout_refuses_an_unknown_pack() {
        let state = AppState {
            stripe: StripeConfig {
                secret_key: Some("sk_test".into()),
                ..StripeConfig::default()
            },
            ..authed().await
        };
        let (status, _, body) = send(
            state,
            request(
                "POST",
                "/api/v1/wallet/topup/checkout",
                &json!({"pack_id": "huge"}).to_string(),
                Some(&member()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json_of(&body), json!({"error": "unknown pack"}));
    }

    #[tokio::test]
    async fn checkout_posts_the_pack_and_returns_the_session_url() {
        let app = Router::new().route(
            "/v1/checkout/sessions",
            post(
                |headers: HeaderMap, form: axum::Form<HashMap<String, String>>| async move {
                    assert!(
                        headers[header::AUTHORIZATION]
                            .to_str()
                            .unwrap()
                            .starts_with("Basic ")
                    );
                    let f = form.0;
                    assert_eq!(f["mode"], "payment");
                    assert_eq!(f["line_items[0][price_data][unit_amount]"], "500");
                    assert_eq!(f["line_items[0][price_data][currency]"], "usd");
                    assert_eq!(
                        f["line_items[0][price_data][product_data][name]"],
                        "550 KBVE credits"
                    );
                    assert_eq!(f["metadata[user_id]"], USER);
                    assert_eq!(f["metadata[pack_id]"], "medium");
                    assert_eq!(f["metadata[credits]"], "550");
                    assert_eq!(f["success_url"], "https://kbve.com/store/?topup=success");
                    Json(json!({"url": "https://checkout.stripe.com/c/1"}))
                },
            ),
        );
        let state = AppState {
            stripe: StripeConfig {
                secret_key: Some("sk_test".into()),
                api_base: serve(app).await,
                ..StripeConfig::default()
            },
            ..authed().await
        };
        let (status, _, body) = send(
            state,
            request(
                "POST",
                "/api/v1/wallet/topup/checkout",
                &json!({"pack_id": "medium"}).to_string(),
                Some(&member()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            json_of(&body),
            json!({"checkout_url": "https://checkout.stripe.com/c/1"})
        );
    }

    #[tokio::test]
    async fn a_silent_stripe_is_a_502_not_the_layer_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((sock, _)) = listener.accept().await {
                held.push(sock);
            }
        });
        let state = AppState {
            stripe: StripeConfig {
                secret_key: Some("sk_test".into()),
                api_base: format!("http://{addr}"),
                http: upstream_client(Duration::from_millis(200), Duration::from_millis(300)),
                ..StripeConfig::default()
            },
            ..authed().await
        };
        let (status, _, body) = send(
            state,
            request(
                "POST",
                "/api/v1/wallet/topup/checkout",
                &json!({"pack_id": "small"}).to_string(),
                Some(&member()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(json_of(&body), json!({"error": "stripe request error"}));
    }

    fn fixed_clock() -> i64 {
        1_760_000_000
    }

    fn stripe_state() -> AppState {
        AppState {
            stripe: StripeConfig {
                webhook_secret: Some("whsec".into()),
                clock: fixed_clock,
                ..StripeConfig::default()
            },
            ..AppState::default()
        }
    }

    fn stripe_request(body: &str, t: i64, secret: &str) -> Request<Body> {
        let v1 = crate::topup::tests::sign(secret, t, body.as_bytes());
        Request::post("/api/v1/wallet/topup/webhook")
            .header("stripe-signature", format!("t={t},v1={v1}"))
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn the_stripe_webhook_without_its_secret_is_503() {
        let (status, _, body) = send(
            AppState::default(),
            stripe_request("{}", fixed_clock(), "whsec"),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "stripe webhook not configured"})
        );
    }

    #[tokio::test]
    async fn a_bad_or_stale_stripe_signature_is_400() {
        let body = r#"{"id":"evt_1","type":"checkout.session.completed"}"#;
        for req in [
            stripe_request(body, fixed_clock(), "wrong"),
            stripe_request(body, fixed_clock() - 301, "whsec"),
            stripe_request(body, fixed_clock() + 301, "whsec"),
            Request::post("/api/v1/wallet/topup/webhook")
                .body(Body::from(body))
                .unwrap(),
        ] {
            let (status, _, resp) = send(stripe_state(), req).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(json_of(&resp), json!({"error": "bad signature"}));
        }
    }

    #[tokio::test]
    async fn a_signed_webhook_is_acked_unless_it_is_actionable() {
        let user = USER;
        for event in [
            json!({"id": "evt_1", "type": "payment_intent.succeeded"}),
            json!({"id": "evt_1", "type": "checkout.session.completed",
                   "data": {"object": {"payment_status": "paid", "metadata": {"user_id": user, "pack_id": "huge"}}}}),
            json!({"id": "", "type": "checkout.session.completed",
                   "data": {"object": {"payment_status": "paid", "metadata": {"user_id": user, "pack_id": "small"}}}}),
            json!({"type": "checkout.session.completed",
                   "data": {"object": {"payment_status": "paid", "metadata": {"user_id": user, "pack_id": "small"}}}}),
            json!({"id": "evt_1", "type": "checkout.session.completed",
                   "data": {"object": {"payment_status": "paid", "metadata": {"user_id": "nope", "pack_id": "small"}}}}),
            json!({"id": "evt_1", "type": "checkout.session.completed",
                   "data": {"object": {"payment_status": "paid", "metadata": {"pack_id": "small"}}}}),
            json!({"id": "evt_1", "type": "checkout.session.completed",
                   "data": {"object": {"id": "cs_1", "amount_total": 100, "currency": "usd",
                                       "payment_status": "unpaid",
                                       "metadata": {"user_id": user, "pack_id": "small"}}}}),
            json!({"id": "evt_1", "type": "checkout.session.async_payment_failed",
                   "data": {"object": {"id": "cs_1", "amount_total": 100, "currency": "usd",
                                       "payment_status": "unpaid",
                                       "metadata": {"user_id": user, "pack_id": "small"}}}}),
        ] {
            let (status, _, body) = send(
                stripe_state(),
                stripe_request(&event.to_string(), fixed_clock() - 10, "whsec"),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{event}");
            assert_eq!(body, "", "{event}");
        }

        let (status, _, body) = send(
            stripe_state(),
            stripe_request("not json", fixed_clock(), "whsec"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json_of(&body), json!({"error": "bad payload"}));
    }

    #[tokio::test]
    async fn an_actionable_webhook_without_the_wallet_is_503() {
        for event_type in [
            "checkout.session.completed",
            "checkout.session.async_payment_succeeded",
        ] {
            let event = json!({"id": "evt_1", "type": event_type,
                "data": {"object": {"id": "cs_1", "amount_total": 100, "currency": "usd",
                                    "payment_status": "paid",
                                    "metadata": {"user_id": USER, "pack_id": "small"}}}});
            let (status, _, body) = send(
                stripe_state(),
                stripe_request(&event.to_string(), fixed_clock(), "whsec"),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{event_type}");
            assert_eq!(
                json_of(&body),
                json!({"error": "Wallet service unavailable"})
            );
        }
    }

    fn pod_state() -> AppState {
        let mut state = AppState::default();
        state.pod.webhook_secret = Some("podsecret".into());
        state
    }

    fn pod_request(secret: Option<&str>, body: &str) -> Request<Body> {
        let mut req = Request::post("/api/v1/store/pod/webhook");
        if let Some(s) = secret {
            req = req.header("x-pod-secret", s);
        }
        req.body(Body::from(body.to_string())).unwrap()
    }

    #[tokio::test]
    async fn the_pod_webhook_checks_its_secret() {
        let (status, _, body) =
            send(AppState::default(), pod_request(Some("podsecret"), "{}")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            json_of(&body),
            json!({"error": "pod webhook not configured"})
        );

        for secret in [None, Some(""), Some("podsecreT"), Some("podsecret2")] {
            let (status, _, body) = send(pod_state(), pod_request(secret, "{}")).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{secret:?}");
            assert_eq!(json_of(&body), json!({"error": "bad secret"}));
        }
    }

    #[tokio::test]
    async fn the_pod_webhook_acts_only_on_routable_shipments() {
        let (status, _, body) = send(pod_state(), pod_request(Some("podsecret"), "nope")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json_of(&body), json!({"error": "bad payload"}));

        for event in [
            json!({"type": "order_created", "data": {"order": {"id": "po_1"}}}),
            json!({"type": "package_shipped", "data": {}}),
            json!({"type": "package_shipped", "data": {"order": {"id": true}}}),
        ] {
            let (status, _, body) = send(
                pod_state(),
                pod_request(Some("podsecret"), &event.to_string()),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{event}");
            assert_eq!(body, "", "{event}");
        }

        for event in [
            json!({"type": "Package_Shipped", "data": {"order": {"id": "po_1"}}}),
            json!({"type": "shipment.sent", "data": {"id": "po_1"}}),
            json!({"type": "package_shipped", "data": {"order": {"id": 42}}}),
        ] {
            let (status, _, body) = send(
                pod_state(),
                pod_request(Some("podsecret"), &event.to_string()),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{event}");
            assert_eq!(
                json_of(&body),
                json!({"error": "Wallet service unavailable"})
            );
        }
    }

    fn unreachable_wallet() -> kbve::wallet::WalletClient {
        use diesel_async::AsyncPgConnection;
        use diesel_async::pooled_connection::AsyncDieselConnectionManager;
        use diesel_async::pooled_connection::bb8::Pool;

        let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new(
            "postgres://nobody@127.0.0.1:1/nothing",
        );
        let pool = Pool::builder()
            .connection_timeout(std::time::Duration::from_millis(50))
            .build_unchecked(manager);
        kbve::wallet::WalletClient::new(pool, None)
    }

    #[tokio::test]
    async fn the_pod_webhook_asks_for_a_retry_while_the_wallet_is_down() {
        let state = AppState {
            wallet: Some(unreachable_wallet()),
            ..pod_state()
        };
        let event = json!({"type": "package_shipped", "data": {"order": {"id": "po_1"}}});
        let (status, _, _) = send(state, pod_request(Some("podsecret"), &event.to_string())).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_blank_product_slug_is_refused_before_the_database() {
        let body = json!({"idempotency_key": KEY}).to_string();
        let (status, _, resp) = send(
            authed().await,
            request(
                "POST",
                "/api/v1/store/products/%20/buy",
                &body,
                Some(&member()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
        assert_eq!(json_of(&resp)["error"], "invalid_argument");
    }

    #[tokio::test]
    async fn out_of_range_limits_are_clamped_not_refused() {
        for uri in [
            "/api/v1/market/me/listings?limit=0",
            "/api/v1/market/me/bids?limit=101",
            "/api/v1/store/me/orders?limit=-1",
            "/api/v1/store/me/purchases?limit=1000",
            "/api/v1/inventory/me/items?limit=201",
        ] {
            let (status, _, _) =
                send(authed().await, request("GET", uri, "", Some(&member()))).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
        let (status, _, _) = send(
            AppState {
                staff: Some(fake_staff(StatusCode::OK, "true").await),
                ..authed().await
            },
            request(
                "GET",
                "/api/v1/store/staff/orders?limit=9999&status=paid",
                "",
                Some(&member()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn the_enable_body_is_optional() {
        for (body, content_type) in [
            ("", None),
            (r#"{"set_as_default":true}"#, Some("application/json")),
        ] {
            let mut req = Request::post("/api/v1/referral/me/targets/steam/enable")
                .header(header::AUTHORIZATION, format!("Bearer {}", member()));
            if let Some(ct) = content_type {
                req = req.header(header::CONTENT_TYPE, ct);
            }
            let (status, _, _) = send(authed().await, req.body(Body::from(body)).unwrap()).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        }
    }
}
