"""run-job.sh against a stand-in kubectl: run with `python3 test_run_job.py`."""

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
TEMPLATE = HERE.parents[2] / "kube/kilobase/templates/dbmate-runner-job.yaml"
LOG = """[X] 20260101000000_first.sql
[ ] 20260102000000_second.sql
Applying: 20260102000000_second.sql
Applied: 20260102000000_second.sql in 12ms
Applied: 1
Pending: 1
Error: pq: duplicate key value
DETAIL: Key (email)=(someone@example.test) already exists.
Applied: postgres://user:secret@db.example.test/app
"""


class RunJobTest(unittest.TestCase):
    def run_with(self, *args, state="Complete", template=None):
        box = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, box)
        dbmate = box / "repo/schemas/sql/dbmate"
        (dbmate / "migrations").mkdir(parents=True)
        for name in ("run-job.sh", "wait-idle.sh"):
            shutil.copy(HERE / name, dbmate)
        target = box / "repo/kube/kilobase/templates/dbmate-runner-job.yaml"
        target.parent.mkdir(parents=True)
        target.write_text(template or TEMPLATE.read_text())
        (box / "log").write_text(LOG)
        (box / "kubectl").write_text(
            f'#!/bin/sh\necho "$*" >> {box}/calls\n'
            'case "$*" in\n'
            '*"get jobs "*) ;;\n'
            f'*"get job "*) echo "{state}" ;;\n'
            f'*" logs "*) cat {box}/log ;;\n'
            f'*"create -f "*) for f; do :; done; cp "$f" {box}/job.yaml ;;\n'
            'esac\n'
        )
        (box / "kubectl").chmod(0o755)
        env = {**os.environ, "PATH": f"{box}:{os.environ['PATH']}", "RUN_JOB_STEP": "1", "RUN_JOB_LIMIT": "1"}
        out = subprocess.run(["sh", str(dbmate / "run-job.sh"), *args], env=env, capture_output=True, text=True)
        calls = (box / "calls").read_text() if (box / "calls").exists() else ""
        job = (box / "job.yaml").read_text() if (box / "job.yaml").exists() else ""
        return out, calls, job

    def test_status_runs_status(self):
        out, calls, job = self.run_with("status", "abc1234-1-1")
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertIn("- status\n", job)
        self.assertNotIn("- up\n", job)
        self.assertNotIn("${", "".join(line for line in job.splitlines(True) if not line.startswith("#")))
        self.assertIn("logs job/dbmate-status-abc1234-1-1", calls)
        self.assertLess(calls.index("get jobs"), calls.index("delete configmap"))

    def test_up_runs_up(self):
        out, _, job = self.run_with("up", "abc1234-1-1")
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertIn("name: dbmate-up-abc1234-1-1\n", job)
        self.assertIn("- up\n", job)

    def test_prints_file_names_and_nothing_private(self):
        for state in ("Complete", "FailureTarget Failed"):
            with self.subTest(state):
                out, _, _ = self.run_with("up", "a-1", state=state)
                said = out.stdout + out.stderr
                self.assertIn("[ ] 20260102000000_second.sql", said)
                self.assertIn("Applied: 20260102000000_second.sql in 12ms", said)
                for private in ("someone", "secret", "db.example", "duplicate"):
                    self.assertNotIn(private, said)

    def test_a_failed_or_unfinished_job_fails(self):
        for state in ("FailureTarget Failed", ""):
            with self.subTest(state):
                self.assertEqual(self.run_with("up", "a-1", state=state)[0].returncode, 1)

    def test_refuses_what_it_was_not_asked_to_run(self):
        fixed = TEMPLATE.read_text().replace("- ${DBMATE_SUBCOMMAND}\n", "- up\n")
        for args, template in ((("status", "a-1"), fixed), (("down", "a-1"), None), (("up", "a;b"), None), (("up",), None)):
            with self.subTest(args):
                out, calls, _ = self.run_with(*args, template=template)
                self.assertNotEqual(out.returncode, 0)
                self.assertEqual(calls, "")


if __name__ == "__main__":
    unittest.main()
