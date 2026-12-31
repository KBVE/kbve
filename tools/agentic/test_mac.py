import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import mac  # noqa: E402

IDLE = """\
    1     0 /sbin/launchd
 7000     1 /Users/runner/actions-runner/bin/Runner.Listener run --startuptype service
26556     1 /Users/runner/runners/forgejo-runner daemon
  900     1 /bin/zsh -l
"""

BUSY = IDLE + """\
 7001  7000 /Users/runner/actions-runner/bin/Runner.Worker spawnclient 120 121
 7002  7001 cargo build --release
"""


class Jobs(unittest.TestCase):
    def test_an_idle_runner_holds_no_job(self):
        self.assertEqual(mac.jobs(mac.parse_ps(IDLE)), [])

    def test_a_process_under_a_runner_is_a_job(self):
        self.assertEqual(mac.jobs(mac.parse_ps(BUSY)), ["Runner.Listener"])

    def test_a_forgejo_runner_with_a_process_under_it_is_a_job_too(self):
        rows = mac.parse_ps(IDLE + "91000 26556 /bin/sh -c make\n")
        self.assertEqual(mac.jobs(rows), ["forgejo-runner"])

    def test_a_runner_name_in_an_argument_is_not_a_runner(self):
        rows = mac.parse_ps("10 1 vim Runner.Listener\n11 10 less\n")
        self.assertEqual(mac.jobs(rows), [])

    def test_a_line_ps_cut_short_is_skipped(self):
        self.assertEqual(mac.parse_ps("   \nPID PPID\n12 1\n"), [])


WORKER = """\
  500     1 claude -p fix it
  501   500 cargo build
  502   501 rustc --crate-name x
  600     1 /bin/zsh -l
"""


class Yield(unittest.TestCase):
    def setUp(self):
        self.calls = []

    def apply(self, pid, on):
        self.calls.append((pid, on))
        return True

    def test_the_tree_is_the_worker_and_what_it_started(self):
        self.assertEqual(mac.tree(mac.parse_ps(WORKER), 500), {500, 501, 502})

    def test_a_ci_job_sends_the_worker_to_the_background(self):
        held = mac.step(mac.parse_ps(BUSY + WORKER), 500, set(), self.apply)
        self.assertEqual(held, {500, 501, 502})
        self.assertEqual({p for p, on in self.calls if on}, {500, 501, 502})

    def test_only_new_processes_are_touched_while_held(self):
        mac.step(mac.parse_ps(BUSY + WORKER), 500, {500, 501}, self.apply)
        self.assertEqual(self.calls, [(502, True)])

    def test_the_job_ending_brings_the_worker_back(self):
        held = mac.step(mac.parse_ps(IDLE + WORKER), 500, {500, 501, 502, 999}, self.apply)
        self.assertEqual(held, set())
        self.assertEqual(sorted(self.calls), [(500, False), (501, False), (502, False)])

    def test_the_ci_job_itself_is_never_touched(self):
        mac.step(mac.parse_ps(BUSY + WORKER), 500, set(), self.apply)
        self.assertFalse({p for p, _ in self.calls} & {7000, 7001, 7002})

    def test_a_gone_worker_holds_nothing(self):
        self.assertEqual(mac.step(mac.parse_ps(BUSY), 500, {500}, self.apply), set())
        self.assertEqual(self.calls, [])

    def test_a_refused_pid_is_tried_again(self):
        held = mac.step(mac.parse_ps(BUSY + WORKER), 500, set(), lambda p, on: p != 502)
        self.assertEqual(held, {500, 501})


STATUS = """{"type":"message","message":"Detected an AI agent environment"}
{
  "node": {"is_installed": true, "config_version": "24.22.3"},
  "pnpm": {"is_installed": false, "config_version": "12.14.0"},
  "rust": {"is_installed": false, "config_version": "1.101.0"}
}
"""
RUSTUP = "1.100.0-aarch64-apple-darwin\n1.101.0-aarch64-apple-darwin (active)\n"


class Pins(unittest.TestCase):
    def test_status_is_read_past_message_lines(self):
        self.assertEqual(set(mac.proto_status(STATUS)), {"node", "pnpm", "rust"})
        self.assertEqual(mac.proto_status(None), {})
        self.assertEqual(mac.proto_status("{\n broken"), {})

    def test_rust_is_asked_of_rustup_not_proto(self):
        self.assertEqual(mac.missing_pins(mac.proto_status(STATUS), "1.101.0", RUSTUP), ["pnpm 12.14.0"])

    def test_a_channel_rustup_lacks_is_missing(self):
        self.assertEqual(mac.missing_pins({}, "1.102.0", RUSTUP), ["rust 1.102.0"])
        self.assertEqual(mac.missing_pins({}, "1.10.0", "1.100.0-aarch64-apple-darwin\n"), ["rust 1.10.0"])

    def test_the_channel_is_read_from_the_pin(self):
        text = '[toolchain]\nchannel = "1.101.0"\ncomponents = ["clippy"]\n'
        self.assertEqual(mac.CHANNEL.search(text)[1], "1.101.0")


class Agent(unittest.TestCase):
    def test_the_agent_runs_the_loop_on_the_login_as_a_worker(self):
        p = mac.plist(Path("/w"), Path("/w/.git/agentic"), "/usr/bin")
        runner = str(Path("/w") / "tools" / "agentic" / "runner.py")
        self.assertEqual(p["ProgramArguments"], ["/usr/bin/env", "python3", runner, "loop"])
        self.assertEqual(p["EnvironmentVariables"]["CLAUDE_AUTH"], "login")
        self.assertEqual(p["EnvironmentVariables"]["KBVE_AGENT_ROLE"], "worker")
        self.assertTrue(p["KeepAlive"])
        self.assertGreaterEqual(p["ThrottleInterval"], 60)

    def test_it_is_a_valid_plist(self):
        import plistlib

        data = plistlib.dumps(mac.plist(Path("/w"), Path("/l"), "/usr/bin"))
        self.assertEqual(plistlib.loads(data)["Label"], mac.LABEL)


class Power(unittest.TestCase):
    def test_battery(self):
        self.assertTrue(mac.on_battery("Now drawing from 'Battery Power'\n"))
        self.assertFalse(mac.on_battery("Now drawing from 'AC Power'\n"))
        self.assertFalse(mac.on_battery(None))

    def test_sleep_zero_is_never(self):
        self.assertFalse(mac.sleeps(" sleep                0 (sleep prevented by powerd)\n"))
        self.assertTrue(mac.sleeps(" displaysleep 10\n sleep 1\n"))
        self.assertFalse(mac.sleeps(" displaysleep 10\n"))


class Reasons(unittest.TestCase):
    def test_free(self):
        self.assertEqual(mac.reasons([], 160.0, 70, False), [])

    def test_each_reason_is_named(self):
        why = mac.reasons(["Runner.Listener"], 12.0, 10, True)
        self.assertEqual(len(why), 4)
        self.assertIn("Runner.Listener is running a job", why)

    def test_an_unread_value_is_no_reason(self):
        self.assertEqual(mac.reasons([], None, None, False), [])


class Queue(unittest.TestCase):
    def test_the_runner_takes_from_the_service_only_with_url_and_key(self):
        url = "https://agent.example.test/agent"
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ, {}, clear=True):
            top = Path(d)
            self.assertFalse(mac.queue_check(top)[1])
            self.assertIn("tags macos rust", mac.queue_check(top)[2])
            (top / ".env.machine").write_text(f"KBVE_AGENT_URL={url}\n")
            self.assertIn("KBVE_MACHINE_KEY", mac.queue_check(top)[2])
            (top / ".env.machine").write_text(f"KBVE_AGENT_URL={url}\nKBVE_MACHINE_KEY=kbvem_x\n")
            self.assertEqual(mac.queue_check(top), ("runner takes from kbve-agent", True, url))


class Hook(unittest.TestCase):
    """Whether the pre-push git would run here is, or is husky's stub for, the role guard."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.top = Path(tmp.name)
        env = mock.patch.dict(os.environ, {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull})
        env.start()
        self.addCleanup(env.stop)
        subprocess.run(["git", "init", "-q", str(self.top)], check=True)

    def write(self, where, text):
        path = self.top / where
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def hooks_path(self, value):
        subprocess.run(["git", "-C", str(self.top), "config", "core.hooksPath", value], check=True)

    def test_none_is_not_installed(self):
        self.assertFalse(mac.hook_installed(self.top))

    def test_the_hook_in_the_git_dir_counts_only_if_it_is_the_guard(self):
        self.write(".git/hooks/pre-push", "exec tools/hooks/pre-push\n")
        self.assertTrue(mac.hook_installed(self.top))
        self.write(".git/hooks/pre-push", "exec git lfs pre-push\n")
        self.assertFalse(mac.hook_installed(self.top))

    def test_husky_runs_the_guard_through_the_script_its_stub_names(self):
        self.hooks_path(".husky/_")
        self.write(".husky/_/pre-push", '. "$(dirname "$0")/h"\n')
        self.assertFalse(mac.hook_installed(self.top))
        self.write(".husky/pre-push", "printf '%s\\n' \"$refs\" | tools/hooks/pre-push --guard\n")
        self.assertTrue(mac.hook_installed(self.top))

    def test_a_hook_in_a_dir_git_does_not_read_does_not_count(self):
        self.write(".git/hooks/pre-push", "exec tools/hooks/pre-push\n")
        self.hooks_path(".husky/_")
        self.write(".husky/pre-push", "tools/hooks/pre-push --guard\n")
        # husky never ran here: .husky/_ is missing, so git runs no pre-push at all.
        self.assertFalse(mac.hook_installed(self.top))


if __name__ == "__main__":
    unittest.main()
