# The Unreal half of wolf.mjs, run headless by the editor on Moore's RPG Template: the wolf, its skin and its clips as glTF.
import os

import unreal

OUT = os.environ['WOLF_OUT']
HOME = '/Game/MRPGT/SkeletalMeshes/Wolf/'
VARIETY = '/Game/MRPGT/DemoContent/AnimalVarietyPack/Wolf/'
CLIPS = ['Walk', 'Run', 'IdleBreathe', 'IdleLookAround', 'IdleAggressive', 'Bite', 'RunBite', 'JumpBite', 'GetHitFront', 'GetHitLeft', 'GetHitRight', 'Death', 'Howl', 'GoToRest', 'Rest', 'Sleep', 'RestToGoBackUp']

os.makedirs(os.path.join(OUT, 'clips'), exist_ok=True)
ok = unreal.GLTFExporter.export_to_gltf(unreal.load_asset(HOME + 'Meshes/SKM_Wolf.SKM_Wolf'), os.path.join(OUT, 'wolf.glb'), unreal.GLTFExportOptions(), set())
unreal.log('WOLF body %s' % ok)
for home, name in ((HOME, 'T_Wolf_BaseColorAlpha'), (HOME, 'T_Wolf_OcclusionRoughnessMetallic'), (HOME, 'T_Wolf_Nml'), (VARIETY, 'T_WolfArctic_BaseColorAlpha'), (VARIETY, 'T_WolfDark_BaseColorAlpha')):
    t = unreal.AssetExportTask()
    t.object, t.filename = unreal.load_asset(home + 'Textures/%s.%s' % (name, name)), os.path.join(OUT, name + '.tga')
    t.automated, t.prompt = True, False
    unreal.log('WOLF %s %s' % (name, unreal.Exporter.run_asset_export_task(t)))
for name in CLIPS:
    clip = unreal.load_asset(HOME + 'Animations/ANIM_Wolf_%s.ANIM_Wolf_%s' % (name, name))
    ok = unreal.GLTFExporter.export_to_gltf(clip, os.path.join(OUT, 'clips', name + '.glb'), unreal.GLTFExportOptions(), set())
    unreal.log('WOLF clip %s %s' % (name, ok))
