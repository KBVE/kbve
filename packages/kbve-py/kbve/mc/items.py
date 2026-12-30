"""Write a record for each game id of the server's release that has no item or
block page: ``docs/mc/blocks/<slug>.mdx`` when the id is a block,
``docs/mc/items/<slug>.mdx`` otherwise. Pages that exist are left alone.

    kbve-mc-items --root .            # write the missing records
    kbve-mc-items --root . --check    # fail if a record is missing or would change
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path
from typing import Any

from . import infobox as ib
from . import page
from . import wikitext as w
from .mobs import RELEASE_NAMES
from .sources import Revision, Sources, default_cache

ITEM_FIELDS = (
    "id", "ref", "slug", "content_rev", "display_name", "category", "rarity", "stack_size",
    "max_durability", "tier", "equipment", "damage", "food", "enchants", "tags", "about", "faq",
    "data_version",
)
BLOCK_FIELDS = (
    "id", "ref", "slug", "content_rev", "display_name", "material", "hardness", "blast_resistance",
    "best_tool", "required_tool_tier", "light_emission", "light_opacity", "transparent", "placeable",
    "solid", "diggable", "drops", "tags", "about", "faq", "data_version",
)
KEPT = ("about", "faq", "content_rev")
TIERS = ("wooden", "stone", "golden", "iron", "diamond", "netherite", "leather", "chainmail", "turtle", "copper")
SLOTS = {"helmet": "head", "chestplate": "chest", "leggings": "legs", "boots": "feet"}
# The pickaxe a block needs, on the scale the block records use (iron ore 2, diamond ore 3, obsidian 4).
HARVEST_TIER = {"wooden": 1, "golden": 1, "stone": 2, "copper": 2, "iron": 3, "diamond": 4, "netherite": 5}
_JEBE = re.compile(r"\{\{\s*jebe\s*\|((?:[^{}]|\{\{[^{}]*\}\})*?)\|(?:[^{}]|\{\{[^{}]*\}\})*\}\}", re.IGNORECASE)


def category(ref: str) -> str:
    if ref.endswith("_spawn_egg"):
        return "spawn_egg"
    if ref.startswith("music_disc_"):
        return "music"
    if ref.endswith(("_sword", "_spear")) or ref in ("crossbow", "tipped_arrow"):
        return "weapon"
    if ref.endswith(("_pickaxe", "_axe", "_shovel", "_hoe")) or ref in ("compass", "recovery_compass", "clock"):
        return "tool"
    if ref.endswith(("_helmet", "_chestplate", "_leggings", "_boots", "_horse_armor", "_nautilus_armor")):
        return "armor"
    if ref == "shield":
        return "armor"
    if ref.endswith("_harness"):
        return "transport"
    if ref.endswith(("_nugget", "_ingot")):
        return "material"
    return "misc"


def tier(ref: str) -> str | None:
    head = ref.split("_", 1)[0]
    return head if head in TIERS and "_" in ref else None


def java(text: str) -> str:
    """``{{jebe|java|bedrock}}`` to its Java half."""
    return _JEBE.sub(lambda m: m.group(1), text)


def _number(text: str, release: ib.Release) -> float | None:
    value = ib.bare_number(java(text), release)
    if value is None:
        hp = ib.single_value(java(text), release)
        value = hp[0] if hp and hp[0] == hp[1] else None
    if value is None:
        m = re.fullmatch(r"\s*([0-9.]+)\s*\([^()]*\)\s*", w.plain(java(text)))
        value = float(m.group(1)) if m else None
    return value


def stat(p: dict[str, str], key: str, release: ib.Release) -> float | None:
    """An infobox stat, from ``key`` or the page's ``keycustom`` form."""
    value = _number(p.get(key, ""), release)
    return value if value is not None else _number(p.get(f"{key}custom", ""), release)


def labelled(text: str, name: str, release: ib.Release) -> str:
    """One value, or bold-labelled lines: the value whose label names ``name``,
    else the one labelled "all others"."""
    values: dict[str, str] = {}
    label = ""
    for ln in ib.java_lines(text, release):
        m = re.match(r"^'''(.+?)'''\s*(.*)$", ln)
        if m:
            label, ln = w.plain(m.group(1)).strip().rstrip(":").strip().lower(), m.group(2)
        value = w.plain(ln).strip().lower()
        if value and label not in values:
            values[label] = value
    if list(values) == [""]:
        return values[""]
    for key, value in values.items():
        if name.lower() in [k.strip() for k in key.split(",")]:
            return value
    return values.get("all others", "")


def build_item(item: dict[str, Any], rev: Revision | None, enchants: list[dict[str, Any]],
               foods: dict[str, dict[str, Any]], release: ib.Release) -> dict[str, Any]:
    ref = item["name"]
    p = w.params(w.template(rev.content, "Infobox item") or "") if rev else {}
    name = item["displayName"]
    if ref.startswith("music_disc_") and name == "Music Disc":
        name = "Music Disc — " + ref.removeprefix("music_disc_").replace("_", " ").title()
    rec: dict[str, Any] = {
        "id": item["id"], "ref": ref, "slug": ref.replace("_", "-"), "content_rev": 0,
        "display_name": name, "category": category(ref), "rarity": "common",
        "stack_size": item["stackSize"],
    }
    rarity = labelled(p.get("rarity", ""), name.split("—")[-1].strip(), release)
    if rarity in ("common", "uncommon", "rare", "epic"):
        rec["rarity"] = rarity
    if item.get("maxDurability"):
        rec["max_durability"] = item["maxDurability"]
    rec["tier"] = tier(ref)

    suffix = ref.rsplit("_", 1)[-1]
    armor = stat(p, "armor", release)
    if suffix in SLOTS or ref == "shield" or ref.endswith(("_horse_armor", "_nautilus_armor")):
        rec["equipment"] = {
            "slot": SLOTS.get(suffix, "offhand" if ref == "shield" else ""),
            "armor_points": int(armor or 0),
            "toughness": int(stat(p, "armortoughness", release) or 0),
            "knockback_resistance": int(stat(p, "knockbackresistance", release) or 0),
        }
    attack = stat(p, "attackdamage", release)
    speed = stat(p, "attackspeed", release)
    if attack is not None and speed is not None:
        rec["damage"] = {"attack_damage": ib.number(attack), "attack_speed": ib.number(speed)}
    food = foods.get(ref)
    if food:
        rec["category"] = "food"
        rec["food"] = {"nutrition": int(food["foodPoints"]), "saturation": ib.number(round(food["saturation"], 2)),
                       "eatable": "always" if ref in ("enchanted_golden_apple", "golden_apple") else "when_hungry"}
    cats = set(item.get("enchantCategories") or ())
    allowed = [e["name"] for e in enchants if e["category"] in cats]
    if allowed:
        rec["enchants"] = {"allowed": allowed}
    rec["tags"] = []
    return rec


def material(block: dict[str, Any]) -> str:
    ref = block["name"]
    if any(k in ref for k in ("copper", "iron", "chain", "bars", "lantern", "lightning_rod")):
        return "metal"
    if "shelf" in ref:
        return "wood"
    return "misc"


def build_block(block: dict[str, Any], item_names: dict[int, str]) -> dict[str, Any]:
    ref = block["name"]
    tool = (block.get("material") or "").removeprefix("mineable/")
    harvest = [item_names.get(int(i), "") for i in (block.get("harvestTools") or {})]
    if tool not in ("pickaxe", "axe", "shovel", "hoe", "shears", "sword"):
        kinds = {h.rsplit("_", 1)[-1] for h in harvest}
        tool = kinds.pop() if len(kinds) == 1 else "hand"
    tiers = [HARVEST_TIER.get(h.split("_")[0], 0) for h in harvest]
    drops = [{"ref": item_names[d], "qty_min": 1, "qty_max": 1, "silk_touch_only": False,
              "affected_by_fortune": False} for d in block.get("drops", []) if d in item_names]
    return {
        "id": block["id"], "ref": ref, "slug": ref.replace("_", "-"), "content_rev": 0,
        "display_name": block["displayName"], "material": material(block),
        "hardness": ib.number(block["hardness"]), "blast_resistance": ib.number(block["resistance"]),
        "best_tool": tool, "required_tool_tier": min(tiers) if tiers else 0,
        "light_emission": block.get("emitLight", 0), "light_opacity": block.get("filterLight", 15),
        "transparent": bool(block.get("transparent")), "placeable": True,
        "solid": block.get("boundingBox") == "block", "diggable": bool(block.get("diggable", True)),
        "drops": drops, "tags": [f"{tool}_mineable"] if tool != "hand" else [],
    }


def wiki_page(src: Sources, at: str, names: list[str]) -> Revision | None:
    for name in names:
        try:
            return src.wiki_revision(name, at)
        except LookupError:
            continue
    return None


def render(rec: dict[str, Any], block: bool) -> str:
    fields = BLOCK_FIELDS if block else ITEM_FIELDS
    ordered = {k: rec[k] for k in fields if k in rec and rec[k] is not None}
    kind = "block" if block else "item"
    description = f"Minecraft {rec['display_name']}: vanilla {rec['data_version']} {kind} record.\n"
    if block:
        return page.render("mc_block", "MCBlockPanel", ordered, description, "mc-block")
    return page.render("mc_item", "MCItemPanel", ordered, description, "mc-item")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="kbve-mc-items", description=__doc__.split("\n\n")[0])
    ap.add_argument("--root", type=Path, default=Path("."), help="workspace root")
    ap.add_argument("--cache", type=Path, default=default_cache())
    ap.add_argument("--offline", action="store_true", help="read only from the cache")
    ap.add_argument("--check", action="store_true", help="write nothing; exit 1 if a record would change")
    ap.add_argument("--only", nargs="*", help="refs to build, default every id without a page")
    args = ap.parse_args(argv)

    root = args.root.resolve()
    version = page.server_version(root)
    src = Sources(args.cache, offline=args.offline)
    at = src.release_time(version)
    release = ib.Release(version, RELEASE_NAMES.get(version, ()))
    items = src.minecraft_data(version, "items")
    blocks = {b["name"]: b for b in src.minecraft_data(version, "blocks")}
    enchants = src.minecraft_data(version, "enchantments")
    foods = {f["name"]: f for f in src.minecraft_data(version, "foods")}
    item_names = {i["id"]: i["name"] for i in items}

    paged = page.page_refs(root)
    generated = {}
    for sub, key in (("items", "mc_item"), ("blocks", "mc_block")):
        for path in (root / "docs/mc" / sub).glob("*.mdx"):
            rec = page.existing(path, key)
            if rec.get("data_version") == version and rec.get("ref"):
                generated[rec["ref"]] = path
    wanted = [i for i in items if i["name"] not in paged or i["name"] in generated]
    if args.only:
        wanted = [i for i in wanted if i["name"] in args.only]

    changed = []
    for item in wanted:
        ref = item["name"]
        block = blocks.get(ref)
        sub = "blocks" if block else "items"
        path = root / "docs/mc" / sub / f"{ref.replace('_', '-')}.mdx"
        if block:
            rec = build_block(block, item_names)
        else:
            title = ref.replace("_", " ").capitalize()
            rev = wiki_page(src, at, [item["displayName"], title])
            rec = build_item(item, rev, enchants, foods, release)
        rec["data_version"] = version
        old = page.existing(path, "mc_block" if block else "mc_item")
        for key in KEPT:
            if old.get(key):
                rec[key] = old[key]
        text = render(rec, bool(block))
        if not path.exists() or path.read_text() != text:
            changed.append(path)
            if not args.check:
                path.write_text(text)

    verb = "would change" if args.check else "wrote"
    print(f"{len(wanted)} ids without a page at {version}; {verb} {len(changed)}", file=sys.stderr)
    return 1 if args.check and changed else 0


if __name__ == "__main__":
    raise SystemExit(main())
