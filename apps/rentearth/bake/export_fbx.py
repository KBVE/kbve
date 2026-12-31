"""Export a MetaHuman as FBX for Blender to turn into the game's glTF: Unreal
editor Python, run by export_fbx.sh.

Unreal's glTF exporter writes this character's skin weights wrong: its body
tore once it moved, in Blender and bevy alike, on its own skeleton or on
FBX's. FBX is Unreal's well-worn route out and moves cleanly. Each of Manny's
sequences is retargeted onto the assembled body and exported with it, mesh,
armature and motion in one file; the face goes out beside it. Textures, which
FBX does not carry, are exported from the built material instances.

RENTEARTH_FBX_OUT        folder on disk for the .fbx files
RENTEARTH_CHAR_SOURCE    the MetaHumanCharacter (default the Technician)
RENTEARTH_BAKE_BODY      the assembled body mesh (default the RentEarth build's)
RENTEARTH_BAKE_FACE      the assembled face mesh
"""
import os
import sys

import unreal

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import import_ual  # noqa: E402

OUT = os.environ["RENTEARTH_FBX_OUT"]
SOURCE = os.environ.get("RENTEARTH_CHAR_SOURCE", "/Game/Characters/Technician/Technician")
BODY_MESH = os.environ.get(
    "RENTEARTH_BAKE_BODY", "/Game/Characters/Technician/Unpacked/RentEarthTechnician/Body/SKM_Technician_BodyMesh"
)
FACE_MESH = os.environ.get(
    "RENTEARTH_BAKE_FACE", "/Game/Characters/Technician/Unpacked/RentEarthTechnician/Face/SKM_Technician_FaceMesh"
)
SOURCE_MESH = "/Game/Characters/Mannequins/Meshes/SKM_Manny_Simple"
RETARGETER = os.environ.get("RENTEARTH_BAKE_RETARGETER", "/Game/Characters/Retarget/RTG_Manny_To_Technician")
SCRATCH = "/Game/RentEarthExportScratch"

ANIMS = [
    ("idle", "/Game/Characters/Mannequins/Anims/Unarmed/MM_Idle"),
    ("walk", "/Game/Characters/Mannequins/Anims/Unarmed/Walk/MF_Unarmed_Walk_Fwd"),
    ("jog", "/Game/Characters/Mannequins/Anims/Unarmed/Jog/MF_Unarmed_Jog_Fwd"),
    ("jump", "/Game/Characters/Mannequins/Anims/Unarmed/Jump/MM_Jump"),
    ("fall", "/Game/Characters/Mannequins/Anims/Unarmed/Jump/MM_Fall_Loop"),
    ("land", "/Game/Characters/Mannequins/Anims/Unarmed/Jump/MM_Land"),
]
# Quaternius's Universal Animation Libraries, in place: Manny has no climbing
# or swimming.
UAL_ANIMS = [
    ("step_up", "UAL2", "StepUp"),
    ("climb_1m", "UAL2", "ClimbUp_1m"),
    ("climb_2m", "UAL2", "ClimbUp_2m"),
    ("ledge", "UAL1", "ClimbLedge"),
    ("swim", "UAL1", "Swim_Fwd_Loop"),
    ("tread", "UAL1", "Swim_Idle_Loop"),
    # A day's doings, for the crowd: talk, wait, sit, work, carry, react.
    ("talk", "UAL1", "Idle_Talking_Loop"),
    ("phone", "UAL2", "Idle_TalkingPhone_Loop"),
    ("arms_folded", "UAL2", "Idle_FoldArms_Loop"),
    ("rail_lean", "UAL2", "Idle_Rail_Loop"),
    ("rail_call", "UAL2", "Idle_Rail_Call"),
    ("look_around", "UAL1", "Idle_LookAround_Loop"),
    ("tired", "UAL1", "Idle_Tired_Loop"),
    ("chair_down", "UAL1", "Sitting_Enter"),
    ("chair_sit", "UAL1", "Sitting_Idle_Loop"),
    ("chair_talk", "UAL1", "Sitting_Talking_Loop"),
    ("chair_nod", "UAL1", "Sitting_Nodding_Loop"),
    ("chair_up", "UAL1", "Sitting_Exit"),
    ("counter_idle", "UAL1", "Counter_Idle_Loop"),
    ("counter_give", "UAL1", "Counter_Give"),
    ("counter_show", "UAL1", "Counter_Show"),
    ("counter_angry", "UAL1", "Counter_Angry"),
    ("drink", "UAL1", "Drink"),
    ("fix_kneeling", "UAL1", "Fixing_Kneeling"),
    ("pick_up", "UAL1", "PickUp_Table"),
    ("interact", "UAL1", "Interact"),
    ("carry_walk", "UAL2", "Walk_Carry_Loop"),
    ("ground_down", "UAL1", "GroundSit_Enter"),
    ("ground_sit", "UAL1", "GroundSit_Idle_Loop"),
    ("ground_up", "UAL1", "GroundSit_Exit"),
    ("nod_yes", "UAL2", "Yes"),
    ("shake_no", "UAL2", "Idle_No_Loop"),
    ("celebrate", "UAL1", "Celebration"),
    ("dance", "UAL1", "Dance_Loop"),
    ("cry", "UAL1", "Crying"),
    # More for the packs (bake/anim_packs/ual_more.txt).
    ("crawl_down", "UAL1", "Crawl_Enter"),
    ("crawl_idle", "UAL1", "Crawl_Idle_Loop"),
    ("crawl", "UAL1", "Crawl_Fwd_Loop"),
    ("crawl_up", "UAL1", "Crawl_Exit"),
    ("push_start", "UAL1", "Push_Enter"),
    ("push", "UAL1", "Push_Loop"),
    ("push_stop", "UAL1", "Push_Exit"),
    ("kip_up", "UAL2", "KipUp"),
    ("lie_down", "UAL2", "IdleToLay"),
    ("lie_up", "UAL2", "LayToIdle"),
    ("shamble_idle", "UAL2", "Zombie_Idle_Loop"),
    ("shamble", "UAL2", "Zombie_Walk_Fwd_Loop"),
    ("shamble_run", "UAL2", "Zombie_Run_Fwd_Loop"),
    ("shamble_bite", "UAL2", "Zombie_Bite"),
    ("shamble_scratch", "UAL2", "Zombie_Scratch"),
    ("bandage", "UAL2", "Bandage_Loop"),
    ("eat", "UAL2", "Consume"),
    ("chest_open", "UAL2", "Chest_Open"),
    ("lantern", "UAL2", "Idle_Lantern_Loop"),
    ("torch", "UAL1", "Idle_Torch_Loop"),
    ("harvest", "UAL2", "Farm_Harvest"),
    ("plant", "UAL2", "Farm_PlantSeed"),
    ("water", "UAL2", "Farm_Watering"),
    ("fish_cast", "UAL2", "Fish_Cast"),
    ("fish_reel", "UAL2", "Fish_Reel"),
    ("chop", "UAL2", "TreeChopping_Loop"),
    ("jab", "UAL1", "Punch_Jab"),
    ("cross", "UAL1", "Punch_Cross"),
    ("kick", "UAL1", "Kick"),
    ("roll", "UAL1", "Roll"),
    ("dodge_left", "UAL1", "Dodge_Left"),
    ("dodge_right", "UAL1", "Dodge_Right"),
    ("hit_chest", "UAL1", "Hit_Chest"),
    ("hit_head", "UAL1", "Hit_Head"),
    ("hit_stomach", "UAL1", "Hit_Stomach"),
    ("knocked_back", "UAL2", "Hit_Knockback"),
    ("drive", "UAL1", "Driving_Loop"),
    ("read", "UAL1", "Idle_Paper"),
]

TAG = "RENTEARTH_FBX"


def log(*parts):
    print(TAG, *parts)


def retargeted(target, anims, source, retargeter):
    """Onto the body mesh itself, so each sequence belongs to the skeleton it
    is exported with and no action moves between armatures."""
    lib = unreal.EditorAssetLibrary
    made = unreal.IKRetargetBatchOperation.duplicate_and_retarget(
        [lib.find_asset_data(path) for _, path in anims],
        source,
        target,
        retargeter,
        "", "", "", "_RentEarth", SCRATCH, False, False, True,
    )
    by_name = {str(d.asset_name): d.get_asset() for d in made}
    return [by_name[path.rsplit("/", 1)[1] + "_RentEarth"] for _, path in anims]


def fbx(obj, path, **settings):
    options = unreal.FbxExportOption()
    for prop, value in settings.items():
        try:
            options.set_editor_property(prop, value)
        except Exception as error:
            log("option", prop, "not set:", repr(error))
    task = unreal.AssetExportTask()
    task.set_editor_property("object", obj)
    task.set_editor_property("filename", path)
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    task.set_editor_property("options", options)
    ok = unreal.Exporter.run_asset_export_task(task)
    log("exported", os.path.basename(path), ok, os.path.getsize(path) if os.path.exists(path) else 0)
    return ok


# Which of a MetaHuman material's textures a plain material can use, by the
# parameter names its baked instances give them.
PARAMS = {"Basecolor Baked": "color", "Normal Baked": "normal", "Iris Basecolor Baked": "color", "Iris Normal Baked": "normal"}


def textures(meshes, folder):
    """Each material slot's colour and normal maps written beside the FBX, and
    slots.json saying which belongs to which slot; a slot with none (the eye's
    wet layers, the hidden sections) is listed with nothing, to be removed."""
    import json

    os.makedirs(folder, exist_ok=True)
    slots, written = {}, {}
    for mesh in meshes:
        for entry in mesh.get_editor_property("materials"):
            slot = str(entry.get_editor_property("material_slot_name"))
            mi = entry.get_editor_property("material_interface")
            maps = {}
            if isinstance(mi, unreal.MaterialInstance):
                for value in mi.get_editor_property("texture_parameter_values"):
                    kind = PARAMS.get(str(value.get_editor_property("parameter_info").get_editor_property("name")))
                    texture = value.get_editor_property("parameter_value")
                    if not kind or not texture or kind in maps:
                        continue
                    name = texture.get_name() + ".png"
                    if name not in written:
                        task = unreal.AssetExportTask()
                        task.set_editor_property("object", texture)
                        task.set_editor_property("filename", os.path.join(folder, name))
                        task.set_editor_property("automated", True)
                        task.set_editor_property("prompt", False)
                        task.set_editor_property("replace_identical", True)
                        written[name] = unreal.Exporter.run_asset_export_task(task)
                    if written[name]:
                        maps[kind] = name
            slots[slot] = maps
    with open(os.path.join(folder, "slots.json"), "w") as f:
        json.dump(slots, f, indent=1)
    log("textures", sum(written.values()), "written for", len(slots), "slots")


BLUEPRINT = os.environ.get(
    "RENTEARTH_BAKE_CHARACTER", "/Game/Characters/Technician/Unpacked/RentEarthTechnician/BP_RentEarthTechnician"
)
# Which of a groom's card LODs goes to the game: its LOD1 cards are a few
# thousand quads of real hair layout, LOD3 fewer.
HAIR_LOD = int(os.environ.get("RENTEARTH_HAIR_LOD", "1"))


def hair(folder):
    """Each groom's cards at HAIR_LOD as an FBX static mesh, its card textures
    beside it, and hair.json saying which belongs to which: strands do not
    leave Unreal, cards are plain geometry."""
    import json

    os.makedirs(folder, exist_ok=True)
    level = unreal.get_editor_subsystem(unreal.LevelEditorSubsystem)
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    level.new_level("/Temp/RentEarthHair") or level.new_level(f"/Temp/RentEarthHair{os.getpid()}")
    figure = actors.spawn_actor_from_class(
        unreal.EditorAssetLibrary.load_blueprint_class(BLUEPRINT), unreal.Vector(0, 0, 0), unreal.Rotator(0, 0, 0)
    )
    found = {}
    for groom in figure.get_components_by_class(unreal.GroomComponent):
        asset = groom.get_editor_property("groom_asset")
        if not asset:
            continue
        for cards in asset.get_editor_property("hair_groups_cards"):
            if cards.get_editor_property("lod_index") != HAIR_LOD:
                continue
            mesh = cards.get_editor_property("imported_mesh")
            if not mesh:
                continue
            name = groom.get_name().lower()
            fbx(mesh, os.path.join(folder, f"{name}.fbx"), level_of_detail=False, vertex_color=True)
            textures = cards.get_editor_property("textures")
            log("hair textures", name, textures.to_dict() if hasattr(textures, "to_dict") else textures)
            written = []
            for texture in list(textures.get_editor_property("textures")) if hasattr(textures, "get_editor_property") else []:
                if not texture:
                    continue
                file = texture.get_name() + ".png"
                task = unreal.AssetExportTask()
                task.set_editor_property("object", texture)
                task.set_editor_property("filename", os.path.join(folder, file))
                task.set_editor_property("automated", True)
                task.set_editor_property("prompt", False)
                task.set_editor_property("replace_identical", True)
                if unreal.Exporter.run_asset_export_task(task):
                    written.append(file)
            found[name] = {"mesh": f"{name}.fbx", "textures": written}
    with open(os.path.join(folder, "hair.json"), "w") as f:
        json.dump(found, f, indent=1)
    log("hair", sorted(found))


def export():
    os.makedirs(OUT, exist_ok=True)
    # Geometry, weights and motion come from FBX alone: the glTF exporter wrote
    # this character's skin weights wrong, so a body it exported tore even on
    # FBX's clean skeleton, and it lost the face's skin material. Textures are
    # taken from the built material instances themselves.
    mesh = unreal.load_asset(BODY_MESH)
    face = unreal.load_asset(FACE_MESH)
    textures([mesh, face], os.path.join(OUT, "textures"))
    hair(os.path.join(OUT, "hair"))
    fbx(face, os.path.join(OUT, "face.fbx"), level_of_detail=True, export_morph_targets=False, vertex_color=False)
    ual_meshes, ual_retargeter = import_ual.ensure()
    anims = list(ANIMS)
    made = retargeted(mesh, ANIMS, unreal.load_asset(SOURCE_MESH), unreal.load_asset(RETARGETER))
    for library, source in ual_meshes.items():
        ual = [(name, import_ual.sequence(library, clip)) for name, lib, clip in UAL_ANIMS if lib == library]
        anims += ual
        made += retargeted(mesh, ual, source, ual_retargeter)
    for (name, _), sequence in zip(anims, made):
        sequence.set_preview_skeletal_mesh(mesh)
        fbx(
            sequence,
            os.path.join(OUT, f"{name}.fbx"),
            export_preview_mesh=True,
            level_of_detail=True,
            export_morph_targets=False,
            vertex_color=False,
        )
        unreal.EditorAssetLibrary.delete_loaded_asset(sequence)


try:
    export()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
unreal.SystemLibrary.quit_editor()
