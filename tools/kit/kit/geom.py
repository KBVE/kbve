"""Shapes every piece is built of. An edge piece is built about the edge's
middle: `a` along the edge, `t` across it. `_x` runs along a tile's south or
north edge, `_y` its west or east; the two faces are alike, so one piece serves
either side."""

import math

import bmesh
import bpy
from mathutils import Vector

from .grid import HALF
from .materials import STONE
from .scene import scene


def solid(name, verts, faces, material, uv=None):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([tuple(v) for v in verts], [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    if uv:
        layer = mesh.uv_layers.new(name="UVMap")
        for loop in mesh.loops:
            layer.data[loop.index].uv = uv(mesh.vertices[loop.vertex_index].co)
    mesh.materials.append(material)
    obj = bpy.data.objects.new(name, mesh)
    scene.collection.objects.link(obj)
    return obj


def prism(name, face, depth, material, uv=None):
    """`face` (a planar polygon of Vectors) pushed out along `depth`."""
    n = len(face)
    verts = list(face) + [p + depth for p in face]
    faces = [list(range(n)), list(range(2 * n - 1, n - 1, -1))]
    faces += [[i, (i + 1) % n, n + (i + 1) % n, n + i] for i in range(n)]
    return solid(name, verts, faces, material, uv)


def box(name, low, high, material=None):
    low, high = Vector(low), Vector(high)
    face = [Vector((low.x, low.y, low.z)), Vector((high.x, low.y, low.z)), Vector((high.x, high.y, low.z)), Vector((low.x, high.y, low.z))]
    return prism(name, face, Vector((0, 0, high.z - low.z)), material or STONE)



def cbox(name, axis, a0, a1, t0, t1, z0, z1, material):
    if axis == "x":
        return box(name, (a0, t0, z0), (a1, t1, z1), material)
    return box(name, (t0, a0, z0), (t1, a1, z1), material)


def cprism(name, axis, outline, material, t0=-HALF, t1=HALF):
    """A polygon in the edge's plane, as (a, z), from t0 to t1 across it."""
    if axis == "x":
        face = [Vector((a, t0, z)) for a, z in outline]
        return prism(name, face, Vector((0, t1 - t0, 0)), material)
    face = [Vector((t0, a, z)) for a, z in outline]
    return prism(name, face, Vector((t1 - t0, 0, 0)), material)


def rot(name, parts, quarter):
    """Turn `parts` a quarter turn anticlockwise `quarter` times about the
    origin, for a piece drawn once and stood four ways."""
    for o in parts:
        o.rotation_euler = (0, 0, math.pi / 2 * quarter)
    bpy.context.view_layer.update()
    for o in parts:
        o.data.transform(o.matrix_world)
        o.rotation_euler = (0, 0, 0)
    return parts


def cyl(name, r, z0, z1, material, sides=10, at=(0, 0), axis="z"):
    """A prism of `sides` round `at`, along z, or lying along x or y."""
    pts = [(r * math.cos(2 * math.pi * k / sides + math.pi / sides), r * math.sin(2 * math.pi * k / sides + math.pi / sides)) for k in range(sides)]
    if axis == "z":
        face = [Vector((at[0] + u, at[1] + v, z0)) for u, v in pts]
        return prism(name, face, Vector((0, 0, z1 - z0)), material)
    if axis == "x":
        face = [Vector((z0, at[0] + u, at[1] + v)) for u, v in pts]
        return prism(name, face, Vector((z1 - z0, 0, 0)), material)
    face = [Vector((at[0] + u, z0, at[1] + v)) for u, v in pts]
    return prism(name, face, Vector((0, z1 - z0, 0)), material)
