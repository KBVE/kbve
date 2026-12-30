//! # bevy_mapdb
//!
//! Proto-driven map definitions for Bevy games.
//!
//! The map types come from [`kbve_proto`]. [`MapDb`] indexes zones, regions
//! and world object definitions with or without Bevy.
//!
//! ## Loading the registry
//!
//! Pass the encoded `mapdb.binpb` registry to [`MapDb::from_bytes`]. The
//! site also serves individual rows as JSON for search.
//! With Bevy enabled, insert the decoded database as a resource at startup.
//!
//! ```
//! use bevy_mapdb::MapDb;
//!
//! // A small MapRegistry with one zone whose ref is "grove".
//! let bytes = b"\x1a\x07\x12\x05grove";
//! let db = MapDb::from_bytes(bytes).expect("the map registry decodes");
//! assert_eq!(db.zone_count(), 1);
//! assert!(db.get_zone_by_ref("grove").is_some());
//! assert!(MapDb::from_bytes(&bytes[..bytes.len() - 1]).is_err());
//! ```

mod proto;
mod registry;

pub use proto::map;
pub use proto::map::*;
pub use registry::{MapDb, ProtoMapId};

#[cfg(feature = "bevy")]
use bevy::prelude::*;

/// Bevy plugin that registers the [`MapDb`] resource.
///
/// The resource is initialized empty. Games should populate it during
/// startup by calling [`MapDb::from_json`], [`MapDb::from_bytes`],
/// or [`MapDb::from_proto`] and inserting it via [`Commands::insert_resource`].
#[cfg(feature = "bevy")]
pub struct BevyMapDbPlugin;

#[cfg(feature = "bevy")]
impl Plugin for BevyMapDbPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapDb>();
    }
}
