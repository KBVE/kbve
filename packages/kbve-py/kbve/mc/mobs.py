"""Write ``docs/mc/mobs/<slug>.mdx``: one record per vanilla mob of the release
``apps/mc/server`` runs, facts from minecraft-data and the Minecraft Wiki as it
stood on that release's day.

    kbve-mc-mobs --root .            # write the records
    kbve-mc-mobs --root . --check    # fail if a record would change
"""

from __future__ import annotations

import argparse
import datetime as dt
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from . import infobox as ib
from . import page
from . import wikitext as w
from .page import page_refs, server_version
from .sources import Revision, Sources, default_cache

LIVING = ("hostile", "animal", "passive", "water_creature", "ambient", "mob")
# The wiki's names for a release, as {{upcoming|...}} and {{until|...}} write them.
RELEASE_NAMES = {"1.21.11": ("Mounts of Mayhem",)}
FIELDS = (
    "id", "ref", "slug", "display_name", "kind", "behavior", "max_health", "armor", "attacks",
    "movement_speed", "knockback_resistance", "width", "height", "spawn_biomes", "spawn_egg",
    "drops", "usable_items", "variants", "tags", "about", "faq", "wiki", "data_version",
)
# Written by hand or by the prose pass; a rerun keeps them.
KEPT = ("variants", "about", "faq")


@dataclass
class Resolver:
    """Wiki names to item refs: the ref the name spells, else a unique display name."""

    refs: dict[str, str]
    by_name: dict[str, list[str]] = field(default_factory=dict)

    def __post_init__(self) -> None:
        for ref, name in self.refs.items():
            self.by_name.setdefault(name.lower(), []).append(ref)

    def ref(self, name: str) -> str | None:
        spelled = re.sub(r"[^a-z0-9]+", "_", name.lower().replace("'", "")).strip("_")
        if spelled in self.refs:
            return spelled
        found = self.by_name.get(name.lower(), [])
        return found[0] if len(found) == 1 else None


@dataclass
class Built:
    record: dict[str, Any]
    missing: list[str]


def _span(pair: tuple[float, float] | None) -> dict[str, Any] | None:
    if pair is None:
        return None
    return {"min": ib.number(pair[0]), "max": ib.number(pair[1])}


def build(entity: dict[str, Any], rev: Revision, version: str, release: ib.Release,
          resolver: Resolver, biomes: dict[str, str], fetched_at: str) -> Built:
    box = w.template(rev.content, "Infobox entity") or ""
    p = w.params(box)
    intro = w.first_paragraph(rev.content)
    missing: list[str] = []
    ref = entity["name"]

    rec: dict[str, Any] = {
        "id": entity["id"],
        "ref": ref,
        "slug": ref.replace("_", "-"),
        "display_name": entity["displayName"],
        "kind": ib.kind(p.get("behavior", ""), intro),
    }
    behavior = ib.behavior_text(p.get("behavior", ""), release)
    if behavior:
        rec["behavior"] = behavior
    rec["max_health"] = _span(ib.single_value(p.get("health", ""), release))
    armor = ib.single_value(p.get("armor", ""), release)
    rec["armor"] = ib.number(armor[0]) if armor and armor[0] == armor[1] else None
    rec["attacks"] = [
        {"kind": a.kind, **{d: _span(a.spans[d]) for d in ib.DIFFICULTIES if d in a.spans}}
        for a in ib.attacks(p.get("damage", ""), release)
    ]
    speed = ib.bare_number(p.get("speed", ""), release)
    rec["movement_speed"] = ib.number(speed) if speed is not None else None
    knockback = ib.percent(p.get("knockbackresistance", ""), release)
    rec["knockback_resistance"] = ib.number(knockback) if knockback is not None else None
    rec["width"] = ib.number(entity["width"])
    rec["height"] = ib.number(entity["height"])

    spawn = []
    for name in ib.linked(p.get("spawn", ""), release, ("biomelink",)):
        biome = biomes.get(name.lower())
        if biome:
            spawn.append(biome)
        else:
            missing.append(f"biome {name!r}")
    rec["spawn_biomes"] = spawn

    egg = f"{ref}_spawn_egg"
    rec["spawn_egg"] = egg if egg in resolver.refs else None

    drops = []
    for d in ib.drops(rev.content, release):
        item = resolver.ref(d.name)
        if item is None:
            missing.append(f"drop {d.name!r}")
            continue
        drop: dict[str, Any] = {"ref": item}
        if d.count:
            drop["count"] = _span(d.count)
        if d.condition:
            drop["condition"] = d.condition
        drops.append(drop)
    rec["drops"] = drops

    usable = []
    for name in ib.linked(p.get("usableitems", ""), release, ("drop", "itemlink", "blocklink")):
        item = resolver.ref(name)
        if item is None:
            missing.append(f"usable item {name!r}")
        elif item not in usable:
            usable.append(item)
    rec["usable_items"] = usable

    tags = []
    for name in ib.linked(p.get("mobtype", ""), release, ("entitylink",)):
        tag = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")
        if tag not in tags:
            tags.append(tag)
    rec["tags"] = tags
    rec["wiki"] = {"url": rev.url, "revision_id": rev.revision_id, "fetched_at": fetched_at}
    rec["data_version"] = version

    for key, label in (("max_health", "health"), ("movement_speed", "speed")):
        if rec[key] is None and p.get(label):
            missing.append(f"{label} not stated plainly")
    return Built(rec, missing)


def render(rec: dict[str, Any]) -> str:
    ordered = {k: rec[k] for k in FIELDS if rec.get(k) not in (None, [], {})}
    description = f"Minecraft {rec['display_name']}: vanilla {rec['data_version']} mob record.\n"
    return page.render("mc_mob", "MCMobPanel", ordered, description, "mc-mob")


def existing(path: Path) -> dict[str, Any]:
    return page.existing(path, "mc_mob")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="kbve-mc-mobs", description=__doc__.split("\n\n")[0])
    ap.add_argument("--root", type=Path, default=Path("."), help="workspace root")
    ap.add_argument("--cache", type=Path, default=default_cache())
    ap.add_argument("--offline", action="store_true", help="read only from the cache")
    ap.add_argument("--check", action="store_true", help="write nothing; exit 1 if a record would change")
    ap.add_argument("--only", nargs="*", help="refs to build, default every mob")
    args = ap.parse_args(argv)

    root = args.root.resolve()
    version = server_version(root)
    src = Sources(args.cache, offline=args.offline)
    at = src.release_time(version)
    release = ib.Release(version, RELEASE_NAMES.get(version, ()))
    resolver = Resolver(page_refs(root))
    biomes = {b["displayName"].lower(): b["name"] for b in src.minecraft_data(version, "biomes")}
    entities = [e for e in src.minecraft_data(version, "entities") if e["type"] in LIVING]
    if args.only:
        entities = [e for e in entities if e["name"] in args.only]
    today = dt.date.today().isoformat()
    out_dir = root / "docs/mc/mobs"
    changed, report = [], []

    for entity in sorted(entities, key=lambda e: e["name"]):
        rev = src.wiki_revision(entity["displayName"], at)
        path = out_dir / f"{entity['name'].replace('_', '-')}.mdx"
        old = existing(path)
        wiki = old.get("wiki", {})
        fetched = wiki.get("fetched_at") if wiki.get("revision_id") == rev.revision_id else None
        built = build(entity, rev, version, release, resolver, biomes, fetched or today)
        for key in KEPT:
            if old.get(key):
                built.record[key] = old[key]
        text = render(built.record)
        if built.missing:
            report.append(f"{entity['name']}: " + ", ".join(built.missing))
        if not path.exists() or path.read_text() != text:
            changed.append(path)
            if not args.check:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)

    for line in report:
        print(f"left out  {line}", file=sys.stderr)
    verb = "would change" if args.check else "wrote"
    print(f"{len(entities)} mobs at {version} (wiki as of {at}); {verb} {len(changed)}")
    return 1 if args.check and changed else 0


if __name__ == "__main__":
    raise SystemExit(main())
