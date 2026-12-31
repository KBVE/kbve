"""A plan raised into placements, as house.rs's `Raised::of` and `roof` do
it, widened for the city: rooms through several storeys, an open roof walk
behind crenels, arches by threes, arrow slits, roofs in sections (gable,
lean-to, spire), and outside pieces at a height. Layers: `body` always, `hood`
lifted in a cutaway of its storey, `stub` only while the hood is off, `roof`
lifted in any cutaway.

Then the stand-ins: a worn body's box everywhere one must fit, and controls
where one must not, each asked what it touches."""

import math

import bpy
from mathutils.bvhtree import BVHTree

from . import rules as PL
from .geom import box
from .grid import BODY_WORN, DOOR_HIGH, S, STAIR_RISE, STOREY
from .materials import PLAYER
from .pieces import PIECES
from .pieces.city import ARCH_CROWN
from .pieces.house import STEPS
from .scene import extent

OUT = PL.OUT
LETTER = {"North": "n", "East": "e", "South": "s", "West": "w"}
AXIS = {"North": "x", "South": "x", "East": "y", "West": "y"}
FRONT = {"South", "East"}
SOLID_GAPS = {"Window": "window", "Shop": "shop"}


def edge_of(t, side):
    x, y = t
    return {"South": ((x, y), True), "North": ((x, y + 1), True), "West": ((x, y), False), "East": ((x + 1, y), False)}[side]


def edge_mid(e):
    (x, y), ax = e
    return (x + 0.5, y) if ax else (x, y + 0.5)


def edge_ends(e):
    (x, y), ax = e
    return [(x, y), (x + 1, y)] if ax else [(x, y), (x, y + 1)]


def run_pos(p, s, t, side, kind):
    """Where tile `t`'s gap stands in its run of `kind` along `side`."""
    along = (1, 0) if AXIS[side] == "x" else (0, 1)
    k = 0
    while p.opening(s, (t[0] - along[0] * (k + 1), t[1] - along[1] * (k + 1)), side) == kind:
        k += 1
    return k


def run_len(p, s, t, side, kind):
    """How many gaps of `kind` tile `t`'s run along `side` has."""
    along = (1, 0) if AXIS[side] == "x" else (0, 1)
    n = run_pos(p, s, t, side, kind) + 1
    while p.opening(s, (t[0] + along[0] * (n - run_pos(p, s, t, side, kind)), t[1] + along[1] * (n - run_pos(p, s, t, side, kind))), side) == kind:
        n += 1
    return n


def great_rise(p, s, t, side):
    """Storeys a great arch rises through: the lower of the rooms either side."""
    heights = [PL.height(p.rooms[i]) for i in (p.room_of(s, t), p.room_of(s, PL.add(t, OUT[side]))) if i is not None]
    return min(heights) if heights else 1


def over_great(p, s, t, side):
    return any(p.opening(low, t, side) == "GreatArch" and low + great_rise(p, low, t, side) > s for low in range(s))


def great(p, s, t, side, ax):
    return f"garch{run_len(p, s, t, side, 'GreatArch')}h{great_rise(p, s, t, side)}_{run_pos(p, s, t, side, 'GreatArch')}_{ax}"


def gable_section(put, x0, y0, w, d, top, roof, m, ridge, n):
    if ridge == "x":
        for j in range(d):
            rise = min(j, d - 1 - j)
            z = top + rise
            mid = d % 2 == 1 and j == d // 2
            for i in range(w):
                if mid:
                    put(f"{roof}_ridge_s", x0 + i + 0.5, y0 + j + 0.5, z, n, "roof")
                    put(f"{roof}_ridge_n", x0 + i + 0.5, y0 + j + 0.5, z, n, "roof")
                else:
                    face = "s" if j < d // 2 else "n"
                    kind = "eave" if j in (0, d - 1) else "roof"
                    put(f"{roof}_{kind}_{face}", x0 + i + 0.5, y0 + j + 0.5, z, n, "roof")
                if d % 2 == 0 and j == d // 2:
                    put(f"{roof}_cap_x", x0 + i + 0.5, y0 + j + 0.5, z + 1, n, "roof")
            shape = "peak" if mid else ("rn" if j < d // 2 else "rs")
            for x in (x0, x0 + w):
                for k in range(rise):
                    put(f"{m}_gable_y_fill", x, y0 + j + 0.5, top + k, n, "roof")
                put(f"{m}_gable_y_{shape}", x, y0 + j + 0.5, z, n, "roof")
        return top + (d / 2 if d % 2 == 0 else d // 2 + 0.5)
    for i in range(w):
        rise = min(i, w - 1 - i)
        z = top + rise
        mid = w % 2 == 1 and i == w // 2
        for j in range(d):
            if mid:
                put(f"{roof}_ridge_w", x0 + i + 0.5, y0 + j + 0.5, z, n, "roof")
                put(f"{roof}_ridge_e", x0 + i + 0.5, y0 + j + 0.5, z, n, "roof")
            else:
                face = "w" if i < w // 2 else "e"
                kind = "eave" if i in (0, w - 1) else "roof"
                put(f"{roof}_{kind}_{face}", x0 + i + 0.5, y0 + j + 0.5, z, n, "roof")
            if w % 2 == 0 and i == w // 2:
                put(f"{roof}_cap_y", x0 + i + 0.5, y0 + j + 0.5, z + 1, n, "roof")
        shape = "peak" if mid else ("re" if i < w // 2 else "rw")
        for y in (y0, y0 + d):
            for k in range(rise):
                put(f"{m}_gable_x_fill", x0 + i + 0.5, y, top + k, n, "roof")
            put(f"{m}_gable_x_{shape}", x0 + i + 0.5, y, z, n, "roof")
    return top + (w / 2 if w % 2 == 0 else w // 2 + 0.5)


def lean_section(put, x0, y0, w, d, top, roof, m, face, n):
    """A lean-to: its eave on `face`'s side, rising a unit a tile away from
    it to the wall it leans on; a half gable at each end."""
    f = LETTER[face]
    if face in ("South", "North"):
        for j in range(d):
            rise = j if face == "South" else d - 1 - j
            for i in range(w):
                kind = "eave" if rise == 0 else "roof"
                put(f"{roof}_{kind}_{f}", x0 + i + 0.5, y0 + j + 0.5, top + rise, n, "roof")
            shape = "rn" if face == "South" else "rs"
            for x in (x0, x0 + w):
                for k in range(rise):
                    put(f"{m}_gable_y_fill", x, y0 + j + 0.5, top + k, n, "roof")
                put(f"{m}_gable_y_{shape}", x, y0 + j + 0.5, top + rise, n, "roof")
    else:
        for i in range(w):
            rise = i if face == "West" else w - 1 - i
            for j in range(d):
                kind = "eave" if rise == 0 else "roof"
                put(f"{roof}_{kind}_{f}", x0 + i + 0.5, y0 + j + 0.5, top + rise, n, "roof")
            shape = "re" if face == "West" else "rw"
            for y in (y0, y0 + d):
                for k in range(rise):
                    put(f"{m}_gable_x_fill", x0 + i + 0.5, y, top + k, n, "roof")
                put(f"{m}_gable_x_{shape}", x0 + i + 0.5, y, top + rise, n, "roof")


def raise_plan(plan):
    p = PL.P(plan)
    out = []

    def put(piece, x, y, z, storey, layer="body"):
        out.append([piece, round(x, 4), round(y, 4), round(z, 4), storey, layer])

    n = p.storeys
    walk_top = any(r["purpose"] == "Walk" for r in p.rooms)
    for s in range(n):
        up = s * STOREY
        m = plan["walls"][min(s, len(plan["walls"]) - 1)]
        present = [(x, y) for r in p.rooms if r["storey"] <= s < r["storey"] + PL.height(r)
                   for y in range(r["y"], r["y"] + r["d"]) for x in range(r["x"], r["x"] + r["w"])]
        for t in present:
            if not p.floored(s, t):
                continue
            purpose = p.purpose(s, t)
            if purpose == "Walk":
                put("roof_flag", t[0] + 0.5, t[1] + 0.5, up, s)
            elif s == 0:
                put("floor_flag" if purpose in ("Work", "Nave", "Passage") else "floor_in", t[0] + 0.5, t[1] + 0.5, up, s)
            else:
                put("floor_up", t[0] + 0.5, t[1] + 0.5, up, s)
        outer = {}
        for t in present:
            walk = p.purpose(s, t) == "Walk"
            for side in PL.SIDES:
                beyond = PL.add(t, OUT[side])
                e = edge_of(t, side)
                ax = AXIS[side]
                mx, my = edge_mid(e)
                g = p.opening(s, t, side)
                if p.in_room(s, beyond):
                    if side in ("North", "East") and p.parted(s, t, side) and not over_great(p, s, t, side):
                        if g in ("Door", "Double"):
                            put(f"pt_door_{ax}", mx, my, up, s, "hood")
                        elif g == "Arch":
                            k = run_pos(p, s, t, side, "Arch") % 3
                            put(f"gate_{'lmr'[k]}_{ax}", mx, my, up, s, "hood")
                        elif g == "GreatArch":
                            put(great(p, s, t, side, ax), mx, my, up, s, "hood")
                        elif g == "Open":
                            put(f"open_{ax}", mx, my, up, s, "hood")
                        else:
                            put(f"pt_wall_{ax}", mx, my, up, s, "hood")
                            put(f"pt_stub_{ax}", mx, my, up, s, "stub")
                    continue
                front = side in FRONT
                if over_great(p, s, t, side):
                    outer[e] = (side, None)
                    continue
                if walk:
                    if g not in PL.THROUGH:
                        put(f"crenel_{ax}", mx, my, up, s)
                    outer[e] = (side, g or "Crenel")
                    continue
                if g in ("Door", "Double"):
                    if g == "Double":
                        k = run_pos(p, s, t, side, "Double") % 2
                        piece = f"{m}_d{'left' if k == 0 else 'right'}_{ax}"
                    else:
                        piece = f"{m}_door_{ax}"
                elif g in SOLID_GAPS:
                    piece = f"{m}_{SOLID_GAPS[g]}_{ax}"
                elif g == "Lancet":
                    piece = f"st_lancet_{ax}"
                elif g == "Slit":
                    piece = f"st_slit_{ax}"
                elif g == "Open":
                    piece = f"open_{ax}"
                elif g == "Arch":
                    k = run_pos(p, s, t, side, "Arch") % 3
                    piece = f"gate_{'lmr'[k]}_{ax}"
                elif g == "GreatArch":
                    piece = great(p, s, t, side, ax)
                else:
                    piece = f"{m}_wall_{ax}"
                put(piece, mx, my, up, s, "hood" if front else "body")
                if front and g not in PL.THROUGH:
                    put(f"{m}_stub_{ax}", mx, my, up, s, "stub")
                outer[e] = (side, g)
        points = sorted({pt for e in outer for pt in edge_ends(e)}, key=lambda q: (q[1], q[0]))
        cornered = set()
        for pt in points:
            xr = outer.get((pt, True)) or outer.get(((pt[0] - 1, pt[1]), True))
            yr = outer.get((pt, False)) or outer.get(((pt[0], pt[1] - 1), False))
            if not (xr and yr):
                continue
            cornered.add(pt)
            front = xr[0] in FRONT or yr[0] in FRONT
            if xr[1] == "Crenel" or yr[1] == "Crenel":
                put("crenel_corner", pt[0], pt[1], up, s)
            elif xr[1] == "Open" or yr[1] == "Open":
                put("open_post", pt[0], pt[1], up, s, "hood" if front else "body")
            elif front:
                put(f"{m}_corner", pt[0], pt[1], up, s, "hood")
                put(f"{m}_corner_stub", pt[0], pt[1], up, s, "stub")
            else:
                put(f"{m}_corner", pt[0], pt[1], up, s)
        ends = {}
        for e, (side, g) in outer.items():
            if g == "Open":
                for pt in edge_ends(e):
                    ends.setdefault(pt, []).append(side)
        for pt, sides in sorted(ends.items()):
            if pt in cornered:
                continue
            if len(sides) == 1 or (pt[0] + pt[1]) % 3 == 0:
                put("open_post", pt[0], pt[1], up, s, "hood" if sides[0] in FRONT else "body")
        if s > 0:
            for t in present:
                if not p.floored(s, t):
                    continue
                for side in PL.SIDES:
                    beyond = PL.add(t, OUT[side])
                    if not p.in_room(s, beyond) or p.floored(s, beyond) or p.parted(s, t, side):
                        continue
                    if any({t, beyond} == {top, PL.add(top, OUT[st["climbs"]])}
                           for st in p.stairs if st["from"] + 1 == s for top in p.tops(st)):
                        continue
                    mx, my = edge_mid(edge_of(t, side))
                    if p.purpose(s, t) != "Walk":
                        put(f"floor_beam_{AXIS[side]}", mx, my, up, s)
                    put(f"gal_rail_{AXIS[side]}", mx, my, up, s)
        for st in [st for st in p.stairs if st["from"] == s]:
            for k, row in enumerate(p.stair_rows(st)):
                for j, t in enumerate(row):
                    put(stair_piece(st, j), t[0] + 0.5, t[1] + 0.5, up + k * STAIR_RISE, s)
            for h in p.landings(st):
                if p.floored(s + 1, h):
                    floor = "roof_flag" if p.purpose(s + 1, h) == "Walk" else "floor_up"
                    put(floor, h[0] + 0.5, h[1] + 0.5, up + STOREY, s, "stub")
        for f in [f for f in p.furnish if f["storey"] == s]:
            put(f["piece"], f["x"] + 0.5, f["y"] + 0.5, up, s)
            if f["piece"] in PL.FIRES:
                last = n - 1 if walk_top else n
                for above in range(s + 1, last):
                    put("chimney_stack", f["x"] + 0.5, f["y"] + 0.5, above * STOREY, above)
                put("chimney", f["x"] + 0.5, f["y"] + 0.5, last * STOREY, last, "roof")
    w, d = p.size()
    sections = plan.get("roofs")
    if sections is None:
        sections = [dict(x=0, y=0, w=w, d=d, top=n, shape="gable", material=plan["roof"], ridge=plan.get("ridge", "x"))]
    ridge = n * STOREY
    for r in sections:
        top = r["top"] * STOREY
        m = plan["walls"][min(r["top"] - 1, len(plan["walls"]) - 1)]
        if r["shape"] == "gable":
            ridge = max(ridge, gable_section(put, r["x"], r["y"], r["w"], r["d"], top, r["material"], m, r["ridge"], r["top"]))
        elif r["shape"] == "lean":
            lean_section(put, r["x"], r["y"], r["w"], r["d"], top, r["material"], m, r["face"], r["top"])
        elif r["shape"] == "spire":
            put("spire", r["x"] + r["w"] / 2, r["y"] + r["d"] / 2, top, r["top"], "roof")
    for o in plan.get("outside", ()):
        if o["piece"] == "bellcote":
            put("bellcote", o["x"], o["y"], ridge - 0.45, n, "roof")
        else:
            z = o.get("z", 0.0)
            storey = int(z // STOREY)
            put(o["piece"], o["x"], o["y"], z, storey, "roof" if z >= (n - (1 if walk_top else 0)) * STOREY else "hood" if storey == 0 else "body")
    return out


def stair_piece(st, j):
    """Column `j` of a flight, counted clockwise of the way it climbs: a
    stringer on each outer side, none between columns."""
    name, wide = f"stair_{LETTER[st['climbs']]}", st.get("wide", 1)
    if wide == 1:
        return name
    return name + ("_l" if j == 0 else "_r" if j == wide - 1 else "_m")


def view(placed, cut=None):
    keep = []
    for piece, x, y, z, s, layer in placed:
        if cut is None:
            if layer != "stub":
                keep.append([piece, x, y, z])
            continue
        if layer == "roof" or s > cut or (s == cut and layer == "hood") or (s < cut and layer == "stub"):
            continue
        keep.append([piece, x, y, z])
    return keep


def on_stair(z, along):
    return z + STAIR_RISE * math.ceil((along + 0.25) * STEPS - 1e-6) / STEPS


def standins(plan):
    """Where a worn body must fit: every doorway, the middle of every arch
    run, a free tile of every room and walk, the middle of every stair and
    its head; and controls that must not."""
    p = PL.P(plan)
    out, controls = [], []
    opened = False
    for o in plan["openings"]:
        if o["gap"] not in PL.THROUGH:
            continue
        if o["gap"] == "Open":
            if opened:
                continue
            opened = True
        if o["gap"] == "Arch" and run_pos(p, o["storey"], (o["x"], o["y"]), o["side"], "Arch") % 3 != 1:
            continue
        # A great arch's end bays hold its piers: the way through is between.
        if o["gap"] == "GreatArch" and run_pos(p, o["storey"], (o["x"], o["y"]), o["side"], "GreatArch") in (0, run_len(p, o["storey"], (o["x"], o["y"]), o["side"], "GreatArch") - 1):
            continue
        mx, my = edge_mid(edge_of((o["x"], o["y"]), o["side"]))
        what = f"{o['gap'].lower()} {o['side'].lower()} of ({o['x']},{o['y']}) storey {o['storey']}"
        out.append((what, mx, my, o["storey"] * STOREY, o["storey"]))
    for r in p.rooms:
        s = r["storey"]
        cx, cy = r["x"] + r["w"] / 2, r["y"] + r["d"] / 2
        tiles = sorted(((x, y) for y in range(r["y"], r["y"] + r["d"]) for x in range(r["x"], r["x"] + r["w"])),
                       key=lambda t: (abs(t[0] + 0.5 - cx) + abs(t[1] + 0.5 - cy), t))
        free = [t for t in tiles if p.free(s, t)]
        if free:
            t = free[0]
            out.append((f"{r['purpose'].lower()} at ({t[0]},{t[1]}) storey {s}", t[0] + 0.5, t[1] + 0.5, s * STOREY, s))
        if r["purpose"] == "Walk":
            # And by the parapet, where a body looks over it.
            edge = [t for t in free if t[1] == r["y"]]
            if edge:
                t = edge[len(edge) // 2]
                out.append((f"walk by the south parapet ({t[0]},{t[1]})", t[0] + 0.5, t[1] + 0.5, s * STOREY, s))
    for st in p.stairs:
        row, heads = p.stair_rows(st)[1], p.landings(st)
        for j in sorted({0, len(row) - 1}):
            t, head = row[j], heads[j]
            out.append((f"on the stair from {st['from']} column {j}", t[0] + 0.5, t[1] + 0.5, on_stair(st["from"] * STOREY + STAIR_RISE, 0.5), st["from"]))
            out.append((f"stair head {st['from'] + 1} column {j}", head[0] + 0.5, head[1] + 0.5, (st["from"] + 1) * STOREY, st["from"] + 1))
    w, d = p.size()
    wy = next(y for y in [d // 2, d // 2 - 1, 1] if p.in_room(0, (0, y)))
    controls.append(("in the west wall", 0.0, wy + 0.5, 0, 0, BODY_WORN))
    door = next((o for o in plan["openings"] if o["gap"] in ("Door", "Double") and o["storey"] == 0), None)
    if door:
        mx, my = edge_mid(edge_of((door["x"], door["y"]), door["side"]))
        controls.append(("through the lintel", mx, my, 0, 0, DOOR_HIGH + 0.05))
    arch = next((o for o in plan["openings"] if o["gap"] == "Arch" and o["storey"] == 0 and run_pos(p, 0, (o["x"], o["y"]), o["side"], "Arch") % 3 == 1), None)
    if arch:
        mx, my = edge_mid(edge_of((arch["x"], arch["y"]), arch["side"]))
        controls.append(("through the arch's crown", mx, my, 0, 0, ARCH_CROWN + 0.05))
    if p.storeys > 1:
        under = next((t for t in sorted(((x, y) for y in range(d) for x in range(w))) if p.free(0, t) and p.floored(1, t)), None)
        if under:
            controls.append(("taller than the ceiling", under[0] + 0.5, under[1] + 0.5, 0, 0, S["CEILING"] + 0.05))
    if any(r["purpose"] == "Walk" for r in p.rooms):
        r = next(r for r in p.rooms if r["purpose"] == "Walk")
        controls.append(("in the south crenels", r["x"] + 2.5, r["y"] + 0.0, r["storey"] * STOREY, r["storey"], BODY_WORN))
    return out, controls


STAND_CLEAR = 0.005


def standin(x, y, z, tall=BODY_WORN):
    return box("standin", (x - 0.25, y - 0.25, z + STAND_CLEAR), (x + 0.25, y + 0.25, z + tall), PLAYER)


def lay(placements):
    parts = []
    for name, x, y, z in placements:
        for obj in PIECES[name]():
            obj.location = (obj.location.x + x, obj.location.y + y, obj.location.z + z)
            obj["piece"] = f"{name}@({x},{y},{z})"
            parts.append(obj)
    return parts


def world_tree(o):
    m = o.matrix_world
    return BVHTree.FromPolygons([m @ v.co for v in o.data.vertices], [list(p.vertices) for p in o.data.polygons])


WALKED_ON = ("floor_in@", "floor_flag@", "cobble@", "garden@", "roof_flag@", "street@", "pave@", "bridge_deck@")


def touching(body, parts):
    bpy.context.view_layer.update()
    tree = world_tree(body)
    lo, hi = extent([body])
    hits = set()
    for o in parts:
        olo, ohi = extent([o])
        if any(ohi[i] <= lo[i] or olo[i] >= hi[i] for i in range(3)):
            continue
        inside = all(olo[i] <= lo[i] and hi[i] <= ohi[i] for i in range(3))
        if inside or tree.overlap(world_tree(o)):
            if not o["piece"].startswith(WALKED_ON):
                hits.add(o["piece"])
    return sorted(hits)
