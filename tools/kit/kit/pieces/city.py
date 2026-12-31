"""The city's pieces: the curtain wall and its crenels, gates, portcullis,
the cathedral's stone, spires and pinnacles, streets, banks and bridges. An
edge piece's thickness stands either side of its edge, a point piece about its
grid point."""

import math

from mathutils import Matrix, Vector

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403
from .house import *  # noqa: F403
from .village import *  # noqa: F403

CREST = BODY_WORN
# A river or moat is cut this far below the ground; banks and bridge arches
# stand on the water, so their origin is their foot as any wall's is.
RIVER = 1.5
CW = S["WALL_THICK"] / 2  # half a curtain wall's thickness, centred on the tiles it stands on


def cw_block(axis, kind):
    """A storey of curtain wall, a tile along its line and its whole thickness
    across, centred on the tiles it stands on. `base` is battered at its foot, `slit` has an arrow
    slit in both faces, `stub` is what a cutaway leaves."""
    n = f"cw_{kind}_{axis}"
    top = STUB if kind == "stub" else STOREY
    parts = [cbox(n, axis, -0.5, 0.5, -CW, CW, 0, top, STONE)]
    if kind == "base":
        for side in (-1, 1):
            outline = [(-CW * side, 0.0), (-(CW + 0.18) * side, 0.0), (-CW * side, 0.9)]
            t0, t1 = -0.5, 0.5
            if axis == "x":
                face = [Vector((t0, t, z)) for t, z in outline]
                parts.append(prism(f"{n}.batter{side}", face, Vector((t1 - t0, 0, 0)), STONE))
            else:
                face = [Vector((t, t0, z)) for t, z in outline]
                parts.append(prism(f"{n}.batter{side}", face, Vector((0, t1 - t0, 0)), STONE))
        parts.append(cbox(f"{n}.course", axis, -0.5, 0.5, -CW - 0.04, CW + 0.04, 0.9, 1.0, ASHLAR))
    if kind == "slit":
        for side in (-1, 1):
            t0 = side * CW - 0.01 if side > 0 else -CW - 0.01
            parts.append(cbox(f"{n}.slit{side}", axis, -0.05, 0.05, t0, t0 + 0.02, 0.8, 2.2, SOOT))
            parts.append(cbox(f"{n}.cross{side}", axis, -0.16, 0.16, t0, t0 + 0.02, 1.45, 1.55, SOOT))
    if kind == "wall":
        parts.append(cbox(f"{n}.string", axis, -0.5, 0.5, -CW - 0.04, CW + 0.04, STOREY - 0.12, STOREY, ASHLAR))
    if kind in ("wall", "slit"):
        # Its top is the walk's, drawn by the walk's flags: drawn here too,
        # the game set it in the plane of the wall's face, nearer than the
        # flags, and it came through them and over whoever walked there.
        parts.append(cbox(f"{n}.top", axis, -0.5, 0.5, -CW, CW, STOREY + 0.001, STOREY + 0.002, HOLE))
    return parts


def crenel(axis):
    """A parapet on the edge: solid to the waist, then a merlon in the
    middle of the tile and half an embrasure either side, so a run of them
    alternates merlon and gap; capped, a worn body's height at the merlon."""
    n = f"crenel_{axis}"
    t = 0.18
    return [
        cbox(n, axis, -0.5, 0.5, -t, t, 0, RAIL, STONE),
        cbox(f"{n}.sill", axis, -0.5, 0.5, -t - 0.03, t + 0.03, RAIL - 0.06, RAIL, ASHLAR),
        cbox(f"{n}.merlon", axis, -0.25, 0.25, -t, t, RAIL, CREST - 0.06, STONE),
        cbox(f"{n}.cap", axis, -0.28, 0.28, -t - 0.03, t + 0.03, CREST - 0.06, CREST, ASHLAR),
    ]


def crenel_corner():
    return [box("crenel_corner", (-0.3, -0.3, 0), (0.3, 0.3, CREST + 0.1)),
            box("crenel_corner.cap", (-0.33, -0.33, CREST + 0.1), (0.33, 0.33, CREST + 0.18), ASHLAR)]


def parapet(axis):
    """The low wall along a walk's inner edge, to the waist."""
    n = f"parapet_{axis}"
    return [cbox(n, axis, -0.5, 0.5, -0.15, 0.15, 0, RAIL - 0.06, STONE),
            cbox(f"{n}.cap", axis, -0.5, 0.5, -0.18, 0.18, RAIL - 0.06, RAIL, ASHLAR)]


def roof_flag():
    """The stone deck of a roof walk, its top at the origin."""
    parts = [box("roof_flag", (-0.5, -0.5, -0.1), (0.5, 0.5, -0.02), SOOT)]
    for j in range(2):
        for i in range(2):
            parts.append(box(f"roof_flag.{i}{j}", (-0.48 + i * 0.5, -0.48 + j * 0.5, -0.1), (-0.02 + i * 0.5, -0.02 + j * 0.5, 0.0), COBBLE_STONE))
    return parts


# Gate arches: three tiles of opening between two piers, an elliptical arch
# springing at ARCH_SPRING and its crown a little under the storey's top, so
# a worn body clears it everywhere it can stand.
ARCH_SPAN = S["ARCH_SPAN"]
ARCH_SPRING = 2.0
ARCH_CROWN = STOREY - 0.2
ARCH_T = S["ARCH_T"]


def arch_z(a, spring=ARCH_SPRING, crown=ARCH_CROWN, span=ARCH_SPAN):
    u = min(1.0, abs(a) / span)
    return spring + (crown - spring) * math.sqrt(max(0.0, 1 - u * u))


def arch_slice(name, axis, a0, a1, offset, material, t, spring=ARCH_SPRING, crown=ARCH_CROWN, span=ARCH_SPAN, top=STOREY, ring=True):
    """The stone over an arch between a0 and a1 (run coordinates, the run's
    middle at 0), the piece's own middle at `offset` along the run."""
    parts = []
    steps = 6
    for k in range(steps):
        u0 = a0 + (a1 - a0) * k / steps
        u1 = a0 + (a1 - a0) * (k + 1) / steps
        z0, z1 = arch_z(u0, spring, crown, span), arch_z(u1, spring, crown, span)
        outline = [(u0 - offset, z0), (u1 - offset, z1), (u1 - offset, top), (u0 - offset, top)]
        parts.append(cprism(f"{name}.{k}", axis, outline, material, -t, t))
        if ring:
            r = 0.22
            band = [(u0 - offset, z0), (u1 - offset, z1), (u1 - offset, z1 + r), (u0 - offset, z0 + r)]
            parts.append(cprism(f"{name}.ring{k}", axis, band, ASHLAR, -t - 0.035, t + 0.035))
    return parts


def gate(axis, pos):
    """One tile of a three-bay gate arch: `l`, `m` or `r` along its run."""
    n = f"gate_{pos}_{axis}"
    offset = {"l": -1.0, "m": 0.0, "r": 1.0}[pos]
    a0, a1 = offset - 0.5, offset + 0.5
    parts = []
    if pos == "l":
        parts.append(cbox(f"{n}.pier", axis, -0.5, -0.5 + (1.5 - ARCH_SPAN), -ARCH_T, ARCH_T, 0, STOREY, STONE))
        parts.append(cbox(f"{n}.impost", axis, -0.5, -0.5 + (1.5 - ARCH_SPAN) + 0.06, -ARCH_T - 0.04, ARCH_T + 0.04, ARCH_SPRING - 0.1, ARCH_SPRING, ASHLAR))
        a0 = -ARCH_SPAN
    if pos == "r":
        parts.append(cbox(f"{n}.pier", axis, 0.5 - (1.5 - ARCH_SPAN), 0.5, -ARCH_T, ARCH_T, 0, STOREY, STONE))
        parts.append(cbox(f"{n}.impost", axis, 0.5 - (1.5 - ARCH_SPAN) - 0.06, 0.5, -ARCH_T - 0.04, ARCH_T + 0.04, ARCH_SPRING - 0.1, ARCH_SPRING, ASHLAR))
        a1 = ARCH_SPAN
    parts += arch_slice(n, axis, a0, a1, offset, STONE, ARCH_T)
    if pos == "m":
        parts.append(cbox(f"{n}.key", axis, -0.1, 0.1, -ARCH_T - 0.05, ARCH_T + 0.05, ARCH_CROWN - 0.02, ARCH_CROWN + 0.3, ASHLAR))
    return parts


# A great arch: a city gate's, one arch over the whole of a wide passage
# `rise` storeys tall, piers at its ends only, its crown under the floor of
# the storey over it. Raised to four storeys it is round; lower it springs
# low and is flattened.
GREAT_SPANS = (15,)
GREAT_RISES = (2, 4)
GREAT_SPRING = S["GREAT_SPRING"]
# How far a great arch's crown stands under the top of its rise.
CROWN_UNDER = S["CROWN_UNDER"]
# How far a portcullis's teeth reach below its lowest rail.
TEETH = S["TEETH"]


def great_span(bays):
    return bays / 2 - (1.5 - ARCH_SPAN)


def great_curve(bays, rise):
    """Its spring, crown and top."""
    top = rise * STOREY
    crown = top - CROWN_UNDER
    return max(GREAT_SPRING, crown - great_span(bays)), crown, top


def great_arch(axis, bays, rise, k):
    """Tile `k` of a great arch `bays` tiles wide, from its west or south."""
    n = f"garch{bays}h{rise}_{k}_{axis}"
    offset = k - (bays - 1) / 2
    span = great_span(bays)
    spring, crown, top = great_curve(bays, rise)
    a0, a1 = offset - 0.5, offset + 0.5
    parts = []
    w = 1.5 - ARCH_SPAN
    if k == 0:
        parts.append(cbox(f"{n}.pier", axis, -0.5, -0.5 + w, -ARCH_T, ARCH_T, 0, top, STONE))
        parts.append(cbox(f"{n}.impost", axis, -0.5, -0.5 + w + 0.06, -ARCH_T - 0.04, ARCH_T + 0.04, spring - 0.1, spring, ASHLAR))
        a0 = -span
    if k == bays - 1:
        parts.append(cbox(f"{n}.pier", axis, 0.5 - w, 0.5, -ARCH_T, ARCH_T, 0, top, STONE))
        parts.append(cbox(f"{n}.impost", axis, 0.5 - w - 0.06, 0.5, -ARCH_T - 0.04, ARCH_T + 0.04, spring - 0.1, spring, ASHLAR))
        a1 = span
    parts += arch_slice(n, axis, a0, a1, offset, STONE, ARCH_T, spring=spring, crown=crown, span=span, top=top)
    if 2 * k + 1 == bays:
        parts.append(cbox(f"{n}.key", axis, -0.12, 0.12, -ARCH_T - 0.05, ARCH_T + 0.05, crown - 0.02, crown + 0.15, ASHLAR))
    return parts


def portcullis_grid(axis):
    """A tile of a great arch's portcullis, let down: heavy iron bars on its
    teeth at the sill and rails up it to the tallest arch's crown, in the
    slot through the arch's stone. One serves any arch: the game lifts it
    and cuts it to its arch where it is drawn (`structures::Portcullis`)."""
    n = f"pgrid_{axis}"
    top = max(great_curve(bays, rise)[1] for bays in GREAT_SPANS for rise in GREAT_RISES)
    parts = []
    # Three heavy bars a tile: five fine ones read as mesh once let down
    # across the whole arch.
    for j in (-1, 0, 1):
        a = j / 3
        parts.append(cbox(f"{n}.bar{j}", axis, a - 0.035, a + 0.035, -0.04, 0.04, 0.0, top, IRON))
    z = TEETH + 0.05
    thick = 0.05
    while z + thick < top:
        parts.append(cbox(f"{n}.rail{z:.2f}", axis, -0.5, 0.5, -0.05, 0.05, z - thick, z + thick, IRON))
        z += 0.6
        thick = 0.035
    return parts


def gate_stub(axis, pos):
    """What a cutaway leaves of an arch: its pier, to a stub's height, and
    its sill, so an arcade cut open still reads as one and its way through
    stays open."""
    n = f"gate_stub_{pos}_{axis}"
    w = 1.5 - ARCH_SPAN
    lo, hi = (-0.5, -0.5 + w) if pos == "l" else (0.5 - w, 0.5)
    return [cbox(n, axis, lo, hi, -ARCH_T, ARCH_T, 0, STUB, STONE),
            cbox(f"{n}.cap", axis, lo - 0.02, hi + 0.02, -ARCH_T - 0.03, ARCH_T + 0.03, STUB - 0.06, STUB, ASHLAR),
            cbox(f"{n}.sill", axis, -0.5, 0.5, -ARCH_T, ARCH_T, 0, 0.03, ASHLAR)]


def fire_stub():
    """What a cutaway leaves of a fire against a wall it cuts: its hearth
    stone to a stub's height and the embers on it, the breast gone with the
    wall."""
    return [box("fire_stub", (-0.48, -0.3, 0), (0.48, 0.4, STUB - 0.06), STONE),
            box("fire_stub.cap", (-0.5, -0.32, STUB - 0.06), (0.5, 0.42, STUB), ASHLAR),
            box("fire_stub.bed", (-0.26, -0.2, STUB), (0.26, 0.2, STUB + 0.02), SOOT),
            box("fire_stub.fire", (-0.16, -0.12, STUB + 0.02), (0.16, 0.12, STUB + 0.1), EMBER)]


def portcullis(axis):
    """A portcullis drawn up into its slot: its iron teeth and lowest bars
    showing under the arch, a hand over a worn body's head."""
    n = f"portcullis_{axis}"
    bottom = ARCH_SPRING + 0.35
    parts = []
    t = -ARCH_T - 0.06
    for k in range(-6, 7):
        a = k * 0.2
        top = arch_z(a)
        if top - bottom < 0.05:
            continue
        parts.append(cbox(f"{n}.bar{k}", axis, a - 0.025, a + 0.025, t - 0.03, t + 0.03, bottom - 0.12, top, IRON))
    for z in (bottom + 0.05, bottom + 0.3):
        span = ARCH_SPAN * math.sqrt(max(0.0, 1 - ((z - ARCH_SPRING) / (ARCH_CROWN - ARCH_SPRING)) ** 2)) - 0.03
        if span > 0.1:
            parts.append(cbox(f"{n}.rail{z}", axis, -span, span, t - 0.04, t + 0.04, z - 0.03, z + 0.03, IRON))
    return parts


def st_slit(axis):
    """A stone wall with an arrow slit, a cross of dark in both faces."""
    n = f"st_slit_{axis}"
    parts = [cbox(n, axis, -0.5, 0.5, -HALF, HALF, 0, STOREY, STONE)]
    for side in (-1, 1):
        t0 = HALF if side > 0 else -HALF - 0.02
        parts.append(cbox(f"{n}.slit{side}", axis, -0.045, 0.045, t0, t0 + 0.02, 0.9, 2.2, SOOT))
        parts.append(cbox(f"{n}.cross{side}", axis, -0.15, 0.15, t0, t0 + 0.02, 1.5, 1.6, SOOT))
    return parts


def buttress():
    """Drawn projecting south from its point on a wall's line: two
    set-offs under weathered caps, the top one dying into the wall."""
    n = "buttress"
    outline_lo = [(0, 0), (-0.95, 0), (-0.95, 1.4), (-0.6, 1.75), (0, 1.75)]
    outline_hi = [(0, 1.75), (-0.6, 1.75), (-0.6, 2.4), (0, STOREY)]
    parts = []
    for k, outline in enumerate((outline_lo, outline_hi)):
        face = [Vector((-0.24, y - HALF, z)) for y, z in outline]
        parts.append(prism(f"{n}.{k}", face, Vector((0.48, 0, 0)), STONE))
    parts.append(box(f"{n}.plinth", (-0.3, -0.95 - HALF - 0.06, 0), (0.3, -HALF, 0.25), ASHLAR))
    return parts


def rose(axis):
    """A rose window on an east wall's face (`_y`), or a south one's (`_x`):
    a ring of dressed stone, glass, a wheel of tracery, its middle a storey
    and a half up from where it is placed."""
    n = f"rose_{axis}"
    zc, r = 1.5, 1.15
    x0 = HALF
    parts = [
        cyl(n, r + 0.15, x0, x0 + 0.1, ASHLAR, 16, (0, zc), "x"),
        cyl(f"{n}.glass", r, x0 + 0.1, x0 + 0.11, GLASS, 16, (0, zc), "x"),
        cyl(f"{n}.hub", 0.22, x0 + 0.1, x0 + 0.16, ASHLAR, 10, (0, zc), "x"),
    ]
    for k in range(8):
        ang = k * math.pi / 4
        c, s = math.cos(ang), math.sin(ang)
        pts = [(-0.035, 0.22), (0.035, 0.22), (0.035, r), (-0.035, r)]
        face = [Vector((x0 + 0.1, u * c - v * s, zc + u * s + v * c)) for u, v in [(p[1], p[0]) for p in pts]]
        parts.append(prism(f"{n}.spoke{k}", face, Vector((0.06, 0, 0)), ASHLAR))
        parts.append(cyl(f"{n}.foil{k}", 0.17, x0 + 0.1, x0 + 0.15, ASHLAR, 8, (0.72 * math.cos(ang + math.pi / 8), zc + 0.72 * math.sin(ang + math.pi / 8)), "x"))
        parts.append(cyl(f"{n}.foilg{k}", 0.11, x0 + 0.15, x0 + 0.155, BLUE if k % 2 else CANVAS, 8, (0.72 * math.cos(ang + math.pi / 8), zc + 0.72 * math.sin(ang + math.pi / 8)), "x"))
    return parts if axis == "y" else rot("", parts, -1)


SPIRE_TALL = 10.0
SPIRE_R = 1.9


def spire():
    """An octagonal broach spire over a tower walk's middle four tiles: slate
    on eight faces to a gilt cross, a lucarne in each cardinal face."""
    n = "spire"
    sides = 8
    base = [Vector((SPIRE_R * math.cos(2 * math.pi * k / sides + math.pi / 8), SPIRE_R * math.sin(2 * math.pi * k / sides + math.pi / 8), 0)) for k in range(sides)]
    apex = Vector((0, 0, SPIRE_TALL))
    verts = base + [apex]
    faces = [list(range(sides - 1, -1, -1))] + [[k, (k + 1) % sides, sides] for k in range(sides)]

    def uv(co):
        return (co.x - co.y, co.z * 1.4)

    parts = [solid(n, verts, faces, SLATE, uv)]
    # Broaches: the square base's corners carried up into the octagon.
    for qx, qy in ((1, 1), (-1, 1), (-1, -1), (1, -1)):
        c = Vector((qx * 2.0, qy * 2.0, 0))
        a = Vector((qx * SPIRE_R * math.cos(math.pi / 8), qy * SPIRE_R * math.sin(math.pi / 8), 0))
        b = Vector((qx * SPIRE_R * math.sin(math.pi / 8), qy * SPIRE_R * math.cos(math.pi / 8), 0))
        top = Vector((qx * 1.2, qy * 1.2, 1.6))
        parts.append(solid(f"{n}.broach{qx}{qy}", [c, a, top, b], [[0, 1, 2], [0, 2, 3], [1, 3, 2], [0, 3, 1]], SLATE_RIDGE))
    for k in range(4):
        ang = k * math.pi / 2
        c, s = math.cos(ang), math.sin(ang)
        cx, cy = 1.45 * c, 1.45 * s
        lu = [box(f"{n}.lucarne{k}", (-0.25, -0.25, 2.6), (0.25, 0.25, 3.4), ASHLAR),
              box(f"{n}.lucarne{k}.dark", (-0.12, -0.27, 2.75), (0.12, -0.24, 3.25), SOOT)]
        roofp = [Vector((-0.3, -0.3, 3.4)), Vector((0.3, -0.3, 3.4)), Vector((0, -0.3, 3.75)),
                 Vector((-0.3, 0.3, 3.4)), Vector((0.3, 0.3, 3.4)), Vector((0, 0.3, 3.75))]
        lu.append(solid(f"{n}.lucarne{k}.roof", roofp, [[0, 1, 2], [3, 5, 4], [0, 3, 4, 1], [1, 4, 5, 2], [2, 5, 3, 0]], SLATE_RIDGE))
        rot("", lu, k - 1)
        for o in lu:
            o.data.transform(Matrix.Translation((cx, cy, 0)))
        parts += lu
    parts.append(box(f"{n}.cross", (-0.04, -0.04, SPIRE_TALL - 0.1), (0.04, 0.04, SPIRE_TALL + 0.9), GOLD))
    parts.append(box(f"{n}.arm", (-0.25, -0.04, SPIRE_TALL + 0.5), (0.25, 0.04, SPIRE_TALL + 0.58), GOLD))
    parts.append(cyl(f"{n}.ball", 0.12, SPIRE_TALL - 0.15, SPIRE_TALL + 0.05, GOLD, 8))
    return parts


def pinnacle():
    """A pinnacle on a grid point: a shaft, a gable each way and a crocketed
    spirelet."""
    n = "pinnacle"
    parts = [box(n, (-0.2, -0.2, 0), (0.2, 0.2, 1.0), STONE),
             box(f"{n}.band", (-0.23, -0.23, 0.9), (0.23, 0.23, 1.0), ASHLAR)]
    sides = 4
    base = [Vector((0.2 * math.cos(2 * math.pi * k / sides + math.pi / 4) * ROOT2, 0.2 * math.sin(2 * math.pi * k / sides + math.pi / 4) * ROOT2, 1.0)) for k in range(sides)]
    parts.append(solid(f"{n}.spire", base + [Vector((0, 0, 2.3))], [[3, 2, 1, 0]] + [[k, (k + 1) % 4, 4] for k in range(4)], STONE))
    parts.append(box(f"{n}.finial", (-0.05, -0.05, 2.25), (0.05, 0.05, 2.45), ASHLAR))
    return parts


def flag_pole():
    """A pole on a roof walk, the town's flag on it, flying east."""
    n = "flag_pole"
    tall = 3.6
    parts = [box(f"{n}.foot", (-0.15, -0.15, 0), (0.15, 0.15, 0.2), STONE),
             box(n, (-0.04, -0.04, 0.2), (0.04, 0.04, tall), WOOD),
             cyl(f"{n}.ball", 0.07, tall, tall + 0.12, GOLD, 6)]
    for k in range(4):
        x0 = 0.04 + k * 0.3
        sag = 0.04 * k
        pts = [Vector((x0, 0, tall - 0.05 - sag)), Vector((x0 + 0.3, 0, tall - 0.09 - sag)),
               Vector((x0 + 0.3, 0, tall - 0.89 - sag)), Vector((x0, 0, tall - 0.85 - sag))]
        parts.append(prism(f"{n}.flag{k}", pts, Vector((0, 0.03, 0)), BLUE if k % 2 == 0 else GOLD))
    return parts


def flag_staff():
    """A staff on open ground with a bar at FLAG_STAFF on its south side. The
    game hangs the banner from the bar: it moves, so it is not baked here."""
    n = "flag_staff"
    tall = FLAG_STAFF + 0.3
    return [box(f"{n}.foot", (-0.18, -0.18, 0), (0.18, 0.18, 0.25), STONE),
            box(n, (-0.045, -0.045, 0.25), (0.045, 0.045, tall), WOOD),
            box(f"{n}.bar", (-0.42, -0.11, FLAG_STAFF), (0.42, -0.05, FLAG_STAFF + 0.06), IRON),
            cyl(f"{n}.ball", 0.08, tall, tall + 0.14, GOLD, 6)]


def banner(axis):
    """A banner hung flat on a wall's outer face (`_x` a south wall's,
    `_y` an east one's) from a rod over the lintel's height: blue, a gold
    chevron, a swallow tail."""
    n = f"banner_{axis}"
    y = -HALF - 0.05
    z1 = DOOR_HIGH + LINTEL + 0.3
    z0 = z1 - 1.9
    parts = [box(f"{n}.rod", (-0.45, y - 0.06, z1), (0.45, y + 0.01, z1 + 0.06), IRON),
             solid(n, [Vector(p) for p in [(-0.36, y, z1), (0.36, y, z1), (0.36, y, z0), (0, y, z0 + 0.3), (-0.36, y, z0),
                                           (-0.36, y + 0.03, z1), (0.36, y + 0.03, z1), (0.36, y + 0.03, z0), (0, y + 0.03, z0 + 0.3), (-0.36, y + 0.03, z0)]],
                   [[0, 1, 2, 3, 4], [9, 8, 7, 6, 5], [0, 5, 6, 1], [1, 6, 7, 2], [2, 7, 8, 3], [3, 8, 9, 4], [4, 9, 5, 0]], BLUE)]
    yc = y - 0.01
    parts.append(solid(f"{n}.chevron", [Vector(p) for p in [(-0.3, yc, z1 - 0.9), (0, yc, z1 - 0.55), (0.3, yc, z1 - 0.9), (0.3, yc, z1 - 1.08), (0, yc, z1 - 0.73), (-0.3, yc, z1 - 1.08),
                                                         (-0.3, yc + 0.01, z1 - 0.9), (0, yc + 0.01, z1 - 0.55), (0.3, yc + 0.01, z1 - 0.9), (0.3, yc + 0.01, z1 - 1.08), (0, yc + 0.01, z1 - 0.73), (-0.3, yc + 0.01, z1 - 1.08)]],
                       [[0, 1, 4, 5], [1, 2, 3, 4], [11, 10, 7, 6], [10, 9, 8, 7]], GOLD))
    parts.append(box(f"{n}.star", (-0.1, yc - 0.005, z1 - 0.4), (0.1, yc + 0.005, z1 - 0.2), GOLD))
    return parts if axis == "x" else rot("", parts, 1)


def lamp_post(lit=True):
    """A street lamp: a stone step, an iron plinth, a post ringed at its
    middle, and a scrolled arm out to the screen's right that the lantern
    hangs from, so the head stands clear of the post."""
    n = "lamp_post"
    arm = DOOR_HIGH + LINTEL + 0.8
    mid = (0.66 + arm) / 2
    arm_parts, hook = bracket(n, Vector((0, 0, arm)), Vector((1, 1, 0)).normalized())
    parts = [
        box(f"{n}.step", (-0.2, -0.2, 0), (0.2, 0.2, 0.08), STONE),
        box(f"{n}.plinth", (-0.13, -0.13, 0.08), (0.13, 0.13, 0.6), IRON),
        box(f"{n}.moulding", (-0.145, -0.145, 0.3), (0.145, 0.145, 0.34), IRON),
        box(f"{n}.cap", (-0.16, -0.16, 0.6), (0.16, 0.16, 0.66), IRON),
        cyl(n, 0.055, 0.66, mid, IRON, 8),
        cyl(f"{n}.ring", 0.08, mid - 0.04, mid + 0.04, IRON, 8),
        cyl(f"{n}.upper", 0.045, mid, arm + 0.12, IRON, 8),
        cyl(f"{n}.crown", 0.075, arm + 0.12, arm + 0.17, IRON, 8),
        cyl(f"{n}.finial", 0.03, arm + 0.17, arm + 0.3, BRASS, 6),
    ]
    return parts + arm_parts + lamp_head(f"{n}.head", (hook.x, hook.y), hook.z - LAMP_HEAD, lit)


HIDE = flat("Hide", (0.55, 0.40, 0.24))
HIDE_DARK = flat("HideDark", (0.30, 0.20, 0.11))
ROPE = flat("Rope", (0.5, 0.42, 0.28))
WHEEL = flat("WheelWood", (0.62, 0.42, 0.24))
WHEEL_DARK = flat("WheelDark", (0.30, 0.19, 0.10))


def tanning_rack():
    """A hide laced between two braced posts on a frame, square on to the
    camera, and beside it the cog wheel that winds it taut, its crank out
    toward whoever turns it: they stand before it, their back to the camera,
    so one pose works it."""
    n = "tanning_rack"
    across = Vector((1, 1, 0)).normalized()
    toward = Vector((1, -1, 0)).normalized()
    up = Vector((0, 0, 1))

    def p(a, t, z):
        return across * a + toward * t + up * z

    def plate(name, outline, t0, t1, material):
        verts = [p(a, t0, z) for a, z in outline] + [p(a, t1, z) for a, z in outline]
        m = len(outline)
        faces = [list(range(m)), list(range(2 * m - 1, m - 1, -1))]
        faces += [[i, (i + 1) % m, m + (i + 1) % m, m + i] for i in range(m)]
        return solid(name, verts, faces, material)

    w, d, h = 0.5, 0.36, 1.8
    parts = []
    for k, t in enumerate((0.0, -d)):
        parts.append(rod(f"{n}.rail{k}", p(-w - 0.04, t, 0.04), p(w + 0.04, t, 0.04), 0.07, WOOD))
    for k, a in enumerate((-w, w)):
        parts.append(rod(f"{n}.end{k}", p(a, 0.04, 0.04), p(a, -d - 0.04, 0.04), 0.07, WOOD))
        parts.append(rod(f"{n}.post{k}", p(a, 0, 0), p(a, 0, h), 0.09, WOOD))
        parts.append(rod(f"{n}.brace{k}", p(a, -d, 0.05), p(a, -0.03, 1.0), 0.06, WOOD))
        foot = p(a, 0, 0)
        parts.append(cyl(f"{n}.lash{k}", 0.065, 0.95, 1.05, ROPE, 8, (foot.x, foot.y)))
    rag = [(-0.40, 1.62), (-0.28, 1.56), (-0.18, 1.67), (-0.05, 1.55), (0.08, 1.66), (0.22, 1.56),
           (0.41, 1.52), (0.31, 1.36), (0.42, 1.22), (0.30, 1.08), (0.40, 0.92), (0.40, 0.74),
           (0.22, 0.82), (0.08, 0.68), (-0.06, 0.80), (-0.22, 0.70), (-0.39, 0.74), (-0.30, 0.90),
           (-0.42, 1.05), (-0.31, 1.22), (-0.41, 1.40)]
    parts.append(plate(f"{n}.hide", rag, 0.05, 0.075, HIDE))
    belly = [(-0.16, 1.50), (0.14, 1.52), (0.20, 1.2), (0.1, 0.84), (-0.12, 0.86), (-0.21, 1.16)]
    parts.append(plate(f"{n}.belly", belly, 0.078, 0.083, HIDE_DARK))
    for k, (a, z) in enumerate([(-0.40, 1.62), (0.41, 1.52), (-0.39, 0.74), (0.40, 0.74)]):
        side = -w if a < 0 else w
        parts.append(rod(f"{n}.cord{k}", p(a, 0.06, z), p(side, 0.02, z + 0.04), 0.018, ROPE))

    hub = p(w + 0.4, 0.06, 0.7)
    r = 0.3

    def at(radius, angle, t=0.0):
        return hub + across * (radius * math.cos(angle)) + up * (radius * math.sin(angle)) + toward * t

    def ring(name, r0, r1, t0, t1, material, sides):
        verts, faces = [], []
        for i in range(sides):
            angle = 2 * math.pi * i / sides
            verts += [at(r0, angle, t0), at(r1, angle, t0), at(r1, angle, t1), at(r0, angle, t1)]
        for i in range(sides):
            j = (i + 1) % sides
            for k in range(4):
                faces.append([4 * i + k, 4 * i + (k + 1) % 4, 4 * j + (k + 1) % 4, 4 * j + k])
        return solid(name, verts, faces, material)

    parts.append(ring(f"{n}.rim", r - 0.07, r, -0.03, 0.05, WHEEL, 24))
    parts.append(ring(f"{n}.band", r - 0.09, r - 0.07, -0.02, 0.06, WHEEL_DARK, 24))
    for i in range(10):
        angle = 2 * math.pi * i / 10
        base = [at(r - 0.01, angle - 0.065 / r, t) for t in (-0.03, 0.05)]
        base += [at(r - 0.01, angle + 0.065 / r, t) for t in (0.05, -0.03)]
        tip = [at(r + 0.08, angle - 0.03 / r, t) for t in (-0.03, 0.05)]
        tip += [at(r + 0.08, angle + 0.03 / r, t) for t in (0.05, -0.03)]
        faces = [[0, 1, 2, 3], [7, 6, 5, 4], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]]
        parts.append(solid(f"{n}.cog{i}", base + tip, faces, WHEEL))
    for i in range(6):
        angle = 2 * math.pi * i / 6 + math.pi / 6
        parts.append(rod(f"{n}.spoke{i}", at(0.05, angle, 0.01), at(r - 0.08, angle, 0.01), 0.045, WHEEL))
    parts.append(ring(f"{n}.boss", 0.0, 0.08, -0.04, 0.07, WHEEL_DARK, 12))
    parts.append(rod(f"{n}.peg", hub + toward * 0.07, hub + toward * 0.12, 0.04, WOOD))
    back = hub - toward * 0.12
    for k, da in enumerate((-0.16, 0.16)):
        parts.append(rod(f"{n}.leg{k}", p(w + 0.4 + da, -0.12, 0.0), back, 0.06, WOOD))
    parts.append(rod(f"{n}.footrail", p(w, -0.12, 0.04), p(w + 0.58, -0.12, 0.04), 0.07, WOOD))
    pin = hub + toward * 0.12 + across * (0.2 * math.cos(2.2)) + up * (0.2 * math.sin(2.2))
    parts.append(rod(f"{n}.arm", hub + toward * 0.12, pin, 0.045, WHEEL_DARK))
    parts.append(rod(f"{n}.grip", pin, pin + toward * 0.15, 0.06, WOOD))
    parts.append(rod(f"{n}.wound", hub - across * 0.05 + up * 0.04, p(0.41, 0.06, 1.0), 0.022, ROPE))
    return parts


def fountain():
    """A fountain on a grid point, two tiles across: an octagonal basin at
    bench height, a pillar, an upper bowl and its jet."""
    n = "fountain"
    parts = [cyl(f"{n}.step", 1.15, 0, 0.12, ASHLAR, 8),
             cyl(n, 1.0, 0.12, BENCH + 0.12, STONE, 8),
             cyl(f"{n}.water", 0.86, BENCH, BENCH + 0.02, WATER, 8),
             cyl(f"{n}.rim", 1.03, BENCH + 0.07, BENCH + 0.15, ASHLAR, 8),
             cyl(f"{n}.pillar", 0.16, BENCH, 1.5, STONE, 8),
             cyl(f"{n}.bowl", 0.45, 1.35, 1.5, ASHLAR, 8),
             cyl(f"{n}.bowlw", 0.38, 1.5, 1.51, WATER, 8),
             cyl(f"{n}.top", 0.08, 1.5, 2.05, STONE, 6),
             cyl(f"{n}.jet", 0.05, 2.05, 2.35, WATER, 6)]
    for k in range(4):
        ang = k * math.pi / 2
        parts.append(cyl(f"{n}.spout{k}", 0.025, 0.4, 1.4, WATER, 4, (0.42 * math.cos(ang), 0.42 * math.sin(ang))))
    return parts


def market_cross():
    """A market cross on a grid point: three octagonal steps, a shaft and a
    gabled head with a cross over it."""
    n = "market_cross"
    parts = [cyl(f"{n}.s0", 1.0, 0, 0.22, STONE, 8), cyl(f"{n}.s1", 0.72, 0.22, 0.44, STONE, 8), cyl(f"{n}.s2", 0.46, 0.44, 0.66, ASHLAR, 8),
             cyl(n, 0.14, 0.66, 3.2, ASHLAR, 8),
             box(f"{n}.head", (-0.22, -0.22, 3.2), (0.22, 0.22, 3.6), ASHLAR),
             box(f"{n}.niche", (-0.1, -0.225, 3.28), (0.1, -0.215, 3.52), SOOT),
             box(f"{n}.niche2", (0.215, -0.1, 3.28), (0.225, 0.1, 3.52), SOOT)]
    parts.append(solid(f"{n}.roof", [Vector(p) for p in [(-0.26, -0.26, 3.6), (0.26, -0.26, 3.6), (0.26, 0.26, 3.6), (-0.26, 0.26, 3.6), (0, 0, 3.9)]],
                       [[3, 2, 1, 0], [0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]], STONE))
    parts.append(box(f"{n}.cross", (-0.035, -0.035, 3.85), (0.035, 0.035, 4.35), ASHLAR))
    parts.append(box(f"{n}.arm", (-0.15, -0.035, 4.13), (0.15, 0.035, 4.2), ASHLAR))
    return parts


def tree_round():
    """A town tree on a green: a trunk and a rounded crown."""
    n = "tree_round"
    parts = [cyl(f"{n}.trunk", 0.12, 0, 1.6, flat("Bark", (0.18, 0.1, 0.05)), 6)]
    rows = [(0.35, 1.3), (0.95, 1.8), (1.05, 2.6), (0.8, 3.4), (0.3, 3.9)]
    verts, faces = [], []
    sides = 8
    for r, z in rows:
        verts += [Vector((r * math.cos(2 * math.pi * k / sides), r * math.sin(2 * math.pi * k / sides), z)) for k in range(sides)]
    faces.append(list(range(sides - 1, -1, -1)))
    for i in range(len(rows) - 1):
        for k in range(sides):
            faces.append([i * sides + k, i * sides + (k + 1) % sides, (i + 1) * sides + (k + 1) % sides, (i + 1) * sides + k])
    faces.append(list(range((len(rows) - 1) * sides, len(rows) * sides)))
    parts.append(solid(n, verts, faces, LEAF))
    return parts


def winch():
    """The windlass that draws a portcullis: a drum on two trestles, its
    spokes and chain."""
    n = "winch"
    parts = [box(f"{n}.t0", (-0.45, -0.3, 0), (-0.35, 0.3, 0.9), WOOD), box(f"{n}.t1", (0.35, -0.3, 0), (0.45, 0.3, 0.9), WOOD),
             cyl(n, 0.22, -0.45, 0.45, WOOD, 10, (0, 0.8), "x"),
             cyl(f"{n}.chain", 0.23, -0.15, 0.15, IRON, 10, (0, 0.8), "x")]
    for k in range(4):
        ang = k * math.pi / 2
        parts.append(box(f"{n}.spoke{k}", (0.46, -0.03 + 0.4 * math.cos(ang) * 0, 0.8 - 0.03), (0.5, 0.03, 0.8 + 0.03), WOOD))
    parts.append(box(f"{n}.handle", (0.46, -0.03, 0.4), (0.5, 0.03, 1.2), WOOD))
    parts.append(box(f"{n}.handle2", (0.46, -0.4, 0.77), (0.5, 0.4, 0.83), WOOD))
    return parts


# Streets: setts in courses, a kerb on an edge, a gutter down a tile's middle.
def street(gutter=None):
    n = "street" if gutter is None else f"street_gutter_{gutter}"
    parts = [box(n, (-0.5, -0.5, 0), (0.5, 0.5, 0.02), SOIL)]
    for j in range(5):
        for i in range(4):
            off = 0.125 if j % 2 else 0.0
            x0 = -0.5 + i * 0.25 + off
            x1 = min(x0 + 0.23, 0.5)
            if x0 >= 0.49:
                continue
            y0 = -0.5 + j * 0.2
            lo, hi = (x0 + 0.01, y0 + 0.012, 0.0), (x1, y0 + 0.19, 0.045)
            if gutter == "y":
                lo, hi = (lo[1], lo[0], lo[2]), (hi[1], hi[0], hi[2])
            parts.append(box(f"{n}.{i}{j}", lo, hi, SETT))
    if gutter:
        parts.append(cbox(f"{n}.channel", gutter, -0.5, 0.5, -0.1, 0.1, 0.0, 0.05, SOOT) if gutter == "x" else cbox(f"{n}.channel", "y", -0.5, 0.5, -0.1, 0.1, 0.0, 0.05, SOOT))
        parts.append(cbox(f"{n}.water", gutter, -0.5, 0.5, -0.05, 0.05, 0.0, 0.052, WATER))
    return parts


def kerb(axis):
    n = f"kerb_{axis}"
    parts = []
    for k in range(2):
        parts.append(cbox(f"{n}.{k}", axis, -0.5 + k * 0.5 + 0.01, -0.01 + k * 0.5, -0.12, 0.12, 0, 0.12, ASHLAR))
    return parts


def pave():
    """Flagstones, for a square, a forecourt, a pavement."""
    parts = [box("pave", (-0.5, -0.5, 0), (0.5, 0.5, 0.02), SOOT)]
    cuts = [((-0.5, -0.1), (-0.5, 0.0)), ((-0.1, 0.5), (-0.5, 0.0)), ((-0.5, 0.2), (0.0, 0.5)), ((0.2, 0.5), (0.0, 0.5))]
    for k, ((x0, x1), (y0, y1)) in enumerate(cuts):
        parts.append(box(f"pave.{k}", (x0 + 0.015, y0 + 0.015, 0), (x1 - 0.015, y1 - 0.015, 0.05), ASHLAR))
    return parts


# The river: banks of dressed stone standing on the water, and a bridge of
# arches over it.
def bank(axis):
    n = f"bank_{axis}"
    return [cbox(n, axis, -0.5, 0.5, -0.2, 0.2, 0, RIVER, STONE),
            cbox(f"{n}.cope", axis, -0.5, 0.5, -0.24, 0.24, RIVER, RIVER + 0.1, ASHLAR),
            cbox(f"{n}.weed", axis, -0.5, 0.5, -0.22, 0.22, 0, 0.18, LEAF)]


def bank_corner():
    return [box("bank_corner", (-0.24, -0.24, 0), (0.24, 0.24, RIVER + 0.12), ASHLAR)]


def bridge_deck():
    parts = [box("bridge_deck", (-0.5, -0.5, -0.12), (0.5, 0.5, 0.0), STONE)]
    for j in range(5):
        parts.append(box(f"bridge_deck.{j}", (-0.48, -0.5 + j * 0.2 + 0.01, 0.0), (0.48, -0.5 + (j + 1) * 0.2 - 0.01, 0.03), SETT))
    return parts


def bridge_rail(axis):
    n = f"bridge_rail_{axis}"
    return [cbox(n, axis, -0.5, 0.5, -0.15, 0.15, 0, RAIL, STONE),
            cbox(f"{n}.cope", axis, -0.5, 0.5, -0.19, 0.19, RAIL, RAIL + 0.08, ASHLAR)]


BR_SPRING = 0.15
BR_CROWN = RIVER - 0.3


def bridge_arch(axis, pos):
    """One tile of a bridge's face over three bays of water, standing on the
    water with the deck's edge on top: `l`, `m`, `r` along the span."""
    n = f"bridge_arch_{pos}_{axis}"
    offset = {"l": -1.0, "m": 0.0, "r": 1.0}[pos]
    a0, a1 = offset - 0.5, offset + 0.5
    parts = []
    t = 0.2
    span = 1.25
    if pos == "l":
        parts.append(cbox(f"{n}.pier", axis, -0.5, -0.5 + (1.5 - span), -t - 0.1, t + 0.1, 0, RIVER, STONE))
        a0 = -span
    if pos == "r":
        parts.append(cbox(f"{n}.pier", axis, 0.5 - (1.5 - span), 0.5, -t - 0.1, t + 0.1, 0, RIVER, STONE))
        a1 = span
    parts += arch_slice(n, axis, a0, a1, offset, STONE, t, BR_SPRING, BR_CROWN, span, RIVER, ring=True)
    parts.append(cbox(f"{n}.string", axis, -0.5, 0.5, -t - 0.04, t + 0.04, RIVER - 0.1, RIVER, ASHLAR))
    return parts


def water():
    """A tile of open water, flat: the game moves it, so it is only its colour."""
    return [box("water", (-0.5, -0.5, -0.02), (0.5, 0.5, 0.0), WATER)]


def grass():
    """Kept grass, mown in stripes: a close's lawn rather than the wild."""
    parts = [box("grass", (-0.5, -0.5, -0.02), (0.5, 0.5, 0.0), LEAF)]
    for k in range(2):
        x0 = -0.5 + k * 0.5
        parts.append(box(f"grass.{k}", (x0 + 0.02, -0.5, 0.0), (x0 + 0.25, 0.5, 0.01), GRASS))
    return parts


def party():
    """Where two terraced roofs meet on a party wall: the wall carried up
    through them as a coped upstand, over both eaves."""
    n = "party_y"
    return [cbox(n, "y", -0.5, 0.5, -0.2, 0.2, -0.3, 0.55, STONE),
            cbox(f"{n}.cope", "y", -0.5, 0.5, -0.25, 0.25, 0.55, 0.65, ASHLAR)]


CITY = {}
for ax in ("x", "y"):
    for kind in ("base", "wall", "slit", "stub"):
        CITY[f"cw_{kind}_{ax}"] = lambda ax=ax, kind=kind: cw_block(ax, kind)
    CITY[f"crenel_{ax}"] = lambda ax=ax: crenel(ax)
    CITY[f"parapet_{ax}"] = lambda ax=ax: parapet(ax)
    for pos in ("l", "m", "r"):
        CITY[f"gate_{pos}_{ax}"] = lambda ax=ax, pos=pos: gate(ax, pos)
        if pos != "m":
            CITY[f"gate_stub_{pos}_{ax}"] = lambda ax=ax, pos=pos: gate_stub(ax, pos)
        CITY[f"bridge_arch_{pos}_{ax}"] = lambda ax=ax, pos=pos: bridge_arch(ax, pos)
    for bays in GREAT_SPANS:
        for rise in GREAT_RISES:
            for k in range(bays):
                CITY[f"garch{bays}h{rise}_{k}_{ax}"] = lambda ax=ax, bays=bays, rise=rise, k=k: great_arch(ax, bays, rise, k)
    CITY[f"portcullis_{ax}"] = lambda ax=ax: portcullis(ax)
    CITY[f"pgrid_{ax}"] = lambda ax=ax: portcullis_grid(ax)
    # Hung on a north or west wall it is named for it, and is the same iron.
    CITY[f"portcullis_{'n' if ax == 'x' else 'w'}"] = lambda ax=ax: portcullis(ax)
    CITY[f"st_slit_{ax}"] = lambda ax=ax: st_slit(ax)
    CITY[f"rose_{ax}"] = lambda ax=ax: rose(ax)
    CITY[f"banner_{ax}"] = lambda ax=ax: banner(ax)
    CITY[f"street_gutter_{ax}"] = lambda ax=ax: street(ax)
    CITY[f"kerb_{ax}"] = lambda ax=ax: kerb(ax)
    CITY[f"bridge_rail_{ax}"] = lambda ax=ax: bridge_rail(ax)
    CITY[f"bank_{ax}"] = lambda ax=ax: bank(ax)
    for trade in ("guild", "arms"):
        CITY[f"sign_{trade}_{ax}"] = lambda trade=trade, ax=ax: sign(trade, ax)
for q, d in enumerate(("s", "e", "n", "w")):
    CITY[f"buttress_{d}"] = lambda q=q: rot("", buttress(), q)
CITY.update({
    "tanning_rack": tanning_rack,
    "crenel_corner": crenel_corner,
    "roof_flag": roof_flag,
    "spire": spire,
    "pinnacle": pinnacle,
    "flag_pole": flag_pole,
    "flag_staff": flag_staff,
    "lamp_post": lamp_post,
    "lamp_post_unlit": lambda: lamp_post(False),
    "fountain": fountain,
    "market_cross": market_cross,
    "tree_round": tree_round,
    "winch": winch,
    "street": street,
    "pave": pave,
    "bank_corner": bank_corner,
    "bridge_deck": bridge_deck,
    "party_y": party,
    "water": water,
    "grass": grass,
    "fire_stub": fire_stub,
})
CITY_FLAT = ["roof_flag", "street", "street_gutter_x", "street_gutter_y", "kerb_x", "kerb_y", "pave", "bridge_deck", "water", "grass"]
