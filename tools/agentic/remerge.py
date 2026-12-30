"""Merge dev into a PR branch, regenerating generated files that conflict.

Any conflict outside GENERATED is left for the branch's worker: the merge is
aborted and the paths are printed. Usage: remerge.py <branch> [--dry-run]
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASE = "dev"
DESCRIPTOR = "crates/kbve-proto/src/descriptor.binpb"
REGISTRY_PREFIX = "crates/kbve-registry/data/"
REGISTRY_FILES = ("crates/kbve-registry/src/item.rs",)
NODE_MODULES = ("node_modules",)
# A cargo target of its own: a shared one is poisoned by worktree paths.
TARGET = Path.home() / ".cache" / "kbve" / "remerge-target"

# The same command as moon run kbve-proto:descriptor.
BUF = [
    "node_modules/.bin/buf", "build", "schemas/proto",
    "--exclude-path", "schemas/proto/meme",
    "--exclude-path", "schemas/proto/kbve/common.proto",
    "--exclude-source-info", "-o", DESCRIPTOR,
]
REGISTRY_GEN = ["cargo", "run", "-q", "-p", "kbve-registry", "--bin", "registry-gen", "--", "."]


def is_registry(path):
    return (path.startswith(REGISTRY_PREFIX) and path.endswith(".binpb")) or path in REGISTRY_FILES


def plan(conflicts):
    """The regenerations a set of conflicted paths needs, or the paths no regeneration fixes."""
    others = [p for p in conflicts if p != DESCRIPTOR and not is_registry(p)]
    if others:
        return None, others
    steps = []
    # The registry reads rows through the descriptor, so a registry conflict rebuilds both.
    if DESCRIPTOR in conflicts or any(is_registry(p) for p in conflicts):
        steps.append("descriptor")
    if any(is_registry(p) for p in conflicts):
        steps.append("registry")
    return steps, []


def git(*args, cwd, check=True, env=None):
    # Game assets stay LFS pointers: their store is private (see AGENTS.md).
    env = dict(os.environ if env is None else env, GIT_LFS_SKIP_SMUDGE="1")
    return subprocess.run(
        ["git", *args], cwd=cwd, check=check, text=True, capture_output=True, env=env
    )


def regenerate(steps, wt):
    for d in NODE_MODULES:
        link = wt / d
        if not link.exists() and (ROOT / d).exists():
            link.symlink_to(ROOT / d)
    try:
        if "descriptor" in steps:
            subprocess.run(BUF, cwd=wt, check=True, capture_output=True, text=True)
        if "registry" in steps:
            env = dict(os.environ, CARGO_TARGET_DIR=str(TARGET))
            subprocess.run(REGISTRY_GEN, cwd=wt, check=True, env=env)
    finally:
        for d in NODE_MODULES:
            link = wt / d
            if link.is_symlink():
                link.unlink()


def remerge(branch, dry_run=False):
    git("fetch", "-q", "origin", BASE, branch, cwd=ROOT)
    tmp = Path(tempfile.mkdtemp(prefix="remerge-"))
    wt = tmp / "wt"
    git("worktree", "add", "-q", "--detach", str(wt), f"origin/{branch}", cwd=ROOT)
    try:
        if git("merge-base", "--is-ancestor", f"origin/{BASE}", "HEAD", cwd=wt, check=False).returncode == 0:
            print(f"{branch}: already contains {BASE}")
            return 0
        merged = git("merge", "--no-edit", f"origin/{BASE}", cwd=wt, check=False)
        conflicts = git("diff", "--name-only", "--diff-filter=U", cwd=wt).stdout.split()
        if merged.returncode != 0 and not conflicts:
            print(f"{branch}: merge failed: {merged.stderr.strip()[:300]}", file=sys.stderr)
            return 1
        steps, others = plan(conflicts)
        if others:
            git("merge", "--abort", cwd=wt, check=False)
            print(f"{branch}: conflicts its worker resolves: {', '.join(others)}")
            return 2
        if steps:
            print(f"{branch}: regenerating {' and '.join(steps)} for {', '.join(conflicts)}")
            regenerate(steps, wt)
            changed = git("status", "--porcelain", cwd=wt).stdout.splitlines()
            paths = [line[3:] for line in changed if line[3:] == DESCRIPTOR or is_registry(line[3:])]
            git("add", "--", *paths, cwd=wt)
            left = git("diff", "--name-only", "--diff-filter=U", cwd=wt).stdout.split()
            if left:
                print(f"{branch}: still conflicted after regenerating: {', '.join(left)}", file=sys.stderr)
                return 1
            git("commit", "--no-edit", cwd=wt, env=dict(os.environ, GIT_EDITOR="true"))
        head = git("rev-parse", "--short=9", "HEAD", cwd=wt).stdout.strip()
        if dry_run:
            print(f"{branch}: merged as {head}, not pushed (--dry-run)")
            return 0
        pushed = git("push", "-q", "origin", f"HEAD:refs/heads/{branch}", cwd=wt, check=False)
        if pushed.returncode != 0:
            print(f"{branch}: push refused, the branch moved or is protected: {pushed.stderr.strip()[:200]}", file=sys.stderr)
            return 1
        print(f"{branch}: pushed {head}")
        return 0
    finally:
        git("worktree", "remove", "--force", str(wt), cwd=ROOT, check=False)
        shutil.rmtree(tmp, ignore_errors=True)


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("branch")
    p.add_argument("--dry-run", action="store_true", help="merge and regenerate, do not push")
    a = p.parse_args()
    if not a.branch.startswith("trunk/"):
        sys.exit(f"remerge: {a.branch} is not a task branch")
    sys.exit(remerge(a.branch, a.dry_run))


if __name__ == "__main__":
    main()
