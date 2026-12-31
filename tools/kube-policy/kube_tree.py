"""Where the kube tree is, and what a check does when this checkout lacks it.

The kube manifests are not in this repository (apps/kube is an older copy of a
different layout). The checks read them from KUBE_POLICY_DIR, a path inside the
selected workspace that defaults to kube. KUBE_POLICY_WORKSPACE explicitly selects
a separate local root; without it the workspace is this checkout. A check whose
default checkout tree is missing says SKIP
and passes, so the tests that need no tree keep running; a tree named on purpose,
by the variable or by an argument, that is missing is an error.
"""
import os
import sys
from pathlib import Path

ENV = "KUBE_POLICY_DIR"
_given = Path(os.environ.get(ENV) or "kube")
if _given.is_absolute() or ".." in _given.parts:
    sys.exit(f"{ENV} is a path inside the repository, not {_given}")
NAME = _given.as_posix()
CHECKOUT = Path(__file__).resolve().parents[2]
EXTERNAL = "KUBE_POLICY_WORKSPACE" in os.environ
ROOT = CHECKOUT
if EXTERNAL:
    value = os.environ["KUBE_POLICY_WORKSPACE"]
    given = Path(value)
    if (not value or not given.is_absolute() or ".." in given.parts
            or any(c in value for c in "\r\n")
            or not given.is_dir() or given.is_symlink()):
        sys.exit("KUBE_POLICY_WORKSPACE must be an existing absolute local directory, without .. or symlinks")
    ROOT = given.resolve()
    if given != ROOT:
        sys.exit("KUBE_POLICY_WORKSPACE must not use a symlink alias")
    if ROOT == Path(ROOT.anchor) or ROOT.is_relative_to(CHECKOUT) or CHECKOUT.is_relative_to(ROOT):
        sys.exit("KUBE_POLICY_WORKSPACE must be separate from the GitHub checkout and not a filesystem root")


def bounded(path):
    """Bound external reads, including symlinks, without changing checkout-only checks."""
    path = Path(path)
    if EXTERNAL:
        if not path.resolve().is_relative_to(ROOT):
            sys.exit("kube-policy path escapes KUBE_POLICY_WORKSPACE")
        if path.is_dir():
            for entry in path.rglob("*"):
                if entry.is_symlink() and not entry.resolve().is_relative_to(ROOT):
                    sys.exit("kube-policy symlink escapes KUBE_POLICY_WORKSPACE")
    return path


def path(name=NAME):
    if not EXTERNAL:
        return Path(name)
    name = Path(name)
    if name.is_absolute() or ".." in name.parts:
        sys.exit("kube-policy tree arguments must be relative to KUBE_POLICY_WORKSPACE, without ..")
    return bounded(ROOT / name)


def skip(check, path, asked=False):
    """The exit status of a check whose tree is missing: 0 after a SKIP line, 1 if the tree was named."""
    if asked or os.environ.get(ENV) or EXTERNAL:
        print(f"{check}: {path} does not exist", file=sys.stderr)
        return 1
    print(f"SKIP {check}: {path} does not exist in this checkout; set {ENV} to check another tree")
    return 0


if __name__ == "__main__":
    print(path())
