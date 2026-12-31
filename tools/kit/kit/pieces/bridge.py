"""The bridges a way crosses water on, one set of pieces for each bridge row
in docs/mapdb, its parapet as high as its row says. The stone kind's deck,
rails and arches are the city's; what it lacks, and every piece of the
others, is here. A deck is a tile piece, a side or an abutment an edge
piece, a post a point piece under a side. A drawbridge's row draws its leaf
up on chains: its deck is a leaf bound in iron, and a link of its chain is a
point piece the game lays along the chain's line as the leaf moves."""

import glob
import os
import re

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403
from ..sizing import ROOT
from .city import CITY, RIVER


def rows():
    """Each bridge row's `bridge:` block, read by hand: Blender's Python has
    no yaml, and the block is flat `key: value` lines."""
    out = {}
    for path in sorted(glob.glob(os.path.join(ROOT, "docs", "mapdb", "*.mdx"))):
        m = re.match(r"---\n(.*?)\n---", open(path).read(), re.S)
        block = m and re.search(r"^bridge:\n((?:[ \t]+.*\n?)*)", m.group(1), re.M)
        if not block:
            continue
        ref = re.search(r'^ref:\s*"?([^"\n]+)"?', m.group(1), re.M).group(1)
        out[ref] = {k: v.strip().strip("'\"") for k, v in re.findall(r"^\s+(\w+):\s*(.*)$", block.group(1), re.M)}
    return out


def leaf(name):
    """A drawbridge's leaf: oak planks across it, bound by two iron straps
    from the hinge to the chains."""
    parts = [box(name, (-0.5, -0.5, -0.16), (0.5, 0.5, -0.04), WOOD)]
    for j in range(4):
        y0 = -0.5 + j * 0.25
        parts.append(box(f"{name}.{j}", (-0.5, y0 + 0.01, -0.04), (0.5, y0 + 0.24, 0.0), BOARD))
    for s in (-1, 1):
        parts.append(box(f"{name}.strap{s}", (s * 0.3 - 0.04, -0.5, 0.0), (s * 0.3 + 0.04, 0.5, 0.02), IRON))
    return parts


def chain(name):
    """A run of a drawbridge's chain, half a tile of iron links standing on
    end: laid link after link along the chain's line."""
    parts = []
    for k in range(3):
        z0 = k * 0.16
        turned = k % 2 == 1
        w, d = (0.02, 0.07) if turned else (0.07, 0.02)
        parts.append(box(f"{name}.{k}a", (-w, -d, z0), (w, d, z0 + 0.03), IRON))
        parts.append(box(f"{name}.{k}b", (-w, -d, z0 + 0.13), (w, d, z0 + 0.16), IRON))
        side = (0.05, 0.0) if not turned else (0.0, 0.05)
        for s in (-1, 1):
            cx, cy = side[0] * s, side[1] * s
            parts.append(box(f"{name}.{k}s{s}", (cx - 0.015, cy - 0.015, z0), (cx + 0.015, cy + 0.015, z0 + 0.16), IRON))
    return parts


def deck(name, material):
    if material == "stone":
        return CITY["bridge_deck"]()
    if material == "timber":
        parts = [box(name, (-0.5, -0.5, -0.14), (0.5, 0.5, -0.06), WOOD)]
        for j in range(4):
            y0 = -0.5 + j * 0.25
            parts.append(box(f"{name}.{j}", (-0.5, y0 + 0.01, -0.06), (0.5, y0 + 0.24, 0.0), BOARD))
        return parts
    parts = [box(f"{name}.joist{s}", (-0.5, s * 0.3 - 0.04, -0.18), (0.5, s * 0.3 + 0.04, -0.08), WOOD) for s in (-1, 1)]
    for j in range(5):
        x0 = -0.5 + j * 0.2
        parts.append(box(f"{name}.{j}", (x0 + 0.02, -0.5, -0.08), (x0 + 0.17, 0.5, 0.0), BOARD))
    return parts


def side(name, axis, material, height):
    if material == "stone":
        return [cbox(name, axis, -0.5, 0.5, -0.15, 0.15, 0, height, STONE),
                cbox(f"{name}.cope", axis, -0.5, 0.5, -0.19, 0.19, height, height + 0.08, ASHLAR)]
    if material == "timber":
        return [cbox(f"{name}.post", axis, -0.08, 0.08, -0.08, 0.08, 0, height + 0.06, WOOD),
                cbox(name, axis, -0.5, 0.5, -0.05, 0.05, height - 0.1, height, WOOD),
                cbox(f"{name}.mid", axis, -0.5, 0.5, -0.04, 0.04, height / 2 - 0.04, height / 2 + 0.04, WOOD),
                cbox(f"{name}.kerb", axis, -0.5, 0.5, -0.07, 0.07, 0, 0.12, BOARD)]
    return [cbox(f"{name}.post", axis, -0.04, 0.04, -0.04, 0.04, -0.1, height, WOOD),
            cbox(name, axis, -0.5, 0.5, -0.025, 0.025, height - 0.06, height, WOOD)]


def abutment(name, axis, material):
    if material == "plank":
        return [cbox(name, axis, -0.5, 0.5, -0.3, 0.3, -0.25, 0.0, WOOD)]
    stone = STONE if material == "stone" else COBBLE_STONE
    return [cbox(name, axis, -0.5, 0.5, -0.35, 0.35, -RIVER, 0.0, stone),
            cbox(f"{name}.cope", axis, -0.5, 0.5, -0.38, 0.38, -0.1, 0.0, ASHLAR)]


def post(name, material):
    if material == "timber":
        legs = [cbox(f"{name}.leg{s}", "y", -0.07, 0.07, s * 0.3 - 0.07, s * 0.3 + 0.07, 0, RIVER - 0.14, WOOD) for s in (-1, 1)]
        return legs + [cbox(f"{name}.cap", "y", -0.09, 0.09, -0.45, 0.45, RIVER - 0.28, RIVER - 0.14, WOOD),
                       cbox(f"{name}.brace", "y", -0.03, 0.03, -0.3, 0.3, 0.4, 0.5, WOOD)]
    return [cyl(name, 0.06, 0, RIVER - 0.08, WOOD)]


BRIDGE = {}
BRIDGE_FLAT = []
for ref, b in rows().items():
    height = float(b["parapet_height"])
    if b.get("chain"):
        BRIDGE[b["deck"]] = lambda b=b: leaf(b["deck"])
        BRIDGE_FLAT.append(b["deck"])
        BRIDGE[b["chain"]] = lambda b=b: chain(b["chain"])
    elif b["deck"] not in CITY:
        BRIDGE[b["deck"]] = lambda b=b: deck(b["deck"], b["deck_material"])
        BRIDGE_FLAT.append(b["deck"])
    for ax in ("x", "y"):
        if f"{b['side']}_{ax}" not in CITY:
            BRIDGE[f"{b['side']}_{ax}"] = lambda b=b, ax=ax, h=height: side(f"{b['side']}_{ax}", ax, b["side_material"], h)
        BRIDGE[f"{b['abutment']}_{ax}"] = lambda b=b, ax=ax: abutment(f"{b['abutment']}_{ax}", ax, b["side_material"])
    if b.get("post"):
        BRIDGE[b["post"]] = lambda b=b: post(b["post"], b["side_material"])
