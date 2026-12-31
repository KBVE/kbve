# Blender's half of armour.mjs: each FBX the editor made, as glTF with four weights a corner.
import glob
import os
import sys

import bpy

source = sys.argv[sys.argv.index('--') + 1]
for fbx in sorted(glob.glob(os.path.join(source, '*.fbx'))):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    try:
        bpy.ops.import_scene.fbx(filepath=fbx, ignore_leaf_bones=False)
    except RuntimeError as e:
        print('SKIPPED', fbx, e)
        continue
    bpy.ops.export_scene.gltf(filepath=fbx[:-4] + '.weights.glb', export_format='GLB', export_skins=True, export_animations=False, export_materials='NONE', export_yup=True)
