"""Judges a task's commits: the diff guard, then that an added test fails on base."""

import contextlib
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

import guard
import harness
import triage

# A cold cargo build of the base comes out of this.
TIMEOUT = 5400

RUST_TEST = re.compile(
    r"#\[(?:tokio::)?test\b[^\]]*\]\s*(?:#\[[^\]]*\]\s*|//[^\n]*\n\s*)*"
    r"(?:pub\s+)?(?:async\s+)?fn\s+(\w+)"
)
JS_TEST = re.compile(r"\b(?:it|test)\s*\(\s*(['\"`])((?:\\.|(?!\1).)*)\1", re.S)
RUST_MOD = re.compile(
    r"^#\[cfg\(test\)\]\n(?:#\[[^\n]*\]\n)*(?:pub(?:\(\w+\))? )?mod \w+ \{\n", re.M
)
CARGO_LINE = re.compile(r"^test (\S+)(?: - should panic)? \.\.\. (ok|FAILED)$", re.M)


def raw(tree, *args):
    # Bytes, not text=True: that turns a lone CR into the start of a diff line.
    return subprocess.run(["git", *args], cwd=tree, check=False, capture_output=True)


def output(tree, *args):
    r = raw(tree, *args)
    if r.returncode != 0:
        raise RuntimeError(f"git {args[0]}: {r.stderr.decode(errors='replace').strip()}")
    return r.stdout.decode(errors="replace")


def diff(tree, base):
    # Spelled out, so no git config changes the shape the guard reads.
    return output(
        tree,
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--submodule=short",
        "--ignore-submodules=none",
        f"{base}..HEAD",
    )


def text_at(tree, rev, path):
    r = raw(tree, "show", f"{rev}:{path}")
    return r.stdout.decode(errors="replace") if r.returncode == 0 else ""


def test_names(path, text):
    if path.endswith(".rs"):
        return set(RUST_TEST.findall(text))
    return {re.sub(r"\\(.)", r"\1", m[1]) for m in JS_TEST.findall(text)}


def added_tests(tree, base, path):
    """By name, not by diff line: a hunk often starts inside the test before it."""
    return test_names(path, text_at(tree, "HEAD", path)) - test_names(
        path, text_at(tree, base, path)
    )


def test_block(text):
    """Where a Rust file's closing `mod tests` starts, or None if it has no such tail."""
    found = list(RUST_MOD.finditer(text))
    if len(found) != 1:
        return None
    lines = text[found[0].end() :].rstrip("\n").split("\n")
    tail = lines[-1] == "}" and all(not x or x[0].isspace() for x in lines[:-1])
    return found[0].start() if tail else None


def with_tests(base, head):
    """The base's Rust code under the head's tests, or None if they do not part."""
    at = test_block(head)
    if at is None:
        return None
    cut = test_block(base)
    if cut is None and RUST_MOD.search(base):
        return None
    code = base.rstrip("\n") + "\n\n" if cut is None else base[:cut]
    return code + head[at:]


def is_test_file(path):
    return bool(guard.TEST_PATH.search(path)) or path.endswith("/tests.rs")


def lay_tests(tree, base, paths, onto):
    """Writes the head's tests over a checkout of base, leaving the rest of it."""
    out = []
    for path in paths:
        head = text_at(tree, "HEAD", path)
        if is_test_file(path):
            text = head
        elif path.endswith(".rs") and test_names(path, head):
            text = with_tests(text_at(tree, base, path), head)
            if text is None:
                out.append(f"{path}: its tests cannot be told from its code")
                continue
        else:
            continue
        target = onto / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text)
    return out


def cargo(suite, tree, names, files, call):
    r = call([*suite["command"], "--", *sorted(names)])
    return r.returncode, {
        full: (full.rsplit("::")[-1], verdict == "ok")
        for full, verdict in CARGO_LINE.findall(r.stdout)
    }


def vitest(suite, tree, names, files, call):
    with tempfile.TemporaryDirectory() as tmp:
        report = Path(tmp) / "report.json"
        r = call(
            [
                *suite["command"],
                "--reporter=json",
                f"--outputFile={report}",
                *(str(tree / f) for f in sorted(files)),
            ]
        )
        try:
            ran = json.loads(report.read_text())["testResults"]
        except (OSError, ValueError, KeyError):
            ran = []
    return r.returncode, {
        t["fullName"]: (t["title"], t["status"] == "passed")
        for f in ran
        for t in f["assertionResults"]
        if t["status"] in ("passed", "failed")
    }


RUNNERS = {"cargo": cargo, "vitest": vitest}


def run_suite(suite, tree, names, files, timeout):
    """The exit code, and each test that ran as full name -> (name, passed)."""

    def call(argv):
        return subprocess.run(
            argv,
            cwd=tree,
            env=harness.check_env(tree),
            check=False,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            errors="replace",
            timeout=timeout,
        )

    if "setup" in suite and (r := call(suite["setup"])).returncode != 0:
        raise RuntimeError(f"{' '.join(suite['setup'])}: exit {r.returncode}")
    return RUNNERS[suite["runner"]](suite, tree, names, files, call)


@contextlib.contextmanager
def base_checkout(tree, base):
    parent = harness.worktrees()
    parent.mkdir(parents=True, exist_ok=True)
    at = Path(tempfile.mkdtemp(prefix="base-", dir=parent)).resolve()
    try:
        output(tree, "worktree", "add", "-q", "--detach", str(at), base)
        yield at
    finally:
        raw(tree, "worktree", "remove", "--force", str(at))
        shutil.rmtree(at, ignore_errors=True)
        raw(tree, "worktree", "prune")


def unproven(tree, base, entry, paths, timeout=TIMEOUT):
    """Why no added test is shown to fail on base and pass on the task, empty if one is."""
    out, plans = [], []
    for suite in entry["suites"]:
        mine = [p for p in paths if guard.within(p, suite["paths"])]
        named = {p: n for p in mine if (n := added_tests(tree, base, p))}
        if named:
            plans.append((suite, mine, named, set().union(*named.values())))
    if not plans:
        return ["adds no test the guard can name"]
    for suite, _, named, names in plans:
        code, ran = run_suite(suite, tree, names, named, timeout)
        passed = {name for name, ok in ran.values() if ok}
        out += [f"{n}: the added test does not pass" for n in sorted(names - passed)]
        if code != 0:
            out.append(f"{suite['runner']} exits {code} with the change")
    if out:
        return out
    with base_checkout(tree, base) as at:
        for _, mine, _, _ in plans:
            out += lay_tests(tree, base, mine, at)
        if out:
            return out
        for suite, _, named, names in plans:
            code, ran = run_suite(suite, at, names, named, timeout)
            if code != 0 and any(n in names and not ok for n, ok in ran.values()):
                return []
    return ["no added test runs and fails on base"]


def handled(tree, base, paths):
    """The paths whose text, before or after, deals in sign-in, secrets or money."""
    out = []
    for path in sorted(paths):
        found = (guard.sensitive(text_at(tree, rev, path)) for rev in (base, "HEAD"))
        if hit := next(filter(None, found), None):
            out.append(f"{path}: handles something sensitive ({hit})")
    return out


def findings(tree, base, entry, timeout=TIMEOUT):
    """Every reason the task at tree, branched from base, may not become a pull request."""
    tree = Path(tree)
    if entry is None:
        return ["the project is not in triage.toml"]
    if output(tree, "status", "--porcelain"):
        return ["the worktree has uncommitted changes"]
    change = diff(tree, base)
    # Nothing the guard refused is ever run.
    out = guard.findings(change, triage.allowed_paths(entry))
    out += handled(tree, base, {p for f in guard.files(change) for p in f.paths})
    if out:
        return out
    paths = sorted({p for f in guard.files(change) for p in f.paths if not f.deleted})
    try:
        return unproven(tree, base, entry, paths, timeout)
    except subprocess.TimeoutExpired:
        return [f"its tests ran past {timeout}s"]
    except (RuntimeError, OSError) as e:
        return [f"its tests could not be run: {e}"]
