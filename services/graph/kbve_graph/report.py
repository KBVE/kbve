"""The workspace report kbve.com/dashboard/security/ renders: toolchain, project and line counts, and their history."""

from __future__ import annotations

import json
import re
import subprocess
import tempfile
from pathlib import Path
from typing import IO

from .projects import _owner

SCHEMA = 2
HISTORY_KEEP = 120


# cloc skips a file past its timeout guard and says so on stdout after the
# JSON; the guard trips when it shares the CPU with graphify. It writes to a
# file because a full pipe would hold it, and its memory, through the clustering.
def start_cloc(src: Path) -> tuple[subprocess.Popen, IO[str]]:
    out = tempfile.TemporaryFile("w+")
    proc = subprocess.Popen(
        ["cloc", "--json", "--by-file", "--quiet", "--timeout", "0", "."],
        cwd=src,
        stdout=out,
        stderr=subprocess.PIPE,
        text=True,
    )
    return proc, out


def finish_cloc(started: tuple[subprocess.Popen, IO[str]]) -> dict[str, dict]:
    proc, out = started
    _, err = proc.communicate()
    if proc.returncode != 0:
        raise SystemExit(f"cloc exited {proc.returncode}:\n{err.strip()}")
    with out:
        out.seek(0)
        data = json.load(out)
    return {
        path.removeprefix("./"): row
        for path, row in data.items()
        if path not in ("header", "SUM") and isinstance(row, dict) and "code" in row
    }


def parse_prototools(text: str) -> list[dict]:
    out = []
    for line in text.splitlines():
        if line.startswith("["):
            break
        m = re.match(r'^([a-z0-9_-]+)\s*=\s*"([^"]+)"', line)
        if m:
            out.append({"name": m.group(1), "version": m.group(2)})
    return out


def _add(acc: dict, row: dict) -> None:
    acc["files"] = acc.get("files", 0) + 1
    for k in ("code", "comment", "blank"):
        acc[k] = acc.get(k, 0) + row[k]


def summarize(files: dict[str, dict], moon_projects: list[dict]) -> dict:
    roots = [p["source"] for p in moon_projects]
    id_of = {p["source"]: p["id"] for p in moon_projects}
    totals: dict = {}
    languages: dict[str, dict] = {}
    projects: dict[str, dict] = {}
    for path, row in files.items():
        _add(totals, row)
        _add(languages.setdefault(row["language"], {}), row)
        root = _owner(path, roots)
        if root is None:
            continue
        p = projects.setdefault(root, {"langs": {}})
        _add(p, row)
        p["langs"][row["language"]] = p["langs"].get(row["language"], 0) + row["code"]

    by_project = []
    for root, p in projects.items():
        langs = p.pop("langs")
        by_project.append(
            {
                "id": id_of[root],
                "root": root,
                "files": p["files"],
                "code": p["code"],
                "language": max(langs, key=lambda k: (langs[k], k)) if langs else None,
            }
        )
    by_project.sort(key=lambda r: (-r["code"], r["id"]))
    return {
        "totals": {k: totals.get(k, 0) for k in ("files", "code", "comment", "blank")},
        "languages": sorted(
            ({"language": k, **v} for k, v in languages.items()),
            key=lambda r: (-r["code"], r["language"]),
        ),
        "by_project": by_project,
    }


def workspace(moon_projects: list[dict]) -> dict:
    by_language: dict[str, int] = {}
    for p in moon_projects:
        lang = p.get("language") or "unknown"
        by_language[lang] = by_language.get(lang, 0) + 1
    return {
        "projects": len(moon_projects),
        "tasks": sum(len(p.get("tasks") or {}) for p in moon_projects),
        "by_language": dict(sorted(by_language.items(), key=lambda kv: (-kv[1], kv[0]))),
    }


# Each build carries the last one's points forward, so the trend survives the
# builder keeping only two builds on its volume.
def history(prev: dict | None, point: dict) -> list[dict]:
    past = [h for h in (prev or {}).get("history") or [] if isinstance(h, dict) and h.get("commit") != point["commit"]]
    return [*past, point][-HISTORY_KEEP:]


def build(src: Path, commit: str, built_at: str, moon_projects: list[dict], files: dict, prev: dict | None) -> dict:
    ws = workspace(moon_projects)
    lines = summarize(files, moon_projects)
    point = {
        "date": built_at,
        "commit": commit,
        "projects": ws["projects"],
        "tasks": ws["tasks"],
        "files": lines["totals"]["files"],
        "code": lines["totals"]["code"],
    }
    return {
        "schema": SCHEMA,
        "generated_at": built_at,
        "commit": commit,
        "toolchain": parse_prototools((src / ".prototools").read_text()),
        "workspace": ws,
        **lines,
        "history": history(prev, point),
    }


def read_prev(path: Path | None) -> dict | None:
    if path is None or not path.is_file():
        return None
    try:
        data = json.loads(path.read_text())
    except (OSError, ValueError):
        return None
    return data if isinstance(data, dict) else None
