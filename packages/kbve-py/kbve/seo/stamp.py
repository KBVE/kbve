"""Write audit verdicts back into frontmatter. A dry run unless --write.

    kbve-seo-stamp --content <dir> [--site https://example.com] [--write]

Each edit is opt-in: `noindex` on a page under its profile's body_min_chars,
`sem: 1` on an error-free page where the profile sets require_sem, and a
site-relative `canonical` made absolute only when --site names the origin.
"""

from __future__ import annotations

import argparse
import difflib
import json
import re
import sys
from pathlib import Path

from .audit import audit_pages, resolve
from .config import ProfileError
from .models import ERROR, Finding, Frontmatter, Page, ProfileSet, SeoProfile
from .pages import iter_pages, split_frontmatter

_BLOCK = re.compile(r"^---\n(.*?)\n---", re.S)


def set_field(text: str, key: str, value: str) -> str:
    """Set one top-level frontmatter key by line edit, leaving every other line as written."""
    match = _BLOCK.match(text)
    if not match:
        return text
    head = re.compile(rf"{re.escape(key)}\s*:")
    lines = match.group(1).split("\n")
    out: list[str] = []
    done = False
    i = 0
    while i < len(lines):
        line = lines[i]
        i += 1
        if not head.match(line):
            out.append(line)
            continue
        if not done:
            out.append(f"{key}: {value}")
            done = True
        while i < len(lines) and lines[i][:1] in (" ", "\t"):
            i += 1
    if not done:
        out.append(f"{key}: {value}")
    return "---\n" + "\n".join(out) + "\n---" + text[match.end():]


def _fields(page: Page, findings: list[Finding], profile: SeoProfile,
            site: str | None) -> dict[str, str]:
    fm = page.frontmatter
    rules = {f.rule for f in findings}
    fields: dict[str, str] = {}
    if "body-thin" in rules and not fm.noindex:
        fields["noindex"] = "true"
    canonical = fm.canonical or ""
    if site and "canonical-absolute" in rules and re.match(r"/(?!/)", canonical):
        fields["canonical"] = json.dumps(site.rstrip("/") + canonical)
    if profile.require_sem and fm.sem is None and all(f.severity != ERROR for f in findings):
        fields["sem"] = "1"
    return fields


def _reparse(page: Page, text: str) -> Page:
    raw, body = split_frontmatter(text)
    frontmatter, findings = Frontmatter.parse(raw)
    return page.model_copy(update={"frontmatter": frontmatter, "body": body,
                                   "parse_findings": tuple(findings)})


def stamp(pages: list[Page], profiles: ProfileSet,
          site: str | None = None) -> dict[str, tuple[str, str]]:
    """Map each path the stamp changes to its (old, new) text.

    Re-audits until nothing moves, because a noindex or an absolute canonical
    can clear the error that kept `sem` off; that is what makes a rerun a no-op.
    """
    pages = list(pages)
    original: dict[str, str] = {}
    current: dict[str, str] = {}
    changed = True
    while changed:
        changed = False
        result = audit_pages(pages, profiles)
        for i, page in enumerate(pages):
            if page.parse_findings:
                continue
            fields = _fields(page, result.pages[page.url].findings,
                             profiles.for_collection(page.collection), site)
            if not fields:
                continue
            if page.path not in original:
                original[page.path] = Path(page.path).read_text(encoding="utf-8")
            before = current.get(page.path, original[page.path])
            text = before
            for key, value in fields.items():
                text = set_field(text, key, value)
            if text == before:
                continue
            current[page.path] = text
            pages[i] = _reparse(page, text)
            changed = True
    return {path: (original[path], text) for path, text in current.items()}


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="kbve-seo-stamp",
        description="Write sem, noindex and canonical back into frontmatter.")
    parser.add_argument("--content", default=None,
                        help="content directory (e.g. <site>/src/content)")
    parser.add_argument("--root", default=None,
                        help="search here for a single src/content")
    parser.add_argument("--profiles", default=None,
                        help="profile TOML (default: seo.toml beside the site)")
    parser.add_argument("--only", default=None,
                        help="restrict to one collection")
    parser.add_argument("--site", default=None,
                        help="origin a relative canonical is made absolute against")
    parser.add_argument("--write", action="store_true",
                        help="write the files; without it, print the diff")
    args = parser.parse_args()

    if args.site and not args.site.startswith(("http://", "https://")):
        print(f"kbve-seo-stamp: --site is not an absolute URL: {args.site}",
              file=sys.stderr)
        return 2
    try:
        content_dir, profiles = resolve(args)
    except (FileNotFoundError, ProfileError) as exc:
        print(f"kbve-seo-stamp: {exc}", file=sys.stderr)
        return 2

    changes = stamp(list(iter_pages(content_dir, only=args.only)), profiles, args.site)
    for path, (old, new) in sorted(changes.items()):
        if args.write:
            Path(path).write_text(new, encoding="utf-8")
        else:
            sys.stdout.writelines(difflib.unified_diff(
                old.splitlines(keepends=True), new.splitlines(keepends=True),
                fromfile=path, tofile=path))
    verb = "stamped" if args.write else "would stamp"
    print(f"{verb} {len(changes)} pages in {content_dir}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
