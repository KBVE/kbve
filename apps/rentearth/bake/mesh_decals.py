"""Mesh decals Unreal's glTF baker drops (a deferred-decal material bakes to
clear black), rebuilt from their graphs: colour from a vector parameter,
opacity a mask texture times a scalar. Run by export_city.sh after
city_to_game.py.

    python3 -I mesh_decals.py needs <materials.json>        mask textures to export, one a line
    python3 -I mesh_decals.py apply <materials.json> <textures dir> <out folder>

A rebuilt decal is textures/decal_<instance>.png (white, its mask times the
opacity in alpha) and every piece wearing the instance is pointed at it.
"""
import glob
import json
import os
import sys

from PIL import Image

SIDE = 1024


def decals(materials):
    """instance name -> (colour, opacity scale, mask texture package)."""
    found = {}
    for path, inst in materials["instances"].items():
        base = materials["materials"].get((inst.get("parents") or [None])[-1])
        if not base or base.get("domain") != "MD_DEFERRED_DECAL":
            continue
        out = base["outputs"]
        colour = out.get("base_color", {})
        opacity = out.get("opacity", {})
        ins = {i["class"]: i for i in opacity.get("inputs", [])}
        if colour.get("class") != "VectorParameter" or opacity.get("class") != "Multiply" \
                or "TextureSample" not in ins or "ScalarParameter" not in ins:
            print(f"mesh_decals: {path} has a graph this does not rebuild", file=sys.stderr)
            continue
        rgb = inst["vectors"].get(colour["parameter_name"], colour.get("default_value"))[:3]
        scale = inst["scalars"].get(ins["ScalarParameter"]["parameter_name"], ins["ScalarParameter"].get("default_value", 1.0))
        found[path.rsplit("/", 1)[-1]] = (rgb, scale, ins["TextureSample"]["texture"])
    return found


def apply(materials, textures, out):
    rebuilt = decals(materials)
    index = json.load(open(os.path.join(textures, "textures.json")))["textures"]
    os.makedirs(os.path.join(out, "textures"), exist_ok=True)
    for name, (rgb, scale, mask) in rebuilt.items():
        src = Image.open(os.path.join(textures, index[mask]["file"]))
        peak = 65535.0 if src.mode.startswith("I") else 255.0
        level = (src.convert("I") if src.mode.startswith("I") else src.convert("L")).convert("F")
        gain = scale * 255.0 / peak
        alpha = level.point(lambda v: v * gain).convert("L").resize((SIDE, SIDE), Image.LANCZOS)
        img = Image.new("RGBA", alpha.size, (255, 255, 255, 255))
        img.putalpha(alpha)
        img.save(os.path.join(out, "textures", f"decal_{name}.png"), optimize=True)
    pieces = 0
    for path in glob.glob(os.path.join(out, "pieces", "*.gltf")):
        gltf = json.load(open(path))
        hit = [m for m in gltf.get("materials", []) if m.get("name") in rebuilt]
        if not hit:
            continue
        for m in hit:
            rgb, _, _ = rebuilt[m["name"]]
            gltf.setdefault("images", []).append({"uri": f"../textures/decal_{m['name']}.png", "mimeType": "image/png"})
            gltf.setdefault("samplers", []).append({"minFilter": 9987, "magFilter": 9729})
            gltf.setdefault("textures", []).append({"source": len(gltf["images"]) - 1, "sampler": len(gltf["samplers"]) - 1})
            m["pbrMetallicRoughness"] = {"baseColorFactor": [*rgb, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.5,
                                         "baseColorTexture": {"index": len(gltf["textures"]) - 1}}
            m["alphaMode"] = "BLEND"
        with open(path, "w") as f:
            json.dump(gltf, f, separators=(",", ":"))
        pieces += 1
    print(f"mesh_decals: {len(rebuilt)} decal materials rebuilt on {pieces} pieces")


if __name__ == "__main__":
    mode, mats = sys.argv[1], json.load(open(sys.argv[2]))
    if mode == "needs":
        print("\n".join(sorted({mask for _, _, mask in decals(mats).values()})))
    else:
        apply(mats, sys.argv[3], sys.argv[4])
