"""Turn the rigged robot's .blend into the game's .glb: Blender, run headless
by robot.sh.

    blender -b <robot.blend> -P robot_to_glb.py -- <textures folder> out.glb

The model is one mesh on four bones: `Base` the body, `WheelLeft` and
`WheelRight` each wheel with its half of the tread and its rims (turned
about the axle, model x; each bone's head sits out on its own side), `Head`
the ball on top (turned about up). The pack has one `Tyre` bone for both
wheels and leaves the side rings round them (`WHEEL`) on `Base`, joined to
the body: the rings are cut free along their seam, a circle about the axle,
and the tyre's parts cut in two down the middle. It is cut to TRIANGLES,
scaled to HEIGHT metres stood on its wheels at the origin, and turned so
its face looks down -Z.

Materials are rebuilt from the pack's maps, one per part: colour, normal,
and the packed map glTF reads (occlusion, roughness, metal in red, green,
blue), the roughness put through each part's own ramp in the .blend. Height
maps are left out. The holder shares the side body's maps, as in the .blend;
the lenses are plain dark metal. The glass over the face is see-through
(`GLASS`); under it the LCD disc is `face`, black, its UVs laid flat over it
(u to the robot's left, v up) for the game to draw expressions on: the pack's
own 25 faces were an image sequence the download does not carry.
"""
import math
import os
import sys

import bmesh
import bpy
import numpy
from mathutils import Matrix, Vector

maps, out = sys.argv[sys.argv.index("--") + 1 :]
HEIGHT = 1.15
TRIANGLES = 60_000
GLASS = 0.18
# Largest side per part, by how much of the robot it covers.
SIDES = {
    "Main Body": 1024,
    "Side Body": 1024,
    "Head": 1024,
    "Tyre": 1024,
    "Rim": 1024,
    "Rim 1": 512,
    "Rim 2": 256,
    "Min head": 512,
    "Head Glass": 512,
}
FILES = {name: "robot2_" + name.replace(" ", "_") for name in SIDES}
WHEEL = "Side Body"
SHARES = {"Holder": "Side Body", "Cam1": "lens", "Cam 3": "lens"}


def log(*parts):
    print("robot_to_glb:", *parts)


robot = bpy.data.objects["Robot"]
armature = bpy.data.objects["Armature"]
for o in list(bpy.context.scene.objects):
    if o not in (robot, armature):
        bpy.data.objects.remove(o, do_unlink=True)


def free_wheel():
    mesh = robot.data
    ring = {n for n, slot in enumerate(robot.material_slots) if slot.material.name == WHEEL}
    bm = bmesh.new()
    bm.from_mesh(mesh)
    seam = [e for e in bm.edges if len({f.material_index in ring for f in e.link_faces}) > 1]
    bmesh.ops.split_edges(bm, edges=seam)
    bm.to_mesh(mesh)
    bm.free()
    turned = {v for p in mesh.polygons if p.material_index in ring for v in p.vertices}
    robot.vertex_groups["Base"].remove(list(turned))
    robot.vertex_groups["Tyre"].add(list(turned), 1.0, "REPLACE")
    log("side rings freed to Tyre:", len(seam), "seam edges,", len(turned), "verts")


free_wheel()


def two_wheels():
    """Splits `Tyre` at x = 0 into the robot's own left (+x, as the pack
    faces -y) and right."""
    mesh = robot.data
    tyre = robot.vertex_groups["Tyre"].index
    bm = bmesh.new()
    bm.from_mesh(mesh)
    deform = bm.verts.layers.deform.verify()
    turned = [f for f in bm.faces if all(tyre in v[deform] for v in f.verts)]
    geom = list({e for f in turned for e in f.edges}) + list({v for f in turned for v in f.verts}) + turned
    cut = bmesh.ops.bisect_plane(bm, geom=geom, plane_co=(0, 0, 0), plane_no=(1, 0, 0), dist=1e-5)["geom_cut"]
    bmesh.ops.split_edges(bm, edges=[e for e in cut if isinstance(e, bmesh.types.BMEdge)])
    bm.to_mesh(mesh)
    bm.free()
    sides = {True: set(), False: set()}
    for p in mesh.polygons:
        if all(any(g.group == tyre for g in mesh.vertices[i].groups) for i in p.vertices):
            sides[p.center.x > 0].update(p.vertices)
    log("wheels cut:", len(sides[True]), "verts left,", len(sides[False]), "right")
    bpy.context.view_layer.objects.active = armature
    bpy.ops.object.mode_set(mode="EDIT")
    bones = armature.data.edit_bones
    old = bones["Tyre"]
    for name, x in (("WheelLeft", 0.6), ("WheelRight", -0.6)):
        bone = bones.new(name)
        bone.head = old.head + Vector((x, 0, 0))
        bone.tail = old.tail + Vector((x, 0, 0))
        bone.roll = old.roll
        bone.parent = old.parent
    bones.remove(old)
    bpy.ops.object.mode_set(mode="OBJECT")
    for name, left in (("WheelLeft", True), ("WheelRight", False)):
        robot.vertex_groups.new(name=name).add(list(sides[left]), 1.0, "REPLACE")
    robot.vertex_groups.remove(robot.vertex_groups["Tyre"])


two_wheels()


def ramp_of(material):
    """The roughness ramp in a part's node group, as (positions, values)."""
    for node in material.node_tree.nodes:
        tree = getattr(node, "node_tree", None)
        for inner in tree.nodes if tree else []:
            if inner.type != "VALTORGB":
                continue
            if not any(l.to_socket.name == "Roughness" for o in inner.outputs for l in o.links):
                continue
            stops = sorted(inner.color_ramp.elements, key=lambda e: e.position)
            return [e.position for e in stops], [e.color[0] for e in stops]
    return None


def source(name, suffix):
    for ext in (".jpg", ".png"):
        path = os.path.join(maps, f"{FILES[name]}_{suffix}{ext}")
        if os.path.exists(path):
            return path
    return None


def read(path, side):
    img = bpy.data.images.load(path)
    img.colorspace_settings.name = "Non-Color"
    if max(img.size) > side:
        img.scale(side, side)
    w, h = img.size
    px = numpy.empty(w * h * 4, dtype=numpy.float32)
    img.pixels.foreach_get(px)
    bpy.data.images.remove(img)
    return px.reshape(h, w, 4), (w, h)


def made(name, px, size, colour):
    img = bpy.data.images.new(name, size[0], size[1], alpha=False)
    img.colorspace_settings.name = "sRGB" if colour else "Non-Color"
    px = px.copy()
    px[..., 3] = 1.0
    img.pixels.foreach_set(px.ravel())
    img.file_format = "JPEG"
    img.pack()
    return img


def texture(nodes, img, x):
    tex = nodes.new("ShaderNodeTexImage")
    tex.image = img
    tex.location = (x, 0)
    return tex


def part(name, ramp):
    side = SIDES[name]
    m = bpy.data.materials.new(name.lower().replace(" ", "_"))
    m.use_nodes = True
    nodes, links = m.node_tree.nodes, m.node_tree.links
    shader = nodes["Principled BSDF"]
    colour, size = read(source(name, "BaseColor"), side)
    links.new(texture(nodes, made(f"{m.name}_color", colour, size, True), -600).outputs["Color"], shader.inputs["Base Color"])
    rough = source(name, "Roughness")
    metal = source(name, "Metallic")
    orm = numpy.ones_like(colour)
    orm[..., 2] = 0.0
    if rough:
        r = read(rough, side)[0][..., 0]
        orm[..., 1] = numpy.interp(r, *ramp) if ramp else r
    if metal:
        orm[..., 2] = read(metal, side)[0][..., 0]
    tex = texture(nodes, made(f"{m.name}_orm", orm, size, False), -600)
    split = nodes.new("ShaderNodeSeparateColor")
    links.new(tex.outputs["Color"], split.inputs["Color"])
    links.new(split.outputs["Green"], shader.inputs["Roughness"])
    links.new(split.outputs["Blue"], shader.inputs["Metallic"])
    normal = source(name, "Normal")
    if normal:
        tex = texture(nodes, made(f"{m.name}_normal", read(normal, side)[0], size, False), -600)
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(tex.outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    if name == "Head Glass":
        shader.inputs["Alpha"].default_value = GLASS
        m.surface_render_method = "BLENDED"
    return m


def face():
    m = bpy.data.materials.new("face")
    m.use_nodes = True
    shader = m.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (0.01, 0.012, 0.011, 1.0)
    shader.inputs["Roughness"].default_value = 0.35
    return m


def lens():
    m = bpy.data.materials.new("lens")
    m.use_nodes = True
    shader = m.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (0.05, 0.05, 0.055, 1.0)
    shader.inputs["Metallic"].default_value = 1.0
    shader.inputs["Roughness"].default_value = 0.18
    return m


built = {"lens": lens(), "lcd": face()}
mesh = robot.data
uv = mesh.uv_layers.active.data
disc = [p for p in mesh.polygons if robot.material_slots[p.material_index].name == "lcd"]
points = [mesh.vertices[i].co for p in disc for i in p.vertices]
lo_x, hi_x = min(v.x for v in points), max(v.x for v in points)
lo_z, hi_z = min(v.z for v in points), max(v.z for v in points)
for p in disc:
    for loop in p.loop_indices:
        v = mesh.vertices[mesh.loops[loop].vertex_index].co
        uv[loop].uv = ((v.x - lo_x) / (hi_x - lo_x), (v.z - lo_z) / (hi_z - lo_z))
for slot in robot.material_slots:
    name = slot.material.name
    if name in SIDES and name not in built:
        built[name] = part(name, ramp_of(slot.material))
order = list(built)
remap = []
for slot in robot.material_slots:
    name = slot.material.name
    remap.append(order.index(SHARES.get(name, name)))
indices = numpy.empty(len(robot.data.polygons), dtype=numpy.int32)
robot.data.polygons.foreach_get("material_index", indices)
indices = numpy.array(remap, dtype=numpy.int32)[indices]
robot.data.materials.clear()
for name in order:
    robot.data.materials.append(built[name])
robot.data.polygons.foreach_set("material_index", indices)
robot.data.update()

# ── fewer triangles, then metres and facing ────────────────────────────────
tris = sum(len(p.vertices) - 2 for p in robot.data.polygons)
bpy.context.view_layer.objects.active = robot
if tris > TRIANGLES:
    cut = robot.modifiers.new("cut", "DECIMATE")
    cut.ratio = TRIANGLES / tris
    bpy.ops.object.modifier_move_to_index(modifier="cut", index=0)
    bpy.ops.object.modifier_apply(modifier="cut")
lo = min((robot.matrix_world @ v.co).z for v in robot.data.vertices)
hi = max((robot.matrix_world @ v.co).z for v in robot.data.vertices)
s = HEIGHT / (hi - lo)
armature.matrix_world = Matrix.Diagonal((s, s, s, 1.0)) @ Matrix.Rotation(math.pi, 4, "Z") @ Matrix.Translation((0, 0, -lo))
for o in (armature, robot):
    bpy.ops.object.select_all(action="DESELECT")
    o.select_set(True)
    bpy.context.view_layer.objects.active = o
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)

bpy.ops.object.select_all(action="SELECT")
bpy.ops.export_scene.gltf(
    filepath=out,
    export_format="GLB",
    export_animations=False,
    export_skins=True,
    export_morph=False,
    export_yup=True,
    export_image_format="JPEG",
    export_jpeg_quality=85,
)
tris = sum(len(p.vertices) - 2 for p in robot.data.polygons)
log("wrote", out, os.path.getsize(out), "bytes;", len(robot.data.vertices), "verts,", tris, "tris,", [round(v, 3) for v in robot.dimensions], "m")
for b in armature.data.bones:
    log("bone", b.name, [round(v, 3) for v in b.head_local])
