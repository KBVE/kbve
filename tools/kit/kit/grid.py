"""The game's grid and camera as numbers: a unit a tile across or up,
orthographic, thirty degrees down, looking north-west, a tile 32 pixels
across; every height a body cares about from `rareicon_world::sizing`, the
tower's levels from `rareicon_world::height`."""

import math

from . import sizing

S = sizing.sizing()
LEVEL = sizing.level_rise()
STOREY = S["STOREY"]
WALL = S["WALL"]
HALF = WALL / 2
DOOR_HIGH, DOOR_WIDE, LINTEL = S["DOOR_HIGH"], S["DOOR_WIDE"], S["LINTEL"]
FLOOR = S["FLOOR"]
RAIL = S["RAIL"]
STAIR_RISE = S["STAIR_RISE"]
TABLE, BENCH, BED = S["TABLE"], S["BENCH"], S["BED"]
BODY_WORN = S["BODY_WORN"]
BANNER, FLAG_STAFF = S["BANNER"], S["FLAG_STAFF"]

K = 32 / math.sqrt(2)
PITCH = 30
# From the screen's upper left, so a block is three tones: top, left, right.
LIGHT = (-0.35, -1.0)
SUN_UP = 55
CELL = 192
# Rendered pixels to a world pixel: the game draws a piece's art this many
# times finer than the tile's 32, so a plank or a course is more than a smudge.
DENSITY = 2
ROOT2 = math.sqrt(2)
FACE = {"s": (0, -1), "n": (0, 1), "w": (-1, 0), "e": (1, 0)}
