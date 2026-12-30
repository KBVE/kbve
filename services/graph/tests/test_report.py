from __future__ import annotations

import json

from kbve_graph.report import (
    HISTORY_KEEP,
    SCHEMA,
    build,
    finish_cloc,
    history,
    parse_prototools,
    read_prev,
    start_cloc,
    summarize,
    workspace,
)

MOON = [
    {"id": "kbve-web", "source": "apps/kbve-web", "language": "typescript", "tasks": {"build": {}, "test": {}}},
    {"id": "kbve-web-e2e", "source": "apps/kbve-web/e2e", "language": "typescript", "tasks": {"e2e": {}}},
    {"id": "jedi", "source": "crates/jedi", "language": "rust", "tasks": {"build": {}}},
    {"id": "empty", "source": "tools/empty"},
]

FILES = {
    "apps/kbve-web/src/a.ts": {"language": "TypeScript", "code": 100, "comment": 5, "blank": 10},
    "apps/kbve-web/src/b.css": {"language": "CSS", "code": 20, "comment": 0, "blank": 2},
    "apps/kbve-web/e2e/x.spec.ts": {"language": "TypeScript", "code": 30, "comment": 1, "blank": 3},
    "crates/jedi/src/lib.rs": {"language": "Rust", "code": 200, "comment": 40, "blank": 20},
    "README.md": {"language": "Markdown", "code": 7, "comment": 0, "blank": 1},
}


def test_lines_go_to_the_deepest_project_that_holds_them():
    s = summarize(FILES, MOON)
    by_id = {p["id"]: p for p in s["by_project"]}
    assert by_id["kbve-web"] == {
        "id": "kbve-web",
        "root": "apps/kbve-web",
        "files": 2,
        "code": 120,
        "language": "TypeScript",
    }
    assert by_id["kbve-web-e2e"]["code"] == 30
    assert "empty" not in by_id
    assert [p["id"] for p in s["by_project"]] == ["jedi", "kbve-web", "kbve-web-e2e"]


def test_totals_and_languages_count_files_outside_any_project():
    s = summarize(FILES, MOON)
    assert s["totals"] == {"files": 5, "code": 357, "comment": 46, "blank": 36}
    assert [r["language"] for r in s["languages"]] == ["Rust", "TypeScript", "CSS", "Markdown"]
    assert s["languages"][1] == {"language": "TypeScript", "files": 2, "code": 130, "comment": 6, "blank": 13}


def test_workspace_counts_tasks_and_languages():
    ws = workspace(MOON)
    assert ws == {"projects": 4, "tasks": 4, "by_language": {"typescript": 2, "rust": 1, "unknown": 1}}


def test_prototools_stops_at_the_first_table():
    text = 'node = "24.22.1"\nmoon = "2.6.2"\n\n[plugins]\nfoo = "bar"\n'
    assert parse_prototools(text) == [{"name": "node", "version": "24.22.1"}, {"name": "moon", "version": "2.6.2"}]


def test_history_extends_the_last_build_and_replaces_a_rebuilt_commit():
    prev = {"history": [{"commit": "a", "code": 1}, {"commit": "b", "code": 2}, "junk"]}
    assert history(prev, {"commit": "b", "code": 3}) == [{"commit": "a", "code": 1}, {"commit": "b", "code": 3}]
    assert history(None, {"commit": "c"}) == [{"commit": "c"}]
    long = {"history": [{"commit": str(i)} for i in range(HISTORY_KEEP + 5)]}
    out = history(long, {"commit": "new"})
    assert len(out) == HISTORY_KEEP and out[-1] == {"commit": "new"}


def test_read_prev_tolerates_a_missing_or_broken_file(tmp_path):
    assert read_prev(None) is None
    assert read_prev(tmp_path / "nope.json") is None
    bad = tmp_path / "bad.json"
    bad.write_text("{not json")
    assert read_prev(bad) is None
    good = tmp_path / "good.json"
    good.write_text(json.dumps({"history": []}))
    assert read_prev(good) == {"history": []}


def test_build_writes_schema_two(tmp_path):
    (tmp_path / ".prototools").write_text('node = "24"\n')
    r = build(tmp_path, "abc", "2026-11-17T06:00:00Z", MOON, FILES, {"history": [{"commit": "old"}]})
    assert r["schema"] == SCHEMA
    assert r["toolchain"] == [{"name": "node", "version": "24"}]
    assert r["history"][-1] == {
        "date": "2026-11-17T06:00:00Z",
        "commit": "abc",
        "projects": 4,
        "tasks": 4,
        "files": 5,
        "code": 357,
    }
    assert len(r["history"]) == 2


def test_cloc_exits_before_its_output_is_read(tmp_path, monkeypatch):
    rows = {f"./src/{i}.rs": {"language": "Rust", "code": i, "comment": 0, "blank": 0} for i in range(4000)}
    (tmp_path / "rows.json").write_text(json.dumps({"header": {}, **rows, "SUM": {"code": 1}}))
    fake = tmp_path / "cloc"
    fake.write_text(f"#!/bin/sh\ncat '{tmp_path}/rows.json'\n")
    fake.chmod(0o755)
    monkeypatch.setenv("PATH", str(tmp_path), prepend=":")
    started = start_cloc(tmp_path)
    assert started[0].wait(timeout=30) == 0
    files = finish_cloc(started)
    assert len(files) == 4000 and files["src/7.rs"]["code"] == 7
