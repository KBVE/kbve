"""Names the clips in the baked animation packs that look broken, from each
`<pack>.glb` and the `<pack>.json` the bake wrote beside it. Detection only.

    moon run rentearth:pack-audit -- [packs_dir] [--out report.md] [--json report.json] [--strict]

Needs numpy; without moon, `python3 -I apps/rentearth/bake/pack_audit.py`.
"""
import argparse
import glob
import json
import math
import os
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gait

GAME = os.path.join(HERE, "..", "game", "assets")
PACKS = os.path.join(GAME, "preview", "models", "rentearth-technician", "packs")

SPINE = ["pelvis", "spine_01", "spine_02", "spine_03", "spine_04", "spine_05", "neck_01", "neck_02", "head"]
ARM = ["clavicle", "upperarm", "lowerarm", "hand"]
LEG = ["thigh", "calf", "foot", "ball"]
TRACKED = SPINE + [f"{bone}_{side}" for side in "lr" for bone in ARM + LEG]


def read_glb(path):
    """A .glb's JSON and its binary chunk."""
    with open(path, "rb") as f:
        magic, _, whole = struct.unpack("<III", f.read(12))
        if magic != 0x46546C67:
            raise ValueError(f"{path} is not a .glb")
        if os.path.getsize(path) < whole:
            raise ValueError(f"{path} is cut short, {os.path.getsize(path)} bytes of {whole}")
        size, _ = struct.unpack("<II", f.read(8))
        gltf = json.loads(f.read(size))
        size, _ = struct.unpack("<II", f.read(8))
        return gltf, f.read(size)


WIDTH = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}


class Glb:
    def __init__(self, path):
        import numpy

        self.np = numpy
        self.gltf, self.bin = read_glb(path)
        self.nodes = self.gltf["nodes"]
        self.parent = {child: n for n, node in enumerate(self.nodes) for child in node.get("children", [])}
        self.index = {node.get("name"): n for n, node in enumerate(self.nodes)}
        self.clips = {a["name"]: a for a in self.gltf.get("animations", [])}

    def accessor(self, n):
        np = self.np
        acc = self.gltf["accessors"][n]
        view = self.gltf["bufferViews"][acc["bufferView"]]
        if acc["componentType"] != 5126 or view.get("byteStride"):
            raise ValueError("an animation accessor that is not plain floats")
        width = WIDTH[acc["type"]]
        at = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        values = np.frombuffer(self.bin, dtype="<f4", count=acc["count"] * width, offset=at)
        return values.reshape(acc["count"], width) if width > 1 else values

    def rest(self, n):
        np = self.np
        node = self.nodes[n]
        return (
            np.array(node.get("translation", [0, 0, 0]), dtype=float),
            np.array(node.get("rotation", [0, 0, 0, 1]), dtype=float),
            np.array(node.get("scale", [1, 1, 1]), dtype=float),
        )

    def chain(self, n):
        out = [n]
        while out[-1] in self.parent:
            out.append(self.parent[out[-1]])
        return out[::-1]


def sampled(np, times, values, at, step):
    """A channel's values at the times `at`."""
    if len(times) == len(at) and np.array_equal(times, at):
        return values.astype(float)
    after = np.clip(np.searchsorted(times, at, side="right"), 1, len(times) - 1) if len(times) > 1 else np.zeros(len(at), int)
    before = np.maximum(after - 1, 0)
    a, b = values[before].astype(float), values[after].astype(float)
    if step or len(times) < 2:
        return np.where((at >= times[after])[:, None], b, a) if len(times) > 1 else a
    span = np.maximum(times[after] - times[before], 1e-9)
    t = np.clip((at - times[before]) / span, 0.0, 1.0)[:, None]
    if values.shape[1] == 4:
        b = np.where((np.sum(a * b, axis=1) < 0)[:, None], -b, b)
    return a + (b - a) * t


def matrices(np, t, r, s):
    """Local 4x4s, one a frame, of translations, xyzw quaternions and scales."""
    r = r / np.maximum(np.linalg.norm(r, axis=1, keepdims=True), 1e-9)
    x, y, z, w = r[:, 0], r[:, 1], r[:, 2], r[:, 3]
    m = np.zeros((len(r), 4, 4))
    m[:, 0, 0], m[:, 0, 1], m[:, 0, 2] = 1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)
    m[:, 1, 0], m[:, 1, 1], m[:, 1, 2] = 2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)
    m[:, 2, 0], m[:, 2, 1], m[:, 2, 2] = 2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)
    m[:, :3, :3] *= s[:, None, :]
    m[:, :3, 3] = t
    m[:, 3, 3] = 1.0
    return m


def posed(glb, locals_, frames):
    """World places of the tracked bones, frames x bones x 3, from each bone's
    local (t, r, s) arrays; a bone with none is at rest."""
    np = glb.np
    world, places = {}, []
    for name in TRACKED:
        for n in glb.chain(glb.index[name]):
            if n in world:
                continue
            t, r, s = locals_.get(n) or tuple(np.repeat(part[None], frames, axis=0) for part in glb.rest(n))
            local = matrices(np, t, r, s)
            world[n] = world[glb.parent[n]] @ local if n in glb.parent else local
        places.append(world[glb.index[name]][:, :3, 3])
    return np.stack(places, axis=1)


def angle_between(np, a, b):
    """Degrees between xyzw quaternions, row by row."""
    a = a / np.maximum(np.linalg.norm(a, axis=-1, keepdims=True), 1e-9)
    b = b / np.maximum(np.linalg.norm(b, axis=-1, keepdims=True), 1e-9)
    return np.degrees(2 * np.arccos(np.clip(np.abs(np.sum(a * b, axis=-1)), 0.0, 1.0)))


def measure(glb, name, sequence=None):
    """What the audit judges a clip by; lengths in metres, y up, the figure
    facing +z with its left toward +x."""
    np = glb.np
    clip = glb.clips[name]
    tracked = {glb.index[b]: b for b in TRACKED}
    out = {"channels": len(clip["channels"])}
    paths = {}
    not_numbers = 0
    off_unit = off_scale = 0.0
    for channel in clip["channels"]:
        sampler = clip["samplers"][channel["sampler"]]
        node, path = channel["target"].get("node"), channel["target"]["path"]
        values = glb.accessor(sampler["output"])
        bad = int(np.count_nonzero(~np.isfinite(values)))
        not_numbers += bad
        if not bad and path == "rotation":
            off_unit = max(off_unit, float(np.max(np.abs(np.linalg.norm(values, axis=1) - 1.0))))
        if not bad and path == "scale":
            off_scale = max(off_scale, float(np.max(np.abs(values - 1.0))))
        if node in tracked:
            paths[(node, path)] = (glb.accessor(sampler["input"]), values, sampler.get("interpolation") == "STEP")
    out["not_numbers"], out["off_unit"], out["off_scale"] = not_numbers, round(off_unit, 5), round(off_scale, 5)
    out["unkeyed"] = sorted(b for n, b in tracked.items() if (n, "rotation") not in paths)
    if not paths:
        out["frames"] = 0
        return out
    at = max((times for times, _, _ in paths.values()), key=len)
    out["frames"] = int(len(at))
    out["span"] = round(float(at[-1] - at[0]), 4)
    out["last_key"] = round(float(at[-1]), 4)
    start = (sequence or {}).get("start", float(at[0]))
    length = (sequence or {}).get("length", out["span"])
    # The game plays from `start` for `length`; frames outside are never seen.
    seen = (at >= start - 1e-3) & (at <= start + length + 1e-3)
    if np.count_nonzero(seen) < 2 or not_numbers:
        out["frames_seen"] = int(np.count_nonzero(seen))
        return out
    at = at[seen]
    frames = len(at)
    out["frames_seen"] = frames
    out["ends"] = round(float(at[-1]), 4)
    locals_, still, at_rest, turned = {}, [], [], []
    for n, bone in tracked.items():
        parts = []
        for path, rest in zip(("translation", "rotation", "scale"), glb.rest(n)):
            if (n, path) in paths:
                times, values, step = paths[(n, path)]
                parts.append(sampled(np, times, values, at, step))
            else:
                parts.append(np.repeat(rest[None], frames, axis=0))
        locals_[n] = tuple(parts)
        from_rest = angle_between(np, parts[1], glb.rest(n)[1][None])
        turned.append(from_rest)
        if bone != "pelvis" and float(np.max(angle_between(np, parts[1], parts[1][:1]))) < 0.05:
            still.append(bone)
            if float(np.max(from_rest)) < 0.05:
                at_rest.append(bone)
    out["still"], out["at_rest"] = sorted(still), sorted(at_rest)
    turned = np.stack(turned, axis=1)
    limbs = [i for i, b in enumerate(TRACKED) if b.split("_")[0] in ("upperarm", "lowerarm", "thigh", "calf")]
    from_rest = np.mean(turned[:, limbs], axis=1)
    out["rest_first"], out["rest_last"] = round(float(from_rest[0]), 2), round(float(from_rest[-1]), 2)
    out["rest_median"] = round(float(np.median(from_rest)), 2)
    legs = np.mean(turned[:, [i for i, b in enumerate(TRACKED) if b.split("_")[0] in ("thigh", "calf")]], axis=1)
    out["legs_rest_first"], out["legs_rest_last"] = round(float(legs[0]), 2), round(float(legs[-1]), 2)

    at_rest_pose = posed(glb, {}, 1)
    places = posed(glb, locals_, frames)
    col = {b: i for i, b in enumerate(TRACKED)}
    place = lambda bone: places[:, col[bone]]
    stood = lambda bone: at_rest_pose[0, col[bone]]
    pelvis = place("pelvis")
    tall = float(stood("pelvis")[1])
    out["pelvis_rest"] = round(tall, 3)
    high = pelvis[:, 1] / tall
    out["pelvis_median"], out["pelvis_min"], out["pelvis_max"] = (round(float(v), 3) for v in (np.median(high), high.min(), high.max()))
    out["pelvis_first"], out["pelvis_last"] = round(float(pelvis[0, 1]), 3), round(float(pelvis[-1, 1]), 3)
    flat = pelvis[:, [0, 2]] - pelvis[0, [0, 2]]
    off = np.linalg.norm(pelvis[:, [0, 2]] - stood("pelvis")[[0, 2]], axis=1)
    out["pelvis_off_first"], out["pelvis_off_last"] = round(float(off[0]), 3), round(float(off[-1]), 3)
    out["pelvis_strays"] = round(float(np.max(np.linalg.norm(flat, axis=1))), 3)

    feet = ["foot_l", "foot_r", "ball_l", "ball_r"]
    over = np.stack([place(b)[:, 1] - stood(b)[1] for b in feet], axis=1)
    lowest = over.min(axis=1)
    out["feet_lowest"], out["feet_highest"] = round(float(lowest.min()), 3), round(float(lowest.max()), 3)
    out["feet_median"] = round(float(np.median(lowest)), 3)
    out["feet_sunk"] = round(float(np.mean(lowest < LIMITS["sunk_m"])), 3)

    # Arms out level to either side, as a T-pose holds them.
    def level(side, frame):
        arm = place(f"lowerarm_{side}")[frame] - place(f"upperarm_{side}")[frame]
        fore = place(f"hand_{side}")[frame] - place(f"lowerarm_{side}")[frame]
        outward = 1.0 if side == "l" else -1.0
        return min(float(v[0] * outward / max(np.linalg.norm(v), 1e-9)) for v in (arm, fore))

    out["arms_out_first"] = round(min(level("l", 0), level("r", 0)), 3)
    out["arms_out_last"] = round(min(level("l", -1), level("r", -1)), 3)

    steps = np.linalg.norm(np.diff(places, axis=0), axis=2).max(axis=1)
    dt = np.maximum(np.diff(at), 1e-6)
    speeds = steps / dt
    out["step_median"] = round(float(np.median(steps)), 4)
    worst = int(np.argmax(speeds))
    out["pop"], out["pop_at"] = round(float(steps[worst]), 3), round(float(at[worst + 1]), 3)
    out["pop_speed"] = round(float(speeds[worst]), 2)
    # A pop is one frame's leap with ordinary motion either side of it.
    beside = [steps[i] for i in (worst - 1, worst + 1) if 0 <= i < len(steps)]
    out["pop_over_beside"] = round(float(steps[worst] / max(max(beside, default=0.0), 1e-4)), 2)
    # And one frame out of place has a leap in and a leap back out.
    out["spike"], out["spike_at"] = 0.0, 0.0
    if frames >= 3:
        each = np.linalg.norm(np.diff(places, axis=0), axis=2)
        lone = (np.minimum(each[:-1], each[1:]) - np.linalg.norm(places[2:] - places[:-2], axis=2)).max(axis=1)
        out["spike"], out["spike_at"] = round(float(lone.max()), 3), round(float(at[int(np.argmax(lone)) + 1]), 3)
    out["loop_gap"] = round(float(np.linalg.norm(places[-1] - places[0], axis=1).max()), 3)

    left, right = place("ball_l"), place("ball_r")
    ankles = place("foot_l") - place("foot_r")
    out["stance_wide"] = round(float(np.median(np.abs(ankles[:, 0]))), 3)
    apart = np.linalg.norm(ankles[:, [0, 2]], axis=1)
    out["stance_apart"] = round(float(np.median(apart)), 3)
    out["stride"] = round(float(apart.max() - apart.min()), 3)
    walked = gait.feet(left[:, [0, 2, 1]], right[:, [0, 2, 1]], at)
    out["foot_speed"], out["feet_walk"] = round(walked["speed"], 3), walked["gait"]
    # Degrees to the left of straight ahead that the planted feet say it goes.
    out["foot_way"] = round(math.degrees(math.atan2(*walked["way"])), 1)
    heights = places[:, :, 1]
    out["lowest_min"], out["lowest_max"] = round(float(heights.min(axis=1).min()), 3), round(float(heights.min(axis=1).max()), 3)
    out["end_speed"] = round(float(np.linalg.norm(places[-1] - places[-2], axis=1).max() / dt[-1]), 2)
    # Where the hands, feet and head are at eight even steps: what two clips that move alike share.
    ends = [col[b] for b in ("hand_l", "hand_r", "foot_l", "foot_r", "head")]
    out["sign"] = places[np.linspace(0, frames - 1, 8).round().astype(int)][:, ends].reshape(-1)
    return out


# Metres within which two clips of one length move alike.
ALIKE = 0.002


def alike(signed):
    """Groups of names whose clips are as long and move alike, from (name, frames, sign) rows."""
    import numpy as np

    groups = []
    for name, frames, sign in signed:
        for group in groups:
            if group[0][1] == frames and float(np.max(np.abs(group[0][2] - sign))) < ALIKE:
                group.append((name, frames, sign))
                break
        else:
            groups.append([(name, frames, sign)])
    return [sorted(name for name, _, _ in group) for group in groups if len(group) > 1]


GAITS = {"walk", "jog", "run", "sprint", "shamble", "crawl"}
# Words that make a name with a gait in it something other than the plain cycle.
NOT_A_CYCLE = set(
    "start stop pivot turn break to into spin arc circle reface jump land fall apex hurdle mantle vault climb avoid "
    "up down entry exit end slide fidget twitch hit death catch out trans equip ready fire reload recovery arrive "
    "stumble roll dodge takedown knock stun cast recall respawn spawn bound switch bench chair talk low med high "
    "reach light heavy tackle shove dash off cliff poses ragdoll getup kip lie bite scratch push carry patrol".split()
)
LOW = set(
    "crouch slide death knock ragdoll getup crawl lie sit chair bench ground kneeling roll takedown tackle kip drive "
    "meditate handstand stun recovery catch push tired cry".split()
)
AIRBORNE = set("jump fall apex land hurdle mantle vault climb cliff bound swim tread ledge dash dodge step".split())
WAYS = {"f": 0, "forward": 0, "fl": 45, "l": 90, "left": 90, "bl": 135, "b": 180, "back": 180, "br": -135, "r": -90, "right": -90, "fr": -45}


def kind(name):
    """What a clip's name says of it: whether it is a plain cycle, a gait,
    stood upright on the ground, and which way it goes."""
    words = name.split("_")
    has = lambda group: any(w in group for w in words)
    loop = "loop" in words
    cycle = loop or ((has(GAITS) or "idle" in words) and not has(NOT_A_CYCLE))
    gait = cycle and has(GAITS) and not has(NOT_A_CYCLE) and "idle" not in words
    grounded = not has(AIRBORNE) and not has({"death", "knock", "ragdoll", "getup", "lie", "kip", "handstand", "poses", "uphill", "downhill"})
    # The way follows the gait, `jog_l`: the `f` of `lyra_f_pistol_jog_l` is not one.
    after = [after for word, after in zip(words, words[1:]) if word in GAITS and after in WAYS]
    return {
        "cycle": cycle,
        "gait": gait,
        "upright": cycle and not loop and grounded and not has(LOW),
        "grounded": grounded,
        "way": WAYS[after[0]] if gait and after else None,
        "death": "death" in words and "knock" not in words,
        "knock": "knock" in words,
        "aloft": has(AIRBORNE),
        "getup": words[0] == "getup",
        "poses": "poses" in words,
    }


# What a clip is held to. Each was set against the committed character's own
# clips (models/rentearth-technician/character.glb), whose worst is given.
LIMITS = {
    # tools/museum.rs warns "hardly any length" at the same length.
    "short_s": 0.05,
    "short_frames": 4,
    # Seconds the bake's length may run past the file's last key: a frame and a half at 30 a second.
    "outruns_s": 0.05,
    # The lowest joint over the ground: 0.19 m at most in the deaths that fall where they stand, 0.41 in one thrown.
    "thrown_m": 0.35,
    # A joint's speed into a death's last frame: 0.97 m/s at most in those that come to rest, 3.7 in one cut off falling.
    "cut_off": 2.0,
    "hangs_m": 0.4,
    # The longest committed clip, `sit`, is 25 s; Paragon's relaxed idles run to 42 s and are whole.
    "long_s": 60.0,
    "quaternion": 1e-3,
    "scale": 0.01,
    # Limbs stand 18 degrees off the rest pose in the committed idles; no baked clip comes under 12.
    "rest_deg": 5.0,
    # Both arms level: 0.54 at most in the committed clips, 0.7 in the rest A-pose.
    "arms_out": 0.85,
    "legs_rest_deg": 8.0,
    # One frame's leap of a joint: at most 1.8 times the frames beside it in the committed clips.
    # A struck body or a strike snaps 0.29 m in a frame (hits/hit_f_dekker, melee/staff_d), which is the motion;
    # the last frame is where a bake leaves a stray pose, and is held to less.
    "pop_m": 0.3,
    "pop_end_m": 0.15,
    "pop_ratio": 4.0,
    # A lone frame out of place: 0.07 m at most in the committed clips.
    "spike_m": 0.15,
    # A loop's last pose against its first: `rifle_sprint` closes 0.74 of its largest step short.
    "loop_m": 0.05,
    "loop_ratio": 1.5,
    # The pelvis over its rest height: 0.90 to 1.04 standing and going, 0.76 in `crouch_walk`.
    "pelvis_low": 0.82,
    "pelvis_high": 1.10,
    # The lower foot against where it rests: -0.01 to 0.07 m on the ground, -0.05 sliding.
    "sunk_m": -0.06,
    "sunk_part": 0.3,
    "floating_m": 0.08,
    # tools/museum.rs STRAYS, and its LAIN for a death's end; a get-up by docs/plans/rentearth-animation-flows.
    "strays_m": 0.6,
    "lain_m": 0.5,
    "stood_m": 0.8,
    # A cycle's pelvis off where it began: 0.11 m at most in the committed gaits.
    "wanders_m": 0.25,
    # The planted feet's speed against the bake's: within 0.20 of it in the committed gaits.
    "slides_part": 0.3,
    "stride_m": 0.1,
    "feet_speed": 0.3,
    # The way the planted feet go against the name: within 2 degrees in the committed gaits.
    "way_deg": 30.0,
    # Ankles apart across the body: 0.42 m at most going ahead or standing, 0.57 stepping aside.
    "wide_m": 0.55,
}
ALWAYS = 100.0


def found(defect, said, worth=1.0, measured=None, limit=None):
    return {"defect": defect, "said": said, "worth": round(float(worth), 2), "measured": measured, "limit": limit}


def times(measured, limit):
    return abs(measured) / max(abs(limit), 1e-9)


def judge(name, m, sequence, common_rest=()):
    """A clip's defects, from its measures and what the bake wrote of it."""
    k, L, out = kind(name), LIMITS, []
    add = lambda *a, **kw: out.append(found(*a, **kw))
    if m.get("not_numbers"):
        add("not_numbers", f"{m['not_numbers']} values are not numbers", ALWAYS, m["not_numbers"], 0)
    if m.get("off_unit", 0) > L["quaternion"]:
        add("quaternion", f"a rotation is {m['off_unit']} off unit length", ALWAYS, m["off_unit"], L["quaternion"])
    if m.get("off_scale", 0) > L["scale"]:
        add("scale", f"a bone is scaled {m['off_scale']} off 1", times(m["off_scale"], L["scale"]), m["off_scale"], L["scale"])
    if m.get("unkeyed"):
        add("unkeyed", "no rotation keyed on " + ", ".join(m["unkeyed"]), 5 + len(m["unkeyed"]), len(m["unkeyed"]), 0)
    length = (sequence or {}).get("length", m.get("span", 0.0))
    if sequence is None:
        add("unmeasured", "in the .glb but not in the bake's .json", ALWAYS)
    runs_to = (sequence or {}).get("start", 0.0) + length
    if sequence is not None and "last_key" in m and runs_to > m["last_key"] + L["outruns_s"]:
        add("outruns", f"the bake says it runs to {round(runs_to, 3)} s, the file's keys end at {m['last_key']} s", ALWAYS / 4,
            round(runs_to - m["last_key"], 3), L["outruns_s"])
    if length <= L["short_s"] or m.get("frames_seen", 0) < L["short_frames"]:
        add("short", f"hardly any length: {length} s, {m.get('frames_seen', 0)} of {m.get('frames', 0)} frames played", ALWAYS / 2, length, L["short_s"])
        return out
    if length > L["long_s"]:
        add("long", f"{length} s long", times(length, L["long_s"]), length, L["long_s"])
    if "pelvis_median" not in m:
        return out
    # Sources differ in whether they key the second neck bone, the clavicles and the toes.
    limbs = ("upperarm", "lowerarm", "hand", "thigh", "calf", "foot", "head")
    unposed = [b for b in m.get("at_rest", []) if b not in common_rest and b.rsplit("_", 1)[0] in limbs]
    if unposed:
        add("unposed", "left at rest throughout: " + ", ".join(unposed), 2 + len(unposed), len(unposed), 0)
    for when in ("first", "last"):
        if m[f"rest_{when}"] < L["rest_deg"]:
            add("rest_pose", f"{when} frame is the rest pose, limbs {m[f'rest_{when}']} deg off it", ALWAYS / 4, m[f"rest_{when}"], L["rest_deg"])
        elif m[f"arms_out_{when}"] > L["arms_out"] and m[f"legs_rest_{when}"] < L["legs_rest_deg"]:
            add("rest_pose", f"{when} frame is a T-pose, arms {m[f'arms_out_{when}']} level", ALWAYS / 4, m[f"arms_out_{when}"], L["arms_out"])
    if not k["poses"]:
        last = m["pop_at"] >= m["ends"] - 1e-3
        limit = L["pop_end_m"] if last else L["pop_m"]
        if m["pop"] >= limit and m["pop_over_beside"] >= L["pop_ratio"]:
            where = "its last frame" if last else f"{m['pop_at']} s"
            beside = "over 20" if m["pop_over_beside"] > 20 else m["pop_over_beside"]
            add("pop", f"a joint leaps {m['pop']} m in one frame at {where}, {beside}x the frames beside it",
                2 * times(m["pop"], limit), m["pop"], limit)
        elif m["spike"] >= L["spike_m"]:
            add("pop", f"one frame at {m['spike_at']} s is {m['spike']} m out of place", 2 * times(m["spike"], L["spike_m"]), m["spike"], L["spike_m"])
    if k["cycle"] and m["loop_gap"] > L["loop_m"] and m["loop_gap"] > L["loop_ratio"] * m["pop"]:
        add("loop", f"does not loop: its end is {m['loop_gap']} m off its start, its largest step {m['pop']} m",
            2 * times(m["loop_gap"], L["loop_m"]), m["loop_gap"], L["loop_m"])
    if k["upright"]:
        if m["pelvis_median"] < L["pelvis_low"]:
            add("low", f"pelvis at {m['pelvis_median']} of standing height", 1 + 10 * (L["pelvis_low"] - m["pelvis_median"]), m["pelvis_median"], L["pelvis_low"])
        if m["pelvis_median"] > L["pelvis_high"]:
            add("high", f"pelvis at {m['pelvis_median']} of standing height", 1 + 10 * (m["pelvis_median"] - L["pelvis_high"]), m["pelvis_median"], L["pelvis_high"])
        if m["stance_wide"] > L["wide_m"] and k["way"] in (None, 0, 180):
            add("wide", f"feet {m['stance_wide']} m apart across the body", times(m["stance_wide"], L["wide_m"]), m["stance_wide"], L["wide_m"])
    # Kneeling and sitting turn the feet over: emotes/deep_breath kneels with its toes 0.11 m up.
    if k["grounded"] and m["pelvis_median"] >= L["pelvis_low"]:
        if m["feet_sunk"] > L["sunk_part"]:
            add("sunk", f"a foot is {-m['feet_median']} m under the ground, {round(100 * m['feet_sunk'])}% of frames past {-L['sunk_m']} m",
                times(m["feet_median"], L["sunk_m"]), m["feet_median"], L["sunk_m"])
        if m["feet_lowest"] > L["floating_m"]:
            add("floating", f"no foot comes nearer the ground than {m['feet_lowest']} m", times(m["feet_lowest"], L["floating_m"]), m["feet_lowest"], L["floating_m"])
    # A death's fall is carried by the game; one of a pair stands where the two's shared origin puts it.
    carried = "drift" in (sequence or {}) or "placed" in (sequence or {})
    if k["death"]:
        if sequence is not None and not carried:
            add("death_unmeasured", "a death with no fall measured: rebake", 3.0)
        if m["pelvis_last"] > L["lain_m"]:
            add("ends_standing", f"a death that ends with the pelvis {m['pelvis_last']} m up", 2 * times(m["pelvis_last"], L["lain_m"]), m["pelvis_last"], L["lain_m"])
        if m["lowest_max"] > L["thrown_m"]:
            add("thrown", f"a death that leaves the ground, no joint under {m['lowest_max']} m", 2 * times(m["lowest_max"], L["thrown_m"]), m["lowest_max"], L["thrown_m"])
        if m["end_speed"] > L["cut_off"]:
            add("cut_off", f"a death still going {m['end_speed']} m/s at its last frame", times(m["end_speed"], L["cut_off"]), m["end_speed"], L["cut_off"])
    if k["knock"] and m["feet_walk"]:
        add("knock_runs", f"a knock whose feet run on the spot at {m['foot_speed']} m/s", 3.0, m["foot_speed"], 0.0)
    if not k["aloft"] and m["lowest_min"] > L["hangs_m"]:
        add("hangs", f"hangs in the air, no joint ever under {m['lowest_min']} m", 2 * times(m["lowest_min"], L["hangs_m"]), m["lowest_min"], L["hangs_m"])
    if k["getup"] and "crouch" not in name.split("_") and m["pelvis_last"] < L["stood_m"]:
        add("not_stood", f"a get-up that ends with the pelvis {m['pelvis_last']} m up", 2 * times(L["stood_m"], m["pelvis_last"]), m["pelvis_last"], L["stood_m"])
    if k["cycle"] and m["pelvis_strays"] > L["wanders_m"]:
        add("wanders", f"in place, yet the pelvis goes {m['pelvis_strays']} m off where it began", times(m["pelvis_strays"], L["wanders_m"]), m["pelvis_strays"], L["wanders_m"])
    elif not carried and m["pelvis_off_last"] > L["strays_m"]:
        began = m["pelvis_off_first"] > L["strays_m"]
        said = f"begins {m['pelvis_off_first']} m and ends {m['pelvis_off_last']} m off the figure's place"
        add("off_place" if began else "strays", said, times(m["pelvis_off_last"], L["strays_m"]), m["pelvis_off_last"], L["strays_m"])
    if k["gait"]:
        speed = (sequence or {}).get("speed", 0.0)
        if m["stride"] < L["stride_m"] or m["foot_speed"] < L["feet_speed"]:
            add("no_stride", f"a gait whose feet do not step: stride {m['stride']} m, feet {m['foot_speed']} m/s", 4.0, m["stride"], L["stride_m"])
        elif speed <= 0.0:
            add("no_speed", f"the bake gives it no speed, its feet go {m['foot_speed']} m/s", 3.0, m["foot_speed"], 0.0)
        else:
            off = abs(m["foot_speed"] - speed) / speed
            if off > L["slides_part"]:
                add("slides", f"feet go {m['foot_speed']} m/s under a body moved {speed} m/s", times(off, L["slides_part"]), round(off, 2), L["slides_part"])
            if k["way"] is not None:
                turned = abs((m["foot_way"] - k["way"] + 180.0) % 360.0 - 180.0)
                if turned > L["way_deg"]:
                    add("wrong_way", f"named to go {k['way']} deg left of ahead, its feet go {m['foot_way']}", times(turned, L["way_deg"]), m["foot_way"], k["way"])
    return out


def listed(lists):
    """Each pack's `name=source` lines, from bake/anim_packs."""
    packs = {}
    for path in sorted(glob.glob(os.path.join(lists, "*.txt"))):
        lines = (line.strip() for line in open(path))
        packs[os.path.splitext(os.path.basename(path))[0]] = dict(
            line.split("=", 1) for line in lines if "=" in line and not line.startswith("#")
        )
    return packs


def twins(named):
    """Groups of names that share a value, from (name, value) pairs."""
    groups = {}
    for name, value in named:
        groups.setdefault(value, []).append(name)
    return [sorted(names) for names in groups.values() if len(names) > 1]


def audit(packs_dir, lists=None):
    """Every pack's clips measured and judged: {pack: {clips, findings, notes, measures}}."""
    sources = listed(lists) if lists else {}
    report, signed = {}, []
    there = lambda kind: {os.path.splitext(os.path.basename(p))[0] for p in glob.glob(os.path.join(packs_dir, "*." + kind))}
    baked, begun = there("glb"), there("json")
    for pack in sorted(baked | begun | set(sources)):
        mine = report[pack] = {"clips": 0, "findings": {}, "notes": [], "measures": {}}
        if pack not in baked:
            mine["notes"].append("not audited: a .json and no .glb, so still being baked" if pack in begun else "not audited: not baked")
            continue
        try:
            glb = Glb(os.path.join(packs_dir, pack + ".glb"))
            baked_as = {"sequences": {}}
            measured_at = os.path.join(packs_dir, pack + ".json")
            if os.path.isfile(measured_at):
                with open(measured_at) as f:
                    baked_as = json.load(f)
        except (ValueError, struct.error) as why:
            mine["notes"].append(f"not read, perhaps still being baked: {why}")
            continue
        sequences = baked_as["sequences"]
        measures = mine["measures"] = {name: measure(glb, name, sequences.get(name)) for name in glb.clips}
        mine["clips"] = len(measures)
        # A bone most of the pack leaves at rest is its source skeleton's lack, said once.
        rests = [b for m in measures.values() for b in m.get("at_rest", [])]
        common = sorted(b for b in set(rests) if rests.count(b) > len(measures) / 2)
        if common:
            mine["notes"].append("at rest in most of the pack's clips: " + ", ".join(common))
        for name, m in measures.items():
            findings = judge(name, m, sequences.get(name), common)
            if findings:
                mine["findings"][name] = findings
            if "sign" in m:
                signed.append(((pack, name), m["frames_seen"], m.pop("sign")))
        for name in sorted((set(sequences) | set(sources.get(pack, {}))) - set(measures)):
            mine["findings"].setdefault(name, []).append(found("missing", "listed or measured, but not in the .glb", ALWAYS))
        for names in twins(sources.get(pack, {}).items()):
            for name in names:
                said = "one source under the names " + ", ".join(names)
                mine["findings"].setdefault(name, []).append(found("same_source", said, 2.0))
    for names in alike(signed):
        for pack, name in names:
            others = ", ".join(f"{p}/{n}" for p, n in names if (p, n) != (pack, name))
            report[pack]["findings"].setdefault(name, []).append(found("duplicate", f"moves exactly as {others}", 2.0))
    return report


def worth(findings):
    return sum(f["worth"] for f in findings)


def shared(pack):
    """The defects so much of a pack has that they are one fault in its source
    or its bake: {defect: [clips]}, of ten clips or more and three in ten."""
    clips = {}
    for name, findings in pack["findings"].items():
        for f in findings:
            clips.setdefault(f["defect"], []).append(name)
    return {d: sorted(names) for d, names in clips.items() if len(names) >= 10 and len(names) >= 0.3 * pack["clips"]}


def markdown(report, top=30):
    clips = sum(p["clips"] for p in report.values())
    flagged = sum(len(p["findings"]) for p in report.values())
    counts = {}
    for pack in report.values():
        for findings in pack["findings"].values():
            for f in findings:
                counts[f["defect"]] = counts.get(f["defect"], 0) + 1
    lines = [
        "# rentearth: animation pack audit",
        "",
        f"{clips} clips in {sum(1 for p in report.values() if p['clips'])} packs; {flagged} flagged. "
        "Made by `apps/rentearth/bake/pack_audit.py`: computed from the baked files, not looked at.",
        "",
        "| Defect | Clips |",
        "|---|---|",
    ]
    lines += [f"| {defect} | {n} |" for defect, n in sorted(counts.items(), key=lambda c: -c[1])]
    whole = {pack: shared(p) for pack, p in report.items()}
    alone = lambda pack, findings: [f for f in findings if f["defect"] not in whole[pack]]
    worst = sorted(
        ((worth(alone(pack, f)), pack, name, alone(pack, f)) for pack, p in report.items() for name, f in p["findings"].items()),
        key=lambda r: (-r[0], r[1], r[2]),
    )
    worst = [row for row in worst if row[3]]
    if any(whole.values()):
        lines += ["", "## Whole packs", "", "One fault in the source or the bake, by the look of it, not one a clip.", "",
                  "| Pack | Defect | Clips | Measured | Limit | As in |", "|---|---|---|---|---|---|"]
    for pack, defects in whole.items():
        for defect, names in defects.items():
            of = [f for name in names for f in report[pack]["findings"][name] if f["defect"] == defect]
            sizes = sorted(abs(f["measured"]) for f in of if f["measured"] is not None)
            spread = f"{sizes[0]} to {sizes[-1]}" if sizes else ""
            lines.append(f"| {pack} | {defect} | {len(names)} of {report[pack]['clips']} | {spread} | {of[0]['limit']} | {names[0]}: {of[0]['said']} |")
    lines += ["", f"## Worst {min(top, len(worst))} clips", "", "| Clip | Defects |", "|---|---|"]
    lines += [f"| {pack}/{name} | {'; '.join(f['said'] for f in findings)} |" for _, pack, name, findings in worst[:top]]
    lines += ["", "## Packs", "", "| Pack | Clips | Flagged |", "|---|---|---|"]
    order = sorted(report, key=lambda pack: -sum(worth(f) for f in report[pack]["findings"].values()))
    lines += [f"| {pack} | {report[pack]['clips']} | {len(report[pack]['findings'])} |" for pack in order]
    show = lambda v: "" if v is None else str(v)
    for pack in order:
        mine = report[pack]
        if not mine["findings"] and not mine["notes"]:
            continue
        lines += ["", f"### {pack}", ""] + [f"- {note}" for note in mine["notes"]]
        if mine["findings"]:
            lines += ["", "| Clip | Defect | Measured | Limit | What |", "|---|---|---|---|---|"]
        for name, findings in sorted(mine["findings"].items(), key=lambda item: -worth(item[1])):
            for f in sorted(findings, key=lambda f: -f["worth"]):
                lines.append(f"| {name} | {f['defect']} | {show(f['measured'])} | {show(f['limit'])} | {f['said']} |")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("packs", nargs="?", default=PACKS, help="a folder of <pack>.glb and <pack>.json")
    parser.add_argument("--lists", default=os.path.join(HERE, "anim_packs"), help="the packs' name=source lists")
    parser.add_argument("--out", help="write the Markdown report here, not to stdout")
    parser.add_argument("--json", help="write every finding and measure here")
    parser.add_argument("--strict", action="store_true", help="exit 1 if any clip is flagged")
    args = parser.parse_args()
    report = audit(args.packs, args.lists if os.path.isdir(args.lists) else None)
    if args.json:
        with open(args.json, "w") as f:
            json.dump({"limits": LIMITS, "packs": report}, f, indent=1)
    text = markdown(report)
    if args.out:
        with open(args.out, "w") as f:
            f.write(text)
    else:
        sys.stdout.write(text)
    flagged = sum(len(p["findings"]) for p in report.values())
    print(f"pack_audit: {sum(p['clips'] for p in report.values())} clips, {flagged} flagged", file=sys.stderr)
    sys.exit(1 if args.strict and flagged else 0)


if __name__ == "__main__":
    main()
