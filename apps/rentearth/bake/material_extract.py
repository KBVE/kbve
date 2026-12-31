"""Read a pack's materials as data, for the game's shaders to be written
from: Unreal editor Python, run as a commandlet.

For each base material under the pack's folder: its blend mode, shading
model, sidedness and translucency settings, and for each of its outputs
(base colour, emissive, opacity, opacity mask, normal, roughness, metallic,
world position offset, refraction) the graph of expressions that feeds it,
walked back from the output: each node's class, its parameter name if it is
one, and the settings that shape it (a panner's speed, a sine's period, a
constant's value, a texture's name). What is animated is plain from that: a
Time, Panner or Sine node in a graph means it moves.

Every texture an animated output samples is exported beside the JSON as
PNG (textures/<name>.png), the game's shaders sampling it as Unreal did.

For each material instance: its parent chain and every parameter it sets
(scalars, vectors, textures, static switches).

RENTEARTH_MATERIAL_ROOT   the pack's folder (default RENTEARTH_CITY_ROOT, else /Game/Mega_City)
RENTEARTH_MATERIAL_OUT    the JSON file to write
"""
import json
import os

import unreal

ROOT = os.environ.get("RENTEARTH_MATERIAL_ROOT", os.environ.get("RENTEARTH_CITY_ROOT", "/Game/Mega_City"))
OUT = os.environ["RENTEARTH_MATERIAL_OUT"]
TAG = "RENTEARTH_MATERIAL"
LIB = unreal.MaterialEditingLibrary

OUTPUTS = {
    "base_color": "MP_BASE_COLOR",
    "emissive": "MP_EMISSIVE_COLOR",
    "opacity": "MP_OPACITY",
    "opacity_mask": "MP_OPACITY_MASK",
    "normal": "MP_NORMAL",
    "roughness": "MP_ROUGHNESS",
    "metallic": "MP_METALLIC",
    "specular": "MP_SPECULAR",
    "world_position_offset": "MP_WORLD_POSITION_OFFSET",
    "refraction": "MP_REFRACTION",
    "ambient_occlusion": "MP_AMBIENT_OCCLUSION",
}
# What a node's own settings are worth recording, by property name.
SETTINGS = (
    "parameter_name", "speed_x", "speed_y", "const_coordinate", "period", "r", "g", "b", "a", "constant",
    "default_value", "texture", "coordinate_index", "u_tiling", "v_tiling", "time", "ignore_pause",
    "override_period", "input_name", "desc", "function", "material_function", "const_a", "const_b",
    "const_alpha", "const_exponent", "exponent", "base_reflect_fraction", "sampler_type",
)


def log(*parts):
    print(TAG, *parts)


def safe(fn, default=None):
    try:
        return fn()
    except Exception:
        return default


def plain(value):
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    if isinstance(value, unreal.Name):
        return str(value)
    if isinstance(value, unreal.Object):
        return value.get_path_name().split(".")[0]
    if hasattr(value, "r") and hasattr(value, "g"):
        return [value.r, value.g, value.b, getattr(value, "a", 1.0)]
    text = str(value)
    return text[:160]


def node(expression):
    info = {"class": expression.get_class().get_name().replace("MaterialExpression", "")}
    for name in SETTINGS:
        value = safe(lambda: expression.get_editor_property(name), "__none__")
        if value != "__none__" and value is not None:
            info[name] = plain(value)
    return info


def walk(material, start, seen, depth=0):
    """The graph feeding `start`, as nested nodes; shared nodes once."""
    if start is None or depth > 40:
        return None
    key = start.get_name()
    entry = node(start)
    entry["id"] = key
    if key in seen:
        return {"ref": key, "class": entry["class"]}
    seen.add(key)
    inputs = safe(lambda: LIB.get_inputs_for_material_expression(material, start), []) or []
    entry["inputs"] = [walk(material, i, seen, depth + 1) for i in inputs if i is not None]
    return entry


def classes(tree, found):
    if not tree:
        return found
    found.add(tree["class"])
    for child in tree.get("inputs", []):
        classes(child, found)
    return found


ANIMATED = {"Time", "Panner", "Sine", "Cosine", "Rotator", "Frac"}


def textures(tree, found):
    if not tree:
        return found
    if tree.get("texture"):
        found.add(tree["texture"])
    for child in tree.get("inputs", []):
        textures(child, found)
    return found


def export_texture(path, folder):
    texture = unreal.load_asset(path)
    if texture is None:
        return None
    os.makedirs(folder, exist_ok=True)
    name = texture.get_name() + ".png"
    task = unreal.AssetExportTask()
    task.set_editor_property("object", texture)
    task.set_editor_property("filename", os.path.join(folder, name))
    task.set_editor_property("automated", True)
    task.set_editor_property("prompt", False)
    task.set_editor_property("replace_identical", True)
    return name if unreal.Exporter.run_asset_export_task(task) else None


def describe_base(material):
    info = {
        "blend": str(safe(lambda: material.get_editor_property("blend_mode"), "")).split(".")[-1].split(":")[0],
        "shading": str(safe(lambda: material.get_editor_property("shading_model"), "")).split(".")[-1].split(":")[0],
        "two_sided": bool(safe(lambda: material.get_editor_property("two_sided"), False)),
        "translucency_lighting": str(safe(lambda: material.get_editor_property("translucency_lighting_mode"), "")).split(".")[-1].split(":")[0],
        "domain": str(safe(lambda: material.get_editor_property("material_domain"), "")).split(".")[-1].split(":")[0],
        "expressions": safe(lambda: LIB.get_num_material_expressions(material), None),
        "outputs": {},
        "uses": [],
    }
    used = set()
    for name, prop in OUTPUTS.items():
        start = safe(lambda: LIB.get_material_property_input_node(material, getattr(unreal.MaterialProperty, prop)))
        if start is None:
            continue
        tree = walk(material, start, set())
        info["outputs"][name] = tree
        kinds = classes(tree, set())
        used |= kinds
        if kinds & ANIMATED or name == "world_position_offset":
            if kinds & ANIMATED:
                info["uses"].append(f"{name} animated ({', '.join(sorted(kinds & ANIMATED))})")
            for path in sorted(textures(tree, set())):
                info.setdefault("textures", {})[path] = export_texture(path, os.path.join(os.path.dirname(OUT), "textures"))
    info["node_classes"] = sorted(used)
    if "world_position_offset" in info["outputs"]:
        info["uses"].append("moves its vertices (world position offset)")
    return info


def describe_instance(instance):
    info = {"parents": [], "scalars": {}, "vectors": {}, "textures": {}, "switches": {}}
    at = instance
    while isinstance(at, unreal.MaterialInstance):
        for p in safe(lambda: at.get_editor_property("scalar_parameter_values"), []) or []:
            info["scalars"].setdefault(str(p.parameter_info.name), p.parameter_value)
        for p in safe(lambda: at.get_editor_property("vector_parameter_values"), []) or []:
            info["vectors"].setdefault(str(p.parameter_info.name), plain(p.parameter_value))
        for p in safe(lambda: at.get_editor_property("texture_parameter_values"), []) or []:
            info["textures"].setdefault(str(p.parameter_info.name), plain(p.parameter_value))
        switches = safe(lambda: unreal.MaterialEditingLibrary.get_static_switch_parameter_names(at), []) or []
        for name in switches:
            value = safe(lambda: unreal.MaterialEditingLibrary.get_material_instance_static_switch_parameter_value(at, name))
            if value is not None:
                info["switches"].setdefault(str(name), bool(value))
        at = safe(lambda: at.get_editor_property("parent"))
        if at is not None:
            info["parents"].append(at.get_path_name().split(".")[0])
    return info


def extract():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    found = {"root": ROOT, "materials": {}, "instances": {}}
    for data in registry.get_assets_by_path(ROOT, recursive=True):
        cls = str(data.asset_class_path.asset_name)
        path = str(data.package_name)
        if cls == "Material":
            found["materials"][path] = describe_base(data.get_asset())
        elif cls == "MaterialInstanceConstant":
            found["instances"][path] = describe_instance(data.get_asset())
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as f:
        json.dump(found, f, indent=1, default=str)
    log("materials", len(found["materials"]), "instances", len(found["instances"]))


try:
    extract()
    log("exit", 0)
except Exception as error:
    log("failed", repr(error))
    log("exit", 1)
