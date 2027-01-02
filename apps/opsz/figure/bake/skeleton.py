import json
import os
import struct
import sys

import bpy
import numpy as np

FACES = 6000
BONES = ["pelvis", "spine_03", "spine_05", "neck_01", "head"]
for s in "lr":
    BONES += [f"clavicle_{s}", f"upperarm_{s}", f"lowerarm_{s}", f"hand_{s}"]
for s in "lr":
    BONES += [f"thigh_{s}", f"calf_{s}", f"foot_{s}", f"ball_{s}"]
FRAMES = ["pelvis", "chest", "head"]
for s in "lr":
    FRAMES += [f"{b}_{s}" for b in ("shoulder", "upperarm", "lowerarm", "hand", "thigh", "calf", "foot", "ball")]
WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
KINDS = {5126: "<f4", 5125: "<u4", 5123: "<u2", 5121: "u1"}
CURL = {"01": 62, "02": 80, "03": 55}
THUMB = {"01": 15, "02": 45, "03": 45}


def glb(path):
    data = open(path, "rb").read()
    size = struct.unpack_from("<I", data, 12)[0]
    return json.loads(data[20 : 20 + size]), data[28 + size :]


def read(doc, data, i):
    accessor = doc["accessors"][i]
    view = doc["bufferViews"][accessor["bufferView"]]
    kind, wide = np.dtype(KINDS[accessor["componentType"]]), WIDTHS[accessor["type"]]
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    step = view.get("byteStride", kind.itemsize * wide)
    rows = [np.frombuffer(data, kind, wide, start + n * step) for n in range(accessor["count"])]
    return np.array(rows)


def joints(folder):
    doc, data = glb(os.path.join(folder, "character.glb"))
    skin = doc["skins"][0]
    names = [doc["nodes"][i]["name"] for i in skin["joints"]]
    inverse = read(doc, data, skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1).astype(float)
    metre = np.linalg.norm(inverse[0][:3, 0]) / 100
    return names, {n: np.linalg.inv(m)[:3, 3] * metre for n, m in zip(names, inverse)}, metre


def about(axis, angle):
    x, y, z = axis / np.linalg.norm(axis)
    cross = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    return np.eye(3) + np.sin(angle) * cross + (1 - np.cos(angle)) * cross @ cross


def close_hands(points, of, at):
    for side in "lr":
        out = at[f"middle_01_{side}"] - at[f"hand_{side}"]
        across = at[f"index_01_{side}"] - at[f"pinky_01_{side}"]
        hinge = np.cross(np.cross(out, across), out) * (-1 if side == "l" else 1)
        for finger in ("index", "middle", "ring", "pinky", "thumb"):
            turns = THUMB if finger == "thumb" else CURL
            for knuckle in ("03", "02", "01"):
                name = f"{finger}_{knuckle}_{side}"
                moved = np.isin(of, [f"{finger}_{k}_{side}" for k in ("01", "02", "03") if k >= knuckle])
                axis = np.cross(np.cross(hinge, out), -across) if finger == "thumb" else hinge
                turn = about(axis, np.radians(turns[knuckle]))
                points[moved] = (points[moved] - at[name]) @ turn.T + at[name]


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


def lighten(points, faces):
    mesh = bpy.data.meshes.new("skeleton")
    mesh.from_pydata(points.tolist(), [], faces.tolist())
    body = bpy.data.objects.new("skeleton", mesh)
    bpy.context.scene.collection.objects.link(body)
    bpy.context.view_layer.objects.active = body
    weld = body.modifiers.new("weld", "WELD")
    weld.merge_threshold = 0.0002
    fewer = body.modifiers.new("fewer", "DECIMATE")
    fewer.ratio = FACES / len(faces)
    fewer.use_collapse_triangulate = True
    done = body.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    return (
        np.array([v.co for v in done.vertices]),
        np.array([v.normal for v in done.vertices]),
        np.array([p.vertices for p in done.polygons]),
    )


def frame_of(joint):
    side = joint[-1]
    if joint == "pelvis" or joint == "head":
        return joint
    if joint.startswith(("spine", "neck")):
        return "chest"
    if joint.startswith("clavicle"):
        return f"shoulder_{side}"
    for bone in ("upperarm", "lowerarm", "thigh", "calf", "foot", "ball"):
        if joint.startswith(bone):
            return f"{bone}_{side}"
    return f"hand_{side}"


def vertebrae(points, faces, chosen):
    parent = list(range(len(points)))

    def root(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a

    for a, b, c in faces:
        if chosen[a]:
            parent[root(a)] = root(b)
            parent[root(b)] = root(c)
    roots = np.array([root(i) if chosen[i] else -1 for i in range(len(points))])
    middle = np.zeros(len(points))
    for r in set(roots[chosen]):
        of = roots == r
        middle[of] = (points[of, 1].min() + points[of, 1].max()) / 2
    return middle


def main():
    folder, out = sys.argv[sys.argv.index("--") + 1 :]
    names, at, metre = joints(folder)
    doc, data = glb(os.path.join(folder, "skeleton.glb"))
    body = doc["meshes"][0]["primitives"][0]
    get = lambda name: read(doc, data, body["attributes"][name])
    points = get("POSITION").astype(float) * metre
    faces = read(doc, data, body["indices"]).reshape(-1, 3).astype(int)
    heaviest = get("WEIGHTS_0").argmax(1)
    of = np.array(names)[get("JOINTS_0")[np.arange(len(points)), heaviest]]
    low = points[:, 1].min()
    points[:, 1] -= low
    at = {n: p - [0, low, 0] for n, p in at.items()}
    close_hands(points, of, at)

    light, normals, faces = lighten(points, faces)
    nearest = np.concatenate([((part[:, None] - points[None]) ** 2).sum(2).argmin(1) for part in np.array_split(light, 20)])
    of = of[nearest]
    first = np.array([FRAMES.index(frame_of(j)) for j in of])
    second, much = first.copy(), np.zeros(len(light))
    for joints_of, low_end, high_end, ends in (
        (("spine_01", "spine_02", "spine_03", "spine_04"), 1.03, 1.25, ("pelvis", "chest")),
        (("neck_01", "neck_02"), 1.50, 1.65, ("chest", "head")),
    ):
        chosen = np.isin(of, joints_of)
        middle = vertebrae(light, faces, chosen)
        first[chosen], second[chosen] = (FRAMES.index(e) for e in ends)
        much[chosen] = smooth((middle[chosen] - low_end) / (high_end - low_end))
    for side in "lr":
        chosen = of == f"clavicle_{side}"
        first[chosen], second[chosen] = FRAMES.index("chest"), FRAMES.index(f"shoulder_{side}")
        much[chosen] = np.clip(np.abs(light[chosen, 0]) / abs(at[f"upperarm_{side}"][0]), 0, 1)

    stands = [at[b] for b in BONES] + [at["head"] + [0, 0, 0.1], at["head"] + [0, 0.1, 0], at["hand_r"] + [0, 0, 0.1]]
    blob = (np.array(stands) * 1e4).round().astype("<i2").tobytes()
    blob += struct.pack("<HH", len(light), len(faces))
    for p, n, a, b, t in zip(light, normals, first, second, much):
        blob += struct.pack("<3h3b3B", *(p * 1e4).round().astype(int), *(n * 127).round().astype(int), a, b, round(t * 255))
    blob += faces.astype("<u2").tobytes()
    open(out, "wb").write(blob)
    print(len(light), "corners,", len(faces), "faces,", len(blob), "bytes")


main()
