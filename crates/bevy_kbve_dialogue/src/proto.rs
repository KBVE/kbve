//! The conversation types, re-exported under the names this crate uses.
//!
//! Everything comes from `schemas/proto` via `kbve-proto`. Nothing is
//! generated here and there is no build script.

pub use kbve_proto::kbve::dialogue::v1 as dialogue;
pub use kbve_proto::kbve::dialogue::v1::{
    DialogueChoice, DialogueCondition, DialogueCount, DialogueEffect, DialogueEffectKind,
    DialogueEntry, DialogueGraph, DialogueKept, DialogueNode, DialogueNodeKind, DialogueProgress,
    DialogueRegistry, QuestCondition,
};

/// Re-exported so callers resolving `dialogue_graph_refs` need not depend on
/// kbve-proto directly: the refs are ULIDs and the database is keyed by their
/// textual form.
pub use kbve_proto::ulid_text;
