"""Takes one cycle of steps out of each of the Game Animation Sample's gaits, as
where each bone is, for speeds that `clips.py` has nothing near.

    blender -b --factory-startup -P gaits.py -- <folder of the FBX> ../src/gaits.bin

The FBX are in apps/rentearth/source/animations/gasp:
git lfs pull -I 'apps/rentearth/source/animations/gasp/M_*_Loop_F.FBX' -X ''

They are licensed from Fab, to be shared with who works on this and no further.
So gaits.bin is in the private LFS store too. It is laid out as clips.bin is.
"""

import os
import struct
import sys

import bpy
import numpy as np

GAITS = ["M_Neutral_Walk_Loop_F", "M_Relaxed_Run_Loop_F", "M_Neutral_Run_Loop_F", "M_Neutral_Sprint_Loop_F"]
# How they stand: who is as tall as in clips.bin has the head bone this high.
STANDS = "M_Neutral_Stand_Idle_Loop"
HEAD = 1.46
FRAMES = 32

BONES = ["pelvis", "spine_03", "spine_05", "neck_01", "head"]
for s in "lr":
    BONES += [f"clavicle_{s}", f"upperarm_{s}", f"lowerarm_{s}", f"hand_{s}"]
for s in "lr":
    BONES += [f"thigh_{s}", f"calf_{s}", f"foot_{s}", f"ball_{s}"]


def ours(v):
    """They go along -y with z up, and ours along z with y up."""
    return np.array([v[0], v[2], -v[1]])


def read(path):
    """Where the bones are at each frame, the way the head is turned, and frames to a second."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=path)
    rig = next(o for o in bpy.data.objects if o.type == "ARMATURE")
    scene = bpy.context.scene
    first, last = (int(f) for f in rig.animation_data.action.frame_range)
    points, heads = [], []
    for frame in range(first, last + 1):
        scene.frame_set(frame)
        bones = {b.name.lower(): rig.matrix_world @ b.matrix for b in rig.pose.bones}
        points.append([ours(bones[b].to_translation()) for b in BONES])
        heads.append(np.array(bones["head"].to_3x3().normalized()))
    return np.array(points), heads, scene.render.fps / scene.render.fps_base


def main():
    folder, out = sys.argv[sys.argv.index("--") + 1 :]
    stood, heads, _ = read(os.path.join(folder, STANDS + ".FBX"))
    size = HEAD / stood[0, BONES.index("head"), 1]
    level = np.linalg.inv(heads[0])
    data = b""
    for name in GAITS:
        points, heads, fps = read(os.path.join(folder, name + ".FBX"))
        points *= size
        head = points[:, BONES.index("head")]
        face = [at + ours(h @ level @ [0, -0.1, 0]) for at, h in zip(head, heads)]
        crown = [at + ours(h @ level @ [0, 0, 0.1]) for at, h in zip(head, heads)]
        hand = points[:, BONES.index("hand_r")]
        # A blade is for the game to hold, which has its own way to.
        points = np.concatenate([points, np.stack([face, crown, hand + [0, 0, 0.1]], 1)], 1)

        speed = (points[-1, 0, 2] - points[0, 0, 2]) / (len(points) - 1) * fps
        points[:, :, 2] -= (speed * np.arange(len(points)) / fps)[:, None]
        points[:, :, [0, 2]] -= points[:, :1, [0, 2]].mean(0)
        # Each of them is a loop of several cycles.
        points = np.concatenate([points[:-1]] * 3)
        left = points[:, BONES.index("ball_l"), 2]
        near = round(fps / 5)
        lands = [
            i for i in range(near, len(left) - near)
            if left[i] == left[i - near : i + near + 1].max() and left[i] > left[i - 1]
        ]

        def at(time):
            """Between frames, by a curve through the two before and the two after."""
            i, t = int(time), time % 1
            a, b, c, d = points[i - 1 : i + 3]
            return b + t * (c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a))) / 2

        # The cycle that ends most as it began, which is seldom at a frame, and one more before
        # it: it goes over into the end of that, for the loop to have no seam.
        ends = [(a, b + off) for a, b in zip(lands[1:-2], lands[2:-1]) for off in np.linspace(-1, 1, 21)]
        a, b = min(ends, key=lambda c: np.abs(at(c[1]) - at(c[0])).max())
        gap = at(b) - at(a)
        cycle = []
        for t in np.arange(FRAMES) / FRAMES:
            over = np.clip((t - 0.4) / 0.6, 0, 1)
            over = over * over * (3 - 2 * over)
            before = at(a + (b - a) * (t - 1))
            cycle.append(at(a + (b - a) * t) * (1 - over) + before * over)
        cycle = np.array(cycle)
        balls = [BONES.index("ball_l"), BONES.index("ball_r")]
        cycle[:, :, 1] += 0.02 - cycle[:, balls, 1].min()
        seconds = (b - a) / fps
        print(f"{name}: {seconds:.2f} s, {speed:.2f} m/s, {np.abs(gap).max() * 100:.1f} cm to close")
        data += struct.pack("<Hff", FRAMES, seconds, speed * seconds)
        data += np.round(cycle * 10000).astype("<i2").tobytes()
    open(out, "wb").write(data)
    print(len(data), "bytes")


main()
