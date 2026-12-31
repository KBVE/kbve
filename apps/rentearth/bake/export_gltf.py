"""Export a MetaHuman as glTF for the game to draw as a real skinned mesh:
Unreal editor Python, run by export.sh.

Manny's sequences are retargeted onto the character in memory, as the bake
does, and the character is exported once per sequence playing it, at a light
LOD with its materials baked to textures. Nothing is saved into the host
project.
"""
import os

import unreal

OUT = os.environ["RENTEARTH_EXPORT_OUT"]
CHARACTER = os.environ.get("RENTEARTH_BAKE_CHARACTER", "/Game/MetaHumans/Technician/BP_Technician")
BODY_MESH = os.environ.get("RENTEARTH_BAKE_BODY", "/Game/MetaHumans/Technician/Body/SKM_Technician_BodyMesh")
SOURCE_MESH = "/Game/Characters/Mannequins/Meshes/SKM_Manny_Simple"
RETARGETER = os.environ.get("RENTEARTH_BAKE_RETARGETER", "/Game/Characters/Retarget/RTG_Manny_To_Technician")
SCRATCH = "/Game/RentEarthExportScratch"
LOD = int(os.environ.get("RENTEARTH_EXPORT_LOD", "0"))
BAKE_SIZE = int(os.environ.get("RENTEARTH_EXPORT_TEXTURE", "2048"))

ANIMS = [
    ("idle", "/Game/Characters/Mannequins/Anims/Unarmed/MM_Idle"),
    ("walk", "/Game/Characters/Mannequins/Anims/Unarmed/Walk/MF_Unarmed_Walk_Fwd"),
]

TAG = "RENTEARTH_EXPORT"


def log(*parts):
    print(TAG, *parts)


def retargeted():
    lib = unreal.EditorAssetLibrary
    made = unreal.IKRetargetBatchOperation.duplicate_and_retarget(
        [lib.find_asset_data(path) for _, path in ANIMS],
        unreal.load_asset(SOURCE_MESH),
        unreal.load_asset(BODY_MESH),
        unreal.load_asset(RETARGETER),
        "", "", "", "_RentEarth", SCRATCH, False, False, True,
    )
    by_name = {str(d.asset_name): d.get_asset() for d in made}
    return [by_name[path.rsplit("/", 1)[1] + "_RentEarth"] for _, path in ANIMS]


def options():
    o = unreal.GLTFExportOptions()
    for prop, value in (
        ("default_level_of_detail", LOD),
        ("export_vertex_skin_weights", True),
        ("export_animation_sequences", True),
        ("export_morph_targets", False),
        ("export_level_sequences", False),
        ("export_lights", False),
        ("export_cameras", False),
        ("bake_material_inputs", unreal.GLTFMaterialBakeMode.USE_MESH_DATA),
        ("texture_image_format", unreal.GLTFTextureImageFormat.PNG),
    ):
        try:
            o.set_editor_property(prop, value)
        except Exception as error:
            log("option", prop, "not set:", repr(error))
    try:
        size = o.get_editor_property("default_material_bake_size")
        for field in ("x", "y"):
            size.set_editor_property(field, BAKE_SIZE)
        o.set_editor_property("default_material_bake_size", size)
    except Exception as error:
        log("bake size not set:", repr(error))
    return o


def export():
    os.makedirs(OUT, exist_ok=True)
    level = unreal.get_editor_subsystem(unreal.LevelEditorSubsystem)
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    level.new_level("/Temp/RentEarthExport") or level.new_level(f"/Temp/RentEarthExport{os.getpid()}")
    world = unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem).get_editor_world()
    sequences = retargeted()
    figure = actors.spawn_actor_from_class(
        unreal.EditorAssetLibrary.load_blueprint_class(CHARACTER), unreal.Vector(0, 0, 0), unreal.Rotator(0, 0, 0)
    )
    # A level actor is exported at the LOD its components draw, not the
    # options' default: unforced, both LOD 1 and 2 gave a 356-triangle face.
    for c in figure.get_components_by_class(unreal.SkeletalMeshComponent):
        c.set_forced_lod(LOD + 1)
        mesh = c.get_skeletal_mesh_asset()
        meshes = unreal.get_editor_subsystem(unreal.SkeletalMeshEditorSubsystem)
        lods = meshes.get_lod_count(mesh) if mesh else 0
        verts = [meshes.get_num_verts(mesh, i) for i in range(lods)]
        log("mesh", c.get_name(), mesh.get_name() if mesh else None, "verts by lod", verts)
    body = next(c for c in figure.get_components_by_class(unreal.SkeletalMeshComponent) if c.get_name() == "Body")
    body.set_animation_mode(unreal.AnimationMode.ANIMATION_SINGLE_NODE)
    opts = options()
    for (name, _), sequence in zip(ANIMS, sequences):
        body.override_animation_data(sequence, True, True, 0.0, 1.0)
        path = os.path.join(OUT, f"{name}.glb")
        result = unreal.GLTFExporter.export_to_gltf(world, path, opts, {figure})
        ok, messages = result if isinstance(result, tuple) else (result, None)
        log("exported", name, ok, os.path.getsize(path) if os.path.exists(path) else 0)
        if messages is not None:
            for kind in ("errors", "warnings"):
                for line in list(messages.get_editor_property(kind))[:8]:
                    log(kind, str(line)[:200])
    for sequence in sequences:
        unreal.EditorAssetLibrary.delete_loaded_asset(sequence)


try:
    export()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
unreal.SystemLibrary.quit_editor()
