"""Audit an Unreal level: everything in it, as data, before deciding what a
game makes of any of it. Unreal editor Python, run as a commandlet:

    UnrealEditor <project> -run=pythonscript -script=scene_audit.py

RENTEARTH_AUDIT_LEVEL   the level (default Mega_City's showcase)
RENTEARTH_AUDIT_OUT     folder for audit.json and level.t3d

audit.json holds, for the level:
  actors      counts by class; Outliner folders (with what is in each), tags,
              attachment parents
  components  counts by class, and for each class how many are hidden,
              hidden in game, invisible, shadowless, movable/stationary/static,
              colliding (by collision setting and profile), draw-distance
              limited
  meshes      per static mesh placed: the simple collision Unreal holds for it
              (boxes, spheres, capsules, convex hulls) and whether it collides
              on its triangles instead; LODs; Nanite
  details     every property readable on the components that are not meshes
              (lights, decals, Niagara, fog, sky, post process, Blueprints'
              own), one sample per distinct value set
level.t3d is Unreal's own text export of the level: every actor's every
non-default property, for whatever the summary does not reach.
"""
import json
import os
from collections import Counter, defaultdict

import unreal

LEVEL = os.environ.get("RENTEARTH_AUDIT_LEVEL", "/Game/Mega_City/Level/L_showcase_level")
OUT = os.environ["RENTEARTH_AUDIT_OUT"]
TAG = "RENTEARTH_AUDIT"


def log(*parts):
    print(TAG, *parts)


def safe(fn, default=None):
    try:
        return fn()
    except Exception:
        return default


def plain(value, depth=0):
    """A property's value as JSON: structs and objects to what they name."""
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    if isinstance(value, unreal.Name):
        return str(value)
    if isinstance(value, unreal.Object):
        return value.get_path_name()
    if isinstance(value, (list, tuple, unreal.Array)) and depth < 2:
        return [plain(v, depth + 1) for v in list(value)[:16]]
    if hasattr(value, "to_tuple"):
        return safe(lambda: list(value.to_tuple()), str(value))
    text = str(value)
    return text if len(text) < 300 else text[:300]


def properties(obj):
    """Every editor property readable on an object, by name."""
    found = {}
    for name in dir(obj):
        if name.startswith("_") or name in ("static_class", "cast"):
            continue
        value = safe(lambda: obj.get_editor_property(name), "__unreadable__")
        if value == "__unreadable__" or callable(value):
            continue
        found[name] = plain(value)
    return found


MESHY = (unreal.StaticMeshComponent, unreal.SkeletalMeshComponent)


def audit():
    unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).load_level(LEVEL)
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors()
    report = {
        "level": LEVEL,
        "actors": {"by_class": Counter(), "folders": defaultdict(Counter), "tags": Counter(), "attached": 0},
        "components": defaultdict(lambda: defaultdict(Counter)),
        "meshes": {},
        "details": defaultdict(dict),
    }
    seen_meshes = {}
    for actor in actors:
        cls = actor.get_class().get_name()
        report["actors"]["by_class"][cls] += 1
        folder = str(safe(actor.get_folder_path, "")) or "(none)"
        report["actors"]["folders"][folder][cls] += 1
        for tag in safe(lambda: actor.tags, []) or []:
            report["actors"]["tags"][str(tag)] += 1
        if safe(actor.get_attach_parent_actor):
            report["actors"]["attached"] += 1
        for component in actor.get_components_by_class(unreal.ActorComponent):
            ccls = component.get_class().get_name()
            row = report["components"][ccls]
            row["count"]["all"] += 1
            if isinstance(component, unreal.SceneComponent):
                row["mobility"][str(safe(lambda: component.get_editor_property("mobility"), "?")).split(".")[-1]] += 1
                row["visible"][str(safe(component.is_visible, "?"))] += 1
                row["hidden_in_game"][str(safe(lambda: component.get_editor_property("hidden_in_game"), "?"))] += 1
            if isinstance(component, unreal.PrimitiveComponent):
                row["cast_shadow"][str(safe(lambda: component.get_editor_property("cast_shadow"), "?"))] += 1
                row["collision"][str(safe(component.get_collision_enabled, "?")).split(".")[-1]] += 1
                row["profile"][str(safe(component.get_collision_profile_name, "?"))] += 1
                draw = safe(lambda: component.get_editor_property("ld_max_draw_distance"), 0) or 0
                row["max_draw_distance"]["limited" if draw > 0 else "none"] += 1
            if isinstance(component, unreal.StaticMeshComponent):
                mesh = component.get_editor_property("static_mesh")
                if mesh and mesh.get_path_name() not in seen_meshes:
                    seen_meshes[mesh.get_path_name()] = mesh
            if not isinstance(component, MESHY) and ccls not in ("SceneComponent", "BillboardComponent", "ArrowComponent"):
                sample = properties(component)
                key = json.dumps(sample, sort_keys=True, default=str)[:20000]
                bucket = report["details"][ccls]
                if key not in bucket and len(bucket) < 12:
                    bucket[key] = {"actor": actor.get_actor_label(), "folder": folder, "properties": sample}
        if cls not in ("StaticMeshActor", "GroupActor", "DecalActor") and cls not in report["details"]["actor:" + cls]:
            report["details"]["actor:" + cls][cls] = {"actor": actor.get_actor_label(), "properties": properties(actor)}

    library = unreal.EditorStaticMeshLibrary
    for path, mesh in seen_meshes.items():
        report["meshes"][path] = {
            "simple_shapes": safe(lambda: library.get_simple_collision_count(mesh)),
            "convex": safe(lambda: library.get_convex_collision_count(mesh)),
            "trace": str(safe(lambda: mesh.get_editor_property("body_setup").get_editor_property("collision_trace_flag"), "?")).split(".")[-1],
            "lods": mesh.get_num_lods(),
            "nanite": safe(lambda: mesh.get_editor_property("nanite_settings").enabled),
        }

    # Unreal's own text form of the level, every non-default property.
    world = unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem).get_editor_world()
    task = unreal.AssetExportTask()
    task.set_editor_property("object", world)
    task.set_editor_property("filename", os.path.join(OUT, "level.t3d"))
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    t3d = safe(lambda: unreal.Exporter.run_asset_export_task(task), False)

    report["details"] = {cls: list(samples.values()) for cls, samples in report["details"].items()}
    report["components"] = {c: {k: dict(v) for k, v in rows.items()} for c, rows in report["components"].items()}
    report["actors"]["folders"] = {f: dict(c) for f, c in report["actors"]["folders"].items()}
    os.makedirs(OUT, exist_ok=True)
    with open(os.path.join(OUT, "audit.json"), "w") as f:
        json.dump(report, f, indent=1, default=str)
    log("actors", sum(report["actors"]["by_class"].values()), "components", sum(r["count"]["all"] for r in report["components"].values()),
        "meshes", len(report["meshes"]), "t3d", t3d)


try:
    audit()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
