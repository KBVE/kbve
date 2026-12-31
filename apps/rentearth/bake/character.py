"""Build a MetaHuman for the game from its source character: Unreal editor
Python, run by character.sh.

The source (`/Game/Characters/Technician/Technician`, a MetaHumanCharacter) is
opened for edit, a spec's changes are applied to it, and it is assembled with
the MetaHuman pipeline at a game's quality under a name of its own, so the host
project's own assembled character is never overwritten. The source is never
saved: a spec changes the build, not the character.

RENTEARTH_CHAR_SOURCE    the MetaHumanCharacter asset
RENTEARTH_CHAR_NAME      what the build is called (default RentEarth<Source>)
RENTEARTH_CHAR_SPEC      a JSON file: {"skin": {"u":..,"v":..,"face_texture_index":..,
                         "body_texture_index":..}, "quality": "HIGH", "pipeline": "OPTIMIZED"}
RENTEARTH_CHAR_REPORT    where to write what was built, as JSON
"""
import json
import os

import unreal

SOURCE = os.environ.get("RENTEARTH_CHAR_SOURCE", "/Game/Characters/Technician/Technician")
NAME = os.environ.get("RENTEARTH_CHAR_NAME") or "RentEarth" + SOURCE.rsplit("/", 1)[1].split(".")[0]
SPEC = json.load(open(os.environ["RENTEARTH_CHAR_SPEC"])) if os.environ.get("RENTEARTH_CHAR_SPEC") else {}
REPORT = os.environ.get("RENTEARTH_CHAR_REPORT")

TAG = "RENTEARTH_CHAR"


def log(*parts):
    print(TAG, *parts)


def skin(character, subsystem, spec):
    settings = character.get_editor_property("skin_settings")
    props = settings.get_editor_property("skin")
    for key in ("u", "v", "face_texture_index", "body_texture_index", "roughness"):
        if key in spec:
            props.set_editor_property(key, spec[key])
    settings.set_editor_property("skin", props)
    subsystem.commit_skin_settings(character, settings)
    log("skin", {k: props.get_editor_property(k) for k in ("u", "v", "face_texture_index", "body_texture_index")})


def lods(mesh):
    meshes = unreal.get_editor_subsystem(unreal.SkeletalMeshEditorSubsystem)
    return [meshes.get_num_verts(mesh, i) for i in range(meshes.get_lod_count(mesh))]


def build():
    subsystem = unreal.get_editor_subsystem(unreal.MetaHumanCharacterEditorSubsystem)
    character = unreal.load_asset(SOURCE)
    assert character, f"no character at {SOURCE}"
    assert subsystem.try_add_object_to_edit(character), "the character would not open for edit"
    if "skin" in SPEC:
        skin(character, subsystem, SPEC["skin"])
    assert subsystem.can_build_meta_human(character, True), "the character is not ready to build"

    params = unreal.MetaHumanCharacterEditorBuildParameters()
    params.set_editor_property(
        "pipeline_type", getattr(unreal.MetaHumanDefaultPipelineType, SPEC.get("pipeline", "OPTIMIZED"))
    )
    params.set_editor_property("pipeline_quality", getattr(unreal.MetaHumanQualityLevel, SPEC.get("quality", "HIGH")))
    params.set_editor_property("name_override", NAME)
    before = set(unreal.EditorAssetLibrary.list_assets("/Game", recursive=True))
    subsystem.build_meta_human(character, params)
    made = sorted(set(unreal.EditorAssetLibrary.list_assets("/Game", recursive=True)) - before)
    log("built", len(made), "assets")

    report = {"name": NAME, "assets": made, "meshes": {}}
    for path in made:
        asset = unreal.load_asset(path)
        if isinstance(asset, unreal.SkeletalMesh):
            report["meshes"][path] = lods(asset)
            log("mesh", path, "verts by lod", report["meshes"][path])
        elif isinstance(asset, unreal.Blueprint):
            report.setdefault("blueprints", []).append(path)
            log("blueprint", path)
    # The build is saved, so an export or a bake in another session can find
    # it; the source character is not, so a spec never changes it.
    folder = os.path.dirname(report.get("blueprints", [made[0]])[0])
    log("saved", folder, unreal.EditorAssetLibrary.save_directory(folder, only_if_is_dirty=False, recursive=True))
    report["folder"] = folder
    subsystem.remove_object_to_edit(character)
    if REPORT:
        with open(REPORT, "w") as f:
            json.dump(report, f, indent=1)


try:
    build()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
unreal.SystemLibrary.quit_editor()
