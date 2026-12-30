"""An mc record as a docs page: YAML frontmatter and the panel that renders it."""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

import yaml


class _Dumper(yaml.SafeDumper):
    def increase_indent(self, flow: bool = False, indentless: bool = False) -> None:
        super().increase_indent(flow, False)


def _str(dumper: yaml.SafeDumper, data: str) -> yaml.Node:
    style = "|" if "\n" in data else None
    return dumper.represent_scalar("tag:yaml.org,2002:str", data, style=style)


_Dumper.add_representer(str, _str)


def render(key: str, panel: str, record: dict[str, Any], description: str, tag: str) -> str:
    front = {
        "title": record["display_name"],
        "template": "splash",
        "description": description,
        "sidebar": {"label": record["display_name"], "hidden": True},
        "tags": ["minecraft", "mc", tag],
        key: record,
    }
    body = yaml.dump(front, Dumper=_Dumper, sort_keys=False, allow_unicode=True, indent=4, width=10_000)
    return (
        f"---\n{body}---\n\n"
        f"import {panel} from '@/components/mcdb/{panel}.astro';\n\n"
        f"<{panel} data={{frontmatter.{key}}} />\n"
    )


def existing(path: Path, key: str) -> dict[str, Any]:
    if not path.exists():
        return {}
    m = re.match(r"---\n(.*?)\n---\n", path.read_text(), re.DOTALL)
    return (yaml.safe_load(m.group(1)) or {}).get(key, {}) if m else {}


def page_refs(root: Path) -> dict[str, str]:
    """Item and block refs that have a page, to the display name the page gives them."""
    refs: dict[str, str] = {}
    for sub in ("items", "blocks"):
        for path in sorted((root / "docs/mc" / sub).glob("*.mdx")):
            text = path.read_text()
            ref = re.search(r"^    ref: (\S+)$", text, re.MULTILINE)
            name = re.search(r"^    display_name: (.+)$", text, re.MULTILINE)
            if ref and ref.group(1) not in refs:
                refs[ref.group(1)] = name.group(1).strip().strip("'\"") if name else ref.group(1)
    return refs


def server_version(root: Path) -> str:
    text = (root / "apps/mc/server/Dockerfile").read_text()
    m = re.search(r"^ENV VERSION=(\S+)", text, re.MULTILINE)
    if not m:
        raise SystemExit("apps/mc/server/Dockerfile has no ENV VERSION")
    return m.group(1)
