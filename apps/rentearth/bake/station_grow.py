"""A station's demo layout grown outward: past each pair of its landing pads,
tier after tier, one pad as wide as the pair and long enough for a starship,
the pair's ramps leading to it, its fence ring and the kit pad's dressing at
its edges. Written as the scene's `additions.json`, with `removals.json`
taking out the fences a new ramp would meet and the pieces the game leaves
out (the level's sky sphere). A piece placed through a floor its hulls stand
proud of is put back drawn and not solid.

    python3 station_grow.py <station dir> [tiers]

Each new pad stands where its ramps lead, a ramp's fall lower.
"""
import json
import math
import os
import sys

PAD = "landing_pad__sm_landing_pad"
RAMP = "ramp__sm_ramp"
FENCE = "fence__sm_fence"
LEFT_OUT = ["__game__space_cantina__sky_system__asset__sm_skysphere__vdf9ecf"]
# Hung down through the cantina's floor at five times its size: its hulls
# stand 0.43 m over a 10 m square of the floor, the mesh nowhere.
PASSED_THROUGH = [("antenna__sm_antenna_03", [15.9, 1.6, -9.3])]
# The kit's sizes (kit.json), in metres: the pad 27.45 square with its deck
# 4.58 over its middle; the ramp 4.57 wide and 22.64 long from its pivot; a
# fence section 2 long from its pivot.
PAD_HALF = 13.727
PAD_DECK = 4.577
RAMP_WIDE = 4.573
RAMP_LONG = 22.639
FENCE_LONG = 2.0
# The ramp's walk over its pivot at its top: it falls 4.43 m from there.
RAMP_TOP = 0.0094
OUT = PAD_HALF + RAMP_LONG + PAD_HALF
# A grown pad's length in the kit's pads: past a starship's 58 m.
LONG_PAD = 2.5


def yaw_of(quat):
    x, y, z, w = quat
    assert abs(x) < 1e-3 and abs(z) < 1e-3, f"not a turn about up: {quat}"
    return 2.0 * math.atan2(y, w)


def turned(yaw, v):
    c, s = math.cos(yaw), math.sin(yaw)
    return (c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2])


def local(pad, point):
    d = [point[i] - pad["at"][i] for i in range(3)]
    return turned(-pad["yaw"], d)


def placed(scene, piece):
    out = []
    for e in scene["entities"]:
        if (e.get("placed") or {}).get("piece") == piece:
            out.append({"piece": piece, "at": e["at"], "yaw": yaw_of(e["quat"]), "size": e["scale"]})
    return out


def lateral(pad, piece, wide, long, along):
    """A piece's span across the pad's outward axis, in the pad's frame."""
    sx, _, sz = piece["size"]
    wide, long = wide * sx, long * (sz if along else sx)
    corners = [(0, 0, 0), (wide, 0, 0), (0, 0, long), (wide, 0, long)] if along else [(0, 0, 0), (long, 0, 0)]
    zs = [local(pad, [piece["at"][i] + turned(piece["yaw"], c)[i] for i in range(3)])[2] for c in corners]
    return min(zs), max(zs)


def ring_of(pad, fences):
    return [f for f in fences if all(abs(v) < PAD_HALF + 1 for v in (local(pad, f["at"])[0], local(pad, f["at"])[2]))
            and abs(f["at"][1] - (pad["at"][1] + PAD_DECK)) < 1.5]


def mouth_ramp(pad, ramps):
    out = turned(pad["yaw"], (1, 0, 0))
    mouth = [pad["at"][i] - out[i] * (PAD_HALF + RAMP_LONG) for i in range(3)]
    ramp = min(ramps, key=lambda r: math.dist((r["at"][0], r["at"][2]), (mouth[0], mouth[2])))
    assert math.dist((ramp["at"][0], ramp["at"][2]), (mouth[0], mouth[2])) < 6, f"no ramp for pad at {pad['at']}"
    return ramp


def pairs_of(pads):
    """The demo's pads two by two: side by side, facing the same way."""
    left, out = list(pads), []
    while left:
        a = left.pop(0)
        b = min((p for p in left if abs(p["yaw"] - a["yaw"]) < 1e-3), key=lambda p: math.dist(p["at"], a["at"]))
        assert abs(local(a, b["at"])[0]) < 0.5 and math.dist(a["at"], b["at"]) < 2 * PAD_HALF + 6, f"{a['at']} unpaired"
        left.remove(b)
        out.append((a, b))
    return out


def piece_of(piece, at, yaw, size):
    out = {"piece": piece, "at": [round(v, 4) for v in at], "yaw": round(yaw, 6), "scale": 1.0}
    if max(size) - min(size) > 1e-3:
        out["size"] = [round(v, 4) for v in size]
    else:
        out["scale"] = round(size[0], 4)
    return out


def fenced(template, ring, big, half, gaps, outer_gaps):
    """The demo pad's fence ring laid round a big pad, `half` its half extents
    along and across, its straight runs stretched to the new edges, with
    gaps where ramps come in (`gaps`, inner edge) and go on (`outer_gaps`)."""
    grow_x, grow_z = half[0] - PAD_HALF, half[1] - PAD_HALF
    corners, runs = [], {}
    for f in ring:
        lx, ly, lz = local(template, f["at"])
        turn = round(math.degrees(f["yaw"] - template["yaw"])) % 360
        if turn % 90:
            corners.append((lx + math.copysign(grow_x, lx), ly, lz + math.copysign(grow_z, lz), f))
        else:
            fixed = lx if turn in (90, 270) else lz
            runs.setdefault((turn, round(fixed, 1)), []).append((lx, ly, lz, f))
    out = []
    for lx, ly, lz, f in corners:
        out.append((f, (lx, ly, lz), f["yaw"], f["size"]))
    for (turn, _), run in runs.items():
        along_z = turn in (90, 270)
        lx, ly, lz, f = run[0]
        fixed = lx + math.copysign(grow_x, lx) if along_z else lz + math.copysign(grow_z, lz)
        way = turned(math.radians(turn), (1, 0, 0))[2 if along_z else 0]
        spots = [(r[2] if along_z else r[0]) for r in run]
        lo = min(min(spots), min(spots) + way * FENCE_LONG)
        hi = max(max(spots), max(spots) + way * FENCE_LONG)
        if along_z:
            lo, hi = -half[1] + (lo + PAD_HALF), half[1] - (PAD_HALF - hi)
        else:
            lo, hi = -half[0] + (lo + PAD_HALF), half[0] - (PAD_HALF - hi)
        holes = (gaps if fixed < 0 else outer_gaps) if along_z else []
        count = max(1, round((hi - lo) / FENCE_LONG))
        stretch = (hi - lo) / (count * FENCE_LONG)
        for n in range(count):
            a, b = lo + n * FENCE_LONG * stretch, lo + (n + 1) * FENCE_LONG * stretch
            if any(min(b, g1) - max(a, g0) > 0.1 for g0, g1 in holes):
                continue
            pivot = a if way > 0 else b
            spot = (fixed, ly, pivot) if along_z else (pivot, ly, fixed)
            size = [math.copysign(stretch, f["size"][0]), f["size"][1], f["size"][2]]
            out.append((f, spot, template["yaw"] + math.radians(turn), size))
    return [piece_of(FENCE, [big["at"][i] + turned(big["yaw"], spot)[i] for i in range(3)], yaw, size)
            for f, spot, yaw, size in out]


def dressing_of(scene, pad):
    """What stands on a pad's deck that is not the pad's own: its crates,
    generators and antenna."""
    out = []
    for e in scene["entities"]:
        piece = (e.get("placed") or {}).get("piece")
        if not piece or piece in (PAD, RAMP, FENCE) or piece in LEFT_OUT:
            continue
        lx, ly, lz = local(pad, e["at"])
        if abs(lx) < PAD_HALF and abs(lz) < PAD_HALF and -1 < ly - PAD_DECK < 8:
            out.append((piece, (lx, ly, lz), e["quat"], e["scale"]))
    return out


def turn_quat(yaw, quat):
    """`quat` turned a further `yaw` about up."""
    c, s = math.cos(yaw / 2), math.sin(yaw / 2)
    x, y, z, w = quat
    return [c * x + s * z, c * y + s * w, c * z - s * x, c * w - s * y]


def dressed(dressing, template, big, half):
    """A pad's dressing laid on a big pad, each piece pushed out as far as
    the big pad is wider, so it keeps to the edges and the middle is clear."""
    grow_x, grow_z = half[0] - PAD_HALF, half[1] - PAD_HALF
    out = []
    for piece, (lx, ly, lz), quat, size in dressing:
        spot = (lx + math.copysign(grow_x, lx), ly, lz + math.copysign(grow_z, lz))
        at = [big["at"][i] + turned(big["yaw"], spot)[i] for i in range(3)]
        added = piece_of(piece, at, 0.0, size)
        added["quat"] = [round(v, 6) for v in turn_quat(big["yaw"] - template["yaw"], quat)]
        out.append(added)
    return out


def grow(scene, tiers):
    """Past each pair of the demo's pads, tier after tier, one pad as wide as
    the pair and LONG_PAD long, which takes a starship: the pair's two ramps
    lead to it, and two more lead on from it."""
    pads, ramps, fences = placed(scene, PAD), placed(scene, RAMP), placed(scene, FENCE)
    additions, removals = [], [{"piece": p} for p in LEFT_OUT]
    for piece, at in PASSED_THROUGH:
        e = next(e for e in scene["entities"]
                 if (e.get("placed") or {}).get("piece") == piece and math.dist(e["at"], at) < 0.05)
        removals.append({"piece": piece, "at": e["at"]})
        through = piece_of(piece, e["at"], 0.0, e["scale"])
        through["quat"] = e["quat"]
        through["collides"] = False
        additions.append(through)
    for a, b in pairs_of(pads):
        out = turned(a["yaw"], (1, 0, 0))
        side = local(a, b["at"])[2]
        half = (PAD_HALF * LONG_PAD, (abs(side) + 2 * PAD_HALF) / 2)
        step = 2 * half[0] + RAMP_LONG
        drop = mouth_ramp(a, ramps)["at"][1] + RAMP_TOP - (a["at"][1] + PAD_DECK)
        ring_a = ring_of(a, fences)
        dressing = dressing_of(scene, a)
        spans = []
        for pad in (a, b):
            ramp = mouth_ramp(pad, ramps)
            lo, hi = lateral(pad, ramp, RAMP_WIDE, RAMP_LONG, True)
            off = local(a, pad["at"])[2] - side / 2
            spans.append((lo + off - 0.5, hi + off + 0.5))
            ring = ring_of(pad, fences)
            meets = [f for f in ring if local(pad, f["at"])[0] > PAD_HALF - 1.5
                     and min(lateral(pad, f, 0, FENCE_LONG, False)[1], hi) - max(lateral(pad, f, 0, FENCE_LONG, False)[0], lo) > 0.5]
            removals += [{"piece": FENCE, "at": f["at"]} for f in meets]
            for tier in range(1, tiers + 1):
                along = OUT + (tier - 1) * step
                shift = [out[i] * along for i in range(3)]
                shift[1] = -drop * tier
                additions.append(piece_of(RAMP, [ramp["at"][i] + shift[i] for i in range(3)], ramp["yaw"], ramp["size"]))
        middle = [(a["at"][i] + b["at"][i]) / 2 for i in range(3)]
        for tier in range(1, tiers + 1):
            near = OUT - PAD_HALF + (tier - 1) * step
            at = [middle[i] + out[i] * (near + half[0]) for i in range(3)]
            at[1] = middle[1] - drop * tier
            big = {"at": at, "yaw": a["yaw"]}
            additions.append(piece_of(PAD, at, a["yaw"], [half[0] / PAD_HALF, 1.0, half[1] / PAD_HALF]))
            template = {"at": [a["at"][0], a["at"][1], a["at"][2]], "yaw": a["yaw"]}
            additions += fenced(template, ring_a, big, half, spans, [] if tier == tiers else spans)
            additions += dressed(dressing, template, big, half)
    return additions, removals


def main():
    folder = sys.argv[1]
    tiers = int(sys.argv[2]) if len(sys.argv) > 2 else 2
    with open(os.path.join(folder, "scene.json")) as f:
        scene = json.load(f)
    additions, removals = grow(scene, tiers)
    with open(os.path.join(folder, "additions.json"), "w") as f:
        json.dump(additions, f, indent=1)
    with open(os.path.join(folder, "removals.json"), "w") as f:
        json.dump(removals, f, indent=1)
    pads = sum(1 for a in additions if a["piece"] == PAD)
    print(f"station_grow: {pads} pads added in {tiers} tiers, {len(additions)} pieces, {len(removals)} removed")


main()
