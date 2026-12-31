"""Give a .glb's hair thinner copies of itself for the distance. Hair is
cards, strips of a few triangles each carrying a lock in its alpha, and three
fifths of a figure's triangles; far off, a third or a fifth of the cards
draw the same head of hair. Each mesh whose material is named `hair_*` gets
two more beside it, `<name>.thin3` and `<name>.thin5`, on the same vertices
with every third and every fifth card's triangles, which the game shows by
how far the figure is from the eye.

    python3 -I apps/rentearth/bake/hair_lods.py <file.glb>...
"""
import json
import os
import struct
import sys

THIN = (3, 5)
INDEX = {5123: ("H", 2), 5125: ("I", 4)}


def chunks(data):
    at = 12
    while at < len(data):
        size, kind = struct.unpack_from("<I4s", data, at)
        yield kind, data[at + 8 : at + 8 + size]
        at += 8 + size


def cards(indices):
    """The triangles of each card: those joined through shared vertices."""
    parent = {}

    def find(v):
        while parent.setdefault(v, v) != v:
            parent[v] = parent[parent[v]]
            v = parent[v]
        return v

    triangles = [indices[i : i + 3] for i in range(0, len(indices), 3)]
    for a, b, c in triangles:
        parent[find(b)] = find(a)
        parent[find(c)] = find(a)
    grouped = {}
    for triangle in triangles:
        grouped.setdefault(find(triangle[0]), []).append(triangle)
    return [grouped[key] for key in sorted(grouped)]


def thin(path):
    data = open(path, "rb").read()
    parts = dict(chunks(data))
    doc = json.loads(parts[b"JSON"])
    binary = bytearray(parts[b"BIN\x00"])
    if any(".thin" in mesh.get("name", "") for mesh in doc["meshes"]):
        print(f"hair_lods: {path}: already thinned")
        return
    parent_of = {child: i for i, node in enumerate(doc["nodes"]) for child in node.get("children", [])}
    for at, node in enumerate(list(doc["nodes"])):
        if "mesh" not in node:
            continue
        mesh = doc["meshes"][node["mesh"]]
        if not all(
            doc["materials"][p["material"]].get("name", "").startswith("hair_")
            for p in mesh["primitives"]
            if "material" in p
        ):
            continue
        for keep in THIN:
            primitives = []
            for primitive in mesh["primitives"]:
                accessor = doc["accessors"][primitive["indices"]]
                code, size = INDEX[accessor["componentType"]]
                view = doc["bufferViews"][accessor["bufferView"]]
                start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
                indices = struct.unpack_from(f"<{accessor['count']}{code}", binary, start)
                groups = cards(indices)
                kept = [i for n, card in enumerate(groups) if n % keep == 0 for t in card for i in t]
                binary.extend(b"\0" * (-len(binary) % 4))
                doc["bufferViews"].append(
                    {"buffer": 0, "byteOffset": len(binary), "byteLength": len(kept) * size, "target": 34963}
                )
                binary.extend(struct.pack(f"<{len(kept)}{code}", *kept))
                doc["accessors"].append(
                    {
                        "bufferView": len(doc["bufferViews"]) - 1,
                        "componentType": accessor["componentType"],
                        "count": len(kept),
                        "type": "SCALAR",
                    }
                )
                primitives.append({**primitive, "indices": len(doc["accessors"]) - 1})
                print(
                    f"hair_lods: {mesh.get('name')}: {len(groups)} cards, "
                    f"{len(indices) // 3} triangles, {len(kept) // 3} at a {keep}th"
                )
            name = f"{mesh.get('name', 'hair')}.thin{keep}"
            doc["meshes"].append({**mesh, "name": name, "primitives": primitives})
            doc["nodes"].append({**node, "name": name, "mesh": len(doc["meshes"]) - 1, "children": []})
            del doc["nodes"][-1]["children"]
            new = len(doc["nodes"]) - 1
            if at in parent_of:
                doc["nodes"][parent_of[at]]["children"].append(new)
            else:
                for scene in doc["scenes"]:
                    if at in scene["nodes"]:
                        scene["nodes"].append(new)
    binary.extend(b"\0" * (-len(binary) % 4))
    doc["buffers"][0]["byteLength"] = len(binary)
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    body = struct.pack("<I4s", len(text), b"JSON") + text + struct.pack("<I4s", len(binary), b"BIN\x00") + bytes(binary)
    with open(path + ".part", "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 12 + len(body)) + body)
    os.replace(path + ".part", path)


if __name__ == "__main__":
    for path in sys.argv[1:]:
        thin(path)
