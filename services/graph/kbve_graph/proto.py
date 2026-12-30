"""Protocol buffer schemas as graph nodes and edges, in graphify's own shape.

graphify has no .proto parser, so a schema tree graphs as nothing. This reads
each file's package, imports and top-level declarations, and links a message to
the messages and enums its fields name, so the schemas join the same tiered
build as everything else.
"""

from __future__ import annotations

import re
from pathlib import Path

_PACKAGE = re.compile(r"^\s*package\s+([\w.]+)\s*;", re.M)
_IMPORT = re.compile(r'^\s*import\s+(?:public\s+|weak\s+)?"([^"]+)"\s*;', re.M)
_DECL = re.compile(r"^(message|enum|service)\s+(\w+)", re.M)
_COMMENT = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)
# A field's type is the token before its name and `= N`; `repeated`, `optional`
# and map<K, V> are read through.
_FIELD = re.compile(r"(?:map\s*<\s*[\w.]+\s*,\s*([\w.]+)\s*>|([\w.]+))\s+\w+\s*=\s*\d+")
_RPC = re.compile(r"rpc\s+\w+\s*\(\s*(?:stream\s+)?([\w.]+)\s*\)\s*returns\s*\(\s*(?:stream\s+)?([\w.]+)")


def _blocks(text: str):
    """Top-level declarations with their bodies, nested ones folded into their
    parent: the graph is per top-level type, as a reader navigates it."""
    for m in _DECL.finditer(text):
        depth, i = 0, text.find("{", m.end())
        if i < 0:
            continue
        start = i
        while i < len(text):
            if text[i] == "{":
                depth += 1
            elif text[i] == "}":
                depth -= 1
                if depth == 0:
                    break
            i += 1
        yield m.group(1), m.group(2), text[start:i], text.count("\n", 0, m.start()) + 1


def _node(nid: str, label: str, rel: str, line: int = 1) -> dict:
    return {"id": nid, "label": label, "file_type": "code", "source_file": rel,
            "source_location": f"L{line}", "_origin": "proto"}


def _link(s: str, t: str, relation: str, rel: str, line: int = 1) -> dict:
    return {"source": s, "target": t, "relation": relation, "confidence": "EXTRACTED",
            "source_file": rel, "source_location": f"L{line}", "weight": 1.0, "_origin": "proto"}


def extract(root: Path) -> dict:
    files = sorted(p for p in root.rglob("*.proto") if p.is_file() and ".git" not in p.parts)
    parsed, by_fq, by_rel = [], {}, {}
    for p in files:
        rel = p.relative_to(root).as_posix()
        text = _COMMENT.sub(lambda m: "\n" * m.group().count("\n"), p.read_text(encoding="utf-8", errors="replace"))
        pkg = (_PACKAGE.search(text) or [None, ""])[1]
        decls = list(_blocks(text))
        parsed.append((rel, pkg, text, decls))
        by_rel[rel] = f"proto:{rel}"
        for _, name, _, _ in decls:
            by_fq[f"{pkg}.{name}" if pkg else name] = f"proto:{rel}#{name}"

    nodes, links = [], []
    # Imports are written from the schema root, which may sit below the tree
    # (schemas/proto in the monorepo); a suffix match finds the file either way.
    def resolve_import(path: str) -> str | None:
        return next((nid for rel, nid in by_rel.items() if rel == path or rel.endswith("/" + path)), None)

    for rel, pkg, text, decls in parsed:
        fid = by_rel[rel]
        nodes.append(_node(fid, rel.rsplit("/", 1)[-1], rel))
        for m in _IMPORT.finditer(text):
            target = resolve_import(m.group(1))
            if target and target != fid:
                links.append(_link(fid, target, "imports", rel, text.count("\n", 0, m.start()) + 1))
        for kind, name, body, line in decls:
            did = f"proto:{rel}#{name}"
            nodes.append(_node(did, f"{kind} {name}", rel, line))
            links.append(_link(fid, did, "contains", rel, line))
            seen = set()
            types = [fm.group(1) or fm.group(2) for fm in _FIELD.finditer(body)]
            types += [t for rm in _RPC.finditer(body) for t in rm.groups()]
            for typ in (t.lstrip(".") for t in types):
                target = by_fq.get(typ) or by_fq.get(f"{pkg}.{typ}" if pkg else typ)
                if target is None:
                    # A name relative to an enclosing package (kbve.common.v1
                    # from kbve.item.v1 written as common.v1.X).
                    parts = pkg.split(".")
                    target = next((by_fq[f"{'.'.join(parts[:i])}.{typ}"] for i in range(len(parts) - 1, 0, -1)
                                   if f"{'.'.join(parts[:i])}.{typ}" in by_fq), None)
                if target and target != did and target not in seen:
                    seen.add(target)
                    links.append(_link(did, target, "references", rel, line))
    return {"nodes": nodes, "links": links}


def merge(graph: dict, extra: dict) -> dict:
    known = {n["id"] for n in graph["nodes"]}
    graph["nodes"].extend(n for n in extra["nodes"] if n["id"] not in known)
    graph["links"].extend(extra["links"])
    return graph
