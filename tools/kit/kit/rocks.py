"""Boulders made from a seed, so the world can have as many as it has piles
and no two alike: an icosphere stretched to the stone's proportions, pushed
out by fractal noise and creased along a Voronoi field's cracks, split along
a few planes as a broken stone is, and cut flat at the ground so nothing is
drawn under it. A cluster is two or three of them leaning together.

The renders are grey on purpose: `pack_rocks.py` keeps only how light each
pixel is, and the game paints that in a region's own rock."""

import math
import random

import bmesh
import bpy
from mathutils import Vector, noise

from . import scene  # noqa: F401  (the scene is reset before a mesh exists)
from .materials import new_material

# Footprints in tiles across, from the smallest scree to a stone that fills
# its tile, and how many of each the atlas holds.
SIZES = {"pebble": (0.26, 0.4), "small": (0.4, 0.6), "middling": (0.6, 0.86), "big": (0.86, 1.2)}
EACH = {"pebble": 30, "small": 36, "middling": 36, "big": 30}
CLUSTERS = 24

_material = None


def material():
    """Plain grey with a fine grain of bump: a photograph's blotches would
    swamp the light, and the light is what says which way a face turns."""
    global _material
    if _material is None:
        mat, nodes, links, shader = new_material("Boulder", 1.0)
        shader.inputs["Base Color"].default_value = (0.42, 0.42, 0.42, 1.0)
        grain = nodes.new("ShaderNodeTexNoise")
        grain.inputs["Scale"].default_value = 28.0
        grain.inputs["Detail"].default_value = 3.0
        bump = nodes.new("ShaderNodeBump")
        bump.inputs["Strength"].default_value = 0.25
        links.new(grain.outputs["Fac"], bump.inputs["Height"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
        _material = mat
    return _material


def chunk(rng, radius, tall):
    """One stone about the origin, its foot cut flat at z = 0."""
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=3, radius=1.0)
    long = rng.uniform(1.0, 1.8)
    turn = rng.uniform(0, math.tau)
    offset = Vector((rng.uniform(-50, 50), rng.uniform(-50, 50), rng.uniform(-50, 50)))
    crease = rng.uniform(0.08, 0.16)
    for v in bm.verts:
        p = v.co.copy()
        rough = noise.fractal(p * 1.6 + offset, 0.6, 2.0, 4) * 0.22
        cells = noise.voronoi(p * 2.2 + offset)[0]
        dent = -crease * max(0.0, 0.18 - (cells[1] - cells[0])) / 0.18 if len(cells) > 1 else 0.0
        p *= 1.0 + rough + dent
        p.x *= long
        p = Vector((p.x * math.cos(turn) - p.y * math.sin(turn), p.x * math.sin(turn) + p.y * math.cos(turn), p.z))
        v.co = Vector((p.x * radius, p.y * radius, (p.z * 0.5 + 0.35) * tall))
    for _ in range(rng.randint(2, 4)):
        toward = Vector((rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-0.2, 1.0))).normalized()
        depth = rng.uniform(0.5, 0.8)
        centre = Vector((0, 0, tall * 0.35))
        point = centre + Vector((toward.x * radius, toward.y * radius, toward.z * tall * 0.6)) * depth
        cut = bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=point, plane_no=toward, clear_outer=True)
        edges = [e for e in cut["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
        if edges:
            bmesh.ops.holes_fill(bm, edges=edges)
    cut = bmesh.ops.bisect_plane(
        bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=Vector((0, 0, 0)), plane_no=Vector((0, 0, -1)), clear_outer=True
    )
    edges = [e for e in cut["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
    if edges:
        bmesh.ops.holes_fill(bm, edges=edges)
    return bm


def body(name, bm, at=Vector((0, 0, 0)), lean=(0.0, 0.0)):
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for poly in mesh.polygons:
        poly.use_smooth = False
    obj = bpy.data.objects.new(name, mesh)
    obj.location = at
    obj.rotation_euler = (lean[0], lean[1], 0.0)
    obj.data.materials.append(material())
    scene.scene.collection.objects.link(obj)
    return obj


def boulder(seed, size):
    """One stone of a size's footprint: its parts, its footprint and height."""
    rng = random.Random(seed)
    lo, hi = SIZES[size]
    radius = rng.uniform(lo, hi) / 2
    # Mostly rounded blocks; some flat slabs, some stood up tall.
    shape = rng.random()
    if shape < 0.2:
        tall = radius * rng.uniform(0.45, 0.7)
    elif shape < 0.32:
        tall = radius * rng.uniform(1.7, 2.4)
    else:
        tall = radius * rng.uniform(0.85, 1.5)
    return [body(f"boulder{seed}", chunk(rng, radius, tall))], radius, tall


def cluster(seed):
    """Two or three stones leaning together, the biggest at the back."""
    rng = random.Random(seed)
    parts, reach, top = [], 0.0, 0.0
    for k in range(rng.randint(2, 3)):
        radius = rng.uniform(0.18, 0.4) / (1 + k * 0.35)
        tall = radius * rng.uniform(1.1, 1.8)
        angle = rng.uniform(0, math.tau)
        apart = 0.0 if k == 0 else rng.uniform(0.6, 1.0) * radius * 1.6
        at = Vector((math.cos(angle) * apart, math.sin(angle) * apart, 0))
        lean = (rng.uniform(-0.25, 0.25), rng.uniform(-0.25, 0.25))
        parts.append(body(f"cluster{seed}_{k}", chunk(rng, radius, tall), at, lean))
        reach = max(reach, apart + radius)
        top = max(top, tall)
    return parts, reach, top


def all_stones():
    """Every stone the atlas holds, by name: its parts, footprint and height."""
    out = {}
    seed = 1
    for size, count in EACH.items():
        for k in range(count):
            out[f"{size}_{k}"] = lambda seed=seed, size=size: boulder(seed, size)
            seed += 1
    for k in range(CLUSTERS):
        out[f"cluster_{k}"] = lambda seed=seed: cluster(seed)
        seed += 1
    return out
