//! Check the committed registry with the same decoder and compiler games use.
use std::path::Path;

use bevy_kbve_dialogue::{Book, DialogueRegistry};
use prost::Message;

#[test]
fn every_baked_conversation_compiles() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kbve-registry/data/dialoguedb.binpb");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "Cannot read baked dialogue registry {}: {error}. Run moon run kbve-registry:generate.",
            path.display()
        )
    });
    let registry = DialogueRegistry::decode(bytes.as_slice()).expect("decode baked dialogues");
    assert!(
        !registry.graphs.is_empty(),
        "baked dialogue registry is empty"
    );
    let book = Book::from_bytes(&bytes).expect("compile all baked conversations");
    assert_eq!(book.len(), registry.graphs.len());
    assert!(book.graph_id("villager").is_some());
    for graph in &registry.graphs {
        let id = book.graph_id(&graph.r#ref).expect("compiled graph");
        for node in &graph.nodes {
            assert!(
                book.node_named(id, &node.id).is_some(),
                "missing compiled node {} in {}",
                node.id,
                graph.r#ref
            );
        }
    }
}
