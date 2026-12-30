"""A port's furnishing: water stairs down a quay's face, a hull on its
stocks and the ways it is launched down, a warehouse's hoist and loft door,
a fish market's crates and slab, a sailors' bunks, a lookout's beacon, and
the harbour's, shipyard's and fish market's signs. A hull runs `_y` keel
north-south, its bow north."""

import math

from mathutils import Vector

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403
from .city import RIVER
from .village import rod, sign

# Keel on its blocks, the rail a body's height over it, the beam wider than
# the tile so a slip reads as a ship and not a trough.
KEEL = 0.55
DEPTH = 1.9
BEAM_HALF = 1.15
FRAME_STEPS = 9
PLANKED = 5


def bilge(t):
    """Across and up from the keel, a fraction `t` of the way to the rail."""
    a = t * math.pi / 2
    return BEAM_HALF * math.sin(a), KEEL + DEPTH * (1 - math.cos(a))


def ways(n):
    """The two greased timbers a hull slides down, on sleepers."""
    parts = []
    for k, y in enumerate((-0.3, 0.2)):
        parts.append(box(f"{n}.sleeper{k}", (-0.85, y - 0.06, 0), (0.85, y + 0.06, 0.06), DARK_OAK))
    for s in (-1, 1):
        parts.append(box(f"{n}.way{s}", (s * 0.55 - 0.09, -0.5, 0.06), (s * 0.55 + 0.09, 0.5, 0.18), WOOD))
    return parts


def hull(kind):
    """A tile of a hull in frame on its stocks, keel along y: `mid` ribbed
    and planked to the turn of the bilge, `bow` narrowing to a stem raked
    forward past its tile, `stern` closing on a sternpost and transom."""
    n = f"hull_{kind}_y"
    if kind == "bow":
        def narrow(y):
            return 1.0 - 0.88 * (y + 0.5)
    elif kind == "stern":
        def narrow(y):
            return 0.62 + 0.38 * (y + 0.5)
    else:
        def narrow(y):
            return 1.0

    def at(t, y, s, out=1.0):
        x, z = bilge(t)
        return Vector((s * x * narrow(y) * out, y, z))

    parts = ways(n)
    parts += [
        box(f"{n}.block", (-0.26, -0.22, 0.06), (0.26, 0.22, KEEL - 0.22), DARK_OAK),
        box(f"{n}.wedge", (-0.2, -0.18, KEEL - 0.22), (0.2, 0.18, KEEL - 0.1), WOOD),
        box(n, (-0.09, -0.5, KEEL - 0.1), (0.09, 0.5, KEEL + 0.1), DARK_OAK),
    ]
    for j, y in enumerate((-0.25, 0.25)):
        if kind == "bow" and y > 0.3:
            continue
        for s in (-1, 1):
            for k in range(FRAME_STEPS):
                parts.append(rod(f"{n}.rib{j}{s}{k}", at(k / FRAME_STEPS, y, s), at((k + 1) / FRAME_STEPS, y, s), 0.08, WOOD))
    for s in (-1, 1):
        for k in range(1, PLANKED + 1):
            t = k / FRAME_STEPS
            parts.append(rod(f"{n}.strake{s}{k}", at(t, -0.5, s, 1.04), at(t, 0.5, s, 1.04), 0.13, BOARD))
        parts.append(rod(f"{n}.rail{s}", at(1.0, -0.5, s, 1.02), at(1.0, 0.5, s, 1.02), 0.1, DARK_OAK))
        shore_top = at(0.55, 0.0, s, 1.08)
        parts.append(rod(f"{n}.shore{s}", Vector((s * (BEAM_HALF + 0.55), 0.0, 0.0)), shore_top, 0.08, DARK_OAK))
    if kind == "bow":
        top = KEEL + DEPTH + 0.35
        stem = [Vector((0, 0.45 + 0.4 * math.sin(a), KEEL + (top - KEEL) * (1 - math.cos(a))))
                for a in (math.pi / 2 * k / 6 for k in range(7))]
        for k in range(6):
            parts.append(rod(f"{n}.stem{k}", stem[k], stem[k + 1], 0.13, DARK_OAK))
    if kind == "stern":
        top = KEEL + DEPTH + 0.2
        parts.append(box(f"{n}.post", (-0.08, -0.58, KEEL - 0.1), (0.08, -0.44, top), DARK_OAK))
        for k in range(4):
            z = KEEL + DEPTH * (0.4 + 0.2 * k)
            x, _ = bilge(0.35 + 0.22 * k)
            half = min(x, BEAM_HALF) * narrow(-0.5)
            parts.append(box(f"{n}.transom{k}", (-half, -0.56, z - 0.07), (half, -0.46, z + 0.07), BOARD))
    return parts


def slipway():
    return ways("slipway_y")


def hoist():
    """Out of a south wall at the top of its storey: a beam on a knee, a
    sheave at its end, the fall run back over it and the whip hanging to
    the head of the door below with its hook and a bale on it."""
    n = "hoist_x"
    z = STOREY - 0.42
    end = -1.15
    parts = [
        box(n, (-0.09, end, z), (0.09, HALF, z + 0.18), DARK_OAK),
        rod(f"{n}.knee", Vector((0, -HALF - 0.02, z - 0.75)), Vector((0, -0.7, z)), 0.09, DARK_OAK),
        box(f"{n}.cheek0", (-0.07, end + 0.02, z - 0.3), (-0.04, end + 0.24, z), IRON),
        box(f"{n}.cheek1", (0.04, end + 0.02, z - 0.3), (0.07, end + 0.24, z), IRON),
        cyl(f"{n}.sheave", 0.11, -0.04, 0.04, WOOD, 10, (end + 0.13, z - 0.15), "x"),
        box(f"{n}.fall", (-0.02, end + 0.1, z + 0.18), (0.02, -HALF, z + 0.21), STRAW),
    ]
    low = DOOR_HIGH + LINTEL + 0.35 - STOREY
    parts += [
        box(f"{n}.whip", (-0.02, end + 0.0, low + 0.12), (0.02, end + 0.04, z - 0.2), STRAW),
        box(f"{n}.hook", (-0.04, end - 0.02, low), (0.04, end + 0.06, low + 0.12), IRON),
    ]
    return parts


def loft_door():
    """A loading door in the face of a south wall, one leaf swung back flat
    against it and one shut, a dark way in behind them and a sill to land a
    load on."""
    n = "loft_door_x"
    out = -HALF - 0.005
    head = DOOR_HIGH
    parts = [
        box(f"{n}.dark", (-0.4, out - 0.02, 0.1), (0.0, out, head), SOOT),
        box(f"{n}.sill", (-0.5, out - 0.28, 0.0), (0.5, out, 0.1), DARK_OAK),
        box(f"{n}.jl", (-0.5, out - 0.06, 0.1), (-0.4, out, head), WOOD),
        box(f"{n}.jr", (0.4, out - 0.06, 0.1), (0.5, out, head), WOOD),
        box(n, (-0.5, out - 0.06, head), (0.5, out, head + LINTEL), WOOD),
        box(f"{n}.shut", (0.0, out - 0.05, 0.12), (0.4, out - 0.01, head - 0.02), BOARD),
        box(f"{n}.open", (-0.95, out - 0.05, 0.12), (-0.55, out - 0.01, head - 0.02), BOARD),
    ]
    for k, z in enumerate((0.45, head - 0.4)):
        parts.append(box(f"{n}.strap{k}", (0.02, out - 0.07, z), (0.38, out - 0.04, z + 0.06), IRON))
        parts.append(box(f"{n}.ostrap{k}", (-0.93, out - 0.07, z), (-0.57, out - 0.04, z + 0.06), IRON))
    parts.append(rod(f"{n}.brace", Vector((0.04, out - 0.06, 0.5)), Vector((0.36, out - 0.06, head - 0.35)), 0.05, DARK_OAK))
    return parts


def fish(n, x, y, z, turn, long=0.22):
    """One fish lying on its side: a body tapering to its head and a fork
    of a tail, silver above and pale under."""
    c, s = math.cos(turn), math.sin(turn)

    def p(a, b, h):
        return Vector((x + a * c - b * s, y + a * s + b * c, z + h))

    half = long / 2
    body = [p(-half, 0, 0), p(-half * 0.2, -0.045, 0), p(half * 0.7, -0.03, 0), p(half, 0, 0), p(half * 0.7, 0.03, 0), p(-half * 0.2, 0.045, 0)]
    parts = [prism(f"{n}", body, Vector((0, 0, 0.05)), FISH)]
    parts.append(prism(f"{n}.belly", [v + Vector((0, 0, 0.05)) for v in body[1:3]] + [p(half * 0.5, 0, 0.05), p(-half * 0.3, 0, 0.05)],
                       Vector((0, 0, 0.012)), LINEN))
    parts.append(prism(f"{n}.tail", [p(-half, 0, 0.005), p(-half - 0.07, -0.05, 0.005), p(-half - 0.05, 0, 0.005), p(-half - 0.07, 0.05, 0.005)],
                       Vector((0, 0, 0.035)), FISH))
    return parts


def fish_crate():
    """A shallow fish box of slats, its catch heaped over the brim."""
    n = "fish_crate"
    top = 0.32
    parts = [
        box(n, (-0.3, -0.24, 0), (0.3, 0.24, top - 0.06), BOARD),
        box(f"{n}.rim0", (-0.31, -0.25, top - 0.08), (0.31, -0.2, top), WOOD),
        box(f"{n}.rim1", (-0.31, 0.2, top - 0.08), (0.31, 0.25, top), WOOD),
        box(f"{n}.rim2", (-0.31, -0.25, top - 0.08), (-0.26, 0.25, top), WOOD),
        box(f"{n}.rim3", (0.26, -0.25, top - 0.08), (0.31, 0.25, top), WOOD),
        box(f"{n}.slat", (-0.31, -0.25, 0.08), (0.31, 0.25, 0.12), DARK_OAK),
        box(f"{n}.ice", (-0.26, -0.2, top - 0.08), (0.26, 0.2, top - 0.04), LINEN),
    ]
    rng = [(-0.12, -0.08, 0.3), (0.1, -0.1, -0.2), (-0.05, 0.09, 2.9), (0.13, 0.07, 3.4), (0.0, 0.0, 1.2)]
    for k, (x, y, turn) in enumerate(rng):
        parts += fish(f"{n}.f{k}", x, y, top - 0.04 + (0.05 if k == 4 else 0.0), turn)
    return parts


COUNTER_TOP = TABLE + 0.2


def fish_counter(axis):
    """A fishmonger's slab: a trestle board, its top tilted to the buyer on
    the south, fish laid across it in a row and a cleaver at its end."""
    n = f"fish_counter_{axis}"
    back, front = COUNTER_TOP + 0.08, COUNTER_TOP - 0.06
    parts = [
        cbox(f"{n}.plinth", "x", -0.5, 0.5, -0.2, 0.2, 0, 0.08, SOOT),
        cbox(f"{n}.body", "x", -0.5, 0.5, -0.22, 0.22, 0.08, front - 0.04, BOARD),
        prism(n, [Vector((-0.5, -0.27, front - 0.04)), Vector((-0.5, 0.27, back - 0.04)), Vector((-0.5, 0.27, back)), Vector((-0.5, -0.27, front))],
              Vector((1.0, 0, 0)), ASHLAR),
        cbox(f"{n}.lip", "x", -0.5, 0.5, -0.3, -0.25, front - 0.06, front + 0.04, WOOD),
    ]
    for k, x in enumerate((-0.33, -0.11, 0.11, 0.33)):
        y = -0.12 + 0.12 * (k % 2)
        z = front + (back - front) * ((y + 0.27) / 0.54)
        parts += fish(f"{n}.f{k}", x, y, z, math.pi / 2 + 0.2 * (k % 2 - 0.5), 0.26)
    parts += [
        box(f"{n}.blade", (0.36, 0.08, back - 0.02), (0.48, 0.2, back + 0.0), IRON_LIT),
        box(f"{n}.haft", (0.38, -0.02, back - 0.02), (0.46, 0.08, back + 0.01), DARK_OAK),
    ]
    return parts if axis == "x" else rot("", parts, 1)


UPPER = 1.3


def bunk_half(axis, head):
    """Half of two berths one over the other, a tile, as `bed_half` is laid:
    along `y` the head north, along `x` west; posts at its corners carry the
    upper berth, and a ladder climbs the foot."""
    def b(name, lo, hi, material):
        if axis == "x":
            (x0, y0, z0), (x1, y1, z1) = lo, hi
            lo, hi = (-y1, x0, z0), (-y0, x1, z1)
        return box(name, lo, hi, material)

    frame, mattress = BED - 0.22, BED - 0.06
    n = f"bunk_{'head' if head else 'foot'}_{axis}"
    y0, y1 = (-0.5, 0.42) if head else (-0.45, 0.5)
    end = 0.35 if head else -0.48
    parts = []
    for z, tag in ((0.0, "lo"), (UPPER, "up")):
        parts += [
            b(f"{n}.{tag}" if tag == "up" else n, (-0.4, y0, z + frame - 0.12), (0.4, y1, z + frame), WOOD),
            b(f"{n}.{tag}.mattress", (-0.36, y0, z + frame), (0.36, y1 - 0.06, z + mattress), STRAW),
        ]
        if head:
            parts.append(b(f"{n}.{tag}.pillow", (-0.3, -0.02, z + mattress), (0.3, 0.3, z + BED + 0.05), LINEN))
            parts.append(b(f"{n}.{tag}.blanket", (-0.38, -0.5, z + mattress), (0.38, -0.15, z + BED), CLOTH if tag == "lo" else BLUE))
        else:
            parts.append(b(f"{n}.{tag}.blanket", (-0.38, -0.45, z + mattress), (0.38, 0.5, z + BED), CLOTH if tag == "lo" else BLUE))
    top = UPPER + BED + 0.3
    for s in (-1, 1):
        parts.append(b(f"{n}.post{s}", (s * 0.42 - 0.05, end, 0), (s * 0.42 + 0.05, end + 0.1, top), DARK_OAK))
    parts.append(b(f"{n}.rail", (-0.42, -0.05 if head else -0.5, UPPER + BED + 0.05), (-0.38, y1 - 0.06, UPPER + BED + 0.12), DARK_OAK))
    parts.append(b(f"{n}.board", (-0.45, end, frame), (0.45, end + 0.08, frame + 0.3), WOOD))
    if not head:
        for k in range(3):
            z = 0.55 + k * 0.32
            parts.append(b(f"{n}.rung{k}", (0.32, -0.5, z), (0.44, -0.44, z + 0.05), WOOD))
    return parts


def beacon():
    """A lookout's fire: an iron basket of coals on a post from a stone
    plinth, a flame in it to be seen across the water."""
    n = "beacon"
    post = 1.5
    parts = [
        box(f"{n}.plinth", (-0.26, -0.26, 0), (0.26, 0.26, 0.3), STONE),
        box(f"{n}.cap", (-0.2, -0.2, 0.3), (0.2, 0.2, 0.38), ASHLAR),
        cyl(n, 0.06, 0.38, post, IRON, 8),
        cyl(f"{n}.pan", 0.26, post, post + 0.06, IRON, 10),
        cyl(f"{n}.coals", 0.22, post + 0.06, post + 0.16, EMBER, 10),
        cyl(f"{n}.band", 0.3, post + 0.36, post + 0.4, IRON, 10),
    ]
    for k in range(8):
        a = math.pi / 4 * k
        lo = Vector((0.24 * math.cos(a), 0.24 * math.sin(a), post + 0.02))
        hi = Vector((0.3 * math.cos(a), 0.3 * math.sin(a), post + 0.42))
        parts.append(rod(f"{n}.bar{k}", lo, hi, 0.035, IRON))
    for k, (r, h) in enumerate(((0.18, 0.45), (0.12, 0.65), (0.06, 0.8))):
        rim = [Vector((r * math.cos(math.pi / 3 * j), r * math.sin(math.pi / 3 * j), post + 0.16 + 0.04 * k)) for j in range(6)]
        parts.append(solid(f"{n}.flame{k}", rim + [Vector((0, 0, post + 0.16 + h))],
                           [[5, 4, 3, 2, 1, 0]] + [[j, (j + 1) % 6, 6] for j in range(6)], GLOW if k else EMBER))
    return parts


STEP_RISE = 0.25
STEP_RUN = 0.26


def quay_steps():
    """Water stairs stood on the water against a quay's face, as the face
    is, and run out from it down to the water on the south: a stone flight
    a tile wide between cheeks, from under the coping to the waterline,
    weed on the steps the tide covers."""
    n = "quay_steps_s"
    out0 = -0.2
    parts = []
    steps = round(RIVER / STEP_RISE) - 1
    for k in range(steps):
        top = RIVER - 0.1 - STEP_RISE * k
        y1 = out0 - STEP_RUN * k
        y0 = y1 - STEP_RUN
        parts.append(box(n if k == 0 else f"{n}.{k}", (-0.42, y0, 0), (0.42, y1, top - 0.04), STONE))
        parts.append(box(f"{n}.tread{k}", (-0.42, y0 - 0.02, top - 0.04), (0.42, y1, top), ALGAE[1] if top < 0.5 else ASHLAR))
    end = out0 - STEP_RUN * steps
    for s in (-1, 1):
        hi0, hi1 = RIVER + 0.08, RIVER - 0.1 - STEP_RISE * (steps - 1) + 0.08
        outline = [Vector((s * 0.42, out0, hi0 - 0.3)), Vector((s * 0.42, end, hi1 - 0.3)), Vector((s * 0.42, end, hi1)), Vector((s * 0.42, out0, hi0))]
        parts.append(prism(f"{n}.cheek{s}", outline, Vector((s * 0.1, 0, 0)), ASHLAR))
    parts.append(box(f"{n}.weed", (-0.52, end, 0), (0.52, out0, 0.1), ALGAE[0]))
    return parts


HARBOUR_TRADES = ("harbour", "shipyard", "fish")
# Hung out of a wall as a sign is, and turned with it.
HUNG = {"hoist": hoist, "loft_door": loft_door}

HARBOUR = {
    "hull_bow_y": lambda: hull("bow"),
    "hull_mid_y": lambda: hull("mid"),
    "hull_stern_y": lambda: hull("stern"),
    "hull_bow_x": lambda: rot("", hull("bow"), 1),
    "hull_mid_x": lambda: rot("", hull("mid"), 1),
    "hull_stern_x": lambda: rot("", hull("stern"), 1),
    "slipway_y": slipway,
    "slipway_x": lambda: rot("", slipway(), 1),
    "fish_crate": fish_crate,
    "beacon": beacon,
}
for ax in ("x", "y"):
    HARBOUR[f"fish_counter_{ax}"] = lambda ax=ax: fish_counter(ax)
    HARBOUR[f"bunk_head_{ax}"] = lambda ax=ax: bunk_half(ax, True)
    HARBOUR[f"bunk_foot_{ax}"] = lambda ax=ax: bunk_half(ax, False)
# Against the east and south walls, the north original turned.
for wall, q in (("e", -1), ("s", 2)):
    HARBOUR[f"bunk_head_{wall}"] = lambda q=q: rot("", bunk_half("y", True), q)
    HARBOUR[f"bunk_foot_{wall}"] = lambda q=q: rot("", bunk_half("y", False), q)
# `_x` hangs out of a south wall, `_y` an east, `_n` and `_w` the back two.
for wall, q in (("x", 0), ("y", 1), ("n", 2), ("w", -1)):
    for name, build in HUNG.items():
        HARBOUR[f"{name}_{wall}"] = lambda build=build, q=q: rot("", build(), q)
    for trade in HARBOUR_TRADES:
        HARBOUR[f"sign_{trade}_{wall}"] = lambda trade=trade, q=q: rot("", sign(trade, "x"), q)
# Named for the side of its edge the water is on.
for side, q in (("s", 0), ("e", 1), ("n", 2), ("w", -1)):
    HARBOUR[f"quay_steps_{side}"] = lambda q=q: rot("", quay_steps(), q)
HARBOUR_FLAT = []
