"""A game's characters drawn as kbve.story draws them and put where the game
loads them: every set of stills each can be seen wearing, what moves in them,
how they are sprung into a face or acted through one, and a page of drafts.

    kbve-story --project story.toml cast <character>...    draw what has changed and put it in the game
    kbve-story --project story.toml faces <character>...   a draft of every emotion on one page
    kbve-story --project story.toml sprites <character>... draw sprite sets to look over
    kbve-story --project story.toml perform <performance>  act a scene out (kbve.story.perform)
    kbve-story --project story.toml gallery                every drawn set on one page

A set is drawn again only where a picture would change, which the stamps of
kbve.story.drawing say; RENTEARTH_ADOPT=1 takes what is drawn as current.
"""
import argparse
import glob
import hashlib
import itertools
import json
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

from kbve.story import drawing, gallery, held, perform, pictures, project
from kbve.story.project import current

# What the game's own loader reads of them.
PUBLISHED = ("webp", "ktx2", "png")


def shot_of(shot):
    return current().shots[shot]


def mode_of(shot):
    return shot_of(shot)["mode"], shot_of(shot)["size"]


def seen(shot):
    """The slots a shot shows: what is worn elsewhere is not in the picture."""
    return tuple(shot_of(shot)["seen"])


def staged(shot):
    """The game's name for the shot."""
    return shot_of(shot).get("staged", shot)


def shots(args):
    return list(current().shots) if args.shot == "all" else [args.shot]


def wanted(args, who):
    """The sets asked for: (name, what portrait.py is told)."""
    look = drawing.looks().get(who, {})
    outfits = [look.get("outfit", "")]
    if args.outfit is not None:
        outfits = ["" if args.outfit in ("none", "0") else args.outfit]
    if args.all:
        outfits = sorted({"", look.get("outfit", "")})
    asked = shots(args)
    for outfit in outfits:
        for shot in asked:
            mode, size = mode_of(shot)
            env = {"STYLE": args.style, "SHOT": mode, "SIZE": str(size)}
            if outfit:
                env["OUTFIT"] = outfit
            name = f"{args.style}-{shot}" + (f"-{outfit}" if outfit else "")
            # A few faces to look at are kept apart from the whole set.
            yield name + ("-try" if args.only else ""), env


def wardrobes(who, shot):
    """Everything a character can be seen wearing in a shot, each slot bare or
    from an outfit baked for them: (key, {slot: outfit}). A whole figure shows
    too many slots for that, and is drawn in the outfit of its look."""
    fits = {slot: [] for slot in seen(shot)}
    for path in sorted(glob.glob(os.path.join(current().gear_of(who), "*.json"))):
        with open(path) as f:
            pieces = json.load(f)["pieces"]
        for slot in fits:
            if slot in pieces and not pieces[slot].get("item"):
                fits[slot].append(os.path.splitext(os.path.basename(path))[0])
    if shot == "body":
        outfit = drawing.looks().get(who, {}).get("outfit", "")
        fits = {slot: [outfit] if outfit in fits[slot] else [] for slot in fits}
        ways = [tuple((fits[slot] or [""])[0] for slot in fits)]
    else:
        ways = itertools.product(*(["", *fits[slot]] for slot in fits))
    for way in ways:
        yield "+".join(outfit or "bare" for outfit in way), {slot: outfit for slot, outfit in zip(fits, way) if outfit}


def dressed(args, who):
    """The sets a cast is of: (name, what portrait.py is told, shot, key, wears)."""
    for shot in shots(args):
        mode, size = mode_of(shot)
        for key, wears in wardrobes(who, shot):
            if args.wears and key not in args.wears.split(","):
                continue
            outfit = ",".join(f"{slot}={outfit}" for slot, outfit in wears.items()) or "0"
            env = {"STYLE": args.style, "SHOT": mode, "SIZE": str(size), "OUTFIT": outfit}
            yield f"{args.style}-{shot}-{key}", env, shot, key, wears


def shape(preset):
    """Whether a preset is laid over a face rather than being one."""
    return preset == "blink" or preset.startswith("talk_")


def sprites(args):
    drawn_of(args, {who: list(wanted(args, who)) for who in args.character}, args.only)


def drawn_of(args, sets, only=None):
    """Each character's sets drawn, where they are not as they would be."""
    def draw(job):
        who, (name, env) = job
        faces = {n: c for n, c in drawing.presets(who).items() if not shape(n) and (not only or n in only.split(","))}
        if not drawing.fill(who, os.path.join(current().sprites, who, name), env, faces, fresh=args.fresh):
            print(f"current: {who}/{name}")

    for who in sets:
        os.makedirs(os.path.join(current().sprites, who), exist_ok=True)
    # Two at a time: each draws on the one GPU.
    with ThreadPoolExecutor(2) as pool:
        list(pool.map(draw, [(who, s) for who, asked in sets.items() for s in asked]))
    gallery.main()


def holding(sets):
    """What moves in every bust of the sets, and how it is sprung into:
    {set: ({(emotion, part): (box, picture, whose)}, reactions)}. A bust with
    the same head on as one before it has that one's lids and mouths wherever
    they do for it -- where the two are alike round them -- and draws its own
    only where none does."""
    busts = [(who, *s) for who, of in sets.items() for s in of if s[2] == "bust"]
    heads = {}
    for bust in busts:
        heads.setdefault((bust[0], bust[4].split("+")[0]), []).append(bust)

    def home(who, name):
        return os.path.join(current().sprites, who, name)

    def head(group):
        made, before = {}, []
        for who, name, env, _, key, _ in group:
            acts = held.reacted(who, home(who, name) + "-acted", env)
            acts.update(clipped(held.clips(who, home(who, name) + "-clips", env)))
            if not before:
                own = held.moved(who, home(who, name), env)
                parts = {p: (*m, None) for p, m in own.items()}
            else:
                left, parts = set(before[0][2]), {}
                for its, its_key, owned in before:
                    offered = {p: owned[p] for p in left if p in owned}
                    unlike = held.needed(offered, home(who, its), home(who, name)) if offered else set()
                    for p in set(offered) - unlike:
                        parts[p] = (*offered[p], its_key)
                    left -= set(offered) - unlike
                own = held.moved(who, home(who, name), env, left) if left else {}
                parts.update({p: (*m, None) for p, m in own.items()})
            before.append((name, key, own))
            made[who, name] = (parts, acts)
        return made

    with ThreadPoolExecutor(2) as pool:
        return {k: v for made in pool.map(head, heads.values()) for k, v in made.items()}


def clipped(clips):
    """Each clip as a reaction is kept: its pictures in turn, each held so many
    pictures, a picture that changes another kept as what it changes."""
    made = {}
    for clip, (spec, images, order) in clips.items():
        how = pictures.kept(images, order)
        shown = []
        for n in order:
            n = how[n].get("as", n)
            if shown and shown[-1][0] == n:
                shown[-1][1] += 1
            else:
                shown.append([n, 1])
        says = any(b.get("say") for b in spec["beats"])
        made[clip] = {"then": spec["beats"][-1]["face"], "says": says, "how": how, "images": images, "shown": shown}
    return made


def publish(who, name, shot, key, wears, kind, parts, acts):
    """A drawn set put where the game loads it, each face cut to what is drawn
    of it or to what it changes of another, beside the cast.json that places
    them and says what is worn."""
    src = os.path.join(current().sprites, who, name)
    out = os.path.join(current().cast(), who, shot, key)
    sheet = json.load(open(os.path.join(src, "manifest.json")))
    # By what was drawn and not when or where, since this is committed.
    pixels = hashlib.sha256()
    images = {}
    for face, sprite in sorted(sheet["sprites"].items()):
        if shape(face):
            continue
        path = os.path.join(src, sprite["file"])
        pixels.update(face.encode() + open(path, "rb").read())
        try:
            images[face] = pictures.read(path)
        except pictures.Filled as why:
            sys.exit(f"cast: {why}")
    more, moving, acted = {}, {}, {}
    for (emotion, part), (at, image, whose) in sorted(parts.items(), key=lambda p: p[0]):
        named = f"{emotion}-{part}"
        if not whose:
            more[named] = pictures.cut(image, at)
        moving.setdefault(emotion, {})[part] = {"box": list(at), **({"of": whose} if whose else {})}
    clips = {}
    for emotion, shown in acts.items():
        if isinstance(shown, dict):
            first = next(iter(shown["images"].values()))
            across = sheet["size"][0] / first.width
            for n, image in shown["images"].items():
                if "box" in shown["how"][n]:
                    more[f"{emotion}-{n}"] = pictures.cut(image, shown["how"][n]["box"])
            ways = {}
            for n, k in shown["how"].items():
                if "as" not in k:
                    ways[n] = {**k, **({"box": [round(v * across, 2) for v in k["box"]]} if "box" in k else {})}
            clips[emotion] = {"then": shown["then"], "says": shown["says"], "pictures": ways}
            acted[emotion] = [{"picture": n, "ticks": ticks} for n, ticks in shown["shown"]]
            continue
        for n, (image, ticks) in enumerate(shown):
            at = pictures.box(image)
            more[f"{emotion}-act{n}"] = pictures.cut(image, at)
            across = sheet["size"][0] / image.width
            acted.setdefault(emotion, []).append({"box": [round(v * across, 2) for v in at], "ticks": ticks})
    for named, image in more.items():
        pixels.update(named.encode() + image.tobytes())
    placed = {
        "size": sheet["size"], "drawn": name, "wears": wears, "pixels": pixels.hexdigest(), "format": kind,
        "sprites": {}, "kept": {}, "moving": moving, "acted": acted, "clips": clips,
    }
    was = os.path.join(out, "cast.json")
    if os.path.isfile(was):
        stood = json.load(open(was))
        if all(stood.get(k) == placed[k] for k in ("pixels", "format", "wears", "moving", "acted", "clips")):
            print(f"current: {os.path.relpath(out, current().home)}")
            return
    new = out + ".new"
    shutil.rmtree(new, ignore_errors=True)
    os.makedirs(new)
    for face in images:
        placed["sprites"][face] = {k: [round(v, 1) for v in at] for k, at in sheet["sprites"][face]["anchors"].items()}
    # A still face first, for the others to be changes of.
    placed["kept"] = pictures.kept(images, ["neutral", *images])
    weighed = pictures.put(images, placed["kept"], new, kind)
    pictures.each(lambda job: pictures.write(job[1], os.path.join(new, f"{job[0]}.{kind}")), more.items())
    moved = sum(os.path.getsize(os.path.join(new, f"{n}.{kind}")) for n in more)
    with open(os.path.join(new, "cast.json"), "w") as f:
        json.dump(placed, f, indent=1)
        f.write("\n")
    shutil.rmtree(out, ignore_errors=True)
    os.rename(new, out)
    print(f"put: {os.path.relpath(out, current().home)}, {weighed}; {len(more)} of it moving, {moved / 1e6:.2f} MB")


def cast(args):
    sets = {who: list(dressed(args, who)) for who in args.character}
    drawn_of(args, {who: [(name, env) for name, env, *_ in of] for who, of in sets.items()})
    holds = holding(sets)
    for who, of in sets.items():
        for name, _, shot, key, wears in of:
            publish(who, name, staged(shot), key, wears, args.to, *holds.get((who, name), ({}, {})))
        # What nobody can be seen wearing.
        for shot in {shot for _, _, shot, _, _ in of}:
            home = os.path.join(current().cast(), who, staged(shot))
            for left in set(os.listdir(home)) - {key for key, _ in wardrobes(who, shot)}:
                path = os.path.join(home, left)
                shutil.rmtree(path) if os.path.isdir(path) else os.remove(path)


def faces(args):
    """Every emotion acting.json names, drawn without ink, on one page."""
    emotions = list(drawing.acted())
    tiles = []
    for who in args.character:
        home = os.path.join(current().faces, who)
        os.makedirs(home, exist_ok=True)
        drawing.express(who)
        outfit = args.outfit if args.outfit is not None else drawing.looks().get(who, {}).get("outfit", "")
        env = {"STYLE": args.style, "SHOT": "portrait", "SIZE": str(args.size), "SPRITES": ",".join(emotions),
               "DRAFT": "1", "OUTFIT": outfit or "0"}
        with open(os.path.join(home, "draw.log"), "w") as log:
            cmd = drawing.command(drawing.export(who), home)
            if subprocess.run(cmd, env={**os.environ, **env}, stdout=log, stderr=subprocess.STDOUT).returncode:
                sys.exit(f"faces: {who} was not drawn; see {home}/draw.log")
        tiles += [(f"{who}/{e}.png", e) for e in emotions]
    shown = "".join(f'<figure><img src="{src}"><figcaption>{e}</figcaption></figure>' for src, e in tiles)
    out = os.path.join(current().faces, "index.html")
    with open(out, "w") as f:
        f.write(f"<!doctype html><meta charset=utf-8><title>Faces</title><style>{FACES}</style>{shown}")
    print(out)


FACES = (
    "body{display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:10px;margin:16px;"
    "background:#1d1d20;color:#ddd;font:14px system-ui}"
    "figure{margin:0}img{width:100%;background:repeating-conic-gradient(#a9a9a9 0 25%,#cfcfcf 0 50%) 0 0/24px 24px}"
)


def options(does):
    """The commands, on a parser's subparsers."""
    for name, run, shot in (("sprites", sprites, "all"), ("cast", cast, "bust")):
        p = does.add_parser(name)
        p.add_argument("character", nargs="+")
        p.add_argument("--shot", default=shot, help="a shot the project names, or all")
        p.add_argument("--style", default="comic")
        p.add_argument("--fresh", action="store_true", help="draw again even what is current")
        if name == "sprites":
            p.add_argument("--outfit", help="over the one in looks.json; none for bare")
            p.add_argument("--all", action="store_true", help="bare as well as dressed")
            p.add_argument("--only", help="a comma list of faces, drawn apart from the set")
        else:
            p.add_argument("--wears", help="a comma list of what is worn: an outfit or bare for each slot the shot "
                           "shows, joined by +, as head+torso+back; all there is if not given")
            p.add_argument("--to", choices=PUBLISHED, default=PUBLISHED[0],
                           help="what the game is given (default %(default)s)")
        p.set_defaults(run=run)
    p = does.add_parser("faces")
    p.add_argument("character", nargs="+")
    p.add_argument("--outfit", help="over the one in looks.json, as portrait.py's OUTFIT takes it")
    p.add_argument("--style", default="comic")
    p.add_argument("--size", type=int, default=512)
    p.set_defaults(run=faces)
    p = does.add_parser("perform")
    perform.options(p)
    p.set_defaults(run=perform.run)
    does.add_parser("gallery").set_defaults(run=lambda args: gallery.main())


def main():
    ap = argparse.ArgumentParser(prog="kbve-story", description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--project", default="story.toml", help="the game's story.toml (default %(default)s)")
    options(ap.add_subparsers(dest="does", required=True))
    args = ap.parse_args()
    project.use(args.project)
    args.run(args)
