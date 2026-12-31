"""Turn fighter1.obj into the game's fighter.glb: Blender, run headless.

    blender -b -P fighter_to_glb.py -- fighter1.obj idolknight.jpg out.glb

The hull is node `fighter`. The five canopy parts become node `canopy`, its
origin on the canopy's rear top edge so the game swings it up and back about
its X. A seat and a dashboard fill the hollow under it as node `cockpit`.
The whole is turned nose to -Z, ten metres across, origin at its belly.
"""
import math
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

obj, skin, out = sys.argv[sys.argv.index("--") + 1 :]

# Loose parts of the OBJ, named as Blender's separate-by-loose-parts names them.
CANOPY = ("fighter1.001", "fighter1.003", "fighter1.006", "fighter1.007", "fighter1.008")
# The canopy's rear top edge in the OBJ's frame after import, nose along -X.
HINGE = Vector((0.0124, 0.0, 0.021))


def log(*parts):
    print("fighter_to_glb:", *parts)


def joined(parts, name):
    bpy.ops.object.select_all(action="DESELECT")
    for p in parts:
        p.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.join()
    whole = bpy.context.view_layer.objects.active
    whole.name = whole.data.name = name
    return whole


def material(name, colour, metal, rough, glow=None):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    bsdf = m.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*colour, 1.0)
    bsdf.inputs["Metallic"].default_value = metal
    bsdf.inputs["Roughness"].default_value = rough
    if glow:
        bsdf.inputs["Emission Color"].default_value = (*glow, 1.0)
        bsdf.inputs["Emission Strength"].default_value = 1.0
    return m


def box(bm, lo, hi):
    """A box from corner `lo` to `hi`, in the OBJ's frame."""
    made = bmesh.ops.create_cube(bm, size=1.0)["verts"]
    size, mid = hi - lo, (hi + lo) / 2
    for v in made:
        v.co = Vector((mid.x + v.co.x * size.x, mid.y + v.co.y * size.y, mid.z + v.co.z * size.z))
    return made


def cockpit():
    """Seat in the rear of the hollow, dashboard under the windscreen."""
    mesh = bpy.data.meshes.new("cockpit")
    bm = bmesh.new()
    seat = material("seat", (0.025, 0.025, 0.03), 0.0, 0.85)
    frame = material("cockpit", (0.05, 0.055, 0.06), 0.3, 0.7)
    dash = material("dash", (0.02, 0.05, 0.03), 0.0, 0.4, glow=(0.08, 0.6, 0.2))
    parts = [
        (1, Vector((-0.06, -0.016, -0.001)), Vector((0.008, 0.016, 0.0005))),
        (0, Vector((-0.012, -0.011, 0.0005)), Vector((0.006, 0.011, 0.004))),
        (0, Vector((0.004, -0.011, 0.0005)), Vector((0.008, 0.011, 0.017))),
        (0, Vector((0.0045, -0.006, 0.017)), Vector((0.0075, 0.006, 0.0195))),
        (1, Vector((-0.03, -0.002, 0.0005)), Vector((-0.024, 0.002, 0.007))),
        (1, Vector((-0.05, -0.012, 0.0005)), Vector((-0.043, 0.012, 0.009))),
        (2, Vector((-0.0435, -0.011, 0.007)), Vector((-0.0425, 0.011, 0.0105))),
    ]
    for slot, lo, hi in parts:
        made = box(bm, lo, hi)
        for f in {f for v in made for f in v.link_faces}:
            f.material_index = slot
    bm.to_mesh(mesh)
    bm.free()
    for m in (seat, frame, dash):
        mesh.materials.append(m)
    o = bpy.data.objects.new("cockpit", mesh)
    bpy.context.scene.collection.objects.link(o)
    return o


bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.wm.obj_import(filepath=obj)
hull = bpy.context.scene.objects[0]
bpy.context.view_layer.objects.active = hull
hull.select_set(True)
bpy.ops.object.transform_apply(rotation=True)
bpy.ops.object.mode_set(mode="EDIT")
bpy.ops.mesh.separate(type="LOOSE")
bpy.ops.object.mode_set(mode="OBJECT")

parts = list(bpy.context.scene.objects)
names = {p.name for p in parts}
missing = [n for n in CANOPY if n not in names]
if missing or len(parts) != 44:
    sys.exit(f"fighter_to_glb: expected 44 loose parts with {CANOPY}, got {len(parts)}, missing {missing}")
glass = [p for p in parts if p.name in CANOPY]
rest = [p for p in parts if p.name not in CANOPY]
canopy = joined(glass, "canopy")
hull = joined(rest, "fighter")
inside = cockpit()

lo = Vector([min((p.matrix_world @ v.co)[i] for p in (hull, canopy) for v in p.data.vertices) for i in range(3)])
hi = Vector([max((p.matrix_world @ v.co)[i] for p in (hull, canopy) for v in p.data.vertices) for i in range(3)])
belly = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))
scale = 10.0 / max(hi.x - lo.x, hi.y - lo.y)
# Nose from -X to Blender's +Y, which glTF writes as -Z.
place = Matrix.Rotation(-math.pi / 2, 4, "Z") @ Matrix.Scale(scale, 4) @ Matrix.Translation(-belly)
for o in (hull, canopy, inside):
    o.data.transform(place)
hinge = place @ HINGE
canopy.data.transform(Matrix.Translation(-hinge))
canopy.location = hinge

paint = bpy.data.materials.get("fighter1") or bpy.data.materials.new("fighter")
paint.name = "fighter"
paint.use_nodes = True
bsdf = paint.node_tree.nodes["Principled BSDF"]
tex = paint.node_tree.nodes.new("ShaderNodeTexImage")
tex.image = bpy.data.images.load(skin)
tex.image.name = "idolknight"
paint.node_tree.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
bsdf.inputs["Metallic"].default_value = 0.4
bsdf.inputs["Roughness"].default_value = 0.45
paint.use_backface_culling = False
for o in (hull, canopy):
    o.data.materials.clear()
    o.data.materials.append(paint)

bpy.ops.object.select_all(action="DESELECT")
bpy.ops.export_scene.gltf(
    filepath=out,
    export_format="GLB",
    export_yup=True,
    export_apply=False,
    export_image_format="JPEG",
    export_texcoords=True,
    export_normals=True,
    export_materials="EXPORT",
)
log("wrote", out, f"scale {scale:.4f}, hinge {tuple(round(c, 3) for c in hinge)}")
