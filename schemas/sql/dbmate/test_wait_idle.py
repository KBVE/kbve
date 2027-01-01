"""wait-idle.sh against a stand-in kubectl: run with `python3 test_wait_idle.py`."""

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "wait-idle.sh"
DONE = "dbmate-up-a-1 SuccessCriteriaMet Complete\ndbmate-up-a-2 FailureTarget Failed\n"


class WaitIdleTest(unittest.TestCase):
    def run_with(self, *answers, limit=3):
        """Each answer is what one `kubectl get jobs` prints, the last one from then on; None fails."""
        box = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, box)
        for i, answer in enumerate(answers, 1):
            if answer is not None:
                (box / str(i)).write_text(answer)
        (box / "kubectl").write_text(
            f'#!/bin/sh\ncd {box}\nn=$(($(cat n 2>/dev/null || echo 0) + 1)); echo $n > n\n'
            f'[ $n -le {len(answers)} ] || n={len(answers)}\ncat $n\n'
        )
        (box / "kubectl").chmod(0o755)
        env = {**os.environ, "PATH": f"{box}:{os.environ['PATH']}", "WAIT_IDLE_STEP": "1"}
        out = subprocess.run(["sh", str(SCRIPT), str(limit)], env=env, capture_output=True, text=True)
        return out, int((box / "n").read_text())

    def test_idle(self):
        for jobs in ("", DONE, DONE + "dbmate-status-a-3 \n"):
            with self.subTest(jobs):
                out, calls = self.run_with(jobs)
                self.assertEqual((out.returncode, calls), (0, 1), out.stderr)

    def test_waits_for_an_unfinished_run(self):
        out, calls = self.run_with(DONE + "dbmate-up-b-9 \n", "dbmate-up-b-9 FailureTarget\n", "dbmate-up-b-9 FailureTarget Failed\n")
        self.assertEqual((out.returncode, calls), (0, 3), out.stderr)
        self.assertIn("dbmate-up-b-9", out.stdout)

    def test_gives_up_and_names_it(self):
        out, _ = self.run_with(DONE + "dbmate-up-b-9 \n", limit=2)
        self.assertEqual(out.returncode, 1)
        self.assertIn("dbmate-up-b-9", out.stderr)
        self.assertNotIn("dbmate-up-a-1", out.stderr)

    def test_no_answer_is_not_idle(self):
        self.assertNotEqual(self.run_with(None)[0].returncode, 0)


if __name__ == "__main__":
    unittest.main()
