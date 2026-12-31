# The Blender half of skeleton.mjs: moves each bone of the source onto the game's joints as they stand in their bind pose,
# thins it, and bakes how deep in shade each part is. Writes arrays for the other half to pack.
import json
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector

joints_file, out_json, out_shade = sys.argv[sys.argv.index('--') + 1:]
J = {n: Vector(p) for n, p in json.load(open(joints_file)).items()}
SIZE = 512
SPINE = 2600
# How far into the skull an eye goes, in its own units.
SOCKET = 9
OUTLINE = 2600

rig = bpy.data.objects['Manny_Armature']
rig.data.pose_position = 'REST'
head = lambda b: rig.matrix_world @ rig.data.bones[b].head_local
tail = lambda b: rig.matrix_world @ rig.data.bones[b].tail_local
# It faces -y with z up; the game's faces +z with y up.
turn = lambda p: Vector((p.x, p.z, -p.y))

hip_s, hip_t = turn(head('MCH_femur.R')), J['thigh_r']
G = (J['neck_01'].y - hip_t.y) / (turn(tail('VERTEBRAE_T1')).y - hip_s.y)
print('scale', round(G, 4))


def affine(at_s, at_t, wide):
    """Upright, its own width, and one point put on another."""
    m = Matrix.Diagonal((wide, G, G, 1))
    return Matrix.Translation(at_t) @ m @ Matrix.Translation(-at_s)


def frame(along, aside):
    a = along.normalized()
    s = (aside - a * aside.dot(a)).normalized()
    return Matrix((a, s, a.cross(s))).transposed()


def limb(a_s, b_s, side_s, a_t, b_t, side_t):
    """One bone laid from joint to joint, as thick as the rest."""
    long = (b_t - a_t).length / (b_s - a_s).length
    r = frame(b_t - a_t, side_t) @ Matrix.Diagonal((long, G, G)) @ frame(b_s - a_s, side_s).transposed()
    return Matrix.Translation(a_t) @ r.to_4x4() @ Matrix.Translation(-a_s)


mid = lambda p: Vector((0, p.y, p.z))
pelvis = affine(mid(hip_s), mid(hip_t), J['thigh_l'].x / abs(hip_s.x))
neck_s = turn(tail('VERTEBRAE_T1'))
shoulder_s, shoulder_t = turn(head('HUMERUS.L')), J['upperarm_l']
chest = affine(Vector((0, neck_s.y, shoulder_s.z)), Vector((0, J['neck_01'].y, shoulder_t.z)), shoulder_t.x / shoulder_s.x)
skull = affine(turn(tail('VERTEBRAE_C1(atlas)')), J['head'], G)

# What each of the source's groups is moved by, and the joints that then carry it.
moves = {'PELVIS': (pelvis, 'pelvis'), 'HEAD': (skull, 'head'), 'JAW': (skull, 'head'), 'STERNUM': (chest, 'spine_05')}
for n in range(1, 13):
    moves[f'RIB_T{n}'] = moves[f'VERTEBRAE_T{n}'] = (chest, 'spine_05')


def between(a, b, t):
    return Matrix([[x + (y - x) * t for x, y in zip(r, q)] for r, q in zip(a, b)])


def nearest(y, names):
    return max((n for n in names if J[n].y <= y + 1e-4), key=lambda n: J[n].y, default=names[0])


for n in range(1, 6):
    b = f'VERTEBRAE_L{n}'
    m = between(chest, pelvis, (n - 0.5) / 5)
    moves[b] = (m, nearest((m @ turn(head(b))).y, ['spine_01', 'spine_02', 'spine_03', 'spine_04']))
for n in range(1, 8):
    b = f'VERTEBRAE_C{n}' + ('(atlas)' if n == 1 else '')
    m = between(skull, chest, (n - 0.5) / 7)
    moves[b] = (m, nearest((m @ turn(head(b))).y, ['neck_01', 'neck_02']))

twists = {}
for S, s in (('L', 'l'), ('R', 'r')):
    j = lambda n: J[f'{n}_{s}']
    h = lambda b: turn(head(f'{b}.{S}'))
    t = lambda b: turn(tail(f'{b}.{S}'))
    moves[f'CLAVICLE.{S}'] = moves[f'SCAPULA.{S}'] = (chest, f'clavicle_{s}')
    # The point of the elbow is away from the way it bends.
    upper, lower = j('lowerarm') - j('upperarm'), j('hand') - j('lowerarm')
    back_t, back_s = -lower, Vector((0, 0, -1))
    moves[f'HUMERUS.{S}'] = (limb(h('HUMERUS'), t('HUMERUS'), back_s, j('upperarm'), j('lowerarm'), back_t), f'upperarm_{s}')
    across_s, across_t = h('FING_PINKY_A') - h('FING_INDEX_A'), j('pinky_01') - j('index_01')
    elbow = limb(h('MCH_forearm'), t('MCH_forearm'), back_s, j('lowerarm'), j('hand'), upper)
    wrist = limb(h('MCH_forearm'), t('MCH_forearm'), across_s, j('lowerarm'), j('hand'), across_t)
    for b in ('RADIUS', 'ULNA'):
        moves[f'{b}.{S}'] = (elbow, f'lowerarm_{s}')
        twists[f'{b}.{S}'] = (h('MCH_forearm'), t('MCH_forearm'), elbow, wrist, j('lowerarm'), lower.normalized())
    palm = limb(h('HAND'), h('FING_MID_A'), across_s, j('hand'), j('middle_01'), across_t)
    moves[f'HAND.{S}'] = moves[f'PINKY_PALM.{S}'] = (palm, f'hand_{s}')
    for F, f in (('THUMB', 'thumb'), ('INDEX', 'index'), ('MID', 'middle'), ('RING', 'ring'), ('PINKY', 'pinky')):
        chain = ['THUMB_PALM', 'FING_THUMB_A', 'FING_THUMB_B'] if F == 'THUMB' else [f'FING_{F}_{k}' for k in 'ABC']
        for k, b in enumerate(chain):
            a_t = j(f'{f}_0{k + 1}')
            b_t = j(f'{f}_0{k + 2}') if k < 2 else a_t + (a_t - j(f'{f}_02')) * 0.85
            moves[f'{b}.{S}'] = (limb(h(b), t(b), across_s, a_t, b_t, across_t), f'{f}_0{k + 1}_{s}')
    fore = Vector((0, 0, 1))
    moves[f'FEMUR.{S}'] = (limb(h('MCH_femur'), h('TIBIA'), fore, j('thigh'), j('calf'), fore), f'thigh_{s}')
    moves[f'TIBIA.{S}'] = (limb(h('TIBIA'), h('FOOT'), fore, j('calf'), j('foot'), fore), f'calf_{s}')
    up = Vector((0, 1, 0))
    toes_s = h('MCH_toes')
    moves[f'FOOT.{S}'] = (limb(h('FOOT'), toes_s, up, j('foot'), j('ball'), up), f'foot_{s}')
    ahead = j('ball') - j('foot')
    ahead.y = 0
    moves[f'TOE.{S}'] = (limb(toes_s, t('MCH_toes'), up, j('ball'), j('ball') + ahead.normalized() * (t('MCH_toes') - toes_s).length * G * 0.9 + Vector((0, -0.004, 0)), up), f'ball_{s}')


def moved(group, p):
    if group in twists:
        a, b, elbow, wrist, at, axis = twists[group]
        along = min(1, max(0, (p - a).dot(b - a) / (b - a).length_squared))
        # The two bones of a forearm cross as the hand turns over.
        q = (wrist.to_3x3() @ elbow.to_3x3().inverted()).to_quaternion()
        angle = 2 * np.arctan2(Vector((q.x, q.y, q.z)).dot(axis), q.w)
        angle = (angle + np.pi) % (2 * np.pi) - np.pi
        return Matrix.Translation(at) @ Matrix.Rotation(angle * along, 4, axis) @ Matrix.Translation(-at) @ elbow @ p
    return moves[group][0] @ p


def close(o):
    """The eyes and nose are open on to the inside of the skull: gives each a cup."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    layer = bm.verts.layers.deform.verify()
    group = o.vertex_groups['HEAD'].index
    edges = {e for e in bm.edges if e.is_boundary}
    while edges:
        loop = {edges.pop()}
        while more := {e for e in edges if any(v in f.verts for f in loop for v in e.verts)}:
            loop |= more
            edges -= more
        rim = {v for e in loop for v in e.verts}
        middle = sum((v.co for v in rim), Vector()) / len(rim)
        # Those seen from the front go in; the one beneath is closed flat.
        deep = SOCKET if (o.matrix_world @ middle).z > 31.3 else 0
        heart = bm.verts.new(middle + Vector((0, deep, 0)))
        heart[layer][group] = 1
        for e in loop:
            bm.faces.new((e.verts[0], e.verts[1], heart))
    bm.to_mesh(o.data)
    bm.free()


parts = []
for o in [o for o in bpy.data.objects if o.type == 'MESH']:
    for m in list(o.modifiers):
        o.modifiers.remove(m)
    if o.name == 'BONES_HEAD':
        close(o)
    if o.name == 'BONES_SPINE':
        d = o.modifiers.new('thin', 'DECIMATE')
        d.ratio = SPINE / sum(len(p.vertices) - 2 for p in o.data.polygons)
        bpy.context.view_layer.objects.active = o
        o.select_set(True)
        bpy.ops.object.modifier_apply(modifier='thin')
        o.select_set(False)
    names = [g.name for g in o.vertex_groups]
    plain = lambda n: f'TOE.{n[-1]}' if n.startswith('TOE_') else n
    of = []
    for v in o.data.vertices:
        on = sorted(((g.weight, plain(names[g.group])) for g in v.groups if plain(names[g.group]) in moves), reverse=True)
        of.append(on[0][1] if on else None)
    # Each piece of bone is one thing, so it goes whole with whatever most of it is on.
    parent = list(range(len(of)))

    def root(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for e in o.data.edges:
        parent[root(e.vertices[0])] = root(e.vertices[1])
    votes = {}
    for i, g in enumerate(of):
        if g:
            votes.setdefault(root(i), {}).setdefault(g, 0)
            votes[root(i)][g] += 1
    kinds = {r: sorted(v.items(), key=lambda x: -x[1]) for r, v in votes.items()}
    for r, v in kinds.items():
        if len(v) > 1:
            print(o.name, 'a piece on several', v[:4])
    world = o.matrix_world.copy()
    for i, v in enumerate(o.data.vertices):
        g = of[i] or kinds[root(i)][0][0]
        if kinds[root(i)][0][1] > 0.8 * sum(n for _, n in kinds[root(i)]):
            g = kinds[root(i)][0][0]
        of[i] = moves[g][1]
        v.co = moved(g, turn(world @ v.co))
    o.matrix_world = Matrix()
    o.vertex_groups.clear()
    for n in set(of):
        o.vertex_groups.new(name=n).add([i for i, g in enumerate(of) if g == n], 1, 'REPLACE')
    parts.append(o)

for o in list(bpy.data.objects):
    if o not in parts:
        bpy.data.objects.remove(o)
for o in parts:
    o.select_set(True)
body = parts[0]
bpy.context.view_layer.objects.active = body
bpy.ops.object.join()
while body.data.uv_layers:
    body.data.uv_layers.remove(body.data.uv_layers[0])
body.data.uv_layers.new(name='page')
bpy.ops.object.mode_set(mode='EDIT')
bpy.ops.mesh.select_all(action='SELECT')
bpy.ops.mesh.quads_convert_to_tris()
bpy.ops.mesh.normals_make_consistent(inside=False)
bpy.ops.uv.smart_project(angle_limit=1.2, island_margin=0.003)
bpy.ops.object.mode_set(mode='OBJECT')
body.data.shade_smooth_by_angle(angle=0.9) if hasattr(body.data, 'shade_smooth_by_angle') else bpy.ops.object.shade_smooth()

image = bpy.data.images.new('shade', SIZE, SIZE)
material = bpy.data.materials.new('shade')
material.use_nodes = True
node = material.node_tree.nodes.new('ShaderNodeTexImage')
node.image = image
material.node_tree.nodes.active = node
body.data.materials.clear()
body.data.materials.append(material)
scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = 48
scene.world = bpy.data.worlds.new('plain')
scene.world.light_settings.distance = 0.12
scene.render.bake.margin = 4
bpy.ops.object.bake(type='AO')
image.filepath_raw = out_shade
image.file_format = 'PNG'
image.save()


def arrays(o):
    m = o.data
    names = [g.name for g in o.vertex_groups]
    of = [names[max(v.groups, key=lambda g: g.weight).group] for v in m.vertices]
    out = {'position': [], 'normal': [], 'uv': [], 'joint': [], 'index': []}
    seen = {}
    uvs, normals = m.uv_layers[0].data, m.corner_normals
    for p in m.polygons:
        for li in p.loop_indices:
            vi = m.loops[li].vertex_index
            uv = tuple(round(c, 5) for c in uvs[li].uv)
            n = tuple(round(c, 2) for c in normals[li].vector)
            key = (vi, uv, n)
            if key not in seen:
                seen[key] = len(out['joint'])
                out['position'] += list(m.vertices[vi].co)
                out['normal'] += list(normals[li].vector)
                out['uv'] += [uv[0], 1 - uv[1]]
                out['joint'].append(of[vi])
            out['index'].append(seen[key])
    print(o.name, len(out['index']) // 3, 'triangles', len(out['joint']), 'corners')
    return out


result = {'body': arrays(body)}
thin = body.modifiers.new('thin', 'DECIMATE')
thin.ratio = OUTLINE / len(body.data.polygons)
bpy.ops.object.modifier_apply(modifier='thin')
result['outline'] = arrays(body)
json.dump(result, open(out_json, 'w'))
