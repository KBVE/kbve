"""Tests for kbve.story: what a drawn picture becomes in each format, what is
refused, how pictures are kept as patches of one another, and how a face is
acted. The ktx2 half needs basisu."""
import json
import os
import shutil
import tempfile
import unittest

from PIL import Image, ImageDraw

from kbve.story import acting, cast, cli, fonts, pictures, project


def drawn(mouth=10, off=0, size=(128, 128)):
    """A head on a clear ground, its mouth so open, so far to the right."""
    image = Image.new("RGBA", size, (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    pen.ellipse((24 + off, 20, 104 + off, 120), fill=(240, 190, 160, 255), outline=(0, 0, 0, 255), width=3)
    pen.ellipse((50 + off, 90 - mouth, 78 + off, 92), fill=(150, 20, 30, 255))
    return image


class Pictures(unittest.TestCase):
    def setUp(self):
        kept = tempfile.TemporaryDirectory()
        self.addCleanup(kept.cleanup)
        self.home = kept.name

    def at(self, name):
        return os.path.join(self.home, name)

    def test_a_filled_ground_is_refused_and_a_clear_one_is_not(self):
        pictures.clear(drawn(), "clear")
        ground = Image.new("RGBA", (128, 128), "#f3d9a4")
        for filled in (drawn().convert("RGB"), Image.alpha_composite(ground, drawn())):
            with self.assertRaises(pictures.Filled):
                pictures.clear(filled, "filled")
        with self.assertRaises(pictures.Filled):
            pictures.clear(Image.new("RGBA", (8, 8)), "empty")

    def test_an_edge_run_into_is_named(self):
        self.assertEqual(pictures.cut_off(drawn()), [])
        self.assertEqual(pictures.cut_off(drawn(off=40)), ["right"])

    def test_a_cut_is_whole_blocks_and_loses_nothing(self):
        for size in ((128, 128), (127, 126)):
            image = drawn(size=size)
            left, top, w, h = pictures.box(image)
            self.assertEqual([v % pictures.BLOCK for v in (left, top, w, h)], [0] * 4)
            again = Image.new("RGBA", size)
            again.paste(pictures.cut(image, (left, top, w, h)), (left, top))
            self.assertIsNone(pictures.patched(image, again))

    def test_every_format_comes_back_clear_and_nearly_as_drawn(self):
        for kind in pictures.FORMATS:
            if kind == "ktx2" and not shutil.which(pictures.BASISU):
                continue
            with self.subTest(kind):
                path = self.at(f"face.{kind}")
                pictures.write(drawn(), path)
                back = pictures.unpacked(path)
                self.assertEqual(back.getpixel((0, 0))[3], 0)
                self.assertLess(pictures.error(drawn(), back), 4)

    def test_a_mouth_is_a_small_patch(self):
        at = pictures.patched(drawn(), drawn(mouth=20))
        self.assertLess(at[2] * at[3], 128 * 128 / 4)
        self.assertEqual([v % pictures.BLOCK for v in at], [0] * 4)
        self.assertIsNone(pictures.patched(drawn(), drawn()))

    def test_a_reel_played_is_the_pictures_it_was_made_of(self):
        images = {"shut": drawn(), "open": drawn(mouth=20), "same": drawn(), "away": drawn(off=24)}
        order = ["shut", "open", "same", "away", "shut"]
        out = self.at("reel")
        pictures.reel(images, order, out, "png", 12)
        with open(os.path.join(out, "reel.json")) as f:
            reel = json.load(f)
        how = reel["pictures"]
        self.assertEqual(how["open"]["over"], "shut")
        self.assertNotIn("over", how["away"])
        self.assertEqual(how["same"], {"as": "shut"})
        self.assertFalse(os.path.exists(os.path.join(out, "same.png")))

        def shown(name):
            name = how[name].get("as", name)
            image = shown(how[name]["over"]) if "over" in how[name] else Image.new("RGBA", tuple(reel["size"]))
            # It stands in for what is there, rather than lying over it.
            image.paste(Image.open(os.path.join(out, f"{name}.png")).convert("RGBA"), tuple(how[name]["box"][:2]))
            return image

        self.assertEqual(reel["frames"], order)
        for name in order:
            self.assertLessEqual(pictures.differs(images[name], shown(name)).getextrema()[1], 2)


SMILE = {"mouthCornerPullL": 0.8, "mouthCornerPullR": 0.8, "jawOpen": 0.1}
SHAPES = {f"talk_{s}": {"jawOpen": 0.4} for s in "aeioumf"}


def test_a_line_is_mouthed_two_letters_a_picture_and_shut_between_words():
    shapes = acting.mouths("mama no")
    assert shapes[:3] == ["talk_m", "talk_m", None]
    assert shapes[3] == "talk_o"


def test_a_reaction_ends_on_the_face_and_overshoots_on_the_way():
    frames = list(acting.reaction(SMILE, {"lean": 6}))
    assert [ticks for *_, ticks in frames] == [t for *_, t in acting.REACTION]
    last_face, last_body, _ = frames[-1]
    assert last_face == {k: v for k, v in SMILE.items()}
    assert any(body.get("gain", 1) > 1 for _, body, _ in frames)
    assert abs(last_body["lean"]) < 6


def test_a_clip_is_got_to_from_where_it_starts_and_settles_standing():
    presets = {"neutral": {}, "smile": SMILE, **SHAPES}
    beats = [{"face": "smile", "say": "hi", "hold": 0.2}]
    frames = acting.timeline(beats, {"smile": {"body": {"lean": 4}}}, presets, start="neutral", settle=True)
    assert frames[0][0] != SMILE, "got to, not cut to"
    assert frames[-1][1].get("lean", 0) < 1, "standing again"


def test_a_talking_smile_keeps_its_cheeks():
    talking = acting.spoken(SMILE, "talk_a", SHAPES, 1.0)
    assert talking["mouthCornerPullL"] == SMILE["mouthCornerPullL"]


def test_a_portrait_is_drawn_in_blender_told_where_the_game_keeps_things():
    cmd = cli.portrait("export/lucky", "out", gear="gear", looks="looks.json", blender="/bin/blender")
    assert cmd[0] == "/bin/blender" and str(cli.PORTRAIT) in cmd
    assert cmd[cmd.index("--") + 1:] == ["export/lucky", "out", "--gear", "gear", "--looks", "looks.json"]
    assert cli.PORTRAIT.is_file() and cli.EXPRESSIONS.is_file()


def test_a_bust_is_drawn_in_every_way_it_can_be_seen_and_no_others(tmp_path):
    gear = tmp_path / "game" / "models" / "someone" / "gear"
    gear.mkdir(parents=True)
    for outfit, slots in (("crest", ("head",)), ("soldier", ("head", "torso", "legs"))):
        pieces = {**{s: {"file": s} for s in slots}, "weapon": {"file": "gun", "item": "gun"}}
        (gear / f"{outfit}.json").write_text(json.dumps({"pieces": pieces}))
    (tmp_path / "story.toml").write_text(
        'sprites = "sprites"\nexports = "fbx"\ngame = "game"\nlooks = "looks.json"\npresets = "p.json"\n'
        'acting = "a.json"\nsource = "src/{name}"\nprefix = "some"\n'
        '[shots.bust]\nmode = "portrait"\nsize = 512\nseen = ["head", "torso"]\nstaged = "bust"\n')
    told = project.use(tmp_path / "story.toml")
    assert told.source_of("someone").endswith("src/one")
    assert told.cast() == str(tmp_path / "game" / "story" / "cast")
    ways = dict(cast.wardrobes("someone", "bust"))
    assert sorted(ways) == sorted(f"{h}+{t}" for h in ("bare", "crest", "soldier") for t in ("bare", "soldier"))
    assert ways["crest+bare"] == {"head": "crest"}


def test_every_string_a_game_says_is_read_for_its_letters(tmp_path):
    (tmp_path / "catalog.json").write_text(json.dumps({"a": {"b": "日本"}, "names": [{"name": "हिन्दी"}]}))
    assert {"日", "本", "ह"} <= fonts.said([tmp_path / "catalog.json"])
    for name, ranges in fonts.WHOLE.items():
        assert all(lo <= hi for lo, hi in ranges), name
