# Has a rigged animal make do with few bones: those are kept that move the rest best, by how far wrong the skin would lie over all its clips, and each clip is written again for them.
import bpy
import numpy as np
from mathutils import Matrix


def only(*objects):
    for o in bpy.data.objects:
        o.select_set(o in objects)
    bpy.context.view_layer.objects.active = objects[-1]


def count(o):
    return sum(len(p.vertices) - 2 for p in o.data.polygons)


def thin(o, triangles, spares=None):
    """What is in the group `spares` keeps more of its corners than the rest."""
    m = o.modifiers.new('thin', 'DECIMATE')
    if spares:
        m.vertex_group, m.invert_vertex_group, m.vertex_group_factor = spares, True, 8
    m.ratio = triangles / count(o)
    only(o)
    bpy.ops.object.modifier_move_to_index(modifier='thin', index=0)
    bpy.ops.object.modifier_apply(modifier='thin')


def fewer(rig, body, clips, most, always, parts, name, out):
    """Writes `body` on `most` bones of `rig`, `always` among them, with `clips` by their new names. `parts` are told of by how far off they come."""
    scene = bpy.context.scene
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
    for old in clips:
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
    kept = [bones.index(b) for b in always]
    while len(kept) < most:
        best = wrong[:, kept].min(1)
        kept.append(int(np.argmin([np.minimum(best, wrong[:, k]).sum() for k in range(len(bones))])))
    stands = [kept[i] for i in wrong[:, kept].argmin(1)]
    folded = np.zeros_like(weight)
    for j, k in enumerate(stands):
        folded[:, k] += weight[:, j]
    folded[np.arange(len(folded))[:, None], np.argsort(-folded, 1)[:, 4:]] = 0
    folded /= folded.sum(1, keepdims=True)
    full = np.einsum('vk,fkab,vb->fva', weight, some[:, :, :3], skin)
    less = np.einsum('vk,fkab,vb->fva', folded, some[:, :, :3], skin)
    off = np.linalg.norm(full - less, axis=-1) * 1000 * rig.matrix_world.to_scale().x
    print('MOVES', *(f'{n} {off[:, weight[:, [n in b for b in bones]].sum(1) > 0.5].max():.1f}' for n in parts), 'mm at most;', f'{off.mean():.2f} mm off on average, {np.percentile(off, 99):.2f} at the 99th', 'of', len(bones), 'bones')

    kept = [bones[k] for k in kept]
    new = bpy.data.objects.new(name, bpy.data.armatures.new(name))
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
    for old, clip in clips.items():
        first, frames = spans[old]
        action = bpy.data.actions.new(clip)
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
        for v, w in enumerate(folded[:, bones.index(n)]):
            if w > 0:
                g.add([v], w, 'REPLACE')
    place = body.matrix_world.copy()
    body.parent = new
    body.matrix_world = place
    next(m for m in body.modifiers if m.type == 'ARMATURE').object = new
    bpy.data.objects.remove(rig)
    for a in list(bpy.data.actions):
        if a.name not in clips.values():
            bpy.data.actions.remove(a)
    scene.frame_set(1)
    bpy.ops.export_scene.gltf(filepath=out, export_format='GLB', export_animation_mode='ACTIONS', export_force_sampling=True, export_optimize_animation_size=False, export_yup=True, export_materials='NONE', export_tangents=False)
    print('BAKED', count(body), 'triangles', len(kept), 'bones:', ' '.join(kept))
