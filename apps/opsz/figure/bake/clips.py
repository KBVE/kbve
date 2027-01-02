"""Takes the motion out of Quaternius's Universal Animation Libraries 1 and 2
(CC0), as where each bone is at 30 frames a second.

    python3 clips.py <AnimationLibrary_Godot_Standard.glb> <UAL2_Standard.glb> \\
        <UAL1.glb> <UAL2.glb> ../src/clips.bin

The first two are the Standard libraries, and the others the Source ones, which
have more in them. What both have differs a little, so a clip keeps to its own.

https://quaternius.com/packs/universalanimationlibrary.html

clips.bin, little-endian, holds for each clip, in the order of CLIPS: u16 frames,
f32 seconds, f32 metres covered in them, then each frame's points as i16
tenths of a millimetre. The points are in the order of rig.rs. A cycle starts
as the left foot lands.
"""

import json
import struct
import sys

import numpy as np

FPS = 30
# A blade goes a third of the way round in a thirtieth of a second.
FINE = 120
TALL = 1.7

# Name, library, and whether it is a step cycle, a loop, played once, or a cut and what comes after it.
CLIPS = [
    ("Idle_Loop", 0, "loop"),
    ("Walk_Loop", 0, "cycle"),
    ("Jog_Fwd_Loop", 0, "cycle"),
    ("Sprint_Loop", 0, "cycle"),
    ("Sword_Regular_A", 1, "once"),
    ("Death01", 0, "once"),
    ("Zombie_Idle_Loop", 1, "loop"),
    ("Zombie_Walk_Fwd_Loop", 1, "cycle"),
    ("Zombie_Scratch", 1, "once"),
    ("Zombie_Run_Fwd_Loop", 3, "cycle"),
    ("Zombie_Bite", 3, "once"),
    ("Death02", 2, "once"),
    ("Hit_Chest", 2, "once"),
    ("Hit_Head", 2, "once"),
    ("Hit_Stomach", 2, "once"),
    ("Hit_Shoulder_L", 2, "once"),
    ("Hit_Shoulder_R", 2, "once"),
    ("Sword_Light_A", 3, "cut"),
    ("Sword_Light_B", 3, "cut"),
]

BONES = ["pelvis", "spine_03", "spine_05", "neck_01", "head"]
for s in "lr":
    BONES += [f"clavicle_{s}", f"upperarm_{s}", f"lowerarm_{s}", f"hand_{s}"]
for s in "lr":
    BONES += [f"thigh_{s}", f"calf_{s}", f"foot_{s}", f"ball_{s}"]

# The first library names its bones as Rigify does.
RIGIFY = {"pelvis": "DEF-hips", "spine_03": "DEF-spine.001", "spine_05": "DEF-spine.003",
          "neck_01": "DEF-neck", "head": "DEF-head"}
for s in "lr":
    for ours, theirs in {"clavicle": "shoulder", "upperarm": "upper_arm", "lowerarm": "forearm", "hand": "hand",
                         "thigh": "thigh", "calf": "shin", "foot": "foot", "ball": "toe",
                         "index_01": "f_index.01", "pinky_01": "f_pinky.01"}.items():
        RIGIFY[f"{ours}_{s}"] = f"DEF-{theirs}.{s.upper()}"


def turn(q):
    x, y, z, w = q / np.linalg.norm(q)
    return np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])


SPINE_OF_OTHERS = {"spine_03": "spine_01", "spine_05": "spine_03"}

NECK_BACK, SHOULDERS_DOWN = 0.03, 0.035


def on_mannys_joints(points):
    points = points.copy()
    at = BONES.index
    unit = lambda v: v / np.linalg.norm(v, axis=1, keepdims=True)
    up = unit(points[:, at("neck_01")] - points[:, at("spine_05")])
    left = points[:, at("upperarm_l")] - points[:, at("upperarm_r")]
    ahead = unit(np.cross(left, up))
    points[:, at("neck_01")] -= ahead * NECK_BACK
    arms = [at(f"{bone}_{s}") for s in "lr" for bone in ("upperarm", "lowerarm", "hand")]
    points[:, arms + [points.shape[1] - 1]] -= (up * SHOULDERS_DOWN)[:, None]
    return points


class Library:
    def __init__(self, path):
        data = open(path, "rb").read()
        long = struct.unpack("<I", data[12:16])[0]
        self.doc = json.loads(data[20 : 20 + long])
        self.bin = data[28 + long :]
        self.nodes = self.doc["nodes"]
        self.parent = {c: i for i, n in enumerate(self.nodes) for c in n.get("children", [])}
        self.index = {n.get("name"): i for i, n in enumerate(self.nodes)}
        self.clips = {a["name"]: a for a in self.doc["animations"]}
        rest = self.pose({})
        self.rest_head = rest[self.find("head")]
        self.size = TALL / (self.top(rest) - 0.0)

    def find(self, bone):
        for name in (RIGIFY.get(bone), SPINE_OF_OTHERS.get(bone, bone), SPINE_OF_OTHERS.get(bone, bone).capitalize()):
            if name in self.index:
                return self.index[name]
        raise KeyError(bone)

    def top(self, pose):
        # The crown is about as far above the head bone as the head is above the neck, half again.
        head, neck = pose[self.find("head")][:3, 3], pose[self.find("neck_01")][:3, 3]
        return head[1] + 0.2 * (head[1] / 1.5) if head[1] > neck[1] else neck[1]

    def read(self, which):
        a = self.doc["accessors"][which]
        view = self.doc["bufferViews"][a["bufferView"]]
        wide = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}[a["type"]]
        assert a["componentType"] == 5126 and "byteStride" not in view
        at = view.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(self.bin, "<f4", a["count"] * wide, at).reshape(a["count"], wide)

    def pose(self, moved):
        out = {}

        def world(i):
            if i not in out:
                n = {**self.nodes[i], **moved.get(i, {})}
                m = np.eye(4)
                m[:3, :3] = turn(np.array(n.get("rotation", [0, 0, 0, 1.0]))) * np.array(n.get("scale", [1, 1, 1.0]))
                m[:3, 3] = n.get("translation", [0, 0, 0])
                out[i] = world(self.parent[i]) @ m if i in self.parent else m
            return out[i]

        for i in range(len(self.nodes)):
            world(i)
        return out

    def sample(self, name, fps=FPS):
        clip = self.clips[name]
        tracks = []
        for c in clip["channels"]:
            s = clip["samplers"][c["sampler"]]
            tracks.append((c["target"]["node"], c["target"]["path"], self.read(s["input"])[:, 0], self.read(s["output"])))
        start, end = min(t[2][0] for t in tracks), max(t[2][-1] for t in tracks)
        frames = round((end - start) * fps) + 1
        out = []
        for time in np.linspace(start, end, frames):
            moved = {}
            for node, path, times, values in tracks:
                j = int(np.clip(np.searchsorted(times, time), 1, len(times) - 1)) if len(times) > 1 else 0
                if j == 0:
                    v = values[0]
                else:
                    a, b = values[j - 1], values[j]
                    if path == "rotation" and a @ b < 0:
                        b = -b
                    t = np.clip((time - times[j - 1]) / (times[j] - times[j - 1]), 0, 1)
                    v = a + (b - a) * t
                moved.setdefault(node, {})[path] = v
            out.append(self.points(self.pose(moved)))
        return on_mannys_joints(np.array(out) * self.size), end - start

    def points(self, pose):
        at = lambda bone: pose[self.find(bone)][:3, 3]
        points = [at(b) for b in BONES]
        # A point before the face, one over the crown, and one up a blade held in the right fist.
        head = pose[self.find("head")][:3, :3] @ np.linalg.inv(self.rest_head[:3, :3])
        points.append(at("head") + head @ [0, 0, 0.1])
        points.append(at("head") + head @ [0, 0.1, 0])
        blade = at("index_01_r") - at("pinky_01_r")
        points.append(at("hand_r") + blade / np.linalg.norm(blade) * 0.1)
        return np.array(points)


def covered(points, seconds):
    """How far a body that steps in place would have gone: as far as its planted feet slip back."""
    slips = []
    for ball in (BONES.index("ball_l"), BONES.index("ball_r")):
        y, z = points[:, ball, 1], points[:, ball, 2]
        speed = -np.diff(z) * (len(points) - 1) / seconds
        down = (y[:-1] < y.min() + 0.025) & (speed > 0)
        slips += list(speed[down])
    return float(np.median(slips)) * seconds


def main():
    *paths, out = sys.argv[1:]
    libraries = [Library(p) for p in paths]
    data = b""
    for name, which, kind in CLIPS:
        points, seconds = libraries[which].sample(name, FINE if kind == "cut" else FPS)
        if kind == "cut":
            after, more = libraries[which].sample(name + "_Rec", FINE)
            points, seconds = np.concatenate([points, after[1:]]), seconds + more
        points[:, :, [0, 2]] -= points[0, 0, [0, 2]] * (kind != "cycle")
        along = 0.0
        if kind == "cycle":
            along = covered(points, seconds)
            points = points[:-1]
            left = points[:, BONES.index("ball_l"), 2] - points[:, 0, 2]
            points = np.roll(points, -int(left.argmax()), axis=0)
        elif kind == "loop":
            points = points[:-1]
        # Each clip stands at a height of its own, and their feet are to agree.
        if kind not in ("once", "cut"):
            balls = [BONES.index("ball_l"), BONES.index("ball_r")]
            points[:, :, 1] += 0.02 - points[:, balls, 1].min()
        print(f"{name}: {len(points)} frames, {seconds:.2f} s, {along:.2f} m, {along / seconds:.2f} m/s, "
              f"lowest {points[:, :, 1].min():.3f}, head {points[0, 4, 1]:.2f}")
        data += struct.pack("<Hff", len(points), seconds, along)
        data += np.round(points * 10000).astype("<i2").tobytes()
    open(out, "wb").write(data)
    print(len(data), "bytes")


if __name__ == "__main__":
    main()
