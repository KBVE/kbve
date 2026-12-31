"""Render the building kit's pieces, the buildings raised from it, or a
settlement. Run inside Blender:

    blender -b --factory-startup --python-exit-code 1 --python tools/kit/render.py -- \
        --out <dir> --mode pieces|buildings|city|rocks|face|bed [--only name ...] \
        [--plans <dir of plan json>] [--site site.json] [--open-front]

`pieces` renders every piece into its own cell, foot in the middle, and writes
`manifest.json` (each piece's extent, whether the game lays it flat, and the
sizes it was built at). `buildings` raises every plan in --plans, writes
`<name>.json`, renders each whole and cut away at every storey with stand-ins,
and writes `clearances.json`: what each stand-in touches. `city` raises
site.json's lots, wall runs, ground and props and renders the whole. `rocks`
makes every boulder `kit/rocks.py` grows from a seed and renders each in its
cell, foot in the middle, with `manifest.json` of their footprints. `face`
models a cliff's face in three layers (`kit/face.py`) and renders each lit,
by kind and by depth. `bed` models a river's bed (`kit/bed.py`) from above
and renders it lit and by kind.
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from kit import scene  # noqa: E402  (first: it resets Blender)
from kit.building import lay, raise_plan, standin, standins, touching, view  # noqa: E402
from kit.grid import DENSITY, S, STOREY  # noqa: E402
from kit.pieces import FLAT, PIECES  # noqa: E402
from kit import rules as PL  # noqa: E402

import bpy  # noqa: E402

parser = argparse.ArgumentParser()
parser.add_argument("--out", required=True)
parser.add_argument("--mode", choices=("pieces", "buildings", "city", "rocks", "face", "bed"), default="pieces")
parser.add_argument("--only", nargs="*")
parser.add_argument("--plans", help="a directory of plan json, for buildings and city")
parser.add_argument("--site", help="site.json, for the city")
parser.add_argument("--open-front", action="store_true", help="the south and east curtain walls cut to their stubs")
args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
os.makedirs(args.out, exist_ok=True)


def load_plans():
    here = args.plans
    return {f[:-5]: json.load(open(os.path.join(here, f))) for f in sorted(os.listdir(here)) if f.endswith(".json")}


def pieces():
    names = args.only or list(PIECES)
    missing = [n for n in names if n not in PIECES]
    if missing:
        raise SystemExit(f"no such piece: {', '.join(missing)}")
    manifest = {}
    for n in names:
        scene.clear()
        parts = PIECES[n]()
        lo, hi = scene.extent(parts)
        manifest[n] = {"flat": n in FLAT, "lo": lo, "hi": hi}
        scene.shoot_cell(scene.out(args.out, n), parts, scene.cell_for(lo, hi))
    with open(os.path.join(args.out, "manifest.json"), "w") as f:
        json.dump({"sizing": S, "storey": STOREY, "density": DENSITY, "pieces": manifest}, f, indent=1)


def buildings():
    report = {}
    for n, plan in load_plans().items():
        if args.only and n not in args.only:
            continue
        placed = raise_plan(plan)
        p = PL.P(plan)
        views = {"whole": view(placed)}
        views.update({f"cut{c}": view(placed, c) for c in range(p.storeys)})
        with open(os.path.join(args.out, f"{n}.json"), "w") as f:
            json.dump({"placed": placed, **views}, f, indent=0)
        report[n] = {}
        stand, controls = standins(plan)
        for tag, placements in views.items():
            cut = None if tag == "whole" else int(tag[3:])
            scene.clear()
            parts = lay(placements)
            extra = []
            for what, x, y, z, s in stand:
                if (cut is None and s > 0) or (cut is not None and s != cut):
                    continue
                body = standin(x, y, z)
                report[n][f"{tag}: {what}"] = {"at": [x, y, z], "touches": touching(body, parts)}
                extra.append(body)
            scene.shoot_fit(scene.out(args.out, f"{n}_{tag}"), parts + extra)
            if tag == "whole":
                for what, x, y, z, s, tall in controls:
                    body = standin(x, y, z, tall)
                    hits = touching(body, parts)
                    report[n][f"control, {what} ({tall:.2f} tall)"] = {"at": [x, y, z], "touches": hits}
                    bpy.data.objects.remove(body, do_unlink=True)
    with open(os.path.join(args.out, "clearances.json"), "w") as f:
        json.dump(report, f, indent=1)


# Turns each stone is drawn at.
TURNS = 3


def shape_of(name, radius, tall):
    """What a ground's recipe picks a stone by: a slab, a stone stood tall, a
    block, or a cluster of them."""
    if name.startswith("cluster"):
        return "cluster"
    ratio = tall / radius
    return "slab" if ratio < 0.75 else "tall" if ratio > 1.65 else "block"


def rocks():
    import math

    from kit.rocks import all_stones

    manifest = {}
    for name, make in all_stones().items():
        if args.only and name not in args.only:
            continue
        scene.clear()
        parts, radius, tall = make()
        # Turned under the still sun and camera, so one stone shows three
        # sides and three pictures.
        from mathutils import Matrix

        for turn in range(TURNS):
            if turn:
                spin = Matrix.Rotation(math.tau / TURNS, 4, "Z")
                for o in parts:
                    o.matrix_world = spin @ o.matrix_world
            lo, hi = scene.extent(parts)
            seen = f"{name}_t{turn}"
            manifest[seen] = {"radius": round(radius, 3), "tall": round(tall, 3), "lo": lo, "hi": hi, "shape": shape_of(name, radius, tall)}
            scene.shoot_cell(scene.out(args.out, seen), parts, scene.cell_for(lo, hi))
    with open(os.path.join(args.out, "manifest.json"), "w") as f:
        json.dump({"density": DENSITY, "stones": manifest}, f, indent=1)


if args.mode == "pieces":
    pieces()
elif args.mode == "rocks":
    rocks()
elif args.mode == "face":
    from kit.face import render_layers

    render_layers(args.out)
elif args.mode == "bed":
    from kit.bed import render_bed

    render_bed(args.out)
elif args.mode == "buildings":
    buildings()
else:
    from kit.town import raise_city

    raise_city(json.load(open(args.site)), load_plans(), args.open_front, args.out)
