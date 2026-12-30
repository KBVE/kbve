from __future__ import annotations

from pathlib import Path

from kbve_graph.proto import extract, merge

COMMON = """syntax = "proto3";
package kbve.common.v1;

// An element. message Fake {}
enum Element {
  ELEMENT_UNSPECIFIED = 0;
  ELEMENT_FIRE = 1;
}
"""

ITEM = """syntax = "proto3";
package kbve.item.v1;

import "kbve/common/v1/element.proto";
import "google/protobuf/struct.proto";

message Item {
  string id = 1;
  common.v1.Element element = 2;
  repeated Effect effects = 3;
  map<string, Effect> by_name = 4;
  message Nested {
    Item parent = 1;
  }
}

message Effect {
  kbve.common.v1.Element element = 1;
}

service ItemService {
  rpc Get(Item) returns (stream Effect);
}
"""


def _tree(tmp_path: Path) -> Path:
    for rel, text in {"kbve/common/v1/element.proto": COMMON, "kbve/item/v1/item.proto": ITEM}.items():
        p = tmp_path / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    return tmp_path


def _edges(graph: dict, relation: str) -> set[tuple[str, str]]:
    return {(e["source"], e["target"]) for e in graph["links"] if e["relation"] == relation}


def test_top_level_declarations_are_nodes_and_comments_are_not(tmp_path):
    g = extract(_tree(tmp_path))
    labels = {n["label"] for n in g["nodes"]}
    assert {"enum Element", "message Item", "message Effect", "service ItemService"} <= labels
    assert "message Fake" not in labels
    assert "message Nested" not in labels
    assert all(n["file_type"] == "code" for n in g["nodes"])


def test_imports_link_files_that_are_in_the_tree(tmp_path):
    g = extract(_tree(tmp_path))
    item, common = "proto:kbve/item/v1/item.proto", "proto:kbve/common/v1/element.proto"
    assert _edges(g, "imports") == {(item, common)}


def test_fields_and_rpcs_reference_their_types_across_packages(tmp_path):
    g = extract(_tree(tmp_path))
    item = "proto:kbve/item/v1/item.proto"
    element = "proto:kbve/common/v1/element.proto#Element"
    refs = _edges(g, "references")
    assert (f"{item}#Item", element) in refs
    assert (f"{item}#Item", f"{item}#Effect") in refs
    assert (f"{item}#Effect", element) in refs
    assert (f"{item}#ItemService", f"{item}#Item") in refs
    assert (f"{item}#ItemService", f"{item}#Effect") in refs
    ids = {n["id"] for n in g["nodes"]}
    assert all(e["source"] in ids and e["target"] in ids for e in g["links"])


def test_merge_keeps_existing_nodes(tmp_path):
    g = extract(_tree(tmp_path))
    base = {"nodes": [{"id": "proto:kbve/item/v1/item.proto", "label": "kept"}], "links": []}
    merged = merge(base, g)
    assert [n["label"] for n in merged["nodes"] if n["id"] == "proto:kbve/item/v1/item.proto"] == ["kept"]
    assert len(merged["links"]) == len(g["links"])
