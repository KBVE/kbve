"""Read a city level's layout out of Unreal: editor Python, run by
export_city.sh as a commandlet.

Every static mesh placed in the level, as its mesh and where it stands, with
the materials the placement overrides; every instance of an instanced
component (the foliage's grass) as a placement of its own; and the decals,
lights and particle systems, for the game to place or stand in for. All in
Unreal's own units and axes (centimetres, x forward, y right, z up, as a
location, a quaternion and a scale), for city_to_game.py to turn into the
game's.

RENTEARTH_CITY_OUT     the layout's file, raw.json
RENTEARTH_CITY_LEVEL   the level (default Mega_City's showcase)
RENTEARTH_CITY_ACTORS  comma-separated actor label prefixes, to keep only those
"""
import json
import os

import unreal

OUT = os.environ["RENTEARTH_CITY_OUT"]
LEVEL = os.environ.get("RENTEARTH_CITY_LEVEL", "/Game/Mega_City/Level/L_showcase_level")
ACTORS = tuple(a for a in os.environ.get("RENTEARTH_CITY_ACTORS", "").split(",") if a)
TAG = "RENTEARTH_CITY"


def log(*parts):
    print(TAG, *parts)


def pose(t):
    loc, rot, scale = t.translation, t.rotation, t.scale3d
    return {
        "loc": [loc.x, loc.y, loc.z],
        "quat": [rot.x, rot.y, rot.z, rot.w],
        "scale": [scale.x, scale.y, scale.z],
    }


def path(asset):
    return asset.get_path_name().split(".")[0] if asset else None


def overrides(component, mesh):
    """The materials a placement sets over its mesh's own, by slot."""
    own = [m.material_interface for m in mesh.get_editor_property("static_materials")]
    changed = {}
    for slot in range(component.get_num_materials()):
        material = component.get_material(slot)
        if material and slot < len(own) and material != own[slot]:
            changed[slot] = path(material)
    return changed


def layout():
    unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).load_level(LEVEL)
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors()
    placed, decals, lights, effects = [], [], [], []
    for actor in actors:
        name = actor.get_actor_label()
        if ACTORS and not name.startswith(ACTORS):
            continue
        for component in actor.get_components_by_class(unreal.StaticMeshComponent):
            mesh = component.get_editor_property("static_mesh")
            if not mesh or not component.is_visible():
                continue
            entry = {"mesh": path(mesh), "actor": name}
            changed = overrides(component, mesh)
            if changed:
                entry["materials"] = changed
            if isinstance(component, unreal.InstancedStaticMeshComponent):
                for i in range(component.get_instance_count()):
                    placed.append(dict(entry, **pose(component.get_instance_transform(i, True))))
            else:
                placed.append(dict(entry, **pose(component.get_world_transform())))
        for component in actor.get_components_by_class(unreal.DecalComponent):
            size = component.get_editor_property("decal_size")
            decals.append(
                dict(
                    {"material": path(component.get_decal_material()), "actor": name, "size": [size.x, size.y, size.z]},
                    **pose(component.get_world_transform()),
                )
            )
        for component in actor.get_components_by_class(unreal.LightComponent):
            colour = component.get_editor_property("light_color")
            light = {
                "kind": component.get_class().get_name(),
                "actor": name,
                "colour": [colour.r, colour.g, colour.b],
                "intensity": component.get_editor_property("intensity"),
            }
            for prop in ("attenuation_radius", "source_width", "source_height", "inner_cone_angle", "outer_cone_angle"):
                try:
                    light[prop] = component.get_editor_property(prop)
                except Exception:
                    pass
            lights.append(dict(light, **pose(component.get_world_transform())))
        for component in actor.get_components_by_class(unreal.NiagaraComponent):
            effects.append(dict({"system": path(component.get_asset()), "actor": name}, **pose(component.get_world_transform())))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as f:
        json.dump({"level": LEVEL, "placed": placed, "decals": decals, "lights": lights, "effects": effects}, f)
    log("layout", len(placed), "placed,", len(decals), "decals,", len(lights), "lights,", len(effects), "effects")


try:
    layout()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
