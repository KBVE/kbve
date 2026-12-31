"""Turn Unreal's city export into the game's: run by export_city.sh.

    python3 -I city_to_game.py <export folder> <out folder>

The export folder holds a .glb a piece from city_export.py, its pieces.json
and the raw layout from city_layout.py. Out of it:

  pieces/<name>.gltf + .bin   each piece, its images taken out to textures/
  textures/<hash>.ktx2        every map once: the same material baked on two
                              pieces gives the same bytes, kept once; none
                              larger than RENTEARTH_CITY_TEXTURE (2048), as
                              Basis UASTC with mipmaps (or .png, see FORMAT)
  pieces/<name>.lod<N>.gltf   each coarser LOD: its geometry, the full
                              detail's materials
  city.json                   where everything stands, in the game's frame

A material Unreal calls masked whose baked colour has no texel under its cut
is made opaque: the pack masks whole trim sheets that cut nothing, and only
an opaque piece can be drawn as a meshlet mesh. A piece whose materials are
all opaque, lit and solid is marked `opaque` in city.json for that.

Unreal's frame is centimetres, x forward, y right, z up, left-handed; the
game's (glTF's, bevy's) is metres, y up, right-handed. Unreal's glTF exporter
writes a point (x, y, z) as (x, z, y) / 100, so a placement is turned the
same way: its location swapped and scaled, its rotation reflected through
the swap (a quaternion (x, y, z, w) becomes (-x, -z, -y, w)) and its scale's
y and z swapped.

city.json:
  pieces   name -> {gltf, opaque, triangles, lods: [{gltf, from, triangles}]},
           each LOD drawn from `from` metres off to the next one's `from`
  placed   name -> [[tx, ty, tz, qx, qy, qz, qw, sx, sy, sz], ...]
  lights   [{kind, at, quat, facing, colour, intensity, ...}]
  decals   [{material, at, quat, half_size}]
  effects  [{system, at, quat}]
"""
import hashlib
import io
import json
import math
import os
import struct
import sys

from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from city_export_names import piece_name, variant_name  # noqa: E402

MAX = int(os.environ.get("RENTEARTH_CITY_TEXTURE", "2048"))
# ktx2 (the default): Basis UASTC with mipmaps, RDO and Zstandard, which bevy
# transcodes to BC7 as it loads (its ktx2, zstd and basis-universal
# features): a quarter of the GPU memory of the same map raw, and mipmapped.
# png: the maps as they are, for a look at them or a build without those.
FORMAT = os.environ.get("RENTEARTH_CITY_TEXTURE_FORMAT", "ktx2")
BASISU = os.environ.get("BASISU", "basisu")
# How each map is encoded, by what a material uses it as: colour as sRGB,
# a normal map tuned as one, and data (roughness, metal, occlusion) linear.
ROLE_FLAGS = {"colour": ["-mip_srgb"], "normal": ["-normal_map"], "data": ["-linear"]}
JOBS = []


def at(loc):
    x, y, z = loc
    return [x / 100.0, z / 100.0, y / 100.0]


def turned(quat):
    x, y, z, w = quat
    return [-x, -z, -y, w]


def scaled(scale):
    x, y, z = scale
    return [x, z, y]


def rotate(q, v):
    x, y, z, w = q
    vx, vy, vz = v
    # v + 2w(q x v) + 2 q x (q x v)
    cx, cy, cz = y * vz - z * vy, z * vx - x * vz, x * vy - y * vx
    ccx, ccy, ccz = y * cz - z * cy, z * cx - x * cz, x * cy - y * cx
    return [vx + 2 * (w * cx + ccx), vy + 2 * (w * cy + ccy), vz + 2 * (w * cz + ccz)]


def check_frame():
    """The reflected quaternion turns a swapped vector as the original turns
    the vector: R' (Pv) == P (R v)."""
    q = [0.1, 0.7, -0.3, 0.64]
    n = math.sqrt(sum(c * c for c in q))
    q = [c / n for c in q]
    v = [0.3, -1.2, 2.5]
    swap = lambda u: [u[0], u[2], u[1]]  # noqa: E731
    a, b = rotate(turned(q), swap(v)), swap(rotate(q, v))
    assert all(abs(i - j) < 1e-9 for i, j in zip(a, b)), (a, b)


def read_glb(path):
    data = open(path, "rb").read()
    doc, binary, at_ = None, b"", 12
    while at_ < len(data):
        size, kind = struct.unpack_from("<I4s", data, at_)
        chunk = data[at_ + 8 : at_ + 8 + size]
        if kind == b"JSON":
            doc = json.loads(chunk)
        elif kind == b"BIN\x00":
            binary = chunk
        at_ += 8 + size
    return doc, binary


def view_bytes(doc, binary, index):
    view = doc["bufferViews"][index]
    start = view.get("byteOffset", 0)
    return binary[start : start + view["byteLength"]]


def shrunk(png):
    image = Image.open(io.BytesIO(png))
    image.load()
    if max(image.size) > MAX:
        s = MAX / max(image.size)
        image = image.resize((max(1, round(image.width * s)), max(1, round(image.height * s))), Image.LANCZOS)
    if image.mode == "RGBA" and image.getchannel("A").getextrema() == (255, 255):
        image = image.convert("RGB")
    out = io.BytesIO()
    image.save(out, "PNG", optimize=True)
    return out.getvalue(), image


def roles(doc):
    """What each image of a glTF is used as: colour, normal or data."""
    by_texture = {}
    for material in doc.get("materials", []):
        pbr = material.get("pbrMetallicRoughness", {})
        for slot, role in (
            (pbr.get("baseColorTexture"), "colour"),
            (material.get("emissiveTexture"), "colour"),
            (material.get("normalTexture"), "normal"),
            (pbr.get("metallicRoughnessTexture"), "data"),
            (material.get("occlusionTexture"), "data"),
        ):
            if slot is not None:
                by_texture.setdefault(slot["index"], role)
    return {doc["textures"][t]["source"]: role for t, role in by_texture.items()}


def encode(png_path, ktx2_path, role):
    """One map to KTX2 (UASTC, mipmapped, RDO, Zstandard) through basisu."""
    import subprocess

    folder = os.path.dirname(ktx2_path)
    args = [BASISU, "-uastc", "-uastc_rdo_l", "1.0", "-mipmap", "-ktx2", *ROLE_FLAGS[role],
            "-output_file", os.path.basename(ktx2_path), os.path.abspath(png_path)]
    done = subprocess.run(args, cwd=folder, capture_output=True, text=True)
    if done.returncode != 0 or not os.path.exists(ktx2_path):
        raise RuntimeError(f"basisu failed on {png_path}: {done.stdout[-400:]} {done.stderr[-400:]}")
    os.remove(png_path)


def cuts(image, cutoff):
    """Whether a baked colour has any texel under the mask's cut."""
    if image.mode != "RGBA":
        return False
    low = image.getchannel("A").getextrema()[0]
    return low < 255 * cutoff


def piece(name, src, out):
    doc, binary = read_glb(src)
    image_views = {img["bufferView"] for img in doc.get("images", []) if "bufferView" in img}
    used_as = roles(doc)
    images = {}
    for i, img in enumerate(doc.get("images", [])):
        png, image = shrunk(view_bytes(doc, binary, img["bufferView"]))
        role = used_as.get(i, "colour")
        # The role is in the name: one map used two ways is encoded twice.
        digest = hashlib.sha1(png + role.encode()).hexdigest()[:16]
        images[i] = image
        label = img.get("name", digest)
        if FORMAT == "png":
            path = os.path.join(out, "textures", digest + ".png")
            if not os.path.exists(path):
                with open(path, "wb") as f:
                    f.write(png)
            doc["images"][i] = {"uri": f"../textures/{digest}.png", "mimeType": "image/png", "name": label}
            continue
        path = os.path.join(out, "textures", digest + ".ktx2")
        if not os.path.exists(path) and not any(job[1] == path for job in JOBS):
            source = os.path.join(out, "textures", digest + ".src.png")
            with open(source, "wb") as f:
                f.write(png)
            JOBS.append((source, path, role))
        # bevy reads a ktx2 by its uri's extension; it does not take the
        # KHR_texture_basisu extension's syntax (bevyengine/bevy#19104).
        doc["images"][i] = {"uri": f"../textures/{digest}.ktx2", "mimeType": "image/ktx2", "name": label}

    # Bevy reads two UV sets; a third (the holograms' panning) is warned
    # about on every load and never used.
    for mesh in doc.get("meshes", []):
        for primitive in mesh["primitives"]:
            for key in [k for k in primitive["attributes"] if k.startswith("TEXCOORD_") and int(k[9:]) >= 2]:
                del primitive["attributes"][key]
            # Bevy reads one vertex colour set; a second is warned about on
            # every load and never used.
            for key in [k for k in primitive["attributes"] if k.startswith("COLOR_") and int(k[6:]) >= 1]:
                del primitive["attributes"][key]

    opaque = True
    for material in doc.get("materials", []):
        if material.get("alphaMode") == "MASK":
            colour = material.get("pbrMetallicRoughness", {}).get("baseColorTexture")
            image = images.get(doc["textures"][colour["index"]]["source"]) if colour else None
            if image is None or not cuts(image, material.get("alphaCutoff", 0.5)):
                material.pop("alphaMode")
                material.pop("alphaCutoff", None)
        extensions = material.get("extensions", {})
        if material.get("alphaMode") in ("MASK", "BLEND") or "KHR_materials_unlit" in extensions or "KHR_materials_transmission" in extensions:
            opaque = False

    write(doc, binary, image_views, name, out)
    return {"gltf": f"pieces/{name}.gltf", "opaque": opaque, "triangles": triangles(doc)}, doc


def write(doc, binary, image_views, stem, out):
    """A glTF and its .bin under pieces/: the binary without the images, every
    other view packed again, aligned."""
    packed, remap, views = bytearray(), {}, []
    for i, view in enumerate(doc["bufferViews"]):
        if i in image_views:
            continue
        packed.extend(b"\0" * (-len(packed) % 4))
        remap[i] = len(remap)
        chunk = view_bytes(doc, binary, i)
        view = dict(view, byteOffset=len(packed), buffer=0)
        packed.extend(chunk)
        views.append(view)
    doc["bufferViews"] = views
    for accessor in doc.get("accessors", []):
        if "bufferView" in accessor:
            accessor["bufferView"] = remap[accessor["bufferView"]]
    doc["buffers"] = [{"uri": stem + ".bin", "byteLength": len(packed)}]
    with open(os.path.join(out, "pieces", stem + ".bin"), "wb") as f:
        f.write(packed)
    with open(os.path.join(out, "pieces", stem + ".gltf"), "w") as f:
        json.dump(doc, f, separators=(",", ":"))


def triangles(doc):
    return sum(
        doc["accessors"][primitive["indices"]]["count"] // 3
        for mesh in doc.get("meshes", [])
        for primitive in mesh["primitives"]
        if "indices" in primitive
    )


def coarse(stem, src, out, full):
    """A coarser LOD of a piece: its own geometry, wearing the full detail's
    materials (matched by name), so it carries no maps of its own."""
    doc, binary = read_glb(src)
    for mesh in doc.get("meshes", []):
        for primitive in mesh["primitives"]:
            for key in [k for k in primitive["attributes"] if k.startswith("TEXCOORD_") and int(k[9:]) >= 2]:
                del primitive["attributes"][key]
    by_name = {m.get("name"): i for i, m in enumerate(full.get("materials", []))}
    own = doc.get("materials", [])
    for mesh in doc.get("meshes", []):
        for primitive in mesh["primitives"]:
            if "material" in primitive:
                name = own[primitive["material"]].get("name")
                if name not in by_name:
                    raise SystemExit(f"city_to_game: {stem} wears {name}, which its full detail does not")
                primitive["material"] = by_name[name]
    for key in ("materials", "textures", "images", "samplers"):
        if key in full:
            doc[key] = full[key]
        else:
            doc.pop(key, None)
    write(doc, binary, set(), stem, out)
    return triangles(doc)


# The game's camera: its vertical field of view, for turning Unreal's LOD
# screen sizes into distances. Unreal's screen size is a bounding sphere's
# diameter over the screen's height, its projection's scale 1 at 90 degrees.
FOV = math.radians(float(os.environ.get("RENTEARTH_CITY_FOV", "45")))


def reach(gltf_path):
    """How far the piece reaches from its origin, metres: its bounds'
    farthest corner. The game measures LOD distance from a placement's
    origin, so it hands over at a LOD's `from` plus this (times the
    placement's scale): no part of the piece nearer than `from`."""
    doc = json.load(open(gltf_path))
    low, high = [math.inf] * 3, [-math.inf] * 3
    for mesh in doc.get("meshes", []):
        for primitive in mesh["primitives"]:
            accessor = doc["accessors"][primitive["attributes"]["POSITION"]]
            low = [min(a, b) for a, b in zip(low, accessor["min"])]
            high = [max(a, b) for a, b in zip(high, accessor["max"])]
    if low[0] > high[0]:
        return 0.0
    return round(math.sqrt(sum(max(abs(lo), abs(hi)) ** 2 for lo, hi in zip(low, high))), 2)


def switch_at(radius, screen_size):
    """How far from the camera a piece of this radius fills this share of
    the screen's height: where Unreal would switch to the LOD with it."""
    return radius / (screen_size * math.tan(FOV / 2.0))


def main():
    src, out = sys.argv[1:3]
    check_frame()
    os.makedirs(os.path.join(out, "pieces"), exist_ok=True)
    os.makedirs(os.path.join(out, "textures"), exist_ok=True)
    pieces_src = json.load(open(os.path.join(src, "gltf", "pieces.json")))
    raw = json.load(open(os.path.join(src, "raw.json")))
    pieces = {}
    for name in sorted(pieces_src):
        pieces[name], full = piece(name, os.path.join(src, "gltf", name + ".glb"), out)
        made = pieces_src[name]
        lods = []
        for lod in range(1, made.get("lods", 1)):
            stem = f"{name}.lod{lod}"
            glb = os.path.join(src, "gltf", stem + ".glb")
            if not os.path.exists(glb):
                break
            sizes = made.get("screen_sizes", [])
            distance = (
                switch_at(made["radius"], sizes[lod])
                if lod < len(sizes) and sizes[lod] > 0 and made.get("radius")
                else made.get("radius", 10.0) * 2.0 ** (lod + 2)
            )
            lods.append({"gltf": f"pieces/{stem}.gltf", "from": round(distance, 1), "triangles": coarse(stem, glb, out, full)})
        if lods:
            pieces[name]["lods"] = lods
        pieces[name]["reach"] = reach(os.path.join(out, pieces[name]["gltf"]))
        print("city_to_game: piece", name, pieces[name]["triangles"], "opaque" if pieces[name]["opaque"] else "standard",
              "lods at", [l["from"] for l in lods])
    if JOBS:
        from concurrent.futures import ThreadPoolExecutor

        print("city_to_game: encoding", len(JOBS), "maps to KTX2", flush=True)
        with ThreadPoolExecutor(max_workers=int(os.environ.get("RENTEARTH_CITY_ENCODERS", "4"))) as pool:
            list(pool.map(lambda job: encode(*job), JOBS))

    placed, missing = {}, set()
    for p in raw["placed"]:
        name = variant_name(p["mesh"], p["materials"]) if p.get("materials") else piece_name(p["mesh"])
        if name not in pieces:
            missing.add(name)
            continue
        placed.setdefault(name, []).append(
            [round(v, 4) for v in at(p["loc"]) + turned(p["quat"]) + scaled(p["scale"])]
        )
    lights = []
    for light in raw["lights"]:
        q = turned(light["quat"])
        entry = {k: v for k, v in light.items() if k not in ("loc", "quat", "scale", "actor")}
        entry.update(at=at(light["loc"]), quat=q, facing=rotate(q, [1.0, 0.0, 0.0]))
        lights.append(entry)
    decals = [
        {"material": d["material"], "at": at(d["loc"]), "quat": turned(d["quat"]), "half_size": [v / 100.0 for v in scaled(d["size"])]}
        for d in raw["decals"]
    ]
    effects = [{"system": e["system"], "at": at(e["loc"]), "quat": turned(e["quat"])} for e in raw["effects"]]
    with open(os.path.join(out, "city.json"), "w") as f:
        json.dump(
            {"level": raw["level"], "pieces": pieces, "placed": placed, "lights": lights, "decals": decals, "effects": effects},
            f,
            separators=(",", ":"),
        )
    textures = len(os.listdir(os.path.join(out, "textures")))
    print(
        "city_to_game:", len(pieces), "pieces,", sum(map(len, placed.values())), "placed,",
        textures, "textures,", sum(1 for p in pieces.values() if p["opaque"]), "opaque",
    )
    if missing:
        print("city_to_game: placed but not exported:", sorted(missing))


if __name__ == "__main__":
    main()
