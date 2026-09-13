"""Tests for the ``graph`` route (nx subprocess bypassed via ``inputs``)."""

from __future__ import annotations

import json
from pathlib import Path

from kbve.content.builder import BuildContext, dashboard_root, repo_root_for
from kbve.content.router import get


def _graph_fixture() -> dict:
    return {
        "graph": {
            "nodes": {
                "web": {
                    "type": "application",
                    "data": {"root": "apps/web"},
                },
                "ui": {
                    "type": "library",
                    "data": {"root": "libs/ui"},
                },
            },
            "dependencies": {
                "web": [{"source": "web", "target": "ui", "type": "static"}],
                "ui": [],
            },
        }
    }


def _ctx(tmp_path, inputs):
    content_root = tmp_path / "content" / "docs"
    public_dir = tmp_path / "public" / "data" / "nx"
    content_root.mkdir(parents=True)
    return BuildContext(
        content_root=content_root,
        public_dir=public_dir,
        timestamp="2026-07-18T00:00:00Z",
        inputs=inputs,
    )


def _projects_json(ctx) -> Path:
    """Where the route writes the graph: the committed data package, not public."""
    return repo_root_for(ctx.content_root) / "packages" / "data" / "graph" / "monorepo" / "projects.json"


def test_graph_needs_tags():
    assert get("graph").needs == ("moon",)


def test_graph_plan_needs_work(tmp_path):
    plan = get("graph").plan(_ctx(tmp_path, {}))
    assert plan.needs_work is True


def test_graph_build_writes_mdx_and_copies_json(tmp_path):
    ctx = _ctx(tmp_path, {"graph_json": _graph_fixture()})
    result = get("graph").build(ctx)

    assert result.skipped is False
    assert result.route == "graph"

    mdx = dashboard_root(ctx.content_root) / "graph.mdx"
    js = _projects_json(ctx)
    assert mdx.exists()
    assert js.exists()

    text = mdx.read_text()
    assert text.startswith("---\n")
    assert "title: Dependency Graph" in text
    assert "web" in text
    assert "ui" in text

    copied = json.loads(js.read_text())
    assert copied["graph"]["nodes"].keys() == {"web", "ui"}


def test_graph_build_accepts_path_input(tmp_path):
    graph_file = tmp_path / "graph.json"
    graph_file.write_text(json.dumps(_graph_fixture()))
    ctx = _ctx(tmp_path, {"graph_json": str(graph_file)})
    get("graph").build(ctx)
    assert (dashboard_root(ctx.content_root) / "graph.mdx").exists()
    assert _projects_json(ctx).exists()


def test_graph_build_skips_on_bad_schema(tmp_path):
    ctx = _ctx(tmp_path, {"graph_json": {"bogus": 1}})
    result = get("graph").build(ctx)
    assert result.skipped is True
    assert not (dashboard_root(ctx.content_root) / "graph.mdx").exists()


def test_graph_build_skips_on_empty_nodes(tmp_path):
    ctx = _ctx(tmp_path, {"graph_json": {"graph": {"nodes": {}, "dependencies": {}}}})
    result = get("graph").build(ctx)
    assert result.skipped is True
    assert not _projects_json(ctx).exists()


def _index_marker(ctx) -> Path:
    return repo_root_for(ctx.content_root) / "index-was-refreshed"


def test_graph_build_refreshes_the_doc_index(tmp_path):
    ctx = _ctx(tmp_path, {"graph_json": _graph_fixture()})
    marker = _index_marker(ctx)
    ctx.inputs["index_cmd"] = ["bash", "-c", 'printf "" > "%s"' % marker]

    result = get("graph").build(ctx)

    assert marker.exists()
    assert any(c.endswith("packages/data/graph/monorepo/docs.json") for c in result.changed)


def test_graph_build_survives_a_failing_index_refresh(tmp_path):
    ctx = _ctx(tmp_path, {"graph_json": _graph_fixture(), "index_cmd": ["false"]})

    result = get("graph").build(ctx)

    assert result.skipped is False
    assert _projects_json(ctx).exists()
    assert not any("docs.json" in c for c in result.changed)


def test_graph_skip_leaves_the_index_alone(tmp_path):
    ctx = _ctx(tmp_path, {"graph_json": {"bogus": 1}})
    marker = _index_marker(ctx)
    ctx.inputs["index_cmd"] = ["bash", "-c", 'printf "" > "%s"' % marker]

    result = get("graph").build(ctx)

    assert result.skipped is True
    assert not marker.exists()
