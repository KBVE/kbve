"""Plans read out of docs/mapdb, the rows being the truth: every row with a
`layout:` as the plan dict `rules` and `building` work on."""

import glob
import os
import re

import yaml

from .sizing import ROOT

MAPDB = os.path.join(ROOT, "docs", "mapdb")
ITEMDB = os.path.join(ROOT, "docs", "itemdb")
# A tile out from the wall each turn backs onto: north, east, south, west.
AWAY = [(0, -1), (-1, 0), (0, 1), (1, 0)]
SIDE = {"north": "North", "east": "East", "south": "South", "west": "West"}
GAP = {"door": "Door", "window": "Window", "shop_window": "Shop", "lancet": "Lancet", "open_bay": "Open",
       "double_door": "Double", "arch": "Arch", "slit": "Slit", "great_arch": "GreatArch"}
WALL = {"stone": "st", "timber_frame": "tf"}


def front(path):
    text = open(path).read()
    m = re.match(r"---\n(.*?)\n---", text, re.S)
    return yaml.safe_load(m.group(1)) if m else {}


def tails():
    """Each two-tile piece's first by name, with its second and where that is
    laid, from the itemdb rows: a row writes a bed once, at its head."""
    out = {}
    for path in glob.glob(os.path.join(ITEMDB, "*.mdx")):
        row = front(path)
        place = row.get("place") if isinstance(row, dict) else None
        for turn, (first, tail) in enumerate(zip((place or {}).get("turned", []), (place or {}).get("tail", []))):
            out[first] = (tail, AWAY[turn])
    return out


TAILS = tails()


def furnished(lay):
    out = [dict(storey=f["storey"], piece=f["piece"], x=f["x"], y=f["y"]) for f in lay.get("furnish", [])]
    for f in list(out):
        if f["piece"] in TAILS:
            tail, (dx, dy) = TAILS[f["piece"]]
            out.append(dict(storey=f["storey"], piece=tail, x=f["x"] + dx, y=f["y"] + dy))
    return out


def room(r):
    out = dict(storey=r["storey"], purpose=r["purpose"].capitalize(), x=r["x"], y=r["y"], w=r["w"], d=r["d"])
    if r.get("height", 1) != 1:
        out["height"] = r["height"]
    return out


def plan(ref, lay):
    rooms = [room(r) for r in lay["rooms"]]
    ground = [r for r in rooms if r["storey"] == 0]
    out = dict(
        name=ref,
        rooms=rooms,
        openings=[dict(storey=o["storey"], x=o["x"], y=o["y"], side=SIDE[o["side"]], gap=GAP[o["gap"]]) for o in lay.get("openings", [])],
        stairs=[stair(ref, s) for s in lay.get("stairs", [])],
        walls=[WALL[w] for w in lay["walls"]],
        roof=lay["roof"].get("material"),
        ridge=str(lay["roof"].get("ridge", "x")),
        furnish=furnished(lay),
        outside=[dict(piece=o["piece"], x=float(o["x"]), y=float(o["y"]), **({"z": float(o["z"])} if "z" in o else {}))
                 for o in lay.get("outside", [])],
        size=[max(r["x"] + r["w"] for r in ground), max(r["y"] + r["d"] for r in ground)],
    )
    if "roof_sections" in lay:
        out["roofs"] = [section(r) for r in lay["roof_sections"]]
    elif lay["roof"].get("shape") == "flat":
        out["roofs"] = []
    if lay.get("walk_doors"):
        out["walk_doors"] = True
    return out


def stair(ref, s):
    """A flight as its row spells it, refusing what only the registry resolves."""
    if "along" in s:
        raise ValueError(f"{ref}: a stair placed by `along` needs its x, y and climbs spelled for the kit")
    if "wide" not in s:
        raise ValueError(f"{ref}: a stair needs its `wide` spelled for the kit")
    if s.get("kind", "straight") != "straight":
        raise ValueError(f"{ref}: a {s['kind']} stair is not drawn in the kit")
    return {"from": s["from"], "foot": [s["x"], s["y"]], "climbs": SIDE[s["climbs"]], "wide": s["wide"]}


def section(r):
    out = dict(x=r["x"], y=r["y"], w=r["w"], d=r["d"], top=r["storey"], shape=r["shape"], material=r.get("material"))
    if "ridge" in r:
        out["ridge"] = str(r["ridge"])
    if "face" in r:
        out["face"] = SIDE[r["face"]]
    return out


def plans():
    out = {}
    for path in sorted(glob.glob(os.path.join(MAPDB, "*.mdx"))):
        row = front(path)
        if isinstance(row, dict) and row.get("building_layout"):
            out[row.get("ref") or os.path.basename(path)[:-4]] = plan(row.get("ref"), row["building_layout"])
    return out
