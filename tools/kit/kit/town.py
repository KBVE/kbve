"""A settlement from the game's camera: the ground by kind, the river and
moat sunk between banks, the bridges, the curtain wall's runs, every lot's
plan turned and raised at its lot, party walls drawn once, and the props."""

import json
import os

import bpy

from . import rules as PL
from .building import raise_plan
from .grid import STOREY
from .materials import flat
from .pieces import PIECES
from .pieces.city import RIVER
from .scene import frame, scene

# A template per piece, its parts joined into one object; the city's
# placements are points a geometry-nodes modifier instances it on, so tens of
# thousands of pieces are one object a piece.
TEMPLATES = {}


def template(name):
    if name not in TEMPLATES:
        parts = PIECES[name]()
        if len(parts) > 1:
            for o in bpy.context.view_layer.objects:
                o.select_set(False)
            for o in parts:
                o.select_set(True)
            bpy.context.view_layer.objects.active = parts[0]
            bpy.ops.object.join()
        parts[0].hide_render = True
        parts[0].name = f"tpl.{name}"
        TEMPLATES[name] = parts[0]
    return TEMPLATES[name]


def instanced(name, points):
    """One object holding a vertex at each of `points`, the piece instanced
    on every one."""
    tpl = template(name)
    mesh = bpy.data.meshes.new(f"pts.{name}")
    mesh.from_pydata([tuple(p) for p in points], [], [])
    obj = bpy.data.objects.new(f"at.{name}", mesh)
    scene.collection.objects.link(obj)
    tree = bpy.data.node_groups.new(f"inst.{name}", "GeometryNodeTree")
    tree.interface.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
    tree.interface.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
    gin = tree.nodes.new("NodeGroupInput")
    gout = tree.nodes.new("NodeGroupOutput")
    pts = tree.nodes.new("GeometryNodeMeshToPoints")
    inst = tree.nodes.new("GeometryNodeInstanceOnPoints")
    info = tree.nodes.new("GeometryNodeObjectInfo")
    info.inputs["Object"].default_value = tpl
    real = tree.nodes.new("GeometryNodeRealizeInstances")
    tree.links.new(gin.outputs[0], pts.inputs["Mesh"])
    tree.links.new(pts.outputs["Points"], inst.inputs["Points"])
    tree.links.new(info.outputs["Geometry"], inst.inputs["Instance"])
    tree.links.new(inst.outputs["Instances"], real.inputs["Geometry"])
    tree.links.new(real.outputs["Geometry"], gout.inputs[0])
    mod = obj.modifiers.new("inst", "NODES")
    mod.node_group = tree
    for mat in tpl.data.materials:
        obj.data.materials.append(mat)
    return obj


def raise_city(site, plans, open_front, out):
    W_, D_ = site["width"], site["depth"]
    placed = []  # [piece, x, y, z, owner, storey, layer]

    def add_piece(piece, x, y, z, owner, storey=0, layer="body"):
        placed.append([piece, round(x, 4), round(y, 4), round(z, 4), owner, storey, layer])

    kinds = {}
    for g in site["grounds"]:
        for j in range(g["y"], g["y"] + g["d"]):
            for i in range(g["x"], g["x"] + g["w"]):
                kinds[(i, j)] = g["kind"]
    OUTER = {"south wall": "South", "north wall": "North", "west wall": "West", "east wall": "East"}
    walls = set()
    for r in site["runs"]:
        horiz = r["y0"] == r["y1"]
        outer = OUTER.get(r["name"], "South" if horiz else "East")
        a0, a1 = sorted((r["x0"], r["x1"]) if horiz else (r["y0"], r["y1"]))
        line = r["y0"] if horiz else r["x0"]
        ax = "x" if horiz else "y"
        sgn = -1 if outer in ("South", "West") else 1
        for k, a in enumerate(range(a0, a1)):
            mx, my = (a + 0.5, line) if horiz else (line, a + 0.5)
            owner = "wall:" + r["name"]
            walls |= ({(a, line - 1), (a, line)} if horiz else {(line - 1, a), (line, a)})
            if open_front and r.get("front"):
                add_piece(f"cw_stub_{ax}", mx, my, 0, owner, 0, "stub")
                continue
            add_piece(f"cw_base_{ax}", mx, my, 0, owner, 0)
            add_piece(f"cw_{'slit' if k % 3 == 1 else 'wall'}_{ax}", mx, my, STOREY, owner, 1)
            ox, oy = (mx, line + sgn) if horiz else (line + sgn, my)
            ix, iy = (mx, line - sgn) if horiz else (line - sgn, my)
            add_piece(f"crenel_{ax}", ox, oy, 2 * STOREY, owner, 2)
            add_piece(f"parapet_{ax}", ix, iy, 2 * STOREY, owner, 2)

    # Lots: each plan turned to its facing and raised where it stands.
    lot_tops = {}
    edges_taken = {}
    WALLISH = ("_wall_", "_window_", "_door_", "_stub_", "_shop_", "_dleft_", "_dright_", "_lancet_", "_slit_", "_corner")
    for l in site["lots"]:
        plan = PL.turn(plans[l["plan"]], l["facing"])
        p = PL.P(plan)
        lot_tops[l["id"]] = p.storeys
        for piece, x, y, z, s, layer in raise_plan(plan):
            wx, wy = l["x"] + x, l["y"] + y
            if any(k in piece for k in WALLISH) and not piece.startswith("pt_"):
                key = (round(wx, 3), round(wy, 3), round(z, 3), "corner" if "corner" in piece else "edge", "stub" in piece)
                if key in edges_taken:
                    continue
                edges_taken[key] = l["id"]
            add_piece(piece, wx, wy, z, l["id"], s, layer)

    # Party walls: where two terraced lots share an edge, the wall through their
    # eaves, at the lower one's wall top.
    by_tile = {}
    for l in site["lots"]:
        w, d = l["size"]
        for j in range(l["y"], l["y"] + d):
            for i in range(l["x"], l["x"] + w):
                by_tile[(i, j)] = l
    party_edges = 0
    for l in site["lots"]:
        if not l.get("terrace"):
            continue
        w, d = l["size"]
        for j in range(l["y"], l["y"] + d):
            other = by_tile.get((l["x"] + w, j))
            if other and other.get("terrace"):
                top = min(lot_tops[l["id"]], lot_tops[other["id"]]) * STOREY
                add_piece("party_y", l["x"] + w, j + 0.5, top, l["id"], lot_tops[l["id"]], "roof")
                party_edges += 1

    # Ground: water sunk between banks, streets of setts with a gutter down the
    # middle and a kerb where they meet a lane, squares flagged, gardens tilled.
    # A pier stands on the water, which runs on under it.
    piers = {t: next(g for g in site["grounds"] if g["kind"] == "pier" and g["x"] <= t[0] < g["x"] + g["w"] and g["y"] <= t[1] < g["y"] + g["d"])
             for t, k in kinds.items() if k == "pier"}
    water = {t for t, k in kinds.items() if k == "water"} | set(piers)
    bridge = {t: next(g for g in site["grounds"] if g["kind"] == "bridge" and g["x"] <= t[0] < g["x"] + g["w"] and g["y"] <= t[1] < g["y"] + g["d"])
              for t, k in kinds.items() if k == "bridge"}
    # A gutter down the middle tile of a street four or five wide.
    gutters = {}
    for g in site["grounds"]:
        if g["kind"] != "street":
            continue
        if g["w"] >= g["d"] and g["d"] >= 4:
            for i in range(g["x"], g["x"] + g["w"]):
                gutters[(i, g["y"] + g["d"] // 2)] = "x"
        elif g["d"] > g["w"] and g["w"] >= 4:
            for j in range(g["y"], g["y"] + g["d"]):
                gutters[(g["x"] + g["w"] // 2, j)] = "y"
    for (i, j), k in kinds.items():
        if k == "street":
            add_piece(f"street_gutter_{gutters[(i, j)]}" if (i, j) in gutters else "street", i + 0.5, j + 0.5, 0, "ground")
        elif k == "paving":
            add_piece("pave", i + 0.5, j + 0.5, 0, "ground")
        elif k == "quay":
            add_piece(f"quay_flags_{i % 4}{j % 4}", i + 0.5, j + 0.5, 0, "ground")
        elif k == "pier":
            ax = "x" if piers[(i, j)]["span"] in ("East", "West") else "y"
            add_piece(f"pier_deck_{ax}", i + 0.5, j + 0.5, 0, "ground")
        elif k == "garden":
            add_piece("garden", i + 0.5, j + 0.5, 0, "ground")
        elif k == "bridge":
            add_piece("bridge_deck", i + 0.5, j + 0.5, 0, "ground")
    # Kerbs where a street meets anything but street, square or bridge.
    lot_tiles = set(by_tile)
    for (i, j), k in kinds.items():
        if k != "street":
            continue
        for dx, dy, ax, ex, ey in ((1, 0, "y", i + 1, j + 0.5), (-1, 0, "y", i, j + 0.5), (0, 1, "x", i + 0.5, j + 1), (0, -1, "x", i + 0.5, j)):
            nb = (i + dx, j + dy)
            if kinds.get(nb) in ("street", "paving", "bridge") or nb in lot_tiles or nb in walls:
                continue
            add_piece(f"kerb_{ax}", ex, ey, 0, "ground")
    # Banks on every edge between water and land, but a bridge's.
    for (i, j) in water:
        for dx, dy, ax, ex, ey in ((1, 0, "y", i + 1, j + 0.5), (-1, 0, "y", i, j + 0.5), (0, 1, "x", i + 0.5, j + 1), (0, -1, "x", i + 0.5, j)):
            nb = (i + dx, j + dy)
            if nb in water or nb in bridge or not (0 <= nb[0] < W_ and 0 <= nb[1] < D_):
                continue
            faced = kinds.get(nb) == "quay" or (i, j) in piers
            # A quay's face only where the camera sees it: the land north or west of the water.
            if not faced:
                add_piece(f"bank_{ax}", ex, ey, -RIVER, "ground")
            elif dy == 1 or dx == -1:
                add_piece(f"quay_face_{ax}", ex, ey, -RIVER, "ground")
            if kinds.get(nb) == "quay" and (i, j) not in piers:
                add_piece(f"quay_cope_{ax}", ex, ey, 0, "ground")
    for g in site["grounds"]:
        if g["kind"] != "bridge":
            continue
        if g["span"] in ("North", "South"):
            for j in range(g["y"], g["y"] + g["d"]):
                pos = "lmr"[(j - g["y"]) % 3]
                for x in (g["x"], g["x"] + g["w"]):
                    add_piece(f"bridge_arch_{pos}_y", x, j + 0.5, -RIVER, "ground")
                    add_piece("bridge_rail_y", x, j + 0.5, 0, "ground")
        else:
            for i in range(g["x"], g["x"] + g["w"]):
                pos = "lmr"[(i - g["x"]) % 3]
                for y in (g["y"], g["y"] + g["d"]):
                    add_piece(f"bridge_arch_{pos}_x", i + 0.5, y, -RIVER, "ground")
                    add_piece("bridge_rail_x", i + 0.5, y, 0, "ground")
    for pr in site["props"]:
        add_piece(pr["piece"], pr["x"], pr["y"], pr.get("z", 0), "prop")

    with open(os.path.join(out, "city_open_placements.json" if open_front else "city_placements.json"), "w") as fh:
        json.dump({"placed": placed, "party_edges": party_edges}, fh)
    print("placements", len(placed), "party edges", party_edges)

    # The ground mesh, by kind, the water a river's depth down.
    GROUND = {
        "grass": flat("G.grass", (0.18, 0.32, 0.08)), "lane": flat("G.lane", (0.36, 0.26, 0.14)),
        "water": flat("G.water", (0.05, 0.14, 0.28), 0.2), "earth": flat("G.earth", (0.3, 0.22, 0.12)),
    }
    order = list(GROUND)
    verts, faces, mats = [], [], []
    inside = lambda i, j: 10 < i < 104 and 15 < j < 107  # noqa: E731
    for j in range(D_):
        for i in range(W_):
            k = kinds.get((i, j))
            if k == "water":
                mat, z = "water", -RIVER
            elif k in ("grass", "garden"):
                mat, z = "grass", 0.0
            elif k == "lane" or (k is None and inside(i, j)):
                mat, z = "lane", 0.0
            elif k is None:
                mat, z = "grass", 0.0
            else:
                mat, z = "earth", -0.01
            b = len(verts)
            verts += [(i, j, z), (i + 1, j, z), (i + 1, j + 1, z), (i, j + 1, z)]
            faces.append([b, b + 1, b + 2, b + 3])
            mats.append(order.index(mat))
    mesh = bpy.data.meshes.new("ground")
    mesh.from_pydata(verts, [], faces)
    for name in order:
        mesh.materials.append(GROUND[name])
    for poly, mi in zip(mesh.polygons, mats):
        poly.material_index = mi
    ground_obj = bpy.data.objects.new("ground", mesh)
    scene.collection.objects.link(ground_obj)

    clear_keep = [ground_obj]
    for o in [o for o in scene.objects if o.type == "MESH" and o not in clear_keep]:
        bpy.data.objects.remove(o, do_unlink=True)
    groups = {}
    for piece, x, y, z, *_ in placed:
        groups.setdefault(piece, []).append((x, y, z))
    for piece, pts in groups.items():
        instanced(piece, pts)
    for t in TEMPLATES.values():
        t.hide_render = True
    for o in scene.objects:
        if o.type == "MESH" and not o.name.startswith("tpl."):
            o.hide_render = False
    name = "city_open" if open_front else "city"
    frame(os.path.join(out, f"{name}.png"), (0, 0, -RIVER), (W_, D_, 22.0), pad=4)
