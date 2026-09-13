#!/usr/bin/env python3
"""Fail when an Astro site is missing the assets its own markup points at.

Every site here declares `tags: ['astro']` and inherits a task set from
`.moon/tasks/astro.yml`. Nothing inherits the files a site has to ship for
that markup to resolve, so each new site starts at zero and the gaps are
invisible until someone shares a link.

They were invisible for a while. Starlight's default favicon is
`/favicon.svg`, so every site that never set one has been serving a `<head>`
pointing at a 404: rareicon.com, cryptothrone.com and herbmail.com all do
today. Four of the eight sites declare `twitter:card: summary_large_image`
with no image behind it, which renders worse than declaring no card at all.

The checks are static -- they read `astro.config.mjs` as text and look in
`public/` -- so this runs in `guards:lint` without building anything.

The baseline is the set of gaps as of the day this landed. It is a burn-down
list, not a permanent exemption: an entry that stops failing also fails, so
a site that gets fixed cannot quietly leave a stale line behind.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

BASELINE = Path("tools/guards/site-health-baseline.txt")

# What each gap means, phrased as the thing a visitor or scraper hits.
GAP_HELP = {
    "og-image": "no og:image with an absolute URL -- shares render as a bare card",
    "twitter-image": "no twitter:image with an absolute URL",
    "favicon-target-missing": "its <head> points at a favicon that is not in public/",
    "apple-touch-icon": "no apple-touch-icon.png -- a phone bookmark is blank",
    "manifest-missing": "no site.webmanifest",
    "manifest-invalid-json": "a site.webmanifest that does not parse",
    "manifest-icon-missing": "a manifest naming an icon that is not in public/",
    "robots-missing": "no robots.txt",
    "robots-no-sitemap": "a robots.txt that does not name its sitemap",
}

# Starlight's default when a site sets no `favicon`.
DEFAULT_FAVICON = "/favicon.svg"


def astro_sites() -> list[Path]:
    out = subprocess.run(
        ["git", "ls-files", "apps/**/moon.yml"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()

    sites = []
    for path in out:
        text = Path(path).read_text(encoding="utf-8")
        tags = re.search(r"^tags:\s*\[([^\]]*)\]", text, re.MULTILINE)
        if tags and "astro" in tags.group(1):
            sites.append(Path(path).parent)
    return sorted(sites)


def config_text(site: Path) -> str:
    config = site / "astro.config.mjs"
    return config.read_text(encoding="utf-8") if config.is_file() else ""


def has_absolute_meta(config: str, key: str) -> bool:
    """True when the config sets `key` to an absolute URL.

    Scrapers do not resolve a relative og:image, so a relative one is a gap
    rather than a pass.
    """
    # Quoted, because `og:image` is a prefix of `og:image:width` and matching
    # loosely would let a config with only the dimensions pass.
    for match in re.finditer(re.escape(f"'{key}'"), config):
        tail = config[match.end() : match.end() + 400]
        content = re.search(r"content:\s*'([^']*)'", tail)
        if content and content.group(1).startswith("https://"):
            return True
    return False


def declared_favicon(config: str) -> str:
    match = re.search(r"favicon:\s*'([^']+)'", config)
    return match.group(1) if match else DEFAULT_FAVICON


def manifest_gaps(site: Path) -> list[str]:
    manifest = site / "public" / "site.webmanifest"
    if not manifest.is_file():
        return ["manifest-missing"]

    try:
        data = json.loads(manifest.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return ["manifest-invalid-json"]

    for icon in data.get("icons", []):
        src = str(icon.get("src", "")).lstrip("/")
        if src and not (site / "public" / src).is_file():
            return ["manifest-icon-missing"]
    return []


def gaps(site: Path) -> list[str]:
    config = config_text(site)
    public = site / "public"
    found = []

    if not has_absolute_meta(config, "og:image"):
        found.append("og-image")
    if not has_absolute_meta(config, "twitter:image"):
        found.append("twitter-image")

    favicon = declared_favicon(config).lstrip("/")
    if not (public / favicon).is_file():
        found.append("favicon-target-missing")

    if not (public / "apple-touch-icon.png").is_file():
        found.append("apple-touch-icon")

    found.extend(manifest_gaps(site))

    robots = public / "robots.txt"
    if not robots.is_file():
        found.append("robots-missing")
    elif "Sitemap:" not in robots.read_text(encoding="utf-8"):
        found.append("robots-no-sitemap")

    return found


def current() -> set[str]:
    return {f"{site}: {gap}" for site in astro_sites() for gap in gaps(site)}


def main() -> int:
    write = "--write" in sys.argv
    found = current()

    if write:
        BASELINE.write_text(
            "# Astro sites missing assets their markup points at, as of the day\n"
            "# the guard landed. A burn-down list: fix a site, then regenerate\n"
            "# with `moon run guards:sync-site-health`.\n"
            + "".join(f"{line}\n" for line in sorted(found)),
            encoding="utf-8",
        )
        print(f"wrote {BASELINE} ({len(found)} known gaps)")
        return 0

    known = set()
    if BASELINE.is_file():
        known = {
            line.strip()
            for line in BASELINE.read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.startswith("#")
        }

    new = sorted(found - known)
    fixed = sorted(known - found)

    for line in new:
        site, gap = line.split(": ", 1)
        print(f"error: {site}: {GAP_HELP.get(gap, gap)}")

    for line in fixed:
        print(f"error: {line} no longer fails -- baseline is stale")

    if new or fixed:
        print()
        print("A site's <head> points at files it has to ship. See the checks in")
        print("tools/guards/check-site-health.py for what each gap means.")
        if fixed:
            print("Fixed one? Run `moon run guards:sync-site-health`.")
        return 1

    print(f"site health: {len(astro_sites())} astro sites, {len(known)} known gaps")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
