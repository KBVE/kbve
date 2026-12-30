"""Tests for kbve.seo.stamp."""

from __future__ import annotations

import sys
import textwrap
from pathlib import Path

from kbve.seo import ProfileSet, SeoProfile, iter_pages
from kbve.seo import stamp as stamp_mod
from kbve.seo.stamp import set_field, stamp

DESC = "d" * 80


def write(path: Path, text: str) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(text).lstrip(), encoding="utf-8")
    return path


def good(path: Path, extra: str = "", body: str = "Body copy.") -> Path:
    return write(path, f"---\ntitle: A title that is long enough\n"
                       f"description: {DESC}\n{extra}---\n{body}\n")


def run(tmp_path: Path, profiles: ProfileSet, site: str | None = None):
    return stamp(list(iter_pages(tmp_path)), profiles, site)


SEM = ProfileSet(default=SeoProfile(require_sem=True))


# ── set_field ────────────────────────────────────────────────────────

def test_set_field_replaces_the_value_and_its_continuation_lines():
    text = "---\ntitle: T\nsem: >-\n  2\ntags:\n  - a\n---\nbody\n"
    assert set_field(text, "sem", "1") == "---\ntitle: T\nsem: 1\ntags:\n  - a\n---\nbody\n"


def test_set_field_appends_an_absent_key():
    assert set_field("---\ntitle: T\n---\n", "sem", "1") == "---\ntitle: T\nsem: 1\n---\n"


def test_set_field_drops_a_repeated_key():
    """YAML keeps the last of a repeated key, so a first-only edit would not take."""
    text = "---\nnoindex: false\nx: 1\nnoindex: false\n---\n"
    assert set_field(text, "noindex", "true") == "---\nnoindex: true\nx: 1\n---\n"


def test_set_field_leaves_a_page_without_frontmatter_alone():
    assert set_field("just a body\n", "sem", "1") == "just a body\n"


# ── stamp ────────────────────────────────────────────────────────────

def test_sem_is_only_stamped_where_the_profile_asks(tmp_path):
    good(tmp_path / "docs" / "a.mdx")
    assert run(tmp_path, ProfileSet()) == {}
    assert "sem: 1" in run(tmp_path, SEM)[str(tmp_path / "docs" / "a.mdx")][1]


def test_sem_is_not_stamped_on_a_page_with_an_error(tmp_path):
    write(tmp_path / "docs" / "a.mdx", "---\ntitle: A title that is long enough\n---\nx\n")
    assert run(tmp_path, SEM) == {}


def test_a_thin_page_gets_noindex_and_then_sem(tmp_path):
    """The missing description stops mattering once the page is noindex."""
    path = write(tmp_path / "docs" / "a.mdx", "---\ntitle: A title that is long enough\n---\nx\n")
    profiles = ProfileSet(default=SeoProfile(require_sem=True, body_min_chars=100))
    _, new = run(tmp_path, profiles)[str(path)]
    assert new == "---\ntitle: A title that is long enough\nnoindex: true\nsem: 1\n---\nx\n"


def test_a_relative_canonical_is_made_absolute_only_with_a_site(tmp_path):
    path = good(tmp_path / "docs" / "a.mdx", extra="canonical: /docs/b/\n")
    good(tmp_path / "docs" / "b.mdx", extra="canonical: //cdn.example.com/b/\n")
    assert run(tmp_path, ProfileSet()) == {}
    changes = run(tmp_path, ProfileSet(), site="https://example.com/")
    assert list(changes) == [str(path)]
    assert 'canonical: "https://example.com/docs/b/"' in changes[str(path)][1]


def test_unparseable_frontmatter_is_left_alone(tmp_path):
    write(tmp_path / "docs" / "a.mdx", "---\ntitle: [unclosed\n---\nx\n")
    assert run(tmp_path, SEM) == {}


# ── the command line ─────────────────────────────────────────────────

def _cli(monkeypatch, argv):
    monkeypatch.setattr(sys, "argv", ["kbve-seo-stamp", *argv])
    return stamp_mod.main()


def test_cli_is_a_dry_run_by_default(monkeypatch, tmp_path, capsys):
    path = good(tmp_path / "docs" / "a.mdx")
    write(tmp_path / "seo.toml", "[default]\nrequire_sem = true\n")
    before = path.read_text()
    assert _cli(monkeypatch, ["--content", str(tmp_path)]) == 0
    assert path.read_text() == before
    captured = capsys.readouterr()
    assert "+sem: 1" in captured.out
    assert "would stamp 1 pages" in captured.err


def test_cli_write_is_a_no_op_the_second_time(monkeypatch, tmp_path, capsys):
    path = write(tmp_path / "docs" / "a.mdx",
                 "---\ntitle: A title that is long enough\ncanonical: /x/\n---\nx\n")
    write(tmp_path / "seo.toml", "[default]\nrequire_sem = true\nbody_min_chars = 100\n")
    argv = ["--content", str(tmp_path), "--site", "https://example.com", "--write"]
    assert _cli(monkeypatch, argv) == 0
    once = path.read_text()
    assert "sem: 1" in once and "noindex: true" in once
    capsys.readouterr()
    assert _cli(monkeypatch, argv) == 0
    assert path.read_text() == once
    assert "stamped 0 pages" in capsys.readouterr().err


def test_cli_refuses_a_site_that_is_not_a_url(monkeypatch, tmp_path, capsys):
    good(tmp_path / "docs" / "a.mdx")
    assert _cli(monkeypatch, ["--content", str(tmp_path), "--site", "example.com"]) == 2
    assert "--site" in capsys.readouterr().err
