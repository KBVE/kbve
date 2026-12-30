//! # bevy_quests
//!
//! Proto-driven quest definitions for Bevy games.
//!
//! This crate compiles `questdb.proto` into typed Rust structs via `prost` and
//! wraps them in a searchable [`QuestDb`] Bevy resource. It is game-agnostic —
//! any game can load the same proto quest registry and query it by slug, ULID,
//! category, or tags.
//!
//! ## Loading the registry
//!
//! Decode a binary registry and look up a quest by its ref.
//!
//! ```
//! use bevy_quests::{Quest, QuestDb, QuestRegistry};
//! use prost::Message;
//!
//! let bytes = QuestRegistry {
//!     quests: vec![Quest { r#ref: "arrival".into(), ..Default::default() }],
//!     ..Default::default()
//! }.encode_to_vec();
//! let db = QuestDb::from_bytes(&bytes).unwrap();
//! assert!(db.get_by_ref("arrival").is_some());
//! ```
#![deny(missing_docs)]

mod journal;
pub mod json;
mod proto;
mod registry;

pub use proto::quest::*;

pub use journal::{Errand, Hook, Journal, Moved};
pub use registry::{ProtoQuestId, QuestDb};

use bevy::prelude::*;

/// Bevy plugin that registers the [`QuestDb`] resource.
///
/// The resource is initialized empty. Games should populate it during
/// startup by calling [`QuestDb::from_json`], [`QuestDb::from_bytes`],
/// or [`QuestDb::from_proto`] and inserting it via [`Commands::insert_resource`].
pub struct BevyQuestsPlugin;

impl Plugin for BevyQuestsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QuestDb>();
    }
}
