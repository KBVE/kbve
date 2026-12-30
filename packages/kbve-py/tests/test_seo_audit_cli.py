"""The exit status and report of the kbve-seo-audit command."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from kbve.seo import audit, find_config, load_profiles

# No description, which is an error.
BAD = "---\ntitle: A page search can find\n---\n\nBody.\n"


@pytest.fixture
def run(monkeypatch):
    def go(*argv: object) -> int:
        monkeypatch.setattr("sys.argv", ["kbve-seo-audit", *map(str, argv)])
        return audit.main()
    return go


@pytest.fixture
def content(tmp_path: Path) -> Path:
    (tmp_path / "docs" / "guides").mkdir(parents=True)
    (tmp_path / "docs" / "guides" / "a.mdx").write_text(BAD, encoding="utf-8")
    return tmp_path / "docs"


def rules_found(run, content: Path, tmp_path: Path) -> set[str]:
    out = tmp_path / "seo.json"
    assert run("--content", content, "--report-only", "--json", out) == 0
    pages = json.loads(out.read_text(encoding="utf-8"))["pages"]
    return {f["rule"] for f in pages["/guides/a/"]["findings"]}


def test_an_error_fails_unless_only_reporting(run, content):
    assert run("--content", content) == 1
    assert run("--content", content, "--report-only") == 0


def test_the_report_holds_the_findings_and_makes_its_directory(run, content, tmp_path):
    out = tmp_path / "reports" / "seo.json"
    assert run("--content", content, "--report-only", "--json", out) == 0
    report = json.loads(out.read_text(encoding="utf-8"))
    assert report["summary"]["error"] == 1
    assert report["pages"]["/guides/a/"]["findings"][0]["rule"] == "desc-length"


def test_report_only_still_fails_on_a_missing_directory(run, tmp_path):
    assert run("--content", tmp_path / "gone", "--report-only") == 2


def test_report_only_still_fails_on_a_bad_profile(run, content):
    (content / "seo.toml").write_text("[default]\nnonsense = 1\n", encoding="utf-8")
    assert run("--content", content, "--report-only") == 2


def test_no_pages_is_a_broken_run(run, tmp_path):
    (tmp_path / "empty").mkdir()
    assert run("--content", tmp_path / "empty", "--report-only") == 2


def test_report_only_does_not_swallow_a_crash(run, content, monkeypatch):
    def broken(*_):
        raise RuntimeError("rule")
    monkeypatch.setattr(audit, "RULES", [broken])
    with pytest.raises(RuntimeError):
        run("--content", content, "--report-only")


@pytest.mark.parametrize("key", ["2024", "on", "null", "1.5", "2024-01-01"])
def test_a_key_yaml_does_not_read_as_text_is_no_trouble(run, content, tmp_path, key):
    (content / "guides" / "a.mdx").write_text(
        f"---\ntitle: 1\n{key}: x\n---\n\nBody.\n", encoding="utf-8")
    assert "frontmatter-type" in rules_found(run, content, tmp_path)


@pytest.mark.parametrize("data, rule", [
    pytest.param(b"---\ntitle: caf\xe9\n---\n\nBody.\n", "encoding", id="not UTF-8"),
    pytest.param(b"---\ntitle: [\xe9\n---\n", "encoding", id="not UTF-8 and not YAML"),
    pytest.param(b'---\nx: !!int ""\n---\n', "frontmatter-parse", id="a bad tag"),
    pytest.param(b'---\ncanonical: "\\ud83d"\n---\n', "canonical-absolute", id="half an emoji"),
    pytest.param(b"[x](" + b"../" * 60 + b")\n", "internal-link", id="a link to the root"),
    pytest.param(b"[x](./a\0b)\n", "internal-link", id="a link with a NUL"),
])
def test_what_a_page_holds_is_a_finding_and_not_a_crash(run, content, tmp_path, data, rule):
    (content / "guides" / "a.mdx").write_bytes(data)
    assert rule in rules_found(run, content, tmp_path)


def test_a_symlink_to_nothing_is_a_finding(run, content, tmp_path):
    page = content / "guides" / "a.mdx"
    page.unlink()
    page.symlink_to("gone.mdx")
    assert "unreadable" in rules_found(run, content, tmp_path)


def test_docs_pages_are_checked_for_titles_descriptions_and_duplicates():
    docs = Path(__file__).resolve().parents[3] / "docs"
    if not (docs / "seo.toml").is_file():
        pytest.skip("docs/seo.toml is not in this checkout")
    profile = load_profiles(find_config(docs)).for_collection("guides")
    assert profile.require_title and profile.require_description and profile.check_duplicates


def test_only_the_sections_the_site_mounts_are_audited(run, content, tmp_path):
    (content / "plans").mkdir()
    (content / "plans" / "p.mdx").write_text(BAD, encoding="utf-8")
    (tmp_path / "mounts.mjs").write_text(
        "const SECTION_PREFIXES = [\n\t'guides',\n\t\"blog\",\n];\n", encoding="utf-8")
    (content / "seo.toml").write_text('sections_from = "../mounts.mjs"\n', encoding="utf-8")
    out = tmp_path / "seo.json"
    assert run("--content", content, "--report-only", "--json", out) == 0
    assert set(json.loads(out.read_text(encoding="utf-8"))["pages"]) == {"/guides/a/"}


@pytest.mark.parametrize("toml, mjs", [
    pytest.param('sections_from = "missing.mjs"', None, id="no such file"),
    pytest.param('sections_from = "m.mjs"', "export const X = [];\n", id="no list"),
    pytest.param('sections = ["a"]\nsections_from = "m.mjs"', "const SECTION_PREFIXES = ['a'];",
                 id="both"),
])
def test_a_section_list_that_cannot_be_read_fails_the_run(run, content, tmp_path, toml, mjs):
    if mjs is not None:
        (content / "m.mjs").write_text(mjs, encoding="utf-8")
    (content / "seo.toml").write_text(toml + "\n", encoding="utf-8")
    assert run("--content", content, "--report-only") == 2


def test_docs_audits_what_kbve_com_mounts_and_not_plans():
    docs = Path(__file__).resolve().parents[3] / "docs"
    if not (docs / "seo.toml").is_file():
        pytest.skip("docs/seo.toml is not in this checkout")
    sections = load_profiles(find_config(docs)).sections
    assert sections and "journal" in sections and "plans" not in sections
