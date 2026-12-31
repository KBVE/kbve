"""Deletes the cargo target/ of each linked worktree whose work is on origin/dev
and that nothing uses. The worktree itself stays.

    targets.py [--apply]                  list, or delete
    targets.py install|remove|status      the daily run on this Mac
"""
import argparse
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "agentic"))
import claims  # noqa: E402

IDLE_DAYS = float(os.environ.get("RECLAIM_TARGET_IDLE_DAYS", "1"))
LABEL = "com.kbve.reclaim.targets"
# target/ is moved in here before it is deleted, so a build that starts meanwhile
# gets a fresh one. LIST names every file that was checked: only those are deleted,
# also by the run that finishes a stopped one. .gitignore covers target-*.
DOOMED = "target-reclaimed-"
LIST = "reclaim-files.json"

DEV = "refs/remotes/origin/dev"
LOCKS = {".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"}
PROFILE = {"build", "deps", "examples", "incremental", ".fingerprint"}
BUILT = {".d", ".rlib", ".rmeta", ".a", ".so", ".dylib", ".dSYM", ".dll", ".lib", ".exe", ".pdb", ".wasm"}
STAMPS = {"CACHEDIR.TAG", ".rustc_info.json", ".rustdoc_fingerprint.json", ".future-incompat-report.json"}


def git(tree, *args):
    # A caller's GIT_DIR or GIT_WORK_TREE would answer for another tree.
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")} | {"GIT_OPTIONAL_LOCKS": "0"}
    out = subprocess.run(["git", "-C", str(tree), *args], capture_output=True, text=True, env=env)
    return out.stdout if out.returncode == 0 else None


def linked(root):
    out = git(root, "worktree", "list", "--porcelain") or ""
    trees = [line[len("worktree "):] for line in out.splitlines() if line.startswith("worktree ")]
    return [Path(t) for t in trees[1:]]


def open_paths():
    """Every path a process has open or names; None unless both lists are whole."""
    lsof = subprocess.run(["lsof", "-nPw", "-Fpn"], capture_output=True, text=True)
    ps = subprocess.run(["ps", "-axo", "pid=,args="], capture_output=True, text=True)
    if lsof.returncode or ps.returncode:
        return None
    fields, rows = lsof.stdout.splitlines(), [line.split() for line in ps.stdout.splitlines()]
    me = str(os.getpid())
    if "p" + me not in fields or not any(row[:1] == [me] for row in rows):
        return None
    paths = {f[1:] for f in fields if f.startswith("n/")}
    return paths | {word for row in rows for word in row[1:] if word.startswith("/")}


def own_tree(tree, expected):
    """Whether the path is still a linked worktree, and not a link to some other checkout."""
    dirs = git(tree, "rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir")
    if os.path.realpath(tree) != str(tree) or dirs is None:
        return False
    top, own, common = dirs.splitlines()
    return top == str(tree) and own != common and Path(common) == expected


def in_use(tree, paths):
    at = str(tree)
    return any(p == at or p.startswith(at + "/") for p in paths)


def regular(path):
    return not path.is_symlink() and path.is_file()


def real_dir(path):
    return not path.is_symlink() and path.is_dir()


def is_profile(d):
    return any(regular(d / lock) for lock in LOCKS)


def cargo_unit(package):
    """build/<package>/<hash>/, cargo's layout since it dropped build/<package>-<hash>/."""
    units = list(package.iterdir())
    return bool(units) and all(
        re.fullmatch(r"[0-9a-f]{16}", unit.name) and real_dir(unit)
        and all(x.name in {"out", "fingerprint", "run"} and real_dir(x) for x in unit.iterdir())
        for unit in units
    )


def cargo_folder(folder):
    if folder.name not in PROFILE:
        return False
    for entry in folder.iterdir():
        if folder.name in {"deps", "examples"}:
            if not regular(entry) or not built(entry):
                return False
        else:
            pattern = r".+-[a-z0-9]{13}" if folder.name == "incremental" else r".+-[0-9a-f]{16}"
            if not real_dir(entry):
                return False
            if not re.fullmatch(pattern, entry.name) and not (folder.name == "build" and cargo_unit(entry)):
                return False
    return True


def built(e):
    """Whether cargo puts such an entry straight into a profile folder."""
    if e.is_dir() and not e.is_symlink():
        return cargo_folder(e)
    if not regular(e):
        return False
    if e.name in LOCKS or e.suffix in BUILT or e.name.endswith(".rcgu.o"):
        return True
    return not e.is_symlink() and not e.suffix and os.access(e, os.X_OK)


def strangers(target):
    """What cargo did not make: the art bakes keep Unreal exports in target/ too."""
    odd = []
    for e in sorted(target.iterdir()):
        inside = [] if e.is_symlink() or not e.is_dir() else sorted(e.iterdir())
        if e.is_symlink() or not e.is_dir():
            odd += [] if e.name in STAMPS and regular(e) else [e.name]
        elif is_profile(e):
            odd += [f"{e.name}/{x.name}" for x in inside if not built(x)]
        elif any(not x.is_symlink() and x.is_dir() and is_profile(x) for x in inside):
            for x in inside:
                if x.is_dir() and not x.is_symlink() and is_profile(x):
                    odd += [f"{e.name}/{x.name}/{y.name}" for y in sorted(x.iterdir()) if not built(y)]
                elif x.name not in STAMPS or not regular(x):
                    odd.append(f"{e.name}/{x.name}")
        elif inside or e.name not in {"tmp", "tests"}:
            odd.append(e.name)
    return odd


def last_build(target):
    """The newest change in the top three levels: cargo adds an entry there per build."""
    newest, level = target.stat().st_mtime, [target]
    for _ in range(3):
        below = []
        for d in level:
            for e in os.scandir(d):
                newest = max(newest, e.stat(follow_symlinks=False).st_mtime)
                if e.is_dir(follow_symlinks=False):
                    below.append(e.path)
        level = below
    return newest


def merged(tree):
    """By content, so a cherry-picked or squash-merged commit counts under its new hash.

    A pull request of several commits squashes into one whose patch matches none of them, so
    its worktree is kept.
    """
    ahead = git(tree, "cherry", DEV, "HEAD")
    # git cherry passes over merges, and one can hold work of its own.
    merges = git(tree, "rev-list", "--merges", f"{DEV}..HEAD")
    return ahead is not None and merges == "" and not any(line.startswith("+") for line in ahead.splitlines())


def claim_dir(common):
    return Path(os.environ.get("AGENTIC_STATE_DIR") or common / "agentic") / "claims"


def held(tree, common):
    """Who else claims or locks the worktree, or something in it."""
    who = claims.holders(str(tree), claim_dir(common), common, tree=True, but=os.getpid())
    return f"held: {who[0]}" if who else None


def keep(tree, paths, common):
    """Why this worktree's target/ stays, or None when it may go."""
    target = tree / "target"
    if not own_tree(tree, common):
        return "not a linked worktree of its own"
    # lsof spells such a path otherwise, so its use would not be seen.
    if not (str(tree).isascii() and str(tree).isprintable()):
        return "a path lsof does not print as it is"
    if target.is_symlink():
        return "target/ is a link"
    if paths is None:
        return "cannot read the running processes"
    if in_use(tree, paths):
        return "in use"
    if why := held(tree, common):
        return why
    if (time.time() - last_build(target)) / 86400 < IDLE_DAYS:
        return "built lately"
    if odd := strangers(target):
        return "holds more than builds: " + ", ".join(odd[:3])
    if git(tree, "status", "--porcelain", "--untracked-files=normal") != "":
        return "uncommitted edits"
    if git(tree, "ls-files", "target") != "":
        return "target/ holds tracked files"
    if not merged(tree):
        return "work not on origin/dev"
    return None


def files(target):
    """Every file under target/ by its path in there, with what changes when it is replaced or written to."""
    found = {}
    for base, dirs, names in os.walk(target, onerror=stop):
        for name in [*names, *(d for d in dirs if os.path.islink(os.path.join(base, d)))]:
            path = os.path.join(base, name)
            st = os.lstat(path)
            found[os.path.relpath(path, target)] = [st.st_ino, st.st_size, st.st_mtime_ns]
    return found


def stop(error):
    raise error


def listed(doomed):
    """The files a run had checked before it moved them here, or None if this is no such folder."""
    try:
        if not real_dir(doomed) or not regular(doomed / LIST) or {e.name for e in doomed.iterdir()} - {LIST, "target"}:
            return None
        known = json.loads((doomed / LIST).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return known if isinstance(known, dict) else None


def added(doomed):
    """What came to the folder, or changed in it, after the list was written."""
    known, target = listed(doomed), doomed / "target"
    if known is None:
        return ["no list of its own"]
    if not os.path.lexists(target):
        return []
    if not real_dir(target):
        return ["target"]
    return sorted(path for path, stamp in files(target).items() if known.get(path) != stamp)


def leftovers(tree):
    """What a run that was stopped had moved aside, and nothing that only has the name."""
    return [d for d in sorted(tree.glob(DOOMED + "*")) if listed(d) is not None]


def keep_leftover(tree, old, paths, common):
    if not own_tree(tree, common):
        return "not a linked worktree of its own"
    if paths is None or in_use(tree, paths):
        return "in use, or the running processes cannot be read"
    if why := held(tree, common):
        return why
    if old not in leftovers(tree) or git(tree, "ls-files", "--", old.name) != "":
        return "unverified or tracked leftover"
    if new := added(old):
        return "files added to a leftover: " + ", ".join(new[:3])
    return None


def empty(doomed):
    """Deletes what the list names, and the folders that leaves empty; returns why not all."""
    known, target = listed(doomed), doomed / "target"
    if known is None:
        return "no list of its own"
    for path, stamp in files(target).items() if real_dir(target) else ():
        if known.get(path) == stamp:
            os.unlink(target / path)
    if new := added(doomed):
        return "files added meanwhile: " + ", ".join(new[:3])
    if real_dir(target):
        for base, _, _ in os.walk(target, topdown=False, onerror=stop):
            os.rmdir(base)
    # Last, so that a stop before here leaves a folder the next run knows.
    (doomed / LIST).unlink()
    doomed.rmdir()
    return None


def size(path):
    out = subprocess.run(["du", "-sk", str(path)], capture_output=True, text=True).stdout
    return f"{int(out.split()[0]) / 1e6:.1f} GB" if out else "size unknown"


def say(line):
    print(line, flush=True)


def delete(tree, common):
    """Claims the worktree and looks again, as earlier deletions take minutes; returns why not."""
    directory = claim_dir(common)
    try:
        claims.claim(directory, str(tree), os.getpid(), note="reclaim", removing=common)
    except claims.Held as e:
        return f"held: {e}"
    try:
        if not own_tree(tree, common):
            return "not a linked worktree of its own"
        for old in leftovers(tree):
            big, paths = size(old), open_paths()
            if why := keep_leftover(tree, old, paths, common):
                return why
            say(f"  deleting {old} ({big}), left by a run that was stopped")
            if why := empty(old):
                return why
        target = tree / "target"
        if not os.path.lexists(target):
            return None
        # Both before the last look: they take long on a big folder, and a build could start.
        big, names = size(target), json.dumps(files(target))
        if why := keep(tree, open_paths(), common):
            return why
        say(f"  deleting {target} ({big})")
        doomed = Path(tempfile.mkdtemp(prefix=DOOMED, dir=tree))
        (doomed / LIST).write_text(names, encoding="utf-8")
        target.rename(doomed / "target")
        return empty(doomed)
    finally:
        claims.release(directory, str(tree), os.getpid())


def sweep(root, apply):
    directory = git(root, "rev-parse", "--path-format=absolute", "--git-common-dir")
    if not directory:
        print("cannot identify repository: nothing touched", file=sys.stderr)
        return 1
    common = Path(directory.rstrip("\n"))
    if git(root, "fetch", "-q", "origin", f"+refs/heads/dev:{DEV}") is None:
        print("cannot fetch origin/dev: nothing touched", file=sys.stderr)
        return 1
    paths = open_paths()
    if paths is None:
        print("cannot read the running processes: nothing touched", file=sys.stderr)
        return 1
    free = shutil.disk_usage(root).free
    say(time.strftime("%Y-%m-%d %H:%M") + (" delete" if apply else " dry run"))
    for tree in linked(root):
        if tree.is_symlink():
            say(f"  keep {tree} (a link)")
            continue
        target, old = tree / "target", leftovers(tree)
        there = os.path.lexists(target)
        if not there and not old:
            continue
        try:
            why = keep(tree, paths, common) if there else None
            if apply and (old or not why):
                why = delete(tree, common)
            elif not apply:
                for path in old:
                    if reason := keep_leftover(tree, path, paths, common):
                        say(f"  keep {path} ({reason})")
                    else:
                        say(f"  would delete {path} ({size(path)})")
                if there and not why:
                    say(f"  would delete {target} ({size(target)})")
        except OSError as e:
            why = str(e)
        if why:
            say(f"  keep {target} ({why})")
    if apply:
        say(f"  {(shutil.disk_usage(root).free - free) / 1e9:.0f} GB freed")
    return 0


def plist(root, log, path_env):
    return {
        "Label": LABEL,
        "ProgramArguments": ["/usr/bin/env", "python3", str(root / "tools/reclaim/targets.py"), "--apply"],
        "WorkingDirectory": str(root),
        "EnvironmentVariables": {"PATH": path_env},
        # Run at the next wake when the Mac slept through it.
        "StartCalendarInterval": {"Hour": 12, "Minute": 30},
        "ProcessType": "Background",
        "StandardOutPath": str(log),
        "StandardErrorPath": str(log),
    }


def launchd(action):
    domain = f"gui/{os.getuid()}"
    path = Path.home() / "Library/LaunchAgents" / f"{LABEL}.plist"
    log = Path.home() / ".local/state/kbve/reclaim-targets.log"

    def ctl(*args):
        return subprocess.run(["launchctl", *args], capture_output=True, text=True).returncode == 0

    if action == "status":
        loaded = ctl("print", f"{domain}/{LABEL}")
        print(f"{LABEL}: {'loaded' if loaded else 'not loaded'}; log {log}")
        return 0 if loaded else 1
    if action == "remove":
        ctl("bootout", f"{domain}/{LABEL}")
        path.unlink(missing_ok=True)
        return 0
    if git(ROOT, "rev-parse", "--git-dir") != git(ROOT, "rev-parse", "--git-common-dir"):
        print("install it from the main checkout: a linked worktree goes away", file=sys.stderr)
        return 1
    log.parent.mkdir(parents=True, exist_ok=True)
    path.parent.mkdir(parents=True, exist_ok=True)
    ctl("bootout", f"{domain}/{LABEL}")
    path.write_bytes(plistlib.dumps(plist(ROOT, log, os.environ.get("PATH", ""))))
    return 0 if ctl("bootstrap", domain, str(path)) else 1


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", nargs="?", choices=["install", "remove", "status"])
    p.add_argument("--apply", action="store_true")
    a = p.parse_args()
    os.chdir(ROOT)
    return launchd(a.action) if a.action else sweep(ROOT, a.apply)


if __name__ == "__main__":
    sys.exit(main())
