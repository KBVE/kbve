"""A small prop from its .blend to one glb the game loads.

    blender -b --factory-startup --disable-autoexec <prop>.blend \
        -P prop_to_glb.py -- <out.glb> <metres tall> [texture px]

Its meshes are joined into one, set about its own middle and sized to stand
that tall, and its textures cut down: a thing held in one hand is a few
dozen pixels on the screen, and its source's maps are 4096 square. The
.blend is opened as data, with no scripts of its own run.
"""

import sys

import bpy
from mathutils import Vector

out, tall = sys.argv[sys.argv.index("--") + 1 :][:2]
size = int((sys.argv[sys.argv.index("--") + 1 :] + ["512"])[2])
tall = float(tall)

meshes = [o for o in bpy.data.objects if o.type == "MESH"]
bpy.ops.object.select_all(action="DESELECT")
for mesh in meshes:
    mesh.hide_set(False)
    mesh.select_set(True)
bpy.context.view_layer.objects.active = meshes[0]
bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
bpy.ops.object.join()
prop = bpy.context.view_layer.objects.active
bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
corners = [prop.matrix_world @ Vector(c) for c in prop.bound_box]
low = Vector(min(c[i] for c in corners) for i in range(3))
high = Vector(max(c[i] for c in corners) for i in range(3))
scale = tall / max(high - low)
middle = (low + high) / 2
for vertex in prop.data.vertices:
    vertex.co = (vertex.co - middle) * scale
prop.name = prop.data.name = "prop"
for other in list(bpy.data.objects):
    if other is not prop:
        bpy.data.objects.remove(other)

for image in bpy.data.images:
    if image.size[0] > size:
        image.scale(size, size)

bpy.ops.object.select_all(action="DESELECT")
prop.select_set(True)
bpy.ops.export_scene.gltf(
    filepath=out,
    export_format="GLB",
    use_selection=True,
    export_apply=True,
    export_tangents=True,
    export_image_format="JPEG",
    export_jpeg_quality=85,
    export_animations=False,
)
print("PROP", out, "tris", sum(len(p.vertices) - 2 for p in prop.data.polygons), "scale", scale)
