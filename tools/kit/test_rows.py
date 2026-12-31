# /// script
# requires-python = ">=3.11"
# dependencies = ["pyyaml"]
# ///
"""The kit's reading of a row's stairs, and every docs/mapdb row read whole."""

import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from kit import rows  # noqa: E402

SPELLED = {"from": 0, "x": 5, "y": 2, "climbs": "north", "wide": 2}


class Stair(unittest.TestCase):
    def test_spelled(self):
        self.assertEqual(rows.stair("row", SPELLED), {"from": 0, "foot": [5, 2], "climbs": "North", "wide": 2})
        self.assertEqual(rows.stair("row", {**SPELLED, "kind": "straight"})["wide"], 2)

    def test_refused(self):
        unwide = {k: v for k, v in SPELLED.items() if k != "wide"}
        for s in (unwide, {"from": 0, "along": "north", "wide": 2}, {**SPELLED, "kind": "grand"}):
            with self.assertRaises(ValueError):
                rows.stair("row", s)

    def test_every_row(self):
        self.assertTrue(any(p["stairs"] for p in rows.plans().values()))


if __name__ == "__main__":
    unittest.main()
