"""The ``graph`` route — dependency-graph dashboard (MDX + raw JSON).

Acquires the project graph from moon, parses it via :func:`parse_graph`, and
renders the Starlight MDX. The raw graph JSON is written to
``packages/data/graph/monorepo/projects.json``, the committed home of every
graph artifact, and ``docs.json`` beside it is rebuilt from the same roots so a
project that moved does not leave the doc index pointing at where it used to be.
``astro-kbve:sync-graph`` copies the graph to
``public/data/dashboard/graph.json`` for the ``/graph/`` hub and the home
dashboard to fetch.

The envelope stays ``{graph: {nodes, dependencies}}`` because the site, the MDX
renderer and the published ``/data/dashboard/graph.json`` URL all read it. What a
node *says* is moon's, though: the type is the project's layer, so a tool reads
as a tool instead of being rounded to the nearest Nx project type.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

from ..builder import BuildContext, BuildResult, PlanResult, emit_page, repo_root_for
from ..graph import parse_graph
from ..render import render_graph_mdx
from ..router import route

_GRAPH_TIMEOUT = 300
_INDEX_TIMEOUT = 120

# The doc index is derived from the project roots this route writes, so the two
# have to move together. Regenerating it here is what keeps
# `commit:lint-doclinks` from failing on the next pull request with a staleness
# nobody introduced by hand.
_INDEX_CMD = ["node", "tools/commit/doclinks.mjs", "--emit-index"]
_INDEX_PATH = "packages/data/graph/monorepo/docs.json"


def _refresh_doc_index(ctx: BuildContext, repo_root: Path) -> list[str]:
    """Rebuild the directory→doc-slug index from the graph just written.

    A failure here warns rather than failing the route: a stale index is a link
    resolving to the wrong project, which CI reports on the next pull request,
    while abandoning the build loses the graph update itself. Returns what
    changed, which is what the workflow stages.
    """
    cmd = ctx.inputs.get("index_cmd") or _INDEX_CMD
    if ctx.dry_run:
        return []
    try:
        subprocess.run(
            cmd,
            cwd=str(repo_root),
            check=True,
            capture_output=True,
            timeout=_INDEX_TIMEOUT,
        )
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired, OSError) as exc:
        _warn("doc index refresh failed (%s) — %s may be stale" % (exc, _INDEX_PATH))
        return []
    return [_INDEX_PATH]


class GraphAcquireError(Exception):
    """Raised when the project graph cannot be produced or parsed."""


def _warn(msg: str) -> None:
    print("::warning::graph route: %s" % msg, file=sys.stderr)


def _node_type(project: dict) -> str:
    """The node type the dashboard colours by — moon's layer, as declared.

    The e2e suites this used to name by id suffix are ``layer: automation``,
    and the tooling that had nowhere to go under Nx's app/lib/e2e is
    ``layer: tool``, so the guessing this did is now just a field read.
    """
    return project.get("layer") or "unknown"


def _from_moon(payload: dict) -> dict:
    """Translate ``moon query projects`` into the graph shape the site reads."""
    nodes = {}
    dependencies = {}
    for project in payload.get("projects", []):
        pid = project["id"]
        nodes[pid] = {
            "name": pid,
            "type": _node_type(project),
            "data": {
                "root": project.get("source", ""),
                "name": pid,
                "layer": project.get("layer", ""),
                "stack": project.get("stack", ""),
                "language": project.get("language", ""),
                "tags": project.get("config", {}).get("tags", []),
            },
        }
        dependencies[pid] = [
            {"source": pid, "target": dep["id"], "type": "static"} for dep in project.get("dependencies", [])
        ]
    return {"graph": {"nodes": nodes, "dependencies": dependencies}}


def _run_moon_query(repo_root: Path) -> dict:
    """Invoke ``moon query projects`` and return the parsed payload."""
    out = subprocess.run(
        ["moon", "query", "projects"],
        cwd=str(repo_root),
        check=True,
        capture_output=True,
        text=True,
        timeout=_GRAPH_TIMEOUT,
    ).stdout
    return json.loads(out)


def _validate_graph(raw) -> dict:
    """Ensure the payload has the expected graph shape before parsing."""
    if not isinstance(raw, dict) or "nodes" not in (raw.get("graph") or {}):
        raise GraphAcquireError("unexpected graph schema (missing graph.nodes)")
    if not raw["graph"]["nodes"]:
        raise GraphAcquireError("graph has zero nodes")
    return raw


def _acquire(ctx: BuildContext) -> dict:
    src = ctx.inputs.get("graph_json")
    if src is not None:
        raw = src if isinstance(src, dict) else json.loads(Path(src).read_text())
        return _validate_graph(raw)

    repo_root = repo_root_for(ctx.content_root)
    try:
        raw = _from_moon(_run_moon_query(repo_root))
    except (
        subprocess.CalledProcessError,
        subprocess.TimeoutExpired,
        OSError,
        ValueError,
        KeyError,
        json.JSONDecodeError,
    ) as exc:
        raise GraphAcquireError("graph acquisition failed (%s)" % exc) from exc
    return _validate_graph(raw)


@route("graph", "daily", needs=("moon",))
class GraphRoute:
    def plan(self, ctx: BuildContext) -> PlanResult:
        return PlanResult("graph", True, "regenerate (git-diff guard drops no-ops)", [])

    def build(self, ctx: BuildContext) -> BuildResult:
        try:
            raw = _acquire(ctx)
        except GraphAcquireError as exc:
            _warn("%s — skipping graph regeneration" % exc)
            return BuildResult("graph", [], True, "acquire failed: %s" % exc)

        graph = parse_graph(raw)

        repo_root = repo_root_for(ctx.content_root)

        result = emit_page(
            ctx,
            "graph",
            page="graph.mdx",
            mdx_text=render_graph_mdx(graph, ctx.timestamp),
            json_text=json.dumps(raw, indent=2),
            json_path=repo_root / "packages" / "data" / "graph" / "monorepo" / "projects.json",
        )
        result.changed.extend(_refresh_doc_index(ctx, repo_root))
        return result
