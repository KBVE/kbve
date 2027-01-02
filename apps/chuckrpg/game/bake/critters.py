# The Blender half of critters.mjs. All one does is on one track, which is cut here as 3DRT's own list of it says.
import math
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix

sys.path.insert(0, str(Path(__file__).parent))
from fewer import fewer, only

folder, which, picture, out_glb, out_page = sys.argv[sys.argv.index('--') + 1:]
#: The frames of what every bird does, on the ground and in the air.
AIR = {'fly': (320, 350), 'glide': (360, 420)}
LAND = {'idle': (10, 70), 'look': (80, 180), 'eat': (180, 240), 'walk': (250, 280), 'rise': (300, 320), 'land': (420, 450)}
#: How many times its size in the file, the frames of what it does, and which of that are gaits.
ANIMALS = {
    'eagle': (1.15, AIR, ()),
    'swallow': (1.4, AIR, ()),
    'sparrow': (1.4, AIR | LAND, ()),
    'duck': (1.3, AIR | LAND, ('walk',)),
    'seagul': (1.35, AIR | LAND, ('walk',)),
    'storkl': (1, AIR | LAND, ('walk',)),
    'butterfly': (1, {'sit': (10, 100), 'fly': (110, 140)}, ()),
    # The first half of its beat is held still.
    'bat': (0.6, {'hang': (10, 70), 'fly': (335, 350), 'glide': (360, 420), 'die': (450, 520)}, ()),
    'spider': (5, {'idle': (10, 160), 'rear': (1420, 1460), 'walk': (900, 940), 'run': (1010, 1030), 'bite': (1260, 1300), 'die': (1170, 1250)}, ('walk', 'run')),
}
SCALE, CUTS, GAITS = ANIMALS[which]

bpy.ops.wm.open_mainfile(filepath=f'{folder}/{which}_anim_blender.Blend', load_ui=False, use_scripts=False)
scene = bpy.context.scene
rig = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
body = next(o for o in bpy.data.objects if o.type == 'MESH')
# Some are saved hidden, and would not be moved.
rig.hide_viewport = False
rig.hide_set(False)
page = bpy.data.images.load(f'{folder}/{picture}.tga')
# Saved as it is, it would only be copied.
page.pixels[0] = page.pixels[0]
page.filepath_raw = out_page
page.file_format = 'PNG'
page.save()

poses = {}
for name, (a, b) in CUTS.items():
    poses[name] = []
    for f in range(a, b + 1):
        scene.frame_set(f)
        poses[name].append([p.matrix_basis.copy() for p in rig.pose.bones])
rig.animation_data_clear()
for a in list(bpy.data.actions):
    bpy.data.actions.remove(a)

# It looks along x there, and along z here.
turned = Matrix.Rotation(-math.pi / 2, 4, 'Z') @ Matrix.Scale(SCALE, 4)
places = {o: o.matrix_world.copy() for o in (rig, body)}
for o, place in places.items():
    o.parent = None
    o.matrix_world = turned @ place
for o in list(bpy.data.objects):
    if o not in (rig, body):
        bpy.data.objects.remove(o)
scene.render.fps = 30
for name, frames in poses.items():
    rig.animation_data_create().action = bpy.data.actions.new(f'cut {name}')
    tips = []
    for f, pose in enumerate(frames, 1):
        for p, m in zip(rig.pose.bones, pose):
            p.rotation_mode = 'QUATERNION'
            p.matrix_basis = m
            p.keyframe_insert('location', frame=f)
            p.keyframe_insert('rotation_quaternion', frame=f)
        if name in GAITS:
            scene.frame_set(f)
            seen = body.evaluated_get(bpy.context.evaluated_depsgraph_get())
            tips.append([tuple(seen.matrix_world @ v.co) for v in seen.data.vertices])
    if tips:
        # How fast a gait goes: as fast as whatever is on the floor goes back under it.
        at = np.array(tips)
        back = np.diff(at[..., 1], axis=0) * scene.render.fps
        down = at[:-1, :, 2] < at[..., 2].min() + 0.02
        print('GAIT', name, f'{np.median(back[down]):.2f} m/s')

body.data.materials.clear()
only(body)
bpy.ops.object.shade_smooth()
used = {body.vertex_groups[g.group].name for v in body.data.vertices for g in v.groups if g.weight > 0}
fewer(rig, body, {f'cut {n}': n for n in CUTS}, len(used), sorted(used), (), which, out_glb)
