import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import status  # noqa: E402


def git(cwd, *args):
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *args],
        cwd=cwd, check=True, capture_output=True,
    )


@unittest.skipUnless(shutil.which("git"), "needs git")
class Landed(unittest.TestCase):
    """origin/dev holds two pull requests that were squash-merged: new commits, with a trailing (#N)."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.top = Path(tmp.name).resolve()
        self.repo = self.top / "repo"
        self.files = 0
        for name in ("reclaim.sh", "superseded.py"):
            to = self.repo / "tools/reclaim" / name
            to.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(HERE / name, to)
        git(self.repo, "init", "-q", "-b", "dev")
        git(self.repo, "add", "tools")
        git(self.repo, "commit", "-qm", "first")
        git(self.repo, "remote", "add", "origin", str(self.repo))
        for branch, subjects in (
            ("backup/landed", ["feat(x): add a"]),
            ("backup/unlanded", ["feat(x): add b"]),
            ("backup/several", ["feat(x): add c", "fix(x): follow up c"]),
            ("backup/same-subject", ["feat(x): add a"]),
        ):
            git(self.repo, "switch", "-qc", branch, "dev")
            for subject in subjects:
                self.commit(subject)
            git(self.repo, "switch", "-q", "dev")
        # Pull request 12 had one commit and keeps its title. 13 had two, and a squash merge
        # titles the one commit it lands after the first.
        self.commit("feat(x): add a (#12)", "f1", "feat(x): add a")
        self.commit("feat(x): add c (#13)")
        git(self.repo, "fetch", "-q", "origin")

    def commit(self, subject, name=None, text=None):
        self.files += 1
        name = name or f"f{self.files}"
        (self.repo / name).write_text(text or subject)
        git(self.repo, "add", name)
        git(self.repo, "commit", "-qm", subject)

    def branches(self):
        out = subprocess.run(
            ["git", "branch", "--list", "backup/*", "--format=%(refname:short)"],
            cwd=self.repo, capture_output=True, text=True, check=True,
        )
        return out.stdout.split()

    def reclaim(self, *args):
        bin_ = self.top / "bin"
        bin_.mkdir(exist_ok=True)
        # The real docker would prune this machine's images.
        (bin_ / "docker").write_text("#!/bin/sh\nexit 1\n")
        (bin_ / "docker").chmod(0o755)
        env = dict(os.environ)
        env |= {"PATH": f"{bin_}{os.pathsep}{env['PATH']}", "RECLAIM_TARGETS": f"{self.top}/scratch/*target*"}
        run = subprocess.run(
            ["bash", "tools/reclaim/reclaim.sh", *args],
            cwd=self.repo, env=env, capture_output=True, text=True, check=False,
        )
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        return run.stdout

    @unittest.skipIf(sys.platform == "win32", "needs bash and a POSIX userland")
    def test_a_squash_merged_branch_is_named_as_landed(self):
        out = self.reclaim()
        self.assertIn("  drop backup/landed\n", out)
        self.assertIn("  keep backup/unlanded (commits not on origin/dev)\n", out)
        # Its second commit never landed under a subject of its own, so it is kept.
        self.assertIn("  keep backup/several (commits not on origin/dev)\n", out)
        # It shares a subject with what landed, not the change.
        self.assertIn("  keep backup/same-subject (commits not on origin/dev)\n", out)
        self.assertEqual(
            self.branches(), ["backup/landed", "backup/same-subject", "backup/several", "backup/unlanded"]
        )

    @unittest.skipIf(sys.platform == "win32", "needs bash and a POSIX userland")
    def test_a_sweep_drops_only_what_landed(self):
        self.reclaim("--apply")
        self.assertEqual(self.branches(), ["backup/same-subject", "backup/several", "backup/unlanded"])

    @unittest.skipIf(sys.platform == "win32", "needs bash and a POSIX userland")
    def test_a_merge_with_unique_content_is_kept_even_if_subjects_match(self):
        git(self.repo, "switch", "-qc", "backup/merge", "dev")
        (self.repo / "merge-only").write_text("not on dev")
        git(self.repo, "add", "merge-only")
        tree = subprocess.check_output(["git", "write-tree"], cwd=self.repo, text=True).strip()
        merge = subprocess.check_output(
            ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid",
             "commit-tree", tree, "-p", "dev", "-p", "dev^", "-m", "feat(x): add c"],
            cwd=self.repo, text=True,
        ).strip()
        git(self.repo, "update-ref", "refs/heads/backup/merge", merge)
        git(self.repo, "switch", "-q", "dev")
        out = self.reclaim("--apply")
        self.assertIn("  keep backup/merge (commits not on origin/dev)\n", out)
        self.assertIn("backup/merge", self.branches())

    def test_status_reads_a_squash_subject_as_landed(self):
        landed = status.landed_subjects(str(self.repo))
        self.assertLessEqual({"feat(x): add a", "feat(x): add a (#12)", "feat(x): add c"}, landed)
        self.assertNotIn("feat(x): add b", landed)
        self.assertNotIn("fix(x): follow up c", landed)


if __name__ == "__main__":
    unittest.main()
