//! The KBVE firewall's checks, run in-process from a `FirewallSnapshot`
//! (docs/plans/firewall).

pub mod bans;
pub mod client_ip;
pub mod filter;
pub mod firewall;
pub mod limit;
pub mod list;
pub mod normalize;
pub mod subject;
pub mod wire;

pub use bans::Bans;
pub use client_ip::client_ip;
pub use filter::{Filter, Outcome};
pub use firewall::{Firewall, Health, REPEAT, Rules};
pub use limit::{Counter, Limit, Limiter, Local, NoStore, Verdict};
pub use normalize::{NORMALIZATION, Normalized, normalize};
pub use subject::{Net, canonical};
pub use wire::{SNAPSHOT_KEY, decode, encode};
