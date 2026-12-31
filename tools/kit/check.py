# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow", "pyyaml"]
# ///
"""Prove the packed kit fits the game and the buildings raised from it fit a
body.

    uv run --script tools/kit/check.py [--out out] [--plans <dir of plan json> ...] [--blender blender] [--jobs n]

The kit: drawn at the sizes `rareicon_world::sizing` holds today, no side of
the atlas over WebGL2's 4096, every rectangle on it. The plans: every
docs/mapdb row with a layout (and any plan json in --plans) is put through the
plan rules -- said, not failed, since house.rs judges a plan -- raised in
Blender whole and cut away at every storey, and every piece it raises must be
in the kit. The clearances: a worn body's stand-in touches nothing in a
doorway, an arch, a free tile of a room or walk, on a stair or at its head;
and every control -- a body pushed into a wall, through a lintel, through an
arch's crown, taller than a ceiling, into the crenels -- touches something, so
a stand-in that touches nothing is known to be able to.
Renders and their pixelled views land in <out>/buildings.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from kit import px, rows, rules, sizing  # noqa: E402

MAX_SIDE = 4096

parser = argparse.ArgumentParser()
parser.add_argument("--out", default=os.path.join(HERE, "out"))
parser.add_argument("--plans", nargs="*", default=[])
parser.add_argument("--blender", default=os.environ.get("BLENDER", "blender"))
parser.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
args = parser.parse_args()

faults = []


def fault(msg):
    faults.append(msg)
    print("FAULT", msg)


kit_path = os.path.join(args.out, "kit.kit")
layout = json.load(open(kit_path))
atlas = Image.open(os.path.join(args.out, "kit.png")).convert("RGBA")
pieces = layout["pieces"]

now = sizing.sizing()
if abs(layout.get("storey", -1) - now["STOREY"]) > 1e-3:
    fault(f"kit storey {layout.get('storey')} but sizing.rs says {now['STOREY']}")
for name, size in now.items():
    drawn = layout["sizing"].get(name)
    if drawn is None or abs(drawn - size) > 1e-3:
        fault(f"kit drawn with {name} {drawn}, sizing.rs says {size}: run kit:render")
if max(atlas.size) > MAX_SIDE:
    fault(f"atlas {atlas.size} over {MAX_SIDE}")
for name, p in pieces.items():
    x, y, w, h = p["rect"]
    if x + w > atlas.width or y + h > atlas.height:
        fault(f"{name} rect {p['rect']} off the atlas")

plan_dir = os.path.join(args.out, "plans")
shutil.rmtree(plan_dir, ignore_errors=True)
os.makedirs(plan_dir)
plans = rows.plans()
for d in args.plans:
    for f in sorted(os.listdir(d)):
        if f.endswith(".json"):
            plans[f[:-5]] = json.load(open(os.path.join(d, f)))
# house.rs is the judge of a plan; its port here is a copy that can lag, so
# what it finds is said, and only the kit's own faults fail the check.
notes = 0
for name, plan in plans.items():
    for err in rules.check(plan):
        notes += 1
        print(f"NOTE {name}: {err}")
    with open(os.path.join(plan_dir, f"{name}.json"), "w") as f:
        json.dump(plan, f, indent=1)
print(len(plans), "plans:", ", ".join(plans))

# A cathedral takes minutes to raise and a cottage seconds, so the plans are
# dealt biggest first to whichever Blender has the least.
renders = os.path.join(args.out, "buildings")
shutil.rmtree(renders, ignore_errors=True)
jobs = max(1, min(len(plans), args.jobs))
loads = [[0, []] for _ in range(jobs)]
for name in sorted(plans, key=lambda n: -sum(r["w"] * r["d"] * r.get("height", 1) for r in plans[n]["rooms"])):
    least = min(loads, key=lambda load: load[0])
    least[0] += sum(r["w"] * r["d"] * r.get("height", 1) for r in plans[name]["rooms"])
    least[1].append(name)
running = []
for k, (_, names) in enumerate(loads):
    part = os.path.join(renders, f"part{k}")
    log = open(os.path.join(args.out, f"buildings{k}.log"), "w")
    cmd = [args.blender, "-b", "--factory-startup", "--python-exit-code", "1", "--python", os.path.join(HERE, "render.py"),
           "--", "--out", part, "--mode", "buildings", "--plans", plan_dir, "--only", *names]
    running.append((part, log, subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)))
report = {}
for part, log, proc in running:
    if proc.wait():
        sys.exit(f"blender failed raising the plans; see {log.name}")
    report.update(json.load(open(os.path.join(part, "clearances.json"))))
    os.remove(os.path.join(part, "clearances.json"))
    for f in os.listdir(part):
        os.replace(os.path.join(part, f), os.path.join(renders, f))
    os.rmdir(part)
with open(os.path.join(renders, "clearances.json"), "w") as f:
    json.dump(report, f, indent=1)

for name in plans:
    placed = json.load(open(os.path.join(renders, f"{name}.json")))["placed"]
    for piece in sorted({p[0] for p in placed} - set(pieces)):
        fault(f"{name} raises {piece}, which the kit has not got")

bodies = controls = 0
for name, found in report.items():
    for what, r in found.items():
        if what.startswith("control"):
            controls += 1
            if not r["touches"]:
                fault(f"{name}: {what} touched nothing; the stand-ins prove nothing")
        else:
            bodies += 1
            if r["touches"]:
                fault(f"{name}: {what} touches {', '.join(r['touches'])}")
px.views(atlas, renders)

print(f"{len(pieces)} pieces, atlas {atlas.width}x{atlas.height}; {bodies} stand-ins clear, {controls} controls hit; {notes} plan-rule notes")
if faults:
    sys.exit(f"{len(faults)} faults")
