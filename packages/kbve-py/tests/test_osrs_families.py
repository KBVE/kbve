import json

import pytest
import yaml

from kbve.osrs.families import family_of, main, resolve


def page(name, slug, item_id, extra=""):
    return f"""---
title: {name} | OSRS Price Data
osrs:
  id: {item_id}
  name: {name}
  slug: {slug}
  members: true
  icon: {name}.png
  value: 10
  lowalch: 4
  highalch: 6
{extra}  mdx_version: 3
---

body
"""


def osrs_of(path):
    return yaml.safe_load(path.read_text().split("---")[1])["osrs"]


@pytest.fixture
def repo(tmp_path):
    (tmp_path / "docs" / "osrs").mkdir(parents=True)
    return tmp_path


def put(repo, slug, text):
    (repo / "docs" / "osrs" / f"{slug}.mdx").write_text(text)


def test_suffixes_name_the_family_and_kind():
    assert family_of("Abyssal dagger (p++)") == ("Abyssal dagger", "poison", None)
    assert family_of("Agility mix(2)") == ("Agility mix", "dose", 2)
    assert family_of("Bryophyta's staff (uncharged)") == ("Bryophyta's staff", "charged", None)
    assert family_of("Dharok's helm 75") == ("Dharok's helm", "degraded", None)
    assert family_of("Rune 2h sword") == ("Rune 2h sword", "base", None)


def test_a_new_member_keeps_the_members_already_pruned(repo):
    put(repo, "dagger", page("Dagger", "dagger", 1))
    put(repo, "dagger-p", page("Dagger (p)", "dagger", 2))
    assert main(["--root", str(repo), "--write"]) == 0
    assert main(["--root", str(repo), "--prune-members"]) == 0
    assert not (repo / "docs" / "osrs" / "dagger-p.mdx").exists()

    put(repo, "dagger-p-3", page("Dagger (p+)", "dagger", 3))
    assert main(["--root", str(repo), "--write"]) == 0

    roster = osrs_of(repo / "docs" / "osrs" / "dagger.mdx")["family"]["members"]
    assert [m["slug"] for m in roster] == ["dagger", "dagger-p", "dagger-p-3"]
    assert osrs_of(repo / "docs" / "osrs" / "dagger-p-3.mdx")["canonical"] == "https://kbve.com/osrs/dagger/"


def test_write_twice_is_write_once(repo):
    put(repo, "dagger", page("Dagger", "dagger", 1))
    put(repo, "dagger-p", page("Dagger (p)", "dagger", 2))
    main(["--root", str(repo), "--write"])
    once = (repo / "docs" / "osrs" / "dagger.mdx").read_text()
    main(["--root", str(repo), "--write"])
    assert (repo / "docs" / "osrs" / "dagger.mdx").read_text() == once


def test_the_redirect_table_is_never_shrunk_without_merge(repo):
    put(repo, "dagger", page("Dagger", "dagger", 1))
    put(repo, "dagger-p", page("Dagger (p)", "dagger", 2))
    table = repo / "redirects.json"
    table.write_text(json.dumps({"routes": [["/osrs/gone", "/osrs/elsewhere/"]]}))

    with pytest.raises(SystemExit, match="--merge"):
        main(["--root", str(repo), "--redirect-json", str(table)])

    main(["--root", str(repo), "--redirect-json", str(table), "--merge"])
    routes = dict(json.loads(table.read_text())["routes"])
    assert routes == {
        "/osrs/dagger-p": "/osrs/dagger/",
        "/osrs/dagger-p/": "/osrs/dagger/",
        "/osrs/gone": "/osrs/elsewhere/",
    }


def test_a_dose_family_without_a_base_page_gets_no_redirect(repo):
    put(repo, "agility-mix-1", page("Agility mix(1)", "agility-mix", 1))
    put(repo, "agility-mix-2", page("Agility mix(2)", "agility-mix", 2))
    result = resolve(str(repo / "docs" / "osrs"))
    fam = result["families"][0]
    assert fam["family_slug"] == "agility-mix" and not fam["has_base_item"]

    main(["--root", str(repo), "--scaffold-base-pages", "--today", "2026-12-17"])
    base = osrs_of(repo / "docs" / "osrs" / "agility-mix.mdx")
    assert base["name"] == "Agility mix" and base["mdx_version"] == 4
