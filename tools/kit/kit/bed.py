"""A river's bed, modelled: silt pushed about by noise, gravel packed in it,
pebbles rounded by the water lying in drifts, and the odd cobble, each near
an edge set again across it so the square tiles.

Rendered from straight above, as the game lays its ground, twice: lit, and
what each pixel is (stone white, silt black). `pack_bed.py` makes the game's
`river_bed.png` of them."""

import math
import os
import random

import bmesh
from mathutils import Vector, noise

from . import scene
from .face import flat, glow, mesh_object
from .grid import LIGHT, SUN_UP
from .rocks import chunk

# Tiles the square is across, and pixels to a tile: the ground's own 32.
SIDE = 8.0
PER_TILE = 32


def silt(rng):
    """The bed under the stones: a sheet in x and y, its height in z, pushed
    about by noise that tiles with the square, with shallow scours."""
    bm = bmesh.new()
    n = 160
    step = SIDE / n
    offset = Vector((rng.uniform(0, 99), rng.uniform(0, 99), 0))
    grid = []
    for j in range(n + 1):
        row = []
        for i in range(n + 1):
            u, v = i / n, j / n
            p = Vector((math.cos(u * math.tau), math.sin(u * math.tau), math.cos(v * math.tau) + math.sin(v * math.tau) * 0.7))
            lift = noise.fractal(p * 1.1 + offset, 0.55, 2.0, 5) * 0.08 + noise.fractal(p * 7.0 + offset, 0.5, 2.0, 3) * 0.015
            row.append(bm.verts.new((i * step, j * step, lift)))
        grid.append(row)
    for j in range(n):
        for i in range(n):
            bm.faces.new((grid[j][i], grid[j][i + 1], grid[j + 1][i + 1], grid[j + 1][i]))
    return bm


def pebble(rng, radius):
    """A stone the water has worn: rounded and flattened, with little of a
    broken stone's edges."""
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=2, radius=1.0)
    long = rng.uniform(1.0, 1.6)
    flat_by = rng.uniform(0.35, 0.6)
    turn = rng.uniform(0, math.tau)
    offset = Vector((rng.uniform(-50, 50), rng.uniform(-50, 50), rng.uniform(-50, 50)))
    for v in bm.verts:
        p = v.co.copy()
        p *= 1.0 + noise.fractal(p * 1.2 + offset, 0.5, 2.0, 2) * 0.12
        p.x *= long
        p = Vector((p.x * math.cos(turn) - p.y * math.sin(turn), p.x * math.sin(turn) + p.y * math.cos(turn), p.z * flat_by))
        v.co = p * radius
    return bm


def drift(rng, count):
    """Where stones lie: most in a few drifts the current left, some loose."""
    heaps = [(rng.uniform(0, SIDE), rng.uniform(0, SIDE), rng.uniform(1.0, 2.6)) for _ in range(9)]
    out = []
    for _ in range(count):
        if rng.random() < 0.7:
            x, y, r = rng.choice(heaps)
            a, d = rng.uniform(0, math.tau), r * math.sqrt(rng.random())
            out.append(((x + math.cos(a) * d) % SIDE, (y + math.sin(a) * d) % SIDE))
        else:
            out.append((rng.uniform(0, SIDE), rng.uniform(0, SIDE)))
    return out


# Stones of each size the square holds, and how far across, in tiles.
GRAVEL = (2600, 0.05, 0.1)
PEBBLES = (900, 0.12, 0.28)
COBBLES = (40, 0.3, 0.55)


def lay(seed):
    rng = random.Random(seed)
    rock, ground = flat("BedStone", (0.42, 0.42, 0.42)), flat("BedSilt", (0.22, 0.22, 0.22))
    parts = [mesh_object("bed_silt", silt(rng), mats=[ground], smooth=True)]
    k = 0
    for count, lo, hi in (GRAVEL, PEBBLES, COBBLES):
        for x, y in drift(random.Random(seed + count), count):
            radius = rng.uniform(lo, hi) / 2
            for dx in (-SIDE, 0, SIDE):
                for dy in (-SIDE, 0, SIDE):
                    cx, cy = x + dx, y + dy
                    if cx + radius < -0.3 or cx - radius > SIDE + 0.3 or cy + radius < -0.3 or cy - radius > SIDE + 0.3:
                        continue
                    stone_rng = random.Random(seed * 5000 + k)
                    # The cobbles are broken stone the water has not had long.
                    bm = chunk(stone_rng, radius, radius * 0.8) if count == COBBLES[0] else pebble(stone_rng, radius)
                    parts.append(mesh_object(f"bed_stone{k}_{dx}_{dy}", bm, Vector((cx, cy, 0.02)), mats=[rock]))
            k += 1
    return parts, rock


def shoot(path, parts):
    scene.show(parts)
    scene.target.location = Vector((SIDE / 2, SIDE / 2, 0))
    scene.camera.location = Vector((SIDE / 2, SIDE / 2, 50))
    scene.camera.data.ortho_scale = SIDE
    size = int(round(SIDE * PER_TILE))
    scene.scene.render.resolution_x = scene.scene.render.resolution_y = size
    scene.render(path)


def render_bed(out_dir):
    toward = Vector((LIGHT[0], LIGHT[1], 0)).normalized() * math.cos(math.radians(SUN_UP))
    toward.z = math.sin(math.radians(SUN_UP))
    scene.sun.rotation_euler = toward.to_track_quat("Z", "Y").to_euler()
    scene.clear()
    parts, rock = lay(301)
    shoot(os.path.join(out_dir, "bed_lit.png"), parts)
    white, black = glow("Stony", (1, 1, 1)), glow("Silty", (0, 0, 0))
    for o in parts:
        o.data.materials[0] = white if o.data.materials[0] == rock else black
    shoot(os.path.join(out_dir, "bed_kind.png"), parts)
