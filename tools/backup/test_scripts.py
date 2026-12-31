"""install-host.sh and kubeconfig.sh against a fake cluster and GitLab, and the save gate against a fake
RCON server. Nothing here reaches either. Run: python3 -m unittest discover -s tools/backup

The save gate's scripts live in a manifest that is not in this repo: SaveGate runs when
BACKUP_READERS_FILE names it, and is skipped otherwise. One more test reads the GitLab pipeline file
BACKUP_HOST_JOBS names, and is skipped without it."""

import base64
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import textwrap
import threading
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from fake_host import OLD, PROJECT, access, load, schedule

HERE = Path(__file__).resolve().parent
RBAC = HERE / "fixtures/backup-host-rbac.yaml"
READERS = os.environ.get("BACKUP_READERS_FILE")
JOBS = os.environ.get("BACKUP_HOST_JOBS")
NS, SA, VAR = access()
SERVER = "https://192.0.2.1:6443"


def reach(account):
    """The [namespace, pod] pairs the committed roles let `account` both read and exec into."""
    docs = RBAC.read_text().split("\n---\n")
    bound = [d for d in docs if "\nkind: RoleBinding\n" in d and f"      name: {account}\n" in d + "\n"]
    pairs = []
    for role in (d for d in docs if "\nkind: Role\n" in d):
        name, ns = re.search(r"\n    name: (\S+)\n    namespace: (\S+)", role).groups()
        if not any(f"    namespace: {ns}\n" in b and f"    kind: Role\n    name: {name}\n" in b for b in bound):
            continue
        rules = re.findall(r"resources: \['(\S+)'\]\n      verbs: \['(\S+)'\]\n      resourceNames: \['(\S+)'\]", role)
        assert len(rules) == role.count("apiGroups:"), f"a rule in {ns} is wider than one object and verb"
        pods = {pod for resource, verb, pod in rules if (resource, verb) == ("pods", "get")}
        assert pods == {pod for resource, verb, pod in rules if (resource, verb) == ("pods/exec", "create")}
        assert len(rules) == 2 * len(pods)
        pairs += [[ns, pod] for pod in sorted(pods)]
    return sorted(pairs)


PODS = reach(SA)


def environ(**over):
    """What install-host.sh runs in: what it needs, and none of the ambient data folder."""
    env = {k: v for k, v in os.environ.items() if k != "BACKUP_DATA_DIR"}
    return env | {"REPO": PROJECT, "BACKUP_HOST_SERVER": SERVER} | over


def world(**over):
    return {
        "calls": [], "fail": "", "made": 0, "wide": False, "phase": "Running", "max_days": 9999, "level": 50,
        "accounts": [SA, OLD[0]], "secrets": {OLD[1]: {}}, "variables": [], "environments": [],
        "protected": [], "schedules": [], "jobs": [], "signal": None, "silent": [], "signal_call": None, "git": "",
        "late_schedule": False, "fail_once_stored": "",
        "changed": [], "pods": PODS,
    } | over


def today(**over):
    """What an install-host.sh from before the credential was scoped to an environment leaves behind."""
    var = {"key": VAR, "value": "old", "environment_scope": "*"}
    return world(variables=[var], schedules=[schedule()], **over)


@unittest.skipIf(os.name == "nt", "bash")
class Script(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # bash cannot trap a signal it was started with ignored, as in a background job.
        if signal.getsignal(signal.SIGINT) is signal.SIG_IGN:
            signal.signal(signal.SIGINT, signal.default_int_handler)
        # Written once: macOS checks each new executable, one at a time.
        cls.bin = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.bin.cleanup)
        for tool in ("kubectl", "glab", "git"):
            exe = Path(cls.bin.name) / tool
            exe.write_text(
                f"#!{sys.executable} -IS\nimport os, sys\nsys.path.insert(0, {str(HERE)!r})\n"
                f"import fake_host\ncode, out = fake_host.fake({tool!r}, sys.argv[1:], os.environ['FAKE_WORLD'])\n"
                "sys.stdout.write(out)\nsys.stdout.flush()\nsys.exit(code)\n"
            )
            exe.chmod(0o755)

    def each(self, cases, check):
        """`check(*case)` for every case, several at once: each run has a directory of its own."""
        with ThreadPoolExecutor(min(8, os.cpu_count() or 1)) as pool:
            runs = [(case, pool.submit(check, *case)) for case in cases]
        for case, run in runs:
            with self.subTest(case=case):
                run.result()

    def run_on(self, w, **env):
        with tempfile.TemporaryDirectory() as tmp:
            return self.run_in(Path(tmp), w, env)

    def run_in(self, tmp, w, env, keep_calls=False, script=HERE / "install-host.sh"):
        state = tmp / "world.json"
        state.write_text(json.dumps(w))
        path = f"{self.bin.name}:{os.environ['PATH']}"
        env = environ(PATH=path, TMPDIR=str(tmp), FAKE_WORLD=str(state)) | env
        env = {k: v for k, v in env.items() if v is not None}  # None removes a variable
        r = subprocess.run(
            [os.environ.get("TEST_BASH", "bash"), str(script)],
            env=env, capture_output=True, text=True, timeout=60, start_new_session=True,
        )
        after = load(state)
        said = r.stdout + r.stderr + json.dumps(after["calls"])
        self.assertNotIn("SECRETPART", said, "the token was printed or put on a command line")
        self.assertEqual([p for p in tmp.iterdir() if p.is_dir()], [], "the token was left on disk")
        if not keep_calls:
            after["calls"] = []
        return r, after

    def assert_stopped(self, r, said):
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(r.stderr.count("STOPPED"), 1, r.stderr)
        for words in (*said, "Running this again is safe"):
            self.assertIn(words, r.stderr)


class InstallHost(Script):
    def assert_moved(self, r, w):
        self.assertEqual(r.returncode, 0, r.stderr)
        [var] = w["variables"]
        self.assertEqual(var["key"], VAR)
        self.assertEqual(var["environment_scope"], "backup-host")
        self.assertTrue(var["protected"] and var["masked"] and var["raw"])
        self.assertEqual(var["variable_type"], "file")
        self.assertRegex(var["value"], r"^\S+$", "a raw value is masked if it is one line without spaces")
        user = json.loads(var["value"])["users"][0]["user"]
        claims = json.loads(base64.urlsafe_b64decode(user["token"].split(".")[1] + "=="))
        self.assertEqual(list(w["secrets"]), [claims["bound"]], "every other credential has ended")
        self.assertEqual(w["accounts"], [SA])
        self.assertEqual([p["name"] for p in w["protected"]], ["backup-host"])
        self.assertEqual(len(w["schedules"]), 1)

    def test_a_first_install_and_a_move_from_todays_and_again_twice(self):
        def check(start):
            r, w = self.run_on(start())
            self.assert_moved(r, w)
            for _ in range(2):
                before = w["variables"][0]["value"]
                r, w = self.run_on(w)
                self.assert_moved(r, w)
                self.assertNotEqual(w["variables"][0]["value"], before)

        self.each([(world,), (today,)], check)

    def test_a_move_from_todays_carries_every_host_row(self):
        rows = [t for t in load(HERE / "targets.json")["targets"] if t["runner"] == "BACKUP_RUNNER_HOST"]
        self.assertEqual([t["name"] for t in rows], ["game-alpha-world", "game-beta-world", "gitsrv-lfs"])
        self.assertEqual(
            PODS,
            [["games", "backup-reader-alpha-0"], ["games", "backup-reader-beta-0"], ["gitsrv", "backup-reader-0"]],
        )
        self.assertEqual(reach(OLD[0]), PODS, "until the move, today's credential copies the same pods")
        for t in rows:
            self.assertEqual(t["access"]["service_account"], SA)
            self.assertTrue(t["access"]["token"]["ci_variable"]["masked"])
        with tempfile.TemporaryDirectory() as tmp:
            r, w = self.run_in(Path(tmp), today(), {}, keep_calls=True)
        self.assert_moved(r, w)
        calls = [" ".join(c) for c in w["calls"]]
        stored = next(n for n, c in enumerate(calls) if "POST" in c and c.split("projects/")[1].split()[0].endswith("/variables"))
        for ns, pod in PODS:
            for tried in (f"-n {ns} get pod {pod} ", f"can-i create pods/{pod} --subresource=exec -n {ns}"):
                self.assertTrue(any("--kubeconfig" in c and tried in c for c in calls[:stored]), tried)

    def test_an_old_script_run_after_this_one_is_cleaned_up(self):
        _, w = self.run_on(today())
        w["variables"] += today()["variables"]
        w["accounts"].append(OLD[0])
        w["secrets"][OLD[1]] = {}
        self.assert_moved(*self.run_on(w))

    def test_a_credential_that_does_not_work_changes_nothing(self):
        cases = [
            {"phase": "Pending"},
            {"wide": True},
            {"max_days": 1},
            {"accounts": [OLD[0]]},
            {"fail": "can-i create pods/backup-reader-beta-0"},
            {"fail": "can-i create pods/backup-reader-0 .*-n gitsrv"},
            *({"pods": [p for p in PODS if p != pod]} for pod in PODS),
            {"fail": "can-i update services/pushgateway"},
            {"environments": [{"name": "backup-host"}],
             "protected": [{"name": "backup-host", "required_approval_count": 1}]},
        ]
        def check(case):
            r, w = self.run_on(today(**case))
            self.assert_stopped(r, ("Backups are ON if the earlier", "It was not changed"))
            self.assertEqual(w["variables"], today()["variables"])
            self.assertIn(OLD[1], w["secrets"])

        self.each([(c,) for c in cases], check)

    # Where a run stops -> what it must say on a first install, and on a move from today's.
    STOPS = [
        (r"git .*fetch", ("not read yet", "Nothing was changed"), ("not read yet", "Nothing was changed")),
        (r"pipeline_schedules\?", ("are OFF", "GitLab holds none"), ("not read yet", "It was not changed")),
        (r"create token", ("are OFF", "GitLab holds none"), ("are ON if the earlier", "It was not changed")),
        (r"POST .*/variables", ("are OFF", "or none"), ("are ON if GitLab took", "new or the earlier one")),
        (r"DELETE .*/variables", None, ("are ON", "still work")),
        (r"jobs\?", ("are OFF", "still work"), ("are ON", "still work")),
        (r"delete --ignore-not-found", ("are OFF", "partly ended"), ("are ON", "partly ended")),
        (r"schedule create", ("are ON if", "have ended"), None),
    ]

    def stops(self):
        for step, first, move in self.STOPS:
            yield from ((start, step, said) for start, said in ((world, first), (today, move)) if said)

    def test_a_stop_at_any_step_says_how_things_stand_and_the_next_run_finishes(self):
        def check(start, how, said):
            r, w = self.run_on(start(**how))
            self.assert_stopped(r, said)
            self.assert_moved(*self.run_on(w | {"fail": "", "signal": None}))

        cases = [(start, {"fail": step}, said) for start, step, said in self.stops()]
        cases += [
            (start, {"signal": [step, name]}, said)
            for start, step, said in self.stops() for name in ("SIGINT", "SIGTERM", "SIGHUP")
        ]
        self.each(cases, check)

    def test_a_schedule_list_that_cannot_be_read_creates_nothing(self):
        def check(before):
            r, w = self.run_on(before)
            self.assertNotEqual(r.returncode, 0)
            self.assertNotIn("Done", r.stderr)
            self.assertEqual(w, before)

        broken = [{"fail": "pipeline_schedules"}, {"silent": ["pipeline_schedules"]}]
        cases = [start(**how) for start in (world, today) for how in broken]
        self.each([(c,) for c in [*cases, today(fail="pipeline_schedules/7")]], check)

    def test_a_schedule_made_meanwhile_is_not_made_twice(self):
        r, w = self.run_on(world(late_schedule=True))
        self.assert_moved(r, w)

    def test_a_list_that_fails_only_the_second_time_makes_no_schedule(self):
        r, w = self.run_on(world(fail_once_stored="pipeline_schedules"))
        self.assert_stopped(r, ("are OFF", "the new one"))
        self.assertEqual(w["schedules"], [])
        self.assert_moved(*self.run_on(w | {"fail_once_stored": ""}))

    def test_a_kill_signal_at_any_call_says_how_things_stand(self):
        def calls(start):
            with tempfile.TemporaryDirectory() as tmp:
                r, w = self.run_in(Path(tmp), start(), {}, keep_calls=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            return len(w["calls"])

        def check(start, call, name):
            r, _ = self.run_on(start(signal_call=[call, name]))
            self.assert_stopped(r, ("Credential:",))

        self.each(
            [(start, n, name) for start in (world, today) for n in range(1, calls(start) + 1) for name in ("SIGTERM", "SIGHUP")],
            check,
        )

    def start(self, tmp, run, pause):
        (tmp / run).mkdir()
        path = f"{self.bin.name}:{os.environ['PATH']}"
        env = environ(PATH=path, TMPDIR=str(tmp / run), FAKE_WORLD=str(tmp / "world.json"))
        with open(tmp / f"{run}.said", "w") as said:
            return subprocess.Popen(
                [os.environ.get("TEST_BASH", "bash"), str(HERE / "install-host.sh")],
                env={**env, "FAKE_RUN": run, "FAKE_PAUSE": str(pause)},
                stdin=subprocess.DEVNULL, stdout=said, stderr=said, start_new_session=True,
            )

    def interleave(self, w, first, second):
        """Run a up to its call `first`, b up to its call `second`, then a to its end, then b to
        its end. Returns the world, and for each run (code, said, live) as it ended."""
        with tempfile.TemporaryDirectory() as name:
            tmp, ended = Path(name), {}
            state = tmp / "world.json"
            state.write_text(json.dumps(w))

            def until_held_or_ended(run, p):
                limit = time.monotonic() + 60
                while p.poll() is None and not (tmp / f"{run}.held").exists():
                    self.assertLess(time.monotonic(), limit, "a run hangs")
                    time.sleep(0.01)
                if p.poll() is not None:
                    ended.setdefault(run, (p.returncode, (tmp / f"{run}.said").read_text(), self.live(load(state))))

            def finish(run, p):
                (tmp / f"{run}.held").unlink(missing_ok=True)
                p.wait(60)
                until_held_or_ended(run, p)

            a = self.start(tmp, "a", first)
            b = None
            try:
                until_held_or_ended("a", a)
                b = self.start(tmp, "b", second)
                until_held_or_ended("b", b)
                finish("a", a)
                finish("b", b)
            finally:
                for p in (a, b):
                    if p and p.poll() is None:
                        p.kill()
                        p.wait()
            return load(state), ended.values()

    def live(self, w):
        """Whether the credential GitLab holds for the environment works in the cluster."""
        for var in w["variables"]:
            if var["environment_scope"] == "backup-host":
                token = json.loads(var["value"])["users"][0]["user"]["token"]
                return json.loads(base64.urlsafe_b64decode(token.split(".")[1] + "=="))["bound"] in w["secrets"]
        return None

    def overlap(self, start, first, second, again=True):
        w, ended = self.interleave(start(), first, second)
        for code, said, live in ended:
            self.assertNotIn("syntax error", said)
            self.assertEqual(code == 0, "Done." in said, said)
            self.assertEqual(code != 0, "STOPPED" in said, said)
            if code == 0:
                self.assertTrue(live, "Done, though the stored credential is dead")
        if any(code == 0 for code, _, _ in ended):
            self.assertTrue(self.live(w), "a run said Done, and the stored credential is dead")
        if not again:
            return
        # Two runs that both saw no schedule can each make one, which the next run names.
        w["schedules"] = w["schedules"][:1]
        self.assert_moved(*self.run_on(w))

    def calls(self, start):
        with tempfile.TemporaryDirectory() as tmp:
            r, w = self.run_in(Path(tmp), start(), {}, keep_calls=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return [" ".join(c) for c in w["calls"]]

    def rotated(self):
        _, w = self.run_on(today())
        return w

    # The calls that read or write what two runs share. A pause elsewhere is the same as one here.
    SHARED = re.compile(
        r"/variables|pipeline_schedules\?|schedule create|get secret |get secrets |annotate|kubectl (create|delete)|delete --ignore"
    )

    def before_shared(self, start):
        """The call after which to pause so that a shared one comes next."""
        steps = [n for n, call in enumerate(self.calls(start)) if n and self.SHARED.search(call)]
        self.assertGreater(len(steps), 5)
        return steps

    def test_a_whole_run_inside_another_at_any_step_leaves_no_dead_credential_behind_a_done(self):
        w = self.rotated()
        starts = (world, today, lambda: json.loads(json.dumps(w)))
        self.each([(s, n, 0) for s in starts for n in self.before_shared(s)], self.overlap)

    def test_two_runs_that_overlap_at_any_step_leave_no_dead_credential_behind_a_done(self):
        w = self.rotated()

        def start():
            return json.loads(json.dumps(w))

        # Up to where it makes its Secret, a run has changed nothing.
        made = next(n for n, call in enumerate(self.calls(start)) if call.startswith("kubectl create"))
        steps = [n for n in self.before_shared(start) if n >= made]
        self.each([(start, a, b, False) for a in steps for b in steps], self.overlap)

    def test_a_credential_that_cannot_be_read_back_deletes_nothing(self):
        def check(start):
            r, w = self.run_on(start(fail=rf"glab api projects/\S*/variables/{VAR}"))
            self.assert_stopped(r, ("could not read back", "may have replaced or ended it"))
            self.assertNotIn("Done", r.stderr)
            self.assertIn(OLD[1], w["secrets"])
            self.assertEqual([v for v in w["variables"] if v["environment_scope"] == "*"], start()["variables"])

        self.each([(world,), (today,)], check)

    def test_a_running_backup_keeps_its_credential(self):
        job = {"name": "backup-host-host-a", "web_url": "https://gitlab.example/1"}
        r, w = self.run_on(today(jobs=[job]))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("https://gitlab.example/1", r.stderr)
        self.assertIn(OLD[1], w["secrets"])
        w["jobs"] = [{"name": "rust-check", "web_url": "x"}]
        self.assert_moved(*self.run_on(w))

    def test_a_schedule_that_cannot_run_is_an_error(self):
        for case in ({"schedules": [schedule(active=False)]}, {"level": 30}):
            with self.subTest(case=case):
                r, _ = self.run_on(today() | case)
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("may be OFF", r.stderr)

    def test_an_environment_that_cannot_be_protected_is_said(self):
        r, w = self.run_on(today(fail="protected_environments"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("could not be protected", r.stderr)
        self.assertEqual([v["environment_scope"] for v in w["variables"]], ["backup-host"])

    @unittest.skipUnless(JOBS, "BACKUP_HOST_JOBS names the GitLab pipeline file that holds the host jobs")
    def test_the_job_names_the_environment_the_script_scopes_to(self):
        ci = Path(JOBS).read_text()
        self.assertIn("    environment:\n        name: backup-host\n        action: access\n", ci)

    def test_the_account_and_the_variable_are_the_ones_the_host_rows_name(self):
        with tempfile.TemporaryDirectory() as data, tempfile.TemporaryDirectory() as tmp:
            rows = (HERE / "targets.json").read_text().replace(SA, "other-sa").replace(VAR, "OTHER_VAR")
            (Path(data) / "targets.json").write_text(rows)
            r, w = self.run_in(Path(tmp), world(accounts=["other-sa", OLD[0]]), {"BACKUP_DATA_DIR": data})
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([v["key"] for v in w["variables"]], ["OTHER_VAR"])
        self.assertEqual(w["accounts"], ["other-sa"])

    def test_host_rows_that_name_two_accounts_stop_before_anything_is_changed(self):
        with tempfile.TemporaryDirectory() as data, tempfile.TemporaryDirectory() as tmp:
            rows = load(HERE / "targets.json")
            rows["targets"][1]["access"]["service_account"] = "other-sa"
            (Path(data) / "targets.json").write_text(json.dumps(rows))
            r, w = self.run_in(Path(tmp), world(), {"BACKUP_DATA_DIR": data}, keep_calls=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("must name one ServiceAccount", r.stderr)
        calls = [" ".join(c) for c in w["calls"]]
        self.assertEqual([c for c in calls if c.startswith("kubectl") or " -X " in c], [], "only reads so far")

    def test_a_missing_project_or_cluster_address_stops_before_any_call(self):
        for name in ("REPO", "BACKUP_HOST_SERVER"):
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                r, w = self.run_in(Path(tmp), world(), {name: None}, keep_calls=True)
                self.assertNotEqual(r.returncode, 0)
                self.assertIn(name, r.stderr)
                self.assertEqual(w["calls"], [])


def git(at, *argv):
    env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
    me = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
    subprocess.run(["git", "-C", str(at), *me, *argv], env=env, check=True, capture_output=True)


class Checkout(Script):
    """install-host.sh run from a real clone, with the real git."""

    USED = ("install-host.sh", "targets.json", "drives.json", "inventory.toml", "moon.yml", "Cargo.toml", "src/main.rs")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.top = Path(tmp.name).resolve()
        self.origin, self.clone = self.top / "origin", self.top / "it's a clone"
        for name in self.USED:
            self.write(self.origin, name, (HERE / name).read_text())
        self.write(self.origin, "test_scripts.py", "")
        (self.origin / "other").write_text("1")
        git(self.origin, "init", "-q", "-b", "main")
        self.commit(self.origin)
        git(self.top, "clone", "-q", str(self.origin), str(self.clone))

    def write(self, root, name, text):
        path = root / "tools/backup" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def commit(self, root):
        git(root, "add", ".")
        git(root, "commit", "-q", "-m", "x")

    def go(self):
        run = self.top / "run"
        run.mkdir(exist_ok=True)
        before = today(git=shutil.which("git"))
        r, w = self.run_in(run, before, {}, script=self.clone / "tools/backup/install-host.sh")
        if r.returncode:
            self.assert_stopped(r, ("Nothing was changed",))
            self.assertEqual(w, before)
        return r

    def assert_refused(self, *said):
        r = self.go()
        self.assertNotEqual(r.returncode, 0)
        for words in said:
            self.assertIn(words, r.stderr)
        return r.stderr

    def fix(self, stderr):
        """Runs the command the script gave."""
        [line] = [x for x in stderr.splitlines() if x.startswith("git -C ")]
        subprocess.run(["bash", "-c", line], check=True, capture_output=True)
        r = self.go()
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_other_commits_on_main_and_other_work_here_do_not_matter(self):
        (self.origin / "other").write_text("2")
        self.write(self.origin, "test_scripts.py", "new")
        self.commit(self.origin)
        (self.clone / "other").write_text("mine")
        self.write(self.clone, "test_scripts.py", "mine")
        self.write(self.clone, "notes.txt", "mine")
        r = self.go()
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_an_old_file_is_named_and_a_pull_fixes_it(self):
        self.write(self.origin, "src/main.rs", "new")
        self.commit(self.origin)
        (self.clone / "other").write_text("mine")
        said = self.assert_refused("\ntools/backup/src/main.rs\n", "pull --ff-only")
        self.assertNotIn("targets.json", said)
        self.fix(said)
        self.assertEqual((self.clone / "other").read_text(), "mine")

    def test_an_edit_a_deletion_and_a_local_revert_are_refused_though_head_has_mains_commit(self):
        def edit():
            self.write(self.clone, "targets.json", "{}")

        def staged():
            edit()
            git(self.clone, "add", ".")

        def delete():
            (self.clone / "tools/backup/targets.json").unlink()

        def committed():
            edit()
            self.commit(self.clone)

        for change in (edit, staged, delete, committed):
            with self.subTest(change=change.__name__):
                change()
                (self.clone / "other").write_text("mine")
                self.fix(self.assert_refused("\ntools/backup/targets.json\n", "restore --source=origin/main", "discards"))
                self.assertEqual((self.clone / "other").read_text(), "mine")

    def test_a_fetch_that_fails_is_not_called_an_old_checkout(self):
        self.origin.rename(self.top / "gone")
        said = self.assert_refused("could not fetch origin/main")
        self.assertNotIn("these files", said)


def script(name):
    text = Path(READERS).read_text().split(f"    {name}: |\n", 1)[1]
    body = re.split(r"^(?!        |$)", text, maxsplit=1, flags=re.M)[0]
    return textwrap.dedent(body)


@unittest.skipIf(os.name == "nt", "sh")
class Kubeconfig(unittest.TestCase):
    CA = base64.b64encode(b"a made-up certificate").decode()
    NOTICE = '{"type":"message","message":"Detected an AI agent environment, printing as NDJSON."}\n'

    def make(self, ca, **over):
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "ca").write_text(ca)
            token = base64.b64encode(b"made-up-token").decode()
            exe = Path(tmp, "kubectl")
            exe.write_text(f'#!/bin/sh\ncase "$*" in *token*) echo {token} ;; *) cat {tmp}/ca ;; esac\n')
            exe.chmod(0o755)
            env = {**os.environ, "PATH": f"{tmp}:{os.environ['PATH']}", "NS": "ns", "SECRET": "s", "SA": "sa"}
            env = {k: v for k, v in (env | {"BACKUP_HOST_SERVER": SERVER} | over).items() if v is not None}
            return subprocess.run(
                ["sh", str(HERE / "kubeconfig.sh")], env=env, capture_output=True, text=True, timeout=60
            )

    def test_the_certificate_and_token_are_printed(self):
        r = self.make(self.CA)
        self.assertEqual((r.returncode, r.stderr), (0, ""))
        self.assertIn(f"certificate-authority-data: {self.CA}\n", r.stdout)
        self.assertIn("token: made-up-token\n", r.stdout)
        self.assertIn(f"server: {SERVER}\n", r.stdout)

    def test_a_cluster_address_is_needed_and_has_no_default(self):
        r = self.make(self.CA, BACKUP_HOST_SERVER=None)
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(r.stdout, "")
        self.assertIn("BACKUP_HOST_SERVER", r.stderr)

    def test_a_certificate_that_is_not_base64_prints_no_kubeconfig(self):
        for ca in (self.NOTICE + self.CA, self.CA + "\n" + self.CA, "not base64", "a"):
            with self.subTest(ca):
                r = self.make(ca)
                self.assertEqual((r.returncode, r.stdout), (1, ""))
                self.assertIn("did not come back as base64", r.stderr)


class Minecraft:
    """A server's saving flag and the RCON port that reaches it, with Minecraft's own replies."""

    def __init__(self, replies):
        self.replies, self.seen, self.saving, self.conns = replies, [], True, []
        self.once = {}
        self.sock = socket.create_server(("127.0.0.1", 0))
        self.port = self.sock.getsockname()[1]
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            self.conns.append(conn)
            threading.Thread(target=self.serve, args=(conn,), daemon=True).start()

    def serve(self, conn):
        try:
            with conn, conn.makefile("rb") as f:
                while head := f.read(4):
                    data = f.read(struct.unpack("<i", head)[0])
                    kind, body = struct.unpack("<i", data[4:8])[0], data[8:-2].decode()
                    ok = kind != 3 or body == "right"
                    text = ""
                    if kind == 2:
                        self.seen.append(body)
                        text = self.run(body)
                        text = self.once.pop(body, self.replies.get(body, text))
                    if text is None:
                        continue
                    reply = struct.pack("<ii", 1 if ok else -1, 2 if kind == 3 else 0) + text.encode() + b"\0\0"
                    conn.sendall(struct.pack("<i", len(reply)) + reply)
        except OSError:
            pass

    def run(self, command):
        if command == "save-all flush":
            return "Saving the game (this may take a moment!)Saved the game"
        on = {"save-on": True, "save-off": False}[command]
        was, self.saving = self.saving, on
        if was == on:
            return f"Saving is already turned {'on' if on else 'off'}"
        return f"Automatic saving is now {'enabled' if on else 'disabled'}"

    def restart(self):
        self.saving = True
        for conn in self.conns:
            try:
                conn.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


@unittest.skipUnless(READERS, "BACKUP_READERS_FILE names the manifest that holds gate.py and save.py")
class SaveGate(unittest.TestCase):
    def setUp(self):
        os.environ["RCON_PASSWORD"] = "right"
        self.port, self.stop = 0, None
        self.addCleanup(self.gate_down)

    def gate_up(self, hold=60, tick=0.05):
        """A new gate process, as Kubernetes starts one: it remembers nothing."""
        self.gate = {"__name__": "gate"}
        exec(compile(script("gate.py"), "gate.py", "exec"), self.gate)
        self.gate.update(PORT=self.rcon.port, HOLD_SECONDS=hold, TICK_SECONDS=tick, TIMEOUT=2)
        self.name = next(iter(self.gate["SAVING"]))  # any server the gate holds
        for saving in self.gate["SAVING"].values():
            saving.host = "127.0.0.1"
        self.gate["Gate"].log_message = lambda *a: None
        self.gate["print"] = lambda *a: None
        self.http = self.gate["http"].server.ThreadingHTTPServer(("127.0.0.1", self.port), self.gate["Gate"])
        self.port, self.stop = self.http.server_port, threading.Event()
        threading.Thread(target=self.http.serve_forever, args=(0.05,), daemon=True).start()
        self.keeper = threading.Thread(target=self.gate["keep"], args=(self.stop,), daemon=True)
        self.keeper.start()

    def gate_down(self):
        if self.stop:
            self.stop.set()
            self.keeper.join()
            self.http.shutdown()
            self.http.server_close()
            self.stop = None

    def server(self, hold=60, tick=0.05, **replies):
        """A gate past its first release, in front of one server that answers for both."""
        self.rcon = Minecraft({k.replace("_", " "): v for k, v in replies.items()})
        self.addCleanup(self.rcon.sock.close)
        self.gate_up(hold, tick)
        self.wait_for(lambda: self.rcon.seen == ["save-on"] * 2)
        self.rcon.seen.clear()
        return self.rcon

    def wait_for(self, true, seconds=10):
        until = time.monotonic() + seconds
        while not true():
            self.assertLess(time.monotonic(), until, self.rcon.seen)
            time.sleep(0.02)

    def save(self, *argv):
        env = {**os.environ, "SAVE_GATE": f"http://127.0.0.1:{self.port}"}
        return subprocess.run([sys.executable, "-c", script("save.py"), *argv], env=env, capture_output=True, text=True, timeout=30)

    def test_hold_stops_saving_and_flushes_and_release_resumes(self):
        rcon = self.server()
        r = self.save(self.name, "hold")
        self.assertEqual((r.returncode, rcon.seen[:2]), (0, ["save-off", "save-all flush"]), r.stderr)
        self.assertIn("Saved the game", r.stdout)
        self.assertFalse(rcon.saving)
        self.assertEqual(self.save(self.name, "release").returncode, 0)
        self.assertTrue(rcon.saving)

    def assert_not_good(self, rcon, why):
        r = self.save(self.name, "release")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn(why, r.stderr)
        self.wait_for(lambda: rcon.saving)

    # What can happen to saving in the middle of a copy that the gate did not do.
    def meddle(self, rcon, *steps):
        for step in steps:
            rcon.restart() if step == "restart" else rcon.run(step)

    MEDDLING = [
        ("restart",),
        ("save-on",),
        ("restart", "save-on"),
        ("save-on", "restart"),
        ("restart", "save-off"),
        ("save-on", "restart", "save-off"),
    ]

    def test_saving_that_came_back_mid_copy_makes_the_copy_not_good(self):
        """Seen by the release alone, with no tick in between, and by a tick."""
        for tick in (60, 0.05):
            for steps in self.MEDDLING:
                with self.subTest(tick=tick, steps=steps):
                    rcon = self.server(tick=tick)
                    self.assertEqual(self.save(self.name, "hold").returncode, 0)
                    self.meddle(rcon, *steps)
                    self.assert_not_good(rcon, "no hold stood")
                    self.assertEqual(self.save(self.name, "hold").returncode, 0)
                    r = self.save(self.name, "release")
                    self.assertEqual(r.returncode, 0, r.stderr)
                    self.gate_down()

    def test_a_save_on_undone_by_hand_is_seen_at_a_tick_and_saving_is_not_left_off(self):
        rcon = self.server()
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        rcon.run("save-on")
        self.wait_for(lambda: "save-on" in rcon.seen)
        self.wait_for(lambda: rcon.saving)
        rcon.run("save-off")
        self.assert_not_good(rcon, "turned on during it")

    def test_a_reply_that_is_not_known_makes_the_copy_not_good(self):
        for tick in (60, 0.05):
            for command, reply in (("save-on", "\ufffd\ufffd"), ("save-on", ""), ("save-on", "Done"), ("save-on", None)):
                with self.subTest(tick=tick, reply=reply):
                    rcon = self.server(tick=tick)
                    self.assertEqual(self.save(self.name, "hold").returncode, 0)
                    rcon.replies[command] = reply
                    self.assertNotEqual(self.save(self.name, "release").returncode, 0)
                    self.gate_down()

    def test_a_hold_with_a_reply_that_is_not_known_fails(self):
        for command in ("save-off", "save-all flush"):
            with self.subTest(command=command):
                rcon = self.server()
                rcon.replies[command] = "?"
                r = self.save(self.name, "hold")
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("unknown reply", r.stderr)
                self.assert_not_good(rcon, "the hold failed")
                self.gate_down()

    def test_a_check_that_gets_no_known_reply_ends_the_hold(self):
        rcon = self.server()
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        rcon.replies["save-off"] = "?"
        self.wait_for(lambda: "save-on" in rcon.seen)
        self.assert_not_good(rcon, "unknown reply")

    LIST = "There are 0 of a max of 20 players online: "

    def test_one_unknown_reply_is_asked_for_again_on_the_same_connection(self):
        for reply in ("", self.LIST):
            with self.subTest(reply=reply):
                rcon = self.server(tick=60)
                rcon.once = {"save-off": reply, "save-all flush": reply}
                r = self.save(self.name, "hold")
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual(rcon.seen, ["save-off"] * 2 + ["save-all flush"] * 2)
                conns = len(rcon.conns)
                r = self.save(self.name, "release")
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual(len(rcon.conns), conns)
                self.gate_down()

    def test_a_lost_reply_to_the_check_ends_the_hold(self):
        """The check's own save-off undid the save-on, so asking again would say "already off"."""
        for reply in ("", self.LIST):
            for steps in ((), ("save-on",)):
                with self.subTest(reply=reply, steps=steps):
                    rcon = self.server(tick=60)
                    self.assertEqual(self.save(self.name, "hold").returncode, 0)
                    self.meddle(rcon, *steps)
                    rcon.seen.clear()
                    rcon.once["save-off"] = reply
                    self.gate["SAVING"][self.name].tick()
                    self.assertEqual(rcon.seen, ["save-off", "save-on"])
                    self.assert_not_good(rcon, "unknown reply")
                    self.gate_down()

    def test_a_mixed_reply_that_says_saving_was_on_ends_the_hold(self):
        rcon = self.server(tick=60)
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        rcon.once["save-off"] = "Automatic saving is now disabled" + self.LIST
        self.gate["SAVING"][self.name].tick()
        self.assert_not_good(rcon, "turned on during it")

    def test_a_release_with_an_unknown_reply_says_so_and_is_not_good(self):
        rcon = self.server(tick=60)
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        rcon.once["save-on"] = ""
        self.assert_not_good(rcon, "unknown reply")

    def test_a_flush_that_failed_fails_the_hook(self):
        self.server(**{"save-all_flush": "Unable to save the game (is there enough disk space?)"})
        r = self.save(self.name, "hold")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("Unable to save", r.stderr)

    def test_a_gate_down_at_the_end_turns_saving_on_when_it_is_back(self):
        rcon = self.server()
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        self.gate_down()
        self.assertNotEqual(self.save(self.name, "release").returncode, 0)
        self.assertNotIn("save-on", rcon.seen)
        self.gate_up()
        self.wait_for(lambda: "save-on" in rcon.seen)

    def test_a_hold_nobody_releases_runs_out_and_its_copy_is_not_good(self):
        rcon = self.server(hold=1)
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        self.assertNotIn("save-on", rcon.seen)
        self.wait_for(lambda: "save-on" in rcon.seen)
        late = self.save(self.name, "release")
        self.assertNotEqual(late.returncode, 0)
        self.assertIn("no hold stood", late.stderr)

    def test_a_gate_restarted_during_a_hold_turns_saving_on_and_the_copy_is_not_good(self):
        rcon = self.server()
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        self.gate_down()
        self.gate_up()
        self.wait_for(lambda: rcon.seen.count("save-on") == 2)
        r = self.save(self.name, "release")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("no hold stood", r.stderr)
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        self.assertEqual(self.save(self.name, "release").returncode, 0, "the next copy is good again")

    def test_a_release_the_server_did_not_take_is_sent_again(self):
        rcon = self.server()
        rcon.replies["save-on"] = "Unable to"
        self.assertEqual(self.save(self.name, "hold").returncode, 0)
        self.assertNotEqual(self.save(self.name, "release").returncode, 0)
        self.wait_for(lambda: rcon.seen.count("save-on") > 2)
        rcon.replies.clear()
        self.wait_for(lambda: self.gate["SAVING"][self.name].release_at is None)

    def test_no_other_server_or_command_gets_through(self):
        rcon = self.server()
        for argv in ((self.name, "stop"), (self.name, "op me"), ("not-a-server", "hold"), (self.name, "hold/x")):
            with self.subTest(argv=argv):
                self.assertNotEqual(self.save(argv[0], argv[1].replace(" ", "%20")).returncode, 0)
        self.assertEqual(rcon.seen, [])

    def test_a_refused_password_or_a_server_that_is_down_fails(self):
        rcon = self.server()
        os.environ["RCON_PASSWORD"] = "wrong"
        self.assertIn("password", self.save(self.name, "hold").stderr)
        rcon.sock.close()
        self.assertNotEqual(self.save(self.name, "hold").returncode, 0)


if __name__ == "__main__":
    unittest.main()
