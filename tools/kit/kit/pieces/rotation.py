"""Pieces for a plan turned to face another way: what backs onto a wall,
backed onto each of the others, named by the wall it backs onto. Each is its
north or west original turned, so a turned room is furnished with the same
things; one backed onto a south or east wall is seen from behind."""

from .city import *  # noqa: F403

# Quarter turns, anticlockwise, from a piece backed onto the north wall.
FROM_NORTH = {"e": -1, "s": 2, "w": 1}
# And from one backed onto the west wall.
FROM_WEST = {"x": -1, "e": 2, "s": 1}


def turned(build, quarter):
    return lambda: rot("", build(), quarter)


ROTATION = {}
for name, build in (("hearth", hearth), ("oven", oven), ("forge", forge), ("chimney_stack", HOUSE["chimney_stack"])):
    for wall, q in FROM_NORTH.items():
        ROTATION[f"{name}_{wall}"] = turned(build, q)
for wall in ("e", "s"):
    ROTATION[f"shelf_{wall}"] = turned(lambda: shelf("shelf_x", books, back=False), FROM_NORTH[wall])
    ROTATION[f"workbench_{wall}"] = turned(VILLAGE["workbench_x"], FROM_NORTH[wall])
    ROTATION[f"bed_head_{wall}"] = turned(HOUSE["bed_head_y"], FROM_NORTH[wall])
    ROTATION[f"bed_foot_{wall}"] = turned(HOUSE["bed_foot_y"], FROM_NORTH[wall])
for wall in ("e", "s", "y"):
    ROTATION[f"bread_{wall}"] = turned(lambda wall=wall: shelf("bread_x", loaves, back=wall == "y"), FROM_NORTH["w" if wall == "y" else wall])
# The altar and its pews are drawn against the west wall.
for wall, q in FROM_WEST.items():
    ROTATION[f"altar_{wall}"] = turned(altar, q)
    ROTATION[f"pew_{wall}"] = turned(pew, q)
# A sign's `_x` hangs out of a south wall.
for trade in TRADES + ("guild", "arms"):
    ROTATION[f"sign_{trade}_n"] = turned(lambda trade=trade: sign(trade, "x"), 2)
    ROTATION[f"sign_{trade}_w"] = turned(lambda trade=trade: sign(trade, "x"), -1)
# And a banner or a rose window, as a sign is, on a turned gate or front.
for name, build in (("banner", banner), ("rose", rose)):
    ROTATION[f"{name}_n"] = turned(lambda build=build: build("x"), 2)
    ROTATION[f"{name}_w"] = turned(lambda build=build: build("x"), -1)
ROTATION["bellcote_y"] = turned(bellcote, 1)
ROTATION_FLAT = []
