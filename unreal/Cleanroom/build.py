"""Builds the plugins in unreal/ inside the Cleanroom host project.

The host and the chosen plugins are copied to a stage per engine, so two
engines never share Intermediate and nothing is written beside the sources.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

HOST = Path(__file__).resolve().parent
UNREAL = HOST.parent
UPROJECT = "Cleanroom.uproject"
BUILT = {"Binaries", "Intermediate", "Saved", "DerivedDataCache"}
NOT_STAGED = BUILT | {".git", ".moon", "dist", "tests", "__pycache__"}
PLATFORMS = {"darwin": "Mac", "win32": "Win64"}


def plugin_names(unreal=UNREAL):
    return sorted(p.parent.name for p in unreal.glob("*/*.uplugin") if p.stem == p.parent.name)


def closure(names, unreal=UNREAL):
    """The named plugins and every plugin of this tree they declare."""
    known, found, queue = set(plugin_names(unreal)), set(), list(names)
    while queue:
        name = queue.pop()
        if name not in known:
            raise SystemExit(f"no plugin {name} in {unreal}")
        if name in found:
            continue
        found.add(name)
        uplugin = json.loads((unreal / name / f"{name}.uplugin").read_text("utf-8-sig"))
        queue += [p["Name"] for p in uplugin.get("Plugins", []) if p["Name"] in known]
    return sorted(found)


def engine_version(root):
    path = root / "Engine/Build/Build.version"
    if not path.is_file():
        return None
    version = json.loads(path.read_text("utf-8-sig"))
    return tuple(version[k] for k in ("MajorVersion", "MinorVersion", "PatchVersion"))


def engine_candidates(engine):
    if root := os.environ.get("KBVE_UE_ROOT"):
        yield Path(root)
    name = "UE_" + ".".join(engine.split(".")[:2])
    if sys.platform == "win32":
        yield from (Path(p) for p in (rf"C:\Program Files\Epic Games\{name}", r"C:\UnrealEngine", r"D:\UnrealEngine"))
    else:
        yield from (Path.home() / "Games" / name, Path("/Users/Shared/Epic Games") / name)


def find_engine(engine):
    want = tuple(int(n) for n in engine.split("."))
    looked = []
    for root in engine_candidates(engine):
        found = engine_version(root)
        if found and found[: len(want)] == want:
            return root, found
        looked.append(f"  {root}: {'.'.join(map(str, found)) if found else 'no engine'}")
    raise SystemExit(f"no Unreal {engine}; set KBVE_UE_ROOT. Looked in:\n" + "\n".join(looked))


def sync(src, dst, keep=BUILT):
    """Mirrors src to dst, keeping mtimes and what a build wrote in dst."""
    dst.mkdir(parents=True, exist_ok=True)
    wanted = {p.name: p for p in src.iterdir() if p.name not in NOT_STAGED}
    for old in dst.iterdir():
        if old.name not in wanted and old.name not in keep:
            shutil.rmtree(old) if old.is_dir() else old.unlink()
    for name, path in wanted.items():
        to = dst / name
        if path.is_dir():
            sync(path, to)
            continue
        a = path.stat()
        if not to.exists() or (a.st_size, a.st_mtime_ns) != (to.stat().st_size, to.stat().st_mtime_ns):
            shutil.copy2(path, to)


def stage(names, engine, to, unreal=UNREAL):
    sync(unreal / HOST.name, to, BUILT | {"Plugins"})
    plugins = to / "Plugins"
    plugins.mkdir(exist_ok=True)
    for old in plugins.iterdir():
        if old.name not in names:
            shutil.rmtree(old)
    for name in names:
        sync(unreal / name, plugins / name)
    project = json.loads((unreal / HOST.name / UPROJECT).read_text("utf-8"))
    project["EngineAssociation"] = engine
    project["Plugins"] = [p for p in project["Plugins"] if p["Name"] in names]
    (to / UPROJECT).write_text(json.dumps(project, indent="\t") + "\n", "utf-8")
    return to / UPROJECT


def build_command(root, uproject, target, config, platform, extra=()):
    scripts = root / "Engine/Build/BatchFiles"
    script = scripts / ("Build.bat" if sys.platform == "win32" else "Mac/Build.sh")
    name = "Cleanroom" + ("" if target == "Game" else target)
    return [str(script), name, platform, config, f"-Project={uproject}", "-WaitMutex", *extra]


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("plugins", nargs="*", help="default: every plugin")
    ap.add_argument("--engine", default=os.environ.get("KBVE_UE_VERSION", "5.8"))
    ap.add_argument("--target", default="Editor", choices=["Editor", "Game", "Server"])
    ap.add_argument("--config", default="Development")
    ap.add_argument("--stage", type=Path, help="default: dist/<engine>/<plugin or all>")
    ap.add_argument("--jobs", type=int, help="cap UBT's parallel actions")
    args, extra = ap.parse_known_args()

    if sys.platform not in PLATFORMS:
        raise SystemExit(f"no Unreal build on {sys.platform}")
    root, version = find_engine(args.engine)
    names = closure(args.plugins or plugin_names())
    to = args.stage or HOST / "dist" / args.engine / ("-".join(args.plugins) or "all")
    uproject = stage(names, "{}.{}".format(*version), to.resolve())
    if args.jobs:
        extra.append(f"-MaxParallelActions={args.jobs}")
    command = build_command(root, uproject, args.target, args.config, PLATFORMS[sys.platform], extra)
    print(f"Unreal {'.'.join(map(str, version))} at {root}: {', '.join(names)}", flush=True)
    return subprocess.run(command).returncode


if __name__ == "__main__":
    sys.exit(main())
