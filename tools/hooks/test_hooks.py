import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import claude_guard  # noqa: E402
import claim_guard  # noqa: E402
import session_env  # noqa: E402
claims = claim_guard.claims


def remove(tree):
    """Git's objects are read-only, which Windows will not delete."""

    def writable(fn, path, _):
        os.chmod(path, 0o700)
        fn(path)

    shutil.rmtree(tree, onexc=writable)


def git(*args, cwd):
    return subprocess.run(
        ["git", *args], cwd=cwd, check=True, capture_output=True, text=True
    ).stdout.strip()


def repo(path, branch):
    git("init", "-q", "-b", branch, cwd=path)
    git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "a", cwd=path)


@unittest.skipUnless(shutil.which("git"), "needs git")
class Guard(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(remove, self.tmp)
        self.main = Path(self.tmp, "main")
        self.dev = Path(self.tmp, "dev")
        self.side = Path(self.tmp, "side")
        for p, b in ((self.main, "main"), (self.dev, "dev"), (self.side, "wt/x")):
            p.mkdir()
            repo(p, b)

    def refused(self, command, cwd=None):
        return claude_guard.check(command, str(cwd or self.main)) is not None

    def test_blanket_staging(self):
        for c in ("git add -A", "git add --all", "git add .", "git add -Av", "git add -u", "rtk git add -A"):
            self.assertTrue(self.refused(c), c)
        self.assertFalse(self.refused("git add a.rs b/c.rs"))

    def test_commit_needs_paths(self):
        for c in ("git commit -m x", "git commit -m x --", "git commit -am x -- a", "cd a && git commit"):
            self.assertTrue(self.refused(c), c)
        self.assertFalse(self.refused("git commit -m 'feat: x' -- a.rs b.rs"))
        self.assertFalse(self.refused('git commit -F msg.txt -- a.rs'))

    def test_checkout_and_restore_of_paths(self):
        for c in ("git checkout -- a.rs", "git checkout HEAD -- a.rs", "git checkout .", "git restore a.rs", "git restore -SW a.rs"):
            self.assertTrue(self.refused(c), c)
        for c in ("git checkout -b wt/y", "git checkout wt/y", "git restore --staged a.rs"):
            self.assertFalse(self.refused(c), c)

    def test_hard_reset_only_off_the_shared_branches(self):
        self.assertTrue(self.refused("git reset --hard origin/main"))
        self.assertTrue(self.refused("git reset --hard origin/dev", self.dev))
        self.assertTrue(self.refused(f"git -C {self.main.as_posix()} reset --hard"))
        self.assertTrue(self.refused(f"git -C {self.dev.as_posix()} reset --hard", self.side))
        if os.name == "nt":
            drive, rest = self.main.as_posix().split(":", 1)
            self.assertTrue(self.refused(f"git -C /{drive.lower()}{rest} reset --hard", self.side))
        self.assertFalse(self.refused("git reset --hard origin/dev", self.side))
        self.assertFalse(self.refused("git reset HEAD~1"))

    def test_moon_sync(self):
        for c in ("moon sync", "moon sync projects", "FOO=1 moon sync"):
            self.assertTrue(self.refused(c), c)
        self.assertFalse(self.refused("moon sync hooks"))
        self.assertFalse(self.refused("moon run commit:sync"))

    def test_deployment_approval_is_the_owners(self):
        self.assertTrue(self.refused("gh api -X POST repos/o/r/actions/runs/123/pending_deployments -f state=approved"))
        self.assertTrue(self.refused("curl -X POST https://api.github.com/repos/o/r/actions/runs/9/pending_deployments"))
        self.assertFalse(self.refused("gh api repos/o/r/actions/runs/123"))
        self.assertFalse(self.refused("gh api repos/o/r/deployments/123"))

    def test_quoted_text_is_not_a_command(self):
        self.assertFalse(self.refused("git commit -m 'never git add -A' -- a.rs"))
        self.assertFalse(self.refused("grep -n 'git add -A' AGENTS.md"))
        heredoc = "git add a && git commit -m \"$(cat <<'EOF'\nfix: x; git add -A\nEOF\n)\" -- a"
        self.assertFalse(self.refused(heredoc))
        self.assertTrue(self.refused("git add a\ngit commit -m x"))
        self.assertTrue(self.refused("ls | moon sync"))

    def test_hook_exit_codes(self):
        def run(cmd):
            event = json.dumps({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": str(self.main)})
            return subprocess.run(
                [sys.executable, "-I", str(HERE / "claude_guard.py")],
                input=event, capture_output=True, text=True, check=False,
            ).returncode

        self.assertEqual(run("git add -A"), 2)
        self.assertEqual(run("ls"), 0)


class Launcher(unittest.TestCase):
    """tools/hooks/python.sh, with every python on PATH a stand-in."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(remove, self.tmp)
        self.hook = self.tmp / "hook.py"
        self.hook.write_text("")

    def stand_in(self, folder, name, body):
        d = self.tmp / folder
        d.mkdir(exist_ok=True)
        (d / name).write_text(f"#!/bin/sh\n{body}\n", newline="\n")
        (d / name).chmod(0o755)

    def launch(self, *folders, role="", hook=None, local=""):
        # PATH is set inside sh, so none of the machine's own pythons is found.
        path = ":".join(f"$(cd '{(self.tmp / f).as_posix()}' && pwd)" for f in folders)
        script = f'PATH="{path}"; . "{(HERE / "python.sh").as_posix()}"'
        return subprocess.run(
            [shutil.which("sh"), "-c", script, "sh", (hook or self.hook).as_posix(), "edit"],
            env={**os.environ, "KBVE_AGENT_ROLE": role, "LOCALAPPDATA": str(local)}, capture_output=True, text=True, check=False,
        )

    def test_a_store_placeholder_is_passed_over(self):
        self.stand_in("WindowsApps", "python3", "exit 49")
        self.stand_in("real", "python", 'echo "$@"; exit 2')
        r = self.launch("WindowsApps", "real")
        self.assertEqual(r.returncode, 2)
        self.assertIn("hook.py edit", r.stdout)

    def test_an_install_missing_from_path_is_found(self):
        self.stand_in("WindowsApps", "python3", "exit 49")
        (self.tmp / "Programs/Python").mkdir(parents=True)
        self.stand_in("Programs/Python/Python314", "python.exe", "exit 2")
        self.assertEqual(self.launch("WindowsApps", local=self.tmp).returncode, 2)

    def test_no_python_warns_a_person_and_stops_a_worker(self):
        self.stand_in("WindowsApps", "python3", "exit 49")
        r = self.launch("WindowsApps")
        self.assertEqual((r.returncode, "warning" in r.stderr), (1, True))
        self.assertEqual(self.launch("WindowsApps", role="worker").returncode, 2)

    def test_a_checkout_without_the_hook_runs_nothing(self):
        self.stand_in("WindowsApps", "python3", "exit 49")
        self.assertEqual(self.launch("WindowsApps", role="worker", hook=self.tmp / "none.py").returncode, 0)


class SessionEnv(unittest.TestCase):
    """tools/hooks/session_env.py, with sccache found or not."""

    real_checkout = staticmethod(session_env.checkout)

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(remove, self.tmp)
        self.file = self.tmp / "env"
        for name, at in (
            ("user", "config/settings.json"),
            ("project", "project/.claude/settings.json"),
            ("managed", "managed/managed-settings.json"),
            ("drop_in", "managed/managed-settings.d/10-a.json"),
            ("later_drop_in", "managed/managed-settings.d/20-b.json"),
        ):
            (self.tmp / at).parent.mkdir(parents=True, exist_ok=True)
            setattr(self, name, self.tmp / at)
        self.enterContext(mock.patch.object(session_env, "checkout", lambda at: at))
        self.local = self.project.with_name("settings.local.json")
        self.enterContext(mock.patch.dict(session_env.MANAGED, {sys.platform: str(self.managed.parent)}))

    def test_foreign_managed_settings_cannot_disable_the_sandbox(self):
        self.user.write_text('{"sandbox": {"enabled": true}}')
        self.managed.write_text('{"sandbox": {"enabled": false}}')
        with (
            mock.patch.object(sys, "platform", "linux"),
            mock.patch.dict(session_env.MANAGED, {"linux": self.tmp / "etc", "win32": self.managed.parent}, clear=True),
        ):
            self.assertEqual(self.written(), "")

    def written(self, sccache="/bin/sccache", **env):
        self.file.write_text("export KEPT=1\n")
        with mock.patch.object(session_env.shutil, "which", return_value=sccache):
            session_env.main(
                {
                    "CLAUDE_ENV_FILE": str(self.file),
                    "CLAUDE_PROJECT_DIR": str(self.tmp / "project"),
                    "CLAUDE_CONFIG_DIR": str(self.user.parent),
                }
                | env
            )
        return self.file.read_text().removeprefix("export KEPT=1\n")

    @unittest.skipUnless(shutil.which("sh"), "needs sh")
    def test_a_session_gets_the_shared_cache(self):
        self.assertTrue(self.written())
        script = f'. "{self.file.as_posix()}"; echo "$RUSTC_WRAPPER $SCCACHE_CACHE_SIZE $KEPT"'
        for size, want in ((None, "30G"), ("5G", "5G")):
            env = {k: v for k, v in os.environ.items() if k not in ("RUSTC_WRAPPER", "SCCACHE_CACHE_SIZE")}
            env |= {"SCCACHE_CACHE_SIZE": size} if size else {}
            out = subprocess.run([shutil.which("sh"), "-c", script], env=env, capture_output=True, text=True).stdout
            self.assertEqual(out.split(), ["sccache", want, "1"])

    def test_no_sccache_no_wrapper(self):
        self.assertEqual(self.written(sccache=None), "")

    def test_a_wrapper_already_chosen_stands(self):
        for chosen in ("", "other"):
            self.assertEqual(self.written(RUSTC_WRAPPER=chosen), "", chosen)

    def test_nothing_without_an_env_file(self):
        self.assertEqual(self.written(CLAUDE_ENV_FILE=""), "")

    def test_a_sandbox_in_any_settings_file_keeps_it_off(self):
        for f in (self.drop_in, self.managed, self.local, self.project, self.user):
            f.write_text('{"sandbox": {"enabled": true}}')
            self.assertEqual(self.written(), "", f)
            f.write_text('{"sandbox": {"enabled": false}}')
            self.assertTrue(self.written(), f)
            f.unlink()

    def test_the_users_settings_are_in_home_without_a_config_dir(self):
        (self.tmp / ".claude").mkdir()
        (self.tmp / ".claude/settings.json").write_text('{"sandbox": {"enabled": true}}')
        with mock.patch.object(session_env.Path, "home", return_value=self.tmp):
            self.assertEqual(self.written(CLAUDE_CONFIG_DIR=""), "")

    def test_the_higher_file_wins(self):
        order = (self.later_drop_in, self.drop_in, self.managed, self.local, self.project, self.user)
        for i, high in enumerate(order):
            for low in order[i + 1:]:
                for on in (True, False):
                    high.write_text(json.dumps({"sandbox": {"enabled": on}}))
                    low.write_text(json.dumps({"sandbox": {"enabled": not on}}))
                    self.assertEqual(bool(self.written()), not on, (high, low, on))
                    low.unlink()
            high.write_text('{"sandbox": {"network": {}}}')

    @unittest.skipUnless(shutil.which("git"), "needs git")
    def test_a_worktree_reads_the_main_checkouts_local_settings(self):
        main, side = self.tmp / "main", self.tmp / "side"
        main.mkdir()
        repo(main, "main")
        git("worktree", "add", "-q", str(side), cwd=main)
        (main / ".claude").mkdir()
        settings = main / ".claude/settings.local.json"
        with mock.patch.object(session_env, "checkout", self.real_checkout):
            for on in (True, False):
                settings.write_text(json.dumps({"sandbox": {"enabled": on}}))
                self.assertEqual(bool(self.written(CLAUDE_PROJECT_DIR=str(side))), not on)

    def test_nothing_when_git_cannot_name_the_main_checkout(self):
        failed = subprocess.CalledProcessError(128, "git")
        silent = subprocess.CompletedProcess("git", 0, stdout="")
        for answer in ({"side_effect": failed}, {"side_effect": FileNotFoundError()}, {"return_value": silent}):
            with (
                mock.patch.object(session_env, "checkout", self.real_checkout),
                mock.patch.object(session_env.subprocess, "run", **answer),
            ):
                self.assertEqual(self.written(), "", answer)

    def test_an_unreadable_file_keeps_it_off(self):
        self.local.write_text('{"sandbox": {"enabled": false}}')
        for text in ("{", "[]", '{"sandbox": 1}'):
            self.user.write_text(text)
            self.assertEqual(self.written(), "", text)


class Settings(unittest.TestCase):
    def test_the_git_guard_sees_every_shell(self):
        settings = HERE.parents[1] / ".claude/settings.json"
        if not settings.exists():
            self.skipTest(".claude/settings.json is not in this checkout: it is gitignored here, and wired by hand")
        hooks = json.loads(settings.read_text())["hooks"]["PreToolUse"]
        guard = next(h for h in hooks if "claude_guard" in h["hooks"][0]["command"])
        self.assertEqual(set(guard["matcher"].split("|")), {"Bash", "PowerShell"})


@unittest.skipUnless(shutil.which("git") and shutil.which("sh"), "needs git and sh")
class PrePush(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(remove, self.tmp)
        self.repo = Path(self.tmp, "r")
        self.repo.mkdir()
        repo(self.repo, "main")
        self.old = git("rev-parse", "HEAD", cwd=self.repo)
        git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "b", cwd=self.repo)
        self.new = git("rev-parse", "HEAD", cwd=self.repo)
        git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "--amend", "-m", "c", cwd=self.repo)
        self.forked = git("rev-parse", "HEAD", cwd=self.repo)

    def push(self, role, rref, lsha, rsha, guard=False, hook=None, **extra):
        env = {k: v for k, v in os.environ.items() if k != "KBVE_AGENT_ROLE"}
        if role:
            env["KBVE_AGENT_ROLE"] = role
        # Only git, cat and sh are on the PATH, so an allowed push ends at the git-lfs check after
        # every refusal has run, whether or not the host has git-lfs: a CI runner image does. That
        # check ends at 2 here, as self.repo has no tools/hooks/no-lfs-changes.sh to clear the push.
        bin_ = Path(self.tmp, "bin")
        if not bin_.exists():
            bin_.mkdir()
            for tool in ("git", "cat", "sh"):
                (bin_ / tool).symlink_to(shutil.which(tool))
        env["PATH"] = str(bin_)
        env.update(extra)
        return subprocess.run(
            [*(hook or ["sh", str(HERE / "pre-push")]), *(["--guard"] if guard else []), "origin", "url"],
            input=f"refs/heads/x {lsha} {rref} {rsha}\n",
            cwd=self.repo, env=env, capture_output=True, text=True, check=False,
        ).returncode

    def test_worker_never_reaches_dev_or_main(self):
        for shared in ("refs/heads/dev", "refs/heads/main"):
            self.assertEqual(self.push("worker", shared, self.new, self.old), 1, shared)
        self.assertEqual(self.push("worker", "refs/tags/v1", self.new, "0" * 40), 1)
        self.assertNotEqual(self.push("worker", "refs/heads/trunk/agy-x-1", self.new, "0" * 40), 1)

    def test_an_inherited_moon_root_changes_nothing(self):
        moon = {"MOON_WORKSPACE_ROOT": self.tmp}
        self.assertEqual(self.push("worker", "refs/heads/dev", self.new, self.old, **moon), 1)
        self.assertEqual(self.push("reviewer", "refs/heads/dev", self.new, self.old, **moon), 2)
        self.assertEqual(self.push("reviewer", "refs/heads/dev", self.forked, self.new, **moon), 1)

    def test_reviewer_fast_forwards_only(self):
        for shared in ("refs/heads/dev", "refs/heads/main"):
            self.assertNotEqual(self.push("reviewer", shared, self.new, self.old), 1, shared)
            self.assertEqual(self.push("reviewer", shared, self.forked, self.new), 1, shared)
            self.assertEqual(self.push("reviewer", shared, "0" * 40, self.new), 1, shared)

    def test_human_is_unchecked(self):
        self.assertNotEqual(self.push(None, "refs/heads/dev", self.forked, self.new), 1)

    def test_guard_stops_after_the_refusals(self):
        # .husky/pre-push asks for the refusals alone and goes on to git-lfs itself.
        for role, rref, lsha, rsha, want in (
            ("worker", "refs/heads/dev", self.new, self.old, 1),
            ("worker", "refs/tags/v1", self.new, "0" * 40, 1),
            ("reviewer", "refs/heads/dev", self.forked, self.new, 1),
            ("worker", "refs/heads/trunk/agy-x-1", self.new, "0" * 40, 0),
            ("reviewer", "refs/heads/dev", self.new, self.old, 0),
            (None, "refs/heads/dev", self.forked, self.new, 0),
        ):
            self.assertEqual(self.push(role, rref, lsha, rsha, guard=True), want, (role, rref))
        # Whole, the same allowed push reaches the git-lfs step, which is not on this PATH.
        self.assertEqual(self.push("reviewer", "refs/heads/dev", self.new, self.old), 2)

    def test_husky_asks_the_guard_before_git_lfs(self):
        husky = HERE.parents[1] / ".husky/pre-push"
        if not husky.exists():
            self.skipTest(".husky/pre-push is not in this checkout")
        hook = ["sh", "-e", str(husky)]
        (self.repo / "tools/hooks").mkdir(parents=True)
        shutil.copy(HERE / "pre-push", self.repo / "tools/hooks/pre-push")
        # A refusal ends at 1, ahead of the git-lfs check that ends every other push here at 2.
        self.assertEqual(self.push("worker", "refs/heads/dev", self.new, self.old, hook=hook), 1)
        self.assertEqual(self.push("worker", "refs/tags/v1", self.new, "0" * 40, hook=hook), 1)
        self.assertEqual(self.push("worker", "refs/heads/trunk/agy-x-1", self.new, "0" * 40, hook=hook), 2)
        self.assertEqual(self.push(None, "refs/heads/dev", self.forked, self.new, hook=hook), 2)
        # A checkout without tools/hooks still gets husky's own steps.
        (self.repo / "tools/hooks/pre-push").unlink()
        self.assertEqual(self.push("worker", "refs/heads/dev", self.new, self.old, hook=hook), 2)

    def commit(self, **files):
        for name, text in files.items():
            (self.repo / name.replace("_", ".")).write_text(text)
        git("add", "-A", cwd=self.repo)
        git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "d", cwd=self.repo)
        return git("rev-parse", "HEAD", cwd=self.repo)

    def test_without_git_lfs_only_a_push_of_lfs_files_is_refused(self):
        hooks = self.repo / "tools/hooks"
        hooks.mkdir(parents=True)
        for name in ("pre-push", "no-lfs-changes.sh"):
            shutil.copy(HERE / name, hooks / name)
        husky = HERE.parents[1] / ".husky/pre-push"
        ways = [None] + ([["sh", "-e", str(husky)]] if husky.exists() else [])
        (self.repo / ".gitattributes").write_text("*.glb filter=lfs diff=lfs merge=lfs -text\n")
        # No filter runs: what matters is the attribute, not what the blob holds.
        for key in ("clean", "smudge", "process"):
            git("config", f"filter.lfs.{key}", "", cwd=self.repo)
        git("config", "filter.lfs.required", "false", cwd=self.repo)

        def ends(sha, want, why):
            for hook in ways:
                self.assertEqual(self.push(None, "refs/heads/x", sha, "0" * 40, hook=hook), want, (why, hook))

        old = self.commit(old_glb="pointer")
        ends(old, 2, "adds an LFS file")
        git("update-ref", "refs/remotes/origin/dev", old, cwd=self.repo)
        source = self.commit(a_txt="source")
        ends(source, 0, "source only, over LFS files a remote has")
        ends("0" * 40, 0, "deletes a branch")
        ends("1" * 40, 2, "a commit git cannot read")
        (self.repo / "old.glb").unlink()
        ends(self.commit(), 0, "deletes an LFS file")
        self.commit(new_glb="pointer")
        (self.repo / "new.glb").unlink()
        ends(self.commit(), 2, "an LFS file in an earlier commit of the push")
        git("checkout", "-q", "-b", "side", source, cwd=self.repo)
        side = self.commit(b_txt="side")
        git("checkout", "-q", "-b", "merged", source, cwd=self.repo)
        self.commit(c_txt="other")
        git("-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "--no-edit", side, cwd=self.repo)
        ends(git("rev-parse", "HEAD", cwd=self.repo), 0, "a merge of source")


@unittest.skipUnless(shutil.which("git") and shutil.which("sh"), "needs git and sh")
class Install(unittest.TestCase):
    """tools/hooks/install.sh, in a clone of its own."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(remove, self.tmp)
        self.repo = Path(self.tmp, "r")
        self.repo.mkdir()
        repo(self.repo, "main")
        self.hook = self.repo / ".git/hooks/pre-push"
        # A developer's own core.hooksPath must not decide what these find.
        self.env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}

    def install(self):
        return subprocess.run(["sh", str(HERE / "install.sh")], cwd=self.repo, env=self.env, capture_output=True, text=True, check=False)

    def test_it_writes_a_hook_that_runs_the_guard(self):
        r = self.install()
        self.assertEqual((r.returncode, r.stderr), (0, ""))
        self.assertTrue(os.access(self.hook, os.X_OK))
        (self.repo / "tools/hooks").mkdir(parents=True)
        shutil.copy(HERE / "pre-push", self.repo / "tools/hooks/pre-push")
        os.chmod(self.repo / "tools/hooks/pre-push", 0o755)
        sha = git("rev-parse", "HEAD", cwd=self.repo)
        pushed = subprocess.run(
            ["sh", str(self.hook), "origin", "url"],
            input=f"refs/heads/x {sha} refs/heads/dev {'0' * 40}\n",
            cwd=self.repo, env={**self.env, "KBVE_AGENT_ROLE": "worker"}, capture_output=True, text=True, check=False,
        )
        self.assertEqual(pushed.returncode, 1, pushed.stderr)
        self.assertIn("refusing refs/heads/dev", pushed.stderr)

    def test_where_husky_owns_the_hooks_it_writes_nothing(self):
        git("config", "core.hooksPath", ".husky/_", cwd=self.repo)
        r = self.install()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertFalse(self.hook.exists())
        self.assertIn("core.hooksPath is .husky/_", r.stdout)
        self.assertIn("Nothing was installed", r.stdout)
        # husky writes .husky/_ on `pnpm install`, in each worktree; until then git runs no pre-push here.
        self.assertIn("pnpm install", r.stdout)
        (self.repo / ".husky/_").mkdir(parents=True)
        (self.repo / ".husky/_/pre-push").write_text("#!/usr/bin/env sh\n")
        self.assertNotIn("pnpm install", self.install().stdout)


@unittest.skipUnless(shutil.which("git"), "needs git")
class ClaimGuard(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(os.path.realpath(tempfile.mkdtemp()))
        self.addCleanup(remove, self.tmp)
        self.main = self.tmp / "main"
        self.main.mkdir()
        repo(self.main, "main")
        self.tree = self.tmp / "tree"
        git("worktree", "add", "-q", "-b", "wt/a", str(self.tree), cwd=self.main)
        self.dir = self.tmp / "state" / "claims"
        self.other = subprocess.Popen(["sleep", "60"])
        self.addCleanup(self.other.wait)
        self.addCleanup(self.other.kill)
        self.me = subprocess.Popen(["sleep", "60"])
        self.addCleanup(self.me.wait)
        self.addCleanup(self.me.kill)
        for p in (
            mock.patch.dict(os.environ, AGENTIC_STATE_DIR=str(self.dir.parent), CLAUDE_PID=str(self.me.pid)),
            mock.patch.object(claims, "common_dir", return_value=self.main / ".git"),
        ):
            p.start()
            self.addCleanup(p.stop)

    def edit(self, path, session="s-me"):
        return claim_guard.edit({"tool_input": {"file_path": str(path)}, "session_id": session, "cwd": str(self.main)})

    def test_edit_in_a_tree_another_live_session_claimed(self):
        claims.claim(self.dir, self.tree, self.other.pid, "other")
        self.assertIn("held by another live session", self.edit(self.tree / "a.rs"))
        self.assertIsNone(self.edit(self.main / "a.rs"))
        self.assertIsNone(self.edit(self.tmp / "elsewhere.rs"))

    def test_own_claims_do_not_refuse(self):
        claims.claim(self.dir, self.tree, self.me.pid, "me")
        self.assertIsNone(self.edit(self.tree / "a.rs"))
        claims.release(self.dir, self.tree, self.me.pid)
        claims.claim(self.dir, self.tree, os.getpid(), "harness")
        self.assertIsNone(self.edit(self.tree / "a.rs"))

    def test_same_session_and_dead_claims_do_not_refuse(self):
        with mock.patch.dict(os.environ, CLAUDE_CODE_SESSION_ID="s-me"):
            claims.claim(self.dir, self.tree, self.other.pid, "resumed")
        self.assertIsNone(self.edit(self.tree / "a.rs"))
        self.assertIsNotNone(self.edit(self.tree / "a.rs", session="s-new"))
        self.other.kill()
        self.other.wait()
        self.assertIsNone(self.edit(self.tree / "a.rs", session="s-new"))

    def test_locks(self):
        git("worktree", "lock", "--reason", f"claude agent x (pid {self.other.pid})", str(self.tree), cwd=self.main)
        self.assertIsNotNone(self.edit(self.tree / "a.rs"))
        git("worktree", "unlock", str(self.tree), cwd=self.main)
        git("worktree", "lock", "--reason", "by hand", str(self.tree), cwd=self.main)
        self.assertIsNone(self.edit(self.tree / "a.rs"))

    def test_start_claims_and_end_releases(self):
        event = {"cwd": str(self.tree / "sub"), "session_id": "s-me"}
        (self.tree / "sub").mkdir()
        self.assertIn("claude session s-me", claim_guard.start(event))
        c = claims.read(claims.claim_file(self.dir, str(self.tree)))
        self.assertEqual(c["pid"], self.me.pid)
        self.assertNotIn("warning", claim_guard.start(event))
        claim_guard.end(event)
        self.assertFalse(claims.claim_file(self.dir, str(self.tree)).exists())
        self.assertEqual(claim_guard.start({"cwd": str(self.main)}), "")

    def test_start_warns_when_another_holds_it(self):
        claims.claim(self.dir, self.tree, self.other.pid, "other")
        self.assertIn("warning", claim_guard.start({"cwd": str(self.tree), "session_id": "s-me"}))
        claim_guard.end({"cwd": str(self.tree)})
        self.assertTrue(claims.claim_file(self.dir, str(self.tree)).exists())

    def test_start_leaves_a_tree_another_live_process_locked(self):
        git("worktree", "lock", "--reason", f"claude agent x (pid {self.other.pid})", str(self.tree), cwd=self.main)
        self.assertIn("locked by another live process", claim_guard.start({"cwd": str(self.tree), "session_id": "s-me"}))
        self.assertFalse(claims.claim_file(self.dir, str(self.tree)).exists())

    def test_start_reclaims_a_resumed_session_under_its_new_pid(self):
        with mock.patch.dict(os.environ, CLAUDE_CODE_SESSION_ID="s-me"):
            claims.claim(self.dir, self.tree, self.other.pid, "before the resume")
        self.assertNotIn("warning", claim_guard.start({"cwd": str(self.tree), "session_id": "s-me"}))
        c = claims.read(claims.claim_file(self.dir, str(self.tree)))
        self.assertEqual(c["pid"], self.me.pid)

    def test_a_resume_replaces_its_claim_in_one_step(self):
        with mock.patch.dict(os.environ, CLAUDE_CODE_SESSION_ID="s-me"):
            claims.claim(self.dir, self.tree, self.other.pid, "before the resume")
        taken = []
        real = claims.claim

        def spy(*a, **k):
            taken.append(claims.read(claims.claim_file(self.dir, str(self.tree)))["pid"])
            return real(*a, **k)

        with mock.patch.object(claims, "claim", spy):
            claim_guard.start({"cwd": str(self.tree), "session_id": "s-me"})
        self.assertEqual(taken, [self.other.pid])
        self.assertEqual(claims.read(claims.claim_file(self.dir, str(self.tree)))["pid"], self.me.pid)
        with mock.patch.dict(os.environ, CLAUDE_CODE_SESSION_ID="s-new"), self.assertRaises(claims.Held):
            claims.claim(self.dir, self.tree, self.other.pid, "another", succeeds="s-new")

    def test_end_releases_the_tree_start_claimed_after_a_cd(self):
        other = self.tmp / "other"
        git("worktree", "add", "-q", "-b", "wt/b", str(other), cwd=self.main)
        claim_guard.start({"cwd": str(self.tree), "session_id": "s-me"})
        claims.claim(self.dir, other, self.me.pid, "by hand")
        claim_guard.end({"cwd": str(other), "session_id": "s-me"})
        self.assertFalse(claims.claim_file(self.dir, str(self.tree)).exists())
        self.assertTrue(claims.claim_file(self.dir, str(other)).exists())

    def test_another_spelling_of_a_claimed_tree_refuses(self):
        loud = self.tmp / "TREE"
        if not loud.exists():
            self.skipTest("case-sensitive volume")
        claims.claim(self.dir, self.tree, self.other.pid, "other")
        self.assertIn("held by another live session", self.edit(loud / "src" / "a.rs"))

    def test_an_inner_tree_by_inode_is_not_hidden_by_its_outer_tree(self):
        inner = self.tree / "inner"
        git("worktree", "add", "-q", "-b", "wt/inner", str(inner), cwd=self.main)
        (self.tree / "alias").symlink_to(inner)
        claims.claim(self.dir, inner, self.other.pid, "other")
        with mock.patch.object(claim_guard.os.path, "realpath", side_effect=lambda p: str(p)):
            self.assertEqual(claim_guard.tree_of(str(self.tree / "alias" / "src" / "a.rs"), self.main / ".git"), str(inner))
            self.assertIn("held by another live session", self.edit(self.tree / "alias" / "src" / "a.rs"))

    def test_a_broken_hook_allows_and_warns(self):
        with mock.patch("sys.stdin", io.StringIO("not json")), mock.patch("sys.stderr", io.StringIO()) as err:
            self.assertEqual(claim_guard.main(["claim_guard.py", "edit"]), 0)
        self.assertIn("failed open", err.getvalue())

    def test_hook_refuses_with_exit_2(self):
        claims.claim(self.dir, self.tree, self.other.pid, "other")
        event = json.dumps({"tool_name": "Write", "tool_input": {"file_path": str(self.tree / "a")}, "cwd": str(self.tree)})
        with mock.patch("sys.stdin", io.StringIO(event)), mock.patch("sys.stderr", io.StringIO()) as err:
            self.assertEqual(claim_guard.main(["claim_guard.py", "edit"]), 2)
        self.assertIn("refused", err.getvalue())
        with mock.patch("sys.stdin", io.StringIO("not json")):
            self.assertEqual(claim_guard.main(["claim_guard.py", "edit"]), 0)


if __name__ == "__main__":
    unittest.main()
