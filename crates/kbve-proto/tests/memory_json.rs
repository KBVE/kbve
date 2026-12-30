//! The memory routes' JSON, read and written through kbve.memory.v1.

use kbve_proto::kbve::memory::v1::{ForgetRequest, NoteRequest, RecallRequest, RecallResponse};
use serde_json::{Value, json};

fn round_trip<T: serde::Serialize + serde::de::DeserializeOwned>(v: Value) -> T {
    let t: T = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&t).unwrap(), v);
    t
}

#[test]
fn metadata_is_an_object_on_the_wire() {
    let n: NoteRequest = round_trip(json!({
        "scope": "repo:kbve/workspace", "content": "moon sync is off",
        "metadata": {"source": "AGENTS.md"}
    }));
    assert_eq!(n.metadata, r#"{"source":"AGENTS.md"}"#);

    let bare: NoteRequest =
        serde_json::from_value(json!({"scope": "repo:kbve/workspace", "content": "x"})).unwrap();
    assert_eq!(serde_json::to_value(&bare).unwrap()["metadata"], json!({}));

    let refused = json!({"scope": "s", "content": "x", "metadata": [1]});
    assert!(serde_json::from_value::<NoteRequest>(refused).is_err());
}

#[test]
fn recall_leaves_unset_bounds_to_the_server() {
    let r: RecallRequest = round_trip(json!({
        "scope": "repo:kbve/workspace", "query": "how is moon run",
        "limit": null, "max_chars": null, "min_similarity": null
    }));
    assert_eq!(r.limit, None);

    round_trip::<RecallResponse>(json!({"notes": [{
        "id": "0193c1c4-0000-7000-8000-000000000001", "content": "moon sync is off",
        "metadata": {}, "similarity": 0.5, "created_at": "2026-12-15T00:00:00Z"
    }]}));
}

#[test]
fn metadata_publishes_as_an_object_in_the_tool_schema() {
    let schema = serde_json::to_value(schemars::schema_for!(NoteRequest)).unwrap();
    assert_eq!(schema["properties"]["metadata"]["type"], "object");
}

#[test]
fn forget_refuses_a_misspelled_id() {
    let id = "0193c1c4-0000-7000-8000-000000000001";
    let f: ForgetRequest = round_trip(json!({"scope": "repo:kbve/workspace", "id": id}));
    assert_eq!(f.id.as_deref(), Some(id));

    let typo = json!({"scope": "repo:kbve/workspace", "note_id": id});
    assert!(serde_json::from_value::<ForgetRequest>(typo).is_err());
}
