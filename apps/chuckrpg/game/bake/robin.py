# The Blender half of robin.mjs. Its body is painted whole beneath its coat of small feathers, so the coat is left off and
# the body filled out to where it lay. Of its 609 bones the few are kept that move the rest best, each clip is written again for those, and the skin is thinned.
import sys

import bpy
import numpy as np
from mathutils import Matrix
from mathutils.bvhtree import BVHTree

source, out_glb = sys.argv[sys.argv.index('--') + 1:]
BODY, EYES, WINGS = 640, 72, 1200
BONES = 64
#: The most the coat stands off the body, in metres.
COAT = 0.012
#: Its head is turned to who is near, and its beak rests open.
ALWAYS = ['Head', 'Head.Lowerpeck']
CLIPS = {
    'land_idle_A0': 'idle', 'land_idle_A1': 'look', 'land_idle_A2': 'glance', 'land_hop_start': 'crouch', 'land_hop_1': 'hop', 'land_hop_end': 'stand',
    'land_fly_start_A': 'rise', 'land_fly_end_A': 'land', 'air_fly_A0': 'fly', 'air_fly_A2': 'glide',
}

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.fbx(filepath=source)
scene = bpy.context.scene
rig = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
for n in ('Cylinder', 'Plane'):
    bpy.data.objects.remove(bpy.data.objects[n])
for a in bpy.data.actions:
    a.name = a.name.split('|')[-1]
body, wings = bpy.data.objects['robin_body'], bpy.data.objects['robin_wings']

coat = bpy.data.objects['robin_feather']
onto = body.matrix_world.inverted() @ coat.matrix_world
tree = BVHTree.FromPolygons([onto @ v.co for v in coat.data.vertices], [p.vertices for p in coat.data.polygons])
size = body.matrix_world.to_scale().x
out = np.zeros(len(body.data.vertices))
# Its lids, mouth, beak and feet had none.
bare = {g.index for g in body.vertex_groups if g.name.startswith(('Eye', 'Head.', 'Toe', 'Leg.L.005', 'Leg.R.005', 'Leg.L.007', 'Leg.R.007'))}
free = np.array([sum(g.weight for g in v.groups if g.group in bare) < 0.05 for v in body.data.vertices])
for v in body.data.vertices:
    way, far = v.normal, 0
    while (hit := tree.ray_cast(v.co + way * (far + 1e-4 / size), way, COAT / size - far))[0]:
        far += hit[3] + 1e-4 / size
    out[v.index] = far * free[v.index]
ends = np.array([e.vertices[:] for e in body.data.edges])
for _ in range(12):
    total, near = out.copy(), np.ones(len(out))
    for a, b in ((0, 1), (1, 0)):
        np.add.at(total, ends[:, a], out[ends[:, b]])
        np.add.at(near, ends[:, a], 1)
    out = total / near * free
for v, normal in zip(body.data.vertices, [v.normal.copy() for v in body.data.vertices]):
    v.co += normal * out[v.index]
bpy.data.objects.remove(coat)
print('COAT', f'{out.max() * size * 1000:.1f} mm at most')


def only(*objects):
    for o in bpy.data.objects:
        o.select_set(o in objects)
    bpy.context.view_layer.objects.active = objects[-1]


def count(o):
    return sum(len(p.vertices) - 2 for p in o.data.polygons)


def thin(o, triangles):
    m = o.modifiers.new('thin', 'DECIMATE')
    m.ratio = triangles / count(o)
    only(o)
    bpy.ops.object.modifier_move_to_index(modifier='thin', index=0)
    bpy.ops.object.modifier_apply(modifier='thin')


only(body)
bpy.ops.object.mode_set(mode='EDIT')
bpy.ops.mesh.separate(type='MATERIAL')
bpy.ops.object.mode_set(mode='OBJECT')
eyes = next(o for o in bpy.data.objects if o.type == 'MESH' and o not in (body, wings))
if 'eyes' not in eyes.data.materials[0].name:
    body, eyes = eyes, body
for o, most in ((body, BODY), (eyes, EYES), (wings, WINGS)):
    thin(o, most)
only(eyes, wings, body)
bpy.ops.object.join()
while len(body.data.uv_layers) > 1:
    body.data.uv_layers.remove(body.data.uv_layers[1])
body.data.materials.clear()
bpy.ops.object.shade_smooth()

names = [g.name for g in body.vertex_groups]
used = sorted({g.group for v in body.data.vertices for g in v.groups if g.weight > 0})
at = {g: i for i, g in enumerate(used)}
weight = np.zeros((len(body.data.vertices), len(used)))
for v in body.data.vertices:
    for g in v.groups:
        if g.weight > 0:
            weight[v.index, at[g.group]] = g.weight
weight /= weight.sum(1, keepdims=True)
skin = np.array([(*(rig.matrix_world.inverted() @ body.matrix_world @ v.co), 1) for v in body.data.vertices])
bones = [names[g] for g in used]
rest = {b.name: b.matrix_local.copy() for b in rig.data.bones}

# Only the bones are read, and the skin would be worked out for every frame.
body.hide_viewport = True
poses, spans = [], {}
for old in CLIPS:
    action = bpy.data.actions[old]
    rig.animation_data_create().action = action
    rig.animation_data.action_slot = action.slots[0]
    spans[old] = (len(poses), int(action.frame_range[1]))
    for f in range(1, int(action.frame_range[1]) + 1):
        scene.frame_set(f)
        poses.append({b: rig.pose.bones[b].matrix.copy() for b in bones})
body.hide_viewport = False
moved = np.array([[np.array(p[b] @ rest[b].inverted()) for b in bones] for p in poses])

# How far wrong the skin of bone j would lie, moved by bone k, over every fourth frame.
some = moved[::4]
wrong = np.zeros((len(bones), len(bones)))
for j in range(len(bones)):
    by = np.argsort(-weight[:, j])[:12]
    by = by[weight[by, j] > 0]
    here = np.einsum('fab,pb->fpa', some[:, j, :3], skin[by])
    there = np.einsum('fkab,pb->fkpa', some[:, :, :3], skin[by])
    far = ((there - here[:, None]) ** 2).sum(-1)
    wrong[j] = (far * weight[by, j]).sum((0, 2)) / weight[by, j].sum() * weight[:, j].sum()
kept = [bones.index(b) for b in ALWAYS]
while len(kept) < BONES:
    best = wrong[:, kept].min(1)
    kept.append(int(np.argmin([np.minimum(best, wrong[:, k]).sum() for k in range(len(bones))])))
stands = [kept[i] for i in wrong[:, kept].argmin(1)]
fewer = np.zeros_like(weight)
for j, k in enumerate(stands):
    fewer[:, k] += weight[:, j]
fewer[np.arange(len(fewer))[:, None], np.argsort(-fewer, 1)[:, 4:]] = 0
fewer /= fewer.sum(1, keepdims=True)
full = np.einsum('vk,fkab,vb->fva', weight, some[:, :, :3], skin)
less = np.einsum('vk,fkab,vb->fva', fewer, some[:, :, :3], skin)
off = np.linalg.norm(full - less, axis=-1) * 1000 * rig.matrix_world.to_scale().x
print('MOVES', *(f'{n} {off[:, weight[:, [n in b for b in bones]].sum(1) > 0.5].max():.1f}' for n in ('Leg', 'Toe', 'wing', 'Tail', 'Head')), 'mm at most;', f'{off.mean():.2f} mm off on average, {np.percentile(off, 99):.2f} at the 99th', 'of', len(bones), 'bones')

kept = [bones[k] for k in kept]
new = bpy.data.objects.new('robin', bpy.data.armatures.new('robin'))
scene.collection.objects.link(new)
new.matrix_world = rig.matrix_world
only(new)
bpy.ops.object.mode_set(mode='EDIT')
for n in kept:
    b = new.data.edit_bones.new(n)
    b.length = 0.01
    b.matrix = rest[n]
above = {}
for n in kept:
    b = rig.data.bones[n].parent
    while b and b.name not in kept:
        b = b.parent
    above[n] = b.name if b else None
    if b:
        new.data.edit_bones[n].parent = new.data.edit_bones[b.name]
bpy.ops.object.mode_set(mode='OBJECT')
kept = [b.name for b in new.data.bones]
own = {b.name: b.matrix_local.copy() for b in new.data.bones}
rig.animation_data_clear()
new.animation_data_create()
for old, name in CLIPS.items():
    first, frames = spans[old]
    action = bpy.data.actions.new(name)
    new.animation_data.action = action
    keys = {n: [] for n in kept}
    for f in range(frames):
        pose = {n: poses[first + f][n] @ rest[n].inverted() @ own[n] for n in kept}
        for n in kept:
            up = above[n]
            held = own[up].inverted() @ own[n] if up else own[n]
            loc, rot, _ = (held.inverted() @ (pose[up].inverted() if up else Matrix()) @ pose[n]).decompose()
            if keys[n] and rot.dot(keys[n][-1][1]) < 0:
                rot.negate()
            keys[n].append((loc, rot))
    for n in kept:
        new.pose.bones[n].rotation_mode = 'QUATERNION'
        for k, (path, many) in enumerate((('location', 3), ('rotation_quaternion', 4))):
            for i in range(many):
                curve = action.fcurve_ensure_for_datablock(new, f'pose.bones["{n}"].{path}', index=i)
                curve.keyframe_points.add(frames)
                curve.keyframe_points.foreach_set('co', [x for f in range(frames) for x in (f + 1, keys[n][f][k][i])])
                curve.update()

body.vertex_groups.clear()
for n in kept:
    g = body.vertex_groups.new(name=n)
    for v, w in enumerate(fewer[:, bones.index(n)]):
        if w > 0:
            g.add([v], w, 'REPLACE')
place = body.matrix_world.copy()
body.parent = new
body.matrix_world = place
next(m for m in body.modifiers if m.type == 'ARMATURE').object = new
bpy.data.objects.remove(rig)
for a in list(bpy.data.actions):
    if a.name not in CLIPS.values():
        bpy.data.actions.remove(a)
scene.frame_set(1)
bpy.ops.export_scene.gltf(filepath=out_glb, export_format='GLB', export_animation_mode='ACTIONS', export_force_sampling=True, export_optimize_animation_size=False, export_yup=True, export_materials='NONE', export_tangents=False)
print('BAKED', count(body), 'triangles', len(kept), 'bones:', ' '.join(kept))
