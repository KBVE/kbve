//! Typed errors emitted by the lot client.
//!
//! Maps Postgres SQLSTATEs raised by the `mc.service_*` /
//! `public.proxy_*` functions to dedicated variants. The mapping is
//! conservative: structural SQLSTATEs (CheckViolation, NotNullViolation,
//! ExclusionViolation, UniqueViolation) get dedicated variants; raised
//! exception messages get prefix-matched against a small known set.

use diesel::result::{DatabaseErrorKind, Error as DieselError};
use thiserror::Error;

use crate::wallet::error::WalletError;

#[derive(Debug, Error)]
pub enum LotError {
    #[error("not authenticated")]
    NotAuthenticated,

    #[error("not authorized")]
    NotAuthorized,

    #[error("lot not found")]
    LotNotFound,

    #[error("schematic not found")]
    SchematicNotFound,

    #[error("build job not found")]
    BuildNotFound,

    #[error("lot not vacant")]
    LotNotVacant,

    #[error("lot not owned by caller")]
    LotNotOwned,

    #[error("{0}")]
    LotNotReady(String),

    #[error("lot already has an active queued/claimed job")]
    ActiveJobConflict,

    #[error("lot builds are not open yet; nothing was charged")]
    BuildsNotOpen,

    #[error("chunk overlap with existing lot")]
    ChunkOverlap,

    #[error("idempotency_key reused with different payload")]
    ReplayMismatch,

    #[error(
        "the buyer was not shown the price: it is {price_credits} credits and {price_khash} khash"
    )]
    PriceChanged {
        price_credits: i64,
        price_khash: i64,
    },

    #[error("insufficient funds")]
    InsufficientFunds,

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("null argument: {0}")]
    NullArgument(String),

    #[error("wallet: {0}")]
    Wallet(#[from] WalletError),

    #[error("pool error: {0}")]
    Pool(String),

    #[error(transparent)]
    Db(#[from] DieselError),
}

impl LotError {
    pub fn from_diesel(e: DieselError) -> Self {
        if let DieselError::DatabaseError(kind, ref info) = e {
            match kind {
                DatabaseErrorKind::UniqueViolation => {
                    // uq_mc_lot_build_log_one_active_per_lot fires when
                    // queue / retry races with an existing active job.
                    if info.constraint_name() == Some("uq_mc_lot_build_log_one_active_per_lot") {
                        return LotError::ActiveJobConflict;
                    }
                    return LotError::InvalidArgument(info.message().to_string());
                }
                DatabaseErrorKind::ExclusionViolation => {
                    return LotError::ChunkOverlap;
                }
                DatabaseErrorKind::CheckViolation => {
                    return LotError::InvalidArgument(info.message().to_string());
                }
                DatabaseErrorKind::NotNullViolation => {
                    return LotError::NullArgument(info.message().to_string());
                }
                DatabaseErrorKind::SerializationFailure => {
                    return LotError::ReplayMismatch;
                }
                DatabaseErrorKind::ForeignKeyViolation => {
                    let m = info.message().to_lowercase();
                    if m.contains("schematic") {
                        return LotError::SchematicNotFound;
                    }
                    return LotError::LotNotFound;
                }
                _ => {}
            }
            if let Some(now) = info.details().and_then(price_now) {
                return now;
            }
            if let Some(err) = classify_message(info.message()) {
                return err;
            }
        }
        LotError::Db(e)
    }
}

/// The DETAIL of `mc._refuse_other_price`; no other refusal carries one like it.
fn price_now(detail: &str) -> Option<LotError> {
    let now: serde_json::Value = serde_json::from_str(detail).ok()?;
    Some(LotError::PriceChanged {
        price_credits: now["price_credits"].as_i64()?,
        price_khash: now["price_khash"].as_i64()?,
    })
}

fn classify_message(msg: &str) -> Option<LotError> {
    let m = msg.to_lowercase();
    if m.contains("not authenticated") {
        return Some(LotError::NotAuthenticated);
    }
    if m.contains("service_role required") || m.contains("not owned by caller") {
        return Some(LotError::NotAuthorized);
    }
    if m.contains("builds are not open") {
        return Some(LotError::BuildsNotOpen);
    }
    if m.contains("already used for a different") {
        return Some(LotError::ReplayMismatch);
    }
    if m.contains("lot not found") || (m.starts_with("lot ") && m.contains(" does not exist")) {
        return Some(LotError::LotNotFound);
    }
    if m.contains("schematic")
        && (m.contains("not found") || m.contains("disabled") || m.contains(" does not exist"))
    {
        return Some(LotError::SchematicNotFound);
    }
    if m.contains("build") && m.contains("not found") {
        return Some(LotError::BuildNotFound);
    }
    if m.contains("not vacant") || m.contains("no longer vacant") {
        return Some(LotError::LotNotVacant);
    }
    if m.contains("buildable state")
        || m.contains("nothing to demolish")
        || m.contains("no longer demolishable")
    {
        return Some(LotError::LotNotReady(msg.to_string()));
    }
    if m.contains("not owned") || m.contains("does not own") {
        return Some(LotError::LotNotOwned);
    }
    if m.contains("active queued/claimed job") || m.contains("active build job") {
        return Some(LotError::ActiveJobConflict);
    }
    if m.contains("idempotency_key reused") {
        return Some(LotError::ReplayMismatch);
    }
    if m.contains("insufficient funds") || m.contains("has no wallet account") {
        return Some(LotError::InsufficientFunds);
    }
    if m.contains("cannot be null") || m.contains("is required") {
        return Some(LotError::NullArgument(msg.to_string()));
    }
    if m.contains("invalid")
        || m.contains("must be")
        || m.contains("cannot retry")
        || m.contains("cannot be empty")
        || m.contains("does not fit")
        || m.contains(" exceeds ")
    {
        return Some(LotError::InvalidArgument(msg.to_string()));
    }
    None
}

impl From<bb8::RunError<diesel_async::pooled_connection::PoolError>> for LotError {
    fn from(e: bb8::RunError<diesel_async::pooled_connection::PoolError>) -> Self {
        LotError::Pool(e.to_string())
    }
}

impl From<diesel_async::pooled_connection::PoolError> for LotError {
    fn from(e: diesel_async::pooled_connection::PoolError) -> Self {
        LotError::Pool(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, LotError>;

#[cfg(test)]
mod tests {
    use super::*;

    // Messages as mc.service_purchase_lot, _queue_build_on_lot and _queue_demolish_lot raise them.
    #[test]
    fn every_refusal_of_an_order_is_told_from_an_outage() {
        use LotError as E;
        let is = |msg: &str, want: fn(&E) -> bool| {
            let got = classify_message(msg);
            assert!(got.as_ref().is_some_and(want), "{msg}: {got:?}");
        };
        for what in ["build request", "request", "lot/buyer"] {
            is(
                &format!("idempotency_key d547 already used for a different {what}"),
                |e| matches!(e, E::ReplayMismatch),
            );
        }
        is("lot a_1 does not exist", |e| matches!(e, E::LotNotFound));
        is("schematic hut does not exist", |e| {
            matches!(e, E::SchematicNotFound)
        });
        is("schematic hut is disabled", |e| {
            matches!(e, E::SchematicNotFound)
        });
        is("user d547 does not own lot a_1", |e| {
            matches!(e, E::LotNotOwned)
        });
        is("lot a_1 is not vacant (state=1)", |e| {
            matches!(e, E::LotNotVacant)
        });
        is("lot a_1 no longer vacant at purchase commit", |e| {
            matches!(e, E::LotNotVacant)
        });
        for msg in [
            "lot a_1 is not in a buildable state (state=3)",
            "lot a_1 no longer in a buildable state at queue commit",
            "lot a_1 has nothing to demolish (state=1)",
            "lot a_1 no longer demolishable at queue commit",
        ] {
            is(msg, |e| matches!(e, E::LotNotReady(_)));
        }
        is(
            "lot builds are not open: no server is building right now",
            |e| matches!(e, E::BuildsNotOpen),
        );
        is("user d547 has no wallet account", |e| {
            matches!(e, E::InsufficientFunds)
        });
        for msg in [
            "lot_id cannot be empty",
            "schematic hut (99x1) does not fit lot a_1 (16x16)",
            "schematic hut at anchor_y=300 exceeds world height",
            "lot a_1 exceeds phase-0 build cap (chunks=65, max=64)",
        ] {
            is(msg, |e| matches!(e, E::InvalidArgument(_)));
        }
        assert!(classify_message("connection reset by peer").is_none());
    }

    struct Raised(&'static str, Option<&'static str>);

    impl diesel::result::DatabaseErrorInformation for Raised {
        fn message(&self) -> &str {
            self.0
        }
        fn details(&self) -> Option<&str> {
            self.1
        }
        fn hint(&self) -> Option<&str> {
            None
        }
        fn table_name(&self) -> Option<&str> {
            None
        }
        fn column_name(&self) -> Option<&str> {
            None
        }
        fn constraint_name(&self) -> Option<&str> {
            None
        }
        fn statement_position(&self) -> Option<i32> {
            None
        }
    }

    #[test]
    fn a_refusal_over_the_price_carries_the_price() {
        let raised = |detail| {
            LotError::from_diesel(DieselError::DatabaseError(
                DatabaseErrorKind::Unknown,
                Box::new(Raised(
                    "lot a_1 costs 600 credits and 40 khash; the price sent must be the same",
                    detail,
                )),
            ))
        };
        assert!(matches!(
            raised(Some(r#"{"price_khash": 40, "price_credits": 600}"#)),
            LotError::PriceChanged {
                price_credits: 600,
                price_khash: 40
            }
        ));
        for other in [None, Some("Key (lot_id)=(a_1)"), Some("{}")] {
            assert!(matches!(raised(other), LotError::InvalidArgument(_)));
        }
    }
}
