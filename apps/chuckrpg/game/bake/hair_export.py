# The Unreal half of hair.mjs, run by a 5.9 editor on an empty project, drawing offscreen: the cards of some of the MetaHuman
# library's grooms, each at every detail it has, with the pictures they are drawn with, and the head they were combed on.
import json
import os

import unreal

OUT = os.environ['HAIR_OUT']
HOME = '/MetaHumanCharacter/Optional/Grooms/GroomAssets'
HEAD = '/MetaHumanCharacter/Face/SKM_Face'
STYLES = os.environ['HAIR_STYLES'].split(',')
os.makedirs(os.path.join(OUT, 'pictures'), exist_ok=True)


def picture(texture):
    name = str(texture.get_name())
    if not os.path.exists(os.path.join(OUT, 'pictures', name + '.tga')):
        t = unreal.AssetExportTask()
        t.object, t.filename = texture, os.path.join(OUT, 'pictures', name + '.tga')
        t.automated, t.prompt = True, False
        unreal.Exporter.run_asset_export_task(t)
    return name


def glb(mesh, name):
    unreal.GLTFExporter.export_to_gltf(mesh, os.path.join(OUT, name + '.glb'), unreal.GLTFExportOptions(), set())
    return name


reg = unreal.AssetRegistryHelpers.get_asset_registry()
reg.scan_paths_synchronous([HOME], True)
reg.wait_for_completion()
out = {'styles': {}, 'failed': []}
glb(unreal.load_asset(HEAD), 'head')
for d in reg.get_assets_by_path(HOME, recursive=True):
    if str(d.asset_class_path.asset_name) != 'GroomAsset' or str(d.asset_name) not in STYLES:
        continue
    name = str(d.asset_name)
    out['styles'][name] = []
    for c in d.get_asset().get_editor_property('hair_groups_cards'):
        try:
            mesh = c.get_editor_property('imported_mesh')
            lod, group = c.get_editor_property('lod_index'), c.get_editor_property('group_index')
            pictures = [picture(t) if t else None for t in c.get_editor_property('textures').get_editor_property('textures')]
            out['styles'][name].append({'mesh': glb(mesh, '%s.%d.%d' % (name, group, lod)) if mesh else None, 'lod': lod, 'group': group, 'pictures': pictures})
        except Exception as e:
            out['failed'].append([name, str(e)])
    with open(os.path.join(OUT, 'hair.json'), 'w') as f:
        json.dump(out, f, indent=1)
unreal.SystemLibrary.quit_editor()
