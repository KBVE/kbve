# The Unreal half of flowers.mjs, run headless by the editor: each mesh named in FLOWERS as glTF, and each picture as PNG.
import json
import os

import unreal

OUT = os.environ['FLOWERS_OUT']
WANTS = json.loads(os.environ['FLOWERS'])

options = unreal.GLTFExportOptions()
options.set_editor_property('export_uniform_scale', 0.01)
options.set_editor_property('bake_material_inputs', unreal.GLTFMaterialBakeMode.DISABLED)
for path in WANTS['meshes']:
    name = path.split('/')[-1]
    unreal.GLTFExporter.export_to_gltf(unreal.load_asset('%s.%s' % (path, name)), os.path.join(OUT, name + '.glb'), options, set())
for path in WANTS['pictures']:
    name = path.split('/')[-1]
    t = unreal.AssetExportTask()
    t.object, t.filename = unreal.load_asset('%s.%s' % (path, name)), os.path.join(OUT, name + '.png')
    t.automated, t.prompt, t.exporter = True, False, unreal.TextureExporterPNG()
    unreal.Exporter.run_asset_export_task(t)
