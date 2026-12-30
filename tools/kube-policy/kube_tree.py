"""Where the kube tree is, and what a check does when this checkout lacks it.

The kube manifests are not in this repository (apps/kube is an older copy of a
different layout). The checks read them from KUBE_POLICY_DIR, a path inside the
repository that defaults to kube. A check whose default tree is missing says SKIP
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


def skip(check, path, asked=False):
    """The exit status of a check whose tree is missing: 0 after a SKIP line, 1 if the tree was named."""
    if asked or os.environ.get(ENV):
        print(f"{check}: {path} does not exist", file=sys.stderr)
        return 1
    print(f"SKIP {check}: {path} does not exist in this checkout; set {ENV} to check another tree")
    return 0
