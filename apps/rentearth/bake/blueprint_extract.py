"""Read a pack's blueprints as data: each one's component tree (parent, socket,
relative transform, mesh, materials, the template's tuned properties), its
root's physics body, its class defaults and number variables, its graphs'
nodes (from its T3D export: each node's call, variable or operator, its pins'
defaults and what they link to), and its input mappings. Unreal editor
Python, as a commandlet.

RENTEARTH_BP_ROOT   folder to read (default /Game/Spaceship_Kit)
RENTEARTH_BP_OUT    the json file
"""
import json
import os
import re
import tempfile

import unreal

ROOT = os.environ.get("RENTEARTH_BP_ROOT", "/Game/Spaceship_Kit")
OUT = os.environ["RENTEARTH_BP_OUT"]
TAG = "RENTEARTH_BP"

PROPS = [
    "relative_location", "relative_rotation", "relative_scale3d", "attach_socket_name",
    "visible", "hidden_in_game", "mobility", "simulate_physics", "mass_in_kg_override",
    "linear_damping", "angular_damping", "enable_gravity", "collision_profile_name",
    "target_arm_length", "socket_offset", "target_offset", "enable_camera_lag",
    "enable_camera_rotation_lag", "camera_lag_speed", "camera_rotation_lag_speed",
    "use_pawn_control_rotation", "field_of_view", "intensity", "light_color",
    "attenuation_radius", "source_width", "source_height", "child_actor_class", "box_extent",
    "sphere_radius", "capsule_half_height", "capsule_radius",
]


def log(*parts):
    print(TAG, *parts)


def plain(v):
    if v is None or isinstance(v, (bool, int, float, str)):
        return v
    if isinstance(v, unreal.Vector):
        return [v.x, v.y, v.z]
    if isinstance(v, unreal.Rotator):
        return {"pitch": v.pitch, "yaw": v.yaw, "roll": v.roll}
    if isinstance(v, (unreal.LinearColor, unreal.Color)):
        return [v.r, v.g, v.b, v.a]
    if isinstance(v, unreal.Name):
        return str(v)
    if isinstance(v, unreal.Object):
        return v.get_path_name()
    if isinstance(v, (list, tuple, unreal.Array)):
        return [plain(x) for x in v]
    return str(v)


def safe(fn, default=None):
    try:
        return fn()
    except Exception:
        return default


def component(obj):
    rec = {"class": obj.get_class().get_name()}
    for p in PROPS:
        v = safe(lambda p=p: obj.get_editor_property(p), "<none>")
        if v != "<none>":
            rec[p] = plain(v)
    if isinstance(obj, unreal.StaticMeshComponent):
        rec["mesh"] = plain(obj.get_editor_property("static_mesh"))
        rec["materials"] = [plain(m) for m in safe(lambda: obj.get_editor_property("override_materials"), [])]
    return rec


def tree(bp):
    sub = unreal.get_engine_subsystem(unreal.SubobjectDataSubsystem)
    lib = unreal.SubobjectDataBlueprintFunctionLibrary
    handles = sub.k2_gather_subobject_data_for_blueprint(bp)
    names, out = {}, []
    for h in handles:
        data = lib.get_data(h)
        names[str(h)] = str(lib.get_variable_name(data))
    for h in handles:
        data = lib.get_data(h)
        obj = lib.get_object(data)
        if obj is None or isinstance(obj, unreal.Actor):
            continue
        rec = {"name": str(lib.get_variable_name(data))}
        parent = safe(lambda: data.get_editor_property("parent_object_handle"))
        rec["parent"] = names.get(str(parent)) if parent else None
        rec["root"] = safe(lambda: lib.is_root_component(data), False)
        rec["inherited"] = safe(lambda: lib.is_inherited_component(data), False)
        rec.update(component(obj))
        out.append(rec)
    return out


BODY = ["simulate_physics", "enable_gravity", "linear_damping", "angular_damping", "mass_in_kg_override",
        "override_mass", "max_angular_velocity", "lock_x_rotation", "lock_y_rotation", "lock_z_rotation"]


def body(bp):
    """The root component's physics body."""
    sub = unreal.get_engine_subsystem(unreal.SubobjectDataSubsystem)
    lib = unreal.SubobjectDataBlueprintFunctionLibrary
    for h in sub.k2_gather_subobject_data_for_blueprint(bp):
        data = lib.get_data(h)
        obj = lib.get_object(data)
        if obj is None or not safe(lambda: lib.is_root_component(data), False):
            continue
        found = safe(lambda: obj.get_editor_property("body_instance"))
        if found is None:
            return None
        return {"component": str(lib.get_variable_name(data)),
                **{k: plain(safe(lambda k=k: found.get_editor_property(k))) for k in BODY}}
    return None


def graph(bp):
    """Every graph node of the blueprint, off its T3D export: the export
    declares each object, then fills it in a block of its own."""
    path = os.path.join(tempfile.mkdtemp(), "bp.t3d")
    task = unreal.AssetExportTask()
    for k, v in (("object", bp), ("filename", path), ("automated", True), ("prompt", False)):
        task.set_editor_property(k, v)
    if not unreal.Exporter.run_asset_export_task(task) or not os.path.exists(path):
        return []
    kinds, bodies, within, stack = {}, {}, {}, []
    for line in open(path, encoding="utf-8", errors="replace"):
        s = line.strip()
        m = re.match(r'Begin Object(?: Class=(\S+))? Name="([^"]+)"', s)
        if m:
            if m.group(1):
                kinds[m.group(2)] = m.group(1).split(".")[-1]
            g = next((x for x in reversed(stack) if kinds.get(x) == "EdGraph"), None)
            within.setdefault(m.group(2), g)
            stack.append(m.group(2))
            bodies.setdefault(m.group(2), [])
        elif s == "End Object":
            stack.pop()
        elif stack:
            bodies[stack[-1]].append(s)
    member = r'{}=\((?:[^()]|\([^)]*\))*?MemberName="([^"]+)"'
    nodes = []
    for name, kind in kinds.items():
        if not kind.startswith("K2Node"):
            continue
        text = "\n".join(bodies.get(name, []))
        node = {"name": name, "class": kind, "graph": within.get(name)}
        for key, pattern in (("function", member.format("FunctionReference")), ("variable", member.format("VariableReference")),
                             ("event", member.format("EventReference")), ("action", r'InputAction="[^"]*?(IA_\w+)'),
                             ("operator", r'OperationName="([^"]+)"'), ("trigger", r'TriggerEvent=(\w+)')):
            m = re.search(pattern, text)
            if m:
                node[key] = m.group(1)
        pins = []
        for p in re.finditer(r'CustomProperties Pin \((.*)\)$', text, re.M):
            s = p.group(1)
            linked = re.search(r'LinkedTo=\(([^)]*)\)', s)
            default = re.search(r'DefaultValue="([^"]*)"', s)
            pins.append({"pin": re.search(r'PinName="([^"]*)"', s).group(1),
                         "out": 'Direction="EGPD_Output"' in s,
                         "type": (re.search(r'PinType.PinCategory="(\w+)"', s) or [None, None])[1],
                         "default": default.group(1) if default else None,
                         "links": re.findall(r'(\w+) \w+', linked.group(1)) if linked else []})
        node["pins"] = pins
        nodes.append(node)
    return nodes


def variables(bp, nodes):
    """The class default's value of each number or flag its graphs read: the
    blueprint's own list of them is not open to Python, and Python names a
    property in snake case."""
    cls = unreal.EditorAssetLibrary.load_blueprint_class(bp.get_path_name())
    cdo = unreal.get_default_object(cls)
    found = {}
    for name in sorted({n["variable"] for n in nodes if n.get("variable")}):
        snake = re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
        for key in (name, name.lower(), snake):
            v = safe(lambda key=key: cdo.get_editor_property(key))
            if isinstance(v, (bool, int, float, str)):
                found[name] = v
                break
    return found


def defaults(bp):
    cls = unreal.EditorAssetLibrary.load_blueprint_class(bp.get_path_name())
    cdo = unreal.get_default_object(cls)
    rec = {"parent_class": plain(safe(lambda: bp.get_editor_property("parent_class")))}
    for p in ["auto_possess_player", "default_pawn_class", "player_controller_class", "can_be_damaged",
              "primary_actor_tick", "use_controller_rotation_yaw", "use_controller_rotation_pitch"]:
        v = safe(lambda p=p: cdo.get_editor_property(p), "<none>")
        if v != "<none>":
            rec[p] = plain(v)
    return rec


def mapping(imc):
    rows = []
    for m in safe(lambda: imc.get_editor_property("default_key_mappings").get_editor_property("mappings"), None) or \
            safe(lambda: imc.get_editor_property("mappings"), []):
        rows.append({
            "action": plain(m.get_editor_property("action")),
            "key": str(safe(lambda: m.get_editor_property("key").get_editor_property("key_name"), "")),
            "modifiers": [m2.get_class().get_name() + ":" + json.dumps({
                k: plain(safe(lambda k=k: m2.get_editor_property(k))) for k in ("order", "negate", "x", "y", "z", "scalar")
                if safe(lambda k=k: m2.get_editor_property(k)) is not None}) for m2 in m.get_editor_property("modifiers")],
            "triggers": [t.get_class().get_name() for t in m.get_editor_property("triggers")],
        })
    return rows


def run():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    found = {"blueprints": {}, "inputs": {}, "actions": {}}
    for d in registry.get_assets_by_path(ROOT, recursive=True):
        kind, path = str(d.asset_class_path.asset_name), str(d.package_name)
        if kind == "Blueprint":
            bp = unreal.load_asset(path)
            nodes = safe(lambda: graph(bp), [])
            found["blueprints"][path] = {"defaults": safe(lambda: defaults(bp), {}), "components": safe(lambda: tree(bp), []),
                                         "body": safe(lambda: body(bp)), "variables": safe(lambda: variables(bp, nodes), {}),
                                         "graph": nodes}
            log("blueprint", path, len(found["blueprints"][path]["components"]))
        elif kind == "InputMappingContext":
            found["inputs"][path] = safe(lambda: mapping(unreal.load_asset(path)), [])
        elif kind == "InputAction":
            a = unreal.load_asset(path)
            found["actions"][path] = {"value_type": plain(safe(lambda: a.get_editor_property("value_type")))}
    with open(OUT, "w") as f:
        json.dump(found, f, indent=1)
    log("exit 0")


try:
    run()
except Exception as e:
    log("failed", repr(e))
