"""Every texture under a pack's folder written out at full size, the folders
mirroring its /Game paths, with textures.json saying what each one is (size,
sRGB, compression, the file). Unreal editor Python, as a commandlet.

RENTEARTH_TEX_ROOT   folder to read (default /Game/Spaceship_Kit)
RENTEARTH_TEX_OUT    folder to write
RENTEARTH_TEX_ONLY   comma-separated texture packages, to write just those
"""
import json
import os

import unreal

ROOT = os.environ.get("RENTEARTH_TEX_ROOT", "/Game/Spaceship_Kit")
OUT = os.environ["RENTEARTH_TEX_OUT"]
TAG = "RENTEARTH_TEX"
ONLY = {p for p in os.environ.get("RENTEARTH_TEX_ONLY", "").split(",") if p}
KINDS = {"Texture2D", "TextureCube", "TextureRenderTarget2D", "Texture2DArray", "VolumeTexture"}


def export(texture, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    task = unreal.AssetExportTask()
    task.set_editor_property("object", texture)
    task.set_editor_property("filename", path)
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    return unreal.Exporter.run_asset_export_task(task) and os.path.exists(path)


def run():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    index, failed = {}, []
    for d in registry.get_assets_by_path(ROOT, recursive=True):
        kind, package = str(d.asset_class_path.asset_name), str(d.package_name)
        if kind not in KINDS or (ONLY and package not in ONLY):
            continue
        texture = unreal.load_asset(package)
        rel = package[len("/Game/"):]
        written = None
        for ext in (".png", ".exr", ".tga", ".hdr", ".dds"):
            if export(texture, os.path.join(OUT, rel + ext)):
                written = rel + ext
                break
        if not written:
            failed.append(package)
            continue
        rec = {"file": written, "class": kind}
        for p in ("srgb", "compression_settings", "lod_group", "address_x", "address_y"):
            try:
                rec[p] = str(texture.get_editor_property(p))
            except Exception:
                pass
        try:
            rec["size"] = [texture.blueprint_get_size_x(), texture.blueprint_get_size_y()]
        except Exception:
            pass
        index[package] = rec
    with open(os.path.join(OUT, "textures.json"), "w") as f:
        json.dump({"root": ROOT, "textures": index, "failed": failed}, f, indent=1)
    print(TAG, "textures", len(index), "failed", len(failed), failed[:10])
    print(TAG, "exit 0")


try:
    run()
except Exception as e:
    print(TAG, "failed", repr(e))
