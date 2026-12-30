from __future__ import annotations

from graphify.build import build_from_json

from kbve_graph.build import settle

# The shape graphify's update wrote on 2026-11-19: a bare `proto` import beside
# the `@kbve/proto` module it folds into on load.
GHOST = {
    "directed": False,
    "nodes": [
        {"id": "kbve_proto", "label": "@kbve/proto", "_origin": "ast", "file_type": "code",
         "source_file": "@kbve/proto", "type": "module"},
        {"id": "proto", "label": "proto", "file_type": "concept", "type": "external",
         "external": True, "source_file": ""},
        {"id": "crates_q_src_net_udp", "label": "udp.rs", "_origin": "ast", "file_type": "code",
         "source_file": "crates/q/src/net/udp.rs"},
    ],
    "links": [
        {"source": "crates_q_src_net_udp", "target": "proto", "relation": "imports_from",
         "source_file": "crates/q/src/net/udp.rs"},
    ],
}


def test_settled_graph_reloads_whole():
    settled = settle(GHOST)
    assert build_from_json(settled).number_of_nodes() == len(settled["nodes"])
