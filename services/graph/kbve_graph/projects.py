"""The moon project graph and the directory -> doc index, from one moon query."""

from __future__ import annotations

import json
import os
import re
import subprocess
import tomllib
from pathlib import Path


# The envelope is the Nx one the site has always read; what a node says is
# moon's, so `type` is the project's layer.
def project_graph(moon_projects: list[dict]) -> dict:
    nodes: dict[str, dict] = {}
    dependencies: dict[str, list[dict]] = {}
    for p in sorted(moon_projects, key=lambda p: p["id"]):
        pid = p["id"]
        nodes[pid] = {
            "name": pid,
            "type": p.get("layer") or "unknown",
            "data": {
                "root": p["source"],
                "name": pid,
                "layer": p.get("layer") or "unknown",
                "stack": p.get("stack") or "unknown",
                "language": p.get("language") or "unknown",
                "tags": sorted((p.get("config") or {}).get("tags") or []),
            },
        }
        dependencies[pid] = [
            {"source": pid, "target": d["id"], "type": d.get("scope") or "production"}
            for d in sorted(p.get("dependencies") or [], key=lambda d: d["id"])
        ]
    return {"graph": {"nodes": nodes, "dependencies": dependencies}}


_FIELD = re.compile(r"^(source_path|app_name|key):\s*[\"']?([^\"'\n]+)", re.M)


def _doc_keys(text: str, stem: str) -> list[str]:
    keys = [m.group(2).strip().rstrip("/").lower() for m in _FIELD.finditer(text.split("\n---", 1)[0])]
    return [*keys, stem.lower()]


# docs/project pages name their code by source_path, app_name or key, and many
# source_paths still carry the pre-migration layout -- so a project is matched
# by its path, then its id, then its directory name, and a miss stays a miss
# rather than linking to a page about something else.
def doc_index(docs_root: Path, moon_projects: list[dict]) -> dict[str, str]:
    by_key: dict[str, str] = {}
    project_docs = docs_root / "project"
    for f in sorted(project_docs.glob("*.md*")) if project_docs.is_dir() else []:
        slug = f"project/{f.stem}"
        for k in _doc_keys(f.read_text(encoding="utf-8"), f.stem):
            by_key.setdefault(k, slug)

    dirs: dict[str, str] = {}
    for p in moon_projects:
        pid = p["id"].lower()
        for cand in (p["source"].lower(), pid, pid.replace("_", "-"), os.path.basename(p["source"]).lower()):
            if cand in by_key:
                dirs[p["source"]] = by_key[cand]
                break
    # A nested project (an e2e suite) is documented by the page of the project
    # it tests.
    for p in moon_projects:
        parent = os.path.dirname(p["source"])
        while parent and parent not in dirs:
            parent = os.path.dirname(parent)
        if parent and p["source"] not in dirs:
            dirs[p["source"]] = dirs[parent]
    return dict(sorted(dirs.items()))


_SKIP_DIRS = {".git", "node_modules", "target", "dist", ".venv", "out", ".moon", ".astro"}
_DEP_TABLES = (("dependencies", "production"), ("build-dependencies", "build"), ("dev-dependencies", "development"))


def _manifests(repo: Path, name: str):
    for top in ("apps", "services", "packages", "crates", "tools", "schemas"):
        for dirpath, dirnames, filenames in os.walk(repo / top):
            dirnames[:] = [d for d in dirnames if d not in _SKIP_DIRS]
            if name in filenames:
                yield Path(dirpath) / name


def _owner(path: str, roots: list[str]) -> str | None:
    best = None
    for root in roots:
        if (path == root or path.startswith(root + "/")) and (best is None or len(root) > len(best)):
            best = root
    return best


def _cargo_tables(doc: dict):
    for table, scope in _DEP_TABLES:
        yield doc.get(table) or {}, scope
        for target in (doc.get("target") or {}).values():
            yield target.get(table) or {}, scope


# Moon infers dependencies from the manifest at a project's root only, so an app
# that keeps its crates or packages in subdirectories (rareicon's game/ and
# server/) looked like it depended on nothing it builds against. Path and
# workspace dependencies in every manifest are folded back onto their owners.
def manifest_edges(repo: Path, moon_projects: list[dict]) -> dict[str, set[tuple[str, str]]]:
    by_root = {p["source"]: p["id"] for p in moon_projects}
    roots = list(by_root)
    found: dict[str, set[tuple[str, str]]] = {}

    def add(src_dir: Path, dep_dir: Path, scope: str) -> None:
        src = _owner(src_dir.relative_to(repo).as_posix(), roots)
        try:
            dep = _owner(dep_dir.resolve().relative_to(repo).as_posix(), roots)
        except ValueError:
            return
        if src and dep and src != dep:
            found.setdefault(by_root[src], set()).add((by_root[dep], scope))

    workspace_paths: dict[str, Path] = {}
    try:
        root_doc = tomllib.loads((repo / "Cargo.toml").read_text())
        for name, spec in ((root_doc.get("workspace") or {}).get("dependencies") or {}).items():
            if isinstance(spec, dict) and "path" in spec:
                workspace_paths[name] = repo / spec["path"]
    except OSError, tomllib.TOMLDecodeError:
        pass

    for manifest in _manifests(repo, "Cargo.toml"):
        try:
            doc = tomllib.loads(manifest.read_text())
        except tomllib.TOMLDecodeError:
            continue
        for deps, scope in _cargo_tables(doc):
            for name, spec in deps.items():
                if not isinstance(spec, dict):
                    continue
                if "path" in spec:
                    add(manifest.parent, manifest.parent / spec["path"], scope)
                elif spec.get("workspace") and spec.get("package", name) in workspace_paths:
                    add(manifest.parent, workspace_paths[spec.get("package", name)], scope)

    packages: dict[str, tuple[Path, dict]] = {}
    for manifest in _manifests(repo, "package.json"):
        try:
            doc = json.loads(manifest.read_text())
        except json.JSONDecodeError, UnicodeDecodeError:
            continue
        if isinstance(doc, dict):
            packages[str(manifest)] = (manifest.parent, doc)
    by_name = {doc["name"]: d for d, doc in packages.values() if isinstance(doc.get("name"), str)}
    for pkg_dir, doc in packages.values():
        for table, scope in (("dependencies", "production"), ("devDependencies", "development")):
            for name, version in (doc.get(table) or {}).items():
                if isinstance(version, str) and version.startswith("workspace:") and name in by_name:
                    add(pkg_dir, by_name[name], scope)
    return found


def with_manifest_edges(repo: Path, moon_projects: list[dict]) -> list[dict]:
    extra = manifest_edges(repo, moon_projects)
    rank = {scope: i for i, (_, scope) in enumerate(_DEP_TABLES)}
    for p in moon_projects:
        have = {d["id"] for d in p.get("dependencies") or []}
        strongest: dict[str, str] = {}
        for dep, scope in extra.get(p["id"], ()):
            if dep not in strongest or rank[scope] < rank[strongest[dep]]:
                strongest[dep] = scope
        for dep, scope in sorted(strongest.items()):
            if dep not in have:
                p.setdefault("dependencies", []).append({"id": dep, "scope": scope, "source": "manifest"})
    return moon_projects


def query_moon(repo: Path) -> list[dict]:
    run = subprocess.run(
        ["moon", "query", "projects"],
        cwd=repo,
        capture_output=True,
        text=True,
        env={**os.environ, "MOON_COLOR": "false"},
    )
    # capture_output swallows moon's diagnosis; in the CronJob it is the only
    # trace of why a build stopped (it was how `plugin::offline` hid).
    if run.returncode != 0:
        raise SystemExit(f"moon query projects exited {run.returncode}:\n{run.stderr.strip()}")
    return with_manifest_edges(repo, json.loads(run.stdout)["projects"])
