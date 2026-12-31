# Sews the kites of src/kites.json: each is cut from panels, bellied out between its spars by a cloth in the wind, and
# given its sticks, bridle and tassels. Run by bake/kites.mjs. In metres, face toward +z and nose up, spars crossing at the origin.
import json
import math
import sys

import bpy
from mathutils import Vector
from mathutils.geometry import delaunay_2d_cdt

out = sys.argv[sys.argv.index('--') + 1]
GRID = 0.1
HEM = 0.03
FRAMES = 50


def both(half):
    """An outline from its right half, from the top down."""
    return half + [(-x, y) for x, y in reversed(half) if x > 1e-6]


def left(poly):
    return [(-x, y) for x, y in reversed(poly)]


def pair(ink, poly):
    return [(ink, poly), (ink, left(poly))]


def disc(x, y, rx, ry=None, n=10):
    return [(x + math.cos(i / n * math.tau) * rx, y + math.sin(i / n * math.tau) * (ry or rx)) for i in range(n)]


def star(x, y, far, near, n=8):
    return [(x + math.sin(i * math.pi / n) * (near if i % 2 else far), y + math.cos(i * math.pi / n) * (near if i % 2 else far)) for i in range(2 * n)]


def diamond():
    nose, wing, foot = (0, 0.55), (0.62, 0.0), (0, -0.95)
    o = (0, 0)
    return dict(
        outline=[nose, wing, foot, (-wing[0], wing[1])],
        hem='gold',
        panels=[('red', [nose, (-wing[0], 0), o]), ('linen', [nose, o, wing]), ('linen', [(-wing[0], 0), foot, o]), ('red', [o, foot, wing]), ('gold', star(0, 0, 0.27, 0.13)), ('red', disc(0, 0, 0.085))],
        spars=[[nose, o, foot], [(-wing[0], 0), o, wing]],
        bent=0.15,
        tassels=[(wing, 'red', 'gold'), ((-wing[0], 0), 'red', 'gold')],
        bridle=[0.3, -0.4],
        feet=[foot],
    )


def swallow():
    half = [(0, 0.44), (0.06, 0.42), (0.1, 0.35), (0.1, 0.25), (0.3, 0.33), (0.55, 0.32), (0.76, 0.21), (0.88, 0.02), (0.72, -0.01), (0.62, -0.1), (0.48, -0.1), (0.38, -0.18), (0.24, -0.16), (0.12, -0.23), (0.075, -0.38), (0.19, -0.62), (0.4, -1.0), (0.22, -0.9), (0.08, -0.67), (0, -0.57)]
    panels = [
        *pair('linen', [(0.2, 0.2), (0.52, 0.235), (0.7, 0.14), (0.78, 0.045), (0.7, 0.03), (0.6, -0.055), (0.47, -0.055), (0.37, -0.13), (0.24, -0.115), (0.16, -0.14)]),
        *pair('sapphire', [(0.2, 0.2), (0.52, 0.235), (0.7, 0.14), (0.6, 0.09), (0.47, 0.08), (0.36, 0.02), (0.2, 0.01)]),
        *pair('gold', [(0.24, 0.165), (0.5, 0.195), (0.62, 0.135), (0.47, 0.125), (0.36, 0.08), (0.24, 0.075)]),
        ('linen', disc(0, -0.05, 0.095, 0.24)),
        ('red', [(-0.075, 0.26), (0.075, 0.26), (0.06, 0.13), (0, 0.08), (-0.06, 0.13)]),
        ('gold', [(-0.022, 0.31), (0.022, 0.31), (0, 0.24)]),
        *pair('linen', disc(0.048, 0.345, 0.024, n=8)),
        *pair('gold', [(0.085, -0.52), (0.13, -0.6), (0.17, -0.72), (0.11, -0.64), (0.065, -0.57)]),
        *pair('red', [(0.2, -0.72), (0.28, -0.86), (0.23, -0.84), (0.17, -0.75)]),
    ]
    return dict(
        outline=both(half),
        hem='dark',
        base='sapphire',
        panels=panels,
        spars=[[(0, 0.44), (0, -0.57)], [(-0.88, 0.02), (-0.76, 0.195), (-0.55, 0.305), (-0.3, 0.315), (-0.1, 0.24), (0.1, 0.24), (0.3, 0.315), (0.55, 0.305), (0.76, 0.195), (0.88, 0.02)], [(0, -0.3), (0.13, -0.56), (0.4, -1.0)], [(0, -0.3), (-0.13, -0.56), (-0.4, -1.0)]],
        bent=0.17,
        tassels=[],
        bridle=[0.24, -0.3],
        feet=[(0.4, -1.0), (-0.4, -1.0)],
    )


def dragon():
    half = [(0, 0.66), (0.045, 0.6), (0.085, 0.52), (0.17, 0.62), (0.125, 0.46), (0.07, 0.38), (0.075, 0.25), (0.34, 0.42), (0.62, 0.5), (0.98, 0.3), (0.8, 0.19), (0.8, -0.06), (0.6, 0.02), (0.52, -0.27), (0.36, -0.12), (0.24, -0.38), (0.1, -0.24), (0.065, -0.6), (0, -0.98)]
    root = (0.075, 0.23)
    panels = [
        *pair('vitality', [(0.34, 0.42), (0.62, 0.5), (0.8, -0.06), (0.7, -0.02)]),
        *pair('vitality', [root, (0.36, 0.3), (0.52, -0.27), (0.44, -0.2)]),
        *pair('red', [root, (0.34, 0.375), (0.62, 0.455), (0.94, 0.3), (0.62, 0.4), (0.35, 0.315)]),
        ('red', [(0, 0.63), (0.07, 0.52), (0.1, 0.47), (0.05, 0.37), (0.06, 0.2), (0.075, -0.24), (0.045, -0.6), (0, -0.92), (-0.045, -0.6), (-0.075, -0.24), (-0.06, 0.2), (-0.05, 0.37), (-0.1, 0.47), (-0.07, 0.52)]),
        *[('gold', [(-w, y), (0, y - 0.075), (w, y), (0, y + 0.03)]) for w, y in [(0.036, 0.3), (0.045, 0.18), (0.052, 0.06), (0.054, -0.06), (0.05, -0.18), (0.044, -0.3), (0.036, -0.42), (0.028, -0.54), (0.02, -0.66)]],
        *pair('gold', disc(0.042, 0.49, 0.022, 0.028, n=7)),
    ]
    ribs = [[root, (0.34, 0.41), (0.62, 0.49), (0.98, 0.3)], [(0.62, 0.49), (0.8, -0.06)], [(0.34, 0.41), (0.52, -0.27)], [root, (0.24, -0.38)]]
    return dict(
        outline=both(half),
        hem='red',
        base='gold',
        panels=panels,
        spars=[[(0, 0.66), (0, -0.98)], [left([root])[0], root], *ribs, *[left(r) for r in ribs]],
        bent=0.2,
        tassels=[((0.98, 0.3), 'red', 'vitality'), ((-0.98, 0.3), 'red', 'vitality')],
        bridle=[0.3, -0.35],
        feet=[(0, -0.98)],
    )


def inside(p, poly):
    odd = False
    for i in range(len(poly)):
        (ax, ay), (bx, by) = poly[i], poly[i - 1]
        if (ay > p[1]) != (by > p[1]) and p[0] < (bx - ax) * (p[1] - ay) / (by - ay) + ax:
            odd = not odd
    return odd


def off(p, a, b):
    a, b, p = Vector(a), Vector(b), Vector(p)
    way = b - a
    t = max(0, min(1, (p - a).dot(way) / way.length_squared))
    return (p - a - way * t).length


def edges(line, shut=False):
    return list(zip(line, line[1:])) + ([(line[-1], line[0])] if shut else [])


def shrunk(poly, by):
    """An outline drawn in by so much, its corners kept from running away."""
    area = sum(a[0] * b[1] - b[0] * a[1] for a, b in edges(poly, True))
    s = 1 if area > 0 else -1
    res = []
    for i, p in enumerate(poly):
        a, b = Vector(poly[i - 1]), Vector(poly[(i + 1) % len(poly)])
        p = Vector(p)
        u, v = (p - a).normalized(), (b - p).normalized()
        n, m = Vector((-u.y, u.x)) * s, Vector((-v.y, v.x)) * s
        way = n + m
        if way.length < 1e-3:
            way = n
        way.normalize()
        res.append(tuple(p + way * min(by / max(0.2, way.dot(n)), by * 2.2)))
    return res


def sail(name, k):
    outline = k['outline']
    inner = shrunk(outline, HEM)
    points, lines = [], []

    def add(poly):
        at = len(points)
        points.extend(Vector(p) for p in poly)
        lines.extend((at + i, at + (i + 1) % len(poly)) for i in range(len(poly)))

    add(outline)
    add(inner)
    for _, poly in k['panels']:
        add(poly)
    every = [e for s in k['spars'] for e in edges(s)]
    for a, b in every:
        at = len(points)
        points.extend([Vector(a), Vector(b)])
        lines.append((at, at + 1))
    marks = list(points)
    n = int(1.2 / GRID)
    for i in range(-n, n + 1):
        for j in range(-n, n + 1):
            p = Vector(((i + 0.5 * (j % 2)) * GRID, j * GRID * 0.87))
            if inside(p, inner) and all((p - m).length > GRID * 0.5 for m in marks):
                points.append(p)
    verts, _, faces, *_ = delaunay_2d_cdt(points, lines, [], 0, 0.004)
    kept, inks = [], []
    for f in faces:
        c = sum((verts[i] for i in f), Vector((0, 0))) / len(f)
        if not inside(c, outline):
            continue
        ink = k['hem']
        if inside(c, inner):
            ink = k.get('base', k['hem'])
            for of, poly in k['panels']:
                if inside(c, poly):
                    ink = of
        kept.append(tuple(f))
        inks.append(ink)
    used = sorted({i for f in kept for i in f})
    to = {v: i for i, v in enumerate(used)}
    at = [verts[i] for i in used]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([(p.x, p.y, 0) for p in at], [], [[to[i] for i in f] for f in kept])
    o = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(o)
    pins = o.vertex_groups.new(name='pins')
    pins.add([i for i, p in enumerate(at) if any(off(p, a, b) < 0.012 for a, b in every)], 1.0, 'REPLACE')
    cloth = o.modifiers.new('cloth', 'CLOTH')
    s = cloth.settings
    s.quality = 10
    s.mass = 0.15
    s.tension_stiffness = s.compression_stiffness = 25
    s.shear_stiffness = 10
    s.bending_stiffness = 0.3
    s.air_damping = 2
    s.vertex_group_mass = 'pins'
    s.shrink_min = -0.035
    s.effector_weights.gravity = 0
    cloth.collision_settings.use_collision = False
    cloth.point_cache.frame_end = FRAMES
    scene = bpy.context.scene
    for f in range(1, FRAMES + 1):
        scene.frame_set(f)
    done = o.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    res = [v.co.copy() for v in done.vertices]
    print('SEWN', name, len(kept), 'triangles, bellied', round(-min(p.z for p in res), 3), 'm')
    bpy.data.objects.remove(o)
    return res, [[to[i] for i in f] for f in kept], inks


class Made:
    def __init__(self):
        self.at, self.thin, self.solid = [], {}, {}

    def add(self, where, points, faces, ink):
        n = len(self.at)
        self.at.extend(points)
        where.setdefault(ink, []).extend(n + i for f in faces for i in f)

    def tube(self, line, r, ink, sides=4):
        for a, b in edges(line):
            way = (b - a).normalized()
            u = way.cross(Vector((0, 0, 1)) if abs(way.z) < 0.9 else Vector((1, 0, 0))).normalized()
            v = way.cross(u)
            ring = [p + (u * math.cos(i / sides * math.tau + 0.785) + v * math.sin(i / sides * math.tau + 0.785)) * r for p in (a, b) for i in range(sides)]
            self.add(self.solid, ring, [t for i in range(sides) for j in [(i + 1) % sides] for t in ((i, j, sides + j), (i, sides + j, sides + i))], ink)

    def json(self):
        return dict(at=[round(c * 1000) for p in self.at for c in p], thin=self.thin, solid=self.solid)


def build(name, k):
    wide = max(x for x, _ in k['outline'])

    def bend(p):
        return Vector((p[0], p[1], (p[2] if len(p) > 2 else 0) - k['bent'] * (abs(p[0]) / wide) ** 1.6))

    m = Made()
    points, faces, inks = sail(name, k)
    m.at = [bend(p) for p in points]
    for f, ink in zip(faces, inks):
        a, b, c = (Vector(points[i]) for i in f)
        m.thin.setdefault(ink, []).extend(f if (b - a).cross(c - a).z > 0 else [f[0], f[2], f[1]])
    for s in k['spars']:
        # In short lengths, so that it bends as the sail does.
        line = [s[0]]
        for a, b in edges(s):
            n = max(1, round(abs(b[0] - a[0]) / 0.21))
            line += [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(1, n + 1)]
        m.tube([bend((x, y, -0.012)) for x, y in line], 0.0085, 'yew')
    tow = Vector((0, k['bridle'][0] * 0.45, 0.42))
    for y in k['bridle']:
        m.tube([Vector((0, y, 0)), tow], 0.0028, 'linen', 3)
        m.tube([Vector((0, y - 0.018, -0.012)), Vector((0, y + 0.018, -0.012))], 0.0145, 'dark')
    for (x, y), one, other in k['tassels']:
        tip, side = bend((x, y)), math.copysign(1, x)
        for i, (ink, lean) in enumerate([(one, 0.02), (other, 0.075), (one, 0.13)]):
            foot = tip + Vector((side * lean, -0.24 + 0.04 * i, -0.02 * i))
            half = tip.lerp(foot, 0.5) + Vector((side * 0.02, 0, 0.02))
            w = Vector((0.011, 0.004, 0))
            m.add(m.thin, [tip - w * 0.5, tip + w * 0.5, half - w, half + w, foot - w * 1.4, foot + w * 1.4], [(0, 2, 3), (0, 3, 1), (2, 4, 5), (2, 5, 3)], ink)
    return dict(**m.json(), tow=[round(c * 1000) for c in tow], feet=[[round(c * 1000) for c in bend(f)] for f in k['feet']])


def bow():
    """A bow of cloth tied about a tail that hangs along y."""
    m = Made()
    n = 6
    rings = [(0.008, 0.012, 0.01), (0.045, 0.036, 0.02), (0.078, 0.046, 0.013)]
    for s in (-1, 1):
        points = [Vector((s * x, math.cos(i / n * math.tau) * ry, math.sin(i / n * math.tau) * rz)) for x, ry, rz in rings for i in range(n)]
        points.append(Vector((s * 0.062, 0, 0)))
        faces = []
        for r in range(len(rings)):
            for i in range(n):
                a, b = r * n + i, r * n + (i + 1) % n
                c, d = (a + n, b + n) if r + 1 < len(rings) else (len(points) - 1,) * 2
                faces += [(a, b, d), (a, d, c)] if c != d else [(a, b, c)]
        m.add(m.solid, points, faces if s > 0 else [f[::-1] for f in faces], 'cloth')
    m.tube([Vector((0, -0.017, 0)), Vector((0, 0.017, 0))], 0.017, 'knot', 5)
    return m.json()


bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.object.effector_add(type='WIND', location=(0, 0, 3), rotation=(math.pi, 0, 0))
bpy.context.object.field.strength = 60
bpy.context.object.field.noise = 0
json.dump({'red-kite': build('red-kite', diamond()), 'blue-kite': build('blue-kite', swallow()), 'yellow-kite': build('yellow-kite', dragon()), 'bow': bow()}, open(out, 'w'), separators=(',', ':'))
