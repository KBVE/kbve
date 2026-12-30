"""Folds the moon project graph and the doc index into the tiered overview.

Projects attach to the bubble that holds them, their dependencies collapse to
bubble -> bubble edges under a ``depends`` relation, and each bubble gets the
doc that documents it as ``ref``. Docs hang off code nodes; they are not nodes.
Re-running on an enriched overview reproduces it.
"""

from __future__ import annotations

DEPENDS_REL = "depends"


def longest_prefix_dir(root: str, labels: list[str]) -> int | None:
    best_i: int | None = None
    best_len = -1
    for i, label in enumerate(labels):
        if (root == label or root.startswith(label + "/")) and len(label) > best_len:
            best_len, best_i = len(label), i
    return best_i


# A directory no indexed root covers gets no ref: a node the explorer cannot
# link is better than one that links to the wrong page.
def doc_ref_for_dir(label: str, dirs: dict[str, str]) -> str | None:
    best: str | None = None
    for root in dirs:
        if label != root and not label.startswith(root + "/"):
            continue
        if best is None or len(root) > len(best):
            best = root
    return f"/{dirs[best]}/" if best else None


def enrich(overview: dict, project_graph: dict, doc_dirs: dict[str, str]) -> dict:
    dirs = overview.get("dirs", [])
    labels = [d["label"] for d in dirs]

    graph = project_graph.get("graph", {})
    nodes = graph.get("nodes", {})
    deps = graph.get("dependencies", {})

    for d in dirs:
        d.pop("moon", None)
    project_dir: dict[str, int] = {}
    for name, node in nodes.items():
        root = (node.get("data") or {}).get("root")
        if not root:
            continue
        idx = longest_prefix_dir(root, labels)
        if idx is None:
            continue
        project_dir[name] = idx
        bucket = dirs[idx].setdefault("moon", {"projects": []})
        bucket["projects"].append({"name": name, "type": node.get("type")})

    depends: dict[tuple[int, int], int] = {}
    for src, edges in deps.items():
        si = project_dir.get(src)
        if si is None:
            continue
        for e in edges or []:
            ti = project_dir.get(e.get("target"))
            if ti is None or ti == si:
                continue
            depends[(si, ti)] = depends.get((si, ti), 0) + 1

    relations = overview.setdefault("meta", {}).setdefault(
        "relations", ["imports", "calls", "references", "contains", "extends", "other"]
    )
    if DEPENDS_REL not in relations:
        relations.append(DEPENDS_REL)
    depends_rel = relations.index(DEPENDS_REL)

    dir_edges = overview.setdefault("dirEdges", [])
    dir_edges[:] = [e for e in dir_edges if e[3] != depends_rel]
    for (si, ti), weight in sorted(depends.items()):
        dir_edges.append([si, ti, weight, depends_rel])

    for d in dirs:
        ref = doc_ref_for_dir(d["label"], doc_dirs)
        if ref:
            d["ref"] = ref
        else:
            d.pop("ref", None)

    overview["meta"]["moonEdges"] = len(depends)
    overview["meta"]["moonProjects"] = len(project_dir)
    overview["meta"]["docRefs"] = sum(1 for d in dirs if "ref" in d)
    return overview
