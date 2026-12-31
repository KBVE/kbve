"""A sliding chair's rail split off its seat, so the seat rides it.

The Spaceship Kit's cockpit chair is one mesh: a rail fixed to the floor,
and the seat on its shoe. Each of its glTFs (full detail and every LOD) is
rewritten as two nodes over the same vertices, `seat` and `rail`, the rail
being the long low pieces of it; the game moves the `seat` node alone
(`seat::slide`). Its meshlet mesh, one piece, is dropped from city.json.

    python3 -I chair_rails.py <ship folder> [piece name part, default __sm_chair]
"""
import glob
import json
import os
import struct
import sys
from collections import defaultdict

LONG = 1.0
LOW = 0.1
FORMATS = {5121: "B", 5123: "H", 5125: "I", 5126: "f"}
WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def read(gltf, blob, index):
    a = gltf["accessors"][index]
    view = gltf["bufferViews"][a["bufferView"]]
    fmt = FORMATS[a["componentType"]]
    n = WIDTH[a["type"]]
    size = struct.calcsize(fmt)
    stride = view.get("byteStride", size * n)
    at = view.get("byteOffset", 0) + a.get("byteOffset", 0)
    return [struct.unpack_from("<" + fmt * n, blob, at + k * stride) for k in range(a["count"])]


def rail_of(positions, indices):
    """Which triangles are the rail's: in pieces long along z and low."""
    parent = list(range(len(positions)))

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    welded = {}
    for i, p in enumerate(positions):
        key = tuple(round(c, 4) for c in p)
        if key in welded:
            parent[find(i)] = find(welded[key])
        else:
            welded[key] = i
    for t in range(0, len(indices), 3):
        a, b, c = indices[t:t + 3]
        parent[find(a)] = find(b)
        parent[find(c)] = find(b)
    parts = defaultdict(list)
    for i in range(len(positions)):
        parts[find(i)].append(positions[i])
    rail = set()
    for root, ps in parts.items():
        zs = [p[2] for p in ps]
        if max(zs) - min(zs) > LONG and max(p[1] for p in ps) < LOW:
            rail.add(root)
    return [find(indices[t]) in rail for t in range(0, len(indices), 3)]


def split(path):
    gltf = json.load(open(path))
    if any(n.get("name") == "rail" for n in gltf["nodes"]):
        return False
    buffer = gltf["buffers"][0]
    bin_path = os.path.join(os.path.dirname(path), buffer["uri"])
    blob = bytearray(open(bin_path, "rb").read())
    prim = gltf["meshes"][0]["primitives"][0]
    positions = read(gltf, blob, prim["attributes"]["POSITION"])
    indices = [i[0] for i in read(gltf, blob, prim["indices"])]
    is_rail = rail_of(positions, indices)
    if not any(is_rail) or all(is_rail):
        return False
    seat, rail = [], []
    for t, r in enumerate(is_rail):
        (rail if r else seat).extend(indices[t * 3:t * 3 + 3])

    def add(values):
        while len(blob) % 4:
            blob.append(0)
        at = len(blob)
        blob.extend(struct.pack("<%dI" % len(values), *values))
        gltf["bufferViews"].append({"buffer": 0, "byteOffset": at, "byteLength": len(values) * 4, "target": 34963})
        gltf["accessors"].append({"bufferView": len(gltf["bufferViews"]) - 1, "componentType": 5125,
                                  "count": len(values), "type": "SCALAR"})
        return len(gltf["accessors"]) - 1

    rail_prim = dict(prim, indices=add(rail))
    prim["indices"] = add(seat)
    gltf["meshes"].append({"name": "rail", "primitives": [rail_prim]})
    seat_node = dict(gltf["nodes"][0], name="seat")
    gltf["nodes"] = [seat_node, {"name": "rail", "mesh": len(gltf["meshes"]) - 1}] + gltf["nodes"][1:]
    for scene in gltf["scenes"]:
        if 0 in scene["nodes"] and 1 not in scene["nodes"]:
            scene["nodes"].append(1)
    buffer["byteLength"] = len(blob)
    open(bin_path, "wb").write(bytes(blob))
    with open(path, "w") as f:
        json.dump(gltf, f, separators=(",", ":"))
    print(f"chair_rails: {os.path.basename(path)}: {len(seat) // 3} seat, {len(rail) // 3} rail triangles")
    return True


def main():
    folder = sys.argv[1]
    part = sys.argv[2] if len(sys.argv) > 2 else "__sm_chair"
    names = set()
    for path in sorted(glob.glob(os.path.join(folder, "pieces", f"*{part}*.gltf"))):
        split(path)
        names.add(os.path.basename(path).split(".")[0])
    city_path = os.path.join(folder, "city.json")
    city = json.load(open(city_path))
    dropped = [n for n in names if city["pieces"].get(n, {}).pop("meshlets", None) is not None]
    if dropped:
        with open(city_path, "w") as f:
            json.dump(city, f, separators=(",", ":"))
        print(f"chair_rails: meshlets dropped for {sorted(dropped)}")


if __name__ == "__main__":
    main()
