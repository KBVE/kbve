"""Take the files out of a Unity package, by the paths they had in its
project: a Fab pack sold for Unity is FBX and textures under the package's
wrapping, and the bake wants the FBX.

A .unitypackage is a gzipped tar of one folder per asset, named by its GUID:
`<guid>/asset` (the file), `<guid>/pathname` (where it was in the project)
and `<guid>/asset.meta` (Unity's import settings). Nothing is unpacked but
the files asked for, and a path that would land outside the folder given is
refused.

    python3 -I unitypackage.py <package> <out dir> [glob ...]

Each file lands at `<out dir>/<its path>` with the leading `Assets/<pack>/`
taken off; globs (fnmatch, on the project path) choose which, all by
default. `--list` prints the paths and sizes and writes nothing.
"""
import fnmatch
import os
import sys
import tarfile


def entries(package):
    """Each asset's project path and its tar member."""
    with tarfile.open(package, "r:gz") as tar:
        members = {m.name: m for m in tar.getmembers()}
        for name, member in members.items():
            if not name.endswith("/pathname"):
                continue
            guid = name.rsplit("/", 1)[0]
            asset = members.get(f"{guid}/asset")
            if asset is None or not asset.isfile():
                continue
            path = tar.extractfile(member).read().decode("utf-8").splitlines()[0].strip()
            yield path, asset


def short(path):
    """`Assets/SciFi Beast06 Bull/Mesh/x.fbx` as `Mesh/x.fbx`."""
    parts = path.split("/")
    return "/".join(parts[2:]) if len(parts) > 2 and parts[0] == "Assets" else path


def main(args):
    listing = "--list" in args
    args = [a for a in args if a != "--list"]
    package, out, *globs = args
    found = sorted(entries(package), key=lambda e: e[0])
    chosen = [(p, m) for p, m in found if not globs or any(fnmatch.fnmatch(p, g) for g in globs)]
    if listing:
        for path, member in chosen:
            print(f"{member.size:>12} {path}")
        return
    root = os.path.realpath(out)
    with tarfile.open(package, "r:gz") as tar:
        for path, member in chosen:
            target = os.path.realpath(os.path.join(root, short(path)))
            if not target.startswith(root + os.sep):
                sys.exit(f"unitypackage: {path} would land outside {out}")
            os.makedirs(os.path.dirname(target), exist_ok=True)
            with tar.extractfile(member) as src, open(target, "wb") as dst:
                while chunk := src.read(1 << 20):
                    dst.write(chunk)
            print("unitypackage:", short(path), member.size)


main(sys.argv[1:])
