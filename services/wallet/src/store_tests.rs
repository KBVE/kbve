//! Buys against a migrated database, as `contracts_tests.rs`; skipped without
//! `WALLET_TEST_DATABASE_URL`.

use axum::Router;
use diesel::sql_query;
use diesel_async::pooled_connection::AsyncDieselConnectionManager;
use diesel_async::pooled_connection::bb8::Pool;
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use http_body_util::BodyExt;
use kbve::wallet::{CreditRequest, SourceKind};
use serde_json::Value;
use tower::ServiceExt;

use super::*;
use crate::http::tests::{authed, request, token_for};

struct Shop {
    app: Router,
    wallet: WalletClient,
    url: String,
    buyer: Uuid,
}

/// One product with one variant, both at 500 credits unless repriced.
struct Item {
    slug: String,
    product: Uuid,
    variant: Uuid,
}

fn shown(total: i64, currency: &str) -> Value {
    json!({"expected_total": total, "expected_currency": currency})
}

fn key() -> String {
    Uuid::new_v4().to_string()
}

impl Shop {
    async fn open() -> Option<Self> {
        let Ok(url) = std::env::var("WALLET_TEST_DATABASE_URL") else {
            eprintln!("SKIP: WALLET_TEST_DATABASE_URL unset");
            return None;
        };
        let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new(&url);
        let pool = Pool::builder().max_size(2).build(manager).await.unwrap();
        let wallet = WalletClient::new(pool, None);
        let state = AppState {
            wallet: Some(wallet.clone()),
            ..authed().await
        };
        let shop = Self {
            app: crate::http::router(Arc::new(state)),
            wallet,
            url,
            buyer: Uuid::new_v4(),
        };
        shop.sql(format!(
            "INSERT INTO auth.users (id) VALUES ('{}')",
            shop.buyer
        ))
        .await;
        let account_id = shop
            .wallet
            .service_account_for_user(shop.buyer)
            .await
            .unwrap();
        for currency in [CurrencyKind::Credits, CurrencyKind::Khash] {
            shop.wallet
                .credit(CreditRequest {
                    account_id,
                    currency,
                    amount: 5_000,
                    source_kind: SourceKind::Admin,
                    reason: None,
                    ref_type: None,
                    ref_id: None,
                    idempotency_key: Uuid::new_v4(),
                })
                .await
                .unwrap();
        }
        Some(shop)
    }

    async fn sql(&self, sql: String) {
        let mut conn = AsyncPgConnection::establish(&self.url).await.unwrap();
        sql_query(sql).execute(&mut conn).await.unwrap();
    }

    async fn price(&self, slug: &str, fulfillment: &str, price: i64) -> Item {
        let product = self
            .wallet
            .store_upsert_product(StoreUpsertProduct {
                slug: slug.into(),
                title: "T".into(),
                description: None,
                price,
                fulfillment: fulfillment.into(),
                asset_ref: json!({}),
                status: "active".into(),
            })
            .await
            .unwrap();
        let variant = self
            .wallet
            .store_upsert_variant(StoreUpsertVariant {
                product_id: product,
                sku: format!("{slug}-S"),
                attributes: json!({}),
                price,
                stock: Some(3),
                status: "active".into(),
            })
            .await
            .unwrap();
        Item {
            slug: slug.into(),
            product,
            variant,
        }
    }

    async fn item(&self, fulfillment: &str) -> Item {
        let slug = format!("t-{}", Uuid::new_v4().simple());
        self.price(&slug, fulfillment, 500).await
    }

    async fn in_khash(&self, item: &Item) {
        self.sql(format!(
            "UPDATE store.product SET currency = 'khash' WHERE product_id = '{}'",
            item.product
        ))
        .await;
    }

    async fn post(&self, path: String, mut body: Value, seen: Value) -> (StatusCode, Value) {
        if let Value::Object(seen) = seen {
            body.as_object_mut().unwrap().extend(seen);
        }
        let token = token_for(&self.buyer.to_string(), "authenticated");
        let req = request("POST", &path, &body.to_string(), Some(&token));
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn order(&self, item: &Item, qty: i64, key: &str, seen: Value) -> (StatusCode, Value) {
        let body = json!({"qty": qty, "idempotency_key": key, "shipping_address": {
            "name": "A", "line1": "1", "city": "C", "region": "", "postal_code": "P", "country": "GB"}});
        self.post(
            format!("/api/v1/store/variants/{}/buy", item.variant),
            body,
            seen,
        )
        .await
    }

    async fn buy(&self, item: &Item, key: &str, seen: Value) -> (StatusCode, Value) {
        self.post(
            format!("/api/v1/store/products/{}/buy", item.slug),
            json!({"idempotency_key": key}),
            seen,
        )
        .await
    }

    async fn spent(&self) -> (i64, i64) {
        let b = self.wallet.user_balance(self.buyer).await.unwrap();
        (5_000 - b.credits, 5_000 - b.khash)
    }

    async fn stock(&self, item: &Item) -> i64 {
        let d = self.wallet.store_product_detail(item.slug.clone()).await;
        d.unwrap().unwrap().variants[0].stock.unwrap()
    }
}

#[track_caller]
fn refused(answer: &(StatusCode, Value), unit_price: i64, total: i64, currency: &str) {
    let (status, body) = answer;
    assert_eq!(*status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "price_changed", "{body}");
    assert_eq!(
        (&body["unit_price"], &body["total"], &body["currency"]),
        (&json!(unit_price), &json!(total), &json!(currency)),
        "{body}"
    );
}

#[tokio::test]
async fn an_order_at_a_changed_price_is_refused_and_leaves_nothing() {
    let Some(shop) = Shop::open().await else {
        return;
    };
    for now in [700, 300] {
        let item = shop.item("both").await;
        shop.price(&item.slug, "both", now).await;
        let answer = shop.order(&item, 2, &key(), shown(1_000, "credits")).await;
        refused(&answer, now, now * 2, "credits");
        assert_eq!(shop.stock(&item).await, 3);
    }
    assert_eq!(shop.spent().await, (0, 0));
    let orders = shop.wallet.store_my_orders(shop.buyer, 10, None, None);
    assert!(orders.await.unwrap().is_empty());
    let twins = shop.wallet.store_my_entitlements(shop.buyer).await;
    assert!(twins.unwrap().is_empty());
}

#[tokio::test]
async fn an_order_at_the_answered_price_is_placed_once() {
    let Some(shop) = Shop::open().await else {
        return;
    };
    let item = shop.item("physical").await;
    shop.price(&item.slug, "physical", 700).await;
    let k = key();
    let answer = shop.order(&item, 2, &k, shown(1_000, "credits")).await;
    refused(&answer, 700, 1_400, "credits");
    let (status, placed) = shop.order(&item, 2, &k, shown(1_400, "credits")).await;
    assert_eq!(status, StatusCode::OK, "{placed}");
    assert_eq!(shop.spent().await, (1_400, 0));
    assert_eq!(shop.stock(&item).await, 1);
}

#[tokio::test]
async fn a_repeated_key_answers_with_its_order_whatever_the_price_is() {
    let Some(shop) = Shop::open().await else {
        return;
    };
    let (mug, hat) = (shop.item("physical").await, shop.item("digital").await);
    let (k, h) = (key(), key());
    let order = shop.order(&mug, 1, &k, shown(500, "credits")).await;
    let bought = shop.buy(&hat, &h, shown(500, "credits")).await;
    assert_eq!((order.0, bought.0), (StatusCode::OK, StatusCode::OK));
    shop.price(&mug.slug, "physical", 700).await;
    shop.price(&hat.slug, "digital", 700).await;
    for seen in [shown(500, "credits"), shown(700, "credits"), Value::Null] {
        assert_eq!(shop.order(&mug, 1, &k, seen.clone()).await, order);
        assert_eq!(shop.buy(&hat, &h, seen).await, bought);
    }
    assert_eq!(shop.spent().await, (1_000, 0));
}

#[tokio::test]
async fn a_changed_currency_is_a_changed_price() {
    let Some(shop) = Shop::open().await else {
        return;
    };
    let (mug, hat) = (shop.item("physical").await, shop.item("digital").await);
    shop.in_khash(&mug).await;
    shop.in_khash(&hat).await;
    let answer = shop.order(&mug, 1, &key(), shown(500, "credits")).await;
    refused(&answer, 500, 500, "khash");
    let answer = shop.buy(&hat, &key(), shown(500, "credits")).await;
    refused(&answer, 500, 500, "khash");
    assert_eq!(shop.spent().await, (0, 0));
    let (status, _) = shop.buy(&hat, &key(), shown(500, "khash")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shop.spent().await, (0, 500));
}

#[tokio::test]
async fn a_client_that_sends_no_price_is_refused_with_the_price() {
    let Some(shop) = Shop::open().await else {
        return;
    };
    let (mug, hat) = (shop.item("physical").await, shop.item("digital").await);
    for seen in [
        Value::Null,
        json!({"expected_total": 500}),
        json!({"expected_currency": "credits"}),
    ] {
        refused(
            &shop.order(&mug, 1, &key(), seen.clone()).await,
            500,
            500,
            "credits",
        );
        refused(&shop.buy(&hat, &key(), seen).await, 500, 500, "credits");
    }
    assert_eq!(shop.spent().await, (0, 0));
}

#[tokio::test]
async fn an_owned_item_is_never_refused_over_its_price() {
    let Some(shop) = Shop::open().await else {
        return;
    };
    let hat = shop.item("digital").await;
    let bought = shop.buy(&hat, &key(), shown(500, "credits")).await;
    shop.price(&hat.slug, "digital", 700).await;
    assert_eq!(
        shop.buy(&hat, &key(), shown(500, "credits")).await,
        bought,
        "owned: not charged for, so no price to refuse"
    );
    assert_eq!(shop.spent().await, (500, 0));
}
