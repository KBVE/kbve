"""That the pack audit reads a clip's name and motion as it should, on a
skeleton made here: no baked pack is needed."""
import json
import math
import os
import struct
import sys
import tempfile
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import numpy

import gait
import pack_audit as audit

FPS = 30.0
# Each tracked bone's parent and where it rests from it, in metres, y up.
BONES = {
    "pelvis": (None, (0, 1.0, 0)),
    "spine_01": ("pelvis", (0, 0.1, 0)),
    "spine_02": ("spine_01", (0, 0.1, 0)),
    "spine_03": ("spine_02", (0, 0.1, 0)),
    "spine_04": ("spine_03", (0, 0.1, 0)),
    "spine_05": ("spine_04", (0, 0.1, 0)),
    "neck_01": ("spine_05", (0, 0.05, 0)),
    "neck_02": ("neck_01", (0, 0.05, 0)),
    "head": ("neck_02", (0, 0.05, 0)),
}
for side, x in (("l", 1), ("r", -1)):
    BONES |= {
        f"clavicle_{side}": ("spine_05", (0.05 * x, 0, 0)),
        f"upperarm_{side}": (f"clavicle_{side}", (0.15 * x, 0, 0)),
        f"lowerarm_{side}": (f"upperarm_{side}", (0.2 * x, -0.2, 0)),
        f"hand_{side}": (f"lowerarm_{side}", (0.2 * x, -0.2, 0)),
        f"thigh_{side}": ("pelvis", (0.1 * x, 0, 0)),
        f"calf_{side}": (f"thigh_{side}", (0, -0.45, 0)),
        f"foot_{side}": (f"calf_{side}", (0, -0.45, 0)),
        f"ball_{side}": (f"foot_{side}", (0, -0.08, 0.12)),
    }


# Arms lowered from the rest pose's and every other bone turned a little, as any real clip has them.
LOWERED = {"upperarm_l": (0.0, 0.0, -0.3420201, 0.9396926), "upperarm_r": (0.0, 0.0, 0.3420201, 0.9396926)}
TURNED = (0.0, 0.0174524, 0.0, 0.9998477)


def glb_bytes(clips):
    """A .glb of the skeleton and `clips`: {name: {bone: (path, rows)}}, a row a frame.
    A bone given no rotation holds the standing pose."""
    names = list(BONES)
    nodes = [{"name": name, "translation": list(BONES[name][1])} for name in names]
    for n, name in enumerate(names):
        parent = BONES[name][0]
        if parent:
            nodes[names.index(parent)].setdefault("children", []).append(n)
    blob, views, accessors = bytearray(), [], []

    def stored(rows, kind):
        data = numpy.asarray(rows, dtype="<f4")
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": data.nbytes})
        accessors.append({"bufferView": len(views) - 1, "componentType": 5126, "count": len(data), "type": kind})
        blob.extend(data.tobytes())
        return len(accessors) - 1

    animations = []
    for clip, tracks in clips.items():
        samplers, channels = [], []
        frames = max(len(rows) for _, rows in tracks.values())
        held = [(bone, "rotation", [LOWERED.get(bone, TURNED)] * frames) for bone in names if tracks.get(bone, ("",))[0] != "rotation"]
        for bone, path, rows in [(bone, *track) for bone, track in tracks.items()] + held:
            times = stored([(f + 1) / FPS for f in range(len(rows))], "SCALAR")
            samplers.append({"input": times, "output": stored(rows, "VEC4" if path == "rotation" else "VEC3")})
            channels.append({"sampler": len(samplers) - 1, "target": {"node": names.index(bone), "path": path}})
        animations.append({"name": clip, "samplers": samplers, "channels": channels})
    head = json.dumps({"asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": nodes, "animations": animations,
                       "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": len(blob)}]}).encode()
    head += b" " * (-len(head) % 4)
    blob.extend(b"\0" * (-len(blob) % 4))
    whole = struct.pack("<II", len(head), 0x4E4F534A) + head + struct.pack("<II", len(blob), 0x004E4942) + bytes(blob)
    return struct.pack("<III", 0x46546C67, 2, 12 + len(whole)) + whole


def glb(clips):
    with tempfile.NamedTemporaryFile(suffix=".glb", delete=False) as f:
        f.write(glb_bytes(clips))
    try:
        return audit.Glb(f.name)
    finally:
        os.unlink(f.name)


def pelvis(places):
    return {"pelvis": ("translation", places)}


def defects(name, tracks, sequence=None):
    measured = audit.measure(glb({name: tracks}), name, sequence)
    return {f["defect"] for f in audit.judge(name, measured, sequence or {"speed": 0.0})}


class Naming(unittest.TestCase):
    def test_a_gait_alone_is_a_cycle_and_its_starts_and_turns_are_not(self):
        for name in ("walk", "relaxed_jog", "lyra_pistol_walk_l", "jog_b_aurora", "rifle_crouch_walk_fr"):
            self.assertTrue(audit.kind(name)["gait"], name)
        for name in ("walk_start", "jog_stop_aurora", "turn_090_l", "walk_arc_small_l", "idle_break_1", "shamble_idle"):
            self.assertFalse(audit.kind(name)["gait"], name)

    def test_the_way_a_gait_goes_is_read_off_its_name(self):
        ways = {"walk": None, "rifle_walk_l": 90, "jog_r_kwang": -90, "jog_b_aurora": 180, "rifle_jog_fl": 45,
                "lyra_f_pistol_jog_l": 90, "lyra_f_unarmed_walk_f": 0}
        for name, way in ways.items():
            self.assertEqual(audit.kind(name)["way"], way, name)

    def test_only_a_plain_standing_cycle_is_held_to_standing_height(self):
        self.assertTrue(audit.kind("idle_relaxed_belica")["upright"])
        for name in ("crouch_walk", "slide_footout_loop", "lyra_pistol_jump_fall_loop", "crawl"):
            self.assertFalse(audit.kind(name)["upright"], name)


class Measuring(unittest.TestCase):
    def test_a_figure_standing_still_has_nothing_wrong(self):
        self.assertEqual(defects("idle", pelvis([(0, 1.0, 0)] * 30)), set())

    def test_one_frame_out_of_place_is_a_pop(self):
        places = [(0, 1.0, 0)] * 30
        places[12] = (0.5, 1.0, 0)
        self.assertEqual(defects("wave", pelvis(places)), {"pop"})

    def test_a_last_frame_that_leaps_is_a_pop(self):
        places = [(0.01 * f, 1.0, 0) for f in range(30)] + [(0, 1.0, 0)]
        self.assertIn("pop", defects("wave", pelvis(places)))

    def test_a_loop_that_ends_away_from_its_start_does_not_loop(self):
        drifting = pelvis([(0, 1.0 - 0.004 * f, 0) for f in range(30)])
        self.assertIn("loop", defects("stun_loop", drifting))
        self.assertNotIn("loop", defects("stun_start", drifting))

    def test_a_death_left_standing_and_unmeasured_is_called_out_as_the_museum_does(self):
        self.assertEqual(defects("rifle_death", pelvis([(0, 1.0, 0)] * 30)), {"ends_standing", "death_unmeasured"})

    def test_a_body_held_off_its_place_is_off_place_and_one_that_goes_there_strays(self):
        self.assertEqual(defects("bench_talk", pelvis([(0, 1.0, 1.5)] * 30)), {"off_place"})
        self.assertEqual(defects("shove", pelvis([(0, 1.0, 0.03 * f) for f in range(30)])), {"strays"})

    def test_one_of_a_pair_keeps_its_place_from_the_origin_they_share(self):
        apart = pelvis([(0, 1.0, 1.5)] * 30)
        self.assertEqual(defects("takedown_stand_f_v", apart, {"speed": 0.0, "placed": [0.0, -1.5]}), set())
        self.assertEqual(defects("takedown_stand_f_v", apart), {"off_place"})

    def test_a_length_the_file_does_not_hold_outruns_it(self):
        still = pelvis([(0, 1.0, 0)] * 30)
        self.assertEqual(defects("wave", still, {"speed": 0.0, "start": 1 / FPS, "length": 29 / FPS}), set())
        self.assertEqual(defects("wave", still, {"speed": 0.0, "start": 1 / 25, "length": 29 / 25}), {"outruns"})

    def test_a_death_thrown_into_the_air_or_cut_off_falling_is_found(self):
        lain = {"speed": 0.0, "drift": [[0.0, 0.0]] * 16}
        falls = [(0, max(1.0 - 0.05 * f, 0.1), 0) for f in range(30)]
        self.assertEqual(defects("death_b", pelvis(falls), lain), set())
        thrown = [(0, 1.0 + 0.1 * min(f, 8), 0) for f in range(10)] + [(0, max(1.8 - 0.1 * f, 0.1), 0) for f in range(30)]
        self.assertEqual(defects("death_b", pelvis(thrown), lain), {"thrown"})
        self.assertEqual(defects("death_b", pelvis([(0, 1.0 - 0.09 * f, 0) for f in range(10)]), lain), {"cut_off"})

    def test_a_body_that_never_comes_near_the_ground_hangs(self):
        self.assertEqual(defects("knock_b", pelvis([(0, 1.6, 0)] * 30)), {"hangs"})
        self.assertEqual(defects("jump_fall_loop", pelvis([(0, 1.6, 0)] * 30)), set())

    def test_values_that_are_not_numbers_are_found(self):
        places = [(0, 1.0, 0)] * 30
        places[3] = (float("nan"), 1.0, 0)
        self.assertIn("not_numbers", defects("idle", pelvis(places)))

    def test_a_clip_the_bake_cut_to_nothing_is_short(self):
        self.assertEqual(defects("jump_fall_land", pelvis([(0, 1.0, 0)] * 12), {"start": 0.3, "length": 0.05}), {"short"})

    def test_the_rest_pose_at_either_end_is_found(self):
        rest = (0.0, 0.0, 0.0, 1.0)
        first = {bone: ("rotation", [rest] + [down] * 29) for bone, down in LOWERED.items()}
        last = {bone: ("rotation", [down] * 29 + [rest]) for bone, down in LOWERED.items()}
        self.assertIn("rest_pose", defects("wave", first))
        self.assertIn("rest_pose", defects("wave", last))


class Stepping(unittest.TestCase):
    """A gait walked on the spot: each foot swings ahead lifted and is drawn back planted."""

    def walked(self, speed, way=(0.0, 1.0), frames=40):
        half = frames // 2
        reach = speed * half / FPS
        feet = {"l": [], "r": []}
        for f in range(frames):
            for side, phase in (("l", f), ("r", (f + half) % frames)):
                back = (phase / half - 0.5) if phase < half else (0.5 - (phase - half) / half)
                lift = 0.0 if phase < half else 0.1
                feet[side].append((-way[0] * back * reach, lift, -way[1] * back * reach))
        tracks = {}
        for side, x in (("l", 0.1), ("r", -0.1)):
            tracks[f"foot_{side}"] = ("translation", [(dx, dy - 0.45, dz) for dx, dy, dz in feet[side]])
        return tracks

    def test_feet_that_keep_the_bakes_speed_have_nothing_wrong(self):
        self.assertEqual(defects("walk", self.walked(2.0), {"speed": 2.0, "length": 40 / FPS, "start": 1 / FPS}), set())

    def test_feet_slower_than_the_body_is_moved_slide(self):
        self.assertIn("slides", defects("walk", self.walked(1.0), {"speed": 2.0}))

    def test_a_gait_the_bake_gave_no_speed_is_found(self):
        self.assertIn("no_speed", defects("shamble", self.walked(1.0), {"speed": 0.0}))

    def test_a_gait_named_left_that_goes_right_goes_the_wrong_way(self):
        self.assertIn("wrong_way", defects("walk_l", self.walked(2.0, (-1.0, 0.0)), {"speed": 2.0}))
        self.assertNotIn("wrong_way", defects("walk_l", self.walked(2.0, (1.0, 0.0)), {"speed": 2.0}))

    def test_a_gait_whose_feet_never_move_has_no_stride(self):
        self.assertIn("no_stride", defects("jog", pelvis([(0, 1.0, 0)] * 30), {"speed": 3.0}))

    def test_a_knock_that_runs_on_the_spot_is_found(self):
        left, right, _ = self.feet(3.0)
        running = {f"foot_{side}": ("translation", [(0, up - 0.45, ahead) for _, ahead, up in places]) for side, places in (("l", left), ("r", right))}
        self.assertIn("knock_runs", defects("knock_b", running))
        self.assertNotIn("knock_runs", defects("knock_b", pelvis([(0, 1.0, 0)] * 30)))

    def feet(self, speed, slope=0.0, frames=41, lift=0.1):
        """Each ball's (x, y, height) a frame, walking ahead on a slope, and the frames' times."""
        half = (frames - 1) // 2
        reach = speed * half / FPS
        places = {"l": [], "r": []}
        for f in range(frames):
            for side, phase in (("l", f % (2 * half)), ("r", (f + half) % (2 * half))):
                back = (phase / half - 0.5) if phase < half else (0.5 - (phase - half) / half)
                up = 0.0 if phase < half else lift
                places[side].append((0.1 if side == "l" else -0.1, -back * reach, up - slope * back * reach))
        return places["l"], places["r"], [(f + 1) / FPS for f in range(frames)]

    def test_the_speed_of_a_gait_on_the_spot_is_what_its_planted_feet_cover(self):
        for speed in (0.9, 2.0, 5.0):
            walked = gait.feet(*self.feet(speed))
            self.assertTrue(walked["gait"], speed)
            self.assertAlmostEqual(walked["speed"], speed, delta=0.05 * speed)
            self.assertAlmostEqual(walked["way"][1], 1.0, places=3)

    def test_a_gait_up_a_slope_is_still_one(self):
        walked = gait.feet(*self.feet(3.0, slope=0.3))
        self.assertTrue(walked["gait"])
        self.assertAlmostEqual(walked["speed"], 3.0, delta=0.15)

    def test_feet_that_shuffle_or_kick_in_the_air_are_no_gait(self):
        self.assertFalse(gait.feet(*self.feet(0.2))["gait"])
        left, right, at = self.feet(2.0)
        self.assertFalse(gait.feet(left, [(x, 0.0, 0.0) for x, _, _ in right], at)["gait"])
        kicking = [(x, y, up + 0.6 * abs(y)) for x, y, up in left], [(x, y, up + 0.6 * abs(y)) for x, y, up in right]
        self.assertFalse(gait.feet(*kicking, at)["gait"])


    AHEAD = [(1.0, 0.0)]

    def test_a_gait_on_the_spot_has_its_feets_speed(self):
        left, right, at = self.feet(2.0)
        self.assertAlmostEqual(gait.on_the_spot(left, right, self.AHEAD * len(at), at), 2.0, delta=0.1)

    def test_a_turn_on_the_spot_has_no_speed(self):
        left, right, at = self.feet(2.0)
        hips = [(math.cos(a), math.sin(a)) for a in numpy.radians(numpy.linspace(0, 90, len(at)))]
        self.assertTrue(gait.feet(left, right, at)["gait"])
        self.assertIsNone(gait.on_the_spot(left, right, hips, at))

    def test_a_step_taken_from_a_stand_and_back_to_one_has_no_speed(self):
        left, right, at = self.feet(2.0)
        still = lambda places: [places[0]] * 10 + places + [places[-1]] * 10
        at = [f / FPS for f in range(len(at) + 20)]
        self.assertTrue(gait.feet(still(left), still(right), at)["gait"])
        self.assertIsNone(gait.on_the_spot(still(left), still(right), self.AHEAD * len(at), at))

    def test_side_steps_out_and_back_have_no_speed(self):
        left, right, at = self.feet(2.0)
        sideways = lambda places: [(y, x, up) for x, y, up in places]
        left, right = sideways(left), sideways(right)
        out = len(at) * 4 // 5
        left, right = (places + places[:-1][::-1][:out] for places in (left, right))
        at = [f / FPS for f in range(len(left))]
        self.assertTrue(gait.feet(left, right, at)["gait"])
        self.assertIsNone(gait.on_the_spot(left, right, self.AHEAD * len(at), at))


class Landing(unittest.TestCase):
    def test_a_landing_that_comes_down_late_starts_where_it_comes_down(self):
        self.assertEqual(gait.came_down([3.0 - 0.1 * f for f in range(30)] + [0.0] * 4), 30)

    def test_a_landing_that_comes_down_only_as_it_ends_is_played_whole(self):
        for after in (1, 2):
            self.assertEqual(gait.came_down([3.0 - 0.1 * f for f in range(30)] + [0.0] * after), 0)

    def test_a_landing_that_never_leaves_the_ground_is_played_whole(self):
        self.assertEqual(gait.came_down([0.0] * 28), 0)


class Unfinished(unittest.TestCase):
    def audited(self, files):
        with tempfile.TemporaryDirectory() as packs:
            for name, data in {"whole.glb": self.PACK, "whole.json": b'{"sequences": {"idle": {"speed": 0.0}}}', **files}.items():
                with open(os.path.join(packs, name), "wb") as f:
                    f.write(data)
            return audit.audit(packs)

    PACK = glb_bytes({"idle": pelvis([(0, 1.0, 0)] * 30)})

    def test_a_pack_half_written_is_noted_and_the_rest_audited(self):
        for files in ({"cut.glb": self.PACK[:-400]}, {"cut.glb": self.PACK[:10]}, {"cut.glb": self.PACK, "cut.json": b'{"sequences": {"id'}):
            report = self.audited(files)
            self.assertIn("not read", report["cut"]["notes"][0])
            self.assertEqual((report["cut"]["clips"], report["cut"]["findings"], report["whole"]["clips"]), (0, {}, 1))

    def test_a_fault_in_a_whole_pack_is_not_hidden(self):
        with unittest.mock.patch.object(audit, "measure", side_effect=ValueError("a bug")), self.assertRaises(ValueError):
            self.audited({})


class Reporting(unittest.TestCase):
    def test_names_that_share_a_source_are_twins(self):
        self.assertEqual(audit.twins([("a", "x.fbx"), ("b", "y.fbx"), ("c", "x.fbx")]), [["a", "c"]])

    def test_clips_that_move_alike_to_the_millimetre_are_duplicates(self):
        sway = [(0.01 * (f % 7), 1.0, 0) for f in range(30)]
        clips = {"a": pelvis(sway), "b": pelvis([(x + 0.0004, y, z) for x, y, z in sway]), "c": pelvis([(x + 0.05, y, z) for x, y, z in sway])}
        made = glb(clips)
        signed = [(name, 30, audit.measure(made, name)["sign"]) for name in clips]
        self.assertEqual(audit.alike(signed), [["a", "b"]])

    def test_the_report_puts_the_worst_pack_and_clip_first(self):
        mild = [audit.found("loop", "does not loop", 1.5, 0.06, 0.05)]
        grave = [audit.found("short", "hardly any length", 50.0, 0.1, 0.05)]
        text = audit.markdown({
            "calm": {"clips": 3, "findings": {"sway": mild}, "notes": []},
            "rough": {"clips": 2, "findings": {"land": grave}, "notes": []},
        })
        self.assertLess(text.index("rough/land"), text.index("calm/sway"))
        self.assertLess(text.index("### rough"), text.index("### calm"))
        self.assertIn("5 clips in 2 packs; 2 flagged", text)


if __name__ == "__main__":
    unittest.main()
