"""Search Console performance for a site, ranked into what to improve. Read-only.

    kbve-seo-gsc [--site sc-domain:example.com] [--days 90] [--json out.json]
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import sys
from collections.abc import Callable, Iterable
from pathlib import Path
from typing import Any
from urllib.parse import quote, urlsplit

from pydantic import BaseModel

SCOPE = "https://www.googleapis.com/auth/webmasters.readonly"
API = "https://www.googleapis.com/webmasters/v3/sites"
DEFAULT_KEY = "~/.config/kbve/gsc.json"
PAGE_SIZE = 25_000
# Search Console finalises a day two to three days after it ends.
LAG_DAYS = 3
TIMEOUT = 60

Call = Callable[[str, str, dict[str, Any] | None], dict[str, Any]]


class GscError(Exception):
    """Search Console could not be read."""


class Row(BaseModel):
    keys: list[str]
    clicks: float
    impressions: float
    position: float

    @property
    def ctr(self) -> float:
        return self.clicks / self.impressions if self.impressions else 0.0


def connect(key_file: Path) -> Call:
    """A caller for the API, signed in as the service account in `key_file`."""
    try:
        from google.auth.exceptions import GoogleAuthError
        from google.auth.transport.requests import AuthorizedSession
        from google.oauth2.service_account import Credentials
        from requests import RequestException
    except ImportError as exc:
        raise GscError("needs the gsc extra: pip install 'kbve[gsc]'") from exc

    try:
        credentials = Credentials.from_service_account_file(
            str(key_file), scopes=[SCOPE])
    except (OSError, ValueError) as exc:
        raise GscError(f"cannot use key file {key_file}: {type(exc).__name__}") from exc
    session = AuthorizedSession(credentials)

    def call(method: str, url: str, body: dict[str, Any] | None) -> dict[str, Any]:
        try:
            response = session.request(method, url, json=body, timeout=TIMEOUT)
        except (GoogleAuthError, RequestException) as exc:
            raise GscError(str(exc)) from exc
        if not response.ok:
            try:
                message = response.json()["error"]["message"]
            except (ValueError, KeyError, TypeError):
                message = response.text[:200]
            raise GscError(f"HTTP {response.status_code}: {message}")
        return response.json()

    return call


def choose_site(call: Call, wanted: str | None) -> str:
    """`wanted`, or the only property the account can read."""
    if wanted:
        return wanted
    sites = [s["siteUrl"] for s in call("GET", API, None).get("siteEntry", [])
             if s.get("permissionLevel") != "siteUnverifiedUser"]
    if not sites:
        raise GscError("this account can read no property; add its email in "
                       "Search Console > Settings > Users and permissions")
    if len(sites) > 1:
        raise GscError(f"pass --site, one of: {', '.join(sorted(sites))}")
    return sites[0]


def fetch(call: Call, site: str, start: dt.date, end: dt.date,
          dimensions: list[str]) -> list[Row]:
    """Every row the API will give for these dimensions."""
    url = f"{API}/{quote(site, safe='')}/searchAnalytics/query"
    rows: list[Row] = []
    while True:
        batch = call("POST", url, {
            "startDate": start.isoformat(),
            "endDate": end.isoformat(),
            "dimensions": dimensions,
            "rowLimit": PAGE_SIZE,
            "startRow": len(rows),
        }).get("rows", [])
        rows += [Row(keys=r.get("keys", []), clicks=r["clicks"],
                     impressions=r["impressions"], position=r["position"])
                 for r in batch]
        if len(batch) < PAGE_SIZE:
            return rows


def merge(rows: Iterable[Row], key: Callable[[Row], str]) -> list[Row]:
    """Rows summed under `key`, position weighted by impressions, biggest first."""
    sums: dict[str, list[float]] = {}
    for row in rows:
        total = sums.setdefault(key(row), [0.0, 0.0, 0.0])
        total[0] += row.clicks
        total[1] += row.impressions
        total[2] += row.position * row.impressions
    merged = [Row(keys=[k], clicks=c, impressions=i, position=p / i if i else 0.0)
              for k, (c, i, p) in sums.items()]
    return sorted(merged, key=lambda r: -r.impressions)


def section(url: str) -> str:
    """The host and first path segment a page sits under."""
    parts = urlsplit(url)
    first = parts.path.strip("/").split("/")[0]
    return f"{parts.netloc}/{first}/" if first else f"{parts.netloc}/"


def near_page_one(pages: list[Row], floor: int) -> list[Row]:
    """Pages Google already shows, a little too low to be clicked."""
    return sorted((r for r in pages
                   if 8 <= r.position <= 30 and r.impressions >= floor),
                  key=lambda r: -r.impressions)


def rarely_clicked(pages: list[Row], floor: int) -> list[Row]:
    """Page-one pages clicked under half as often as this site's page one is."""
    first = [r for r in pages if r.position <= 10]
    shown = sum(r.impressions for r in first)
    if not shown:
        return []
    usual = sum(r.clicks for r in first) / shown
    return sorted((r for r in first
                   if r.impressions >= floor and r.ctr < usual / 2),
                  key=lambda r: -r.impressions)


def unbranded(queries: list[Row], brand: str) -> list[Row]:
    """Queries from people who were not already looking for the site."""
    return sorted((r for r in queries if brand.lower() not in r.keys[0].lower()),
                  key=lambda r: -r.impressions)


def brand_of(site: str) -> str:
    host = site.removeprefix("sc-domain:")
    host = urlsplit(host).netloc or host
    return host.removeprefix("www.").split(".")[0]


def table(title: str, rows: list[Row], limit: int) -> None:
    print(f"\n{title} ({len(rows)})")
    if not rows:
        print("  none")
        return
    print(f"  {'impr':>8} {'clicks':>7} {'ctr':>6} {'pos':>5}")
    for r in rows[:limit]:
        print(f"  {r.impressions:>8.0f} {r.clicks:>7.0f} {r.ctr:>6.1%} "
              f"{r.position:>5.1f}  {' <- '.join(r.keys)}")


def positive(text: str) -> int:
    value = int(text)
    if value < 1:
        raise argparse.ArgumentTypeError("must be 1 or more")
    return value


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="kbve-seo-gsc",
        description="Rank a site's Search Console data into what to improve.")
    parser.add_argument("--key", default=os.environ.get("KBVE_GSC_KEY", DEFAULT_KEY),
                        help="service account JSON (default: $KBVE_GSC_KEY or %(default)s)")
    parser.add_argument("--site", default=None,
                        help="property, e.g. sc-domain:example.com")
    parser.add_argument("--days", type=positive, default=90)
    parser.add_argument("--min-impressions", type=positive, default=50)
    parser.add_argument("--limit", type=positive, default=20,
                        help="rows printed per table")
    parser.add_argument("--json", default=None, help="also write every row here")
    args = parser.parse_args()

    end = dt.date.today() - dt.timedelta(days=LAG_DAYS)
    start = end - dt.timedelta(days=args.days - 1)
    try:
        call = connect(Path(args.key).expanduser())
        site = choose_site(call, args.site)
        totals = fetch(call, site, start, end, [])
        pages = fetch(call, site, start, end, ["page"])
        queries = fetch(call, site, start, end, ["query"])
        pairs = fetch(call, site, start, end, ["query", "page"])
    except GscError as exc:
        print(f"kbve-seo-gsc: {exc}", file=sys.stderr)
        return 2

    if args.json:
        out = Path(args.json)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps({
            "site": site, "start": start.isoformat(), "end": end.isoformat(),
            "totals": [r.model_dump() for r in totals],
            "pages": [r.model_dump() for r in pages],
            "queries": [r.model_dump() for r in queries],
            "query_pages": [r.model_dump() for r in pairs],
        }, indent=1), encoding="utf-8")

    print(f"== {site}, {start} to {end} ==")
    for r in totals:
        print(f"clicks {r.clicks:.0f} | impressions {r.impressions:.0f} | "
              f"ctr {r.ctr:.1%} | position {r.position:.1f}")
    table("sections", merge(pages, lambda r: section(r.keys[0])), args.limit)
    table("near page one (position 8-30)",
          near_page_one(pages, args.min_impressions), args.limit)
    table("on page one, rarely clicked",
          rarely_clicked(pages, args.min_impressions), args.limit)
    table("queries without the brand",
          unbranded(queries, brand_of(site)), args.limit)
    table("queries without the brand, by page",
          unbranded(pairs, brand_of(site)), args.limit)
    return 0


if __name__ == "__main__":
    sys.exit(main())
