#!/usr/bin/env python3
"""Render Argo CD Applications under the kube tree the way the repo server would.

    render.py OUT_DIR [--all | --changed BASE_SHA]

Writes one OUT_DIR/<app>.yaml per rendered Application. With --changed, only
the apps a file changed since BASE_SHA belongs to; a change under the tree that no
app claims, or one to the policies themselves, renders everything. The tree is kube/,
or KUBE_POLICY_DIR.
"""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import yaml

import kube_tree

ROOT = kube_tree.ROOT
KUBE = kube_tree.NAME
# What an Application's repoURL holds when its source is this repository. A tree whose
# Applications still name the repository's old home sets KUBE_POLICY_REPO to that.
WORKSPACE = os.environ.get("KUBE_POLICY_REPO", "github.com/kbve/kbve").lower()
POLICIES = f"{KUBE}/kyverno/policies/"
# Argo hands helm the live cluster's API versions; CI has no cluster, so a
# snapshot stands in. Refresh with `moon run kube-policy:api-versions`.
_CAPS = (Path(__file__).parent / "api-versions.txt").read_text().split()
CAPABILITIES = ["--kube-version", _CAPS[0]] + [a for v in _CAPS[1:] for a in ("--api-versions", v)]
# kube-prometheus-stack carries a bare `=`, which YAML 1.1 reads as the
# "value" tag PyYAML cannot build. It is a string there.
yaml.SafeLoader.add_constructor("tag:yaml.org,2002:value", yaml.SafeLoader.construct_yaml_str)
KUSTOMIZE = ["kustomize", "build"] if shutil.which("kustomize") else ["kubectl", "kustomize"]


def applications():
    for f in sorted(ROOT.glob(f"{KUBE}/**/*.yaml")):
        try:
            docs = list(yaml.safe_load_all(f.read_text()))
        except yaml.YAMLError:
            continue
        for d in docs:
            if isinstance(d, dict) and d.get("kind") == "Application" and d.get("spec"):
                yield f.relative_to(ROOT).as_posix(), d


def sources(app):
    s = app["spec"]
    return ([s["source"]] if "source" in s else []) + list(s.get("sources") or [])


def in_workspace(src):
    url = src.get("repoURL", "").lower().rstrip("/").removesuffix(".git")
    return url.endswith(WORKSPACE)


def run(cmd, cwd=None):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(f"{' '.join(cmd)}\n{p.stderr.strip()}")
    return p.stdout


def value_file(path, chart_dir, refs):
    if path.startswith("$"):
        ref, _, rest = path[1:].partition("/")
        return str(kube_tree.bounded(refs[ref] / rest))
    base = Path(chart_dir)
    if kube_tree.EXTERNAL and not base.is_absolute():
        base = ROOT / base
    value = base / path
    return str(kube_tree.bounded(value) if base.is_relative_to(ROOT) else value)


def helm(app, src, chart, chart_dir, refs, extra):
    h = src.get("helm") or {}
    ns = app["spec"]["destination"].get("namespace") or "default"
    cmd = ["helm", "template", h.get("releaseName") or app["metadata"]["name"], chart, "-n", ns] + extra + CAPABILITIES
    if not h.get("skipCrds"):
        cmd.append("--include-crds")
    for vf in h.get("valueFiles") or []:
        p = value_file(vf, chart_dir, refs)
        if Path(p).exists() or not h.get("ignoreMissingValueFiles"):
            cmd += ["-f", p]
    tmp = []
    for inline in [h.get("values"), h.get("valuesObject")]:
        if inline:
            t = tempfile.NamedTemporaryFile("w", suffix=".yaml", delete=False)
            t.write(inline if isinstance(inline, str) else yaml.safe_dump(inline))
            t.close()
            tmp.append(t.name)
            cmd += ["-f", t.name]
    for p in h.get("parameters") or []:
        cmd += ["--set-string" if p.get("forceString") else "--set", f"{p['name']}={p['value']}"]
    try:
        return run(cmd)
    finally:
        for t in tmp:
            os.unlink(t)


def directory(path, src):
    d = src.get("directory") or {}
    pattern = "**/*" if d.get("recurse") else "*"
    out = []
    for f in sorted(path.glob(pattern)):
        if f.suffix in (".yaml", ".yml", ".json") and f.is_file():
            out.append(f.read_text())
    return "\n---\n".join(out)


def render(app, clones):
    refs = {s["ref"]: ROOT for s in sources(app) if s.get("ref") and in_workspace(s)}
    out = []
    for src in sources(app):
        if src.get("ref") and not src.get("path") and not src.get("chart"):
            continue
        if "chart" in src:
            repo = src["repoURL"]
            if repo.startswith("oci://"):
                chart, extra = repo, ["--version", src["targetRevision"]]
            elif "://" not in repo:
                chart, extra = f"oci://{repo.rstrip('/')}/{src['chart']}", ["--version", src["targetRevision"]]
            else:
                chart, extra = src["chart"], ["--repo", repo, "--version", src["targetRevision"]]
            out.append(helm(app, src, chart, ".", refs, extra))
            continue
        if in_workspace(src):
            base = ROOT
        else:
            key = (src["repoURL"], src["targetRevision"])
            if key not in clones:
                d = tempfile.mkdtemp()
                run(["git", "clone", "-q", "--depth", "1", "--branch", key[1], key[0], d])
                clones[key] = Path(d)
            base = clones[key]
        path = base / src.get("path", ".")
        if in_workspace(src):
            path = kube_tree.bounded(path)
            if kube_tree.EXTERNAL and not path.is_dir():
                raise RuntimeError("local Application source does not exist in KUBE_POLICY_WORKSPACE")
        if "helm" in src or (path / "Chart.yaml").exists():
            out.append(helm(app, src, str(path), path, refs, []))
        elif any((path / k).exists() for k in ("kustomization.yaml", "kustomization.yml", "Kustomization")):
            out.append(run(KUSTOMIZE + [str(path)]))
        else:
            out.append(directory(path, src))
    return "\n---\n".join(out)


def owned_paths(file, app):
    yield file
    for s in sources(app):
        if in_workspace(s) and s.get("path"):
            yield s["path"].rstrip("/") + "/"
        for vf in (s.get("helm") or {}).get("valueFiles") or []:
            if vf.startswith("$"):
                yield vf.partition("/")[2]


def changed_apps(apps, base):
    if kube_tree.EXTERNAL:
        if any(os.environ.get(k) for k in ("GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR")):
            sys.exit("--changed with KUBE_POLICY_WORKSPACE rejects Git directory overrides")
        try:
            top = run(["git", "rev-parse", "--show-toplevel"], cwd=ROOT).strip()
            if Path(top).resolve() != ROOT:
                raise RuntimeError("workspace is not the git root")
            run(["git", "rev-parse", "--verify", f"{base}^{{commit}}"], cwd=ROOT)
        except RuntimeError:
            sys.exit("--changed requires KUBE_POLICY_WORKSPACE to be a git root and BASE to name its commit")
    scope = ["."] if kube_tree.EXTERNAL else [f"{KUBE}/", "tools/kube-policy/"]
    output = run(["git", "diff", "--name-only", base, "HEAD", "--", *scope], cwd=ROOT)
    changed = output.splitlines() if kube_tree.EXTERNAL else output.split()
    if any(c.startswith((POLICIES, "tools/kube-policy/")) for c in changed):
        return apps
    picked, claimed = [], set()
    for file, app in apps:
        owns = list(owned_paths(file, app))
        hits = {c for c in changed if any(c == o or (o.endswith("/") and c.startswith(o)) for o in owns)}
        if hits:
            picked.append((file, app))
            claimed |= hits
    if set(changed) - claimed:
        return apps
    return picked


def main():
    if not kube_tree.bounded(ROOT / KUBE).is_dir():
        sys.exit(kube_tree.skip("render", KUBE))
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    apps = list(applications())
    if "--changed" in sys.argv:
        if kube_tree.EXTERNAL and sys.argv.index("--changed") + 1 == len(sys.argv):
            sys.exit("--changed requires a BASE commit in KUBE_POLICY_WORKSPACE")
        apps = changed_apps(apps, sys.argv[sys.argv.index("--changed") + 1])
    clones, failed = {}, []
    for file, app in apps:
        name = app["metadata"]["name"]
        try:
            docs = [d for d in yaml.safe_load_all(render(app, clones)) if isinstance(d, dict) and d.get("kind")]
            (out / f"{name}.yaml").write_text(yaml.safe_dump_all(docs, sort_keys=False))
            print(f"rendered {name} ({file})")
        except (RuntimeError, yaml.YAMLError) as e:
            failed.append(name)
            print(f"FAILED {name} ({file}): {e}", file=sys.stderr)
    print(f"{len(apps) - len(failed)}/{len(apps)} apps rendered")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
