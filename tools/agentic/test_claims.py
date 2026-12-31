import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import claims  # noqa: E402
import harness  # noqa: E402

ME = os.getpid()


def dead_pid():
    p = subprocess.Popen([sys.executable, "-c", ""])
    p.wait()
    return p.pid


def lstart(epoch):
    return time.strftime(claims.LSTART, time.gmtime(epoch))


class Case(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(os.path.realpath(tmp.name))
        self.dir = self.tmp / "state" / "claims"
        self.common = self.tmp / "git"
        self.dir.mkdir(parents=True)

    def put(self, target, **kw):
        key, is_path = claims.target_key(target)
        c = {"key": key, "path": is_path, "pid": ME, "start": claims.started(ME), **kw}
        path = claims.claim_file(self.dir, key)
        path.write_text(json.dumps(c))
        return path

    def worktree(self, name, lock=None):
        tree = self.tmp / "trees" / name
        tree.mkdir(parents=True)
        admin = self.common / "worktrees" / name
        admin.mkdir(parents=True)
        (admin / "gitdir").write_text(f"{tree}/.git\n")
        if lock is not None:
            (admin / "locked").write_text(lock)
        return tree

    def held(self, target, tree=False):
        return bool(claims.holders(target, self.dir, self.common, tree=tree))


class Claim(Case):
    def test_a_live_claim_is_refused_to_others_until_released(self):
        claims.claim(self.dir, "job", ME, "mine")
        with self.assertRaisesRegex(claims.Held, "mine"):
            claims.claim(self.dir, "job", os.getppid())
        self.assertTrue(self.held("job"))
        claims.release(self.dir, "job", ME)
        claims.claim(self.dir, "job", os.getppid())

    def test_a_resume_does_not_take_over_a_live_removal(self):
        with mock.patch.dict(os.environ, CLAUDE_CODE_SESSION_ID="s1"):
            claims.claim(self.dir, self.tmp / "tree", ME, "removing", removing=self.common)
        with self.assertRaisesRegex(claims.Held, "removing"):
            claims.claim(self.dir, self.tmp / "tree", os.getppid(), succeeds="s1")
        self.assertEqual(claims.read(claims.claim_file(self.dir, str(self.tmp / "tree")))["pid"], ME)

    def test_a_resume_is_never_seen_unclaimed(self):
        tree = self.tmp / "tree"
        with mock.patch.dict(os.environ, CLAUDE_CODE_SESSION_ID="s1"):
            claims.claim(self.dir, tree, os.getppid(), "before")
        path = claims.claim_file(self.dir, str(tree))
        seen = []
        real = os.replace

        def replace(src, dst):
            seen.append(claims.read(path)["pid"])
            real(src, dst)
            seen.append(claims.read(path)["pid"])

        with mock.patch.object(claims.os, "replace", replace), mock.patch.object(
            Path, "unlink", autospec=True, side_effect=lambda p, **k: self.assertNotEqual(p, path)
        ):
            claims.claim(self.dir, tree, ME, "after", succeeds="s1")
        self.assertEqual(seen, [os.getppid(), ME])

    def test_another_process_cannot_release_a_live_claim(self):
        claims.claim(self.dir, "job", ME)
        with self.assertRaises(claims.Held):
            claims.release(self.dir, "job", os.getppid())
        self.assertTrue(self.held("job"))

    def test_racing_claims_have_one_winner(self):
        # One of them has a dead claim to clear, which is where a race would win twice.
        self.put("job", pid=dead_pid())
        code = (
            "import sys; from pathlib import Path\n"
            f"sys.path.insert(0, {str(HERE)!r})\n"
            "import claims\n"
            "sys.stdin.readline()\n"
            "try: claims.claim(Path(sys.argv[1]), 'job', int(sys.argv[2]))\n"
            "except claims.Held: print('held')\n"
            "else: print('won')\n"
        )
        racers = [
            subprocess.Popen(
                [sys.executable, "-c", code, str(self.dir), str(ME)],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
            )
            for _ in range(8)
        ]
        for r in racers:
            r.stdin.write("\n")
            r.stdin.flush()
        out = sorted(r.communicate()[0].strip() for r in racers)
        self.assertEqual(out, ["held"] * 7 + ["won"])

    def test_a_dead_claim_blocks_nothing(self):
        gone = dead_pid()
        reused = claims.started(ME) - 3600
        for kw in ({"pid": gone}, {"start": reused}, {"pid": 0}, {"pid": -1}):
            with self.subTest(**kw):
                self.put("job", **kw)
                self.assertFalse(self.held("job"))
                claims.claim(self.dir, "job", ME)
                claims.release(self.dir, "job", ME)

    def test_anyone_clears_a_dead_claim(self):
        path = self.put("job", pid=dead_pid())
        claims.release(self.dir, "job", ME)
        self.assertFalse(path.exists())

    def test_a_corrupt_claim_blocks_nothing(self):
        path = claims.claim_file(self.dir, "job")
        for text in (
            "",
            "{",
            "[]",
            "null",
            '{"key": "job"}',
            '{"key": "job", "pid": "x", "start": 1}',
            '{"key": "job", "pid": true, "start": 1}',
            '{"key": "job", "pid": 1e99, "start": null}',
            '{"key": "job", "pid": 99999999999999999999, "start": 1}',
        ):
            with self.subTest(text):
                path.write_text(text)
                self.assertFalse(self.held("job"))
                claims.who(self.dir.parent, self.common)
                claims.claim(self.dir, "job", ME)
                claims.release(self.dir, "job", ME)
        path.write_bytes(b"\xff\xfe")
        claims.claim(self.dir, "job", ME)

    def test_an_owner_whose_start_cannot_be_read_is_live(self):
        self.put("job")
        with (
            mock.patch.object(claims, "ps_start", side_effect=OSError),
            mock.patch.object(claims, "proc_start", side_effect=OSError),
        ):
            self.assertTrue(self.held("job"))

    def test_age_does_not_kill_a_claim(self):
        path = self.put("job", claimed=0)
        os.utime(path, (0, 0))
        with self.assertRaises(claims.Held):
            claims.claim(self.dir, "job", ME)

    def test_a_dead_process_cannot_claim(self):
        with self.assertRaises(ProcessLookupError):
            claims.claim(self.dir, "job", dead_pid())
        self.assertEqual(list(self.dir.glob("*.json")), [])


class Holders(Case):
    def test_a_claim_under_a_path_holds_it(self):
        self.put(self.tmp / "a" / "b")
        self.assertTrue(self.held(self.tmp / "a", tree=True))
        self.assertTrue(self.held(self.tmp / "a" / "b", tree=True))
        self.assertFalse(self.held(self.tmp / "a" / "bc", tree=True))

    def test_a_claim_above_a_path_is_no_bar_to_removing_it(self):
        self.put(self.tmp / "a")
        self.assertTrue(self.held(self.tmp / "a" / "b"))
        self.assertFalse(self.held(self.tmp / "a" / "b", tree=True))

    def test_a_worktree_nested_in_a_claimed_checkout_is_its_own(self):
        tree = self.worktree("t")
        self.put(self.tmp)
        self.assertFalse(self.held(tree / "f"))
        self.assertTrue(self.held(self.tmp / "f"))

    def test_a_claim_through_a_symlink_is_the_same_path(self):
        tree = self.worktree("t")
        (self.tmp / "link").symlink_to(tree)
        self.put(self.tmp / "link")
        self.assertTrue(self.held(tree, tree=True))

    def lock(self, start, pid=ME):
        return f"claude agent x (pid {pid} start {lstart(start)})"

    def test_locks_follow_their_process(self):
        start = claims.started(ME)
        for name, reason, want in (
            ("utc", self.lock(start), True),
            ("zone", self.lock(start - 5 * 3600), True),
            ("reused", self.lock(start - 100), False),
            ("old", self.lock(start - 72 * 3600), False),
            ("gone", self.lock(start, dead_pid()), False),
            ("hand", "", True),
        ):
            with self.subTest(name):
                tree = self.worktree(name, reason)
                self.assertEqual(self.held(tree, tree=True), want)
                self.assertEqual(self.held(tree / "f"), want)

    def test_an_unlocked_worktree_is_free(self):
        self.assertFalse(self.held(self.worktree("t"), tree=True))


class Cli(Case):
    def main(self, *argv):
        out = io.StringIO()
        with (
            mock.patch.dict(os.environ, AGENTIC_STATE_DIR=str(self.dir.parent)),
            mock.patch.object(claims, "common_dir", return_value=self.common),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(out),
        ):
            return claims.main(argv), out.getvalue()

    def test_claim_check_release(self):
        self.assertEqual(self.main("check", "job"), (0, ""))
        mine, other = ("--pid", str(ME)), ("--pid", str(os.getppid()))
        self.assertEqual(self.main("claim", "job", "--note", "n", *mine)[0], 0)
        code, out = self.main("check", "job")
        self.assertEqual(code, 1)
        self.assertIn(f"job\tpid {ME}", out)
        self.assertEqual(self.main("claim", "job", *other)[0], 1)
        self.assertEqual(self.main("release", "job", *other)[0], 1)
        self.assertEqual(self.main("release", "job", *mine)[0], 0)
        self.assertEqual(self.main("check", "job")[0], 0)

    def test_a_session_owns_its_claim(self):
        with mock.patch.dict(os.environ, CLAUDE_PID=str(ME)):
            self.main("claim", "job")
        self.assertEqual(claims.read(claims.claim_file(self.dir, "job"))["pid"], ME)

    def test_who_lists_all_three_and_writes_nothing(self):
        self.put("job")
        self.put("late", pid=dead_pid())
        self.worktree("t", "by hand")
        state = self.dir.parent
        run = {"slug": "s", "state": "running", "pid": ME, "worktree": "/w"}
        (state / "s.json").write_text(json.dumps(run))
        (state / "bad.json").write_text("{")
        before = sorted(state.rglob("*"))
        code, out = self.main("who")
        self.assertEqual(code, 0)
        kinds = sorted(line.split("\t")[:2] for line in out.splitlines())
        self.assertEqual(
            kinds,
            [["claim", "dead"], ["claim", "live"], ["lock", "live"], ["task", "live"]],
        )
        self.assertEqual(sorted(state.rglob("*")), before)


class Harness(Case):
    def setUp(self):
        super().setUp()
        self.trees = self.tmp / "trees"
        self.trees.mkdir()
        self.engine = harness.Engine()
        self.engine.name = "claude"
        self.ran = []
        for p in (
            mock.patch.object(harness, "git", side_effect=self.git),
            mock.patch.object(harness, "common_dir", return_value=self.common),
            mock.patch.object(harness, "root", return_value=self.tmp),
            mock.patch.object(harness, "logs", return_value=self.dir.parent),
            mock.patch.object(harness, "worktrees", return_value=self.trees),
            mock.patch.object(harness, "merged", return_value=True),
            mock.patch.object(harness, "pr_state", return_value="merged"),
        ):
            p.start()
            self.addCleanup(p.stop)

    def git(self, *a, **kw):
        self.ran.append(a[0])
        return "- x" if a[0] == "cherry" else ""

    def old(self, tree):
        os.utime(tree, (0, 0))
        return tree

    def sweep(self):
        harness.sweep(self.engine, self.tmp, 7, 24, others_days=0, say=lambda m: None)

    def test_a_sweep_keeps_a_claimed_land_and_orphan(self):
        kept = [self.old(self.worktree(n)) for n in ("land-x", "claude-x")]
        for tree in kept:
            self.put(tree)
        gone = [self.old(self.worktree(n)) for n in ("land-y", "claude-y")]
        self.put(gone[0], pid=dead_pid())
        claims.claim_file(self.dir, str(gone[1])).write_text("{")
        self.sweep()
        self.assertEqual([t.exists() for t in kept + gone], [True, True, False, False])

    def test_a_sweep_keeps_a_locked_land(self):
        tree = self.old(self.worktree("land-x", f"x (pid {ME})"))
        dead = self.old(self.worktree("land-y", f"x (pid {dead_pid()})"))
        self.sweep()
        self.assertEqual((tree.exists(), dead.exists()), (True, False))

    def task(self):
        tree = self.old(self.worktree("claude-t"))
        s = {"slug": "t", "branch": "trunk/claude-t-1", "worktree": str(tree), "pr_number": 1}
        harness.save_state({**s, "state": "done", "finished": 0})
        return tree

    def test_a_sweep_keeps_everything_of_a_claimed_task(self):
        tree = self.task()
        self.put(tree)
        self.sweep()
        self.assertTrue(tree.exists())
        self.assertTrue(harness.state_path("t").exists())
        self.assertNotIn("push", self.ran)
        self.assertNotIn("branch", self.ran)

    def test_a_sweep_drops_a_task_whose_claim_died(self):
        tree = self.task()
        self.put(tree, pid=dead_pid())
        self.sweep()
        self.assertFalse(tree.exists())
        self.assertFalse(harness.state_path("t").exists())

    def test_a_sweep_keeps_the_build_in_a_claimed_tree(self):
        trees = [self.worktree(n) for n in ("hand-x", "hand-y")]
        for tree in trees:
            (tree / "target").mkdir()
            self.old(tree / "target")
        self.put(trees[0])
        self.sweep()
        self.assertEqual(
            [(t / "target").exists() for t in trees], [True, False]
        )

    def test_drop_refuses_a_claimed_task(self):
        tree = self.task()
        self.put(tree)
        with self.assertRaisesRegex(SystemExit, "held"):
            harness.drop(self.engine, mock.Mock(slug="t"))
        self.assertTrue(tree.exists())
        self.assertTrue(harness.state_path("t").exists())

    def test_remove_worktree_checks_again(self):
        tree = self.worktree("t")
        self.put(tree)
        harness.remove_worktree(tree, self.tmp)
        self.assertTrue(tree.exists())

    def taken_at(self, name, target):
        """Has another process claim target as harness.name returns."""
        real, asked = getattr(harness, name), []

        def step(*a, **kw):
            out = real(*a, **kw)
            if not asked:
                try:
                    claims.claim(self.dir, target, os.getppid(), "late")
                    asked.append("won")
                except claims.Held:
                    asked.append("refused")
            return out

        p = mock.patch.object(harness, name, side_effect=step)
        p.start()
        self.addCleanup(p.stop)
        return asked

    def test_a_tree_being_removed_cannot_be_claimed(self):
        tree = self.task()
        asked = self.taken_at("size", tree)
        inside = self.taken_at("size", tree / "sub" / "f")
        harness.remove_worktree(tree, self.tmp)
        self.assertEqual(asked + inside, ["refused", "refused"])
        self.assertFalse(tree.exists())
        claims.claim(self.dir, tree, ME)

    def test_a_lock_taken_while_measuring_keeps_the_tree(self):
        tree = self.worktree("t")

        def lock(path):
            (self.common / "worktrees/t/locked").write_text(f"x (pid {ME})")
            return 1

        with mock.patch.object(harness, "size", side_effect=lock):
            self.assertIsNone(harness.remove_worktree(tree, self.tmp))
        self.assertTrue(tree.exists())
        self.assertNotIn("worktree", self.ran)

    def test_a_task_taken_up_mid_sweep_keeps_everything(self):
        tree = self.task()
        asked = self.taken_at("merged", tree)
        self.sweep()
        self.assertEqual(asked, ["won"])
        self.assertTrue(tree.exists())
        self.assertTrue(harness.state_path("t").exists())
        self.assertNotIn("push", self.ran)
        self.assertNotIn("branch", self.ran)

    def test_a_task_that_had_a_turn_mid_sweep_keeps_everything(self):
        tree = self.task()

        def turn(state, top):
            harness.save_state({**state, "finished": int(time.time())})
            return True

        with mock.patch.object(harness, "merged", side_effect=turn):
            self.sweep()
        self.assertTrue(tree.exists())
        self.assertTrue(harness.state_path("t").exists())
        self.assertNotIn("push", self.ran)

    def test_a_state_caught_mid_write_keeps_everything(self):
        tree = self.task()

        def save(state, top):
            harness.state_path("t").write_text("{")
            return True

        with mock.patch.object(harness, "merged", side_effect=save):
            self.sweep()
        self.assertTrue(tree.exists())
        self.assertTrue(harness.state_path("t").exists())

    def test_a_task_taken_up_mid_sweep_is_not_parked(self):
        tree, said = self.task(), []
        with mock.patch.object(harness, "merged", return_value=False):
            asked = self.taken_at("merged", tree)
            harness.sweep(self.engine, self.tmp, 7, 24, say=said.append)
        self.assertEqual(asked, ["won"])
        self.assertTrue(tree.exists())
        self.assertNotIn("branch", self.ran)
        self.assertEqual(said, [])

    def test_an_unheld_task_is_parked(self):
        tree = self.task()
        with mock.patch.object(harness, "merged", return_value=False):
            self.sweep()
        self.assertFalse(tree.exists())
        self.assertIn("branch", self.ran)
        self.assertTrue(harness.state_path("t").exists())

    def test_a_drop_that_loses_the_tree_says_so(self):
        tree = self.task()
        with (
            mock.patch.object(harness, "delete_tree", return_value=None),
            self.assertRaisesRegex(SystemExit, "taken up"),
        ):
            harness.drop(self.engine, mock.Mock(slug="t"))
        self.assertTrue(harness.state_path("t").exists())
        self.assertNotIn("branch", self.ran)
        self.assertFalse(self.held(tree, tree=True))

    def test_a_build_is_not_stripped_from_a_tree_taken_up(self):
        tree = self.worktree("hand-x")
        (tree / "target").mkdir()
        self.old(tree / "target")
        self.assertEqual(self.taken_at("idle_targets", tree), [])
        self.assertEqual(harness.strip_worktree(tree, time.time()), 0)
        self.assertTrue((tree / "target").exists())

    def test_a_run_claims_its_worktree_while_it_works(self):
        seen = []

        @harness.holds_worktree
        def fn(engine, args):
            seen.append(self.held(self.trees / "claude-t", tree=True))
            raise SystemExit(3)

        with self.assertRaises(SystemExit):
            fn(self.engine, mock.Mock(slug="t"))
        self.assertEqual(seen, [True])
        self.assertFalse(self.held(self.trees / "claude-t", tree=True))
        for name in ("run", "continue_", "open_pr"):
            self.assertTrue(hasattr(getattr(harness, name), "__wrapped__"), name)

    def test_a_run_is_refused_a_claimed_worktree(self):
        self.put(self.trees / "claude-t")
        fn = mock.Mock(__name__="fn")
        with self.assertRaisesRegex(SystemExit, "held"):
            harness.holds_worktree(fn)(self.engine, mock.Mock(slug="t"))
        fn.assert_not_called()

    def stacked(self):
        tree = self.worktree("claude-t")
        s = {"slug": "t", "branch": "trunk/claude-t-1", "worktree": str(tree)}
        s |= {"stacked_on": "trunk/claude-s-1", "base_sha": "a" * 40, "ok": True}
        harness.save_state({**s, "engine": "claude", "state": "done"})
        return tree

    def test_open_pr_claims_the_tree_it_restacks(self):
        # Read first: claims asks ps through the subprocess.run mocked below.
        tree, seen, start = self.stacked(), [], claims.started(ME)

        def rebase(cmd, **kw):
            seen.append((cmd[1], self.held(tree, tree=True)))
            return mock.Mock(returncode=1, stderr="conflict")

        with (
            mock.patch.object(harness, "pr_view_state", return_value="merged"),
            mock.patch.object(harness.subprocess, "run", side_effect=rebase),
            mock.patch.object(claims, "started", return_value=start),
            self.assertRaisesRegex(SystemExit, "does not rebase"),
        ):
            harness.open_pr(self.engine, mock.Mock(slug="t", force=False))
        self.assertEqual(seen, [("rebase", True)] * 2)
        self.assertFalse(self.held(tree, tree=True))

    def test_open_pr_leaves_a_claimed_tree_alone(self):
        self.put(self.stacked())
        with (
            mock.patch.object(harness, "restack") as restack,
            mock.patch.object(harness, "pr_view_state", return_value="merged"),
            self.assertRaisesRegex(SystemExit, "held"),
        ):
            harness.open_pr(self.engine, mock.Mock(slug="t", force=False))
        restack.assert_not_called()
        self.assertEqual(self.ran, [])

    def test_a_run_goes_on_when_claims_cannot_be_written(self):
        fn = mock.Mock(__name__="fn", return_value=0)
        with (
            mock.patch.object(claims, "claim", side_effect=PermissionError),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            code = harness.holds_worktree(fn)(self.engine, mock.Mock(slug="t"))
        self.assertEqual(code, 0)


# reclaim.sh reads mtimes the BSD way first.
@unittest.skipUnless(
    sys.platform == "darwin" and shutil.which("git"), "needs git on macOS"
)
# A checkout without tools/reclaim has nothing to run.
@unittest.skipUnless(
    (HERE.parent / "reclaim/reclaim.sh").exists(), "tools/reclaim is not in this tree"
)
class Reclaim(Case):
    def setUp(self):
        super().setUp()
        self.repo = self.tmp / "repo"
        bin_ = self.tmp / "bin"
        bin_.mkdir()
        # The real one would prune this machine's images.
        (bin_ / "docker").write_text("#!/bin/sh\nexit 1\n")
        (bin_ / "docker").chmod(0o755)
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env = {
            **env,
            "PATH": f"{bin_}:{env['PATH']}",
            "AGENTIC_STATE_DIR": str(self.dir.parent),
            "RECLAIM_TARGETS": f"{self.tmp}/scratch/*target*",
            "RECLAIM_IDLE_DAYS": "0",
            "GIT_AUTHOR_DATE": "2020-01-01T00:00:00Z",
            "GIT_COMMITTER_DATE": "2020-01-01T00:00:00Z",
        }
        self.repo.mkdir()
        for tool in ("agentic/claims.py", "reclaim/reclaim.sh", "reclaim/superseded.py"):
            to = self.repo / "tools" / tool
            to.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(HERE.parent / tool, to)
        (self.repo / ".gitignore").write_text("target/\n")
        (self.repo / "target/debug/deps").mkdir(parents=True)
        self.g("init", "-q", "-b", "dev")
        self.g("add", ".gitignore", "tools")
        self.g("commit", "-q", "-m", "one")
        self.g("remote", "add", "origin", str(self.repo))

    def g(self, *a):
        subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@t", *a],
            cwd=self.repo,
            env=self.env,
            check=True,
            capture_output=True,
        )

    def add(self, name):
        tree = self.tmp / name
        self.g("worktree", "add", "-q", "--detach", str(tree))
        os.utime(self.repo / ".git/worktrees" / name / "HEAD", (0, 0))
        return tree

    def reclaim(self, apply=True):
        return subprocess.run(
            ["bash", "tools/reclaim/reclaim.sh", *["--apply"] * apply],
            cwd=self.repo,
            env=self.env,
            check=True,
            capture_output=True,
            text=True,
        ).stdout

    def test_only_a_live_claim_or_lock_keeps_a_worktree(self):
        names = ("claimed", "locked", "dead", "corrupt", "stale", "free")
        t = {n: self.add(n) for n in names}
        self.put(t["claimed"])
        self.g("worktree", "lock", "--reason", f"x (pid {ME})", str(t["locked"]))
        self.put(t["dead"], pid=dead_pid())
        claims.claim_file(self.dir, str(t["corrupt"])).write_text("{")
        self.g("worktree", "lock", "--reason", f"x (pid {dead_pid()})", str(t["stale"]))
        out = self.reclaim()
        left = [n for n in names if t[n].exists()]
        self.assertEqual(left, ["claimed", "locked"], out)
        self.assertIn(f"keep {t['claimed']} (held: ", out)

    def du(self, body):
        # Runs where reclaim.sh measures a tree it has decided to remove.
        wrap = self.tmp / "bin" / "du"
        wrap.write_text(f"#!/bin/sh\n{body}\necho 1K\n")
        wrap.chmod(0o755)

    def test_a_tree_is_held_from_its_last_check_until_it_is_gone(self):
        tree, log = self.add("x"), self.tmp / "du.log"
        claim = f"python3 {self.repo}/tools/agentic/claims.py claim {tree} --pid {ME}"
        self.du(f'[ "$2" != {tree} ] || {{ {claim} 2>/dev/null; echo $? >>{log}; }}')
        out = self.reclaim()
        self.assertEqual(log.read_text(), "1\n", out)
        self.assertFalse(tree.exists(), out)
        self.assertFalse(self.held(tree, tree=True))

    def test_a_lock_taken_while_measuring_keeps_the_worktree(self):
        tree = self.add("x")
        lock = f"git -C {self.repo} worktree lock --reason hand {tree}"
        self.du(f'[ "$2" != {tree} ] || {lock}')
        out = self.reclaim()
        self.assertTrue(tree.exists(), out)

    def test_a_report_claims_nothing(self):
        self.add("x")
        self.reclaim(apply=False)
        self.assertEqual(list(self.dir.iterdir()), [])

    def test_a_check_that_cannot_run_keeps_the_worktree(self):
        tree = self.add("x")
        (self.repo / "tools/agentic/claims.py").write_text("raise SystemExit(5)\n")
        self.reclaim()
        self.assertTrue(tree.exists())

    def test_a_claimed_target_dir_is_kept(self):
        kept, gone = (self.tmp / "scratch" / n for n in ("a-target", "b-target"))
        for d in (kept, gone):
            d.mkdir(parents=True)
            os.utime(d, (0, 0))
        self.put(kept)
        self.reclaim()
        self.assertEqual((kept.exists(), gone.exists()), (True, False))


if __name__ == "__main__":
    unittest.main()
