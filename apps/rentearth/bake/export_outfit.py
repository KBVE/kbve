"""Export an outfit's raw parts from Unreal for the source store: Unreal
editor Python, run by export_outfit.sh.

An outfit package (.mhpkg) brings skinned meshes on the MetaHuman body
skeleton, the body they were modelled on, and their textures. They go out as
they are, fitted to nobody: fitting an outfit in MetaHuman Creator bakes it to
one character, and every character and outfit pair would want Unreal again.
Each skeletal mesh under the folders is one FBX with its LODs, every texture
one PNG, and outfit.json says which textures each material slot uses.

RENTEARTH_OUTFIT_OUT      folder on disk
RENTEARTH_OUTFIT_FOLDERS  comma-separated content folders
"""
import json
import os

import unreal

OUT = os.environ["RENTEARTH_OUTFIT_OUT"]
FOLDERS = [f for f in os.environ["RENTEARTH_OUTFIT_FOLDERS"].split(",") if f]
TAG = "RENTEARTH_OUTFIT"


def log(*parts):
    print(TAG, *parts)


def write(obj, path, options=None):
    task = unreal.AssetExportTask()
    task.set_editor_property("object", obj)
    task.set_editor_property("filename", path)
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    if options:
        task.set_editor_property("options", options)
    ok = unreal.Exporter.run_asset_export_task(task)
    log("wrote", os.path.basename(path), ok, os.path.getsize(path) if os.path.exists(path) else 0)
    return ok


def used(material):
    """A material's textures by parameter name where it has them, else by
    the texture's own."""
    found = {}
    if isinstance(material, unreal.MaterialInstance):
        for value in material.get_editor_property("texture_parameter_values"):
            texture = value.get_editor_property("parameter_value")
            if texture:
                found[str(value.get_editor_property("parameter_info").get_editor_property("name"))] = texture
        material = material.get_base_material()
    if material:
        for texture in unreal.MaterialEditingLibrary.get_used_textures(material):
            if texture and texture not in found.values():
                found[texture.get_name()] = texture
    return found


def export():
    os.makedirs(os.path.join(OUT, "textures"), exist_ok=True)
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    options = unreal.FbxExportOption()
    for prop, value in (("level_of_detail", True), ("export_morph_targets", True), ("vertex_color", True)):
        options.set_editor_property(prop, value)
    listed = {"folders": FOLDERS, "meshes": {}, "textures": []}
    written = {}

    def texture(asset):
        name = asset.get_name() + ".png"
        if name not in written:
            written[name] = write(asset, os.path.join(OUT, "textures", name))
        return name if written[name] else None

    for folder in FOLDERS:
        for data in registry.get_assets_by_path(folder, recursive=True):
            asset = data.get_asset()
            if isinstance(asset, unreal.SkeletalMesh):
                name = asset.get_name()
                slots = {}
                for entry in asset.get_editor_property("materials"):
                    slot = str(entry.get_editor_property("material_slot_name"))
                    material = entry.get_editor_property("material_interface")
                    maps = {param: texture(t) for param, t in used(material).items()}
                    slots[slot] = {"material": material.get_name() if material else None, "maps": maps}
                ok = write(asset, os.path.join(OUT, name + ".fbx"), options)
                listed["meshes"][name] = {"fbx": name + ".fbx" if ok else None, "path": str(data.package_name), "slots": slots}
            elif isinstance(asset, unreal.Texture2D):
                # Some belong to no slot: the map of the body's faces an
                # outfit hides is read by Creator, not by a material.
                file = texture(asset)
                if file:
                    listed["textures"].append(file)
    listed["textures"] = sorted(set(listed["textures"]))
    with open(os.path.join(OUT, "outfit.json"), "w") as f:
        json.dump(listed, f, indent=1)
    log("meshes", sorted(listed["meshes"]), "textures", len(listed["textures"]))


try:
    export()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
unreal.SystemLibrary.quit_editor()
