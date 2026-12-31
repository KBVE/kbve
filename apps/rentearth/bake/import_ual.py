"""Bring Quaternius's Universal Animation Libraries 1 and 2 into the Unreal
project and build what retargets them onto the Technician: Unreal editor Python, called
by export_fbx.py before it retargets, or run on its own the same headless way.

UAL's skeleton carries the mannequin's bone names but stands in a T-pose and
has no skeleton of its own in the project, so it comes in through Interchange
with none, gets an IK rig generated from its own mesh, and a retargeter copied
from Manny's (so its ops and target side are the ones the Manny clips already
go through) with the source swapped and posed to the Technician's A-pose.
Each step is skipped when its asset is already there. The two libraries'
skeletons are the same bone for bone, rest pose included, so one rig and one
retargeter serve both; each library keeps its own folder and mesh.

RENTEARTH_UAL1_SOURCE    UAL1.glb, in place (not UAL1_RM.glb)
RENTEARTH_UAL2_SOURCE    UAL2.glb, in place (not UAL2_RM.glb)
"""
import os

import unreal

LIBRARIES = {
    "UAL1": (
        os.environ.get("RENTEARTH_UAL1_SOURCE", "~/Desktop/Quat/Universal Animation Library[Source]/Unreal-Godot/UAL1.glb"),
        "/Game/RentEarthUAL1",
    ),
    "UAL2": (
        os.environ.get("RENTEARTH_UAL2_SOURCE", "~/Desktop/Quat/Universal Animation Library 2[Source]/Unreal-Godot/UAL2.glb"),
        "/Game/RentEarthUAL",
    ),
}
FOLDER = LIBRARIES["UAL2"][1]
IK_RIG = f"{FOLDER}/IK_UAL"
RETARGETER = f"{FOLDER}/RTG_UAL_To_Technician"
MANNY_RETARGETER = "/Game/Characters/Retarget/RTG_Manny_To_Technician"
TARGET_RIG = "/Game/Characters/Retarget/IK_Technician"
POSE = "UAL A-Pose"

TAG = "RENTEARTH_UAL"


def log(*parts):
    print(TAG, *parts)


def assets(library, cls):
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    found = registry.get_assets_by_path(LIBRARIES[library][1], recursive=True)
    return [d for d in found if str(d.asset_class_path.asset_name) == cls]


def imported(library):
    """A library's .glb through Interchange, as Quaternius sets it up: no
    skeleton, animations baked at 30 Hz and snapped to frame boundaries."""
    if assets(library, "SkeletalMesh"):
        return
    path, folder = LIBRARIES[library]
    path = os.path.expanduser(path)
    if not os.path.isfile(path):
        raise RuntimeError(f"no {library} source at {path}")
    pipeline = unreal.InterchangeGenericAssetsPipeline()
    common = pipeline.get_editor_property("common_skeletal_meshes_and_animations_properties")
    common.set_editor_property("skeleton", None)
    common.set_editor_property("import_only_animations", False)
    mesh = pipeline.get_editor_property("mesh_pipeline")
    mesh.set_editor_property("import_static_meshes", False)
    mesh.set_editor_property("import_skeletal_meshes", True)
    mesh.set_editor_property("create_physics_asset", False)
    anim = pipeline.get_editor_property("animation_pipeline")
    anim.set_editor_property("import_animations", True)
    anim.set_editor_property("use30_hz_to_bake_bone_animation", True)
    anim.set_editor_property("frame_alignment", unreal.InterchangeFrameAlignment.SNAP_TO_CLOSEST)
    pipeline.get_editor_property("material_pipeline").set_editor_property("import_materials", False)
    params = unreal.ImportAssetParameters()
    params.set_editor_property("is_automated", True)
    params.set_editor_property("replace_existing", True)
    params.set_editor_property("override_pipelines", [unreal.SoftObjectPath(pipeline.get_path_name())])
    manager = unreal.InterchangeManager.get_interchange_manager_scripted()
    source = unreal.InterchangeManager.create_source_data(path)
    manager.import_asset(folder, source, params)
    manager.wait_until_all_tasks_done(True)
    unreal.EditorAssetLibrary.save_directory(folder, only_if_is_dirty=False, recursive=True)
    log("imported", library, len(assets(library, "SkeletalMesh")), "meshes", len(assets(library, "AnimSequence")), "sequences")


def source_mesh(library):
    meshes = assets(library, "SkeletalMesh")
    if not meshes:
        raise RuntimeError(f"no skeletal mesh under {LIBRARIES[library][1]}")
    return meshes[0].get_asset()


def sequence(library, name):
    """A clip by its name in the library; Interchange prefixes it with the file's."""
    have = assets(library, "AnimSequence")
    found = [d for d in have if str(d.asset_name) in (name, library + name)]
    if not found:
        raise RuntimeError(f"no {library} sequence {name}; have {sorted(str(d.asset_name) for d in have)[:20]}")
    return str(found[0].package_name)


def ik_rig(mesh):
    lib = unreal.EditorAssetLibrary
    if lib.does_asset_exist(IK_RIG):
        return lib.load_asset(IK_RIG)
    tools = unreal.AssetToolsHelpers.get_asset_tools()
    name = IK_RIG.rsplit("/", 1)[1]
    rig = tools.create_asset(name, FOLDER, unreal.IKRigDefinition, unreal.IKRigDefinitionFactory())
    controller = unreal.IKRigController.get_controller(rig)
    controller.set_skeletal_mesh(mesh)
    controller.apply_auto_generated_retarget_definition()
    controller.apply_auto_fbik()
    # Generated, the legs end at the ankle with a separate foot chain; the
    # Technician's legs run to the ball with the goal there, as Manny's do,
    # and a leg mapped onto a shorter one planted the toes through the floor.
    for side, s in (("Left", "l"), ("Right", "r")):
        controller.remove_retarget_chain(f"{side}Foot")
        controller.set_retarget_chain_end_bone(f"{side}Leg", f"ball_{s}")
        controller.set_goal_bone(f"{side}FootIK", f"ball_{s}")
    log("ik rig", [(str(c.chain_name), str(controller.get_retarget_chain_end_bone(c.chain_name))) for c in controller.get_retarget_chains()])
    lib.save_asset(IK_RIG, only_if_is_dirty=False)
    return rig


def retargeter(rig):
    lib = unreal.EditorAssetLibrary
    if lib.does_asset_exist(RETARGETER):
        return lib.load_asset(RETARGETER)
    side = unreal.RetargetSourceOrTarget
    made = lib.duplicate_asset(MANNY_RETARGETER, RETARGETER)
    controller = unreal.IKRetargeterController.get_controller(made)
    controller.set_ik_rig(side.SOURCE, rig)
    controller.assign_ik_rig_to_all_ops(side.SOURCE, rig)
    controller.auto_map_chains(unreal.AutoMapChainType.EXACT, True)
    # UAL stands in a T-pose, the Technician in Manny's A-pose; the source is
    # posed to the target so the arms are not carried 45 degrees too high.
    controller.create_retarget_pose(POSE, side.SOURCE)
    controller.set_current_retarget_pose(POSE, side.SOURCE)
    controller.auto_align_all_bones(side.SOURCE, unreal.RetargetAutoAlignMethod.CHAIN_TO_CHAIN)
    log(
        "retargeter", controller.get_ik_rig(side.SOURCE).get_name(), "->", controller.get_ik_rig(side.TARGET).get_name(),
        "pose", controller.get_current_retarget_pose_name(side.SOURCE),
        "upperarm_l", controller.get_rotation_offset_for_retarget_pose_bone("upperarm_l", side.SOURCE),
    )
    lib.save_asset(RETARGETER, only_if_is_dirty=False)
    return made


def ensure():
    """Each library's source mesh, and the retargeter they share, made if
    they are not there."""
    for library in LIBRARIES:
        imported(library)
    rig = ik_rig(source_mesh("UAL2"))
    return {library: source_mesh(library) for library in LIBRARIES}, retargeter(rig)


if __name__ == "__main__":
    try:
        ensure()
        log("exit", 0)
    except Exception:
        import traceback

        log("failed", traceback.format_exc().replace("\n", " | "))
        log("exit", 1)
    unreal.SystemLibrary.quit_editor()
