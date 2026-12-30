//! Applying and accepting against a real database, with a stand-in wallet that
//! runs the real `wallet.service_contract_propose` as the bearer it was sent.

use super::route_tests::{Env, SECRET, env_with, gig};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router, extract::State};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use uuid::Uuid;

pub(super) const PROPOSE_THEN_LOSE_THE_ANSWER: u16 = 1;
/// The first call as above; the ones after it find no route.
const LOSE_THEN_REFUSE: u16 = 2;

#[derive(Default)]
pub(super) struct Wallet {
    db: OnceLock<crate::db::Pg>,
    /// 0 proposes; a status answers with it instead.
    pub(super) mode: AtomicU16,
    calls: AtomicUsize,
    /// What a told status carries; empty is the bare answer of a missing route.
    says: Mutex<Value>,
}

impl Wallet {
    fn answers(&self, status: u16, error: &str, message: &str) {
        *self.says.lock().unwrap() = json!({ "error": error, "message": message });
        self.mode.store(status, Ordering::SeqCst);
    }
}

pub(super) fn uuid(v: &Value) -> Uuid {
    v.as_str().unwrap().parse().unwrap()
}

async fn propose(
    State(w): State<Arc<Wallet>>,
    headers: HeaderMap,
    Json(b): Json<Value>,
) -> Response {
    let earlier = w.calls.fetch_add(1, Ordering::SeqCst);
    let mode = match (w.mode.load(Ordering::SeqCst), earlier) {
        (LOSE_THEN_REFUSE, 0) => PROPOSE_THEN_LOSE_THE_ANSWER,
        (LOSE_THEN_REFUSE, _) => 404,
        (mode, _) => mode,
    };
    if mode > PROPOSE_THEN_LOSE_THE_ANSWER {
        let status = StatusCode::from_u16(mode).unwrap();
        return (status, Json(w.says.lock().unwrap().clone())).into_response();
    }
    let token = crate::auth::bearer_token(&headers).unwrap();
    let mut v = Validation::new(Algorithm::HS256);
    v.validate_aud = false;
    let key = DecodingKey::from_secret(SECRET).unwrap();
    let actor = uuid(&decode::<Value>(token, &key, &v).unwrap().claims["sub"]);

    let conn = w.db.get().unwrap().write().await.unwrap();
    let made = conn
        .query_one(
            "SELECT wallet.service_contract_propose(
                 $1, ($2::text)::wallet.contract_role, $3, $4, ($5::text)::wallet.currency_kind,
                 $6, $7, ($8::text)::timestamptz, $9, $10, $11)",
            &[
                &actor,
                &b["as_role"].as_str().unwrap(),
                &uuid(&b["counterparty_id"]),
                &uuid(&b["arbiter_id"]),
                &b["currency"].as_str().unwrap(),
                &b["milestones"],
                &b["arbiter_fee"].as_i64().unwrap(),
                &b["deadline"].as_str(),
                &uuid(&b["gig_id"]),
                &uuid(&b["application_id"]),
                &uuid(&b["idempotency_key"]),
            ],
        )
        .await;
    match made {
        Ok(_) if mode == PROPOSE_THEN_LOSE_THE_ANSWER => {
            StatusCode::GATEWAY_TIMEOUT.into_response()
        }
        Ok(r) => Json(json!({ "id": r.get::<_, Uuid>(0) })).into_response(),
        Err(e) if e.code().is_some_and(|c| c.code() == "WLT01") => (
            StatusCode::NOT_FOUND,
            Json(json!({
                "error": "account_missing", "message": "wallet account missing for caller"
            })),
        )
            .into_response(),
        Err(_) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_argument", "message": "invalid argument" })),
        )
            .into_response(),
    }
}

pub(super) struct Scene {
    pub(super) e: Env,
    pub(super) wallet: Arc<Wallet>,
    pub(super) poster: Uuid,
    pub(super) taker: Uuid,
    pub(super) arbiter: Uuid,
    pub(super) gig: Uuid,
}

pub(super) async fn scene() -> Option<Scene> {
    let wallet = Arc::new(Wallet::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let e = env_with(url).await?;
    wallet.db.set(e.app.db.clone()).ok().unwrap();
    let router = Router::new()
        .route("/api/v1/contracts", post(propose))
        .with_state(wallet.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let poster = e.poster("boss").await;
    let taker = taker(&e, "hand").await;
    let arbiter = e.user("judge").await;
    e.sql(
        "INSERT INTO wallet.arbiter (user_id, granted_by) VALUES ($1, $1)",
        &[&arbiter],
    )
    .await;
    let (_, [d, ..]) = e.vertical().await;
    let (s, body) = e
        .call("POST", "/gigs", Some(poster), Some(gig("Pixel set", &[d])))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let gig = uuid(&body["id"]);
    Some(Scene {
        e,
        wallet,
        poster,
        taker,
        arbiter,
        gig,
    })
}

pub(super) async fn taker(e: &Env, name: &str) -> Uuid {
    let id = e.user(name).await;
    e.sql(
        "INSERT INTO jobboard.talent_profiles (user_id, headline) VALUES ($1, 'Pixels')",
        &[&id],
    )
    .await;
    id
}

impl Scene {
    pub(super) async fn post(&self, user: Uuid, path: &str, body: Value) -> (StatusCode, Value) {
        self.e.call("POST", path, Some(user), Some(body)).await
    }

    async fn apply(&self, user: Uuid) -> (StatusCode, Value) {
        self.post(user, &format!("/gigs/{}/applications", self.gig), cover())
            .await
    }

    pub(super) async fn applied(&self, user: Uuid) -> Uuid {
        let (s, body) = self.apply(user).await;
        assert_eq!(s, StatusCode::OK, "{body}");
        uuid(&body["id"])
    }

    async fn act(&self, user: Uuid, id: Uuid, what: &str) -> (StatusCode, Value) {
        self.post(user, &format!("/gig-applications/{id}/{what}"), json!({}))
            .await
    }

    pub(super) async fn accept(&self, user: Uuid, id: Uuid) -> (StatusCode, Value) {
        self.post(
            user,
            &format!("/gig-applications/{id}/accept"),
            json!({ "arbiter_id": self.arbiter }),
        )
        .await
    }

    /// Makes the last try old enough that it cannot still be running.
    async fn age(&self) {
        self.e
            .sql(
                "UPDATE jobboard.engagements SET proposal_sent_at = now() - interval '2 minutes'
                 WHERE gig_id = $1",
                &[&self.gig],
            )
            .await;
    }

    /// The states of the gig and of the taker's application.
    async fn states(&self) -> (i64, i64) {
        let mine = format!("/me/gig-applications?gig_id={}", self.gig);
        let (_, body) = self.e.call("GET", &mine, Some(self.taker), None).await;
        let application = body["applications"][0]["status"].as_i64().unwrap();
        (self.gig_status().await, application)
    }

    async fn count(&self, table: &str) -> i64 {
        let conn = self.e.app.db.write().await.unwrap();
        conn.query_one(
            &format!("SELECT count(*) FROM {table} WHERE gig_id = $1"),
            &[&self.gig],
        )
        .await
        .unwrap()
        .get(0)
    }

    pub(super) async fn matched(&self) -> (i64, i64) {
        (
            self.count("jobboard.engagements").await,
            self.count("wallet.contract").await,
        )
    }

    pub(super) async fn gig_status(&self) -> i64 {
        let path = format!("/gigs/{}", self.gig);
        let (_, body) = self.e.call("GET", &path, Some(self.poster), None).await;
        body["status"].as_i64().unwrap()
    }
}

fn cover() -> Value {
    json!({ "cover_message": " I draw pixels ", "proposed_rate": 32000, "proposed_rate_type": 1 })
}

#[tokio::test]
async fn applying_checks_who_and_what() {
    let Some(s) = scene().await else { return };
    let path = format!("/gigs/{}/applications", s.gig);

    let (st, _) = s.e.call("POST", &path, None, Some(cover())).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, body) = s.apply(s.poster).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert!(body.to_string().contains("your own gig"), "{body}");
    let nobody = s.e.user("nobody").await;
    assert_eq!(s.apply(nobody).await.0, StatusCode::FORBIDDEN);

    for bad in [
        json!({ "cover_message": "  " }),
        json!({ "cover_message": "x", "proposed_rate": -1 }),
        json!({ "cover_message": "x", "proposed_rate_type": 4 }),
    ] {
        assert_eq!(s.post(s.taker, &path, bad).await.0, StatusCode::BAD_REQUEST);
    }

    let (st, body) = s.apply(s.taker).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["cover_message"], "I draw pixels");
    assert_eq!(body["status"], 0);
    assert_eq!(body["engagement"], Value::Null);
    assert_eq!(s.apply(s.taker).await.0, StatusCode::CONFLICT);
    assert_eq!(s.count("jobboard.applications").await, 1);

    let missing = format!("/gigs/{}/applications", Uuid::new_v4());
    assert_eq!(
        s.post(s.taker, &missing, cover()).await.0,
        StatusCode::NOT_FOUND
    );
    s.post(s.poster, &format!("/gigs/{}/close", s.gig), json!({}))
        .await;
    let late = taker(&s.e, "late").await;
    assert_eq!(s.apply(late).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn an_application_carries_only_its_applicants_portfolio() {
    let Some(s) = scene().await else { return };
    let (v, _) = s.e.vertical().await;
    let other = taker(&s.e, "other").await;
    let mut items = Vec::new();
    for owner in [s.taker, other] {
        let (st, body) = s
            .post(
                owner,
                "/me/portfolio",
                json!({ "vertical_id": v, "title": "Reel", "media": [] }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        items.push(body["id"].clone());
    }
    let path = format!("/gigs/{}/applications", s.gig);
    let mut body = cover();
    body["portfolio_item_ids"] = json!(items);
    let (st, _) = s.post(s.taker, &path, body.clone()).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(s.count("jobboard.applications").await, 0);

    body["portfolio_item_ids"] = json!([items[0], items[0]]);
    let (st, view) = s.post(s.taker, &path, body).await;
    assert_eq!(st, StatusCode::OK, "{view}");
    assert_eq!(
        view["portfolio_items"],
        json!([{ "id": items[0], "title": "Reel" }])
    );
}

#[tokio::test]
async fn each_side_lists_its_own() {
    let Some(s) = scene().await else { return };
    let second = taker(&s.e, "second").await;
    let first_id = s.applied(s.taker).await;
    let second_id = s.applied(second).await;
    let path = format!("/gigs/{}/applications", s.gig);

    assert_eq!(
        s.e.call("GET", &path, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.e.call("GET", &path, Some(s.taker), None).await.0,
        StatusCode::FORBIDDEN
    );
    let (st, body) = s.e.call("GET", &path, Some(s.poster), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["applications"].as_array().unwrap().len(), 2);
    assert_eq!(uuid(&body["applications"][0]["id"]), second_id);
    assert_eq!(
        body["applications"][1]["applicant"]["handle"],
        s.e.handle("hand")
    );

    let (_, page1) =
        s.e.call("GET", &format!("{path}?limit=1"), Some(s.poster), None)
            .await;
    let next = format!(
        "{path}?limit=1&cursor={}",
        page1["next_cursor"].as_str().unwrap()
    );
    let (_, page2) = s.e.call("GET", &next, Some(s.poster), None).await;
    assert_eq!(uuid(&page2["applications"][0]["id"]), first_id);
    assert_eq!(page2["next_cursor"], Value::Null);

    let mine = format!("/me/gig-applications?gig_id={}", s.gig);
    let (_, body) = s.e.call("GET", &mine, Some(s.taker), None).await;
    assert_eq!(body["applications"].as_array().unwrap().len(), 1);
    assert_eq!(uuid(&body["applications"][0]["id"]), first_id);
    assert_eq!(body["applications"][0]["gig_title"], "Pixel set");

    for path in ["/me/gigs", "/me/gig-applications"] {
        assert_eq!(
            s.e.call("GET", path, None, None).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    let (_, body) = s.e.call("GET", "/me/gigs", Some(s.poster), None).await;
    assert_eq!(body["gigs"][0]["applicant_count"], 2);
    let (_, body) = s.e.call("GET", "/me/gigs", Some(s.taker), None).await;
    assert_eq!(body["gigs"], json!([]));

    s.act(s.taker, first_id, "withdraw").await;
    let (_, body) = s.e.call("GET", &path, Some(s.poster), None).await;
    assert_eq!(body["applications"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn only_the_right_side_moves_an_application() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let stranger = s.e.poster("stranger").await;

    for what in ["shortlist", "decline", "withdraw"] {
        let path = format!("/gig-applications/{id}/{what}");
        assert_eq!(
            s.e.call("POST", &path, None, None).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            s.act(stranger, id, what).await.0,
            StatusCode::NOT_FOUND,
            "{what}"
        );
    }
    assert_eq!(
        s.act(s.taker, id, "shortlist").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(s.act(s.taker, id, "decline").await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        s.act(s.poster, id, "withdraw").await.0,
        StatusCode::FORBIDDEN
    );

    for _ in 0..2 {
        let (st, body) = s.act(s.poster, id, "shortlist").await;
        assert_eq!((st, body["status"].clone()), (StatusCode::OK, json!(1)));
    }
    let (st, body) = s.act(s.taker, id, "withdraw").await;
    assert_eq!((st, body["status"].clone()), (StatusCode::OK, json!(4)));
    assert_eq!(s.act(s.poster, id, "decline").await.0, StatusCode::CONFLICT);
    assert_eq!(s.accept(s.poster, id).await.0, StatusCode::CONFLICT);

    let other = taker(&s.e, "declined").await;
    let id = s.applied(other).await;
    let (st, body) = s.act(s.poster, id, "decline").await;
    assert_eq!((st, body["status"].clone()), (StatusCode::OK, json!(3)));
    assert_eq!(s.act(other, id, "withdraw").await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn accepting_makes_one_engagement_and_one_contract_however_often() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let runner_up = taker(&s.e, "runner").await;
    let second = s.applied(runner_up).await;
    let stranger = s.e.poster("stranger").await;

    let path = format!("/gig-applications/{id}/accept");
    let ask = json!({ "arbiter_id": s.arbiter });
    assert_eq!(
        s.e.call("POST", &path, None, Some(ask)).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(s.accept(stranger, id).await.0, StatusCode::NOT_FOUND);
    assert_eq!(s.accept(s.taker, id).await.0, StatusCode::FORBIDDEN);
    assert_eq!(s.matched().await, (0, 0));

    let tries = tokio::join!(
        s.accept(s.poster, id),
        s.accept(s.poster, id),
        s.accept(s.poster, id)
    );
    let again = s.accept(s.poster, id).await;
    let contract = again.1["engagement"]["contract_id"].clone();
    assert!(contract.is_string(), "{}", again.1);
    for (st, body) in [tries.0, tries.1, tries.2, again] {
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(body["status"], 2);
        assert_eq!(body["engagement"]["contract_id"], contract);
    }
    assert_eq!(s.matched().await, (1, 1));
    assert_eq!(s.wallet.calls.load(Ordering::SeqCst), 1);
    assert_eq!(s.gig_status().await, 4);
    assert_eq!(s.accept(s.poster, second).await.0, StatusCode::CONFLICT);
    assert_eq!(s.act(s.taker, id, "withdraw").await.0, StatusCode::CONFLICT);

    let conn = s.e.app.db.write().await.unwrap();
    let r = conn
        .query_one(
            "SELECT poster_id, taker_id, arbiter_id, application_id, total, currency::text,
                    poster_accepted_at IS NOT NULL, status::text
             FROM wallet.contract WHERE id = $1",
            &[&uuid(&contract)],
        )
        .await
        .unwrap();
    assert_eq!(
        (
            r.get::<_, Uuid>(0),
            r.get::<_, Uuid>(1),
            r.get::<_, Uuid>(2)
        ),
        (s.poster, s.taker, s.arbiter)
    );
    assert_eq!(r.get::<_, Uuid>(3), id);
    assert_eq!(r.get::<_, i64>(4), 320_000_000, "$320 at the peg");
    assert_eq!(r.get::<_, &str>(5), "credits");
    assert!(r.get::<_, bool>(6));
    assert_eq!(r.get::<_, &str>(7), "proposed");
}

#[tokio::test]
async fn two_applicants_accepted_at_once_fill_the_gig_once() {
    let Some(s) = scene().await else { return };
    let a = s.applied(s.taker).await;
    let rival = taker(&s.e, "rival").await;
    let b = s.applied(rival).await;
    let (x, y) = tokio::join!(s.accept(s.poster, a), s.accept(s.poster, b));
    let mut got = [x.0, y.0];
    got.sort();
    assert_eq!(got, [StatusCode::OK, StatusCode::CONFLICT]);
    assert_eq!(s.matched().await, (1, 1));
}

#[tokio::test]
async fn a_lost_answer_is_finished_by_accepting_again() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;

    s.wallet
        .mode
        .store(PROPOSE_THEN_LOSE_THE_ANSWER, Ordering::SeqCst);
    let (st, body) = s.accept(s.poster, id).await;
    assert_eq!(st, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(s.matched().await, (1, 1));

    // Refused on the retry: the first try's contract stands, so nothing is undone.
    for (mode, want) in [
        (401, StatusCode::UNAUTHORIZED),
        (400, StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        s.wallet.mode.store(mode, Ordering::SeqCst);
        assert_eq!(s.accept(s.poster, id).await.0, want);
        assert_eq!(s.matched().await, (1, 1));
    }

    // Other terms cannot pass for the ones the wallet already has.
    s.wallet.mode.store(0, Ordering::SeqCst);
    let path = format!("/gig-applications/{id}/accept");
    for other in [
        json!({ "arbiter_id": s.arbiter, "agreed_rate": 20000 }),
        json!({ "arbiter_id": Uuid::new_v4() }),
    ] {
        assert_eq!(s.post(s.poster, &path, other).await.0, StatusCode::CONFLICT);
    }
    assert_eq!(s.gig_status().await, 4);

    s.wallet.mode.store(0, Ordering::SeqCst);
    let (st, body) = s.accept(s.poster, id).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["engagement"]["contract_id"].is_string());
    assert_eq!(body["engagement"]["agreed_rate"], 32000);
    assert_eq!(s.matched().await, (1, 1));
}

const REOPENED: (i64, i64) = (2, 1);
const STILL_FILLED: (i64, i64) = (4, 2);

/// Every answer `wallet.service_contract_propose` gives once it has found no
/// contract on the key undoes an acceptance whose first try was lost.
#[tokio::test]
async fn an_answer_that_no_contract_exists_undoes_a_stale_acceptance() {
    for (status, error, message, want) in [
        (400, "invalid_argument", "invalid argument", "an arbiter"),
        (404, "account_missing", "missing", "no KBVE wallet account"),
        (422, "overflow", "balance overflow", "balance overflow"),
        (422, "null_argument", "a required argument", "a required"),
    ] {
        let Some(s) = scene().await else { return };
        let id = s.applied(s.taker).await;
        s.wallet.answers(500, "internal", "internal");
        assert_eq!(s.accept(s.poster, id).await.0, StatusCode::BAD_GATEWAY);

        s.wallet.answers(status, error, message);
        let (st, body) = s.accept(s.poster, id).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let said = body["errorMessage"].as_str().unwrap();
        assert!(
            said.contains(want) && said.contains("in a minute"),
            "{said}"
        );
        assert_eq!(s.states().await, STILL_FILLED, "the first may still land");

        s.age().await;
        let (st, body) = s.accept(s.poster, id).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let said = body["errorMessage"].as_str().unwrap();
        assert!(said.contains(want) && said.contains("undone"), "{said}");
        assert_eq!(s.states().await, REOPENED, "{status} {error}");
        assert_eq!(s.matched().await, (0, 0));
    }
}

#[tokio::test]
async fn an_answer_that_proves_nothing_leaves_a_stale_acceptance() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.wallet.answers(500, "internal", "internal");
    s.accept(s.poster, id).await;
    for (status, error, message, want) in [
        (400, "invalid_argument", "gig_id must be a UUID", 422),
        (401, "not_authenticated", "not authenticated", 401),
        (403, "not_authorized", "not authorized", 403),
        (404, "", "", 502),
        (404, "not_found", "not found", 502),
        (408, "", "", 502),
        (409, "conflict", "the resource changed", 409),
        (409, "replay_mismatch", "idempotency_key reused", 409),
        (422, "", "", 422),
        (429, "", "", 502),
        (503, "", "", 502),
    ] {
        s.age().await;
        s.wallet.answers(status, error, message);
        let (st, body) = s.accept(s.poster, id).await;
        assert_eq!(st.as_u16(), want, "{status} {error}: {body}");
        assert_eq!(s.states().await, STILL_FILLED, "{status} {error}");
    }
}

/// The lost first try did make the contract, and the wallet then conflicts.
#[tokio::test]
async fn a_conflict_never_undoes_an_acceptance() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.wallet
        .answers(409, "replay_mismatch", "idempotency_key reused");
    for _ in 0..2 {
        let (st, body) = s.accept(s.poster, id).await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert!(body.to_string().contains("may already hold"), "{body}");
        assert_eq!(s.states().await, STILL_FILLED);
        s.age().await;
    }

    s.wallet
        .mode
        .store(PROPOSE_THEN_LOSE_THE_ANSWER, Ordering::SeqCst);
    s.accept(s.poster, id).await;
    s.age().await;
    s.wallet.answers(409, "conflict", "the resource changed");
    s.accept(s.poster, id).await;
    assert_eq!(s.matched().await, (1, 1));
    s.wallet.mode.store(0, Ordering::SeqCst);
    let (st, body) = s.accept(s.poster, id).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(s.matched().await, (1, 1));
}

/// The real function refuses each party without an account, and the same
/// application is accepted once the account exists.
#[tokio::test]
async fn a_party_without_a_wallet_account_is_named_and_undone() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    for party in [s.poster, s.taker, s.arbiter] {
        for sql in [
            "DELETE FROM wallet.coupon WHERE account_id IN
                 (SELECT id FROM wallet.account WHERE user_id = $1)",
            "DELETE FROM wallet.balance WHERE account_id IN
                 (SELECT id FROM wallet.account WHERE user_id = $1)",
            "DELETE FROM wallet.account WHERE user_id = $1",
        ] {
            s.e.sql(sql, &[&party]).await;
        }
        s.wallet.answers(500, "internal", "internal");
        assert_eq!(s.accept(s.poster, id).await.0, StatusCode::BAD_GATEWAY);
        s.age().await;
        s.wallet.mode.store(0, Ordering::SeqCst);
        let (st, body) = s.accept(s.poster, id).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert!(body.to_string().contains("ask KBVE staff to add"), "{body}");
        assert_eq!(s.states().await, REOPENED);
        assert_eq!(s.matched().await, (0, 0));
        s.e.sql("SELECT wallet.ensure_user_account($1)", &[&party])
            .await;
    }
    let (st, body) = s.accept(s.poster, id).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(s.matched().await, (1, 1));
}

/// Trying again and again must not keep pushing the wait out.
#[tokio::test]
async fn a_denied_retry_does_not_restart_the_wait() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.wallet.answers(500, "internal", "internal");
    s.accept(s.poster, id).await;
    let sent = async || {
        let conn = s.e.app.db.write().await.unwrap();
        conn.query_one(
            "SELECT proposal_sent_at::text FROM jobboard.engagements WHERE gig_id = $1",
            &[&s.gig],
        )
        .await
        .unwrap()
        .get::<_, String>(0)
    };
    let first = sent().await;
    s.wallet.answers(404, "account_missing", "missing");
    s.accept(s.poster, id).await;
    assert_eq!(sent().await, first);
    s.wallet.answers(403, "not_authorized", "not authorized");
    s.accept(s.poster, id).await;
    assert_ne!(sent().await, first, "an answer that proves nothing does");
}

/// Accepts at once, all refused for good: none leaves the gig filled past the wait.
#[tokio::test]
async fn refused_accepts_at_once_are_undone_after_the_wait() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.wallet.answers(404, "account_missing", "missing");
    tokio::join!(
        s.accept(s.poster, id),
        s.accept(s.poster, id),
        s.accept(s.poster, id)
    );
    s.age().await;
    s.accept(s.poster, id).await;
    assert_eq!(s.states().await, REOPENED);
    assert_eq!(s.matched().await, (0, 0));
}

/// Two tries, the first losing its answer and the second unable to reach the
/// wallet, whichever claimed: the contract that was made is never orphaned.
#[tokio::test]
async fn a_racing_refusal_never_orphans_a_contract() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.wallet.mode.store(LOSE_THEN_REFUSE, Ordering::SeqCst);
    tokio::join!(
        s.accept(s.poster, id),
        s.accept(s.poster, id),
        s.accept(s.poster, id)
    );
    assert_eq!(s.matched().await, (1, 1));
    s.wallet.mode.store(0, Ordering::SeqCst);
    let (st, body) = s.accept(s.poster, id).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(s.matched().await, (1, 1));
}

#[tokio::test]
async fn only_an_open_gig_is_filled() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    for status in [1, 8, 16] {
        s.e.sql(
            "UPDATE jobboard.gigs SET status = $2 WHERE id = $1",
            &[&s.gig, &status],
        )
        .await;
        assert_eq!(s.accept(s.poster, id).await.0, StatusCode::CONFLICT);
    }
    assert_eq!(s.matched().await, (0, 0));
    let (_, body) = s.e.call("GET", "/me/gigs", Some(s.poster), None).await;
    assert_eq!(body["gigs"][0]["status"], 16);
}

#[tokio::test]
async fn a_refused_contract_leaves_the_gig_open() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.act(s.poster, id, "shortlist").await;
    let path = format!("/gig-applications/{id}/accept");

    let not_arbiter = s.e.user("friend").await;
    let (st, body) = s
        .post(s.poster, &path, json!({ "arbiter_id": not_arbiter }))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    s.wallet.mode.store(404, Ordering::SeqCst);
    assert_eq!(s.accept(s.poster, id).await.0, StatusCode::BAD_GATEWAY);
    assert_eq!(s.matched().await, (0, 0));
    assert_eq!(s.gig_status().await, 2);
    let mine = format!("/me/gig-applications?gig_id={}", s.gig);
    let (_, body) = s.e.call("GET", &mine, Some(s.taker), None).await;
    assert_eq!(
        body["applications"][0]["status"], 1,
        "back on the shortlist"
    );

    s.wallet.mode.store(0, Ordering::SeqCst);
    assert_eq!(s.accept(s.poster, id).await.0, StatusCode::OK);
    assert_eq!(s.matched().await, (1, 1));
}

#[tokio::test]
async fn accepting_needs_a_total_in_dollars() {
    let Some(s) = scene().await else { return };
    let path = format!("/gigs/{}/applications", s.gig);
    let hourly = json!({ "cover_message": "hi", "proposed_rate": 5000, "proposed_rate_type": 3 });
    let (_, body) = s.post(s.taker, &path, hourly).await;
    let accept = format!("/gig-applications/{}/accept", body["id"].as_str().unwrap());

    let ask = |rate: Value| json!({ "arbiter_id": s.arbiter, "agreed_rate": rate });
    for bad in [json!(null), json!(0), json!(-5), json!(i64::MAX)] {
        assert_eq!(
            s.post(s.poster, &accept, ask(bad)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    for party in [s.poster, s.taker] {
        let body = json!({ "arbiter_id": party, "agreed_rate": 100 });
        assert_eq!(
            s.post(s.poster, &accept, body).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    s.e.sql(
        "UPDATE jobboard.gigs SET currency = 'EUR' WHERE id = $1",
        &[&s.gig],
    )
    .await;
    assert_eq!(
        s.post(s.poster, &accept, ask(json!(100))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(s.matched().await, (0, 0));

    s.e.sql(
        "UPDATE jobboard.gigs SET currency = 'USD', deadline = now() + interval '30 days' WHERE id = $1",
        &[&s.gig],
    )
    .await;
    assert_eq!(
        s.post(s.poster, &accept, ask(json!(12345))).await.0,
        StatusCode::OK
    );
    let conn = s.e.app.db.write().await.unwrap();
    let r = conn
        .query_one(
            "SELECT total, deadline IS NOT NULL FROM wallet.contract WHERE gig_id = $1",
            &[&s.gig],
        )
        .await
        .unwrap();
    assert_eq!((r.get::<_, i64>(0), r.get(1)), (123_450_000, true));
}

#[tokio::test]
async fn an_unreachable_wallet_undoes_the_acceptance_at_once() {
    let Some(mut s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let closed = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    s.e = env_with(closed).await.unwrap();
    let started = std::time::Instant::now();
    assert_eq!(s.accept(s.poster, id).await.0, StatusCode::BAD_GATEWAY);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(s.matched().await, (0, 0));
    assert_eq!(s.gig_status().await, 2);
}
