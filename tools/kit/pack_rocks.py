# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow"]
# ///
"""Pixel the boulder renders into tones and pack them into one atlas.

    uv run --script tools/kit/pack_rocks.py [--rocks out/rocks] [--out apps/rareicon/game/src/iso]

A boulder keeps only how light each of its pixels is, cut into five tones on
one ramp across every stone, so the game paints any of them in any region's
rock; and a pixel's line round its outside, as drawn stones have. Alpha is
cut hard. Each is cropped to what it covers and shelf-packed, tallest first.

Writes `rocks.png` -- red the tone, five for the line, nought where there is
no stone -- and `rocks.json`: each stone's rectangle, where its foot falls in
it, its footprint and height in tiles, and the density it was drawn at.
"""

import argparse
import json
import os

from PIL import Image

parser = argparse.ArgumentParser()
parser.add_argument("--rocks", default="tools/kit/out/rocks")
parser.add_argument("--out", default="apps/rareicon/game/src/iso")
parser.add_argument("--sheet", type=int, default=512)
args = parser.parse_args()

TONES = 5
LINE = 5
# Red per tone, spread so the PNG survives any tool that rounds.
STEP = 40

manifest = json.load(open(os.path.join(args.rocks, "manifest.json")))
density = manifest["density"]
stones = manifest["stones"]

renders = {}
lights = []
for name in stones:
    im = Image.open(os.path.join(args.rocks, f"{name}.png")).convert("RGBA")
    box = im.getbbox()
    renders[name] = (im, box)
    for r, g, b, a in im.crop(box).getdata():
        if a > 128:
            lights.append(0.299 * r + 0.587 * g + 0.114 * b)

lights.sort()
cuts = [lights[len(lights) * k // TONES] for k in range(1, TONES)]


def tone(light):
    return sum(light > cut for cut in cuts)


cells = {}
for name, (im, box) in renders.items():
    crop = im.crop((box[0] - 1, box[1] - 1, box[2] + 1, box[3] + 1))
    w, h = crop.size
    src = crop.load()
    solid = [[src[x, y][3] > 128 for x in range(w)] for y in range(h)]
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    dst = out.load()
    for y in range(h):
        for x in range(w):
            if solid[y][x]:
                r, g, b, _ = src[x, y]
                dst[x, y] = (tone(0.299 * r + 0.587 * g + 0.114 * b) * STEP, 0, 0, 255)
            elif any(
                0 <= x + dx < w and 0 <= y + dy < h and solid[y + dy][x + dx]
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
            ):
                dst[x, y] = (LINE * STEP, 0, 0, 255)
    # The render's foot is the middle of its square cell.
    half = im.size[0] // 2
    cells[name] = (out, half - (box[0] - 1), half - (box[1] - 1))

order = sorted(cells, key=lambda n: -cells[n][0].size[1])
x = y = shelf = 0
placed = {}
for name in order:
    im, ox, oy = cells[name]
    w, h = im.size
    if x + w > args.sheet:
        x, y, shelf = 0, y + shelf, 0
    placed[name] = (x, y)
    x += w
    shelf = max(shelf, h)
height = y + shelf

sheet = Image.new("RGBA", (args.sheet, height), (0, 0, 0, 0))
table = {}
for name in order:
    im, ox, oy = cells[name]
    px, py = placed[name]
    sheet.paste(im, (px, py))
    s = stones[name]
    table[name] = {
        "rect": [px, py, im.size[0], im.size[1]],
        "foot": [ox, oy],
        "radius": s["radius"],
        "tall": s["tall"],
        "shape": s["shape"],
    }

sheet.save(os.path.join(args.out, "rocks.png"), optimize=True)
with open(os.path.join(args.out, "rocks.json"), "w") as f:
    json.dump({"density": density, "stones": table}, f, indent=0, sort_keys=True)
print(f"{len(table)} stones, {args.sheet}x{height}")
