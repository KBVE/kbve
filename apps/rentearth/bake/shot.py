"""Turn a shot spec into finished comic panels: a character rendered by
portrait.py, lettered by balloon.py, written out as animated WebP, PNG or
MP4, once per locale. A promo, a teaser or a page is a spec file in shots/.

    python3 shot.py <spec.json> [--locale xx ...] [--fresh]

A spec:

    {
      "character": "rentearth-technician",   // its export, target/rentearth-fbx/<name>
      "style": "comic", "outfit": "soldier_v1", "expression": "furious",
      "beard": true,
      "motion": {"clips": "land:28-4,jump,land", "hold": 4, "arc": 0.45, "takeoff": 6},
      "camera": {"size": 900, "aspect": 0.6, "yaw": 25, "pad_top": 0.18},
      "balloons": [{"text": {"en": "...", "es": "..."}, "kind": "shout",
                    "timing": {"start": 0, "in": 10, "cps": 1.5, "out": 10}}],
      "out": {"formats": ["webp", "mp4"], "matte": "#f3d9a4", "locales": ["en"]}
    }

Without "motion" the shot is a still. A balloon's text is one string or one
per locale; "kind" is a DialogueBubble by short name. pad_top adds clear room
above the render, a fraction of its height, for balloons to sit in without a
render's camera having to leave it. A balloon's timing, in frames, eases it in
from start, types its line out at cps letters a frame, and eases it out over
the last `out` frames, so a loop starts and ends without it; without timing
it is simply there throughout. Frames are kept under
target/rentearth-shots/<spec name>/frames and drawn again only when what
draws them changes, so re-lettering or another locale costs no render.
"""
import argparse
import glob
import json
import os
import shutil
import subprocess
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, HERE)
from kbve.story import drawing as drawn, pictures, project  # noqa: E402
from balloon import Balloon  # noqa: E402

project.use(os.path.join(HERE, "story.toml"))


def render_env(spec):
    """What portrait.py is told."""
    cam = spec.get("camera", {})
    env = {
        "STYLE": spec.get("style", "comic"),
        "BEARD": "1" if spec.get("beard", True) else "0",
        "SIZE": str(cam.get("size", 900)),
        "YAW": str(cam.get("yaw", 22)),
    }
    if spec.get("outfit"):
        env["OUTFIT"] = spec["outfit"]
    if spec.get("expression"):
        env["EXPRESSION"] = spec["expression"]
    motion = spec.get("motion")
    if motion:
        env.update(
            ANIM=motion["clips"],
            HOLD=str(motion.get("hold", 0)),
            ARC=str(motion.get("arc", 0)),
            TAKEOFF=str(motion.get("takeoff", 6)),
            ASPECT=str(cam.get("aspect", 0.5)),
        )
    else:
        env["SHOT"] = cam.get("shot", "portrait")
        env["SPRITES"] = spec.get("expression") or "neutral"
    return env


def render(spec, src, frames_dir, fresh):
    env = render_env(spec)
    key = drawn.key(spec["character"], env)
    stamp = os.path.join(frames_dir, "render.key")
    if not fresh and os.path.isfile(stamp) and open(stamp).read() == key:
        print("shot: frames current, not drawn again")
        return
    shutil.rmtree(frames_dir, ignore_errors=True)
    os.makedirs(frames_dir)
    if spec.get("expression"):
        drawn.express(spec["character"])
    slices = int(os.environ.get("SHOT_SLICES", "4")) if spec.get("motion") else 1
    runs = []
    for k in range(slices):
        log = open(os.path.join(frames_dir, f"render.{k}.log"), "w")
        run_env = dict(os.environ, **env, SLICE=f"{k}/{slices}")
        cmd = drawn.command(src, frames_dir)
        runs.append((subprocess.Popen(cmd, env=run_env, stdout=log, stderr=subprocess.STDOUT), log, k))
    failed = [k for proc, log, k in runs if proc.wait() != 0]
    if failed:
        sys.exit(f"shot: render slices {failed} failed; see {frames_dir}/render.<k>.log")
    with open(stamp, "w") as f:
        f.write(key)


def frames_of(frames_dir):
    """Every frame in order with its anchors, from a motion's frames*.json or
    a still's manifest.json."""
    parts = sorted(glob.glob(os.path.join(frames_dir, "frames*.json")))
    if parts:
        loaded = [json.load(open(p)) for p in parts]
        size, fps = loaded[0]["size"], loaded[0].get("fps", 30)
        frames = sorted((fr for part in loaded for fr in part["frames"]), key=lambda fr: fr["index"])
        return size, fps, frames
    sheet = json.load(open(os.path.join(frames_dir, "manifest.json")))
    return sheet["size"], 0, list(sheet["sprites"].values())


def text_for(balloon, locale):
    text = balloon["text"]
    if isinstance(text, str):
        return text
    # A locale missing a line falls back to English, never to blank.
    return text.get(locale) or text["en"]


def letter(spec, frames_dir, locale):
    size, fps, frames = frames_of(frames_dir)
    pad = int(size[1] * spec.get("camera", {}).get("pad_top", 0))
    size = [size[0], size[1] + pad]
    mouths = [[fr["anchors"]["mouth"][0], fr["anchors"]["mouth"][1] + pad] for fr in frames]
    balloons = [
        Balloon(text_for(b, locale), kind=b.get("kind", "speech"), locale=locale, width=b.get("width", 0.56), size=b.get("size", 0.07), padding=b.get("padding", 0.035)).place(size, mouths, side=b.get("side"))
        for b in spec.get("balloons", [])
    ]
    def ease(t):
        t = min(max(t, 0.0), 1.0)
        return t * t * (3 - 2 * t)

    def state(b, spec_b, i):
        timing = spec_b.get("timing")
        if not timing:
            return 1.0, None
        start, fade_in, fade_out = timing.get("start", 0), max(1, timing.get("in", 10)), max(1, timing.get("out", 10))
        alpha = ease((i - start) / fade_in) * ease((len(frames) - 1 - i) / fade_out)
        chars = int(max(0, i - start) * timing.get("cps", 1.5))
        return alpha, chars

    out = []
    for i, (fr, mouth) in enumerate(zip(frames, mouths)):
        image = Image.new("RGBA", tuple(size), (0, 0, 0, 0))
        image.alpha_composite(Image.open(os.path.join(frames_dir, fr["file"])).convert("RGBA"), (0, pad))
        for b, spec_b in zip(balloons, spec.get("balloons", [])):
            alpha, chars = state(b, spec_b, i)
            image.alpha_composite(b.draw(mouth, alpha=alpha, chars=chars))
        out.append(image)
    return out, fps


def write(images, fps, base, formats, matte):
    written = []
    for kind in formats:
        path = f"{base}.{kind}"
        if len(images) == 1:
            if kind == "mp4":
                continue
            pictures.write(images[0], path)
        elif kind == "png":
            path = base + "/"
            os.makedirs(base, exist_ok=True)
            for i, image in enumerate(images):
                image.save(os.path.join(base, f"{i:04d}.png"))
        else:
            pictures.loop(images, [round(1000 / fps)] * len(images), path, matte)
        written.append(path)
    return written


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("spec")
    ap.add_argument("--locale", action="append", help="overrides the spec's out.locales")
    ap.add_argument("--fresh", action="store_true", help="draw the frames again even if current")
    args = ap.parse_args()
    spec = json.load(open(args.spec))
    name = os.path.splitext(os.path.basename(args.spec))[0]
    src = drawn.export(spec["character"])
    home = os.path.join(ROOT, "target", "rentearth-shots", name)
    frames_dir = os.path.join(home, "frames")
    render(spec, src, frames_dir, args.fresh)
    out = spec.get("out", {})
    for locale in args.locale or out.get("locales", ["en"]):
        images, fps = letter(spec, frames_dir, locale)
        for path in write(images, fps, os.path.join(home, f"{name}.{locale}"), out.get("formats", ["webp"]), out.get("matte", "#ffffff")):
            print("shot:", path)


if __name__ == "__main__":
    main()
