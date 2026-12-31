"""RentEarth's story tools: kbve.story's, told about the game by story.toml,
and what only the game itself can do -- play a scene.

    story.py cast <character>...       draw what the game shows of them, in
                                       everything they can be seen wearing,
                                       if it has changed, and put it there
    story.py faces <character>...      a draft of every emotion on one page
    story.py sprites <character>...    draw their sprite sets
    story.py perform <performance>     act a scene out (kbve.story.perform)
    story.py sheet <graph>             play a scene and lay it out as a page
    story.py film <graph>              play a scene and film it, spoken
    story.py gallery                   every drawn set on one page

run as `moon run rentearth:story -- <the same>`, which brings kbve.story
(`packages/kbve-py`) with it. A character is added by its export
(export_fbx.sh) and a line in looks.json; a scene is a docs/dialoguedb row.
"""
import argparse
import glob
import os
import re
import shutil
import subprocess
import sys
import threading

from PIL import Image, ImageDraw, ImageFont

from kbve.story import cast, pictures, project
from kbve.story.acting import FPS

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
GAME = os.path.join(HERE, "..", "game", "assets")
PAGE = os.path.join(ROOT, "target", "rentearth-story")


def played(args, home, **more):
    """The scene played once in the game itself, pictures taken as it goes;
    gives each line said."""
    shutil.rmtree(home, ignore_errors=True)
    os.makedirs(home)
    subprocess.run(["cargo", "build", "-q", "-p", "rentearth", "--bin", "rentearth"], cwd=ROOT, check=True)
    env = dict(
        os.environ,
        RENTEARTH_SHOT=os.path.join(home, "line.png"),
        RENTEARTH_SHOT_AT=str(args.at),
        RENTEARTH_STORY=args.graph,
        RENTEARTH_STORY_EVERY=str(args.every),
        RENTEARTH_STORY_PICKS=args.picks,
        RENTEARTH_LOCALE=args.locale,
        **more,
    )
    env.pop("RENTEARTH_STORY_STEPS", None)
    target = os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target"))
    game = subprocess.Popen([os.path.join(target, "debug", "rentearth")], cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    # A launch now and then never gets past loading.
    stuck = threading.Timer(args.give_up, game.kill)
    stuck.start()
    said, ended, log = [], False, []
    for line in game.stdout:
        log.append(line)
        line = re.sub(r"\x1b\[[0-9;]*m", "", line)
        if found := re.search(r"story: line (\d+) (\S+)", line):
            said.append(found.group(2))
        if "story: ended" in line:
            ended = True
            # The last picture is of the world after the scene.
            threading.Timer(3.0, game.terminate).start()
    game.wait()
    stuck.cancel()
    with open(os.path.join(home, "game.log"), "w") as f:
        f.writelines(log)
    if not ended or not said:
        sys.exit(f"{args.does}: {args.graph} did not play to its end (said {said}); see {home}/game.log")
    return said


def home_of(args):
    return os.path.join(PAGE, args.graph + ("" if args.locale == "en" else f".{args.locale}"))


def sheet(args):
    """A scene's every line, laid out as a page."""
    home = home_of(args)
    said = played(args, home, RENTEARTH_SHOT_COUNT="80", RENTEARTH_SHOT_EVERY=str(args.every))
    shots = [os.path.join(home, f"line-{n:03}.png") for n in range(len(said))]
    missing = [s for s in shots if not os.path.isfile(s)]
    if missing:
        sys.exit(f"sheet: no picture of {missing}; see {home}/game.log")
    for extra in set(glob.glob(os.path.join(home, "line-*.png"))) - set(shots):
        os.remove(extra)
    page(shots, said, args.columns, os.path.join(home, "page.png"))
    print(f"sheet: {len(said)} lines -> {os.path.join(home, 'page.png')}")


def film(args):
    """A scene as it moves, at the rate its pictures were drawn for."""
    home = home_of(args) + ".film"
    played(args, home, RENTEARTH_SHOT_COUNT="2000", RENTEARTH_SHOT_EVERY=f"{1 / FPS:.5f}", RENTEARTH_CANVAS="1280x720", RENTEARTH_STORY_ALOUD="1")
    shots = sorted(glob.glob(os.path.join(home, "line-*.png")), key=lambda p: int(re.search(r"(\d+)\.png", p).group(1)))
    # Told to quit, the game may be half way through the last.
    del shots[-1:]
    out = os.path.join(home, "film.mp4")
    pictures.loop([Image.open(s).convert("RGBA") for s in shots], [round(1000 / FPS)] * len(shots), out, "black")
    print(f"film: {len(shots)} pictures -> {out}")


def page(shots, said, columns, out, wide=960, gutter=18, caption=34):
    first = Image.open(shots[0])
    tall = round(wide * first.height / first.width)
    rows = -(-len(shots) // columns)
    whole = Image.new("RGB", (columns * (wide + gutter) + gutter, rows * (tall + caption + gutter) + gutter), "white")
    font = ImageFont.truetype(os.path.join(GAME, "fonts", "ComicNeue-Bold.ttf"), 22)
    for n, (shot, node) in enumerate(zip(shots, said)):
        at = (gutter + n % columns * (wide + gutter), gutter + n // columns * (tall + caption + gutter))
        whole.paste(Image.open(shot).convert("RGB").resize((wide, tall), Image.LANCZOS), at)
        ImageDraw.Draw(whole).text((at[0] + 2, at[1] + tall + 4), f"{n + 1}  {node}", font=font, fill="#333")
    whole.save(out)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    does = ap.add_subparsers(dest="does", required=True)
    cast.options(does)
    for p, every in ((does.add_parser("sheet"), 1.6), (does.add_parser("film"), 3.4)):
        p.add_argument("graph")
        p.add_argument("--picks", default="", help="what to pick at each choice, from 0 (default the first)")
        p.add_argument("--locale", default="en")
        p.add_argument("--columns", type=int, default=3)
        p.add_argument("--at", type=float, default=12.0, help="seconds in that the first picture is taken")
        p.add_argument("--every", type=float, default=every, help="seconds a line is up")
        p.add_argument("--give-up", type=float, default=180.0)
        p.set_defaults(run=sheet if p.prog.endswith("sheet") else film)
    args = ap.parse_args()
    project.use(os.path.join(HERE, "story.toml"))
    args.run(args)


if __name__ == "__main__":
    main()
