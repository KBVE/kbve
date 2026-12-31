"""Work out how a character's left hand closes on a weapon's magazine, and
write it beside the weapon's holds: the hand measured off the character's own
file, the magazine as `outfit_to_glb.py` measured it, and each finger bent as
far round the magazine as it goes without entering it.

    python3 -I apps/rentearth/bake/hand_holds.py <character.glb> <outfit.json>

Set by typical sizes, a palm's thickness and a finger's, and by the same
three turns for every finger, the hand stood off the magazine in one place
and was in it in another: an index finger's knuckle is two centimetres ahead
of a little finger's, and a finger is longer than a magazine is wide.

The hand lies on the magazine's near side as on an upright grip. Its bone
runs along +X to the fingers, its palm faces +Y and its little finger's edge
+Z; laid on the weapon those are the weapon's length, the holder's right and
the weapon's underside. It is tilted about its palm until the first and the
little fingers' knuckles are level with the magazine's front, and each finger
then goes round the front corner: its first joint turned to lie across the
front, its second and third as far as they clear the box.

Written per carried thing as `left`: the wrist in the weapon's frame in
metres, the hand's turn in that frame, and each finger joint's own turn as
the game's skeleton has it, all quaternions x, y, z, w.
"""
import json
import struct
import sys

import numpy

FINGERS = ("index", "middle", "ring", "pinky")
# Of a finger's thickness, how much may sink into the magazine: a glove gives.
GIVES = 0.35


def quat_matrix(q):
    x, y, z, w = q
    return numpy.array(
        [
            [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
        ]
    )


def matrix_quat(m):
    w = numpy.sqrt(max(0.0, 1 + m[0, 0] + m[1, 1] + m[2, 2])) / 2
    if w > 1e-6:
        return [(m[2, 1] - m[1, 2]) / (4 * w), (m[0, 2] - m[2, 0]) / (4 * w), (m[1, 0] - m[0, 1]) / (4 * w), w]
    i = int(numpy.argmax(numpy.diag(m)))
    j, k = (i + 1) % 3, (i + 2) % 3
    s = numpy.sqrt(max(0.0, 1 + m[i, i] - m[j, j] - m[k, k])) * 2
    q = [0.0, 0.0, 0.0, (m[k, j] - m[j, k]) / s]
    q[i], q[j], q[k] = s / 4, (m[j, i] + m[i, j]) / s, (m[k, i] + m[i, k]) / s
    return q


def turn_z(angle):
    c, s = numpy.cos(angle), numpy.sin(angle)
    return numpy.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])


def turn_y(angle):
    c, s = numpy.cos(angle), numpy.sin(angle)
    return numpy.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])


class Model:
    def __init__(self, path):
        data = open(path, "rb").read()
        size = struct.unpack_from("<I", data, 12)[0]
        self.doc = json.loads(data[20 : 20 + size])
        self.bin = data[20 + size + 8 :]
        self.nodes = self.doc["nodes"]
        self.parent = {c: i for i, n in enumerate(self.nodes) for c in n.get("children", [])}
        skin = self.doc["skins"][0]
        self.joints = skin["joints"]
        self.named = {self.nodes[j]["name"]: j for j in self.joints}

    def read(self, index):
        accessor = self.doc["accessors"][index]
        view = self.doc["bufferViews"][accessor["bufferView"]]
        kind = {5126: "<f4", 5123: "<u2", 5121: "<u1", 5125: "<u4"}[accessor["componentType"]]
        width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}[accessor["type"]]
        start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        step = view.get("byteStride") or numpy.dtype(kind).itemsize * width
        raw = numpy.frombuffer(self.bin, dtype=numpy.uint8, count=step * accessor["count"], offset=start)
        raw = raw.reshape(accessor["count"], step)[:, : numpy.dtype(kind).itemsize * width]
        return numpy.frombuffer(raw.tobytes(), dtype=kind).reshape(accessor["count"], width).astype(numpy.float64)

    def local(self, index):
        node = self.nodes[index]
        m = numpy.eye(4)
        m[:3, :3] = quat_matrix(node.get("rotation", [0, 0, 0, 1])) * numpy.array(node.get("scale", [1, 1, 1]))
        m[:3, 3] = node.get("translation", [0, 0, 0])
        return m

    def world(self, index):
        m = self.local(index)
        while index in self.parent:
            index = self.parent[index]
            m = self.local(index) @ m
        return m

    def skin_about(self, bones):
        """The body's points that hang mostly on any of these bones, in the
        first's own frame as it stands at rest."""
        slots = {self.joints.index(self.named[b]) for b in bones if b in self.named}
        frame = numpy.linalg.inv(self.world(self.named[bones[0]]))
        found = []
        for mesh in self.doc["meshes"]:
            for part in mesh["primitives"]:
                held = part["attributes"]
                if "JOINTS_0" not in held or "Body" not in mesh.get("name", ""):
                    continue
                at, on, by = self.read(held["POSITION"]), self.read(held["JOINTS_0"]), self.read(held["WEIGHTS_0"])
                for vertex in range(len(at)):
                    share = sum(w for j, w in zip(on[vertex], by[vertex]) if int(j) in slots)
                    if share > 0.5:
                        found.append((frame @ numpy.append(at[vertex], 1))[:3])
        return numpy.array(found)


def solve(model, well):
    hand = model.world(model.named["hand_l"])
    inverse = numpy.linalg.inv(hand)
    unit = numpy.linalg.norm(hand[:3, 0])
    # Metres to the hand's own lengths: the skeleton is in centimetres under
    # a scale.
    per_metre = 1.0 / unit
    joints = {}
    for finger in FINGERS:
        joints[finger] = [(inverse @ model.world(model.named[f"{finger}_0{n}_l"]))[:3, 3] for n in (1, 2, 3)]

    # Tilted about the palm until the first and the little knuckles are level.
    first, little = joints["index"][0], joints["pinky"][0]
    tilt = numpy.arctan2(first[0] - little[0], little[2] - first[2])
    lean = turn_y(-tilt)
    leaned = {f: [lean @ p for p in chain] for f, chain in joints.items()}

    # The hand's flesh, measured: the palm's skin over its bone where the
    # knuckles are, a finger's half thickness, and a fingertip's length.
    palm = (lean @ model.skin_about(["hand_l"] + [f"{f}_metacarpal_l" for f in FINGERS]).T).T
    # The hindmost knuckle: none is to be beside the magazine, where a
    # finger could only turn into it.
    knuckle_x = min(chain[0][0] for chain in leaned.values())
    near = palm[(palm[:, 0] > 0.45 * knuckle_x) & (palm[:, 0] < 0.95 * knuckle_x)]
    palm_skin = float(numpy.percentile(near[:, 1], 90)) if len(near) else 2.2 * per_metre / 100
    thick, tips = [], {}
    for finger in FINGERS:
        end = model.skin_about([f"{finger}_03_l"])
        tips[finger] = float(numpy.percentile(end[:, 0], 97)) if len(end) else 2.2 * per_metre / 100
        mid = model.skin_about([f"{finger}_02_l"])
        if len(mid):
            thick.append(float(numpy.percentile(numpy.hypot(mid[:, 1], mid[:, 2]), 75)))
    half = float(numpy.mean(thick)) if thick else 0.9 * per_metre / 100

    # Seen from above the weapon: u along it, v across it from the
    # magazine's near face toward its far one. The magazine is a rectangle
    # from the back to the front in u and nought to its width in v.
    front, back = well["along"][1] * per_metre, well["along"][0] * per_metre
    width = (well["aside"][1] - well["aside"][0]) * per_metre

    def inside(point, slack):
        return back - slack < point[0] < front + slack and -slack < point[1] < width + slack

    out = {"joints": {}}
    # The wrist: knuckles a finger's half thickness ahead of the front, the
    # palm's skin on the near face, the fingers spread over the magazine's
    # height.
    wrist_u = front + half - knuckle_x
    wrist_v = -palm_skin
    heights = [chain[0][2] for chain in leaned.values()]
    wrist_w = (well["under"][0] + well["under"][1]) / 2 * per_metre - (max(heights) + min(heights)) / 2
    for finger in FINGERS:
        chain = leaned[finger]
        lengths = [numpy.linalg.norm(chain[1] - chain[0]), numpy.linalg.norm(chain[2] - chain[1]), tips[finger]]
        knuckle = numpy.array([wrist_u + chain[0][0], wrist_v + chain[0][1]])
        # How the finger already points at rest, from straight ahead.
        rest = numpy.arctan2(chain[1][1] - chain[0][1], chain[1][0] - chain[0][0])
        turned, at, heading = [], knuckle, 0.0
        for n, length in enumerate(lengths):
            best = 0.0
            # A knuckle turns a right angle; the joints past it less.
            most = numpy.radians((90.0, 80.0, 60.0)[n])
            for step in range(0, 19):
                more = most * step / 18
                way = heading + more
                samples = [at + numpy.array([numpy.cos(way), numpy.sin(way)]) * length * t for t in (0.25, 0.5, 0.75, 1.0)]
                if any(inside(p, half * (1 - GIVES)) for p in samples):
                    break
                best = more
            heading += best
            at = at + numpy.array([numpy.cos(heading), numpy.sin(heading)]) * length
            turned.append(best)
        turned[0] -= rest
        for n, more in enumerate(turned):
            name = f"{finger}_0{n + 1}_l"
            local = quat_matrix(model.nodes[model.named[name]].get("rotation", [0, 0, 0, 1]))
            out["joints"][name] = [round(float(v), 5) for v in matrix_quat(local @ turn_z(more))]
        out.setdefault("turns", {})[finger] = [round(float(numpy.degrees(t)), 1) for t in turned]

    # In the weapon's frame: along it, toward its underside, to the holder's
    # left. The hand's +X is along, its +Y to the holder's right, its +Z down.
    laid = numpy.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], dtype=float)
    out["hand"] = [round(float(v), 5) for v in matrix_quat(laid @ lean)]
    out["wrist"] = [
        round(float(wrist_u / per_metre), 4),
        round(float(wrist_w / per_metre), 4),
        round(float(well["aside"][1] - wrist_v / per_metre), 4),
    ]
    out["measured"] = {
        "palm": round(palm_skin / per_metre, 4),
        "finger": round(half / per_metre, 4),
        "tilt": round(float(numpy.degrees(tilt)), 1),
    }
    return out


def main():
    character, holds_path = sys.argv[1:3]
    model = Model(character)
    holds = json.load(open(holds_path))
    for name, item in holds.get("items", {}).items():
        if item.get("well"):
            item["left"] = solve(model, item["well"])
            print("hand_holds:", name, item["left"]["measured"], item["left"]["turns"], "wrist", item["left"]["wrist"])
    with open(holds_path, "w") as f:
        json.dump(holds, f, indent=1)


main()
