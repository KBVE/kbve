# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow"]
# ///
"""Pixel the piece renders and pack them into the game's one atlas.

    uv run --script tools/kit/pack.py [--pieces out/pieces] [--out out] [--colors 48] [--sheet 2048]
        [--keep apps/rareicon/game/assets/kit]

Every piece is quantized to one shared palette, its alpha cut hard, cropped to
what it covers and shelf-packed, tallest first. Writes kit.png; kit.kit, each
piece's rectangle, where its ground origin falls in it and whether it is
flat, under the sizes it was rendered at so the game can say when its code and
its kit disagree; error.json, the palette's error; pieces.json; contact.png.
"""

import argparse
import json
import os
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from kit import px  # noqa: E402

# WebGL2 promises no bigger texture than this on every device it runs on.
MAX_SIDE = 4096

parser = argparse.ArgumentParser()
parser.add_argument("--pieces", default=os.path.join(HERE, "out", "pieces"))
parser.add_argument("--out", default=os.path.join(HERE, "out"))
parser.add_argument("--colors", type=int, default=48)
parser.add_argument("--sheet", type=int, default=2048)
parser.add_argument("--keep", help="a packed kit (kit.png, kit.kit) whose pieces are kept as packed, and whose colours a new piece is drawn in")
args = parser.parse_args()
os.makedirs(args.out, exist_ok=True)

manifest = json.load(open(os.path.join(args.pieces, "manifest.json")))
names = list(manifest["pieces"])
frames = {n: Image.open(os.path.join(args.pieces, f"{n}.png")).convert("RGBA") for n in names}


def pixels(im):
    return im.get_flattened_data() if hasattr(im, "get_flattened_data") else im.getdata()


def hard(frame):
    return frame.getchannel("A").point(lambda a: 255 if a >= 128 else 0)


# The palette from what is drawn alone, not the cells' empty background, its
# median cut settled by k-means: at 40 colours the mean error per channel falls
# from 2.99 to 2.20 and the clay keeps its red.
kept_atlas, kept_kit = None, {}
if args.keep:
    kept_atlas = Image.open(os.path.join(args.keep, "kit.png")).convert("RGBA")
    kept_kit = json.load(open(os.path.join(args.keep, "kit.kit")))["pieces"]
    kept = sorted({c[:3] for _, c in kept_atlas.getcolors(1 << 20) if c[3]})
    args.colors = len(kept)
    flat_palette = [v for c in kept for v in c]
    palette = Image.new("P", (1, 1))
    palette.putpalette(flat_palette + flat_palette[-3:] * (256 - len(kept)))
else:
    drawn = [p[:3] for f in frames.values() for p in pixels(f) if p[3] >= 128]
    side = 1024
    drawn += drawn[-1:] * (-len(drawn) % side)
    sample = Image.new("RGB", (side, len(drawn) // side))
    sample.putdata(drawn)
    palette = sample.quantize(colors=args.colors, method=Image.Quantize.MEDIANCUT, kmeans=20, dither=Image.Dither.NONE)

crops, feet, below = {}, {}, {}
lut = palette.getpalette()[: 3 * args.colors]
err_sum, err_n, err_max = [0.0, 0.0, 0.0], 0, 0
for name, frame in frames.items():
    if name in kept_kit:
        x, y, w, h = kept_kit[name]["rect"]
        crops[name] = kept_atlas.crop((x, y, x + w, y + h))
        feet[name] = tuple(kept_kit[name]["foot"])
        below[name] = max(0, h - feet[name][1])
        continue
    solid = hard(frame)
    idx = frame.convert("RGB").quantize(palette=palette, dither=Image.Dither.NONE)
    flat = idx.convert("RGBA")
    flat.putalpha(solid)
    for (r, g, b, a), i in zip(pixels(frame), pixels(idx)):
        if a < 128:
            continue
        q = lut[3 * i : 3 * i + 3]
        for c, v in enumerate((r, g, b)):
            err_sum[c] += abs(v - q[c])
        err_max = max(err_max, abs(r - q[0]) + abs(g - q[1]) + abs(b - q[2]))
        err_n += 1
    box = solid.getbbox()
    if box is None:
        raise SystemExit(f"{name} drew nothing")
    crops[name] = flat.crop(box)
    cell = frame.width
    feet[name] = (cell // 2 - box[0], cell // 2 - box[1])
    below[name] = max(0, box[3] - cell // 2)
    assert min(feet[name]) >= 0, name

# A clear texel between pieces: a card's last column can be read a texel
# past its rectangle, and packed hard against the next piece it drew that
# piece's edge down its side as a pale line.
GUTTER = 1
order = sorted(crops, key=lambda n: (-crops[n].height, n))
placed, x, y, shelf, width = {}, 0, 0, 0, 0
for name in order:
    w, h = crops[name].size
    if x + w > args.sheet:
        x, y, shelf = 0, y + shelf + GUTTER, 0
    placed[name] = (x, y)
    x += w + GUTTER
    shelf = max(shelf, h)
    width = max(width, x - GUTTER)
atlas = Image.new("RGBA", (width, y + shelf), (0, 0, 0, 0))
if max(atlas.size) > MAX_SIDE:
    raise SystemExit(f"the atlas is {atlas.size[0]}x{atlas.size[1]}, over WebGL2's {MAX_SIDE}: split it or widen --sheet")
for name, at in placed.items():
    atlas.paste(crops[name], at)
atlas.save(os.path.join(args.out, "kit.png"))
kit = {
    name: {"rect": [*placed[name], *crops[name].size], "foot": list(feet[name]), "flat": manifest["pieces"][name]["flat"]}
    for name in names
}
with open(os.path.join(args.out, "kit.kit"), "w") as f:
    json.dump({"sizing": manifest["sizing"], "storey": manifest["storey"], "density": manifest.get("density", 1), "pieces": kit}, f, indent=1)
with open(os.path.join(args.out, "pieces.json"), "w") as f:
    json.dump({n: {**manifest["pieces"][n], "below_px": below[n], "size": list(crops[n].size)} for n in names}, f, indent=1)
used = {c[:3] for _, c in atlas.getcolors(1 << 20) if c[3]}
mean = [e / err_n for e in err_sum]
report = {
    "colours": args.colors,
    "used": len(used),
    "atlas": list(atlas.size),
    "pieces": len(names),
    "mean_error_per_channel": [round(m, 3) for m in mean],
    "mean_error": round(sum(mean) / 3, 3),
    "max_error_sum": err_max,
}
with open(os.path.join(args.out, "error.json"), "w") as f:
    json.dump(report, f, indent=1)
px.contact(atlas, kit, os.path.join(args.out, "contact.png"))
print("atlas", atlas.size, "pieces", len(names), "colours", len(used), "mean error", report["mean_error"], report["mean_error_per_channel"])
