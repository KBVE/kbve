"""Cached reads of the three sources a record is built from: Mojang's version
manifest, PrismarineJS minecraft-data and the Minecraft Wiki."""

from __future__ import annotations

import json
import os
import re
import time
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any

USER_AGENT = "kbve-mcdb/0.1 (+https://kbve.com/mc/)"
MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
# minecraft-data at a fixed commit, so a rerun reads the same entity table.
MINECRAFT_DATA_REF = "f389277c216ea12241899bc2229f24ad891ca425"
MINECRAFT_DATA = f"https://raw.githubusercontent.com/PrismarineJS/minecraft-data/{MINECRAFT_DATA_REF}/data"
WIKI_API = "https://minecraft.wiki/api.php"
WIKI_PAGE = "https://minecraft.wiki/w/"
WIKI_PAUSE = 0.5


def default_cache() -> Path:
    base = os.environ.get("XDG_CACHE_HOME") or os.path.join(Path.home(), ".cache")
    return Path(base) / "kbve" / "mc"


@dataclass(frozen=True)
class Revision:
    title: str
    revision_id: int
    timestamp: str
    content: str

    @property
    def url(self) -> str:
        return f"{WIKI_PAGE}{urllib.parse.quote(self.title.replace(' ', '_'))}?oldid={self.revision_id}"


class Sources:
    """Every network read goes through the cache; a key once fetched is never refetched."""

    def __init__(self, cache: Path, offline: bool = False) -> None:
        self.cache = cache
        self.offline = offline
        self._last_wiki = 0.0

    def _get(self, key: str, url: str, wiki: bool = False) -> Any:
        path = self.cache / key
        if path.exists():
            return json.loads(path.read_text())
        if self.offline:
            raise FileNotFoundError(f"not cached and offline: {key}")
        if wiki:
            wait = self._last_wiki + WIKI_PAUSE - time.monotonic()
            if wait > 0:
                time.sleep(wait)
            self._last_wiki = time.monotonic()
        req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
        with urllib.request.urlopen(req, timeout=60) as resp:
            data = json.loads(resp.read())
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(data))
        return data

    def release_time(self, version: str) -> str:
        manifest = self._get("mojang/version_manifest_v2.json", MANIFEST)
        for entry in manifest["versions"]:
            if entry["id"] == version:
                return entry["releaseTime"]
        raise KeyError(f"{version} is not in Mojang's version manifest")

    def minecraft_data(self, version: str, name: str) -> Any:
        paths = self._get(f"minecraft-data/{MINECRAFT_DATA_REF}/dataPaths.json", f"{MINECRAFT_DATA}/dataPaths.json")
        sub = paths["pc"][version][name]
        key = f"minecraft-data/{MINECRAFT_DATA_REF}/{sub}/{name}.json"
        return self._get(key, f"{MINECRAFT_DATA}/{sub}/{name}.json")

    def wiki_revision(self, title: str, at: str) -> Revision:
        """The page as it stood at ``at``, following redirects as they stood then."""
        seen = set()
        while title not in seen:
            seen.add(title)
            stamp = re.sub(r"[^0-9]", "", at)[:14]
            key = f"wiki/{stamp}/{urllib.parse.quote(title.replace(' ', '_'), safe='')}.json"
            query = urllib.parse.urlencode({
                "action": "query", "prop": "revisions", "titles": title,
                "rvstart": at, "rvdir": "older", "rvlimit": 1,
                "rvprop": "ids|timestamp|content", "rvslots": "main",
                "format": "json", "formatversion": 2,
            })
            data = self._get(key, f"{WIKI_API}?{query}", wiki=True)
            page = data["query"]["pages"][0]
            if page.get("missing") or not page.get("revisions"):
                raise LookupError(f"wiki has no page {title!r} at {at}")
            rev = page["revisions"][0]
            content = rev["slots"]["main"]["content"]
            target = re.match(r"\s*#REDIRECT\s*\[\[([^\]#|]+)", content, re.IGNORECASE)
            if target:
                title = target.group(1).strip()
                continue
            return Revision(page["title"], rev["revid"], rev["timestamp"], content)
        raise LookupError(f"redirect loop at {title!r}")
