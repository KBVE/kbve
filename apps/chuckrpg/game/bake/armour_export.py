# The Unreal half of armour.mjs, run by the editor on Moore's RPG Template, drawing offscreen: each piece the women's MetaHuman
# wears, whole as glTF, whose weights are torn, and as FBX, whose are not but which leaves out what the cloth moves; her body too.
import json
import os
import re

import unreal

OUT = os.environ['ARMOUR_OUT']
HOME = '/Game/MRPGT/SkeletalMeshes/Humans/Female_A'
BODY = '/Game/MRPGT/DemoContent/Metahumans/MHVivian/Body/SKM_MHVivian_BodyMesh'

os.makedirs(os.path.join(OUT, 'pictures'), exist_ok=True)
look = unreal.MaterialEditingLibrary
seen = {}


def picture(texture):
    name = str(texture.get_name())
    # One-channel masks will not go out as TGA.
    for ext in ('tga', 'png'):
        if name in seen:
            break
        t = unreal.AssetExportTask()
        t.object, t.filename = texture, os.path.join(OUT, 'pictures', name + '.' + ext)
        t.automated, t.prompt = True, False
        if unreal.Exporter.run_asset_export_task(t):
            seen[name] = name + '.' + ext
    return seen.get(name)


fbx = unreal.FbxExportOption()
fbx.level_of_detail = False
fbx.collision = False


def weighed(mesh, name):
    t = unreal.AssetExportTask()
    t.object, t.filename = mesh, os.path.join(OUT, name + '.fbx')
    t.automated, t.prompt, t.options = True, False, fbx
    return unreal.Exporter.run_asset_export_task(t)


def described(mi):
    out = {'material': str(mi.get_name()) if mi else None, 'textures': {}, 'vectors': {}, 'scalars': {}}
    if isinstance(mi, unreal.MaterialInstance):
        for p in look.get_texture_parameter_names(mi):
            t = look.get_material_instance_texture_parameter_value(mi, p)
            if t:
                out['textures'][str(p)] = picture(t)
        for p in look.get_vector_parameter_names(mi):
            v = look.get_material_instance_vector_parameter_value(mi, p)
            out['vectors'][str(p)] = [v.r, v.g, v.b, v.a]
        for p in look.get_scalar_parameter_names(mi):
            out['scalars'][str(p)] = look.get_material_instance_scalar_parameter_value(mi, p)
    return out


reg = unreal.AssetRegistryHelpers.get_asset_registry()
weighed(unreal.load_asset(BODY), 'body')
pieces = {}
for d in reg.get_assets_by_path(HOME, recursive=True):
    name = str(d.asset_name)
    if str(d.asset_class_path.asset_name) != 'SkeletalMesh' or not name.startswith('SKM_') or '_MH' not in name:
        continue
    mesh = d.get_asset()
    unreal.GLTFExporter.export_to_gltf(mesh, os.path.join(OUT, name + '.glb'), unreal.GLTFExportOptions(), set())
    ok = weighed(mesh, name)
    slots = [dict(described(m.material_interface), slot=str(m.material_slot_name)) for m in mesh.get_editor_property('materials')]
    pieces[name] = {'path': str(d.package_name), 'slots': slots}
    unreal.log('ARMOUR %s %s' % (name, ok))
# The men's plate comes blackened and green, on the same pictures as the women's.
dyes = {}
for d in reg.get_assets_by_path('/Game/MRPGT', recursive=True):
    name = str(d.asset_name)
    if str(d.asset_class_path.asset_name) == 'MaterialInstanceConstant' and re.match(r'MI_(Plate|Barbute|Gauntlets|Sabatons).*_(Black|Green)$', name):
        dyes[name] = described(d.get_asset())
with open(os.path.join(OUT, 'pieces.json'), 'w') as f:
    json.dump({'pieces': pieces, 'dyes': dyes}, f, indent=1)
unreal.SystemLibrary.quit_editor()
