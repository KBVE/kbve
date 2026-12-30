"""A character acted rather than swapped: how a face gets from one expression
to the next, and what it does while one is held.

    kbve-story --project story.toml perform <performance.json> [--size 720] [--draft] [--to ktx2,webp]

A performance is a character, what they wear, and beats in order, looping:

    {"character": "rentearth-lucky", "outfit": "soldier_v1",
     "beats": [{"face": "shocked", "hold": 0.8},
               {"face": "furious", "say": "h0lybyte? HERE?!", "hold": 0.4}]}

Faces are presets in expressions.json; acting.json says how fast each is got
to and how the body carries it. A change is blended in the rig's own controls,
the eyes and brows first and the mouth after, past the new face and back onto
it, and is drawn at FPS pictures a second; a hold draws one picture, and the
blinks and mouth shapes laid over it. Only different pictures are drawing. A
draft is drawn without its ink lines, in a tenth of the time. What comes of it
is under the project's target, in <game>-performed: a page to look at, and a
reel a format.
"""
import hashlib
import html
import json
import os
import subprocess
import sys

from kbve.story import drawing, pictures
from kbve.story.acting import FPS, swapped, timeline
from kbve.story.project import current


def performed(name):
    return os.path.join(current().performed, name)


def draw(spec, frames, size, draft=False):
    """Draws what differs; gives each picture's name in order."""
    who = spec["character"]
    home = performed(spec["name"])
    cache = os.path.join(home, "frames")
    os.makedirs(cache, exist_ok=True)
    # Further off than a still bust, with room to lean in.
    env = {"STYLE": "comic", "SHOT": "portrait", "SIZE": str(size), "BACK": "1.42"}
    if draft:
        env["DRAFT"] = "1"
    if spec.get("outfit"):
        env["OUTFIT"] = spec["outfit"]
    base = drawing.base(who, env)
    names, wanted = [], {}
    for face, body in frames:
        name = hashlib.sha256(json.dumps([base, face, body], sort_keys=True).encode()).hexdigest()[:16]
        names.append(name)
        if not os.path.isfile(os.path.join(cache, name + ".png")):
            wanted[name] = (face, body)
    print(f"{len(frames)} pictures, {len(set(names))} different, {len(wanted)} to draw", flush=True)
    if wanted:
        out = os.path.join(home, "evaluated.json")
        drawing.evaluate(who, {k: v[0] for k, v in wanted.items()}, out)
        made = json.load(open(out))
        made["postures"] = {k: v[1] for k, v in wanted.items()}
        with open(out, "w") as f:
            json.dump(made, f)
        runs = []
        # One character built in each of two runs, sharing what there is to draw.
        order = list(wanted)
        for k in range(2):
            mine = order[k::2]
            if not mine:
                continue
            part = os.path.join(home, f"part{k}")
            log = open(os.path.join(home, f"part{k}.log"), "w")
            run = dict(os.environ, **env, EXPRESSIONS=out, SPRITES=",".join(mine))
            cmd = drawing.command(drawing.export(who), part)
            proc = subprocess.Popen(cmd, env=run, stdout=log, stderr=subprocess.STDOUT)
            runs.append((proc, part, mine))
        for proc, part, mine in runs:
            if proc.wait() != 0:
                sys.exit(f"perform: failed; see {part}.log")
            for name in mine:
                os.replace(os.path.join(part, name + ".png"), os.path.join(cache, name + ".png"))
    return cache, names


def loop(images, names, out):
    shown, times = [], []
    for name in names:
        if shown and name == shown[-1]:
            times[-1] += round(1000 / FPS)
        else:
            shown.append(name)
            times.append(round(1000 / FPS))
    pictures.loop([images[n] for n in shown], times, out)


PAGE = """<!doctype html><meta charset=utf-8><title>{name}</title><style>
body{{margin:0;padding:20px;background:#1d1d20;color:#ddd;font:15px system-ui}}
.r{{display:flex;gap:20px;flex-wrap:wrap}}figure{{margin:0}}figcaption{{padding:8px 2px}}
img{{display:block;background:repeating-conic-gradient(#a9a9a9 0 25%,#cfcfcf 0 50%) 0 0/24px 24px}}
.r img{{width:min(46vw,680px)}}.g{{display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:10px;margin-top:20px}}.g img{{width:100%}}
</style><div class=r><figure><img src="swapped.webp"><figcaption>Swapped</figcaption></figure><figure><img src="acted.webp"><figcaption>Acted</figcaption></figure></div><p>{beats}</p><div class=g>{frames}</div>"""


def page(spec, names, home):
    beats = " → ".join(b["face"] + (f" (“{b['say']}”)" if b.get("say") else "") for b in spec["beats"])
    frames = "".join(f'<img loading=lazy src="frames/{n}.png">' for n in dict.fromkeys(names))
    with open(os.path.join(home, "index.html"), "w") as f:
        f.write(PAGE.format(name=html.escape(spec["name"]), beats=html.escape(beats), frames=frames))


def options(ap):
    ap.add_argument("performance")
    ap.add_argument("--size", type=int, default=720)
    ap.add_argument("--draft", action="store_true", help="without ink lines, to judge the acting by")
    ap.add_argument("--to", default="", help=f"a reel in each of these formats: {', '.join(pictures.FORMATS)}")


def run(args):
    spec = json.load(open(args.performance))
    spec["name"] = os.path.splitext(os.path.basename(args.performance))[0]
    kinds = [k for k in args.to.split(",") if k]
    if unknown := set(kinds) - set(pictures.FORMATS):
        sys.exit(f"perform: {', '.join(sorted(unknown))} is not one of {', '.join(pictures.FORMATS)}")
    presets, acting = drawing.presets(spec["character"]), drawing.acted()
    home = performed(spec["name"])
    acted = timeline(spec["beats"], acting, presets)
    plain = swapped(spec["beats"], presets)
    cache, names = draw(spec, acted + plain, args.size, args.draft)
    try:
        images = {n: pictures.read(os.path.join(cache, n + ".png")) for n in set(names)}
    except pictures.Filled as why:
        sys.exit(f"perform: {why}")
    for n in sorted(images):
        if off := set(pictures.cut_off(images[n])) - {"right"}:
            print(f"cut off at the {', '.join(sorted(off))}: {n}")
    names, plain = names[: len(acted)], names[len(acted) :]
    loop(images, names, os.path.join(home, "acted.webp"))
    loop(images, plain, os.path.join(home, "swapped.webp"))
    for kind in kinds:
        print(pictures.reel(images, names, os.path.join(home, "reel", kind), kind, FPS))
    page(spec, names, home)
    print(f"{len(names) / FPS:.1f} s -> {home}/index.html")
