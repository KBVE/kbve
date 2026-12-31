#!/usr/bin/env python3
"""Bake a Drink layer out of a handful of numbers.

The memao pack ships one drinkable: a glass with a straw, on the nine frames
of the Daily Life set where a character raises something to its mouth. Every
other drink in the game would be another nine frames drawn by hand, which is
why there is only one.

So the vessel is described rather than drawn. A [`Shape`] is how tall the body
runs, how wide, how long the neck is before the shoulder turns, how far the
waist pulls in -- and a flask, a canteen, a wine bottle and an aluminium can
are those numbers with different values rather than four sheets. A [`Liquid`]
is the two steps of ramp the drink inside is drawn from, which is what lets
the itemdb's golden-brown ale and its neon-green cooler share one drawing.

Run it once after a shape is added, the same way `hands.py` is run:

    python3 apps/rareicon/game/tools/vessel.py

# Registration

Nothing here is placed by eye. Each of the nine frames has a *grip*: the pixel
row the pack's own glove closes on, read straight off `drink_001.png`. The
vessel is drawn about that row and tips about it, so a bottle twice the size of
the shipped glass is still held by the same hand and still meets the same
mouth. Get the grip wrong and no amount of redrawing helps.

# Why the frames are the ones they are

The Daily Life sheets run in three-frame clips, four directions each, streaming
across the rows -- not the four-frame clips the Main set uses. Which cells
belong to which clip is not guesswork: a tool layer only draws where its tool
is in shot, so `Eat` occupying flat cells 0 to 11 and `Drink` occupying 12 to
23 *is* the answer. The back frames are empty in both, because the vessel is
behind the body there.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path

from PIL import Image

# The pack's grid.
CELL = 48
COLS, ROWS = 8, 17

PACK = Path(__file__).resolve().parents[1] / "assets/memao/Daily Life"

# The pack's own six greys and blues. Everything drawn here is one of these or
# the item's own two-step liquid -- a vessel mixed halfway towards some third
# colour belongs to no ramp and reads as a smudge beside the rest of the pack.
K = (0, 0, 0)
DARK = (64, 64, 64)
GRAY = (128, 128, 128)
WHITE = (255, 255, 255)


@dataclass(frozen=True)
class Liquid:
    """What is in the vessel, as the two steps a ramp needs.

    Per item rather than per pack. The shipped Drink layer holds one blue,
    but the itemdb already tells a golden-brown ale from a neon-green cooler,
    and tinting one ramp towards each fills the screen with off-palette greens
    that read as a photograph of pixel art. Two steps, named at the item.
    """

    deep: tuple[int, int, int]
    lit: tuple[int, int, int]


BLUE = Liquid((66, 108, 149), (115, 167, 193))  # the pack's own
ECTO = Liquid((58, 122, 46), (146, 206, 74))    # ecto-cooler-drank-type-95
ALE = Liquid((122, 74, 24), (198, 138, 46))     # beer


@dataclass(frozen=True)
class Shape:
    """One vessel, as the few numbers that decide its outline."""

    body_w: int        # widest the belly runs, in pixels
    body_h: int        # how tall the belly is
    neck_w: int        # how wide the neck runs
    neck_h: int        # how long it runs before the shoulder turns
    shoulder: int      # rows the shoulder takes to turn neck into belly
    cap_h: int         # how tall the cap or cork sits above the neck
    waist: int         # how far the belly pulls in at the foot; 0 is straight
    grip: float        # where the glove closes, as a share down the belly
    opaque: bool = False   # metal rather than glass: no waterline, a label
    label: int = 3         # how many rows the label band runs


VESSELS = {
    # A potion: round glass belly, short neck, a cork. Glass, so the drink
    # shows through and the waterline is the point -- a potion that does not
    # read as full of something is a paperweight.
    "potion": Shape(body_w=7, body_h=6, neck_w=3, neck_h=2, shoulder=1,
                    cap_h=1, waist=2, grip=0.5),
    "flask": Shape(body_w=4, body_h=5, neck_w=2, neck_h=2, shoulder=1,
                   cap_h=1, waist=0, grip=0.5),
    "bottle": Shape(body_w=6, body_h=8, neck_w=2, neck_h=3, shoulder=2,
                    cap_h=1, waist=1, grip=0.5),
    "canteen": Shape(body_w=8, body_h=8, neck_w=2, neck_h=2, shoulder=2,
                     cap_h=2, waist=0, grip=0.5),
    # A can is a cylinder of metal: no neck, no shoulder, no waist, and
    # nothing to see through. The dials all going to nought is what says so,
    # rather than a second drawing routine.
    "can": Shape(body_w=4, body_h=7, neck_w=4, neck_h=0, shoulder=0, cap_h=1,
                 waist=0, grip=0.45, opaque=True, label=3),
}


def widths(shape: Shape) -> list[int]:
    """The vessel as one width per row, cap first."""
    rows = [shape.neck_w] * (shape.cap_h + shape.neck_h)
    for step in range(shape.shoulder):
        along = (step + 1) / (shape.shoulder + 1)
        rows.append(round(shape.neck_w + (shape.body_w - shape.neck_w) * along))
    for step in range(shape.body_h):
        # The waist pulls in towards the foot, which is what keeps a tall
        # vessel from reading as a length of pipe.
        along = step / max(shape.body_h - 1, 1)
        rows.append(shape.body_w - round(shape.waist * along**2))
    return rows


def draw(shape: Shape, drink: Liquid, fill: float = 0.62) -> dict:
    """The vessel as pixels, keyed by (x, y) with the grip row at y = 0.

    A silhouette that is then hollowed: an outline a pixel thick, the drink
    inside it below the waterline, and a label across the belly. The width
    table above is the only thing deciding the shape.
    """
    rows = widths(shape)
    tall = len(rows)
    belly = shape.cap_h + shape.neck_h + shape.shoulder
    grip_row = belly + round(shape.grip * (shape.body_h - 1))
    surface = belly + round((1.0 - fill) * shape.body_h)
    label = belly + (
        (shape.body_h - shape.label) // 2 if shape.opaque
        else round(0.62 * shape.body_h)
    )

    art: dict = {}
    for row, wide in enumerate(rows):
        y = row - grip_row
        for step in range(wide):
            x = -(wide // 2) + step
            if step in (0, wide - 1) or row in (0, tall - 1):
                art[(x, y)] = K
            elif row < shape.cap_h:
                art[(x, y)] = GRAY if row == 0 else DARK
            elif row < belly:
                art[(x, y)] = DARK if step * 2 < wide else GRAY
            elif shape.opaque:
                # Metal. Brushed aluminium, dark side and light side, pitched
                # a step below the body it is held against -- a vessel drawn
                # in the body's own values has an outline and nothing else,
                # which at this size reads as a hole in the sprite. The
                # item's colour goes on the label, because a can cannot show
                # what is inside it.
                if label <= row < label + shape.label:
                    art[(x, y)] = drink.deep if step * 2 < wide else drink.lit
                else:
                    art[(x, y)] = DARK if step * 2 < wide else GRAY
            elif row == label:
                art[(x, y)] = WHITE
            elif row >= surface:
                art[(x, y)] = drink.deep if step * 2 < wide else drink.lit
            else:
                # Above the waterline: empty glass, which reads as the pack's
                # own grey rather than as a second blue.
                art[(x, y)] = DARK if step * 2 < wide else GRAY
    return art


# Where the glove closes, per frame, read off `drink_001.png`: the flat cell
# index, then the grip in cell-local pixels. These are the fixed points.
GRIPS = {
    "front": [(12, 23, 26), (13, 23, 21), (14, 23, 22)],
    "left": [(18, 19, 26), (19, 18, 21), (20, 18, 22)],
    "right": [(21, 28, 26), (22, 29, 21), (23, 29, 22)],
}

# How far each frame tips, in degrees about the grip.
#
# A rotation, not a shear. A vessel being drunk from turns on the hand holding
# it: the cap swings up to the mouth and the foot swings out. Sheared instead,
# the foot and the cap both stay level and the whole thing reads as a bent
# stick. The front frames barely move, because tipping towards the viewer is
# foreshortening and there is no room to draw it at eight pixels; the side
# frames carry the read.
TIPS = {
    "front": [0.0, -8.0, -10.0],
    "left": [0.0, 38.0, 46.0],
    "right": [0.0, -38.0, -46.0],
}


def turned(art: dict, degrees: float) -> dict:
    """Rotates a stamp about its grip, which sits at the origin.

    Sampled backwards from the destination rather than pushed forwards from
    the source: rotating a pixel grid forwards leaves a hole wherever two
    destinations round apart, and at fifteen pixels tall a hole is a third of
    the label. Asking each destination where it came from cannot miss.
    """
    import math

    if abs(degrees) < 0.01:
        return art
    turn = math.radians(degrees)
    cos, sin = math.cos(turn), math.sin(turn)
    reach = max(max(abs(x) for x, _ in art), max(abs(y) for _, y in art)) + 2
    out = {}
    for y in range(-reach, reach + 1):
        for x in range(-reach, reach + 1):
            ink = art.get((round(x * cos + y * sin), round(-x * sin + y * cos)))
            if ink is not None:
                out[(x, y)] = ink
    return out


def sheet(shape: Shape, drink: Liquid) -> Image.Image:
    """A whole Drink layer: nine frames, in the cells the clip plays."""
    out = Image.new("RGBA", (COLS * CELL, ROWS * CELL), (0, 0, 0, 0))
    upright = draw(shape, drink)
    for facing, frames in GRIPS.items():
        for (flat, gx, gy), tip in zip(frames, TIPS[facing]):
            col, row = flat % COLS, flat // COLS
            for (x, y), ink in turned(upright, tip).items():
                px, py = col * CELL + gx + x, row * CELL + gy + y
                if 0 <= px < COLS * CELL and 0 <= py < ROWS * CELL:
                    out.putpixel((px, py), (*ink, 255))
    return out


def main() -> None:
    where = PACK / "Drink"
    for pick, (name, drink) in enumerate(
        [("potion", ECTO)], start=2
    ):
        to = where / f"drink_{pick:03}.png"
        sheet(VESSELS[name], drink).save(to)
        print(f"wrote {to.relative_to(PACK.parents[1])} -- {name}")


if __name__ == "__main__":
    main()
