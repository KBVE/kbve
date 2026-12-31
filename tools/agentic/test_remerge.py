import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import remerge


class PlanTest(unittest.TestCase):
    def test_descriptor_alone_rebuilds_the_descriptor(self):
        self.assertEqual(remerge.plan([remerge.DESCRIPTOR]), (["descriptor"], []))

    def test_a_registry_table_rebuilds_descriptor_then_registry(self):
        steps, others = remerge.plan(["crates/kbve-registry/data/mapdb.binpb"])
        self.assertEqual((steps, others), (["descriptor", "registry"], []))

    def test_generated_item_rs_is_the_registry_s(self):
        self.assertEqual(remerge.plan(["crates/kbve-registry/src/item.rs"])[0], ["descriptor", "registry"])

    def test_a_hand_written_conflict_is_left_to_the_worker(self):
        steps, others = remerge.plan([remerge.DESCRIPTOR, "services/mail/src/lib.rs"])
        self.assertIsNone(steps)
        self.assertEqual(others, ["services/mail/src/lib.rs"])

    def test_a_binpb_outside_the_registry_data_is_not_generated_here(self):
        self.assertEqual(remerge.plan(["crates/kbve-registry/other.binpb"])[1], ["crates/kbve-registry/other.binpb"])

    def test_no_conflicts_needs_nothing(self):
        self.assertEqual(remerge.plan([]), ([], []))


class Flow(unittest.TestCase):
    """The merge itself against a bare origin whose dev has moved on from two task branches."""

    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        env = {name: os.devnull for name in ("GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM")}
        for who in ("AUTHOR", "COMMITTER"):
            env[f"GIT_{who}_NAME"] = "t"
            env[f"GIT_{who}_EMAIL"] = "t@example.invalid"
        patched = mock.patch.dict(os.environ, env)
        patched.start()
        cls.addClassCleanup(patched.stop)
        base = Path(tmp.name)
        cls.origin, cls.clone = base / "origin.git", base / "clone"
        cls.git(base, "init", "-q", "--bare", "-b", "dev", str(cls.origin))
        cls.git(base, "init", "-q", "-b", "dev", str(cls.clone))
        cls.git(cls.clone, "remote", "add", "origin", str(cls.origin))
        cls.commit("a.txt", "one\n")
        for branch, name, text in (("trunk/agy-x-1", "b.txt", "x\n"), ("trunk/agy-y-1", "a.txt", "mine\n")):
            cls.git(cls.clone, "checkout", "-q", "-b", branch, "dev")
            cls.commit(name, text)
            cls.git(cls.clone, "push", "-q", "origin", branch)
        cls.git(cls.clone, "checkout", "-q", "dev")
        cls.commit("a.txt", "theirs\n")
        cls.git(cls.clone, "push", "-q", "origin", "dev")

    def setUp(self):
        patched = mock.patch.object(remerge, "ROOT", self.clone)
        patched.start()
        self.addCleanup(patched.stop)

    @staticmethod
    def git(cwd, *args, check=True):
        return subprocess.run(["git", *args], cwd=cwd, check=check, capture_output=True, text=True)

    @classmethod
    def commit(cls, name, text):
        (cls.clone / name).write_text(text)
        cls.git(cls.clone, "add", name)
        cls.git(cls.clone, "commit", "-q", "-m", f"write {name}")

    def head(self, branch):
        return self.git(None, "--git-dir", str(self.origin), "rev-parse", branch).stdout.strip()

    def takes_in_dev(self, branch):
        # --git-dir: a bare repository is otherwise refused where safe.bareRepository is explicit.
        gone = self.git(None, "--git-dir", str(self.origin), "merge-base", "--is-ancestor", "dev", branch, check=False)
        return gone.returncode == 0

    def run_remerge(self, branch, **kw):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            return remerge.remerge(branch, **kw), out.getvalue()

    def test_a_dry_run_pushes_nothing_and_a_run_pushes_the_merge(self):
        before = self.head("trunk/agy-x-1")
        code, said = self.run_remerge("trunk/agy-x-1", dry_run=True)
        self.assertEqual(code, 0, said)
        self.assertIn("not pushed", said)
        self.assertEqual(self.head("trunk/agy-x-1"), before)
        self.assertFalse(self.takes_in_dev("trunk/agy-x-1"))
        code, said = self.run_remerge("trunk/agy-x-1")
        self.assertEqual(code, 0, said)
        self.assertTrue(self.takes_in_dev("trunk/agy-x-1"))
        self.assertEqual(self.run_remerge("trunk/agy-x-1"), (0, "trunk/agy-x-1: already contains dev\n"))

    def test_a_conflict_in_a_hand_written_file_is_left_to_the_worker(self):
        before = self.head("trunk/agy-y-1")
        code, said = self.run_remerge("trunk/agy-y-1")
        self.assertEqual(code, 2)
        self.assertIn("a.txt", said)
        self.assertEqual(self.head("trunk/agy-y-1"), before)

    def test_only_a_task_branch_is_merged_into(self):
        for branch in ("dev", "main", "agy/old", "release/1"):
            with mock.patch.object(sys, "argv", ["remerge.py", branch]):
                with self.assertRaises(SystemExit) as got:
                    remerge.main()
            self.assertEqual(got.exception.code, f"remerge: {branch} is not a task branch")


if __name__ == "__main__":
    unittest.main()
