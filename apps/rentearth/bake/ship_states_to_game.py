"""A ship's other state for the game, from what the bake read of its
blueprints and materials (states.json beside its pieces):

  lit     materials its landed blueprint turns off that its flying one leaves
          on (the reactors' MI_emission_off), with what they are on: the
          sibling instance's colour and intensity (MI_emission's)
  gas     the meshes only the flying blueprint carries (SM_reactor_FX), where
          they stand in the ship's frame, and their material's (M_reactor's)
          two gas colours, power and texture
  jets    the flames' core and outer colours: the gas's
  turrets each turret's head and base pieces, its head's pivot and muzzle
          (measured off the head's mesh: it turns about its own up, its
          barrels along +z)

and the emission tints the glTF baker drops put back in the pieces: an
instance's Emission_tint keeps its strength in emissive_strength and loses
its hue (MI_trim's cyan came out white).

    python3 -I ship_states_to_game.py <work> <live> <landed BP> <flying BP>
"""
import json
import os
import shutil
import struct
import sys

import numpy

work, live, landed_bp, flying_bp = sys.argv[1:5]
bps = json.load(open(os.path.join(live, "blueprints.json")))["blueprints"]
params = json.load(open(os.path.join(live, "material_params.json")))["instances"]
materials = json.load(open(os.path.join(live, "materials.json")))
city = json.load(open(os.path.join(live, "city.json")))
short = lambda path: (path or "").split("/")[-1].split(".")[0]
instance = {short(k): v for k, v in params.items()}


def piece_of(mesh):
    """The piece key a blueprint's mesh was baked as."""
    m = "__" + short(mesh).lower()
    return next((k for k in city["placed"] if m in k + "__" and (k.endswith(m) or (m + "__") in k)), None)


def to_ship(loc, offset):
    """An Unreal location (cm, z up) in the ship's frame (m, y up)."""
    return [loc[0] / 100 + offset[0], loc[2] / 100 + offset[1], loc[1] / 100 + offset[2]]


flying = bps[flying_bp]["components"]
landed = {c["name"]: c for c in bps[landed_bp]["components"]}
# The two frames lined up by a mesh both have and the bake placed.
offset = None
for c in flying:
    key = piece_of(c.get("mesh"))
    if key and c["name"] in landed and len(city["placed"][key]) == 1 and c.get("relative_rotation", {}).get("yaw", 0) == 0:
        at = city["placed"][key][0][:3]
        conv = to_ship(c["relative_location"], [0, 0, 0])
        offset = [a - b for a, b in zip(at, conv)]
        break
if offset is None:
    sys.exit("ship_states: no mesh lines the blueprints up with the bake")

lit, gas_at, gas_mesh = [], [], None
for c in flying:
    was = landed.get(c["name"])
    if was is None:
        if c.get("mesh"):
            gas_mesh = gas_mesh or c["mesh"]
            if short(c["mesh"]) == short(gas_mesh):
                gas_at.append(to_ship(c["relative_location"], offset))
        continue
    for m in was.get("materials") or []:
        off = short(m)
        if off.endswith("_off") and off not in [short(x) for x in c.get("materials") or []]:
            on = instance.get(off[: -len("_off")], {})
            key = piece_of(c.get("mesh"))
            lit.append({"piece": key, "material": off,
                        "colour": on.get("vectors", {}).get("Emissive Color", [1, 1, 1])[:3],
                        "intensity": on.get("scalars", {}).get("Emissive Intensity", 1.0)})

states = {"lit": lit}
fx = os.path.join(work, "states")
if gas_mesh:
    name = short(gas_mesh).lower()
    os.makedirs(os.path.join(live, "fx"), exist_ok=True)
    for f in os.listdir(fx):
        if f.startswith(name):
            shutil.copy(os.path.join(fx, f), os.path.join(live, "fx", f))
        elif f.endswith(".png"):
            # A 16-bit grey 4096 square is loaded as red alone: eight bits,
            # grey in each colour and the alpha, a 1024 square.
            from PIL import Image

            src = Image.open(os.path.join(fx, f))
            grey = (src.convert("I").point(lambda v: v / 257) if src.mode.startswith("I") else src.convert("L")).convert("L")
            grey = grey.resize((1024, 1024), Image.LANCZOS)
            Image.merge("RGBA", (grey, grey, grey, grey)).save(os.path.join(live, "fx", f), optimize=True)
    gltf = json.load(open(os.path.join(fx, name + ".gltf")))
    worn = short((gltf.get("materials") or [{}])[0].get("name"))
    reactor = instance.get(worn) or instance.get("MI_reactor", {})
    base = materials["materials"].get(reactor.get("base") or "", {}) if "base" in reactor else {}
    textures = sorted(f for f in os.listdir(fx) if f.endswith(".png"))
    states["gas"] = {
        "mesh": f"fx/{name}.gltf",
        "texture": f"fx/{textures[0]}" if textures else None,
        "material": worn,
        "colours": [reactor.get("vectors", {}).get("Gas Color 01", [0.4, 0.6, 2.0])[:3],
                    reactor.get("vectors", {}).get("Gas Color 02", [0.2, 0.9, 3.0])[:3]],
        "power": reactor.get("scalars", {}).get("Power", 2.0),
        "contrast": reactor.get("scalars", {}).get("Color Contrast", 1.0),
        "at": gas_at,
    }
    peak = lambda c: [x / max(c) for x in c]
    states["jets"] = {"core": peak(states["gas"]["colours"][0]), "outer": peak(states["gas"]["colours"][1])}


def bounds(gltf_path):
    g = json.load(open(gltf_path))
    pts = []
    for mesh in g["meshes"]:
        for p in mesh["primitives"]:
            a = g["accessors"][p["attributes"]["POSITION"]]
            bv = g["bufferViews"][a["bufferView"]]
            data = open(os.path.join(os.path.dirname(gltf_path), g["buffers"][bv["buffer"]]["uri"]), "rb").read()
            off, stride = bv.get("byteOffset", 0) + a.get("byteOffset", 0), bv.get("byteStride", 12)
            pts += [struct.unpack_from("<3f", data, off + i * stride) for i in range(a["count"])]
    return numpy.array(pts)


heads = [k for k in city["placed"] if "turret_top" in k]
bases = [k for k in city["placed"] if "turret_bot" in k]
if heads and bases:
    v = bounds(os.path.join(live, city["pieces"][heads[0]]["gltf"]))
    far = v[v[:, 2] > 0.8 * v[:, 2].max()]
    states["turrets"] = {
        "head": heads[0], "base": bases[0],
        # Its barrels' height at their roots, and their ends.
        "pivot": [0.0, round(float(far[:, 1].mean()), 3), 0.0],
        "muzzle": [0.0, round(float(far[:, 1].mean()), 3), round(float(v[:, 2].max()), 3)],
    }

with open(os.path.join(live, "states.json"), "w") as f:
    json.dump(states, f, indent=1)
print("ship_states:", len(lit), "lit,", len(gas_at), "gas,", "turrets" in states and "turret rig", "offset", [round(x, 3) for x in offset])

# Emission tints put back: hue in the factor, strength kept.
tinted = {}
for path, inst in materials["instances"].items():
    tint = (inst.get("vectors") or {}).get("Emission_tint")
    if tint and max(tint[:3]) > 0 and any(abs(x - 1.0) > 1e-3 for x in tint[:3]):
        tinted[short(path)] = [x / max(tint[:3]) for x in tint[:3]]
patched = 0
for f in os.listdir(os.path.join(live, "pieces")):
    if not f.endswith(".gltf"):
        continue
    path = os.path.join(live, "pieces", f)
    gltf = json.load(open(path))
    hit = False
    for m in gltf.get("materials", []):
        if m.get("name") in tinted and "emissiveFactor" in m:
            m["emissiveFactor"] = tinted[m["name"]]
            hit = True
    if hit:
        with open(path, "w") as out:
            json.dump(gltf, out, separators=(",", ":"))
        patched += 1
print("ship_states: emission tints put back on", patched, "pieces:", sorted(tinted))
