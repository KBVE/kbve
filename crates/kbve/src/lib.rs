#![allow(dead_code)]

pub mod db;

pub mod error;
pub mod social;

pub mod entity;

#[cfg(any(feature = "gate", feature = "gate-auth"))]
pub mod gate;

pub mod utils;

pub mod web;

pub mod markdown;

#[cfg(feature = "wallet")]
pub mod timestamptz;

#[cfg(feature = "wallet")]
pub mod wallet;

// Referral piggybacks on the wallet pool, so it shares the feature gate.
#[cfg(feature = "wallet")]
pub mod referral;

// MC lot/schematic system. Shares the wallet connection pool because lot
// purchases settle through wallet.service_debit.
#[cfg(feature = "wallet")]
pub mod lot;

pub use holy;

pub use db::*;

pub use entity::*;
pub use utils::*;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExamples;
