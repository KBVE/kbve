"""Tests for the turntable: pixel setup, its launcher, and the pack pass.

turntable.py itself imports bpy and is not tested here.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from kbve.blender import cli, pixel, turntable_pack


# ── pixel ────────────────────────────────────────────────────────────

def _scene():
    return SimpleNamespace(
        render=SimpleNamespace(image_settings=SimpleNamespace()),
        eevee=SimpleNamespace(),
        view_settings=SimpleNamespace(),
    )


def test_pixel_setup_takes_one_unfiltered_sample():
    scene = _scene()
    pixel.setup(scene, 320)
    assert scene.eevee.taa_render_samples == 1
    assert scene.eevee.use_taa_reprojection is False
    assert scene.render.filter_size == 0.0
    assert scene.render.use_freestyle is False
    assert (scene.render.resolution_x, scene.render.resolution_y) == (320, 320)
    assert scene.render.resolution_percentage == 100
    assert scene.render.image_settings.color_mode == "RGBA"
    assert scene.view_settings.view_transform == "Standard"


def test_nearest_textures_scales_images_but_not_the_render():
    scaled = []

    def image(name, width):
        return SimpleNamespace(
            name=name, size=(width, width), scale=lambda w, h: scaled.append((name, w, h)))

    tex = SimpleNamespace(type="TEX_IMAGE", interpolation="Linear")
    other = SimpleNamespace(type="BSDF_PRINCIPLED")
    data = SimpleNamespace(
        images=[image("hull", 1024), image("Render Result", 640), image("empty", 0)],
        materials=[
            SimpleNamespace(node_tree=SimpleNamespace(nodes=[tex, other])),
            SimpleNamespace(node_tree=None),
        ],
    )
    pixel.nearest_textures(data, 80)
    assert scaled == [("hull", 80, 80)]
    assert tex.interpolation == "Closest"


# ── launcher ─────────────────────────────────────────────────────────

def test_run_in_blender_opens_the_blend_without_autoexec(monkeypatch):
    seen = {}
    monkeypatch.setattr(
        cli.subprocess, "run",
        lambda cmd: seen.update(cmd=cmd) or subprocess.CompletedProcess(cmd, 0))
    cli.run_in_blender(Path("/mod/turntable.py"), ["--out", "o"], "/bin/blender", "ship.blend")
    assert seen["cmd"] == [
        "/bin/blender", "-b", "--disable-autoexec", "ship.blend",
        "--python-exit-code", "1", "-P", "/mod/turntable.py", "--", "--out", "o",
    ]


def _capture(monkeypatch, argv):
    seen = {}
    monkeypatch.setattr(sys, "argv", ["kbve-blender-turntable", *argv])
    monkeypatch.setattr(cli, "find_blender", lambda explicit: explicit or "/bin/blender")
    monkeypatch.setattr(
        cli, "run_in_blender",
        lambda module, passthrough, blender, blend=None: seen.update(
            module=module, passthrough=passthrough, blender=blender, blend=blend) or 0)
    with pytest.raises(SystemExit) as excinfo:
        cli.turntable_main()
    assert excinfo.value.code == 0
    return seen


def test_turntable_main_keeps_blend_and_forwards_the_rest(monkeypatch):
    seen = _capture(monkeypatch, [
        "--blend", "ship.blend", "--blender", "/opt/b", "--",
        "--out", "f", "--hull", "Cube", "--mirror"])
    assert seen["module"].name == "turntable.py"
    assert seen["blend"] == "ship.blend"
    assert seen["blender"] == "/opt/b"
    assert seen["passthrough"] == ["--out", "f", "--hull", "Cube", "--mirror"]


def test_turntable_main_needs_a_blend(monkeypatch):
    monkeypatch.setattr(sys, "argv", ["kbve-blender-turntable", "--out", "f"])
    with pytest.raises(SystemExit) as excinfo:
        cli.turntable_main()
    assert excinfo.value.code == 2


# ── turntable_pack ───────────────────────────────────────────────────

CELL = 8
POSES = ["up", "down"]


def _frames(tmp_path, facings=3):
    from PIL import Image

    root = tmp_path / "frames"
    for layer in ["hull", *POSES]:
        (root / layer).mkdir(parents=True)
        for i in range(facings):
            im = Image.new("RGBA", (CELL, CELL), (0, 0, 0, 0))
            if layer == "hull":
                im.paste((200, 40, 40, 255), (2, 2, 6, 6))
            else:
                # The pose moves the wing, so its window must grow to hold both.
                y = 1 if layer == "up" else 5
                im.paste((40, 40, 200, 255), (6, y, 8, y + 2))
            im.save(root / layer / f"{i:02d}.png")
    return root


def test_pack_writes_sheet_atlas_and_layout(tmp_path):
    from PIL import Image

    out = tmp_path / "out"
    hull, wings = turntable_pack.pack(
        _frames(tmp_path), out, "airship", atlas="wings.png", columns=2, poses=POSES)

    assert hull == (CELL * 2, CELL * 2)
    with Image.open(out / "airship.png") as im:
        assert im.size == hull
    with Image.open(out / "wings.png") as im:
        assert im.size == wings

    layout = json.loads((out / "airship.wings").read_text())
    assert layout["cell"] == CELL and layout["poses"] == POSES
    assert len(layout["facings"]) == 3
    x, y, w, h = layout["facings"][0]["window"]
    # Both poses and their ink. Ink stops at the hull, so nothing left of x=6.
    assert (x, y, w, h) == (6, 0, 2, 8)
    assert len(layout["facings"][0]["at"]) == len(POSES)


def test_pack_inks_around_the_hull_but_not_across_it(tmp_path):
    from PIL import Image

    out = tmp_path / "out"
    turntable_pack.pack(_frames(tmp_path, facings=1), out, "ship", columns=1, poses=POSES)
    with Image.open(out / "ship.png") as im:
        assert im.getpixel((1, 3)) == turntable_pack.INK
        assert im.getpixel((0, 0))[3] == 0
        assert im.getpixel((3, 3))[3] == 255 and im.getpixel((3, 3)) != turntable_pack.INK
    with Image.open(out / "ship_wings.png") as im:
        assert im.size[0] > 0


def test_pack_refuses_a_pose_short_of_frames(tmp_path):
    root = _frames(tmp_path)
    (root / "down" / "02.png").unlink()
    with pytest.raises(SystemExit, match="down has 2 frames"):
        turntable_pack.pack(root, tmp_path / "out", "ship", poses=POSES)


def test_shelves_wraps_at_the_sheet_limit(monkeypatch):
    monkeypatch.setattr(turntable_pack, "SHEET_MAX", 10)
    placed, size = turntable_pack.shelves([(6, 2), (6, 3), (4, 1)])
    assert placed == {1: (0, 0), 0: (0, 3), 2: (6, 3)}
    assert size == (10, 5)


# ── pixel, pure ──────────────────────────────────────────────────────

def test_bayer_2_is_the_classic_order():
    assert pixel.bayer(2) == [[0.125, 0.625], [0.875, 0.375]]


@pytest.mark.parametrize("n", [1, 2, 4, 8])
def test_bayer_uses_every_threshold_once(n):
    values = sorted(v for row in pixel.bayer(n) for v in row)
    assert values == [(i + 0.5) / (n * n) for i in range(n * n)]


def test_bayer_neighbours_are_far_apart():
    """What makes it ordered dither: no two adjacent cells are close in rank."""
    m = pixel.bayer(4)
    gaps = [abs(m[y][x] - m[y][x + 1]) for y in range(4) for x in range(3)]
    assert min(gaps) >= 4 / 16


def test_bayer_rejects_other_sizes():
    with pytest.raises(ValueError):
        pixel.bayer(3)


def test_parse_palette_is_linear():
    (black, white, grey) = pixel.parse_palette("#000000, #ffffff,#808080")
    assert black == (0.0, 0.0, 0.0, 1.0)
    assert white == (1.0, 1.0, 1.0, 1.0)
    assert grey[0] == pytest.approx(0.2158, abs=1e-3)


@pytest.mark.parametrize("text", ["#fff,#000", "#000000", "red,blue"])
def test_parse_palette_refuses_bad_input(text):
    with pytest.raises(ValueError):
        pixel.parse_palette(text)


def test_shades_climb_from_dark():
    bands = pixel.shades((0.8, 0.4, 0.2, 1.0), 5)
    assert len(bands) == 5
    lums = [sum(b[:3]) for b in bands]
    assert lums == sorted(lums) and lums[0] < 0.2
    assert all(0.0 <= c <= 1.0 for b in bands for c in b)


def test_stops_start_at_zero_and_rise():
    s = pixel.stops(5)
    assert s[0] == 0.0 and s == sorted(s) and s[-1] < 1.0
    assert s[1] - s[0] < s[-1] - s[-2]


def test_exposure_puts_peak_light_at_one():
    assert pixel.exposure([3.0], 0.72) * (3.0 / 3.141592653589793 + 0.72) == pytest.approx(1.0)
    assert pixel.exposure([], 0.0) == 1.0


def test_rig_is_one_pure_light_per_channel():
    lights = pixel.rig((1.0, 2.0, 3.0), 2.0)
    assert [c for c, *_ in lights] == ["R", "G", "B"]
    for (_, color, at, watts), i in zip(lights, range(3)):
        assert color[i] == 1.0 and sum(color) == 1.0
        assert at[2] > 3.0
        assert ((at[0] - 1) ** 2 + (at[1] - 2) ** 2 + (at[2] - 3) ** 2) ** 0.5 == pytest.approx(5.0)
        assert watts > 0


# ── turntable_pack.clips ─────────────────────────────────────────────

def _clip(root, name, facings, frames, ground=6.0, x=2, marks=None):
    from PIL import Image

    d = root / name
    d.mkdir(parents=True)
    meta = {"ground_row": ground, "size": CELL}
    if marks:
        meta["marks"] = marks
    (d / "meta.json").write_text(json.dumps(meta))
    for i in range(facings):
        for k in range(frames):
            im = Image.new("RGBA", (CELL, CELL), (0, 0, 0, 0))
            im.paste((90 + 40 * i, 60, 30, 255), (x + k % 2, 3, x + 2 + k % 2, 6))
            im.save(d / f"{i:02d}_{k:02d}.png")


def test_clips_cut_every_clip_to_one_window(tmp_path):
    from PIL import Image

    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 3)
    _clip(frames, "idle", 4, 2, x=4)
    layout = turntable_pack.clips(frames, tmp_path / "out", ["idle", "walk"])

    # Body from x=2 to x=6 across both clips, ringed in ink: 1..7 by 2..7.
    assert (layout["frame_width"], layout["frame_height"]) == (7, 5)
    assert layout["ground_row"] == 4.0
    assert layout["facings"] == 4
    assert list(layout["clips"].items()) == [
        ("idle", {"frames": 2, "row": 0}), ("walk", {"frames": 3, "row": 0})]
    with Image.open(tmp_path / "out" / "walk.png") as im:
        assert im.size == (7 * 3, 5 * 4)
    assert json.loads((tmp_path / "out" / "sprite.json").read_text()) == layout


def test_clips_stack_into_one_sheet(tmp_path):
    from PIL import Image

    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 3)
    _clip(frames, "idle", 4, 2, x=4)
    layout = turntable_pack.clips(frames, tmp_path / "out", ["idle", "walk"], sheet="all.png")

    assert layout["clips"] == {"idle": {"frames": 2, "row": 0}, "walk": {"frames": 3, "row": 4}}
    assert (layout["sheet"], layout["columns"], layout["rows"]) == ("all.png", 3, 8)
    with Image.open(tmp_path / "out" / "all.png") as im:
        assert im.size == (7 * 3, 5 * 8)
        # Walk's first facing starts four rows down; idle's third column is empty.
        assert im.getpixel((7 * 2 + 3, 5 * 0 + 2))[3] == 0
        assert im.getpixel((1 + 1, 5 * 4 + 2))[3] == 255
    assert not (tmp_path / "out" / "walk.png").exists()


def test_clips_split_a_sheet_a_facing_and_wrap_long_runs(tmp_path):
    from PIL import Image

    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 3)
    _clip(frames, "idle", 4, 2, x=4)
    layout = turntable_pack.clips(
        frames, tmp_path / "out", ["idle", "walk"], per_facing=True, wrap=2)

    assert layout["columns"] == 2
    walk = layout["clips"]["walk"]
    assert (walk["frames"], walk["columns"]) == (3, 2)
    assert walk["files"] == {
        "south": "walk/south.png", "west": "walk/west.png",
        "north": "walk/north.png", "east": "walk/east.png"}
    with Image.open(tmp_path / "out" / "walk" / "west.png") as im:
        # Three frames two across: the third starts the second row.
        assert im.size == (7 * 2, 5 * 2)
        assert im.getpixel((1 + 1, 5 + 2))[3] == 255
        assert im.getpixel((7 + 3, 5 + 2))[3] == 0
    with Image.open(tmp_path / "out" / "idle" / "south.png") as im:
        assert im.size == (7 * 2, 5)


def test_own_windows_cut_each_clip_to_itself_and_carry_its_aims(tmp_path):
    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 2, x=1)
    marks = {f"{i:02d}_{k:02d}": [5.0 + i, 4.0] for i in range(8) for k in range(2)}
    _clip(frames, "attack", 8, 2, x=4, marks=marks)
    layout = turntable_pack.clips(
        frames, tmp_path / "out", ["walk", "attack"], per_facing=True, own_windows=True, aim_frame=1)

    walk, attack = layout["clips"]["walk"], layout["clips"]["attack"]
    # Each to its own pixels and ink: walk spans 0..5, attack 3..8, both five wide.
    assert (walk["frame_width"], attack["frame_width"]) == (5, 5)
    assert walk["foot_column"] == CELL / 2 - 0
    assert attack["foot_column"] == CELL / 2 - 3
    assert walk["ground_row"] == attack["ground_row"] == 6.0 - 2
    assert len(attack["files"]) == 8 and len(walk["files"]) == 4
    assert attack["aims"]["south-west"] == [5.0 + 1 - 3, 4.0 - 2]
    assert "aims" not in walk


def test_compass_names_turn_from_south_clockwise():
    assert turntable_pack.compass_names(4) == ["south", "west", "north", "east"]
    assert turntable_pack.compass_names(8)[1] == "south-west"
    assert turntable_pack.compass_names(16)[1] == "south-south-west"
    with pytest.raises(SystemExit):
        turntable_pack.compass_names(6)


def test_clips_refuse_clips_framed_apart(tmp_path):
    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 2)
    _clip(frames, "fly", 4, 2, ground=3.0)
    with pytest.raises(SystemExit, match="framed apart"):
        turntable_pack.clips(frames, tmp_path / "out")


def test_clips_refuse_a_missing_frame(tmp_path):
    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 3)
    (frames / "walk" / "02_01.png").unlink()
    with pytest.raises(SystemExit, match="missing frames"):
        turntable_pack.clips(frames, tmp_path / "out")


def test_clips_refuse_disagreeing_facings(tmp_path):
    frames = tmp_path / "frames"
    _clip(frames, "walk", 4, 2)
    _clip(frames, "fly", 8, 2)
    with pytest.raises(SystemExit, match="disagree on facings"):
        turntable_pack.clips(frames, tmp_path / "out")


def test_turned_frame_holds_a_reach_at_every_facing():
    # A wingtip 10 out at the centre's height spans 20 across.
    assert pixel.turned_frame([(10, 0, 0)], (0, 0, 0), 30, margin=1) == pytest.approx(20)
    # A point straight overhead only rises: cos 30 of its height either way.
    assert pixel.turned_frame([(0, 0, 10)], (0, 0, 0), 30, margin=1) == pytest.approx(
        2 * 10 * 0.8660254)
    # Out and up: it climbs further still as it swings toward the camera.
    up = 6 * 0.8660254 + 8 * 0.5
    assert pixel.turned_frame([(8, 0, 6)], (0, 0, 0), 30, margin=1) == pytest.approx(2 * max(8, up))
