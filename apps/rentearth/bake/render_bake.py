"""A city or station bake assembled in Blender from its city.json and
rendered from four corners and above, to set beside Unreal's own view of the
level before the bake goes into the game.

    blender -b -P apps/rentearth/bake/render_bake.py -- <bake dir> <out dir> [skip,...]

Pieces whose key holds one of the comma-separated `skip` words are left out
(default: skysphere). city.json places pieces in the game's frame (metres,
y up); the glTF importer brings meshes into Blender's (z up), so each
placement is carried across the same way.
"""
import json
import math
import os
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

args = sys.argv[sys.argv.index("--") + 1:]
BAKE, OUT = args[0], args[1]
SKIP = (args[2] if len(args) > 2 else "skysphere").split(",")
TO_BLENDER = Matrix(((1, 0, 0, 0), (0, 0, -1, 0), (0, 1, 0, 0), (0, 0, 0, 1)))


def piece(key, entry):
    bpy.ops.object.select_all(action="DESELECT")
    bpy.ops.import_scene.gltf(filepath=os.path.join(BAKE, entry["gltf"]))
    meshes = [o for o in bpy.context.selected_objects if o.type == "MESH"]
    if not meshes:
        return None
    if len(meshes) > 1:
        bpy.context.view_layer.objects.active = meshes[0]
        bpy.ops.object.join()
    shape = bpy.context.view_layer.objects.active or meshes[0]
    for o in list(bpy.context.selected_objects):
        if o is not shape:
            bpy.data.objects.remove(o)
    shape.matrix_world = Matrix.Identity(4)
    shape.hide_render = True
    shape.hide_viewport = True
    return shape.data


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    city = json.load(open(os.path.join(BAKE, "city.json")))
    lo, hi = Vector((1e9,) * 3), Vector((-1e9,) * 3)
    count = 0
    for key, entry in city["pieces"].items():
        if any(word and word in key for word in SKIP) or key not in city["placed"]:
            continue
        data = piece(key, entry)
        if data is None:
            continue
        for p in city["placed"][key]:
            x, y, z, qx, qy, qz, qw, sx, sy, sz = p
            local = Matrix.LocRotScale(Vector((x, y, z)), Quaternion((qw, qx, qy, qz)), Vector((sx, sy, sz)))
            o = bpy.data.objects.new(key, data)
            o.matrix_world = TO_BLENDER @ local @ TO_BLENDER.inverted()
            bpy.context.scene.collection.objects.link(o)
            at = o.matrix_world.translation
            lo = Vector(map(min, lo, at))
            hi = Vector(map(max, hi, at))
            count += 1
    print(f"render_bake: {count} placed, bounds {tuple(round(v) for v in lo)} to {tuple(round(v) for v in hi)}")

    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE_NEXT" if "BLENDER_EEVEE_NEXT" in {e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items} else "BLENDER_EEVEE"
    scene.render.resolution_x, scene.render.resolution_y = 1600, 900
    world = bpy.data.worlds.new("sky")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.05, 0.06, 0.09, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = 0.6
    scene.world = world
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3.5
    sun.rotation_euler = (math.radians(50), math.radians(10), math.radians(35))
    scene.collection.objects.link(sun)

    middle = (lo + hi) / 2
    reach = max((hi - lo).length, 20.0)
    camera = bpy.data.objects.new("eye", bpy.data.cameras.new("eye"))
    camera.data.lens = 35
    camera.data.clip_end = reach * 10
    scene.collection.objects.link(camera)
    scene.camera = camera
    os.makedirs(OUT, exist_ok=True)
    views = {
        "iso_ne": Vector((1, 1, 0.7)), "iso_nw": Vector((-1, 1, 0.7)),
        "iso_se": Vector((1, -1, 0.7)), "iso_sw": Vector((-1, -1, 0.7)),
        "above": Vector((0.01, 0.01, 1)),
    }
    for name, way in views.items():
        camera.location = middle + way.normalized() * reach * 0.85
        camera.rotation_euler = (middle - camera.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = os.path.join(OUT, f"bake_{name}.png")
        bpy.ops.render.render(write_still=True)
        print(f"render_bake: wrote {scene.render.filepath}")


main()
