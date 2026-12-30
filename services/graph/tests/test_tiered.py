from __future__ import annotations

import json

from kbve_graph.tiered import _slug, build, dir_of

ROOTS = sorted(["apps/kbve/web", "apps/kbve", "crates/jedi"], key=len, reverse=True)


def test_a_file_belongs_to_its_deepest_project():
    assert dir_of("apps/kbve/web/src/a.ts", ROOTS) == "apps/kbve/web"
    assert dir_of("apps/kbve/server/main.rs", ROOTS) == "apps/kbve"
    assert dir_of("crates/jedi/src/lib.rs", ROOTS) == "crates/jedi"


def test_unclaimed_code_falls_back_to_two_segments():
    assert dir_of("scripts/tools/x.sh", ROOTS) == "scripts/tools"
    assert dir_of("build.rs", ROOTS) == "build.rs"


def test_slugs_are_safe_filenames():
    assert _slug("virtual:starlight/user-config") == "virtual_starlight__user-config"


def _graph():
    return {
        "nodes": [
            {"id": "a", "label": "a", "file_type": "code", "source_file": "apps/kbve/web/a.ts", "community": 1},
            {"id": "b", "label": "b", "file_type": "code", "source_file": "crates/jedi/src/lib.rs", "community": 2},
            {"id": "c", "label": "c", "file_type": "code", "source_file": "crates/jedi/src/x.rs", "community": 2},
            {"id": "react", "label": "react", "file_type": "code", "source_file": "react"},
            {"id": "doc", "label": "doc", "file_type": "document", "source_file": "docs/a.mdx"},
        ],
        "links": [
            {"source": "a", "target": "b", "relation": "imports_from"},
            {"source": "b", "target": "c", "relation": "calls"},
            {"source": "a", "target": "react", "relation": "imports"},
        ],
    }


FILES = {"apps/kbve/web/a.ts", "crates/jedi/src/lib.rs", "crates/jedi/src/x.rs", "docs/a.mdx"}


def test_only_code_in_the_commit_is_kept(tmp_path):
    meta = build(_graph(), str(tmp_path), ROOTS, FILES, "abc")
    assert (meta["dirs"], meta["files"], meta["symbols"]) == (2, 3, 3)
    assert meta["built_at_commit"] == "abc"
    labels = [d["label"] for d in json.loads((tmp_path / "overview.json").read_text())["dirs"]]
    assert labels == ["apps/kbve/web", "crates/jedi"]


def test_each_bubble_gets_its_chunk(tmp_path):
    build(_graph(), str(tmp_path), ROOTS, FILES)
    chunk = json.loads((tmp_path / "dir" / "crates__jedi.json").read_text())
    assert [f["path"] for f in chunk["files"]] == ["crates/jedi/src/lib.rs", "crates/jedi/src/x.rs"]
    assert len(chunk["symbolEdges"]) == 1


def test_layout_is_reproducible(tmp_path):
    build(_graph(), str(tmp_path / "one"), ROOTS, FILES)
    build(_graph(), str(tmp_path / "two"), ROOTS, FILES)
    assert (tmp_path / "one" / "overview.json").read_text() == (tmp_path / "two" / "overview.json").read_text()
