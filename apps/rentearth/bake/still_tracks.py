"""Drop the animation tracks of a .glb that never move: a node's translation,
rotation or scale that holds one value through every clip that has it. A
MetaHuman's clips key all three on every bone, and most bones only turn, so
two tracks in three were worked out each frame to give what was already there.

A track goes only if it is still in every clip, so no clip is changed by what
another lacks; where they all hold a value that is not the node's own, the
node is given it.

    python3 -I apps/rentearth/bake/still_tracks.py <file.glb>...
"""
import json
import os
import struct
import sys

SIZES = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
REST = {"translation": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0], "scale": [1.0, 1.0, 1.0]}
NEAR = 1e-5


def chunks(data):
    at = 12
    while at < len(data):
        size, kind = struct.unpack_from("<I4s", data, at)
        yield kind, data[at + 8 : at + 8 + size]
        at += 8 + size


def held(doc, binary, accessor):
    """The one value an accessor of floats holds throughout, or None."""
    a = doc["accessors"][accessor]
    if a.get("componentType") != 5126 or "sparse" in a or "bufferView" not in a:
        return None
    width = SIZES[a["type"]]
    view = doc["bufferViews"][a["bufferView"]]
    start = view.get("byteOffset", 0) + a.get("byteOffset", 0)
    stride = view.get("byteStride") or width * 4
    first = struct.unpack_from(f"<{width}f", binary, start)
    for i in range(1, a["count"]):
        value = struct.unpack_from(f"<{width}f", binary, start + i * stride)
        if any(abs(x - y) > NEAR for x, y in zip(value, first)):
            return None
    return list(first)


def same(a, b):
    return all(abs(x - y) <= NEAR for x, y in zip(a, b))


def strip(path):
    data = open(path, "rb").read()
    parts = dict(chunks(data))
    doc = json.loads(parts[b"JSON"])
    binary = parts[b"BIN\x00"]
    clips = doc.get("animations", [])
    # For each node's track: the value each clip holds it at, or None where
    # a clip moves it.
    tracks = {}
    for clip in clips:
        for channel in clip["channels"]:
            target = channel["target"]
            if "node" not in target or target["path"] not in REST:
                continue
            sampler = clip["samplers"][channel["sampler"]]
            value = None
            if sampler.get("interpolation", "LINEAR") != "CUBICSPLINE":
                value = held(doc, binary, sampler["output"])
            tracks.setdefault((target["node"], target["path"]), []).append(value)
    still = set()
    for (node, track), values in tracks.items():
        if any(v is None for v in values) or any(not same(v, values[0]) for v in values):
            continue
        own = doc["nodes"][node].get(track, REST[track])
        if "matrix" in doc["nodes"][node]:
            continue
        if not same(values[0], own):
            # Only where every clip says so is it the node's own value.
            if len(values) != len(clips):
                continue
            doc["nodes"][node][track] = values[0]
        still.add((node, track))
    before = sum(len(clip["channels"]) for clip in clips)
    for clip in clips:
        clip["channels"] = [
            c for c in clip["channels"] if (c["target"].get("node"), c["target"]["path"]) not in still
        ]
    after = sum(len(clip["channels"]) for clip in clips)
    if any(not clip["channels"] for clip in clips):
        raise SystemExit(f"still_tracks: {path}: a clip would be left with no track")
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    body = struct.pack("<I4s", len(text), b"JSON") + text + struct.pack("<I4s", len(binary), b"BIN\x00") + binary
    with open(path + ".part", "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 12 + len(body)) + body)
    os.replace(path + ".part", path)
    print(f"still_tracks: {path}: {before} tracks, {after} kept over {len(clips)} clips")


if __name__ == "__main__":
    for path in sys.argv[1:]:
        strip(path)
