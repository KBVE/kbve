#!/usr/bin/env python3
"""Digest the three monorepo graphs into one at the graphify-wrapper level.

Runs as the final step of ``build-tiered-graph.sh``: takes the tiered Graphify
``overview.json`` (directory→file→symbol code analysis) and folds in the other
two feeds at the directory tier so the dashboard explorer renders a single
unified graph:

  * NX      — project identity on directory nodes (``nx.projects``) plus
              project→project dependency edges collapsed to dir→dir edges under
              a new ``depends`` relation.
  * Docs    — a reference URL per node (``ref``): the doc that documents that
              code area. The mapping is read from
              ``packages/data/graph/monorepo/docs.json``, the committed
              directory→slug index built from the project graph, so this agrees
              with what ``tools/commit/doclinks.mjs`` puts in a pull request
              body instead of deriving its own answer. Matching doc slugs by
              leaf name, which is what this did before, sent both ``apps/kbve``
              and ``crates/kbve`` to a music page. Docs are references hanging
              off code nodes, not nodes themselves.

Pure functions do the fusion so they unit-test without the graphify binary or a
live build; ``main`` only handles IO. Idempotent: re-running on an already
enriched overview reproduces the same result.
"""

from __future__ import annotations

import argparse
import json
import os
from collections.abc import Iterable

DEPENDS_REL = "depends"


def _leaf(label: str) -> str:
    return label.rsplit("/", 1)[-1]


def longest_prefix_dir(root: str, labels: list[str]) -> int | None:
    """Index of the directory whose label is the longest path-prefix of ``root``.

    NX project roots (``apps/kbve/axum-kbve``) are finer-grained than Graphify's
    directory bubbles (``apps/kbve``); a project attaches to the deepest bubble
    that contains it.
    """
    best_i: int | None = None
    best_len = -1
    for i, label in enumerate(labels):
        if (root == label or root.startswith(label + "/")) and len(label) > best_len:
            best_len, best_i = len(label), i
    return best_i


def _slug_index(slugs: Iterable[str]) -> dict[str, str]:
    """Map a lowercased last-segment → full slug, preferring ``application/*``."""
    index: dict[str, str] = {}
    for slug in slugs:
        leaf = slug.rsplit("/", 1)[-1].lower()
        if not leaf:
            continue
        prefer = slug.startswith("application/")
        if leaf not in index or (prefer and not index[leaf].startswith("application/")):
            index[leaf] = slug
    return index


def doc_ref_for(candidates: Iterable[str], slug_index: dict[str, str]) -> str | None:
    for cand in candidates:
        slug = slug_index.get(cand.lower())
        if slug:
            return f"/{slug}/"
    return None


def doc_ref_for_dir(label: str, dirs: dict[str, str]) -> str | None:
    """The doc slug documenting a directory: itself, else its nearest parent.

    ``dirs`` is the committed index: every key is a project root moon reports,
    so a hit is a project that is actually documented rather than a name that
    happens to collide with some page. A directory no entry covers gets no
    ``ref`` — a node the explorer cannot link is better than one that links to
    the wrong page.
    """
    best: str | None = None
    for root in dirs:
        if label != root and not label.startswith(root + "/"):
            continue
        if best is None or len(root) > len(best):
            best = root
    return f"/{dirs[best]}/" if best else None


def enrich(
    overview: dict,
    project_graph: dict,
    doc_slugs: Iterable[str],
    doc_dirs: dict[str, str] | None = None,
) -> dict:
    """Return ``overview`` enriched with NX identity/edges and doc refs.

    Mutates and returns the passed overview for convenience; callers that need
    the original untouched should deep-copy first.
    """
    dirs = overview.get("dirs", [])
    labels = [d["label"] for d in dirs]
    slug_index = _slug_index(doc_slugs)

    graph = project_graph.get("graph", {})
    nodes = graph.get("nodes", {})
    deps = graph.get("dependencies", {})

    # NX project identity → the directory bubble that contains it.
    project_dir: dict[str, int] = {}
    for name, node in nodes.items():
        root = (node.get("data") or {}).get("root")
        if not root:
            continue
        idx = longest_prefix_dir(root, labels)
        if idx is None:
            continue
        project_dir[name] = idx
        bucket = dirs[idx].setdefault("nx", {"projects": []})
        bucket["projects"].append({"name": name, "type": node.get("type")})

    # Project→project deps collapsed to dir→dir "depends" edges (deduped).
    depends: dict[tuple[int, int], int] = {}
    for src, edges in deps.items():
        si = project_dir.get(src)
        if si is None:
            continue
        for e in edges or []:
            ti = project_dir.get(e.get("target"))
            if ti is None or ti == si:
                continue
            key = (si, ti)
            depends[key] = depends.get(key, 0) + 1

    relations = overview.setdefault("meta", {}).setdefault(
        "relations", ["imports", "calls", "references", "contains", "extends", "other"]
    )
    if DEPENDS_REL not in relations:
        relations.append(DEPENDS_REL)
    depends_rel = relations.index(DEPENDS_REL)

    dir_edges = overview.setdefault("dirEdges", [])
    # Drop any prior depends edges so re-runs stay idempotent.
    dir_edges[:] = [e for e in dir_edges if e[3] != depends_rel]
    for (si, ti), weight in sorted(depends.items()):
        dir_edges.append([si, ti, weight, depends_rel])

    # Doc references. The committed index answers this when it is available;
    # the leaf-name match is the fallback for a tree without one.
    for d in dirs:
        if doc_dirs:
            ref = doc_ref_for_dir(d["label"], doc_dirs)
        else:
            candidates = [_leaf(d["label"])]
            for p in (d.get("nx") or {}).get("projects", []):
                candidates.append(p["name"])
            ref = doc_ref_for(candidates, slug_index)
        if ref:
            d["ref"] = ref
        elif "ref" in d:
            del d["ref"]

    overview["meta"]["nxEdges"] = len(depends)
    overview["meta"]["nxProjects"] = len(project_dir)
    overview["meta"]["docRefs"] = sum(1 for d in dirs if "ref" in d)
    return overview


def _walk_slugs(docs_root: str) -> list[str]:
    """Slugs for every doc under ``docs_root``, relative to that root.

    Sections live under two roots since the root-docs migration — the
    repository's own ``docs/`` and what is left in the app's
    ``src/content/docs`` — and both produce the same site URL, so both are
    walked and the slugs are pooled.
    """
    slugs: list[str] = []
    for base, _dirs, files in os.walk(docs_root):
        for f in files:
            if not f.endswith((".md", ".mdx")):
                continue
            rel = os.path.relpath(os.path.join(base, f), docs_root)
            slug = rel[: rel.rfind(".")].replace(os.sep, "/")
            slug = slug.removesuffix("/index")
            slugs.append(slug)
    return slugs


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("overview", help="tiered overview.json to enrich in place")
    ap.add_argument("--project-graph", required=True, help="dashboard graph.json path")
    ap.add_argument(
        "--docs-root",
        required=True,
        action="append",
        dest="docs_roots",
        help="docs root to index for slugs; repeat for each root",
    )
    ap.add_argument(
        "--docs-index",
        help="packages/data/graph/monorepo/docs.json; preferred over --docs-root matching",
    )
    ap.add_argument("--out", help="output path (default: overwrite overview)")
    args = ap.parse_args()

    with open(args.overview) as fh:
        overview = json.load(fh)
    with open(args.project_graph) as fh:
        project_graph = json.load(fh)
    doc_slugs = [slug for root in args.docs_roots for slug in _walk_slugs(root)]
    doc_dirs = None
    if args.docs_index:
        try:
            with open(args.docs_index) as fh:
                doc_dirs = json.load(fh).get("dirs") or None
        except OSError as exc:
            print("::warning::docs index unreadable (%s) — falling back to slug matching" % exc)

    enrich(overview, project_graph, doc_slugs, doc_dirs)

    out = args.out or args.overview
    with open(out, "w") as fh:
        json.dump(overview, fh, separators=(",", ":"))
    meta = overview["meta"]
    print(
        f"enriched {out}: {meta['nxProjects']} nx projects, {meta['nxEdges']} depends-edges, {meta['docRefs']} doc refs"
    )


if __name__ == "__main__":
    main()
