"""Fit an outfit from the source store to a character and write it as pieces,
one .glb a slot, skinned to the character's skeleton, for the game to dress a
figure in piece by piece.

    blender -b -P outfit_to_glb.py -- <outfit dir> <body.fbx> <face.fbx> <out dir>

Writes `<out dir>/<slot>.glb` for every slot the outfit fills and
`<out dir>.json`, its manifest: each piece's file, the body's bones it covers
and how many levels of detail it has, and how each carried thing is held.

A piece is what of the outfit hangs on one part of the body: every loose part
of its meshes goes to the slot (head, torso, hands, legs, feet) whose bones
carry most of its weight, so a jacket is the torso's, its gloves the hands'
and its boots the feet'. A torso's part that stands off the back is the
`back` slot's, a pack the game takes off on its own. A thing carried (a rifle) is a slot of its own,
`weapon`. A piece is written at several levels of detail, `<slot>.lod<n>`,
each a share of the one before; the game draws one by distance.

What a piece covers is measured on this character's body: a body vertex is
covered when the piece lies over it, within a few centimetres out along its
normal. A bone is covered when most of the vertices it carries most of are,
and the game leaves out the body's triangles on covered bones: a figure in
only a helmet keeps its body, and one in a jacket does not show its arms
through the sleeves at a bend.

An outfit is modelled on a reference MetaHuman (`David_CombinedSkelMesh`: a
body's points, then a face's, in MetaHuman's own order). Every MetaHuman body
and face has those same points, so the outfit is carried across point for
point: each of its vertices is held to the nearest triangle of the reference,
by where on the triangle and how far off it in the triangle's own frame, and
set down the same way on that triangle of the character. Unreal does the like
when Creator resizes an outfit, and there it is done per character by hand.

`<body.fbx>` is any of a character's exported sequences, for its body mesh
and armature; the outfit's vertex groups are the same bones by name, so it is
hung on that armature as it is.

RENTEARTH_OUTFIT_KEEP     share of each mesh's triangles kept at its finest (default 0.3)
RENTEARTH_OUTFIT_LODS     each coarser level's share of the one before (default 0.33,0.3)
RENTEARTH_OUTFIT_TEXTURE  longest side of a map (default 2048)
"""
import json
import os
import sys

import bpy
import numpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

outfit_dir, body_fbx, face_fbx, out = sys.argv[sys.argv.index("--") + 1 :]
KEEP = float(os.environ.get("RENTEARTH_OUTFIT_KEEP", "0.3"))
COARSER = [float(r) for r in os.environ.get("RENTEARTH_OUTFIT_LODS", "0.33,0.3").split(",") if r]
MAX_TEXTURE = int(os.environ.get("RENTEARTH_OUTFIT_TEXTURE", "2048"))
listed = json.load(open(os.path.join(outfit_dir, "outfit.json")))

bpy.ops.wm.read_factory_settings(use_empty=True)


def imported(path):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.fbx(filepath=path)
    return [o for o in bpy.data.objects if o not in before]


def lod0(objects):
    meshes = [o for o in objects if o.type == "MESH"]
    return next((o for o in meshes if o.name.upper().endswith("_LOD0")), None) or max(
        meshes, key=lambda o: len(o.data.vertices)
    )


def at_rest(objects):
    for o in objects:
        if o.type == "ARMATURE":
            o.data.pose_position = "REST"
    bpy.context.view_layer.update()


def points(mesh):
    world = mesh.matrix_world
    return [world @ v.co for v in mesh.data.vertices]


# The character: its armature, and its body's and face's points in the
# reference's order.
body_objects = imported(body_fbx)
armature = next(o for o in body_objects if o.type == "ARMATURE")
bpy.context.scene.frame_set(0)
at_rest(body_objects)
body = lod0([o for o in body_objects if "BODY" in o.name.upper()])
face_objects = imported(face_fbx)
at_rest(face_objects)
face = lod0(face_objects)
theirs = points(body) + points(face)

reference_objects = imported(os.path.join(outfit_dir, listed["meshes"]["David_CombinedSkelMesh"]["fbx"]))
at_rest(reference_objects)
reference = lod0(reference_objects)
ours = points(reference)
if len(ours) != len(theirs):
    sys.exit(f"outfit_to_glb: the reference has {len(ours)} points and the character {len(theirs)}")
triangles = []
for polygon in reference.data.polygons:
    v = polygon.vertices
    triangles += [(v[0], v[i], v[i + 1]) for i in range(1, len(v) - 1)]
tree = BVHTree.FromPolygons(ours, triangles)


def frame(a, b, c):
    """A triangle's own axes: along its first edge, its normal, and across."""
    along = (b - a).normalized()
    normal = (b - a).cross(c - a).normalized()
    return along, normal, normal.cross(along)


def carried(at):
    """A place by the reference, where it is by the character."""
    near, _, index, _ = tree.find_nearest(at)
    if index is None:
        return at
    i, j, k = triangles[index]
    a, b, c = ours[i], ours[j], ours[k]
    # Where on the triangle, as shares of its corners.
    v0, v1, v2 = b - a, c - a, near - a
    d00, d01, d11, d20, d21 = v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1)
    span = d00 * d11 - d01 * d01
    if abs(span) < 1e-18:
        return at
    share_b = (d11 * d20 - d01 * d21) / span
    share_c = (d00 * d21 - d01 * d20) / span
    off = at - near
    along, normal, across = frame(a, b, c)
    held = (off.dot(along), off.dot(normal), off.dot(across))
    ta, tb, tc = theirs[i], theirs[j], theirs[k]
    t_along, t_normal, t_across = frame(ta, tb, tc)
    # A triangle the character has larger sets what lies off it further out
    # by as much, or a thick limb would push through a sleeve cut for a thin.
    grown = (((tb - ta).cross(tc - ta)).length / max(((b - a).cross(c - a)).length, 1e-12)) ** 0.5
    return (
        ta
        + (tb - ta) * share_b
        + (tc - ta) * share_c
        + (t_along * held[0] + t_normal * held[1] + t_across * held[2]) * grown
    )


# Metres off the body past which a piece is gear rather than cloth.
STANDS_OFF = float(os.environ.get("RENTEARTH_OUTFIT_STANDS_OFF", "0.025"))


def islands(data):
    """A mesh's pieces: its vertices' indices, grouped by what edges join."""
    parent = list(range(len(data.vertices)))

    def find(v):
        while parent[v] != v:
            parent[v] = parent[parent[v]]
            v = parent[v]
        return v

    for edge in data.edges:
        a, b = find(edge.vertices[0]), find(edge.vertices[1])
        if a != b:
            parent[a] = b
    groups = {}
    for v in range(len(parent)):
        groups.setdefault(find(v), []).append(v)
    return [numpy.array(g) for g in groups.values()]


# Metres apart within which loose parts nest: a helmet's cover sits 3 mm off its shell.
NESTED = 0.006


def nested(pieces, points):
    """`pieces` grouped where any of their points lie within NESTED of another's."""
    from mathutils.kdtree import KDTree

    owner = {int(v): p for p, piece in enumerate(pieces) for v in piece}
    if not owner:
        return []
    tree = KDTree(len(owner))
    for v in owner:
        tree.insert(points[v], v)
    tree.balance()
    parent = list(range(len(pieces)))

    def find(p):
        while parent[p] != p:
            parent[p] = parent[parent[p]]
            p = parent[p]
        return p

    for v, p in owner.items():
        for _, near, _ in tree.find_range(points[v], NESTED):
            a, b = find(p), find(owner[near])
            if a != b:
                parent[a] = b
    groups = {}
    for p, piece in enumerate(pieces):
        groups.setdefault(find(p), []).append(piece)
    return list(groups.values())


def moved(was, now, weight):
    """The turn, scale and shift that best takes one set of points to
    another, the heavier counted the more: where a piece touches the body
    says where it goes, and the rest of it goes along."""
    weight = weight / weight.sum()
    middle_was, middle_now = weight @ was, weight @ now
    a, b = was - middle_was, now - middle_now
    # Too few points to say which way it turned: it is only shifted.
    if len(was) < 4:
        return numpy.eye(3), 1.0, middle_now - middle_was
    u, sizes, vt = numpy.linalg.svd((b * weight[:, None]).T @ a)
    flip = numpy.diag([1.0, 1.0, numpy.sign(numpy.linalg.det(u @ vt))])
    turn = u @ flip @ vt
    spread = (weight * (a * a).sum(axis=1)).sum()
    scale = (sizes * numpy.diag(flip)).sum() / spread if spread > 1e-12 else 1.0
    return turn, scale, middle_now - scale * turn @ middle_was


images = {}


def image(name, normal=False, data=False):
    key = (name, normal)
    if key not in images:
        src = bpy.data.images.load(os.path.join(outfit_dir, "textures", name))
        w, h = src.size
        if max(w, h) > MAX_TEXTURE:
            scale = MAX_TEXTURE / max(w, h)
            w, h = max(1, int(w * scale)), max(1, int(h * scale))
            src.scale(w, h)
        pixels = numpy.empty(w * h * 4, dtype=numpy.float32)
        src.pixels.foreach_get(pixels)
        if normal:
            # Unreal's DirectX hand to glTF's.
            pixels[1::4] = 1.0 - pixels[1::4]
        img = bpy.data.images.new(os.path.splitext(name)[0], w, h, alpha=True, float_buffer=False)
        img.colorspace_settings.name = "Non-Color" if normal or data else "sRGB"
        img.pixels.foreach_set(pixels)
        img.file_format = "PNG"
        img.pack()
        bpy.data.images.remove(src)
        images[key] = img
    return images[key]


def material(slot, maps):
    """A slot's maps by what their names say they are: colour, normal, and
    occlusion, roughness and metal packed as Unreal packs them, which is
    glTF's own order."""
    files = [f for f in maps.values() if f]
    pick = lambda *words: next((f for f in files if all(w in f.lower() for w in words)), None)
    colour = next((f for f in files if "color" in f.lower() and "opacity" not in f.lower() and "plastic" not in f.lower()), None)
    normal, packed, opacity = pick("normal"), pick("ao") or pick("occlusion"), pick("opacity")
    m = bpy.data.materials.new(f"outfit_{slot}")
    m.use_nodes = True
    nodes, links = m.node_tree.nodes, m.node_tree.links
    shader = nodes["Principled BSDF"]
    if colour:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(colour)
        links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    if normal:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(normal, normal=True)
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(tex.outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    if packed:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(packed, data=True)
        split = nodes.new("ShaderNodeSeparateColor")
        links.new(tex.outputs["Color"], split.inputs["Color"])
        links.new(split.outputs["Green"], shader.inputs["Roughness"])
        links.new(split.outputs["Blue"], shader.inputs["Metallic"])
    if opacity:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(opacity, data=True)
        links.new(tex.outputs["Color"], shader.inputs["Alpha"])
        m.blend_method = "CLIP"
        m.alpha_threshold = 0.5
    return m


# bevy draws a skin of at most 256 joints, and an outfit's meshes share one.
JOINTS = int(os.environ.get("RENTEARTH_OUTFIT_JOINTS", "240"))


def fewer_joints(meshes):
    """The lightest-used bones' weights given to their parents until the
    meshes use few enough: twist and corrective bones a sleeve hardly hangs
    on, whose parents carry it nearly the same."""
    weight = {}
    for mesh in meshes:
        names = {g.index: g.name for g in mesh.vertex_groups}
        for vertex in mesh.data.vertices:
            for held in vertex.groups:
                weight[names[held.group]] = weight.get(names[held.group], 0.0) + held.weight
    folded = {}
    while len(weight) > JOINTS:
        bone = min((b for b in weight if armature.data.bones[b].parent), key=weight.get)
        parent = armature.data.bones[bone].parent.name
        weight[parent] = weight.get(parent, 0.0) + weight.pop(bone)
        folded[bone] = parent
    into = lambda bone: into(folded[bone]) if bone in folded else bone
    for mesh in meshes:
        for group in list(mesh.vertex_groups):
            if group.name not in folded:
                continue
            target = mesh.vertex_groups.get(into(group.name)) or mesh.vertex_groups.new(name=into(group.name))
            for vertex in mesh.data.vertices:
                for held in vertex.groups:
                    if held.group == group.index:
                        target.add([vertex.index], held.weight, "ADD")
            mesh.vertex_groups.remove(group)
    print("outfit_to_glb:", len(folded), "bones folded into their parents,", len(weight), "kept")


# Slots that are a thing carried rather than worn: a rifle slung on the back
# is modelled into the outfit's mesh and skinned with it, so it bent with the
# spine. Each is cut out as a mesh of its own, moved whole and hung on one
# bone, which the game can then take off the back and put in a hand.
ITEMS = [w for w in os.environ.get("RENTEARTH_OUTFIT_ITEMS", "Sniper").split(",") if w]


def cut_out(mesh, keep):
    """A copy of a mesh with only the faces whose slot `keep` passes."""
    import bmesh

    piece = mesh.copy()
    piece.data = mesh.data.copy()
    bpy.context.scene.collection.objects.link(piece)
    bm = bmesh.new()
    bm.from_mesh(piece.data)
    gone = [f for f in bm.faces if not keep(f.material_index)]
    bmesh.ops.delete(bm, geom=gone, context="FACES")
    bm.to_mesh(piece.data)
    bm.free()
    return piece


def on_one_bone(mesh):
    """Every vertex wholly on the bone the mesh hangs on most."""
    weight = {}
    for vertex in mesh.data.vertices:
        for held in vertex.groups:
            weight[held.group] = weight.get(held.group, 0.0) + held.weight
    if not weight:
        return None
    most = mesh.vertex_groups[max(weight, key=weight.get)].name
    for group in list(mesh.vertex_groups):
        mesh.vertex_groups.remove(group)
    mesh.vertex_groups.new(name=most).add(list(range(len(mesh.data.vertices))), 1.0, "REPLACE")
    return most


def holds(mesh):
    """Where a long weapon is held, in its own frame: metres from its middle
    along it toward the muzzle, and off its line toward its underside, for the
    hand on the grip and the hand that steadies it. The frame is the one the
    game works out from the same mesh, by its shape and not by how many
    points lie where, which an export's split vertices change: the underside
    is toward whatever between the ends stands furthest off the line, the
    grip, and the muzzle is the end further from it."""
    at = numpy.array([mesh.matrix_world @ v.co for v in mesh.data.vertices])
    off = at - at.mean(axis=0)
    _, axes = numpy.linalg.eigh(off.T @ off)
    along = axes[:, -1]
    reach = off @ along
    across = off - numpy.outer(reach, along)
    wide = numpy.linalg.norm(across, axis=1)
    tenth = 0.1 * (reach.max() - reach.min())
    inner = (reach > reach.min() + 1.5 * tenth) & (reach < reach.max() - 1.5 * tenth)
    furthest = numpy.argmax(numpy.where(inner, wide, 0.0))
    under = across[furthest] / wide[furthest]
    if reach.max() - reach[furthest] < reach[furthest] - reach.min():
        along, reach = -along, -reach
    below = across @ under
    # How far the underside stands off the line, every 2.5 cm along.
    step = 0.025
    marks = numpy.arange(reach.min(), reach.max(), step)
    depth = numpy.array([below[(reach >= m) & (reach < m + step)].max(initial=0.0) for m in marks])
    span = reach.max() - reach.min()
    # The grip is where it stands off most, the butt of the stock aside.
    inner = (marks > reach.min() + 0.15 * span) & (marks < reach.max() - 0.15 * span)
    grip = int(numpy.argmax(numpy.where(inner, depth, 0.0)))
    # The other hand takes the magazine well, the next thing ahead of the
    # grip to stand off the line, cupped from below: held out at the forend
    # of a rifle this long the arm was at its full stretch. A weapon with no
    # magazine there is held under the first slim run of its forend.
    ahead = [i for i in range(grip + 5, min(grip + int(0.4 / step), len(marks))) if depth[i] > 0.085]
    slim = depth < 0.07
    box = None
    if ahead:
        well = max(ahead, key=lambda i: depth[i])
        fore = [marks[well] + step / 2, depth[well]]
        # The magazine itself, as a box in the weapon's frame, for a hand to
        # close round and not through. Its faces are flat and its points few,
        # on its front and its back and none between, so it is not found mark
        # by mark: it is the points within a hand's width of its deepest
        # that hang well below the weapon's body, and its top is the body's
        # underside.
        body = float(numpy.median(depth[slim])) if slim.any() else 0.05
        aside = across @ numpy.cross(along, under)
        of_it = (numpy.abs(reach - fore[0]) < 0.08) & (below > 0.5 * (body + depth[well]))
        if of_it.sum() >= 8:
            span_of = lambda values: [round(float(values[of_it].min()), 3), round(float(values[of_it].max()), 3)]
            box = {
                "along": span_of(reach),
                "under": [round(body, 3), round(float(below[of_it].max()), 3)],
                "aside": span_of(aside),
            }
    else:
        run = next(
            (i for i in range(grip, len(marks) - 4) if marks[i] > marks[grip] + 0.3 and slim[i : i + 4].all()),
            min(grip + int(0.4 / step), len(marks) - 1),
        )
        fore = [marks[run] + 2 * step, depth[run : run + 4].mean()]
    return {
        "grip": [round(float(marks[grip] + step / 2), 3), round(float(depth[grip] * 0.5), 3)],
        "fore": [round(float(fore[0]), 3), round(float(fore[1]), 3)],
        "well": box,
        "butt": round(float(reach.min()), 3),
    }


held = {}


def fitted(mesh, name, entry, item):
    world, inverse = mesh.matrix_world.copy(), mesh.matrix_world.inverted()
    was = [world @ v.co for v in mesh.data.vertices]
    now = [carried(at) for at in was]
    off = numpy.array([(at - tree.find_nearest(at)[0]).length for at in was])
    stiff = 0
    # Gear that stands off the body is moved whole, or it crumples over the
    # triangles it follows. Gear on the head moves as one with every layer it
    # nests, so a helmet's cover keeps its gap over the shell.
    whole = []
    for group in [] if item else nested(islands(mesh.data), was):
        joined = numpy.concatenate(group)
        if numpy.median(off[joined]) >= STANDS_OFF and all(hung_on(mesh, i) == "head" for i in group):
            whole.append(joined)
            continue
        whole += [
            island
            for island in group
            if numpy.median(off[island]) >= STANDS_OFF or numpy.percentile(off[island], 90) >= 2 * STANDS_OFF
        ]
    for island in [numpy.arange(len(was))] if item else whole:
        stiff += 1
        turn, scale, shift = moved(
            numpy.array([was[i] for i in island]),
            numpy.array([now[i] for i in island]),
            numpy.exp(-off[island] / STANDS_OFF),
        )
        for i in island:
            now[i] = Vector(scale * turn @ numpy.array(was[i]) + shift)
    for vertex, at in zip(mesh.data.vertices, now):
        vertex.co = inverse @ at
    for modifier in list(mesh.modifiers):
        mesh.modifiers.remove(modifier)
    # FBX names a slot's material after the slot, with a counter when two
    # share one.
    for slot in mesh.material_slots:
        key = max((s for s in entry["slots"] if slot.material and slot.material.name.startswith(s)), key=len, default=None)
        if key:
            slot.material = material(f"{name}_{key}", entry["slots"][key]["maps"])
    print("outfit_to_glb: fitted", name, item or "", len(mesh.data.vertices), "points,", stiff, "pieces moved whole")
    return mesh


def region(bone):
    """The slot a bone's part of the body is: MetaHuman's names."""
    b = bone.lower()
    if b.startswith(("facial", "head", "neck")):
        return "head"
    if b.startswith(("foot", "ball", "ankle")) or "toe" in b:
        return "feet"
    if b.startswith(("hand", "thumb", "index", "middle", "ring", "pinky", "wrist")):
        return "hands"
    if b.startswith(("thigh", "calf", "knee", "pelvis")):
        return "legs"
    return "torso"


SLOTS = ("head", "torso", "back", "hands", "legs", "feet")
# A part of the torso's is on the back when most of it stands this far off
# the skin, behind it: the soldier's pack and its bottles, not its straps.
OFF_THE_BACK = 0.08
_skin = {}


def skin():
    """The body's vertices to find the nearest of, and the way it faces: from
    the ankles to the balls of the feet."""
    if not _skin:
        from mathutils.kdtree import KDTree

        tree = KDTree(len(body_at))
        for i, at in enumerate(body_at):
            tree.insert(at, i)
        tree.balance()
        def mean(start):
            pts = [a for a, b in zip(body_at, body_bones) if b and max(b, key=lambda w: w[1])[0].lower().startswith(start)]
            return sum(pts, Vector()) / max(len(pts), 1)
        ahead = mean("ball") - mean("foot")
        ahead.z = 0.0
        _skin.update(tree=tree, ahead=ahead.normalized())
    return _skin


def on_the_back(mesh, island):
    found = skin()
    sample = island[:: max(1, len(island) // 50)]
    off = behind = 0
    for i in sample:
        at = mesh.matrix_world @ mesh.data.vertices[int(i)].co
        near, _, far = found["tree"].find(at)
        off += far > OFF_THE_BACK
        behind += (at - near).dot(found["ahead"]) < 0.0
    return off > len(sample) / 2 and behind > 0.8 * len(sample)


def hung_on(mesh, island):
    """The part of the body a loose part's weight hangs on most."""
    names = {g.index: g.name for g in mesh.vertex_groups}
    weight = {}
    for i in island:
        for held_by in mesh.data.vertices[int(i)].groups:
            r = region(names[held_by.group])
            weight[r] = weight.get(r, 0.0) + held_by.weight
    return max(weight, key=weight.get) if weight else "torso"


def by_region(mesh):
    """A worn mesh's vertices by slot: each loose part whole to the slot its
    weight hangs on most, or the back's."""
    found = {}
    for island in islands(mesh.data):
        slot = hung_on(mesh, island)
        if slot == "torso" and on_the_back(mesh, island):
            slot = "back"
        found.setdefault(slot, []).append(island)
    return {slot: set(numpy.concatenate(parts).tolist()) for slot, parts in found.items()}


def cut_vertices(mesh, keep):
    """A copy of a mesh with only the vertices in `keep`."""
    import bmesh

    piece = mesh.copy()
    piece.data = mesh.data.copy()
    bpy.context.scene.collection.objects.link(piece)
    bm = bmesh.new()
    bm.from_mesh(piece.data)
    bm.verts.ensure_lookup_table()
    bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.index not in keep], context="VERTS")
    bm.to_mesh(piece.data)
    bm.free()
    return piece


# The character's body as the game draws it: where each vertex is, which way
# it faces, and the bone it hangs on most.
body_world = body.matrix_world
body_at = [body_world @ v.co for v in body.data.vertices]
body_facing = [(body_world.to_3x3() @ v.normal).normalized() for v in body.data.vertices]
body_names = {g.index: g.name for g in body.vertex_groups}
# Every bone a vertex hangs on, and how much: a bone is judged over all it
# moves, so one that carries no vertex most here (a lighter LOD's weights
# differ) is judged all the same.
body_bones = [[(body_names[g.group], g.weight) for g in v.groups if g.weight > 0.0] for v in body.data.vertices]
# Metres out from the skin within which cloth covers it, and in, for cloth
# the fit has pressed a little under; a bone is covered at this share.
OVER = float(os.environ.get("RENTEARTH_OUTFIT_OVER", "0.06"))
UNDER = 0.01
COVERED = float(os.environ.get("RENTEARTH_OUTFIT_COVERED", "0.7"))


def covers(meshes):
    """The body's bones the meshes cover."""
    at, tris = [], []
    for mesh in meshes:
        base = len(at)
        at += [mesh.matrix_world @ v.co for v in mesh.data.vertices]
        for polygon in mesh.data.polygons:
            v = polygon.vertices
            tris += [(base + v[0], base + v[i], base + v[i + 1]) for i in range(1, len(v) - 1)]
    if not tris:
        return []
    tree = BVHTree.FromPolygons(at, tris)
    under, of = {}, {}
    for where, facing, bones in zip(body_at, body_facing, body_bones):
        if not bones:
            continue
        hit = tree.ray_cast(where + facing * 0.001, facing, OVER)[0] is not None
        hit = hit or tree.find_nearest(where, UNDER)[0] is not None
        for bone, weight in bones:
            of[bone] = of.get(bone, 0.0) + weight
            if hit:
                under[bone] = under.get(bone, 0.0) + weight
    near = {b: round(under.get(b, 0) / n, 2) for b, n in of.items() if n > 1.0 and 0.2 <= under.get(b, 0) / n < COVERED}
    if near:
        print("outfit_to_glb: short of covered:", near)
    return sorted(b for b, n in of.items() if under.get(b, 0) >= COVERED * n)


def thinned(mesh, ratio, name):
    """A copy of a mesh with `ratio` of its triangles, hung on the armature."""
    copy = mesh.copy()
    copy.data = mesh.data.copy()
    bpy.context.scene.collection.objects.link(copy)
    thin = copy.modifiers.new("thin", "DECIMATE")
    thin.ratio = ratio
    bpy.context.view_layer.objects.active = copy
    bpy.ops.object.modifier_apply(modifier=thin.name)
    # The export carries vertex colours nothing draws with, a second set of
    # which bevy warns of on every load.
    while copy.data.color_attributes:
        copy.data.color_attributes.remove(copy.data.color_attributes[0])
    world = copy.matrix_world.copy()
    copy.parent = armature
    copy.matrix_world = world
    copy.modifiers.new("Armature", "ARMATURE").object = armature
    copy.name = copy.data.name = name
    return copy


def export(objects, path):
    bpy.ops.object.select_all(action="DESELECT")
    for o in objects + [armature]:
        o.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=path,
        export_format="GLB",
        use_selection=True,
        export_animations=False,
        export_skins=True,
        export_all_influences=False,
        export_morph=False,
        export_yup=True,
        # bevy draws a normal map only on a mesh that brings its tangents.
        export_tangents=True,
        export_image_format="JPEG",
        export_jpeg_quality=85,
    )


worn_by_slot, things = {}, []
for name, entry in listed["meshes"].items():
    if name == "David_CombinedSkelMesh" or not entry["fbx"]:
        continue
    objects = imported(os.path.join(outfit_dir, entry["fbx"]))
    at_rest(objects)
    mesh = lod0(objects)
    slot_is = lambda index, word: bool(mesh.material_slots[index].material) and mesh.material_slots[index].material.name.startswith(word)
    carried_things = [w for w in ITEMS if any(slot_is(i, w) for i in range(len(mesh.material_slots)))]
    pieces = [(cut_out(mesh, lambda i, w=w: slot_is(i, w)), w) for w in carried_things]
    worn = fitted(cut_out(mesh, lambda i: not any(slot_is(i, w) for w in carried_things)), name, entry, None)
    for slot, keep in by_region(worn).items():
        part = cut_vertices(worn, keep)
        part.name = f"{name}.{slot}"
        worn_by_slot.setdefault(slot, []).append(part)
    for piece, word in pieces:
        things.append((fitted(piece, name, entry, word.lower()), word.lower()))

os.makedirs(out, exist_ok=True)
manifest = {"pieces": {}, "items": held}
written = []
for slot in SLOTS:
    parts = worn_by_slot.get(slot)
    if not parts:
        continue
    # The pack comes off, and what it hid the torso's own cloth hides: the
    # body is cut for the two as one, and for the pack alone not at all.
    covered = {"back": lambda: [], "torso": lambda: covers(parts + worn_by_slot.get("back", []))}.get(slot, lambda: covers(parts))()
    levels, ratio = [], KEEP
    for level, step in enumerate([1.0] + COARSER):
        ratio *= step
        levels += [thinned(p, ratio, f"{slot}{i}.lod{level}") for i, p in enumerate(parts)]
    fewer_joints(levels)
    path = os.path.join(out, f"{slot}.glb")
    export(levels, path)
    written.append(path)
    manifest["pieces"][slot] = {
        "file": f"{os.path.basename(out)}/{slot}.glb",
        "covers": covered,
        # A helmet sits where a bun would be; the face looks out of it.
        "hides_hair": slot == "head",
        "lods": 1 + len(COARSER),
    }
    print("outfit_to_glb:", slot, sum(len(p.data.polygons) for p in levels if p.name.endswith(".lod0")),
          "faces at its finest, covers", len(covered), "bones")
for mesh, item in things:
    thing = thinned(mesh, KEEP, f"item_{item}")
    bone = on_one_bone(thing)
    held[item] = holds(thing)
    print("outfit_to_glb: holds", item, held[item], "on", bone)
    path = os.path.join(out, f"{item}.glb")
    export([thing], path)
    written.append(path)
    manifest["pieces"]["weapon"] = {"file": f"{os.path.basename(out)}/{item}.glb", "item": item, "covers": [], "lods": 1}

with open(out.rstrip("/") + ".json", "w") as f:
    json.dump(manifest, f, indent=1)
for path in written:
    print("outfit_to_glb: wrote", path, os.path.getsize(path))
