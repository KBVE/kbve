"""Materials the glTF baker flattened, rebuilt from their graphs' own inputs.
A master material that samples its colour through parallax occlusion (the
Spaceship Kit's M_Master_kit) bakes, for some instances, to one flat colour:
the ship's interior walls (MI_metal_pannel_interior) came out plain tan. Such
an instance is drawn instead with its source colour and normal maps, tinted
by its Base Color and repeated by its Tiling, as the graph samples them.

    python3 -I flat_bakes.py needs <work> <materials.json>          textures to export, one a line
    python3 -I flat_bakes.py apply <work> <materials.json> <textures dir> <out folder>

A material is flat when the colour its full-detail piece baked varies less
than FLAT (a 0-255 standard deviation) and its instance names a Color map.
"""
import glob
import io
import json
import os
import struct
import sys

from PIL import Image, ImageStat

FLAT = 6.0
SIDE = 2048


def glb(path):
    data = open(path, "rb").read()
    length = struct.unpack_from("<I", data, 12)[0]
    doc = json.loads(data[20:20 + length])
    at = 20 + length
    return doc, data[at + 8: at + 8 + struct.unpack_from("<I", data, at)[0]]


def baked(work):
    """Each material's baked colour, from the first full-detail piece wearing it."""
    found = {}
    for path in sorted(glob.glob(os.path.join(work, "gltf", "*.glb"))):
        if ".lod" in path:
            continue
        doc, blob = glb(path)
        for m in doc.get("materials", []):
            t = (m.get("pbrMetallicRoughness") or {}).get("baseColorTexture")
            if m.get("name") in found or t is None:
                continue
            view = doc["bufferViews"][doc["images"][doc["textures"][t["index"]]["source"]]["bufferView"]]
            at = view.get("byteOffset", 0)
            found[m["name"]] = Image.open(io.BytesIO(blob[at: at + view["byteLength"]])).convert("RGB")
    return found


def flattened(work, materials):
    """instance name -> (colour map, normal map, tint, tiling) for each flat bake."""
    out = {}
    instances = {path.rsplit("/", 1)[-1]: inst for path, inst in materials["instances"].items()}
    for name, image in baked(work).items():
        inst = instances.get(name) or {}
        colour = (inst.get("textures") or {}).get("Color")
        if not colour or "default" in colour.lower():
            continue
        spread = sum(ImageStat.Stat(image.resize((128, 128))).stddev) / 3
        if spread >= FLAT:
            continue
        tint = (inst.get("vectors") or {}).get("Base Color", [1.0, 1.0, 1.0])[:3]
        tiling = (inst.get("scalars") or {}).get("Tiling", 1.0)
        out[name] = (colour, (inst.get("textures") or {}).get("Normal"), tint, tiling)
    return out


def apply(work, materials, textures, out):
    flat = flattened(work, materials)
    index = json.load(open(os.path.join(textures, "textures.json")))["textures"]
    os.makedirs(os.path.join(out, "textures"), exist_ok=True)
    written = {}
    for colour, normal, _, _ in flat.values():
        # Unreal's normal maps are DirectX-handed, glTF's OpenGL: green flipped.
        for package in (colour, normal):
            if not package or package in written or package not in index:
                continue
            name = "rebuilt_" + package.rsplit("/", 1)[-1] + ".png"
            img = Image.open(os.path.join(textures, index[package]["file"])).convert("RGB")
            if package == normal:
                r, g, b = img.split()
                img = Image.merge("RGB", (r, g.point(lambda v: 255 - v), b))
            img.resize((SIDE, SIDE), Image.LANCZOS).save(os.path.join(out, "textures", name), optimize=True)
            written[package] = name
    pieces = 0
    for path in glob.glob(os.path.join(out, "pieces", "*.gltf")):
        gltf = json.load(open(path))
        hit = False
        for m in gltf.get("materials", []):
            if m.get("name") not in flat:
                continue
            colour, normal, tint, tiling = flat[m["name"]]

            def texture(package):
                uri = "../textures/" + written[package]
                images = gltf.setdefault("images", [])
                textures = gltf.setdefault("textures", [])
                found = [n for n, t in enumerate(textures) if images[t["source"]].get("uri") == uri]
                if not found:
                    images.append({"uri": uri, "mimeType": "image/png"})
                    gltf.setdefault("samplers", []).append({"minFilter": 9987, "magFilter": 9729})
                    textures.append({"source": len(images) - 1, "sampler": len(gltf["samplers"]) - 1})
                    found = [len(textures) - 1]
                return {"index": found[0],
                        "extensions": {"KHR_texture_transform": {"scale": [tiling, tiling]}}}

            if colour in written:
                pbr = m.setdefault("pbrMetallicRoughness", {})
                pbr["baseColorTexture"] = texture(colour)
                pbr["baseColorFactor"] = [*tint, 1.0]
                hit = True
            if normal in written:
                m["normalTexture"] = texture(normal)
        if hit:
            used = gltf.setdefault("extensionsUsed", [])
            if "KHR_texture_transform" not in used:
                used.append("KHR_texture_transform")
            with open(path, "w") as f:
                json.dump(gltf, f, separators=(",", ":"))
            pieces += 1
    print(f"flat_bakes: {sorted(flat)} rebuilt on {pieces} pieces")


if __name__ == "__main__":
    mode, work, mats = sys.argv[1], sys.argv[2], json.load(open(sys.argv[3]))
    if mode == "needs":
        print("\n".join(sorted({p for c, n, _, _ in flattened(work, mats).values() for p in (c, n) if p})))
    else:
        apply(work, mats, sys.argv[4], sys.argv[5])
