"""Rewrite a .glb's skins into what bevy can draw.

Unreal exports up to eight influences a vertex, as JOINTS_0/WEIGHTS_0 and
JOINTS_1/WEIGHTS_1; bevy reads the first set only, and a vertex weighted
mostly by the second was flung at the camera. The strongest four of the eight
are kept, scaled to sum to one.

bevy's glTF loader also takes at most 256 joints a skin; a MetaHuman's body
has 342 and its face 875, most of them rig controls no vertex of a light LOD
follows. Each skin is cut to the joints its vertices use, and the vertices'
joint indices and the inverse bind matrices renumbered to match.

The new JOINTS_0/WEIGHTS_0 (u16, f32) and bind matrices are appended to the
binary chunk.

    python3 -I four_weights.py model.glb [...]
"""
import json
import struct
import sys

COMPONENT = {5121: ("B", 1), 5123: ("H", 2), 5125: ("I", 4), 5126: ("f", 4)}
NORMALIZED_MAX = {5121: 255.0, 5123: 65535.0}


def read(gltf, blob, index):
    accessor = gltf["accessors"][index]
    view = gltf["bufferViews"][accessor["bufferView"]]
    code, size = COMPONENT[accessor["componentType"]]
    count = accessor["count"]
    stride = view.get("byteStride", size * 4)
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    rows = []
    for i in range(count):
        at = start + i * stride
        row = list(struct.unpack_from("<4" + code, blob, at))
        if code != "f" and accessor.get("normalized"):
            row = [v / NORMALIZED_MAX[accessor["componentType"]] for v in row]
        rows.append(row)
    return rows


def append(gltf, blob, data, component, kind, count, normalized=False):
    while len(blob) % 4:
        blob.append(0)
    offset = len(blob)
    blob.extend(data)
    gltf["bufferViews"].append({"buffer": 0, "byteOffset": offset, "byteLength": len(data)})
    accessor = {"bufferView": len(gltf["bufferViews"]) - 1, "componentType": component, "count": count, "type": kind}
    if normalized:
        accessor["normalized"] = True
    gltf["accessors"].append(accessor)
    return len(gltf["accessors"]) - 1


def rewrite(path):
    raw = open(path, "rb").read()
    magic, version, _ = struct.unpack_from("<III", raw, 0)
    assert magic == 0x46546C67, f"{path} is not a .glb"
    json_len, _ = struct.unpack_from("<II", raw, 12)
    gltf = json.loads(raw[20 : 20 + json_len])
    bin_at = 20 + json_len
    bin_len, _ = struct.unpack_from("<II", raw, bin_at)
    blob = bytearray(raw[bin_at + 8 : bin_at + 8 + bin_len])

    skin_of = {}
    for node in gltf.get("nodes", []):
        if "mesh" in node and "skin" in node:
            skin_of[node["mesh"]] = node["skin"]

    # Every skinned primitive's strongest four, before anything is renumbered.
    kept = []
    used = {}
    for m, mesh in enumerate(gltf.get("meshes", [])):
        if m not in skin_of:
            continue
        for primitive in mesh["primitives"]:
            attributes = primitive["attributes"]
            if "JOINTS_0" not in attributes:
                continue
            joints = read(gltf, blob, attributes["JOINTS_0"])
            weights = read(gltf, blob, attributes["WEIGHTS_0"])
            if "JOINTS_1" in attributes:
                joints = [a + b for a, b in zip(joints, read(gltf, blob, attributes["JOINTS_1"]))]
                weights = [a + b for a, b in zip(weights, read(gltf, blob, attributes["WEIGHTS_1"]))]
            four = []
            for js, ws in zip(joints, weights):
                strongest = sorted(zip(ws, js), reverse=True)[:4]
                total = sum(w for w, _ in strongest) or 1.0
                four.append([(w / total, int(j)) for w, j in strongest])
            kept.append((primitive, skin_of[m], four))
            for vertex in four:
                used.setdefault(skin_of[m], set()).update(j for w, j in vertex if w > 0.0)

    # Each skin cut to its used joints.
    renumber = {}
    for s, skin in enumerate(gltf.get("skins", [])):
        keep = sorted(used.get(s, set()) or {0})
        renumber[s] = {old: new for new, old in enumerate(keep)}
        before = len(skin["joints"])
        if "inverseBindMatrices" in skin:
            accessor = gltf["accessors"][skin["inverseBindMatrices"]]
            view = gltf["bufferViews"][accessor["bufferView"]]
            start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
            matrices = bytearray()
            for old in keep:
                matrices += blob[start + old * 64 : start + old * 64 + 64]
            skin["inverseBindMatrices"] = append(gltf, blob, matrices, 5126, "MAT4", len(keep))
        skin["joints"] = [skin["joints"][old] for old in keep]
        print(f"four_weights: {path}: skin {skin.get('name', s)}: {before} joints, {len(keep)} used")
        if len(keep) > 256:
            print(f"four_weights: {path}: skin {skin.get('name', s)} still has more than bevy's 256")

    for primitive, s, four in kept:
        attributes = primitive["attributes"]
        out_joints, out_weights = bytearray(), bytearray()
        for vertex in four:
            vertex = vertex + [(0.0, vertex[0][1])] * (4 - len(vertex))
            out_joints += struct.pack("<4H", *(renumber[s].get(j, 0) for _, j in vertex))
            out_weights += struct.pack("<4f", *(w for w, _ in vertex))
        count = len(four)
        attributes["JOINTS_0"] = append(gltf, blob, out_joints, 5123, "VEC4", count)
        attributes["WEIGHTS_0"] = append(gltf, blob, out_weights, 5126, "VEC4", count)
        attributes.pop("JOINTS_1", None)
        attributes.pop("WEIGHTS_1", None)

    while len(blob) % 4:
        blob.append(0)
    gltf["buffers"][0]["byteLength"] = len(blob)
    text = json.dumps(gltf, separators=(",", ":")).encode()
    while len(text) % 4:
        text += b" "
    out = struct.pack("<III", magic, version, 12 + 8 + len(text) + 8 + len(blob))
    out += struct.pack("<II", len(text), 0x4E4F534A) + text
    out += struct.pack("<II", len(blob), 0x004E4942) + bytes(blob)
    open(path, "wb").write(out)


for path in sys.argv[1:]:
    rewrite(path)
