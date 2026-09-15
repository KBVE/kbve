#!/usr/bin/env python3
"""Render every Argo Application that passes structured values to a Helm chart.

`gitea.config` in the forgejo chart is one key per app.ini *section*, and the
key is the section name. #12908 wrote the LFS GC cron as a map nested under
`cron:` instead of the dotted key `cron.gc_lfs:`. The chart does not validate
that -- it renders the nested map through Go's default formatting, so the
deployed config got the line

    gc_lfs=map[ENABLED:true OLDER_THAN:168h RUN_AT_START:false SCHEDULE:0 1 * * 0]

under `[cron]`. Forgejo ignores the unknown key, `[cron.gc_lfs]` keeps its
default `ENABLED = false`, and the GC never ran. Nothing said so: ArgoCD synced
green, the values diff read correctly, and the only symptom was /data/lfs
growing for months until someone ran the job by hand and reclaimed 22.7 GB.

A values file is not the deployed config. This renders the chart and reads what
comes out, which catches the whole class:

  * `map[...]`, `<no value>` and `%!` in the rendered manifests -- a Go value
    that reached a template as the wrong shape.
  * a chart that refuses the values outright, which is how a `values.schema.json`
    reports a key we misspelled.

Only sources with `helm.valuesObject` are rendered. A `helm.values` string is
written as literal text, so it cannot be stringified this way, and rendering the
large platform charts (cilium, kyverno) on every run would buy nothing for it.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

import yaml

REPO = pathlib.Path(__file__).resolve().parents[2]
KUBE = REPO / "apps" / "kube"

# Go's fmt reaching a template with a map, a nil, or a type the format verb
# does not take. Each means a value we wrote was silently dropped or mangled.
SUSPECT = (
    (re.compile(r"map\[[^\]]*\]"), "a Go map literal -- a nested map reached a template that wanted a scalar"),
    (re.compile(r"<no value>"), "a template read a key the values do not define"),
    (re.compile(r"%!\w?\("), "a Go format verb got the wrong type"),
)


def applications():
    for path in sorted(KUBE.rglob("application.yaml")):
        for doc in yaml.safe_load_all(path.read_text()):
            if not doc or doc.get("kind") != "Application":
                continue
            yield path, doc


def chart_sources(spec):
    sources = spec.get("sources") or ([spec["source"]] if spec.get("source") else [])
    for source in sources:
        if source.get("chart") and (source.get("helm") or {}).get("valuesObject"):
            yield source


def reference(source) -> tuple[str, list[str]]:
    """OCI charts are named by URL; classic repos take the chart name + --repo.

    ArgoCD appends the chart to an OCI repoURL, but some of ours already end in
    the chart name and are written the whole way out. Appending there asks the
    registry for forgejo/forgejo, which 404s.
    """
    repo = source["repoURL"].rstrip("/")
    chart = source["chart"]
    if repo.startswith("oci://"):
        return (repo if repo.endswith(f"/{chart}") else f"{repo}/{chart}"), []
    return chart, ["--repo", repo]


def render(name, source, namespace, tmp: pathlib.Path) -> tuple[int, str, str]:
    values = tmp / f"{name}-values.yaml"
    values.write_text(yaml.safe_dump(source["helm"]["valuesObject"]))
    chart, repo_args = reference(source)
    cmd = [
        "helm", "template", name, chart,
        "--version", str(source["targetRevision"]),
        "--namespace", namespace,
        "--values", str(values),
        *repo_args,
    ]
    result = subprocess.run(cmd, check=False, capture_output=True, text=True)
    return result.returncode, result.stdout, result.stderr


def offenders(rendered: str):
    for pattern, why in SUSPECT:
        for match in pattern.finditer(rendered):
            line = rendered[: match.start()].count("\n") + 1
            yield line, rendered.splitlines()[line - 1].strip()[:160], why


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", help="only check this Application by name")
    args = parser.parse_args()

    if not shutil.which("helm"):
        raise SystemExit("helm not found in PATH")

    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        for path, doc in applications():
            name = doc["metadata"]["name"]
            if args.app and args.app != name:
                continue
            namespace = doc["spec"]["destination"].get("namespace", "default")
            for source in chart_sources(doc["spec"]):
                label = f"{name} ({source['chart']} {source['targetRevision']})"
                code, stdout, stderr = render(name, source, namespace, tmp_path)
                if code != 0:
                    print(f"FAIL {label}: the chart refused these values")
                    print(stderr.strip())
                    failures.append(label)
                    continue
                found = list(offenders(stdout))
                if found:
                    print(f"FAIL {label}: {path.relative_to(REPO)}")
                    for line, text, why in found:
                        print(f"  rendered line {line}: {text}")
                        print(f"    {why}")
                    failures.append(label)
                else:
                    print(f"ok   {label}")

    if failures:
        print(
            "\nThese values render to something the workload will ignore. A key "
            "that names a dotted section belongs in the values as that dotted "
            "key, not as a map nested under its parent.",
            file=sys.stderr,
        )
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
