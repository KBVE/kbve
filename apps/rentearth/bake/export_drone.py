"""Export a companion drone from Kozak Interactive's Advanced Companion Drone
System for Blender to turn into the game's glTF: Unreal editor Python, run by
export_drone.sh.

The drone's skeletal mesh goes out with every LOD, each of its sequences
beside it, and its skill gun as its own static mesh. Textures are exported
from the built material instances. rig.json carries what FBX does not: the
skeletal mesh's sockets (the laser's origin), the gun's (its muzzle), and
the reference-pose transform of the bone the gun is attached to, in the
mesh's component space, so Blender can fix the gun to it.

RENTEARTH_DRONE_OUT   folder on disk for the export
RENTEARTH_DRONE       which drone: Aeris (default) or Legacy
"""
import json
import os

import unreal

OUT = os.environ["RENTEARTH_DRONE_OUT"]
DRONE = os.environ.get("RENTEARTH_DRONE", "Aeris")
ROOT = "/Game/AdvancedCompanionDroneSystem/Mesh/Drone/"
# DA_AttackSkill's SkillSetup: the gun rides the arm's last joint.
SKILL_JOINT = "arm_03"
MESHES = {
    "Aeris": (ROOT + "Aeris/SKM_AerisDrone", ROOT + "Aeris/SM_AerisSkillGun", ROOT + "Aeris/Animation/AnimationSequence"),
    "Legacy": (ROOT + "Legacy/SKM_LegacyDrone", ROOT + "Legacy/SM_LegacySkillGun", ROOT + "Legacy/Animation/AnimationSequence"),
}
# Material parameters, by the names the pack's instances give them.
PARAMS = {"BaseColor": "color", "NormalMap": "normal", "AO_E_M": "orm"}

TAG = "RENTEARTH_DRONE"


def log(*parts):
    print(TAG, *parts)


def run(obj, path, options=None):
    task = unreal.AssetExportTask()
    task.set_editor_property("object", obj)
    task.set_editor_property("filename", path)
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    if options is not None:
        task.set_editor_property("options", options)
    ok = unreal.Exporter.run_asset_export_task(task)
    log("exported", os.path.basename(path), ok, os.path.getsize(path) if os.path.exists(path) else 0)
    if not ok:
        raise RuntimeError(f"export failed: {path}")


def fbx(obj, path, **settings):
    options = unreal.FbxExportOption()
    for prop, value in settings.items():
        options.set_editor_property(prop, value)
    run(obj, path, options)


def transform(t):
    loc, rot = t.translation, t.rotation
    return {"loc": [loc.x, loc.y, loc.z], "quat": [rot.x, rot.y, rot.z, rot.w]}


def socket(s):
    loc, rot = s.relative_location, s.relative_rotation
    bone = str(s.bone_name) if hasattr(s, "bone_name") else None
    return {"bone": bone, "loc": [loc.x, loc.y, loc.z], "rot": [rot.roll, rot.pitch, rot.yaw]}


def textures(meshes, folder):
    """Each material slot's maps written beside the FBX, and slots.json
    listing each mesh's slots in Unreal's order, which is the order FBX gives
    Blender (FBX renames the materials, so the order is what ties them). A
    slot with no maps (the LED, the glass) keeps its material's name for
    Blender to give it a plain material."""
    os.makedirs(folder, exist_ok=True)
    slots, written = {}, set()
    for mesh_name, entries in meshes.items():
        slots[mesh_name] = []
        for slot, mi in entries:
            maps = {}
            if isinstance(mi, unreal.MaterialInstance):
                for value in mi.get_editor_property("texture_parameter_values"):
                    kind = PARAMS.get(str(value.get_editor_property("parameter_info").get_editor_property("name")))
                    texture = value.get_editor_property("parameter_value")
                    if not kind or not texture:
                        continue
                    name = texture.get_name() + ".png"
                    if name not in written:
                        run(texture, os.path.join(folder, name))
                        written.add(name)
                    maps[kind] = name
            slots[mesh_name].append({"slot": slot, "material": mi.get_name() if mi else None, "maps": maps})
    with open(os.path.join(folder, "slots.json"), "w") as f:
        json.dump(slots, f, indent=1)
    log("textures", len(written), "for", {k: [e["slot"] for e in v] for k, v in slots.items()})


def export():
    os.makedirs(OUT, exist_ok=True)
    lib = unreal.EditorAssetLibrary
    mesh_path, gun_path, anim_dir = MESHES[DRONE]
    mesh, gun = lib.load_asset(mesh_path), lib.load_asset(gun_path)
    fbx(mesh, os.path.join(OUT, "drone.fbx"), level_of_detail=True, vertex_color=False, export_morph_targets=False)
    fbx(gun, os.path.join(OUT, "gun.fbx"), level_of_detail=False, vertex_color=False)

    os.makedirs(os.path.join(OUT, "clips"), exist_ok=True)
    clips = []
    for data in unreal.AssetRegistryHelpers.get_asset_registry().get_assets_by_path(anim_dir, recursive=True):
        if str(data.asset_class_path.asset_name) != "AnimSequence":
            continue
        sequence = data.get_asset()
        if sequence.get_editor_property("skeleton") != mesh.get_editor_property("skeleton"):
            continue
        name = str(data.asset_name)
        clips.append(name)
        fbx(sequence, os.path.join(OUT, "clips", name + ".fbx"), export_preview_mesh=False, level_of_detail=False, vertex_color=False)

    pose = unreal.AnimPoseExtensions.get_reference_pose(mesh.get_editor_property("skeleton"))
    joint = unreal.AnimPoseExtensions.get_bone_pose(pose, SKILL_JOINT, unreal.AnimPoseSpaces.WORLD)
    sockets = {str(mesh.get_socket_by_index(i).socket_name): socket(mesh.get_socket_by_index(i)) for i in range(mesh.num_sockets())}
    muzzle = gun.find_socket("Muzzle") or gun.find_socket("MuzzleSocket")
    rig = {
        "drone": DRONE,
        "skill_joint": SKILL_JOINT,
        "skill_joint_pose": transform(joint),
        "sockets": sockets,
        "muzzle": socket(muzzle) if muzzle else None,
        "clips": clips,
    }
    with open(os.path.join(OUT, "rig.json"), "w") as f:
        json.dump(rig, f, indent=1)
    log("rig", rig)

    textures(
        {
            "drone": [(str(m.material_slot_name), m.material_interface) for m in mesh.get_editor_property("materials")],
            "gun": [(str(m.material_slot_name), m.material_interface) for m in gun.get_editor_property("static_materials")],
        },
        os.path.join(OUT, "textures"),
    )


try:
    export()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
unreal.SystemLibrary.quit_editor()
