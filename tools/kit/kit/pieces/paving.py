"""Open ground laid in stone: each kind one patch a few tiles a side that
repeats, cut into a piece a tile, `<kind>_<i><j>`. A stone runs on over a
tile's edge into the next piece, so no grid shows; the game picks a tile's
piece by where the tile lies in the patch."""

import math
import random

from mathutils import Vector

from ..geom import box, solid
from ..materials import BRICKS, CLAY_TILES, COBBLE_STONES, GRANITE, HOLE, MARBLE, MORTAR, QUAY_FLAGS, SOOT

PATCH = 4


def _clip(poly, a, b, c):
    """`poly` cut to where a x + b y <= c."""
    out = []
    for k, p in enumerate(poly):
        q = poly[(k + 1) % len(poly)]
        dp, dq = a * p[0] + b * p[1] - c, a * q[0] + b * q[1] - c
        if dp <= 0:
            out.append(p)
        if (dp <= 0) != (dq <= 0):
            t = dp / (dp - dq)
            out.append((p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t))
    return out


def _inset(poly, by):
    """Each edge of a convex `poly` pushed in by `by`."""
    n = len(poly)
    cx, cy = sum(p[0] for p in poly) / n, sum(p[1] for p in poly) / n
    out = list(poly)
    for k in range(n):
        p, q = poly[k], poly[(k + 1) % n]
        a, b = q[1] - p[1], p[0] - q[0]
        length = math.hypot(a, b)
        if length < 1e-9:
            continue
        a, b = a / length, b / length
        c = a * p[0] + b * p[1]
        if a * cx + b * cy > c:
            a, b, c = -a, -b, -c
        out = _clip(out, a, b, c - by)
        if len(out) < 3:
            return []
    return out


def _rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def _cut_stone(name, poly, z0, z1, material):
    """A prism without the sides on the tile's edge, where the stone runs on
    into the next piece: drawn, they showed as a dark notch across the joint.
    Each is closed with nothing instead, or the stone's inside showed through
    it, a dark line down a seam wherever the next tile was drawn under it."""
    m = len(poly)
    verts = [Vector((x, y, z0)) for x, y in poly] + [Vector((x, y, z1)) for x, y in poly]
    faces = [list(range(m)), list(range(2 * m - 1, m - 1, -1))]
    cuts = []
    for i in range(m):
        p, q = poly[i], poly[(i + 1) % m]
        side = [i, (i + 1) % m, m + (i + 1) % m, m + i]
        if any(abs(p[c]) > 0.499 and abs(q[c]) > 0.499 and abs(p[c] - q[c]) < 1e-6 for c in (0, 1)):
            cuts.append(side)
            continue
        faces.append(side)
    return [solid(name, verts, faces, material)] + [
        solid(f"{name}.cut{k}", [verts[v] for v in side], [[0, 1, 2, 3]], HOLE) for k, side in enumerate(cuts)
    ]


def _tile(n, stones, ti, tj, grout, rounded, bed):
    """The patch's tile (ti, tj) of `stones`, each (outline, material,
    height), about the tile's middle, on a bed of `bed`, or on the bare
    ground where there is none."""
    parts = [box(n, (-0.5, -0.5, 0), (0.5, 0.5, 0.002), bed)] if bed else []
    k = 0
    for cell, material, high in stones:
        cell = _inset(cell, grout / 2)
        if len(cell) < 3:
            continue
        for wx in (-PATCH, 0, PATCH):
            for wy in (-PATCH, 0, PATCH):
                moved = [(x + wx - ti - 0.5, y + wy - tj - 0.5) for x, y in cell]
                if min(x for x, _ in moved) > 0.5 or max(x for x, _ in moved) < -0.5:
                    continue
                if min(y for _, y in moved) > 0.5 or max(y for _, y in moved) < -0.5:
                    continue
                for z0, z1, poly in ((0.0, high - rounded / 2, moved), (high - rounded / 2, high, _inset(moved, rounded))):
                    for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        poly = _clip(poly, a, b, 0.5)
                    if len(poly) < 3:
                        continue
                    parts.extend(_cut_stone(f"{n}.{k}", poly, z0, z1, material))
                    k += 1
    return parts


def cobbles():
    """A jittered grid's cells, each its own size and shape, wrapped so the
    patch's far edge meets its near one."""
    rng = random.Random(7)
    n = PATCH * 4
    step = PATCH / n
    sites = {}
    for j in range(n):
        for i in range(n):
            sites[i, j] = ((i + 0.5 + rng.uniform(-0.36, 0.36)) * step, (j + 0.5 + rng.uniform(-0.36, 0.36)) * step)
    stones = []
    for (i, j), (x, y) in sites.items():
        cell = _rect(x - 2 * step, y - 2 * step, x + 2 * step, y + 2 * step)
        for dj in range(-2, 3):
            for di in range(-2, 3):
                if di == dj == 0:
                    continue
                wi, wj = (i + di) % n, (j + dj) % n
                ox = sites[wi, wj][0] + (i + di - wi) * step
                oy = sites[wi, wj][1] + (j + dj - wj) * step
                cell = _clip(cell, ox - x, oy - y, ((ox * ox + oy * oy) - (x * x + y * y)) / 2)
        stones.append((cell, rng.choice(COBBLE_STONES), rng.uniform(0.04, 0.06)))
    return stones


def _frayed(keep, seed):
    """The cobbles thinned to `keep` of them and sunk into the earth, for the
    ground a town's paving gives out over: the stones were taken for walls or
    trodden under, so the street fades into the dirt rather than stopping."""

    def stones():
        rng = random.Random(seed)
        return [(cell, material, high * 0.6) for cell, material, high in cobbles() if rng.random() < keep]

    return stones


def _courses(seed, deep, lengths, materials, high):
    """Rows `deep` across the patch, each of stones of `lengths` from its own
    start, so no two rows' joints line up."""
    rng = random.Random(seed)
    stones = []
    for row in range(round(PATCH / deep)):
        y = row * deep
        x = rng.uniform(0, max(lengths))
        start = x
        while x < start + PATCH - 1e-6:
            length = min(rng.choice(lengths), start + PATCH - x)
            stones.append((_rect(x, y, x + length, y + deep), rng.choice(materials), high + rng.uniform(-0.005, 0.005)))
            x += length
    return stones


def marble():
    """Polished flags in long courses, for where the rich walk."""
    return _courses(11, 0.5, (0.5, 0.75, 1.0), MARBLE, 0.05)


def granite():
    """Dressed setts in tight courses."""
    return _courses(13, 0.25, (0.25, 0.33, 0.4), GRANITE, 0.05)


def quay_flags():
    """Big dressed flags in broad courses, for a quay a wagon is loaded on."""
    return _courses(31, 0.5, (0.5, 0.75, 1.0), QUAY_FLAGS, 0.05)


def brick():
    """Bricks laid in basketweave: pairs turned each way, square by square."""
    rng = random.Random(17)
    stones, size, w = [], 0.25, 0.125
    for j in range(round(PATCH / size)):
        for i in range(round(PATCH / size)):
            x, y = i * size, j * size
            for k in range(2):
                if (i + j) % 2:
                    r = _rect(x, y + k * w, x + size, y + (k + 1) * w)
                else:
                    r = _rect(x + k * w, y, x + (k + 1) * w, y + size)
                stones.append((r, rng.choice(BRICKS), 0.045))
    return stones


def clay():
    """Fired clay tiles, square on, a few chipped smaller."""
    rng = random.Random(19)
    stones, size = [], 1 / 3
    for j in range(round(PATCH / size)):
        for i in range(round(PATCH / size)):
            chip = rng.choice((0.0, 0.0, 0.0, 0.02))
            stones.append((_rect(i * size + chip, j * size + chip, (i + 1) * size - chip, (j + 1) * size - chip), rng.choice(CLAY_TILES), 0.04))
    return stones


# Each kind: its stones, the joint between two, how far the top's edge is
# rounded off, and what shows in the joints.
KINDS = {
    "cobble": (cobbles, 0.035, 0.03, SOOT),
    "marble": (marble, 0.022, 0.01, MORTAR),
    "granite": (granite, 0.032, 0.02, SOOT),
    "brick": (brick, 0.018, 0.01, MORTAR),
    "quay_flags": (quay_flags, 0.035, 0.015, SOOT),
    "clay": (clay, 0.03, 0.012, MORTAR),
    "cobble_loose": (_frayed(0.6, 23), 0.05, 0.03, None),
    "cobble_scatter": (_frayed(0.25, 29), 0.06, 0.03, None),
}

PAVING = {}
PAVING_FLAT = []
for _kind, (_stones, _grout, _rounded, _bed) in KINDS.items():
    for _j in range(PATCH):
        for _i in range(PATCH):
            name = f"{_kind}_{_i}{_j}"
            PAVING[name] = lambda name=name, s=_stones, i=_i, j=_j, g=_grout, r=_rounded, b=_bed: _tile(name, s(), i, j, g, r, b)
            PAVING_FLAT.append(name)
