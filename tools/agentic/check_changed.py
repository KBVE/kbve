#!/usr/bin/env python3
"""Runs the checks of everything this checkout changed, before its pull request.

Changed files are found here and handed to moon, because moon turns its own
affected detection off in a shallow clone. What a lockfile reaches comes from
reach.py, and files a fresh worktree lacks from needs.py. Shared code also breaks
its dependents: `moon query projects --affected --downstream deep` names those.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

import claims
import needs
import reach
from moon_env import without_moon

CHECK = re.compile(
    r"(^|-)(test|tests|unit|lint|fmt|clippy|check|typecheck|verify)(-|$)"
)
# Need a browser, a device or a running server; named, not run.
MANUAL = re.compile(r"(^|-)(e2e|playthrough|soak|bench)(-|$)")
MIGRATIONS = re.compile(r"^schemas/sql/dbmate/(migrations|migration-tests)/.+\.sql$")
SQL = "schemas/sql/"
# Diffs of a generated file. Elsewhere a `sync` task writes or releases.
DIFFS = ("sql:advisor-sync", "sql:drift-sync")
REPLICA = ("sql:test-changed", "sql:mirror-check")
TARGET = "agentic:check-changed"
CARGO = ("Cargo.lock", "Cargo.toml")
PINS = (".prototools", "rust-toolchain.toml", "uv.toml")
GOVERNING = (reach.PNPM_LOCK, reach.PNPM_WORKSPACE, *CARGO, *PINS)
WEB = {"node", "pnpm", "javascript"}
# Hours of bevy each. A change to CARGO alone reaches both, so they are left to
# the pipeline unless --games asks for them here.
GAMES = {"rareicon", "rentearth"}
# Moon has one report a checkout and no option to move it, so runs take turns.
REPORT = Path(".moon/cache/runReport.json")
TURN = Path(".moon/cache/check-changed")
PASSED = ("passed", "cached", "cached-from-remote")


def git(*args):
    return subprocess.run(
        ["git", *args], check=True, capture_output=True, text=True
    ).stdout


def checkout(path):
    found = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        cwd=path,
        capture_output=True,
        text=True,
    )
    return Path(found.stdout.strip()).resolve() if found.returncode == 0 else None


def called_from(env, cwd):
    """Where the caller stood. Moon starts the task elsewhere and names the
    place, but a MOON_WORKING_DIR of any other task is an inherited one."""
    if env.get("MOON_TARGET") == TARGET and env.get("MOON_WORKING_DIR"):
        return env["MOON_WORKING_DIR"]
    return cwd


def wrong_tree(env, cwd, own):
    """Why this run would test another checkout than its caller's, or None."""
    caller = called_from(env, cwd)
    theirs = checkout(caller)
    if theirs == own:
        return None
    return (
        f"REFUSED: called from {caller} (checkout {theirs or 'none'}), but this would "
        f"test {own}. Nothing was checked.\n"
        "An inherited MOON_WORKSPACE_ROOT does this. In the checkout to test, run:\n"
        f"  env -u MOON_WORKSPACE_ROOT moon run {TARGET}"
    )


def changed_files(base):
    since = git("merge-base", base, "HEAD").strip()
    listed = git("diff", "--name-only", since) + git(
        "ls-files", "--others", "--exclude-standard"
    )
    return sorted(set(listed.splitlines()))


def pick(tasks, files):
    """(to run, left to a person) as moon targets, from `moon query tasks` output."""
    run, manual = [], []
    for project, found in sorted(tasks.items()):
        for name, task in sorted(found.items()):
            if (task.get("options") or {}).get("runInCI") is False:
                continue
            if MANUAL.search(name):
                manual.append(f"{project}:{name}")
            elif CHECK.search(name) or f"{project}:{name}" in DIFFS:
                run.append(f"{project}:{name}")
    if any(MIGRATIONS.match(f) for f in files):
        run.append("sql:test-changed")
    elif any(f.startswith(SQL + "schema/") for f in files):
        run.append("sql:mirror-check")
    return run, manual


def named(tasks):
    return {f"{p}:{n}": t for p, found in tasks.items() for n, t in found.items()}


def crates_of(target, task, own):
    """The cargo packages a task builds; `own` is {project: package in its directory}."""
    args = task.get("args") or []
    if task.get("command") != "cargo" and "rust" not in (task.get("toolchains") or []):
        return set()
    if "--manifest-path" in args or args[:1] == ["fmt"]:
        return set()
    words = " ".join([*args, task.get("script") or ""])
    chosen = set(re.findall(r"(?:^|\s)(?:-p|--package)[ =](\S+)", words))
    return chosen or {own[p] for p in [target.partition(":")[0]] if p in own}


def runs_cargo(task):
    """Whether it calls cargo itself, in the workspace or on a manifest outside it."""
    script = task.get("script") or ""
    return task.get("command") == "cargo" or bool(re.search(r"\bcargo\b", script))


class Reach:
    """The projects, crates and tools that changed lockfiles and pins reach."""

    def __init__(self, old, new, files, members):
        """`old` and `new` read a path, or give None; `members` is {crate: manifest}."""
        self.web, self.crates, self.tools = set(), set(), set()
        self.notes, self.placed = [], set()

        def both(path):
            texts = old(path), new(path)
            if None in texts:
                raise ValueError("new or gone")
            return texts

        def pnpm_workspace():
            return reach.pnpm_workspace(
                *both(reach.PNPM_WORKSPACE), reach.PNPM_LOCK in files
            )

        def cargo():
            seeds = set()
            if "Cargo.toml" in files:
                changed = reach.cargo_root(*both("Cargo.toml"))
                if changed is reach.ALL:
                    return set(members)
                seeds = {c for c, m in members.items() if reach.inherits(m, changed)}
            lock = new("Cargo.lock")
            before = old("Cargo.lock") if "Cargo.lock" in files else lock
            return reach.cargo_lock(before, lock, seeds)

        if reach.PNPM_LOCK in files:
            found = self.read(
                reach.PNPM_LOCK, lambda: reach.pnpm_lock(*both(reach.PNPM_LOCK)), reach.ALL
            )
            self.add_web(reach.PNPM_LOCK, found)
        if reach.PNPM_WORKSPACE in files:
            found = self.read(reach.PNPM_WORKSPACE, pnpm_workspace, reach.ALL)
            self.add_web(reach.PNPM_WORKSPACE, found)
        placed = [f for f in CARGO if f in files]
        if placed:
            path = " and ".join(placed)
            self.add_crates(path, self.read(path, cargo, set(members)))
            self.placed.update(placed)
        if ".prototools" in files:
            self.tools = self.read(
                ".prototools", lambda: reach.tools(*both(".prototools")), set(reach.TOOLS)
            )
            if self.tools & {"node", "pnpm"}:
                self.add_web(".prototools", reach.ALL)
            if "rust" in self.tools:
                self.add_crates(".prototools", set(members))
        if "rust-toolchain.toml" in files:
            self.tools = self.tools | {"rust"}
            self.add_crates("rust-toolchain.toml", set(members))
        if "uv.toml" in files:
            self.tools = self.tools | {"uv"}

    def read(self, path, compare, everything):
        """What `compare` finds, or `everything` on any error: a file it cannot
        read must not end the run, nor pass for unchanged."""
        try:
            return compare()
        except Exception as e:
            self.notes.append(
                f"{path} could not be compared, so all it can reach is checked: "
                f"{type(e).__name__}: {e}"
            )
            return everything

    def add_web(self, path, found):
        self.web = reach.ALL if reach.ALL in (found, self.web) else self.web | found
        self.note(path, ["every web project"] if found is reach.ALL else found)

    def add_crates(self, path, found):
        self.crates = self.crates | found
        self.note(path, found if len(found) < 30 else [f"{len(found)} crates"])

    def note(self, path, found):
        self.notes.append(f"{path} reaches: {' '.join(sorted(found)) or 'nothing by itself'}")

    def tasks(self, every, sources, own):
        """Targets it reaches; `sources` is {project: directory}."""
        return {
            target
            for target, task in every.items()
            if self.hits(target, task, sources, own)
        }

    def hits(self, target, task, sources, own):
        chains = set(task.get("toolchains") or [])
        if crates_of(target, task, own) & self.crates:
            return True
        if "rust" in self.tools and runs_cargo(task):
            return True
        if task.get("command") in ("uv", "uvx") and "uv" in self.tools:
            return True
        if "deno" in chains & self.tools:
            return True
        if not chains & WEB:
            return False
        return self.web is reach.ALL or sources.get(target.partition(":")[0]) in self.web


def choose(tasks, plain, every, reached, own, games):
    """(chosen tasks by project, those a lockfile reaches, left to the pipeline).

    `tasks` is moon's answer to every changed file, `plain` its answer without the
    files `reached` has placed, which moon gives to more tasks than they reach."""
    chosen, left = set(named(plain)), []
    chosen |= {t for t, task in named(tasks).items() if not crates_of(t, task, own)}
    fresh = chosen & reached
    for target in sorted(reached - chosen):
        if not games and crates_of(target, every[target], own) & GAMES:
            left.append(target)
        else:
            fresh.add(target)
    out = {}
    for target in chosen | fresh:
        project, _, name = target.partition(":")
        out.setdefault(project, {})[name] = every[target]
    return out, fresh, left


def stages(run, every, own, fresh):
    """The checks in the order they run, short ones first, as (targets, fresh).
    The replica is last and alone: it holds two x86 databases in memory."""

    def cost(target):
        if target in REPLICA:
            return 3
        task = every.get(target, {})
        if crates_of(target, task, own) & GAMES:
            return 2
        args = task.get("args") or []
        return int(task.get("command") == "cargo" and args[:1] != ["fmt"])

    grouped = {}
    for target in run:
        grouped.setdefault((cost(target), target in fresh), []).append(target)
    return [(grouped[key], key[1]) for key in sorted(grouped)]


def outcome(targets, code, actions):
    """(failed, never run) of one stage; `actions` is moon's run report, or None."""
    if actions is None:
        return ([f"one of {' '.join(targets)}"] if code else []), []
    ended, failed = {}, []
    for action in actions:
        label = action["label"]
        task = re.fullmatch(r"Run\w*Task\((.+)\)", label)
        status = action["status"]
        ended[task[1] if task else label] = status
        if status not in (*PASSED, "skipped") and not action.get("allowFailure"):
            failed.append(task[1] if task else label)
    unrun = [t for t in targets if ended.get(t, "skipped") == "skipped"]
    if code and not failed and not unrun:
        failed = [f"one of {' '.join(targets)}"]
    return failed, unrun


def run_stage(targets, fresh, top, env):
    report = top / REPORT
    report.unlink(missing_ok=True)
    # moon's hash of a task holds no lockfile it does not name, so an old result
    # would answer for a new dependency.
    cache = ["--cache", "write"] if fresh else []
    keep_on = ["--on-failure", "continue", "--upstream", "deep"]
    ran = subprocess.run(["moon", "exec", *cache, *keep_on, *targets], cwd=top, env=env)
    try:
        actions = json.loads(report.read_text())["actions"]
    except (FileNotFoundError, ValueError):
        # None written, or a plain `moon run` in this checkout is at the same file.
        actions = None
    return outcome(targets, ran.returncode, actions)


def query(what, top, env, files=None):
    affected = ["--affected"] if files is not None else []
    found = subprocess.run(
        ["moon", "query", what, *affected],
        input="\n".join(files or []) + "\n",
        cwd=top,
        env=env,
        capture_output=True,
        text=True,
    )
    if found.returncode:
        print(found.stderr or found.stdout, file=sys.stderr)
        sys.exit(found.returncode)
    return json.loads(found.stdout)[what]


def package_of(manifest):
    return manifest.get("package", {}).get("name")


def crates(top):
    """{crate: manifest} of every Cargo.toml here but the root's, which names no crate."""
    listed = git("ls-files", "--cached", "--others", "--exclude-standard", "*Cargo.toml")
    found = [
        tomllib.loads((top / path).read_text())
        for path in listed.splitlines()
        if path != "Cargo.toml" and (top / path).is_file()
    ]
    return {package_of(m): m for m in found if package_of(m)}


def plan(top, env, files, base, games):
    """(chosen tasks, every task known, {project: crate}, fresh, left, notes)."""
    since = git("merge-base", base, "HEAD").strip()

    def old(path):
        shown = subprocess.run(
            ["git", "show", f"{since}:{path}"], capture_output=True, text=True
        )
        return shown.stdout if shown.returncode == 0 else None

    def new(path):
        return (top / path).read_text() if (top / path).is_file() else None

    tasks = query("tasks", top, env, files)
    governing = [f for f in files if f in GOVERNING]
    if not governing:
        return tasks, named(tasks), {}, set(), [], []
    found = Reach(old, new, governing, crates(top))
    every = named(query("tasks", top, env))
    sources = {p["id"]: p["source"] for p in query("projects", top, env)}
    own = {}
    for project, source in sources.items():
        manifest = new(f"{source}/Cargo.toml")
        name = package_of(tomllib.loads(manifest)) if manifest else None
        if name:
            own[project] = name
    rest = [f for f in files if f not in found.placed]
    plain = tasks if not found.placed else query("tasks", top, env, rest) if rest else {}
    reached = {
        t
        for t in found.tasks(every, sources, own)
        if (every[t].get("options") or {}).get("runInCI") is not False
        and CHECK.search(t.partition(":")[2])
    }
    chosen, fresh, left = choose(
        tasks, plain, every, reached, own, games or not found.placed
    )
    return chosen, every, own, fresh, left, found.notes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="origin/dev")
    parser.add_argument("--list", action="store_true", help="name the checks only")
    parser.add_argument(
        "--games",
        action="store_true",
        help="also run the game checks that only a lockfile reaches",
    )
    args = parser.parse_args()

    top = checkout(Path(__file__).resolve().parent)
    refused = wrong_tree(os.environ, os.getcwd(), top)
    if refused:
        print(refused, file=sys.stderr)
        return 2
    os.chdir(top)
    env = without_moon(os.environ)
    if args.list:
        return check(args, top, env)
    with claims.guard(top / TURN, under_way):
        return check(args, top, env)


def under_way():
    print(
        "WAITING: another check-changed is under way in this checkout; "
        "this one starts when it ends",
        flush=True,
    )


def check(args, top, env):
    files = changed_files(args.base)
    if not files:
        print(f"nothing changed since {args.base}")
        return 0
    chosen, every, own, fresh, left, notes = plan(top, env, files, args.base, args.games)
    run, manual = pick(chosen, files)
    for note in notes:
        print(note)
    print(f"{len(files)} changed files; checks: {' '.join(run) or 'none'}")
    if manual:
        print(f"not run, say so in the PR if they matter: {' '.join(manual)}")
    if left and args.list:
        to_pipeline(left)
    lacking = needs.missing(top, run)
    why = {}
    for path, oid in list(lacking.items()):
        if args.list:
            print(f"missing here: {path}")
            continue
        try:
            source = needs.fetch(top, path, oid)
        except needs.NotCopied as e:
            why[path] = str(e)
            continue
        if source:
            print(f"was missing here: {path}, copied from {source}")
            del lacking[path]
    if args.list:
        if not run:
            nobody(files)
        return 0
    held = [t for t in run if lacking.keys() & set(needs.NEEDS.get(t, ()))]
    if held:
        for path in lacking:
            print(f"MISSING: {path}. {why.get(path) or f'To get it: {needs.command(path)}'}")
        print(f"will not run without it: {' '.join(held)}")
    sys.stdout.flush()

    ready = [t for t in run if t not in held]
    failed, unrun = [], []
    for targets, is_fresh in stages(ready, every, own, fresh):
        bad, skipped = run_stage(targets, is_fresh, top, env)
        failed += [t for t in bad if t not in failed]
        unrun += skipped
    if left:
        to_pipeline(left)
    if not run:
        nobody(files)
        return 0
    if failed:
        print(f"FAILED: {' '.join(failed)}")
    if unrun:
        print(f"NEVER RAN, a task each depends on did not pass: {' '.join(unrun)}")
    if held:
        print(f"NEVER RAN, a file each reads is missing: {' '.join(held)}")
    if failed or unrun or held:
        ok = len(set(ready) - set(failed) - set(unrun))
        print(f"NOT PASSED: {ok} of {len(run)} checks passed")
        return 1
    print(f"ALL PASSED: {len(run)} checks")
    return 0


def to_pipeline(left):
    print(
        "LEFT TO THE PIPELINE, since only a dependency of the game changed "
        f"(-- --games runs them here): {' '.join(left)}"
    )


def nobody(files):
    print("NOTHING WAS CHECKED: 0 checks ran. No check here covers these changed files:")
    for path in files:
        print(f"  {path}")


if __name__ == "__main__":
    sys.exit(main())
