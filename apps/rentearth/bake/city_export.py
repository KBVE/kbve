"""Export a city's pieces from Unreal as glTF, materials baked: editor Python,
run by export_city.sh with a renderer, since baking a material draws it.

Every static mesh under the pack's folder goes out once as its own .glb (its
full detail, materials baked), each of its coarser LODs beside it as
<name>.lod<N>.glb (geometry only: they wear the full detail's materials), and
again for each set of materials a placement in the layout puts over it (a
repainted trim, a floor swapped for another): that variant is a temporary
actor at the origin wearing those materials, so Unreal bakes what the level
shows. Materials are baked flat ("simple"): a material bakes the same on any
mesh, so city_to_game.py can keep each texture once.

RENTEARTH_CITY_RAW     the layout city_layout.py wrote, for the variants
RENTEARTH_CITY_GLTF    folder for the .glb files and pieces.json
RENTEARTH_CITY_ROOT    the pack's folder (default /Game/Mega_City)
RENTEARTH_CITY_BAKE    side of a baked map (default 2048)
RENTEARTH_CITY_ONLY    comma-separated mesh names, to export just those
RENTEARTH_CITY_ACTORS  set: export only the meshes the (filtered) layout places
"""
import json
import os
import sys

import unreal

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from city_export_names import piece_name, variant_name  # noqa: E402

RAW = os.environ["RENTEARTH_CITY_RAW"]
OUT = os.environ["RENTEARTH_CITY_GLTF"]
ROOT = os.environ.get("RENTEARTH_CITY_ROOT", "/Game/Mega_City")
BAKE = int(os.environ.get("RENTEARTH_CITY_BAKE", "2048"))
ONLY = {n for n in os.environ.get("RENTEARTH_CITY_ONLY", "").split(",") if n}
PLACED_ONLY = bool(os.environ.get("RENTEARTH_CITY_ACTORS"))
TAG = "RENTEARTH_CITY"


def log(*parts):
    print(TAG, *parts)


def options(lod=0):
    """Full detail bakes its materials; a coarser LOD is geometry alone, its
    materials taken from the full detail's by city_to_game.py."""
    o = unreal.GLTFExportOptions()
    for prop, value in (
        ("default_level_of_detail", lod),
        ("export_vertex_colors", False),
        ("export_lights", False),
        ("export_cameras", False),
        ("export_unlit_materials", True),
        ("export_emissive_strength", True),
        ("bake_material_inputs", unreal.GLTFMaterialBakeMode.SIMPLE),
        ("texture_image_format", unreal.GLTFTextureImageFormat.PNG),
    ):
        o.set_editor_property(prop, value)
    size = o.get_editor_property("default_material_bake_size")
    for axis in ("x", "y"):
        size.set_editor_property(axis, BAKE)
    o.set_editor_property("default_material_bake_size", size)
    if lod:
        o.set_editor_property("bake_material_inputs", unreal.GLTFMaterialBakeMode.DISABLED)
        o.set_editor_property("texture_image_format", unreal.GLTFTextureImageFormat.NONE)
    return o


def lods_of(mesh):
    """A mesh's LOD count and Unreal's screen size for each: the share of the
    screen's height its bounds fill when that LOD takes over."""
    count = mesh.get_num_lods()
    try:
        sizes = [float(x) for x in unreal.EditorStaticMeshLibrary.get_lod_screen_sizes(mesh)]
    except Exception:
        sizes = []
    return count, sizes[:count]


def export(obj, path, opts, actors=None):
    result = unreal.GLTFExporter.export_to_gltf(obj, path, opts, actors or set())
    ok, messages = result if isinstance(result, tuple) else (result, None)
    if messages is not None:
        for line in list(messages.get_editor_property("errors"))[:4]:
            log("error", os.path.basename(path), str(line)[:200])
    if not ok or not os.path.exists(path):
        raise RuntimeError(f"glTF export failed: {path}")


def run():
    os.makedirs(OUT, exist_ok=True)
    raw = json.load(open(RAW))
    opts = options()
    coarse = {lod: options(lod) for lod in range(1, 8)}
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    meshes = sorted(
        str(d.package_name)
        for d in registry.get_assets_by_path(ROOT, recursive=True)
        if str(d.asset_class_path.asset_name) == "StaticMesh"
    )
    placed_meshes = {p["mesh"] for p in raw["placed"]}
    variants = {}
    for placed in raw["placed"]:
        if placed.get("materials"):
            variants[variant_name(placed["mesh"], placed["materials"])] = (placed["mesh"], placed["materials"])

    pieces = {}
    for mesh_path in meshes:
        name = piece_name(mesh_path)
        if ONLY and mesh_path.rsplit("/", 1)[-1] not in ONLY:
            continue
        if PLACED_ONLY and mesh_path not in placed_meshes:
            continue
        mesh = unreal.load_asset(mesh_path)
        export(mesh, os.path.join(OUT, name + ".glb"), opts)
        count, sizes = lods_of(mesh)
        for lod in range(1, count):
            export(mesh, os.path.join(OUT, f"{name}.lod{lod}.glb"), coarse[lod])
        pieces[name] = {
            "mesh": mesh_path,
            "lods": count,
            "screen_sizes": sizes,
            "radius": mesh.get_bounds().sphere_radius / 100.0,
        }
        log("piece", name, "lods", count)

    level = unreal.get_editor_subsystem(unreal.LevelEditorSubsystem)
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    level.new_level("/Temp/RentEarthCity") or level.new_level(f"/Temp/RentEarthCity{os.getpid()}")
    world = unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem).get_editor_world()
    for name, (mesh_path, materials) in sorted(variants.items()):
        if ONLY and mesh_path.rsplit("/", 1)[-1] not in ONLY:
            continue
        actor = actors.spawn_actor_from_class(unreal.StaticMeshActor, unreal.Vector(0, 0, 0), unreal.Rotator(0, 0, 0))
        component = actor.get_editor_property("static_mesh_component")
        component.set_editor_property("static_mesh", unreal.load_asset(mesh_path))
        for slot, material in materials.items():
            component.set_material(int(slot), unreal.load_asset(material))
        export(world, os.path.join(OUT, name + ".glb"), opts, {actor})
        mesh = unreal.load_asset(mesh_path)
        count, sizes = lods_of(mesh)
        # A level actor is exported at the LOD its component draws, not the
        # options' default: forced, one LOD at a time (1-based; 0 is auto).
        for lod in range(1, count):
            component.set_forced_lod_model(lod + 1)
            export(world, os.path.join(OUT, f"{name}.lod{lod}.glb"), coarse[lod], {actor})
        component.set_forced_lod_model(0)
        actors.destroy_actor(actor)
        pieces[name] = {
            "mesh": mesh_path,
            "materials": materials,
            "lods": count,
            "screen_sizes": sizes,
            "radius": mesh.get_bounds().sphere_radius / 100.0,
        }
        log("variant", name, "lods", count)

    with open(os.path.join(OUT, "pieces.json"), "w") as f:
        json.dump(pieces, f, indent=1)
    log("pieces", len(pieces))


try:
    run()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
unreal.SystemLibrary.quit_editor()
