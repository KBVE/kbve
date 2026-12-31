# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow", "pyyaml"]
# ///
"""Pack every itemdb row's picture into one atlas the game draws a bag's
squares from.

    uv run --script apps/rareicon/game/tools/pack_icons.py

Each `docs/itemdb` row's `img` names a picture under the website's
`apps/kbve/web/public`. Each is brought to one cell -- whole multiples up or
down, nearest neighbour, so a pixel stays a pixel -- and laid in rows of one
atlas. Writes `assets/items/icons.png` and `icons.icons`, each row's ref to its
cell. A row whose picture is missing is said, and left out.

A relic's sprite, `assets/relics/<item ref>.png` from `relic-art`, is its
picture whatever its row's `img` says. Relics take the cells after every other
row's rather than their place in the sort, so painting one never moves another
item's cell.
"""

import json
import os
import sys

import yaml
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "..", ".."))
ROWS = os.path.join(ROOT, "docs", "itemdb")
PUBLIC = os.path.join(ROOT, "apps", "kbve", "web", "public")
OUT = os.path.join(ROOT, "apps", "rareicon", "game", "assets", "items")
RELICS = os.path.join(ROOT, "apps", "rareicon", "game", "assets", "relics")

CELL = 64
ACROSS = 16


def front(path):
    text = open(path, encoding="utf-8").read()
    if not text.startswith("---"):
        return {}
    return yaml.safe_load(text.split("---", 2)[1]) or {}


def to_cell(picture):
    """Whole multiples to the cell, nearest neighbour; anything that does not
    divide evenly is fitted inside it and centred."""
    w, h = picture.size
    side = max(w, h)
    if CELL % side == 0:
        scale = CELL // side
        picture = picture.resize((w * scale, h * scale), Image.NEAREST)
    elif side % CELL == 0:
        down = side // CELL
        picture = picture.resize((w // down, h // down), Image.NEAREST)
    else:
        fit = CELL / side
        picture = picture.resize((max(1, round(w * fit)), max(1, round(h * fit))), Image.NEAREST)
    cell = Image.new("RGBA", (CELL, CELL), (0, 0, 0, 0))
    cell.paste(picture, ((CELL - picture.width) // 2, (CELL - picture.height) // 2))
    return cell


pictures, missing = {}, []
for name in sorted(os.listdir(ROWS)):
    if not name.endswith(".mdx"):
        continue
    row = front(os.path.join(ROWS, name))
    ref, img = row.get("ref"), row.get("img")
    if not ref or not img:
        continue
    path = os.path.join(PUBLIC, img.lstrip("/"))
    if not os.path.exists(path):
        missing.append(f"{ref}: {img}")
        continue
    pictures[ref] = to_cell(Image.open(path).convert("RGBA"))

relics = {}
if os.path.isdir(RELICS):
    for name in sorted(os.listdir(RELICS)):
        if name.endswith(".png"):
            relics[name[: -len(".png")]] = to_cell(Image.open(os.path.join(RELICS, name)).convert("RGBA"))
pictures.update({ref: relics[ref] for ref in relics if ref in pictures})
placed = sorted(pictures.items()) + sorted((ref, p) for ref, p in relics.items() if ref not in pictures)

rows = (len(placed) + ACROSS - 1) // ACROSS
atlas = Image.new("RGBA", (ACROSS * CELL, max(1, rows) * CELL), (0, 0, 0, 0))
cells = {}
for n, (ref, picture) in enumerate(placed):
    x, y = n % ACROSS * CELL, n // ACROSS * CELL
    atlas.paste(picture, (x, y))
    cells[ref] = [x, y]

os.makedirs(OUT, exist_ok=True)
atlas.save(os.path.join(OUT, "icons.png"))
with open(os.path.join(OUT, "icons.icons"), "w") as f:
    json.dump({"cell": CELL, "icons": cells}, f, indent=1, sort_keys=True)
print(f"{len(cells)} icons into {atlas.size[0]}x{atlas.size[1]}")
for line in missing:
    if line.split(":")[0] in relics:
        continue
    print("no picture for", line, file=sys.stderr)
