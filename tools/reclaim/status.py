"""Tables every worktree by what it costs on disk and what it still holds, and
appends the snapshot to a history so growth can be traced to the tree it came
from. Nothing is removed; reclaim.sh does that, by the same rules.

    status.py [--json] [--no-history]
"""
import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import time

HISTORY = os.path.expanduser("~/.local/state/kbve/reclaim-status.jsonl")
IDLE_DAYS = int(os.environ.get("RECLAIM_IDLE_DAYS", "3"))
# A squash merge lands a pull request under its title and a trailing " (#N)".
SQUASHED = re.compile(r" \(#\d+\)$")


def git(tree, *args):
    out = subprocess.run(["git", "-C", tree, *args], capture_output=True, text=True)
    return out.stdout


def kib(path):
    if not os.path.exists(path):
        return 0
    out = subprocess.run(["du", "-sk", path], capture_output=True, text=True).stdout
    return int(out.split()[0]) if out else 0


def worktrees(root):
    trees = []
    for line in git(root, "worktree", "list", "--porcelain").splitlines():
        if line.startswith("worktree "):
            trees.append(line[len("worktree "):])
    return trees


def landed_subjects(root):
    """What origin/dev holds, by subject, each as it landed and without its " (#N)"."""
    subjects = git(root, "log", "origin/dev", "--format=%s", "-n", "5000").splitlines()
    return set(subjects) | {SQUASHED.sub("", s) for s in subjects}


# A build or a session with its shell inside a tree is the one thing that
# makes deleting its target unsafe, so the live ones are read off the
# process table rather than guessed from mtimes.
def busy_paths():
    paths = set()
    lsof = subprocess.run(["lsof", "-d", "cwd", "-Fn"], capture_output=True, text=True).stdout
    paths.update(line[1:] for line in lsof.splitlines() if line.startswith("n"))
    ps = subprocess.run(["ps", "-axo", "args="], capture_output=True, text=True).stdout
    for args in ps.splitlines():
        if "rustc" in args or "cargo" in args:
            paths.update(word for word in args.split() if word.startswith("/"))
    return paths


def newest_build(target):
    newest = 0
    for sub in ("debug", "release", "soak"):
        for base in (target, *(os.path.join(target, t) for t in _dirs(target))):
            deps = os.path.join(base, sub, "deps")
            if os.path.isdir(deps):
                newest = max(newest, os.stat(deps).st_mtime)
    return newest


def _dirs(path):
    try:
        return [e.name for e in os.scandir(path) if e.is_dir() and "-" in e.name]
    except FileNotFoundError:
        return []


def inspect(tree, landed, busy, now):
    last_commit = int(git(tree, "log", "-1", "--format=%ct") or 0)
    gitdir = git(tree, "rev-parse", "--absolute-git-dir").strip()
    touched = max(last_commit, os.stat(os.path.join(gitdir, "HEAD")).st_mtime if gitdir else 0)
    edits = [l for l in git(tree, "status", "--porcelain").splitlines() if "node_modules" not in l]
    subjects = git(tree, "log", "--format=%s", "origin/dev..HEAD").splitlines()
    unlanded = [s for s in subjects if s not in landed]
    target = os.path.join(tree, "target")
    built = newest_build(target)
    live = any(p == tree or p.startswith(tree + "/") for p in busy)
    idle = max(0.0, (now - max(touched, built)) / 86400)

    if live:
        verdict = "busy"
    elif idle < IDLE_DAYS:
        verdict = "recent"
    elif edits:
        verdict = "keep: edits"
    elif unlanded:
        verdict = "keep: unlanded"
    else:
        verdict = "drop tree"
    target_kib = kib(target)
    if verdict.startswith("keep") and target_kib and (now - built) / 86400 >= IDLE_DAYS:
        verdict += ", drop target"

    return {
        "tree": tree,
        "kib": kib(tree),
        "target_kib": target_kib,
        "idle_days": round(idle, 1),
        "edits": len(edits),
        "unlanded": len(unlanded),
        "verdict": verdict,
    }


def gib(k):
    return f"{k / 1048576:6.1f}G"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--no-history", action="store_true")
    args = parser.parse_args()

    root = git(".", "rev-parse", "--show-toplevel").strip()
    subprocess.run(["git", "-C", root, "fetch", "-q", "origin", "dev"])
    landed = landed_subjects(root)
    busy = busy_paths()
    now = time.time()
    rows = [inspect(t, landed, busy, now) for t in worktrees(root) if os.path.isdir(t)]
    # Agent worktrees live under the main tree's .claude/, so du counts them
    # twice unless the main tree gives their share back.
    for r in rows:
        nested = [o["kib"] for o in rows if o is not r and o["tree"].startswith(r["tree"] + "/")]
        r["kib"] -= sum(nested)
    rows.sort(key=lambda r: r["kib"], reverse=True)
    disk = shutil.disk_usage(os.path.expanduser("~"))
    snapshot = {
        "at": datetime.datetime.now().astimezone().isoformat(timespec="seconds"),
        "free_kib": disk.free // 1024,
        "used_kib": disk.used // 1024,
        "trees": rows,
    }

    if not args.no_history:
        os.makedirs(os.path.dirname(HISTORY), exist_ok=True)
        with open(HISTORY, "a") as history:
            history.write(json.dumps(snapshot) + "\n")

    if args.json:
        print(json.dumps(snapshot, indent=2))
        return

    home = os.path.expanduser("~")
    print(f"{'size':>7} {'target':>7} {'idle':>6}  {'verdict':<28} tree")
    for r in rows:
        print(
            f"{gib(r['kib'])} {gib(r['target_kib'])} {r['idle_days']:5.1f}d  "
            f"{r['verdict']:<28} {r['tree'].replace(home, '~')}"
        )
    total = sum(r["kib"] for r in rows)
    print(f"\n{len(rows)} worktrees, {gib(total).strip()} in all; {gib(snapshot['free_kib']).strip()} free")
    print(f"history: {HISTORY.replace(home, '~')}")


if __name__ == "__main__":
    main()
