# /// script
# requires-python = ">=3.11"
# dependencies = ["pyyaml==6.0.3"]
# ///
"""Pictures of the game for rentearth.com, from its screenshots' MDX.

    capture.py status                 each slot: what is up, and how far behind
    capture.py frame <ref>[/<take>]   the game, at a screenshot to frame again
    capture.py shoot [ref[/take] ...] stood at again, into target/
    capture.py sheet                  one page of every still, to choose from
    capture.py approve <ref>/<take>   this still, as it is now, for its slot
    capture.py publish [--write]      approved stills put where the site has them

A screenshot is kept in the game with Z and then Enter (`game/src/views.rs`), as
kbve.media.v1 under the site's content/media. Each shot plays from a save of
its own beside its still. shoot's --hour, --moon and --weather try a look,
written into that save's world: its still goes to trial/, never published. An
approval is of one still's bytes: shot again, it is to be approved again.
publish says what it would do until it is told --write.
"""
import argparse
import datetime
import hashlib
import html
import json
import os
import re
import shutil
import signal
import subprocess
import sys

import yaml

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
CAPTURES = os.environ.get("RENTEARTH_CAPTURES") or HERE
STILLS = os.environ.get("RENTEARTH_STILLS") or os.path.join(ROOT, "target", "rentearth-captures")
SITE = os.path.join(ROOT, "apps", "rentearth", "web", "astro")
SHOTS = os.path.join(SITE, "public", "shots")
FEATURES = os.path.join(SITE, "src", "content", "features")
MEDIA = os.environ.get("RENTEARTH_MEDIA") or os.path.join(SITE, "src", "content", "media")
ASSETS = os.environ.get("RENTEARTH_ASSETS") or os.path.join(ROOT, "apps", "rentearth", "game", "assets")
# media.rs reads the same two, in the same order.
SCENE = ["city/mega_city/city.json", "city/mega_city/scene.json"]
WEATHERS = ["fair", "broken", "overcast", "rain", "storm"]
GAME = ["apps/rentearth/game/src", "apps/rentearth/game/assets"]
SETTLES = 8
LONGEST = 300
FREE = {"width": 1920, "height": 1080}
DARK = 0.05


class Wrong(Exception):
    pass


def load(name, default):
    path = os.path.join(CAPTURES, name)
    try:
        with open(path) as f:
            return json.load(f)
    except FileNotFoundError:
        return default
    except ValueError as e:
        raise Wrong(f"{path}: {e}")


def save(name, what):
    path = os.path.join(CAPTURES, name)
    with open(path + ".part", "w") as f:
        json.dump(what, f, indent=2)
        f.write("\n")
    os.replace(path + ".part", path)


def slots():
    return {slot["name"]: slot for slot in load("slots.json", {"slots": []})["slots"]}


def still(name):
    return os.path.join(STILLS, name.replace("/", "--") + ".png")


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def git(*args):
    return subprocess.run(["git", "-C", ROOT, *args], capture_output=True, text=True, check=True).stdout.strip()


def behind(commit):
    """Commits to the game since `commit`, or None where it is not known here."""
    try:
        return int(git("rev-list", "--count", f"{commit}..HEAD", "--", *GAME))
    except subprocess.CalledProcessError:
        return None


def measure(path):
    out = subprocess.run(
        ["magick", "identify", "-format", "%w %h %[fx:mean]", path], capture_output=True, text=True, check=True
    ).stdout.split()
    return int(out[0]), int(out[1]), float(out[2])


def note(name):
    """What a still was taken of; the game's own has none."""
    try:
        with open(os.path.join(STILLS, name.replace("/", "--") + ".json")) as f:
            return json.load(f)
    except FileNotFoundError:
        return {}


def game(args):
    if args.bin:
        return os.path.abspath(args.bin)
    subprocess.run(["cargo", "build", "--locked", "-p", "rentearth", "--bin", "rentearth"], cwd=ROOT, check=True)
    target = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "target")
    return os.path.join(target, "debug", "rentearth")


def city():
    """The city as it is: its files' digests, or those an LFS pointer names."""
    whole = hashlib.sha256()
    for name in SCENE:
        try:
            with open(os.path.join(ASSETS, name), "rb") as f:
                data = f.read()
        except FileNotFoundError:
            return None
        pointer = data.startswith(b"version https://git-lfs") and re.search(rb"oid sha256:([0-9a-f]{64})", data)
        whole.update(pointer[1] if pointer else hashlib.sha256(data).hexdigest().encode())
    return whole.hexdigest()[:12]


def takes():
    """Every take of every screenshot, one flat record each."""
    found = []
    names = sorted(os.listdir(MEDIA)) if os.path.isdir(MEDIA) else []
    for name in (n for n in names if n.endswith(".mdx")):
        with open(os.path.join(MEDIA, name)) as f:
            fenced = re.match(r"---\n(.*?)\n---", f.read(), re.S)
        try:
            media = yaml.safe_load(fenced[1]) if fenced else None
            if not isinstance(media, dict) or media.get("kind") != "screenshot":
                raise Wrong(f"{name}: not a screenshot")
            if media["ref"] != name.removesuffix(".mdx"):
                raise Wrong(f"{name}: has ref {media['ref']}")
            shot = media["screenshot"]
            for take in shot["takes"]:
                moment = take["moment"]
                if moment["weather"] not in WEATHERS:
                    raise Wrong(f"{name}: no weather named {moment['weather']}")
                found.append(
                    {
                        "name": f"{media['ref']}/{take['name']}",
                        "slot": take.get("slot"),
                        "hour": float(moment["hour"]),
                        "weather": moment["weather"],
                        "alt": take.get("alt") or "",
                        "version": shot.get("place_version"),
                    }
                )
        except (yaml.YAMLError, KeyError, TypeError, ValueError) as e:
            raise Wrong(f"{name}: {type(e).__name__} {e}")
    return found


def chosen(names):
    every = takes()
    for name in names:
        if not any(take["name"] == name or take["name"].startswith(name + "/") for take in every):
            raise Wrong(f"no screenshot named {name}")
    return [t for t in every if not names or t["name"] in names or t["name"].split("/")[0] in names]


def environment(take, slot, path, save):
    # The game as it is, but for where its assets are and the save it plays.
    env = {k: v for k, v in os.environ.items() if not k.startswith("RENTEARTH_")}
    env.update(
        RENTEARTH_ASSETS=ASSETS,
        RENTEARTH_MEDIA=MEDIA,
        RENTEARTH_CAPTURES=CAPTURES,
        RENTEARTH_VIEW=take["name"],
        RENTEARTH_SHOT=path,
        RENTEARTH_SHOT_AT=str(SETTLES),
        RENTEARTH_CANVAS=f"{slot['width']}x{slot['height']}",
        RENTEARTH_SAVE=save,
    )
    return env


def world(tried):
    """The save's world (kbve.map.v1.WorldKept) a trial is shot in."""
    kept = {k: float(tried[k]) for k in ("hour", "moon") if tried.get(k) is not None}
    if tried.get("weather") is not None:
        kept["weather"] = "WEATHER_" + tried["weather"].upper()
    return kept


def fresh_save(folder, tried):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    kept = world(tried)
    if kept:
        with open(os.path.join(folder, "world.json"), "w") as f:
            json.dump(kept, f)
    return folder


def frame(args):
    if len(chosen([args.name])) == 0:
        raise Wrong(f"no screenshot named {args.name}")
    env = {k: v for k, v in os.environ.items() if not k.startswith("RENTEARTH_")}
    env.update(RENTEARTH_ASSETS=ASSETS, RENTEARTH_MEDIA=MEDIA, RENTEARTH_CAPTURES=CAPTURES)
    env.update(RENTEARTH_STILLS=STILLS, RENTEARTH_VIEW=args.name)
    return subprocess.run([game(args)], cwd=ROOT, env=env).returncode


def shoot(args):
    places = slots()
    given = {"hour": args.hour, "moon": args.moon, "weather": args.weather}
    tried = {k: v for k, v in given.items() if v is not None}
    again = []
    for take in chosen(args.names):
        if take["slot"] is not None and take["slot"] not in places:
            raise Wrong(f"{take['name']}: no slot named {take['slot']}")
        else:
            again.append(take)
    if not again:
        return 0
    binary = game(args)
    commit, dirty = git("rev-parse", "HEAD"), bool(git("status", "--porcelain", "--", *GAME))
    folder = os.path.join(STILLS, "trial") if tried else STILLS
    os.makedirs(folder, exist_ok=True)
    failed = 0
    for take in again:
        name, slot = take["name"], places.get(take["slot"], FREE)
        stem = os.path.join(folder, name.replace("/", "--"))
        path, part = stem + ".png", stem + ".part.png"
        if os.path.exists(part):
            os.remove(part)
        with open(stem + ".log", "w") as out:
            run = subprocess.Popen(
                [binary],
                cwd=ROOT,
                env=environment(take, slot, part, fresh_save(stem + ".save", tried)),
                stdout=out,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            try:
                run.wait(timeout=LONGEST)
            except subprocess.TimeoutExpired:
                os.killpg(run.pid, signal.SIGKILL)
                run.wait()
        if run.returncode != 0 or not os.path.isfile(part):
            print(f"{name}: no still (exit {run.returncode}); see {stem}.log", file=sys.stderr)
            failed += 1
            continue
        os.replace(part, path)
        with open(stem + ".json", "w") as f:
            json.dump({"commit": commit, "dirty": dirty, "sha256": sha(path)}, f)
        width, height, light = measure(path)
        said = [f"{name}: {width}x{height}"]
        said += ["DARK, look at it"] if light < DARK else []
        said += [f"a trial, {path}"] if tried else []
        said += [moved(take)] if moved(take) else []
        print("  ".join(said))
    return 1 if failed else 0


def moved(take):
    now = city()
    if take["version"] and now and take["version"] != now:
        return "the city has changed since this was framed, look at it"
    return None


def sheet(_):
    places, cells, approved = slots(), [], load("approved.json", {})
    for take in takes():
        name, path, slot = take["name"], still(take["name"]), take["slot"]
        if not os.path.isfile(path):
            continue
        up = os.path.join(SHOTS, places.get(slot, {}).get("file", ""))
        was = f'<img src="file://{html.escape(up)}">' if os.path.isfile(up) else ""
        words = [f"{name} &rarr; {slot or 'nowhere'}", f"{take['hour']:.1f}h {take['weather']}"]
        words += [moved(take)] if moved(take) else []
        is_up = approved.get(slot) == {"take": name, "sha256": sha(path)}
        words += ["approved" if is_up else "not approved"]
        alt = html.escape(take["alt"]) or "<b>alt not written</b>"
        cells.append(
            f'<figure><img src="file://{html.escape(path)}">{was}'
            f"<figcaption>{', '.join(words)}. Left: new. Right: on the site.<br>{alt}</figcaption></figure>"
        )
    os.makedirs(STILLS, exist_ok=True)
    path = os.path.join(STILLS, "sheet.html")
    with open(path, "w") as f:
        f.write(
            "<!doctype html><meta charset=utf-8><title>RentEarth stills</title><style>body{background:#111;color:#ddd;"
            "font:15px sans-serif}figure{margin:0 0 2rem}img{width:49%;vertical-align:top}</style>" + "".join(cells)
        )
    print(f"{len(cells)} stills: {path}")
    return 0


def approve(args):
    take = next((t for t in takes() if t["name"] == args.name), None)
    if take is None:
        raise Wrong(f"no take named {args.name}")
    if not take["slot"]:
        raise Wrong(f"{args.name} has no slot to go to")
    if not os.path.isfile(still(args.name)):
        raise Wrong(f"{args.name} has no still to approve")
    approved = load("approved.json", {})
    approved[take["slot"]] = {"take": args.name, "sha256": sha(still(args.name))}
    save("approved.json", approved)
    print(f"{args.name} is approved for {take['slot']}")
    return 0


def ready(name, approved, take, slot):
    """Why an approved still may not go up, or None."""
    if slot is None:
        return "its slot is gone"
    if take is None:
        return "no take named this"
    if take["slot"] != slot["name"]:
        return f"is for {take['slot']} since it was approved for {slot['name']}"
    if not take["alt"].strip():
        return "its alt is not written"
    path = still(name)
    if not os.path.isfile(path):
        return "its still is gone; shoot it again"
    if sha(path) != approved:
        return "shot again since it was approved"
    width, height, _ = measure(path)
    if (width, height) != (slot["width"], slot["height"]):
        return f"{width}x{height}, where {slot['name']} is {slot['width']}x{slot['height']}"
    return None


def publish(args):
    if shutil.which("magick") is None:
        raise Wrong("magick is not installed")
    places, up, failed = slots(), load("published.json", {}), 0
    every = {take["name"]: take for take in takes()}
    for where, approved in load("approved.json", {}).items():
        name, slot = approved["take"], places.get(where)
        why = ready(name, approved["sha256"], every.get(name), slot)
        if why:
            print(f"{name}: {why}", file=sys.stderr)
            failed += 1
            continue
        goes = os.path.join(SHOTS, slot["file"])
        print(f"{name} -> {os.path.relpath(goes, ROOT)}" + ("" if args.write else "  (not written)"))
        if not args.write:
            continue
        part = goes + ".part.jpg"
        subprocess.run(
            ["magick", still(name), "-strip", "-alpha", "off", "-quality", "86", part], check=True
        )
        os.replace(part, goes)
        taken = note(name)
        fresh = taken.get("sha256") == approved["sha256"]
        up[slot["name"]] = {
            "take": name,
            "commit": taken["commit"] if fresh else None,
            "dirty": taken["dirty"] if fresh else None,
            "published": datetime.date.today().isoformat(),
            "sha256": sha(goes),
        }
        save("published.json", up)
    if args.write:
        print("The site shows each take's own alt and line; commit its MDX and published.json with its picture.")
    return 1 if failed else 0


def referred():
    """The slots the site asks for, and the files it names past them."""
    asked, named = set(), set()
    for folder, _, files in os.walk(os.path.join(SITE, "src")):
        for name in files:
            if not name.endswith((".astro", ".css", ".ts", ".mdx")):
                continue
            with open(os.path.join(folder, name)) as f:
                text = f.read()
            if folder == FEATURES:
                fenced = re.match(r"---\n(.*?)\n---", text, re.S)
                asked.update(filter(None, [(yaml.safe_load(fenced[1]) if fenced else {}).get("slot")]))
            elif not name.endswith(".mdx"):
                asked.update(re.findall(r"\b(?:picture|address)\(\s*'([\w-]+)'", text))
                named.update(re.findall(r"/shots/([\w.-]+)", text))
    return asked, named


def status(_):
    up, places, wrong = load("published.json", {}), slots(), 0
    for name, slot in places.items():
        path, was = os.path.join(SHOTS, slot["file"]), up.get(name)
        if not os.path.isfile(path):
            wrong += 1
            said = "no such file on the site"
        elif was is None:
            said = "from before this was kept"
        elif was["sha256"] != sha(path):
            said = f"changed by hand since {was['take']} went up"
        elif not was["commit"]:
            said = f"{was['take']}, {was['published']}, its commit not known"
        else:
            count = behind(was["commit"])
            far = "commit not here" if count is None else f"{count} game commits behind"
            said = f"{was['take']}, {was['published']}, {far}" + (", uncommitted changes" if was["dirty"] else "")
        print(f"{name:8} {slot['file']:14} {said}")
    for take in takes():
        if take["slot"] and take["slot"] not in places:
            wrong += 1
            print(f"{take['name']}: no slot named {take['slot']}", file=sys.stderr)
        if not take["alt"].strip():
            print(f"{take['name']}: its alt is not written")
        if moved(take):
            print(f"{take['name']}: {moved(take)}")
    asked, named = referred()
    for name in sorted(asked - set(places)):
        wrong += 1
        print(f"the site asks for {name}, which is no slot", file=sys.stderr)
    for name in sorted(set(places) - asked):
        wrong += 1
        print(f"{name} is a slot the site does not show", file=sys.stderr)
    for name in sorted(named):
        wrong += 1
        print(f"the site names {name} itself; ask for its slot", file=sys.stderr)
    return 1 if wrong else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    does = parser.add_subparsers(required=True)
    does.add_parser("status").set_defaults(run=status)
    one = does.add_parser("shoot")
    one.add_argument("names", nargs="*")
    one.add_argument("--bin", help="a game already built")
    one.add_argument("--hour", type=float, help="try it at this hour")
    one.add_argument("--moon", type=float, help="try it with the moon this far round, 0 to 1")
    one.add_argument("--weather", choices=WEATHERS, help="try it in this weather")
    one.set_defaults(run=shoot)
    one = does.add_parser("frame")
    one.add_argument("name")
    one.add_argument("--bin", help="a game already built")
    one.set_defaults(run=frame)
    does.add_parser("sheet").set_defaults(run=sheet)
    one = does.add_parser("approve")
    one.add_argument("name")
    one.set_defaults(run=approve)
    one = does.add_parser("publish")
    one.add_argument("--write", action="store_true")
    one.set_defaults(run=publish)
    args = parser.parse_args()
    try:
        return args.run(args)
    except Wrong as e:
        print(e, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
