# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow"]
# ///
"""Cut the adventurer's eight-way body from its Aseprite file into the sheet
`docs/npcdb/adventurer` describes.

    uv run --script apps/rareicon/game/tools/pack_adventurer.py [<characters.aseprite>]

Reads `sheets/adventurer/characters.aseprite` (LFS: `git lfs pull -I
'apps/rareicon/game/sheets/adventurer/**' -X ''`) unless given another. Needs
`aseprite` on PATH. Writes `assets/adventurer/body.png`: a row a facing,
clockwise from south, for idle, then walk, then run, then pickup. Prints the
ground row the npcdb row must carry, and refuses art that has grown past the
cell.
"""

import json
import os
import subprocess
import sys
import tempfile

from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "..", ".."))
SOURCE = os.path.join(ROOT, "apps", "rareicon", "game", "sheets", "adventurer", "characters.aseprite")
OUT = os.path.join(ROOT, "apps", "rareicon", "game", "assets", "adventurer", "body.png")

CELL = 64
ACROSS = 8
FACINGS = ["S", "SW", "W", "NW", "N", "NE", "E", "SE"]
CLIPS = [("idle", None), ("walk", "Walking"), ("run", "Sprint"), ("pickup", "Pickup/Placed")]


def export(source, into):
    strip = os.path.join(into, "strip.png")
    data = os.path.join(into, "strip.json")
    subprocess.run(
        [
            "aseprite", "-b", source,
            "--sheet", strip, "--sheet-type", "horizontal",
            "--data", data, "--format", "json-array", "--list-tags",
        ],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    with open(data) as f:
        meta = json.load(f)
    return Image.open(strip).convert("RGBA"), meta


def main():
    if len(sys.argv) > 2:
        sys.exit(__doc__)
    source = sys.argv[1] if len(sys.argv) == 2 else SOURCE
    with tempfile.TemporaryDirectory() as into:
        strip, meta = export(source, into)

    size = meta["frames"][0]["sourceSize"]
    source = (size["w"], size["h"])
    frames = [strip.crop((n * source[0], 0, (n + 1) * source[0], source[1])) for n in range(len(meta["frames"]))]
    tags = {tag["name"]: (tag["from"], tag["to"]) for tag in meta["meta"]["frameTags"]}

    rotation = tags["Rotational View"]
    rows = []
    for clip, prefix in CLIPS:
        clip_rows = []
        for n, facing in enumerate(FACINGS):
            if prefix is None:
                clip_rows.append([rotation[0] + n])
            else:
                start, end = tags[f"{prefix} {facing}"]
                drawn = [f for f in range(start, end + 1) if frames[f].getbbox()]
                clip_rows.append(drawn)
        # A clip runs one length on every facing, and the art's pickup does not
        # (south and south-west crouch in four, the rest in six), so a short
        # facing holds its last frame rather than flashing an empty cell.
        longest = max(len(cells) for cells in clip_rows)
        rows.extend(cells + [cells[-1]] * (longest - len(cells)) for cells in clip_rows)

    left = (source[0] - CELL) // 2
    top = (source[1] - CELL) // 2
    window = (left, top, left + CELL, top + CELL)
    for n, frame in enumerate(frames):
        box = frame.getbbox()
        if box and not (box[0] >= window[0] and box[1] >= window[1] and box[2] <= window[2] and box[3] <= window[3]):
            sys.exit(f"frame {n} draws at {box}, past the {CELL}px cell {window}")

    sheet = Image.new("RGBA", (CELL * ACROSS, CELL * len(rows)))
    for row, cells in enumerate(rows):
        if len(cells) > ACROSS:
            sys.exit(f"row {row} runs {len(cells)} frames, past {ACROSS}")
        for column, frame in enumerate(cells):
            sheet.paste(frames[frame].crop(window), (column * CELL, row * CELL))

    feet = frames[rotation[0]].getbbox()[3] - top
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    sheet.save(OUT)
    print(f"{OUT}: {sheet.width}x{sheet.height}, {len(rows)} rows; ground_row {feet}")


main()
