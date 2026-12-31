# The Blender half of horse.mjs. The rig and its clips stay as they came; the skin is thinned to one small picture.
import glob
import json
import os
import sys

import bmesh
import bpy
from mathutils import Matrix

folder, out_glb, out_page, out_tack, out_hair = sys.argv[sys.argv.index('--') + 1:]
BODY, TACK = 3600, 1500
# Of the hair's cards, how many of the short tufts about the head are kept, and of the long locks; and how far a card may bend and still be one face.
TUFTS, LOCKS, FLAT = 3, 0.7, 0.35
# The bones that carry the mane down the neck.
NECK = ('neck', 'c_subneck')
SIZE, TACK_SIZE, HAIR_SIZE = 512, 256, 512
MANE_COLOUR = (0.11, 0.06, 0.035, 1)
# A clip a frame long is a pose to blend toward.
NAMES = {
    'Walk_C': 'Walk', 'Trot_B': 'Trot', 'Canter_B': 'Canter', 'Gallop_C': 'Gallop', 'Idle_A': 'Idle', 'Idle_Mounted_A': 'Ridden',
    'Eat': 'Eat', 'Rear_A': 'Rear', 'Jump_A': 'Jump', 'Jump_A_Start': 'Jump_Start', 'Jump_A_Mid': 'Jump_Mid', 'Jump_A_End': 'Jump_End',
    'Look_Left_B': 'Look_Left', 'Look_Right_B': 'Look_Right', 'Look_Left_D': 'Look_Left_Pose', 'Look_Right_D': 'Look_Right_Pose',
    'Look_Straight_A': 'Look_Ahead_Pose', 'Canter_Lean_Left': 'Lean_Left_Pose', 'Canter_Lean_Right': 'Lean_Right_Pose',
}

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=os.path.join(folder, 'horse.glb'))
scene = bpy.context.scene
rig = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
full = max((o for o in bpy.data.objects if o.type == 'MESH'), key=lambda o: len(o.data.vertices))
for o in [o for o in bpy.data.objects if o.type == 'MESH' and o is not full]:
    bpy.data.objects.remove(o)


scene.render.fps, scene.render.fps_base = 30, 1
rig.rotation_mode = 'QUATERNION'
for b in rig.pose.bones:
    b.rotation_mode = 'QUATERNION'
order = [b.name for b in rig.data.bones]
# The clips' own rig rests turned from this one at every bone, so each frame is carried over in the world.
for path in sorted(glob.glob(os.path.join(folder, 'clips', '*.fbx'))):
    there, had = set(bpy.data.objects), set(bpy.data.actions)
    bpy.ops.import_scene.fbx(filepath=path)
    source = next(o for o in bpy.data.objects if o not in there and o.type == 'ARMATURE')
    taken = next(a for a in bpy.data.actions if a not in had)
    action = bpy.data.actions.new(NAMES[os.path.basename(path)[:-4].replace('Anim_Horse_A_Horse_', '')])
    action.use_fake_user = True
    rig.animation_data_create().action = action
    shared = [n for n in order if n in source.data.bones]
    turn = {n: (source.matrix_world @ source.data.bones[n].matrix_local).inverted() @ rig.matrix_world @ rig.data.bones[n].matrix_local for n in shared}
    start, end = (int(x) for x in taken.frame_range)
    for f in range(start, end + 1):
        scene.frame_set(f)
        posed = {n: rig.matrix_world.inverted() @ source.matrix_world @ source.pose.bones[n].matrix @ turn[n] for n in shared}
        for n in shared:
            bone = rig.data.bones[n]
            above = bone.parent
            # A bone the clips do not move rests, so it is the frame its child is posed in.
            if above is None or above.name not in posed:
                basis = bone.matrix_local.inverted() @ posed[n]
            else:
                basis = bone.matrix_local.inverted() @ above.matrix_local @ posed[above.name].inverted() @ posed[n]
            pb = rig.pose.bones[n]
            pb.matrix_basis = basis
            for p in ('location', 'rotation_quaternion', 'scale'):
                pb.keyframe_insert(p, frame=f - start + 1)
    for o in [o for o in bpy.data.objects if o not in there]:
        bpy.data.objects.remove(o)
    bpy.data.actions.remove(taken)
    for b in rig.pose.bones:
        b.matrix_basis = Matrix()
rig.animation_data.action = None


def only(*objects):
    for o in bpy.data.objects:
        o.select_set(o in objects)
    bpy.context.view_layer.objects.active = objects[-1]


faces = [sum(1 for p in full.data.polygons if p.material_index == i) for i in range(len(full.data.materials))]
mane, body_index = faces.index(max(faces)), sorted(range(len(faces)), key=faces.__getitem__)[1]


def thinned(index, triangles):
    o = full.copy()
    o.data = full.data.copy()
    scene.collection.objects.link(o)
    only(o)
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='DESELECT')
    bpy.ops.object.mode_set(mode='OBJECT')
    for p in o.data.polygons:
        p.select = p.material_index != index and not (index == body_index and p.material_index not in (mane, body_index))
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.delete(type='FACE')
    bpy.ops.object.mode_set(mode='OBJECT')
    d = o.modifiers.new('thin', 'DECIMATE')
    d.ratio = min(1, triangles / sum(len(p.vertices) - 2 for p in o.data.polygons))
    bpy.ops.object.modifier_move_to_index(modifier='thin', index=0)
    bpy.ops.object.modifier_apply(modifier='thin')
    return o


def mirrored(bm, o):
    # The template lays the whole mane over one side of the neck, which leaves the other bare to the crest; its locks are hung on the other side too.
    deform = bm.verts.layers.deform.active
    neck = {g.index for g in o.vertex_groups if g.name.startswith(NECK)}
    bm.faces.ensure_lookup_table()
    seen, locks = set(), []
    for f in bm.faces:
        if f.index in seen:
            continue
        island, stack = [], [f]
        seen.add(f.index)
        while stack:
            g = stack.pop()
            island.append(g)
            for e in g.edges:
                for h in e.link_faces:
                    if h.index not in seen:
                        seen.add(h.index)
                        stack.append(h)
        verts = {v for g in island for v in g.verts}
        carried = sum(w for v in verts for i, w in v[deform].items() if i in neck)
        if len(island) >= 12 and carried > 0.5 * len(verts):
            locks += island
    made = bmesh.ops.duplicate(bm, geom=locks)['geom']
    new = [g for g in made if isinstance(g, bmesh.types.BMFace)]
    for v in {v for g in new for v in g.verts}:
        v.co.x = -v.co.x
    bmesh.ops.reverse_faces(bm, faces=new)


def cards(index):
    # Decimating a card moves its corners across the sheet of strands, into what is cut away; whole cards are dropped instead.
    o = thinned(index, float('inf'))
    only(o)
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.faces.ensure_lookup_table()
    seen, drop = set(), []
    for f in bm.faces:
        if f.index in seen:
            continue
        island, stack = [], [f]
        seen.add(f.index)
        while stack:
            g = stack.pop()
            island.append(g)
            for e in g.edges:
                for h in e.link_faces:
                    if h.index not in seen:
                        seen.add(h.index)
                        stack.append(h)
        n = len(seen)
        if (len(island) < 20 and n % TUFTS) or (len(island) >= 20 and (n * 0.618) % 1 > LOCKS):
            drop += island
    bmesh.ops.delete(bm, geom=drop, context='FACES')
    mirrored(bm, o)
    bm.to_mesh(o.data)
    bm.free()
    d = o.modifiers.new('flat', 'DECIMATE')
    d.decimate_type, d.angle_limit, d.delimit = 'DISSOLVE', FLAT, {'UV'}
    bpy.ops.object.modifier_move_to_index(modifier='flat', index=0)
    bpy.ops.object.modifier_apply(modifier='flat')
    return o


body, hair = thinned(body_index, BODY), cards(mane)
# The hair keeps the cards' own UVs, onto the hair material's sheet of strands.
hair.name = hair.data.name = 'mane'
hair.data.materials.clear()
while len(hair.data.uv_layers) > 1:
    hair.data.uv_layers.remove(hair.data.uv_layers[-1])
body.name = body.data.name = 'horse'
body.data.materials.clear()
while body.data.uv_layers:
    body.data.uv_layers.remove(body.data.uv_layers[0])
body.data.uv_layers.new(name='page')
only(body)
bpy.ops.object.mode_set(mode='EDIT')
bpy.ops.mesh.select_all(action='SELECT')
bpy.ops.uv.smart_project(angle_limit=1.15, island_margin=0.002)
bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.shade_smooth()

rig.data.pose_position = 'REST'
bpy.context.view_layer.update()
scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = 1
bake = scene.render.bake
bake.use_selected_to_active = True
bake.cage_extrusion = 0.02
bake.max_ray_distance = 0.08
bake.margin = 4

skin_picture = bpy.data.images.load(os.path.join(folder, 'skin.tga'))
for i, m in enumerate(full.data.materials):
    m.use_nodes = True
    nodes = m.node_tree.nodes
    nodes.clear()
    glow, end = nodes.new('ShaderNodeEmission'), nodes.new('ShaderNodeOutputMaterial')
    m.node_tree.links.new(glow.outputs[0], end.inputs['Surface'])
    if i == body_index:
        t = nodes.new('ShaderNodeTexImage')
        t.image = skin_picture
        m.node_tree.links.new(t.outputs['Color'], glow.inputs['Color'])
    else:
        glow.inputs['Color'].default_value = MANE_COLOUR if i == mane else (0.02, 0.015, 0.01, 1)
onto = bpy.data.materials.new('onto')
onto.use_nodes = True
onto.node_tree.nodes.clear()
node = onto.node_tree.nodes.new('ShaderNodeTexImage')
node.image = page = bpy.data.images.new('page', SIZE, SIZE)
onto.node_tree.nodes.active = node
body.data.materials.append(onto)
only(full, body)
bpy.ops.object.bake(type='EMIT')
page.filepath_raw = out_page
page.file_format = 'PNG'
page.save()
body.data.materials.clear()
bpy.data.objects.remove(full)

# The strands' sheet: in red how far from root to tip, in green which strand, in blue how far in front of the others it lies, cut out by the hair's alpha.
alpha, root, strand, depth = (bpy.data.images.load(os.path.join(folder, n + '.tga')) for n in ('hair_alpha', 'hair_root', 'hair_id', 'hair_depth'))
for im in (alpha, root, strand, depth):
    im.scale(HAIR_SIZE, HAIR_SIZE)
a = list(alpha.pixels)
sheet = [0.0] * len(a)
for c, im in enumerate((root, strand, depth)):
    sheet[c::4] = list(im.pixels)[0::4]
sheet[3::4] = a[0::4]
strands = bpy.data.images.new('hair', HAIR_SIZE, HAIR_SIZE, alpha=True)
strands.pixels = sheet
strands.filepath_raw = out_hair
strands.file_format = 'PNG'
strands.save()

# The saddle and bridle are skinned to the same bones, so they are put on this rig and baked to a picture of their own.
there = set(bpy.data.objects)
bpy.ops.import_scene.gltf(filepath=os.path.join(folder, 'tack.glb'))
worn = max((o for o in bpy.data.objects if o not in there and o.type == 'MESH'), key=lambda o: len(o.data.vertices))
for o in [o for o in bpy.data.objects if o not in there and o is not worn]:
    bpy.data.objects.remove(o)
worn.parent = rig
for m in worn.modifiers:
    if m.type == 'ARMATURE':
        m.object = rig
slots = json.load(open(os.path.join(folder, 'tack.json')))
tack = worn.copy()
tack.data = worn.data.copy()
scene.collection.objects.link(tack)
only(tack)
thin = tack.modifiers.new('thin', 'DECIMATE')
thin.ratio = TACK / sum(len(p.vertices) - 2 for p in tack.data.polygons)
bpy.ops.object.modifier_move_to_index(modifier='thin', index=0)
bpy.ops.object.modifier_apply(modifier='thin')
tack.name = tack.data.name = 'tack'
tack.data.materials.clear()
while tack.data.uv_layers:
    tack.data.uv_layers.remove(tack.data.uv_layers[0])
tack.data.uv_layers.new(name='page')
bpy.ops.object.mode_set(mode='EDIT')
bpy.ops.mesh.select_all(action='SELECT')
bpy.ops.uv.smart_project(angle_limit=1.15, island_margin=0.003)
bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.shade_smooth()
for i, (slot, m) in enumerate(zip(slots, worn.data.materials)):
    m.use_nodes = True
    nodes = m.node_tree.nodes
    nodes.clear()
    glow, end, t, tint = nodes.new('ShaderNodeEmission'), nodes.new('ShaderNodeOutputMaterial'), nodes.new('ShaderNodeTexImage'), nodes.new('ShaderNodeMix')
    t.image = bpy.data.images.load(os.path.join(folder, 'slot%d.tga' % i))
    tint.data_type, tint.blend_type = 'RGBA', 'MULTIPLY'
    tint.inputs['Factor'].default_value = 1
    tint.inputs['B'].default_value = (*slot['tint'], 1)
    m.node_tree.links.new(t.outputs['Color'], tint.inputs['A'])
    m.node_tree.links.new(tint.outputs['Result'], glow.inputs['Color'])
    m.node_tree.links.new(glow.outputs[0], end.inputs['Surface'])
onto = bpy.data.materials.new('onto tack')
onto.use_nodes = True
onto.node_tree.nodes.clear()
node = onto.node_tree.nodes.new('ShaderNodeTexImage')
node.image = page = bpy.data.images.new('tack page', TACK_SIZE, TACK_SIZE)
onto.node_tree.nodes.active = node
tack.data.materials.append(onto)
only(worn, tack)
bpy.ops.object.bake(type='EMIT')
page.filepath_raw = out_tack
page.file_format = 'PNG'
page.save()
tack.data.materials.clear()
bpy.data.objects.remove(worn)
rig.data.pose_position = 'POSE'


def use(name):
    rig.animation_data_create().action = bpy.data.actions[name]
    if bpy.data.actions[name].slots:
        rig.animation_data.action_slot = bpy.data.actions[name].slots[0]


def floor():
    e = body.evaluated_get(bpy.context.evaluated_depsgraph_get())
    return min((e.matrix_world @ v.co).z for v in e.data.vertices)


use('Idle')
scene.frame_set(1)
rig.location.z -= floor()
# On the spot, a hoof on the ground goes back as fast as the horse would go forward.
fps = scene.render.fps
for gait in ('Walk', 'Trot', 'Canter', 'Gallop'):
    use(gait)
    start, end = (int(x) for x in bpy.data.actions[gait].frame_range)
    hooves = [b for b in rig.pose.bones if b.name.startswith('toes_01')]
    back = []
    for b in hooves:
        at = []
        for f in range(start, end + 1):
            scene.frame_set(f)
            at.append((rig.matrix_world @ b.head).copy())
        low = sorted(p.z for p in at)[len(at) // 4]
        back += [(q.y - p.y) * fps for p, q in zip(at, at[1:]) if max(p.z, q.z) <= low + 0.01]
    back.sort()
    print('GAIT', gait, 'goes', round(back[len(back) // 2], 2), 'm/s')
use('Idle')
bpy.ops.export_scene.gltf(filepath=out_glb, export_format='GLB', export_animation_mode='ACTIONS', export_force_sampling=True, export_optimize_animation_size=False, export_yup=True, export_def_bones=True, export_all_influences=False, export_materials='NONE', export_tangents=False)
print('BAKED', len(body.data.polygons), 'faces,', len(hair.data.polygons), 'of hair and', len(tack.data.polygons), 'of tack,', sum(1 for b in rig.data.bones if b.use_deform), 'deforming bones of', len(rig.data.bones))
