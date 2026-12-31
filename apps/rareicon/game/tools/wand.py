#!/usr/bin/env python3
"""Bake the frost wand's Battle layer out of the training sword's.

The memao pack draws two swords and no wand, and a wand held in a fight is
held and swung the way a sword is. So the wand is the sword's own frames with
its blade taken for a shaft and its point for a crystal, rather than forty
frames drawn by hand that would have to agree with the arm in every one.

Run it once, from the workspace root, after the pack is dropped in:

    python3 apps/rareicon/game/tools/wand.py

It writes `memao/Battle/Sword/sword_003.png`, the `Sword` rack's third pick.

The hilt's crossguard is what reads as a sword, so only the hilt pixels on
the line from grip to point are kept, wrapped as a leather grip; the rest of
the guard is cleared. The blade's greys are kept as they are, so the garment's
dye still lays the wood of the shaft. The last few pixels toward the point are
repainted in fixed ice blues, which no dye touches: the crystal stays ice
whatever the shaft is dyed.
"""

import sys
from pathlib import Path

from PIL import Image

SWORD = Path("apps/rareicon/game/assets/memao/Battle/Sword")
SOURCE = "sword_001.png"
WAND = "sword_003.png"

# How far back from the point the crystal runs, in pixels.
CRYSTAL = 3.4

# The crystal by the blade's own steps: outline, shade, mid, and the point.
ICE_OUTLINE = (28, 74, 150, 255)
ICE_SHADE = (84, 170, 232, 255)
ICE_MID = (168, 228, 255, 255)
ICE_POINT = (236, 252, 255, 255)

# How far either side of the grip's line a hilt pixel may lie and stay grip.
GRIP = 0.8

# The wrap, in two steps: not grey, so no dye lays over it.
GRIP_OUTLINE = (40, 24, 14, 255)
GRIP_WRAP = (92, 56, 30, 255)


def grey(px):
    return px[3] > 0 and px[0] == px[1] == px[2]


def ice(px, at_point):
    if at_point:
        return ICE_POINT
    if px[0] < 0x20:
        return ICE_OUTLINE
    if px[0] < 0x6A:
        return ICE_SHADE
    return ICE_MID


def pieces(im):
    """Each drawn sword on the sheet, as the pixels it is made of."""
    w, h = im.size
    seen = set()
    for y in range(h):
        for x in range(w):
            if (x, y) in seen or im.getpixel((x, y))[3] == 0:
                continue
            piece, todo = [], [(x, y)]
            seen.add((x, y))
            while todo:
                cx, cy = todo.pop()
                piece.append((cx, cy))
                for dx in (-1, 0, 1):
                    for dy in (-1, 0, 1):
                        nx, ny = cx + dx, cy + dy
                        if (
                            0 <= nx < w
                            and 0 <= ny < h
                            and (nx, ny) not in seen
                            and im.getpixel((nx, ny))[3] > 0
                        ):
                            seen.add((nx, ny))
                            todo.append((nx, ny))
            yield piece


def main():
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".")
    im = Image.open(root / SWORD / SOURCE).convert("RGBA")
    out = im.copy()
    for piece in pieces(im):
        hilt = [p for p in piece if not grey(im.getpixel(p))]
        blade = [p for p in piece if grey(im.getpixel(p))]
        if not hilt or not blade:
            continue
        hx = sum(p[0] for p in hilt) / len(hilt)
        hy = sum(p[1] for p in hilt) / len(hilt)
        point = max(blade, key=lambda p: (p[0] - hx) ** 2 + (p[1] - hy) ** 2)
        for p in blade:
            near = ((p[0] - point[0]) ** 2 + (p[1] - point[1]) ** 2) ** 0.5
            if near <= CRYSTAL:
                out.putpixel(p, ice(im.getpixel(p), p == point))
        ax, ay = point[0] - hx, point[1] - hy
        length = (ax * ax + ay * ay) ** 0.5 or 1.0
        for p in hilt:
            off = abs((p[0] - hx) * ay - (p[1] - hy) * ax) / length
            if off > GRIP:
                out.putpixel(p, (0, 0, 0, 0))
            else:
                was = im.getpixel(p)
                out.putpixel(p, GRIP_OUTLINE if sum(was[:3]) < 200 else GRIP_WRAP)
    out.save(root / SWORD / WAND)
    print(f"wrote {root / SWORD / WAND}")


if __name__ == "__main__":
    main()
