import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_needs import PACK

from check_changed import (
    TARGET,
    Reach,
    called_from,
    choose,
    crates_of,
    outcome,
    pick,
    stages,
)

HERE = Path(__file__).resolve().parent


def tasks(**names):
    return {
        n.replace("_", "-"): {"options": {"runInCI": ci}} for n, ci in names.items()
    }


class Pick(unittest.TestCase):
    def test_checks_run_and_builds_and_local_tools_do_not(self):
        found = {
            "app": tasks(
                test=True, server_clippy=True, build=True, game_test=False, dev=False
            )
        }
        self.assertEqual(pick(found, ["a"]), (["app:server-clippy", "app:test"], []))

    def test_a_sync_runs_only_where_it_is_a_diff(self):
        found = {"version-sync": tasks(sync=True), "sql": tasks(drift_sync=True)}
        self.assertEqual(pick(found, []), (["sql:drift-sync"], []))

    def test_an_end_to_end_suite_is_named_not_run(self):
        self.assertEqual(
            pick({"web": tasks(check_e2e=True)}, []), ([], ["web:check-e2e"])
        )

    def test_a_migration_or_its_test_runs_the_replica(self):
        for path in ("migrations/1_a.sql", "migration-tests/1_a.test.sql"):
            run, _ = pick({}, ["schemas/sql/dbmate/" + path])
            self.assertEqual(run, ["sql:test-changed"])

    def test_a_mirror_alone_runs_the_mirror_check(self):
        self.assertEqual(
            pick({}, ["schemas/sql/schema/wallet/x.sql"])[0], ["sql:mirror-check"]
        )


def cargo(*args, toolchains=("rust",)):
    return {"command": "cargo", "args": list(args), "toolchains": list(toolchains)}


def node(command="vitest"):
    return {"command": command, "toolchains": ["node", "pnpm", "javascript"]}


class Choose(unittest.TestCase):
    EVERY = {
        "jedi:test": cargo("test"),
        "app:server-test": cargo("test", "-p", "app-server"),
        "rareicon:game-test": cargo("test", "-p", "rareicon"),
        "docs:check": {"command": "python3", "toolchains": ["system"]},
    }
    OWN = {"jedi": "jedi"}

    def of(self, names):
        out = {}
        for target in names:
            project, _, name = target.partition(":")
            out.setdefault(project, {})[name] = self.EVERY[target]
        return out

    def choose(self, tasks, plain, reached, games=False):
        chosen, fresh, left = choose(
            self.of(tasks), self.of(plain), self.EVERY, set(reached), self.OWN, games
        )
        return sorted(f"{p}:{n}" for p in chosen for n in chosen[p]), sorted(fresh), left

    def test_a_task_that_only_names_the_lockfile_runs_when_it_is_reached(self):
        moons = ["app:server-test", "rareicon:game-test", "docs:check"]
        self.assertEqual(
            self.choose(moons, [], ["jedi:test"]),
            (["docs:check", "jedi:test"], ["jedi:test"], []),
        )

    def test_a_game_only_a_dependency_reaches_is_the_pipelines(self):
        game = ["rareicon:game-test"]
        self.assertEqual(self.choose(game, [], game), ([], [], game))
        self.assertEqual(self.choose(game, [], game, games=True), (game, game, []))
        self.assertEqual(self.choose(game, game, game), (game, game, []))

    def test_a_task_chosen_for_its_own_files_too_takes_no_old_result(self):
        both = ["jedi:test", "docs:check"]
        self.assertEqual(
            self.choose(both, both, ["jedi:test"]), (sorted(both), ["jedi:test"], [])
        )

    def test_the_crates_of_a_task(self):
        own = {"jedi": "jedi"}
        for target, task, crates in (
            ("jedi:test", cargo("test"), {"jedi"}),
            ("jedi:fmt", cargo("fmt", "--check"), set()),
            ("psx:zone", cargo("test", "-p", "a", "-p", "b"), {"a", "b"}),
            ("desk:t", cargo("test", "--manifest-path", "x/Cargo.toml"), set()),
            ("jedi:web", node(), set()),
            ("u:t", {"toolchains": ["rust"], "script": "x && cargo build -p u"}, {"u"}),
        ):
            with self.subTest(target=target):
                self.assertEqual(crates_of(target, task, own), crates)


class Stages(unittest.TestCase):
    def test_short_checks_run_first_and_the_replica_last(self):
        every = {
            "a:lint": cargo("clippy", "-p", "a"),
            "a:fmt": cargo("fmt", "--check"),
            "b:test": node(),
            "rentearth:game-test": cargo("test", "-p", "rentearth"),
        }
        run = ["sql:test-changed", "rentearth:game-test", *every]
        self.assertEqual(
            stages(dict.fromkeys(run), every, {}, {"b:test"}),
            [
                (["a:fmt"], False),
                (["b:test"], True),
                (["a:lint"], False),
                (["rentearth:game-test"], False),
                (["sql:test-changed"], False),
            ],
        )


class Outcome(unittest.TestCase):
    def actions(self, **statuses):
        return [
            {"label": f"RunTask({k.replace('_', ':')})", "status": v}
            for k, v in statuses.items()
        ]

    def test_a_check_behind_a_failure_is_named_and_the_others_count(self):
        ran = self.actions(a_gen="failed", a_test="skipped", b_test="passed", c_lint="cached")
        self.assertEqual(
            outcome(["a:test", "b:test", "c:lint", "d:lint"], 1, ran),
            (["a:gen"], ["a:test", "d:lint"]),
        )

    def test_a_failure_moon_does_not_explain_is_still_one(self):
        self.assertEqual(outcome(["a:t"], 1, None), (["one of a:t"], []))
        self.assertEqual(outcome(["a:t"], 0, None), ([], []))
        self.assertEqual(
            outcome(["a:t"], 1, self.actions(a_t="passed")), (["one of a:t"], [])
        )

    def test_a_setup_that_failed_is_named(self):
        ran = [{"label": "InstallDependencies(node)", "status": "failed"}]
        self.assertEqual(
            outcome(["a:t"], 1, ran), (["InstallDependencies(node)"], ["a:t"])
        )


class Pins(unittest.TestCase):
    MEMBERS = {"jedi": {}, "rows": {}}
    EVERY = {
        "jedi:test": cargo("test"),
        "web:test": node(),
        "graph:test": {"command": "uv", "toolchains": ["system"]},
        "edge:test": {"command": "deno", "toolchains": ["deno"]},
        "wg:check": {"command": "sh", "toolchains": ["system"]},
    }

    def reached(self, path, old, new, every=EVERY):
        found = Reach({path: old}.get, {path: new}.get, [path], self.MEMBERS)
        return sorted(found.tasks(every, {"web": "apps/web"}, {"jedi": "jedi"}))

    def test_a_pin_reaches_the_checks_its_tool_runs(self):
        for tool, target in (
            ("node", "web:test"),
            ("pnpm", "web:test"),
            ("rust", "jedi:test"),
            ("uv", "graph:test"),
            ("deno", "edge:test"),
        ):
            with self.subTest(tool=tool):
                self.assertEqual(
                    self.reached(".prototools", f'{tool} = "1"', f'{tool} = "2"'),
                    [target],
                )

    def test_a_rust_pin_reaches_cargo_outside_the_workspace(self):
        outside = {
            "desk:lint": cargo(
                "clippy", "--manifest-path", "x/Cargo.toml", toolchains=["system"]
            ),
            "desk:fmt": cargo("fmt", "--manifest-path", "x/Cargo.toml"),
            "board:check": {"toolchains": ["system"], "script": "cd fw && cargo check"},
        }
        every = {**outside, "web:test": node()}
        for path, old, new in (
            (".prototools", 'rust = "1"', 'rust = "2"'),
            ("rust-toolchain.toml", "a", "b"),
        ):
            with self.subTest(path=path):
                self.assertEqual(self.reached(path, old, new, every), sorted(outside))
        self.assertEqual(self.reached("Cargo.lock", None, "", every), [])

    def test_a_tool_no_check_runs_or_a_comment_reaches_none(self):
        self.assertEqual(self.reached(".prototools", 'talosctl = "1"', ""), [])
        self.assertEqual(self.reached(".prototools", 'uv = "1"', '# x\nuv = "1"'), [])

    def test_a_pin_file_that_cannot_be_compared_reaches_every_tool(self):
        every = ["edge:test", "graph:test", "jedi:test", "web:test"]
        self.assertEqual(self.reached(".prototools", None, 'node = "2"'), every)
        self.assertEqual(self.reached(".prototools", 'node = "2"', None), every)

    def test_a_file_that_is_not_understood_reaches_all_it_can_and_says_so(self):
        lock = "importers:\n\n  .: {}\n\npackages:\n\nsnapshots:\n"
        crate = '[[package]]\nname = "jedi"\nversion = "1"\n'
        root = '[workspace]\nmembers = ["jedi"]\n[workspace.dependencies]\nron = "1"\n'
        ways = {
            "pnpm-lock.yaml": (
                lock,
                ["web:test"],
                ["<<<<<<< HEAD", "", "importers: 1\n", "importers:\n\npackages:\n\nsnapshots:\n"],
            ),
            "pnpm-workspace.yaml": (
                "packages:\n    - a\n",
                ["web:test"],
                ["<<<<<<< HEAD\npackages:\n    - a\n", "", "- a\n", "packages: 1\n"],
            ),
            "Cargo.lock": (
                crate,
                ["jedi:test"],
                ["=", "", "package = 1", "package = []", "package = [1]", crate + "dependencies = 1\n"],
            ),
            "Cargo.toml": (
                root,
                ["jedi:test"],
                ["[workspace", "workspace = []", "[workspace]\nmembers = ['jedi']\ndependencies = []\n"],
            ),
            ".prototools": (
                'node = "1"\n',
                ["edge:test", "graph:test", "jedi:test", "web:test"],
                ["node = ", "node = 1\n", "[node]\nversion = '1'\n"],
            ),
        }
        beside = {"pnpm-lock.yaml": lock, "Cargo.lock": crate}
        for path, (good, everything, bad) in ways.items():
            files = [path, *{"pnpm-workspace.yaml": ["pnpm-lock.yaml"]}.get(path, [])]
            for old, new in [way for b in bad for way in ((good, b), (b, good))]:
                with self.subTest(path=path, old=old, new=new):
                    was, now = beside | {path: old}, beside | {path: new}
                    found = Reach(was.get, now.get, files, self.MEMBERS)
                    hit = found.tasks(self.EVERY, {"web": "apps/web"}, {"jedi": "jedi"})
                    self.assertEqual(sorted(hit), everything)
                    self.assertIn(f"{path} could not be compared", "\n".join(found.notes))

    def test_text_that_does_not_decode_reaches_all_it_can(self):
        def bad(path):
            return b"\xff".decode()

        for path in ("pnpm-lock.yaml", "pnpm-workspace.yaml", "Cargo.lock", ".prototools"):
            with self.subTest(path=path):
                found = Reach(bad, bad, [path], self.MEMBERS)
                self.assertTrue(found.tasks(self.EVERY, {"web": "apps/web"}, {"jedi": "jedi"}))

    def test_the_other_files_that_pin_a_tool(self):
        self.assertEqual(self.reached("rust-toolchain.toml", "a", "b"), ["jedi:test"])
        self.assertEqual(self.reached("uv.toml", "a", "b"), ["graph:test"])

    def test_a_lockfile_that_cannot_be_read_reaches_every_one_never_none(self):
        self.assertEqual(self.reached("pnpm-lock.yaml", "a: 1", "b: 2"), ["web:test"])
        self.assertEqual(self.reached("pnpm-lock.yaml", None, "b: 2"), ["web:test"])
        self.assertEqual(self.reached("Cargo.lock", "", "x = 1"), ["jedi:test"])
        self.assertEqual(self.reached("Cargo.lock", "version = 4", "="), ["jedi:test"])


class CalledFrom(unittest.TestCase):
    def test_only_this_tasks_own_moon_names_the_caller(self):
        env = {"MOON_TARGET": TARGET, "MOON_WORKING_DIR": "/wt"}
        self.assertEqual(called_from(env, "/main"), "/wt")
        env["MOON_TARGET"] = "kbve-desktop:dev"
        self.assertEqual(called_from(env, "/wt2"), "/wt2")


@unittest.skipUnless(shutil.which("git"), "needs git")
class WrongTree(unittest.TestCase):
    """Two checkouts, each with the script, and a moon that notes how it was run."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name).resolve()
        self.main, self.wt = self.dir / "main", self.dir / "wt"
        for tree in (self.main, self.wt):
            tools = tree / "tools/agentic"
            tools.mkdir(parents=True)
            for name in ("check_changed.py", "claims.py", "moon_env.py", "needs.py", "reach.py"):
                shutil.copy(HERE / name, tools)
            self.git(tree, "init", "-q")
            self.git(tree, "add", "tools")
            who = ("-c", "user.name=t", "-c", "user.email=t@t")
            self.git(tree, *who, "commit", "-q", "-m", "a")
            (tree / "new").write_text("")
        moon = self.dir / "bin/moon"
        moon.parent.mkdir()
        moon.write_text(
            f'#!/bin/sh\n(pwd; env | grep ^MOON_) >>"{self.dir}/ran"\n'
            """echo '{"tasks":{"p":{"test":{}}}}'\n"""
        )
        moon.chmod(0o755)

    def git(self, tree, *args):
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        subprocess.run(["git", *args], cwd=tree, env=env, check=True)

    def run_in(self, tree, cwd, **moon):
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("MOON_", "GIT_"))
        }
        env["PATH"] = f"{self.dir}/bin:{env['PATH']}"
        script = tree / "tools/agentic/check_changed.py"
        return subprocess.run(
            [sys.executable, str(script), "--base", "HEAD"],
            cwd=cwd,
            env=env | {k: str(v) for k, v in moon.items()},
            capture_output=True,
            text=True,
        )

    def ran(self):
        path = self.dir / "ran"
        return path.read_text().splitlines() if path.exists() else []

    def test_moon_sent_to_another_checkout_is_refused(self):
        r = self.run_in(
            self.main,
            self.main,
            MOON_TARGET=TARGET,
            MOON_WORKSPACE_ROOT=self.main,
            MOON_WORKING_DIR=self.wt / "tools",
        )
        self.assertEqual(r.returncode, 2)
        self.assertIn("REFUSED", r.stderr)
        self.assertIn(str(self.wt), r.stderr)
        self.assertEqual(self.ran(), [])

    def test_another_checkouts_script_is_refused(self):
        self.assertEqual(self.run_in(self.main, self.wt).returncode, 2)
        self.assertEqual(self.run_in(self.main, self.dir).returncode, 2)
        self.assertEqual(self.ran(), [])

    def test_the_moon_it_calls_works_on_its_own_checkout(self):
        r = self.run_in(
            self.wt,
            self.wt / "tools",
            MOON_TARGET="kbve-desktop:dev",
            MOON_WORKSPACE_ROOT=self.main,
            MOON_WORKING_DIR=self.main,
            MOON_CONCURRENCY=1,
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("ALL PASSED: 1 checks", r.stdout)
        self.assertEqual(self.ran(), [str(self.wt), "MOON_CONCURRENCY=1"] * 2)


@unittest.skipUnless(shutil.which("git"), "needs git")
class WholeRun(unittest.TestCase):
    """The script in a worktree of its own clone, with a moon that answers from
    files and reports every task passed but those named in `fails` and `skips`."""

    MOON = """#!{python}
import json, os, pathlib, sys, time
at = pathlib.Path({at!r})
args = sys.argv[1:]
if args[0] == "query":
    affected = "--affected" in args
    name = "affected" if affected else args[1]
    print((at / name).read_text())
    sys.exit()
targets = [a for a in args if ":" in a]
with open(at / "ran", "a") as f:
    print(*args, file=f)
bad = json.loads(os.environ["BAD"])
report = pathlib.Path(".moon/cache/runReport.json")
report.parent.mkdir(parents=True, exist_ok=True)
report.write_text(json.dumps({{"actions": [
    {{"label": f"RunTask({{t}})", "status": bad.get(t, "passed")}} for t in targets
]}}))
if "HOLD" in os.environ:
    (at / "reported").touch()
    end = time.monotonic() + 60
    while not (at / "go").exists() and time.monotonic() < end:
        time.sleep(0.02)
sys.exit(any(t in bad for t in targets))
"""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name).resolve()
        self.main, self.wt = self.dir / "main", self.dir / "wt"
        tools = self.main / "tools/agentic"
        tools.mkdir(parents=True)
        for name in ("check_changed.py", "claims.py", "moon_env.py", "needs.py", "reach.py"):
            shutil.copy(HERE / name, tools)
        (self.main / ".gitignore").write_text("*.pak\n.moon/cache/\n__pycache__/\n")
        (self.main / "apps/rareicon/game").mkdir(parents=True)
        (self.main / "apps/rareicon/game/a.rs").write_text("")
        self.git(self.main, "init", "-q")
        self.git(self.main, "add", ".gitignore", "tools", "apps")
        self.git(self.main, "commit", "-q", "-m", "a")
        self.git(self.main, "worktree", "add", "-q", str(self.wt))
        self.pak = Path("apps/rareicon/game/assets.pak")
        moon = self.dir / "bin/moon"
        moon.parent.mkdir()
        moon.write_text(self.MOON.format(python=sys.executable, at=str(self.dir)))
        moon.chmod(0o755)

    def git(self, tree, *args):
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        who = ("-c", "user.name=t", "-c", "user.email=t@t")
        subprocess.run(["git", *who, *args], cwd=tree, env=env, check=True)

    def run_it(self, affected, *args, **kw):
        run = self.start(affected, *args, **kw)
        out, err = run.communicate()
        return subprocess.CompletedProcess(run.args, run.returncode, out, err)

    def start(self, affected, *args, changed="x.txt", text="new", hold=False, **bad):
        (self.wt / changed).write_text(text)
        named = {} if changed in ("pnpm-lock.yaml", "Cargo.lock", "Cargo.toml") else affected
        (self.dir / "affected").write_text(json.dumps({"tasks": named}))
        (self.dir / "tasks").write_text(json.dumps({"tasks": affected}))
        (self.dir / "projects").write_text(json.dumps({"projects": []}))
        bad = {k.replace("_", ":", 1).replace("_", "-"): v for k, v in bad.items()}
        env = {k: v for k, v in os.environ.items() if not k.startswith(("MOON_", "GIT_"))}
        env["PATH"] = f"{self.dir}/bin:{env['PATH']}"
        env["BAD"] = json.dumps(bad)
        if hold:
            env["HOLD"] = "1"
        script = self.wt / "tools/agentic/check_changed.py"
        return subprocess.Popen(
            [sys.executable, "-B", str(script), "--base", "HEAD", *args],
            cwd=self.wt, env=env, text=True,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )

    def ran(self):
        path = self.dir / "ran"
        return path.read_text() if path.exists() else ""

    def test_no_check_is_said_loudly_with_the_files(self):
        r = self.run_it({}, changed="other-lock.yaml")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("NOTHING WAS CHECKED", r.stdout)
        self.assertIn("  other-lock.yaml", r.stdout)
        self.assertNotIn("PASSED", r.stdout)

    def test_a_failure_leaves_the_later_stages_running(self):
        tasks = {"a": {"test": node(), "lint": cargo("clippy", "-p", "a"), "unit": node()}}
        r = self.run_it(tasks, a_test="failed", a_unit="skipped")
        self.assertEqual(r.returncode, 1, r.stderr)
        self.assertIn("a:lint", self.ran())
        self.assertIn("--on-failure continue", self.ran())
        self.assertIn("FAILED: a:test\n", r.stdout)
        self.assertRegex(r.stdout, r"NEVER RAN, .*: a:unit\n")
        self.assertIn("1 of 3 checks passed", r.stdout)

    def test_two_runs_at_once_each_tell_their_own_result(self):
        tasks = {"a": {"test": node()}}
        failing, passing = {"a_test": "failed"}, {}
        for one, two in ((failing, passing), (passing, failing)):
            with self.subTest(first=one):
                for name in ("reported", "go"):
                    (self.dir / name).unlink(missing_ok=True)
                first = self.start(tasks, hold=True, **one)
                end = time.monotonic() + 30
                while not (self.dir / "reported").exists() and time.monotonic() < end:
                    time.sleep(0.02)
                second = self.start(tasks, **two)
                said = second.stdout.readline()
                (self.dir / "go").touch()
                for run, bad in ((first, one), (second, two)):
                    out, err = run.communicate(timeout=60)
                    self.assertEqual(run.returncode, 1 if bad else 0, out + err)
                    self.assertIn("FAILED: a:test\n" if bad else "ALL PASSED: 1", out)
                self.assertIn("WAITING: another check-changed is under way", said)

    WASM = {"rareicon": {"game-check-wasm": cargo("check", "-p", "rareicon")}, "a": {"test": node()}}

    def test_a_missing_file_is_copied_from_the_main_checkout(self):
        (self.main / self.pak).write_bytes(PACK)
        r = self.run_it(self.WASM)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn(f"was missing here: {self.pak}, copied from", r.stdout)
        self.assertFalse((self.wt / self.pak).is_symlink())
        self.assertEqual((self.wt / self.pak).read_bytes(), PACK)

    def test_a_half_written_pack_holds_back_its_check_alone(self):
        (self.main / self.pak).write_bytes(PACK[:5000])
        r = self.run_it(self.WASM)
        self.assertEqual((r.returncode, r.stderr), (1, ""))
        self.assertIn(f"MISSING: {self.pak}. {self.main / self.pak} is not a whole pack", r.stdout)
        self.assertIn("a:test", self.ran())
        self.assertNotIn("game-check-wasm", self.ran())
        self.assertFalse((self.wt / self.pak).exists())

    def test_a_copy_that_fails_holds_back_its_check_alone(self):
        (self.main / self.pak).write_bytes(PACK)
        (self.wt / ".moon/cache").mkdir(parents=True)
        (self.wt / ".moon/cache/needs").write_text("in the way")
        r = self.run_it(self.WASM)
        self.assertEqual((r.returncode, r.stderr), (1, ""))
        self.assertRegex(r.stdout, f"MISSING: {self.pak}. Copying it from .* failed: ")
        self.assertIn("a:test", self.ran())
        self.assertRegex(r.stdout, r"NEVER RAN, .*: rareicon:game-check-wasm\n")

    def test_the_games_left_to_the_pipeline_are_named_at_the_end(self):
        every = {"rareicon": {"game-test": cargo("test", "-p", "rareicon")}, "a": {"lint": cargo("clippy", "-p", "a")}}
        for name in ("rareicon", "a"):
            (self.wt / name).mkdir()
            (self.wt / name / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n')
        r = self.run_it(every, changed="Cargo.lock")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        left, passed = r.stdout.splitlines()[-2:]
        self.assertRegex(left, "LEFT TO THE PIPELINE.*: rareicon:game-test$")
        self.assertEqual(passed, "ALL PASSED: 1 checks")
        self.assertNotIn("game-test", self.ran())

    def test_members_that_changed_alone_run_the_cargo_checks(self):
        (self.wt / "a").mkdir()
        (self.wt / "a/Cargo.toml").write_text('[package]\nname = "a"\n')
        root = "[workspace]\nmembers = ['a']\n"
        (self.wt / "Cargo.toml").write_text(root)
        lock = '[[package]]\nname = "a"\nversion = "1.0.0"\n'
        (self.wt / "Cargo.lock").write_text(lock)
        self.git(self.wt, "add", "a", "Cargo.toml", "Cargo.lock")
        self.git(self.wt, "commit", "-q", "-m", "b")
        every = {"a": {"lint": cargo("clippy", "-p", "a")}}
        for text in (root.replace("'a'", "'a', 'gone'"), "[workspace"):
            with self.subTest(text=text):
                r = self.run_it(every, changed="Cargo.toml", text=text)
                self.assertIn("ALL PASSED: 1 checks", r.stdout, r.stderr)
                self.assertRegex(self.ran(), "exec --cache write .* a:lint")
                (self.dir / "ran").unlink()

    def test_a_file_nowhere_to_be_had_holds_back_its_check_alone(self):
        r = self.run_it(self.WASM)
        self.assertEqual(r.returncode, 1)
        self.assertIn(f"MISSING: {self.pak}. To get it: moon run rareicon:game-assets", r.stdout)
        self.assertIn("a:test", self.ran())
        self.assertNotIn("game-check-wasm", self.ran())
        self.assertRegex(r.stdout, r"NEVER RAN, .*: rareicon:game-check-wasm\n")

    def test_a_list_copies_and_runs_nothing(self):
        (self.main / self.pak).write_bytes(b"SPAK")
        r = self.run_it(self.WASM, "--list")
        self.assertIn(f"missing here: {self.pak}", r.stdout)
        self.assertFalse((self.wt / self.pak).exists())
        self.assertEqual(self.ran(), "")

    def test_a_lockfile_reaches_a_check_moon_does_not_name_past_its_cache(self):
        every = {"web": {"test": node()}}
        r = self.run_it(every, changed="pnpm-lock.yaml")
        self.assertIn("pnpm-lock.yaml reaches: every web project", r.stdout)
        self.assertRegex(self.ran(), "exec --cache write .* web:test")


if __name__ == "__main__":
    unittest.main()
