# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow"]
# ///
"""Pack a cliff's face, as `render.py --mode face` drew it, into the game's
`rock_face.png`.

    uv run --script tools/kit/pack_face.py [--face out/face] [--out apps/rareicon/game/src/iso/rock_face.png]

Each of the three layers keeps, a pixel at a time: what it is -- rock, earth,
or the line where a stone meets the earth round it, as the boulders are
lined -- its tone, one of five by how light it is among its own kind, and how
far it stands out of the face. Red is the kind in steps of eighty, green the
tone in steps of fifty, blue the height; the layers side by side, top of a
face to its foot.
"""

import argparse

from PIL import Image

parser = argparse.ArgumentParser()
parser.add_argument("--face", default="tools/kit/out/face")
parser.add_argument("--out", default="apps/rareicon/game/src/iso/rock_face.png")
args = parser.parse_args()

LAYERS = ("topsoil", "buried", "courses")
EARTH, ROCK, LINE = 0, 2, 3
TONES = 5


def light(p):
    return 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]


def cuts(values):
    values = sorted(values)
    return [values[len(values) * k // TONES] for k in range(1, TONES)] if values else [0] * (TONES - 1)


sheet = None
for i, name in enumerate(LAYERS):
    lit = Image.open(f"{args.face}/{name}_lit.png").convert("RGB")
    kind = Image.open(f"{args.face}/{name}_kind.png").convert("L")
    depth = Image.open(f"{args.face}/{name}_depth.png").convert("L")
    w, h = lit.size
    if sheet is None:
        sheet = Image.new("RGBA", (w * len(LAYERS), h))
    L, K, D = lit.load(), kind.load(), depth.load()
    rocky = [[K[x, y] > 127 for x in range(w)] for y in range(h)]
    by = {True: cuts([light(L[x, y]) for y in range(h) for x in range(w) if rocky[y][x]]),
          False: cuts([light(L[x, y]) for y in range(h) for x in range(w) if not rocky[y][x]])}
    out = sheet.load()
    for y in range(h):
        for x in range(w):
            r = rocky[y][x]
            tone = sum(light(L[x, y]) > c for c in by[r])
            k = ROCK if r else EARTH
            # The line: a stone's edge where earth is beside it, the tiles
            # wrapping, as the layer does.
            if r and not all(rocky[(y + dy) % h][(x + dx) % w] for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))):
                k = LINE
            out[i * w + x, y] = (k * 80, tone * 50, D[x, y], 255)

sheet.save(args.out, optimize=True)
print(f"{args.out}: {sheet.size[0]}x{sheet.size[1]}")
