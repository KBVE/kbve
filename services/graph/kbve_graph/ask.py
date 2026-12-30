"""``kbve-graph-ask``: answers from the graph for whoever is editing the tree.

Projects, dependencies and docs come from a live ``moon query projects`` and
the working tree's docs, so they are never behind the edit being made. Only
``where`` needs graphify's symbols, which take minutes to build, so it reads
the published daily graph (or ``out/`` with ``--local``) and says how old it is.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from . import projects

LIVE = "https://kbve.com/graphify"
LOCAL = Path(__file__).resolve().parent.parent / "out"


def resolve(name: str, moon_projects: list[dict]) -> dict | None:
    key = name.strip().rstrip("/").lower()
    for p in moon_projects:
        if key in (p["id"].lower(), p["source"].lower()):
            return p
    return owner(key, moon_projects)


# A path belongs to the deepest project root above it, so an e2e suite owns its
# own files rather than the app it tests.
def owner(path: str, moon_projects: list[dict]) -> dict | None:
    path = path.strip().lstrip("./").rstrip("/")
    best = None
    for p in moon_projects:
        root = p["source"]
        if (path == root or path.startswith(root + "/")) and (best is None or len(root) > len(best["source"])):
            best = p
    return best


def edges(moon_projects: list[dict]) -> dict[str, set[str]]:
    return {p["id"]: {d["id"] for d in p.get("dependencies") or []} for p in moon_projects}


def reach(start: str, graph: dict[str, set[str]]) -> dict[str, int]:
    depth = {start: 0}
    frontier = [start]
    while frontier:
        nxt = []
        for node in frontier:
            for n in sorted(graph.get(node, ())):
                if n not in depth:
                    depth[n] = depth[node] + 1
                    nxt.append(n)
        frontier = nxt
    depth.pop(start)
    return depth


def reverse(graph: dict[str, set[str]]) -> dict[str, set[str]]:
    rev: dict[str, set[str]] = {k: set() for k in graph}
    for src, targets in graph.items():
        for t in targets:
            rev.setdefault(t, set()).add(src)
    return rev


def _norm(label: str) -> str:
    return label.removesuffix("()").lower()


# Exact names first: a substring match on a short name like `build` would bury
# the definition under every builder in the tree.
def where(query: str, dirs: list[dict], limit: int) -> list[tuple[str, str, str]]:
    want = _norm(query)
    exact, partial = [], []
    for d in dirs:
        files = d.get("files", [])
        for s in d.get("symbols", []):
            label = _norm(s["label"])
            if want not in label:
                continue
            path = files[s["f"]]["path"]
            line = s.get("loc", "").removeprefix("L")
            hit = (path, line, s["label"])
            (exact if label == want else partial).append(hit)

    def order(hit: tuple[str, str, str]) -> tuple[str, int]:
        return hit[0], int(hit[1]) if hit[1].isdigit() else 0

    hits = sorted(exact, key=order) + sorted(partial, key=order)
    return hits[:limit]


# The edge refuses urllib's default agent with a 403.
def _fetch(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "kbve-graph-ask"})
    with urllib.request.urlopen(req, timeout=30) as res:
        return res.read()


def cache_for(commit: str) -> Path:
    cache_root = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "kbve-graph"
    cache = cache_root / commit
    cache.mkdir(parents=True, exist_ok=True)
    for old in cache_root.iterdir():
        if old != cache:
            shutil.rmtree(old, ignore_errors=True)
    return cache


def fetch_once(url: str, dest: Path) -> None:
    if not dest.exists():
        tmp = dest.with_suffix(".part")
        tmp.write_bytes(_fetch(url))
        tmp.rename(dest)


# Each build's dir files are cached under its commit, so a lookup after the
# first costs one small overview fetch; older builds are dropped.
def load_dirs(local: bool) -> tuple[dict, list[dict]]:
    if local:
        overview = json.loads((LOCAL / "overview.json").read_text())
        return overview["meta"], [json.loads((LOCAL / "dir" / f"{d['id']}.json").read_text()) for d in overview["dirs"]]

    overview = json.loads(_fetch(f"{LIVE}/overview.json"))
    cache = cache_for(overview["meta"]["built_at_commit"])

    def one(d: dict) -> dict:
        f = cache / f"{d['id']}.json"
        fetch_once(f"{LIVE}/dir/{d['id']}.json", f)
        return json.loads(f.read_text())

    with ThreadPoolExecutor(max_workers=8) as pool:
        return overview["meta"], list(pool.map(one, overview["dirs"]))


def _print_reach(title: str, found: dict[str, int], by_id: dict[str, dict]) -> None:
    print(f"{title} ({len(found)}):")
    for pid, depth in sorted(found.items(), key=lambda kv: (kv[1], kv[0])):
        tag = "" if depth == 1 else f"  (via {depth} hops)"
        print(f"  {pid:32} {by_id[pid]['source']}{tag}")


def main() -> None:
    ap = argparse.ArgumentParser(prog="kbve-graph-ask", description=__doc__.split("\n\n")[0])
    ap.add_argument("--repo", type=Path, default=Path.cwd())
    sub = ap.add_subparsers(dest="cmd", required=True)
    for cmd, help_ in (
        ("deps", "what a project depends on, transitively"),
        ("dependents", "what depends on a project, transitively: what a change can break"),
        ("doc", "the project that owns a path or id, and its docs/project page"),
    ):
        sub.add_parser(cmd, help=help_).add_argument("target", help="project id, project root, or any path in the tree")
    w = sub.add_parser("where", help="where a symbol is defined (daily snapshot of main)")
    w.add_argument("symbol")
    w.add_argument("--limit", type=int, default=20)
    w.add_argument("--local", action="store_true", help="read services/graph/out from `moon run graph:graph`")
    args = ap.parse_args()

    if args.cmd == "where":
        meta, dirs = load_dirs(args.local)
        print(f"# graph of {meta['built_at_commit'][:8]}, built {meta.get('built_at', '?')}", file=sys.stderr)
        hits = where(args.symbol, dirs, args.limit)
        if not hits:
            raise SystemExit(f"no symbol matches {args.symbol!r}")
        for path, line, label in hits:
            print(f"{path}:{line}  {label}" if line else f"{path}  {label}")
        return

    repo = args.repo.resolve()
    moon_projects = projects.query_moon(repo)
    by_id = {p["id"]: p for p in moon_projects}
    p = resolve(args.target, moon_projects)
    if p is None:
        raise SystemExit(f"no moon project owns {args.target!r}")

    if args.cmd == "doc":
        page = projects.doc_index(repo / "docs", moon_projects).get(p["source"])
        found = sorted((repo / "docs").glob(f"{page}.md*")) if page else []
        print(f"project  {p['id']}  ({p['source']})")
        print(f"doc      {found[0].relative_to(repo) if found else 'none'}")
        return

    graph = edges(moon_projects)
    if args.cmd == "deps":
        _print_reach(f"{p['id']} depends on", reach(p["id"], graph), by_id)
    else:
        _print_reach(f"depend on {p['id']}", reach(p["id"], reverse(graph)), by_id)


if __name__ == "__main__":
    main()
