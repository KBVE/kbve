"""A cliff's face, modelled: earth pushed about by noise with stones grown
by `rocks.chunk` set into it, half buried, as the boulders at its foot are
made. Three layers, top to bottom of a face -- topsoil with roots and the
odd pebble, earth full of half-buried stones, slabs in courses with earth in
their joints -- each a square that tiles, since every stone near an edge is
set again across it.

Rendered face on, the game's sun turned into the wall's own frame, three
times: lit, what each pixel is (rock white, earth black), and how far it
stands out of the face. `pack_face.py` makes the game's `rock_face.png` of
them."""

import math
import random

import bmesh
import bpy
from mathutils import Vector, noise

from . import scene
from .grid import K, LIGHT, SUN_UP
from .materials import new_material
from .rocks import chunk

# Tiles a layer's square is across, and pixels to a tile: twice the screen's
# twenty a tile up a wall, as the boulders are drawn twice as fine.
SIDE = 9.6
PER_TILE = 40
LAYERS = ("topsoil", "buried", "courses")


def flat(name, colour):
    mat, nodes, links, shader = new_material(name, 1.0)
    shader.inputs["Base Color"].default_value = (*colour, 1.0)
    return mat


def glow(name, colour):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    nodes.clear()
    out = nodes.new("ShaderNodeOutputMaterial")
    emit = nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (*colour, 1.0)
    links.new(emit.outputs[0], out.inputs[0])
    return mat


def banded_earth():
    """Earth in bands across the face, loam and lighter clay, wandering: a
    bank's strata, which give its dirt a grain of its own."""
    mat, nodes, links, shader = new_material("FaceEarth", 1.0)
    where = nodes.new("ShaderNodeNewGeometry")
    stretch = nodes.new("ShaderNodeMapping")
    stretch.inputs["Scale"].default_value = (0.35, 0.35, 3.2)
    bands = nodes.new("ShaderNodeTexNoise")
    bands.inputs["Scale"].default_value = 1.6
    bands.inputs["Detail"].default_value = 4.0
    ramp = nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.35
    ramp.color_ramp.elements[0].color = (0.12, 0.12, 0.12, 1)
    ramp.color_ramp.elements[1].position = 0.65
    ramp.color_ramp.elements[1].color = (0.3, 0.3, 0.3, 1)
    links.new(where.outputs["Position"], stretch.inputs["Vector"])
    links.new(stretch.outputs["Vector"], bands.inputs["Vector"])
    links.new(bands.outputs["Fac"], ramp.inputs["Fac"])
    links.new(ramp.outputs["Color"], shader.inputs["Base Color"])
    return mat


def depth_glow():
    """Emission the brighter the further a point stands out toward the eye."""
    mat = bpy.data.materials.new("Depth")
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    nodes.clear()
    out = nodes.new("ShaderNodeOutputMaterial")
    emit = nodes.new("ShaderNodeEmission")
    where = nodes.new("ShaderNodeNewGeometry")
    split = nodes.new("ShaderNodeSeparateXYZ")
    span = nodes.new("ShaderNodeMapRange")
    span.inputs["From Min"].default_value = 0.35
    span.inputs["From Max"].default_value = -0.35
    links.new(where.outputs["Position"], split.inputs[0])
    links.new(split.outputs["Y"], span.inputs["Value"])
    links.new(span.outputs["Result"], emit.inputs["Color"])
    links.new(emit.outputs[0], out.inputs[0])
    return mat


def earth(rng):
    """The face's earth: a sheet in x and z, its depth in y toward the eye
    (negative), pushed about by noise that tiles with the square."""
    bm = bmesh.new()
    n = 192
    step = SIDE / n
    offset = Vector((rng.uniform(0, 99), rng.uniform(0, 99), 0))
    grid = []
    for j in range(n + 1):
        row = []
        for i in range(n + 1):
            u, v = i / n, j / n
            # A torus through the noise, so the sheet's edges meet themselves.
            p = Vector((math.cos(u * math.tau), math.sin(u * math.tau), math.cos(v * math.tau) + math.sin(v * math.tau) * 0.7))
            push = noise.fractal(p * 1.3 + offset, 0.55, 2.0, 5) * 0.16 + noise.fractal(p * 6.0 + offset, 0.5, 2.0, 3) * 0.04
            # Runnels worn down it by rain: grooves running down the face,
            # wandering a little along it.
            groove = noise.noise(Vector((p.x * 9.0, p.y * 9.0, v * 1.5)) + offset)
            push += max(0.0, groove - 0.25) * 0.09
            row.append(bm.verts.new((i * step, push - 0.02, j * step)))
        grid.append(row)
    for j in range(n):
        for i in range(n):
            bm.faces.new((grid[j][i], grid[j][i + 1], grid[j + 1][i + 1], grid[j + 1][i]))
    return bm


def mesh_object(name, bm, location=Vector((0, 0, 0)), rotation=(0, 0, 0), mats=(), smooth=False):
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = smooth
    obj = bpy.data.objects.new(name, mesh)
    obj.location = location
    obj.rotation_euler = rotation
    for m in mats:
        obj.data.materials.append(m)
    scene.scene.collection.objects.link(obj)
    return obj


def stones_for(layer, rng):
    """Where stones sit in a layer: x and z on the face, how far across, how
    tall, how flat, and how much of each stands out of the earth."""
    out = []
    if layer == "topsoil":
        for _ in range(90):
            out.append((rng.uniform(0, SIDE), rng.uniform(0, SIDE), rng.uniform(0.08, 0.2), 1.0, rng.uniform(0.6, 0.85)))
    elif layer == "buried":
        for _ in range(320):
            out.append((rng.uniform(0, SIDE), rng.uniform(0, SIDE), rng.uniform(0.25, 0.7), rng.uniform(0.7, 1.0), rng.uniform(0.65, 0.9)))
    else:
        z = 0.0
        while z < SIDE:
            course = rng.uniform(0.28, 0.55)
            x = rng.uniform(0, 0.4)
            while x < SIDE:
                long = rng.uniform(0.5, 1.4)
                out.append((x + long / 2, z + course / 2, long * 1.15, course / long, rng.uniform(0.75, 0.95)))
                x += long + rng.uniform(-0.05, 0.06)
            z += course + rng.uniform(-0.02, 0.05)
    return out


# Grains of gravel in a layer's earth, and roots down its topsoil.
GRAVEL = {"topsoil": 500, "buried": 420, "courses": 120}
ROOTS = {"topsoil": 26, "buried": 6, "courses": 0}


def root(name, rng, material):
    """A root down the face: a thin tube wandering down from where it comes
    out of the earth, standing a hair proud of it."""
    bm = bmesh.new()
    x, z = rng.uniform(0, SIDE), rng.uniform(0, SIDE)
    thick = rng.uniform(0.012, 0.03)
    points = []
    for _ in range(rng.randint(6, 14)):
        points.append(Vector((x, -0.03, z)))
        x += rng.uniform(-0.06, 0.06)
        z -= rng.uniform(0.04, 0.09)
    rings = []
    for p in points:
        ring = [bm.verts.new(p + Vector((math.cos(a) * thick, math.sin(a) * thick * 0.6, 0))) for a in (0, 2.1, 4.2)]
        rings.append(ring)
    for a, b in zip(rings, rings[1:]):
        for i in range(3):
            bm.faces.new((a[i], a[(i + 1) % 3], b[(i + 1) % 3], b[i]))
    return mesh_object(name, bm, mats=[material])


# Lumps of earth a layer's face carries, as stones in the earth's own
# colour, standing a little out: what gives dirt a shape of its own.
CLODS = {"topsoil": 260, "buried": 160, "courses": 40}


def lay(layer, seed):
    """Every part of one layer: its earth and its stones, each stone near an
    edge set again across it so the square tiles."""
    rng = random.Random(seed)
    rock, soil = flat("FaceRock", (0.42, 0.42, 0.42)), banded_earth()
    parts = [mesh_object(f"{layer}_earth", earth(rng), mats=[soil], smooth=True)]
    # Gravel packed in the earth, and roots wandering down the topsoil.
    grit_rng = random.Random(seed + 11)
    for k in range(GRAVEL[layer]):
        x, z = grit_rng.uniform(0, SIDE), grit_rng.uniform(0, SIDE)
        radius = grit_rng.uniform(0.018, 0.05)
        bm = chunk(random.Random(seed * 9000 + k), radius, radius * 1.2)
        parts.append(mesh_object(f"{layer}_grit{k}", bm, Vector((x, radius * 0.5, z)), (math.pi / 2, 0, grit_rng.uniform(0, math.tau)), [rock]))
    for k in range(ROOTS[layer]):
        parts.append(root(f"{layer}_root{k}", random.Random(seed * 300 + k), soil))
    clod_rng = random.Random(seed + 7)
    for k in range(CLODS[layer]):
        x, z = clod_rng.uniform(0, SIDE), clod_rng.uniform(0, SIDE)
        radius = clod_rng.uniform(0.06, 0.2)
        tall = radius * clod_rng.uniform(0.5, 0.9)
        bm = chunk(random.Random(seed * 7000 + k), radius, tall)
        parts.append(mesh_object(f"{layer}_clod{k}", bm, Vector((x, tall * 0.55, z)), (math.pi / 2, 0, clod_rng.uniform(0, math.tau)), [soil]))
    for k, (x, z, across, flatness, out) in enumerate(stones_for(layer, rng)):
        radius = across / 2
        tall = radius * rng.uniform(0.9, 1.4)
        for dx in (-SIDE, 0, SIDE):
            for dz in (-SIDE, 0, SIDE):
                cx, cz = x + dx, z + dz
                if cx + radius < -0.5 or cx - radius > SIDE + 0.5 or cz + radius < -0.5 or cz - radius > SIDE + 0.5:
                    continue
                stone_rng = random.Random(seed * 1000 + k)
                bm = chunk(stone_rng, radius, tall)
                # Turned a quarter about x below, a chunk's y runs up the face:
                # a course's stone is flattened along it.
                bmesh.ops.scale(bm, vec=Vector((1.0, flatness, 1.0)), verts=bm.verts)
                # A chunk rises from z = 0; turned, it rises toward the eye,
                # its foot set behind the face so `out` of it stands proud.
                at = Vector((cx, tall * (1.0 - out), cz))
                parts.append(mesh_object(f"{layer}_stone{k}_{dx}_{dz}", bm, at, (math.pi / 2, 0, rng.uniform(0, math.tau)), [rock]))
    return parts, rock, soil


def light_the_face():
    """The game's sun, turned into the frame of a wall facing the camera."""
    toward = Vector((LIGHT[0], LIGHT[1], 0)).normalized() * math.cos(math.radians(SUN_UP))
    toward.z = math.sin(math.radians(SUN_UP))
    # On a wall facing south (toward -y here), the sun's height is up the
    # face and its north-south part is into or out of it.
    face = Vector((toward.x, -abs(toward.y) - 0.3, toward.z))
    scene.sun.rotation_euler = face.normalized().to_track_quat("Z", "Y").to_euler()


def shoot(path, parts):
    scene.show(parts)
    scene.target.location = Vector((SIDE / 2, 0, SIDE / 2))
    scene.camera.location = Vector((SIDE / 2, -50, SIDE / 2))
    scene.camera.data.ortho_scale = SIDE
    size = int(round(SIDE * PER_TILE))
    scene.scene.render.resolution_x = scene.scene.render.resolution_y = size
    scene.render(path)


def render_layers(out_dir):
    import os

    light_the_face()
    for i, layer in enumerate(LAYERS):
        scene.clear()
        parts, rock, soil = lay(layer, 101 + i * 17)
        shoot(os.path.join(out_dir, f"{layer}_lit.png"), parts)
        white, black = glow("Rocky", (1, 1, 1)), glow("Earthy", (0, 0, 0))
        for o in parts:
            o.data.materials[0] = white if o.data.materials[0] == rock else black
        shoot(os.path.join(out_dir, f"{layer}_kind.png"), parts)
        depth = depth_glow()
        for o in parts:
            o.data.materials[0] = depth
        shoot(os.path.join(out_dir, f"{layer}_depth.png"), parts)
