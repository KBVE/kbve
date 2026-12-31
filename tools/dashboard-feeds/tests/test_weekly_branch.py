"""Exercise weekly PR publication against a local Git remote and fake GitHub."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "weekly-branch.sh"
DATA = "apps/kbve/web/public/data"


@unittest.skipIf(os.name == "nt", "weekly-branch.sh is bash")
class WeeklyBranch(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.repo = root / "repo"
        remote = root / "remote.git"
        self.bin = root / "bin"
        self.bin.mkdir()
        self.prs, self.state, self.log = root / "prs", root / "state", root / "log"
        self.prs.write_text("[]")
        self.state.write_text("")
        self.env = {
            **os.environ,
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "GITHUB_REPOSITORY": "example/project",
            "GITHUB_SERVER_URL": "https://github.com",
            "GITHUB_RUN_ID": "42",
            "FEEDS_OUTCOME": "success",
            "GITHUB_OUTPUT": str(root / "output"),
            "FAKE_PRS": str(self.prs),
            "FAKE_STATE": str(self.state),
            "FAKE_LOG": str(self.log),
        }
        for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            self.env.pop(key, None)
        subprocess.run(["git", "init", "--bare", "-q", str(remote)], check=True)
        subprocess.run(["git", "init", "-q", "-b", "dev", str(self.repo)], check=True)
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.org")
        for directory in ("dashboard", "platform"):
            path = self.repo / DATA / directory
            path.mkdir(parents=True)
            (path / "feed.json").write_text("{}\n")
        self.git("add", DATA)
        self.git("commit", "-q", "-m", "initial")
        self.git("remote", "add", "origin", str(remote))
        self.git("push", "-q", "-u", "origin", "dev")
        (self.bin / "gh").write_text(
            """#!/bin/sh
case "$1 $2" in
  'pr list') while [ "$1" != '--jq' ]; do shift; done; jq -c "$2" "$FAKE_PRS" ;;
  'api repos/example/project/pulls/7') cat "$FAKE_STATE" ;;
  'auth setup-git') exit 0 ;;
  'pr create') echo created >> "$FAKE_LOG" ;;
  'pr comment') echo commented >> "$FAKE_LOG" ;;
  *) exit 1 ;;
esac
"""
        )
        (self.bin / "gh").chmod(0o755)

    def git(self, *args):
        return subprocess.run(
            ["git", *args], cwd=self.repo, env=self.env, check=True, capture_output=True, text=True
        ).stdout.strip()

    def run_script(self, action, **extra):
        return subprocess.run(
            ["bash", str(SCRIPT), action], cwd=self.repo, env={**self.env, **extra},
            capture_output=True, text=True,
        )

    def prepare(self):
        result = self.run_script("prepare")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = Path(self.env["GITHUB_OUTPUT"]).read_text().splitlines()
        return dict(line.split("=", 1) for line in output)

    def test_new_branch_creates_a_pr_only_when_data_changes(self):
        branch = self.prepare()
        self.assertEqual(branch["branch"], "trunk/dashboard-feeds-42")
        env = {"FEED_BRANCH": branch["branch"], "FEED_PR": "", "FEED_HEAD": ""}
        self.assertEqual(self.run_script("publish", **env).returncode, 0)
        self.assertFalse(self.log.exists())
        (self.repo / DATA / "dashboard/feed.json").write_text('{"updated":true}\n')
        result = self.run_script("publish", **env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.log.read_text().strip(), "created")
        self.assertEqual(self.git("rev-parse", "HEAD"), self.git("rev-parse", "origin/" + branch["branch"]))

    def test_existing_pr_is_updated_without_overwriting_its_history(self):
        self.git("switch", "-q", "-c", "trunk/dashboard-feeds-7")
        (self.repo / DATA / "platform/feed.json").write_text('{"reviewed":true}\n')
        self.git("add", DATA)
        self.git("commit", "-q", "-m", "existing")
        self.git("push", "-q", "origin", "HEAD")
        old_head = self.git("rev-parse", "HEAD")
        self.git("switch", "-q", "dev")
        self.git("branch", "-D", "trunk/dashboard-feeds-7")
        self.prs.write_text(json.dumps([{
            "number": 7, "headRefName": "trunk/dashboard-feeds-7", "headRefOid": old_head,
            "author": {"login": "app/github-actions"}, "isCrossRepository": False,
        }]))
        self.state.write_text(f"open\t{old_head}\ttrunk/dashboard-feeds-7\tdev\n")
        branch = self.prepare()
        (self.repo / DATA / "dashboard/feed.json").write_text('{"updated":true}\n')
        env = {"FEED_BRANCH": branch["branch"], "FEED_PR": branch["pr"], "FEED_HEAD": branch["head"]}
        self.state.write_text(f"closed\t{old_head}\ttrunk/dashboard-feeds-7\tdev\n")
        self.assertNotEqual(self.run_script("publish", **env).returncode, 0)
        self.assertEqual(self.git("rev-parse", "origin/" + branch["branch"]), old_head)
        self.state.write_text(f"open\t{'0' * 40}\ttrunk/dashboard-feeds-7\tdev\n")
        self.assertNotEqual(self.run_script("publish", **env).returncode, 0)
        self.assertEqual(self.git("rev-parse", "origin/" + branch["branch"]), old_head)
        self.state.write_text(f"open\t{old_head}\ttrunk/dashboard-feeds-7\tdev\n")
        result = self.run_script("publish", **env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.git("merge-base", "--is-ancestor", old_head, "HEAD")
        self.assertEqual(self.log.read_text().strip(), "commented")

    def test_existing_pr_with_non_feed_changes_is_not_run(self):
        self.git("switch", "-q", "-c", "trunk/dashboard-feeds-7")
        (self.repo / "other.txt").write_text("not a feed")
        self.git("add", "other.txt")
        self.git("commit", "-q", "-m", "unrelated")
        self.git("push", "-q", "origin", "HEAD")
        old_head = self.git("rev-parse", "HEAD")
        self.git("switch", "-q", "dev")
        self.git("branch", "-D", "trunk/dashboard-feeds-7")
        self.prs.write_text(json.dumps([{
            "number": 7, "headRefName": "trunk/dashboard-feeds-7", "headRefOid": old_head,
            "author": {"login": "app/github-actions"}, "isCrossRepository": False,
        }]))
        result = self.run_script("prepare")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("outside the feed directories", result.stderr)


if __name__ == "__main__":
    unittest.main()
