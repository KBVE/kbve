"""Render a model turning, one PNG a facing, for an isometric sprite sheet.

    kbve-blender-turntable --blend ship.blend --out frames/hull --hull Cube \\
        --wings Plane.005,Plane.006 --layer hull --size 640 --facings 32

--layer full   everything
--layer hull   everything but the wings
--layer wings  only the wings, everything else held out so a wing behind the
               hull is cut where the hull hides it
--flap DEG     swing each wing about its root, up for positive
--mirror       turned over under a level plane, sun and all: what water shows
               from this camera, already the way up it is seen in it
--shade keep   the scene's own materials (default)
--shade toon   every surface banded into --palette (or shades of --base) by
               the scene's lights through a Bayer dither
--shade tri    the scene's lights swapped for a red, green and blue rig, each
               channel banded into its own palette (--tri-palettes R/G/B)

--action NAME  play an armature action, --frames samples of one loop each
               facing (all of it, or --range START:END), written NN_KK.png
               (facing, frame)
--skin IMG     a colour texture for every material, read through --uv MAP,
               for scenes whose materials lost theirs
--over NAME    a part-body action played on top of --action (wings, a jaw),
               as the game engine layered them; --over-range START:END is the
               stretch of it laid over the clip
--borrow FILE  take --over (and --action) from another .blend when this scene
               lacks it: a rig's baked loops in one file, its game layers in
               another
--mark BONE    record where a bone's head (BONE:tail, its tip) lands each frame, in
               the render, under "marks" in meta.json: a mouth a breath leaves
               from, a hand a blow does
--fit A,B      frame the camera on these actions too, so every clip of one
               creature is drawn at the same scale

Facing 0 has the hull's -Y (turned by --yaw) toward the camera, then clockwise
seen from above. meta.json beside the frames says which pixel row the model's
lowest point stands on.
"""

import argparse
import importlib.util
import json
import math
import os
import sys

import bpy
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Matrix, Vector


def load_pixel():
    # By path: Blender's python does not have this package on its path.
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location("pixel", os.path.join(here, "pixel.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def parse_args():
    p = argparse.ArgumentParser(prog="kbve-blender-turntable")
    p.add_argument("--out", required=True)
    p.add_argument("--hull", required=True, help="object whose -Y is the bow")
    p.add_argument("--yaw", type=float, default=0.0, help="degrees the bow is turned from -Y")
    p.add_argument("--action", default="", help="armature action to play")
    p.add_argument("--frames", type=int, default=1, help="samples of the action's loop")
    p.add_argument("--range", default="", help="START:END, the part of the action that loops")
    p.add_argument("--fit", default="", help="comma-separated actions to frame on as well")
    p.add_argument("--over", default="", help="action layered on top of --action")
    p.add_argument("--over-range", default="", help="START:END of --over laid over the clip")
    p.add_argument("--borrow", default="", help=".blend to take missing actions from")
    p.add_argument("--mark", default="", help="bone whose head is recorded each frame")
    p.add_argument("--skin", default="", help="colour texture wired into every material")
    p.add_argument("--uv", default="", help="UV map the skin is read through")
    p.add_argument("--texels", type=int, default=0, help="textures shrunk to this (default: size / 8)")
    p.add_argument("--sun", type=float, default=0.0, help="sun strength; adds a sun if the scene has none")
    p.add_argument("--wings", default="", help="comma-separated objects drawn as their own layer")
    p.add_argument("--size", type=int, default=640)
    p.add_argument("--facings", type=int, default=32)
    p.add_argument("--pitch", type=float, default=30.0, help="camera degrees above level")
    p.add_argument("--layer", choices=("full", "hull", "wings"), default="full")
    p.add_argument("--flap", type=float, default=0.0)
    p.add_argument("--only", default="", help="comma-separated facings to render")
    p.add_argument("--mirror", action="store_true")
    p.add_argument("--shade", choices=("keep", "toon", "tri"), default="keep")
    p.add_argument("--palette", default="", help="#rrggbb,... dark to light, for toon")
    p.add_argument("--base", default="#c8a070", help="toon colour when no --palette")
    p.add_argument("--tri-palettes", default="", help="three palettes, R/G/B, for tri")
    p.add_argument("--exposure", type=float, default=0.0,
                   help="toon light scale (default: from the scene's suns)")
    p.add_argument("--dither", type=float, default=0.2, help="0 for flat bands")
    p.add_argument("--bayer", type=int, default=4, help="dither matrix size, a power of two")
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    a = p.parse_args(argv)
    a.wings = tuple(w for w in a.wings.split(",") if w)
    if (a.layer != "full" or a.flap) and not a.wings:
        p.error("--layer hull/wings and --flap need --wings")
    if a.frames > 1 and not a.action:
        p.error("--frames needs --action")
    a.fit = [f for f in a.fit.split(",") if f]
    a.range = tuple(float(v) for v in a.range.split(":")) if a.range else None
    a.over_range = tuple(float(v) for v in a.over_range.split(":")) if a.over_range else None
    if a.over and not a.action:
        p.error("--over needs --action to lie over")
    return a


TRI_BASES = {"R": "#ff8a3a", "G": "#7ee070", "B": "#6aa8ff"}


def shade(a, pixel, scene, model, pivot, radius):
    if a.shade == "keep":
        return
    if a.shade == "toon":
        palette = pixel.parse_palette(a.palette) if a.palette else pixel.shades(
            pixel.parse_palette(f"#000000,{a.base}")[1])
        suns = [
            o.data.energy for o in scene.objects
            if o.type == "LIGHT" and o.data.type == "SUN" and not o.hide_render]
        scale = a.exposure or pixel.exposure(suns, pixel.ambient(scene.world))
        material = pixel.toon_material(
            bpy.data, scene, palette, dither=a.dither, bayer_size=a.bayer, scale=scale)
    else:
        given = a.tri_palettes.split("/") if a.tri_palettes else []
        if given and len(given) != 3:
            raise SystemExit("--tri-palettes takes three palettes, R/G/B")
        palettes = {
            c: pixel.parse_palette(given[i]) if given else pixel.shades(
                pixel.parse_palette(f"#000000,{TRI_BASES[c]}")[1])
            for i, c in enumerate("RGB")
        }
        material = pixel.tri_material(bpy.data, scene, palettes, dither=a.dither, bayer_size=a.bayer)
        for o in scene.objects:
            if o.type == "LIGHT":
                o.hide_render = True
        for light in pixel.tri_lights(bpy.data, scene.collection, scene.world, (0, 0, 0), radius):
            light.parent = pivot
            if a.mirror:
                light.location.z = -light.location.z
    pixel.assign([o for o in model if o.type in ("MESH", "CURVE")], material)


def skin(model, path, uv):
    image = bpy.data.images.load(os.path.abspath(path), check_existing=True)
    for material in {m for o in model if o.type == "MESH" for m in o.data.materials if m}:
        tree = material.node_tree
        tex = tree.nodes.new("ShaderNodeTexImage")
        tex.image = image
        if uv:
            mapping = tree.nodes.new("ShaderNodeUVMap")
            mapping.uv_map = uv
            tree.links.new(mapping.outputs["UV"], tex.inputs["Vector"])
        for node in tree.nodes:
            for name in ("Base Color", "Color"):
                if node.type in ("BSDF_PRINCIPLED", "BSDF_DIFFUSE") and name in node.inputs:
                    tree.links.new(tex.outputs["Color"], node.inputs[name])


def flap(hull, wings, degrees):
    to_hull = hull.matrix_world.inverted()
    for wing in wings:
        there = to_hull @ wing.matrix_world
        back = there.inverted()
        local = [there @ v.co for v in wing.data.vertices]
        for side in (1, -1):
            mine = [i for i, p in enumerate(local) if p.x * side > 0]
            if not mine:
                continue
            inner = min(abs(local[i].x) for i in mine)
            root = [local[i] for i in mine if abs(local[i].x) < inner + 0.05]
            hinge = Vector((side * inner, 0, sum(p.z for p in root) / len(root)))
            turn = Matrix.Rotation(math.radians(-degrees * side), 4, "Y")
            for i in mine:
                swung = hinge + (turn @ (local[i] - hinge).to_4d()).to_3d()
                wing.data.vertices[i].co = back @ swung


def play(scene, action):
    for o in scene.objects:
        if o.type == "ARMATURE":
            o.animation_data_create().action = action


def stack(scene, base, over, span, over_span):
    """``over`` on top of ``base`` in the NLA: a strip only drives the channels
    it has keys for, so the base shows through everywhere else. ``over_span``
    of the overlay is stretched across ``span`` of the base."""
    start, end = span or base.frame_range
    for o in scene.objects:
        if o.type != "ARMATURE":
            continue
        data = o.animation_data_create()
        data.action = None
        for track in list(data.nla_tracks):
            data.nla_tracks.remove(track)
        under = data.nla_tracks.new()
        strip = under.strips.new(base.name, int(base.frame_range[0]), base)
        strip.extrapolation = "HOLD"
        top = data.nla_tracks.new()
        lay = top.strips.new(over.name, int(start), over)
        first, last = over_span or over.frame_range
        lay.action_frame_start, lay.action_frame_end = first, last
        lay.frame_start_ui, lay.frame_end_ui = start, end
        lay.blend_type = "REPLACE"
        lay.extrapolation = "HOLD"


def loop(action, count, span=None):
    """``count`` times evenly over one loop: the last frame is the first again,
    so it is left out."""
    start, end = span or action.frame_range
    return [start + (end - start) * k / count for k in range(count)]


def goto(scene, t):
    scene.frame_set(int(t), subframe=t - int(t))


def bounds(scene, model, actions, samples=48):
    """Corners of the model over every pose of every action. With none, its
    stored bounds: what the airship sheets were framed on, and a curve's are
    tighter than its evaluated geometry, so switching would rescale them."""
    if not actions:
        corners = [o.matrix_world @ Vector(c) for o in model for c in o.bound_box]
    else:
        corners = []
        for action in actions:
            play(scene, action)
            for t in loop(action, samples):
                goto(scene, t)
                graph = bpy.context.evaluated_depsgraph_get()
                for o in model:
                    seen = o.evaluated_get(graph)
                    corners += [seen.matrix_world @ Vector(c) for c in seen.bound_box]
    lo = Vector([min(p[i] for p in corners) for i in range(3)])
    hi = Vector([max(p[i] for p in corners) for i in range(3)])
    return lo, hi, corners


def borrow(path, names):
    """Appends the actions in ``names`` this scene lacks from ``path``."""
    wanted = [n for n in names if n and n not in bpy.data.actions]
    if not wanted:
        return
    with bpy.data.libraries.load(os.path.abspath(path), link=False) as (theirs, ours):
        missing = [n for n in wanted if n not in theirs.actions]
        if missing:
            raise SystemExit(f"{path} has no action {missing}")
        ours.actions = wanted


def main():
    a = parse_args()
    os.makedirs(a.out, exist_ok=True)
    pixel = load_pixel()

    scene = bpy.context.scene
    for o in list(bpy.data.objects):
        if o.type == "CAMERA":
            bpy.data.objects.remove(o, do_unlink=True)

    model = [o for o in scene.objects if o.type in ("MESH", "CURVE") and o.visible_get()]
    if a.borrow:
        borrow(a.borrow, [a.action, a.over, *a.fit])
    action = bpy.data.actions[a.action] if a.action else None
    fit = [bpy.data.actions[name] for name in a.fit]
    # Framed on the whole model whatever the layer, so every layer lands on the
    # same pixels and they stack.
    posed = ([action] if action else []) + fit
    lo, hi, corners = bounds(scene, model, posed)
    if action is not None:
        play(scene, action)
    if a.over:
        stack(scene, action, bpy.data.actions[a.over], a.range, a.over_range)
    center = (lo + hi) / 2
    radius = (hi - lo).length / 2

    pixel.setup(scene, a.size)
    if a.skin:
        skin(model, a.skin, a.uv)
    pixel.nearest_textures(bpy.data, a.texels or a.size // 8)

    hull = bpy.data.objects[a.hull]
    if a.flap:
        flap(hull, [bpy.data.objects[name] for name in a.wings], a.flap)

    for o in model:
        is_wing = o.name in a.wings
        if a.layer == "hull" and is_wing:
            o.hide_render = True
        if a.layer == "wings" and not is_wing:
            o.is_holdout = True

    if a.mirror:
        # About the middle rather than the water: the ortho camera sees the same
        # picture at any height, and the middle keeps the upright framing.
        turn_over = (
            Matrix.Translation(center)
            @ Matrix.Diagonal((1, 1, -1, 1))
            @ Matrix.Translation(-center)
        )
        hull.matrix_world = turn_over @ hull.matrix_world

    pivot = bpy.data.objects.new("Pivot", None)
    scene.collection.objects.link(pivot)
    pivot.location = center
    camera_data = bpy.data.cameras.new("IsoCam")
    camera_data.type = "ORTHO"
    # A posed model is framed to what it reaches over a whole turn: wings
    # spread on a diagonal outran 1.7 radii and were cut. A still one keeps
    # the 1.7 the airship sheets were cut to.
    camera_data.ortho_scale = (
        pixel.turned_frame([tuple(c) for c in corners], tuple(center), a.pitch)
        if posed else radius * 1.7
    )
    camera = bpy.data.objects.new("IsoCam", camera_data)
    scene.collection.objects.link(camera)
    camera.parent = pivot
    pitch = math.radians(a.pitch)
    distance = radius * 4
    camera.location = (0, -distance * math.cos(pitch), distance * math.sin(pitch))
    camera.rotation_euler = (math.radians(90) - pitch, 0, 0)
    camera_data.clip_end = distance * 3
    scene.camera = camera

    sun = bpy.data.objects.get("Sun")
    if a.sun:
        if sun is None:
            sun = bpy.data.objects.new("Sun", bpy.data.lights.new("Sun", "SUN"))
            scene.collection.objects.link(sun)
        sun.data.energy = a.sun
    if sun:
        sun.parent = pivot
        # From under the turned-over model, so the lit side is still the side
        # the sun is on: a keel in the water is in shade.
        tilt = 180 - 40 if a.mirror else 40
        sun.rotation_euler = (math.radians(tilt), 0, math.radians(-35))

    shade(a, pixel, scene, model, pivot, radius)

    bpy.context.view_layer.update()
    # On the turning axis, so the same row whichever way the model faces.
    _, ground, _ = world_to_camera_view(scene, camera, Vector((center.x, center.y, lo.z)))
    meta = {
        "size": a.size,
        "facings": a.facings,
        "frames": a.frames,
        "action": a.action or None,
        "ground_row": round((1 - ground) * a.size, 2),
    }
    marked = None
    if a.mark:
        bone_name, _, end = a.mark.partition(":")
        rig = next(o for o in scene.objects if o.type == "ARMATURE" and bone_name in o.pose.bones)
        marked = rig, rig.pose.bones[bone_name], end == "tail"
        meta["marks"] = {}

    bow = hull.matrix_world.to_3x3() @ Vector((0, -1, 0))
    bow_yaw = math.degrees(math.atan2(bow.y, bow.x)) + a.yaw
    times = loop(action, a.frames, a.range) if action is not None else [None]
    only = {int(i) for i in a.only.split(",")} if a.only else None
    step = 360 / a.facings
    for i in range(a.facings):
        if only is not None and i not in only:
            continue
        pivot.rotation_euler = (0, 0, math.radians(90 + bow_yaw + i * step))
        for k, t in enumerate(times):
            name = f"{i:02d}.png"
            if t is not None:
                goto(scene, t)
                name = f"{i:02d}_{k:02d}.png"
            scene.render.filepath = os.path.join(a.out, name)
            bpy.ops.render.render(write_still=True)
            if marked is not None:
                rig, bone, tip = marked
                bpy.context.view_layer.update()
                at = rig.matrix_world @ (bone.tail if tip else bone.head)
                x, y, _ = world_to_camera_view(scene, camera, at)
                meta["marks"][name[:-4]] = [round(x * a.size, 2), round((1 - y) * a.size, 2)]
    with open(os.path.join(a.out, "meta.json"), "w") as f:
        json.dump(meta, f, indent=1)


if __name__ == "__main__":
    main()
