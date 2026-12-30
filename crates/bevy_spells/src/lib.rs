//! # bevy_spells
//!
//! Proto-driven spell definitions for Bevy games.
//!
//! Wraps the generated spell types in a searchable [`SpellDb`] Bevy resource.
//! Game-agnostic — any game loads the same registry and queries it by ref,
//! ULID, school, or rarity. The types come from `schemas/proto` via
//! `kbve-proto`; this crate no longer generates any.
//!
//! ## Loading from proto binary
//!
//! ```rust
//! use bevy_spells::{Element, Rarity, Spell, SpellDb, SpellRegistry};
//! use prost::Message;
//!
//! let bytes = SpellRegistry {
//!     spells: vec![Spell {
//!         r#ref: "ember".into(),
//!         school: Element::Fire as i32,
//!         rarity: Rarity::Rare as i32,
//!         ..Default::default()
//!     }],
//!     ..Default::default()
//! }.encode_to_vec();
//! let db = SpellDb::from_bytes(&bytes)?;
//! assert_eq!(db.find_by_school(Element::Fire)[0].r#ref, "ember");
//! assert_eq!(db.find_by_rarity(Rarity::Rare).len(), 1);
//! # Ok::<(), prost::DecodeError>(())
//! ```

mod proto;
mod registry;

// Re-export the spell types, and the shared enums a spell is described with.
pub use proto::spell::*;
pub use proto::{Element, Rarity};

// Re-export registry types
pub use registry::{ProtoSpellId, SpellDb};

use bevy::prelude::*;

/// Bevy plugin that registers the [`SpellDb`] resource.
///
/// The resource is initialized empty. Games populate it during startup via
/// [`SpellDb::from_bytes`] or [`SpellDb::from_proto`] and insert it with
/// [`Commands::insert_resource`].
pub struct BevySpellsPlugin;

impl Plugin for BevySpellsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SpellDb>();
    }
}
