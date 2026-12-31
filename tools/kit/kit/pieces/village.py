"""The village's pieces: slate and thatch roofs and the north-south ridge,
shop windows, lancets, double doors and open bays, the trades' furniture,
signs, and what stands outside. A tile piece about its tile's middle, an edge
piece about its edge's middle, a post about its grid point."""

import math
import random

from mathutils import Vector

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403
from .house import *  # noqa: F403

# Roofs: a material each, and the north-south ridge alongside the east-west.
ROOFS = {"clay": (CLAY, CLAY_RIDGE, SLAB), "slate": (SLATE, SLATE_RIDGE, 0.1), "thatch": (THATCH, THATCH_RIDGE, 0.3)}


def slope_t(name, face, a0, a1, h0, material, slab):
    """`slope` with the slab's thickness its material's: thatch is deep, slate
    thin."""
    fx, fy = FACE[face]
    up = Vector((-fx, -fy, 0))
    side = Vector((0, 1, 0)) if fx else Vector((1, 0, 0))
    h1 = h0 + (a1 - a0)
    thick = slab * ROOT2
    outline = [(a0, h0), (a1, h1), (a1, h1 + thick), (a0, h0 + thick)]
    pts = [up * a + Vector((0, 0, z)) - side * 0.5 for a, z in outline]
    axis = 0 if not fx else 1

    def uv(co):
        return (co[axis], co.z * ROOT2)

    return prism(name, pts, side * 1.0, material, uv)


def ridge_cap(name, axis, offset, z, material, s=0.13):
    if axis == "x":
        pts = [Vector((-0.5, offset - s, z - s * 0.4)), Vector((-0.5, offset, z + s * 0.6)), Vector((-0.5, offset + s, z - s * 0.4)), Vector((-0.5, offset, z - s))]
        return prism(name, pts, Vector((1, 0, 0)), material)
    pts = [Vector((offset - s, -0.5, z - s * 0.4)), Vector((offset, -0.5, z + s * 0.6)), Vector((offset + s, -0.5, z - s * 0.4)), Vector((offset, -0.5, z - s))]
    return prism(name, pts, Vector((0, 1, 0)), material)


def roof_set(r):
    mat, top, slab = ROOFS[r]
    cap_s = 0.2 if r == "thatch" else 0.13
    out = {}
    for faces, axis in ((("s", "n"), "x"), (("w", "e"), "y")):
        lo, hi = faces
        if r == "clay" and axis == "x":
            continue
        for f in faces:
            out[f"{r}_eave_{f}"] = lambda f=f: [slope_t(f"{r}_eave_{f}", f, -0.5 - EAVE, 0.5, -EAVE, mat, slab)]
            out[f"{r}_roof_{f}"] = lambda f=f: [slope_t(f"{r}_roof_{f}", f, -0.5, 0.5, 0, mat, slab)]
        out[f"{r}_ridge_{lo}"] = lambda lo=lo: [slope_t(f"{r}_ridge_{lo}", lo, -0.5, 0.0, 0, mat, slab)]
        out[f"{r}_ridge_{hi}"] = lambda hi=hi, axis=axis: [
            slope_t(f"{r}_ridge_{hi}", hi, -0.5, 0.0, 0, mat, slab),
            ridge_cap(f"{r}_ridge_{hi}.cap", axis, 0.0, 0.5 + slab * ROOT2, top, cap_s),
        ]
        out[f"{r}_cap_{axis}"] = lambda axis=axis: [ridge_cap(f"{r}_cap_{axis}", axis, -0.5, slab * ROOT2, top, cap_s)]
    return out


# Gables under a north-south ridge stand in the south and north walls.
GABLE_X = {"re": GABLE["rn"], "rw": GABLE["rs"], "peak": GABLE["peak"], "fill": GABLE["fill"]}
RAKES_X = {"re": RAKES["rn"], "rw": RAKES["rs"], "peak": RAKES["peak"]}


def gable_x(m, shape):
    n = f"{m}_gable_x_{shape}"
    if m == "st":
        return [cprism(n, "x", GABLE_X[shape], STONE)]
    parts = [cprism(n, "x", GABLE_X[shape], FILL[m])]
    t0, t1 = -HALF - PROUD, HALF + PROUD
    top = 1.0 if shape == "fill" else 0.45
    parts.append(cbox(f"{n}.stud", "x", -BEAM / 2, BEAM / 2, t0, t1, 0, top, OAK[m]))
    if shape == "fill":
        parts.append(cbox(f"{n}.top", "x", -0.5, 0.5, t0, t1, 0, BEAM, OAK[m]))
        return parts
    for a0, z0, a1, z1 in RAKES_X[shape]:
        run = RAKE * abs(a1 - a0) / abs(z1 - z0)
        if z1 > z0:
            outline = [(a0, z0), (a1, z1), (a1, z1 - RAKE), (a0 + run, z0)]
        else:
            outline = [(a0, z0), (a1, z1), (a1 - run, z1), (a0, z0 - RAKE)]
        parts.append(cprism(f"{n}.rake{a0}", "x", outline, OAK[m], t0, t1))
    return parts


# Walls: a shop's serving window, a chapel's lancet, the halves of a double
# door, and an open bay's header and posts.
SHOP_A = 0.42
SHOP_SILL = 0.85


def shop_window(m, axis):
    """A wide opening at counter height, a board through the wall at its sill
    to serve over, the head level with a door's."""
    n = f"{m}_shop_{axis}"
    fill = FILL[m]
    a = SHOP_A
    parts = [
        cbox(f"{n}.l", axis, -0.5, -a, -HALF, HALF, 0, STOREY, fill),
        cbox(f"{n}.r", axis, a, 0.5, -HALF, HALF, 0, STOREY, fill),
        cbox(f"{n}.b", axis, -a, a, -HALF, HALF, 0, SHOP_SILL - 0.06, fill),
        cbox(f"{n}.t", axis, -a, a, -HALF, HALF, DOOR_HIGH, STOREY, fill),
        cbox(f"{n}.board", axis, -a - 0.04, a + 0.04, -HALF - 0.28, HALF + 0.28, SHOP_SILL - 0.06, SHOP_SILL, WOOD),
        cbox(f"{n}.head", axis, -a - 0.08, a + 0.08, -HALF - 0.04, HALF + 0.04, DOOR_HIGH, DOOR_HIGH + LINTEL, WOOD),
        cbox(f"{n}.jl", axis, -a - 0.06, -a, -HALF - 0.03, HALF + 0.03, SHOP_SILL, DOOR_HIGH, WOOD),
        cbox(f"{n}.jr", axis, a, a + 0.06, -HALF - 0.03, HALF + 0.03, SHOP_SILL, DOOR_HIGH, WOOD),
        # The shutter, hinged at the head and propped out over the board.
        cbox(f"{n}.shut", axis, -a, a, -HALF - 0.45, -HALF - 0.4, DOOR_HIGH - 0.05, DOOR_HIGH + 0.02, BOARD),
        cbox(f"{n}.shut2", axis, -a, a, HALF + 0.4, HALF + 0.45, DOOR_HIGH - 0.05, DOOR_HIGH + 0.02, BOARD),
        cbox(f"{n}.goods", axis, -0.3, -0.1, -0.12, 0.12, SHOP_SILL, SHOP_SILL + 0.14, APPLE),
        cbox(f"{n}.goods2", axis, 0.08, 0.3, -0.12, 0.12, SHOP_SILL, SHOP_SILL + 0.1, BREAD),
    ]
    parts += frame(m, n, axis, WALL, 0, STOREY, clear=a + 0.06, sill=True)
    return parts


def lancet(axis):
    """A tall narrow window, its head pointed, in stone."""
    n = f"st_lancet_{axis}"
    a, z0, z1 = 0.18, WIN_Z0, DOOR_HIGH + 0.1
    tip = z1 + 0.3
    parts = [
        cbox(f"{n}.l", axis, -0.5, -a, -HALF, HALF, 0, STOREY, STONE),
        cbox(f"{n}.r", axis, a, 0.5, -HALF, HALF, 0, STOREY, STONE),
        cbox(f"{n}.b", axis, -a, a, -HALF, HALF, 0, z0, STONE),
        cprism(f"{n}.t", axis, [(-a, z1), (0, tip), (a, z1), (a, STOREY), (-a, STOREY)], STONE),
        cbox(f"{n}.sill", axis, -a - 0.06, a + 0.06, -HALF - 0.05, HALF + 0.05, z0 - 0.08, z0, STONE),
        cprism(f"{n}.glass", axis, [(-a, z0), (a, z0), (a, z1), (0, tip), (-a, z1)], GLASS, -0.025, 0.025),
        cbox(f"{n}.mull", axis, -0.025, 0.025, -0.05, 0.05, z0, tip, IRON),
    ]
    return parts


def stained_lancet(axis):
    """A lancet as `lancet` is, its glass in three bands of colour and its
    point red: a chapel's east window."""
    n = f"st_slancet_{axis}"
    a, z0, z1 = 0.18, WIN_Z0, DOOR_HIGH + 0.1
    tip = z1 + 0.3
    mid = (z0 + z1) / 2
    parts = without_glass(lancet(axis))
    parts += [
        cbox(f"{n}.low", axis, -a, a, -0.025, 0.025, z0, mid, STAIN_BLUE),
        cbox(f"{n}.high", axis, -a, a, -0.025, 0.025, mid, z1, STAIN_GOLD),
        cprism(f"{n}.tip", axis, [(-a, z1), (a, z1), (0, tip)], STAIN_RED, -0.025, 0.025),
    ]
    return parts


def double_door(m, axis, half):
    """Half a doorway two tiles wide, its clear opening twice a door's
    across the edge they share: `left` is the half on the low side."""
    n = f"{m}_d{half}_{axis}"
    fill = FILL[m]
    t0, t1 = -HALF - PROUD, HALF + PROUD
    head = DOOR_HIGH + LINTEL
    open_from = 0.5 - DOOR_WIDE  # the gap reaches DOOR_WIDE from the shared edge
    if half == "left":
        parts = [cbox(f"{n}.j", axis, -0.5, open_from, t0, t1, 0, DOOR_HIGH, WOOD)]
    else:
        parts = [cbox(f"{n}.j", axis, -open_from, 0.5, t0, t1, 0, DOOR_HIGH, WOOD)]
    parts += [
        cbox(n, axis, -0.5, 0.5, t0, t1, DOOR_HIGH, head, WOOD),
        cbox(f"{n}.fill", axis, -0.5, 0.5, -HALF, HALF, head, STOREY, fill),
    ]
    if m != "st":
        parts.append(cbox(f"{n}.top", axis, -0.5, 0.5, t0, t1, STOREY - BEAM, STOREY, OAK[m]))
    return parts


OPEN_BEAM = 0.32


def open_bay(axis):
    """The header over an open side, carried on posts at the grid points: a
    storey's top less a beam, so a worn body clears it by most of a metre."""
    return [cbox(f"open_{axis}", axis, -0.5, 0.5, -0.1, 0.1, STOREY - OPEN_BEAM, STOREY, WOOD)]


def open_post():
    return [
        box("open_post", (-0.11, -0.11, 0.12), (0.11, 0.11, STOREY), WOOD),
        box("open_post.pad", (-0.15, -0.15, 0), (0.15, 0.15, 0.12), STONE),
        box("open_post.brace", (-0.05, -0.05, STOREY - OPEN_BEAM - 0.25), (0.05, 0.05, STOREY - OPEN_BEAM), WOOD),
    ]


# Furniture. A piece against a wall stands at its tile's back: `_x` against
# the wall north of it, `_y` against the wall west of it.
COUNTER = TABLE + 0.2


def against(axis, parts):
    """Drawn against the north wall; turned against the west for `_y`."""
    return parts if axis == "x" else rot("", parts, 1)


def counter(axis, n=None):
    n = n or f"counter_{axis}"
    return [
        cbox(f"{n}.plinth", axis, -0.5, 0.5, -0.2, 0.2, 0, 0.08, SOOT),
        cbox(n, axis, -0.5, 0.5, -0.22, 0.22, 0.08, COUNTER - 0.06, BOARD),
        cbox(f"{n}.top", axis, -0.5, 0.5, -0.27, 0.27, COUNTER - 0.06, COUNTER, WOOD),
        cbox(f"{n}.jar", axis, -0.32, -0.18, -0.07, 0.07, COUNTER, COUNTER + 0.16, CLAY_RIDGE),
        cbox(f"{n}.box", axis, 0.1, 0.34, -0.1, 0.12, COUNTER, COUNTER + 0.1, BREAD),
    ]


def shelf(name, goods, back=True):
    """A rack against the north wall, three shelves of `goods`. Without its
    back for a wall the camera looks through, or all it shows is boards."""
    parts = [
        box(f"{name}.sl", (-0.46, 0.12, 0), (-0.4, 0.46, 1.8), WOOD),
        box(f"{name}.sr", (0.4, 0.12, 0), (0.46, 0.46, 1.8), WOOD),
    ]
    if back:
        parts.append(box(f"{name}.back", (-0.4, 0.42, 0.05), (0.4, 0.46, 1.8), BOARD))
    for k, z in enumerate((0.1, 0.65, 1.2)):
        parts.append(box(f"{name}.s{k}", (-0.4, 0.12, z), (0.4, 0.42, z + 0.05), WOOD))
        parts += goods(f"{name}.g{k}", z + 0.05, k)
    parts.append(box(name, (-0.46, 0.12, 1.75), (0.46, 0.46, 1.8), WOOD))
    return parts


def books(n, z, k):
    """A shelf of books stood spine out, each its own height and binding,
    with a gilt band near the head; a gap, and on one shelf a few laid flat."""
    rng = random.Random(31 + k)
    parts = []
    x, i = -0.39, 0
    stack = 0.12 if k == 1 else 0.0
    while True:
        wide = rng.choice((0.055, 0.065, 0.075, 0.09))
        if x + wide > 0.39 - stack:
            break
        if i and rng.random() < 0.12:
            x += 0.05
            continue
        tall = rng.uniform(0.3, 0.44)
        deep = rng.uniform(0.2, 0.25)
        mat = rng.choice(BOOKS)
        front = 0.4 - deep
        parts.append(box(f"{n}.{i}", (x + 0.006, front, z), (x + wide - 0.006, 0.4, z + tall), mat))
        parts.append(box(f"{n}.{i}g", (x + 0.012, front - 0.004, z + tall - 0.07), (x + wide - 0.012, front, z + tall - 0.05), GOLD))
        x += wide
        i += 1
    if stack:
        y = z
        for j in range(3):
            high = rng.choice((0.04, 0.05, 0.06))
            inset = rng.uniform(0.0, 0.02)
            parts.append(box(f"{n}.f{j}", (0.39 - stack + inset, 0.16 + inset, y), (0.39 - inset / 2, 0.4, y + high - 0.004), rng.choice(BOOKS)))
            parts.append(box(f"{n}.f{j}p", (0.39 - stack + inset + 0.01, 0.155 + inset, y + 0.008), (0.39 - inset / 2 - 0.01, 0.16 + inset, y + high - 0.012), PAGES))
            y += high
    return parts


def loaves(n, z, k):
    return [box(f"{n}.{i}", (-0.36 + i * 0.25, 0.17, z), (-0.16 + i * 0.25, 0.39, z + 0.14), BREAD) for i in range(3)]


def oven():
    """A bread oven against the north wall: a stone base, a domed clay
    chamber with its mouth to the south and a fire in it, and the breast
    carried up to the storey's top for the chimney."""
    parts = [box("oven", (-0.48, -0.35, 0), (0.48, 0.5, 0.7))]
    rows = [(0.44, 0.7), (0.44, 0.95), (0.36, 1.15), (0.2, 1.3)]
    for k in range(len(rows) - 1):
        (r0, z0), (r1, z1) = rows[k], rows[k + 1]
        parts.append(solid(f"oven.dome{k}", [Vector((r0 * math.cos(a), 0.08 + r0 * math.sin(a) * 0.85, z0)) for a in [i * math.pi / 4 for i in range(8)]]
                           + [Vector((r1 * math.cos(a), 0.08 + r1 * math.sin(a) * 0.85, z1)) for a in [i * math.pi / 4 for i in range(8)]],
                           [list(range(7, -1, -1)), list(range(8, 16))] + [[i, (i + 1) % 8, 8 + (i + 1) % 8, 8 + i] for i in range(8)], CLAY))
    parts += [
        box("oven.mouth", (-0.17, -0.37, 0.7), (0.17, -0.2, 0.98), SOOT),
        box("oven.fire", (-0.12, -0.38, 0.7), (0.12, -0.3, 0.8), EMBER),
        box("oven.lip", (-0.25, -0.42, 0.66), (0.25, -0.3, 0.72), STONE),
        box("oven.breast", (-0.3, 0.15, 1.1), (0.3, 0.45, STOREY)),
    ]
    return parts


def forge():
    """A smith's hearth against the north wall: a stone bed at working height
    with the fire on it, a hood narrowing into the breast."""
    parts = [
        box("forge", (-0.48, -0.42, 0), (0.48, 0.5, 0.8)),
        box("forge.bed", (-0.3, -0.25, 0.8), (0.3, 0.3, 0.86), SOOT),
        box("forge.fire", (-0.18, -0.12, 0.86), (0.18, 0.2, 0.94), EMBER),
        box("forge.breast", (-0.3, 0.2, 1.6), (0.3, 0.5, STOREY)),
    ]
    hood = [(-0.48, -0.42, 1.4), (0.48, -0.42, 1.4), (0.48, 0.5, 1.4), (-0.48, 0.5, 1.4),
            (-0.3, 0.2, 1.9), (0.3, 0.2, 1.9), (0.3, 0.5, 1.9), (-0.3, 0.5, 1.9)]
    parts.append(solid("forge.hood", [Vector(p) for p in hood], [[3, 2, 1, 0], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]], STONE))
    for sx in (-1, 1):
        parts.append(box(f"forge.leg{sx}", (sx * 0.44 - 0.04, -0.42, 0.8), (sx * 0.44 + 0.04, -0.34, 1.4), STONE))
    return parts


def bellows():
    return [
        box("bellows.frame", (-0.3, -0.2, 0), (0.3, 0.2, 0.45), WOOD),
        solid("bellows", [Vector(p) for p in [(-0.35, -0.22, 0.45), (0.3, -0.22, 0.45), (0.3, 0.22, 0.45), (-0.35, 0.22, 0.45), (0.3, -0.18, 0.7), (0.3, 0.18, 0.7)]],
              [[0, 1, 2, 3], [0, 4, 1], [3, 2, 5], [0, 3, 5, 4], [1, 4, 5, 2]], CLOTH),
        box("bellows.nozzle", (0.3, -0.04, 0.47), (0.48, 0.04, 0.53), IRON),
        box("bellows.pole", (-0.4, -0.03, 0.7), (-0.34, 0.03, 1.4), WOOD),
    ]


def anvil():
    return [
        cyl("anvil.stump", 0.2, 0, 0.45, WOOD, 8),
        box("anvil.waist", (-0.1, -0.08, 0.45), (0.1, 0.08, 0.6), IRON),
        box("anvil", (-0.24, -0.1, 0.6), (0.22, 0.1, 0.75), IRON),
        solid("anvil.horn", [Vector(p) for p in [(0.22, -0.08, 0.62), (0.22, 0.08, 0.62), (0.22, 0.08, 0.75), (0.22, -0.08, 0.75), (0.38, 0, 0.74)]],
              [[0, 1, 2, 3], [0, 4, 1], [1, 4, 2], [2, 4, 3], [3, 4, 0]], IRON),
        box("anvil.hammer", (-0.18, -0.04, 0.75), (0.06, 0.04, 0.79), WOOD),
    ]


def trough(axis):
    n = f"trough_{axis}"
    return [
        cbox(n, axis, -0.48, 0.48, -0.24, 0.24, 0.08, 0.5, BOARD),
        cbox(f"{n}.water", axis, -0.42, 0.42, -0.18, 0.18, 0.5, 0.505, WATER),
        cbox(f"{n}.fl", axis, -0.42, -0.34, -0.24, 0.24, 0, 0.08, WOOD),
        cbox(f"{n}.fr", axis, 0.34, 0.42, -0.24, 0.24, 0, 0.08, WOOD),
    ]


def workbench():
    """A bench against the west wall, its top at a stood worker's hands,
    a vice at its end and tools on it."""
    return [
        box("workbench", (-0.48, -0.5, 0.82), (0.05, 0.5, 0.9), WOOD),
        box("workbench.l0", (-0.44, -0.44, 0), (-0.36, -0.36, 0.82), WOOD),
        box("workbench.l1", (-0.44, 0.36, 0), (-0.36, 0.44, 0.82), WOOD),
        box("workbench.l2", (-0.06, -0.44, 0), (0.02, -0.36, 0.82), WOOD),
        box("workbench.l3", (-0.06, 0.36, 0), (0.02, 0.44, 0.82), WOOD),
        box("workbench.shelf", (-0.44, -0.44, 0.2), (0.02, 0.44, 0.25), WOOD),
        box("workbench.vice", (-0.05, 0.3, 0.9), (0.06, 0.42, 1.02), IRON),
        box("workbench.tongs", (-0.3, -0.3, 0.9), (-0.25, 0.1, 0.92), IRON),
        box("workbench.rack", (-0.5, -0.4, 1.3), (-0.44, 0.4, 1.38), WOOD),
        box("workbench.tool0", (-0.48, -0.25, 1.0), (-0.44, -0.2, 1.3), IRON),
        box("workbench.tool1", (-0.48, 0.0, 1.05), (-0.44, 0.05, 1.3), IRON),
        box("workbench.tool2", (-0.48, 0.2, 0.98), (-0.44, 0.26, 1.3), IRON),
    ]


def grindstone():
    return [
        box("grindstone.frame0", (-0.3, -0.18, 0), (0.3, -0.12, 0.55), WOOD),
        box("grindstone.frame1", (-0.3, 0.12, 0), (0.3, 0.18, 0.55), WOOD),
        cyl("grindstone", 0.3, -0.08, 0.08, STONE, 12, (0, 0.55), "y"),
        box("grindstone.crank", (-0.03, 0.18, 0.52), (0.03, 0.3, 0.58), IRON),
    ]


def plough():
    """A plough laid by, its share to the east: a beam on a wheel, two
    handles back, an iron share and mouldboard below the front."""
    share = [(0.26, -0.07, 0.0), (0.46, 0.0, 0.0), (0.26, 0.07, 0.0), (0.26, -0.07, 0.14), (0.26, 0.07, 0.14)]
    return [
        box("plough.beam", (-0.34, -0.04, 0.22), (0.4, 0.04, 0.3), WOOD),
        box("plough.post", (0.18, -0.04, 0.04), (0.26, 0.04, 0.24), WOOD),
        solid("plough.share", [Vector(p) for p in share],
              [[0, 2, 1], [3, 4, 1], [0, 1, 3], [2, 4, 1], [0, 3, 4, 2]], IRON),
        box("plough.mould", (0.14, 0.04, 0.02), (0.3, 0.1, 0.18), IRON),
        cyl("plough.wheel", 0.12, -0.03, 0.03, WOOD, 10, (0.4, 0.12), "y"),
        box("plough.handle0", (-0.46, -0.16, 0.18), (-0.4, -0.1, 0.68), WOOD),
        box("plough.handle1", (-0.46, 0.1, 0.18), (-0.4, 0.16, 0.68), WOOD),
        box("plough.stay0", (-0.42, -0.14, 0.22), (-0.3, -0.04, 0.28), WOOD),
        box("plough.stay1", (-0.42, 0.04, 0.22), (-0.3, 0.14, 0.28), WOOD),
        box("plough.rung", (-0.46, -0.16, 0.5), (-0.4, 0.16, 0.54), WOOD),
    ]


def coal():
    pts = [(-0.4, -0.35, 0), (0.4, -0.35, 0), (0.4, 0.4, 0), (-0.4, 0.4, 0), (0, 0.05, 0.45)]
    return [solid("coal", [Vector(p) for p in pts], [[3, 2, 1, 0], [0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]], SOOT),
            box("coal.board", (-0.42, 0.4, 0), (0.42, 0.46, 0.4), WOOD)]


def sack():
    pts = [(-0.18, -0.15, 0), (0.18, -0.15, 0), (0.18, 0.15, 0), (-0.18, 0.15, 0),
           (-0.2, -0.17, 0.3), (0.2, -0.17, 0.3), (0.2, 0.17, 0.3), (-0.2, 0.17, 0.3),
           (-0.1, -0.08, 0.55), (0.1, -0.08, 0.55), (0.1, 0.08, 0.55), (-0.1, 0.08, 0.55)]
    faces = [[3, 2, 1, 0], [8, 9, 10, 11]]
    for r in (0, 4):
        faces += [[r + i, r + (i + 1) % 4, r + 4 + (i + 1) % 4, r + 4 + i] for i in range(4)]
    return [solid("sack", [Vector(p) for p in pts], faces, LINEN), box("sack.tie", (-0.06, -0.06, 0.55), (0.06, 0.06, 0.62), STRAW)]


def crate():
    return [
        box("crate", (-0.3, -0.28, 0), (0.3, 0.28, 0.55), BOARD),
        box("crate.b0", (-0.31, -0.29, 0.04), (0.31, 0.29, 0.1), WOOD),
        box("crate.b1", (-0.31, -0.29, 0.45), (0.31, 0.29, 0.51), WOOD),
        box("crate.apples", (-0.26, -0.24, 0.55), (0.26, 0.24, 0.6), APPLE),
    ]


def altar():
    """Against the west wall, its long side along it: stone, a white cloth,
    a cross and candles."""
    return [
        box("altar", (-0.45, -0.5, 0), (0.15, 0.5, 0.95)),
        box("altar.cloth", (-0.47, -0.52, 0.95), (0.17, 0.52, 1.0), LINEN),
        box("altar.drape", (0.15, -0.35, 0.55), (0.18, 0.35, 0.95), LINEN),
        box("altar.cross", (-0.3, -0.02, 1.0), (-0.26, 0.02, 1.45), BRASS),
        box("altar.bar", (-0.3, -0.12, 1.28), (-0.26, 0.12, 1.32), BRASS),
    ]


def pew():
    """A bench with a back, running north-south, its sitters facing west."""
    return [
        box("pew", (-0.25, -0.5, BENCH - 0.06), (0.15, 0.5, BENCH), WOOD),
        box("pew.back", (0.15, -0.5, BENCH - 0.06), (0.22, 0.5, BENCH + 0.5), WOOD),
        box("pew.end0", (-0.25, -0.5, 0), (0.22, -0.44, BENCH + 0.5), BOARD),
        box("pew.end1", (-0.25, 0.44, 0), (0.22, 0.5, BENCH + 0.5), BOARD),
    ]


def lectern():
    return [
        box("lectern.foot", (-0.2, -0.2, 0), (0.2, 0.2, 0.06), WOOD),
        box("lectern.post", (-0.05, -0.05, 0.06), (0.05, 0.05, 1.0), WOOD),
        solid("lectern", [Vector(p) for p in [(-0.22, -0.18, 0.95), (0.22, -0.18, 0.95), (0.22, 0.18, 1.12), (-0.22, 0.18, 1.12),
                                                  (-0.22, -0.18, 1.0), (0.22, -0.18, 1.0), (0.22, 0.18, 1.17), (-0.22, 0.18, 1.17)]],
              [[3, 2, 1, 0], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]], WOOD),
        box("lectern.book", (-0.15, -0.12, 1.03), (0.15, 0.12, 1.16), LINEN),
    ]


def physick_table():
    """A table laid for tending the sick: a linen cloth, a stone mortar, two
    stoppered vials and a rolled bandage."""
    parts = table()
    top = TABLE
    parts += [
        box("physick_table.cloth", (-0.3, -0.36, top), (0.36, 0.3, top + 0.01), LINEN),
        box("physick_table.mortar", (-0.3, 0.1, top), (-0.12, 0.28, top + 0.1), STONE),
        box("physick_table.pestle", (-0.23, 0.17, top + 0.06), (-0.19, 0.21, top + 0.2), WOOD),
        box("physick_table.roll", (0.05, -0.3, top + 0.01), (0.3, -0.2, top + 0.1), LINEN),
    ]
    for k, (x, y) in enumerate(((0.12, 0.12), (0.24, 0.02))):
        parts.append(box(f"physick_table.v{k}", (x - 0.035, y - 0.035, top + 0.01), (x + 0.035, y + 0.035, top + 0.16), STAIN_GREEN))
        parts.append(box(f"physick_table.s{k}", (x - 0.02, y - 0.02, top + 0.16), (x + 0.02, y + 0.02, top + 0.2), WOOD))
    return parts


def candles():
    parts = [box("candles.foot", (-0.15, -0.15, 0), (0.15, 0.15, 0.05), IRON),
             box("candles", (-0.03, -0.03, 0.05), (0.03, 0.03, 1.3), IRON),
             box("candles.arm", (-0.2, -0.02, 1.25), (0.2, 0.02, 1.3), IRON)]
    for k, x in enumerate((-0.18, 0, 0.18)):
        parts.append(box(f"candles.c{k}", (x - 0.025, -0.025, 1.3), (x + 0.025, 0.025, 1.45), LINEN))
        parts.append(box(f"candles.f{k}", (x - 0.015, -0.015, 1.45), (x + 0.015, 0.015, 1.5), EMBER))
    return parts


# Outside.
def well():
    """A stone ring a metre across with water in it, two posts carrying a
    windlass and a small roof."""
    parts = [cyl("well", 0.45, 0, 0.75, STONE, 8)]
    parts.append(cyl("well.water", 0.32, 0.6, 0.62, WATER, 8))
    parts.append(cyl("well.rim", 0.48, 0.7, 0.8, STONE, 8))
    for sx in (-1, 1):
        parts.append(box(f"well.post{sx}", (sx * 0.42 - 0.05, -0.05, 0.75), (sx * 0.42 + 0.05, 0.05, 2.1), WOOD))
    parts.append(cyl("well.windlass", 0.06, -0.42, 0.42, WOOD, 6, (0, 1.4), "x"))
    parts.append(box("well.rope", (-0.015, -0.015, 0.9), (0.015, 0.015, 1.38), STRAW))
    parts.append(box("well.bucket", (-0.1, -0.1, 0.78), (0.1, 0.1, 0.98), BOARD))
    parts.append(box("well.crank", (0.42, -0.02, 1.38), (0.6, 0.02, 1.42), IRON))
    parts.append(slope_t("well.roof_s", "s", -0.6, 0, 1.95, CLAY, 0.08))
    parts.append(slope_t("well.roof_n", "n", -0.6, 0, 1.95, CLAY, 0.08))
    return parts


def post_box():
    """A town's post box: a red-painted box on an oak post, its letter slot
    and brass plate on the two faces the camera sees, under a little slate
    roof. Banded in iron at a texel's depth or more, so it reads as a box
    and not a red smear at the twenty pixels it is."""
    top, low, high = 0.9, 0.84, 1.3
    w, d = 0.24, 0.18
    parts = [
        box("post_box.foot", (-0.15, -0.15, 0), (0.15, 0.15, 0.1), STONE),
        box("post_box.post", (-0.06, -0.06, 0.1), (0.06, 0.06, top), DARK_OAK),
        box("post_box", (-w, -d, low), (w, d, high), APPLE),
        box("post_box.sill", (-w - 0.02, -d - 0.02, low), (w + 0.02, d + 0.02, low + 0.05), IRON),
        box("post_box.band", (-w - 0.015, -d - 0.015, high - 0.06), (w + 0.015, d + 0.015, high), IRON_LIT),
        box("post_box.slot", (-0.13, -d - 0.025, high - 0.2), (0.13, -d + 0.01, high - 0.13), SOOT),
        box("post_box.lip", (-0.15, -d - 0.04, high - 0.13), (0.15, -d, high - 0.1), IRON_LIT),
        box("post_box.door", (-0.15, -d - 0.012, low + 0.09), (0.15, -d + 0.01, high - 0.25), CLOTH),
        box("post_box.lock", (0.08, -d - 0.03, low + 0.17), (0.12, -d, low + 0.23), BRASS),
        box("post_box.plate", (w - 0.01, -0.09, low + 0.12), (w + 0.025, 0.09, high - 0.14), GOLD),
    ]
    eave, ridge = d + 0.04, high + 0.17
    for k, sy in (("s", -1), ("n", 1)):
        outline = [(sy * eave, high), (0, ridge), (0, ridge + 0.06), (sy * eave, high + 0.06)]
        parts.append(cprism(f"post_box.roof_{k}", "y", outline, SLATE, -w - 0.06, w + 0.06))
    for sx in (-1, 1):
        parts.append(cprism(f"post_box.gable{sx}", "y", [(-d, high), (d, high), (0, ridge)], APPLE, sx * w - 0.01, sx * w + 0.01))
    return parts


def stall(face, open=True):
    """A market stall a tile square, open to the south: a counter across its
    front with produce on it, posts at its corners and a striped awning
    sloping down to the front. Closed, the counter is bare under a cloth and
    the awning is furled against the back posts."""
    parts = [
        box("stall", (-0.48, -0.48, 0.0), (0.48, -0.08, 0.85), BOARD),
        box("stall.top", (-0.5, -0.5, 0.85), (0.5, -0.05, 0.9), WOOD),
        box("stall.crate", (0.1, 0.1, 0), (0.42, 0.42, 0.4), BOARD),
    ]
    for sx in (-1, 1):
        parts.append(box(f"stall.fp{sx}", (sx * 0.46 - 0.035, -0.5, 0), (sx * 0.46 + 0.035, -0.43, 2.0), WOOD))
        parts.append(box(f"stall.bp{sx}", (sx * 0.46 - 0.035, 0.43, 0), (sx * 0.46 + 0.035, 0.5, 2.35), WOOD))
    if open:
        parts += [
            box("stall.apples", (-0.42, -0.42, 0.9), (-0.12, -0.14, 0.98), APPLE),
            box("stall.greens", (-0.06, -0.42, 0.9), (0.18, -0.14, 0.97), GREEN),
            box("stall.loaf", (0.24, -0.38, 0.9), (0.42, -0.18, 0.99), BREAD),
        ]
        for k in range(6):
            x0 = -0.55 + k * 1.1 / 6
            pts = [Vector((x0, -0.62, 1.95)), Vector((x0 + 1.1 / 6, -0.62, 1.95)), Vector((x0 + 1.1 / 6, 0.52, 2.35)), Vector((x0, 0.52, 2.35))]
            parts.append(prism(f"stall.awning{k}", pts, Vector((0, 0, 0.04)), CANVAS if k % 2 == 0 else CANVAS2))
        parts.append(box("stall.valance", (-0.55, -0.64, 1.82), (0.55, -0.6, 1.97), CANVAS))
    else:
        parts.append(box("stall.cloth", (-0.52, -0.54, 0.55), (0.52, -0.03, 0.94), CANVAS2))
        parts.append(cyl("stall.furled", 0.1, -0.55, 0.55, CANVAS, 8, (0.46, 2.22), "x"))
    return parts if face == "s" else rot("", parts, 1)


def cart():
    """A two-wheeled hand cart, its bed along x, its shafts down to the east."""
    parts = [
        box("cart", (-0.55, -0.36, 0.5), (0.4, 0.36, 0.58), BOARD),
        box("cart.s0", (-0.55, -0.38, 0.58), (0.4, -0.33, 0.8), WOOD),
        box("cart.s1", (-0.55, 0.33, 0.58), (0.4, 0.38, 0.8), WOOD),
        box("cart.back", (-0.58, -0.38, 0.5), (-0.53, 0.38, 0.8), WOOD),
        box("cart.load", (-0.45, -0.28, 0.58), (0.2, 0.28, 0.75), STRAW),
        box("cart.axle", (-0.12, -0.45, 0.33), (-0.04, 0.45, 0.39), WOOD),
    ]
    for sy in (-1, 1):
        parts.append(cyl(f"cart.wheel{sy}", 0.36, sy * 0.42 - 0.04, sy * 0.42 + 0.04, WOOD, 10, (-0.08, 0.36), "y"))
        parts.append(solid(f"cart.shaft{sy}", [Vector(p) for p in [(0.4, sy * 0.3 - 0.03, 0.5), (0.4, sy * 0.3 + 0.03, 0.5), (0.4, sy * 0.3 + 0.03, 0.56), (0.4, sy * 0.3 - 0.03, 0.56),
                                                                   (0.95, sy * 0.26 - 0.03, 0.0), (0.95, sy * 0.26 + 0.03, 0.0), (0.95, sy * 0.26 + 0.03, 0.06), (0.95, sy * 0.26 - 0.03, 0.06)]],
                           [[3, 2, 1, 0], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]], WOOD))
    return parts


def rod(name, p0, p1, w, material):
    """A square bar `w` across from p0 to p1."""
    p0, p1 = Vector(p0), Vector(p1)
    d = (p1 - p0).normalized()
    u = d.cross(Vector((0, 0, 1)) if abs(d.z) < 0.9 else Vector((1, 0, 0))).normalized() * (w / 2)
    v = d.cross(u).normalized() * (w / 2)
    return prism(name, [p0 + u + v, p0 - u + v, p0 - u - v, p0 + u - v], p1 - p0, material)


LAMP_HEAD = 0.76


def lamp_head(n, at, z, lit):
    """A six-sided glazed lantern `LAMP_HEAD` high from `z`: a tray, panes
    between iron ribs, a flared eave and a roof to a brass finial. Wider than
    a real one, so its ribs and eave survive the pixelling."""
    x, y = at
    parts = [
        cyl(f"{n}.tray", 0.15, z, z + 0.06, IRON, 6, at),
        cyl(f"{n}.glass", 0.13, z + 0.06, z + 0.4, LAMP_LIT if lit else LAMP_GLASS, 6, at),
        cyl(f"{n}.band", 0.15, z + 0.4, z + 0.44, IRON, 6, at),
        cyl(f"{n}.eave", 0.21, z + 0.44, z + 0.47, IRON, 6, at),
        cyl(f"{n}.finial", 0.035, z + 0.68, z + LAMP_HEAD, BRASS, 6, at),
    ]
    rim = [Vector((x + 0.19 * math.cos(math.pi / 3 * k + math.pi / 6), y + 0.19 * math.sin(math.pi / 3 * k + math.pi / 6), z + 0.47)) for k in range(6)]
    parts.append(solid(f"{n}.roof", rim + [Vector((x, y, z + 0.68))], [[5, 4, 3, 2, 1, 0]] + [[k, (k + 1) % 6, 6] for k in range(6)], IRON))
    for k in range(6):
        a = math.pi / 3 * k + math.pi / 6
        rx, ry = x + 0.135 * math.cos(a), y + 0.135 * math.sin(a)
        parts.append(box(f"{n}.rib{k}", (rx - 0.018, ry - 0.018, z + 0.06), (rx + 0.018, ry + 0.018, z + 0.4), IRON))
    return parts


def bracket(n, root, out, reach=0.42):
    """A scrolled iron arm from `root` along `out`, braced from below, with a
    hook at its end; returns its parts and where a head hangs from."""
    end = root + out * reach
    curl = root + out * 0.2 + Vector((0, 0, -0.13))
    parts = [
        rod(f"{n}.arm", root, end, 0.04, IRON),
        rod(f"{n}.brace", root + Vector((0, 0, -0.32)), curl - out * 0.08, 0.03, IRON),
        rod(f"{n}.hook", end, end - Vector((0, 0, 0.08)), 0.025, IRON),
    ]
    ring = [curl + out * (0.08 * math.cos(math.pi / 4 * k)) + Vector((0, 0, 0.08 * math.sin(math.pi / 4 * k))) for k in range(8)]
    parts += [rod(f"{n}.curl{k}", ring[k], ring[(k + 1) % 8], 0.025, IRON) for k in range(8)]
    return parts, end - Vector((0, 0, 0.08))


def lantern(lit=True):
    """A village lantern: a stone foot, an iron post collared at the knee and
    the neck, and a glazed head on top."""
    neck = 2.12
    return [
        box("lantern.foot", (-0.15, -0.15, 0), (0.15, 0.15, 0.12), STONE),
        box("lantern.cap", (-0.11, -0.11, 0.12), (0.11, 0.11, 0.18), STONE),
        cyl("lantern", 0.045, 0.18, neck, IRON, 8),
        cyl("lantern.knee", 0.07, 0.4, 0.46, IRON, 8),
        cyl("lantern.neck", 0.08, neck - 0.06, neck, IRON, 8),
    ] + lamp_head("lantern.head", (0, 0), neck, lit)


def wall_lamp(axis, lit=True):
    """A lantern hung from a scrolled bracket out of a wall, a little over a
    door's head: `_x` out of a south wall, `_y` out of an east one."""
    n = f"wall_lamp_{axis}"
    zb = DOOR_HIGH + 0.3
    parts, hook = bracket(n, Vector((0, -HALF, zb)), Vector((0, -1, 0)))
    parts.append(box(n, (-0.07, -HALF - 0.03, zb - 0.4), (0.07, -HALF, zb + 0.1), IRON))
    parts.append(box(f"{n}.stub", (-0.02, -HALF, zb), (0.02, 0.05, zb + 0.04), IRON))
    parts += lamp_head(f"{n}.head", (hook.x, hook.y), hook.z - LAMP_HEAD, lit)
    return parts if axis == "x" else rot("", parts, 1)


def torch_head(n, top, lean, lit):
    """A pitch-soaked rag bound round a shaft's end, its top an ember when
    lit; the flame is drawn over it in the game, not baked here."""
    parts = [rod(f"{n}.rag", top - lean * 0.26, top, 0.16, PITCH_RAG),
             rod(f"{n}.bind", top - lean * 0.29, top - lean * 0.23, 0.18, IRON)]
    if lit:
        parts.append(rod(f"{n}.ember", top - lean * 0.05, top + lean * 0.02, 0.17, EMBER))
    return parts


def torch(axis, lit=True):
    """A torch in an iron sconce on a wall, leant out from it: `_x` out of a
    south wall, `_y` out of an east one."""
    n = f"torch_{axis}"
    z = DOOR_HIGH - 0.45
    lean = Vector((0, -0.4, 1)).normalized()
    foot = Vector((0, -HALF - 0.12, z))
    top = foot + lean * 0.85
    parts = [
        box(n, (-0.07, -HALF - 0.03, z - 0.2), (0.07, -HALF, z + 0.4), IRON),
        box(f"{n}.stub", (-0.02, -HALF, z + 0.2), (0.02, 0.05, z + 0.24), IRON),
        box(f"{n}.stay", (-0.025, -HALF - 0.22, z + 0.2), (0.025, -HALF, z + 0.25), IRON),
        cyl(f"{n}.cup", 0.1, z + 0.18, z + 0.3, IRON, 8, (0, -HALF - 0.2)),
        rod(f"{n}.shaft", foot, top, 0.08, WOOD),
    ]
    parts += torch_head(n, top, lean, lit)
    return parts if axis == "x" else rot("", parts, 1)


def torch_stand(lit=True):
    """A standing torch: three iron feet, a post and a cup the torch stands in."""
    n = "torch_stand"
    up = Vector((0, 0, 1))
    parts = [cyl(n, 0.045, 0.0, 1.3, IRON, 8),
             cyl(f"{n}.cup", 0.1, 1.22, 1.36, IRON, 8),
             rod(f"{n}.shaft", Vector((0, 0, 1.2)), Vector((0, 0, 1.7)), 0.08, WOOD)]
    for k in range(3):
        a = 2 * math.pi * k / 3 + math.pi / 2
        parts.append(rod(f"{n}.leg{k}", Vector((0, 0, 0.35)), Vector((0.24 * math.cos(a), 0.24 * math.sin(a), 0)), 0.03, IRON))
    return parts + torch_head(n, Vector((0, 0, 1.7)), up, lit)


def fence(axis):
    """A rail fence on the edge, waist high, a post at each end."""
    n = f"fence_{axis}"
    return [
        cbox(f"{n}.p0", axis, -0.5, -0.43, -0.04, 0.04, 0, RAIL, WOOD),
        cbox(f"{n}.p1", axis, 0.43, 0.5, -0.04, 0.04, 0, RAIL, WOOD),
        cbox(n, axis, -0.5, 0.5, -0.025, 0.025, RAIL - 0.15, RAIL - 0.07, WOOD),
        cbox(f"{n}.mid", axis, -0.5, 0.5, -0.025, 0.025, RAIL / 2 - 0.04, RAIL / 2 + 0.04, WOOD),
    ]


def fence_gate(axis):
    """A gateway in a fence, its leaf swung open inward, out of the way."""
    n = f"fence_gate_{axis}"
    parts = [
        cbox(f"{n}.p0", axis, -0.5, -0.42, -0.05, 0.05, 0, RAIL + 0.15, WOOD),
        cbox(f"{n}.p1", axis, 0.42, 0.5, -0.05, 0.05, 0, RAIL + 0.15, WOOD),
    ]
    # The leaf, hinged at the low post, standing square to the fence.
    for z0, z1 in ((0.15, 0.22), (RAIL - 0.15, RAIL - 0.07)):
        parts.append(cbox(f"{n}{z0}", axis, -0.46, -0.4, 0.05, 0.75, z0, z1, BOARD))
    parts.append(cbox(f"{n}.stile", axis, -0.46, -0.4, 0.7, 0.76, 0.1, RAIL - 0.05, BOARD))
    return parts


def garden():
    """A tile of tilled ground in two ridges, a row of greens on each."""
    parts = [box("garden", (-0.5, -0.5, 0), (0.5, 0.5, 0.04), SOIL)]
    for k, y in enumerate((-0.25, 0.25)):
        parts.append(box(f"garden.ridge{k}", (-0.48, y - 0.13, 0.04), (0.48, y + 0.13, 0.1), SOIL))
        for i, x in enumerate((-0.3, 0.0, 0.3)):
            m = LEAF if (i + k) % 2 else LEAF2
            parts.append(cyl(f"garden.p{k}{i}", 0.1, 0.1, 0.24, m, 6, (x, y)))
    return parts


# A field's rows run across its tiles edge to edge, so a field reads as one
# ploughed piece rather than a tile's beds repeated.
FURROWS = (-0.33, 0.0, 0.33)


def furrowed(name, soil):
    """A tile of ploughed ground in three ridges, edge to edge."""
    parts = [box(name, (-0.5, -0.5, 0), (0.5, 0.5, 0.03), soil)]
    for k, y in enumerate(FURROWS):
        parts.append(box(f"{name}.ridge{k}", (-0.5, y - 0.09, 0.03), (0.5, y + 0.09, 0.09), soil))
    return parts


def crop_fallow():
    """A field lying fallow: worked soil, ridges worn low, a weed or two."""
    parts = [box("crop_fallow", (-0.5, -0.5, 0), (0.5, 0.5, 0.03), SOIL)]
    for k, y in enumerate(FURROWS):
        parts.append(box(f"crop_fallow.ridge{k}", (-0.5, y - 0.1, 0.03), (0.5, y + 0.1, 0.06), SOIL))
    for i, (x, y) in enumerate(((-0.28, -0.33), (0.3, 0.33))):
        parts.append(cyl(f"crop_fallow.weed{i}", 0.07, 0.06, 0.12, LEAF2, 6, (x, y)))
    return parts


def rows_of(name, high, r, material, every=4):
    """A row of plants along each ridge, `every` to a tile."""
    parts = []
    for k, y in enumerate(FURROWS):
        for i in range(every):
            x = -0.5 + (i + 0.5) / every
            m = material if (i + k) % 2 else LEAF
            parts.append(cyl(f"{name}.p{k}{i}", r, 0.09, high, m, 6, (x, y)))
    return parts


def crop_wheat_sown():
    """Wheat just sown: fresh-turned ridges, a seedling showing here and
    there."""
    parts = furrowed("crop_wheat_sown", SOIL_TURNED)
    for i, (x, y) in enumerate(((-0.3, -0.33), (0.1, 0.0), (0.35, 0.33), (-0.1, 0.33))):
        parts.append(cyl(f"crop_wheat_sown.s{i}", 0.05, 0.09, 0.14, LEAF2, 6, (x, y)))
    return parts


def crop_wheat_shoots():
    """Wheat come up in short green rows."""
    return furrowed("crop_wheat_shoots", SOIL_TURNED) + rows_of("crop_wheat_shoots", 0.18, 0.07, LEAF2)


def standing(name, high, half, body, top, every):
    """Wheat standing in a row along each ridge, edge to edge so a field's
    rows run on unbroken, tufted along its top `every` to a tile."""
    parts = []
    for k, y in enumerate(FURROWS):
        parts.append(box(f"{name}.row{k}", (-0.5, y - half, 0.09), (0.5, y + half, high), body))
        for i in range(every):
            x = -0.5 + (i + 0.5 + 0.5 * (k % 2)) / every
            if x > 0.5:
                x -= 1.0
            parts.append(box(f"{name}.t{k}{i}", (x - 0.05, y - half * 0.7, high), (x + 0.05, y + half * 0.7, high + 0.06), top))
    return parts


def crop_wheat_green():
    """Wheat grown tall and green, the rows near closing over the soil."""
    return furrowed("crop_wheat_green", SOIL_TURNED) + standing("crop_wheat_green", 0.26, 0.11, LEAF2, LEAF, 4)


def crop_wheat_ripe():
    """Wheat ripe for reaping: gold, its ears darker along the top."""
    return furrowed("crop_wheat_ripe", SOIL) + standing("crop_wheat_ripe", 0.3, 0.12, RIPE, RIPE_EAR, 5)


def crop_stubble():
    """A field reaped: short straw stubble standing in the rows."""
    parts = furrowed("crop_stubble", SOIL)
    for k, y in enumerate(FURROWS):
        parts.append(box(f"crop_stubble.row{k}", (-0.5, y - 0.06, 0.09), (0.5, y + 0.06, 0.14), STRAW))
    return parts


def cobble():
    """A tile of cobbles, set flat."""
    parts = [box("cobble", (-0.5, -0.5, 0), (0.5, 0.5, 0.02), SOOT)]
    for j in range(4):
        for i in range(4):
            off = 0.125 if j % 2 else 0.0
            x0 = -0.5 + i * 0.25 + off
            x1 = min(x0 + 0.22, 0.5)
            if x0 >= 0.5:
                continue
            parts.append(box(f"cobble.{i}{j}", (x0 + 0.015, -0.5 + j * 0.25 + 0.015, 0.0), (x1, -0.5 + (j + 1) * 0.25 - 0.015, 0.05), COBBLE_STONE))
    return parts


def woodpile(axis):
    parts = [cbox(f"woodpile_{axis}.base", axis, -0.5, 0.5, -0.25, 0.25, 0, 0.04, WOOD)]
    k = 0
    for row, n in enumerate((4, 3, 2)):
        for i in range(n):
            t = -0.18 + (i + row * 0.5) * 0.12
            pts = (t, 0.1 + row * 0.11)
            if axis == "x":
                parts.append(cyl(f"woodpile_{axis}.{k}", 0.065, -0.48, 0.48, WOOD, 6, pts, "x"))
            else:
                parts.append(cyl(f"woodpile_{axis}.{k}", 0.065, -0.48, 0.48, WOOD, 6, pts, "y"))
            k += 1
    return parts


def bellcote():
    """A bell in a little stone arch, standing on a gable's apex."""
    parts = [
        box("bellcote", (-0.12, -0.38, 0), (0.12, -0.24, 1.2)),
        box("bellcote.r", (-0.12, 0.24, 0), (0.12, 0.38, 1.2)),
        box("bellcote.sill", (-0.14, -0.38, 0), (0.14, 0.38, 0.3)),
        cprism("bellcote.top", "y", [(-0.42, 1.2), (0.42, 1.2), (0, 1.6)], STONE, -0.14, 0.14),
        box("bellcote.bell", (-0.1, -0.13, 0.55), (0.1, 0.13, 0.92), BRASS),
        box("bellcote.lip", (-0.12, -0.16, 0.5), (0.12, 0.16, 0.57), BRASS),
        box("bellcote.yoke", (-0.04, -0.24, 0.95), (0.04, 0.24, 1.0), WOOD),
    ]
    return parts


def _arc(cx, cy, rx, ry, a0, a1, steps):
    return [(cx + rx * math.cos(math.radians(a0 + (a1 - a0) * k / steps)),
             cy + ry * math.sin(math.radians(a0 + (a1 - a0) * k / steps))) for k in range(steps + 1)]


def sign_icon(trade, n, y, z):
    """What a board shows, in silhouette through both faces, about its
    middle at (0, y, z): outlines in the board's plane, across then up."""
    k = 1.65

    def pr(name, outline, material, t=0.05):
        return cprism(f"{n}.{name}", "y", [(y + a * k, z + c * k) for a, c in outline], material, -t, t)

    def bx(name, a0, a1, c0, c1, material, t=0.05):
        return pr(name, [(a0, c0), (a1, c0), (a1, c1), (a0, c1)], material, t)

    if trade == "inn":
        return [
            bx("mug", -0.08, 0.06, -0.13, 0.07, WOOD),
            bx("hoop0", -0.085, 0.065, -0.1, -0.08, BRASS, 0.055),
            bx("hoop1", -0.085, 0.065, 0.02, 0.04, BRASS, 0.055),
            pr("froth", _arc(-0.01, 0.07, 0.1, 0.06, 0, 180, 8), LINEN, 0.055),
            bx("grip0", 0.06, 0.13, 0.03, 0.05, WOOD),
            bx("grip1", 0.11, 0.13, -0.09, 0.05, WOOD),
            bx("grip2", 0.06, 0.13, -0.09, -0.07, WOOD),
        ]
    if trade == "smith":
        anvil = [(-0.17, 0.05), (-0.06, 0.02), (-0.06, 0.07), (0.14, 0.07), (0.14, 0.0), (0.06, -0.02),
                 (0.04, -0.09), (0.1, -0.12), (0.1, -0.15), (-0.1, -0.15), (-0.1, -0.12), (-0.04, -0.09), (-0.05, -0.02), (-0.1, 0.0)]
        return [
            pr("anvil", anvil, IRON),
            pr("haft", [(-0.02, 0.07), (0.0, 0.07), (0.12, 0.19), (0.1, 0.21)], WOOD, 0.055),
            pr("head", [(0.03, 0.17), (0.08, 0.12), (0.14, 0.18), (0.09, 0.23)], IRON, 0.055),
        ]
    if trade == "bakery":
        loaf = _arc(0.0, -0.06, 0.17, 0.15, 0, 180, 10)
        parts = [pr("loaf", loaf, BREAD)]
        for i, a in enumerate((-0.08, 0.0, 0.08)):
            parts.append(pr(f"score{i}", [(a - 0.03, 0.0), (a - 0.015, 0.0), (a + 0.035, 0.07), (a + 0.02, 0.07)], WOOD, 0.055))
        parts.append(bx("board", -0.19, 0.19, -0.09, -0.06, WOOD))
        return parts
    if trade == "store":
        jar = [(-0.04, 0.12), (-0.04, 0.08), (-0.1, 0.05)] + _arc(0.0, -0.03, 0.11, 0.1, 180, 360, 8)[1:-1] + [(0.1, 0.05), (0.04, 0.08), (0.04, 0.12)]
        return [
            pr("jar", jar, CLAY_RIDGE),
            bx("lip", -0.06, 0.06, 0.12, 0.15, WOOD, 0.055),
            bx("band", -0.105, 0.105, 0.0, 0.02, LINEN, 0.055),
        ]
    if trade == "guild":
        parts = [
            bx("post", -0.012, 0.012, -0.12, 0.13, GOLD),
            bx("beam", -0.16, 0.16, 0.1, 0.12, GOLD),
            pr("knob", _arc(0.0, 0.14, 0.025, 0.025, 0, 360, 8)[:-1], GOLD),
            bx("foot", -0.07, 0.07, -0.15, -0.12, GOLD),
        ]
        for side, a in (("l", -0.14), ("r", 0.14)):
            parts.append(pr(f"str{side}", [(a - 0.004, 0.1), (a + 0.004, 0.1), (a + 0.05, -0.02), (a - 0.05, -0.02)], GOLD, 0.03))
            parts.append(pr(f"pan{side}", _arc(a, -0.02, 0.065, 0.04, 180, 360, 6), GOLD, 0.055))
        return parts
    if trade == "arms":
        shield = [(-0.13, 0.14), (0.13, 0.14), (0.13, 0.02)] + _arc(0.0, 0.02, 0.13, 0.17, 0, -180, 10)[1:]
        return [
            pr("rim", shield, GOLD, 0.05),
            pr("shield", [(a * 0.82, 0.02 + (c - 0.02) * 0.85) for a, c in shield], BLUE, 0.055),
            pr("chev", [(-0.11, -0.02), (0.0, 0.08), (0.11, -0.02), (0.11, 0.03), (0.0, 0.13), (-0.11, 0.03)], GOLD, 0.06),
        ]
    if trade == "harbour":
        arms = _arc(0.0, -0.03, 0.13, 0.1, 180, 360, 8) + _arc(0.0, -0.03, 0.1, 0.07, 360, 180, 8)
        ring = _arc(0.0, 0.135, 0.04, 0.035, 0, 360, 10)[:-1]
        return [
            bx("shank", -0.016, 0.016, -0.13, 0.11, GOLD),
            bx("stock", -0.09, 0.09, 0.07, 0.095, GOLD),
            pr("ring", ring, GOLD, 0.045),
            pr("arms", arms, GOLD),
            pr("fluke0", [(-0.16, -0.0), (-0.1, -0.05), (-0.14, -0.08)], GOLD, 0.055),
            pr("fluke1", [(0.16, -0.0), (0.1, -0.05), (0.14, -0.08)], GOLD, 0.055),
        ]
    if trade == "shipyard":
        return [
            pr("hull", [(-0.18, -0.05), (0.18, -0.05), (0.13, -0.13), (-0.12, -0.13)], WOOD),
            bx("mast", -0.012, 0.012, -0.05, 0.17, WOOD, 0.055),
            pr("main", [(0.02, 0.16), (0.02, -0.02), (0.14, -0.02)], CANVAS, 0.055),
            pr("fore", [(-0.02, 0.13), (-0.02, -0.02), (-0.13, -0.02)], CANVAS, 0.055),
        ]
    if trade == "fish":
        body = _arc(-0.03, 0.0, 0.12, 0.06, 0, 360, 14)[:-1]
        return [
            pr("fish", body, FISH),
            pr("tail", [(0.07, 0.0), (0.17, 0.07), (0.15, 0.0), (0.17, -0.07)], FISH),
            pr("belly", _arc(-0.03, -0.005, 0.1, 0.03, 180, 360, 8), LINEN, 0.055),
            bx("eye", -0.13, -0.11, 0.01, 0.03, SOOT, 0.06),
        ]
    raise KeyError(trade)


TRADES = ("inn", "smith", "bakery", "store")

# What each trade's board is painted, against what its emblem is made of: an
# iron anvil on pale canvas, half in shade, read as a blank board.
PAINTED = {"inn": GREEN, "smith": CANVAS, "bakery": CANVAS2, "store": GREEN, "guild": CLOTH, "arms": CANVAS2,
           "harbour": BLUE, "shipyard": CANVAS2, "fish": GREEN}


def sign(trade, axis):
    """A framed board hung on two short links from a scrolled iron bracket
    out of a front wall, the bracket under the storey's top beam so the board
    hangs well over a head: `_x` out of a south wall, `_y` out of an east one."""
    n = f"sign_{trade}_{axis}"
    zb = DOOR_HIGH + LINTEL + 0.45
    top, low = zb - 0.08, zb - 0.76
    y0, y1 = -1.25, -0.3
    parts = [
        box(f"{n}.bracket", (-0.025, -1.33, zb), (0.025, 0.05, zb + 0.05), IRON),
        box(f"{n}.plate", (-0.06, -HALF - 0.02, zb - 0.36), (0.06, -HALF + 0.01, zb + 0.1), IRON),
        cprism(f"{n}.stay", "y", [(-HALF, zb - 0.32), (-HALF, zb - 0.26), (-0.78, zb), (-0.86, zb)], IRON, -0.02, 0.02),
        cyl(f"{n}.finial", 0.035, -0.025, 0.025, IRON, 8, (-1.33, zb + 0.025), "x"),
    ]
    for side, a in (("l", y0 + 0.08), ("r", y1 - 0.08)):
        parts.append(box(f"{n}.link{side}", (-0.015, a - 0.015, top), (0.015, a + 0.015, zb), IRON))
    parts += [
        box(n, (-0.03, y0 + 0.04, low + 0.04), (0.03, y1 - 0.04, top - 0.04), PAINTED[trade]),
        box(f"{n}.rimb", (-0.04, y0, low), (0.04, y1, low + 0.05), WOOD),
        box(f"{n}.rimt", (-0.04, y0, top - 0.05), (0.04, y1, top), WOOD),
        box(f"{n}.riml", (-0.04, y0, low), (0.04, y0 + 0.05, top), WOOD),
        box(f"{n}.rimr", (-0.04, y1 - 0.05, low), (0.04, y1, top), WOOD),
    ]
    parts += sign_icon(trade, n, (y0 + y1) / 2, (low + top) / 2)
    return parts if axis == "x" else rot("", parts, 1)


def floor_flag():
    """A ground floor of flagstones, for a room worked at a fire or a church's:
    set flat, its top as `floor_in`'s."""
    parts = [box("floor_flag", (-0.495, -0.495, 0), (0.495, 0.495, 0.08), SOOT)]
    for j, (y0, y1) in enumerate(((-0.495, -0.02), (0.02, 0.495))):
        cuts = (-0.495, 0.1, 0.495) if j else (-0.495, -0.15, 0.495)
        for i in range(2):
            parts.append(box(f"floor_flag.{i}{j}", (cuts[i] + 0.02, y0 + 0.01, 0.0), (cuts[i + 1] - 0.02, y1 - 0.01, 0.12), COBBLE_STONE))
    return parts




VILLAGE = {}
for r in ROOFS:
    VILLAGE.update(roof_set(r))
for m in MATERIALS:
    for shape in GABLE_X:
        VILLAGE[f"{m}_gable_x_{shape}"] = lambda m=m, shape=shape: gable_x(m, shape)
    for ax in ("x", "y"):
        VILLAGE[f"{m}_shop_{ax}"] = lambda m=m, ax=ax: shop_window(m, ax)
        VILLAGE[f"{m}_dleft_{ax}"] = lambda m=m, ax=ax: double_door(m, ax, "left")
        VILLAGE[f"{m}_dright_{ax}"] = lambda m=m, ax=ax: double_door(m, ax, "right")
for ax in ("x", "y"):
    VILLAGE[f"st_lancet_{ax}"] = lambda ax=ax: lancet(ax)
    VILLAGE[f"st_slancet_{ax}"] = lambda ax=ax: stained_lancet(ax)
    VILLAGE[f"open_{ax}"] = lambda ax=ax: open_bay(ax)
    VILLAGE[f"counter_{ax}"] = lambda ax=ax: counter(ax)
    VILLAGE[f"shelf_{ax}"] = lambda ax=ax: against(ax, shelf(f"shelf_{ax}", books))
    VILLAGE[f"trough_{ax}"] = lambda ax=ax: trough(ax)
    VILLAGE[f"workbench_{ax}"] = lambda ax=ax: workbench() if ax == "y" else rot("", workbench(), -1)
    VILLAGE[f"fence_{ax}"] = lambda ax=ax: fence(ax)
    VILLAGE[f"fence_gate_{ax}"] = lambda ax=ax: fence_gate(ax)
    VILLAGE[f"woodpile_{ax}"] = lambda ax=ax: woodpile(ax)
    VILLAGE[f"wall_lamp_{ax}"] = lambda ax=ax: wall_lamp(ax)
    VILLAGE[f"wall_lamp_unlit_{ax}"] = lambda ax=ax: wall_lamp(ax, False)
    VILLAGE[f"torch_{ax}"] = lambda ax=ax: torch(ax)
    VILLAGE[f"torch_unlit_{ax}"] = lambda ax=ax: torch(ax, False)
    for trade in TRADES:
        VILLAGE[f"sign_{trade}_{ax}"] = lambda trade=trade, ax=ax: sign(trade, ax)
VILLAGE.update({
    "open_post": open_post,
    "bread_x": lambda: shelf("bread_x", loaves),
    "oven": oven,
    "forge": forge,
    "bellows": bellows,
    "anvil": anvil,
    "grindstone": grindstone,
    "plough": plough,
    "coal": coal,
    "sack": sack,
    "crate": crate,
    "altar_y": altar,
    "pew_y": pew,
    "lectern": lectern,
    "candles": candles,
    "physick_table": physick_table,
    "well": well,
    "post_box": post_box,
    "stall_s": lambda: stall("s"),
    "stall_e": lambda: stall("e"),
    "stall_s_closed": lambda: stall("s", open=False),
    "stall_e_closed": lambda: stall("e", open=False),
    # A trade's own counter, a stall by name so the one row whose trade
    # names it works it: drawn as a shop counter, open or shut alike.
    "stall_arcana_s": lambda: counter("x", "stall_arcana_s"),
    "stall_arcana_e": lambda: counter("y", "stall_arcana_e"),
    "stall_arcana_s_closed": lambda: counter("x", "stall_arcana_s_closed"),
    "stall_arcana_e_closed": lambda: counter("y", "stall_arcana_e_closed"),
    "cart_x": cart,
    "cart_y": lambda: rot("", cart(), 1),
    "lantern": lantern,
    "lantern_unlit": lambda: lantern(False),
    "torch_stand": torch_stand,
    "torch_stand_unlit": lambda: torch_stand(False),
    "garden": garden,
    "crop_fallow": crop_fallow,
    "crop_wheat_sown": crop_wheat_sown,
    "crop_wheat_shoots": crop_wheat_shoots,
    "crop_wheat_green": crop_wheat_green,
    "crop_wheat_ripe": crop_wheat_ripe,
    "crop_stubble": crop_stubble,
    "cobble": cobble,
    "floor_flag": floor_flag,
    "bellcote": bellcote,
})
VILLAGE_FLAT = [
    "garden",
    "crop_fallow",
    "crop_wheat_sown",
    "crop_wheat_shoots",
    "crop_wheat_green",
    "crop_wheat_ripe",
    "crop_stubble",
    "cobble",
    "floor_flag",
]
