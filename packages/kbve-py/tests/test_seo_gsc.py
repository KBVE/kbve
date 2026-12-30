"""kbve.seo.gsc against a stand-in for the API."""

import datetime as dt
import json
import sys

import pytest

from kbve.seo import gsc
from kbve.seo.gsc import GscError, Row

DAY = dt.date(2026, 1, 1)


def row(key, clicks=0, impressions=100, position=5.0):
    return Row(keys=[key], clicks=clicks, impressions=impressions, position=position)


def test_fetch_pages_until_a_short_batch(monkeypatch):
    monkeypatch.setattr(gsc, "PAGE_SIZE", 2)
    data = [{"keys": [str(n)], "clicks": 0, "impressions": 1, "position": 1}
            for n in range(5)]
    starts = []

    def call(method, url, body):
        assert method == "POST"
        assert "sc-domain%3Aexample.com/" in url
        starts.append(body["startRow"])
        return {"rows": data[body["startRow"]:body["startRow"] + 2]}

    rows = gsc.fetch(call, "sc-domain:example.com", DAY, DAY, ["page"])
    assert [r.keys[0] for r in rows] == list("01234")
    assert starts == [0, 2, 4]


def test_fetch_accepts_an_answer_with_no_rows():
    assert gsc.fetch(lambda *_: {}, "sc-domain:example.com", DAY, DAY, []) == []


def sites(*entries):
    return lambda *_: {"siteEntry": [
        {"siteUrl": url, "permissionLevel": level} for url, level in entries]}


def test_choose_site_takes_the_only_readable_property():
    call = sites(("sc-domain:a.com", "siteRestrictedUser"),
                 ("sc-domain:b.com", "siteUnverifiedUser"))
    assert gsc.choose_site(call, None) == "sc-domain:a.com"


def test_choose_site_refuses_to_guess():
    with pytest.raises(GscError, match="no property"):
        gsc.choose_site(sites(), None)
    with pytest.raises(GscError, match="--site"):
        gsc.choose_site(sites(("a", "siteOwner"), ("b", "siteOwner")), None)


def test_merge_weights_position_by_impressions():
    merged = gsc.merge([row("a", 1, 100, 10), row("b", 2, 300, 2)], lambda _: "all")
    assert merged == [Row(keys=["all"], clicks=3, impressions=400, position=4)]


def test_section_keeps_the_host():
    assert gsc.section("https://kbve.com/osrs/rune-axe/") == "kbve.com/osrs/"
    assert gsc.section("https://kbve.com/") == "kbve.com/"


def test_near_page_one_keeps_the_band_and_the_floor():
    pages = [row("top", position=3), row("near", position=12),
             row("rare", impressions=5, position=12), row("deep", position=45)]
    assert [r.keys[0] for r in gsc.near_page_one(pages, 50)] == ["near"]


def test_rarely_clicked_compares_with_the_sites_own_page_one():
    pages = [row("good", clicks=10), row("poor", clicks=1),
             row("low", clicks=0, position=20)]
    assert [r.keys[0] for r in gsc.rarely_clicked(pages, 50)] == ["poor"]
    assert gsc.rarely_clicked([], 50) == []


def test_unbranded_drops_the_brand():
    assert gsc.brand_of("sc-domain:kbve.com") == "kbve"
    assert gsc.brand_of("https://www.kbve.com/") == "kbve"
    queries = [row("KBVE arcade"), row("sprite sheet")]
    assert [r.keys[0] for r in gsc.unbranded(queries, "kbve")] == ["sprite sheet"]


def test_main_reports_and_writes_every_row(monkeypatch, tmp_path, capsys):
    def call(method, url, body):
        keys = {"page": "https://kbve.com/osrs/", "query": "rune axe"}
        return {"rows": [{"keys": [keys[d] for d in body["dimensions"]],
                          "clicks": 1, "impressions": 100, "position": 9}]}

    out = tmp_path / "deep" / "gsc.json"
    monkeypatch.setattr(gsc, "connect", lambda _: call)
    monkeypatch.setattr(sys, "argv", [
        "kbve-seo-gsc", "--site", "sc-domain:kbve.com", "--json", str(out)])
    assert gsc.main() == 0
    assert "rune axe <- https://kbve.com/osrs/" in capsys.readouterr().out
    assert len(json.loads(out.read_text())["query_pages"]) == 1


def test_main_names_a_missing_key_file(monkeypatch, tmp_path, capsys):
    pytest.importorskip("google.auth")
    monkeypatch.setattr(sys, "argv", [
        "kbve-seo-gsc", "--key", str(tmp_path / "absent.json")])
    assert gsc.main() == 2
    assert "absent.json" in capsys.readouterr().err
