"""What moves in a still that is up: its lids and its mouth, each kept as what
it changes of the still; and the pictures a face is sprung into by. A cast is
drawn through this (kbve.story.cast).
"""
import glob
import hashlib
import json
import os

from kbve.story import acting, drawing, pictures
from kbve.story.project import current

# Of a still's own size that a reaction is drawn: it is never up for long.
REACTED = 720
LIDS = ("half", "shut")


def faces(who, only=None):
    """Every emotion, and what is drawn of it moving: {emotion: {part: controls}}."""
    presets = drawing.presets(who)
    loud = drawing.looks().get(who, {}).get("talk", 1.0)
    made = {e: acting.moving(presets[e], presets, loud) for e in drawing.acted()}
    if only is not None:
        made = {e: {p: c for p, c in parts.items() if (e, p) in only} for e, parts in made.items()}
    return {e: parts for e, parts in made.items() if parts}


def regions(sheet):
    """Where a set's lids and its mouth are, (left, top, right, bottom): apart,
    so that one is never laid over the other."""
    eyes, mouth, chin = (sheet["sprites"]["neutral"]["anchors"][k] for k in ("eyes", "mouth", "chin"))
    w, h = sheet["size"]
    left, right = max(0, eyes[0] - 0.15 * w), min(w, eyes[0] + 0.155 * w)
    between = eyes[1] + 0.45 * (mouth[1] - eyes[1])
    # A jaw moves the neck a hair, and the neck is where what is worn begins.
    ends = (left, eyes[1] - 0.1 * h, right, between), (left, between, right, min(h, chin[1] + 0.055 * h))
    return dict(zip(("lids", "mouth"), (tuple(int(v) for v in at) for at in ends)))


def moved(who, still, env, only=None):
    """Draws what moves in a set of stills, only the face of it; gives each as
    {(emotion, part): (box, the still with it moved)}."""
    with open(os.path.join(still, "manifest.json")) as f:
        sheet = json.load(f)
    at = regions(sheet)
    w, h = sheet["size"]
    left, top, right, bottom = (*at["lids"][:2], *at["mouth"][2:])
    near = ",".join(f"{v:.4f}" for v in (left / w, top / h, right / w + 0.05, bottom / h + 0.04))
    asked = faces(who, only)
    presets = drawing.presets(who)
    # Each face again as well, drawn alike, to be what its parts are changes of.
    controls = {}
    for emotion, parts in asked.items():
        controls[emotion] = presets[emotion]
        controls.update({f"{emotion}-{part}": c for part, c in parts.items()})
    home = still + ("-moved" if only is None else "-moved-own")
    drawing.fill(who, home, {**env, "NEAR": near}, controls)
    found = {}
    for emotion, parts in asked.items():
        image, rest = (pictures.read(os.path.join(d, f"{emotion}.png")) for d in (still, home))
        for part in parts:
            it = pictures.read(os.path.join(home, f"{emotion}-{part}.png"))
            made = pictures.moved(image, rest, it, at["lids" if part in LIDS else "mouth"])
            if made:
                found[emotion, part] = made
    return found


def reacted(who, home, env):
    """Draws how each face a character is acted into is got to; gives them as
    {emotion: [(picture, how many of it)]}."""
    presets, played = drawing.presets(who), drawing.acted()
    controls, postures, found = {}, {}, {}
    for emotion, how in played.items():
        if who not in how.get("acted", ()):
            continue
        for n, (face, body, ticks) in enumerate(acting.reaction(presets[emotion], how["body"])):
            name = f"{emotion}-act{n}"
            controls[name], postures[name] = face, body
            found.setdefault(emotion, []).append((name, ticks))
    if controls:
        drawing.fill(who, home, {**env, "SIZE": str(REACTED)}, controls, postures)
    return {e: [(pictures.read(os.path.join(home, f"{n}.png")), ticks) for n, ticks in of]
            for e, of in found.items()}


def clips(who, home, env):
    """Draws every clip a character acts in; gives each as (its spec, its
    pictures by name, the name of each picture in turn)."""
    presets, played = drawing.presets(who), drawing.acted()
    controls, postures, found = {}, {}, {}
    for path in sorted(glob.glob(os.path.join(current().clips, "*.json"))):
        with open(path) as f:
            spec = json.load(f)
        if who not in spec["cast"]:
            continue
        order = []
        for face, body in acting.timeline(spec["beats"], played, presets, spec.get("from"), settle=True):
            name = "c" + hashlib.sha256(json.dumps([face, body], sort_keys=True).encode()).hexdigest()[:12]
            controls[name], postures[name] = face, body
            order.append(name)
        found[os.path.splitext(os.path.basename(path))[0]] = (spec, order)
    if controls:
        drawing.fill(who, home, {**env, "SIZE": str(REACTED)}, controls, postures)
    made = {}
    for clip, (spec, order) in found.items():
        images = {n: pictures.read(os.path.join(home, f"{n}.png")) for n in dict.fromkeys(order)}
        made[clip] = (spec, images, order)
    return made


def same(a, b, at):
    return pictures.differs(pictures.cut(a, at), pictures.cut(b, at)).getextrema()[1] <= 2


def needed(found, still, other):
    """Of what moves in one set, what does not do for another: where the two
    are not the same round it."""
    stills, left = {}, set()
    for (emotion, part), (at, _) in found.items():
        if emotion not in stills:
            stills[emotion] = [pictures.read(os.path.join(d, f"{emotion}.png")) for d in (still, other)]
        if not same(*stills[emotion], at):
            left.add((emotion, part))
    return left
