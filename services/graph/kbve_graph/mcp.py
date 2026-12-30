"""``kbve-graph-mcp``: graphify's MCP server over the daily graph of main.

The graph is fetched once per build and cached beside ``ask``'s, so starting a
session after the first costs one small overview fetch.
"""

from __future__ import annotations

import argparse
import gzip
import json
import os
import shutil
import sys
from pathlib import Path

from .ask import LIVE, LOCAL, _fetch, cache_for, fetch_once


def graph_path(local: bool) -> Path:
    if local:
        gz = LOCAL / "graph.json.gz"
    else:
        commit = json.loads(_fetch(f"{LIVE}/overview.json"))["meta"]["built_at_commit"]
        gz = cache_for(commit) / "graph.json.gz"
        fetch_once(f"{LIVE}/graph.json.gz", gz)
    out = gz.with_suffix("")
    # graphify-mcp reads plain JSON. A local rebuild rewrites the archive in
    # place, so the age check is what keeps --local from serving the old one.
    if not out.exists() or out.stat().st_mtime < gz.stat().st_mtime:
        tmp = out.with_suffix(".part")
        with gzip.open(gz) as src, open(tmp, "wb") as dst:
            shutil.copyfileobj(src, dst)
        tmp.rename(out)
    return out


def main() -> None:
    ap = argparse.ArgumentParser(prog="kbve-graph-mcp", description=__doc__.split("\n\n")[0])
    ap.add_argument("--local", action="store_true", help="serve services/graph/out from `moon run graph:graph`")
    args = ap.parse_args()

    server = shutil.which("graphify-mcp")
    if server is None:
        raise SystemExit("graphify-mcp is not installed; run with `uv run --group mcp`")
    path = graph_path(args.local)
    # stdout is the MCP channel, so anything said to a person goes to stderr.
    print(f"# serving {path}", file=sys.stderr)
    os.execv(server, [server, "--transport", "stdio", str(path)])


if __name__ == "__main__":
    main()
