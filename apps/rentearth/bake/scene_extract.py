"""Extract an Unreal level as data, everything in it, for scene_to_game.py to
turn into the game's scene.json: Unreal editor Python, run as a commandlet.

Nothing is decided here: every static mesh placed (each instance of an
instanced component, the foliage's grass among them, its own record),
every decal, light, effect and camera, and the level's sun, sky light, fog,
atmosphere and post process, each with the properties a game could use. All
in Unreal's own frame and units (centimetres; x forward, y right, z up),
each record an entity: its transform, and its components by kind.

Not reached: which editor group an actor is in. Unreal keeps that in a
protected property Python cannot read, and this level's 176 groups are
unnamed. scene_audit.py counts them.

RENTEARTH_SCENE_LEVEL   the level (default RENTEARTH_CITY_LEVEL, else Mega_City's showcase)
RENTEARTH_CITY_ACTORS   comma-separated actor label prefixes, to keep only those
RENTEARTH_SCENE_OUT     the raw scene's file
"""
import json
import os

import unreal

LEVEL = os.environ.get("RENTEARTH_SCENE_LEVEL", os.environ.get("RENTEARTH_CITY_LEVEL", "/Game/Mega_City/Level/L_showcase_level"))
ACTORS = tuple(a for a in os.environ.get("RENTEARTH_CITY_ACTORS", "").split(",") if a)
OUT = os.environ["RENTEARTH_SCENE_OUT"]
TAG = "RENTEARTH_SCENE"


def log(*parts):
    print(TAG, *parts)


def safe(fn, default=None):
    try:
        return fn()
    except Exception:
        return default


def prop(obj, name, default=None):
    return safe(lambda: obj.get_editor_property(name), default)


def path(asset):
    return asset.get_path_name().split(".")[0] if asset else None


def colour(c):
    if c is None:
        return None
    if hasattr(c, "r") and isinstance(c.r, int):
        return [c.r / 255.0, c.g / 255.0, c.b / 255.0]
    return [c.r, c.g, c.b]


def vector(v):
    return [v.x, v.y, v.z] if v is not None else None


def pose(t):
    loc, rot, scale = t.translation, t.rotation, t.scale3d
    return {"loc": [loc.x, loc.y, loc.z], "quat": [rot.x, rot.y, rot.z, rot.w], "scale": [scale.x, scale.y, scale.z]}


def flags(component):
    return {
        "visible": bool(safe(component.is_visible, True)),
        "hidden_in_game": bool(prop(component, "hidden_in_game", False)),
        "shadow": bool(prop(component, "cast_shadow", True)),
        "collision": str(safe(component.get_collision_enabled, "")).split(".")[-1].split(":")[0],
        "profile": str(safe(component.get_collision_profile_name, "")),
        "max_draw_distance": float(prop(component, "ld_max_draw_distance", 0.0) or 0.0),
        "receives_decals": bool(prop(component, "receives_decals", True)),
    }


def overrides(component, mesh):
    own = [m.material_interface for m in mesh.get_editor_property("static_materials")]
    changed = {}
    for slot in range(component.get_num_materials()):
        material = component.get_material(slot)
        if material and slot < len(own) and material != own[slot]:
            changed[str(slot)] = path(material)
    return changed


def post_process(volume):
    """The post process settings a volume overrides: each override_<x> that
    is set, and its <x>."""
    settings = prop(volume, "settings")
    if settings is None:
        return {}
    found = {}
    for name in dir(settings):
        if not name.startswith("override_") or not prop(settings, name, False):
            continue
        field = name[len("override_"):]
        value = prop(settings, field)
        if value is None:
            continue
        if hasattr(value, "r"):
            value = colour(value) + ([value.a] if hasattr(value, "a") and not isinstance(value.a, int) else [])
        elif hasattr(value, "x"):
            value = vector(value)
        elif not isinstance(value, (bool, int, float, str)):
            value = str(value)
        found[field] = value
    return found


def export_texture(texture, folder):
    """A texture written as PNG beside the raw scene: its file name."""
    os.makedirs(folder, exist_ok=True)
    name = texture.get_name() + ".png"
    task = unreal.AssetExportTask()
    task.set_editor_property("object", texture)
    task.set_editor_property("filename", os.path.join(folder, name))
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    return name if unreal.Exporter.run_asset_export_task(task) else None


def describe_material(material_path, folder):
    """A material as data: its parent chain, the base material's blend and
    domain, and every parameter it sets, textures exported as PNG."""
    material = unreal.load_asset(material_path)
    info = {"parents": [], "scalars": {}, "vectors": {}, "textures": {}}
    at = material
    while isinstance(at, unreal.MaterialInstance):
        for p in prop(at, "scalar_parameter_values", []) or []:
            info["scalars"].setdefault(str(p.parameter_info.name), p.parameter_value)
        for p in prop(at, "vector_parameter_values", []) or []:
            v = p.parameter_value
            info["vectors"].setdefault(str(p.parameter_info.name), [v.r, v.g, v.b, v.a])
        for p in prop(at, "texture_parameter_values", []) or []:
            name = str(p.parameter_info.name)
            if name not in info["textures"] and p.parameter_value:
                info["textures"][name] = {
                    "texture": path(p.parameter_value),
                    "file": export_texture(p.parameter_value, folder),
                    "srgb": bool(prop(p.parameter_value, "srgb", True)),
                }
        at = prop(at, "parent")
        if at is not None:
            info["parents"].append(path(at))
    base = safe(material.get_base_material)
    if base is not None:
        info["base"] = path(base)
        info["domain"] = str(prop(base, "material_domain", "")).split(".")[-1].split(":")[0]
        info["blend"] = str(prop(base, "blend_mode", "")).split(".")[-1].split(":")[0]
        info["decal_blend"] = str(prop(base, "decal_blend_mode", "")).split(".")[-1].split(":")[0]
        # The base's own textures, for a material whose instance sets none.
        used = safe(lambda: unreal.MaterialEditingLibrary.get_used_textures(base), []) or []
        for texture in used:
            key = "base:" + texture.get_name()
            if key not in info["textures"]:
                info["textures"][key] = {
                    "texture": path(texture),
                    "file": export_texture(texture, folder),
                    "srgb": bool(prop(texture, "srgb", True)),
                }
    return info


def describe_effect(system_path):
    """A Niagara system as far as Python reaches into it: the meshes,
    materials and textures it draws with (from the asset registry), and its
    readable settings and exposed parameters. Its emitters' scripts are not
    reachable from Python."""
    system = unreal.load_asset(system_path)
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    options = unreal.AssetRegistryDependencyOptions(include_soft_package_references=True, include_hard_package_references=True)
    deps = [str(d) for d in (safe(lambda: registry.get_dependencies(system_path, options), []) or [])]
    by_class = {}
    for dep in deps:
        data = safe(lambda: registry.get_asset_by_object_path(dep + "." + dep.rsplit("/", 1)[-1]))
        cls = str(data.asset_class_path.asset_name) if data and data.is_valid() else "?"
        by_class.setdefault(cls, []).append(dep)
    settings = {}
    for name in ("fixed_bounds", "warmup_time", "warmup_tick_count", "warmup_tick_delta", "fixed_tick_delta_time",
                 "max_pool_size", "b_fixed_bounds", "requires_persistent_ids"):
        value = prop(system, name)
        if value is not None:
            settings[name] = str(value) if not isinstance(value, (bool, int, float)) else value
    exposed = []
    for getter in ("get_exposed_parameters",):
        found = safe(lambda: getattr(system, getter)())
        if found:
            exposed = [str(x) for x in found][:64]
    emitters = [str(h) for h in (prop(system, "emitter_handles", []) or [])][:16]
    return {"references": by_class, "settings": settings, "exposed": exposed, "emitters": emitters}


def extract():
    unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).load_level(LEVEL)
    actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors()
    entities, environment, views = [], {}, []

    def entity(actor, component, transform, **parts):
        entities.append(
            dict(
                {"actor": actor.get_actor_label(), "class": actor.get_class().get_name(), **pose(transform)},
                **parts,
            )
        )

    for actor in actors:
        if ACTORS and not actor.get_actor_label().startswith(ACTORS):
            continue
        for component in actor.get_components_by_class(unreal.SceneComponent):
            if isinstance(component, unreal.StaticMeshComponent):
                mesh = component.get_editor_property("static_mesh")
                if not mesh:
                    continue
                placed = {"mesh": path(mesh)}
                changed = overrides(component, mesh)
                if changed:
                    placed["materials"] = changed
                parts = {"placed": placed, "flags": flags(component)}
                if isinstance(component, unreal.InstancedStaticMeshComponent):
                    parts["instance_of"] = component.get_name()
                    for i in range(component.get_instance_count()):
                        entity(actor, component, component.get_instance_transform(i, True), **parts)
                else:
                    entity(actor, component, component.get_world_transform(), **parts)
            elif isinstance(component, unreal.DecalComponent):
                entity(
                    actor,
                    component,
                    component.get_world_transform(),
                    decal={
                        "material": path(component.get_decal_material()),
                        "size": vector(prop(component, "decal_size")),
                        "sort_order": prop(component, "sort_order", 0),
                        "fade_screen_size": prop(component, "fade_screen_size", 0.0),
                    },
                    flags={"visible": bool(safe(component.is_visible, True))},
                )
            elif isinstance(component, unreal.RectLightComponent) or isinstance(component, unreal.PointLightComponent):
                light = {
                    "kind": component.get_class().get_name().replace("Component", ""),
                    "intensity": prop(component, "intensity"),
                    "units": str(prop(component, "intensity_units", "")).split(".")[-1].split(":")[0],
                    "colour": colour(prop(component, "light_color")),
                    "radius": prop(component, "attenuation_radius"),
                    "shadows": bool(prop(component, "cast_shadows", True)),
                    "temperature": prop(component, "temperature") if prop(component, "use_temperature") else None,
                    "indirect": prop(component, "indirect_lighting_intensity"),
                    "volumetric": prop(component, "volumetric_scattering_intensity"),
                }
                for name in ("source_width", "source_height", "barn_door_angle", "barn_door_length",
                             "source_radius", "soft_source_radius", "inner_cone_angle", "outer_cone_angle"):
                    value = prop(component, name)
                    if value is not None:
                        light[name] = value
                entity(actor, component, component.get_world_transform(), light=light)
            elif isinstance(component, unreal.NiagaraComponent):
                entity(
                    actor,
                    component,
                    component.get_world_transform(),
                    effect={"system": path(component.get_asset()), "auto_activate": bool(prop(component, "auto_activate", True))},
                )
            elif isinstance(component, unreal.DirectionalLightComponent):
                environment["sun"] = dict(
                    pose(component.get_world_transform()),
                    intensity=prop(component, "intensity"),
                    colour=colour(prop(component, "light_color")),
                    temperature=prop(component, "temperature") if prop(component, "use_temperature") else None,
                    atmosphere_sun=bool(prop(component, "atmosphere_sun_light", False)),
                    shadows=bool(prop(component, "cast_shadows", True)),
                )
            elif isinstance(component, unreal.SkyLightComponent):
                environment["sky_light"] = {
                    "intensity": prop(component, "intensity"),
                    "colour": colour(prop(component, "light_color")),
                    "source": str(prop(component, "source_type", "")).split(".")[-1].split(":")[0],
                    "real_time_capture": bool(prop(component, "real_time_capture", False)),
                    "lower_hemisphere_black": bool(prop(component, "lower_hemisphere_is_black", True)),
                }
            elif isinstance(component, unreal.ExponentialHeightFogComponent):
                environment["fog"] = dict(
                    pose(component.get_world_transform()),
                    density=prop(component, "fog_density"),
                    height_falloff=prop(component, "fog_height_falloff"),
                    inscattering=colour(prop(component, "fog_inscattering_luminance")),
                    start_distance=prop(component, "start_distance"),
                    max_opacity=prop(component, "fog_max_opacity"),
                    volumetric=bool(prop(component, "volumetric_fog", False)),
                )
            elif isinstance(component, unreal.SkyAtmosphereComponent):
                environment["atmosphere"] = {
                    name: (colour(v) if hasattr(v, "r") else v)
                    for name in ("bottom_radius", "atmosphere_height", "rayleigh_scattering", "rayleigh_exponential_distribution",
                                 "mie_scattering", "mie_absorption", "mie_anisotropy", "mie_exponential_distribution",
                                 "ground_albedo", "multi_scattering_factor")
                    if (v := prop(component, name)) is not None
                }
            elif isinstance(component, unreal.CineCameraComponent):
                views.append(
                    dict(
                        pose(component.get_world_transform()),
                        name=actor.get_actor_label(),
                        focal_length=prop(component, "current_focal_length"),
                        sensor_width=safe(lambda: component.get_editor_property("filmback").sensor_width),
                        sensor_height=safe(lambda: component.get_editor_property("filmback").sensor_height),
                        aperture=prop(component, "current_aperture"),
                        focus_distance=safe(lambda: component.get_editor_property("focus_settings").manual_focus_distance),
                    )
                )
        if isinstance(actor, unreal.PostProcessVolume):
            environment["post_process"] = {
                "unbound": bool(prop(actor, "unbound", False)),
                "settings": post_process(actor),
            }

    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    decal_materials = {
        material: describe_material(material, os.path.join(os.path.dirname(OUT), "decals"))
        for material in sorted({e["decal"]["material"] for e in entities if "decal" in e and e["decal"]["material"]})
    }
    effects = {
        system: describe_effect(system)
        for system in sorted({e["effect"]["system"] for e in entities if "effect" in e and e["effect"]["system"]})
    }
    with open(OUT, "w") as f:
        json.dump({"level": LEVEL, "frame": "unreal", "entities": entities, "environment": environment, "views": views,
                   "decal_materials": decal_materials, "effects": effects}, f)
    log("decal materials", len(decal_materials), "effects", len(effects))
    kinds = {}
    for e in entities:
        for kind in ("placed", "decal", "light", "effect"):
            if kind in e:
                kinds[kind] = kinds.get(kind, 0) + 1
    log("entities", len(entities), kinds, "environment", sorted(environment), "views", len(views))


try:
    extract()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
