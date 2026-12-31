#!/usr/bin/env python3
"""Fail unless each cluster with supautils states an empty privileged_extensions (GitLab #574).

    pg_extensions.py [KUBE_DIR]

KUBE_DIR defaults to kube/, or KUBE_POLICY_DIR.
"""
import sys
from pathlib import Path

import yaml

import kube_tree

SETTING = "supautils.privileged_extensions"


def problems(docs):
    """Returns (clusters seen, messages) for the CNPG clusters that preload supautils."""
    seen, out = 0, []
    for doc in docs:
        if not isinstance(doc, dict) or doc.get("kind") != "Cluster":
            continue
        if not str(doc.get("apiVersion", "")).startswith("postgresql.cnpg.io/"):
            continue
        pg = (doc.get("spec") or {}).get("postgresql") or {}
        if "supautils" not in (pg.get("shared_preload_libraries") or []):
            continue
        seen += 1
        value = (pg.get("parameters") or {}).get(SETTING)
        if value != "":
            name = (doc.get("metadata") or {}).get("name")
            out.append(f"cluster {name} must state {SETTING}: '', it has {str(value)[:60]!r}")
    return seen, out


def main():
    asked = len(sys.argv) > 1
    root = kube_tree.path(sys.argv[1] if asked else kube_tree.NAME)
    if not root.is_dir():
        return kube_tree.skip("pg_extensions", root, asked)
    seen, found = 0, []
    for path in sorted(root.rglob("*.yaml")):
        text = path.read_text()
        if "postgresql.cnpg.io/" not in text or "supautils" not in text:
            continue
        clusters, messages = problems(yaml.safe_load_all(text))
        seen += clusters
        found += [f"{path}: {m}" for m in messages]
    if not seen:
        found.append(f"{root}: no cluster with supautils found, so {SETTING} goes unchecked")
    for f in found:
        print(f"{f} (GitLab #574)", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
