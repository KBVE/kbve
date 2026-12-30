"""A house's pieces: stone and timber-frame walls with their windows, doors,
stubs and corners, partitions, gables, the clay roof, hearth and chimney,
floors and stairs, and the furniture a body sits and lies at."""

import math

import bpy
from mathutils import Matrix, Vector

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403

# Walls. A storey is one STOREY tall, floor to floor.
STUB = 0.6
POSTW = 0.07
BEAM = 0.12
PROUD = 0.03
PT = 0.16
PHALF = PT / 2
PLANK = 0.1
# A partition stops under the planks of the floor above it.
PT_TOP = STOREY - PLANK - 0.005
WIN_A = 0.25
WIN_Z0 = 0.9
# The window's head lines up with a door's.
WIN_Z1 = DOOR_HIGH
GAP = DOOR_WIDE / 2


def c_frame(name, axis, thick, z0, z1, sill=True, top=True, brace=False, mid=False):
    """A timber frame's oak, proud of both faces of a wall `thick` through."""
    t0, t1 = -thick / 2 - PROUD, thick / 2 + PROUD
    parts = [
        cbox(f"{name}.pl", axis, -0.5, -0.5 + POSTW, t0, t1, z0, z1, WOOD),
        cbox(f"{name}.pr", axis, 0.5 - POSTW, 0.5, t0, t1, z0, z1, WOOD),
    ]
    if sill:
        parts.append(cbox(f"{name}.sill", axis, -0.5, 0.5, t0, t1, z0, z0 + BEAM, WOOD))
    if top:
        parts.append(cbox(f"{name}.top", axis, -0.5, 0.5, t0, t1, z1 - BEAM, z1, WOOD))
    if mid:
        parts.append(cbox(f"{name}.rail", axis, -0.5, 0.5, t0, t1, WIN_Z0 - BEAM, WIN_Z0, WOOD))
    if brace:
        a0, a1, b0, b1 = -0.5 + POSTW, 0.5 - POSTW, WIN_Z0, z1 - BEAM
        outline = [(a0, b0), (a0 + BEAM, b0), (a1, b1), (a1 - BEAM, b1)]
        parts.append(cprism(f"{name}.brace", axis, outline, WOOD, t0, t1))
    return parts


def close_studded(name, axis, thick, z0, z1, clear=0.0, sill=True, top=True):
    """A close-studded front's dark oak, proud of both faces: studs a quarter
    apart between a sill and a top beam, railed at a window's sill, and none
    across an opening `clear` either side of the middle."""
    t0, t1 = -thick / 2 - PROUD, thick / 2 + PROUD
    parts = [
        cbox(f"{name}.pl", axis, -0.5, -0.5 + POSTW, t0, t1, z0, z1, DARK_OAK),
        cbox(f"{name}.pr", axis, 0.5 - POSTW, 0.5, t0, t1, z0, z1, DARK_OAK),
    ]
    for i, x in enumerate((-0.25, 0.0, 0.25)):
        if abs(x) - POSTW / 2 >= clear or not clear:
            parts.append(cbox(f"{name}.stud{i}", axis, x - POSTW / 2, x + POSTW / 2, t0, t1, z0, z1, DARK_OAK))
    if sill:
        parts.append(cbox(f"{name}.sill", axis, -0.5, 0.5, t0, t1, z0, z0 + BEAM, DARK_OAK))
    if top:
        parts.append(cbox(f"{name}.top", axis, -0.5, 0.5, t0, t1, z1 - BEAM, z1, DARK_OAK))
    if z1 > WIN_Z0:
        parts.append(cbox(f"{name}.rail", axis, -0.5, 0.5, t0, t1, WIN_Z0 - BEAM, WIN_Z0, DARK_OAK))
    return parts


# Each wall's stuff by its prefix: stone, a timber frame, and a close-studded
# front.
MATERIALS = ("st", "tf", "ht")
# What fills between a wall's frame, and what its frame is of.
FILL = {"st": STONE, "tf": PLASTER, "ht": OCHRE}
OAK = {"st": WOOD, "tf": WOOD, "ht": DARK_OAK}


def frame(m, name, axis, thick, z0, z1, clear=0.0, **kw):
    """A wall's timbers in `m`'s manner: none in stone."""
    if m == "tf":
        return c_frame(name, axis, thick, z0, z1, **kw)
    if m == "ht":
        return close_studded(name, axis, thick, z0, z1, clear, kw.get("sill", True), kw.get("top", True))
    return []


def wall(m, axis):
    n = f"{m}_wall_{axis}"
    if m == "st":
        return [cbox(n, axis, -0.5, 0.5, -HALF, HALF, 0, STOREY, STONE)]
    return [cbox(n, axis, -0.5, 0.5, -HALF, HALF, 0, STOREY, FILL[m])] + frame(m, n, axis, WALL, 0, STOREY, brace=True, mid=True)


def window(m, axis):
    """A glazed window, framed and silled alike on both faces, since either
    may be the one in sight, its head level with a door's."""
    n = f"{m}_window_{axis}"
    fill = FILL[m]
    a, z0, z1 = WIN_A, WIN_Z0, WIN_Z1
    mid = (z0 + z1) / 2
    parts = [
        cbox(f"{n}.l", axis, -0.5, -a, -HALF, HALF, 0, STOREY, fill),
        cbox(f"{n}.r", axis, a, 0.5, -HALF, HALF, 0, STOREY, fill),
        cbox(f"{n}.b", axis, -a, a, -HALF, HALF, 0, z0, fill),
        cbox(f"{n}.t", axis, -a, a, -HALF, HALF, z1, STOREY, fill),
        cbox(f"{n}.sill", axis, -a - 0.08, a + 0.08, -HALF - 0.06, HALF + 0.06, z0 - 0.1, z0, WOOD),
        cbox(f"{n}.head", axis, -a - 0.08, a + 0.08, -HALF - 0.04, HALF + 0.04, z1, z1 + LINTEL, WOOD),
        cbox(f"{n}.jl", axis, -a - 0.06, -a, -HALF - 0.03, HALF + 0.03, z0, z1, WOOD),
        cbox(f"{n}.jr", axis, a, a + 0.06, -HALF - 0.03, HALF + 0.03, z0, z1, WOOD),
        cbox(f"{n}.glass", axis, -a, a, -0.025, 0.025, z0, z1, GLASS),
        cbox(f"{n}.mull", axis, -0.03, 0.03, -0.06, 0.06, z0, z1, WOOD),
        cbox(f"{n}.tran", axis, -a, a, -0.06, 0.06, mid - 0.03, mid + 0.03, WOOD),
    ]
    parts += frame(m, n, axis, WALL, 0, STOREY, clear=a + 0.06)
    return parts


def stained(m, axis):
    """A window as `window` is, its glass four leaded panes of colour."""
    n = f"{m}_stained_{axis}"
    a, z0, z1 = WIN_A, WIN_Z0, WIN_Z1
    mid = (z0 + z1) / 2
    panes = [
        (-a, 0.0, z0, mid, STAIN_RED),
        (0.0, a, z0, mid, STAIN_BLUE),
        (-a, 0.0, mid, z1, STAIN_GOLD),
        (0.0, a, mid, z1, STAIN_GREEN),
    ]
    parts = without_glass(window(m, axis))
    for i, (x0, x1, lo, hi, stain) in enumerate(panes):
        parts.append(cbox(f"{n}.pane{i}", axis, x0, x1, -0.025, 0.025, lo, hi, stain))
    return parts


def without_glass(parts):
    """`parts` with their clear glass taken out of the scene as well as the
    list, for a piece that glazes the opening itself."""
    kept = []
    for part in parts:
        if part.name.endswith(".glass"):
            bpy.data.objects.remove(part, do_unlink=True)
        else:
            kept.append(part)
    return kept


def leaf(axis):
    """A door shut in a doorway: oak boards across its whole gap, banded in
    iron, standing in the wall's middle."""
    n = f"door_leaf_{axis}"
    return [
        cbox(n, axis, -GAP, GAP, -0.05, 0.05, 0, DOOR_HIGH, BOARD),
        cbox(f"{n}.band0", axis, -GAP, GAP, -0.065, 0.065, 0.35, 0.42, IRON),
        cbox(f"{n}.band1", axis, -GAP, GAP, -0.065, 0.065, DOOR_HIGH - 0.42, DOOR_HIGH - 0.35, IRON),
        cbox(f"{n}.ring", axis, GAP - 0.18, GAP - 0.1, -0.08, 0.08, 0.95, 1.05, IRON),
    ]


def door(m, axis):
    """A doorway left open: DOOR_WIDE by DOOR_HIGH between oak jambs, under an
    oak lintel, the wall carried on over it."""
    n = f"{m}_door_{axis}"
    fill = FILL[m]
    t0, t1 = -HALF - PROUD, HALF + PROUD
    head = DOOR_HIGH + LINTEL
    parts = [
        cbox(f"{n}.jl", axis, -0.5, -GAP, t0, t1, 0, DOOR_HIGH, WOOD),
        cbox(f"{n}.jr", axis, GAP, 0.5, t0, t1, 0, DOOR_HIGH, WOOD),
        cbox(f"{n}", axis, -0.5, 0.5, t0, t1, DOOR_HIGH, head, WOOD),
        cbox(f"{n}.fill", axis, -0.5, 0.5, -HALF, HALF, head, STOREY, fill),
    ]
    if m != "st":
        parts.append(cbox(f"{n}.top", axis, -0.5, 0.5, t0, t1, STOREY - BEAM, STOREY, OAK[m]))
    return parts


def stub(m, axis):
    """What a front wall leaves when the house is cut away: its foot, so the
    room's outline still reads."""
    n = f"{m}_stub_{axis}"
    if m == "st":
        return [cbox(n, axis, -0.5, 0.5, -HALF, HALF, 0, STUB, STONE)]
    return [cbox(n, axis, -0.5, 0.5, -HALF, HALF, 0, STUB, FILL[m])] + frame(m, n, axis, WALL, 0, STUB)


def corner(m, top):
    n = f"{m}_corner" + ("_stub" if top == STUB else "")
    return [box(n, (-HALF, -HALF, 0), (HALF, HALF, top), STONE if m == "st" else OAK[m])]


def pt_wall(axis):
    n = f"pt_wall_{axis}"
    return [cbox(n, axis, -0.5, 0.5, -PHALF, PHALF, 0, PT_TOP, PLASTER)] + c_frame(n, axis, PT, 0, PT_TOP, mid=True)


def pt_door(axis):
    n = f"pt_door_{axis}"
    t0, t1 = -PHALF - PROUD, PHALF + PROUD
    head = DOOR_HIGH + LINTEL
    return [
        cbox(f"{n}.jl", axis, -0.5, -GAP, t0, t1, 0, DOOR_HIGH, WOOD),
        cbox(f"{n}.jr", axis, GAP, 0.5, t0, t1, 0, DOOR_HIGH, WOOD),
        cbox(n, axis, -0.5, 0.5, t0, t1, DOOR_HIGH, head, WOOD),
        cbox(f"{n}.fill", axis, -0.5, 0.5, -PHALF, PHALF, head, PT_TOP, PLASTER),
    ]


def pt_stub(axis):
    n = f"pt_stub_{axis}"
    return [cbox(n, axis, -0.5, 0.5, -PHALF, PHALF, 0, STUB, PLASTER)] + c_frame(n, axis, PT, 0, STUB, sill=False)


# Gables, under a roof rising a unit per tile.
GABLE = {
    "rn": [(-0.5, 0), (0.5, 0), (0.5, 1)],
    "rs": [(-0.5, 0), (0.5, 0), (-0.5, 1)],
    "peak": [(-0.5, 0), (0.5, 0), (0, 0.5)],
    "fill": [(-0.5, 0), (0.5, 0), (0.5, 1), (-0.5, 1)],
}
RAKES = {"rn": [(-0.5, 0.0, 0.5, 1.0)], "rs": [(-0.5, 1.0, 0.5, 0.0)], "peak": [(-0.5, 0.0, 0.0, 0.5), (0.0, 0.5, 0.5, 0.0)]}
RAKE = 0.16


def gable(m, shape):
    n = f"{m}_gable_y_{shape}"
    if m == "st":
        return [cprism(n, "y", GABLE[shape], STONE)]
    parts = [cprism(n, "y", GABLE[shape], FILL[m])]
    t0, t1 = -HALF - PROUD, HALF + PROUD
    top = 1.0 if shape == "fill" else 0.45
    parts.append(cbox(f"{n}.stud", "y", -BEAM / 2, BEAM / 2, t0, t1, 0, top, OAK[m]))
    if shape == "fill":
        parts.append(cbox(f"{n}.top", "y", -0.5, 0.5, t0, t1, 0, BEAM, OAK[m]))
        return parts
    for a0, z0, a1, z1 in RAKES[shape]:
        # Cut square at the low end, so the rake stops at the wall top.
        run = RAKE * abs(a1 - a0) / abs(z1 - z0)
        if z1 > z0:
            outline = [(a0, z0), (a1, z1), (a1, z1 - RAKE), (a0 + run, z0)]
        else:
            outline = [(a0, z0), (a1, z1), (a1 - run, z1), (a0, z0 - RAKE)]
        parts.append(cprism(f"{n}.rake{a0}", "y", outline, OAK[m], t0, t1))
    return parts




# Roofs: a tile of slope rising a unit, named for the way it faces.
SLAB = 0.15
# An eave's overhang, short so the eave's foot stays near its origin.
EAVE = 0.15


def slope(name, face, a0, a1, h0, material, rise=1.0):
    fx, fy = FACE[face]
    up = Vector((-fx, -fy, 0))
    side = Vector((0, 1, 0)) if fx else Vector((1, 0, 0))
    h1 = h0 + (a1 - a0) * rise
    thick = SLAB * math.sqrt(1 + rise * rise)
    outline = [(a0, h0), (a1, h1), (a1, h1 + thick), (a0, h0 + thick)]
    pts = [up * a + Vector((0, 0, z)) - side * 0.5 for a, z in outline]
    axis = 0 if not fx else 1
    k = math.sqrt(1 + rise * rise) / rise

    def uv(co):
        return (co[axis], co.z * k)

    return prism(name, pts, side * 1.0, material, uv)


def cap(name, offset, z):
    s = 0.13
    pts = [Vector((-0.5, offset - s, z - s * 0.4)), Vector((-0.5, offset, z + s * 0.6)), Vector((-0.5, offset + s, z - s * 0.4)), Vector((-0.5, offset, z - s))]
    return prism(name, pts, Vector((1, 0, 0)), CLAY_RIDGE)


# Hearth and chimney: the hearth's breast reaches the storey's top, a stack
# carries it through each storey over, and `chimney` tops it out.
def hearth():
    """A fireplace against the wall on the tile's north edge, opening south."""
    return [
        box("hearth.l", (-0.48, -0.25, 0), (-0.26, 0.4, 1.1)),
        box("hearth.r", (0.26, -0.25, 0), (0.48, 0.4, 1.1)),
        box("hearth.back", (-0.26, 0.15, 0), (0.26, 0.4, 1.1)),
        box("hearth.top", (-0.48, -0.25, 0.8), (0.48, 0.4, 1.1)),
        box("hearth.mantel", (-0.52, -0.32, 1.1), (0.52, 0.4, 1.22), WOOD),
        box("hearth", (-0.3, -0.2, 1.22), (0.3, 0.4, STOREY)),
        box("hearth.soot", (-0.26, -0.25, 0), (0.26, 0.15, 0.8), SOOT),
        box("hearth.fire", (-0.16, -0.15, 0), (0.16, 0.1, 0.18), EMBER),
    ]


def chimney():
    return [
        box("chimney", (-0.3, -0.2, 0), (0.3, 0.4, 1.85)),
        box("chimney.cap", (-0.38, -0.28, 1.85), (0.38, 0.48, 2.0)),
        box("chimney.flue", (-0.18, -0.08, 2.0), (0.18, 0.28, 2.01), SOOT),
    ]


# Floors and stairs, laid flat by the game: what is walked on.
def floor_up():
    """An upper floor: its boards' top on the height it is placed at, a joist
    under them down to the ceiling of the room below."""
    return [
        box("floor_up", (-0.5, -0.5, -PLANK), (0.5, 0.5, 0), WOOD),
        box("floor_up.joist", (-0.5, -0.06, -FLOOR), (0.5, 0.06, -PLANK), WOOD),
    ]


def floor_beam(axis):
    """The beam an upper floor's open edge shows, over a stairwell."""
    return [cbox(f"floor_beam_{axis}", axis, -0.5, 0.5, -0.09, 0.09, -FLOOR, 0, WOOD)]


def gal_rail(axis):
    """A balustrade on an upper floor's edge: a newel at each end, four
    balusters, a handrail at the waist."""
    n = f"gal_rail_{axis}"
    parts = [
        cbox(f"{n}.pl", axis, -0.5, -0.42, -0.04, 0.04, 0, RAIL + 0.04, WOOD),
        cbox(f"{n}.pr", axis, 0.42, 0.5, -0.04, 0.04, 0, RAIL + 0.04, WOOD),
        cbox(f"{n}.hand", axis, -0.5, 0.5, -0.05, 0.05, RAIL - 0.08, RAIL, WOOD),
        cbox(f"{n}.foot", axis, -0.5, 0.5, -0.04, 0.04, 0, 0.06, WOOD),
    ]
    for k in range(4):
        a = -0.3 + k * 0.2
        parts.append(cbox(f"{n}.b{k}", axis, a - 0.025, a + 0.025, -0.025, 0.025, 0.06, RAIL - 0.08, WOOD))
    return parts


STAIR_IN = 0.3
STAIR_OUT = 0.38
STEPS = 2
NOSING = 0.08
CLOCKWISE = {"n": "e", "e": "s", "s": "w", "w": "n"}


def stair(rise, ccw=True, cw=True):
    """One tile of a flight climbing STAIR_RISE toward `rise`, so a storey is
    STOREY / STAIR_RISE tiles of it, each placed a rise above the last. A
    flight wider than a tile is columns of these, a stringer only on its
    outer sides (`ccw`, `cw` of the way it climbs), so treads run on across."""
    name = f"stair_{rise}" + {(True, True): "", (True, False): "_l", (False, True): "_r", (False, False): "_m"}[(ccw, cw)]
    dx, dy = FACE[rise]
    ax, ay = FACE[CLOCKWISE[rise]]
    right = ax if dy else ay
    run, up = 1 / STEPS, STAIR_RISE / STEPS

    def turn(lo, hi):
        def t(p):
            c, a, z = p
            return (c, a * dy, z) if dy else (a * dx, c, z)

        p, q = t(lo), t(hi)
        return tuple(min(u, v) for u, v in zip(p, q)), tuple(max(u, v) for u, v in zip(p, q))

    strung = {right: cw, -right: ccw}
    c0 = -STAIR_IN if strung[-1] else -0.5
    c1 = STAIR_IN if strung[1] else 0.5
    parts = []
    for k in range(STEPS):
        a0 = -0.5 + k * run
        top = (k + 1) * up
        parts.append(box(f"{name}.n{k}", *turn((c0, a0, top - 0.08), (c1, a0 + NOSING, top + 0.005)), NOSE))
        parts.append(box(f"{name}.t{k}", *turn((c0, a0 + NOSING, top - 0.06), (c1, a0 + run, top)), WOOD))
        parts.append(box(f"{name}.r{k}", *turn((c0, a0 + 0.02, top - up), (c1, a0 + 0.05, top - 0.08)), RISER))
        parts.append(box(f"{name}.b{k}", *turn((c0, a0 + 0.05, max(top - up - 0.22, 0)), (c1, a0 + run, top - 0.06)), WOOD))
    outline = [(-0.5, -0.24), (0.5, STAIR_RISE - 0.24), (0.5, STAIR_RISE + 0.06), (-0.5, 0.06)]
    for side in (-1, 1):
        if not strung[side]:
            continue
        s0, s1 = sorted((side * STAIR_IN, side * STAIR_OUT))
        if dy:
            face = [Vector((s0, a * dy, z)) for a, z in outline]
            parts.append(prism(f"{name}.s{side}", face, Vector((s1 - s0, 0, 0)), WOOD))
        else:
            face = [Vector((a * dx, s0, z)) for a, z in outline]
            parts.append(prism(f"{name}.s{side}", face, Vector((0, s1 - s0, 0)), WOOD))
    return parts


# A turning landing sits a flight's last tile below the floor it leads to.
LANDING_DROP = STOREY - STAIR_RISE


def landing():
    """Boards on a post at each corner and a bearer under each side, open
    beneath so it does not read as a crate."""
    parts = [box("landing", (-0.45, -0.45, -0.1), (0.45, 0.45, 0), WOOD)]
    for sx in (-1, 1):
        for sy in (-1, 1):
            parts.append(box(f"landing.p{sx}{sy}", (sx * 0.4 - 0.05, sy * 0.4 - 0.05, -LANDING_DROP), (sx * 0.4 + 0.05, sy * 0.4 + 0.05, -0.1), WOOD))
    for ax in ("x", "y"):
        for t in (-0.4, 0.4):
            parts.append(cbox(f"landing.b{ax}{t}", ax, -0.45, 0.45, t - 0.04, t + 0.04, -0.22, -0.1, WOOD))
            parts.append(cbox(f"landing.k{ax}{t}", ax, -0.4, 0.4, t - 0.03, t + 0.03, -LANDING_DROP / 2 - 0.04, -LANDING_DROP / 2 + 0.04, WOOD))
    return parts


# Furniture, at the heights a body sits and lies at.
def table():
    parts = [box("table", (-0.4, -0.4, TABLE - 0.08), (0.4, 0.4, TABLE), WOOD)]
    for sx in (-1, 1):
        for sy in (-1, 1):
            parts.append(box(f"table.leg{sx}{sy}", (sx * 0.33 - 0.05, sy * 0.33 - 0.05, 0), (sx * 0.33 + 0.05, sy * 0.33 + 0.05, TABLE - 0.08), WOOD))
    return parts


def stool():
    parts = [box("stool", (-0.18, -0.18, BENCH - 0.08), (0.18, 0.18, BENCH), WOOD)]
    for sx in (-1, 1):
        for sy in (-1, 1):
            parts.append(box(f"stool.leg{sx}{sy}", (sx * 0.13 - 0.04, sy * 0.13 - 0.04, 0), (sx * 0.13 + 0.04, sy * 0.13 + 0.04, BENCH - 0.08), WOOD))
    return parts


def chest():
    return [
        box("chest", (-0.35, -0.22, 0), (0.35, 0.22, 0.45), WOOD),
        box("chest.band", (-0.36, -0.23, 0.3), (0.36, 0.23, 0.35), IRON),
        box("chest.lock", (-0.05, -0.25, 0.2), (0.05, -0.2, 0.32), IRON),
    ]


BAR = TABLE + 0.3


def bar(axis):
    n = f"bar_{axis}"
    return [
        cbox(f"{n}.plinth", axis, -0.5, 0.5, -0.2, 0.2, 0, 0.08, SOOT),
        cbox(n, axis, -0.5, 0.5, -0.22, 0.22, 0.08, BAR - 0.08, BOARD),
        cbox(f"{n}.top", axis, -0.5, 0.5, -0.28, 0.28, BAR - 0.08, BAR, WOOD),
        cbox(f"{n}.mug", axis, 0.12, 0.24, -0.06, 0.06, BAR, BAR + 0.15, IRON),
    ]


def staved(name, high, end_r, belly_r):
    """A barrel's body stood on its foot, `high` tall: twelve staves each lit
    as one face, as a hand would shade them, so it rounds light to dark
    across the few pixels it has; a planked head sunk in a dark chime at its
    top; and its hoops two to an end, each dark with a lit lip."""
    sides = 12

    def r_at(z):
        u = (z - high / 2) / (high / 2)
        return end_r + (belly_r - end_r) * (1 - u * u)

    def ring(r, z):
        return [Vector((r * math.cos(math.pi / sides + k * 2 * math.pi / sides), r * math.sin(math.pi / sides + k * 2 * math.pi / sides), z)) for k in range(sides)]

    def round_faces(rows):
        faces = []
        for j in range(rows):
            for k in range(sides):
                n = (k + 1) % sides
                faces.append([j * sides + k, j * sides + n, (j + 1) * sides + n, (j + 1) * sides + k])
        return faces

    zs = [high * j / 4 for j in range(5)]
    verts = [v for z in zs for v in ring(r_at(z), z)]
    parts = [solid(name, verts, [list(range(sides - 1, -1, -1))] + round_faces(4), BOARD)]
    sunk, inner = 0.035, end_r - 0.035
    top = ring(end_r, high) + ring(inner, high) + ring(inner, high - sunk)
    parts.append(solid(f"{name}.chime", top, round_faces(2), DARK_OAK))
    parts.append(solid(f"{name}.head", ring(inner, high - sunk), [list(range(sides))], BARREL_HEAD))
    for k, z in enumerate((0.03, 0.13, 0.81, 0.91)):
        z0, z1 = z * high, z * high + 0.05
        band = ring(r_at(z0) + 0.012, z0) + ring(r_at(z1) + 0.012, z1) + ring(r_at(z1) - 0.01, z1)
        faces = round_faces(2)
        parts.append(solid(f"{name}.hoop{k}", band, faces[:sides], IRON))
        parts.append(solid(f"{name}.lip{k}", band, faces[sides:], IRON_LIT))
    return parts


def barrel():
    """Stood on end, as a cellar or a yard keeps one."""
    parts = staved("barrel", 0.95, 0.29, 0.37)
    parts.append(box("barrel.bung", (0.06, -0.12, 0.95 - 0.035), (0.14, -0.04, 0.95 - 0.015), DARK_OAK))
    return parts


def cask(face):
    """A barrel laid on its side in a cradle, its tap in the head toward the
    room, as a bar keeps one to pour from: open to the south."""
    length, end_r, belly_r, up = 0.8, 0.27, 0.33, 0.12
    parts = staved("cask", length, end_r, belly_r)
    lay = Matrix.Translation((0, length / 2, belly_r + up)) @ Matrix.Rotation(math.pi / 2, 4, "X")
    for o in parts:
        o.data.transform(lay)
    middle = belly_r + up
    for k, y in enumerate((-0.22, 0.22)):
        parts.append(box(f"cask.cradle{k}", (-0.3, y - 0.05, 0), (0.3, y + 0.05, middle - 0.2), WOOD))
    parts.append(box("cask.tap", (-0.03, -length / 2 - 0.09, middle - 0.14), (0.03, -length / 2 + 0.01, middle - 0.08), BRASS))
    parts.append(box("cask.spout", (-0.03, -length / 2 - 0.09, middle - 0.2), (0.03, -length / 2 - 0.05, middle - 0.14), BRASS))
    return parts if face == "s" else rot("", parts, 1)


def ltable(axis):
    """A tile of long table on one trestle, so tiles in a row make one table."""
    n = f"ltable_{axis}"
    return [
        cbox(n, axis, -0.5, 0.5, -0.36, 0.36, TABLE - 0.08, TABLE, WOOD),
        cbox(f"{n}.leg", axis, -0.05, 0.05, -0.28, 0.28, 0.08, TABLE - 0.08, WOOD),
        cbox(f"{n}.foot", axis, -0.07, 0.07, -0.34, 0.34, 0, 0.08, WOOD),
        cbox(f"{n}.rail", axis, -0.5, 0.5, -0.04, 0.04, 0.3, 0.38, WOOD),
    ]


def bench(axis):
    n = f"bench_{axis}"
    return [
        cbox(n, axis, -0.5, 0.5, -0.15, 0.15, BENCH - 0.07, BENCH, WOOD),
        cbox(f"{n}.leg", axis, -0.05, 0.05, -0.12, 0.12, 0, BENCH - 0.07, WOOD),
    ]


def bed_half(axis, head):
    """Half a bed, a tile, so each half sorts by its own tile. Along `y` the
    head is north, along `x` west. The blanket's top is BED."""
    def b(name, lo, hi, material):
        if axis == "x":
            (x0, y0, z0), (x1, y1, z1) = lo, hi
            lo, hi = (-y1, x0, z0), (-y0, x1, z1)
        return box(name, lo, hi, material)

    frame, mattress = BED - 0.22, BED - 0.06
    n = f"bed_{'head' if head else 'foot'}_{axis}"
    if head:
        return [
            b(n, (-0.4, -0.5, 0), (0.4, 0.4, frame), WOOD),
            b(f"{n}.board", (-0.45, 0.35, 0), (0.45, 0.45, BED + 0.35), WOOD),
            b(f"{n}.mattress", (-0.36, -0.5, frame), (0.36, 0.35, mattress), STRAW),
            b(f"{n}.blanket", (-0.38, -0.5, mattress), (0.38, -0.15, BED), CLOTH),
            b(f"{n}.pillow", (-0.3, -0.02, mattress), (0.3, 0.3, BED + 0.05), LINEN),
        ]
    return [
        b(n, (-0.4, -0.45, 0), (0.4, 0.5, frame), WOOD),
        b(f"{n}.board", (-0.45, -0.48, 0), (0.45, -0.4, BED), WOOD),
        b(f"{n}.mattress", (-0.36, -0.4, frame), (0.36, 0.5, mattress), STRAW),
        b(f"{n}.blanket", (-0.38, -0.4, mattress), (0.38, 0.5, BED), CLOTH),
    ]


HOUSE = {}
for m in MATERIALS:
    for ax in ("x", "y"):
        HOUSE[f"{m}_wall_{ax}"] = lambda m=m, ax=ax: wall(m, ax)
        HOUSE[f"{m}_window_{ax}"] = lambda m=m, ax=ax: window(m, ax)
        HOUSE[f"{m}_stained_{ax}"] = lambda m=m, ax=ax: stained(m, ax)
        HOUSE[f"{m}_door_{ax}"] = lambda m=m, ax=ax: door(m, ax)
        HOUSE[f"{m}_stub_{ax}"] = lambda m=m, ax=ax: stub(m, ax)
    HOUSE[f"{m}_corner"] = lambda m=m: corner(m, STOREY)
    HOUSE[f"{m}_corner_stub"] = lambda m=m: corner(m, STUB)
    for shape in GABLE:
        HOUSE[f"{m}_gable_y_{shape}"] = lambda m=m, shape=shape: gable(m, shape)
for ax in ("x", "y"):
    HOUSE[f"pt_wall_{ax}"] = lambda ax=ax: pt_wall(ax)
    HOUSE[f"door_leaf_{ax}"] = lambda ax=ax: leaf(ax)
    HOUSE[f"pt_door_{ax}"] = lambda ax=ax: pt_door(ax)
    HOUSE[f"pt_stub_{ax}"] = lambda ax=ax: pt_stub(ax)
    HOUSE[f"floor_beam_{ax}"] = lambda ax=ax: floor_beam(ax)
    HOUSE[f"gal_rail_{ax}"] = lambda ax=ax: gal_rail(ax)
    HOUSE[f"bar_{ax}"] = lambda ax=ax: bar(ax)
    HOUSE[f"ltable_{ax}"] = lambda ax=ax: ltable(ax)
    HOUSE[f"bench_{ax}"] = lambda ax=ax: bench(ax)
    HOUSE[f"bed_head_{ax}"] = lambda ax=ax: bed_half(ax, True)
    HOUSE[f"bed_foot_{ax}"] = lambda ax=ax: bed_half(ax, False)
for d in ("n", "w", "s", "e"):
    HOUSE[f"stair_{d}"] = lambda d=d: stair(d)
    HOUSE[f"stair_{d}_l"] = lambda d=d: stair(d, cw=False)
    HOUSE[f"stair_{d}_r"] = lambda d=d: stair(d, ccw=False)
    HOUSE[f"stair_{d}_m"] = lambda d=d: stair(d, ccw=False, cw=False)
HOUSE.update(
    {
        "clay_eave_s": lambda: [slope("clay_eave_s", "s", -0.5 - EAVE, 0.5, -EAVE, CLAY)],
        "clay_eave_n": lambda: [slope("clay_eave_n", "n", -0.5 - EAVE, 0.5, -EAVE, CLAY)],
        "clay_roof_s": lambda: [slope("clay_roof_s", "s", -0.5, 0.5, 0, CLAY)],
        "clay_roof_n": lambda: [slope("clay_roof_n", "n", -0.5, 0.5, 0, CLAY)],
        "clay_ridge_s": lambda: [slope("clay_ridge_s", "s", -0.5, 0.0, 0, CLAY)],
        "clay_ridge_n": lambda: [slope("clay_ridge_n", "n", -0.5, 0.0, 0, CLAY), cap("clay_ridge_n.cap", 0.0, 0.5 + SLAB * ROOT2)],
        "clay_cap_x": lambda: [cap("clay_cap_x", -0.5, SLAB * ROOT2)],
        "hearth": hearth,
        "chimney": chimney,
        "chimney_stack": lambda: [box("chimney_stack", (-0.3, -0.2, 0), (0.3, 0.4, STOREY))],
        "floor_in": lambda: [box("floor_in", (-0.495, -0.495, 0), (0.495, 0.495, 0.12), WOOD)],
        "floor_up": floor_up,
        "landing": landing,
        "table": table,
        "stool": stool,
        "chest": chest,
        "barrel": barrel,
        "cask_s": lambda: cask("s"),
        "cask_e": lambda: cask("e"),
    }
)
HOUSE_FLAT = ["floor_in", "floor_up", "landing"] + [f"stair_{d}{c}" for d in "nwse" for c in ("", "_l", "_r", "_m")]
