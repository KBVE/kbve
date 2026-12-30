from __future__ import annotations

import gzip
import json
import os

from kbve_graph import mcp


def test_a_local_rebuild_is_served_rather_than_the_last_one(tmp_path, monkeypatch):
    monkeypatch.setattr(mcp, "LOCAL", tmp_path)
    gz = tmp_path / "graph.json.gz"

    gz.write_bytes(gzip.compress(json.dumps({"nodes": [1]}).encode()))
    assert json.loads(mcp.graph_path(local=True).read_text()) == {"nodes": [1]}

    gz.write_bytes(gzip.compress(json.dumps({"nodes": [2]}).encode()))
    later = (tmp_path / "graph.json").stat().st_mtime + 1
    os.utime(gz, (later, later))
    assert json.loads(mcp.graph_path(local=True).read_text()) == {"nodes": [2]}
