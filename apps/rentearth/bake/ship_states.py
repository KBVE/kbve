"""What a ship blueprint's other state adds that its baked level has not: the
meshes only the flying ship carries (the Spaceship Kit's reactor gas), each
written as a glTF, and the textures their materials sample, as PNG. Unreal
editor Python, run as city_export.py is (the glTF exporter needs a renderer).

RENTEARTH_STATES_MESHES   comma-separated StaticMesh packages to write
RENTEARTH_STATES_TEXTURES comma-separated Texture packages to write
RENTEARTH_STATES_OUT      folder to write them in
"""
import os

import unreal

OUT = os.environ["RENTEARTH_STATES_OUT"]
TAG = "RENTEARTH_STATES"


def log(*parts):
    print(TAG, *parts)


def listed(name):
    return [p for p in os.environ.get(name, "").split(",") if p]


def run():
    os.makedirs(OUT, exist_ok=True)
    opts = unreal.GLTFExportOptions()
    for prop, value in (
        ("export_vertex_colors", False),
        ("export_lights", False),
        ("export_cameras", False),
        ("export_unlit_materials", True),
        ("export_emissive_strength", True),
        ("bake_material_inputs", unreal.GLTFMaterialBakeMode.DISABLED),
        ("texture_image_format", unreal.GLTFTextureImageFormat.NONE),
    ):
        opts.set_editor_property(prop, value)
    for package in listed("RENTEARTH_STATES_MESHES"):
        mesh = unreal.load_asset(package)
        path = os.path.join(OUT, os.path.basename(package).lower() + ".gltf")
        result = unreal.GLTFExporter.export_to_gltf(mesh, path, opts, set())
        ok = result[0] if isinstance(result, tuple) else result
        log("mesh", package, bool(ok) and os.path.exists(path))
    for package in listed("RENTEARTH_STATES_TEXTURES"):
        texture = unreal.load_asset(package)
        path = os.path.join(OUT, os.path.basename(package) + ".png")
        task = unreal.AssetExportTask()
        for k, v in (("object", texture), ("filename", path), ("automated", True), ("prompt", False), ("replace_identical", True)):
            task.set_editor_property(k, v)
        log("texture", package, unreal.Exporter.run_asset_export_task(task) and os.path.exists(path))
    log("exit 0")


try:
    run()
except Exception as e:
    log("failed", repr(e))
