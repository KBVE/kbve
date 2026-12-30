//! # bevy_items
//!
//! Proto-driven item definitions for Bevy games.
//!
//! This crate compiles `itemdb.proto` into typed Rust structs via `prost` and
//! wraps them in a searchable [`ItemDb`] Bevy resource. It is game-agnostic —
//! any game can load the same proto item registry and query it by slug, ULID,
//! type flags, or rarity.
//!
//! ## Loading the registry
//!
//! Decode a binary registry and look up an item by its ref.
//!
//! ```rust
//! use bevy_items::{Item, ItemDb, ItemRegistry};
//! use prost::Message;
//!
//! let bytes = ItemRegistry {
//!     items: vec![Item { r#ref: "ore".into(), ..Default::default() }],
//!     ..Default::default()
//! }.encode_to_vec();
//! let db = ItemDb::from_bytes(&bytes).unwrap();
//! assert!(db.get_by_ref("ore").is_some());
//! ```

#[cfg(feature = "inventory")]
pub mod inventory_adapter;
pub mod json;
pub mod profession;
mod proto;
mod registry;

// Re-export all proto-generated item types
pub use proto::item::*;
pub use proto::{Element, EquipSlot, Extension, ItemAmount, Rarity};

// Re-export registry types
pub use registry::{ItemDb, ProtoItemId};

#[cfg(feature = "bevy")]
use bevy::prelude::*;

/// Bevy plugin that registers the [`ItemDb`] resource.
///
/// The resource is initialized empty. Games should populate it during
/// startup by calling [`ItemDb::from_json`], [`ItemDb::from_bytes`],
/// or [`ItemDb::from_proto`] and inserting it via [`Commands::insert_resource`].
#[cfg(feature = "bevy")]
pub struct BevyItemsPlugin;

#[cfg(feature = "bevy")]
impl Plugin for BevyItemsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ItemDb>();
    }
}
