# /// script
# requires-python = ">=3.11"
# dependencies = ["pyyaml==6.0.3"]
# ///
"""What may go up on the site, and what may not. Needs magick."""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import capture  # noqa: E402

# As media.rs writes one, with its alt filled in.
DECK = """---
ref: 'deck-1'
title: 'The Deck'
project: rentearth
kind: screenshot
screenshot:
  place_ref: 'cirrus-grand-deck'
  place_version: 'VERSION'
  camera:
    from:
      x: 907.25
      y: 3506.5
      z: -126
    yaw: 12.5
    pitch: -30
    fov: 30
  cast:
    - who: 'player'
      at:
        x: 1
        y: 2
        z: 3
      yaw: 90
  takes:
    - name: 'day-fair'
      slot: 'hero'
      moment:
        hour: 10.7
        weather: fair
      alt: 'Two on the deck'
    - name: 'night-rain'
      slot: 'hero'
      moment:
        hour: 23
        weather: rain
      alt: ''
---
"""


class Kept(unittest.TestCase):
    def setUp(self):
        kept = tempfile.TemporaryDirectory()
        self.addCleanup(kept.cleanup)
        capture.CAPTURES = capture.STILLS = capture.MEDIA = capture.ASSETS = kept.name
        capture.SHOTS = os.path.join(kept.name, "shots")
        os.mkdir(capture.SHOTS)
        os.makedirs(os.path.join(kept.name, "city", "mega_city"))
        for name in capture.SCENE:
            self.put(name, "{}")
        capture.save("slots.json", {"slots": [{"name": "hero", "file": "hero.jpg", "width": 16, "height": 9}]})
        self.put("deck-1.mdx", DECK.replace("VERSION", capture.city()))
        self.draw("16x9")

    def put(self, name, text):
        with open(os.path.join(capture.MEDIA, name), "w") as f:
            f.write(text)

    def draw(self, size, name="deck-1/day-fair"):
        subprocess.run(["magick", "-size", size, "xc:gray", capture.still(name)], check=True)


class Publishing(Kept):
    def publish(self):
        return capture.publish(argparse.Namespace(write=True))

    def up(self):
        return os.path.isfile(os.path.join(capture.SHOTS, "hero.jpg"))

    def approve(self, name="deck-1/day-fair"):
        capture.approve(argparse.Namespace(name=name))

    def test_nothing_goes_up_that_was_not_approved(self):
        self.assertEqual(self.publish(), 0)
        self.assertFalse(self.up())

    def test_what_was_approved_goes_up_and_is_recorded(self):
        self.approve()
        self.assertEqual(self.publish(), 0)
        self.assertTrue(self.up())
        with open(os.path.join(capture.CAPTURES, "published.json")) as f:
            self.assertEqual(json.load(f)["hero"]["take"], "deck-1/day-fair")

    def test_one_shot_again_since_does_not(self):
        self.approve()
        with open(capture.still("deck-1/day-fair"), "ab") as f:
            f.write(b"x")
        self.assertEqual(self.publish(), 1)
        self.assertFalse(self.up())

    def test_one_of_another_size_does_not(self):
        self.draw("16x10")
        self.approve()
        self.assertEqual(self.publish(), 1)
        self.assertFalse(self.up())

    def test_one_with_no_alt_does_not(self):
        self.draw("16x9", "deck-1/night-rain")
        self.approve("deck-1/night-rain")
        self.assertEqual(self.publish(), 1)
        self.assertFalse(self.up())


class Reading(Kept):
    def test_a_screenshot_or_one_take_of_it_is_chosen(self):
        self.assertEqual(len(capture.chosen([])), 2)
        self.assertEqual(len(capture.chosen(["deck-1"])), 2)
        self.assertEqual([t["hour"] for t in capture.chosen(["deck-1/night-rain"])], [23.0])
        with self.assertRaises(capture.Wrong):
            capture.chosen(["deck"])

    def test_what_is_wrong_is_refused_by_name(self):
        for was, now in [("fair\n", "rainy\n"), ("ref: 'deck-1'", "ref: 'deck'"), ("hour: 23", "time: 23")]:
            self.put("deck-1.mdx", DECK.replace(was, now))
            with self.assertRaisesRegex(capture.Wrong, "deck-1.mdx"):
                capture.takes()

    def test_a_city_changed_since_is_said(self):
        self.assertIsNone(capture.moved(capture.takes()[0]))
        self.put(capture.SCENE[0], "{ }")
        self.assertIn("changed", capture.moved(capture.takes()[0]))

    def test_a_pointer_and_the_file_it_names_are_one_city(self):
        whole = capture.city()
        oid = hashlib.sha256(b"{}").hexdigest()
        self.put(capture.SCENE[0], f"version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize 2\n")
        self.assertEqual(capture.city(), whole)

    def test_a_shot_hears_only_what_it_is_given(self):
        os.environ["RENTEARTH_CITY"] = "3"
        self.addCleanup(os.environ.pop, "RENTEARTH_CITY")
        slot = {"width": 16, "height": 9}
        env = capture.environment(capture.takes()[0], slot, "x.png", "x.save")
        self.assertNotIn("RENTEARTH_CITY", env)
        self.assertEqual(env["RENTEARTH_SAVE"], "x.save")

    def test_a_trial_is_written_into_its_saves_world(self):
        self.assertEqual(capture.world({}), {})
        self.assertEqual(
            capture.world({"hour": 23, "weather": "rain"}),
            {"hour": 23.0, "weather": "WEATHER_RAIN"},
        )


if __name__ == "__main__":
    unittest.main()
