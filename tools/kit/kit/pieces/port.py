"""A port's waterside: a quay's dressed face down to the water and the
coping over it, and a pier's timber deck on piles, the ladder down
from its end and the bollards boats are made fast to. A face, a pile and a
ladder stand on the water as a bank does; a deck and a coping lie at the
ground's level, which is the land's and the pier's alike.

A quay's face is laid only where the camera looks onto it, along a quay's
south edge (`_x`) and its east (`_y`), so it is built to front the water on
that side alone and to run back under the quay on the other."""

import random

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403
from .city import RIVER

# A quay's wall in section: its face's front out over the water from the
# edge, which is where a quay's steps stand against it, and how far it runs
# back under the quay; its top course a little proud of the face, and the
# coping laid over that flush with the flags, its outer edge on the top
# course's. The coping's middle stands `COPE_IN` in from the edge, where the
# world lays it.
FACE_FRONT = 0.2
FACE_BACK = 0.3
DRIP = 0.03
TOP_COURSE = 0.16
FACE_TOP = RIVER - TOP_COURSE
COPE_UP = 0.055
COPE_HALF = (FACE_FRONT + DRIP + FACE_BACK) / 2
COPE_IN = FACE_BACK - COPE_HALF
COURSE = 0.27
JOINT = 0.02
# Past a tile's edge a face runs into the next one's, or each tile's card
# stopped a pixel short of its neighbour's and the water showed between.
SEAM = 0.05
# The courses the water wets dark, and the weed at its line.
WET_UP = 0.3
WEED_UP = 0.08


def _run(name, axis, a0, a1, t0, t1, z0, z1, material):
    """A box along the edge without its ends where it runs on into the next
    tile's: each tile's face is drawn alone, and an end on the tile's edge
    showed down every joint as a block stood up on its own. `_capped` closes
    the run with nothing, so its inside does not show instead."""
    def at(a, t, z):
        return Vector((a, t, z)) if axis == "x" else Vector((t, a, z))
    verts = [at(a, t, z) for z in (z0, z1) for t in (t0, t1) for a in (a0, a1)]
    faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6]]
    if a0 > -0.499 - SEAM:
        faces.append([0, 2, 6, 4])
    if a1 < 0.499 + SEAM:
        faces.append([1, 5, 7, 3])
    return solid(name, verts, faces, material)


def _dressed(n, axis, front, back, a0, a1, seed):
    """Ashlar in courses from the water up to a top course under the coping,
    each block standing a little proud or back of its neighbours, in a bed of
    mortar."""
    rng = random.Random(seed)
    lo, hi = min(front, back), max(front, back)
    out = 1 if front > back else -1
    parts = [_run(n, axis, a0, a1, lo + (JOINT if out < 0 else 0), hi - (JOINT if out > 0 else 0), 0, FACE_TOP, MORTAR)]
    rows = max(1, round(FACE_TOP / COURSE))
    rise = FACE_TOP / rows
    k = 0
    for row in range(rows):
        z0, z1 = row * rise, (row + 1) * rise - JOINT
        a = a0 - (0.25 if row % 2 else 0.0)
        while a < a1 - 1e-6:
            length = rng.choice((0.5, 0.5, 0.33))
            b0, b1 = max(a, a0), min(a + length, a1)
            a += length
            if b1 - b0 < 0.05:
                continue
            b0 = b0 if b0 <= a0 + 1e-6 and a0 <= -0.5 else b0 + JOINT / 2
            b1 = b1 if b1 >= a1 - 1e-6 and a1 >= 0.5 else b1 - JOINT / 2
            proud = rng.uniform(0.0, 0.012)
            f = front + out * proud
            material = WET if z1 <= WET_UP + 1e-6 else rng.choice(QUAY_STONES)
            t0, t1 = sorted((f, back))
            parts.append(_run(f"{n}.{k}", axis, b0, b1, t0, t1, z0, z1, material))
            k += 1
    parts.append(_run(f"{n}.top", axis, a0, a1, *sorted((front + out * DRIP, back)), FACE_TOP, RIVER, ASHLAR))
    parts += _weed(n, axis, front, back, a0, a1, rng)
    return parts


def _weed(n, axis, front, back, a0, a1, rng):
    """The waterline's weed: a dark wet skin the water laps, and over it
    patches that creep up the stone unevenly, drier and browner the higher
    they reach."""
    out = 1 if front > back else -1
    skin = front + out * 0.006
    parts = [_run(f"{n}.weed", axis, a0, a1, *sorted((skin, back)), 0, WEED_UP * 0.5, ALGAE[0])]
    a, k = a0, 0
    while a < a1 - 1e-6:
        wide = rng.uniform(0.04, 0.14)
        b1 = min(a + wide, a1)
        up = WEED_UP * rng.uniform(0.6, 2.6) if rng.random() < 0.7 else 0.0
        if up > 0:
            shade = ALGAE[min(len(ALGAE) - 1, int(up / WEED_UP))]
            f = front + out * rng.uniform(0.008, 0.014)
            parts.append(cbox(f"{n}.weed{k}", axis, max(a, -0.5), min(b1, 0.5), *sorted((f, back)), 0, up, shade))
            k += 1
        a = b1
    return parts


def _capped(n, axis, parts, front, back, ends=(-1, 1)):
    t0, t1 = sorted((front + (DRIP if front > back else -DRIP), back))
    for k, end in enumerate(ends):
        a0, a1 = sorted((end * (0.5 + SEAM), end * (0.499 + SEAM)))
        parts.append(cbox(f"{n}.cap{k}", axis, a0, a1, t0, t1, 0, RIVER, HOLE))
    return parts


def quay_face(axis):
    n = f"quay_face_{axis}"
    out = -1 if axis == "x" else 1
    front, back = out * FACE_FRONT, -out * FACE_BACK
    return _capped(n, axis, _dressed(n, axis, front, back, -0.5 - SEAM, 0.5 + SEAM, 41 if axis == "x" else 43), front, back)


def quay_face_in():
    """An inside corner of a quay with its water to the south-east, the one
    the camera looks into: its south face and its east meeting square, laid
    over the two faces' ends, which each ran on through the other."""
    n = "quay_face_in"
    south = _capped(n, "x", _dressed(n, "x", -FACE_FRONT, FACE_BACK, -FACE_BACK, 0.5 + SEAM, 59), -FACE_FRONT, FACE_BACK, ends=(1,))
    east = _capped(f"{n}.e", "y", _dressed(f"{n}.e", "y", FACE_FRONT, -FACE_BACK, -0.5 - SEAM, FACE_BACK, 61), FACE_FRONT, -FACE_BACK, ends=(-1,))
    return south + east


def quay_cope(axis):
    """The coping along a quay's edge, one flat course flush with its flags,
    its joints butted, and nothing on its ends where it runs on into the next
    tile's or under a corner's stone."""
    n = f"quay_cope_{axis}"
    parts = []
    for k, (a0, a1) in enumerate(((-0.5 - SEAM, -JOINT / 2), (JOINT / 2, 0.5 + SEAM))):
        parts.append(_run(f"{n}.{k}" if k else n, axis, a0, a1, -COPE_HALF, COPE_HALF, 0, COPE_UP, ASHLAR))
    for k, end in enumerate((-1, 1)):
        a0, a1 = sorted((end * (0.5 + SEAM), end * (0.499 + SEAM)))
        parts.append(cbox(f"{n}.cap{k}", axis, a0, a1, -COPE_HALF, COPE_HALF, 0, COPE_UP, HOLE))
    return parts


def quay_cope_corner():
    """One stone over a corner of the coping, where its two runs meet."""
    half = FACE_FRONT + DRIP
    return [box("quay_cope_corner", (-half, -half, 0), (half, half, COPE_UP + 0.003), ASHLAR)]


def quay_corner():
    """A quoin where a face ends at a corner of the quay, square to both
    faces' fronts, so a face's end does not show the quay hollow behind it."""
    n = "quay_corner"
    core = FACE_FRONT - JOINT
    parts = [box(n, (-core, -core, 0), (core, core, FACE_TOP), MORTAR)]
    rows = max(1, round(FACE_TOP / COURSE))
    rise = FACE_TOP / rows
    for row in range(rows):
        z0, z1 = row * rise, (row + 1) * rise - JOINT
        material = WET if z1 <= WET_UP + 1e-6 else QUAY_STONES[row % len(QUAY_STONES)]
        parts.append(box(f"{n}.{row}", (-FACE_FRONT, -FACE_FRONT, z0), (FACE_FRONT, FACE_FRONT, z1), material))
    top = FACE_FRONT + DRIP
    parts.append(box(f"{n}.top", (-top, -top, FACE_TOP), (top, top, RIVER), ASHLAR))
    skin = FACE_FRONT + 0.006
    parts.append(box(f"{n}.weed", (-skin, -skin, 0), (skin, skin, WEED_UP * 0.5), ALGAE[0]))
    return parts


def pier_deck(axis):
    """Planks across the way a pier runs, on two joists along it."""
    n = f"pier_deck_{axis}"
    parts = [cbox(f"{n}.joist{s}" if s > 0 else n, axis, -0.5, 0.5, s * 0.3 - 0.05, s * 0.3 + 0.05, -0.2, -0.08, DARK_OAK) for s in (-1, 1)]
    for j in range(5):
        a0 = -0.5 + j * 0.2
        parts.append(cbox(f"{n}.{j}", axis, a0 + 0.015, a0 + 0.185, -0.5, 0.5, -0.08, 0.0, BOARD))
    return parts


def pier_side(axis):
    """The stringer down a pier's side under its deck's edge, its bolts
    showing: stood on the water as a pile is, so it is drawn on it."""
    n = f"pier_side_{axis}"
    parts = [cbox(n, axis, -0.5 - SEAM, 0.5 + SEAM, -0.06, 0.06, RIVER - 0.24, RIVER - 0.08, DARK_OAK)]
    for k, a in enumerate((-0.25, 0.25)):
        parts.append(cbox(f"{n}.bolt{k}", axis, a - 0.02, a + 0.02, -0.07, 0.07, RIVER - 0.18, RIVER - 0.14, IRON))
    return parts


def pier_pile():
    """Up past the deck it carries, so its head shows at the deck's edge."""
    return [cyl("pier_pile", 0.09, 0, RIVER + 0.12, DARK_OAK),
            cyl("pier_pile.cap", 0.1, RIVER + 0.1, RIVER + 0.14, WET),
            cyl("pier_pile.band", 0.1, 0.35, 0.42, IRON),
            cyl("pier_pile.weed", 0.1, 0, 0.12, ALGAE[1])]


def bollard():
    return [cyl("bollard", 0.08, 0, 0.28, IRON),
            cyl("bollard.head", 0.11, 0.28, 0.34, IRON)]


def pier_end(axis):
    """A pier's open end: a fender beam across it, and an iron ladder from the
    water up past the deck to a handhold either side."""
    n = f"pier_end_{axis}"
    parts = [cbox(n, axis, -0.5, 0.5, -0.06, 0.06, RIVER - 0.24, RIVER - 0.08, WOOD)]
    for s in (-1, 1):
        parts.append(cbox(f"{n}.stile{s}", axis, s * 0.18 - 0.025, s * 0.18 + 0.025, 0.06, 0.11, 0, RIVER + 0.4, IRON))
    rung = 0.2
    while rung < RIVER:
        parts.append(cbox(f"{n}.rung{rung:.2f}", axis, -0.18, 0.18, 0.07, 0.1, rung, rung + 0.025, IRON))
        rung += 0.25
    return parts


PORT = {"quay_corner": quay_corner, "quay_face_in": quay_face_in, "quay_cope_corner": quay_cope_corner, "pier_pile": pier_pile, "bollard": bollard}
for ax in ("x", "y"):
    PORT[f"quay_face_{ax}"] = lambda ax=ax: quay_face(ax)
    PORT[f"quay_cope_{ax}"] = lambda ax=ax: quay_cope(ax)
    PORT[f"pier_deck_{ax}"] = lambda ax=ax: pier_deck(ax)
    PORT[f"pier_end_{ax}"] = lambda ax=ax: pier_end(ax)
    PORT[f"pier_side_{ax}"] = lambda ax=ax: pier_side(ax)
PORT_FLAT = ["quay_cope_x", "quay_cope_y", "quay_cope_corner", "pier_deck_x", "pier_deck_y"]
