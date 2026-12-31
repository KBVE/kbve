"""The tower's pieces, on the terrain's levels rather than storeys: blocks,
planks, railings, the lift's posts, beams, mast and car."""

from mathutils import Vector

from ..geom import *  # noqa: F403
from ..grid import *  # noqa: F403
from ..materials import *  # noqa: F403

POST = 0.12


def rail(name, low, high, z=0.0):
    """A post at each end of an edge, a top bar at the waist and one at half
    of it, so a railing that tall still reads as a railing."""
    low, high = Vector(low), Vector(high)
    along = high - low
    parts = []
    for i, end in enumerate((low, high)):
        c = end + along.normalized() * (POST / 2) * (1 if i == 0 else -1)
        parts.append(box(f"{name}.post{i}", (c.x - POST / 2, c.y - POST / 2, z), (c.x + POST / 2, c.y + POST / 2, z + RAIL), WOOD))
    lo = Vector((min(low.x, high.x), min(low.y, high.y)))
    hi = Vector((max(low.x, high.x), max(low.y, high.y)))
    parts.append(box(f"{name}.bar", (lo.x - POST / 2, lo.y - POST / 2, z + RAIL - 0.1), (hi.x + POST / 2, hi.y + POST / 2, z + RAIL), WOOD))
    mid = RAIL / 2
    parts.append(box(f"{name}.mid", (lo.x - POST / 3, lo.y - POST / 3, z + mid - 0.04), (hi.x + POST / 3, hi.y + POST / 3, z + mid + 0.04), WOOD))
    return parts


TOWER = {
    # The tower's, on terrain levels.
    "block": lambda: [box("block", (-0.5, -0.5, 0), (0.5, 0.5, LEVEL))],
    "plank": lambda: [box("plank", (-0.5, -0.5, 0), (0.5, 0.5, 0.15), WOOD)],
    "rail_x": lambda: rail("rail_x", (-0.5, 0), (0.5, 0)),
    "rail_y": lambda: rail("rail_y", (0, -0.5), (0, 0.5)),
    "post": lambda: [box("post", (-POST, -POST, 0), (POST, POST, LEVEL), WOOD)],
    "beam_x": lambda: [box("beam_x", (-1.5 - POST, -POST, LEVEL - 0.15), (1.5 + POST, POST, LEVEL), WOOD)],
    "beam_y": lambda: [box("beam_y", (-POST, -1.5 - POST, LEVEL - 0.15), (POST, 1.5 + POST, LEVEL), WOOD)],
    "mast": lambda: [box("mast", (-0.15, -0.15, 0), (0.15, 0.15, 2 * LEVEL), WOOD)],
    # The car's floor, its top at the origin, where whatever rides it stands.
    "car": lambda: [box("car", (-1.5, -1.5, -0.2), (1.5, 1.5, 0), WOOD)],
}
TOWER_FLAT = ["plank", "car"]
