#!/usr/bin/env python3
"""Fail when Forgejo's LFS garbage collection could run.

    lfs_gc.py [APPLICATION]

APPLICATION defaults to forgejo/application.yaml in the kube tree (kube/, or KUBE_POLICY_DIR).

The commits live on GitHub, not in Forgejo, so Forgejo sees every LFS object as
unreferenced and gc_lfs deletes them all (found as GitLab #480).
"""
import sys
from pathlib import Path

import yaml

import kube_tree

SECTION = "cron.gc_lfs"
ENV_PREFIXES = ("FORGEJO__CRON_0X2E_GC_LFS__", "GITEA__CRON_0X2E_GC_LFS__")


def problems(doc):
    """Returns a list of messages, empty when the job is stated off and nothing overrides it."""
    out = []
    charts = 0
    for source in ((doc or {}).get("spec") or {}).get("sources") or []:
        if source.get("chart") != "forgejo":
            continue
        charts += 1
        values = (source.get("helm") or {}).get("valuesObject") or {}
        gitea = values.get("gitea") or {}
        section = (gitea.get("config") or {}).get(SECTION) or {}
        if section.get("ENABLED") is not False:
            out.append(f"gitea.config '{SECTION}' must state ENABLED: false, it has {section.get('ENABLED')!r}")
        env = list(gitea.get("additionalConfigFromEnvs") or [])
        env += (values.get("deployment") or {}).get("env") or []
        for var in env:
            if str(var.get("name", "")).upper().startswith(ENV_PREFIXES):
                out.append(f"env {var['name']} overrides '{SECTION}'")
    if not charts:
        out.append("no forgejo chart source found, so gc_lfs goes unchecked")
    return out


def main():
    tree = kube_tree.path()
    if len(sys.argv) == 1 and not tree.is_dir():
        return kube_tree.skip("lfs_gc", tree)
    path = kube_tree.path(sys.argv[1]) if len(sys.argv) > 1 else tree / "forgejo/application.yaml"
    found = problems(yaml.safe_load(path.read_text()))
    for p in found:
        print(f"{path}: {p}; it would delete every LFS object (GitLab #480)", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
