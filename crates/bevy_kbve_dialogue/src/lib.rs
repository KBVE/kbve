//! # bevy_kbve_dialogue
//!
//! Conversation graphs for Bevy games, over `kbve.dialogue.v1`.
//!
//! A graph is a web rather than a tree: it has several entry points, each
//! guarded by a condition and ordered by priority, so the same NPC opens on a
//! different line depending on what the player has done. Graphs are addressed
//! by reference, so several NPCs can share one and a quest choice can drop the
//! player into the middle of one.
//!
//! This crate holds the registry and the rules -- which entry applies, which
//! choices are offered, where a node leads. It does not run a conversation:
//! that is the caller's loop, because what a line does on screen is a game's
//! own business.
//!
//! ```rust
//! use bevy_kbve_dialogue::{Book, DialogueEntry, DialogueGraph, DialogueNode,
//!     DialogueNodeKind, Memory};
//!
//! let graph = DialogueGraph {
//!     r#ref: "keeper".into(),
//!     entries: vec![DialogueEntry { node_id: "hello".into(), ..Default::default() }],
//!     nodes: vec![DialogueNode {
//!         id: "hello".into(),
//!         kind: DialogueNodeKind::Line as i32,
//!         texts: vec!["Welcome".into()],
//!         ..Default::default()
//!     }],
//!     ..Default::default()
//! };
//! let book = Book::compile([graph]).unwrap();
//! let id = book.graph_id("keeper").unwrap();
//! let node = book.open(id, &mut Memory::default(), &(), &mut |_| {}).unwrap();
//! assert_eq!(&*book.node(node).unwrap().texts[0], "Welcome");
//! ```
#![deny(missing_docs)]

mod book;
#[cfg(feature = "bevy")]
mod context;
mod gate;
mod memory;
mod proto;
#[cfg(feature = "bevy")]
mod registry;
mod walk;

pub use book::{
    Book, Choice, ChoiceId, CounterId, Fault, FlagId, Graph, GraphId, Kind, Node, NodeId,
};
#[cfg(feature = "bevy")]
pub use context::DialogueContext;
pub use gate::Facts;
pub use memory::{Kept, Memory};
pub use proto::*;
#[cfg(feature = "bevy")]
pub use registry::{
    DialogueDb, OfferedChoice, choice_key, choices, entry_node, next_node, node, node_key,
    node_open,
};
pub use walk::{Offer, Refused, Step};

#[cfg(feature = "bevy")]
use bevy::prelude::*;

/// Registers [`DialogueDb`] and [`DialogueContext`] as resources.
///
/// Both start empty. Games populate the database at startup from a content
/// file and update the context as the player does things.
#[cfg(feature = "bevy")]
pub struct BevyDialoguePlugin;

#[cfg(feature = "bevy")]
impl Plugin for BevyDialoguePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DialogueDb>()
            .init_resource::<DialogueContext>();
    }
}
