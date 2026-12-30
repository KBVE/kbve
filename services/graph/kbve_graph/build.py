"""``kbve-graph``: rebuild every graph artifact from a commit of the repository."""

from __future__ import annotations

import argparse
import gzip
import json
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from graphify.build import build_from_json
from networkx.readwrite import json_graph

from . import enrich, projects, proto, report, tiered

IGNORE_FILE = Path(__file__).resolve().parent.parent / "graphifyignore"


def _run(cmd: list[str], cwd: Path) -> str:
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout


# graphify writes graphify-out/ and reads .graphifyignore at the root it is
# pointed at. A clean export keeps both out of a working tree other sessions
# share, and graphs exactly the commit the output claims.
def export(repo: Path, dest: Path) -> str:
    commit = _run(["git", "rev-parse", "HEAD"], repo).strip()
    archive = subprocess.Popen(["git", "archive", "HEAD"], cwd=repo, stdout=subprocess.PIPE)
    subprocess.run(["tar", "-x", "-C", str(dest)], stdin=archive.stdout, check=True)
    if archive.wait() != 0:
        raise SystemExit("git archive failed")
    shutil.copyfile(IGNORE_FILE, dest / ".graphifyignore")
    return commit


# graphify's loader folds ghost twins (an external `proto` import into
# `kbve_proto`) that `update` writes unfolded; `cluster-only` then reads the
# fold as a shrunk graph and refuses to write.
def settle(graph: dict) -> dict:
    directed = bool(graph.get("directed", False))
    return json_graph.node_link_data(build_from_json(graph, directed=directed), edges="links")


def merge_schemas(src: Path, out: Path) -> None:
    graph = proto.merge(json.loads(out.read_text()), proto.extract(src))
    out.write_text(json.dumps(settle(graph), separators=(",", ":")))


def extract(src: Path) -> dict:
    graphify = [sys.executable, "-m", "graphify"]
    out = src / "graphify-out" / "graph.json"
    subprocess.run([*graphify, "update", ".", "--no-cluster"], cwd=src, check=True)
    # Merged before clustering, so schemas land in communities like any code.
    # In a process of its own: cluster-only holds the whole graph too, and two
    # copies at once do not fit the CronJob's memory limit.
    with ProcessPoolExecutor(max_workers=1) as pool:
        pool.submit(merge_schemas, src, out).result()
    subprocess.run([*graphify, "cluster-only", ".", "--no-viz", "--no-label"], cwd=src, check=True)
    return json.loads(out.read_text())


def _write(path: Path, data: dict) -> None:
    with open(path, "w") as fh:
        json.dump(data, fh, separators=(",", ":"))


def build(repo: Path, out: Path, prev: Path | None = None) -> dict:
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="kbve-graph-") as tmp:
        src = Path(tmp) / "src"
        src.mkdir()
        commit = export(repo, src)
        moon_projects = projects.query_moon(src)
        # cloc is minutes over the whole tree; it runs while graphify does.
        cloc = report.start_cloc(src)
        graph = extract(src)
        cloc_files = report.finish_cloc(cloc)
        built_at = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())

        # Staged beside the output and swapped in only once every step passed:
        # a build that died halfway once published an empty graph.
        stage = out.with_name(out.name + ".tmp")
        shutil.rmtree(stage, ignore_errors=True)
        stage.mkdir(parents=True)
        project_graph = projects.project_graph(moon_projects)
        doc_dirs = projects.doc_index(src / "docs", moon_projects)
        _write(stage / "projects.json", project_graph)
        _write(stage / "docs.json", {"dirs": doc_dirs})
        # graphify's own graph, whole, for `graph:mcp`: the tiered files are
        # cut for the browser and its MCP server cannot read them. Compressed
        # here because nginx would otherwise gzip tens of megabytes per fetch.
        with gzip.GzipFile(stage / "graph.json.gz", "wb", mtime=0) as gz:
            gz.write(json.dumps(graph, separators=(",", ":")).encode())

        files = set(_run(["git", "ls-tree", "-r", "--name-only", commit], repo).splitlines())
        tiered.build(graph, str(stage), [p["source"] for p in moon_projects], files, commit)
        overview = json.loads((stage / "overview.json").read_text())
        overview = enrich.enrich(overview, project_graph, doc_dirs)
        overview["meta"]["built_at"] = built_at
        _write(stage / "overview.json", overview)
        _write(
            stage / "report.json",
            report.build(src, commit, built_at, moon_projects, cloc_files, report.read_prev(prev)),
        )

    shutil.rmtree(out, ignore_errors=True)
    stage.rename(out)
    meta = overview["meta"]
    meta["seconds"] = round(time.monotonic() - started, 1)
    return meta


def main() -> None:
    ap = argparse.ArgumentParser(prog="kbve-graph")
    ap.add_argument("--repo", type=Path, default=Path.cwd())
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--prev", type=Path, help="the last build's report.json, whose history this one extends")
    args = ap.parse_args()
    meta = build(args.repo.resolve(), args.out.resolve(), args.prev)
    print(json.dumps(meta, indent=2))


if __name__ == "__main__":
    main()
