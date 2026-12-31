"""Every material instance's effective parameters (its own and those it
inherits, defaults included) and each base material's parameter names:
what material_extract.py's graph walk misses inside material functions.
Unreal editor Python, as a commandlet.

RENTEARTH_PARAMS_ROOT   folder to read (default /Game/Spaceship_Kit)
RENTEARTH_PARAMS_OUT    the json file
"""
import json
import os

import unreal

ROOT = os.environ.get("RENTEARTH_PARAMS_ROOT", "/Game/Spaceship_Kit")
OUT = os.environ["RENTEARTH_PARAMS_OUT"]
L = unreal.MaterialEditingLibrary


def colour(c):
    return [c.r, c.g, c.b, c.a]


def path(obj):
    return obj.get_path_name().split(".")[0] if obj else None


def base(m):
    while isinstance(m, unreal.MaterialInstance):
        m = m.get_editor_property("parent")
    return m


def run():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    instances, materials = {}, {}
    for d in registry.get_assets_by_path(ROOT, recursive=True):
        kind, package = str(d.asset_class_path.asset_name), str(d.package_name)
        if kind == "Material":
            m = unreal.load_asset(package)
            materials[package] = {
                "scalars": [str(n) for n in L.get_scalar_parameter_names(m)],
                "vectors": [str(n) for n in L.get_vector_parameter_names(m)],
                "textures": [str(n) for n in L.get_texture_parameter_names(m)],
                "switches": [str(n) for n in L.get_static_switch_parameter_names(m)],
            }
        elif kind == "MaterialInstanceConstant":
            mi = unreal.load_asset(package)
            instances[package] = {
                "base": path(base(mi)),
                "parent": path(mi.get_editor_property("parent")),
                "scalars": {str(n): L.get_material_instance_scalar_parameter_value(mi, n) for n in L.get_scalar_parameter_names(mi)},
                "vectors": {str(n): colour(L.get_material_instance_vector_parameter_value(mi, n)) for n in L.get_vector_parameter_names(mi)},
                "textures": {str(n): path(L.get_material_instance_texture_parameter_value(mi, n)) for n in L.get_texture_parameter_names(mi)},
                "switches": {str(n): L.get_material_instance_static_switch_parameter_value(mi, n) for n in L.get_static_switch_parameter_names(mi)},
            }
    with open(OUT, "w") as f:
        json.dump({"root": ROOT, "materials": materials, "instances": instances}, f, indent=1)
    print("RENTEARTH_PARAMS", len(materials), "materials", len(instances), "instances")
    print("RENTEARTH_PARAMS exit 0")


try:
    run()
except Exception as e:
    print("RENTEARTH_PARAMS failed", repr(e))
