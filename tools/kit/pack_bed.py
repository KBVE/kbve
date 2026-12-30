# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow"]
# ///
"""Pack a river's bed, as `render.py --mode bed` drew it, into the game's
`river_bed.png`.

    uv run --script tools/kit/pack_bed.py [--bed out/bed] [--out apps/rareicon/game/src/world/river_bed.png]

Kept a pixel at a time as the cliff's face is: red what it is -- silt, stone,
or the line round a stone where silt is beside it -- in steps of eighty, green
its tone, one of five by how light it is among its own kind, in steps of
fifty. The water paints it.
"""

import argparse

from PIL import Image

parser = argparse.ArgumentParser()
parser.add_argument("--bed", default="tools/kit/out/bed")
parser.add_argument("--out", default="apps/rareicon/game/src/world/river_bed.png")
args = parser.parse_args()

SILT, STONE, LINE = 0, 2, 3
TONES = 5


def light(p):
    return 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]


def cuts(values):
    values = sorted(values)
    return [values[len(values) * k // TONES] for k in range(1, TONES)] if values else [0] * (TONES - 1)


lit = Image.open(f"{args.bed}/bed_lit.png").convert("RGB")
kind = Image.open(f"{args.bed}/bed_kind.png").convert("L")
w, h = lit.size
L, K = lit.load(), kind.load()
stony = [[K[x, y] > 127 for x in range(w)] for y in range(h)]
by = {s: cuts([light(L[x, y]) for y in range(h) for x in range(w) if stony[y][x] == s]) for s in (True, False)}
sheet = Image.new("RGBA", (w, h))
out = sheet.load()
for y in range(h):
    for x in range(w):
        s = stony[y][x]
        k = STONE if s else SILT
        # Only round a stone big enough to carry one: a grain of gravel lined
        # is a speck of line.
        near = [stony[(y + dy) % h][(x + dx) % w] for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))]
        if s and not all(near) and sum(near) >= 2:
            k = LINE
        out[x, y] = (k * 80, sum(light(L[x, y]) > c for c in by[s]) * 50, 0, 255)

sheet.save(args.out, optimize=True)
print(f"{args.out}: {w}x{h}")
