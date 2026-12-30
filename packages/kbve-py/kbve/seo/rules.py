"""The rule registry.

A rule is ``(page, ctx, profile) -> list[Finding]``. Registering one means
appending to :data:`RULES`; nothing else changes. `ctx` carries whole-site
state built once per run, which is what lets a rule about one page know about
the others.

Every rule that encodes a site's convention rather than a property of the web
reads a switch off the profile and returns nothing when it is off. Upstream
two of them did not, and pointing the auditor at a second site reported every
page as failing for want of frontmatter that site had never defined.
"""

from __future__ import annotations

import re
from collections import Counter
from pathlib import Path
from typing import Any, Callable
from urllib.parse import SplitResult, urljoin, urlsplit

from .models import BUILD, ERROR, INFO, SOURCE, WARN, Finding, Origin, Page, SeoProfile

Ctx = dict[str, Any]
Rule = Callable[[Page, Ctx, SeoProfile], list[Finding]]


def only_on(*origins: Origin):
    """Restrict a rule to source pages, built pages, or both.

    Most rules do not need this: a title too long for the search result is the
    same finding whichever side it was measured on, and both sides fill the
    same model. The exceptions are authoring conventions with no rendered
    counterpart -- a draft flag or a tag list is frontmatter and nothing else,
    so running those over built HTML would report every page as missing them.
    """
    def decorate(fn: Rule) -> Rule:
        fn.origins = frozenset(origins)  # type: ignore[attr-defined]
        return fn
    return decorate


def applies(rule: Rule, page: Page) -> bool:
    return page.origin in getattr(rule, "origins", {SOURCE, BUILD})


# Markdown images and links, ignoring the escaped and code-fenced cases that a
# real parser would catch and a regex cannot. This is a linter for authored
# prose, not a renderer.
_IMAGE = re.compile(r"!\[(?P<alt>[^\]]*)\]\((?P<src>[^)\s]*)")
_LINK = re.compile(r"(?<!!)\[(?P<text>[^\]]*)\]\((?P<href>[^)\s]*)")
_HEADING = re.compile(r"^(?P<hashes>#{1,6})\s+\S", re.M)
_FENCE = re.compile(r"^```.*?^```", re.M | re.S)


def _body_without_code(page: Page) -> str:
    """Fenced blocks hold example markdown; linting it reports the example."""
    return _FENCE.sub("", page.body)


# ── length and presence ──────────────────────────────────────────────

def _indexable(page: Page) -> bool:
    """Whether search results are a thing this page can have.

    A noindex page never appears in one, so measuring its title against what a
    SERP truncates at reports a problem that cannot happen. rentearth.com's 404
    is the case that found this: noindex by design, and reported for a short
    description no one will ever read.
    """
    return not page.frontmatter.noindex


def rule_title_length(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not _indexable(page):
        return []
    title = page.frontmatter.title
    if not title:
        if not profile.require_title:
            return []
        return [Finding(rule="title-length", severity=ERROR, message="missing title")]
    # In build mode the layout has already applied whatever template it uses,
    # so the rendered title is what ships. In source mode it has not.
    rendered = title
    if page.origin == SOURCE and profile.title_template:
        rendered = profile.title_template.format(title=title)

    n = len(rendered)
    if n < profile.title_min:
        return [Finding(rule="title-length", severity=WARN,
                        message=f"title {n} chars < {profile.title_min}")]
    if n > profile.title_max:
        over = f"title {n} chars > {profile.title_max} (truncated in search results)"
        return [Finding(rule="title-length", severity=WARN, message=over)]
    return []


def rule_desc_length(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not _indexable(page):
        return []
    desc = page.frontmatter.description
    if not desc:
        if not profile.require_description:
            return []
        return [Finding(rule="desc-length", severity=ERROR,
                        message="missing description")]
    n = len(desc)
    if n < profile.desc_min:
        return [Finding(rule="desc-length", severity=WARN,
                        message=f"description {n} chars < {profile.desc_min}")]
    if n > profile.desc_max:
        over = (f"description {n} chars > {profile.desc_max} "
                "(truncated in search results)")
        return [Finding(rule="desc-length", severity=WARN, message=over)]
    return []


def rule_body_thin(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    floor = profile.body_min_chars
    if not floor:
        return []
    n = len(page.body.strip())
    if n < floor:
        return [Finding(rule="body-thin", severity=WARN,
                        message=f"body {n} chars < {floor}")]
    return []


# ── whole-site ───────────────────────────────────────────────────────

def rule_title_duplicate(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not _indexable(page):
        return []
    if not profile.check_duplicates:
        return []
    title = page.frontmatter.title
    others = ctx["titles"].get(title, ()) if title else ()
    if len(others) > 1:
        return [Finding(rule="title-duplicate", severity=ERROR,
                        message=f"title shared with {len(others) - 1} other pages")]
    return []


def rule_desc_duplicate(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not _indexable(page):
        return []
    if not profile.check_duplicates:
        return []
    desc = page.frontmatter.description
    others = ctx["descs"].get(desc, ()) if desc else ()
    if len(others) > 1:
        return [Finding(rule="desc-duplicate", severity=ERROR,
                        message=f"description shared with {len(others) - 1} other pages")]
    return []


# ── body structure ───────────────────────────────────────────────────

def rule_heading_order(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """Heading levels must descend one at a time.

    A jump from ## to #### leaves a hole in the document outline, which is what
    both screen readers and result snippets are built from. Reported once per
    page: the first skip is the fix, and the rest usually follow from it.
    """
    if not profile.check_headings:
        return []
    levels = [len(m.group("hashes"))
              for m in _HEADING.finditer(_body_without_code(page))]
    previous = None
    for level in levels:
        if previous is not None and level > previous + 1:
            return [Finding(rule="heading-order", severity=WARN,
                            message=f"heading jumps from h{previous} to h{level}")]
        previous = level
    return []


def rule_heading_single_h1(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """A page has exactly one h1 -- but the two modes count it differently.

    In source the title is frontmatter, so any h1 in the body is a second one
    competing with it. In the rendered page the layout has turned that title
    into the h1, so exactly one is correct and the source-mode reading would
    report every page on the site.
    """
    if not profile.check_headings:
        return []
    count = sum(1 for m in _HEADING.finditer(_body_without_code(page))
                if len(m.group("hashes")) == 1)

    if page.origin == BUILD:
        if count == 0:
            return [Finding(rule="heading-single-h1", severity=WARN,
                            message="no h1")]
        if count > 1:
            return [Finding(rule="heading-single-h1", severity=WARN,
                            message=f"{count} h1 headings; a page has one")]
        return []

    if count and page.frontmatter.title:
        return [Finding(rule="heading-single-h1", severity=WARN,
                        message=f"{count} h1 in the body; the title is already one")]
    if count > 1:
        return [Finding(rule="heading-single-h1", severity=WARN,
                        message=f"{count} h1 headings; a page has one")]
    return []


def rule_image_alt(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """Every body image needs alt text.

    An empty alt is valid HTML for a decorative image, but in authored prose it
    is almost always an omission, so it is reported and silenced per page by
    turning the check off in that collection's profile.
    """
    if not profile.check_image_alt:
        return []
    missing = [m.group("src") or "?"
               for m in _IMAGE.finditer(_body_without_code(page))
               if not m.group("alt").strip()]
    if missing:
        shown = ", ".join(missing[:3])
        more = f" (+{len(missing) - 3} more)" if len(missing) > 3 else ""
        return [Finding(rule="image-alt", severity=WARN,
                        message=f"{len(missing)} image(s) without alt text: {shown}{more}")]
    return []


def rule_internal_links(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """Relative links to content files that are not there.

    Only file-relative links are checked -- ``./other.mdx``, ``../guide`` --
    because those resolve on disk. Site-absolute links like ``/about/`` are
    left alone: mapping one to a file needs the site's routing, and guessing at
    it would report working links as broken.
    """
    if not profile.check_internal_links:
        return []
    known: set[Path] = ctx["files"]
    broken = []
    for match in _LINK.finditer(_body_without_code(page)):
        target = _relative_file(page, match.group("href"))
        if target is None:
            continue
        # Nameless is /, which exists and is no page.
        if target.name and (target.exists()
                            or any(c in known for c in _file_candidates(target))):
            continue
        broken.append(match.group("href").split("#")[0].split("?")[0])
    if broken:
        return [Finding(rule="internal-link", severity=ERROR,
                        message=f"broken relative link(s): {', '.join(broken[:3])}")]
    return []


def _relative_file(page: Page, href: str) -> Path | None:
    """The file a ``./`` or ``../`` link names, resolved against the page's own file."""
    href = href.split("#")[0].split("?")[0]
    if not href.startswith("."):
        return None
    target = Path(page.path).parent / href
    try:
        return target.resolve()
    except ValueError:  # a NUL byte
        return target


def _file_candidates(target: Path) -> tuple[Path, ...]:
    if not target.name:
        return (target,)
    return (target, *(target.with_suffix(s) for s in (".md", ".mdx")))


def _link_target(page: Page, href: str, host: str | None,
                 by_file: dict[Path, str]) -> str | None:
    """The page URL a link names, resolved as :func:`rule_internal_links` resolves it."""
    if page.origin == SOURCE:
        target = _relative_file(page, href)
        if target is not None:
            return next((by_file[c] for c in _file_candidates(target) if c in by_file), None)
    return _site_path(href, host, page.url)


def _split(url: str) -> SplitResult | None:
    """None for a URL urllib cannot parse, such as an unclosed ``[::1`` host."""
    try:
        return urlsplit(url)
    except ValueError:
        return None


def _site_path(href: str, host: str | None, base: str = "/") -> str | None:
    """The page URL a link on page ``base`` names on this site, or None if it leaves it."""
    parts = _split(href)
    if parts is None:
        return None
    if parts.scheme or parts.netloc:
        if not host or parts.netloc.lower() != host:
            return None
    else:
        parts = _split(urljoin(base, href))
        if parts is None:
            return None
    path = parts.path or "/"
    return path if path.endswith("/") else f"{path}/"


def rule_orphan_page(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """Info, not warn: generated sidebars and navs link pages a source body does not."""
    if not profile.check_internal_links or not _indexable(page) or page.url == "/":
        return []
    if ctx["inbound"][page.url]:
        return []
    return [Finding(rule="orphan-page", severity=INFO,
                    message="no other page links here")]


# ── indexability ─────────────────────────────────────────────────────

def rule_noindex(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """Surfaced, not judged: noindex is usually deliberate and never visible."""
    if page.frontmatter.noindex:
        return [Finding(rule="noindex", severity=INFO,
                        message="excluded from search results (noindex)")]
    return []


@only_on(SOURCE)
def rule_draft(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if page.frontmatter.draft:
        return [Finding(rule="draft", severity=INFO, message="draft")]
    return []


def rule_canonical_absolute(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """A relative canonical resolves against whatever page emitted it.

    That makes it a no-op at best and a self-reference loop at worst, and
    neither is visible in the rendered page.
    """
    canonical = page.frontmatter.canonical
    if canonical and not canonical.startswith(("http://", "https://")):
        return [Finding(rule="canonical-absolute", severity=ERROR,
                        message=f"canonical is not an absolute URL: {canonical}")]
    return []


def rule_canonical_valid(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    canonical = page.frontmatter.canonical
    if not (ctx["host"] and canonical
            and canonical.startswith(("http://", "https://"))):
        return []
    if _split(canonical) is None:
        return [Finding(rule="canonical-valid", severity=ERROR,
                        message=f"canonical is not a valid URL: {canonical}")]
    target = _site_path(canonical, ctx["host"])
    if target is not None and target not in ctx["urls"]:
        return [Finding(rule="canonical-valid", severity=ERROR,
                        message=f"canonical names no page on this site: {canonical}")]
    return []


def rule_social_image(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not profile.require_social_image:
        return []
    fm = page.frontmatter
    if not fm.image:
        return [Finding(rule="social-image", severity=WARN,
                        message="no social card image")]
    if not fm.image_alt:
        return [Finding(rule="social-image", severity=WARN,
                        message="social card image has no alt text")]
    return []


# ── per-site conventions ─────────────────────────────────────────────

@only_on(SOURCE)
def rule_tags_present(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not profile.require_tags:
        return []
    if not page.frontmatter.tags:
        return [Finding(rule="tags-present", severity=WARN, message="no tags")]
    return []


@only_on(SOURCE)
def rule_sem_tracked(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    if not profile.require_sem:
        return []
    if page.frontmatter.sem is None:
        return [Finding(rule="sem-tracked", severity=INFO,
                        message="not yet SEO-audited (sem unset)")]
    return []


@only_on(SOURCE)
def rule_software_jsonld(page: Page, ctx: Ctx, profile: SeoProfile) -> list[Finding]:
    """Software JSON-LD is derived from source_path / app_name.

    A page missing both ships no SoftwareSourceCode node, which is invisible
    in the rendered page and absent from the result.
    """
    if not profile.require_software_jsonld:
        return []
    fm = page.frontmatter
    if not (fm.source_path or fm.app_name):
        return [Finding(rule="software-jsonld", severity=WARN,
                        message="no source_path/app_name -> no SoftwareSourceCode JSON-LD")]
    return []


RULES: list[Rule] = [
    rule_title_length,
    rule_desc_length,
    rule_body_thin,
    rule_title_duplicate,
    rule_desc_duplicate,
    rule_heading_order,
    rule_heading_single_h1,
    rule_image_alt,
    rule_internal_links,
    rule_orphan_page,
    rule_noindex,
    rule_draft,
    rule_canonical_absolute,
    rule_canonical_valid,
    rule_social_image,
    rule_tags_present,
    rule_sem_tracked,
    rule_software_jsonld,
]


def build_ctx(pages: list[Page], site: str | None = None) -> Ctx:
    """Whole-site state the cross-page rules read."""
    host = urlsplit(site).netloc.lower() if site else None
    titles: dict[str, list[str]] = {}
    descs: dict[str, list[str]] = {}
    inbound: Counter[str] = Counter()
    by_file = {Path(p.path).resolve(): p.url for p in pages}
    for page in pages:
        title = page.frontmatter.title
        desc = page.frontmatter.description
        if title:
            titles.setdefault(title, []).append(page.slug)
        if desc:
            descs.setdefault(desc, []).append(page.slug)
        targets = {_link_target(page, m.group("href"), host, by_file)
                   for m in _LINK.finditer(_body_without_code(page))}
        inbound.update(t for t in targets if t and t != page.url)
    return {
        "titles": titles,
        "descs": descs,
        "files": set(by_file),
        "host": host,
        "urls": {p.url for p in pages},
        "inbound": inbound,
    }
