"""Every static mesh under a pack's folder as kit data: its family (folder),
bounds about its pivot, sockets, material slots, LODs, triangles, Nanite and
collision, so a modular pack can be laid out anew rather than only as its
demo level has it. Unreal editor Python, as a commandlet. Unreal's frame:
centimetres, x forward, y right, z up.

RENTEARTH_KIT_ROOT   folder to read (default /Game/Space_cantina/Meshes)
RENTEARTH_KIT_OUT    the kit.json to write
"""
import json
import os

import unreal

ROOT = os.environ.get("RENTEARTH_KIT_ROOT", "/Game/Space_cantina/Meshes")
OUT = os.environ["RENTEARTH_KIT_OUT"]
TAG = "RENTEARTH_KIT"


def vec(v):
    return [round(v.x, 3), round(v.y, 3), round(v.z, 3)]


def field(fn, default=None):
    try:
        return fn()
    except Exception:
        return default


def describe(mesh, package, meshes):
    box = mesh.get_bounding_box()
    lods = field(mesh.get_num_lods, 0) or field(lambda: meshes.get_lod_count(mesh), 0)
    sockets = []
    for socket in field(lambda: mesh.get_editor_property("sockets"), []) or []:
        sockets.append({
            "name": str(socket.get_editor_property("socket_name")),
            "at": vec(socket.get_editor_property("relative_location")),
            "turn": vec(socket.get_editor_property("relative_rotation")),
            "scale": vec(socket.get_editor_property("relative_scale")),
        })
    slots = []
    for slot in field(lambda: mesh.get_editor_property("static_materials"), []) or []:
        material = slot.get_editor_property("material_interface")
        slots.append({
            "slot": str(slot.get_editor_property("material_slot_name")),
            "material": material.get_path_name().split(".")[0] if material else None,
        })
    nanite = field(lambda: mesh.get_editor_property("nanite_settings").get_editor_property("enabled"), False)
    rel = package[len(ROOT):].strip("/")
    return {
        "family": rel.split("/")[0] if "/" in rel else "",
        "min": vec(box.min),
        "max": vec(box.max),
        "size": vec(box.max - box.min),
        "sockets": sockets,
        "materials": slots,
        "lods": lods,
        "triangles": [field(lambda lod=lod: mesh.get_num_triangles(lod), 0) for lod in range(lods)],
        "nanite": bool(nanite),
        "simple_collision": field(lambda: meshes.get_simple_collision_count(mesh), None),
        "collision": str(field(lambda: mesh.get_editor_property("body_setup").get_editor_property("collision_trace_flag"), "")),
    }


def run():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    meshes = unreal.get_editor_subsystem(unreal.StaticMeshEditorSubsystem)
    kit, failed = {}, []
    for d in registry.get_assets_by_path(ROOT, recursive=True):
        if str(d.asset_class_path.asset_name) != "StaticMesh":
            continue
        package = str(d.package_name)
        try:
            kit[package] = describe(unreal.load_asset(package), package, meshes)
        except Exception as error:
            failed.append(package)
            unreal.log_warning(f"{TAG} failed {package}: {error}")
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as out:
        json.dump({"root": ROOT, "frame": "unreal cm, x forward, y right, z up", "meshes": kit}, out, indent=1, sort_keys=True)
    unreal.log(f"{TAG} meshes {len(kit)}, failed {len(failed)}")
    unreal.log(f"{TAG} exit {0 if not failed else 1}")


run()
