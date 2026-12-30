"""Evaluate a MetaHuman's facial expressions with Epic's OpenRigLogic and
write each as bone motion portrait.py can pose: plain Python, outside
Blender, because the bindings are built for the system interpreter and
Blender's differs.

    python3 expressions.py <head.dna> <presets.json> <out.json>

OPENRIGLOGIC   OpenRigLogic build dir holding python/dna and python/riglogic

A preset is raw control values (expressions.json). RigLogic gives each joint a
delta from its neutral pose in its parent's frame; those are chained into the
world, where a face whose own joints sit elsewhere (another MetaHuman, or the
archetype standing in for one) can still take the motion: each joint keeps
its own place and gains the move and the turn.
"""
import json
import math
import os
import sys

build = os.environ["OPENRIGLOGIC"]
sys.path[:0] = [os.path.join(build, "python", "dna"), os.path.join(build, "python", "riglogic")]
import dna  # noqa: E402
import riglogic  # noqa: E402

dna_path, presets_path, out_path = sys.argv[1:4]
stream = dna.FileStream(dna_path, dna.FileStream.AccessMode_Read, dna.FileStream.OpenMode_Binary)
reader = dna.BinaryStreamReader(stream, dna.DataLayer_All)
reader.read()
if not dna.Status.isOk():
    sys.exit(f"expressions: {dna.Status.get().message}")
logic = riglogic.RigLogic.create(reader, riglogic.Configuration())
rig = riglogic.RigInstance.create(logic)

count = reader.getJointCount()
names = [reader.getJointName(i) for i in range(count)]
parent = [reader.getJointParentIndex(i) for i in range(count)]
controls = {reader.getRawControlName(i).split(".")[-1]: i for i in range(reader.getRawControlCount())}
neutral = logic.getNeutralJointValues()


def matmul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]


def apply(m, v):
    return [sum(m[i][k] * v[k] for k in range(3)) for i in range(3)]


def axis(ax, degrees):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    i, j = {"x": (1, 2), "y": (2, 0), "z": (0, 1)}[ax]
    m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    m[i][i], m[i][j], m[j][i], m[j][j] = c, -s, s, c
    return m


def euler(rx, ry, rz):
    # DNA rotations are XYZ: x turns first. Checked on the archetype, whose
    # eyes only come out mirror images of each other in this order.
    return matmul(axis("z", rz), matmul(axis("y", ry), axis("x", rx)))


def world(values):
    """Each joint's world turn and place (cm) from 9 values a joint."""
    turn, place = [None] * count, [None] * count
    for i in range(count):
        tx, ty, tz, rx, ry, rz = values[i * 9 : i * 9 + 6]
        r = euler(rx, ry, rz)
        p = parent[i]
        if p == i:
            turn[i], place[i] = r, [tx, ty, tz]
        else:
            turn[i] = matmul(turn[p], r)
            place[i] = [a + b for a, b in zip(place[p], apply(turn[p], [tx, ty, tz]))]
    return turn, place


def transpose(m):
    return [list(r) for r in zip(*m)]


# DNA's world is x the character's left, y up, z forward, in cm; Blender's
# here is x left, z up, -y forward, in metres.
C = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]
rest_turn, rest_place = world(neutral)
out = {"dna": os.path.basename(dna_path), "expressions": {}}
for name, preset in json.load(open(presets_path)).items():
    unknown = sorted(set(preset) - set(controls))
    if unknown:
        sys.exit(f"expressions: {name}: no control {unknown}")
    for i in range(reader.getRawControlCount()):
        rig.setRawControl(i, 0.0)
    for control, value in preset.items():
        rig.setRawControl(controls[control], float(value))
    logic.calculate(rig)
    delta = rig.getJointOutputs()
    turn, place = world([a + b for a, b in zip(neutral, delta)])
    moves = {}
    for i in range(count):
        if not names[i].startswith("FACIAL"):
            continue
        move = apply(C, [(a - b) / 100.0 for a, b in zip(place[i], rest_place[i])])
        spin = matmul(C, matmul(matmul(turn[i], transpose(rest_turn[i])), transpose(C)))
        moved = max(abs(v) for v in move) > 1e-6
        turned = max(abs(spin[a][b] - (1.0 if a == b else 0.0)) for a in range(3) for b in range(3)) > 1e-5
        if moved or turned:
            moves[names[i]] = {"t": [round(v, 7) for v in move], "r": [round(v, 7) for row in spin for v in row]}
    out["expressions"][name] = moves
    print("expressions:", name, len(moves), "joints")
with open(out_path, "w") as f:
    json.dump(out, f)
