"""regenerate.sh with stand-ins for pnpm, uv and node, in a throwaway repository."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "regenerate.sh"
DATA = "apps/kbve/web/public/data"


@unittest.skipIf(os.name == "nt", "regenerate.sh is bash")
class Regenerate(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo, self.log = self.root / "repo", self.root / "calls"
        (self.root / "bin").mkdir()
        self.repo.mkdir()
        self.env = {**os.environ, "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}", "CALLS": str(self.log)}
        for k in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            self.env.pop(k, None)
        self.git("init", "-q")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.org", "commit", "-q", "--allow-empty", "--no-verify", "-m", "first")
        self.git("tag", "v1")
        (self.repo / DATA).mkdir(parents=True)
        for name in ("pnpm", "uv", "node"):
            self.tool(name)

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.repo, env=self.env, check=True, capture_output=True, text=True).stdout.strip()

    def tool(self, name, exit_code=0):
        path = self.root / "bin" / name
        path.write_text(f'#!/bin/sh\necho "{name} $*" >> "$CALLS"\nexit {exit_code}\n')
        path.chmod(0o755)

    def run_script(self):
        return subprocess.run(["bash", str(SCRIPT)], cwd=self.repo, env=self.env, capture_output=True, text=True)

    def calls(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def test_every_step_runs_in_order_and_a_cut_short_write_is_removed(self):
        (self.repo / DATA / "kept.json").write_text("{}")
        (self.repo / DATA / "cut-short.json.tmp").write_text("{")
        done = self.run_script()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(
            self.calls(),
            [
                "pnpm install --frozen-lockfile --ignore-scripts",
                "uv run --no-project python tools/dashboard-feeds/feeds.py deps releases security kanban platform",
                "node apps/kbve/web/scripts/platform-feed.ts",
            ],
        )
        self.assertEqual(sorted(p.name for p in (self.repo / DATA).iterdir()), ["kept.json"])
        # It leaves committing to whoever runs it.
        self.assertEqual(self.git("diff", "--cached", "--name-only"), "")
        self.assertEqual(self.git("rev-list", "--count", "HEAD"), "1")

    def test_a_failed_feed_keeps_the_rest_running_and_turns_the_run_red(self):
        self.tool("uv", 1)
        done = self.run_script()
        self.assertEqual(done.returncode, 1)
        self.assertIn("failed: feeds\n", done.stderr)
        self.assertEqual(self.calls()[-1], "node apps/kbve/web/scripts/platform-feed.ts")
        self.tool("node", 1)
        self.assertIn("failed: feeds platform-feed\n", self.run_script().stderr)

    def test_a_failed_install_stops_before_any_feed_is_built(self):
        self.tool("pnpm", 1)
        self.assertEqual(self.run_script().returncode, 1)
        self.assertEqual(self.calls(), ["pnpm install --frozen-lockfile --ignore-scripts"])

    def test_a_clone_without_tags_or_with_a_shallow_history_is_refused_before_anything_runs(self):
        (self.repo / ".git" / "shallow").write_text(self.git("rev-parse", "HEAD") + "\n")
        done = self.run_script()
        self.assertEqual(done.returncode, 1)
        self.assertIn("shallow; run git fetch --unshallow --tags", done.stderr)
        (self.repo / ".git" / "shallow").unlink()
        self.git("tag", "-d", "v1")
        done = self.run_script()
        self.assertEqual(done.returncode, 1)
        self.assertIn("no tags", done.stderr)
        self.assertEqual(self.calls(), [])


if __name__ == "__main__":
    unittest.main()
