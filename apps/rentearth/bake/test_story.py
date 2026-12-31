"""That RentEarth's presets, looks and acting are what kbve.story needs of
them: the tools themselves are kbve.story's, tested there."""
import os
import unittest

from kbve.story import acting, drawing, project

HERE = os.path.dirname(os.path.abspath(__file__))
project.use(os.path.join(HERE, "story.toml"))


class Performing(unittest.TestCase):
    def test_a_picture_is_drawn_once_whoever_asks_for_it(self):
        presets, played = drawing.presets("rentearth-lucky"), drawing.acted()
        beats = [{"face": "determined", "say": "bed", "hold": 1.0}]
        frames = acting.timeline(beats, played, presets)
        bodies = {str(sorted(body.items())) for _, body in frames}
        self.assertEqual(len(bodies), 1)

    def test_every_emotion_acted_is_one_there_is(self):
        presets = drawing.presets("rentearth-lucky")
        for name, how in drawing.acted().items():
            self.assertIn(name, presets)
            self.assertIn(how["pace"], acting.PACES)
            for who in how.get("acted", ()):
                self.assertIn(who, drawing.looks())

    def test_every_face_a_look_changes_is_a_preset(self):
        for who, look in drawing.looks().items():
            for name in look.get("faces", {}):
                self.assertIn(name, drawing.presets(who))


if __name__ == "__main__":
    unittest.main()
