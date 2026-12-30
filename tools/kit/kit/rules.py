"""house.rs's plan rules, ported and widened for a city: rooms more than a
storey tall, an open roof walk behind a parapet, arches walked through in runs
of three, arrow slits, roofs in sections, doors out of an upper storey onto a
curtain wall's walk, and a plan turned to face another way.

A plan is the dict `rows.plan` reads out of a mapdb layout, plus these
optional keys:

    rooms[i].height      storeys the room stands through (default 1)
    roofs                [{x, y, w, d, top, shape, material, ridge|face}]
                         shape gable | lean | spire; `top` the storey it sits on
    walk_doors           true: an outer door above the ground may open onto a
                         wall walk (checked against the site, not here)
"""

from . import sizing

S = sizing.sizing()
WALL = S["WALL"]
FLIGHT = int(S["STOREY"] / S["STAIR_RISE"])

LEAST = {
    "Living": (S["LIVING_SHORT"], S["LIVING_LONG"]),
    "Kitchen": (S["ROOM_SHORT"], S["ROOM_LONG"]),
    "Bedroom": (S["ROOM_SHORT"], S["ROOM_LONG"]),
    "Passage": (S["CORRIDOR"], S["CORRIDOR"]),
    "Shop": (S["LIVING_SHORT"], S["LIVING_LONG"]),
    "Work": (S["LIVING_SHORT"], S["LIVING_LONG"]),
    "Nave": (S["LIVING_SHORT"], S["LIVING_LONG"]),
    "Store": (S["ROOM_SHORT"], S["ROOM_LONG"]),
    # Proposed: an open walk on a roof, behind a parapet, as wide as a walkway.
    "Walk": (S["WALKWAY"], S["WALKWAY"]),
}
OUT = {"North": (0, 1), "East": (1, 0), "South": (0, -1), "West": (-1, 0)}
OPP = {"North": "South", "South": "North", "East": "West", "West": "East"}
SIDES = ["North", "East", "South", "West"]
FIRES = {"hearth", "oven", "forge"}
# Gaps a body walks through.
THROUGH = ("Door", "Double", "Open", "Arch", "GreatArch")
# Gaps allowed between two rooms: a doorway, an open bay, an arcade.
INNER = ("Door", "Double", "Open", "Arch", "GreatArch")


def add(a, b):
    return (a[0] + b[0], a[1] + b[1])


def room(storey, purpose, x, y, w, d, height=1, name=None):
    r = dict(storey=storey, purpose=purpose, x=x, y=y, w=w, d=d)
    if height != 1:
        r["height"] = height
    if name:
        r["name"] = name
    return r


def gap(kind, storey, x, y, side):
    return dict(storey=storey, x=x, y=y, side=side, gap=kind)


def door(s, x, y, side):
    return gap("Door", s, x, y, side)


def win(s, x, y, side):
    return gap("Window", s, x, y, side)


def shop(s, x, y, side):
    return gap("Shop", s, x, y, side)


def lancet(s, x, y, side):
    return gap("Lancet", s, x, y, side)


def slit(s, x, y, side):
    return gap("Slit", s, x, y, side)


def bay(s, x, y, side):
    return gap("Open", s, x, y, side)


def double(s, x, y, side):
    """Both leaves of a double door, the low one at (x, y)."""
    a = (1, 0) if side in ("South", "North") else (0, 1)
    return [gap("Double", s, x, y, side), gap("Double", s, x + a[0], y + a[1], side)]


def arches(s, x, y, side, runs=1):
    """`runs` arcades of three bays, from (x, y) along the side."""
    a = (1, 0) if side in ("South", "North") else (0, 1)
    return [gap("Arch", s, x + a[0] * k, y + a[1] * k, side) for k in range(3 * runs)]


def stair(frm, x, y, climbs, wide=1):
    return {"from": frm, "foot": [x, y], "climbs": climbs, "wide": wide}


def clockwise(side):
    return SIDES[(SIDES.index(side) + 1) % 4]


def f(s, piece, x, y):
    return dict(storey=s, piece=piece, x=x, y=y)


def height(r):
    return r.get("height", 1)


class P:
    def __init__(self, plan):
        self.plan = plan
        self.rooms = plan["rooms"]
        self.storeys = max(r["storey"] + height(r) for r in self.rooms)
        self.stairs = plan["stairs"]
        self.furnish = plan["furnish"]

    def room_of(self, s, t):
        for i, r in enumerate(self.rooms):
            if r["storey"] <= s < r["storey"] + height(r) and r["x"] <= t[0] < r["x"] + r["w"] and r["y"] <= t[1] < r["y"] + r["d"]:
                return i
        return None

    def in_room(self, s, t):
        return self.room_of(s, t) is not None

    def purpose(self, s, t):
        i = self.room_of(s, t)
        return None if i is None else self.rooms[i]["purpose"]

    def parted(self, s, t, side):
        a, b = self.room_of(s, t), self.room_of(s, add(t, OUT[side]))
        return a is not None and b is not None and a != b

    def feet(self, st):
        ax, ay = OUT[clockwise(st["climbs"])]
        return [(st["foot"][0] + ax * j, st["foot"][1] + ay * j) for j in range(st.get("wide", 1))]

    def stair_rows(self, st):
        dx, dy = OUT[st["climbs"]]
        return [[(f[0] + dx * k, f[1] + dy * k) for f in self.feet(st)] for k in range(FLIGHT)]

    def stair_tiles(self, st):
        return [t for row in self.stair_rows(st) for t in row]

    def tops(self, st):
        return self.stair_rows(st)[-1]

    def landings(self, st):
        return [add(t, OUT[st["climbs"]]) for t in self.tops(st)]

    def floored(self, s, t):
        i = self.room_of(s, t)
        if i is None or self.rooms[i]["storey"] != s:
            return False
        return not any(st["from"] + 1 == s and t in self.stair_tiles(st) for st in self.stairs)

    def void(self, s, t):
        """A tall room's air above its floor."""
        i = self.room_of(s, t)
        return i is not None and self.rooms[i]["storey"] != s

    def opening(self, s, t, side):
        beyond = add(t, OUT[side])
        for o in self.plan["openings"]:
            if o["storey"] == s and (((o["x"], o["y"]) == t and o["side"] == side) or ((o["x"], o["y"]) == beyond and o["side"] == OPP[side])):
                return o["gap"]
        return None

    def size(self):
        g = [r for r in self.rooms if r["storey"] == 0]
        return max(r["x"] + r["w"] for r in g), max(r["y"] + r["d"] for r in g)

    def ways_in(self, s):
        out = []
        for o in self.plan["openings"]:
            if o["storey"] == s and o["gap"] in THROUGH and not self.in_room(s, add((o["x"], o["y"]), OUT[o["side"]])):
                out.append((o["x"], o["y"]))
        return out

    def door(self):
        w = self.ways_in(0)
        return w[0] if w else (0, 0)

    def mouths(self, st):
        """(foot, side) for each side of its first row it is walked onto by."""
        out = []
        for foot in self.feet(st):
            for side in SIDES:
                if side == st["climbs"]:
                    continue
                beyond = add(foot, OUT[side])
                if self.floored(st["from"], beyond) and not any(beyond in self.stair_tiles(o) for o in self.stairs if o["from"] == st["from"]) and not self.parted(st["from"], foot, side):
                    out.append((foot, side))
        return out

    def free(self, s, t):
        furnished = any((x["x"], x["y"]) == t and (x["storey"] == s or (x["piece"] in FIRES and x["storey"] < s)) for x in self.furnish)
        on_stair = any(st["from"] == s and t in self.stair_tiles(st) for st in self.stairs)
        return self.floored(s, t) and not furnished and not on_stair

    def solid(self, s, t, side):
        beyond = add(t, OUT[side])
        if not self.in_room(s, beyond):
            return self.opening(s, t, side) not in THROUGH
        if self.parted(s, t, side):
            return self.opening(s, t, side) not in INNER
        for st in self.stairs:
            tiles = self.stair_tiles(st)
            if st["from"] == s and (t in tiles) != (beyond in tiles):
                inside, outside = (t, beyond) if t in tiles else (beyond, t)
                if any(inside == foot and add(foot, OUT[m]) == outside for foot, m in self.mouths(st)):
                    continue
                return True
            if st["from"] + 1 == s:
                if any({t, beyond} == {top, add(top, OUT[st["climbs"]])} for top in self.tops(st)):
                    continue
                if self.floored(s, t) != self.floored(s, beyond):
                    return True
        return False


def check(plan):
    p = P(plan)
    errs = []
    w, d = p.size()
    for idx, r in enumerate(p.rooms):
        cw, cd = r["w"] - WALL, r["d"] - WALL
        short, long = LEAST[r["purpose"]]
        if min(cw, cd) < short or max(cw, cd) < long:
            errs.append(f"room {r} clear {cw}x{cd} < {short}x{long}")
        for s in range(r["storey"], r["storey"] + height(r)):
            for y in range(r["y"], r["y"] + r["d"]):
                for x in range(r["x"], r["x"] + r["w"]):
                    if not p.in_room(0, (x, y)):
                        errs.append(f"room {r} overhangs at {(x, y)}")
                    if p.room_of(s, (x, y)) != idx:
                        errs.append(f"room {r} overlaps at {(x, y)} storey {s}")
        if r["purpose"] == "Walk" and r["storey"] + height(r) != p.storeys:
            errs.append(f"walk {r} is not on top")
    for s in range(1, p.storeys):
        if not any(r["storey"] <= s < r["storey"] + height(r) for r in p.rooms):
            errs.append(f"no rooms on storey {s}")
    gaps = {}
    for o in plan["openings"]:
        t = (o["x"], o["y"])
        s = o["storey"]
        beyond = add(t, OUT[o["side"]])
        key = (s, frozenset((t, beyond)))
        if key in gaps:
            errs.append(f"{o} shares its edge with {gaps[key]}")
        gaps[key] = o
        if not p.in_room(s, t):
            errs.append(f"{o} not in a room")
            continue
        if p.in_room(s, beyond):
            if not p.parted(s, t, o["side"]) or o["gap"] not in INNER:
                errs.append(f"{o} inside a room")
        elif o["gap"] in THROUGH and s != 0 and not plan.get("walk_doors"):
            errs.append(f"{o} onto air")
        if p.purpose(s, t) == "Walk" and o["gap"] not in THROUGH:
            errs.append(f"{o} in a parapet")
    # Arches stand in runs of three along one side; a double door in pairs.
    for kind, run in (("Arch", 3), ("Double", 2), ("GreatArch", 15)):
        seen = [o for o in plan["openings"] if o["gap"] == kind]
        for o in seen:
            a = (1, 0) if o["side"] in ("South", "North") else (0, 1)
            k = 0
            while any(q["storey"] == o["storey"] and q["side"] == o["side"] and (q["x"], q["y"]) == (o["x"] - a[0] * (k + 1), o["y"] - a[1] * (k + 1)) for q in seen):
                k += 1
            if k % run == 0:
                n = 0
                while any(q["storey"] == o["storey"] and q["side"] == o["side"] and (q["x"], q["y"]) == (o["x"] + a[0] * n, o["y"] + a[1] * n) for q in seen):
                    n += 1
                if n < run:
                    errs.append(f"{kind.lower()} run at {o} is {n}, not {run}")
    for st in p.stairs:
        tiles = p.stair_tiles(st)
        for t in tiles:
            if not p.floored(st["from"], t):
                errs.append(f"{st} runs off its floor at {t}")
        if not p.mouths(st):
            errs.append(f"{st} has no foot")
        for t in tiles:
            if not p.in_room(st["from"] + 1, t):
                errs.append(f"{st} climbs out of the roof at {t}")
        for top, head in zip(p.tops(st), p.landings(st)):
            if not p.floored(st["from"] + 1, head):
                errs.append(f"{st} heads onto nothing at {head}")
            if p.parted(st["from"] + 1, top, st["climbs"]):
                errs.append(f"{st} heads into a wall at {top}")
            if not p.free(st["from"] + 1, head):
                errs.append(f"{st} head landing {head} not clear")
        for foot in p.feet(st):
            before = add(foot, (-OUT[st["climbs"]][0], -OUT[st["climbs"]][1]))
            if not p.free(st["from"], before) or p.parted(st["from"], before, st["climbs"]):
                errs.append(f"{st} foot landing {before} not clear")
    for o in plan["openings"]:
        if o["gap"] not in THROUGH:
            continue
        t = (o["x"], o["y"])
        if not p.free(o["storey"], t):
            errs.append(f"door {o} blocked inside")
        beyond = add(t, OUT[o["side"]])
        if p.in_room(o["storey"], beyond) and not p.free(o["storey"], beyond):
            errs.append(f"door {o} blocked beyond")
    for s in range(p.storeys):
        starts = list(p.ways_in(s))
        starts += [h for st in p.stairs if st["from"] + 1 == s for h in p.landings(st)]
        if not starts:
            if any(p.floored(s, (x, y)) for r in p.rooms for y in range(r["y"], r["y"] + r["d"]) for x in range(r["x"], r["x"] + r["w"])):
                errs.append(f"storey {s} has no way in")
            continue
        reached, edge = set(starts), list(starts)
        while edge:
            t = edge.pop()
            for side in SIDES:
                n = add(t, OUT[side])
                if n not in reached and p.free(s, n) and not p.solid(s, t, side):
                    reached.add(n)
                    edge.append(n)
        for r in p.rooms:
            if r["storey"] != s:
                continue
            for y in range(r["y"], r["y"] + r["d"]):
                for x in range(r["x"], r["x"] + r["w"]):
                    if p.free(s, (x, y)) and (x, y) not in reached:
                        errs.append(f"storey {s}: {(x, y)} shut in")
        for x in [x for x in p.furnish if x["storey"] == s]:
            t, piece = (x["x"], x["y"]), x["piece"]
            if not p.floored(s, t):
                errs.append(f"{x} not on a floor")
            if piece == "stool":
                ok = True
            elif piece in FIRES:
                ok = (t[0], t[1] - 1) in reached
            elif piece.startswith("bed_"):
                a = (1, 0) if piece.endswith("_y") else (0, 1)
                ok = add(t, a) in reached or (t[0] - a[0], t[1] - a[1]) in reached
            else:
                ok = any(add(t, OUT[sd]) in reached and not p.solid(s, t, sd) for sd in SIDES)
            if not ok:
                errs.append(f"{x} has no room to be used")
            if piece in FIRES and p.in_room(s, (t[0], t[1] + 1)) and not p.parted(s, t, "North"):
                errs.append(f"{x} not against a north wall")
            if piece.startswith("bed_head_"):
                wall, toward = ("North", (0, -1)) if piece.endswith("_y") else ("West", (1, 0))
                foot = add(t, toward)
                if not any(y["storey"] == s and (y["x"], y["y"]) == foot and y["piece"] == "bed_foot_" + piece[-1] for y in p.furnish):
                    errs.append(f"{x} has no foot")
                b = add(t, OUT[wall])
                if p.in_room(s, b) and not p.parted(s, t, wall):
                    errs.append(f"{x} not against a wall")
        tiles = [(x["x"], x["y"]) for x in p.furnish if x["storey"] == s]
        if len(tiles) != len(set(tiles)):
            errs.append(f"storey {s}: two pieces on one tile")
    return errs


# --- Turning a plan ----------------------------------------------------------
# A lot's `facing` is the way the plan's south side faces once turned. Turning
# renames what is drawn against a wall: `_x` pieces stand against a north wall
# and `_y` against a west one, so only a turn that takes north to west (a lot
# facing east) keeps them; any other turn needs pieces the kit does not have.
TURNS = {"South": 0, "East": 1, "North": 2, "West": 3}
SIDE_CCW = {"South": "East", "East": "North", "North": "West", "West": "South"}
# Pieces with no way they face, or two that are each other turned.
ROUND = {"table", "stool", "barrel", "chest", "crate", "sack", "anvil", "grindstone", "coal", "lectern",
         "candles", "physick_table", "well", "lantern", "winch", "lamp_post", "pinnacle", "flag_pole", "flag_staff", "spire",
         # Kept as written by the game too: a stall's name says its front, not its axis.
         "stall_arcana_s", "stall_arcana_e", "tanning_rack", "fish_crate", "beacon"}
SWAP = {"bench_x": "bench_y", "bench_y": "bench_x", "ltable_x": "ltable_y", "ltable_y": "ltable_x",
        "bar_x": "bar_y", "bar_y": "bar_x", "trough_x": "trough_y", "trough_y": "trough_x",
        "counter_x": "counter_y", "counter_y": "counter_x",
        "fish_counter_x": "fish_counter_y", "fish_counter_y": "fish_counter_x", "slipway_x": "slipway_y", "slipway_y": "slipway_x",
        **{f"hull_{k}_{a}": f"hull_{k}_{b}" for k in ("bow", "mid", "stern") for a, b in (("x", "y"), ("y", "x"))}}
# North wall to west wall, the one turn the kit can follow for wall pieces.
EAST_ONLY = {"shelf_x": "shelf_y", "bed_head_y": "bed_head_x", "bed_foot_y": "bed_foot_x",
             "bunk_head_y": "bunk_head_x", "bunk_foot_y": "bunk_foot_x",
             "hearth": None, "oven": None, "forge": None, "bread_x": None, "workbench_y": None, "altar_y": None, "pew_y": None}


def turn_piece(piece, q):
    """The piece's name once its plan is turned `q` quarters anticlockwise,
    or None when the kit has no such piece."""
    for _ in range(q):
        if piece in ROUND:
            continue
        if piece in SWAP:
            piece = SWAP[piece]
            continue
        if piece in EAST_ONLY and q == 1:
            piece = EAST_ONLY[piece]
            if piece is None:
                return None
            continue
        return None
    return piece


def turn(plan, facing):
    """`plan` turned so its south side faces `facing`, with its south-west
    tile at (0, 0) again. Raises when it holds a piece the kit cannot turn."""
    q = TURNS[facing]
    if q == 0:
        return plan
    w, d = P(plan).size()

    def tile_q(x, y):
        ww, dd = w, d
        for _ in range(q):
            x, y = dd - 1 - y, x
            ww, dd = dd, ww
        return x, y

    def side(sd):
        for _ in range(q):
            sd = SIDE_CCW[sd]
        return sd

    def rect(r):
        xs, ys = [], []
        for cx, cy in ((r["x"], r["y"]), (r["x"] + r["w"] - 1, r["y"] + r["d"] - 1)):
            nx, ny = tile_q(cx, cy)
            xs.append(nx)
            ys.append(ny)
        return dict(r, x=min(xs), y=min(ys), w=max(xs) - min(xs) + 1, d=max(ys) - min(ys) + 1)

    def point(x, y):
        # A point in the plan's frame (an outside piece's), turned about the
        # footprint the same way the tiles are.
        ww, dd = w, d
        for _ in range(q):
            x, y = dd - y, x
            ww, dd = dd, ww
        return x, y

    out = dict(plan)
    out["rooms"] = [rect(r) for r in plan["rooms"]]
    out["openings"] = []
    for o in plan["openings"]:
        nx, ny = tile_q(o["x"], o["y"])
        out["openings"].append(dict(o, x=nx, y=ny, side=side(o["side"])))
    out["stairs"] = []
    for st in plan["stairs"]:
        nx, ny = tile_q(*st["foot"])
        out["stairs"].append(dict(st, foot=[nx, ny], climbs=side(st["climbs"])))
    out["furnish"] = []
    for x in plan["furnish"]:
        piece = turn_piece(x["piece"], q)
        if piece is None:
            raise ValueError(f"{plan['name']}: {x['piece']} cannot face {facing}")
        nx, ny = tile_q(x["x"], x["y"])
        out["furnish"].append(dict(x, piece=piece, x=nx, y=ny))
    out["outside"] = []
    for o in plan.get("outside", []):
        nx, ny = point(o["x"], o["y"])
        piece = o["piece"]
        for _ in range(q):
            piece = OUTSIDE_TURN.get(piece, piece)
        out["outside"].append(dict(o, x=nx, y=ny, piece=piece))
    if "roofs" in plan:
        rs = []
        for r in plan["roofs"]:
            nr = rect(r)
            if "ridge" in r and q % 2:
                nr["ridge"] = "y" if r["ridge"] == "x" else "x"
            if "face" in r:
                nr["face"] = side(r["face"])
            rs.append(nr)
        out["roofs"] = rs
    elif q % 2:
        out["ridge"] = "y" if plan.get("ridge", "x") == "x" else "x"
    out["name"] = f"{plan['name']}@{facing.lower()}"
    return out


# What hangs outside, turned: a south-front piece to an east-front one.
OUTSIDE_TURN = {}
for base in ("sign_inn", "sign_smith", "sign_bakery", "sign_store", "sign_guild", "sign_arms"):
    OUTSIDE_TURN[f"{base}_x"] = f"{base}_y"
    OUTSIDE_TURN[f"{base}_y"] = f"{base}_x"
for base in ("hoist", "loft_door", "sign_harbour", "sign_shipyard", "sign_fish", "banner", "rose"):
    for a, b in (("x", "y"), ("y", "n"), ("n", "w"), ("w", "x")):
        OUTSIDE_TURN[f"{base}_{a}"] = f"{base}_{b}"
for a, b in (("buttress_s", "buttress_e"), ("buttress_e", "buttress_n"), ("buttress_n", "buttress_w"), ("buttress_w", "buttress_s")):
    OUTSIDE_TURN[a] = b
