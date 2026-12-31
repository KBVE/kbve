#!/usr/bin/env python3
"""Bake the fishing rod's strike layers out of the hoe's.

The memao pack draws no rod, and a cast is the strike clip a hoe is swung
by. So the rod is the hoe's own frames with its blade taken off and its haft
run on past where the blade was, rather than frames drawn by hand that would
have to agree with the arm in every one.

Run it once, from the workspace root, after the pack is dropped in:

    python3 apps/rareicon/game/tools/rod.py

It writes `memao/Main/StrikeA/strikea_005.png` and `StrikeB/strikeb_005.png`,
the fifth sheet of the strike layers; the pack's fourth is a hammer.

A frame whose blade shows with no haft beside it has no line to run on, and
is left empty: the rod is behind the body there.
"""

import sys
from pathlib import Path

from PIL import Image

MAIN = Path("apps/rareicon/game/assets/memao/Main")
LAYERS = (("StrikeA", "strikea"), ("StrikeB", "strikeb"))
SOURCE = "002"
ROD = "005"

# How far past the blade's middle the pole runs, in pixels.
REACH = 9.0

POLE = (78, 33, 14, 255)
POLE_SHADE = (48, 20, 20, 255)
CLEAR = (0, 0, 0, 0)


def blade(px):
    return px[3] > 0 and px[0] == px[1] == px[2]


def pieces(both):
    """Each drawn hoe across both layers, as the pixels it is made of."""
    w, h = both.size
    seen = set()
    for y in range(h):
        for x in range(w):
            if (x, y) in seen or both.getpixel((x, y))[3] == 0:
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
                            and both.getpixel((nx, ny))[3] > 0
                        ):
                            seen.add((nx, ny))
                            todo.append((nx, ny))
            yield piece


def mean(points):
    return (
        sum(p[0] for p in points) / len(points),
        sum(p[1] for p in points) / len(points),
    )


def main():
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".")
    layers = [
        Image.open(root / MAIN / folder / f"{stem}_{SOURCE}.png").convert("RGBA")
        for folder, stem in LAYERS
    ]
    both = Image.alpha_composite(layers[0], layers[1])
    out = [layer.copy() for layer in layers]
    w, h = both.size
    for piece in pieces(both):
        head = [p for p in piece if blade(both.getpixel(p))]
        haft = [p for p in piece if not blade(both.getpixel(p))]
        if not head:
            continue
        # The blade goes from whichever layer drew it; the pole is run on in
        # the layer that held most of it.
        on = [sum(1 for p in head if layer.getpixel(p)[3] > 0) for layer in layers]
        into = out[on.index(max(on))]
        for p in head:
            for layer in out:
                layer.putpixel(p, CLEAR)
        if not haft:
            continue
        hx, hy = mean(haft)
        bx, by = mean(head)
        dx, dy = bx - hx, by - hy
        length = (dx * dx + dy * dy) ** 0.5
        if length == 0:
            continue
        dx, dy = dx / length, dy / length
        steps = int((length + REACH) * 2)
        for step in range(steps):
            t = step / 2
            x, y = round(hx + dx * t), round(hy + dy * t)
            if not (0 <= x < w and 0 <= y < h):
                break
            if into.getpixel((x, y))[3] == 0 or blade(both.getpixel((x, y))):
                into.putpixel((x, y), POLE if step < steps - 2 else POLE_SHADE)
    for (folder, stem), layer in zip(LAYERS, out):
        layer.save(root / MAIN / folder / f"{stem}_{ROD}.png")


if __name__ == "__main__":
    main()
