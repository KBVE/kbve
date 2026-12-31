"""Turn scene_extract.py's raw scene into the game's scene.json: plain
Python, run by export_city.sh after the pieces are baked.

    python3 -I scene_to_game.py <raw_scene.json> <scene.json>

Every entity the level has is kept; nothing is decided away. What a game
might treat differently is tagged instead, by rule:
  backdrop   a placement more than BACKDROP_BEYOND across from the origin:
             the level's painted skyline for Unreal's fixed camera
  grass      an instance of the level's foliage

scene.json, schema 1 (the game's frame: metres, y up, right-handed, as
glTF; a rotation is a quaternion x, y, z, w; Unreal's (x, y, z) cm is
(x, z, y) / 100 here, its rotation (-x, -z, -y, w)):

  entities   one per thing in the level, each with an id, the actor's name
             and class, at/quat/scale, any tags, and the components it has:
    placed   {piece, mesh, materials?}: piece names the baked glTF under
             pieces/ (a variant where the placement repaints its mesh)
    flags    {shadow, collides, visible}
    instance_of   the instanced component a placement is one instance of
    flags    also {receives_decals}
    decal    {material, half_size}: a box half_size across (metres, the
             entity's scale already in it), projected along its local -x;
             material names an entry of decal_materials
    light    {kind, candelas, colour, temperature?, indirect, volumetric,
             range, size?, barn_door_deg?, shadows} facing its local +x;
             temperature (kelvin) tints it where Unreal used one
    effect   {system, auto_activate}: names an entry of effects
  decal_materials  per decal material: {texture, tint, opacity, roughness?,
             blend, parameters}: texture under decals/ as KTX2, sRGB, the
             tint in its colour and mask times opacity in its alpha; tint
             linear RGB
  effects    per Niagara system, what Python reaches of it: {pieces (the
             baked pieces its mesh renderer draws), emitters, modules}:
             the level's flying traffic, each a stream of vehicles
  environment {sun, sky_light, fog, atmosphere, post_process}: as Unreal
             set them, positions and directions in this frame
  views      the level's cameras: {name, at, quat, fov_deg}, looking down
             their local +x
"""
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from city_export_names import piece_name, variant_name  # noqa: E402

BACKDROP_BEYOND = 1_500.0


def at(loc):
    x, y, z = loc
    return [x / 100.0, z / 100.0, y / 100.0]


def turned(quat):
    x, y, z, w = quat
    return [-x, -z, -y, w]


def swapped(v):
    x, y, z = v
    return [x, z, y]


def rotate(q, v):
    x, y, z, w = q
    vx, vy, vz = v
    cx, cy, cz = y * vz - z * vy, z * vx - x * vz, x * vy - y * vx
    ccx, ccy, ccz = y * cz - z * cy, z * cx - x * cz, x * cy - y * cx
    return [vx + 2 * (w * cx + ccx), vy + 2 * (w * cy + ccy), vz + 2 * (w * cz + ccz)]


def rounded(values, places=4):
    return [round(v, places) for v in values]


def transform(record):
    return {
        "at": rounded(at(record["loc"])),
        "quat": rounded(turned(record["quat"]), 6),
        "scale": rounded(swapped(record["scale"])),
    }


def decals(raw, raw_dir, out_dir):
    """Each decal material as the game draws it: one texture, its colour the
    material's tint and its alpha the material's mask times its opacity, as
    KTX2 (sRGB, mipmapped). The game projects it with a clustered decal,
    which blends a texture's alpha and takes no tint of its own, and the
    GPU-compressed mask could not be tinted once loaded, so the tint is
    baked in here. A material with no mask is its tint, at its opacity, over
    the whole box."""
    import city_to_game
    from PIL import Image

    def srgb(c):
        c = max(0.0, min(1.0, c))
        return 12.92 * c if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055

    found = {}
    folder = os.path.join(out_dir, "decals")
    os.makedirs(folder, exist_ok=True)
    for material, info in raw.get("decal_materials", {}).items():
        vectors, scalars = info.get("vectors", {}), info.get("scalars", {})
        tint = vectors.get("Base Color", [1.0, 1.0, 1.0, 1.0])[:3]
        opacity = max(0.0, min(1.0, scalars.get("Opacity", 1.0)))
        colour = tuple(round(255 * srgb(c)) for c in tint)
        texture = next((t for t in info.get("textures", {}).values() if t.get("file")), None)
        if texture:
            mask = Image.open(os.path.join(raw_dir, "decals", texture["file"]))
            mask = (mask.convert("I").point(lambda v: v / 257) if mask.mode.startswith("I") else mask).convert("L")
            if max(mask.size) > city_to_game.MAX:
                mask = mask.resize((city_to_game.MAX, city_to_game.MAX), Image.LANCZOS)
            alpha = mask.point(lambda v: round(v * opacity))
        else:
            alpha = Image.new("L", (64, 64), round(255 * opacity))
        tinted = Image.new("RGBA", alpha.size, colour + (0,))
        tinted.putalpha(alpha)
        stem = material.rsplit("/", 1)[-1]
        source = os.path.join(folder, stem + ".src.png")
        target = os.path.join(folder, stem + ".ktx2")
        tinted.save(source)
        if os.path.exists(target):
            os.remove(target)
        city_to_game.encode(source, target, "colour")
        entry = {
            "texture": f"decals/{stem}.ktx2",
            "tint": [round(c, 4) for c in tint],
            "opacity": scalars.get("Opacity", 1.0),
            "blend": info.get("blend"),
            "parameters": {"scalars": scalars, "vectors": vectors},
        }
        if "Roughness" in scalars:
            entry["roughness"] = scalars["Roughness"]
        found[material] = entry
    return found


def main():
    src, out = sys.argv[1:3]
    raw = json.load(open(src))
    entities = []
    for i, e in enumerate(raw["entities"]):
        record = {"id": i, "name": e["actor"], "class": e["class"], **transform(e)}
        tags = []
        if "placed" in e:
            placed = e["placed"]
            materials = placed.get("materials")
            record["placed"] = {
                "piece": variant_name(placed["mesh"], materials) if materials else piece_name(placed["mesh"]),
                "mesh": placed["mesh"],
                **({"materials": materials} if materials else {}),
            }
            f = e.get("flags", {})
            record["flags"] = {
                "receives_decals": f.get("receives_decals", True),
                "shadow": f.get("shadow", True),
                "collides": f.get("collision", "QUERY_AND_PHYSICS") not in ("NO_COLLISION", ""),
                "visible": f.get("visible", True) and not f.get("hidden_in_game", False),
            }
            if e.get("instance_of"):
                record["instance_of"] = e["instance_of"]
                tags.append("grass" if "grass" in placed["mesh"].lower() else "instance")
            x, _, z = record["at"]
            if math.hypot(x, z) > BACKDROP_BEYOND:
                tags.append("backdrop")
        if "decal" in e:
            d = e["decal"]
            scale = e["scale"]
            half = [abs(s * k) / 100.0 for s, k in zip(d["size"], scale)]
            record["decal"] = {
                "material": d["material"],
                "half_size": rounded(swapped(half)),
                "sort_order": d.get("sort_order", 0),
                "fade_screen_size": d.get("fade_screen_size", 0.0),
            }
        if "light" in e:
            light = e["light"]
            entry = {
                "kind": light["kind"].replace("Light", "").lower() or "point",
                "candelas": light["intensity"] if light.get("units") == "CANDELAS" else None,
                "intensity": light["intensity"],
                "units": light.get("units"),
                "colour": light["colour"],
                "range": round(light["radius"] / 100.0, 3),
                "shadows": light["shadows"],
                "temperature": light.get("temperature"),
                "indirect": light.get("indirect"),
                "volumetric": light.get("volumetric"),
            }
            if "source_width" in light:
                entry["size"] = [round(light["source_width"] / 100.0, 3), round(light["source_height"] / 100.0, 3)]
            if "barn_door_angle" in light:
                entry["barn_door_deg"] = light["barn_door_angle"]
                entry["barn_door_length"] = round(light.get("barn_door_length", 0.0) / 100.0, 3)
            record["light"] = entry
        if "effect" in e:
            record["effect"] = e["effect"]
        if tags:
            record["tags"] = tags
        entities.append(record)

    env = {}
    for name, value in raw["environment"].items():
        value = dict(value)
        if "loc" in value:
            value.update(transform(value))
            for key in ("loc",):
                value.pop(key)
        if name == "sun":
            value["facing"] = rounded(rotate(value["quat"], [1.0, 0.0, 0.0]), 6)
            value["lux"] = value.pop("intensity")
        if name == "fog":
            value["height"] = value["at"][1]
            value["start_distance"] = (value.get("start_distance") or 0.0) / 100.0
        env[name] = value

    views = []
    for v in raw["views"]:
        fov = None
        if v.get("focal_length") and v.get("sensor_height"):
            fov = math.degrees(2.0 * math.atan(v["sensor_height"] / (2.0 * v["focal_length"])))
        views.append({"name": v["name"], **transform(v), "fov_deg": round(fov, 2) if fov else None})

    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    decal_materials = decals(raw, os.path.dirname(os.path.abspath(src)), os.path.dirname(os.path.abspath(out)))
    effects = {
        system: {
            "pieces": sorted(piece_name(m) for m in info["references"].get("StaticMesh", []) if m.startswith("/Game/")),
            "emitters": [e.split('name: "', 1)[-1].split('"', 1)[0] for e in info.get("emitters", [])],
            "modules": sorted({d.rsplit("/", 1)[-1] for deps in info["references"].values() for d in deps
                               if d.startswith("/Niagara/") and "/Enums/" not in d}),
        }
        for system, info in raw.get("effects", {}).items()
    }
    with open(out, "w") as f:
        json.dump({"schema": 1, "level": raw["level"], "entities": entities, "environment": env, "views": views,
                   "decal_materials": decal_materials, "effects": effects}, f, separators=(",", ":"))
    count = lambda key: sum(1 for e in entities if key in e)  # noqa: E731
    tagged = {}
    for e in entities:
        for t in e.get("tags", []):
            tagged[t] = tagged.get(t, 0) + 1
    print("scene_to_game: decal materials", len(decal_materials), "effects", {k.rsplit("/", 1)[-1]: v["pieces"] for k, v in effects.items()})
    print("scene_to_game:", len(entities), "entities:", count("placed"), "placed,", count("decal"), "decals,",
          count("light"), "lights,", count("effect"), "effects; tags", tagged, "; views", len(views))


if __name__ == "__main__":
    main()
