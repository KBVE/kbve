"""What claims asks of processes and its lock; runs on Windows too."""

import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "hooks")]
import claims  # noqa: E402

try:
    import claim_guard  # noqa: E402
except ModuleNotFoundError as e:
    # The hook guard is tools/hooks, which comes over after this folder does.
    if e.name != "claim_guard":
        raise
    claim_guard = None

LOCKED = f"""
import sys, time
sys.path.insert(0, {str(HERE)!r})
import claims
with claims.guard(sys.argv[1]):
    print("in", flush=True)
    time.sleep(60)
"""


def child(*args):
    p = subprocess.Popen([sys.executable, "-c", *args], stdout=subprocess.PIPE, text=True)
    p.stdout.readline()
    return p


class Process(unittest.TestCase):
    def sleeper(self):
        p = child("import time; print('up', flush=True); time.sleep(60)")
        self.addCleanup(p.stdout.close)
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        return p

    def test_asking_after_a_process_leaves_it_running(self):
        p = self.sleeper()
        self.assertLess(abs(claims.started(p.pid) - time.time()), 30)
        time.sleep(0.5)
        self.assertIsNone(p.poll())

    @unittest.skipIf(claim_guard is None, "tools/hooks/claim_guard.py is not in this tree")
    def test_the_hook_guard_asking_for_a_parent_leaves_it_running_too(self):
        p = self.sleeper()
        self.assertEqual(claim_guard.parent(p.pid), os.getpid())
        time.sleep(0.5)
        self.assertIsNone(p.poll())

    def test_an_exited_process_is_gone_even_while_its_handle_is_held(self):
        p = child("print('up', flush=True)")
        self.addCleanup(p.stdout.close)
        p.wait()
        self.assertFalse(claims.live(p.pid, None))

    @unittest.skipUnless(sys.platform == "win32", "elsewhere this is os.nice")
    def test_a_process_that_yields_hands_that_to_its_children(self):
        ask = ("import sys; sys.path.insert(0, sys.argv[1]); import windows;"
               "print(windows.k32.GetPriorityClass(windows.k32.GetCurrentProcess()))")
        run = ("import subprocess, sys; sys.path.insert(0, sys.argv[1]); import windows; windows.yield_cpu();"
               "subprocess.run([sys.executable, '-c', sys.argv[2], sys.argv[1]], check=True)")
        out = subprocess.check_output([sys.executable, "-c", run, str(HERE), ask], text=True)
        self.assertEqual(int(out), claims.windows.BELOW_NORMAL)

    def test_the_lock_is_free_once_its_holder_dies(self):
        with tempfile.TemporaryDirectory() as d:
            p = child(LOCKED, d)
            self.addCleanup(p.stdout.close)
            waiting = child(LOCKED.replace("time.sleep(60)", "pass").replace(
                "with claims", "print('asks', flush=True)\nwith claims"), d)
            self.addCleanup(waiting.stdout.close)
            time.sleep(0.5)
            self.assertIsNone(waiting.poll())
            p.kill()
            p.wait()
            self.assertEqual(waiting.wait(timeout=20), 0)

    def test_a_claim_is_refused_while_its_holder_lives(self):
        with tempfile.TemporaryDirectory() as d:
            claims.claim(d, "job", os.getppid())
            with self.assertRaises(claims.Held):
                claims.claim(d, "job", os.getpid())
            claims.release(d, "job", os.getppid())
            claims.claim(d, "job", os.getpid())


if __name__ == "__main__":
    unittest.main()
