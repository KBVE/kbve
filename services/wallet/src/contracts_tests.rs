//! The routes against a migrated database; skipped unless
//! `WALLET_TEST_DATABASE_URL` names one (`test-migration.sh` leaves one up).

use axum::Router;
use diesel::sql_query;
use diesel_async::pooled_connection::AsyncDieselConnectionManager;
use diesel_async::pooled_connection::bb8::Pool;
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use http_body_util::BodyExt;
use kbve::wallet::{CreditRequest, CurrencyKind, SourceKind, WalletClient};
use tower::ServiceExt;

use super::*;
use crate::http::tests::{authed, fake_staff, request, token_for};

const VIEW: i32 = 0x400;
const MANAGE: i32 = 0x800;

struct Api {
    app: Router,
    wallet: WalletClient,
    url: String,
}

struct Parties {
    poster: Uuid,
    taker: Uuid,
    arbiter: Uuid,
    staff: Uuid,
}

impl Api {
    async fn connect() -> Option<Self> {
        let Ok(url) = std::env::var("WALLET_TEST_DATABASE_URL") else {
            eprintln!("SKIP: WALLET_TEST_DATABASE_URL unset");
            return None;
        };
        let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new(&url);
        let pool = Pool::builder().max_size(2).build(manager).await.unwrap();
        let wallet = WalletClient::new(pool, None);
        let state = AppState {
            wallet: Some(wallet.clone()),
            // Lets everyone by, so the refusals below are the database's.
            staff: Some(fake_staff(StatusCode::OK, "true").await),
            ..authed().await
        };
        Some(Self {
            app: crate::http::router(Arc::new(state)),
            wallet,
            url,
        })
    }

    async fn sql(&self, sql: String) {
        let mut conn = AsyncPgConnection::establish(&self.url).await.unwrap();
        sql_query(sql).execute(&mut conn).await.unwrap();
    }

    async fn user(&self) -> Uuid {
        let id = Uuid::new_v4();
        self.sql(format!("INSERT INTO auth.users (id) VALUES ('{id}')"))
            .await;
        id
    }

    async fn staff(&self, permissions: i32) -> Uuid {
        let id = self.user().await;
        self.sql(format!(
            "INSERT INTO staff.members (user_id, permissions) VALUES ('{id}', {permissions})"
        ))
        .await;
        id
    }

    async fn call(&self, user: Uuid, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let token = token_for(&user.to_string(), "authenticated");
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let req = request(
            method,
            &format!("/api/v1/contracts{path}"),
            &body,
            Some(&token),
        );
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&self, user: Uuid, path: &str) -> Value {
        let (status, body) = self.call(user, "GET", path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "GET {path}: {body}");
        body
    }

    async fn post(&self, user: Uuid, path: &str, body: Value) -> StatusCode {
        self.call(user, "POST", path, body).await.0
    }

    async fn ok(&self, user: Uuid, path: &str, body: Value) {
        assert_eq!(
            self.post(user, path, body).await,
            StatusCode::NO_CONTENT,
            "{path}"
        );
    }

    /// A funded poster, a taker, an arbiter granted over HTTP and the staff who did it.
    async fn parties(&self) -> Parties {
        let p = Parties {
            poster: self.user().await,
            taker: self.user().await,
            arbiter: self.user().await,
            staff: self.staff(MANAGE).await,
        };
        let account = self
            .wallet
            .service_account_for_user(p.poster)
            .await
            .unwrap();
        self.wallet
            .credit(CreditRequest {
                account_id: account,
                currency: CurrencyKind::Credits,
                amount: 1_000,
                source_kind: SourceKind::Admin,
                reason: Some("contract route test".into()),
                ref_type: None,
                ref_id: None,
                idempotency_key: Uuid::new_v4(),
            })
            .await
            .unwrap();
        self.ok(
            p.staff,
            &format!("/staff/arbiters/{}/grant", p.arbiter),
            json!({}),
        )
        .await;
        p
    }

    async fn credits(&self, user: Uuid) -> i64 {
        self.wallet.user_balance(user).await.unwrap().credits
    }

    async fn propose(&self, p: &Parties) -> String {
        let (status, body) = self.call(p.poster, "POST", "", proposal(p)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["id"].as_str().unwrap().to_string()
    }

    async fn active(&self, p: &Parties) -> String {
        let id = self.propose(p).await;
        for user in [p.taker, p.arbiter] {
            self.ok(user, &format!("/{id}/accept"), accept(1)).await;
        }
        assert_eq!(self.status(p.poster, &id).await, "active");
        id
    }

    async fn disputed(&self, p: &Parties) -> String {
        let id = self.active(p).await;
        self.ok(
            p.taker,
            &format!("/{id}/dispute"),
            json!({"reason": "unpaid"}),
        )
        .await;
        id
    }

    async fn status(&self, user: Uuid, id: &str) -> String {
        let d = self.get(user, &format!("/{id}")).await;
        d["contract"]["status"].as_str().unwrap().to_string()
    }

    async fn milestones(&self, user: Uuid, id: &str) -> Value {
        self.get(user, &format!("/{id}")).await["contract"]["milestones"].clone()
    }

    async fn last_event(&self, user: Uuid, id: &str) -> i64 {
        let d = self.get(user, &format!("/{id}")).await;
        d["events"].as_array().unwrap().last().unwrap()["event_id"]
            .as_i64()
            .unwrap()
    }

    async fn queue(&self, staff: Uuid) -> Vec<String> {
        ids(&self.get(staff, "/staff/disputes?limit=100").await)
    }
}

fn ids(list: &Value) -> Vec<String> {
    list["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["contract_id"].as_str().unwrap().to_string())
        .collect()
}

fn proposal(p: &Parties) -> Value {
    json!({
        "as_role": "poster", "counterparty_id": p.taker, "arbiter_id": p.arbiter,
        "milestones": [{"title": "sketch", "amount": 100}, {"title": "final", "amount": 200}],
        "arbiter_fee": 30, "idempotency_key": Uuid::new_v4(),
    })
}

fn accept(version: i32) -> Value {
    json!({"terms_version": version, "idempotency_key": Uuid::new_v4()})
}

fn decision(to_taker: i64) -> Value {
    json!({"to_taker": to_taker, "reason": "read the work", "idempotency_key": Uuid::new_v4()})
}

fn key() -> Value {
    json!({"idempotency_key": Uuid::new_v4()})
}

#[tokio::test]
async fn a_contract_runs_from_proposal_to_completion() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let body = proposal(&p);
    let (_, first) = api.call(p.poster, "POST", "", body.clone()).await;
    let (_, again) = api.call(p.poster, "POST", "", body).await;
    assert_eq!(first, again, "a retry proposes once");
    let id = first["id"].as_str().unwrap();

    let terms = json!({"terms_version": 1, "milestones": [], "arbiter_fee": 20});
    assert_eq!(
        api.post(p.arbiter, &format!("/{id}/terms"), terms.clone())
            .await,
        StatusCode::FORBIDDEN
    );
    api.ok(p.taker, &format!("/{id}/terms"), terms).await;
    assert_eq!(
        api.post(p.taker, &format!("/{id}/accept"), accept(1)).await,
        StatusCode::CONFLICT,
        "stale terms"
    );
    for user in [p.poster, p.taker, p.arbiter] {
        api.ok(user, &format!("/{id}/accept"), accept(2)).await;
    }
    assert_eq!(api.credits(p.poster).await, 1_000 - 320);

    assert_eq!(
        api.post(p.poster, &format!("/{id}/milestones/1/submit"), json!({}))
            .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api.post(p.poster, &format!("/{id}/milestones/1/release"), key())
            .await,
        StatusCode::CONFLICT,
        "not submitted yet"
    );
    for seq in 1..=2 {
        api.ok(
            p.taker,
            &format!("/{id}/milestones/{seq}/submit"),
            json!({"note": "done"}),
        )
        .await;
        assert_eq!(
            api.post(p.taker, &format!("/{id}/milestones/{seq}/release"), key())
                .await,
            StatusCode::FORBIDDEN
        );
        api.ok(p.poster, &format!("/{id}/milestones/{seq}/release"), key())
            .await;
    }

    let d = api.get(p.taker, &format!("/{id}")).await;
    assert_eq!(d["contract"]["status"], "completed");
    assert_eq!(d["contract"]["currency"], "credits");
    assert_eq!(d["contract"]["milestones"][1]["to_taker"], 200);
    assert_eq!(d["events"][0]["kind"], "proposed");
    assert_eq!(api.credits(p.poster).await, 1_000 - 300, "the fee returns");
    assert!(api.credits(p.taker).await > 0);
}

#[tokio::test]
async fn only_the_parties_and_staff_read_a_contract() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.propose(&p).await;
    let viewer = api.staff(VIEW).await;
    for user in [p.poster, p.taker, p.arbiter, viewer] {
        assert_eq!(api.status(user, &id).await, "proposed");
    }
    let outsider = api.user().await;
    let (status, body) = api
        .call(outsider, "GET", &format!("/{id}"), Value::Null)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found");
    for (action, body) in [
        ("accept", accept(1)),
        ("cancel", json!({})),
        ("decline", json!({})),
        ("dispute", json!({"reason": "x"})),
        ("terms", json!({"terms_version": 1, "milestones": []})),
        ("milestones/1/submit", json!({})),
        ("milestones/1/release", key()),
    ] {
        assert_eq!(
            api.post(outsider, &format!("/{id}/{action}"), body).await,
            StatusCode::FORBIDDEN,
            "{action}"
        );
    }

    let second = api.propose(&p).await;
    assert_eq!(
        ids(&api.get(p.taker, "/me").await),
        [second.clone(), id.clone()]
    );
    let arbitrates = api.get(p.arbiter, "/me?role=arbiter&status=proposed").await;
    assert_eq!(ids(&arbitrates).len(), 2);
    assert!(ids(&api.get(p.poster, "/me?role=taker").await).is_empty());
    assert!(ids(&api.get(outsider, "/me").await).is_empty());
    let head = api.get(p.poster, "/me?limit=1").await;
    assert_eq!(ids(&head)[0], second);
    let at = head["contracts"][0]["created_at"]
        .as_str()
        .unwrap()
        .replace('+', "%2B");
    let next = format!("/me?before_created_at={at}&before_id={second}");
    assert_eq!(ids(&api.get(p.poster, &next).await), [id]);
}

#[tokio::test]
async fn an_arbiter_acts_only_in_a_dispute() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.active(&p).await;
    let decide = format!("/{id}/milestones/1/decide");
    assert_eq!(
        api.post(p.arbiter, &decide, decision(100)).await,
        StatusCode::CONFLICT
    );
    api.ok(
        p.poster,
        &format!("/{id}/dispute"),
        json!({"reason": "late"}),
    )
    .await;
    for user in [p.poster, p.taker, p.staff] {
        assert_eq!(
            api.post(user, &decide, decision(100)).await,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        api.post(p.arbiter, &decide, decision(101)).await,
        StatusCode::BAD_REQUEST
    );
    api.ok(p.arbiter, &decide, decision(40)).await;
    api.ok(
        p.arbiter,
        &format!("/{id}/milestones/2/decide"),
        decision(0),
    )
    .await;
    let d = api.get(p.poster, &format!("/{id}")).await;
    assert_eq!(d["contract"]["status"], "completed");
    assert_eq!(d["contract"]["milestones"][0]["status"], "split");
    assert_eq!(d["contract"]["milestones"][1]["status"], "refunded");
    assert_eq!(api.credits(p.arbiter).await, 30);
}

#[tokio::test]
async fn an_active_contract_cancels_once_both_ask() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.active(&p).await;
    let cancel = format!("/{id}/cancel");
    api.ok(p.poster, &cancel, json!({"reason": "changed plans"}))
        .await;
    let d = api.get(p.taker, &format!("/{id}")).await;
    assert_eq!(d["contract"]["status"], "active");
    assert!(d["contract"]["poster_cancel_requested_at"].is_string());
    api.ok(p.taker, &cancel, json!({})).await;
    assert_eq!(api.status(p.taker, &id).await, "cancelled");
    assert_eq!(api.credits(p.poster).await, 1_000);
}

#[tokio::test]
async fn a_terms_change_without_milestones_keeps_them() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.propose(&p).await;
    let before = api.milestones(p.poster, &id).await;
    assert_eq!(before.as_array().unwrap().len(), 2);
    let terms = format!("/{id}/terms");
    for body in [
        json!({"terms_version": 1, "arbiter_fee": 20}),
        json!({"terms_version": 2, "arbiter_fee": 10, "milestones": []}),
    ] {
        api.ok(p.taker, &terms, body).await;
        assert_eq!(api.milestones(p.poster, &id).await, before);
    }
    assert_eq!(
        api.post(p.taker, &terms, json!({"terms_version": 3})).await,
        StatusCode::BAD_REQUEST,
        "nothing to change"
    );
    let one = json!({"terms_version": 3, "milestones": [{"title": "all", "amount": 300}]});
    api.ok(p.taker, &terms, one).await;
    assert_eq!(api.milestones(p.poster, &id).await[0]["title"], "all");
}

#[tokio::test]
async fn a_cancel_is_refused_once_the_contract_moved_on() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let seen = |event: i64| json!({"last_event_id": event});

    let id = api.propose(&p).await;
    let cancel = format!("/{id}/cancel");
    let proposed = api.last_event(p.poster, &id).await;
    for user in [p.taker, p.arbiter] {
        api.ok(user, &format!("/{id}/accept"), accept(1)).await;
    }
    assert_eq!(
        api.post(p.poster, &cancel, seen(proposed)).await,
        StatusCode::CONFLICT,
        "the proposal became active"
    );
    let active = api.last_event(p.poster, &id).await;
    api.ok(p.taker, &cancel, seen(active)).await;
    assert_eq!(
        api.post(p.poster, &cancel, seen(active)).await,
        StatusCode::CONFLICT,
        "the ask would now complete the cancel"
    );
    let asked = api.last_event(p.poster, &id).await;
    api.ok(p.taker, &format!("/{id}/milestones/1/submit"), json!({}))
        .await;
    assert_eq!(
        api.post(p.poster, &cancel, seen(asked)).await,
        StatusCode::CONFLICT,
        "a milestone was submitted"
    );
    assert_eq!(api.status(p.poster, &id).await, "active");
    assert_eq!(api.credits(p.poster).await, 1_000 - 330);

    let now = api.last_event(p.poster, &id).await;
    api.ok(p.poster, &cancel, seen(now)).await;
    assert_eq!(api.status(p.poster, &id).await, "cancelled");
    assert_eq!(api.credits(p.poster).await, 1_000);

    let missing = format!("/{}/cancel", Uuid::new_v4());
    assert_eq!(
        api.post(p.poster, &missing, seen(now)).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_decline_is_refused_once_the_contract_moved_on() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.propose(&p).await;
    let decline = format!("/{id}/decline");
    let proposed = api.last_event(p.arbiter, &id).await;
    for user in [p.taker, p.arbiter] {
        api.ok(user, &format!("/{id}/accept"), accept(1)).await;
    }
    api.ok(p.taker, &format!("/{id}/dispute"), json!({"reason": "x"}))
        .await;
    assert_eq!(
        api.post(p.arbiter, &decline, json!({"last_event_id": proposed}))
            .await,
        StatusCode::CONFLICT
    );
    let d = api.get(p.arbiter, &format!("/{id}")).await;
    assert_eq!(d["contract"]["escalated"], false);
    let now = api.last_event(p.arbiter, &id).await;
    api.ok(p.arbiter, &decline, json!({"last_event_id": now}))
        .await;
    let d = api.get(p.arbiter, &format!("/{id}")).await;
    assert_eq!(d["contract"]["escalated"], true);
}

/// Right, stale and guessed event ids all get the answer a body without one gets.
#[tokio::test]
async fn a_stranger_learns_nothing_from_last_event_id() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let outsider = api.user().await;
    for id in [
        api.propose(&p).await,
        api.active(&p).await,
        api.disputed(&p).await,
    ] {
        let before = api.get(p.poster, &format!("/{id}")).await;
        let newest = api.last_event(p.poster, &id).await;
        for action in ["cancel", "decline"] {
            let path = format!("/{id}/{action}");
            let plain = api.call(outsider, "POST", &path, json!({})).await;
            assert_eq!(plain.0, StatusCode::FORBIDDEN, "{action}");
            for event in [0, newest - 1, newest, newest + 1] {
                let body = json!({"last_event_id": event});
                assert_eq!(
                    api.call(outsider, "POST", &path, body).await,
                    plain,
                    "{action} with {event}, newest {newest}"
                );
            }
        }
        assert_eq!(api.get(p.poster, &format!("/{id}")).await, before);
    }
}

#[tokio::test]
async fn of_two_at_once_with_the_same_last_event_one_goes_through() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let one_of = |a: StatusCode, b: StatusCode| {
        let mut got = [a, b];
        got.sort();
        assert_eq!(got, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    };
    for _ in 0..10 {
        let id = api.active(&p).await;
        let cancel = format!("/{id}/cancel");
        let seen = json!({"last_event_id": api.last_event(p.poster, &id).await});
        let (a, b) = tokio::join!(
            api.post(p.poster, &cancel, seen.clone()),
            api.post(p.taker, &cancel, seen)
        );
        one_of(a, b);
        assert_eq!(api.status(p.poster, &id).await, "active");

        let seen = json!({"last_event_id": api.last_event(p.poster, &id).await});
        let second = if a == StatusCode::CONFLICT {
            p.poster
        } else {
            p.taker
        };
        let submit = format!("/{id}/milestones/1/submit");
        let (a, b) = tokio::join!(
            api.post(second, &cancel, seen),
            api.post(p.taker, &submit, json!({}))
        );
        one_of(a, b);
        let cancelled = a == StatusCode::NO_CONTENT;
        let status = if cancelled { "cancelled" } else { "active" };
        assert_eq!(api.status(p.poster, &id).await, status);
        if !cancelled {
            for user in [p.poster, p.taker] {
                api.post(user, &cancel, json!({})).await;
            }
        }
        assert_eq!(api.credits(p.poster).await, 1_000);

        let id = api.propose(&p).await;
        let seen = json!({"last_event_id": api.last_event(p.arbiter, &id).await});
        let (decline, change) = (format!("/{id}/decline"), format!("/{id}/terms"));
        let terms = json!({"terms_version": 1, "arbiter_fee": 20});
        let (a, b) = tokio::join!(
            api.post(p.arbiter, &decline, seen),
            api.post(p.taker, &change, terms)
        );
        one_of(a, b);
    }
}

/// Holds the row as another request would, so the cancel waits on the lock and
/// must read the event written meanwhile.
#[tokio::test]
async fn a_cancel_waiting_on_another_action_sees_it() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.active(&p).await;
    let seen = api.last_event(p.poster, &id).await;
    let mut other = AsyncPgConnection::establish(&api.url).await.unwrap();
    for sql in [
        "BEGIN".to_string(),
        format!(
            "SELECT wallet.service_contract_cancel('{}', '{id}', NULL)",
            p.taker
        ),
    ] {
        sql_query(sql).execute(&mut other).await.unwrap();
    }
    let cancel = format!("/{id}/cancel");
    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        sql_query("COMMIT").execute(&mut other).await.unwrap();
    };
    let (status, ()) = tokio::join!(
        api.post(p.poster, &cancel, json!({"last_event_id": seen})),
        commit
    );
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(api.status(p.poster, &id).await, "active");
}

#[tokio::test]
async fn a_proposal_its_arbiter_declined_reads_without_one() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let id = api.propose(&p).await;
    api.ok(p.arbiter, &format!("/{id}/decline"), json!({}))
        .await;
    let d = api.get(p.poster, &format!("/{id}")).await;
    assert!(d["contract"].get("arbiter_id").is_none());
    assert_eq!(ids(&api.get(p.poster, "/me").await), [id]);
}

#[tokio::test]
async fn escalated_disputes_queue_for_staff_oldest_first() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let viewer = api.staff(VIEW).await;
    let (old, new) = (api.disputed(&p).await, api.disputed(&p).await);
    let queue = api.queue(viewer).await;
    assert!(!queue.contains(&old) && !queue.contains(&new));

    api.ok(p.arbiter, &format!("/{new}/decline"), json!({}))
        .await;
    api.sql(format!(
        "UPDATE wallet.contract SET dispute_deadline = statement_timestamp() WHERE id = '{old}'"
    ))
    .await;
    api.sql("SELECT wallet.service_contract_expire_disputes(1000)".into())
        .await;
    let d = api.get(p.poster, &format!("/{old}")).await;
    assert_eq!(d["contract"]["escalated"], true);
    assert!(
        d["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "escalated" && e.get("actor_id").is_none())
    );
    let mut queue = api.queue(viewer).await;
    queue.retain(|id| *id == old || *id == new);
    assert_eq!(queue, [old.clone(), new.clone()]);

    let decide = format!("/{old}/milestones/1/decide");
    for user in [viewer, p.arbiter] {
        assert_eq!(
            api.post(user, &decide, decision(100)).await,
            StatusCode::FORBIDDEN
        );
    }
    api.ok(p.staff, &decide, decision(100)).await;
    api.ok(
        p.staff,
        &format!("/{old}/milestones/2/decide"),
        decision(200),
    )
    .await;
    assert!(!api.queue(viewer).await.contains(&old));
}

#[tokio::test]
async fn staff_routes_need_the_staff_permission() {
    let Some(api) = Api::connect().await else {
        return;
    };
    let p = api.parties().await;
    let viewer = api.staff(VIEW).await;
    let grant = format!("/staff/arbiters/{}/grant", p.taker);
    let revoke = format!("/staff/arbiters/{}/revoke", p.arbiter);
    for user in [p.poster, viewer] {
        for path in [&grant, &revoke] {
            assert_eq!(
                api.post(user, path, json!({})).await,
                StatusCode::FORBIDDEN,
                "{path}"
            );
        }
    }
    let (status, _) = api
        .call(p.poster, "GET", "/staff/disputes", Value::Null)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let own = format!("/staff/arbiters/{}/grant", p.staff);
    assert_eq!(
        api.post(p.staff, &own, json!({})).await,
        StatusCode::FORBIDDEN
    );

    let id = api.disputed(&p).await;
    api.ok(p.staff, &revoke, json!({"reason": "inactive"}))
        .await;
    assert!(api.queue(p.staff).await.contains(&id));
    let (status, _) = api.call(p.poster, "POST", "", proposal(&p)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a revoked arbiter");
}
