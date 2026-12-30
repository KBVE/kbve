"""The Blender scene every render shares: one sun, one orthographic camera on
the game's angle, nothing else. Importing this resets Blender to empty, so it
is imported before anything that makes a datablock."""

import math
import os

import bpy
from mathutils import Vector

from .grid import CELL, DENSITY, K, LIGHT, PITCH, SUN_UP

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "BLENDER_EEVEE"
scene.eevee.taa_render_samples = 1
scene.render.filter_size = 0.0
scene.render.film_transparent = True
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
scene.view_settings.view_transform = "Standard"

world = bpy.data.worlds.new("Sky")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.6, 0.7, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 0.6
scene.world = world

sun = bpy.data.objects.new("Sun", bpy.data.lights.new("Sun", "SUN"))
sun.data.energy = 4.0
scene.collection.objects.link(sun)
toward = Vector((LIGHT[0], LIGHT[1], 0)).normalized() * math.cos(math.radians(SUN_UP))
toward.z = math.sin(math.radians(SUN_UP))
sun.rotation_euler = toward.to_track_quat("Z", "Y").to_euler()

target = bpy.data.objects.new("Target", None)
scene.collection.objects.link(target)
camera = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
camera.data.type = "ORTHO"
scene.collection.objects.link(camera)
back = Vector((math.sin(math.radians(45)), -math.cos(math.radians(45)), 0)) * math.cos(math.radians(PITCH))
back.z = math.sin(math.radians(PITCH))
camera.data.clip_end = 400
track = camera.constraints.new("TRACK_TO")
track.target = target
track.track_axis = "TRACK_NEGATIVE_Z"
track.up_axis = "UP_Y"
scene.camera = camera
RIGHT = Vector((1, 1, 0)).normalized()
UP = back.cross(RIGHT).normalized()


def show(parts):
    keep = set(parts)
    for o in scene.objects:
        if o.type == "MESH":
            o.hide_render = o not in keep


def render(path):
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)


def shoot_cell(path, parts, cell):
    """A piece in its cell, its ground origin in the cell's middle."""
    show(parts)
    target.location = Vector((0, 0, 0))
    camera.location = back * 100
    camera.data.ortho_scale = cell / K
    scene.render.resolution_x = scene.render.resolution_y = cell * DENSITY
    render(path)


def shoot_fit(path, parts, pad=8):
    """Frame `parts` exactly, a whole number of pixels from the grid so the
    world origin still falls on a pixel corner."""
    bpy.context.view_layer.update()
    xs, ys = [], []
    for o in parts:
        for v in o.data.vertices:
            p = o.matrix_world @ v.co
            xs.append(p.dot(RIGHT) * K)
            ys.append(p.dot(UP) * K)
    x0, x1 = math.floor(min(xs)) - pad, math.ceil(max(xs)) + pad
    y0, y1 = math.floor(min(ys)) - pad, math.ceil(max(ys)) + pad
    w, h = (x1 - x0 + 1) // 2 * 2, (y1 - y0 + 1) // 2 * 2
    show(parts)
    target.location = RIGHT * ((x0 + w / 2) / K) + UP * ((y0 + h / 2) / K)
    camera.location = target.location + back * 150
    camera.data.ortho_scale = max(w, h) / K
    scene.render.resolution_x, scene.render.resolution_y = w, h
    render(path)


def frame(path, lo, hi, pad=4, scale=1.0):
    """Render what is shown, framed on the box lo..hi of world points."""
    xs, ys = [], []
    for cx in (lo[0], hi[0]):
        for cy in (lo[1], hi[1]):
            for cz in (lo[2], hi[2]):
                p = Vector((cx, cy, cz))
                xs.append(p.dot(RIGHT) * K)
                ys.append(p.dot(UP) * K)
    x0, x1 = math.floor(min(xs)) - pad, math.ceil(max(xs)) + pad
    y0, y1 = math.floor(min(ys)) - pad, math.ceil(max(ys)) + pad
    w, h = (x1 - x0 + 1) // 2 * 2, (y1 - y0 + 1) // 2 * 2
    target.location = RIGHT * ((x0 + w / 2) / K) + UP * ((y0 + h / 2) / K)
    camera.location = target.location + back * 300
    camera.data.ortho_scale = max(w, h) / K
    scene.render.resolution_x, scene.render.resolution_y = int(w * scale), int(h * scale)
    scene.render.resolution_percentage = 100
    render(path)


def clear():
    for o in [o for o in scene.objects if o.type == "MESH"]:
        bpy.data.objects.remove(o, do_unlink=True)


def extent(parts):
    bpy.context.view_layer.update()
    pts = [o.matrix_world @ v.co for o in parts for v in o.data.vertices]
    return [round(min(p[i] for p in pts), 3) for i in range(3)], [round(max(p[i] for p in pts), 3) for i in range(3)]


def cell_for(lo, hi):
    """The smallest square cell, from 192 up, that holds the piece with its
    foot in the middle."""
    reach = 0
    for cx in (lo[0], hi[0]):
        for cy in (lo[1], hi[1]):
            for cz in (lo[2], hi[2]):
                p = Vector((cx, cy, cz))
                reach = max(reach, abs(p.dot(RIGHT) * K), abs(p.dot(UP) * K))
    cell = CELL
    while reach + 6 > cell / 2:
        cell += 64
    return cell


def out(directory, name):
    return os.path.join(directory, f"{name}.png")
