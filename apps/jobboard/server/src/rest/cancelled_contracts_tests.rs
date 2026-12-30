//! Contracts cancelled through the real `wallet.service_contract_cancel`, and
//! what the jobboard then makes of the gig.

use super::cancelled_contracts::free;
use super::gig_applications_tests::{PROPOSE_THEN_LOSE_THE_ANSWER, Scene, scene, taker, uuid};
use axum::http::StatusCode;
use std::sync::atomic::Ordering;
use std::time::Duration;
use uuid::Uuid;

const OPEN: i64 = 2;
const FILLED: i64 = 4;
const SHORTLISTED: i32 = 1;
const ACCEPTED: i32 = 2;

impl Scene {
    async fn accepted(&self, id: Uuid) -> Uuid {
        let (st, body) = self.accept(self.poster, id).await;
        assert_eq!(st, StatusCode::OK, "{body}");
        uuid(&body["engagement"]["contract_id"])
    }

    async fn cancel(&self, user: Uuid, contract: Uuid) {
        self.e
            .sql(
                "SELECT wallet.service_contract_cancel($1, $2, NULL)",
                &[&user, &contract],
            )
            .await;
    }

    async fn check(&self) {
        let mut conn = self.e.app.db.write().await.unwrap();
        free(&mut conn, Some(self.gig)).await.unwrap();
    }

    async fn application(&self, id: Uuid) -> i32 {
        let conn = self.e.app.db.write().await.unwrap();
        conn.query_one(
            "SELECT status FROM jobboard.applications WHERE id = $1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0)
    }

    async fn contract_of_gig(&self) -> Option<Uuid> {
        let conn = self.e.app.db.write().await.unwrap();
        conn.query_opt(
            "SELECT contract_id FROM jobboard.engagements WHERE gig_id = $1",
            &[&self.gig],
        )
        .await
        .unwrap()
        .and_then(|r| r.get(0))
    }

    async fn activate(&self, contract: Uuid) {
        self.e
            .sql(
                "SELECT wallet.service_credit(a.id, 'credits', 320000000, 'admin', 'test',
                        'test', 1, gen_random_uuid())
                 FROM wallet.account a WHERE a.kind = 'user' AND a.user_id = $1",
                &[&self.poster],
            )
            .await;
        for user in [self.taker, self.arbiter] {
            self.e
                .sql(
                    "SELECT wallet.service_contract_accept($1, $2, 1, gen_random_uuid())",
                    &[&user, &contract],
                )
                .await;
        }
        assert_eq!(self.contract_status(contract).await, "active");
    }

    async fn contract_status(&self, contract: Uuid) -> String {
        let conn = self.e.app.db.write().await.unwrap();
        conn.query_one(
            "SELECT status::text FROM wallet.contract WHERE id = $1",
            &[&contract],
        )
        .await
        .unwrap()
        .get(0)
    }
}

#[tokio::test]
async fn either_side_cancelling_a_proposal_reopens_the_gig() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let rival = taker(&s.e, "rival").await;
    let second = s.applied(rival).await;

    for by in [s.poster, s.taker] {
        let contract = s.accepted(id).await;
        s.check().await;
        assert_eq!(s.contract_of_gig().await, Some(contract), "still proposed");

        s.cancel(by, contract).await;
        let path = format!("/gigs/{}/applications", s.gig);
        let (st, body) = s.e.call("GET", &path, Some(s.poster), None).await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(body["applications"][0]["gig_status"], OPEN, "{body}");
        assert_eq!(s.contract_of_gig().await, None);
        assert_eq!(s.application(id).await, SHORTLISTED);
        assert_eq!(s.application(second).await, 0);
        assert_eq!(s.gig_status().await, OPEN);
    }

    s.accepted(second).await;
    assert_eq!(s.matched().await, (1, 3));
    assert_eq!(s.gig_status().await, FILLED);
}

#[tokio::test]
async fn the_sweep_needs_nobody_to_look() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let contract = s.accepted(id).await;
    s.cancel(s.taker, contract).await;
    let mut conn = s.e.app.db.write().await.unwrap();
    free(&mut conn, None).await.unwrap();
    drop(conn);
    // Another test's sweep may hold the row for a moment.
    s.check().await;
    assert_eq!(s.gig_status().await, OPEN);
    assert_eq!(s.contract_of_gig().await, None);
}

#[tokio::test]
async fn a_late_check_leaves_a_newer_match_alone() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let old = s.accepted(id).await;
    s.cancel(s.taker, old).await;
    for _ in 0..2 {
        s.check().await;
        assert_eq!(s.gig_status().await, OPEN);
        assert_eq!(s.application(id).await, SHORTLISTED);
    }

    let new = s.accepted(id).await;
    assert_ne!(new, old);
    s.check().await;
    assert_eq!(s.contract_of_gig().await, Some(new));
    assert_eq!(s.application(id).await, ACCEPTED);
    assert_eq!(s.gig_status().await, FILLED);
}

#[tokio::test]
async fn a_gig_that_left_filled_meanwhile_keeps_its_state() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    for status in [1i32, 8, 16] {
        let set = "UPDATE jobboard.gigs SET status = $2 WHERE id = $1";
        s.e.sql(set, &[&s.gig, &2i32]).await;
        let contract = s.accepted(id).await;
        s.e.sql(set, &[&s.gig, &status]).await;
        s.cancel(s.poster, contract).await;
        s.check().await;
        assert_eq!(s.gig_status().await, i64::from(status));
        assert_eq!(s.contract_of_gig().await, None);
        assert_eq!(s.application(id).await, SHORTLISTED);
    }
}

#[tokio::test]
async fn a_cancelled_contract_whose_answer_was_lost_is_found() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    s.wallet
        .mode
        .store(PROPOSE_THEN_LOSE_THE_ANSWER, Ordering::SeqCst);
    assert_eq!(s.accept(s.poster, id).await.0, StatusCode::BAD_GATEWAY);
    s.check().await;
    assert_eq!(s.matched().await, (1, 1), "proposed, so it stands");

    s.e.sql(
        "SELECT wallet.service_contract_cancel($1, id, NULL) FROM wallet.contract WHERE gig_id = $2",
        &[&s.taker, &s.gig],
    )
    .await;
    s.check().await;
    assert_eq!(s.matched().await, (0, 1));
    assert_eq!(s.gig_status().await, OPEN);
}

/// What these should do is the owner's to decide, so the match stands.
#[tokio::test]
async fn a_contract_that_activated_changes_nothing_here() {
    for completes in [false, true] {
        let Some(s) = scene().await else { return };
        let id = s.applied(s.taker).await;
        let contract = s.accepted(id).await;
        s.activate(contract).await;
        if completes {
            s.e.sql(
                "SELECT wallet.service_contract_submit($1, $2, 1, NULL)",
                &[&s.taker, &contract],
            )
            .await;
            s.e.sql(
                "SELECT wallet.service_contract_release($1, $2, 1, gen_random_uuid())",
                &[&s.poster, &contract],
            )
            .await;
            assert_eq!(s.contract_status(contract).await, "completed");
        } else {
            s.cancel(s.poster, contract).await;
            s.cancel(s.taker, contract).await;
            assert_eq!(s.contract_status(contract).await, "cancelled");
        }
        s.check().await;
        assert_eq!(s.contract_of_gig().await, Some(contract));
        assert_eq!(s.application(id).await, ACCEPTED);
        assert_eq!(s.gig_status().await, FILLED);
    }
}

/// An accept holds the engagement while the wallet answers; the check must not wait for it.
#[tokio::test]
async fn a_check_skips_an_engagement_an_accept_holds() {
    let Some(s) = scene().await else { return };
    let id = s.applied(s.taker).await;
    let contract = s.accepted(id).await;
    s.cancel(s.taker, contract).await;

    let mut conn = s.e.app.db.write().await.unwrap();
    let tx = conn.transaction().await.unwrap();
    tx.execute(
        "SELECT 1 FROM jobboard.engagements WHERE gig_id = $1 FOR UPDATE",
        &[&s.gig],
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), s.check())
        .await
        .expect("the check waited for the lock");
    assert_eq!(s.gig_status().await, FILLED);
    tx.rollback().await.unwrap();
    drop(conn);

    s.check().await;
    assert_eq!(s.gig_status().await, OPEN);
}

#[tokio::test]
async fn a_cancel_racing_an_accept_leaves_one_match_or_none() {
    let Some(s) = scene().await else { return };
    let mut current = s.applied(s.taker).await;
    let rival = taker(&s.e, "rival").await;
    let mut other = s.applied(rival).await;

    for round in 0..8 {
        let contract = s.accepted(current).await;
        let (_, _, (st, body), _) = tokio::join!(
            s.cancel(s.poster, contract),
            s.check(),
            s.accept(s.poster, other),
            s.check(),
        );
        s.check().await;
        assert_eq!(s.application(current).await, SHORTLISTED, "round {round}");
        if st == StatusCode::OK {
            let new = uuid(&body["engagement"]["contract_id"]);
            assert_eq!(s.contract_of_gig().await, Some(new));
            assert_eq!(s.application(other).await, ACCEPTED);
            assert_eq!(s.gig_status().await, FILLED);
            s.cancel(s.poster, new).await;
            s.check().await;
        } else {
            assert_eq!(st, StatusCode::CONFLICT, "{body}");
        }
        assert_eq!(s.contract_of_gig().await, None);
        assert_eq!(s.gig_status().await, OPEN);
        (current, other) = (other, current);
    }
}
