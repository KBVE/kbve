# The Blender half of triceratops.mjs. The rig, its weights and its clips stay as they came: only the skin is thinned, to
# one picture instead of many scraps, and the whole stood on the floor with its middle at the origin.
import sys

import bpy
from mathutils import Vector

source, colour, shade, out_glb, out_colour, out_shade = sys.argv[sys.argv.index('--') + 1:]
TRIANGLES = 9000
OUTLINE = 2200
SIZE = 1024
# Its head thrown back just clears a sagging ceiling.
SCALE = 0.85
MIDDLE = 0.4

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.fbx(filepath=source)
scene = bpy.context.scene
rig = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
full = next(o for o in bpy.data.objects if o.type == 'MESH')
for a in bpy.data.actions:
    a.name = a.name.split('|')[-1]
rig.animation_data_clear()
rig.data.pose_position = 'REST'
bpy.context.view_layer.update()


def only(*objects):
    for o in bpy.data.objects:
        o.select_set(o in objects)
    bpy.context.view_layer.objects.active = objects[-1]


def thinned(name, triangles):
    o = full.copy()
    o.data = full.data.copy()
    o.name = o.data.name = name
    scene.collection.objects.link(o)
    d = o.modifiers.new('thin', 'DECIMATE')
    d.ratio = triangles / sum(len(p.vertices) - 2 for p in o.data.polygons)
    only(o)
    bpy.ops.object.modifier_move_to_index(modifier='thin', index=0)
    bpy.ops.object.modifier_apply(modifier='thin')
    o.data.materials.clear()
    return o


body, outline = thinned('body', TRIANGLES), thinned('outline', OUTLINE)
while body.data.uv_layers:
    body.data.uv_layers.remove(body.data.uv_layers[0])
body.data.uv_layers.new(name='page')
only(body)
bpy.ops.object.mode_set(mode='EDIT')
bpy.ops.mesh.select_all(action='SELECT')
bpy.ops.uv.smart_project(angle_limit=1.15, island_margin=0.0015)
bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.shade_smooth()

scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = 1
bake = scene.render.bake
bake.use_selected_to_active = True
bake.cage_extrusion = 0.02
bake.max_ray_distance = 0.06
bake.margin = 6


def bare(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    m.node_tree.nodes.clear()
    return m, m.node_tree.nodes.new('ShaderNodeTexImage')


for picture, out in ((colour, out_colour), (shade, out_shade)):
    m, node = bare('from')
    node.image = bpy.data.images.load(picture)
    glow, end = (m.node_tree.nodes.new(f'ShaderNode{n}') for n in ('Emission', 'OutputMaterial'))
    m.node_tree.links.new(node.outputs['Color'], glow.inputs['Color'])
    m.node_tree.links.new(glow.outputs[0], end.inputs['Surface'])
    full.data.materials.clear()
    full.data.materials.append(m)
    onto, node = bare('onto')
    node.image = image = bpy.data.images.new(out, SIZE, SIZE)
    onto.node_tree.nodes.active = node
    body.data.materials.clear()
    body.data.materials.append(onto)
    only(full, body)
    bpy.ops.object.bake(type='EMIT')
    image.filepath_raw = out
    image.file_format = 'PNG'
    image.save()
body.data.materials.clear()
bpy.data.objects.remove(full)

rig.data.pose_position = 'POSE'
stand = bpy.data.objects.new('beast', None)
scene.collection.objects.link(stand)
rig.parent = stand
stand.scale = (SCALE,) * 3


def use(name):
    rig.animation_data_create().action = bpy.data.actions[name]
    if bpy.data.actions[name].slots:
        rig.animation_data.action_slot = bpy.data.actions[name].slots[0]


def floor():
    view = bpy.context.evaluated_depsgraph_get()
    e = body.evaluated_get(view)
    return min((e.matrix_world @ v.co).z for v in e.data.vertices)


use('Walk')
low = []
feet = {n: [] for n in ('hand.l.4', 'hand.r.4', 'leg.l.032', 'leg.r.4')}
for f in range(1, 151, 3):
    scene.frame_set(f)
    low.append(floor())
    for n, at in feet.items():
        at.append((rig.matrix_world @ rig.pose.bones[n].head).copy())
low.sort()
stand.location = (0, -MIDDLE * SCALE, -low[len(low) // 2])
# Walking on the spot, a foot goes back as fast as it would have gone forward.
fps = scene.render.fps
for n, at in feet.items():
    back = sorted((b.y - a.y) * fps / 3 for a, b in zip(at, at[1:]))
    print('FOOT', n, 'goes back at', round(back[int(len(back) * 0.8)], 2))

bpy.ops.export_scene.gltf(filepath=out_glb, export_format='GLB', export_animation_mode='ACTIONS', export_force_sampling=True, export_optimize_animation_size=False, export_yup=True, export_def_bones=False, export_all_influences=False, export_materials='NONE', export_tangents=False)
print('BAKED', len(body.data.polygons), len(outline.data.polygons), len(rig.data.bones), 'bones')
