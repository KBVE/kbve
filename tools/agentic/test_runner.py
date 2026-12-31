import http.client
import http.server
import json
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import runner  # noqa: E402

SPEC = json.dumps({"engine": "claude", "prompt": "fix the typo", "check": "true"})


class Child:
    def __init__(self, code):
        self.code = code

    def poll(self):
        return self.code

    def wait(self):
        return self.code

    def terminate(self):
        pass


class Spawn:
    def __init__(self, *codes):
        self.codes = list(codes)
        self.ran = []

    def __call__(self, cmd, cwd=None):
        self.ran.append(cmd)
        return Child(self.codes.pop(0))


class QueueTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.q = runner.Queue(Path(self.dir.name) / "queue.json")

    def tearDown(self):
        self.dir.cleanup()

    def state(self, slug="a"):
        return next(t for t in self.q.list() if t["slug"] == slug)["state"]


class Leases(QueueTest):
    def test_a_task_has_one_holder(self):
        self.q.add("a", SPEC, 0)
        self.assertEqual(self.q.take(0)["attempt"], 1)
        self.assertIsNone(self.q.take(1))

    def test_one_slug_is_queued_once(self):
        self.assertTrue(self.q.add("a", SPEC, 0))
        self.assertFalse(self.q.add("a", SPEC, 0))

    def test_a_lapsed_lease_is_lost_and_not_taken_again(self):
        self.q.add("a", SPEC, 0)
        lease = self.q.take(0)
        self.assertIsNone(self.q.take(runner.LEASE_SECS + 1))
        self.assertEqual(self.state(), "lost")
        self.assertFalse(self.q.finish(lease, True, "late", runner.LEASE_SECS + 2))

    def test_a_check_in_keeps_the_lease(self):
        self.q.add("a", SPEC, 0)
        lease = self.q.take(0)
        self.assertTrue(self.q.check_in(lease, runner.LEASE_SECS - 1))
        self.assertTrue(self.q.finish(lease, True, "ok", 2 * runner.LEASE_SECS - 2))
        self.assertEqual(self.state(), "done")

    def test_an_older_attempt_is_refused_after_a_requeue(self):
        self.q.add("a", SPEC, 0)
        old = self.q.take(0)
        self.q.take(runner.LEASE_SECS + 1)
        self.assertTrue(self.q.requeue("a", runner.LEASE_SECS + 2))
        new = self.q.take(runner.LEASE_SECS + 3)
        self.assertEqual(new["attempt"], 2)
        self.assertFalse(self.q.check_in(old, runner.LEASE_SECS + 4))
        self.assertTrue(self.q.check_in(new, runner.LEASE_SECS + 4))

    def test_a_held_task_is_not_requeued(self):
        self.q.add("a", SPEC, 0)
        self.q.take(0)
        self.assertFalse(self.q.requeue("a", 1))


class Specs(unittest.TestCase):
    def test_an_unknown_engine_or_no_prompt_is_refused(self):
        with self.assertRaises(ValueError):
            runner.spec_of('{"engine": "sh", "prompt": "x"}')
        with self.assertRaises(ValueError):
            runner.spec_of('{"engine": "claude"}')

    def test_a_misspelt_or_mistyped_field_is_refused(self):
        for more in ({"mr_": False}, {"mr": "false"}, {"check": None}, {"allow": "ls"}, {"allow": [1]}):
            with self.assertRaises(ValueError, msg=more):
                runner.spec_of(json.dumps({"prompt": "p", **more}))
        with self.assertRaises(ValueError):
            runner.spec_of("[]")

    def test_the_run_carries_check_subject_and_allow(self):
        spec = runner.spec_of(json.dumps({"prompt": "p", "check": "c", "allow": ["pnpm vitest"]}))
        run, pr = runner.commands(Path("/w"), "s", spec)
        tail = run[run.index("/w/tools/claude/claude.py"):]
        self.assertEqual(tail, ["/w/tools/claude/claude.py", "run", "s", "p",
                                "--check", "c", "--allow", "pnpm vitest"])
        self.assertEqual(pr[-3:], ["/w/tools/claude/claude.py", "pr", "s"])

    def test_a_mac_runs_the_engine_under_yield(self):
        saved = sys.platform
        try:
            sys.platform = "darwin"
            run, _ = runner.commands(Path("/w"), "s", {"prompt": "p"})
        finally:
            sys.platform = saved
        self.assertEqual(run[2:4], ["yield", "--"])


    def test_windows_starts_the_engine_through_uv(self):
        with mock.patch.object(sys, "platform", "win32"):
            run, pr = runner.commands(Path("/w"), "s", {"prompt": "p"})
        for cmd in (run, pr):
            self.assertEqual(cmd[:5], ["uv", "run", "--quiet", "--script", "/w/tools/claude/claude.py"])


class Add(unittest.TestCase):
    def queued(self, *flags):
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(runner.os.environ):
            path = Path(d, "q.json")
            self.assertEqual(runner.main(["--queue", str(path), "add", "s", "p", *flags]), 0)
            return json.loads(json.loads(path.read_text())[0]["spec"])

    def test_a_trial_is_asked_for_by_no_pr_or_by_its_old_name(self):
        self.assertEqual(self.queued(), {"engine": "claude", "prompt": "p"})
        # The key stays "mr" on the wire: agent.proto and the dashboard's queue form write it.
        self.assertEqual(self.queued("--no-pr"), {"engine": "claude", "prompt": "p", "mr": False})
        self.assertEqual(self.queued("--no-mr"), {"engine": "claude", "prompt": "p", "mr": False})


class Account(unittest.TestCase):
    def main_on(self, platform, **env):
        with (tempfile.TemporaryDirectory() as d, mock.patch.object(sys, "platform", platform),
              mock.patch.dict(runner.os.environ, env), mock.patch.object(runner.Queue, "list", return_value=[])):
            for k in {"CLAUDE_AUTH", "KBVE_AGENT_ROLE"} - set(env):
                runner.os.environ.pop(k, None)
            runner.main(["--queue", str(Path(d, "q.json")), "list"])
            return runner.os.environ.get("CLAUDE_AUTH"), runner.os.environ.get("KBVE_AGENT_ROLE")

    def test_windows_works_on_its_claude_code_sign_in(self):
        self.assertEqual(self.main_on("win32"), ("login", "worker"))
        self.assertEqual(self.main_on("win32", CLAUDE_AUTH="key")[0], "key")
        self.assertEqual(self.main_on("linux"), (None, None))


class WindowsBusy(unittest.TestCase):
    def busy(self, now=60, **status):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d, "status.json")
            if status:
                path.write_text(json.dumps({"checked_at": "1970-01-01T00:00:00.0000000Z", **status}))
            return runner.windows_busy(path, now)

    def test_a_stream_a_game_or_ci_is_busy(self):
        self.assertEqual(self.busy(busy=["stream", "ci"], problems=[]), ["stream", "ci"])
        self.assertEqual(self.busy(busy=[], problems=[]), [])

    def test_only_problems_that_touch_a_task_count(self):
        self.assertEqual(self.busy(busy=[], problems=["no-hevc", "vibeshine-down", "disk-low"]), ["disk-low"])
        self.assertEqual(self.busy(busy=[], problems=["viewers-unknown"]), ["viewers-unknown"])

    def test_no_fresh_status_is_busy(self):
        self.assertTrue(self.busy())
        self.assertTrue(self.busy(busy=[]))
        self.assertTrue(self.busy(now=runner.STATUS_SECS, busy=[], problems=[]))


class Work(QueueTest):
    def lease(self):
        self.q.add("a", SPEC, 0)
        return self.q.take(0)

    def test_a_passing_run_opens_its_pr_and_is_done(self):
        spawn = Spawn(0, 0)
        self.assertTrue(runner.work(self.q, self.lease(), Path("/w"), spawn=spawn, clock=lambda: 1))
        self.assertEqual(spawn.ran[1][-2:], ["pr", "a"])
        self.assertEqual(self.state(), "done")

    def test_a_trial_opens_no_pr(self):
        self.q.add("t", json.dumps({"prompt": "p", "mr": False}), 0)
        spawn = Spawn(0)
        self.assertTrue(runner.work(self.q, self.q.take(0), Path("/w"), spawn=spawn, clock=lambda: 1))
        self.assertEqual(len(spawn.ran), 1)
        self.assertEqual(self.state("t"), "done")

    def test_a_failing_run_opens_no_pr(self):
        spawn = Spawn(1)
        self.assertFalse(runner.work(self.q, self.lease(), Path("/w"), spawn=spawn, clock=lambda: 1))
        self.assertEqual(len(spawn.ran), 1)
        self.assertEqual(self.state(), "failed")

    def test_a_bad_spec_fails_without_running(self):
        self.q.add("b", '{"engine": "sh", "prompt": "x"}', 0)
        spawn = Spawn()
        self.assertFalse(runner.work(self.q, self.q.take(0), Path("/w"), spawn=spawn, clock=lambda: 1))
        self.assertEqual(spawn.ran, [])
        self.assertEqual(self.state("b"), "failed")


class Running:
    def __init__(self):
        self.code = None

    def poll(self):
        return self.code

    def wait(self):
        while self.code is None:
            pass
        return self.code

    def terminate(self):
        self.code = -15


class LostLease(QueueTest):
    @unittest.skipUnless(sys.platform == "win32", "Windows leaves children running")
    def test_stop_ends_the_engines_children(self):
        code = ("import subprocess, sys; p = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)']);"
                "print(p.pid, flush=True); p.wait()")
        child = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE, text=True)
        self.addCleanup(child.stdout.close)
        inner = int(child.stdout.readline())
        self.assertTrue(runner.claims.started(inner))
        runner.stop(child)
        child.wait(timeout=10)
        for _ in range(50):
            if runner.claims.started(inner) is False:
                return
            time.sleep(0.1)
        self.fail("the engine's child still runs")

    def test_a_lost_lease_stops_the_engine_and_reports_nothing(self):
        self.q.add("a", SPEC, 0)
        lease = self.q.take(0)
        child = Running()
        later = runner.LEASE_SECS + 1
        with mock.patch.object(runner, "stop", Running.terminate):
            self.assertFalse(runner.work(self.q, lease, Path("/w"), spawn=lambda cmd, cwd=None: child,
                                         clock=lambda: later, every=0))
        self.assertEqual(child.code, -15)
        self.assertEqual(self.state(), "lost")


    def test_an_engine_does_not_outlive_a_broken_keeper(self):
        self.q.add("a", SPEC, 0)
        lease = self.q.take(0)
        child = Running()
        with (mock.patch.object(runner, "stop", Running.terminate),
              mock.patch.object(threading, "excepthook"),
              mock.patch.object(self.q, "check_in", side_effect=RuntimeError("broken"))):
            self.assertFalse(runner.work(self.q, lease, Path("/w"), spawn=lambda cmd, cwd=None: child,
                                         clock=lambda: 1, every=0))
        self.assertEqual(child.code, -15)


class Once(QueueTest):
    def test_a_busy_machine_takes_nothing(self):
        self.q.add("a", SPEC, 0)
        self.assertIsNone(runner.once(self.q, Path("/w"), clock=lambda: 0,
                                      busy=lambda top: ["Runner.Listener is running a job"]))
        self.assertEqual(self.state(), "queued")

    def test_an_empty_queue_is_nothing_to_do(self):
        self.assertIsNone(runner.once(self.q, Path("/w"), clock=lambda: 0, busy=lambda top: []))


class FakeServer:
    """Answers the machine routes as kbve-agent does, recording each call."""

    def __init__(self, answers):
        self.answers = answers
        self.calls = []

    def __call__(self, req, timeout=None):
        route = req.full_url.rsplit("/", 1)[-1]
        self.calls.append((route, req.headers.get("Authorization"), json.loads(req.data)))
        answer = self.answers[route]
        if isinstance(answer, list):
            answer = answer.pop(0)
        if isinstance(answer, Exception):
            raise answer
        class Res:
            def read(self):
                return json.dumps(answer).encode()

            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

        return Res()


class ServiceTest(unittest.TestCase):
    def service(self, **answers):
        self.server = FakeServer(answers)
        self.now = 0
        return runner.Service("https://agent.example/", "kbvem_k", opener=self.server,
                              sleep=self.sleep, tick=lambda: self.now)

    def sleep(self, secs):
        self.now += secs

    @staticmethod
    def refusal(code):
        return urllib.error.HTTPError("https://agent.example/", code, "no", {}, None)

    @staticmethod
    def held(until=600):
        return {"task": 7, "attempt": 2, "slug": "a", "until": until}

    def test_a_take_carries_the_key_and_gives_a_lease(self):
        s = self.service(take={"lease": {"task": 7, "attempt": 2}, "slug": "a", "spec": SPEC, "lease_until": 9})
        lease = s.take(0)
        self.assertEqual((lease["task"], lease["attempt"], lease["slug"]), (7, 2, "a"))
        self.assertEqual(self.server.calls[0][1], "Bearer kbvem_k")

    def test_nothing_to_take_is_none(self):
        self.assertIsNone(self.service(take={}).take(0))

    def test_check_in_reads_messages_once_and_reports_the_lease(self):
        s = self.service(**{"check-in": {"held": True, "messages": [{"id": 4, "sender": "owner", "body": "go"}]}})
        lease = self.held()
        self.assertTrue(s.check_in(lease, 0))
        self.assertEqual(lease["seen"], 4)
        s.check_in(lease, 0)
        self.assertEqual(self.server.calls[1][2], {"lease": {"task": 7, "attempt": 2}, "seen": 4, "status": "running a"})

    def test_a_lost_lease_stops_the_run(self):
        self.assertFalse(self.service(**{"check-in": {}}).check_in({"task": 1, "attempt": 1, "slug": "a"}, 0))

    def test_an_outage_is_waited_out_only_as_long_as_the_lease(self):
        for down in (urllib.error.URLError("down"), http.client.RemoteDisconnected("gone"),
                     http.client.IncompleteRead(b""), self.refusal(502)):
            s = self.service(**{"check-in": down})
            self.assertTrue(s.check_in(self.held(), 599), down)
            self.assertFalse(s.check_in(self.held(), 600), down)

    def test_a_check_in_renews_the_lease_here_too(self):
        lease = self.held()
        self.service(**{"check-in": {"held": True}}).check_in(lease, 300)
        self.assertEqual(lease["until"], 300 + runner.LEASE_SECS)

    def test_a_revoked_key_stops_the_run_at_once(self):
        self.assertFalse(self.service(**{"check-in": self.refusal(401)}).check_in(self.held(), 0))

    def test_a_result_is_sent_again_after_an_outage(self):
        s = self.service(finish=[self.refusal(502), http.client.RemoteDisconnected("gone"), {"accepted": True}])
        self.assertTrue(s.finish(self.held(), True, "pr opened", 0))
        self.assertEqual(len(self.server.calls), 3)

    def test_a_result_is_given_up_when_refused_or_the_lease_is_over(self):
        self.assertFalse(self.service(finish=self.refusal(401)).finish(self.held(), True, "", 0))
        self.assertEqual(len(self.server.calls), 1)
        self.assertFalse(self.service(finish=urllib.error.URLError("down")).finish(self.held(), True, "", 0))
        self.assertEqual(self.now, runner.LEASE_SECS)

    def test_the_key_goes_over_https_or_to_this_machine_only(self):
        for url in ("http://agent.example.test/agent", "http://localhost.example", "ftp://localhost", "agent.example.test"):
            with self.assertRaises(ValueError, msg=url):
                runner.Service(url, "kbvem_k")
        runner.Service("http://127.0.0.1:8080", "kbvem_k")

    def test_a_redirect_is_not_followed(self):
        asked = []

        class Moved(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                # Unread, the body would reset the connection under the client on Windows.
                self.rfile.read(int(self.headers.get("Content-Length") or 0))
                asked.append(self.path)
                self.send_response(302)
                self.send_header("Location", "/elsewhere")
                self.end_headers()

            do_GET = do_POST

            def log_message(self, *a):
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), Moved)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        with self.assertRaises(urllib.error.HTTPError) as got:
            runner.Service(f"http://127.0.0.1:{server.server_port}", "kbvem_k").take(0)
        got.exception.close()
        self.assertEqual(asked, ["/v1/machine/take"])

    def test_finish_sends_the_outcome(self):
        s = self.service(finish={"accepted": True})
        self.assertTrue(s.finish({"task": 7, "attempt": 2, "slug": "a"}, True, "pr opened", 0))
        self.assertEqual(self.server.calls[0][2], {"lease": {"task": 7, "attempt": 2}, "done": True, "summary": "pr opened"})

    def test_a_runner_holding_nothing_says_why(self):
        s = self.service(take={}, report={})
        runner.once(s, Path("/w"), clock=lambda: 0, busy=lambda top: ["Runner.Listener is running a job"])
        runner.once(s, Path("/w"), clock=lambda: 0, busy=lambda top: [])
        said = [(route, body) for route, _, body in self.server.calls]
        self.assertEqual(said, [
            ("report", {"status": "busy: Runner.Listener is running a job"}),
            ("take", {}),
            ("report", {"status": "idle"}),
        ])

    def test_an_unreachable_board_is_not_an_error(self):
        self.service(report=urllib.error.URLError("down")).report("idle")


class Source(unittest.TestCase):
    def test_the_service_is_used_only_with_url_and_key(self):
        import os
        from unittest import mock

        with tempfile.TemporaryDirectory() as d:
            top = Path(d)
            with mock.patch.dict(os.environ, {"KBVE_AGENT_URL": "https://a", "KBVE_MACHINE_KEY": "kbvem_x"}):
                self.assertIsInstance(runner.source(top), runner.Service)
                self.assertIsInstance(runner.source(top, top / "q.json"), runner.Queue)
            with mock.patch.dict(os.environ, {"KBVE_AGENT_URL": "https://a"}, clear=True):
                (top / ".env.machine").write_text("KBVE_MACHINE_KEY='kbvem_f'\n")
                self.assertEqual(runner.source(top).key, "kbvem_f")
            with mock.patch.dict(os.environ, {}, clear=True):
                (top / ".env.machine").write_text("KBVE_AGENT_URL=https://agent.example.test/agent\nKBVE_MACHINE_KEY=kbvem_f\n")
                got = runner.source(top)
                self.assertEqual((got.url, got.key), ("https://agent.example.test/agent", "kbvem_f"))
                (top / ".env.machine").unlink()
                with mock.patch.object(runner, "default_queue", return_value=top / "q.json"):
                    self.assertIsInstance(runner.source(top), runner.Queue)

    def test_a_key_put_in_place_while_looping_is_taken_up(self):
        import os
        from unittest import mock

        class Stop(Exception):
            pass

        with tempfile.TemporaryDirectory() as d:
            top = Path(d)
            seen, passes = [], iter([None, Stop()])

            def sleep(_):
                (top / ".env.machine").write_text("KBVE_AGENT_URL=https://agent.example.test/agent\nKBVE_MACHINE_KEY=kbvem_f\n")
                if (step := next(passes)) is not None:
                    raise step

            with mock.patch.dict(os.environ, {}, clear=True), \
                    mock.patch.object(runner, "default_queue", return_value=top / "q.json"), \
                    mock.patch.object(runner, "once", side_effect=lambda src, _: seen.append(type(src))):
                with self.assertRaises(Stop):
                    runner.loop(top, None, 300, sleep=sleep)
            self.assertEqual(seen, [runner.Queue, runner.Service])


if __name__ == "__main__":
    unittest.main()
