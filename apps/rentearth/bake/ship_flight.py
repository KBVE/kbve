"""How a pack's ship pawn flies, read off its blueprint (blueprints.json, from
blueprint_extract.py) into flight.json for the game, in metres and degrees:

  cruise            the speed its tick sets along its nose (m/s)
  turn              yaw, pitch and roll: the torque each input's full throw
                    adds (deg/s^2, as an acceleration), by the axis it turns
                    about (up, right, forward)
  angular_damping, linear_damping, mass   its root body's
  camera            its spring arm's length and rise (m), position and turn
                    lag, and the camera's field of view (deg)

    python3 -I ship_flight.py <blueprints.json> <pawn path> <flight.json>
"""
import json
import sys

AXES = {"GetUpVector": "yaw", "GetRightVector": "pitch", "GetForwardVector": "roll"}


def run(blueprints, pawn, out):
    bp = json.load(open(blueprints))["blueprints"][pawn]
    nodes = {n["name"]: n for n in bp["graph"]}
    values = bp.get("variables", {})

    def inputs(node):
        """Its input pins, once each: a node in two graphs lists them twice."""
        seen = {}
        for p in node["pins"]:
            if not p["out"] and p["pin"] not in seen:
                seen[p["pin"]] = p
        return seen.values()

    def scale(op):
        """A multiply's numbers: its constants and the variables it reads."""
        k, axis = 1.0, None
        for p in inputs(op):
            if p["links"]:
                for link in p["links"]:
                    src = nodes.get(link, {})
                    if src.get("variable") in values and isinstance(values[src["variable"]], (int, float)):
                        k *= values[src["variable"]]
                    axis = axis or AXES.get(src.get("function"))
            elif p["type"] in ("real", "float", "double") and p["default"] not in (None, ""):
                k *= float(p["default"])
        return k, axis

    def fed(node, pin):
        p = next((p for p in inputs(node) if p["pin"] == pin), None)
        return [nodes[l] for l in (p["links"] if p else []) if l in nodes]

    cruise, turn = None, {}
    for n in nodes.values():
        if n.get("function") == "SetPhysicsLinearVelocity":
            for op in fed(n, "NewVel"):
                cruise = scale(op)[0] / 100.0
        if n.get("function") == "AddTorqueInDegrees":
            for op in fed(n, "Torque"):
                k, axis = scale(op)
                if axis:
                    turn[axis] = k
    comps = {c["name"]: c for c in bp["components"]}
    arm = next((c for c in comps.values() if c["class"] == "SpringArmComponent"), {})
    eye = next((c for c in comps.values() if c["class"] == "CameraComponent"), {})
    body = bp.get("body") or {}
    flight = {
        "source": pawn,
        "cruise": cruise,
        "turn": turn,
        "angular_damping": body.get("angular_damping"),
        "linear_damping": body.get("linear_damping"),
        "mass": body.get("mass_in_kg_override"),
        "camera": {
            "arm": arm.get("target_arm_length", 0.0) / 100.0,
            "rise": (arm.get("socket_offset") or [0, 0, 0])[2] / 100.0,
            "lag": arm.get("camera_lag_speed") if arm.get("enable_camera_lag") else None,
            "turn_lag": arm.get("camera_rotation_lag_speed") if arm.get("enable_camera_rotation_lag") else None,
            "fov": eye.get("field_of_view"),
        },
    }
    missing = [k for k in ("cruise", "angular_damping") if flight[k] is None] + [a for a in AXES.values() if a not in turn]
    if missing:
        sys.exit(f"ship_flight: {pawn} gives no {', '.join(missing)}")
    with open(out, "w") as f:
        json.dump(flight, f, indent=1)
    print("ship_flight:", json.dumps(flight))


if __name__ == "__main__":
    run(*sys.argv[1:4])
