"""Export one set of `samples.json` as FBX into source/animations/<set>/:
Unreal editor Python, run by export_samples.sh inside that set's project.

RENTEARTH_SAMPLES_SET    the set's key in samples.json
RENTEARTH_SAMPLES_OUT    folder on disk for the .FBX files
RENTEARTH_SAMPLES_FORCE  "1" to write over sequences already exported
RENTEARTH_SAMPLES_ALL    "1" to export every sequence in the project instead,
                         each at its package path under the folder: an archive
"""
import json
import os

import unreal

TAG = "RENTEARTH_SAMPLES"
HERE = os.path.dirname(os.path.abspath(__file__))


def log(*parts):
    print(TAG, *parts)


def export(sequence, path):
    options = unreal.FbxExportOption()
    options.set_editor_property("export_preview_mesh", False)
    task = unreal.AssetExportTask()
    task.set_editor_property("object", sequence)
    task.set_editor_property("filename", path)
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    task.set_editor_property("options", options)
    return unreal.Exporter.run_asset_export_task(task)


def described(sequence):
    """What an FBX does not carry of a sequence, as far as the editor tells it."""
    library = unreal.AnimationLibrary
    facts = {}

    def put(key, read):
        try:
            facts[key] = read()
        except Exception:
            pass

    put("length", lambda: round(library.get_sequence_length(sequence), 4))
    put("frames", lambda: library.get_num_frames(sequence))
    put("root_motion", lambda: library.is_root_motion_enabled(sequence))
    put("additive", lambda: str(sequence.get_editor_property("additive_anim_type")).split(".")[-1])
    put("skeleton", lambda: sequence.get_editor_property("skeleton").get_path_name())
    put("sync_markers", lambda: [
        [str(m.get_editor_property("marker_name")), round(m.get_editor_property("time"), 4)]
        for m in library.get_animation_sync_markers(sequence)
    ])
    put("notifies", lambda: [
        [
            str(e.get_editor_property("notify_name")) or (e.get_editor_property("notify").get_class().get_name() if e.get_editor_property("notify") else ""),
            round(library.get_animation_notify_event_trigger_time(e) if hasattr(library, "get_animation_notify_event_trigger_time") else e.get_editor_property("trigger_time_offset"), 4),
            round(e.get_editor_property("duration"), 4),
        ]
        for e in library.get_animation_notify_events(sequence)
    ])
    put("curves", lambda: sorted(str(c) for c in library.get_animation_curve_names(sequence, unreal.RawCurveTrackTypes.RCT_FLOAT)))
    return facts


# Assets built of sequences, whose makeup is the sample's other half.
BUILT_OF = (
    "AnimMontage", "BlendSpace", "BlendSpace1D", "AimOffsetBlendSpace", "AimOffsetBlendSpace1D",
    "PoseSearchDatabase", "PoseSearchSchema", "ChooserTable", "AnimComposite", "PoseAsset", "AnimBlueprint",
)


def every(out, force):
    """Every sequence the asset registry knows, game and plugin content alike,
    at <out>/<package path>.FBX; beside them sequences.txt, sequences.json
    (what each FBX leaves out) and assets.json (what is built of them)."""
    import json

    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    found = registry.get_assets_by_class(unreal.TopLevelAssetPath("/Script/Engine", "AnimSequence"), True)
    packages = sorted(str(data.package_name) for data in found)
    packages = [p for p in packages if not p.startswith(("/Engine/", "/Script/"))]
    log("found", len(packages))
    failed = 0
    facts = {}
    for package in packages:
        path = os.path.join(out, package.lstrip("/") + ".FBX")
        sequence = unreal.EditorAssetLibrary.load_asset(package)
        if not isinstance(sequence, unreal.AnimSequence):
            log("missing", package)
            failed += 1
            continue
        facts[package] = described(sequence)
        if os.path.exists(path) and os.path.getsize(path) > 1024 and not force:
            continue
        os.makedirs(os.path.dirname(path), exist_ok=True)
        ok = export(sequence, path)
        failed += 0 if ok else 1
        if not ok:
            log("failed", package)
    with open(os.path.join(out, "sequences.txt"), "w") as f:
        f.write("\n".join(packages) + "\n")
    with open(os.path.join(out, "sequences.json"), "w") as f:
        json.dump(facts, f, indent=1, sort_keys=True)
    sequences = set(packages)
    built = {}
    try:
        options = unreal.AssetRegistryDependencyOptions()
        for data in registry.get_all_assets(True):
            kind = str(data.asset_class_path.asset_name)
            package = str(data.package_name)
            if kind not in BUILT_OF or package.startswith(("/Engine/", "/Script/")):
                continue
            uses = sorted({str(d) for d in (registry.get_dependencies(data.package_name, options) or [])} & sequences)
            built[package] = {"class": kind, "uses": uses}
    except Exception as error:
        log("assets not read:", repr(error))
    with open(os.path.join(out, "assets.json"), "w") as f:
        json.dump(built, f, indent=1, sort_keys=True)
    log("described", len(facts), "built of them", len(built))
    log("exit", failed)


def main():
    out = os.environ["RENTEARTH_SAMPLES_OUT"]
    force = os.environ.get("RENTEARTH_SAMPLES_FORCE") == "1"
    if os.environ.get("RENTEARTH_SAMPLES_ALL") == "1":
        os.makedirs(out, exist_ok=True)
        return every(out, force)
    name = os.environ["RENTEARTH_SAMPLES_SET"]
    with open(os.path.join(HERE, "samples.json")) as f:
        entry = json.load(f)[name]
    os.makedirs(out, exist_ok=True)
    failed = 0
    for relative in entry["sequences"]:
        stem = relative.rsplit("/", 1)[-1]
        path = os.path.join(out, stem + ".FBX")
        if os.path.exists(path) and os.path.getsize(path) > 1024 and not force:
            log("kept", stem)
            continue
        sequence = unreal.EditorAssetLibrary.load_asset(f"{entry['root']}/{relative}")
        if not isinstance(sequence, unreal.AnimSequence):
            log("missing", relative)
            failed += 1
            continue
        ok = export(sequence, path)
        log("exported", stem, ok, os.path.getsize(path) if os.path.exists(path) else 0)
        failed += 0 if ok else 1
    log("exit", failed)


try:
    main()
except Exception as error:
    log("error", repr(error))
    log("exit", 1)
finally:
    unreal.SystemLibrary.quit_editor()
