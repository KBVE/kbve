"""What every drawing of a character starts from -- its export, its look, its
expressions -- and the stamps that say whether a picture of it is current, so
a set is drawn again only where it would change.
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import threading

from kbve.blender.cli import find_blender
from kbve.story import cli
from kbve.story.project import current


def looks():
    with open(current().looks) as f:
        return json.load(f)


def blender():
    return find_blender(None)


def export(who):
    src = os.path.join(current().exports, who)
    if not os.path.isfile(os.path.join(src, "face.fbx")):
        sys.exit(f"{who}: no export at {src}")
    return src


def dna(who):
    """The character's own DNA, or the archetype's while it has none."""
    named = os.environ.get("RENTEARTH_DNA")
    ue = os.environ.get("UE_ROOT", os.path.expanduser("~/Games/UE_5.9"))
    places = [
        named,
        os.path.join(export(who), "head.dna"),
        os.path.join(current().source_of(who), "head.dna"),
        os.path.join(ue, "Engine/Plugins/MetaHuman/MetaHumanCoreTechLib/Content/ArchetypeDNA/SKM_Face.dna"),
    ]
    found = next((p for p in places if p and os.path.isfile(p)), None)
    if not found:
        sys.exit(f"{who}: no DNA in any of {[p for p in places if p]}")
    # A pointer is a few hundred bytes of text, and reads as a broken DNA.
    if os.path.getsize(found) < 4096:
        sys.exit(f"{who}: {found} is a git-lfs pointer; git lfs pull -I '<its path in the repo>' -X ''")
    return found


def rested(controls, rest):
    """A face over how the character's own rests, which a lid closing closes."""
    shut = max(controls.get("eyeBlinkL", 0.0), controls.get("eyeBlinkR", 0.0))
    opened = 1.0 - min(1.0, shut * 2)
    return {**controls, **{c: round(min(1.0, controls.get(c, 0.0) + v * opened), 4) for c, v in rest.items()}}


def presets(who):
    """Every preset, as the character's look has it."""
    with open(current().presets) as f:
        made = json.load(f)
    for name, change in looks().get(who, {}).get("faces", {}).items():
        made[name] = {**made[name], **change}
    return made


def acted():
    """Each emotion's pace and body, and who is acted into it."""
    with open(current().acting) as f:
        return json.load(f)


def rig_python(build):
    """The interpreter OpenRigLogic's wrapper was built for: it loads in no
    other, a venv's 3.14 included."""
    try:
        with open(os.path.join(build, "CMakeCache.txt")) as f:
            for line in f:
                if line.startswith("_Python3_EXECUTABLE:"):
                    return line.split("=", 1)[1].strip()
    except OSError:
        pass
    return shutil.which("python3") or sys.executable


def evaluate(who, controls, out):
    """Sets of controls as the character's rig moves for each."""
    build = current().rig
    if not os.path.isdir(os.path.join(build, "python", "riglogic")):
        subprocess.run([current().rig_script], check=True)
    new = f"{out}.{os.getpid()}"
    rest = looks().get(who, {}).get("rest", {})
    with open(new + ".presets", "w") as f:
        json.dump({name: rested(face, rest) for name, face in controls.items()}, f)
    subprocess.run(
        [rig_python(build), "-I", str(cli.EXPRESSIONS), dna(who), new + ".presets", new],
        check=True,
        env=dict(os.environ, OPENRIGLOGIC=build),
        stdout=subprocess.DEVNULL,
    )
    os.remove(new + ".presets")
    os.replace(new, out)


def express(who):
    """The character's expressions.json, written again from its DNA: an
    export made over the last one leaves none."""
    evaluate(who, presets(who), os.path.join(export(who), "expressions.json"))


def _contents(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


_hashes = None
# Sets are drawn two at a time, and both stamp what they are drawn from.
_hashing = threading.Lock()


def _hashed(path):
    """A file's hash, kept by its path, size and time: read once, though a
    checkout that rewrites a file with what it held moves its time."""
    global _hashes
    with _hashing:
        kept = os.path.join(current().sprites, "hashes.json")
        if _hashes is None:
            try:
                with open(kept) as f:
                    _hashes = json.load(f)
            except (OSError, ValueError):
                _hashes = {}
        at = os.stat(path)
        seen = _hashes.get(path)
        if seen and seen[:2] == [at.st_size, at.st_mtime_ns]:
            return seen[2]
        _hashes[path] = [at.st_size, at.st_mtime_ns, _contents(path)]
        os.makedirs(current().sprites, exist_ok=True)
        new = f"{kept}.{os.getpid()}"
        with open(new, "w") as f:
            json.dump(_hashes, f)
        os.replace(new, kept)
        return _hashes[path][2]


def _stamps(top):
    """Every file under a directory by what it holds."""
    found = []
    for dirpath, dirs, files in os.walk(top):
        dirs.sort()
        for name in sorted(files):
            # Written by this, or logs of how the rest was.
            if name.startswith("expressions.json") or name.endswith(".log"):
                continue
            path = os.path.join(dirpath, name)
            found.append((os.path.relpath(path, top), _hashed(path)))
    return found


# What of a look is in the controls of the faces it changes.
OFFACE = ("faces", "talk")
# Drawn in one run, and kept though the next be stopped.
RUN = 40
# Whatever the renderer takes from the caller's own environment.
TAKEN = ("FACEGAIN", "CLEANGAIN", "RENTEARTH_HAIR_COLOR", "RENTEARTH_DCC", "RENTEARTH_DNA",
         "LINE", "PEN", "SS", "BACK", "DRAFT", "BACKDROP")


def base(who, env):
    """Changes whenever every drawing of `who`, as `env` asks for it, would."""
    made = {
        "env": env,
        "look": {k: v for k, v in (looks().get(who) or {}).items() if k not in OFFACE},
        "renderer": _contents(cli.PORTRAIT),
        "rig": _contents(cli.EXPRESSIONS),
        "export": _stamps(export(who)),
        "maps": _stamps(current().source_of(who)),
    }
    for name in TAKEN:
        if os.environ.get(name):
            made[name] = os.environ[name]
    if env.get("OUTFIT"):
        made["gear"] = _stamps(current().gear_of(who))
        # A piece's maps are shared, and kept apart from it.
        made["maps worn"] = _stamps(os.path.join(current().game, "gear", "textures"))
    return hashlib.sha256(json.dumps(made, sort_keys=True).encode()).hexdigest()


def key(who, env):
    """Changes whenever a drawing of any of their faces would."""
    return hashlib.sha256(json.dumps([base(who, env), presets(who)], sort_keys=True).encode()).hexdigest()


def command(src, out):
    who = os.path.basename(os.path.normpath(src))
    maps = os.path.join(current().source_of(who), "Maps")
    return cli.portrait(src, out, current().gear_of(who), current().looks, maps, blender())


def stamps(who, env, controls, postures=None):
    """What each picture of a set was drawn from."""
    of, postures = base(who, env), postures or {}
    made = {}
    for n, c in controls.items():
        made[n] = hashlib.sha256(json.dumps([of, c, postures.get(n)], sort_keys=True).encode()).hexdigest()
    return made


def adopting():
    """Whether what is drawn is taken as current rather than drawn again: for
    when what it was drawn from is known to be the same, and only the way it
    is known changed."""
    return os.environ.get("RENTEARTH_ADOPT") == "1"


def fill(who, home, env, controls, postures=None, fresh=False):
    """Draws into `home` every picture of the set that is not as it would be."""
    want = stamps(who, env, controls, postures)
    was = os.path.join(home, "drawn.json")
    have = {}
    if os.path.isfile(was) and not fresh:
        with open(was) as f:
            have = json.load(f)
    if adopting() and os.path.isfile(was):
        have.update({n: s for n, s in want.items() if os.path.isfile(os.path.join(home, f"{n}.png"))})
        with open(was, "w") as f:
            json.dump(have, f, indent=1)
    stale = [n for n in want if have.get(n) != want[n] or not os.path.isfile(os.path.join(home, f"{n}.png"))]
    for at in range(0, len(stale), RUN):
        names = stale[at : at + RUN]
        new = home + ".new"
        shutil.rmtree(new, ignore_errors=True)
        os.makedirs(new)
        made = os.path.join(new, "evaluated.json")
        evaluate(who, {n: controls[n] for n in names}, made)
        if postures:
            with open(made) as f:
                whole = {**json.load(f), "postures": {n: postures[n] for n in names}}
            with open(made, "w") as f:
                json.dump(whole, f)
        # The caller's own OUTFIT would otherwise dress a set asked for bare.
        run = {k: v for k, v in os.environ.items() if k != "OUTFIT"}
        run.update(env, EXPRESSIONS=made, SPRITES=",".join(names))
        with open(home + ".log", "w") as log:
            drew = subprocess.run(command(export(who), new), env=run, stdout=log, stderr=subprocess.STDOUT)
            if drew.returncode:
                raise RuntimeError(f"{who}: see {home}.log")
        os.makedirs(home, exist_ok=True)
        sheets = []
        for path in (os.path.join(home, "manifest.json"), os.path.join(new, "manifest.json")):
            if os.path.isfile(path):
                with open(path) as f:
                    sheets.append(json.load(f))
        sheet = {**sheets[-1], "sprites": {k: v for s in sheets for k, v in s["sprites"].items()}}
        for n in names:
            os.replace(os.path.join(new, f"{n}.png"), os.path.join(home, f"{n}.png"))
        have.update({n: want[n] for n in names})
        for name, of in (("manifest.json", sheet), ("drawn.json", have)):
            with open(os.path.join(home, name), "w") as f:
                json.dump(of, f, indent=1)
        shutil.rmtree(new)
        print(f"drawn: {who}/{os.path.basename(home)}, {len(names)} pictures", flush=True)
    return len(stale)
