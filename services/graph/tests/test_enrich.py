from __future__ import annotations

import copy

from kbve_graph.enrich import doc_ref_for_dir, enrich, longest_prefix_dir


def overview():
    return {
        "meta": {"relations": ["imports", "calls", "references", "contains", "extends", "other"]},
        "dirs": [
            {"id": "apps__kbve__web", "label": "apps/kbve/web", "n": 10, "files": 3},
            {"id": "crates__jedi", "label": "crates/jedi", "n": 20, "files": 5},
            {"id": "crates__kbve", "label": "crates/kbve", "n": 1, "files": 1},
        ],
        "dirEdges": [[0, 1, 1, 0]],
    }


def project_graph():
    return {
        "graph": {
            "nodes": {
                "kbve-web": {"type": "application", "data": {"root": "apps/kbve/web"}},
                "jedi": {"type": "library", "data": {"root": "crates/jedi"}},
                "kbve": {"type": "library", "data": {"root": "crates/kbve"}},
            },
            "dependencies": {
                "kbve-web": [{"target": "jedi"}, {"target": "kbve"}],
                "kbve": [{"target": "jedi"}],
                "jedi": [],
            },
        }
    }


DOC_DIRS = {
    "apps/kbve/web": "project/kbve-web",
    "services/api": "project/kbve-api",
    "services/api/gate": "project/kbve-gate",
}


def test_longest_prefix_dir_picks_deepest_container():
    labels = ["apps", "apps/kbve", "crates/jedi"]
    assert longest_prefix_dir("apps/kbve/web", labels) == 1
    assert longest_prefix_dir("crates/jedi", labels) == 2
    assert longest_prefix_dir("nowhere/x", labels) is None


def test_projects_attach_to_their_bubble():
    o = enrich(overview(), project_graph(), DOC_DIRS)
    assert [p["name"] for p in o["dirs"][0]["moon"]["projects"]] == ["kbve-web"]
    assert [p["name"] for p in o["dirs"][1]["moon"]["projects"]] == ["jedi"]


def test_dependencies_become_depends_edges_between_bubbles():
    o = enrich(overview(), project_graph(), DOC_DIRS)
    di = o["meta"]["relations"].index("depends")
    assert [e for e in o["dirEdges"] if e[3] == di] == [[0, 1, 1, di], [0, 2, 1, di], [2, 1, 1, di]]
    assert o["meta"]["moonEdges"] == 3


def test_doc_ref_prefers_the_deepest_documented_root():
    assert doc_ref_for_dir("services/api/gate", DOC_DIRS) == "/project/kbve-gate/"
    assert doc_ref_for_dir("services/api/osrs", DOC_DIRS) == "/project/kbve-api/"


def test_doc_ref_is_a_path_prefix_not_a_string_prefix():
    assert doc_ref_for_dir("services/api-other", DOC_DIRS) is None


def test_undocumented_bubbles_get_no_ref():
    o = enrich(overview(), project_graph(), DOC_DIRS)
    assert o["dirs"][0]["ref"] == "/project/kbve-web/"
    assert "ref" not in o["dirs"][1]
    assert o["meta"]["docRefs"] == 1


def test_enrich_is_idempotent():
    once = enrich(overview(), project_graph(), DOC_DIRS)
    twice = enrich(copy.deepcopy(once), project_graph(), DOC_DIRS)
    assert twice == once
