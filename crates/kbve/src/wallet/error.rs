//! Typed errors emitted by the wallet client, classified by the SQLSTATE the
//! `wallet.*` / `store.*` / `public.proxy_*` functions raise.

use diesel::result::{DatabaseErrorKind, Error as DieselError};
use thiserror::Error;

use super::sqlstate::{BROKEN_INVARIANTS, is_staff_refusal, raise_of};
use super::types::StoreTotal;

#[derive(Debug, Error)]
pub enum WalletError {
    #[error("insufficient funds")]
    InsufficientFunds,

    #[error("idempotency_key reused with different payload")]
    ReplayMismatch,

    #[error("balance overflow")]
    Overflow,

    #[error("not authorized")]
    NotAuthorized,

    #[error("not authenticated")]
    NotAuthenticated,

    #[error("wallet account missing for caller")]
    AccountMissing,

    #[error("null argument: {0}")]
    NullArgument(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("the buyer was not shown the price: it is {unit_price} each, {} {} in all", now.total, now.currency.as_pg())]
    PriceChanged { unit_price: i64, now: StoreTotal },

    #[error("coupon not redeemable: {0}")]
    CouponNotRedeemable(String),

    #[error("coupon expired")]
    CouponExpired,

    #[error("feature not implemented: {0}")]
    Unimplemented(String),

    #[error("mfa required for this transition")]
    MfaRequired,

    #[error("pool error: {0}")]
    Pool(String),

    #[error(transparent)]
    Db(#[from] DieselError),
}

impl WalletError {
    pub fn from_diesel(e: DieselError) -> Self {
        let mapped = match &e {
            DieselError::DatabaseError(kind, info) => {
                let msg = info.message();
                let code = match kind {
                    DatabaseErrorKind::UniqueViolation => Some("23505"),
                    DatabaseErrorKind::ForeignKeyViolation => Some("23503"),
                    DatabaseErrorKind::CheckViolation => Some("23514"),
                    DatabaseErrorKind::NotNullViolation => Some("23502"),
                    DatabaseErrorKind::SerializationFailure => Some("40001"),
                    _ if is_staff_refusal(msg) => Some("P2003"),
                    _ => match raise_of(msg) {
                        Some((_, format)) if BROKEN_INVARIANTS.contains(&format) => None,
                        raised => raised.map(|(code, _)| code),
                    },
                };
                code.and_then(|c| Self::from_sqlstate(c, msg))
            }
            _ => None,
        };
        mapped.unwrap_or(WalletError::Db(e))
    }

    /// `None` is a fault rather than a refusal: a broken invariant (P1008,
    /// WLT02, the append-only guards) or a code the functions do not raise.
    pub fn from_sqlstate(code: &str, msg: &str) -> Option<Self> {
        let m = || msg.to_string();
        Some(match code {
            "WLT01" => WalletError::AccountMissing,
            "53100" => WalletError::InsufficientFunds,
            "22003" | "INV16" => WalletError::Overflow,
            "28000" => WalletError::NotAuthenticated,
            "INV30" => WalletError::MfaRequired,
            "22004" | "23502" => WalletError::NullArgument(m()),
            "22001" | "22023" | "23514" | "P1009" | "P1010" | "P2004" | "P2006" | "INV13"
            | "INV15" => WalletError::InvalidArgument(m()),
            "23503" | "P0002" | "P1001" | "P2001" | "INV10" => WalletError::NotFound(m()),
            "23505" | "55006" | "P1002" | "P1003" | "P1004" | "P1005" | "P1006" | "P1007"
            | "P1020" | "P2002" | "P2005" | "P2007" | "INV12" | "INV20" | "INV21" | "INV22" => {
                WalletError::Conflict(m())
            }
            "40001" | "P1012" => WalletError::ReplayMismatch,
            "P1013" | "P2003" | "INV11" | "INV23" => WalletError::NotAuthorized,
            "42501" if msg == "coupon expired" => WalletError::CouponExpired,
            "42501" if msg.contains("coupon") => WalletError::CouponNotRedeemable(m()),
            "42501" => WalletError::NotAuthorized,
            "0A000" | "P1011" => WalletError::Unimplemented(m()),
            _ => return None,
        })
    }
}

impl From<bb8::RunError<diesel_async::pooled_connection::PoolError>> for WalletError {
    fn from(e: bb8::RunError<diesel_async::pooled_connection::PoolError>) -> Self {
        WalletError::Pool(e.to_string())
    }
}

impl From<diesel_async::pooled_connection::PoolError> for WalletError {
    fn from(e: diesel_async::pooled_connection::PoolError) -> Self {
        WalletError::Pool(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, WalletError>;

#[cfg(test)]
mod classify_tests {
    use super::*;
    use crate::wallet::sqlstate::RAISED;

    fn raised(kind: DatabaseErrorKind, msg: &str) -> WalletError {
        WalletError::from_diesel(DieselError::DatabaseError(kind, Box::new(msg.to_string())))
    }

    fn unknown(msg: &str) -> WalletError {
        raised(DatabaseErrorKind::Unknown, msg)
    }

    #[test]
    fn a_market_or_store_refusal_is_a_4xx_variant() {
        for msg in [
            "listing 12 not found",
            "store product hat not found",
            "store product hat not active",
            "store variant 4 not found or not active",
            "order 9 not found",
            "pod shipment: no matching order for printful/77",
        ] {
            assert!(matches!(unknown(msg), WalletError::NotFound(_)), "{msg}");
        }
        for msg in [
            "listing 12 not active (status=sold)",
            "listing 12 has expired",
            "amount 5 below min_bid 10",
            "amount 5 must exceed current_bid 10",
            "amount 50 exceeds buy_now_price 40; use buy_now instead",
            "seller cannot bid on own listing",
            "seller cannot buy own listing",
            "listing 12 is buy-now only",
            "listing 12 is auction-only",
            "variant 4 out of stock",
            "order 9 already submitted to POD provider",
            "order 9 already leased for POD fulfillment",
            "order 9 twin no longer revocable (state=held, owner_moved=t)",
        ] {
            assert!(matches!(unknown(msg), WalletError::Conflict(_)), "{msg}");
        }
        assert!(matches!(
            unknown("min_bid must be positive"),
            WalletError::InvalidArgument(_)
        ));
        assert!(matches!(
            unknown("insufficient credits: balance=1, active_holds=0, needed=5"),
            WalletError::InsufficientFunds
        ));
        assert!(matches!(
            unknown("coupon expired"),
            WalletError::CouponExpired
        ));
        assert!(matches!(
            unknown("coupon is not redeemable (status=redeemed)"),
            WalletError::CouponNotRedeemable(_)
        ));
        assert!(matches!(
            unknown("seller_account does not own listing 3"),
            WalletError::NotAuthorized
        ));
        assert!(matches!(
            unknown("wallet_account_missing"),
            WalletError::AccountMissing
        ));
    }

    #[test]
    fn a_contract_refusal_is_a_4xx_variant() {
        let not_found = "contract 0b7c1a52-7d0e-4a8e-9a54-3f0c1d2e9b11 not found";
        assert!(matches!(unknown(not_found), WalletError::NotFound(_)));
        for msg in [
            "only the poster releases a milestone",
            "caller cannot decide this dispute",
            "staff permission required",
        ] {
            assert!(matches!(unknown(msg), WalletError::NotAuthorized), "{msg}");
        }
        for msg in [
            "contract is proposed; cannot dispute",
            "terms_version 1 is stale; current is 2",
            "milestone 1 is open, not submitted",
        ] {
            assert!(matches!(unknown(msg), WalletError::Conflict(_)), "{msg}");
        }
        for msg in [
            "poster, taker and arbiter must be three different users",
            "user 0b7c1a52-7d0e-4a8e-9a54-3f0c1d2e9b11 is not an arbiter",
            "arbiter_fee must be between 0 and 10% of total",
        ] {
            assert!(
                matches!(unknown(msg), WalletError::InvalidArgument(_)),
                "{msg}"
            );
        }
        assert!(matches!(
            unknown("wallet.contract_event is append-only; UPDATE blocked"),
            WalletError::Db(_)
        ));
    }

    #[test]
    fn a_missing_staff_permission_is_not_authorized() {
        let sql = include_str!("../../../../schemas/sql/schema/staff/staff.sql");
        for format in crate::wallet::sqlstate::STAFF_REFUSALS {
            assert!(
                sql.contains(&format!("RAISE EXCEPTION '{format}'")),
                "{format}"
            );
            let msg = format.replace('%', "7");
            assert!(matches!(unknown(&msg), WalletError::NotAuthorized), "{msg}");
        }
    }

    #[test]
    fn diesel_kinds_classify_by_their_sqlstate() {
        assert!(matches!(
            raised(
                DatabaseErrorKind::UniqueViolation,
                "sku x already belongs to another product"
            ),
            WalletError::Conflict(_)
        ));
        assert!(matches!(
            raised(DatabaseErrorKind::SerializationFailure, "anything"),
            WalletError::ReplayMismatch
        ));
        assert!(matches!(
            raised(DatabaseErrorKind::ForeignKeyViolation, "coupon not found"),
            WalletError::NotFound(_)
        ));
    }

    #[test]
    fn a_broken_invariant_or_unknown_message_stays_a_db_fault() {
        for msg in [
            "winning bid 1 is not current bid 2 for listing 3",
            "wallet_account_duplicate",
            "canceling statement due to statement timeout",
            "listing 12 not found, and more",
        ] {
            assert!(matches!(unknown(msg), WalletError::Db(_)), "{msg}");
        }
    }

    #[test]
    fn an_empty_argument_still_classifies() {
        assert!(matches!(
            unknown("store product  not found"),
            WalletError::NotFound(_)
        ));
    }

    #[test]
    fn caller_text_inside_an_argument_cannot_pass_as_another_raise() {
        let key = "k replay parameter mismatch on bridge_request x";
        let msg =
            format!("idempotency_key {key} replay parameter mismatch on listing 4 (qty differs)");
        assert!(
            matches!(unknown(&msg), WalletError::ReplayMismatch),
            "{msg}"
        );
    }

    #[test]
    fn an_append_only_guard_is_a_db_fault() {
        for msg in [
            "wallet.ledger is append-only; UPDATE blocked",
            "wallet.audit_log is append-only; DELETE blocked",
            "store.order_event is append-only",
        ] {
            assert!(matches!(unknown(msg), WalletError::Db(_)), "{msg}");
        }
    }

    fn sql_raises() -> Vec<(String, String)> {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schemas/sql/schema");
        let mut files = Vec::new();
        for dir in ["wallet", "store"] {
            for entry in std::fs::read_dir(format!("{root}/{dir}")).unwrap() {
                files.push(entry.unwrap().path());
            }
        }
        files.push(format!("{root}/inventory/inventory_rpcs.sql").into());
        let raise = regex::Regex::new(r"(?is)RAISE\s+EXCEPTION\s+'((?:[^']|'')*)'(.*?);").unwrap();
        let errcode = regex::Regex::new(r"ERRCODE\s*=\s*'([A-Z0-9]+)'").unwrap();
        let mut out = Vec::new();
        for f in files {
            let sql = std::fs::read_to_string(&f).unwrap();
            for c in raise.captures_iter(&sql) {
                let code = errcode
                    .captures(&c[2])
                    .map_or("P0001".to_string(), |e| e[1].to_string());
                out.push((code, c[1].replace("''", "'")));
            }
        }
        out
    }

    #[test]
    fn every_raise_in_the_sql_resolves_to_its_own_sqlstate() {
        let raises = sql_raises();
        assert!(raises.len() > 200, "found {} raises", raises.len());
        for (code, format) in &raises {
            if ["23503", "23505", "23514", "40001"].contains(&code.as_str()) {
                continue;
            }
            let sample = format.replace('%', "7");
            assert_eq!(
                raise_of(&sample),
                Some((code.as_str(), format.as_str())),
                "{format}"
            );
            let blank = format.replace('%', "");
            assert_eq!(
                raise_of(&blank).map(|r| r.0),
                Some(code.as_str()),
                "{format}"
            );
        }
        for (code, format) in RAISED {
            assert!(
                raises.iter().any(|(c, f)| c == code && f == format),
                "{code} {format} is no longer raised"
            );
        }
    }
}
