# The Unreal half of horse.mjs, run headless by the editor on Moore's RPG Template: the horse, its clips as FBX.
import json
import os

import unreal

OUT = os.environ['HORSE_OUT']
HORSE = '/Game/MRPGT/SkeletalMeshes/Horse/SKM_Horse_A.SKM_Horse_A'
CLIPS = '/Game/MRPGT/Animation/AnimationSequences/Horse'

os.makedirs(os.path.join(OUT, 'clips'), exist_ok=True)
# The FBX exporter needs a renderer for a mesh, which there is not here; glTF does not.
ok = unreal.GLTFExporter.export_to_gltf(unreal.load_asset(HORSE), os.path.join(OUT, 'horse.glb'), unreal.GLTFExportOptions(), set())
unreal.log('HORSE body %s' % ok)
tack = unreal.load_asset('/Game/MRPGT/SkeletalMeshes/Horse/SKM_Horse_Tack_A.SKM_Horse_Tack_A')
unreal.log('HORSE tack %s' % unreal.GLTFExporter.export_to_gltf(tack, os.path.join(OUT, 'tack.glb'), unreal.GLTFExportOptions(), set()))
look = unreal.MaterialEditingLibrary


def picture(texture, name):
    t = unreal.AssetExportTask()
    t.object, t.filename = texture, os.path.join(OUT, name + '.tga')
    t.automated, t.prompt = True, False
    unreal.log('HORSE %s %s' % (name, unreal.Exporter.run_asset_export_task(t)))


def relief(mi, name):
    """A material's normal and metallic maps, which horse.mjs lays on its picture."""
    for p in look.get_texture_parameter_names(mi):
        kind = 'normal' if 'normal' in str(p).lower() else 'metal' if 'metal' in str(p).lower() else None
        texture = kind and look.get_material_instance_texture_parameter_value(mi, p)
        # Where there is none the template puts a noise or a plain white, which is no map.
        if texture and kind in texture.get_name().lower():
            picture(texture, '%s_%s' % (name, kind))


picture(unreal.load_asset('/Game/MRPGT/Textures/T_Horse_A_BaseColor.T_Horse_A_BaseColor'), 'skin')
relief(next(s.material_interface for s in unreal.load_asset(HORSE).get_editor_property('materials') if s.material_interface.get_name() == 'M_Horse_A'), 'skin')
# The mane, tail and forelock are cards cut out by the hair material's alpha, darker toward their roots.
hair = unreal.load_asset('/Game/MRPGT/Materials/MaterialInstances/M_Horse_Hair_A.M_Horse_Hair_A')
for name, parameter in (('hair_alpha', 'Alpha'), ('hair_root', 'Root'), ('hair_id', 'Unique_Hair_Value'), ('hair_depth', 'Depth')):
    picture(look.get_material_instance_texture_parameter_value(hair, parameter), name)
# Each slot of the tack wears its own picture, tinted as its material says.
slots = []
for i, m in enumerate(tack.get_editor_property('materials')):
    mi = m.material_interface
    tint = look.get_material_instance_vector_parameter_value(mi, 'Color Tint') if 'Color Tint' in [str(p) for p in look.get_vector_parameter_names(mi)] else unreal.LinearColor(1, 1, 1, 1)
    picture(look.get_material_instance_texture_parameter_value(mi, 'Albedo'), 'slot%d' % i)
    relief(mi, 'slot%d' % i)
    slots.append({'name': str(mi.get_name()), 'tint': [tint.r, tint.g, tint.b]})
with open(os.path.join(OUT, 'tack.json'), 'w') as f:
    json.dump(slots, f)
fbx = unreal.FbxExportOption()
fbx.level_of_detail = False
for d in unreal.AssetRegistryHelpers.get_asset_registry().get_assets_by_path(CLIPS, recursive=True):
    t = unreal.AssetExportTask()
    t.object = d.get_asset()
    t.filename = os.path.join(OUT, 'clips', str(d.asset_name) + '.fbx')
    t.automated, t.prompt, t.options = True, False, fbx
    unreal.log('HORSE clip %s %s' % (d.asset_name, unreal.Exporter.run_asset_export_task(t)))
